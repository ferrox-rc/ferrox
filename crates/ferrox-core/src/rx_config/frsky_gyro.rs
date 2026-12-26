//! Backend 2: FrSky S6R/S8R & SRx / Archer Plus Stabilizer & 6-Axis Calibration Suite (`rx-cfg-frsky-gyro`).
//!
//! Wire protocol verified against EdgeTX `FrSky_Gyro_Suite` (`FrSky_S8R_S6R/setup.lua`,
//! `calibrate.lua`, `SRx_plus/common.lua`, `setupV3.lua`, `calibrateV3.lua`):
//! - S.Port `app_id = 0x0C30`, TX `phys_id = 0x17`, RX `phys_id = 0x1A` (accepts any `prim == 0x32`
//!   with `app_id == 0x0C30` per `SRx_plus/common.lua:20`).
//! - Auto-probes register `0xFE` (`PRODUCT_TYPE_ADDRESS`):
//!   - Responds -> **SRx / Archer Plus** profile (`SR8+`, `SR10+`, `SR12+`, `SR6 Mini`, etc.;
//!     24-bit packed registers `0xA5..0xB8` with read-modify-write sub-byte preservation,
//!     `0x80` ±20% offset bias, `0xB2` 6-axis calibration register).
//!   - Times out -> probes `0x9C` -> **Classic S6R / S8R** profile (1-byte registers `0x80..0xAA`,
//!     `0x6C` ±20% offset bias, `0x9D` 6-axis calibration register, inverted direction encoding `255=Normal, 0=Inv`).
//! - Includes live `X/Y/Z` (`0x9E/0x9F/0xA0`) 6-position accelerometer calibration wizard.

use super::sport;
use super::{CalibPose, ParamAction, ParamRow, RxConfigBackend, RxConfigView, RxKey};
use crate::ui::format::{ascii_as_str, format_fixed, SignMode};

pub const SPORT_PHYS_TX: u8 = 0x17;
pub const SPORT_PRIM_READ: u8 = 0x30;
pub const SPORT_PRIM_WRITE: u8 = 0x31;
pub const SPORT_PRIM_REPLY: u8 = 0x32;
pub const GYRO_APP_ID: u16 = 0x0C30;

const TIMEOUT_MS: u32 = 650;
const MAX_FIELD_RETRIES: u8 = 3;
const MAX_CACHED_REGS: usize = 24;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GyroFamily {
    S6rS8r,
    ArcherPlusSrx,
}

impl GyroFamily {
    pub const fn name(self) -> &'static str {
        match self {
            Self::S6rS8r => "S6R / S8R",
            Self::ArcherPlusSrx => "SRx / Archer+",
        }
    }
}

#[derive(Copy, Clone)]
enum FieldKind {
    Section,
    Combo {
        labels: &'static [&'static str],
        codes: &'static [u8],
    },
    Value {
        min: i16,
        max: i16,
        bias: u8,
        suffix: &'static str,
    },
    Button {
        action_label: &'static str,
        write_val: u8,
    },
}

#[derive(Copy, Clone)]
struct GyroFieldSpec {
    label: &'static str,
    reg_id: u8,
    /// `1..=3` = sub-byte D1..D3 inside 24-bit register word (`1` for all S6R/S8R registers).
    byte_slot: u8,
    kind: FieldKind,
}

const OFF_ON_LABELS: &[&str] = &["OFF", "ON"];
const OFF_ON_CODES: &[u8] = &[0, 1];
const WING_LABELS: &[&str] = &["Normal", "Delta", "V-Tail"];
const WING_CODES: &[u8] = &[0, 1, 2];
const MOUNT_LABELS: &[&str] = &["Horiz", "Horiz Rev", "Vert", "Vert Rev"];
const MOUNT_CODES: &[u8] = &[0, 1, 2, 3];
const MODE_LABELS: &[&str] = &["Full", "Quick"];
const MODE_CODES: &[u8] = &[0, 1];
const CH_STAB_LABELS: &[&str] = &["Stab", "AUX"];
const CH_STAB_CODES: &[u8] = &[0, 1];
const DIR_LABELS: &[&str] = &["Normal", "Invert"];
const SXR_DIR_CODES: &[u8] = &[255, 0];
const SRX_DIR_CODES: &[u8] = &[0, 255];

