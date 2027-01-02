//! Spektrum DSM2 / DSMX MULTI-Module Serial Protocol, Satellite Trainer Decoder,
//! and Opt-In Forward Programming (`0x09`) / TextGen (`0x0C`) Configuration Engine.

use crate::board::DsmSubProtocol;
use crate::mixer::NUM_CHANNELS;

/// MULTI-Module protocol ID for DSM (`6`).
pub const MULTI_PROTO_DSM: u8 = 6;
/// Bit 7 of `ModelConfig::dsm_sub_proto` selects Native `125,000 baud 8N1` DSM serial TX modules
/// (LemonRX DSMP / OrangeRX / harvested DX4e/DX5e) vs. `100,000 baud 8E2` MULTI-Module DSM.
pub const DSM_NATIVE_SERIAL_BIT: u8 = 0x80;

/// Returns `true` if `raw_dsm_sub_proto` (`ModelConfig::dsm_sub_proto`) selects a native 125k DSM serial module.
#[inline(always)]
pub const fn is_native_serial(raw_dsm_sub_proto: u8) -> bool {
    (raw_dsm_sub_proto & DSM_NATIVE_SERIAL_BIT) != 0
}

/// Spektrum Telemetry Sensor IDs:
pub const TELEM_ID_FWD_PROG: u8 = 0x09;
pub const TELEM_ID_TEXTGEN: u8 = 0x0C;
pub const TELEM_ID_ALTITUDE: u8 = 0x12;
pub const TELEM_ID_ESC: u8 = 0x20;
pub const TELEM_ID_LIPO_MON: u8 = 0x34;
pub const TELEM_ID_VARIO: u8 = 0x40;
pub const TELEM_ID_SMART_BATT: u8 = 0x42;
pub const TELEM_ID_RPM_VOLT_TEMP: u8 = 0x7E;
pub const TELEM_ID_FLIGHT_LOG: u8 = 0x7F;

/// Decoded Spektrum link & sensor telemetry.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DsmTelemetry {
    pub connected: bool,
    pub has_module_status: bool,
    /// Flags byte of the last MULTI `0x01` status packet (`0x80` = buffer full).
    pub status_flags: u8,
    pub fw_ver: [u8; 4],
    pub fades_a: u16,
    pub fades_b: u16,
    pub frame_losses: u16,
    pub holds: u16,
    pub rx_voltage_mv: u16,
    pub current_ma: u16,
    pub capacity_mah: u32,
    pub cell_min_mv: u16,
    pub alt_m: i16,
    pub alt_dm: i16,
    pub vspeed_cms: i16,
    pub has_vspeed: bool,
    pub rpm: u32,
    pub temp_c_x10: i16,
    pub rssi_pct: u8,
}

/// Format a 14-byte Native Spektrum DSM2/DSMX serial TX frame (`125,000 baud 8N1`, 22 ms cadence)
/// compatible with LemonRX DSMP, OrangeRX, and harvested DX4e/DX5e/MLP4DSM serial TX modules:
/// - Byte 0: header (`0x18` DSMX / `0x10` DSM2, `| 0x80` bind, `| 0x20` range check)
/// - Byte 1: `model_id` (`rx_num & 0x3F`)
/// - Bytes 2..14: 6 channels packed as big-endian 16-bit words `((ch & 0x07) << 10) | val_10bit`.
pub fn pack_native_dsm_frame(
    channels_us: &[u16; NUM_CHANNELS],
    sub_proto: DsmSubProtocol,
    model_id: u8,
    binding: bool,
    range_check: bool,
    out: &mut [u8; 14],
) {
    let mut hdr = match sub_proto {
        DsmSubProtocol::Dsmx11 | DsmSubProtocol::Dsmx22 => 0x18u8,
        DsmSubProtocol::Dsm2_11 | DsmSubProtocol::Dsm2_22 => 0x10u8,
    };
    if binding {
        hdr |= 0x80;
    }
    if range_check {
        hdr |= 0x20;
    }
    out[0] = hdr;
    out[1] = model_id & 0x3F;

    for ch in 0..6 {
        let us = channels_us[ch].clamp(988, 2012) as u32;
        let val10 = ((us - 988) * 1023 / 1024).min(1023) as u16;
        let word = ((ch as u16) << 10) | val10;
        out[2 + ch * 2] = (word >> 8) as u8;
        out[3 + ch * 2] = (word & 0xFF) as u8;
    }
}

/// Format a 27-byte Multi v1.3+ DSM serial frame (100,000 baud 8E2):
/// - Byte 0: `0x55` (Stream header for protocols 0..31)
/// - Byte 1: `(bind << 7) | (auto_bind << 6) | (range_check << 5) | MULTI_PROTO_DSM`
/// - Byte 2: `(sub_proto << 4) | (rx_num & 0x0F)`
///   (`sub_proto` per DIY-Multiprotocol-TX-Module: `0=DSM2_22`, `1=DSM2_11`, `2=DSMX_22`, `3=DSMX_11`)
/// - Byte 3: `option` (`0` = default 12-ch / auto)
/// - Bytes 4..26: 16 channels packed as 11-bit values (`0..2047`, 22 bytes total)
/// - Byte 26 (Multi v1.3+): `(rx_num & 0x30) | (external_bay << 3)` (external bay telemetry invert).
pub fn pack_multi_dsm_frame(
    channels_us: &[u16; NUM_CHANNELS],
    sub_proto: DsmSubProtocol,
    rx_num: u8,
    binding: bool,
    range_check: bool,
    external_bay: bool,
    out: &mut [u8; 27],
) {
    out[0] = 0x55;
    let mut b1 = MULTI_PROTO_DSM & 0x1F;
    if binding {
        b1 |= 0x80;
    }
    if range_check {
        b1 |= 0x20;
    }
    out[1] = b1;

    // DIY-Multiprotocol-TX-Module DSM sub-protocol wire IDs:
    // 0 = DSM2_22, 1 = DSM2_11, 2 = DSMX_22, 3 = DSMX_11
    let multi_sub: u8 = match sub_proto {
        DsmSubProtocol::Dsm2_22 => 0,
        DsmSubProtocol::Dsm2_11 => 1,
        DsmSubProtocol::Dsmx22 => 2,
        DsmSubProtocol::Dsmx11 => 3,
    };
    out[2] = (multi_sub << 4) | (rx_num & 0x0F);
    out[3] = 0;

    // Pack 16 channels as 11-bit values (988..2012 us -> 172..1811)
    let mut bit_acc: u32 = 0;
    let mut bits_in_acc: u8 = 0;
    let mut byte_idx = 4;

    for &us in channels_us[..16].iter() {
        let us_clamped = us.clamp(988, 2012) as u32;
        let val11 = (((us_clamped - 988) * 1639) / 1024 + 172).min(2047);
        bit_acc |= val11 << bits_in_acc;
        bits_in_acc += 11;
        while bits_in_acc >= 8 && byte_idx < 26 {
            out[byte_idx] = (bit_acc & 0xFF) as u8;
            bit_acc >>= 8;
            bits_in_acc -= 8;
            byte_idx += 1;
        }
    }

    out[26] = (rx_num & 0x30) | if external_bay { 0x08 } else { 0x00 };
}

