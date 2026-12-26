//! FrSky Internal ISRM / ACCESS `PXX2` serial protocol driver (`450,000` baud 8N1).
//!
//! Wire format verified against upstream EdgeTX `radio/src/pulses/pxx2.h`,
//! `pxx2_transport.h`, `pxx2.cpp`, and `telemetry/frsky_pxx2.cpp`:
//! - Frame structure: `[0x7E, LEN, TYPE_C, TYPE_ID, PAYLOAD..., CRC_HI, CRC_LO]`
//! - `LEN = 2 + PAYLOAD.len()` (total frame length = `LEN + 4`, max 64 bytes).
//! - 16-bit subtractive checksum: `crc = 0xFFFF; for b in frame[2..2+LEN] { crc = crc.wrapping_sub(b as u16); }`,
//!   stored big-endian (`[crc >> 8, crc & 0xFF]`). No byte stuffing.
//! - Phase 1: ACCESS & ACCST D16/LR12/D8 channels (4 ms / 250 Hz, 16 ch packed 12-bit),
//!   periodic failsafe frames (every 2500 frames / ~10 s), Range Check, Register, Bind,
//!   and S.Port telemetry (`0x01 / 0xFE`).
//! - Phase 2: Module/Receiver HW Info & FCC/EU(LBT)/FLEX region readout (`0x01 / 0x06`),
//!   TX settings (`0x01 / 0x04`), RX settings (`0x01 / 0x05`), and RX slot reset (`0x01 / 0x08`).

use crate::mixer::NUM_CHANNELS;
use crate::rf::mpm::{parse_sport_frame, MpmTelemetry};
use crate::storage::{
    FAILSAFE_CH_HOLD, FAILSAFE_CH_NOPULSE, FAILSAFE_MODE_HOLD, FAILSAFE_MODE_NOPULSE,
    FAILSAFE_MODE_RECEIVER, NUM_FAILSAFE_CHANNELS,
};

pub const PXX2_START_STOP: u8 = 0x7E;
pub const PXX2_FRAME_MAX_LEN: usize = 64;
pub const PXX2_MAX_RX_PAYLOAD_LEN: usize = 40;
pub const PXX2_FRAME_PERIOD_MS: u32 = 4;
pub const PXX2_FAILSAFE_INTERVAL_FRAMES: u16 = 2500;

pub const PXX2_TYPE_C_MODULE: u8 = 0x01;
pub const PXX2_TYPE_ID_REGISTER: u8 = 0x01;
pub const PXX2_TYPE_ID_BIND: u8 = 0x02;
pub const PXX2_TYPE_ID_CHANNELS: u8 = 0x03;
pub const PXX2_TYPE_ID_TX_SETTINGS: u8 = 0x04;
pub const PXX2_TYPE_ID_RX_SETTINGS: u8 = 0x05;
pub const PXX2_TYPE_ID_HW_INFO: u8 = 0x06;
pub const PXX2_TYPE_ID_RESET: u8 = 0x08;
pub const PXX2_TYPE_ID_TELEMETRY: u8 = 0xFE;

pub const PXX2_CHANNELS_FLAG0_FAILSAFE: u8 = 1 << 6;
pub const PXX2_CHANNELS_FLAG0_RANGECHECK: u8 = 1 << 7;

pub const PXX2_HW_INFO_TX_ID: u8 = 0xFF;
pub const PXX2_LEN_RX_NAME: usize = 8;
pub const PXX2_LEN_REG_ID: usize = 8;
pub const PXX2_MAX_RECEIVERS: usize = 3;
pub const PXX2_MAX_OUTPUTS: usize = 24;

pub const PXX2_TX_SETTINGS_FLAG0_WRITE: u8 = 1 << 6;
pub const PXX2_TX_SETTINGS_FLAG1_EXT_ANT: u8 = 1 << 3;

pub const PXX2_RX_SETTINGS_FLAG0_WRITE: u8 = 1 << 6;
pub const PXX2_RX_SETTINGS_FLAG1_TELEMETRY_DISABLED: u8 = 1 << 7;
pub const PXX2_RX_SETTINGS_FLAG1_READONLY: u8 = 1 << 6;
pub const PXX2_RX_SETTINGS_FLAG1_SBUS24: u8 = 1 << 5;
pub const PXX2_RX_SETTINGS_FLAG1_FASTPWM: u8 = 1 << 4;
pub const PXX2_RX_SETTINGS_FLAG1_FPORT: u8 = 1 << 3;
pub const PXX2_RX_SETTINGS_FLAG1_TELEMETRY_25MW: u8 = 1 << 2;
pub const PXX2_RX_SETTINGS_FLAG1_ENABLE_PWM_CH5_CH6: u8 = 1 << 1;
pub const PXX2_RX_SETTINGS_FLAG1_FPORT2: u8 = 1 << 0;

/// ISRM PXX2 sub-protocol modes (stored in `ModelConfig::rx_serial_proto` when `RfProtocol::Pxx2`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum IsrmSubProtocol {
    Access = 0,
    AccstD16 = 1,
    AccstLr12 = 2,
    AccstD8 = 3,
}

impl IsrmSubProtocol {
    #[inline]
    pub const fn from_u8(val: u8) -> Self {
        match val & 0x03 {
            0 => Self::Access,
            1 => Self::AccstD16,
            2 => Self::AccstLr12,
            _ => Self::AccstD8,
        }
    }

    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Access => "ACCESS 2.4G",
            Self::AccstD16 => "ACCST D16",
            Self::AccstLr12 => "ACCST LR12",
            Self::AccstD8 => "ACCST D8",
        }
    }

    #[inline]
    pub const fn next(self) -> Self {
        match self {
            Self::Access => Self::AccstD16,
            Self::AccstD16 => Self::AccstLr12,
            Self::AccstLr12 => Self::AccstD8,
            Self::AccstD8 => Self::Access,
        }
    }

    #[inline]
    pub const fn prev(self) -> Self {
        match self {
            Self::Access => Self::AccstD8,
            Self::AccstD16 => Self::Access,
            Self::AccstLr12 => Self::AccstD16,
            Self::AccstD8 => Self::AccstLr12,
        }
    }

    #[inline]
    pub const fn is_access(self) -> bool {
        matches!(self, Self::Access)
    }
}

/// ISRM regional RF variant reported in `PXX2_TYPE_ID_HW_INFO`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Pxx2Variant {
    None = 0,
    Fcc = 1,
    EuLbt = 2,
    Flex = 3,
}

impl Pxx2Variant {
    #[inline]
    pub const fn from_u8(val: u8) -> Self {
        match val {
            1 => Self::Fcc,
            2 => Self::EuLbt,
            3 => Self::Flex,
            _ => Self::None,
        }
    }