static SXR_FIELDS: &[GyroFieldSpec] = &[
    GyroFieldSpec {
        label: "Gyro Enable:",
        reg_id: 0x9C,
        byte_slot: 1,
        kind: FieldKind::Combo {
            labels: OFF_ON_LABELS,
            codes: OFF_ON_CODES,
        },
    },
    GyroFieldSpec {
        label: "Wing Type:",
        reg_id: 0x80,
        byte_slot: 1,
        kind: FieldKind::Combo {
            labels: WING_LABELS,
            codes: WING_CODES,
        },
    },
    GyroFieldSpec {
        label: "Mounting:",
        reg_id: 0x81,
        byte_slot: 1,
        kind: FieldKind::Combo {
            labels: MOUNT_LABELS,
            codes: MOUNT_CODES,
        },
    },
    GyroFieldSpec {
        label: "Stab Mode:",
        reg_id: 0xAA,
        byte_slot: 1,
        kind: FieldKind::Combo {
            labels: MODE_LABELS,
            codes: MODE_CODES,
        },
    },
    GyroFieldSpec {
        label: "CH5 (AIL2):",
        reg_id: 0xA8,
        byte_slot: 1,
        kind: FieldKind::Combo {
            labels: CH_STAB_LABELS,
            codes: CH_STAB_CODES,
        },
    },
    GyroFieldSpec {
        label: "CH6 (ELE2):",
        reg_id: 0xA9,
        byte_slot: 1,
        kind: FieldKind::Combo {
            labels: CH_STAB_LABELS,
            codes: CH_STAB_CODES,
        },
    },
    GyroFieldSpec {
        label: "-- DIRECTIONS --",
        reg_id: 0,
        byte_slot: 0,
        kind: FieldKind::Section,
    },
    GyroFieldSpec {
        label: "Dir AIL:",
        reg_id: 0x82,
        byte_slot: 1,
        kind: FieldKind::Combo {
            labels: DIR_LABELS,
            codes: SXR_DIR_CODES,
        },
    },
    GyroFieldSpec {
        label: "Dir ELE:",
        reg_id: 0x83,
        byte_slot: 1,
        kind: FieldKind::Combo {
            labels: DIR_LABELS,
            codes: SXR_DIR_CODES,
        },
    },
    GyroFieldSpec {
        label: "Dir RUD:",
        reg_id: 0x84,
        byte_slot: 1,
        kind: FieldKind::Combo {
            labels: DIR_LABELS,
            codes: SXR_DIR_CODES,
        },
    },
    GyroFieldSpec {
        label: "Dir AIL2:",
        reg_id: 0x9A,
        byte_slot: 1,
        kind: FieldKind::Combo {
            labels: DIR_LABELS,
            codes: SXR_DIR_CODES,
        },
    },
    GyroFieldSpec {
        label: "Dir ELE2:",
        reg_id: 0x9B,
        byte_slot: 1,
        kind: FieldKind::Combo {
            labels: DIR_LABELS,
            codes: SXR_DIR_CODES,
        },
    },
    GyroFieldSpec {
        label: "-- MAIN GAINS --",
        reg_id: 0,
        byte_slot: 0,
        kind: FieldKind::Section,
    },
    GyroFieldSpec {
        label: "Gain AIL:",
        reg_id: 0x85,
        byte_slot: 1,
        kind: FieldKind::Value {
            min: 0,
            max: 200,
            bias: 0,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "Gain ELE:",
        reg_id: 0x86,
        byte_slot: 1,
        kind: FieldKind::Value {
            min: 0,
            max: 200,
            bias: 0,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "Gain RUD:",
        reg_id: 0x87,
        byte_slot: 1,
        kind: FieldKind::Value {
            min: 0,
            max: 200,
            bias: 0,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "-- AUTO LEVEL --",
        reg_id: 0,
        byte_slot: 0,
        kind: FieldKind::Section,
    },
    GyroFieldSpec {
        label: "Lvl AIL:",
        reg_id: 0x88,
        byte_slot: 1,
        kind: FieldKind::Value {
            min: 0,
            max: 200,
            bias: 0,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "Lvl ELE:",
        reg_id: 0x89,
        byte_slot: 1,
        kind: FieldKind::Value {
            min: 0,
            max: 200,
            bias: 0,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "Ofs AIL:",
        reg_id: 0x91,
        byte_slot: 1,
        kind: FieldKind::Value {
            min: -20,
            max: 20,
            bias: 0x6C,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "Ofs ELE:",
        reg_id: 0x92,
        byte_slot: 1,
        kind: FieldKind::Value {
            min: -20,
            max: 20,
            bias: 0x6C,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "-- HOVER & KNIFE --",
        reg_id: 0,
        byte_slot: 0,
        kind: FieldKind::Section,
    },
    GyroFieldSpec {
        label: "Hvr ELE:",
        reg_id: 0x8C,
        byte_slot: 1,
        kind: FieldKind::Value {
            min: 0,
            max: 200,
            bias: 0,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "Hvr RUD:",
        reg_id: 0x8D,
        byte_slot: 1,
        kind: FieldKind::Value {
            min: 0,
            max: 200,
            bias: 0,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "Knf AIL:",
        reg_id: 0x8E,
        byte_slot: 1,
        kind: FieldKind::Value {
            min: 0,
            max: 200,
            bias: 0,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "Knf RUD:",
        reg_id: 0x90,
        byte_slot: 1,
        kind: FieldKind::Value {
            min: 0,
            max: 200,
            bias: 0,
            suffix: "%",
        },
    },
];

static SRX_FIELDS: &[GyroFieldSpec] = &[
    GyroFieldSpec {
        label: "Gyro Enable:",
        reg_id: 0xA5,
        byte_slot: 1,
        kind: FieldKind::Combo {
            labels: OFF_ON_LABELS,
            codes: OFF_ON_CODES,
        },
    },
    GyroFieldSpec {
        label: "Stab Mode:",
        reg_id: 0xA6,
        byte_slot: 1,
        kind: FieldKind::Combo {
            labels: MODE_LABELS,
            codes: MODE_CODES,
        },
    },
    GyroFieldSpec {
        label: "Wing Type:",
        reg_id: 0xA6,
        byte_slot: 2,
        kind: FieldKind::Combo {
            labels: WING_LABELS,
            codes: WING_CODES,
        },
    },
    GyroFieldSpec {
        label: "Mounting:",
        reg_id: 0xA6,
        byte_slot: 3,
        kind: FieldKind::Combo {
            labels: MOUNT_LABELS,
            codes: MOUNT_CODES,
        },
    },
    GyroFieldSpec {
        label: "CH1 (AIL1):",
        reg_id: 0xA7,
        byte_slot: 1,
        kind: FieldKind::Combo {
            labels: CH_STAB_LABELS,
            codes: CH_STAB_CODES,
        },
    },
    GyroFieldSpec {
        label: "CH2 (ELE1):",
        reg_id: 0xA7,
        byte_slot: 2,
        kind: FieldKind::Combo {
            labels: CH_STAB_LABELS,
            codes: CH_STAB_CODES,
        },
    },
    GyroFieldSpec {
        label: "CH4 (RUD):",
        reg_id: 0xA7,
        byte_slot: 3,
        kind: FieldKind::Combo {
            labels: CH_STAB_LABELS,
            codes: CH_STAB_CODES,
        },
    },
    GyroFieldSpec {
        label: "CH5 (AIL2):",
        reg_id: 0xA8,
        byte_slot: 1,
        kind: FieldKind::Combo {
            labels: CH_STAB_LABELS,
            codes: CH_STAB_CODES,
        },
    },
    GyroFieldSpec {
        label: "CH6 (ELE2):",
        reg_id: 0xA8,
        byte_slot: 2,
        kind: FieldKind::Combo {
            labels: CH_STAB_LABELS,
            codes: CH_STAB_CODES,
        },
    },
    GyroFieldSpec {
        label: "-- DIRECTIONS --",
        reg_id: 0,
        byte_slot: 0,
        kind: FieldKind::Section,
    },
    GyroFieldSpec {
        label: "Dir AIL1:",
        reg_id: 0xA9,
        byte_slot: 1,
        kind: FieldKind::Combo {
            labels: DIR_LABELS,
            codes: SRX_DIR_CODES,
        },
    },
    GyroFieldSpec {
        label: "Dir ELE1:",
        reg_id: 0xA9,
        byte_slot: 2,
        kind: FieldKind::Combo {
            labels: DIR_LABELS,
            codes: SRX_DIR_CODES,
        },
    },
    GyroFieldSpec {
        label: "Dir RUD:",
        reg_id: 0xA9,
        byte_slot: 3,
        kind: FieldKind::Combo {
            labels: DIR_LABELS,
            codes: SRX_DIR_CODES,
        },
    },
    GyroFieldSpec {
        label: "Dir AIL2:",
        reg_id: 0xAA,
        byte_slot: 1,
        kind: FieldKind::Combo {
            labels: DIR_LABELS,
            codes: SRX_DIR_CODES,
        },
    },
    GyroFieldSpec {
        label: "Dir ELE2:",
        reg_id: 0xAA,
        byte_slot: 2,
        kind: FieldKind::Combo {
            labels: DIR_LABELS,
            codes: SRX_DIR_CODES,
        },
    },
    GyroFieldSpec {
        label: "-- MAIN GAINS --",
        reg_id: 0,
        byte_slot: 0,
        kind: FieldKind::Section,
    },
    GyroFieldSpec {
        label: "Gain AIL:",
        reg_id: 0xAB,
        byte_slot: 1,
        kind: FieldKind::Value {
            min: 0,
            max: 200,
            bias: 0,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "Gain ELE:",
        reg_id: 0xAB,
        byte_slot: 2,
        kind: FieldKind::Value {
            min: 0,
            max: 200,
            bias: 0,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "Gain RUD:",
        reg_id: 0xAB,
        byte_slot: 3,
        kind: FieldKind::Value {
            min: 0,
            max: 200,
            bias: 0,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "Roll Deg:",
        reg_id: 0xB3,
        byte_slot: 1,
        kind: FieldKind::Value {
            min: 0,
            max: 80,
            bias: 0,
            suffix: "d",
        },
    },
    GyroFieldSpec {
        label: "Pitch Deg:",
        reg_id: 0xB3,
        byte_slot: 2,
        kind: FieldKind::Value {
            min: 0,
            max: 80,
            bias: 0,
            suffix: "d",
        },
    },
    GyroFieldSpec {
        label: "-- AUTO LEVEL --",
        reg_id: 0,
        byte_slot: 0,
        kind: FieldKind::Section,
    },
    GyroFieldSpec {
        label: "Lvl AIL:",
        reg_id: 0xAC,
        byte_slot: 1,
        kind: FieldKind::Value {
            min: 0,
            max: 200,
            bias: 0,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "Lvl ELE:",
        reg_id: 0xAC,
        byte_slot: 2,
        kind: FieldKind::Value {
            min: 0,
            max: 200,
            bias: 0,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "Ofs AIL:",
        reg_id: 0xAF,
        byte_slot: 1,
        kind: FieldKind::Value {
            min: -20,
            max: 20,
            bias: 0x80,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "Ofs ELE:",
        reg_id: 0xAF,
        byte_slot: 2,
        kind: FieldKind::Value {
            min: -20,
            max: 20,
            bias: 0x80,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "-- HOVER & KNIFE --",
        reg_id: 0,
        byte_slot: 0,
        kind: FieldKind::Section,
    },
    GyroFieldSpec {
        label: "Hvr ELE:",
        reg_id: 0xAD,
        byte_slot: 2,
        kind: FieldKind::Value {
            min: 0,
            max: 200,
            bias: 0,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "Hvr RUD:",
        reg_id: 0xAD,
        byte_slot: 3,
        kind: FieldKind::Value {
            min: 0,
            max: 200,
            bias: 0,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "Knf AIL:",
        reg_id: 0xAE,
        byte_slot: 1,
        kind: FieldKind::Value {
            min: 0,
            max: 200,
            bias: 0,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "Knf RUD:",
        reg_id: 0xAE,
        byte_slot: 3,
        kind: FieldKind::Value {
            min: 0,
            max: 200,
            bias: 0,
            suffix: "%",
        },
    },
    GyroFieldSpec {
        label: "Factory Reset:",
        reg_id: 0xA5,
        byte_slot: 3,
        kind: FieldKind::Button {
            action_label: "[Reset]",
            write_val: 0x81,
        },
    },
];

const CALIB_TARGETS: [[i16; 3]; 6] = [
    [0, 0, 100],  // 1: Flat (Label UP)
    [0, 0, -100], // 2: Inverted (Label DOWN)
    [100, 0, 0],  // 3: Left wing down
    [-100, 0, 0], // 4: Right wing down
    [0, -100, 0], // 5: Nose UP
    [0, 100, 0],  // 6: Nose DOWN
];

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Mode {
    DetectingSrx,
    DetectingSxr,
    LoadingFields,
    ParamsReady,
    Timeout,
    CalibIdle,
    CalibWriting,
    CalibWaitConfirm,
}

#[derive(Copy, Clone)]
struct RegEntry {
    reg_id: u8,
    valid: bool,
    word24: u32,
}

pub struct FrskyGyroTool {
    family: GyroFamily,
    mode: Mode,
    product_id: u8,
    pending_reg: u8,
    waiting_reply: bool,
    tries: u8,
    deadline_ms: u32,
    scan_idx: u8,
    dirty_write_reg: Option<u8>,
    calib_step: u8,
    calib_axis_poll: u8,
    xyz_pct: [i16; 3],
    has_live_xyz: bool,
    regs: [RegEntry; MAX_CACHED_REGS],
    reg_count: u8,
}

impl Default for FrskyGyroTool {
    fn default() -> Self {
        Self::new()
    }
}

impl FrskyGyroTool {
    pub const fn new() -> Self {
        Self {
            family: GyroFamily::ArcherPlusSrx,
            mode: Mode::DetectingSrx,
            product_id: 0,
            pending_reg: 0xFE,
            waiting_reply: false,
            tries: 0,
            deadline_ms: 0,
            scan_idx: 0,
            dirty_write_reg: None,
            calib_step: 0,
            calib_axis_poll: 0,
            xyz_pct: [0; 3],
            has_live_xyz: false,
            regs: [RegEntry {
                reg_id: 0,
                valid: false,
                word24: 0,
            }; MAX_CACHED_REGS],
            reg_count: 0,
        }
    }

    fn fields(&self) -> &'static [GyroFieldSpec] {
        match self.family {
            GyroFamily::S6rS8r => SXR_FIELDS,
            GyroFamily::ArcherPlusSrx => SRX_FIELDS,
        }
    }

    fn calib_reg(&self) -> u8 {
        match self.family {
            GyroFamily::S6rS8r => 0x9D,
            GyroFamily::ArcherPlusSrx => 0xB2,
        }
    }

    fn clear_cache(&mut self) {
        self.reg_count = 0;
        self.scan_idx = 0;
        self.dirty_write_reg = None;
    }

    fn set_reg_word(&mut self, reg_id: u8, word24: u32) {
        let cnt = self.reg_count as usize;
        for entry in &mut self.regs[..cnt] {
            if entry.reg_id == reg_id {
                entry.word24 = word24 & 0x00FF_FFFF;
                entry.valid = true;
                return;
            }
        }
        if cnt < MAX_CACHED_REGS {
            self.regs[cnt] = RegEntry {
                reg_id,
                valid: true,
                word24: word24 & 0x00FF_FFFF,
            };
            self.reg_count += 1;
        }
    }

    fn get_reg_word(&self, reg_id: u8) -> Option<u32> {
        let cnt = self.reg_count as usize;
        for entry in &self.regs[..cnt] {
            if entry.reg_id == reg_id && entry.valid {
                return Some(entry.word24);
            }
        }
        None
    }

    fn get_field_byte(&self, spec: &GyroFieldSpec) -> Option<u8> {
        let word = self.get_reg_word(spec.reg_id)?;
        let shift = (spec.byte_slot.saturating_sub(1) as u32) * 8;
        Some(((word >> shift) & 0xFF) as u8)
    }

    fn set_field_byte(&mut self, spec: &GyroFieldSpec, byte_val: u8) {
        let cur_word = self.get_reg_word(spec.reg_id).unwrap_or(0);
        let shift = (spec.byte_slot.saturating_sub(1) as u32) * 8;
        let mask = !(0xFFu32 << shift);
        let next_word = (cur_word & mask) | ((byte_val as u32) << shift);
        self.set_reg_word(spec.reg_id, next_word);
        self.dirty_write_reg = Some(spec.reg_id);
    }

    fn send_read(&mut self, reg_id: u8, now_ms: u32) -> bool {
        if sport::push_frame(SPORT_PHYS_TX, SPORT_PRIM_READ, GYRO_APP_ID, reg_id as u32) {
            self.pending_reg = reg_id;
            self.waiting_reply = true;
            self.deadline_ms = now_ms.wrapping_add(TIMEOUT_MS);
            true
        } else {
            false
        }
    }

    fn send_write(&mut self, reg_id: u8, word24: u32, now_ms: u32) -> bool {
        let val = ((word24 & 0x00FF_FFFF) << 8) | (reg_id as u32);
        if sport::push_frame(SPORT_PHYS_TX, SPORT_PRIM_WRITE, GYRO_APP_ID, val) {
            self.pending_reg = reg_id;
            self.waiting_reply = true;
            self.deadline_ms = now_ms.wrapping_add(TIMEOUT_MS);
            true
        } else {
            false
        }
    }

    fn next_unloaded_reg(&self) -> Option<u8> {
        for spec in self.fields() {
            if spec.reg_id != 0 && self.get_reg_word(spec.reg_id).is_none() {
                return Some(spec.reg_id);
            }
        }
        None
    }

    fn start_probe(&mut self, now_ms: u32) {
        sport::clear();
        self.clear_cache();
        self.mode = Mode::DetectingSrx;
        self.tries = 1;
        self.waiting_reply = false;
        let _ = self.send_read(0xFE, now_ms);
    }

    fn switch_family_manual(&mut self, family: GyroFamily, now_ms: u32) {
        self.family = family;
        self.clear_cache();
        self.mode = Mode::LoadingFields;
        self.tries = 0;
        self.waiting_reply = false;
        if let Some(reg) = self.next_unloaded_reg() {
            let _ = self.send_read(reg, now_ms);
        }
    }

    fn decode_axis_pct(word24: u32) -> i16 {
        // S6R/S8R packs big-endian 16-bit signed gravity x1000 (~1000 = 100%) in D1/D2 (`calibrate.lua:91-95`)
        let b1 = (word24 & 0xFF) as u16;
        let b2 = ((word24 >> 8) & 0xFF) as u16;
        let raw_i16 = ((b1 << 8) | b2) as i16;
        (raw_i16 / 10).clamp(-100, 100)
    }

    fn title_str(&self) -> &'static str {
        match (self.family, self.product_id) {
            (GyroFamily::ArcherPlusSrx, 64) => "ARCHER+ SR10+",
            (GyroFamily::ArcherPlusSrx, 68) => "ARCHER+ SR8+",
            (GyroFamily::ArcherPlusSrx, 76) => "ARCHER+ SR12+",
            (GyroFamily::ArcherPlusSrx, 79 | 80) => "ARCHER+ SR6 MINI",
            (GyroFamily::ArcherPlusSrx, _) => "FRSKY SRx / ARCHER+",
            (GyroFamily::S6rS8r, _) => "FRSKY S6R / S8R",
        }
    }
}

/// Top 2 synthetic rows above `fields()`:
/// - Row 0: `Profile:` `SRx / Archer+` or `S6R / S8R` (click to switch manually)
/// - Row 1: `[6-Axis Calibration]` `>` (opens interactive 6-position wizard)
const SYNTH_HEADER_ROWS: usize = 2;

impl RxConfigBackend for FrskyGyroTool {
    fn open(&mut self, now_ms: u32) {
        self.start_probe(now_ms);
    }

    fn close(&mut self) {
        sport::clear();
        crate::rf::mpm::clear_ext_outbox();
    }

    fn tick(&mut self, now_ms: u32) {
        // 1. Process any arrived S.Port 0x32 reply
        if let Some(reply) = sport::pop_reply() {
            if reply.prim == SPORT_PRIM_REPLY && reply.app_id == GYRO_APP_ID {
                let reg_id = (reply.value & 0xFF) as u8;
                let word24 = reply.value >> 8;

                match self.mode {
                    Mode::DetectingSrx if reg_id == 0xFE => {
                        self.family = GyroFamily::ArcherPlusSrx;
                        self.product_id = ((word24 >> 8) & 0xFF) as u8;
                        self.waiting_reply = false;
                        self.tries = 0;
                        self.mode = Mode::LoadingFields;
                    }
                    Mode::DetectingSxr if reg_id == 0x9C => {
                        self.family = GyroFamily::S6rS8r;
                        self.set_reg_word(0x9C, word24);
                        self.waiting_reply = false;
                        self.tries = 0;
                        self.mode = Mode::LoadingFields;
                    }
                    Mode::LoadingFields | Mode::ParamsReady => {
                        self.set_reg_word(reg_id, word24);
                        self.waiting_reply = false;
                        self.tries = 0;
                    }
                    Mode::CalibIdle => {
                        if (0x9E..=0xA0).contains(&reg_id) {
                            let axis = (reg_id - 0x9E) as usize;
                            self.xyz_pct[axis] = Self::decode_axis_pct(word24);
                            self.has_live_xyz = true;
                            self.waiting_reply = false;
                        }
                    }
                    Mode::CalibWaitConfirm if reg_id == self.calib_reg() => {
                        self.waiting_reply = false;
                        self.calib_step = (self.calib_step + 1).min(6);
                        self.mode = Mode::CalibIdle;
                    }
                    _ => {}
                }
            }
        }

        // 2. Priority write flush when user commits a parameter edit
        if matches!(self.mode, Mode::ParamsReady | Mode::LoadingFields) && !self.waiting_reply {
            if let Some(reg) = self.dirty_write_reg {
                let word = self.get_reg_word(reg).unwrap_or(0);
                if self.send_write(reg, word, now_ms) {
                    self.dirty_write_reg = None;
                    return;
                }
            }
        }

        // 3. Handle timeouts & step next requests
        if self.waiting_reply {
            if now_ms.wrapping_sub(self.deadline_ms) >= 0x8000_0000 {
                return;
            }
            self.waiting_reply = false;
            match self.mode {
                Mode::DetectingSrx => {
                    if self.tries < 2 {
                        self.tries += 1;
                        let _ = self.send_read(0xFE, now_ms);
                    } else {
                        self.mode = Mode::DetectingSxr;
                        self.tries = 1;
                        let _ = self.send_read(0x9C, now_ms);
                    }
                    return;
                }
                Mode::DetectingSxr => {
                    if self.tries < 2 {
                        self.tries += 1;
                        let _ = self.send_read(0x9C, now_ms);
                    } else {
                        self.mode = Mode::Timeout;
                    }
                    return;
                }
                Mode::LoadingFields => {
                    if self.tries < MAX_FIELD_RETRIES {
                        self.tries += 1;
                        let _ = self.send_read(self.pending_reg, now_ms);
                        return;
                    } else {
                        // Mark unresponsive optional register as 0 so remaining fields finish loading
                        self.set_reg_word(self.pending_reg, 0);
                        self.tries = 0;
                    }
                }
                Mode::CalibWaitConfirm => {
                    let creg = self.calib_reg();
                    let _ = self.send_read(creg, now_ms);
                    return;
                }
                _ => {}
            }
        }

        // 4. Issue next background poll when idle
        match self.mode {
            Mode::LoadingFields => {
                if let Some(reg) = self.next_unloaded_reg() {
                    let _ = self.send_read(reg, now_ms);
                } else {
                    self.mode = Mode::ParamsReady;
                }
            }
            Mode::CalibWriting => {
                let creg = self.calib_reg();
                if self.send_write(creg, self.calib_step as u32, now_ms) {
                    self.mode = Mode::CalibWaitConfirm;
                    if self.family == GyroFamily::ArcherPlusSrx {
                        // SRx+ confirms step completion upon subsequent read of 0xB2 (`calibrateV3.lua:82`)
                        self.waiting_reply = false;
                        let _ = self.send_read(creg, now_ms);
                    }
                }
            }
            Mode::CalibIdle if self.calib_step < 6 && self.family == GyroFamily::S6rS8r => {
                let reg = 0x9E + (self.calib_axis_poll % 3);
                self.calib_axis_poll = (self.calib_axis_poll + 1) % 3;
                let _ = self.send_read(reg, now_ms);
            }
            _ => {}
        }
    }

    fn view(&self) -> RxConfigView<'_> {
        match self.mode {
            Mode::DetectingSrx | Mode::DetectingSxr => RxConfigView::Status {
                title: "FRSKY GYRO SUITE",
                headline: "Detecting Gyro RX...",
                detail: "Probing SRx+ / S6R / S8R",
                can_retry: false,
            },
            Mode::LoadingFields => RxConfigView::Status {
                title: self.title_str(),
                headline: "Reading Gyro Params...",
                detail: "Loading S.Port registers",
                can_retry: false,
            },
            Mode::Timeout => RxConfigView::Status {
                title: "FRSKY GYRO SUITE",
                headline: "No Gyro RX Found",
                detail: "[OK] Retry  [PG] Force SxR",
                can_retry: true,
            },
            Mode::ParamsReady => RxConfigView::ParamList {
                title: self.title_str(),
                count: SYNTH_HEADER_ROWS + self.fields().len(),
            },
            Mode::CalibIdle | Mode::CalibWriting | Mode::CalibWaitConfirm => {
                let step = self.calib_step.min(6);
                let pose = CalibPose::from_step(step);
                let target = CALIB_TARGETS[(step as usize).min(5)];
                RxConfigView::CalibWizard {
                    title: self.title_str(),
                    step,
                    pose,
                    xyz_pct: self.xyz_pct,
                    target_pct: target,
                    has_live_xyz: self.has_live_xyz && self.family == GyroFamily::S6rS8r,
                    busy: matches!(self.mode, Mode::CalibWriting | Mode::CalibWaitConfirm),
                }
            }
        }
    }

    fn param_row<'a>(&'a self, idx: usize, val_buf: &'a mut [u8; 20]) -> ParamRow<'a> {
        if idx == 0 {
            return ParamRow {
                label: "RX Family:",
                value: self.family.name(),
                is_section: false,
                editable: false,
            };
        }
        if idx == 1 {
            return ParamRow {
                label: "[6-Axis Calib]",
                value: ">",
                is_section: false,
                editable: false,
            };
        }
        let f_idx = idx - SYNTH_HEADER_ROWS;
        let fields = self.fields();
        if f_idx >= fields.len() {
            return ParamRow::EMPTY;
        }
        let spec = &fields[f_idx];
        match spec.kind {
            FieldKind::Section => ParamRow {
                label: spec.label,
                value: "",
                is_section: true,
                editable: false,
            },
            FieldKind::Button { action_label, .. } => ParamRow {
                label: spec.label,
                value: action_label,
                is_section: false,
                editable: false,
            },
            FieldKind::Combo { labels, codes } => {
                let val_str = if let Some(raw) = self.get_field_byte(spec) {
                    if let Some(pos) = codes.iter().position(|&c| c == raw) {
                        labels[pos]
                    } else {
                        "?"
                    }
                } else {
                    "--"
                };
                ParamRow {
                    label: spec.label,
                    value: val_str,
                    is_section: false,
                    editable: true,
                }
            }
            FieldKind::Value {
                min,
                max,
                bias,
                suffix,
            } => {
                let val_str = if let Some(raw) = self.get_field_byte(spec) {
                    let signed = ((raw as i16) - (bias as i16)).clamp(min, max);
                    let s = format_fixed(
                        signed as i32,
                        0,
                        0,
                        false,
                        SignMode::None,
                        suffix,
                        val_buf,
                    );
                    let n = s.len();
                    ascii_as_str(&val_buf[..n])
                } else {
                    "--"
                };
                ParamRow {
                    label: spec.label,
                    value: val_str,
                    is_section: false,
                    editable: true,
                }
            }
        }
    }

    fn param_activate(&mut self, idx: usize, now_ms: u32) -> ParamAction {
        if self.mode == Mode::Timeout {
            self.start_probe(now_ms);
            return ParamAction::Handled;
        }
        if idx == 0 {
            let next = match self.family {
                GyroFamily::ArcherPlusSrx => GyroFamily::S6rS8r,
                GyroFamily::S6rS8r => GyroFamily::ArcherPlusSrx,
            };
            self.switch_family_manual(next, now_ms);
            return ParamAction::Handled;
        }
        if idx == 1 {
            self.calib_step = 0;
            self.has_live_xyz = false;
            self.xyz_pct = [0; 3];
            self.waiting_reply = false;
            self.mode = Mode::CalibIdle;
            return ParamAction::Handled;
        }

        let f_idx = idx - SYNTH_HEADER_ROWS;
        let fields = self.fields();
        if f_idx >= fields.len() {
            return ParamAction::Handled;
        }
        let spec = fields[f_idx];
        match spec.kind {
            FieldKind::Section => ParamAction::Handled,
            FieldKind::Button { write_val, .. } => {
                self.set_field_byte(&spec, write_val);
                ParamAction::Handled
            }
            FieldKind::Combo { codes, .. } if codes.len() == 2 => {
                let cur = self.get_field_byte(&spec).unwrap_or(codes[0]);
                let next = if cur == codes[0] { codes[1] } else { codes[0] };
                self.set_field_byte(&spec, next);
                ParamAction::Handled
            }
            FieldKind::Combo { .. } | FieldKind::Value { .. } => ParamAction::EnterEdit,
        }
    }

    fn param_step(&mut self, idx: usize, dir: i8, _now_ms: u32) {
        if idx < SYNTH_HEADER_ROWS {
            return;
        }
        let f_idx = idx - SYNTH_HEADER_ROWS;
        let fields = self.fields();
        if f_idx >= fields.len() {
            return;
        }
        let spec = fields[f_idx];
        match spec.kind {
            FieldKind::Combo { codes, .. } if !codes.is_empty() => {
                let cur = self.get_field_byte(&spec).unwrap_or(codes[0]);
                let pos = codes.iter().position(|&c| c == cur).unwrap_or(0);
                let n = codes.len();
                let next_pos = if dir > 0 { (pos + 1) % n } else { (pos + n - 1) % n };
                self.set_field_byte(&spec, codes[next_pos]);
            }
            FieldKind::Value { min, max, bias, .. } => {
                let cur_raw = self.get_field_byte(&spec).unwrap_or(bias);
                let cur = ((cur_raw as i16) - (bias as i16)).clamp(min, max);
                let next = (cur + (dir as i16)).clamp(min, max);
                let next_raw = (next + (bias as i16)).clamp(0, 255) as u8;
                self.set_field_byte(&spec, next_raw);
            }
            _ => {}
        }
    }

    fn param_commit(&mut self, idx: usize, now_ms: u32) {
        if idx >= SYNTH_HEADER_ROWS {
            self.tick(now_ms);
        }
    }

    fn handle_key(&mut self, key: RxKey, now_ms: u32) -> bool {
        if self.mode == Mode::Timeout && key == RxKey::PageNext {
            self.switch_family_manual(GyroFamily::S6rS8r, now_ms);
            return true;
        }
        if matches!(
            self.mode,
            Mode::CalibIdle | Mode::CalibWriting | Mode::CalibWaitConfirm
        ) {
            match key {
                RxKey::Cancel => {
                    self.waiting_reply = false;
                    self.mode = Mode::ParamsReady;
                    return true;
                }
                RxKey::Ok if self.mode == Mode::CalibIdle => {
                    if self.calib_step >= 6 {
                        self.mode = Mode::ParamsReady;
                    } else {
                        self.waiting_reply = false;
                        self.mode = Mode::CalibWriting;
                        self.tick(now_ms);
                    }
                    return true;
                }
                _ => return true,
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_srx_plus_autodetect_subbyte_rmw_and_6axis_calib() {
        crate::rf::mpm::clear_ext_outbox();
        sport::clear();

        let mut tool = FrskyGyroTool::new();
        tool.open(100);

        // 1. Open probes 0xFE (PRODUCT_TYPE_ADDRESS)
        let (tx, n) = sport::take_mock_tx();
        assert_eq!(n, 1);
        assert_eq!(tx[0].prim, SPORT_PRIM_READ);
        assert_eq!(tx[0].app_id, GYRO_APP_ID);
        assert_eq!(tx[0].value, 0xFE);

        // Reply with SR10+ (D1=family 1, D2=id 64)
        crate::rf::mpm::clear_ext_outbox();
        sport::record_rx_reply(0x1A, 0x32, GYRO_APP_ID, (64u32 << 16) | (1u32 << 8) | 0xFE);
        tool.tick(120);
        assert_eq!(tool.family, GyroFamily::ArcherPlusSrx);
        assert_eq!(tool.title_str(), "ARCHER+ SR10+");

        // Pre-populate SRx+ 24-bit registers so we enter ParamsReady directly
        // 0xA6: D1=StabMode(0=Full), D2=Wing(1=Delta), D3=Mount(2=Vert)
        tool.set_reg_word(0xA6, (2 << 16) | (1 << 8));
        for spec in SRX_FIELDS {
            if spec.reg_id != 0 && tool.get_reg_word(spec.reg_id).is_none() {
                tool.set_reg_word(spec.reg_id, 0x0080_8080);
            }
        }
        tool.waiting_reply = false;
        tool.mode = Mode::ParamsReady;

        // Modify Wing Type (idx = SYNTH_HEADER_ROWS + 2 = 4, reg 0xA6 slot 2): Delta(1) -> V-Tail(2)
        // Verify D1 (0) and D3 (2) are preserved intact in the 24-bit RMW write!
        crate::rf::mpm::clear_ext_outbox();
        let _ = sport::take_mock_tx();
        tool.param_step(SYNTH_HEADER_ROWS + 2, 1, 200);
        tool.param_commit(SYNTH_HEADER_ROWS + 2, 200);
        let (tx, n) = sport::take_mock_tx();
        assert_eq!(n, 1);
        assert_eq!(tx[0].prim, SPORT_PRIM_WRITE);
        assert_eq!(tx[0].value, (2 << 24) | (2 << 16) | 0xA6);

        // Enter 6-Axis Calibration Wizard (row 1) and step through pose 0 -> 1 via 0xB2
        tool.waiting_reply = false;
        let _ = tool.param_activate(1, 300);
        assert!(matches!(tool.view(), RxConfigView::CalibWizard { step: 0, .. }));
        crate::rf::mpm::clear_ext_outbox();
        let _ = sport::take_mock_tx();
        assert!(tool.handle_key(RxKey::Ok, 310));
        let (tx, n) = sport::take_mock_tx();
        assert!(n >= 1);
        assert_eq!(tx[0].prim, SPORT_PRIM_WRITE);
        assert_eq!(tx[0].value, 0xB2); // step 0 << 8 | 0xB2
        sport::record_rx_reply(0x1A, 0x32, GYRO_APP_ID, 0xB2);
        tool.tick(330);
        assert_eq!(tool.calib_step, 1);
    }

    #[test]
    fn test_s6r_s8r_fallback_and_signed_offset_bias() {
        crate::rf::mpm::clear_ext_outbox();
        sport::clear();

        let mut tool = FrskyGyroTool::new();
        tool.switch_family_manual(GyroFamily::S6rS8r, 0);
        for spec in SXR_FIELDS {
            if spec.reg_id != 0 {
                tool.set_reg_word(spec.reg_id, 0x6C);
            }
        }
        tool.waiting_reply = false;
        tool.mode = Mode::ParamsReady;

        // S6R/S8R Auto-Level Offset AIL (0x91, bias 0x6C): raw 0x6C == 0%, stepping -5 -> raw 0x67 (-5%)
        let ofs_idx = SYNTH_HEADER_ROWS
            + SXR_FIELDS
                .iter()
                .position(|f| f.reg_id == 0x91)
                .unwrap();
        let mut buf = [0u8; 20];
        assert_eq!(tool.param_row(ofs_idx, &mut buf).value, "0%");
        for _ in 0..5 {
            tool.param_step(ofs_idx, -1, 50);
        }
        assert_eq!(tool.param_row(ofs_idx, &mut buf).value, "-5%");
        assert_eq!(tool.get_reg_word(0x91), Some(0x67));
    }
}