/// Decode a 16-byte Spektrum Satellite Remote Receiver frame (115,200 baud 8N1) into up to 12 channels in µs (`1000..2000`).
/// Supports both 11-bit (2048-res) and 10-bit (1024-res) frame formats.
pub fn decode_satellite_frame(frame: &[u8; 16], is_11bit: bool, ch_out: &mut [u16; 12]) -> bool {
    // Bytes 0..2: Fades & system status; Bytes 2..16: 7 channel words per frame
    for slot in 0..7 {
        let hi = frame[2 + slot * 2];
        let lo = frame[3 + slot * 2];
        if hi == 0xFF && lo == 0xFF {
            continue;
        }
        let word = ((hi as u16) << 8) | (lo as u16);
        let (ch_id, raw_val, max_val) = if is_11bit {
            (
                ((word >> 11) & 0x0F) as usize,
                (word & 0x07FF) as u32,
                2048u32,
            )
        } else {
            (
                ((word >> 10) & 0x0F) as usize,
                (word & 0x03FF) as u32,
                1024u32,
            )
        };
        if ch_id < 12 {
            ch_out[ch_id] = (988 + (raw_val * 1024) / max_val) as u16;
        }
    }
    true
}

/// MULTI-Module telemetry stream parser (zero-allocation state machine).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum MultiParseState {
    WaitSync1,
    WaitSync2,
    HeaderType,
    HeaderLen,
    Payload,
}

pub struct MultiRxParser {
    state: MultiParseState,
    pkt_type: u8,
    pkt_len: u8,
    idx: usize,
    buf: [u8; 32],
}

impl MultiRxParser {
    pub const fn new() -> Self {
        Self {
            state: MultiParseState::WaitSync1,
            pkt_type: 0,
            pkt_len: 0,
            idx: 0,
            buf: [0; 32],
        }
    }

    /// Feed a byte from UART RX. Returns `Some((pkt_type, payload_len))` if a valid packet arrived.
    pub fn feed_byte(&mut self, b: u8) -> Option<(u8, usize)> {
        match self.state {
            MultiParseState::WaitSync1 => {
                if b == 0x4D {
                    // 'M'
                    self.state = MultiParseState::WaitSync2;
                }
            }
            MultiParseState::WaitSync2 => {
                if b == 0x50 {
                    // 'P'
                    self.state = MultiParseState::HeaderType;
                } else if b == 0x4D {
                    self.state = MultiParseState::WaitSync2;
                } else {
                    self.state = MultiParseState::WaitSync1;
                }
            }
            MultiParseState::HeaderType => {
                self.pkt_type = b;
                self.state = MultiParseState::HeaderLen;
            }
            MultiParseState::HeaderLen => {
                let len = (b as usize).min(self.buf.len());
                self.pkt_len = len as u8;
                self.idx = 0;
                if len == 0 {
                    self.state = MultiParseState::WaitSync1;
                    return Some((self.pkt_type, 0));
                } else {
                    self.state = MultiParseState::Payload;
                }
            }
            MultiParseState::Payload => {
                if self.idx < self.buf.len() {
                    self.buf[self.idx] = b;
                }
                self.idx += 1;
                if self.idx >= (self.pkt_len as usize) {
                    self.state = MultiParseState::WaitSync1;
                    return Some((self.pkt_type, self.pkt_len as usize));
                }
            }
        }
        None
    }

    pub fn payload(&self) -> &[u8] {
        &self.buf[..self.pkt_len as usize]
    }
}

impl Default for MultiRxParser {
    fn default() -> Self {
        Self::new()
    }
}

static mut MULTI_PARSER: MultiRxParser = MultiRxParser::new();
static mut DSM_TELEMETRY: DsmTelemetry = DsmTelemetry {
    connected: false,
    has_module_status: false,
    status_flags: 0,
    fw_ver: [0; 4],
    fades_a: 0,
    fades_b: 0,
    frame_losses: 0,
    holds: 0,
    rx_voltage_mv: 0,
    current_ma: 0,
    capacity_mah: 0,
    cell_min_mv: 0,
    alt_m: 0,
    alt_dm: 0,
    vspeed_cms: 0,
    has_vspeed: false,
    rpm: 0,
    temp_c_x10: 0,
    rssi_pct: 0,
};
static mut DSM_LINK_ENABLED: bool = false;
static mut LAST_DSM_TX_MS: u32 = 0;
static mut LAST_DSM_TELEM_MS: u32 = 0;
static mut DSM_BINDING: bool = false;
static mut DSM_BIND_START_MS: u32 = 0;
static mut DSM_PREV_BIND: bool = false;
static mut DSM_BIND_CONFIRMED: bool = false;
static mut DSM_RANGE_CHECK: bool = false;

pub fn set_enabled(enabled: bool) {
    unsafe {
        if enabled != DSM_LINK_ENABLED {
            DSM_LINK_ENABLED = enabled;
            if !enabled {
                DSM_TELEMETRY = DsmTelemetry::default();
                MULTI_PARSER = MultiRxParser::new();
                DSM_BIND_START_MS = 0;
                DSM_PREV_BIND = false;
                DSM_BIND_CONFIRMED = false;
            }
        }
    }
}

pub fn is_enabled() -> bool {
    unsafe { DSM_LINK_ENABLED }
}

pub fn set_bind_mode(binding: bool) {
    unsafe {
        DSM_BINDING = binding;
    }
}

pub fn set_range_check(range_check: bool) {
    unsafe {
        DSM_RANGE_CHECK = range_check;
    }
}

pub fn get_telemetry() -> DsmTelemetry {
    unsafe { DSM_TELEMETRY }
}

/// Reset accumulated/stale DSM telemetry state.
pub fn reset_telemetry() {
    unsafe {
        DSM_TELEMETRY = DsmTelemetry::default();
        LAST_DSM_TELEM_MS = 0;
    }
}

/// Decode a 16-byte Spektrum Flight Log payload (`0x7F` or `0xFE`).
pub fn decode_flight_log(payload: &[u8; 16], telem: &mut DsmTelemetry) {
    // Spektrum 0x7F Flight Log structure:
    // [0]: 0x7F, [1]: SubID/Type, [2..3]: Fades A, [4..5]: Fades B,
    // [6..7]: Fades L / R, [8..9]: Frame Loss, [10..11]: Holds, [12..13]: Rx Volts (0.01V)
    telem.connected = true;
    telem.fades_a = u16::from_be_bytes([payload[2], payload[3]]);
    telem.fades_b = u16::from_be_bytes([payload[4], payload[5]]);
    telem.frame_losses = u16::from_be_bytes([payload[8], payload[9]]);
    telem.holds = u16::from_be_bytes([payload[10], payload[11]]);

    let volts_raw = u16::from_be_bytes([payload[12], payload[13]]);
    if volts_raw != 0xFFFF {
        telem.rx_voltage_mv = volts_raw.saturating_mul(10);
    }

    // Compute synthetic link quality percentage based on frame losses and holds
    if telem.holds > 0 {
        telem.rssi_pct = 0;
    } else if telem.frame_losses > 50 {
        telem.rssi_pct = 20;
    } else if telem.frame_losses > 10 {
        telem.rssi_pct = 50;
    } else {
        telem.rssi_pct = 100u8.saturating_sub((telem.frame_losses as u8) * 2).max(60);
    }
}

