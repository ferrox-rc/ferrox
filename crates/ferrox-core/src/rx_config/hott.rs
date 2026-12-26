//! Backend 3: Graupner HoTT 8×21 Text-Mode Receiver & Sensor Configuration (`rx-cfg-hott`).
//!
//! Wire protocol verified against `DIY-Multiprotocol-TX-Module/Lua_scripts/Graupner HoTT.lua`
//! and EdgeTX `radio/src/telemetry/hott.cpp:426-450`:
//! - Outbound MPM v1.3+ 1-byte continuous trailer: `0x80 | (sensor_nibble << 4) | key_nibble`
//!   - Sensors (`sensor_nibble` = `0x8..=0xE`): `0=RX`, `1=Vario`, `2=GPS`, `3=Cust`, `4=ESC`, `5=GAM`, `6=EAM`
//!   - Keys (`key_nibble`): `0xF` Idle/Poll, `0xB` Up/Prev, `0xD` Down/Next, `0x9` Enter/Set,
//!     `0x7` Left/Prev-Page, `0xE` Right/Next-Page.
//! - Inbound `0x0E` (`HottTelemetry`, `payload[2] == 0x80`) delivers 19 chunks (`page = 0..=18`)
//!   of 9 ASCII chars each (`19 * 9 = 171` chars -> fills `8 * 21 = 168` display matrix; bit 7 = inverse).

use super::{RxConfigBackend, RxConfigView, RxKey};

const HOTT_TEXT_PAGES: u8 = 19;
const KEY_HOLD_TICKS: u8 = 3; // Hold discrete key code for ~3 ticks (~60-120ms) before returning to 0x0F

const KEY_LEFT_PREV_PAGE: u8 = 0x07;
const KEY_ENTER: u8 = 0x09;
const KEY_UP_PREV: u8 = 0x0B;
const KEY_DOWN_NEXT: u8 = 0x0D;
const KEY_RIGHT_NEXT_PAGE: u8 = 0x0E;
const KEY_IDLE: u8 = 0x0F;

const SENSOR_TITLES: [&str; 7] = [
    "HOTT: RX",
    "HOTT: RX+VARIO",
    "HOTT: RX+GPS",
    "HOTT: RX+CUST",
    "HOTT: RX+ESC",
    "HOTT: RX+GAM",
    "HOTT: RX+EAM",
];

/// Navigation bar mode for 3-button / rotary-only transmitters so users can trigger
/// HoTT `<Page`, `Page>`, and `Sensor` cycling using only `[UP/DN]` + `[OK]` (in addition
/// to direct `PAGE>` / `<PAGE` hardware keys).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum KeyMode {
    /// Normal HoTT cursor: UP=0x0B, DN=0x0D, OK=0x09 (long/page keys send <Page / Page>).
    Cursor,
    /// Page / Sensor bar: UP=<Page (0x07), DN=Page> (0x0E), OK=Cycle Sensor, ESC=Back to Cursor.
    PageAndSensor,
}

pub struct HottTextTool {
    sensor_idx: u8,
    detected_sensors: u8,
    has_text: bool,
    active_key: u8,
    key_ticks: u8,
    key_mode: KeyMode,
    last_rx_ms: u32,
    cells: [[u8; 21]; 8],
}

impl Default for HottTextTool {
    fn default() -> Self {
        Self::new()
    }
}

impl HottTextTool {
    pub const fn new() -> Self {
        Self {
            sensor_idx: 0,
            detected_sensors: 0xFF,
            has_text: false,
            active_key: KEY_IDLE,
            key_ticks: 0,
            key_mode: KeyMode::Cursor,
            last_rx_ms: 0,
            cells: [[b' '; 21]; 8],
        }
    }

    #[inline]
    fn current_tx_byte(&self) -> u8 {
        0x80 | ((self.sensor_idx & 0x07) << 4) | (self.active_key & 0x0F)
    }

    fn push_tx_byte(&self) {
        crate::rf::mpm::set_ext_continuous_byte(self.current_tx_byte());
    }

    fn send_key(&mut self, key_nibble: u8) {
        self.active_key = key_nibble;
        self.key_ticks = KEY_HOLD_TICKS;
        self.push_tx_byte();
    }

    fn clear_grid(&mut self) {
        self.cells = [[b' '; 21]; 8];
    }

    /// Cycle to the next detected HoTT telemetry sensor (`RX -> Vario -> GPS -> Cust -> ESC -> GAM -> EAM`).
    pub fn cycle_sensor(&mut self) {
        for _ in 0..7 {
            self.sensor_idx = (self.sensor_idx + 1) % 7;
            if self.sensor_idx == 0 {
                break;
            }
            if self.detected_sensors != 0xFF {
                let bit = 1u8 << (self.sensor_idx - 1);
                if (self.detected_sensors & bit) != 0 {
                    break;
                }
            } else {
                break;
            }
        }
        self.clear_grid();
        self.send_key(KEY_IDLE);
    }

    /// Ingest a 9-character HoTT text page (`page` in `0..=18`).
    pub fn on_text_page(&mut self, page: u8, sensor_mask: u8, chars: &[u8; 9]) {
        if page >= HOTT_TEXT_PAGES {
            return;
        }
        self.has_text = true;
        self.detected_sensors = sensor_mask;
        let base = (page as usize) * 9;
        for (i, &ch) in chars.iter().enumerate() {
            let linear = base + i;
            if linear < 8 * 21 {
                let row = linear / 21;
                let col = linear % 21;
                let clean = if (ch & 0x7F) < 0x20 { b' ' } else { ch };
                self.cells[row][col] = clean;
            }
        }
    }
}

