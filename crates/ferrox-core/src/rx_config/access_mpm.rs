//! Backend 1: FrSky ACCESS Receiver Options over MPM / CC2500 (`FrSkyA`, `LuaPipe` `0x12`).
//!
//! Wire protocol verified against `DIY-Multiprotocol-TX-Module/Lua_scripts/FrSky ACCESS.lua`:
//! - Outbound messages are split into chunks of up to 5 payload bytes:
//!   `[msg_type, ((offset as u8) << 4) | (total_len as u8), chunk[0..<=5]]` (3..7 bytes total).
//! - Inbound `0x12` (`LuaPipeTelemetry`) frames arrive as `[msg_type, msg_len, data...]`.
//! - `TYPE_HW_INFO` (`0x06`): request `[0x00]` -> reply `[index, model_id, hw_maj, hw_min_rev,
//!   sw_maj, sw_min_rev, variant, caps_le...]`.
//! - `TYPE_RX_SETTINGS` (`0x05`): read `[0x00]` -> reply `[slot, flag1, outputs...]`;
//!   write `[0x40 | slot, flag1 & !0x40, outputs...]`, followed by 2.5 s RX reboot wait & read-back.

use super::{ParamAction, ParamRow, RxConfigBackend, RxConfigView};
use crate::ui::format::ascii_as_str;

const TYPE_RX_SETTINGS: u8 = 0x05;
const TYPE_HW_INFO: u8 = 0x06;
const RX_SLOT: u8 = 0x00;

const RETRY_INTERVAL_MS: u32 = 2000;
const WRITE_REBOOT_MS: u32 = 2500;
const MAX_TRIES: u8 = 5;
const MAX_OUTPUTS: usize = 16;
const MAX_CHUNKS: usize = 6; // ceil((2 + 24) / 5) = 6 chunks max

const FLAG1_TELEM_OFF: u8 = 0x80;
const FLAG1_READ_ONLY: u8 = 0x40;
const FLAG1_SBUS24: u8 = 0x20;
const FLAG1_FAST_PWM: u8 = 0x10;
const FLAG1_FPORT: u8 = 0x08;
const FLAG1_TELEM_25MW: u8 = 0x04;
const FLAG1_PWM_CH5_6: u8 = 0x02;
const FLAG1_FPORT2: u8 = 0x01;

const CAP_FPORT: u8 = 0x01;
const CAP_TELEM_25MW: u8 = 0x02;
const CAP_PWM_CH5_6: u8 = 0x04;
const CAP_FPORT2: u8 = 0x08;
const CAP_SBUS24: u8 = 0x20;