    #[inline]
    pub const fn short_name(self) -> &'static str {
        match self {
            Self::Fcc => "FCC",
            Self::EuLbt => "EU/LBT",
            Self::Flex => "FLEX",
            Self::None => "---",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct Pxx2Version {
    pub major: u8,
    pub minor: u8,
    pub revision: u8,
}

impl Pxx2Version {
    /// Decode EdgeTX `PXX2Version` (`[major, (minor << 4) | revision]`).
    #[inline]
    pub const fn from_wire(major: u8, min_rev: u8) -> Self {
        Self {
            major,
            minor: (min_rev >> 4) & 0x0F,
            revision: min_rev & 0x0F,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Pxx2HwInfo {
    pub valid: bool,
    pub model_id: u8,
    pub hw_ver: Pxx2Version,
    pub sw_ver: Pxx2Version,
    pub variant: Pxx2Variant,
    pub capabilities: u32,
}

impl Pxx2HwInfo {
    pub const fn empty() -> Self {
        Self {
            valid: false,
            model_id: 0,
            hw_ver: Pxx2Version {
                major: 0,
                minor: 0,
                revision: 0,
            },
            sw_ver: Pxx2Version {
                major: 0,
                minor: 0,
                revision: 0,
            },
            variant: Pxx2Variant::None,
            capabilities: 0,
        }
    }

    pub const fn module_name(&self) -> &'static str {
        match self.model_id {
            1 => "XJT",
            2 => "ISRM",
            3 => "ISRM-PRO",
            4 => "ISRM-S",
            5 => "R9M",
            6 => "R9M Lite",
            7 => "R9M LPro",
            8 => "ISRM-N",
            9 => "ISRM-S-X9",
            10 => "ISRM-X10E",
            11 => "XJT Lite",
            12 => "ISRM-X10S",
            13 => "ISRM-X9LS",
            _ => "ISRM",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Pxx2TxSettings {
    pub valid: bool,
    pub external_antenna: bool,
    pub tx_power: u8,
}

impl Pxx2TxSettings {
    pub const fn empty() -> Self {
        Self {
            valid: false,
            external_antenna: false,
            tx_power: 0,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Pxx2RxSettings {
    pub valid: bool,
    pub rx_uid: u8,
    pub flags: u8,
    pub outputs_count: u8,
    pub outputs_mapping: [u8; PXX2_MAX_OUTPUTS],
}

impl Pxx2RxSettings {
    pub const fn empty() -> Self {
        Self {
            valid: false,
            rx_uid: 0,
            flags: 0,
            outputs_count: 0,
            outputs_mapping: [0; PXX2_MAX_OUTPUTS],
        }
    }

    #[inline]
    pub const fn telemetry_disabled(&self) -> bool {
        (self.flags & PXX2_RX_SETTINGS_FLAG1_TELEMETRY_DISABLED) != 0
    }

    #[inline]
    pub const fn fast_pwm(&self) -> bool {
        (self.flags & PXX2_RX_SETTINGS_FLAG1_FASTPWM) != 0
    }

    #[inline]
    pub const fn fport(&self) -> bool {
        (self.flags & PXX2_RX_SETTINGS_FLAG1_FPORT) != 0
    }

    #[inline]
    pub const fn fport2(&self) -> bool {
        (self.flags & PXX2_RX_SETTINGS_FLAG1_FPORT2) != 0
    }

    #[inline]
    pub const fn telemetry_25mw(&self) -> bool {
        (self.flags & PXX2_RX_SETTINGS_FLAG1_TELEMETRY_25MW) != 0
    }

    #[inline]
    pub const fn pwm_ch5_ch6(&self) -> bool {
        (self.flags & PXX2_RX_SETTINGS_FLAG1_ENABLE_PWM_CH5_CH6) != 0
    }

    #[inline]
    pub const fn sbus24(&self) -> bool {
        (self.flags & PXX2_RX_SETTINGS_FLAG1_SBUS24) != 0
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RegisterStep {
    Idle,
    WaitingRx,
    RxFound,
    Confirming,
    Ok,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BindStep {
    Idle,
    Scanning,
    Binding,
    WaitAck,
    Ok,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Pxx2Mode {
    Normal,
    HwInfo,
    Register,
    BindAccess,
    BindAccst,
    TxSettingsRead,
    TxSettingsWrite,
    RxSettingsRead,
    RxSettingsWrite,
    ResetRx,
}

/// Snapshot of PXX2 module, registration, bind, and RX settings state for UI rendering.
#[derive(Copy, Clone, Debug)]
pub struct Pxx2UiSnapshot {
    pub mode: Pxx2Mode,
    pub hw_info: Pxx2HwInfo,
    pub tx_settings: Pxx2TxSettings,
    pub rx_settings: Pxx2RxSettings,
    pub reg_step: RegisterStep,
    pub reg_rx_name: [u8; PXX2_LEN_RX_NAME],
    pub bind_step: BindStep,
    pub bind_candidates: [[u8; PXX2_LEN_RX_NAME]; PXX2_MAX_RECEIVERS],
    pub bind_candidate_count: u8,
    pub bound_rx_names: [[u8; PXX2_LEN_RX_NAME]; PXX2_MAX_RECEIVERS],
    pub selected_rx_uid: u8,
    pub rx_frames: u32,
}

struct Pxx2State {
    enabled: bool,
    mode: Pxx2Mode,
    last_tx_ms: u32,
    last_rx_ms: u32,
    fs_counter: u16,
    hw_poll_idx: u8,
    hw_poll_countdown: u8,
    hw_initial_done: bool,
    settings_retry_ms: u32,
    reg_step: RegisterStep,
    reg_rx_name: [u8; PXX2_LEN_RX_NAME],
    reg_loop_idx: u8,
    reg_id: [u8; PXX2_LEN_REG_ID],
    bind_step: BindStep,
    bind_candidates: [[u8; PXX2_LEN_RX_NAME]; PXX2_MAX_RECEIVERS],
    bind_candidate_count: u8,
    bind_selected_candidate: u8,
    bind_rx_uid: u8,
    bind_wait_until_ms: u32,
    bound_rx_names: [[u8; PXX2_LEN_RX_NAME]; PXX2_MAX_RECEIVERS],
    reset_rx_uid: u8,
    hw_info: Pxx2HwInfo,
    rx_hw_info: [Pxx2HwInfo; PXX2_MAX_RECEIVERS],
    tx_settings: Pxx2TxSettings,
    rx_settings: Pxx2RxSettings,
    telem: MpmTelemetry,
    rx_buf: [u8; PXX2_FRAME_MAX_LEN],
    rx_len: usize,
    rx_frames: u32,
}

impl Pxx2State {
    const fn new() -> Self {
        Self {
            enabled: false,
            mode: Pxx2Mode::Normal,
            last_tx_ms: 0,
            last_rx_ms: 0,
            fs_counter: 100,
            hw_poll_idx: PXX2_HW_INFO_TX_ID,
            hw_poll_countdown: 0,
            hw_initial_done: false,
            settings_retry_ms: 0,
            reg_step: RegisterStep::Idle,
            reg_rx_name: [b' '; PXX2_LEN_RX_NAME],
            reg_loop_idx: 0,
            reg_id: *b"FRX00001",
            bind_step: BindStep::Idle,
            bind_candidates: [[0; PXX2_LEN_RX_NAME]; PXX2_MAX_RECEIVERS],
            bind_candidate_count: 0,
            bind_selected_candidate: 0,
            bind_rx_uid: 0,
            bind_wait_until_ms: 0,
            bound_rx_names: [[0; PXX2_LEN_RX_NAME]; PXX2_MAX_RECEIVERS],
            reset_rx_uid: 0,
            hw_info: Pxx2HwInfo::empty(),
            rx_hw_info: [Pxx2HwInfo::empty(); PXX2_MAX_RECEIVERS],
            tx_settings: Pxx2TxSettings::empty(),
            rx_settings: Pxx2RxSettings::empty(),
            telem: MpmTelemetry::new(),
            rx_buf: [0; PXX2_FRAME_MAX_LEN],
            rx_len: 0,
            rx_frames: 0,
        }
    }

    fn reset(&mut self) {
        self.mode = Pxx2Mode::Normal;
        self.last_tx_ms = 0;
        self.last_rx_ms = 0;
        self.fs_counter = 100;
        self.hw_poll_idx = PXX2_HW_INFO_TX_ID;
        self.hw_poll_countdown = 0;
        self.hw_initial_done = false;
        self.settings_retry_ms = 0;
        self.reg_step = RegisterStep::Idle;
        self.bind_step = BindStep::Idle;
        self.bind_candidate_count = 0;
        self.hw_info = Pxx2HwInfo::empty();
        self.tx_settings = Pxx2TxSettings::empty();
        self.rx_settings = Pxx2RxSettings::empty();
        self.telem = MpmTelemetry::new();
        self.rx_len = 0;
        self.rx_frames = 0;
    }
}

static mut STATE: Pxx2State = Pxx2State::new();

/// Derive the hardware-unique 32-bit transmitter ID from the MCU's 96-bit factory UID.
pub fn radio_tx_id() -> u32 {
    let uid = crate::chip::read_uid();
    let w0 = u32::from_le_bytes([uid[0], uid[1], uid[2], uid[3]]);
    let w1 = u32::from_le_bytes([uid[4], uid[5], uid[6], uid[7]]);
    let w2 = u32::from_le_bytes([uid[8], uid[9], uid[10], uid[11]]);
    w0 ^ w1 ^ w2
}

/// Derive a deterministic 8-char ASCII ACCESS Registration ID from `tx_id` (`"FRX" + 5 hex`).
pub const fn format_reg_id(tx_id: u32) -> [u8; PXX2_LEN_REG_ID] {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    [
        b'F',
        b'R',
        b'X',
        HEX[((tx_id >> 16) & 0x0F) as usize],
        HEX[((tx_id >> 12) & 0x0F) as usize],
        HEX[((tx_id >> 8) & 0x0F) as usize],
        HEX[((tx_id >> 4) & 0x0F) as usize],
        HEX[(tx_id & 0x0F) as usize],
    ]
}

/// Convert a Ferrox channel pulse width in microseconds (`1000..=2000`, center `1500`)
/// to a 12-bit PXX2 pulse value (`1..=2046`, center `1024`), matching EdgeTX `pxx2.cpp:95`.
#[inline]
pub const fn us_to_pxx2(us: u16) -> u16 {
    let delta = us as i32 - 1500;
    let scaled = (delta * 1024) / 682 + 1024;
    if scaled < 1 {
        1
    } else if scaled > 2046 {
        2046
    } else {
        scaled as u16
    }
}

/// Compute PXX2 16-bit subtractive checksum (`0xFFFF - sum(bytes)`).
#[inline]
pub fn pxx2_crc(bytes: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in bytes {
        crc = crc.wrapping_sub(b as u16);
    }
    crc
}

/// Wrap `type_c`, `type_id`, and `payload` into a complete PXX2 wire frame.
/// Returns total written length (`payload.len() + 6`), or `0` if buffer is too small.
pub fn encode_frame(type_c: u8, type_id: u8, payload: &[u8], out: &mut [u8]) -> usize {
    let body_len = 2 + payload.len();
    let total_len = body_len + 4;
    if body_len > 255 || total_len > out.len() {
        return 0;
    }
    out[0] = PXX2_START_STOP;
    out[1] = body_len as u8;
    out[2] = type_c;
    out[3] = type_id;
    out[4..4 + payload.len()].copy_from_slice(payload);
    let crc = pxx2_crc(&out[2..2 + body_len]);
    out[2 + body_len] = (crc >> 8) as u8;
    out[3 + body_len] = (crc & 0xFF) as u8;
    total_len
}

/// Pack 16 channel values (each 12-bit `0..=2047`) into 24 wire bytes per `pxx2.cpp:80-84`.
#[inline]
fn pack_16_channels(vals: &[u16; 16], out: &mut [u8; 24]) {
    let mut i = 0usize;
    while i < 8 {
        let low = vals[i * 2] & 0x07FF;
        let high = vals[i * 2 + 1] & 0x07FF;
        out[i * 3] = (low & 0xFF) as u8;
        out[i * 3 + 1] = (((low >> 8) & 0x0F) | ((high & 0x0F) << 4)) as u8;
        out[i * 3 + 2] = ((high >> 4) & 0xFF) as u8;
        i += 1;
    }
}

/// Build a 16-channel PXX2 `CHANNELS` (or periodic `FAILSAFE`) frame (`32` bytes total).
#[allow(clippy::too_many_arguments)]
pub fn build_channels_frame(
    channels_us: &[u16; NUM_CHANNELS],
    sub_proto: IsrmSubProtocol,
    rx_num: u8,
    range_check: bool,
    send_failsafe: bool,
    failsafe_mode: u8,
    failsafe_chs: &[u16; NUM_FAILSAFE_CHANNELS],
    out: &mut [u8; PXX2_FRAME_MAX_LEN],
) -> usize {
    let mut flag0 = rx_num & 0x3F;
    if send_failsafe && failsafe_mode != FAILSAFE_MODE_RECEIVER {
        flag0 |= PXX2_CHANNELS_FLAG0_FAILSAFE;
    }
    if range_check {
        flag0 |= PXX2_CHANNELS_FLAG0_RANGECHECK;
    }
    let flag1 = (sub_proto as u8) << 4;

    let mut ch_vals = [1024u16; 16];
    if (flag0 & PXX2_CHANNELS_FLAG0_FAILSAFE) != 0 {
        for (i, dst) in ch_vals.iter_mut().enumerate() {
            *dst = match failsafe_mode {
                FAILSAFE_MODE_HOLD => 2047,
                FAILSAFE_MODE_NOPULSE => 0,
                _ => match failsafe_chs[i] {
                    FAILSAFE_CH_HOLD => 2047,
                    FAILSAFE_CH_NOPULSE => 0,
                    us => us_to_pxx2(us),
                },
            };
        }
    } else {
        for (i, dst) in ch_vals.iter_mut().enumerate() {
            *dst = us_to_pxx2(channels_us[i]);
        }
    }

    let mut payload = [0u8; 26];
    payload[0] = flag0;
    payload[1] = flag1;
    let mut packed = [0u8; 24];
    pack_16_channels(&ch_vals, &mut packed);
    payload[2..26].copy_from_slice(&packed);

    encode_frame(PXX2_TYPE_C_MODULE, PXX2_TYPE_ID_CHANNELS, &payload, out)
}

/// Build an ACCST D16 / LR12 / D8 bind frame (`17` bytes total, matching `pxx2.cpp:setupAccstBindFrame`).
pub fn build_accst_bind_frame(
    d16_bind_opt: u8,
    rx_num: u8,
    out: &mut [u8; PXX2_FRAME_MAX_LEN],
) -> usize {
    let higher_ch = u8::from((d16_bind_opt & 0x01) != 0);
    let telem_off = u8::from((d16_bind_opt & 0x02) != 0);
    let mut payload = [0u8; 11];
    payload[0] = 0x01; // DATA0
    // bytes 1..9: 8 zero bytes (unused RX name in ACCST mode)
    payload[9] = (higher_ch << 7) | (telem_off << 6);
    payload[10] = rx_num & 0x3F;
    encode_frame(PXX2_TYPE_C_MODULE, PXX2_TYPE_ID_BIND, &payload, out)
}

// ============================================================================
// Public Control API
// ============================================================================

pub fn set_enabled(enabled: bool) {
    unsafe {
        if enabled != STATE.enabled {
            STATE.enabled = enabled;
            STATE.reset();
        }
    }
}

pub fn is_enabled() -> bool {
    unsafe { STATE.enabled }
}

pub fn get_telemetry() -> MpmTelemetry {
    unsafe { STATE.telem }
}

pub fn reset_telemetry() {
    unsafe {
        STATE.telem = MpmTelemetry::new();
    }
}

pub fn snapshot() -> Pxx2UiSnapshot {
    unsafe {
        Pxx2UiSnapshot {
            mode: STATE.mode,
            hw_info: STATE.hw_info,
            tx_settings: STATE.tx_settings,
            rx_settings: STATE.rx_settings,
            reg_step: STATE.reg_step,
            reg_rx_name: STATE.reg_rx_name,
            bind_step: STATE.bind_step,
            bind_candidates: STATE.bind_candidates,
            bind_candidate_count: STATE.bind_candidate_count,
            bound_rx_names: STATE.bound_rx_names,
            selected_rx_uid: STATE.bind_rx_uid,
            rx_frames: STATE.rx_frames,
        }
    }
}

pub fn is_binding_or_registering() -> bool {
    unsafe {
        matches!(
            STATE.mode,
            Pxx2Mode::Register | Pxx2Mode::BindAccess | Pxx2Mode::BindAccst
        )
    }
}

/// Request a fresh TX + RX hardware/version/region info poll (`0x01 / 0x06`).
pub fn request_hw_info() {
    unsafe {
        STATE.mode = Pxx2Mode::HwInfo;
        STATE.hw_poll_idx = PXX2_HW_INFO_TX_ID;
        STATE.hw_poll_countdown = 0;
    }
}

/// Start ACCESS receiver registration (`0x01 / 0x01`).
pub fn start_register(tx_id: u32) {
    unsafe {
        STATE.reg_id = format_reg_id(tx_id);
        STATE.reg_step = RegisterStep::WaitingRx;
        STATE.reg_rx_name = [b' '; PXX2_LEN_RX_NAME];
        STATE.reg_loop_idx = 0;
        STATE.mode = Pxx2Mode::Register;
    }
}

/// Confirm registering the discovered ACCESS receiver.
pub fn confirm_register() {
    unsafe {
        if STATE.mode == Pxx2Mode::Register && STATE.reg_step == RegisterStep::RxFound {
            STATE.reg_step = RegisterStep::Confirming;
        }
    }
}

/// Start ACCESS receiver discovery/bind (`0x01 / 0x02`) into slot `rx_uid` (`0..=2`).
pub fn start_access_bind(tx_id: u32, rx_uid: u8) {
    unsafe {
        STATE.reg_id = format_reg_id(tx_id);
        STATE.bind_rx_uid = rx_uid.min((PXX2_MAX_RECEIVERS - 1) as u8);
        STATE.bind_step = BindStep::Scanning;
        STATE.bind_candidate_count = 0;
        STATE.bind_selected_candidate = 0;
        STATE.mode = Pxx2Mode::BindAccess;
    }
}

/// Select a discovered ACCESS candidate receiver index and transmit the Bind Start command.
pub fn select_access_bind_candidate(candidate_idx: u8) {
    unsafe {
        if STATE.mode == Pxx2Mode::BindAccess
            && STATE.bind_step == BindStep::Scanning
            && candidate_idx < STATE.bind_candidate_count
        {
            STATE.bind_selected_candidate = candidate_idx;
            STATE.bind_step = BindStep::Binding;
        }
    }
}

/// Toggle ACCST D16/LR12/D8 bind mode (`0x01 / 0x02`).
pub fn set_accst_bind(active: bool) {
    unsafe {
        if active {
            STATE.mode = Pxx2Mode::BindAccst;
        } else if STATE.mode == Pxx2Mode::BindAccst {
            STATE.mode = Pxx2Mode::Normal;
        }
    }
}

/// Cancel any active Register / Bind / Settings transaction and return to `Normal` channels.
pub fn cancel_mode() {
    unsafe {
        STATE.mode = Pxx2Mode::Normal;
        STATE.reg_step = RegisterStep::Idle;
        STATE.bind_step = BindStep::Idle;
    }
}

/// Request reading TX module settings (`0x01 / 0x04`).
pub fn request_tx_settings() {
    unsafe {
        STATE.tx_settings.valid = false;
        STATE.settings_retry_ms = 0;
        STATE.mode = Pxx2Mode::TxSettingsRead;
    }
}

/// Request writing TX module settings (`0x01 / 0x04` with `WRITE` flag).
pub fn write_tx_settings(external_antenna: bool, tx_power: u8) {
    unsafe {
        STATE.tx_settings.external_antenna = external_antenna;
        STATE.tx_settings.tx_power = tx_power;
        STATE.settings_retry_ms = 0;
        STATE.mode = Pxx2Mode::TxSettingsWrite;
    }
}

/// Request reading ACCESS receiver settings (`0x01 / 0x05`) for slot `rx_uid` (`0..=2`).
pub fn request_rx_settings(rx_uid: u8) {
    unsafe {
        STATE.bind_rx_uid = rx_uid.min((PXX2_MAX_RECEIVERS - 1) as u8);
        STATE.rx_settings = Pxx2RxSettings::empty();
        STATE.rx_settings.rx_uid = STATE.bind_rx_uid;
        STATE.settings_retry_ms = 0;
        STATE.mode = Pxx2Mode::RxSettingsRead;
    }
}

/// Request writing modified ACCESS receiver settings (`0x01 / 0x05` with `WRITE` flag).
pub fn write_rx_settings(settings: Pxx2RxSettings) {
    unsafe {
        STATE.rx_settings = settings;
        STATE.settings_retry_ms = 0;
        STATE.mode = Pxx2Mode::RxSettingsWrite;
    }
}

/// Request resetting a bound ACCESS receiver slot (`0x01 / 0x08`).
pub fn reset_rx_slot(rx_uid: u8) {
    unsafe {
        STATE.reset_rx_uid = rx_uid.min((PXX2_MAX_RECEIVERS - 1) as u8);
        STATE.mode = Pxx2Mode::ResetRx;
    }
}

// ============================================================================
// Periodic Link Tick (4 ms / 250 Hz) & RX Frame Decoder
// ============================================================================

/// Transmit the next PXX2 frame at 4 ms (`PXX2_DEFAULT_PERIOD = 4000 µs`) cadence.
#[allow(clippy::too_many_arguments)]
pub fn update_link(
    now_ms: u32,
    channels_us: &[u16; NUM_CHANNELS],
    sub_proto: IsrmSubProtocol,
    rx_num: u8,
    d16_bind_opt: u8,
    tx_id: u32,
    range_check: bool,
    failsafe_mode: u8,
    failsafe_chs: &[u16; NUM_FAILSAFE_CHANNELS],
) {
    unsafe {
        if !STATE.enabled {
            return;
        }
        if STATE.last_tx_ms != 0 && now_ms.wrapping_sub(STATE.last_tx_ms) < PXX2_FRAME_PERIOD_MS {
            return;
        }
        STATE.last_tx_ms = now_ms;
        STATE.reg_id = format_reg_id(tx_id);

        // One-shot automatic TX HW Info poll shortly after link start so region (FCC/EU) populates
        if !STATE.hw_initial_done && STATE.mode == Pxx2Mode::Normal && now_ms >= 250 {
            STATE.hw_initial_done = true;
            STATE.mode = Pxx2Mode::HwInfo;
            STATE.hw_poll_idx = PXX2_HW_INFO_TX_ID;
            STATE.hw_poll_countdown = 0;
        }

        let mut frame = [0u8; PXX2_FRAME_MAX_LEN];
        let mut frame_len = 0usize;
        let send_fs = STATE.fs_counter == 0;

        match STATE.mode {
            Pxx2Mode::HwInfo => {
                if STATE.hw_poll_countdown == 0 {
                    let payload = [STATE.hw_poll_idx];
                    frame_len = encode_frame(
                        PXX2_TYPE_C_MODULE,
                        PXX2_TYPE_ID_HW_INFO,
                        &payload,
                        &mut frame,
                    );
                    STATE.hw_poll_countdown = 60; // ~240-300 ms per EdgeTX pxx2.cpp:173
                    if STATE.hw_poll_idx == PXX2_HW_INFO_TX_ID {
                        STATE.hw_poll_idx = 0;
                    } else if (STATE.hw_poll_idx as usize) + 1 < PXX2_MAX_RECEIVERS {
                        STATE.hw_poll_idx += 1;
                    } else {
                        STATE.mode = Pxx2Mode::Normal;
                    }
                } else {
                    STATE.hw_poll_countdown -= 1;
                    frame_len = build_channels_frame(
                        channels_us,
                        sub_proto,
                        rx_num,
                        range_check,
                        send_fs,
                        failsafe_mode,
                        failsafe_chs,
                        &mut frame,
                    );
                }
            }
            Pxx2Mode::Register => {
                if STATE.reg_step == RegisterStep::Confirming {
                    let mut payload = [0u8; 1 + PXX2_LEN_RX_NAME + PXX2_LEN_REG_ID + 1];
                    payload[0] = 0x01;
                    payload[1..9].copy_from_slice(&STATE.reg_rx_name);
                    payload[9..17].copy_from_slice(&STATE.reg_id);
                    payload[17] = STATE.reg_loop_idx;
                    frame_len = encode_frame(
                        PXX2_TYPE_C_MODULE,
                        PXX2_TYPE_ID_REGISTER,
                        &payload,
                        &mut frame,
                    );
                } else {
                    let payload = [0x00u8];
                    frame_len = encode_frame(
                        PXX2_TYPE_C_MODULE,
                        PXX2_TYPE_ID_REGISTER,
                        &payload,
                        &mut frame,
                    );
                }
            }
            Pxx2Mode::BindAccst => {
                frame_len = build_accst_bind_frame(d16_bind_opt, rx_num, &mut frame);
            }
            Pxx2Mode::BindAccess => match STATE.bind_step {
                BindStep::WaitAck => {
                    if now_ms.wrapping_sub(STATE.bind_wait_until_ms) < 0x8000_0000 {
                        STATE.bind_step = BindStep::Ok;
                        STATE.mode = Pxx2Mode::Normal;
                    }
                }
                BindStep::Binding => {
                    let idx = STATE.bind_selected_candidate as usize;
                    let mut payload = [0u8; 1 + PXX2_LEN_RX_NAME + 2];
                    payload[0] = 0x01;
                    payload[1..9].copy_from_slice(&STATE.bind_candidates[idx]);
                    payload[9] = STATE.bind_rx_uid;
                    payload[10] = rx_num & 0x3F;
                    frame_len = encode_frame(
                        PXX2_TYPE_C_MODULE,
                        PXX2_TYPE_ID_BIND,
                        &payload,
                        &mut frame,
                    );
                }
                _ => {
                    let mut payload = [0u8; 1 + PXX2_LEN_REG_ID];
                    payload[0] = 0x00;
                    payload[1..9].copy_from_slice(&STATE.reg_id);
                    frame_len = encode_frame(
                        PXX2_TYPE_C_MODULE,
                        PXX2_TYPE_ID_BIND,
                        &payload,
                        &mut frame,
                    );
                }
            },
            Pxx2Mode::TxSettingsRead | Pxx2Mode::TxSettingsWrite => {
                let due = STATE.settings_retry_ms == 0
                    || now_ms.wrapping_sub(STATE.settings_retry_ms) >= 2000;
                if due {
                    STATE.settings_retry_ms = now_ms.max(1);
                    if STATE.mode == Pxx2Mode::TxSettingsWrite {
                        let flag1 = if STATE.tx_settings.external_antenna {
                            PXX2_TX_SETTINGS_FLAG1_EXT_ANT
                        } else {
                            0
                        };
                        let payload = [
                            PXX2_TX_SETTINGS_FLAG0_WRITE,
                            flag1,
                            STATE.tx_settings.tx_power,
                        ];
                        frame_len = encode_frame(
                            PXX2_TYPE_C_MODULE,
                            PXX2_TYPE_ID_TX_SETTINGS,
                            &payload,
                            &mut frame,
                        );
                    } else {
                        let payload = [0x00u8];
                        frame_len = encode_frame(
                            PXX2_TYPE_C_MODULE,
                            PXX2_TYPE_ID_TX_SETTINGS,
                            &payload,
                            &mut frame,
                        );
                    }
                } else {
                    frame_len = build_channels_frame(
                        channels_us,
                        sub_proto,
                        rx_num,
                        range_check,
                        send_fs,
                        failsafe_mode,
                        failsafe_chs,
                        &mut frame,
                    );
                }
            }
            Pxx2Mode::RxSettingsRead | Pxx2Mode::RxSettingsWrite => {
                let due = STATE.settings_retry_ms == 0
                    || now_ms.wrapping_sub(STATE.settings_retry_ms) >= 2000;
                if due {
                    STATE.settings_retry_ms = now_ms.max(1);
                    if STATE.mode == Pxx2Mode::RxSettingsWrite {
                        let out_cnt = (STATE.rx_settings.outputs_count as usize).min(PXX2_MAX_OUTPUTS);
                        let mut payload = [0u8; 2 + PXX2_MAX_OUTPUTS];
                        payload[0] = (STATE.rx_settings.rx_uid & 0x03) | PXX2_RX_SETTINGS_FLAG0_WRITE;
                        payload[1] = STATE.rx_settings.flags & !PXX2_RX_SETTINGS_FLAG1_READONLY;
                        payload[2..2 + out_cnt]
                            .copy_from_slice(&STATE.rx_settings.outputs_mapping[..out_cnt]);
                        frame_len = encode_frame(
                            PXX2_TYPE_C_MODULE,
                            PXX2_TYPE_ID_RX_SETTINGS,
                            &payload[..2 + out_cnt],
                            &mut frame,
                        );
                    } else {
                        let payload = [STATE.rx_settings.rx_uid & 0x03];
                        frame_len = encode_frame(
                            PXX2_TYPE_C_MODULE,
                            PXX2_TYPE_ID_RX_SETTINGS,
                            &payload,
                            &mut frame,
                        );
                    }
                } else {
                    frame_len = build_channels_frame(
                        channels_us,
                        sub_proto,
                        rx_num,
                        range_check,
                        send_fs,
                        failsafe_mode,
                        failsafe_chs,
                        &mut frame,
                    );
                }
            }
            Pxx2Mode::ResetRx => {
                let payload = [STATE.reset_rx_uid & 0x03, 0x01];
                frame_len = encode_frame(
                    PXX2_TYPE_C_MODULE,
                    PXX2_TYPE_ID_RESET,
                    &payload,
                    &mut frame,
                );
                STATE.mode = Pxx2Mode::Normal;
            }
            Pxx2Mode::Normal => {
                frame_len = build_channels_frame(
                    channels_us,
                    sub_proto,
                    rx_num,
                    range_check,
                    send_fs,
                    failsafe_mode,
                    failsafe_chs,
                    &mut frame,
                );
            }
        }

        if STATE.fs_counter == 0 {
            STATE.fs_counter = PXX2_FAILSAFE_INTERVAL_FRAMES;
        } else {
            STATE.fs_counter -= 1;
        }

        if frame_len > 0 {
            let _ = crate::uart::try_write_bytes(&frame[..frame_len]);
        }
    }
}

/// Drain incoming PXX2 bytes from UART and decode telemetry, HW info, register/bind, and settings frames.
pub fn poll_telemetry(now_ms: u32) {
    unsafe {
        if !STATE.enabled {
            return;
        }

        let mut processed = 0usize;
        while processed < 128 {
            let Some(byte) = crate::uart::read_byte() else {
                break;
            };
            processed += 1;
            feed_rx_byte(&mut STATE, byte, now_ms);
        }

        if STATE.telem.connected && now_ms.wrapping_sub(STATE.last_rx_ms) > 2500 {
            STATE.telem.connected = false;
            STATE.telem.rssi = 0;
            STATE.telem.lq = 0;
        }
    }
}

fn feed_rx_byte(st: &mut Pxx2State, data: u8, now_ms: u32) {
    if st.rx_len == 0 && data != PXX2_START_STOP {
        return;
    }
    if st.rx_len == 1 && (data < 2 || data as usize > PXX2_MAX_RX_PAYLOAD_LEN) {
        st.rx_len = 0;
        return;
    }
    if st.rx_len < PXX2_FRAME_MAX_LEN {
        st.rx_buf[st.rx_len] = data;
        st.rx_len += 1;
    } else {
        st.rx_len = 0;
        return;
    }
    if st.rx_len < 2 {
        return;
    }

    let frame_len = st.rx_buf[1] as usize;
    if st.rx_len < frame_len + 4 {
        return;
    }

    let expected_crc = pxx2_crc(&st.rx_buf[2..2 + frame_len]);
    let rx_crc = u16::from_be_bytes([st.rx_buf[2 + frame_len], st.rx_buf[3 + frame_len]]);
    st.rx_len = 0;
    if expected_crc != rx_crc {
        return;
    }

    st.rx_frames = st.rx_frames.wrapping_add(1);
    let mut frame_copy = [0u8; PXX2_MAX_RX_PAYLOAD_LEN + 1];
    frame_copy[0] = frame_len as u8;
    frame_copy[1..=frame_len].copy_from_slice(&st.rx_buf[2..2 + frame_len]);
    process_frame(st, &frame_copy[..=frame_len], now_ms);
}

fn process_frame(st: &mut Pxx2State, frame: &[u8], now_ms: u32) {
    if frame.len() < 3 {
        return;
    }
    let len = frame[0] as usize;
    let type_c = frame[1];
    let type_id = frame[2];
    if type_c != PXX2_TYPE_C_MODULE {
        return;
    }

    match type_id {
        PXX2_TYPE_ID_TELEMETRY => {
            // frame[3] = origin & 0x03, frame[4..12] = 8-byte S.Port payload (no CRC)
            if len >= 11 && frame.len() >= 12 {
                st.last_rx_ms = now_ms;
                parse_sport_frame(&frame[4..12], &mut st.telem, now_ms, false);
            }
        }
        PXX2_TYPE_ID_HW_INFO => {
            // frame[3] = index (0xFF = TX, 0..=2 = RX), frame[4..] = modelID, hwVer(2), swVer(2), variant, caps...
            if len >= 9 && frame.len() >= 10 {
                let index = frame[3];
                let mut caps = 0u32;
                let cap_bytes = len.saturating_sub(9).min(4);
                for i in 0..cap_bytes {
                    caps |= (frame[10 + i] as u32) << (i * 8);
                }
                let info = Pxx2HwInfo {
                    valid: true,
                    model_id: frame[4],
                    hw_ver: Pxx2Version::from_wire(frame[5], frame[6]),
                    sw_ver: Pxx2Version::from_wire(frame[7], frame[8]),
                    variant: Pxx2Variant::from_u8(frame[9]),
                    capabilities: caps,
                };
                if index == PXX2_HW_INFO_TX_ID {
                    st.hw_info = info;
                } else if (index as usize) < PXX2_MAX_RECEIVERS {
                    st.rx_hw_info[index as usize] = info;
                }
            }
        }
        PXX2_TYPE_ID_TX_SETTINGS => {
            if len >= 5 && frame.len() >= 6 {
                st.tx_settings.valid = true;
                st.tx_settings.external_antenna = (frame[4] & PXX2_TX_SETTINGS_FLAG1_EXT_ANT) != 0;
                st.tx_settings.tx_power = frame[5];
                if matches!(st.mode, Pxx2Mode::TxSettingsRead | Pxx2Mode::TxSettingsWrite) {
                    st.mode = Pxx2Mode::Normal;
                }
            }
        }
        PXX2_TYPE_ID_RX_SETTINGS => {
            if len >= 4 && frame.len() >= 5 {
                let out_cnt = len.saturating_sub(4).min(PXX2_MAX_OUTPUTS);
                st.rx_settings.valid = true;
                st.rx_settings.rx_uid = frame[3] & 0x03;
                st.rx_settings.flags = frame[4];
                st.rx_settings.outputs_count = out_cnt as u8;
                st.rx_settings.outputs_mapping[..out_cnt]
                    .copy_from_slice(&frame[5..5 + out_cnt]);
                if matches!(st.mode, Pxx2Mode::RxSettingsRead | Pxx2Mode::RxSettingsWrite) {
                    st.mode = Pxx2Mode::Normal;
                }
            }
        }
        PXX2_TYPE_ID_REGISTER => {
            if st.mode != Pxx2Mode::Register || frame.len() < 4 {
                return;
            }
            match frame[3] {
                0x00 if len >= 12 && frame.len() >= 13 && st.reg_step == RegisterStep::WaitingRx => {
                    st.reg_rx_name.copy_from_slice(&frame[4..12]);
                    st.reg_loop_idx = frame[12];
                    st.reg_step = RegisterStep::RxFound;
                }
                0x01 if len >= 19
                    && frame.len() >= 20
                    && st.reg_step == RegisterStep::Confirming
                    && frame[4..12] == st.reg_rx_name
                    && frame[12..20] == st.reg_id =>
                {
                    st.reg_step = RegisterStep::Ok;
                    st.mode = Pxx2Mode::Normal;
                }
                _ => {}
            }
        }
        PXX2_TYPE_ID_BIND => {
            if st.mode != Pxx2Mode::BindAccess || frame.len() < 4 {
                return;
            }
            match frame[3] {
                0x00 if len >= 11 && frame.len() >= 12 && st.bind_step == BindStep::Scanning => {
                    let name = &frame[4..12];
                    let cnt = st.bind_candidate_count as usize;
                    let mut dup = false;
                    for i in 0..cnt {
                        if st.bind_candidates[i] == name {
                            dup = true;
                            break;
                        }
                    }
                    if !dup && cnt < PXX2_MAX_RECEIVERS {
                        st.bind_candidates[cnt].copy_from_slice(name);
                        st.bind_candidate_count = (cnt + 1) as u8;
                    }
                }
                0x01 if len >= 11 && frame.len() >= 12 && st.bind_step == BindStep::Binding => {
                    let sel = st.bind_selected_candidate as usize;
                    if frame[4..12] == st.bind_candidates[sel] {
                        let slot = st.bind_rx_uid as usize;
                        if slot < PXX2_MAX_RECEIVERS {
                            st.bound_rx_names[slot].copy_from_slice(&frame[4..12]);
                        }
                        st.bind_step = BindStep::WaitAck;
                        st.bind_wait_until_ms = now_ms.wrapping_add(300);
                    }
                }
                _ => {}
            }
        }
        PXX2_TYPE_ID_RESET if len >= 3 && frame.len() >= 4 => {
            let slot = (frame[3] & 0x03) as usize;
            if slot < PXX2_MAX_RECEIVERS {
                st.bound_rx_names[slot] = [0; PXX2_LEN_RX_NAME];
            }
            if st.mode == Pxx2Mode::ResetRx {
                st.mode = Pxx2Mode::Normal;
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::FAILSAFE_MODE_CUSTOM;

    #[test]
    fn test_pxx2_channel_scaling_and_frame_encoding() {
        assert_eq!(us_to_pxx2(1500), 1024);
        assert_eq!(us_to_pxx2(2012), 1792);
        assert_eq!(us_to_pxx2(988), 256);
        assert_eq!(us_to_pxx2(800), 1);
        assert_eq!(us_to_pxx2(2300), 2046);

        let mut chs = [1500u16; NUM_CHANNELS];
        chs[0] = 1000;
        chs[1] = 2000;
        let fs = [FAILSAFE_CH_HOLD; NUM_FAILSAFE_CHANNELS];
        let mut frame = [0u8; PXX2_FRAME_MAX_LEN];

        let len = build_channels_frame(
            &chs,
            IsrmSubProtocol::AccstD16,
            7,
            true,
            false,
            FAILSAFE_MODE_HOLD,
            &fs,
            &mut frame,
        );
        // 1 start + 1 len + 2 type + 2 flags + 24 ch + 2 crc = 32 bytes
        assert_eq!(len, 32);
        assert_eq!(frame[0], 0x7E);
        assert_eq!(frame[1], 28);
        assert_eq!(frame[2], PXX2_TYPE_C_MODULE);
        assert_eq!(frame[3], PXX2_TYPE_ID_CHANNELS);
        assert_eq!(frame[4], 7 | PXX2_CHANNELS_FLAG0_RANGECHECK);
        assert_eq!(frame[5], (IsrmSubProtocol::AccstD16 as u8) << 4);

        // Verify subtractive CRC16 matches big-endian tail
        let expected_crc = pxx2_crc(&frame[2..30]);
        assert_eq!(u16::from_be_bytes([frame[30], frame[31]]), expected_crc);

        // Unpack CH1 & CH2 from bytes 6..9
        let ch0 = (frame[6] as u16) | (((frame[7] & 0x0F) as u16) << 8);
        let ch1 = (((frame[7] >> 4) & 0x0F) as u16) | ((frame[8] as u16) << 4);
        assert_eq!(ch0, us_to_pxx2(1000));
        assert_eq!(ch1, us_to_pxx2(2000));
    }

    #[test]
    fn test_pxx2_failsafe_modes_and_accst_bind() {
        let chs = [1500u16; NUM_CHANNELS];
        let mut fs = [FAILSAFE_CH_HOLD; NUM_FAILSAFE_CHANNELS];
        fs[0] = FAILSAFE_CH_NOPULSE;
        fs[1] = 1000;
        let mut frame = [0u8; PXX2_FRAME_MAX_LEN];

        // Custom per-channel failsafe: CH1=0 (NoPulse), CH2=us_to_pxx2(1000), CH3=2047 (Hold)
        let len = build_channels_frame(
            &chs,
            IsrmSubProtocol::Access,
            3,
            false,
            true,
            FAILSAFE_MODE_CUSTOM,
            &fs,
            &mut frame,
        );
        assert_eq!(len, 32);
        assert_ne!(frame[4] & PXX2_CHANNELS_FLAG0_FAILSAFE, 0);
        let c0 = (frame[6] as u16) | (((frame[7] & 0x0F) as u16) << 8);
        let c1 = (((frame[7] >> 4) & 0x0F) as u16) | ((frame[8] as u16) << 4);
        let c2 = (frame[9] as u16) | (((frame[10] & 0x0F) as u16) << 8);
        assert_eq!(c0, 0);
        assert_eq!(c1, us_to_pxx2(1000));
        assert_eq!(c2, 2047);

        // Receiver failsafe mode suppresses FLAG0_FAILSAFE
        let _ = build_channels_frame(
            &chs,
            IsrmSubProtocol::Access,
            3,
            false,
            true,
            FAILSAFE_MODE_RECEIVER,
            &fs,
            &mut frame,
        );
        assert_eq!(frame[4] & PXX2_CHANNELS_FLAG0_FAILSAFE, 0);

        // ACCST D16 bind: Ch9-16 (bit 0) + No Telem (bit 1) -> 0xC0, rx_num = 5
        let blen = build_accst_bind_frame(0x03, 5, &mut frame);
        assert_eq!(blen, 17);
        assert_eq!(frame[3], PXX2_TYPE_ID_BIND);
        assert_eq!(frame[4], 0x01);
        assert_eq!(frame[13], 0xC0);
        assert_eq!(frame[14], 5);
    }

    #[test]
    fn test_pxx2_hw_info_register_bind_rx_settings_and_telemetry() {
        let mut st = Pxx2State::new();
        st.enabled = true;
        st.reg_id = format_reg_id(0x0001_A2B3);
        assert_eq!(&st.reg_id, b"FRX1A2B3");

        let mut wire = [0u8; PXX2_FRAME_MAX_LEN];

        // 1. HW Info response for TX (ISRM-S, HW 1.2.3, SW 2.1.6, EU/LBT)
        let hw_payload = [
            PXX2_HW_INFO_TX_ID,
            4,    // ISRM-S
            1,    // hw major
            0x23, // hw minor=2, rev=3
            2,    // sw major
            0x16, // sw minor=1, rev=6
            2,    // EU/LBT
            0x01,
        ];
        let n = encode_frame(PXX2_TYPE_C_MODULE, PXX2_TYPE_ID_HW_INFO, &hw_payload, &mut wire);
        for &b in &wire[..n] {
            feed_rx_byte(&mut st, b, 100);
        }
        assert!(st.hw_info.valid);
        assert_eq!(st.hw_info.module_name(), "ISRM-S");
        assert_eq!(st.hw_info.sw_ver, Pxx2Version { major: 2, minor: 1, revision: 6 });
        assert_eq!(st.hw_info.variant, Pxx2Variant::EuLbt);

        // 2. ACCESS Register handshake: RX advertises "ArcherR8", loop=0x05 -> Confirm -> Echo OK
        st.mode = Pxx2Mode::Register;
        st.reg_step = RegisterStep::WaitingRx;
        let mut reg0 = [0u8; 10];
        reg0[0] = 0x00;
        reg0[1..9].copy_from_slice(b"ArcherR8");
        reg0[9] = 0x05;
        let n = encode_frame(PXX2_TYPE_C_MODULE, PXX2_TYPE_ID_REGISTER, &reg0, &mut wire);
        for &b in &wire[..n] {
            feed_rx_byte(&mut st, b, 200);
        }
        assert_eq!(st.reg_step, RegisterStep::RxFound);
        assert_eq!(&st.reg_rx_name, b"ArcherR8");

        st.reg_step = RegisterStep::Confirming;
        let mut reg1 = [0u8; 17];
        reg1[0] = 0x01;
        reg1[1..9].copy_from_slice(b"ArcherR8");
        reg1[9..17].copy_from_slice(b"FRX1A2B3");
        let n = encode_frame(PXX2_TYPE_C_MODULE, PXX2_TYPE_ID_REGISTER, &reg1, &mut wire);
        for &b in &wire[..n] {
            feed_rx_byte(&mut st, b, 300);
        }
        assert_eq!(st.reg_step, RegisterStep::Ok);
        assert_eq!(st.mode, Pxx2Mode::Normal);

        // 3. ACCESS Bind handshake: RX discovery -> select -> Bind ack -> WaitAck
        st.mode = Pxx2Mode::BindAccess;
        st.bind_step = BindStep::Scanning;
        st.bind_rx_uid = 0;
        let mut b0 = [0u8; 9];
        b0[0] = 0x00;
        b0[1..9].copy_from_slice(b"ArcherR8");
        let n = encode_frame(PXX2_TYPE_C_MODULE, PXX2_TYPE_ID_BIND, &b0, &mut wire);
        for &b in &wire[..n] {
            feed_rx_byte(&mut st, b, 400);
        }
        assert_eq!(st.bind_candidate_count, 1);
        st.bind_selected_candidate = 0;
        st.bind_step = BindStep::Binding;
        b0[0] = 0x01;
        let n = encode_frame(PXX2_TYPE_C_MODULE, PXX2_TYPE_ID_BIND, &b0, &mut wire);
        for &b in &wire[..n] {
            feed_rx_byte(&mut st, b, 500);
        }
        assert_eq!(st.bind_step, BindStep::WaitAck);
        assert_eq!(&st.bound_rx_names[0], b"ArcherR8");

        // 4. RX Settings decode (FastPWM + F.Port + 4 PWM outputs)
        st.mode = Pxx2Mode::RxSettingsRead;
        let rxs = [
            0x00,
            PXX2_RX_SETTINGS_FLAG1_FASTPWM | PXX2_RX_SETTINGS_FLAG1_FPORT,
            0,
            1,
            2,
            3,
        ];
        let n = encode_frame(PXX2_TYPE_C_MODULE, PXX2_TYPE_ID_RX_SETTINGS, &rxs, &mut wire);
        for &b in &wire[..n] {
            feed_rx_byte(&mut st, b, 600);
        }
        assert!(st.rx_settings.valid);
        assert!(st.rx_settings.fast_pwm());
        assert!(st.rx_settings.fport());
        assert_eq!(st.rx_settings.outputs_count, 4);
        assert_eq!(&st.rx_settings.outputs_mapping[..4], &[0, 1, 2, 3]);
        assert_eq!(st.mode, Pxx2Mode::Normal);

        // 5. S.Port Telemetry (0xFE): RSSI=87 dB + VFR=98%
        let rssi_tlm = [0x00, 0x98, 0x10, 0x01, 0xF1, 87, 0, 0, 0];
        let n = encode_frame(PXX2_TYPE_C_MODULE, PXX2_TYPE_ID_TELEMETRY, &rssi_tlm, &mut wire);
        for &b in &wire[..n] {
            feed_rx_byte(&mut st, b, 700);
        }
        let vfr_tlm = [0x00, 0x98, 0x10, 0x10, 0xF0, 98, 0, 0, 0];
        let n = encode_frame(PXX2_TYPE_C_MODULE, PXX2_TYPE_ID_TELEMETRY, &vfr_tlm, &mut wire);
        for &b in &wire[..n] {
            feed_rx_byte(&mut st, b, 710);
        }
        assert!(st.telem.connected);
        assert_eq!(st.telem.rssi, 87);
        assert_eq!(st.telem.lq, 98);
    }
}
