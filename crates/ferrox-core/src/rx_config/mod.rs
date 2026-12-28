//! Unified `no_std`, zero-heap Receiver Configuration Framework (#65).
//!
//! Replaces SD-card Lua receiver scripts with a single `RxConfigBackend` trait,
//! union-SRAM `ActiveRxTool` enum dispatch, and four shared monochrome views
//! (`Status`, `ParamList`, `TextGrid`, `CalibWizard`) rendered by one menu screen.

#[cfg(any(feature = "rx-cfg-access", test))]
pub mod access_mpm;
#[cfg(any(feature = "rx-cfg-frsky-gyro", test))]
pub mod frsky_gyro;
#[cfg(any(feature = "rx-cfg-hott", test))]
pub mod hott;
#[cfg(any(feature = "rx-cfg-futaba-sbus2", test))]
pub mod futaba_sbus2;
pub mod sport;

use crate::board::{ActiveBoard, BoardProfile};
#[cfg(any(feature = "rf-mpm", feature = "rf-cc2500"))]
use crate::board::RfProtocol;
use crate::storage::ModelConfig;

/// Direct navigation/action keys passed to `TextGrid` and `CalibWizard` views.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RxKey {
    Up,
    Down,
    Ok,
    Cancel,
    PageNext,
    PagePrev,
}

/// 6-position accelerometer calibration orientations (`FrskyGyroTool`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CalibPose {
    LabelUp,
    LabelDown,
    LeftDown,
    RightDown,
    NoseUp,
    NoseDown,
}

impl CalibPose {
    pub const fn from_step(step: u8) -> Self {
        match step {
            0 => Self::LabelUp,
            1 => Self::LabelDown,
            2 => Self::LeftDown,
            3 => Self::RightDown,
            4 => Self::NoseUp,
            _ => Self::NoseDown,
        }
    }

    pub const fn instruction(self) -> &'static str {
        match self {
            Self::LabelUp => "1/6: FLAT (LABEL UP)",
            Self::LabelDown => "2/6: INVERT (LBL DOWN)",
            Self::LeftDown => "3/6: LEFT WING DOWN",
            Self::RightDown => "4/6: RIGHT WING DOWN",
            Self::NoseUp => "5/6: NOSE UP (VERT)",
            Self::NoseDown => "6/6: NOSE DOWN (VERT)",
        }
    }
}

/// Single rendered row descriptor returned by [`RxConfigBackend::param_row`].
#[derive(Copy, Clone, Debug)]
pub struct ParamRow<'a> {
    pub label: &'a str,
    pub value: &'a str,
    pub is_section: bool,
    pub editable: bool,
}

impl<'a> ParamRow<'a> {
    pub const EMPTY: Self = Self {
        label: "",
        value: "",
        is_section: false,
        editable: false,
    };
}

/// Result of pressing `[OK]` on a `ParamList` row.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ParamAction {
    /// Nothing / handled immediately in-place (e.g., toggled a boolean or triggered a command).
    Handled,
    /// Enter inline `[value]` edit mode so `[UP/DN]` call `param_step(idx, ±1)`.
    EnterEdit,
}

/// Shared declarative UI view projected by any [`RxConfigBackend`].
pub enum RxConfigView<'a> {
    Status {
        title: &'static str,
        headline: &'static str,
        detail: &'a str,
        can_retry: bool,
    },
    ParamList {
        title: &'a str,
        count: usize,
    },
    TextGrid {
        title: &'a str,
        cells: &'a [[u8; 21]; 8],
        footer: &'static str,
    },
    CalibWizard {
        title: &'static str,
        step: u8, // 0..6 (6 = Completed)
        pose: CalibPose,
        xyz_pct: [i16; 3],
        target_pct: [i16; 3],
        has_live_xyz: bool,
        busy: bool,
    },
}

/// Zero-heap contract implemented by each receiver configuration protocol backend.
pub trait RxConfigBackend {
    fn open(&mut self, now_ms: u32);
    fn close(&mut self);
    fn tick(&mut self, now_ms: u32);
    fn view(&self) -> RxConfigView<'_>;

    fn param_row<'a>(&'a self, _idx: usize, _val_buf: &'a mut [u8; 20]) -> ParamRow<'a> {
        ParamRow::EMPTY
    }

    fn param_step(&mut self, _idx: usize, _dir: i8, _now_ms: u32) {}

    fn param_commit(&mut self, _idx: usize, _now_ms: u32) {}

    fn param_activate(&mut self, _idx: usize, _now_ms: u32) -> ParamAction {
        ParamAction::Handled
    }