const CH_MAP_SPORT: u8 = 0x40;
const CH_MAP_SBUS_OUT: u8 = 0x80;
const CH_MAP_SBUS_IN: u8 = 0xA0;
const CH_MAP_FBUS: u8 = 0xC0;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum State {
    QueryInfo,
    Reading,
    Ready,
    Writing,
    Timeout,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum RowKind {
    RxInfoAction,
    FastPwm,
    Telemetry,
    Telem25Mw,
    PortMode,
    Sbus24,
    PwmCh5Ch6,
    OutputPin(u8),
    WriteAction,
}

#[derive(Copy, Clone)]
struct TxChunk {
    bytes: [u8; 7],
    len: u8,
}

pub struct AccessMpmTool {
    state: State,
    tries: u8,
    deadline_ms: u32,
    has_hw_info: bool,
    rx_model_id: u8,
    sw_major: u8,
    sw_min_rev: u8,
    caps: u8,
    has_settings: bool,
    flag1: u8,
    outputs_len: u8,
    outputs: [u8; MAX_OUTPUTS],
    tx_queue: [TxChunk; MAX_CHUNKS],
    tx_head: u8,
    tx_tail: u8,
    title_buf: [u8; 22],
    title_len: u8,
    detail_buf: [u8; 24],
    detail_len: u8,
}

impl Default for AccessMpmTool {
    fn default() -> Self {
        Self::new()
    }
}

impl AccessMpmTool {
    pub const fn new() -> Self {
        Self {
            state: State::QueryInfo,
            tries: 0,
            deadline_ms: 0,
            has_hw_info: false,
            rx_model_id: 0,
            sw_major: 0xFF,
            sw_min_rev: 0,
            caps: 0,
            has_settings: false,
            flag1: 0,
            outputs_len: 0,
            outputs: [0; MAX_OUTPUTS],
            tx_queue: [TxChunk {
                bytes: [0; 7],
                len: 0,
            }; MAX_CHUNKS],
            tx_head: 0,
            tx_tail: 0,
            title_buf: *b"ACCESS RX OPTIONS     ",
            title_len: 17,
            detail_buf: *b"Ensure FrSkyA RX bound  ",
            detail_len: 22,
        }
    }

    fn rx_model_name(id: u8) -> &'static str {
        match id {
            1 => "X8R",
            2 => "RX8R",
            3 => "RX8R Pro",
            4 => "RX6R",
            5 => "RX4R",
            6 => "G-RX8",
            7 => "G-RX6",
            8 => "X6R",
            9 => "X4R",
            10 => "X4RSB",
            11 => "XSR",
            12 => "XSR-M",
            13 => "R-XSR",
            14 => "S6R",
            15 => "S8R",
            16 => "XM",
            17 => "XM+",
            18 => "XMR",
            28 => "Archer X",
            64 => "SR10+",
            65 => "R10+",
            66 => "GR8+",
            67 => "R8+",
            68 => "SR8+",
            69 => "GR6+",
            70 => "R6+",
            71 => "R6M ESC",
            72 => "RS+",
            73 => "RS Mini",
            74 => "R6FB",
            75 => "GR6FB",
            76 => "SR12+",
            77 => "R12+",
            78 => "R6MiniE",
            79 => "SR6 Mini",
            80 => "SR6MiniE",
            82 => "SR6Lite",
            83 => "R6Lite",
            84 => "RS-Lite",
            _ => "ACCESS RX",
        }
    }

    #[inline]
    fn has_cap(&self, bit: u8) -> bool {
        !self.has_hw_info || (self.caps & bit) != 0
    }

    #[inline]
    fn has_tele_port(&self) -> bool {
        self.has_hw_info && matches!(self.rx_model_id, 64 | 65 | 76 | 77)
    }

    fn rebuild_title(&mut self) {
        let name = if self.has_hw_info {
            Self::rx_model_name(self.rx_model_id)
        } else {
            "ACCESS RX"
        };
        let nb = name.as_bytes();
        let mut pos = nb.len().min(11);
        self.title_buf[..pos].copy_from_slice(&nb[..pos]);
        if self.has_hw_info && self.sw_major != 0xFF {
            self.title_buf[pos] = b' ';
            pos += 1;
            pos += write_u8(self.sw_major.saturating_add(1), &mut self.title_buf[pos..]);
            self.title_buf[pos] = b'.';
            pos += 1;
            pos += write_u8(self.sw_min_rev >> 4, &mut self.title_buf[pos..]);
            self.title_buf[pos] = b'.';
            pos += 1;
            pos += write_u8(self.sw_min_rev & 0x0F, &mut self.title_buf[pos..]);
        }
        self.title_len = pos as u8;
    }

    fn queue_message(&mut self, msg_type: u8, data: &[u8]) {
        self.tx_head = 0;
        self.tx_tail = 0;
        let total = data.len().min(18);
        let mut pos = 0usize;
        while pos < total && (self.tx_tail as usize) < MAX_CHUNKS {
            let take = (total - pos).min(5);
            let mut chunk = TxChunk {
                bytes: [0; 7],
                len: (2 + take) as u8,
            };
            chunk.bytes[0] = msg_type;
            chunk.bytes[1] = (((pos as u8) & 0x0F) << 4) | ((total as u8) & 0x0F);
            chunk.bytes[2..2 + take].copy_from_slice(&data[pos..pos + take]);
            self.tx_queue[self.tx_tail as usize] = chunk;
            self.tx_tail += 1;
            pos += take;
        }
    }

    fn pump_tx_queue(&mut self) {
        if self.tx_head < self.tx_tail && crate::rf::mpm::is_ext_oneshot_idle() {
            let c = self.tx_queue[self.tx_head as usize];
            if crate::rf::mpm::queue_ext_oneshot(&c.bytes[..c.len as usize]) {
                self.tx_head += 1;
            }
        }
    }

    fn start_query_info(&mut self, now_ms: u32) {
        self.state = State::QueryInfo;
        self.tries = 1;
        self.deadline_ms = now_ms.wrapping_add(RETRY_INTERVAL_MS);
        self.queue_message(TYPE_HW_INFO, &[RX_SLOT]);
        self.pump_tx_queue();
    }

    fn start_read_settings(&mut self, now_ms: u32) {
        self.state = State::Reading;
        self.tries = 1;
        self.deadline_ms = now_ms.wrapping_add(RETRY_INTERVAL_MS);
        self.queue_message(TYPE_RX_SETTINGS, &[RX_SLOT]);
        self.pump_tx_queue();
    }

    fn start_write_settings(&mut self, now_ms: u32) {
        if !self.has_settings || (self.flag1 & FLAG1_READ_ONLY) != 0 {
            return;
        }
        let cnt = (self.outputs_len as usize).min(MAX_OUTPUTS);
        let mut payload = [0u8; 2 + MAX_OUTPUTS];
        payload[0] = 0x40 | RX_SLOT;
        payload[1] = self.flag1 & !FLAG1_READ_ONLY;
        payload[2..2 + cnt].copy_from_slice(&self.outputs[..cnt]);
        self.queue_message(TYPE_RX_SETTINGS, &payload[..2 + cnt]);
        self.state = State::Writing;
        self.deadline_ms = now_ms.wrapping_add(WRITE_REBOOT_MS);
        self.pump_tx_queue();
    }

    /// Handle inbound `0x12` (`LuaPipeTelemetry`) frame `[msg_type, msg_len, data...]`.
    pub fn on_luapipe_rx(&mut self, p: &[u8]) {
        if p.len() < 3 {
            return;
        }
        let msg_type = p[0];
        let msg_len = p[1] as usize;
        if p.len() < 2 + msg_len {
            return;
        }

        if msg_type == TYPE_HW_INFO && self.state == State::QueryInfo && msg_len >= 7 {
            self.has_hw_info = true;
            self.rx_model_id = p[3];
            self.sw_major = p[6];
            self.sw_min_rev = p[7];
            self.caps = if 2 + msg_len > 9 { p[9] } else { 0 };
            self.rebuild_title();
            let now = self.deadline_ms.wrapping_sub(RETRY_INTERVAL_MS);
            self.start_read_settings(now);
            return;
        }

        if msg_type == TYPE_RX_SETTINGS && self.state == State::Reading && msg_len >= 2 {
            self.has_settings = true;
            self.flag1 = p[3];
            let out_cnt = msg_len.saturating_sub(2).min(MAX_OUTPUTS);
            self.outputs_len = out_cnt as u8;
            self.outputs[..out_cnt].copy_from_slice(&p[4..4 + out_cnt]);
            self.rebuild_title();
            self.state = State::Ready;
        }
    }

    fn build_rows(&self) -> ([RowKind; 26], usize) {
        let mut rows = [RowKind::RxInfoAction; 26];
        let mut n = 0usize;
        let mut push = |k: RowKind| {
            if n < rows.len() {
                rows[n] = k;
                n += 1;
            }
        };
        push(RowKind::Telemetry);
        push(RowKind::FastPwm);
        if self.has_cap(CAP_TELEM_25MW) {
            push(RowKind::Telem25Mw);
        }
        if self.has_cap(CAP_FPORT) || self.has_cap(CAP_FPORT2) {
            push(RowKind::PortMode);
        }
        if self.has_cap(CAP_SBUS24) {
            push(RowKind::Sbus24);
        }
        if self.has_cap(CAP_PWM_CH5_6) {
            push(RowKind::PwmCh5Ch6);
        }
        for pin in 0..(self.outputs_len.min(MAX_OUTPUTS as u8)) {
            push(RowKind::OutputPin(pin));
        }
        if (self.flag1 & FLAG1_READ_ONLY) == 0 {
            push(RowKind::WriteAction);
        }
        push(RowKind::RxInfoAction);
        (rows, n)
    }

    fn port_mode_idx(&self) -> u8 {
        if (self.flag1 & FLAG1_FPORT2) != 0 {
            2
        } else if (self.flag1 & FLAG1_FPORT) != 0 {
            1
        } else {
            0
        }
    }

    fn set_port_mode_idx(&mut self, mode: u8) {
        self.flag1 &= !(FLAG1_FPORT | FLAG1_FPORT2);
        match mode {
            1 => self.flag1 |= FLAG1_FPORT,
            2 => self.flag1 |= FLAG1_FPORT2,
            _ => {}
        }
    }

    fn output_choices(&self, pin_zero_based: u8) -> ([u8; 21], usize) {
        let mut list = [0u8; 21];
        let mut n = 0usize;
        for ch in 0..16u8 {
            list[n] = ch;
            n += 1;
        }
        if self.has_tele_port() {
            list[n] = CH_MAP_SPORT;
            n += 1;
            list[n] = CH_MAP_SBUS_OUT;
            n += 1;
            list[n] = CH_MAP_FBUS;
            n += 1;
            if pin_zero_based == 0 {
                list[n] = CH_MAP_SBUS_IN;
                n += 1;
            }
        } else if self.has_hw_info
            && (self.caps & CAP_PWM_CH5_6) != 0
            && (pin_zero_based == 4 || pin_zero_based == 5)
        {
            list[n] = 16;
            n += 1;
        }
        (list, n)
    }

    fn format_output_val<'a>(&self, pin_zero_based: u8, val: u8, buf: &'a mut [u8; 20]) -> &'a str {
        if self.has_tele_port() {
            match val {
                CH_MAP_SPORT => return "S.Port",
                CH_MAP_SBUS_OUT => return "S.Bus Out",
                CH_MAP_FBUS => return "F.Bus",
                CH_MAP_SBUS_IN if pin_zero_based == 0 => return "S.Bus In",
                _ => {}
            }
        } else if val == 16 && (pin_zero_based == 4 || pin_zero_based == 5) {
            return if pin_zero_based == 4 {
                "S.Port"
            } else {
                "S.Bus Out"
            };
        }
        if val < 24 {
            buf[0] = b'C';
            buf[1] = b'H';
            let len = write_u8(val + 1, &mut buf[2..]);
            return ascii_as_str(&buf[..2 + len]);
        }
        "---"
    }
}