/// Decode any 16-byte Spektrum X-Bus / Telemetry sensor frame into `DsmTelemetry`.
/// Returns `true` if the sensor ID was recognized and decoded.
pub fn decode_spektrum_sensor(frame: &[u8; 16], telem: &mut DsmTelemetry) -> bool {
    match frame[0] {
        TELEM_ID_FLIGHT_LOG | 0xFE => {
            decode_flight_log(frame, telem);
            true
        }
        // 0x12: Spektrum Altitude sensor (bytes 2..4 = signed 0.1 m BE)
        TELEM_ID_ALTITUDE => {
            let alt_dm = i16::from_be_bytes([frame[2], frame[3]]);
            if alt_dm != 0x7FFF && alt_dm != -1 {
                telem.connected = true;
                telem.alt_dm = alt_dm;
                telem.alt_m = alt_dm / 10;
            }
            true
        }
        // 0x40: Spektrum Variometer (bytes 2..4 = alt 0.1 m BE, bytes 4..6 = delta 250 ms in 0.1 m BE)
        TELEM_ID_VARIO => {
            telem.connected = true;
            let alt_dm = i16::from_be_bytes([frame[2], frame[3]]);
            if alt_dm != 0x7FFF {
                telem.alt_dm = alt_dm;
                telem.alt_m = alt_dm / 10;
            }
            let delta_250ms_dm = i16::from_be_bytes([frame[4], frame[5]]);
            if delta_250ms_dm != 0x7FFF {
                // 0.1 m per 250 ms = 0.4 m/s = 40 cm/s per count
                telem.vspeed_cms = delta_250ms_dm.saturating_mul(40);
                telem.has_vspeed = true;
            }
            true
        }
        // 0x20: Spektrum Avian / Smart ESC (RPM*10, Volts 0.01V, FET Temp 0.1C, Current 10mA)
        TELEM_ID_ESC => {
            telem.connected = true;
            let rpm_raw = u16::from_be_bytes([frame[2], frame[3]]);
            if rpm_raw != 0xFFFF {
                telem.rpm = (rpm_raw as u32).saturating_mul(10);
            }
            let volts_raw = u16::from_be_bytes([frame[4], frame[5]]);
            if volts_raw != 0xFFFF {
                telem.rx_voltage_mv = volts_raw.saturating_mul(10);
            }
            let temp_raw = u16::from_be_bytes([frame[6], frame[7]]);
            if temp_raw != 0xFFFF {
                telem.temp_c_x10 = temp_raw.min(i16::MAX as u16) as i16;
            }
            let cur_raw = u16::from_be_bytes([frame[8], frame[9]]);
            if cur_raw != 0xFFFF {
                telem.current_ma = cur_raw.saturating_mul(10);
            }
            true
        }
        // 0x34: Spektrum 6S LiPo Monitor (6 x 16-bit LE/BE cell voltages in 10 mV units at bytes 2..14)
        TELEM_ID_LIPO_MON => {
            telem.connected = true;
            let mut min_mv = u16::MAX;
            let mut sum_mv = 0u32;
            for i in 0..6 {
                let raw = u16::from_le_bytes([frame[2 + i * 2], frame[3 + i * 2]]);
                if raw > 0 && raw != 0x7FFF && raw != 0xFFFF {
                    let mv = raw.saturating_mul(10);
                    if (1000..=5000).contains(&mv) {
                        if mv < min_mv {
                            min_mv = mv;
                        }
                        sum_mv = sum_mv.saturating_add(mv as u32);
                    }
                }
            }
            if min_mv != u16::MAX {
                telem.cell_min_mv = min_mv;
                if sum_mv > 0 {
                    telem.rx_voltage_mv = sum_mv.min(u16::MAX as u32) as u16;
                }
            }
            true
        }
        // 0x42: Spektrum Smart Battery (temp °C, current mA, capacity mAh, min cell mV)
        TELEM_ID_SMART_BATT => {
            telem.connected = true;
            let temp_c = frame[3] as i8 as i16;
            if frame[3] != 0xFF {
                telem.temp_c_x10 = temp_c.saturating_mul(10);
            }
            let cur_ma = u32::from_le_bytes([frame[4], frame[5], frame[6], frame[7]]);
            if cur_ma != 0xFFFF_FFFF {
                telem.current_ma = cur_ma.min(u16::MAX as u32) as u16;
            }
            let cap_mah = u16::from_le_bytes([frame[8], frame[9]]);
            if cap_mah != 0xFFFF {
                telem.capacity_mah = cap_mah as u32;
            }
            let min_cell = u16::from_le_bytes([frame[10], frame[11]]);
            if (1000..=5000).contains(&min_cell) {
                telem.cell_min_mv = min_cell;
            }
            true
        }
        // 0x7E: Spektrum RPM / Volts / Temp sensor
        TELEM_ID_RPM_VOLT_TEMP => {
            telem.connected = true;
            let period_us = u16::from_be_bytes([frame[2], frame[3]]);
            if period_us > 0 && period_us != 0xFFFF {
                telem.rpm = 120_000_000u32 / (period_us as u32);
            }
            let volts_raw = u16::from_be_bytes([frame[4], frame[5]]);
            if volts_raw != 0xFFFF {
                telem.rx_voltage_mv = volts_raw.saturating_mul(10);
            }
            let temp_f = i16::from_be_bytes([frame[6], frame[7]]);
            if temp_f != 0x7FFF && temp_f != -1 {
                telem.temp_c_x10 = ((temp_f as i32 - 32) * 50 / 9)
                    .clamp(i16::MIN as i32, i16::MAX as i32) as i16;
            }
            true
        }
        _ => false,
    }
}