    /// Return `true` if the backend consumed the key (e.g., exiting a sub-wizard back to `ParamList`
    /// instead of closing the entire `RxConfig` menu screen).
    fn handle_key(&mut self, _key: RxKey, _now_ms: u32) -> bool {
        false
    }
}

/// Selectable receiver config tools based on compiled Cargo features + active model protocol.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RxToolKind {
    #[cfg(any(feature = "rx-cfg-access", test))]
    AccessMpm,
    #[cfg(any(feature = "rx-cfg-frsky-gyro", test))]
    FrskyGyro,
    #[cfg(any(feature = "rx-cfg-hott", test))]
    HottText,
    #[cfg(any(feature = "rx-cfg-futaba-sbus2", test))]
    FutabaSbus2,
}

impl RxToolKind {
    pub const fn menu_label(self) -> &'static str {
        match self {
            #[cfg(any(feature = "rx-cfg-access", test))]
            Self::AccessMpm => "[ACCESS RX Opts]",
            #[cfg(any(feature = "rx-cfg-frsky-gyro", test))]
            Self::FrskyGyro => "[FrSky Gyro Suite]",
            #[cfg(any(feature = "rx-cfg-hott", test))]
            Self::HottText => "[HoTT RX Menu]",
            #[cfg(any(feature = "rx-cfg-futaba-sbus2", test))]
            Self::FutabaSbus2 => "[Futaba S.BUS2]",
        }
    }
}

/// Return up to 2 applicable receiver config tools for `model` (e.g., `FrSkyA` offers both
/// `[ACCESS RX Opts]` and `[FrSky Gyro Suite]`; `FrSkyX`/`FrSkyX2` offers `[FrSky Gyro Suite]`;
/// `HoTT` offers `[HoTT RX Menu]`).
pub fn available_tools_for_model(model: &ModelConfig) -> ([Option<RxToolKind>; 2], usize) {
    let mut out = [None, None];
    let mut n = 0usize;
    let proto = ActiveBoard::resolve_protocol(model.rf_protocol);

    let wire_id: Option<u8> = match proto {
        #[cfg(feature = "rf-mpm")]
        RfProtocol::Mpm => {
            Some(crate::rf::mpm::MpmProtocol::from_u8(model.rx_serial_proto).mpm_proto_id())
        }
        #[cfg(feature = "rf-cc2500")]
        RfProtocol::Cc2500 => {
            Some(crate::rf::cc2500::Cc2500Protocol::from_u8(model.rx_serial_proto).mpm_proto_id())
        }
        _ => None,
    };

    if let Some(wid) = wire_id {
        #[cfg(any(feature = "rx-cfg-access", test))]
        if wid == crate::rf::mpm::MPM_PROTO_FRSKY_A && n < 2 {
            out[n] = Some(RxToolKind::AccessMpm);
            n += 1;
        }
        #[cfg(any(feature = "rx-cfg-frsky-gyro", test))]
        if matches!(
            wid,
            crate::rf::mpm::MPM_PROTO_FRSKY_X
                | crate::rf::mpm::MPM_PROTO_FRSKY_X2
                | crate::rf::mpm::MPM_PROTO_FRSKY_A
        ) && n < 2
        {
            out[n] = Some(RxToolKind::FrskyGyro);
            n += 1;
        }
        #[cfg(any(feature = "rx-cfg-hott", test))]
        if wid == crate::rf::mpm::MPM_PROTO_HOTT && n < 2 {
            out[n] = Some(RxToolKind::HottText);
            n += 1;
        }
        #[cfg(any(feature = "rx-cfg-futaba-sbus2", test))]
        if wid == crate::rf::mpm::MPM_PROTO_SFHSS && n < 2 {
            out[n] = Some(RxToolKind::FutabaSbus2);
            n += 1;
        }
        let _ = wid;
    }

    (out, n)
}

/// Union-SRAM container holding at most one active receiver config backend at a time.
#[allow(clippy::large_enum_variant)]
enum ActiveRxTool {
    Inactive,
    #[cfg(any(feature = "rx-cfg-access", test))]
    AccessMpm(access_mpm::AccessMpmTool),
    #[cfg(any(feature = "rx-cfg-frsky-gyro", test))]
    FrskyGyro(frsky_gyro::FrskyGyroTool),
    #[cfg(any(feature = "rx-cfg-hott", test))]
    HottText(hott::HottTextTool),
    #[cfg(any(feature = "rx-cfg-futaba-sbus2", test))]
    FutabaSbus2(futaba_sbus2::FutabaSbus2Tool),
}

static mut ACTIVE_TOOL: ActiveRxTool = ActiveRxTool::Inactive;