fn write_u8(v: u8, out: &mut [u8]) -> usize {
    if v >= 100 {
        out[0] = b'0' + (v / 100);
        out[1] = b'0' + ((v / 10) % 10);
        out[2] = b'0' + (v % 10);
        3
    } else if v >= 10 {
        out[0] = b'0' + (v / 10);
        out[1] = b'0' + (v % 10);
        2
    } else {
        out[0] = b'0' + v;
        1
    }
}

const PIN_LABELS: [&str; 16] = [
    "Pin 1:", "Pin 2:", "Pin 3:", "Pin 4:", "Pin 5:", "Pin 6:", "Pin 7:", "Pin 8:", "Pin 9:",
    "Pin 10:", "Pin 11:", "Pin 12:", "Pin 13:", "Pin 14:", "Pin 15:", "Pin 16:",
];

impl RxConfigBackend for AccessMpmTool {
    fn open(&mut self, now_ms: u32) {
        crate::rf::mpm::clear_ext_outbox();
        self.has_hw_info = false;
        self.has_settings = false;
        self.start_query_info(now_ms);
    }

    fn close(&mut self) {
        crate::rf::mpm::clear_ext_outbox();
    }

    fn tick(&mut self, now_ms: u32) {
        self.pump_tx_queue();
        if matches!(self.state, State::Ready | State::Timeout) {
            return;
        }
        if now_ms.wrapping_sub(self.deadline_ms) >= 0x8000_0000 {
            return;
        }

        if self.state == State::Writing {
            self.start_read_settings(now_ms);
        } else if self.tries < MAX_TRIES {
            self.tries += 1;
            self.deadline_ms = now_ms.wrapping_add(RETRY_INTERVAL_MS);
            let msg_type = if self.state == State::QueryInfo {
                TYPE_HW_INFO
            } else {
                TYPE_RX_SETTINGS
            };
            self.queue_message(msg_type, &[RX_SLOT]);
            self.pump_tx_queue();
        } else if self.state == State::QueryInfo {
            // Fall back to direct settings read if RX didn't answer HW_INFO
            self.start_read_settings(now_ms);
        } else {
            self.state = State::Timeout;
        }
    }