/// Transmit periodic DSM frames (either 27-byte Multi v1.3+ `100k 8E2` or 14-byte Native `125k 8N1`)
/// and forward pending Forward Programming configuration commands.
pub fn update_link(
    now_ms: u32,
    channels: &[u16; NUM_CHANNELS],
    sub_proto: DsmSubProtocol,
    rx_num: u8,
    external_bay: bool,
    native_serial: bool,
) {
    unsafe {
        if !DSM_LINK_ENABLED {
            return;
        }

        if DSM_BINDING && !DSM_PREV_BIND {
            DSM_BIND_START_MS = now_ms.max(1);
            DSM_BIND_CONFIRMED = false;
        } else if !DSM_BINDING {
            DSM_BIND_START_MS = 0;
            DSM_BIND_CONFIRMED = false;
        }
        DSM_PREV_BIND = DSM_BINDING;

        let binding = if DSM_BINDING {
            if DSM_BIND_START_MS != 0 && now_ms.wrapping_sub(DSM_BIND_START_MS) >= 10_000 {
                crate::rf::set_bind_mode(false);
                DSM_BINDING = false;
                DSM_BIND_START_MS = 0;
                DSM_BIND_CONFIRMED = false;
                false
            } else {
                true
            }
        } else {
            false
        };

        // Frame interval: 22ms for native 125k DSM serial; 11ms or 22ms for MPM DSM
        let interval = if native_serial {
            22
        } else {
            match sub_proto {
                DsmSubProtocol::Dsmx11 | DsmSubProtocol::Dsm2_11 => 11,
                DsmSubProtocol::Dsmx22 | DsmSubProtocol::Dsm2_22 => 22,
            }
        };

        if now_ms.wrapping_sub(LAST_DSM_TX_MS) >= interval {
            LAST_DSM_TX_MS = now_ms;
            if native_serial {
                let mut frame = [0u8; 14];
                pack_native_dsm_frame(
                    channels,
                    sub_proto,
                    rx_num,
                    binding,
                    DSM_RANGE_CHECK,
                    &mut frame,
                );
                crate::uart::write_bytes(&frame);
                return;
            }

            let mut frame = [0u8; 27];
            pack_multi_dsm_frame(
                channels,
                sub_proto,
                rx_num,
                binding,
                DSM_RANGE_CHECK,
                external_bay,
                &mut frame,
            );

            // Forward Programming: the 7-byte trailer rides on this frame, in the same
            // burst. The module only takes it as one 27 + 7 byte frame.
            #[cfg(feature = "dsm-fwd-prog")]
            if !binding {
                let engine = get_config_engine();
                if !crate::rf::mpm::module_fw_has_ext_trailer(
                    DSM_TELEMETRY.has_module_status,
                    DSM_TELEMETRY.fw_ver,
                ) {
                    engine.mark_unsupported();
                }
                engine.poll_tick(now_ms);
                // Old firmware, or the module's buffer is full: keep the command queued
                // for a later frame. Taking it now would lose it.
                let accepts = crate::rf::mpm::module_accepts_ext_trailer(
                    DSM_TELEMETRY.has_module_status,
                    DSM_TELEMETRY.fw_ver,
                    DSM_TELEMETRY.status_flags,
                );
                if let Some(cmd) = engine.tx_pending_cmd.take_if(|_| accepts) {
                    let mut ext = [0u8; 27 + 7];
                    ext[..27].copy_from_slice(&frame);
                    ext[27..].copy_from_slice(&fwd_prog_trailer(&cmd));
                    crate::uart::write_bytes(&ext);
                    return;
                }
            }

            crate::uart::write_bytes(&frame);
        }
    }
}

/// Timeout (ms) after which DSM telemetry is considered disconnected.
const DSM_TELEM_TIMEOUT_MS: u32 = 2000;