impl RxConfigBackend for HottTextTool {
    fn open(&mut self, now_ms: u32) {
        self.sensor_idx = 0;
        self.detected_sensors = 0xFF;
        self.has_text = false;
        self.key_mode = KeyMode::Cursor;
        self.last_rx_ms = now_ms;
        self.clear_grid();
        self.active_key = KEY_IDLE;
        self.key_ticks = 0;
        self.push_tx_byte();
    }

    fn close(&mut self) {
        crate::rf::mpm::clear_ext_outbox();
    }

    fn tick(&mut self, _now_ms: u32) {
        if self.key_ticks > 0 {
            self.key_ticks -= 1;
            if self.key_ticks == 0 {
                self.active_key = KEY_IDLE;
                self.push_tx_byte();
            }
        } else {
            self.push_tx_byte();
        }
    }

    fn view(&self) -> RxConfigView<'_> {
        let title = SENSOR_TITLES[(self.sensor_idx as usize).min(6)];
        if !self.has_text {
            RxConfigView::Status {
                title: "GRAUPNER HOTT",
                headline: "Waiting for HoTT RX...",
                detail: "Ensure HoTT RX is bound",
                can_retry: true,
            }
        } else {
            let footer = match self.key_mode {
                KeyMode::Cursor => "[OK] Set [PG] Nav [ESC] Mode",
                KeyMode::PageAndSensor => "[UP/DN] <Pg/Pg> [OK] Sens [ESC] Exit",
            };
            RxConfigView::TextGrid {
                title,
                cells: &self.cells,
                footer,
            }
        }
    }

    fn handle_key(&mut self, key: RxKey, _now_ms: u32) -> bool {
        if !self.has_text {
            if key == RxKey::Ok {
                self.send_key(KEY_IDLE);
                return true;
            }
            return false;
        }

        match self.key_mode {
            KeyMode::Cursor => match key {
                RxKey::Up => {
                    self.send_key(KEY_UP_PREV);
                    true
                }
                RxKey::Down => {
                    self.send_key(KEY_DOWN_NEXT);
                    true
                }
                RxKey::Ok => {
                    self.send_key(KEY_ENTER);
                    true
                }
                RxKey::PagePrev => {
                    self.send_key(KEY_LEFT_PREV_PAGE);
                    true
                }
                RxKey::PageNext => {
                    self.send_key(KEY_RIGHT_NEXT_PAGE);
                    true
                }
                RxKey::Cancel => {
                    // First ESC switches into Page/Sensor mode so 3-button radios can change
                    // HoTT pages or sensors; second ESC exits the HoTT tool cleanly!
                    self.key_mode = KeyMode::PageAndSensor;
                    true
                }
            },
            KeyMode::PageAndSensor => match key {
                RxKey::Up | RxKey::PagePrev => {
                    self.send_key(KEY_LEFT_PREV_PAGE);
                    self.key_mode = KeyMode::Cursor;
                    true
                }
                RxKey::Down | RxKey::PageNext => {
                    self.send_key(KEY_RIGHT_NEXT_PAGE);
                    self.key_mode = KeyMode::Cursor;
                    true
                }
                RxKey::Ok => {
                    self.cycle_sensor();
                    self.key_mode = KeyMode::Cursor;
                    true
                }
                RxKey::Cancel => false, // Allow outer menu to close HoTT tool
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hott_text_grid_assembly_sensor_cycling_and_keys() {
        let mut tool = HottTextTool::new();
        tool.open(0);
        assert_eq!(tool.current_tx_byte(), 0x8F);

        // Page 0 (cols 0..9 of row 0) and Page 2 (cols 18..21 of row 0 + cols 0..6 of row 1)
        tool.on_text_page(0, 0b0000_1001, b"RX FAILSA"); // bit 0 (Vario) + bit 3 (ESC) detected
        let mut p2 = *b"FE >SET  ";
        p2[3] |= 0x80; // '>' highlighted inverse
        tool.on_text_page(2, 0b0000_1001, &p2);

        assert!(tool.has_text);
        assert_eq!(&tool.cells[0][0..9], b"RX FAILSA");
        assert_eq!(tool.cells[1][0], b'>' | 0x80);

        // Cursor Down sends 0x8D, decays back to 0x8F after KEY_HOLD_TICKS
        assert!(tool.handle_key(RxKey::Down, 10));
        assert_eq!(tool.current_tx_byte(), 0x8D);
        for _ in 0..KEY_HOLD_TICKS {
            tool.tick(20);
        }
        assert_eq!(tool.current_tx_byte(), 0x8F);

        // ESC enters Page/Sensor mode -> OK cycles to first detected sensor (Vario = idx 1 -> 0x9F),
        // next cycle skips GPS/Cust and lands on ESC (idx 4 -> 0xCF)!
        assert!(tool.handle_key(RxKey::Cancel, 30));
        assert!(tool.handle_key(RxKey::Ok, 40));
        assert_eq!(tool.sensor_idx, 1);
        assert_eq!(tool.current_tx_byte(), 0x9F);

        tool.cycle_sensor();
        assert_eq!(tool.sensor_idx, 4);
        assert_eq!(tool.current_tx_byte(), 0xCF);
    }
}