    fn view(&self) -> RxConfigView<'_> {
        match self.state {
            State::QueryInfo | State::Reading => RxConfigView::Status {
                title: "ACCESS RX OPTIONS",
                headline: "Reading RX...",
                detail: ascii_as_str(&self.detail_buf[..self.detail_len as usize]),
                can_retry: false,
            },
            State::Writing => RxConfigView::Status {
                title: "ACCESS RX OPTIONS",
                headline: "Writing & Reboot...",
                detail: "Verifying RX settings...",
                can_retry: false,
            },
            State::Timeout => RxConfigView::Status {
                title: "ACCESS RX OPTIONS",
                headline: "No RX Response",
                detail: "Bind FrSkyA RX & retry",
                can_retry: true,
            },
            State::Ready => {
                let (_, count) = self.build_rows();
                RxConfigView::ParamList {
                    title: ascii_as_str(&self.title_buf[..self.title_len as usize]),
                    count,
                }
            }
        }
    }

    fn param_row<'a>(&'a self, idx: usize, val_buf: &'a mut [u8; 20]) -> ParamRow<'a> {
        let (rows, count) = self.build_rows();
        if idx >= count {
            return ParamRow::EMPTY;
        }
        let ro = (self.flag1 & FLAG1_READ_ONLY) != 0;
        match rows[idx] {
            RowKind::Telemetry => ParamRow {
                label: "Telemetry:",
                value: if (self.flag1 & FLAG1_TELEM_OFF) != 0 {
                    "OFF"
                } else {
                    "ON"
                },
                is_section: false,
                editable: !ro,
            },
            RowKind::FastPwm => ParamRow {
                label: "PWM Rate:",
                value: if (self.flag1 & FLAG1_FAST_PWM) != 0 {
                    "7ms"
                } else {
                    "20ms"
                },
                is_section: false,
                editable: !ro,
            },
            RowKind::Telem25Mw => ParamRow {
                label: "Telem 25mW:",
                value: if (self.flag1 & FLAG1_TELEM_25MW) != 0 {
                    "ON"
                } else {
                    "OFF"
                },
                is_section: false,
                editable: !ro,
            },
            RowKind::PortMode => ParamRow {
                label: "Telem Port:",
                value: match self.port_mode_idx() {
                    1 => "F.Port",
                    2 => "F.Port2",
                    _ => "S.Port",
                },
                is_section: false,
                editable: !ro,
            },
            RowKind::Sbus24 => ParamRow {
                label: "S.Bus 24:",
                value: if (self.flag1 & FLAG1_SBUS24) != 0 {
                    "ON"
                } else {
                    "OFF"
                },
                is_section: false,
                editable: !ro,
            },
            RowKind::PwmCh5Ch6 => ParamRow {
                label: "PWM CH5/6:",
                value: if (self.flag1 & FLAG1_PWM_CH5_6) != 0 {
                    "ON"
                } else {
                    "OFF"
                },
                is_section: false,
                editable: !ro,
            },
            RowKind::OutputPin(pin) => {
                let p = (pin as usize).min(MAX_OUTPUTS - 1);
                let v = self.format_output_val(pin, self.outputs[p], val_buf);
                ParamRow {
                    label: PIN_LABELS[p],
                    value: v,
                    is_section: false,
                    editable: !ro,
                }
            }
            RowKind::WriteAction => ParamRow {
                label: "[Write to RX]",
                value: ">",
                is_section: false,
                editable: false,
            },
            RowKind::RxInfoAction => ParamRow {
                label: "[Re-Read RX]",
                value: ">",
                is_section: false,
                editable: false,
            },
        }
    }

    fn param_activate(&mut self, idx: usize, now_ms: u32) -> ParamAction {
        if self.state == State::Timeout {
            self.start_query_info(now_ms);
            return ParamAction::Handled;
        }
        let (rows, count) = self.build_rows();
        if idx >= count {
            return ParamAction::Handled;
        }
        let ro = (self.flag1 & FLAG1_READ_ONLY) != 0;
        match rows[idx] {
            RowKind::WriteAction => {
                self.start_write_settings(now_ms);
                ParamAction::Handled
            }
            RowKind::RxInfoAction => {
                self.start_query_info(now_ms);
                ParamAction::Handled
            }
            _ if ro => ParamAction::Handled,
            RowKind::Telemetry => {
                self.flag1 ^= FLAG1_TELEM_OFF;
                ParamAction::Handled
            }
            RowKind::FastPwm => {
                self.flag1 ^= FLAG1_FAST_PWM;
                ParamAction::Handled
            }
            RowKind::Telem25Mw => {
                self.flag1 ^= FLAG1_TELEM_25MW;
                ParamAction::Handled
            }
            RowKind::Sbus24 => {
                self.flag1 ^= FLAG1_SBUS24;
                ParamAction::Handled
            }
            RowKind::PwmCh5Ch6 => {
                self.flag1 ^= FLAG1_PWM_CH5_6;
                ParamAction::Handled
            }
            RowKind::PortMode | RowKind::OutputPin(_) => ParamAction::EnterEdit,
        }
    }

    fn param_step(&mut self, idx: usize, dir: i8, _now_ms: u32) {
        let (rows, count) = self.build_rows();
        if idx >= count || (self.flag1 & FLAG1_READ_ONLY) != 0 {
            return;
        }
        match rows[idx] {
            RowKind::PortMode => {
                let mut modes = [0u8; 3];
                let mut n = 1usize;
                if self.has_cap(CAP_FPORT) {
                    modes[n] = 1;
                    n += 1;
                }
                if self.has_cap(CAP_FPORT2) {
                    modes[n] = 2;
                    n += 1;
                }
                let cur = self.port_mode_idx();
                let mut pos = modes[..n].iter().position(|&m| m == cur).unwrap_or(0);
                if dir > 0 {
                    pos = (pos + 1) % n;
                } else {
                    pos = (pos + n - 1) % n;
                }
                self.set_port_mode_idx(modes[pos]);
            }
            RowKind::OutputPin(pin) => {
                let p = (pin as usize).min(MAX_OUTPUTS - 1);
                let (choices, n) = self.output_choices(pin);
                if n == 0 {
                    return;
                }
                let cur = self.outputs[p];
                let next_idx = match choices[..n].iter().position(|&c| c == cur) {
                    Some(pos) if dir > 0 => (pos + 1) % n,
                    Some(pos) => (pos + n - 1) % n,
                    None => 0,
                };
                self.outputs[p] = choices[next_idx];
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_access_mpm_luapipe_chunking_and_roundtrip() {
        let mut tool = AccessMpmTool::new();
        tool.open(100);

        // Initial open queues 1 chunk: [TYPE_HW_INFO=6, offset=0 | len=1 -> 0x01, 0x00]
        assert_eq!(tool.tx_tail, 1);
        assert_eq!(&tool.tx_queue[0].bytes[..3], &[0x06, 0x01, 0x00]);

        // Feed HW_INFO response for Archer Plus SR10+ (ID=64), SW v1.2.8 (major=0 -> 1.2.8), caps=FPORT|FPORT2|SBUS24
        let hw_pkt = [
            TYPE_HW_INFO,
            8,
            0x00,
            64,   // SR10+
            1,    // hw_maj
            0x00, // hw_min_rev
            0,    // sw_maj (displayed as +1 = 1)
            0x28, // sw_min=2, rev=8
            2,    // EU
            CAP_FPORT | CAP_FPORT2 | CAP_SBUS24,
        ];
        crate::rf::mpm::clear_ext_outbox();
        tool.on_luapipe_rx(&hw_pkt);
        assert!(tool.has_hw_info);
        assert_eq!(
            ascii_as_str(&tool.title_buf[..tool.title_len as usize]),
            "SR10+ 1.2.8"
        );

        // Feed RX_SETTINGS response: 6 output pins mapped CH1..CH6, FastPWM=0
        let rx_pkt = [TYPE_RX_SETTINGS, 8, 0x00, 0x00, 0, 1, 2, 3, 4, 5];
        tool.on_luapipe_rx(&rx_pkt);
        assert_eq!(tool.state, State::Ready);
        assert_eq!(tool.outputs_len, 6);

        // Toggle Fast PWM (row 1) and step Pin 1 (row 4) backwards onto S.Bus In (0xA0 on SR10+ pin 1)
        let _ = tool.param_activate(1, 200);
        assert_ne!(tool.flag1 & FLAG1_FAST_PWM, 0);
        tool.param_step(4, -1, 200);
        assert_eq!(tool.outputs[0], CH_MAP_SBUS_IN);

        // Trigger Write -> verify 8-byte payload [0x40, flag1, out0..out5] splits into 2 LuaPipe chunks (5B + 3B)
        crate::rf::mpm::clear_ext_outbox();
        tool.start_write_settings(300);
        assert_eq!(tool.state, State::Writing);
        assert_eq!(tool.tx_tail, 2);
        assert_eq!(
            &tool.tx_queue[0].bytes[..7],
            &[0x05, 0x08, 0x40, FLAG1_FAST_PWM, CH_MAP_SBUS_IN, 1, 2]
        );
        assert_eq!(&tool.tx_queue[1].bytes[..5], &[0x05, 0x58, 3, 4, 5]);
    }
}