/// Poll incoming bytes from UART and parse `MULTI_TELEMETRY` frames (`0x01` status + `0x04` Spektrum).
pub fn poll_telemetry(now_ms: u32) {
    unsafe {
        if !DSM_LINK_ENABLED {
            return;
        }

        while let Some(b) = crate::uart::read_byte() {
            if let Some((pkt_type, len)) = MULTI_PARSER.feed_byte(b) {
                let payload = MULTI_PARSER.payload();
                match pkt_type {
                    // 0x01: MPM status packet (flags, fw_major, fw_minor, fw_rev, fw_patch)
                    0x01 if !payload.is_empty() => {
                        DSM_TELEMETRY.has_module_status = true;
                        DSM_TELEMETRY.status_flags = payload[0];
                        if len >= 5 {
                            DSM_TELEMETRY.fw_ver =
                                [payload[1], payload[2], payload[3], payload[4]];
                        }
                        let in_bind = (payload[0] & 0x08) != 0;
                        if in_bind && DSM_BIND_START_MS != 0 && DSM_BINDING {
                            DSM_BIND_CONFIRMED = true;
                        } else if !in_bind && DSM_BIND_CONFIRMED && DSM_BINDING {
                            crate::rf::set_bind_mode(false);
                            DSM_BINDING = false;
                            DSM_BIND_CONFIRMED = false;
                        }
                    }
                    // 0x04: Spektrum 16-byte telemetry frame (raw 16 B or 2-byte MPM header + 16 B)
                    0x04 if len >= 16 => {
                        let off = if len >= 18 { 2 } else { 0 };
                        let mut telem_buf = [0u8; 16];
                        telem_buf.copy_from_slice(&payload[off..off + 16]);
                        if decode_spektrum_sensor(&telem_buf, &mut DSM_TELEMETRY) {
                            LAST_DSM_TELEM_MS = now_ms;
                        }
                        #[cfg(feature = "dsm-fwd-prog")]
                        {
                            let sensor_id = telem_buf[0];
                            if sensor_id == TELEM_ID_FWD_PROG || sensor_id == TELEM_ID_TEXTGEN {
                                DSM_TELEMETRY.connected = true;
                                LAST_DSM_TELEM_MS = now_ms;
                                get_config_engine().process_telem_frame(&telem_buf);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        if DSM_TELEMETRY.connected && now_ms.wrapping_sub(LAST_DSM_TELEM_MS) >= DSM_TELEM_TIMEOUT_MS
        {
            DSM_TELEMETRY.connected = false;
        }
    }
}

// ============================================================================
// Opt-In Spektrum Forward Programming (0x09) & TextGen (0x0C) Config Engine
// ============================================================================

#[cfg(feature = "dsm-fwd-prog")]
pub mod fwd_prog {
    pub const MAX_FP_LINES: usize = 6;
    pub const MAX_LINE_LEN: usize = 20;

    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum DsmConfigMode {
        Disconnected,
        Connecting,
        ForwardProgMenu,
        TextGenScreen,
        /// The MULTI-Module's firmware is older than 1.3 and can't carry Forward
        /// Programming commands (they ride on the v1.3+ frame trailer).
        Unsupported,
    }

    #[derive(Copy, Clone, Debug)]
    pub struct FpMenuLine {
        pub id: u8,
        pub text: [u8; MAX_LINE_LEN],
        pub text_len: u8,
        pub val_text: [u8; 10],
        pub val_len: u8,
        pub editable: bool,
        pub min_val: i16,
        pub max_val: i16,
        pub cur_val: i16,
    }

    impl FpMenuLine {
        pub const fn empty() -> Self {
            Self {
                id: 0,
                text: [b' '; MAX_LINE_LEN],
                text_len: 0,
                val_text: [b' '; 10],
                val_len: 0,
                editable: false,
                min_val: 0,
                max_val: 0,
                cur_val: 0,
            }
        }
    }

    /// One Forward Programming command: the request byte and its arguments, with the
    /// real length kept so the MULTI trailer can say how many bytes are data. At most
    /// 6 bytes: the module's `DSM_FWD_PGM` has 6 data slots.
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub struct FpCommand {
        bytes: [u8; 6],
        len: u8,
    }

    impl FpCommand {
        /// Panics (at compile time when `const`) if `msg` is empty or over 6 bytes.
        pub const fn new(msg: &[u8]) -> Self {
            assert!(!msg.is_empty() && msg.len() <= 6);
            let mut bytes = [0u8; 6];
            let mut i = 0;
            while i < msg.len() {
                bytes[i] = msg[i];
                i += 1;
            }
            Self { bytes, len: msg.len() as u8 }
        }

        /// The bytes to send, without padding.
        pub fn msg(&self) -> &[u8] {
            &self.bytes[..self.len as usize]
        }
    }

    pub struct DsmConfigEngine {
        pub mode: DsmConfigMode,
        pub menu_id: u16,
        pub parent_menu_id: u16,
        pub title: [u8; MAX_LINE_LEN],
        pub title_len: u8,
        pub lines: [FpMenuLine; MAX_FP_LINES],
        pub line_count: usize,
        pub textgen_rows: [[u8; MAX_LINE_LEN]; 8],
        pub tx_pending_cmd: Option<FpCommand>,
        pub rx_version: u8,
        pub last_activity_ms: u32,
        pub last_req_ms: u32,
        pub retry_count: u8,
        pub next_line_req: u8,
    }

    impl DsmConfigEngine {
        pub const fn new() -> Self {
            Self {
                mode: DsmConfigMode::Disconnected,
                menu_id: 0,
                parent_menu_id: 0,
                title: [b' '; MAX_LINE_LEN],
                title_len: 0,
                lines: [FpMenuLine::empty(); MAX_FP_LINES],
                line_count: 0,
                textgen_rows: [[b' '; MAX_LINE_LEN]; 8],
                tx_pending_cmd: None,
                rx_version: 0,
                last_activity_ms: 0,
                last_req_ms: 0,
                retry_count: 0,
                next_line_req: 0,
            }
        }

        /// Initiate a Forward Programming handshake (`req = 0x10` Version Request).
        pub fn start(&mut self) {
            self.mode = DsmConfigMode::Connecting;
            self.menu_id = 0;
            self.parent_menu_id = 0;
            self.line_count = 0;
            self.retry_count = 0;
            self.next_line_req = 0;
            self.tx_pending_cmd = Some(FpCommand::new(&[0x10]));
        }

        /// Request menu line by slot index.
        pub fn request_line(&mut self, slot: u8) {
            self.tx_pending_cmd = Some(FpCommand::new(&[0x13, slot]));
        }

        /// Request navigation back to parent menu.
        pub fn navigate_back(&mut self) {
            let [mh, ml] = self.parent_menu_id.to_be_bytes();
            self.tx_pending_cmd = Some(FpCommand::new(&[0x11, mh, ml]));
            self.line_count = 0;
            self.next_line_req = 0;
        }

        /// Give up on a handshake the module can't carry (firmware older than 1.3).
        /// Only a handshake still `Connecting` is stopped; firmware doesn't change
        /// mid-session, so a session that got further is left alone.
        pub fn mark_unsupported(&mut self) {
            if self.mode == DsmConfigMode::Connecting {
                self.mode = DsmConfigMode::Unsupported;
                self.tx_pending_cmd = None;
            }
        }

        /// Exit Forward Programming mode.
        pub fn exit(&mut self) {
            self.mode = DsmConfigMode::Disconnected;
            self.tx_pending_cmd = Some(FpCommand::new(&[0x1F]));
        }

        /// Periodic tick for retry timeouts and keep-alives.
        pub fn poll_tick(&mut self, now_ms: u32) {
            match self.mode {
                DsmConfigMode::Connecting => {
                    // Retry version request if no reply within 400ms
                    if now_ms.wrapping_sub(self.last_req_ms) >= 400 {
                        self.last_req_ms = now_ms;
                        if self.retry_count < 10 {
                            self.retry_count += 1;
                            self.tx_pending_cmd = Some(FpCommand::new(&[0x10]));
                        }
                    }
                }
                DsmConfigMode::ForwardProgMenu => {
                    // Request remaining lines sequentially
                    if (self.next_line_req as usize) < self.line_count {
                        if now_ms.wrapping_sub(self.last_req_ms) >= 150 {
                            self.last_req_ms = now_ms;
                            let slot = self.next_line_req;
                            self.request_line(slot);
                            self.next_line_req += 1;
                        }
                    } else if now_ms.wrapping_sub(self.last_activity_ms) >= 1000 {
                        // Periodic keep-alive frame every 1000ms so receiver doesn't exit programming
                        self.last_activity_ms = now_ms;
                        let [mh, ml] = self.menu_id.to_be_bytes();
                        self.tx_pending_cmd = Some(FpCommand::new(&[0x00, mh, ml]));
                    }
                }
                _ => {}
            }
        }

        /// Parse an incoming 16-byte Spektrum telemetry payload (`0x09` Forward Prog or `0x0C` TextGen).
        pub fn process_telem_frame(&mut self, payload: &[u8; 16]) {
            let sensor_id = payload[0];
            if sensor_id == super::TELEM_ID_FWD_PROG {
                let pkt_type = payload[2];
                match pkt_type {
                    // 0x01: Receiver Version & Root Menu Ack
                    0x01 => {
                        self.rx_version = payload[3];
                        self.mode = DsmConfigMode::ForwardProgMenu;
                        self.menu_id = u16::from_be_bytes([payload[4], payload[5]]);
                        self.parent_menu_id = u16::from_be_bytes([payload[6], payload[7]]);
                        self.line_count = (payload[8] as usize).min(MAX_FP_LINES);
                        self.next_line_req = 0;
                        // Request root menu header
                        let [mh, ml] = self.menu_id.to_be_bytes();
                        self.tx_pending_cmd = Some(FpCommand::new(&[0x11, mh, ml]));
                    }
                    // 0x02: Menu Title String
                    0x02 => {
                        self.mode = DsmConfigMode::ForwardProgMenu;
                        let slice = &payload[4..16];
                        let len = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
                        self.title = [b' '; MAX_LINE_LEN];
                        self.title[..len].copy_from_slice(&slice[..len]);
                        self.title_len = len as u8;
                        // Trigger retrieval of first menu line
                        if self.line_count > 0 {
                            self.next_line_req = 1;
                            self.request_line(0);
                        }
                    }
                    // 0x03: Menu Line Definition
                    0x03 => {
                        let slot = (payload[3] as usize).min(MAX_FP_LINES - 1);
                        let mut line = FpMenuLine::empty();
                        line.id = payload[4];
                        line.editable = (payload[5] & 0x01) != 0;
                        line.cur_val = i16::from_be_bytes([payload[6], payload[7]]);
                        let slice = &payload[8..16];
                        let len = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
                        line.text[..len].copy_from_slice(&slice[..len]);
                        line.text_len = len as u8;
                        self.lines[slot] = line;
                        if slot + 1 > self.line_count {
                            self.line_count = slot + 1;
                        }
                    }
                    // 0x04: Menu Value / Range Update
                    0x04 => {
                        let line_id = payload[3];
                        for line in self.lines.iter_mut() {
                            if line.id == line_id {
                                line.min_val = i16::from_be_bytes([payload[4], payload[5]]);
                                line.max_val = i16::from_be_bytes([payload[6], payload[7]]);
                                line.cur_val = i16::from_be_bytes([payload[8], payload[9]]);
                                let slice = &payload[10..16];
                                let len = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
                                line.val_text = [b' '; 10];
                                line.val_text[..len].copy_from_slice(&slice[..len]);
                                line.val_len = len as u8;
                                break;
                            }
                        }
                    }
                    _ => {}
                }
            } else if sensor_id == super::TELEM_ID_TEXTGEN {
                self.mode = DsmConfigMode::TextGenScreen;
                let row_idx = (payload[2] as usize) & 0x07;
                let chars = &payload[3..16];
                let mut row = [b' '; MAX_LINE_LEN];
                for (i, &c) in chars.iter().enumerate() {
                    if c == 0 {
                        break;
                    }
                    row[i] = c;
                }
                self.textgen_rows[row_idx] = row;
            }
        }

        /// Queue a Forward Programming navigation or value update command.
        pub fn send_action(&mut self, line_id: u8, value: i16) {
            let [vh, vl] = value.to_be_bytes();
            self.tx_pending_cmd = Some(FpCommand::new(&[0x20, line_id, vh, vl]));
        }
    }

    impl Default for DsmConfigEngine {
        fn default() -> Self {
            Self::new()
        }
    }
}

#[cfg(feature = "dsm-fwd-prog")]
static mut DSM_ENGINE: fwd_prog::DsmConfigEngine = fwd_prog::DsmConfigEngine::new();

#[cfg(feature = "dsm-fwd-prog")]
pub fn get_config_engine() -> &'static mut fwd_prog::DsmConfigEngine {
    unsafe { &mut *core::ptr::addr_of_mut!(DSM_ENGINE) }
}

/// Turn a Forward Programming command into the 7-byte MULTI serial trailer
/// `0x70 | len, msg[0..len]`, zero-filled to 7 (DIY-Multiprotocol-TX-Module
/// `DSM_FWD_PGM`: the module only takes a 27 + 7 byte frame, reads the data count from
/// the low nibble, and puts data byte `i` in frame slot word `0x70 + i`). Same as the
/// `dsm-tools` Lua: `multiBuffer(10, 0x70 + #arg)`.
#[cfg(feature = "dsm-fwd-prog")]
pub fn fwd_prog_trailer(cmd: &fwd_prog::FpCommand) -> [u8; 7] {
    let msg = cmd.msg();
    let mut out = [0u8; 7];
    out[0] = 0x70 | msg.len() as u8;
    out[1..1 + msg.len()].copy_from_slice(msg);
    out
}

#[cfg(feature = "dsm-fwd-prog")]
pub fn start_forward_prog() {
    get_config_engine().start();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pack_multi_dsm_frame() {
        let mut chs = [1500u16; NUM_CHANNELS];
        chs[0] = 1000;
        chs[1] = 2000;

        let mut out = [0u8; 27];
        pack_multi_dsm_frame(&chs, DsmSubProtocol::Dsmx11, 5, true, false, false, &mut out);

        // Header and protocol checks
        assert_eq!(out[0], 0x55);
        assert_eq!(out[1], 0x80 | (MULTI_PROTO_DSM & 0x1F)); // bind bit set + proto 6
        assert_eq!(out[2], (3 << 4) | 5); // DSMX-11 (wire sub 3), rx_num 5
        assert_eq!(out[3], 0);
        assert_eq!(out[26], 0x00); // Internal bay

        // Verify channel payload is populated
        let has_non_zero = out[4..26].iter().any(|&b| b != 0);
        assert!(has_non_zero);

        // Verify remaining sub-protocols, range check, and external bay byte 26
        pack_multi_dsm_frame(&chs, DsmSubProtocol::Dsm2_22, 2, false, true, true, &mut out);
        assert_eq!(out[1], 0x20 | (MULTI_PROTO_DSM & 0x1F)); // range check bit
        assert_eq!(out[2], (0 << 4) | 2); // DSM2-22 = sub 0
        assert_eq!(out[26], 0x08); // External bay telemetry invert

        pack_multi_dsm_frame(&chs, DsmSubProtocol::Dsm2_11, 0, false, false, false, &mut out);
        assert_eq!(out[2] >> 4, 1); // DSM2-11 = sub 1

        pack_multi_dsm_frame(&chs, DsmSubProtocol::Dsmx22, 0, false, false, false, &mut out);
        assert_eq!(out[2] >> 4, 2); // DSMX-22 = sub 2
    }

    #[test]
    fn test_decode_satellite_frame_11bit() {
        let mut frame = [0xFFu8; 16];
        frame[0] = 0; // Fades
        frame[1] = 0x01; // System: 0x01 = 2048 / 11-bit

        // Slot 0: CH0 (Aileron): Channel ID 0, value 1024 (midpoint)
        // 11-bit word: [ID:4 bits][Val:11 bits]
        // ch_id = 0, val = 1024 (0x0400) => word = (0 << 11) | 0x0400 = 0x0400
        frame[2] = 0x04;
        frame[3] = 0x00;

        let mut chs = [0u16; 12];
        let ok = decode_satellite_frame(&frame, true, &mut chs);
        assert!(ok);
        assert!(chs[0] >= 1490 && chs[0] <= 1515, "CH0 us: {}", chs[0]);
    }

    #[cfg(feature = "dsm-fwd-prog")]
    #[test]
    fn test_fwd_prog_engine_lifecycle() {
        let engine = get_config_engine();
        engine.mode = fwd_prog::DsmConfigMode::Disconnected;
        assert_eq!(engine.mode, fwd_prog::DsmConfigMode::Disconnected);

        engine.start();
        assert_eq!(engine.mode, fwd_prog::DsmConfigMode::Connecting);
        assert!(engine.tx_pending_cmd.is_some());

        // Process title frame (sensor_id 0x09, pkt_type 0x02)
        // Title payload slice is &payload[4..16], so 12 bytes max per frame
        let mut title_frame = [0u8; 16];
        title_frame[0] = TELEM_ID_FWD_PROG;
        title_frame[2] = 0x02; // Title packet
        let title_bytes = b"RECEIVER SET";
        title_frame[4..4 + title_bytes.len()].copy_from_slice(title_bytes);
        engine.process_telem_frame(&title_frame);

        assert_eq!(engine.mode, fwd_prog::DsmConfigMode::ForwardProgMenu);
        assert_eq!(&engine.title[..12], b"RECEIVER SET");

        // Send an action
        engine.send_action(1, 42);
        assert_eq!(engine.tx_pending_cmd, Some(fwd_prog::FpCommand::new(&[0x20, 1, 0, 42])));
    }

    #[test]
    fn test_multi_rx_parser_stream() {
        let mut parser = MultiRxParser::new();

        // Feed prefix noise
        assert_eq!(parser.feed_byte(0x00), None);
        assert_eq!(parser.feed_byte(0xAA), None);

        // Feed MULTI header: 'M' (0x4D), 'P' (0x50), Type: 0x04, Len: 16
        assert_eq!(parser.feed_byte(0x4D), None);
        assert_eq!(parser.feed_byte(0x50), None);
        assert_eq!(parser.feed_byte(0x04), None);
        assert_eq!(parser.feed_byte(16), None);

        // Build 16-byte Flight Log payload
        let mut payload = [0u8; 16];
        payload[0] = TELEM_ID_FLIGHT_LOG;
        payload[1] = 0x00;
        payload[2] = 0x00;
        payload[3] = 0x05; // Fades A = 5
        payload[4] = 0x00;
        payload[5] = 0x02; // Fades B = 2
        payload[8] = 0x00;
        payload[9] = 0x01; // Frame Losses = 1
        payload[10] = 0x00;
        payload[11] = 0x00; // Holds = 0
        payload[12] = 0x01;
        payload[13] = 0xF4; // Rx Volts = 500 (5.00V -> 5000 mV)

        let mut res = None;
        for &b in &payload {
            res = parser.feed_byte(b);
        }

        assert_eq!(res, Some((0x04, 16)));
        let mut telem = DsmTelemetry::default();
        decode_flight_log(&payload, &mut telem);
        assert!(telem.connected);
        assert_eq!(telem.fades_a, 5);
        assert_eq!(telem.fades_b, 2);
        assert_eq!(telem.frame_losses, 1);
        assert_eq!(telem.holds, 0);
        assert_eq!(telem.rx_voltage_mv, 5000);
        assert_eq!(telem.rssi_pct, 98);
    }

    #[cfg(feature = "dsm-fwd-prog")]
    #[test]
    fn test_fwd_prog_line_and_value_updates() {
        let engine = get_config_engine();
        engine.start();

        // 1. Version Ack (0x01): rx_version=2, menu_id=10, parent=5, 3 lines
        let mut ack_frame = [0u8; 16];
        ack_frame[0] = TELEM_ID_FWD_PROG;
        ack_frame[2] = 0x01;
        ack_frame[3] = 2; // version
        ack_frame[4] = 0;
        ack_frame[5] = 10; // menu_id
        ack_frame[6] = 0;
        ack_frame[7] = 5; // parent_menu_id
        ack_frame[8] = 3; // line_count
        engine.process_telem_frame(&ack_frame);

        assert_eq!(engine.rx_version, 2);
        assert_eq!(engine.menu_id, 10);
        assert_eq!(engine.parent_menu_id, 5);
        assert_eq!(engine.line_count, 3);
        assert_eq!(engine.tx_pending_cmd, Some(fwd_prog::FpCommand::new(&[0x11, 0, 10])));

        // 2. Menu Line (0x03): slot 0, line_id 1, editable=true, cur_val=50, text="AS3X Gain"
        let mut line_frame = [0u8; 16];
        line_frame[0] = TELEM_ID_FWD_PROG;
        line_frame[2] = 0x03;
        line_frame[3] = 0; // slot
        line_frame[4] = 1; // line_id
        line_frame[5] = 1; // editable
        line_frame[6] = 0;
        line_frame[7] = 50; // cur_val
        let text = b"AS3XGain";
        line_frame[8..8 + text.len()].copy_from_slice(text);
        engine.process_telem_frame(&line_frame);

        assert_eq!(engine.lines[0].id, 1);
        assert!(engine.lines[0].editable);
        assert_eq!(engine.lines[0].cur_val, 50);
        assert_eq!(&engine.lines[0].text[..text.len()], text);

        // 3. Value Update (0x04): line_id 1, min=0, max=100, cur=75, val_text="75%"
        let mut val_frame = [0u8; 16];
        val_frame[0] = TELEM_ID_FWD_PROG;
        val_frame[2] = 0x04;
        val_frame[3] = 1; // line_id
        val_frame[4] = 0;
        val_frame[5] = 0; // min = 0
        val_frame[6] = 0;
        val_frame[7] = 100; // max = 100
        val_frame[8] = 0;
        val_frame[9] = 75; // cur = 75
        let vtext = b"75%";
        val_frame[10..10 + vtext.len()].copy_from_slice(vtext);
        engine.process_telem_frame(&val_frame);

        assert_eq!(engine.lines[0].min_val, 0);
        assert_eq!(engine.lines[0].max_val, 100);
        assert_eq!(engine.lines[0].cur_val, 75);
        assert_eq!(&engine.lines[0].val_text[..vtext.len()], vtext);

        // 4. Back navigation test
        engine.navigate_back();
        assert_eq!(engine.tx_pending_cmd, Some(fwd_prog::FpCommand::new(&[0x11, 0, 5])));
        assert_eq!(engine.line_count, 0);
    }

    #[test]
    fn test_pack_native_dsm_125k_frame() {
        let mut chs = [1500u16; NUM_CHANNELS];
        chs[0] = 988; // min -> 0
        chs[1] = 1500; // center -> ~511
        chs[2] = 2012; // max -> 1023

        let mut out = [0u8; 14];
        pack_native_dsm_frame(&chs, DsmSubProtocol::Dsmx22, 9, true, true, &mut out);

        assert_eq!(out[0], 0x18 | 0x80 | 0x20); // DSMX + bind + range check
        assert_eq!(out[1], 9); // model ID
        // CH0: id=0, val=0
        assert_eq!(u16::from_be_bytes([out[2], out[3]]), 0);
        // CH1: id=1, val~511
        let w1 = u16::from_be_bytes([out[4], out[5]]);
        assert_eq!(w1 >> 10, 1);
        assert!((508..=514).contains(&(w1 & 0x03FF)));
        // CH2: id=2, val=1023
        let w2 = u16::from_be_bytes([out[6], out[7]]);
        assert_eq!(w2 >> 10, 2);
        assert_eq!(w2 & 0x03FF, 1023);

        // DSM2 header without bind/range
        pack_native_dsm_frame(&chs, DsmSubProtocol::Dsm2_22, 3, false, false, &mut out);
        assert_eq!(out[0], 0x10);
        assert_eq!(out[1], 3);
    }

    #[test]
    fn test_decode_spektrum_sensors_full_suite() {
        let mut telem = DsmTelemetry::default();

        // 1. Variometer (0x40): alt = 142.5 m (1425 dm), delta_250ms = +3 (0.3m/0.25s = +120 cm/s)
        let mut vario = [0xFFu8; 16];
        vario[0] = TELEM_ID_VARIO;
        vario[2..4].copy_from_slice(&1425i16.to_be_bytes());
        vario[4..6].copy_from_slice(&3i16.to_be_bytes());
        assert!(decode_spektrum_sensor(&vario, &mut telem));
        assert_eq!(telem.alt_dm, 1425);
        assert_eq!(telem.alt_m, 142);
        assert_eq!(telem.vspeed_cms, 120);
        assert!(telem.has_vspeed);

        // 2. ESC (0x20): RPM=850*10=8500, Volts=1180 (11.80V -> 11800 mV), Temp=452 (45.2 C), Cur=2450 (24.50 A)
        let mut esc = [0xFFu8; 16];
        esc[0] = TELEM_ID_ESC;
        esc[2..4].copy_from_slice(&850u16.to_be_bytes());
        esc[4..6].copy_from_slice(&1180u16.to_be_bytes());
        esc[6..8].copy_from_slice(&452u16.to_be_bytes());
        esc[8..10].copy_from_slice(&2450u16.to_be_bytes());
        assert!(decode_spektrum_sensor(&esc, &mut telem));
        assert_eq!(telem.rpm, 8500);
        assert_eq!(telem.rx_voltage_mv, 11800);
        assert_eq!(telem.temp_c_x10, 452);
        assert_eq!(telem.current_ma, 24500);

        // 3. Smart Battery (0x42): temp=28 C, cur=12500 mA, cap=640 mAh, min_cell=3780 mV
        let mut sb = [0xFFu8; 16];
        sb[0] = TELEM_ID_SMART_BATT;
        sb[3] = 28;
        sb[4..8].copy_from_slice(&12500u32.to_le_bytes());
        sb[8..10].copy_from_slice(&640u16.to_le_bytes());
        sb[10..12].copy_from_slice(&3780u16.to_le_bytes());
        assert!(decode_spektrum_sensor(&sb, &mut telem));
        assert_eq!(telem.temp_c_x10, 280);
        assert_eq!(telem.current_ma, 12500);
        assert_eq!(telem.capacity_mah, 640);
        assert_eq!(telem.cell_min_mv, 3780);

        // 4. RPM/Volts/Temp (0x7E): period=10000 us -> 12000 RPM, volts=510 (5100 mV), temp=68 F (20.0 C = 200)
        let mut rvt = [0xFFu8; 16];
        rvt[0] = TELEM_ID_RPM_VOLT_TEMP;
        rvt[2..4].copy_from_slice(&10_000u16.to_be_bytes());
        rvt[4..6].copy_from_slice(&510u16.to_be_bytes());
        rvt[6..8].copy_from_slice(&68i16.to_be_bytes());
        assert!(decode_spektrum_sensor(&rvt, &mut telem));
        assert_eq!(telem.rpm, 12_000);
        assert_eq!(telem.rx_voltage_mv, 5100);
        assert_eq!(telem.temp_c_x10, 200);
    }

    #[test]
    fn test_dsm_mpm_status_and_18byte_prefix_telemetry() {
        set_enabled(false);
        set_enabled(true);
        crate::uart::mock::clear();

        // 1. MPM 0x01 status packet: flags=0x07, fw=1.3.4.0
        crate::uart::mock::push_rx_bytes(&[b'M', b'P', 0x01, 5, 0x07, 1, 3, 4, 0]);
        poll_telemetry(100);
        let t = get_telemetry();
        assert!(t.has_module_status);
        assert_eq!(t.fw_ver, [1, 3, 4, 0]);

        // 2. 18-byte MPM 0x04 packet (2-byte RSSI/LQI prefix + 16-byte Altitude 0x12 = 95.0 m)
        let mut pkt = [0xFFu8; 22];
        pkt[0] = b'M';
        pkt[1] = b'P';
        pkt[2] = 0x04;
        pkt[3] = 18;
        pkt[4] = 80; // MPM prefix RSSI
        pkt[5] = 0;  // MPM prefix flags
        pkt[6] = TELEM_ID_ALTITUDE;
        pkt[7] = 0x00;
        pkt[8..10].copy_from_slice(&950i16.to_be_bytes());
        crate::uart::mock::push_rx_bytes(&pkt);
        poll_telemetry(200);
        let t2 = get_telemetry();
        assert!(t2.connected);
        assert_eq!(t2.alt_dm, 950);
        assert_eq!(t2.alt_m, 95);
        set_enabled(false);
    }

    #[cfg(feature = "dsm-fwd-prog")]
    #[test]
    fn test_fwd_prog_trailer_rides_on_one_frame() {
        // 0x70 | the real data count, zero-filled to 7 bytes
        assert_eq!(
            fwd_prog_trailer(&fwd_prog::FpCommand::new(&[0x20, 1, 0, 42])),
            [0x74, 0x20, 1, 0, 42, 0, 0]
        );
        assert_eq!(
            fwd_prog_trailer(&fwd_prog::FpCommand::new(&[0x11, 0x12, 0x34])),
            [0x73, 0x11, 0x12, 0x34, 0, 0, 0]
        );
        assert_eq!(
            fwd_prog_trailer(&fwd_prog::FpCommand::new(&[1, 2, 3, 4, 5, 6])),
            [0x76, 1, 2, 3, 4, 5, 6]
        );

        set_enabled(false);
        set_enabled(true);
        set_bind_mode(false);
        crate::uart::mock::clear();
        let engine = get_config_engine();
        *engine = fwd_prog::DsmConfigEngine::new();
        engine.start();

        let chs = [1500u16; NUM_CHANNELS];
        update_link(60_000, &chs, DsmSubProtocol::Dsmx22, 0, false, false);

        // One write: the 27-byte frame and the 7-byte trailer together. The module
        // only takes the trailer as one 27 + 7 byte frame (RXBUFFER_SIZE = 36).
        let tx = crate::uart::mock::take_tx();
        assert_eq!(tx.len(), 1);
        assert_eq!(tx[0].len(), 27 + 7);
        assert_eq!(tx[0][0], 0x55);
        assert_eq!(&tx[0][27..], &[0x71, 0x10, 0, 0, 0, 0, 0]);
        assert!(get_config_engine().tx_pending_cmd.is_none());

        *get_config_engine() = fwd_prog::DsmConfigEngine::new();
        set_enabled(false);
    }

    #[cfg(feature = "dsm-fwd-prog")]
    #[test]
    fn test_fwd_prog_waits_while_module_cannot_take_trailer() {
        let chs = [1500u16; NUM_CHANNELS];
        // (status flags, firmware, command still queued?) the module reports:
        // firmware 1.2 gives up on the handshake, a full buffer holds the command.
        let mut now = 100_000u32;
        for (flags, fw, queued) in [(0x00u8, [1u8, 2, 9, 0], false), (0x80, [1, 3, 4, 0], true)] {
            now += 100_000;
            set_enabled(false);
            set_enabled(true);
            set_bind_mode(false);
            crate::uart::mock::clear();
            crate::uart::mock::push_rx_bytes(&[b'M', b'P', 0x01, 5, flags, fw[0], fw[1], fw[2], fw[3]]);
            poll_telemetry(now - 10);
            let engine = get_config_engine();
            *engine = fwd_prog::DsmConfigEngine::new();
            engine.start();

            update_link(now, &chs, DsmSubProtocol::Dsmx22, 0, false, false);

            // Only the plain 27-byte frame goes out.
            let tx = crate::uart::mock::take_tx();
            assert_eq!(tx.len(), 1);
            assert_eq!(tx[0].len(), 27);
            let engine = get_config_engine();
            assert_eq!(engine.tx_pending_cmd.is_some(), queued);
            let expected_mode = if queued {
                fwd_prog::DsmConfigMode::Connecting
            } else {
                fwd_prog::DsmConfigMode::Unsupported
            };
            assert_eq!(engine.mode, expected_mode);
        }

        // Buffer clears on firmware 1.3: the queued command goes out on the next frame.
        crate::uart::mock::push_rx_bytes(&[b'M', b'P', 0x01, 5, 0x00, 1, 3, 4, 0]);
        poll_telemetry(now + 10);
        update_link(now + 30, &chs, DsmSubProtocol::Dsmx22, 0, false, false);
        let tx = crate::uart::mock::take_tx();
        assert_eq!(tx[0].len(), 27 + 7);
        assert!(get_config_engine().tx_pending_cmd.is_none());

        *get_config_engine() = fwd_prog::DsmConfigEngine::new();
        set_enabled(false);
    }
}