pub fn is_active() -> bool {
    unsafe { !matches!(ACTIVE_TOOL, ActiveRxTool::Inactive) }
}

pub fn open_tool(kind: RxToolKind, now_ms: u32) {
    close_tool();
    unsafe {
        ACTIVE_TOOL = match kind {
            #[cfg(any(feature = "rx-cfg-access", test))]
            RxToolKind::AccessMpm => {
                let mut t = access_mpm::AccessMpmTool::new();
                t.open(now_ms);
                ActiveRxTool::AccessMpm(t)
            }
            #[cfg(any(feature = "rx-cfg-frsky-gyro", test))]
            RxToolKind::FrskyGyro => {
                let mut t = frsky_gyro::FrskyGyroTool::new();
                t.open(now_ms);
                ActiveRxTool::FrskyGyro(t)
            }
            #[cfg(any(feature = "rx-cfg-hott", test))]
            RxToolKind::HottText => {
                let mut t = hott::HottTextTool::new();
                t.open(now_ms);
                ActiveRxTool::HottText(t)
            }
            #[cfg(any(feature = "rx-cfg-futaba-sbus2", test))]
            RxToolKind::FutabaSbus2 => {
                let mut t = futaba_sbus2::FutabaSbus2Tool::new();
                t.open(now_ms);
                ActiveRxTool::FutabaSbus2(t)
            }
        };
    }
}

pub fn close_tool() {
    unsafe {
        match ACTIVE_TOOL {
            ActiveRxTool::Inactive => {}
            #[cfg(any(feature = "rx-cfg-access", test))]
            ActiveRxTool::AccessMpm(ref mut t) => t.close(),
            #[cfg(any(feature = "rx-cfg-frsky-gyro", test))]
            ActiveRxTool::FrskyGyro(ref mut t) => t.close(),
            #[cfg(any(feature = "rx-cfg-hott", test))]
            ActiveRxTool::HottText(ref mut t) => t.close(),
            #[cfg(any(feature = "rx-cfg-futaba-sbus2", test))]
            ActiveRxTool::FutabaSbus2(ref mut t) => t.close(),
        }
        ACTIVE_TOOL = ActiveRxTool::Inactive;
    }
}

pub fn tick_active_tool(now_ms: u32) {
    unsafe {
        match ACTIVE_TOOL {
            ActiveRxTool::Inactive => {}
            #[cfg(any(feature = "rx-cfg-access", test))]
            ActiveRxTool::AccessMpm(ref mut t) => t.tick(now_ms),
            #[cfg(any(feature = "rx-cfg-frsky-gyro", test))]
            ActiveRxTool::FrskyGyro(ref mut t) => t.tick(now_ms),
            #[cfg(any(feature = "rx-cfg-hott", test))]
            ActiveRxTool::HottText(ref mut t) => t.tick(now_ms),
            #[cfg(any(feature = "rx-cfg-futaba-sbus2", test))]
            ActiveRxTool::FutabaSbus2(ref mut t) => t.tick(now_ms),
        }
    }
}

pub fn with_active_backend<R>(f: impl FnOnce(&mut dyn RxConfigBackend) -> R) -> Option<R> {
    unsafe {
        match ACTIVE_TOOL {
            ActiveRxTool::Inactive => None,
            #[cfg(any(feature = "rx-cfg-access", test))]
            ActiveRxTool::AccessMpm(ref mut t) => Some(f(t)),
            #[cfg(any(feature = "rx-cfg-frsky-gyro", test))]
            ActiveRxTool::FrskyGyro(ref mut t) => Some(f(t)),
            #[cfg(any(feature = "rx-cfg-hott", test))]
            ActiveRxTool::HottText(ref mut t) => Some(f(t)),
            #[cfg(any(feature = "rx-cfg-futaba-sbus2", test))]
            ActiveRxTool::FutabaSbus2(ref mut t) => Some(f(t)),
        }
    }
}

#[cfg(any(feature = "rx-cfg-access", test))]
pub fn on_mpm_luapipe_packet(payload: &[u8]) {
    unsafe {
        if let ActiveRxTool::AccessMpm(ref mut t) = ACTIVE_TOOL {
            t.on_luapipe_rx(payload);
        }
    }
}

#[cfg(any(feature = "rx-cfg-hott", test))]
pub fn on_hott_text_packet(page: u8, sensor_mask: u8, chars: &[u8; 9]) {
    unsafe {
        if let ActiveRxTool::HottText(ref mut t) = ACTIVE_TOOL {
            t.on_text_page(page, sensor_mask, chars);
        }
    }
}
