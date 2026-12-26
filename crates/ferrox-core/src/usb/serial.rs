//! USB CDC-ACM Serial communications, telemetry streaming, and model backup CLI.
//!
//! Provides virtual COM port communication with JSON-lines telemetry streaming,
//! portable model/radio backup and restore (`FXM3`/`FXR3`), and interactive serial CLI
//! without third-party crate dependencies.

#![allow(dead_code)]

use crate::backup::{self, MODEL_BACKUP_SIZE, RADIO_BACKUP_SIZE};
use crate::board::BoardProfile;
use crate::rf::afhds2a::TelemetryData;
use crate::storage::{self, NUM_MODELS};

const HEX_CHARS: &[u8; 16] = b"0123456789ABCDEF";

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ResetAction {
    None,
    Reboot(u32),
    Dfu(u32),
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum TxJob {
    None,
    ModelList {
        next_slot: u8,
    },
    Export {
        is_radio: bool,
        slot: u8,
        crc: u16,
        offset: u16,
        total_len: u16,
        header_sent: bool,
    },
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct RxImport {
    active: bool,
    is_radio: bool,
    raw_calib: bool,
    slot: u8,
    pos: u16,
    expected_len: u16,
    failed: bool,
}

impl RxImport {
    const fn idle() -> Self {
        Self {
            active: false,
            is_radio: false,
            raw_calib: false,
            slot: 0,
            pos: 0,
            expected_len: 0,
            failed: false,
        }
    }
}

pub struct SerialHandler {
    rx_queue: [u8; 128],
    rx_head: usize,
    rx_tail: usize,
    tx_queue: [u8; 512],
    tx_head: usize,
    tx_tail: usize,
    cmd_buf: [u8; 80],
    cmd_len: usize,
    last_was_cr: bool,
    stream_enabled: bool,
    reset_action: ResetAction,
    tx_job: TxJob,
    rx_import: RxImport,
}

impl Default for SerialHandler {
    fn default() -> Self {
        Self::new()
    }
}

impl SerialHandler {
    pub const fn new() -> Self {
        Self {
            rx_queue: [0u8; 128],
            rx_head: 0,
            rx_tail: 0,
            tx_queue: [0u8; 512],
            tx_head: 0,
            tx_tail: 0,
            cmd_buf: [0u8; 80],
            cmd_len: 0,
            last_was_cr: false,
            stream_enabled: false,
            reset_action: ResetAction::None,
            tx_job: TxJob::None,
            rx_import: RxImport::idle(),
        }
    }

    pub fn is_streaming(&self) -> bool {
        self.stream_enabled
    }

    pub fn pending_reset(&self) -> ResetAction {
        self.reset_action
    }

    /// Number of free bytes remaining in the RX FIFO (used for USB OUT NAK backpressure).
    pub fn rx_free(&self) -> usize {
        let used = (self.rx_head + self.rx_queue.len() - self.rx_tail) % self.rx_queue.len();
        (self.rx_queue.len() - 1).saturating_sub(used)
    }

    /// Number of free bytes remaining in the TX FIFO (used for chunked streaming).
    pub fn tx_free(&self) -> usize {
        let used = (self.tx_head + self.tx_queue.len() - self.tx_tail) % self.tx_queue.len();
        (self.tx_queue.len() - 1).saturating_sub(used)
    }

    /// Push incoming bytes received from the USB CDC OUT endpoint into the internal RX FIFO.
    pub fn push_rx(&mut self, bytes: &[u8]) {
        for &b in bytes {
            let next = (self.rx_head + 1) % self.rx_queue.len();
            if next != self.rx_tail {
                self.rx_queue[self.rx_head] = b;
                self.rx_head = next;
            }
        }
    }

    /// Queue bytes to transmit over the USB CDC IN endpoint.
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            let next = (self.tx_head + 1) % self.tx_queue.len();
            if next != self.tx_tail {
                self.tx_queue[self.tx_head] = b;
                self.tx_head = next;
            } else {
                break; // TX buffer full, drop excess
            }
        }
    }

    pub fn write_str(&mut self, s: &str) {
        self.write_bytes(s.as_bytes());
    }

    /// Pop up to `dst.len()` bytes from the TX queue to transmit over hardware PMA.
    pub fn pop_tx(&mut self, dst: &mut [u8]) -> usize {
        let mut count = 0;
        while count < dst.len() && self.tx_tail != self.tx_head {
            dst[count] = self.tx_queue[self.tx_tail];
            self.tx_tail = (self.tx_tail + 1) % self.tx_queue.len();
            count += 1;
        }
        count
    }

    pub fn has_pending_tx(&self) -> bool {
        self.tx_head != self.tx_tail
    }

    /// Process queued incoming data from the main loop and pump chunked TX backup jobs.
    pub fn update(
        &mut self,
        now_ms: u32,
        rf_chs: &[u16; crate::mixer::NUM_CHANNELS],
        telem: &TelemetryData,
        battery_mv: u16,
    ) {
        self.pump_tx_job();

        while self.rx_tail != self.rx_head {
            let b = self.rx_queue[self.rx_tail];
            self.rx_tail = (self.rx_tail + 1) % self.rx_queue.len();

            // While actively streaming telemetry, any key press pauses streaming and returns to CLI prompt
            if self.stream_enabled {
                self.stream_enabled = false;
                self.cmd_len = 0;
                self.last_was_cr = false;
                self.write_bytes(crate::board::ActiveBoard::CLI_PAUSE_PROMPT);
                continue;
            }

            // Ctrl-C aborts an in-progress import or TX export cleanly
            if b == 0x03 {
                self.cmd_len = 0;
                self.last_was_cr = false;
                if self.rx_import.active {
                    self.rx_import = RxImport::idle();
                    self.write_bytes(b"ERR ABORTED\r\n");
                    self.write_bytes(crate::board::ActiveBoard::CLI_PROMPT);
                } else if self.tx_job != TxJob::None {
                    self.tx_job = TxJob::None;
                    self.write_bytes(b"\r\n");
                    self.write_bytes(crate::board::ActiveBoard::CLI_PROMPT);
                }
                continue;
            }

            if b == b'\r' || b == b'\n' {
                let is_crlf_second = b == b'\n' && self.last_was_cr;
                self.last_was_cr = b == b'\r';
                if !is_crlf_second {
                    if self.rx_import.active {
                        self.handle_import_line();
                        self.cmd_len = 0;
                    } else {
                        self.write_bytes(b"\r\n");
                        if self.cmd_len > 0 {
                            self.handle_command(now_ms, rf_chs, telem, battery_mv);
                            self.cmd_len = 0;
                        }
                        if !self.stream_enabled
                            && !self.rx_import.active
                            && self.tx_job == TxJob::None
                        {
                            self.write_bytes(crate::board::ActiveBoard::CLI_PROMPT);
                        }
                    }
                }
            } else if !self.rx_import.active && (b == 0x08 || b == 0x7F) {
                self.last_was_cr = false;
                if self.cmd_len > 0 {
                    self.cmd_len -= 1;
                    self.write_bytes(b"\x08 \x08");
                }
            } else if self.cmd_len < self.cmd_buf.len() {
                self.last_was_cr = false;
                self.cmd_buf[self.cmd_len] = b;
                self.cmd_len += 1;
                if !self.rx_import.active {
                    self.write_bytes(&[b]); // Local echo in interactive CLI mode
                }
            } else if self.rx_import.active {
                // Overlong hex line during import marks failure while keeping framing intact
                self.rx_import.failed = true;
            }
        }

        self.pump_tx_job();
    }

    #[inline(never)]
    fn pump_tx_job(&mut self) {
        let mut finish = false;
        match self.tx_job {
            TxJob::None => return,
            TxJob::ModelList { mut next_slot } => {
                let active_idx = storage::get_storage().radio.active_model;
                while (next_slot as usize) < NUM_MODELS && self.tx_free() >= 36 {
                    let idx = next_slot as usize;
                    self.write_slot_tag(idx);
                    self.write_bytes(b":");
                    if next_slot == active_idx {
                        let name = storage::get_storage().active_model.name;
                        self.write_bytes(&name);
                        self.write_bytes(b" [*]\r\n");
                    } else if let Some(name) = storage::peek_model_name(idx) {
                        self.write_bytes(&name);
                        self.write_bytes(b"\r\n");
                    } else {
                        self.write_bytes(b"<empty>\r\n");
                    }
                    next_slot += 1;
                }
                if (next_slot as usize) >= NUM_MODELS {
                    finish = true;
                }
                self.tx_job = TxJob::ModelList { next_slot };
            }
            TxJob::Export {
                is_radio,
                slot,
                crc,
                mut offset,
                total_len,
                mut header_sent,
            } => {
                if !header_sent {
                    if self.tx_free() < 48 {
                        return;
                    }
                    self.write_bytes(if is_radio {
                        b"BEGIN FXR3 00 168 "
                    } else {
                        b"BEGIN FXM3 "
                    });
                    if !is_radio {
                        self.write_dec2(slot + 1);
                        self.write_bytes(b" 768 ");
                    }
                    self.write_hex16(crc);
                    self.write_bytes(b"\r\n");
                    header_sent = true;
                }

                // Emit 32-byte (64 hex char) chunks while TX queue has headroom
                while offset < total_len && self.tx_free() >= 80 {
                    let chunk = ((total_len - offset) as usize).min(32);
                    self.write_bytes(b"D ");
                    let src = unsafe { backup::staging_buf() };
                    for i in 0..chunk {
                        let byte = src[(offset as usize) + i];
                        let pair = [
                            HEX_CHARS[(byte >> 4) as usize],
                            HEX_CHARS[(byte & 0x0F) as usize],
                        ];
                        self.write_bytes(&pair);
                    }
                    self.write_bytes(b"\r\n");
                    offset += chunk as u16;
                }

                if offset >= total_len {
                    finish = true;
                }
                self.tx_job = TxJob::Export {
                    is_radio,
                    slot,
                    crc,
                    offset,
                    total_len,
                    header_sent,
                };
            }
        }
        if finish && self.tx_free() >= 32 {
            self.write_bytes(b"END\r\n");
            self.write_bytes(crate::board::ActiveBoard::CLI_PROMPT);
            self.tx_job = TxJob::None;
        }
    }

    #[inline(never)]
    fn handle_import_line(&mut self) {
        let line = core::str::from_utf8(&self.cmd_buf[..self.cmd_len])
            .unwrap_or("")
            .trim();
        if line.is_empty() {
            return;
        }
        if line.eq_ignore_ascii_case("CANCEL") || line.eq_ignore_ascii_case("ABORT") {
            self.rx_import = RxImport::idle();
            self.write_bytes(b"ERR ABORTED\r\n");
            self.write_bytes(crate::board::ActiveBoard::CLI_PROMPT);
            return;
        }
        if line.len() >= 5 && line.as_bytes()[..5].eq_ignore_ascii_case(b"BEGIN") {
            return;
        }
        if line.eq_ignore_ascii_case("END") {
            let job = self.rx_import;
            self.rx_import = RxImport::idle();
            if job.failed {
                self.write_bytes(b"ERR BAD_HEX\r\n");
            } else if job.pos != job.expected_len {
                self.write_bytes(b"ERR BAD_LEN\r\n");
            } else if job.is_radio {
                let data = unsafe { &backup::staging_buf()[..RADIO_BACKUP_SIZE] };
                match backup::import_radio_config(data, !job.raw_calib) {
                    Ok(crc) => {
                        self.write_bytes(b"OK RADIO CRC=");
                        self.write_hex16(crc);
                        self.write_bytes(b"\r\n");
                    }
                    Err(e) => self.write_backup_err(e),
                }
            } else {
                let data = unsafe { &backup::staging_buf()[..MODEL_BACKUP_SIZE] };
                match backup::import_model_slot(job.slot as usize, data) {
                    Ok((name, crc)) => {
                        self.write_bytes(b"OK ");
                        self.write_slot_tag(job.slot as usize);
                        self.write_bytes(b" ");
                        self.write_bytes(&name);
                        self.write_bytes(b" CRC=");
                        self.write_hex16(crc);
                        self.write_bytes(b"\r\n");
                    }
                    Err(e) => self.write_backup_err(e),
                }
            }
            self.write_bytes(crate::board::ActiveBoard::CLI_PROMPT);
            return;
        }

        if self.rx_import.failed {
            return;
        }

        // Accept either "D <hex>" (export format) or raw "<hex>" lines
        let hex_bytes = if line.len() >= 2
            && (line.as_bytes()[0] == b'D' || line.as_bytes()[0] == b'd')
            && line.as_bytes()[1] == b' '
        {
            &line.as_bytes()[2..]
        } else {
            line.as_bytes()
        };

        let dst = unsafe { backup::staging_buf() };
        let mut hi: Option<u8> = None;
        for &ch in hex_bytes {
            if ch == b' ' || ch == b'\t' {
                continue;
            }
            let Some(nibble) = hex_val(ch) else {
                self.rx_import.failed = true;
                return;
            };
            if let Some(h) = hi.take() {
                if self.rx_import.pos >= self.rx_import.expected_len {
                    self.rx_import.failed = true;
                    return;
                }
                dst[self.rx_import.pos as usize] = (h << 4) | nibble;
                self.rx_import.pos += 1;
            } else {
                hi = Some(nibble);
            }
        }
        if hi.is_some() {
            self.rx_import.failed = true;
        }
    }

    fn write_backup_err(&mut self, err: backup::BackupError) {
        self.write_bytes(b"ERR ");
        self.write_bytes(err.as_str().as_bytes());
        self.write_bytes(b"\r\n");
    }

    fn write_dec2(&mut self, val: u8) {
        let digits = [b'0' + (val / 10) % 10, b'0' + (val % 10)];
        self.write_bytes(&digits);
    }

    fn write_slot_tag(&mut self, slot_idx: usize) {
        self.write_bytes(b"M");
        self.write_dec2((slot_idx + 1) as u8);
    }

    fn write_hex16(&mut self, val: u16) {
        let hex = [
            HEX_CHARS[((val >> 12) & 0x0F) as usize],
            HEX_CHARS[((val >> 8) & 0x0F) as usize],
            HEX_CHARS[((val >> 4) & 0x0F) as usize],
            HEX_CHARS[(val & 0x0F) as usize],
        ];
        self.write_bytes(&hex);
    }

    /// Dispatch interactive CLI command responses.
    fn handle_command(
        &mut self,
        now_ms: u32,
        rf_chs: &[u16; crate::mixer::NUM_CHANNELS],
        telem: &TelemetryData,
        battery_mv: u16,
    ) {
        let cmd_copy = self.cmd_buf;
        let cmd = core::str::from_utf8(&cmd_copy[..self.cmd_len])
            .unwrap_or("")
            .trim();

        if cmd.eq_ignore_ascii_case("help") {
            self.write_bytes(
                b"Commands:\r\n  help      - Show commands\r\n  status    - Firmware & battery info\r\n  channels  - Dump CH1..CH18\r\n  storage   - EEPROM diagnostics\r\n  telem     - Single telemetry frame\r\n  stream    - Continuous telemetry (key stops)\r\n  models    - List model slots (1..20)\r\n  model export|import <1-20>\r\n  radio export|import [raw]\r\n  dfu | reboot\r\n",
            );
        } else if cmd.eq_ignore_ascii_case("models") || cmd.eq_ignore_ascii_case("model list") {
            self.tx_job = TxJob::ModelList { next_slot: 0 };
        } else if let Some(rest) = strip_prefix_ignore_ascii(cmd, "model ") {
            self.handle_model_cmd(rest.trim());
        } else if let Some(rest) = strip_prefix_ignore_ascii(cmd, "radio ") {
            self.handle_radio_cmd(rest.trim());
        } else if cmd.eq_ignore_ascii_case("storage") || cmd.eq_ignore_ascii_case("eeprom") {
            let status = crate::storage::get_eeprom_status();
            self.write_bytes(b"Storage Diagnostics:\r\n");
            if status.detected {
                let bus = match status.bus {
                    2 => "I2C2 (PB10/PB11)",
                    1 => "I2C1 (PB8/PB9)",
                    _ => "Unknown I2C",
                };
                self.write_bytes(b"  Detected: YES\r\n  Bus:      ");
                self.write_bytes(bus.as_bytes());
                self.write_bytes(b"\r\n  Address:  0x");
                let hex = [
                    HEX_CHARS[(status.addr >> 4) as usize],
                    HEX_CHARS[(status.addr & 0x0F) as usize],
                ];
                self.write_bytes(&hex);
                self.write_bytes(b"\r\n  Read:     ");
                self.write_bytes(if status.read_ok {
                    b"OK\r\n"
                } else {
                    b"FAIL\r\n"
                });
                self.write_bytes(b"  Write:    ");
                self.write_bytes(if status.write_err {
                    b"FAIL\r\n"
                } else if status.write_ok {
                    b"OK\r\n"
                } else {
                    b"OK (READY)\r\n"
                });
            } else {
                self.write_bytes(b"  Detected: NO (No external I2C EEPROM found)\r\n");
            }
        } else if cmd.eq_ignore_ascii_case("status") {
            self.write_bytes(crate::board::ActiveBoard::STATUS_BANNER);
            if crate::crsf::is_enabled() {
                self.write_bytes(crate::board::ActiveBoard::CRSF_UART_STATUS);
            } else {
                self.write_bytes(b"Protocol: AFHDS 2A (A7105 SPI active)\r\n");
            }
            self.send_telemetry_line(rf_chs, telem, battery_mv);
        } else if cmd.eq_ignore_ascii_case("channels") {
            let mut cbuf = [0u8; 128];
            let mut pos = 0;
            macro_rules! append_ch {
                ($bytes:expr) => {
                    let s = $bytes;
                    if pos + s.len() <= cbuf.len() {
                        cbuf[pos..pos + s.len()].copy_from_slice(s);
                        pos += s.len();
                    }
                };
            }
            append_ch!(b"{\"ch\":[");
            for (i, &ch) in rf_chs.iter().enumerate() {
                if i > 0 {
                    append_ch!(b",");
                }
                let mut num = [b'0'; 4];
                num[0] = b'0' + ((ch / 1000) % 10) as u8;
                num[1] = b'0' + ((ch / 100) % 10) as u8;
                num[2] = b'0' + ((ch / 10) % 10) as u8;
                num[3] = b'0' + (ch % 10) as u8;
                append_ch!(&num);
            }
            append_ch!(b"]}\r\n");
            self.write_bytes(&cbuf[..pos]);
        } else if cmd.eq_ignore_ascii_case("telem") {
            self.send_telemetry_line(rf_chs, telem, battery_mv);
        } else if cmd.eq_ignore_ascii_case("stream")
            || cmd.eq_ignore_ascii_case("telem on")
            || cmd.eq_ignore_ascii_case("telem stream")
        {
            self.stream_enabled = true;
            self.write_bytes(b"[Streaming telemetry @ 10Hz. Press any key to stop.]\r\n");
        } else if cmd.eq_ignore_ascii_case("telem off") {
            self.stream_enabled = false;
            self.write_bytes(b"Telemetry streaming disabled\r\n");
        } else if cmd.eq_ignore_ascii_case("dfu")
            || cmd.eq_ignore_ascii_case("reboot bootloader")
            || cmd.eq_ignore_ascii_case("reboot-bootloader")
        {
            self.write_bytes(b"Rebooting to STM32 DFU bootloader...\r\n");
            self.reset_action = ResetAction::Dfu(now_ms.wrapping_add(200));
        } else if cmd.eq_ignore_ascii_case("reboot") {
            self.write_bytes(b"Rebooting...\r\n");
            self.reset_action = ResetAction::Reboot(now_ms.wrapping_add(200));
        } else if !cmd.is_empty() {
            self.write_bytes(b"Unknown command. Type 'help'\r\n");
        }
    }

    #[inline(never)]
    fn handle_model_cmd(&mut self, sub: &str) {
        if let Some(arg) = strip_prefix_ignore_ascii(sub, "export ") {
            let Some(slot_idx) = parse_slot_1based(arg.trim()) else {
                self.write_backup_err(backup::BackupError::InvalidSlot);
                return;
            };
            let staging = unsafe { backup::staging_buf() };
            match backup::export_model_slot(slot_idx, staging) {
                Ok(crc) => {
                    self.tx_job = TxJob::Export {
                        is_radio: false,
                        slot: slot_idx as u8,
                        crc,
                        offset: 0,
                        total_len: MODEL_BACKUP_SIZE as u16,
                        header_sent: false,
                    };
                }
                Err(e) => self.write_backup_err(e),
            }
        } else if let Some(arg) = strip_prefix_ignore_ascii(sub, "import ") {
            let Some(slot_idx) = parse_slot_1based(arg.trim()) else {
                self.write_backup_err(backup::BackupError::InvalidSlot);
                return;
            };
            if backup::is_armed() {
                self.write_backup_err(backup::BackupError::Armed);
                return;
            }
            self.rx_import = RxImport {
                active: true,
                is_radio: false,
                raw_calib: false,
                slot: slot_idx as u8,
                pos: 0,
                expected_len: MODEL_BACKUP_SIZE as u16,
                failed: false,
            };
            self.write_bytes(b"READY FXM3 ");
            self.write_dec2((slot_idx + 1) as u8);
            self.write_bytes(b" 768\r\n");
        } else {
            self.write_bytes(b"Usage: model list | model export <1-20> | model import <1-20>\r\n");
        }
    }

    #[inline(never)]
    fn handle_radio_cmd(&mut self, sub: &str) {
        if sub.eq_ignore_ascii_case("export") {
            let mut tmp = [0u8; RADIO_BACKUP_SIZE];
            let crc = backup::export_radio_config(&mut tmp);
            unsafe {
                backup::staging_buf()[..RADIO_BACKUP_SIZE].copy_from_slice(&tmp);
            }
            self.tx_job = TxJob::Export {
                is_radio: true,
                slot: 0,
                crc,
                offset: 0,
                total_len: RADIO_BACKUP_SIZE as u16,
                header_sent: false,
            };
        } else if sub.eq_ignore_ascii_case("import") || sub.eq_ignore_ascii_case("import raw") {
            if backup::is_armed() {
                self.write_backup_err(backup::BackupError::Armed);
                return;
            }
            let is_raw = sub.eq_ignore_ascii_case("import raw");
            self.rx_import = RxImport {
                active: true,
                is_radio: true,
                raw_calib: is_raw,
                slot: 0,
                pos: 0,
                expected_len: RADIO_BACKUP_SIZE as u16,
                failed: false,
            };
            self.write_bytes(b"READY FXR3 00 168\r\n");
        } else {
            self.write_bytes(b"Usage: radio export | radio import [raw]\r\n");
        }
    }

    /// Stream a single formatted JSON telemetry line over USB CDC.
    pub fn send_telemetry_line(
        &mut self,
        rf_chs: &[u16; crate::mixer::NUM_CHANNELS],
        telem: &TelemetryData,
        battery_mv: u16,
    ) {
        let mut buf = [0u8; 320];
        let mut pos = 0;

        append_bytes(&mut buf, &mut pos, b"{\"vbat\":");
        append_volt(&mut buf, &mut pos, battery_mv);
        append_bytes(&mut buf, &mut pos, b",\"rssi\":");
        append_u32(&mut buf, &mut pos, telem.rssi as u32);
        append_bytes(&mut buf, &mut pos, b",\"rx_v\":");
        append_volt(&mut buf, &mut pos, telem.rx_voltage_mv);
        append_bytes(&mut buf, &mut pos, b",\"tx\":");
        append_u32(&mut buf, &mut pos, telem.packets_sent);
        append_bytes(&mut buf, &mut pos, b",\"rx\":");
        append_u32(&mut buf, &mut pos, telem.packets_received);
        append_bytes(&mut buf, &mut pos, b",\"err\":");
        append_u32(
            &mut buf,
            &mut pos,
            telem.packets_sent.saturating_sub(telem.packets_received),
        );
        if crate::crsf::is_enabled() {
            let crsf = crate::crsf::get_telemetry();
            append_bytes(&mut buf, &mut pos, b",\"crsf\":{\"conn\":");
            append_bytes(
                &mut buf,
                &mut pos,
                if crsf.connected { b"true" } else { b"false" },
            );
            append_bytes(&mut buf, &mut pos, b",\"lq\":");
            append_u32(&mut buf, &mut pos, crsf.uplink_link_quality as u32);
            append_bytes(&mut buf, &mut pos, b",\"rssi\":");
            append_i32(&mut buf, &mut pos, crsf.uplink_rssi_1 as i32);
            append_bytes(&mut buf, &mut pos, b",\"snr\":");
            append_i32(&mut buf, &mut pos, crsf.uplink_snr as i32);
            append_bytes(&mut buf, &mut pos, b",\"pwr_mw\":");
            append_u32(&mut buf, &mut pos, crsf.tx_power_mw as u32);
            append_bytes(&mut buf, &mut pos, b",\"rf_mode\":");
            append_u32(&mut buf, &mut pos, crsf.rf_mode as u32);
            append_bytes(&mut buf, &mut pos, b"}");
        }
        append_bytes(&mut buf, &mut pos, b",\"ch\":[");
        for (i, &ch) in rf_chs.iter().enumerate() {
            if i > 0 {
                append_bytes(&mut buf, &mut pos, b",");
            }
            append_u32(&mut buf, &mut pos, ch as u32);
        }
        append_bytes(&mut buf, &mut pos, b"]}\r\n");

        self.write_bytes(&buf[..pos]);
    }
}

fn strip_prefix_ignore_ascii<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
    {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn parse_slot_1based(s: &str) -> Option<usize> {
    if s.is_empty() || s.len() > 2 {
        return None;
    }
    let mut val = 0usize;
    for &b in s.as_bytes() {
        if !b.is_ascii_digit() {
            return None;
        }
        val = val * 10 + (b - b'0') as usize;
    }
    if (1..=NUM_MODELS).contains(&val) {
        Some(val - 1)
    } else {
        None
    }
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn append_bytes(buf: &mut [u8], pos: &mut usize, bytes: &[u8]) {
    let p = *pos;
    if p + bytes.len() <= buf.len() {
        buf[p..p + bytes.len()].copy_from_slice(bytes);
        *pos += bytes.len();
    }
}

fn append_u32(buf: &mut [u8], pos: &mut usize, mut val: u32) {
    if val == 0 {
        append_bytes(buf, pos, b"0");
        return;
    }
    let mut temp = [0u8; 10];
    let mut len = 0;
    while val > 0 {
        temp[len] = b'0' + (val % 10) as u8;
        val /= 10;
        len += 1;
    }
    for i in (0..len).rev() {
        append_bytes(buf, pos, &[temp[i]]);
    }
}

fn append_i32(buf: &mut [u8], pos: &mut usize, val: i32) {
    if val < 0 {
        append_bytes(buf, pos, b"-");
        append_u32(buf, pos, val.unsigned_abs());
    } else {
        append_u32(buf, pos, val as u32);
    }
}

fn append_volt(buf: &mut [u8], pos: &mut usize, mv: u16) {
    let v = (mv / 1000) as u32;
    let rem = mv % 1000;
    append_u32(buf, pos, v);
    let frac = [
        b'.',
        b'0' + ((rem / 100) % 10) as u8,
        b'0' + ((rem / 10) % 10) as u8,
    ];
    append_bytes(buf, pos, &frac);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drain_tx(sh: &mut SerialHandler) -> std::vec::Vec<u8> {
        let mut out = std::vec::Vec::new();
        let mut chunk = [0u8; 64];
        loop {
            let n = sh.pop_tx(&mut chunk);
            if n == 0 {
                break;
            }
            out.extend_from_slice(&chunk[..n]);
        }
        out
    }

    fn run_cli_steps(
        sh: &mut SerialHandler,
        input: &[u8],
    ) -> std::string::String {
        let chs = [1500u16; crate::mixer::NUM_CHANNELS];
        let telem = TelemetryData::new();
        let mut out = std::vec::Vec::new();
        let mut off = 0;
        while off < input.len() {
            let take = sh.rx_free().min(input.len() - off);
            if take > 0 {
                sh.push_rx(&input[off..off + take]);
                off += take;
            }
            sh.update(0, &chs, &telem, 7400);
            out.extend_from_slice(&drain_tx(sh));
        }
        for _ in 0..64 {
            sh.update(0, &chs, &telem, 7400);
            let chunk = drain_tx(sh);
            if chunk.is_empty() && sh.tx_job == TxJob::None {
                break;
            }
            out.extend_from_slice(&chunk);
        }
        std::string::String::from_utf8_lossy(&out).into_owned()
    }

    #[test]
    fn test_append_i32_min() {
        let mut buf = [0u8; 32];
        let mut pos = 0;
        append_i32(&mut buf, &mut pos, i32::MIN);
        assert_eq!(&buf[..pos], b"-2147483648");
    }

    #[test]
    fn test_append_volt_two_digits() {
        let mut buf = [0u8; 32];
        let mut pos = 0;
        append_volt(&mut buf, &mut pos, 12340);
        append_bytes(&mut buf, &mut pos, b" ");
        append_volt(&mut buf, &mut pos, 4150);
        assert_eq!(&buf[..pos], b"12.34 4.15");
    }

    #[test]
    fn test_cli_model_export_and_import_roundtrip() {
        let _guard = backup::TEST_LOCK.lock().unwrap();
        backup::set_armed(false);
        let storage = storage::get_storage();
        storage.init_default();
        storage.radio.active_model = 0;
        storage.active_model.name = *b"DLG 1500  ";
        storage.active_model.failsafe_thr = 1020;

        let mut sh = SerialHandler::new();

        // 1. Stream model list across polls without TX truncation
        let list_out = run_cli_steps(&mut sh, b"models\r\n");
        assert!(list_out.contains("M01:DLG 1500   [*]"), "list={list_out}");
        assert!(list_out.contains("M20:<empty>"), "list={list_out}");
        assert!(list_out.contains("END\r\n"), "list={list_out}");

        // 2. Export active model 1 into FXM3 hex lines
        let exp_out = run_cli_steps(&mut sh, b"model export 1\r\n");
        assert!(exp_out.contains("BEGIN FXM3 01 768 "), "exp={exp_out}");
        assert!(exp_out.contains("END\r\n"), "exp={exp_out}");

        // Extract BEGIN..END block
        let begin_idx = exp_out.find("BEGIN FXM3").expect("BEGIN line");
        let end_idx = exp_out.find("END\r\n").expect("END line") + 5;
        let payload_block = &exp_out[begin_idx..end_idx];

        // Mutate active model before importing back
        storage.active_model.name = *b"WIPED     ";
        storage.active_model.failsafe_thr = 1500;
        let _ = backup::take_active_model_reloaded();

        // 3. Import exported block back into slot 1
        let mut import_cmd = std::string::String::from("model import 1\r\n");
        import_cmd.push_str(payload_block);
        let imp_out = run_cli_steps(&mut sh, import_cmd.as_bytes());
        assert!(imp_out.contains("READY FXM3 01 768\r\n"), "imp={imp_out}");
        assert!(imp_out.contains("OK M01 DLG 1500   CRC="), "imp={imp_out}");
        assert_eq!(&storage.active_model.name, b"DLG 1500  ");
        assert_eq!(storage.active_model.failsafe_thr, 1020);
        assert!(backup::take_active_model_reloaded());
    }

    #[test]
    fn test_cli_radio_export_import_and_error_handling() {
        let _guard = backup::TEST_LOCK.lock().unwrap();
        backup::set_armed(false);
        let storage = storage::get_storage();
        storage.init_default();
        storage.radio.lcd_contrast = 42;
        storage.radio.sticks[0].min = 300;
        storage.radio.usb_mode = 2;

        let mut sh = SerialHandler::new();
        let exp_out = run_cli_steps(&mut sh, b"radio export\r\n");
        assert!(exp_out.contains("BEGIN FXR3 00 168 "), "exp={exp_out}");
        let begin_idx = exp_out.find("BEGIN FXR3").expect("BEGIN line");
        let end_idx = exp_out.find("END\r\n").expect("END line") + 5;
        let payload_block = &exp_out[begin_idx..end_idx];

        // Change contrast & stick calib, then safe-import (preserves local stick calib)
        storage.radio.lcd_contrast = 25;
        storage.radio.sticks[0].min = 500;
        let mut import_cmd = std::string::String::from("radio import\r\n");
        import_cmd.push_str(payload_block);
        let imp_out = run_cli_steps(&mut sh, import_cmd.as_bytes());
        assert!(imp_out.contains("OK RADIO CRC="), "imp={imp_out}");
        assert_eq!(storage.radio.lcd_contrast, 42);
        assert_eq!(storage.radio.sticks[0].min, 500);

        // Corrupt hex is rejected without touching storage
        let bad_out = run_cli_steps(&mut sh, b"model import 2\r\nD ZZZZ\r\nEND\r\n");
        assert!(bad_out.contains("ERR BAD_HEX\r\n"), "bad={bad_out}");
    }
}
