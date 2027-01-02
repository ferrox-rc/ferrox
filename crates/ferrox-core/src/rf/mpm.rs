//! 4-in-1 Multi-Protocol Module (MPM) Catalog & Shared MULTI Serial Engine.
//!
//! Controls internal and external 4-in-1 / CC2500 MULTI-Modules via 100,000 baud `8E2` serial stream.
//! The genuine TI CC2500 protocol catalog lives separately in [`crate::rf::cc2500`]; both
//! [`Cc2500Protocol`] and [`MpmProtocol`] delegate 26/27-byte MULTI framing and bidirectional
//! telemetry decoding to this shared engine with zero duplicated state machines.

#![allow(static_mut_refs)]

use crate::board::BoardProfile;
use crate::mixer::NUM_CHANNELS;
pub use crate::rf::cc2500::{Cc2500Protocol, MultiProtoSpec};

/// UART baud index for 100,000 baud 8E2 (Even Parity, 2 Stop Bits) MULTI-Module stream.
pub const BAUD_IDX_MULTI_100K_8E2: u8 = crate::uart::BAUD_IDX_MULTI_100K_8E2;

/// MULTI-Module Wire Protocol IDs (authoritative per DIY-Multiprotocol-TX-Module `Multiprotocol.h`):
pub const MPM_PROTO_FLYSKY: u8 = 1;
pub const MPM_PROTO_HUBSAN: u8 = 2;
pub const MPM_PROTO_FRSKY_D: u8 = 3;
pub const MPM_PROTO_HISKY: u8 = 4;
pub const MPM_PROTO_V2X2: u8 = 5;
pub const MPM_PROTO_DSM: u8 = 6;
pub const MPM_PROTO_DEVO: u8 = 7;
pub const MPM_PROTO_YD717: u8 = 8;
pub const MPM_PROTO_KN: u8 = 9;
pub const MPM_PROTO_SYMAX: u8 = 10;
pub const MPM_PROTO_SLT: u8 = 11;
pub const MPM_PROTO_CX10: u8 = 12;
pub const MPM_PROTO_BAYANG: u8 = 14;
pub const MPM_PROTO_FRSKY_X: u8 = 15;
pub const MPM_PROTO_ESKY: u8 = 16;
pub const MPM_PROTO_MT99XX: u8 = 17;
pub const MPM_PROTO_MJXQ: u8 = 18;
pub const MPM_PROTO_SFHSS: u8 = 21;
pub const MPM_PROTO_FQ777: u8 = 23;
pub const MPM_PROTO_ASSAN: u8 = 24;
pub const MPM_PROTO_FRSKY_V: u8 = 25;
pub const MPM_PROTO_AFHDS2A: u8 = 28;
pub const MPM_PROTO_WK2X01: u8 = 30;
pub const MPM_PROTO_Q303: u8 = 31;
pub const MPM_PROTO_CABELL: u8 = 34;
pub const MPM_PROTO_ESKY150: u8 = 35;
pub const MPM_PROTO_H8_3D: u8 = 36;
pub const MPM_PROTO_CORONA: u8 = 37;
pub const MPM_PROTO_HITEC: u8 = 39;
pub const MPM_PROTO_WFLY: u8 = 40;
pub const MPM_PROTO_BUGS: u8 = 41;
pub const MPM_PROTO_TRAXXAS: u8 = 43;
pub const MPM_PROTO_E01X: u8 = 45;
pub const MPM_PROTO_V911S: u8 = 46;
pub const MPM_PROTO_GD00X: u8 = 47;
pub const MPM_PROTO_V761: u8 = 48;
pub const MPM_PROTO_KF606: u8 = 49;
pub const MPM_PROTO_REDPINE: u8 = 50;
pub const MPM_PROTO_HOTT: u8 = 57;
pub const MPM_PROTO_FX: u8 = 58;
pub const MPM_PROTO_PELIKAN: u8 = 60;
pub const MPM_PROTO_EAZYRC: u8 = 61;
pub const MPM_PROTO_XK: u8 = 62;
pub const MPM_PROTO_FRSKY_X2: u8 = 64;
pub const MPM_PROTO_FRSKY_R9: u8 = 65;
pub const MPM_PROTO_FRSKYL: u8 = 67;
pub const MPM_PROTO_SKYARTEC: u8 = 68;
pub const MPM_PROTO_ESKY150V2: u8 = 69;
pub const MPM_PROTO_JJRC345: u8 = 71;
pub const MPM_PROTO_Q90C: u8 = 72;
pub const MPM_PROTO_KYOSHO: u8 = 73;
pub const MPM_PROTO_RADIOLINK: u8 = 74;
pub const MPM_PROTO_RLINK: u8 = 74;
pub const MPM_PROTO_OMP: u8 = 77;
pub const MPM_PROTO_MLINK: u8 = 78;
pub const MPM_PROTO_WFLY2: u8 = 79;
pub const MPM_PROTO_E016HV2: u8 = 80;
pub const MPM_PROTO_LOLI: u8 = 82;
pub const MPM_PROTO_E129: u8 = 83;
pub const MPM_PROTO_JOYSWAY: u8 = 84;
pub const MPM_PROTO_E016H: u8 = 85;
pub const MPM_PROTO_LOSI: u8 = 89;
pub const MPM_PROTO_MT99XX2: u8 = 92;
pub const MPM_PROTO_KYOSHO2: u8 = 93;
pub const MPM_PROTO_SCORPIO: u8 = 94;
pub const MPM_PROTO_BLUEFLY: u8 = 95;
pub const MPM_PROTO_BUMBLEB: u8 = 96;
pub const MPM_PROTO_SGF22: u8 = 97;
pub const MPM_PROTO_KYOSHO3: u8 = 98;
pub const MPM_PROTO_XK2: u8 = 99;
pub const MPM_PROTO_YUXIANG: u8 = 100;
pub const MPM_PROTO_UDIRC: u8 = 101;
pub const MPM_PROTO_JIABAILE: u8 = 102;
pub const MPM_PROTO_H36: u8 = 103;
pub const MPM_PROTO_KAMTOM: u8 = 104;
pub const MPM_PROTO_SHENQI2: u8 = 105;
pub const MPM_PROTO_WL91X: u8 = 106;
pub const MPM_PROTO_WPL: u8 = 107;
pub const MPM_PROTO_ARES: u8 = 108;
pub const MPM_PROTO_MOFLY: u8 = 109;
pub const MPM_PROTO_FRSKY_A: u8 = 112;

/// Returns `true` if the MULTI-Module wire protocol supports TX-transmitted `MULTI_FAILSAFE`
/// frames (matches DIY-Multiprotocol-TX-Module `_Config.h` `FAILSAFE_ENABLE` list).
#[inline(always)]
pub const fn supports_failsafe(wire_id: u8) -> bool {
    matches!(
        wire_id,
        MPM_PROTO_FRSKY_X
            | MPM_PROTO_FRSKY_X2
            | MPM_PROTO_FRSKY_R9
            | MPM_PROTO_AFHDS2A
            | MPM_PROTO_SFHSS
            | MPM_PROTO_HOTT
            | MPM_PROTO_DEVO
            | MPM_PROTO_WK2X01
            | MPM_PROTO_HISKY
            | MPM_PROTO_MLINK
            | MPM_PROTO_WFLY
            | MPM_PROTO_WFLY2
            | MPM_PROTO_LOLI
    )
}

/// Authoritative 4-in-1 MPM protocol table across CC2500/A7105/CYRF6936/NRF24L01.
/// Indices `0..46` are preserved in exact order for backward compatibility with saved models.
pub const MPM_PROTOCOLS: &[MultiProtoSpec] = &[
    MultiProtoSpec { wire_id: MPM_PROTO_FRSKY_X, default_sub: 0, name: "FrSkyX" },
    MultiProtoSpec { wire_id: MPM_PROTO_FRSKY_X, default_sub: 2, name: "FrSkyX LBT" },
    MultiProtoSpec { wire_id: MPM_PROTO_FRSKY_X2, default_sub: 0, name: "FrSkyX2" },
    MultiProtoSpec { wire_id: MPM_PROTO_FRSKY_X2, default_sub: 2, name: "FrSkyX2 LBT" },
    MultiProtoSpec { wire_id: MPM_PROTO_FRSKY_D, default_sub: 0, name: "FrSkyD" },
    MultiProtoSpec { wire_id: MPM_PROTO_FRSKY_V, default_sub: 0, name: "FrSkyV" },
    MultiProtoSpec { wire_id: MPM_PROTO_AFHDS2A, default_sub: 0, name: "AFHDS2A" },
    MultiProtoSpec { wire_id: MPM_PROTO_FLYSKY, default_sub: 0, name: "FlySky" },
    MultiProtoSpec { wire_id: MPM_PROTO_DSM, default_sub: 3, name: "DSMX" },
    MultiProtoSpec { wire_id: MPM_PROTO_DSM, default_sub: 0, name: "DSM2" },
    MultiProtoSpec { wire_id: MPM_PROTO_SFHSS, default_sub: 0, name: "SFHSS" },
    MultiProtoSpec { wire_id: MPM_PROTO_HOTT, default_sub: 0, name: "HoTT" },
    MultiProtoSpec { wire_id: MPM_PROTO_CORONA, default_sub: 0, name: "Corona" },
    MultiProtoSpec { wire_id: MPM_PROTO_HITEC, default_sub: 0, name: "Hitec" },
    MultiProtoSpec { wire_id: MPM_PROTO_REDPINE, default_sub: 0, name: "Redpine" },
    MultiProtoSpec { wire_id: MPM_PROTO_DEVO, default_sub: 0, name: "Devo" },
    MultiProtoSpec { wire_id: MPM_PROTO_HUBSAN, default_sub: 0, name: "Hubsan" },
    MultiProtoSpec { wire_id: MPM_PROTO_BAYANG, default_sub: 0, name: "Bayang" },
    MultiProtoSpec { wire_id: MPM_PROTO_SYMAX, default_sub: 0, name: "SymaX" },
    MultiProtoSpec { wire_id: MPM_PROTO_SLT, default_sub: 0, name: "SLT" },
    MultiProtoSpec { wire_id: MPM_PROTO_RADIOLINK, default_sub: 0, name: "RadioLink" },
    MultiProtoSpec { wire_id: MPM_PROTO_MLINK, default_sub: 0, name: "M-Link" },
    MultiProtoSpec { wire_id: MPM_PROTO_OMP, default_sub: 0, name: "OMP" },
    MultiProtoSpec { wire_id: MPM_PROTO_SKYARTEC, default_sub: 0, name: "Skyartec" },
    MultiProtoSpec { wire_id: MPM_PROTO_RLINK, default_sub: 0, name: "RLINK" },
    // Extended 4-in-1 protocols (indices 25..46)
    MultiProtoSpec { wire_id: MPM_PROTO_HISKY, default_sub: 0, name: "HiSky" },
    MultiProtoSpec { wire_id: MPM_PROTO_V2X2, default_sub: 0, name: "V2x2" },
    MultiProtoSpec { wire_id: MPM_PROTO_YD717, default_sub: 0, name: "YD717" },
    MultiProtoSpec { wire_id: MPM_PROTO_KN, default_sub: 0, name: "KN" },
    MultiProtoSpec { wire_id: MPM_PROTO_CX10, default_sub: 0, name: "CX10" },
    MultiProtoSpec { wire_id: MPM_PROTO_MJXQ, default_sub: 0, name: "MJXq" },
    MultiProtoSpec { wire_id: MPM_PROTO_ASSAN, default_sub: 0, name: "Assan" },
    MultiProtoSpec { wire_id: MPM_PROTO_ESKY, default_sub: 0, name: "ESky" },
    MultiProtoSpec { wire_id: MPM_PROTO_FQ777, default_sub: 0, name: "FQ777" },
    MultiProtoSpec { wire_id: MPM_PROTO_E01X, default_sub: 0, name: "E01X" },
    MultiProtoSpec { wire_id: MPM_PROTO_V761, default_sub: 0, name: "V761" },
    MultiProtoSpec { wire_id: MPM_PROTO_KF606, default_sub: 0, name: "KF606" },
    MultiProtoSpec { wire_id: MPM_PROTO_FRSKY_R9, default_sub: 0, name: "FrSkyR9" },
    MultiProtoSpec { wire_id: MPM_PROTO_ESKY150, default_sub: 0, name: "ESky150" },
    MultiProtoSpec { wire_id: MPM_PROTO_PELIKAN, default_sub: 0, name: "Pelikan" },
    MultiProtoSpec { wire_id: MPM_PROTO_XK, default_sub: 0, name: "XK" },
    MultiProtoSpec { wire_id: MPM_PROTO_E016HV2, default_sub: 0, name: "E016Hv2" },
    MultiProtoSpec { wire_id: MPM_PROTO_JJRC345, default_sub: 0, name: "JJRC345" },
    MultiProtoSpec { wire_id: MPM_PROTO_Q90C, default_sub: 0, name: "Q90C" },
    MultiProtoSpec { wire_id: MPM_PROTO_FRSKYL, default_sub: 0, name: "FrSkyL" },
    MultiProtoSpec { wire_id: MPM_PROTO_KYOSHO, default_sub: 0, name: "Kyosho" },
    // Latest MPM v1.3.4+ protocols (indices 46+)
    MultiProtoSpec { wire_id: MPM_PROTO_FRSKY_A, default_sub: 0, name: "FrSkyA" },
    MultiProtoSpec { wire_id: MPM_PROTO_FRSKY_A, default_sub: 2, name: "FrSkyA LBT" },
    MultiProtoSpec { wire_id: MPM_PROTO_MT99XX, default_sub: 0, name: "MT99xx" },
    MultiProtoSpec { wire_id: MPM_PROTO_WK2X01, default_sub: 0, name: "WK2x01" },
    MultiProtoSpec { wire_id: MPM_PROTO_Q303, default_sub: 0, name: "Q303" },
    MultiProtoSpec { wire_id: MPM_PROTO_CABELL, default_sub: 0, name: "Cabell" },
    MultiProtoSpec { wire_id: MPM_PROTO_H8_3D, default_sub: 0, name: "H8_3D" },
    MultiProtoSpec { wire_id: MPM_PROTO_WFLY, default_sub: 0, name: "Wfly" },
    MultiProtoSpec { wire_id: MPM_PROTO_BUGS, default_sub: 0, name: "Bugs" },
    MultiProtoSpec { wire_id: MPM_PROTO_TRAXXAS, default_sub: 0, name: "Traxxas" },
    MultiProtoSpec { wire_id: MPM_PROTO_V911S, default_sub: 0, name: "V911S" },
    MultiProtoSpec { wire_id: MPM_PROTO_GD00X, default_sub: 0, name: "GD00x" },
    MultiProtoSpec { wire_id: MPM_PROTO_FX, default_sub: 0, name: "FX" },
    MultiProtoSpec { wire_id: MPM_PROTO_EAZYRC, default_sub: 0, name: "EazyRC" },
    MultiProtoSpec { wire_id: MPM_PROTO_ESKY150V2, default_sub: 0, name: "ESky150V2" },
    MultiProtoSpec { wire_id: MPM_PROTO_WFLY2, default_sub: 0, name: "Wfly2" },
    MultiProtoSpec { wire_id: MPM_PROTO_LOLI, default_sub: 0, name: "LoLi" },
    MultiProtoSpec { wire_id: MPM_PROTO_E129, default_sub: 0, name: "E129" },
    MultiProtoSpec { wire_id: MPM_PROTO_JOYSWAY, default_sub: 0, name: "Joysway" },
    MultiProtoSpec { wire_id: MPM_PROTO_E016H, default_sub: 0, name: "E016H" },
    MultiProtoSpec { wire_id: MPM_PROTO_LOSI, default_sub: 0, name: "Losi" },
    MultiProtoSpec { wire_id: MPM_PROTO_MT99XX2, default_sub: 0, name: "MT99xx2" },
    MultiProtoSpec { wire_id: MPM_PROTO_KYOSHO2, default_sub: 0, name: "Kyosho2" },
    MultiProtoSpec { wire_id: MPM_PROTO_SCORPIO, default_sub: 0, name: "Scorpio" },
    MultiProtoSpec { wire_id: MPM_PROTO_BLUEFLY, default_sub: 0, name: "BlueFly" },
    MultiProtoSpec { wire_id: MPM_PROTO_BUMBLEB, default_sub: 0, name: "BumbleB" },
    MultiProtoSpec { wire_id: MPM_PROTO_SGF22, default_sub: 0, name: "SGF22" },
    MultiProtoSpec { wire_id: MPM_PROTO_KYOSHO3, default_sub: 0, name: "Kyosho3" },
    MultiProtoSpec { wire_id: MPM_PROTO_XK2, default_sub: 0, name: "XK2" },
    MultiProtoSpec { wire_id: MPM_PROTO_YUXIANG, default_sub: 0, name: "YuXiang" },
    MultiProtoSpec { wire_id: MPM_PROTO_UDIRC, default_sub: 0, name: "UdiRC" },
    MultiProtoSpec { wire_id: MPM_PROTO_JIABAILE, default_sub: 0, name: "JiaBaiLe" },
    MultiProtoSpec { wire_id: MPM_PROTO_H36, default_sub: 0, name: "H36" },
    MultiProtoSpec { wire_id: MPM_PROTO_KAMTOM, default_sub: 0, name: "KamTom" },
    MultiProtoSpec { wire_id: MPM_PROTO_SHENQI2, default_sub: 0, name: "ShenQi2" },
    MultiProtoSpec { wire_id: MPM_PROTO_WL91X, default_sub: 0, name: "WL91x" },
    MultiProtoSpec { wire_id: MPM_PROTO_WPL, default_sub: 0, name: "WPL" },
    MultiProtoSpec { wire_id: MPM_PROTO_ARES, default_sub: 0, name: "Ares" },
    MultiProtoSpec { wire_id: MPM_PROTO_MOFLY, default_sub: 0, name: "MoFly" },
];

/// Return the ordered MPM sub-protocol labels for `wire_id`, or an empty slice if the protocol
/// has only a single fixed sub-protocol.
pub const fn sub_protocols_for(wire_id: u8) -> &'static [&'static str] {
    match wire_id {
        MPM_PROTO_FLYSKY => &["FlySky", "V9x9", "V6x6", "V912", "CX20"],
        MPM_PROTO_HUBSAN => &["H107", "H301", "H501"],
        MPM_PROTO_FRSKY_D => &["D8", "Cloned"],
        MPM_PROTO_HISKY => &["HiSky", "HK310"],
        MPM_PROTO_V2X2 => &["V2x2", "JXD506", "MR101"],
        MPM_PROTO_DSM => &["DSM2 22", "DSM2 11", "DSMX 22", "DSMX 11", "AUTO", "DSMR"],
        MPM_PROTO_YD717 => &["YD717", "SkyWlkr", "SymaX4", "XinXun", "NiHui"],
        MPM_PROTO_KN => &["WLtoys", "FeiLun"],
        MPM_PROTO_SYMAX => &["SymaX", "SymaX5C"],
        MPM_PROTO_SLT => &["V1_6CH", "V2_8CH", "Q100", "Q200", "MR100"],
        MPM_PROTO_CX10 => &["Green", "Blue", "DM007", "JC3015A", "JC3015B", "MK33041"],
        MPM_PROTO_BAYANG => &["Bayang", "H8S3D", "X16_AH", "IRDrone", "DHD_D4", "QX100"],
        MPM_PROTO_FRSKY_X | MPM_PROTO_FRSKY_X2 => {
            &["CH_16", "CH_8", "EU_16", "EU_8", "Cloned", "Cloned8"]
        }
        MPM_PROTO_FRSKY_A => &["CH_16", "CH_8", "EU_16", "EU_8"],
        MPM_PROTO_MJXQ => &["WLH08", "X600", "X800", "H26D", "E010", "H26WH", "Phoenix"],
        MPM_PROTO_AFHDS2A => &[
            "PWM+iBUS", "PPM+iBUS", "PWM+SBUS", "PPM+SBUS", "PWM+iB16", "PPM+iB16",
        ],
        MPM_PROTO_ESKY => &["Std", "ET4"],
        MPM_PROTO_CORONA => &["V1", "V2", "FD_V3"],
        MPM_PROTO_HITEC => &["OPT_FW", "OPT_HUB", "MINIMA"],
        MPM_PROTO_E01X => &["E012", "E015", "E016H"],
        MPM_PROTO_V761 => &["3CH", "4CH", "TopRC"],
        MPM_PROTO_KF606 => &["KF606", "MIG320"],
        MPM_PROTO_REDPINE => &["FAST", "SLOW"],
        MPM_PROTO_FRSKY_R9 => &[
            "915MHz", "868MHz", "915_8ch", "868_8ch", "FCC", "EU", "FCC_8ch", "EU_8ch",
        ],
        MPM_PROTO_ESKY150 => &["4CH", "7CH"],
        MPM_PROTO_HOTT => &["SYNC", "NO_SYNC"],
        MPM_PROTO_PELIKAN => &["Pro", "Lite", "SCX24"],
        MPM_PROTO_XK => &["X450", "X420"],
        MPM_PROTO_JJRC345 => &["JJRC345", "SkyTmbl"],
        MPM_PROTO_RADIOLINK => &["Surface", "Air", "DumboRC"],
        MPM_PROTO_FRSKYL => &["LR12", "LR12_6c"],
        MPM_PROTO_KYOSHO => &["FHSS", "Hype"],
        _ => &[],
    }
}

/// Resolve the effective wire sub-protocol index for `spec` given stored `sub_override`
/// (`ModelConfig::rx_out_mode`) and D16 `ch8_mode` flag.
#[inline]
pub const fn resolve_sub_proto(spec: &MultiProtoSpec, sub_override: u8, ch8_mode: bool) -> u8 {
    let subs = sub_protocols_for(spec.wire_id);
    if subs.is_empty() {
        spec.default_sub
    } else {
        let base = if (sub_override as usize) < subs.len() {
            sub_override
        } else {
            spec.default_sub
        };
        if is_d16_protocol(spec.wire_id) && ch8_mode {
            base | 0x01
        } else {
            base
        }
    }
}

/// 4-in-1 Multi-Protocol Module selector (stored in `ModelConfig::rx_serial_proto` when `RfProtocol::Mpm`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MpmProtocol(u8);

impl MpmProtocol {
    pub const COUNT: u8 = MPM_PROTOCOLS.len() as u8;

    #[inline(always)]
    pub const fn from_u8(val: u8) -> Self {
        if val < Self::COUNT {
            Self(val)
        } else {
            Self(0)
        }
    }

    #[inline(always)]
    pub const fn as_u8(self) -> u8 {
        self.0
    }

    #[inline(always)]
    pub const fn spec(self) -> &'static MultiProtoSpec {
        &MPM_PROTOCOLS[self.0 as usize]
    }

    #[inline(always)]
    pub const fn name(self) -> &'static str {
        self.spec().name
    }

    #[inline(always)]
    pub const fn mpm_proto_id(self) -> u8 {
        self.spec().wire_id
    }

    #[inline(always)]
    pub const fn default_sub_proto(self) -> u8 {
        self.spec().default_sub
    }

    #[inline(always)]
    pub const fn next(self) -> Self {
        Self((self.0 + 1) % Self::COUNT)
    }

    #[inline(always)]
    pub const fn prev(self) -> Self {
        Self((self.0 + Self::COUNT - 1) % Self::COUNT)
    }
}

/// Decoded Telemetry state from MPM / CC2500 S.Port, Hub, HoTT, AFHDS2A, M-Link, Bayang, Devo, Hitec, or RadioLink stream.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct MpmTelemetry {
    pub connected: bool,
    pub has_module_status: bool,
    pub status_flags: u8,
    pub fw_ver: [u8; 4],
    pub rssi: u8,
    pub lq: u8,
    pub tx_rssi: u8,
    pub tx_lqi: u8,
    pub rx_batt_mv: u16,
    pub current_ma: u16,
    pub capacity_mah: u32,
    pub cell_min_mv: u16,
    pub alt_m: i16,
    pub alt_dm: i16,
    pub vspeed_cms: i16,
    pub has_vspeed: bool,
    pub rpm: u16,
    pub temp_c_x10: i16,
    pub gps_satellites: u8,
    pub gps_speed_kmh_x10: u16,
    pub gps_heading_cdeg: u16,
    pub gps_alt_m: i16,
    pub gps_alt_offset_m: i16,
    pub gps_alt_offset_set: bool,
    pub last_rssi_ms: u32,
    pub last_rx_batt_ms: u32,
    pub last_current_ms: u32,
    pub last_alt_ms: u32,
    pub last_vspd_ms: u32,
    pub last_rpm_ms: u32,
    pub last_temp_ms: u32,
    pub last_gps_ms: u32,
    pub packets_sent: u16,
    pub packets_received: u16,
}

impl MpmTelemetry {
    #[inline(always)]
    pub const fn gps_alt_rel_m(&self) -> i16 {
        if self.gps_alt_offset_set {
            self.gps_alt_m.saturating_sub(self.gps_alt_offset_m)
        } else {
            self.gps_alt_m
        }
    }

    pub const fn new() -> Self {
        Self {
            connected: false,
            has_module_status: false,
            status_flags: 0,
            fw_ver: [0; 4],
            rssi: 0,
            lq: 0,
            tx_rssi: 0,
            tx_lqi: 0,
            rx_batt_mv: 0,
            current_ma: 0,
            capacity_mah: 0,
            cell_min_mv: 0,
            alt_m: 0,
            alt_dm: 0,
            vspeed_cms: 0,
            has_vspeed: false,
            rpm: 0,
            temp_c_x10: 0,
            gps_satellites: 0,
            gps_speed_kmh_x10: 0,
            gps_heading_cdeg: 0,
            gps_alt_m: 0,
            gps_alt_offset_m: 0,
            gps_alt_offset_set: false,
            last_rssi_ms: 0,
            last_rx_batt_ms: 0,
            last_current_ms: 0,
            last_alt_ms: 0,
            last_vspd_ms: 0,
            last_rpm_ms: 0,
            last_temp_ms: 0,
            last_gps_ms: 0,
            packets_sent: 0,
            packets_received: 0,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum RxParseState {
    Idle,
    GotM,
    GotP,
    GotType(u8),
    Payload {
        pkt_type: u8,
        expected_len: u8,
        idx: u8,
    },
}

/// Returns `true` if `wire_id` is a FrSky D16 protocol (`FrSkyX` or `FrSkyX2`) supporting
/// Multi v1.3+ D16 bind options (Ch1-8 / Ch9-16, Telemetry ON / OFF).
#[inline(always)]
pub const fn is_d16_protocol(wire_id: u8) -> bool {
    wire_id == MPM_PROTO_FRSKY_X || wire_id == MPM_PROTO_FRSKY_X2
}

/// Human-readable label for FrSky D16 bind option (`0..=3`).
#[inline(always)]
pub const fn d16_bind_opt_name(opt: u8) -> &'static str {
    match opt & 0x03 {
        0 => "1-8 Tel ON",
        1 => "1-8 Tel OFF",
        2 => "9-16 Tel ON",
        _ => "9-16 Tel OFF",
    }
}

static mut MPM_ENABLED: bool = false;
static mut MPM_TELEM: MpmTelemetry = MpmTelemetry::new();
static mut LAST_TX_MS: u32 = 0;
static mut LAST_RX_PACKET_MS: u32 = 0;
static mut BIND_START_MS: u32 = 0;
static mut PREV_BIND_REQ: bool = false;
static mut BIND_CONFIRMED_BY_MODULE: bool = false;
static mut RX_STATE: RxParseState = RxParseState::Idle;
static mut RX_PAYLOAD: [u8; 40] = [0; 40];

/// Bidirectional MPM v1.3+ frame extension trailer (1..8 bytes appended after Byte 26,
/// gated on `fw_ver.minor >= 3` and `(status_flags & 0x80) == 0` per EdgeTX `pulses/multi.cpp:179`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum MpmExtOutbox {
    None,
    /// Transmit `len` (`1..=8`) bytes once on the next eligible MPM frame, then clear.
    OneShot([u8; 8], u8),
    /// Transmit 1 byte on every eligible MPM frame until cleared (Graupner HoTT text mode).
    ContinuousByte(u8),
}

static mut EXT_OUTBOX: MpmExtOutbox = MpmExtOutbox::None;

/// Whether a MULTI-Module's firmware knows extended v1.3+ frame trailers at all. Before
/// the first `0x01` status packet (or on a simplex link) there is nothing to go on, so
/// assume it does.
#[inline]
pub const fn module_fw_has_ext_trailer(has_module_status: bool, fw_ver: [u8; 4]) -> bool {
    !has_module_status || fw_ver[0] > 1 || (fw_ver[0] == 1 && fw_ver[1] >= 3)
}

/// Whether a MULTI-Module with this `0x01` status can take an extended v1.3+ frame
/// trailer right now: firmware 1.3 or later, and the buffer-full flag (`0x80`) clear.
/// Shared by the MPM route and the dedicated DSM route (`dsm::update_link`).
#[inline]
pub const fn module_accepts_ext_trailer(
    has_module_status: bool,
    fw_ver: [u8; 4],
    status_flags: u8,
) -> bool {
    if !has_module_status {
        return true;
    }
    let buf_full = (status_flags & 0x80) != 0;
    module_fw_has_ext_trailer(has_module_status, fw_ver) && !buf_full
}

/// Returns `true` when the connected MULTI-Module can accept an extended v1.3+ frame trailer.
#[inline]
pub fn can_send_ext_trailer() -> bool {
    unsafe {
        module_accepts_ext_trailer(
            MPM_TELEM.has_module_status,
            MPM_TELEM.fw_ver,
            MPM_TELEM.status_flags,
        )
    }
}

/// Returns `true` if no `OneShot` MPM extension payload is still waiting to be transmitted.
#[inline]
pub fn is_ext_oneshot_idle() -> bool {
    unsafe { !matches!(EXT_OUTBOX, MpmExtOutbox::OneShot(_, _)) }
}

/// Queue a 1..8 byte `OneShot` MPM v1.3+ extended payload (used by S.Port push & `LuaPipe`).
pub fn queue_ext_oneshot(bytes: &[u8]) -> bool {
    if bytes.is_empty() || bytes.len() > 8 {
        return false;
    }
    unsafe {
        if matches!(EXT_OUTBOX, MpmExtOutbox::OneShot(_, _)) {
            return false;
        }
        let mut buf = [0u8; 8];
        buf[..bytes.len()].copy_from_slice(bytes);
        EXT_OUTBOX = MpmExtOutbox::OneShot(buf, bytes.len() as u8);
        true
    }
}

/// Set or update a continuous 1-byte MPM v1.3+ trailer (used by Graupner HoTT text-mode keys).
pub fn set_ext_continuous_byte(byte: u8) {
    unsafe {
        EXT_OUTBOX = MpmExtOutbox::ContinuousByte(byte);
    }
}

/// Clear any pending or continuous MPM v1.3+ extension trailer.
pub fn clear_ext_outbox() {
    unsafe {
        EXT_OUTBOX = MpmExtOutbox::None;
    }
}

/// Drain the next MPM v1.3+ trailer into `dst` (`0..=8` bytes).
fn pop_ext_trailer_if_ready(binding: bool, dst: &mut [u8; 8]) -> usize {
    if binding || !can_send_ext_trailer() {
        return 0;
    }
    unsafe {
        match EXT_OUTBOX {
            MpmExtOutbox::None => 0,
            MpmExtOutbox::OneShot(buf, len) => {
                let n = (len as usize).min(8);
                dst[..n].copy_from_slice(&buf[..n]);
                EXT_OUTBOX = MpmExtOutbox::None;
                n
            }
            MpmExtOutbox::ContinuousByte(b) => {
                dst[0] = b;
                1
            }
        }
    }
}

/// Enable or disable MPM protocol state (UART routing and module power are owned by `uart::configure_route`).
pub fn set_enabled(enabled: bool) {
    unsafe {
        if enabled != MPM_ENABLED {
            MPM_ENABLED = enabled;
            if !enabled {
                MPM_TELEM = MpmTelemetry::new();
                LAST_TX_MS = 0;
                LAST_RX_PACKET_MS = 0;
                BIND_START_MS = 0;
                PREV_BIND_REQ = false;
                BIND_CONFIRMED_BY_MODULE = false;
                RX_STATE = RxParseState::Idle;
                EXT_OUTBOX = MpmExtOutbox::None;
            }
        }
    }
}

/// Returns true if the MPM serial driver is currently active.
pub fn is_enabled() -> bool {
    unsafe { MPM_ENABLED }
}

/// Retrieve a copy of the latest MPM telemetry state.
pub fn get_telemetry() -> MpmTelemetry {
    unsafe { MPM_TELEM }
}

/// Reset accumulated/stale MPM telemetry state.
pub fn reset_telemetry() {
    unsafe {
        MPM_TELEM = MpmTelemetry::new();
    }
}

static mut LAST_SPEC: Option<&'static MultiProtoSpec> = None;
static mut LAST_SUB_OVERRIDE: u8 = 0;
static mut LAST_CHS: [u16; NUM_CHANNELS] = [1500; NUM_CHANNELS];
static mut LAST_RX_FLAGS: u8 = 0;
static mut LAST_FREQ_TUNE: i8 = 0;
static mut LAST_BIND_REQ: bool = false;
static mut LAST_RANGE_CHECK: bool = false;
static mut LAST_TARGET_FLAGS: u8 = 0;
static mut LAST_FAILSAFE_MODE: u8 = 0;
static mut LAST_FAILSAFE_CHS: [u16; crate::storage::NUM_FAILSAFE_CHANNELS] =
    [crate::storage::FAILSAFE_CH_HOLD; crate::storage::NUM_FAILSAFE_CHANNELS];
static mut FS_COUNTER: u16 = 0;

/// Periodic MPM/CC2500 serial frame transmission (`~111 Hz` / `9 ms` interval).
///
/// `sub_proto_override` is `ModelConfig::rx_out_mode`; `raw_mpm_rx_flags` is `ModelConfig::mpm_rx_num`
/// (`bits 3:0` = rx_num, `5:4` = d16_bind_opt, `6` = low_power, `7` = ch8_mode);
/// `raw_target_flags` is `ModelConfig::rf_module_target` (`bit 0` = external_bay, `1` = autobind);
/// `failsafe_mode` is `0` Hold, `1` Custom, `2` No Pulses, `3` Receiver (skip TX failsafe frames).
#[allow(clippy::too_many_arguments)]
pub fn update_link(
    now_ms: u32,
    channels_us: &[u16; NUM_CHANNELS],
    spec: &'static MultiProtoSpec,
    sub_proto_override: u8,
    raw_mpm_rx_flags: u8,
    freq_tune: i8,
    bind_req: bool,
    range_check: bool,
    raw_target_flags: u8,
    failsafe_mode: u8,
    failsafe_channels: &[u16; crate::storage::NUM_FAILSAFE_CHANNELS],
) {
    unsafe {
        if !MPM_ENABLED {
            return;
        }

        if LAST_FAILSAFE_MODE != failsafe_mode || LAST_FAILSAFE_CHS != *failsafe_channels {
            LAST_FAILSAFE_MODE = failsafe_mode;
            LAST_FAILSAFE_CHS = *failsafe_channels;
            FS_COUNTER = 0;
        }

        if crate::board::ActiveBoard::HAS_EXTERNAL_MODULE_BAY {
            LAST_SPEC = Some(spec);
            LAST_SUB_OVERRIDE = sub_proto_override;
            LAST_CHS = *channels_us;
            LAST_RX_FLAGS = raw_mpm_rx_flags;
            LAST_FREQ_TUNE = freq_tune;
            LAST_BIND_REQ = bind_req;
            LAST_RANGE_CHECK = range_check;
            LAST_TARGET_FLAGS = raw_target_flags;
        }

        if bind_req && !PREV_BIND_REQ {
            BIND_START_MS = now_ms.max(1);
            BIND_CONFIRMED_BY_MODULE = false;
        } else if !bind_req {
            BIND_START_MS = 0;
            BIND_CONFIRMED_BY_MODULE = false;
        }
        PREV_BIND_REQ = bind_req;

        // Auto-complete bind after 30 seconds fallback (enough for two-step FrSkyA
        // Register + RX power-cycle + Bind; module status auto-exits earlier on completion)
        let binding = if bind_req {
            if BIND_START_MS != 0 && now_ms.wrapping_sub(BIND_START_MS) >= 30_000 {
                crate::rf::set_bind_mode(false);
                BIND_START_MS = 0;
                BIND_CONFIRMED_BY_MODULE = false;
                false
            } else {
                true
            }
        } else {
            false
        };

        if now_ms.wrapping_sub(LAST_TX_MS) >= 9 {
            LAST_TX_MS = now_ms;
            let rx_num = raw_mpm_rx_flags & 0x0F;
            let d16_bind_opt = (raw_mpm_rx_flags >> 4) & 0x03;
            let low_power = (raw_mpm_rx_flags & 0x40) != 0;
            let ch8_mode = (raw_mpm_rx_flags & 0x80) != 0;
            let external_bay = (raw_target_flags & 0x01) != 0;
            let autobind = (raw_target_flags & 0x02) != 0;
            let sub_proto = resolve_sub_proto(spec, sub_proto_override, ch8_mode);

            let send_failsafe = supports_failsafe(spec.wire_id)
                && failsafe_mode != crate::storage::FAILSAFE_MODE_RECEIVER
                && !binding
                && FS_COUNTER == 0;
            FS_COUNTER = (FS_COUNTER + 1) % 1000;

            let mut frame = [0u8; 36];
            let mut base = [0u8; 28];
            let mut len = pack_mpm_frame(
                channels_us,
                spec,
                sub_proto,
                rx_num,
                freq_tune,
                binding,
                range_check,
                external_bay,
                d16_bind_opt,
                low_power,
                autobind,
                send_failsafe,
                failsafe_mode,
                failsafe_channels,
                &mut base,
            );
            frame[..len].copy_from_slice(&base[..len]);
            // Forward Programming: hand a pending command to the one-shot trailer
            // below, so it goes out in the same burst as this frame. The engine ticks
            // on every DSM frame so its retry and keep-alive timers keep running while
            // the module is busy; only handing the command over waits for the module.
            #[cfg(feature = "dsm-fwd-prog")]
            if spec.wire_id == MPM_PROTO_DSM && len == 27 && !binding {
                let engine = crate::dsm::get_config_engine();
                if !module_fw_has_ext_trailer(MPM_TELEM.has_module_status, MPM_TELEM.fw_ver) {
                    engine.mark_unsupported();
                }
                engine.poll_tick(now_ms);
                if can_send_ext_trailer() && is_ext_oneshot_idle() {
                    if let Some(cmd) = engine.tx_pending_cmd.take() {
                        queue_ext_oneshot(&crate::dsm::fwd_prog_trailer(&cmd));
                    }
                }
            }
            if len == 27 {
                let mut ext = [0u8; 8];
                let ext_len = pop_ext_trailer_if_ready(binding, &mut ext);
                if ext_len > 0 {
                    frame[27..27 + ext_len].copy_from_slice(&ext[..ext_len]);
                    len += ext_len;
                }
            }
            crate::uart::write_bytes(&frame[..len]);
            MPM_TELEM.packets_sent = MPM_TELEM.packets_sent.wrapping_add(1);
        }
    }
}

/// Keep the 9 ms MPM RC link alive during synchronous SD card / EEPROM I/O bursts.
pub fn pump_if_due(now_ms: u32) {
    unsafe {
        if !MPM_ENABLED || now_ms.wrapping_sub(LAST_TX_MS) < 9 {
            return;
        }
        let Some(spec) = LAST_SPEC else {
            return;
        };
        let chs = LAST_CHS;
        let fs_chs = LAST_FAILSAFE_CHS;
        update_link(
            now_ms,
            &chs,
            spec,
            LAST_SUB_OVERRIDE,
            LAST_RX_FLAGS,
            LAST_FREQ_TUNE,
            LAST_BIND_REQ,
            LAST_RANGE_CHECK,
            LAST_TARGET_FLAGS,
            LAST_FAILSAFE_MODE,
            &fs_chs,
        );
    }
}

/// Poll incoming UART bytes and decode `MULTI_TELEMETRY` (`'M'`, `'P'`, `type`, `len`, `data...`).
pub fn poll_telemetry(now_ms: u32) {
    unsafe {
        if !MPM_ENABLED {
            return;
        }

        let mut budget = 128u8;
        while budget > 0 {
            budget -= 1;
            let Some(b) = crate::uart::read_byte() else {
                break;
            };
            feed_telemetry_byte(b, now_ms, &mut MPM_TELEM, &mut RX_STATE, &mut RX_PAYLOAD);
            if MPM_TELEM.connected {
                LAST_RX_PACKET_MS = now_ms;
            }
        }

        if LAST_RX_PACKET_MS != 0 && now_ms.wrapping_sub(LAST_RX_PACKET_MS) > 2000 {
            MPM_TELEM.connected = false;
            MPM_TELEM.rssi = 0;
            MPM_TELEM.lq = 0;
        }
    }
}

/// Feed a single byte into the `MULTI_TELEMETRY` (`MP`) state machine.
fn feed_telemetry_byte(
    b: u8,
    now_ms: u32,
    telem: &mut MpmTelemetry,
    state: &mut RxParseState,
    buf: &mut [u8; 40],
) {
    match *state {
        RxParseState::Idle => {
            if b == b'M' {
                *state = RxParseState::GotM;
            }
        }
        RxParseState::GotM => {
            if b == b'P' {
                *state = RxParseState::GotP;
            } else if b == b'M' {
                *state = RxParseState::GotM;
            } else {
                *state = RxParseState::Idle;
            }
        }
        RxParseState::GotP => {
            if (1..=0x15).contains(&b) {
                *state = RxParseState::GotType(b);
            } else {
                *state = RxParseState::Idle;
            }
        }
        RxParseState::GotType(pkt_type) => {
            if b > 0 && (b as usize) <= buf.len() {
                *state = RxParseState::Payload {
                    pkt_type,
                    expected_len: b,
                    idx: 0,
                };
            } else {
                *state = RxParseState::Idle;
            }
        }
        RxParseState::Payload {
            pkt_type,
            expected_len,
            idx,
        } => {
            buf[idx as usize] = b;
            let next_idx = idx + 1;
            if next_idx >= expected_len {
                process_mpm_packet(pkt_type, &buf[..expected_len as usize], now_ms, telem);
                *state = RxParseState::Idle;
            } else {
                *state = RxParseState::Payload {
                    pkt_type,
                    expected_len,
                    idx: next_idx,
                };
            }
        }
    }
}

/// Decode an 8-byte FrSky S.Port telemetry payload (`[phys_id, prim=0x10, app_lo, app_hi, v0..v3]`),
/// shared by Multi-Protocol (`0x02`) and native FrSky ISRM `PXX2` (`0x01/0xFE`) telemetry streams.
pub(crate) fn parse_sport_frame(
    payload: &[u8],
    telem: &mut MpmTelemetry,
    now_ms: u32,
    mpm_packed_rssi: bool,
) {
    if payload.len() < 8 {
        return;
    }
    #[cfg(any(feature = "rx-cfg-frsky-gyro", test))]
    if payload[1] == 0x32 {
        let app_id = u16::from_le_bytes([payload[2], payload[3]]);
        let val = u32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]);
        crate::rx_config::sport::record_rx_reply(payload[0], payload[1], app_id, val);
        return;
    }
    if payload[1] != 0x10 {
        return;
    }
    let app_id = u16::from_le_bytes([payload[2], payload[3]]);
    let val_u32 = u32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]);
    let val_i32 = val_u32 as i32;
    telem.connected = true;
    telem.packets_received = telem.packets_received.wrapping_add(1);

    match app_id {
        // FrSky ACCESS Valid Frame Rate (VFR, 0..100%)
        0xF010 => {
            let vfr = (val_u32 & 0xFF).min(100) as u8;
            telem.lq = vfr;
            telem.tx_lqi = vfr;
            telem.last_rssi_ms = now_ms;
        }
        // RSSI (+ MPM TX_RSSI (2x dB -> >> 1) & TX_LQI (%) when packed by Multi-Module)
        0xF101 => {
            let rssi = (val_u32 & 0xFF).min(100) as u8;
            telem.rssi = rssi;
            if mpm_packed_rssi {
                telem.lq = rssi;
                telem.tx_rssi = (((val_u32 >> 8) & 0xFF) >> 1).min(100) as u8;
                telem.tx_lqi = ((val_u32 >> 24) & 0xFF).min(100) as u8;
            } else if telem.tx_lqi == 0 {
                telem.lq = rssi;
            }
            telem.last_rssi_ms = now_ms;
        }
        // RxBatt / A1 (0.05176V per count -> ~52 mV per count)
        0xF104 | 0xF102 => {
            let raw = val_u32 & 0xFF;
            telem.rx_batt_mv = ((raw * 13200) / 255) as u16;
            telem.last_rx_batt_ms = now_ms;
        }
        // A2 voltage (fallback if RxBatt not yet populated)
        0xF103 => {
            if telem.rx_batt_mv == 0 {
                let raw = val_u32 & 0xFF;
                telem.rx_batt_mv = ((raw * 13200) / 255) as u16;
                telem.last_rx_batt_ms = now_ms;
            }
        }
        // FCS Current (0.1 A units -> mA)
        0x0200..=0x020F => {
            telem.current_ma = (val_u32.saturating_mul(100)).min(u16::MAX as u32) as u16;
            telem.last_current_ms = now_ms;
        }
        // VFAS (0.01V)
        0x0210..=0x021F => {
            telem.rx_batt_mv = (val_u32.saturating_mul(10)).min(65535) as u16;
            telem.last_rx_batt_ms = now_ms;
        }
        // FLVSS Cell Voltages (packed 12-bit pairs in 2 mV units)
        0x0300..=0x030F => {
            let c1_mv = (((val_u32 >> 8) & 0x0FFF) * 2) as u16;
            let c2_mv = (((val_u32 >> 20) & 0x0FFF) * 2) as u16;
            let mut min_c = telem.cell_min_mv;
            for c_mv in [c1_mv, c2_mv] {
                if (1000..=5000).contains(&c_mv) && (min_c == 0 || c_mv < min_c) {
                    min_c = c_mv;
                }
            }
            telem.cell_min_mv = min_c;
        }
        // Baro Altitude (cm)
        0x0100..=0x010F => {
            telem.alt_dm = (val_i32 / 10).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
            telem.alt_m = (val_i32 / 100).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
            telem.last_alt_ms = now_ms;
        }
        // Vario Vertical Speed (cm/s)
        0x0110..=0x011F => {
            telem.vspeed_cms = val_i32.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
            telem.has_vspeed = true;
            telem.last_vspd_ms = now_ms;
        }
        // Temperature T1 (°C)
        0x0400..=0x040F => {
            telem.temp_c_x10 = (val_i32.saturating_mul(10))
                .clamp(i16::MIN as i32, i16::MAX as i32)
                as i16;
            telem.last_temp_ms = now_ms;
        }
        // RPM
        0x0500..=0x050F => {
            telem.rpm = val_u32.min(65535) as u16;
            telem.last_rpm_ms = now_ms;
        }
        // Fuel / Capacity (mAh or %)
        0x0600..=0x060F => {
            telem.capacity_mah = val_u32;
        }
        // GPS Altitude (cm MSL) with auto-offset latching
        0x0820..=0x082F => {
            let alt_m = (val_i32 / 100).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
            telem.gps_alt_m = alt_m;
            if !telem.gps_alt_offset_set && val_i32 != 0 {
                telem.gps_alt_offset_m = alt_m;
                telem.gps_alt_offset_set = true;
            }
            telem.last_gps_ms = now_ms;
        }
        // GPS Ground Speed (0.001 knots -> 0.1 km/h: * 1852 / 100_000 ~= * 1214 >> 16)
        0x0830..=0x083F => {
            telem.gps_speed_kmh_x10 =
                ((val_u32.min(3_500_000) * 1214) >> 16).min(u16::MAX as u32) as u16;
            telem.last_gps_ms = now_ms;
        }
        // GPS Course / Heading (0.01 deg)
        0x0840..=0x084F => {
            telem.gps_heading_cdeg = (val_u32 % 36000) as u16;
            telem.last_gps_ms = now_ms;
        }
        _ => {}
    }
}

/// Decode a complete `MULTI_TELEMETRY` payload by type.
pub fn process_mpm_packet(pkt_type: u8, payload: &[u8], now_ms: u32, telem: &mut MpmTelemetry) {
    match pkt_type {
        // 0x01: Multi-Module status packet (flags, major, minor, revision, patch)
        // Flags: 0x01=InputDetected, 0x02=SerialMode, 0x04=ProtoValid, 0x08=Binding
        0x01 => {
            if !payload.is_empty() {
                telem.has_module_status = true;
                telem.status_flags = payload[0];
                if payload.len() >= 5 {
                    telem.fw_ver = [payload[1], payload[2], payload[3], payload[4]];
                }
                let in_bind = (payload[0] & 0x08) != 0;
                unsafe {
                    if in_bind && BIND_START_MS != 0 && PREV_BIND_REQ {
                        BIND_CONFIRMED_BY_MODULE = true;
                    } else if !in_bind && BIND_CONFIRMED_BY_MODULE && PREV_BIND_REQ {
                        // Module confirmed bind entry and subsequently finished binding
                        crate::rf::set_bind_mode(false);
                        BIND_CONFIRMED_BY_MODULE = false;
                    }
                }
            }
        }
        // 0x02: FrSky S.Port telemetry frame (9 bytes: phys_id, prim=0x10/0x32, app_lo, app_hi, v0..v3, crc)
        0x02 => {
            parse_sport_frame(payload, telem, now_ms, true);
        }
        // 0x03: FrSky Hub / D8 link telemetry (9 bytes: 0xFE, a1, a2, rx_rssi, tx_rssi*2, rx_lqi, tx_lqi, ...)
        0x03 => {
            if payload.len() >= 5 && payload[0] == 0xFE {
                let a1 = payload[1] as u32;
                let rx_rssi = payload[3].min(100);
                let tx_rssi = (payload[4] >> 1).min(100);
                let tx_lqi = if payload.len() >= 7 {
                    payload[6].min(100)
                } else {
                    0
                };
                telem.connected = rx_rssi > 0;
                telem.rssi = rx_rssi;
                telem.lq = rx_rssi;
                telem.tx_rssi = tx_rssi;
                telem.tx_lqi = tx_lqi;
                if telem.connected {
                    telem.last_rssi_ms = now_ms;
                }
                telem.rx_batt_mv = ((a1 * 13200) / 255) as u16;
                telem.last_rx_batt_ms = now_ms;
                telem.packets_received = telem.packets_received.wrapping_add(1);
            }
        }
        // 0x05: FrSky Hub user data frames (0x5E, id, lo, hi, ...)
        0x05 => {
            let mut i = 0usize;
            while i + 3 < payload.len() {
                if payload[i] == 0x5E {
                    let id = payload[i + 1];
                    let raw_u16 = u16::from_le_bytes([payload[i + 2], payload[i + 3]]);
                    let raw_i16 = raw_u16 as i16;
                    telem.connected = true;
                    telem.packets_received = telem.packets_received.wrapping_add(1);
                    match id {
                        0x02 => {
                            // Temp1 (°C)
                            telem.temp_c_x10 = raw_i16.saturating_mul(10);
                            telem.last_temp_ms = now_ms;
                        }
                        0x03 => {
                            // RPM (raw * 60)
                            telem.rpm = raw_u16.saturating_mul(60);
                            telem.last_rpm_ms = now_ms;
                        }
                        0x10 => {
                            // Baro Altitude (whole meters)
                            telem.alt_m = raw_i16;
                            telem.alt_dm = raw_i16.saturating_mul(10);
                            telem.last_alt_ms = now_ms;
                        }
                        0x28 => {
                            // Current (0.1 A -> mA)
                            telem.current_ma = raw_u16.saturating_mul(100);
                            telem.last_current_ms = now_ms;
                        }
                        0x30 => {
                            // Vario (cm/s)
                            telem.vspeed_cms = raw_i16;
                            telem.has_vspeed = true;
                            telem.last_vspd_ms = now_ms;
                        }
                        0x39 => {
                            // VFAS (0.1 V -> mV)
                            telem.rx_batt_mv = raw_u16.saturating_mul(100);
                            telem.last_rx_batt_ms = now_ms;
                        }
                        _ => {}
                    }
                    i += 4;
                } else {
                    i += 1;
                }
            }
        }
        // 0x04: Spektrum DSM Flight Log telemetry via MPM (16-byte or 2+16-byte payload)
        0x04 if payload.len() >= 16 => {
            let off = if payload.len() >= 18 { 2 } else { 0 };
            let frame = &payload[off..off + 16];
            if frame[0] == 0x7F || frame[0] == 0xFE {
                let frame_losses = u16::from_be_bytes([frame[8], frame[9]]);
                let holds = u16::from_be_bytes([frame[10], frame[11]]);
                let volts_raw = u16::from_be_bytes([frame[12], frame[13]]);
                let rssi = if holds > 0 {
                    0
                } else if frame_losses > 50 {
                    20
                } else if frame_losses > 10 {
                    50
                } else {
                    100u8.saturating_sub((frame_losses as u8) * 2).max(60)
                };
                telem.connected = true;
                telem.rssi = rssi;
                telem.lq = rssi;
                telem.last_rssi_ms = now_ms;
                if volts_raw != 0xFFFF {
                    telem.rx_batt_mv = volts_raw.saturating_mul(10);
                    telem.last_rx_batt_ms = now_ms;
                }
                telem.packets_received = telem.packets_received.wrapping_add(1);
            }
            #[cfg(feature = "dsm-fwd-prog")]
            if frame[0] == crate::dsm::TELEM_ID_FWD_PROG
                || frame[0] == crate::dsm::TELEM_ID_TEXTGEN
            {
                let mut telem_buf = [0u8; 16];
                telem_buf.copy_from_slice(frame);
                telem.connected = true;
                telem.packets_received = telem.packets_received.wrapping_add(1);
                crate::dsm::get_config_engine().process_telem_frame(&telem_buf);
            }
        }
        // 0x06 / 0x0C: FlySky AFHDS 2A telemetry via MPM
        0x06 | 0x0C => {
            if payload.len() >= 9 {
                telem.connected = true;
                telem.packets_received = telem.packets_received.wrapping_add(1);
                // Parse 4-byte sensor tuples [type, id, lo, hi] starting after header byte
                let mut offset = 1usize;
                while offset + 4 <= payload.len() {
                    let s_type = payload[offset];
                    let raw_u16 = u16::from_le_bytes([payload[offset + 2], payload[offset + 3]]);
                    let raw_i16 = raw_u16 as i16;
                    match s_type {
                        0x00 | 0x03 => {
                            telem.rx_batt_mv = raw_u16.saturating_mul(10);
                            telem.last_rx_batt_ms = now_ms;
                        }
                        0x01 => {
                            telem.temp_c_x10 = raw_i16.saturating_sub(400);
                            telem.last_temp_ms = now_ms;
                        }
                        0x02 => {
                            telem.rpm = raw_u16;
                            telem.last_rpm_ms = now_ms;
                        }
                        0x05 => {
                            telem.current_ma = raw_u16.saturating_mul(10);
                            telem.last_current_ms = now_ms;
                        }
                        0x06 => {
                            telem.capacity_mah = raw_u16 as u32;
                        }
                        0x41 => {
                            telem.alt_dm = raw_i16;
                            telem.alt_m = raw_i16 / 10;
                            telem.last_alt_ms = now_ms;
                        }
                        0x42 => {
                            telem.vspeed_cms = raw_i16;
                            telem.has_vspeed = true;
                            telem.last_vspd_ms = now_ms;
                        }
                        0xFC | 0xFE => {
                            let lq = (raw_u16 & 0xFF).min(100) as u8;
                            telem.rssi = lq;
                            telem.lq = lq;
                            telem.last_rssi_ms = now_ms;
                        }
                        _ => {}
                    }
                    offset += 4;
                }
            }
        }
        // 0x0E: Graupner HoTT v1.3+ telemetry & 8x21 Text-Mode frames (14..15 bytes per EdgeTX `hott.cpp`)
        0x0E if payload.len() >= 14 => {
            telem.connected = true;
            telem.packets_received = telem.packets_received.wrapping_add(1);
            telem.tx_lqi = payload[1].min(100);
            match payload[2] {
                0x80 => {
                    // Text Config Mode: [tx_rssi, tx_lqi, 0x80, page(0..18), detected_sensors, chars[9]]
                    telem.last_rssi_ms = now_ms;
                    #[cfg(any(feature = "rx-cfg-hott", test))]
                    {
                        let mut chars = [b' '; 9];
                        chars.copy_from_slice(&payload[5..14]);
                        crate::rx_config::on_hott_text_packet(payload[3], payload[4], &chars);
                    }
                }
                0x00 if payload[3] == 0x00 => {
                    // RX Binary Page 0: [5]=RX_Volt*10, [6]=Temp+20, [8]=Uplink LQI %
                    let lqi = payload[8].min(100);
                    telem.rssi = lqi;
                    telem.lq = lqi;
                    telem.last_rssi_ms = now_ms;
                    if payload[5] > 0 {
                        telem.rx_batt_mv = (payload[5] as u16) * 100;
                        telem.last_rx_batt_ms = now_ms;
                    }
                    telem.temp_c_x10 = ((payload[6] as i16) - 20).saturating_mul(10);
                    telem.last_temp_ms = now_ms;
                }
                0x09 if payload[3] == 0x01 => {
                    // Vario Binary Page 1: [6..8]=Alt+500m, [12..14]=VSpeed+30000 cm/s
                    let raw_alt = u16::from_le_bytes([payload[6], payload[7]]) as i32;
                    let alt_m = (raw_alt - 500).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                    telem.alt_m = alt_m;
                    telem.alt_dm = alt_m.saturating_mul(10);
                    telem.last_alt_ms = now_ms;
                    let raw_vspd = u16::from_le_bytes([payload[12], payload[13]]) as i32;
                    telem.vspeed_cms =
                        (raw_vspd - 30000).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                    telem.has_vspeed = true;
                    telem.last_vspd_ms = now_ms;
                }
                _ => {}
            }
        }
        // 0x07 / short 0x0E: Legacy compact HoTT telemetry fallback
        0x07 | 0x0E if payload.len() >= 6 => {
            telem.connected = true;
            telem.packets_received = telem.packets_received.wrapping_add(1);
            // MPM HoTT packet: [rssi/lqi, rx_volt (0.1V), temp, alt_lo, alt_hi, vario_lo, vario_hi]
            let rssi = payload[0].min(100);
            telem.rssi = rssi;
            telem.lq = rssi;
            telem.last_rssi_ms = now_ms;
            if payload[1] > 0 {
                telem.rx_batt_mv = (payload[1] as u16) * 100;
                telem.last_rx_batt_ms = now_ms;
            }
            if payload.len() >= 5 {
                let raw_alt = u16::from_le_bytes([payload[3], payload[4]]) as i32;
                if raw_alt > 0 {
                    let alt_m = (raw_alt - 500).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                    telem.alt_m = alt_m;
                    telem.alt_dm = alt_m.saturating_mul(10);
                    telem.last_alt_ms = now_ms;
                }
            }
            if payload.len() >= 7 {
                let raw_vspd = u16::from_le_bytes([payload[5], payload[6]]) as i32;
                if raw_vspd > 0 {
                    telem.vspeed_cms =
                        (raw_vspd - 30000).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                    telem.has_vspeed = true;
                    telem.last_vspd_ms = now_ms;
                }
            }
        }
        // 0x08: Hitec telemetry via MPM ([frame_id, d0..d5])
        0x08 if payload.len() >= 4 => {
            telem.connected = true;
            telem.packets_received = telem.packets_received.wrapping_add(1);
            let rssi = payload[0].min(100);
            telem.rssi = rssi;
            telem.lq = rssi;
            telem.last_rssi_ms = now_ms;
            let volts_deci = u16::from_be_bytes([payload[1], payload[2]]);
            if volts_deci > 0 && volts_deci < 6000 {
                telem.rx_batt_mv = volts_deci.saturating_mul(10);
                telem.last_rx_batt_ms = now_ms;
            }
        }
        // 0x09: Bayang telemetry via MPM ([rx_v_lo, rx_v_hi, tx_v_lo, tx_v_hi, lqi])
        0x09 if payload.len() >= 5 => {
            telem.connected = true;
            telem.packets_received = telem.packets_received.wrapping_add(1);
            let rx_v = u16::from_le_bytes([payload[0], payload[1]]);
            if rx_v > 0 {
                telem.rx_batt_mv = rx_v.saturating_mul(10);
                telem.last_rx_batt_ms = now_ms;
            }
            let lqi = payload[4].min(100);
            telem.rssi = lqi;
            telem.lq = lqi;
            telem.last_rssi_ms = now_ms;
        }
        // 0x0A / 0x0F: RadioLink telemetry via MPM ([rssi, rx_volt_0.1V, ext_v_lo, ext_v_hi])
        0x0A | 0x0F if payload.len() >= 2 => {
            telem.connected = true;
            telem.packets_received = telem.packets_received.wrapping_add(1);
            let rssi = payload[0].min(100);
            telem.rssi = rssi;
            telem.lq = rssi;
            telem.last_rssi_ms = now_ms;
            if payload[1] > 0 {
                telem.rx_batt_mv = (payload[1] as u16) * 100;
                telem.last_rx_batt_ms = now_ms;
            }
        }
        // 0x0B: Walkera Devo telemetry via MPM ([rssi, rx_volt_0.1V, temp_c, ...])
        0x0B if payload.len() >= 3 => {
            telem.connected = true;
            telem.packets_received = telem.packets_received.wrapping_add(1);
            let rssi = payload[0].min(100);
            telem.rssi = rssi;
            telem.lq = rssi;
            telem.last_rssi_ms = now_ms;
            if payload[1] > 0 {
                telem.rx_batt_mv = (payload[1] as u16) * 100;
                telem.last_rx_batt_ms = now_ms;
            }
            telem.temp_c_x10 = (payload[2] as i8 as i16).saturating_mul(10);
            telem.last_temp_ms = now_ms;
        }
        // 0x0D: Multiplex M-Link telemetry via MPM ([addr_class, val_lo, val_hi])
        0x0D if payload.len() >= 3 => {
            telem.connected = true;
            telem.packets_received = telem.packets_received.wrapping_add(1);
            let val_class = payload[0] & 0x0F;
            let raw = u16::from_le_bytes([payload[1], payload[2]]);
            // Bit 0 is alarm flag; bits 15:1 carry signed 15-bit value
            let signed15 = (raw as i16) >> 1;
            match val_class {
                0x00 => {
                    // LQI (%)
                    let lq = signed15.clamp(0, 100) as u8;
                    telem.rssi = lq;
                    telem.lq = lq;
                    telem.last_rssi_ms = now_ms;
                }
                0x01 => {
                    // Voltage (0.1 V -> mV)
                    telem.rx_batt_mv = (signed15.max(0) as u16).saturating_mul(100);
                    telem.last_rx_batt_ms = now_ms;
                }
                0x02 => {
                    // Current (0.1 A -> mA)
                    telem.current_ma = (signed15.max(0) as u16).saturating_mul(100);
                    telem.last_current_ms = now_ms;
                }
                0x03 => {
                    // Vario (0.1 m/s -> cm/s)
                    telem.vspeed_cms = signed15.saturating_mul(10);
                    telem.has_vspeed = true;
                    telem.last_vspd_ms = now_ms;
                }
                0x05 => {
                    // RPM (100 RPM units)
                    telem.rpm = (signed15.max(0) as u16).saturating_mul(100);
                    telem.last_rpm_ms = now_ms;
                }
                0x06 => {
                    // Temperature (0.1 °C)
                    telem.temp_c_x10 = signed15;
                    telem.last_temp_ms = now_ms;
                }
                0x08 => {
                    // Altitude (1 m)
                    telem.alt_m = signed15;
                    telem.alt_dm = signed15.saturating_mul(10);
                    telem.last_alt_ms = now_ms;
                }
                _ => {}
            }
        }
        // 0x12: Multi LuaPipe bidirectional payload (FrSky ACCESS RX settings over MPM)
        0x12 => {
            telem.connected = true;
            telem.packets_received = telem.packets_received.wrapping_add(1);
            #[cfg(any(feature = "rx-cfg-access", test))]
            crate::rx_config::on_mpm_luapipe_packet(payload);
        }
        _ => {}
    }
}

/// Format a 27- or 28-byte Multi v1.3+ CC2500/4-in-1 serial frame (100,000 baud 8E2):
/// - Byte 0: `0x55`/`0x54` (`| 0x02` when `failsafe` is true -> `0x57`/`0x56`)
/// - Byte 1: `(bind << 7) | (auto_bind << 6) | (range_check << 5) | (proto_id & 0x1F)`
/// - Byte 2: `(low_power << 7) | ((sub_proto & 0x07) << 4) | (rx_num & 0x0F)`
/// - Byte 3: `option` (`-127..+127`, frequency fine tuning)
/// - Bytes 4..26: 16 channels packed as 11-bit values (`0..2047`, 22 bytes total; in failsafe
///   packets, `0` = Hold, `1..2046` = Custom pulse, `2047` = No pulses)
/// - Byte 26 (Multi v1.3+): `(proto_id & 0xC0) | (rx_num & 0x30) | (external_bay << 3)`
/// - Byte 27 (optional, when binding FrSky D16 `FrSkyX`/`FrSkyX2`): `d16_bind_opt & 0x03`
///   (`0` = Ch1-8 Tel ON, `1` = Ch1-8 Tel OFF, `2` = Ch9-16 Tel ON, `3` = Ch9-16 Tel OFF).
#[allow(clippy::too_many_arguments)]
pub fn pack_mpm_frame(
    channels_us: &[u16; NUM_CHANNELS],
    spec: &MultiProtoSpec,
    sub_proto: u8,
    rx_num: u8,
    freq_tune: i8,
    binding: bool,
    range_check: bool,
    external_bay: bool,
    d16_bind_opt: u8,
    low_power: bool,
    autobind: bool,
    failsafe: bool,
    failsafe_mode: u8,
    failsafe_channels: &[u16; crate::storage::NUM_FAILSAFE_CHANNELS],
    out: &mut [u8; 28],
) -> usize {
    let proto_id = spec.wire_id;
    // MULTI-Module uses 0x55 for bit5==0 (0..31, 64..95) and 0x54 for bit5==1 (32..63, 96..127);
    // bit 1 (0x02) marks a MULTI_FAILSAFE packet.
    let mut header = if (proto_id & 0x20) != 0 { 0x54 } else { 0x55 };
    if failsafe {
        header |= 0x02;
    }
    out[0] = header;

    let mut b1 = proto_id & 0x1F;
    if binding {
        b1 |= 0x80;
    }
    if autobind && proto_id != MPM_PROTO_DSM {
        b1 |= 0x40;
    }
    if range_check {
        b1 |= 0x20;
    }
    out[1] = b1;

    let mut b2 = ((sub_proto & 0x07) << 4) | (rx_num & 0x0F);
    if low_power {
        b2 |= 0x80;
    }
    out[2] = b2;
    out[3] = freq_tune as u8;

    // Pack 16 channels as 11-bit values (988..2012 us -> 172..1811; failsafe Hold=0, NoPulse=2047)
    let mut bit_acc: u32 = 0;
    let mut bits_in_acc: u8 = 0;
    let mut byte_idx = 4;

    for (ch_i, &live_us) in channels_us[..16].iter().enumerate() {
        let val11 = if failsafe {
            match failsafe_mode {
                crate::storage::FAILSAFE_MODE_NOPULSE => 2047,
                crate::storage::FAILSAFE_MODE_CUSTOM => match failsafe_channels[ch_i] {
                    crate::storage::FAILSAFE_CH_HOLD => 0,
                    crate::storage::FAILSAFE_CH_NOPULSE => 2047,
                    fs_us => {
                        let clamped = fs_us.clamp(
                            crate::storage::FAILSAFE_MIN_US,
                            crate::storage::FAILSAFE_MAX_US,
                        ) as i32;
                        let scaled = (((clamped - 988) * 1639) >> 10) + 172;
                        scaled.clamp(1, 2046) as u32
                    }
                },
                _ => 0, // MPM failsafe Hold last position
            }
        } else {
            let us_clamped = live_us.clamp(988, 2012) as u32;
            (((us_clamped - 988) * 1639) >> 10).saturating_add(172).min(2047)
        };
        bit_acc |= val11 << bits_in_acc;
        bits_in_acc += 11;
        while bits_in_acc >= 8 && byte_idx < 26 {
            out[byte_idx] = (bit_acc & 0xFF) as u8;
            bit_acc >>= 8;
            bits_in_acc -= 8;
            byte_idx += 1;
        }
    }

    // Multi v1.3+ byte 26 (Multiprotocol.ino: protocol |= rx_ok_buff[26] & 0xC0,
    // RX_num |= rx_ok_buff[26] & 0x30, bit 3 = invert telemetry for external bay).
    out[26] = (proto_id & 0xC0) | (rx_num & 0x30) | if external_bay { 0x08 } else { 0x00 };

    if binding && !failsafe && is_d16_protocol(proto_id) {
        out[27] = d16_bind_opt & 0x03;
        28
    } else {
        27
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unpack_11bit_channels(frame: &[u8]) -> [u16; 16] {
        let mut out = [0u16; 16];
        let mut bit_acc: u32 = 0;
        let mut bits_in_acc: u8 = 0;
        let mut byte_idx = 4usize;
        for slot in out.iter_mut() {
            while bits_in_acc < 11 {
                bit_acc |= (frame[byte_idx] as u32) << bits_in_acc;
                bits_in_acc += 8;
                byte_idx += 1;
            }
            *slot = (bit_acc & 0x07FF) as u16;
            bit_acc >>= 11;
            bits_in_acc -= 11;
        }
        out
    }

    #[test]
    fn test_pack_mpm_frame_structure() {
        let chs = [1500u16; NUM_CHANNELS];
        let mut frame = [0u8; 28];

        let mut fs_chs = [crate::storage::FAILSAFE_CH_HOLD; crate::storage::NUM_FAILSAFE_CHANNELS];
        let len = pack_mpm_frame(
            &chs,
            Cc2500Protocol::FrSkyX.spec(),
            0,
            1,
            -15,
            false,
            false,
            false,
            0,
            false,
            false,
            false,
            crate::storage::FAILSAFE_MODE_HOLD,
            &fs_chs,
            &mut frame,
        );

        assert_eq!(len, 27);
        assert_eq!(frame[0], 0x55);
        assert_eq!(frame[1], MPM_PROTO_FRSKY_X);
        assert_eq!(frame[2], 0x01); // Sub 0, RxNum 1
        assert_eq!(frame[3] as i8, -15); // Frequency tuning
        assert_eq!(frame[26], 0x00); // Internal: normal telemetry, proto < 64

        // Failsafe packet sets header bit 1 (0x57), Hold (0), Custom pulses, and NoPulse (2047)
        fs_chs[2] = 1000;
        fs_chs[3] = 1500;
        fs_chs[4] = crate::storage::FAILSAFE_CH_NOPULSE;
        fs_chs[5] = 860;
        let fs_len = pack_mpm_frame(
            &chs,
            Cc2500Protocol::FrSkyX.spec(),
            0,
            1,
            0,
            false,
            false,
            true,
            0,
            false,
            false,
            true,
            crate::storage::FAILSAFE_MODE_CUSTOM,
            &fs_chs,
            &mut frame,
        );
        assert_eq!(fs_len, 27);
        assert_eq!(frame[0], 0x57);
        let unpacked = unpack_11bit_channels(&frame);
        assert_eq!(unpacked[0], 0, "Hold CH1 must encode 0");
        assert!(unpacked[2] >= 172 && unpacked[2] <= 210, "CH3 custom 1000us: {}", unpacked[2]);
        assert!(unpacked[3] >= 985 && unpacked[3] <= 998, "CH4 custom 1500us: {}", unpacked[3]);
        assert_eq!(unpacked[4], 2047, "CH5 NoPulse must encode 2047");
        assert!(unpacked[5] >= 1 && unpacked[5] < 172, "CH6 low 860us must be 1..171: {}", unpacked[5]);

        // Global No Pulses mode encodes 2047 on all 16 channels
        let np_len = pack_mpm_frame(
            &chs,
            Cc2500Protocol::FrSkyX.spec(),
            0,
            1,
            0,
            false,
            false,
            true,
            0,
            false,
            false,
            true,
            crate::storage::FAILSAFE_MODE_NOPULSE,
            &fs_chs,
            &mut frame,
        );
        assert_eq!(np_len, 27);
        assert_eq!(unpack_11bit_channels(&frame), [2047; 16]);
        assert!(supports_failsafe(MPM_PROTO_FRSKY_X));
        assert!(supports_failsafe(MPM_PROTO_AFHDS2A));
        assert!(!supports_failsafe(MPM_PROTO_DSM));
        assert!(!supports_failsafe(MPM_PROTO_FRSKY_D));
    }

    #[test]
    fn test_pack_mpm_frame_binding_and_range() {
        let chs = [1500u16; NUM_CHANNELS];
        let fs_chs = [crate::storage::FAILSAFE_CH_HOLD; crate::storage::NUM_FAILSAFE_CHANNELS];
        let mut frame = [0u8; 28];

        // FrSkyD (D8) does not append D16 bind option byte 27
        let len = pack_mpm_frame(
            &chs,
            Cc2500Protocol::FrSkyD.spec(),
            0,
            0,
            0,
            true,
            true,
            true,
            3,
            true,
            true,
            false,
            crate::storage::FAILSAFE_MODE_HOLD,
            &fs_chs,
            &mut frame,
        );

        assert_eq!(len, 27);
        assert_eq!(frame[0], 0x55);
        assert_eq!(frame[1], MPM_PROTO_FRSKY_D | 0x80 | 0x40 | 0x20);
        assert_eq!(frame[2], 0x80); // Low power bit 7
        assert_eq!(frame[26], 0x08); // External bay telemetry invert bit

        // FrSkyX (D16) appends byte 27 = d16_bind_opt when binding
        let len_d16 = pack_mpm_frame(
            &chs,
            Cc2500Protocol::FrSkyX.spec(),
            1, // CH_8 sub-protocol
            1,
            0,
            true,
            false,
            true,
            2, // Ch9-16 Telem ON
            false,
            false,
            false,
            crate::storage::FAILSAFE_MODE_HOLD,
            &fs_chs,
            &mut frame,
        );
        assert_eq!(len_d16, 28);
        assert_eq!(frame[1], MPM_PROTO_FRSKY_X | 0x80);
        assert_eq!(frame[2], (1 << 4) | 1);
        assert_eq!(frame[26], 0x08);
        assert_eq!(frame[27], 2);
    }

    #[test]
    fn test_pack_mpm_frame_extended_proto_id() {
        let chs = [1500u16; NUM_CHANNELS];
        let fs_chs = [crate::storage::FAILSAFE_CH_HOLD; crate::storage::NUM_FAILSAFE_CHANNELS];
        let mut frame = [0u8; 28];

        assert_eq!(
            pack_mpm_frame(
                &chs,
                Cc2500Protocol::Corona.spec(),
                0,
                0,
                0,
                false,
                false,
                false,
                0,
                false,
                false,
                false,
                crate::storage::FAILSAFE_MODE_HOLD,
                &fs_chs,
                &mut frame
            ),
            27
        );
        assert_eq!(frame[0], 0x54);
        assert_eq!(frame[1], MPM_PROTO_CORONA & 0x1F);
        assert_eq!(frame[26], 0x00);

        assert_eq!(
            pack_mpm_frame(
                &chs,
                Cc2500Protocol::Hitec.spec(),
                0,
                0,
                0,
                false,
                false,
                false,
                0,
                false,
                false,
                false,
                crate::storage::FAILSAFE_MODE_HOLD,
                &fs_chs,
                &mut frame
            ),
            27
        );
        assert_eq!(frame[0], 0x54);
        assert_eq!(frame[1], MPM_PROTO_HITEC & 0x1F);

        // FrSkyX2 (ID = 64 = 0x40) sets bits 7:6 of byte 26 = 0x40 (+ 0x08 external invert)
        assert_eq!(
            pack_mpm_frame(
                &chs,
                Cc2500Protocol::FrSkyX2Lbt.spec(),
                Cc2500Protocol::FrSkyX2Lbt.default_sub_proto(),
                2,
                0,
                true,
                false,
                true,
                1, // Ch1-8 Telem OFF
                false,
                false,
                false,
                crate::storage::FAILSAFE_MODE_HOLD,
                &fs_chs,
                &mut frame,
            ),
            28
        );
        assert_eq!(frame[0], 0x55);
        assert_eq!(frame[1], 0x80); // Bind flag + (64 & 0x1F == 0)
        assert_eq!(frame[2], (2 << 4) | 2);
        assert_eq!(frame[26], 0x40 | 0x08);
        assert_eq!(frame[27], 1);

        // Verify expanded MpmProtocol table bounds & cycling (85 entries, preserving 0..45)
        assert_eq!(MpmProtocol::COUNT, 85);
        let mut m = MpmProtocol::from_u8(0);
        for _ in 0..MpmProtocol::COUNT {
            assert!(!m.name().is_empty());
            m = m.next();
        }
        assert_eq!(m.as_u8(), 0);

        // Verify MPM v1.3.4+ high wire ID framing: FrSkyA (wire_id = 112 = 0x70 = 0x40 | 0x20 | 0x10)
        // bit 5 (0x20) selects 0x54 header; bits 7:6 (0x40) go into byte 26; bits 4:0 (0x10) go into byte 1.
        let frsky_a = MpmProtocol::from_u8(46);
        assert_eq!(frsky_a.name(), "FrSkyA");
        assert_eq!(frsky_a.spec().wire_id, MPM_PROTO_FRSKY_A);
        let len_a = pack_mpm_frame(
            &chs,
            frsky_a.spec(),
            2, // EU_16
            3,
            0,
            false,
            false,
            true,
            0,
            false,
            false,
            false,
            crate::storage::FAILSAFE_MODE_HOLD,
            &fs_chs,
            &mut frame,
        );
        assert_eq!(len_a, 27);
        assert_eq!(frame[0], 0x54);
        assert_eq!(frame[1], 112 & 0x1F);
        assert_eq!(frame[2], (2 << 4) | 3);
        assert_eq!(frame[26], 0x40 | 0x08);
    }

    #[cfg(feature = "dsm-fwd-prog")]
    #[test]
    fn test_mpm_dsm_forward_prog_rx_forwarding() {
        let mut telem = MpmTelemetry::new();
        let mut state = RxParseState::Idle;
        let mut buf = [0u8; 40];

        crate::dsm::start_forward_prog();
        // MPM 0x04 packet: 2-byte MPM header + 16-byte Spektrum 0x09 Forward Programming reply
        let mut pkt = [0u8; 22];
        pkt[0] = b'M';
        pkt[1] = b'P';
        pkt[2] = 0x04;
        pkt[3] = 18;
        pkt[4] = 0x00; // MPM RSSI byte A
        pkt[5] = 0x00; // MPM RSSI byte B
        pkt[6] = crate::dsm::TELEM_ID_FWD_PROG; // 0x09
        pkt[7] = 0x00;
        pkt[8] = 0x09; // length
        pkt[9] = 0x01; // Version response cmd
        pkt[10] = 0x01;
        pkt[11] = 0x02;
        for &b in &pkt {
            feed_telemetry_byte(b, 2000, &mut telem, &mut state, &mut buf);
        }
        assert!(telem.connected);
        assert_eq!(telem.packets_received, 1);
    }

    #[cfg(feature = "dsm-fwd-prog")]
    #[test]
    fn test_mpm_dsm_forward_prog_trailer_on_frame() {
        set_enabled(false);
        set_enabled(true);
        clear_ext_outbox();
        crate::uart::mock::clear();
        let engine = crate::dsm::get_config_engine();
        *engine = crate::dsm::fwd_prog::DsmConfigEngine::new();
        engine.send_action(3, 300);

        let chs = [1500u16; NUM_CHANNELS];
        let fs_chs = [crate::storage::FAILSAFE_CH_HOLD; crate::storage::NUM_FAILSAFE_CHANNELS];
        let dsmx = MpmProtocol::from_u8(8).spec();
        update_link(
            200_000,
            &chs,
            dsmx,
            0,
            0,
            0,
            false,
            false,
            0,
            crate::storage::FAILSAFE_MODE_HOLD,
            &fs_chs,
        );

        // A single 34-byte write; no second frame
        let tx = crate::uart::mock::take_tx();
        assert_eq!(tx.len(), 1);
        assert_eq!(tx[0].len(), 27 + 7);
        let [vh, vl] = 300i16.to_be_bytes();
        assert_eq!(&tx[0][27..], &[0x74, 0x20, 3, vh, vl, 0, 0]);

        *crate::dsm::get_config_engine() = crate::dsm::fwd_prog::DsmConfigEngine::new();
        set_enabled(false);
    }

    #[cfg(feature = "dsm-fwd-prog")]
    fn dsmx_update(now_ms: u32) {
        let chs = [1500u16; NUM_CHANNELS];
        let fs_chs = [crate::storage::FAILSAFE_CH_HOLD; crate::storage::NUM_FAILSAFE_CHANNELS];
        let dsmx = MpmProtocol::from_u8(8).spec();
        update_link(
            now_ms,
            &chs,
            dsmx,
            0,
            0,
            0,
            false,
            false,
            0,
            crate::storage::FAILSAFE_MODE_HOLD,
            &fs_chs,
        );
    }

    #[cfg(feature = "dsm-fwd-prog")]
    #[test]
    fn test_mpm_dsm_forward_prog_keeps_ticking_while_buffer_full() {
        use crate::dsm::fwd_prog::{DsmConfigEngine, DsmConfigMode};
        set_enabled(false);
        set_enabled(true);
        clear_ext_outbox();
        crate::uart::mock::clear();
        unsafe {
            MPM_TELEM.has_module_status = true;
            MPM_TELEM.fw_ver = [1, 3, 4, 0];
            MPM_TELEM.status_flags = 0x80; // buffer full
        }
        let engine = crate::dsm::get_config_engine();
        *engine = DsmConfigEngine::new();
        engine.mode = DsmConfigMode::ForwardProgMenu;
        engine.last_activity_ms = 300_000;

        // 1000 ms on, the keep-alive is due: the engine must queue it even though
        // the module can't take it yet.
        dsmx_update(301_000);
        let tx = crate::uart::mock::take_tx();
        assert_eq!(tx[0].len(), 27);
        assert!(crate::dsm::get_config_engine().tx_pending_cmd.is_some());

        // Buffer clears: the keep-alive goes out on the next frame.
        unsafe { MPM_TELEM.status_flags = 0 };
        dsmx_update(301_020);
        let tx = crate::uart::mock::take_tx();
        assert_eq!(tx[0].len(), 27 + 7);
        assert_eq!(tx[0][28], 0x00); // keep-alive request

        *crate::dsm::get_config_engine() = DsmConfigEngine::new();
        set_enabled(false);
    }

    #[cfg(feature = "dsm-fwd-prog")]
    #[test]
    fn test_mpm_dsm_forward_prog_unsupported_on_old_firmware() {
        use crate::dsm::fwd_prog::{DsmConfigEngine, DsmConfigMode};
        set_enabled(false);
        set_enabled(true);
        clear_ext_outbox();
        crate::uart::mock::clear();
        unsafe {
            MPM_TELEM.has_module_status = true;
            MPM_TELEM.fw_ver = [1, 2, 9, 0];
        }
        let engine = crate::dsm::get_config_engine();
        *engine = DsmConfigEngine::new();
        engine.start();

        dsmx_update(400_000);
        let engine = crate::dsm::get_config_engine();
        assert_eq!(engine.mode, DsmConfigMode::Unsupported);
        assert!(engine.tx_pending_cmd.is_none());
        assert_eq!(crate::uart::mock::take_tx()[0].len(), 27);

        *crate::dsm::get_config_engine() = DsmConfigEngine::new();
        set_enabled(false);
    }

    #[test]
    fn test_mpm_sub_protocols_and_resolve() {
        // AFHDS2A has 6 sub-protocols (PWM/PPM x iBUS/SBUS/iB16)
        assert_eq!(sub_protocols_for(MPM_PROTO_AFHDS2A).len(), 6);
        let afhds_spec = MpmProtocol::from_u8(6).spec();
        assert_eq!(resolve_sub_proto(afhds_spec, 3, false), 3); // PPM+SBUS
        assert_eq!(resolve_sub_proto(afhds_spec, 99, false), 0); // Out of range -> default

        // DSM has 6 sub-protocols; DSMX defaults to 3 (DSMX 11ms)
        let dsmx_spec = MpmProtocol::from_u8(8).spec();
        assert_eq!(dsmx_spec.default_sub, 3);
        assert_eq!(resolve_sub_proto(dsmx_spec, 4, false), 4); // AUTO

        // FrSkyX LBT with ch8_mode sets bit 0 (EU_16=2 -> EU_8=3)
        let lbt_spec = MpmProtocol::from_u8(1).spec();
        assert_eq!(resolve_sub_proto(lbt_spec, 2, true), 3);

        // Single-sub protocols return empty slice
        assert!(sub_protocols_for(MPM_PROTO_SFHSS).is_empty());
    }

    #[test]
    fn test_mpm_sport_and_hott_telemetry_parsing() {
        let mut telem = MpmTelemetry::new();
        let mut state = RxParseState::Idle;
        let mut buf = [0u8; 40];

        // 1. S.Port Altitude packet (0x0100 = 12340 cm -> 1234 dm, 123 m)
        let alt_cm: i32 = 12340;
        let vb = alt_cm.to_le_bytes();
        let sport_pkt = [
            b'M', b'P', 0x02, 9, 0x98, 0x10, 0x00, 0x01, vb[0], vb[1], vb[2], vb[3], 0x00,
        ];
        for &b in &sport_pkt {
            feed_telemetry_byte(b, 1000, &mut telem, &mut state, &mut buf);
        }
        assert!(telem.connected);
        assert_eq!(telem.alt_dm, 1234);
        assert_eq!(telem.alt_m, 123);

        // 1b. S.Port 0xF101 RSSI packet: RX_RSSI=88, TX_RSSI=164 (82 dB), RX_LQI=95, TX_LQI=99
        let rssi_pkt = [
            b'M', b'P', 0x02, 9, 0x98, 0x10, 0x01, 0xF1, 88, 164, 95, 99, 0x00,
        ];
        for &b in &rssi_pkt {
            feed_telemetry_byte(b, 1050, &mut telem, &mut state, &mut buf);
        }
        assert_eq!(telem.rssi, 88);
        assert_eq!(telem.tx_rssi, 82);
        assert_eq!(telem.tx_lqi, 99);

        // 2. HoTT telemetry packet (RSSI=92, RxV=5.2V (52), Temp=0, Alt=650 (150m), Vario=30120 (+120 cm/s))
        let hott_pkt = [
            b'M',
            b'P',
            0x07,
            7,
            92,
            52,
            0,
            (650u16 & 0xFF) as u8,
            (650u16 >> 8) as u8,
            (30120u16 & 0xFF) as u8,
            (30120u16 >> 8) as u8,
        ];
        for &b in &hott_pkt {
            feed_telemetry_byte(b, 1100, &mut telem, &mut state, &mut buf);
        }
        assert_eq!(telem.rssi, 92);
        assert_eq!(telem.rx_batt_mv, 5200);
        assert_eq!(telem.alt_m, 150);
        assert_eq!(telem.alt_dm, 1500);
        assert_eq!(telem.vspeed_cms, 120);
        assert!(telem.has_vspeed);
    }

    #[test]
    fn test_mpm_expanded_telemetry_decoders() {
        let mut telem = MpmTelemetry::new();
        let mut state = RxParseState::Idle;
        let mut buf = [0u8; 40];

        // 1. S.Port FCS Current (0x0200 = 155 -> 15.5 A = 15500 mA)
        let cur_b = 155u32.to_le_bytes();
        for &b in &[b'M', b'P', 0x02, 9, 0x22, 0x10, 0x00, 0x02, cur_b[0], cur_b[1], cur_b[2], cur_b[3], 0] {
            feed_telemetry_byte(b, 1000, &mut telem, &mut state, &mut buf);
        }
        assert_eq!(telem.current_ma, 15500);

        // 2. S.Port FLVSS Cells (0x0300: cell1 = 1900*2=3800 mV, cell2 = 1850*2=3700 mV)
        let flvss: u32 = (1900 << 8) | (1850 << 20);
        let fb = flvss.to_le_bytes();
        for &b in &[b'M', b'P', 0x02, 9, 0xA1, 0x10, 0x00, 0x03, fb[0], fb[1], fb[2], fb[3], 0] {
            feed_telemetry_byte(b, 1010, &mut telem, &mut state, &mut buf);
        }
        assert_eq!(telem.cell_min_mv, 3700);

        // 3. FrSky Hub 0x05 user data: Baro Alt (0x10 = 85 m) + Vario (0x30 = +140 cm/s)
        let hub_pkt = [
            b'M', b'P', 0x05, 8, 0x5E, 0x10, 85, 0, 0x5E, 0x30, 140, 0,
        ];
        for &b in &hub_pkt {
            feed_telemetry_byte(b, 1020, &mut telem, &mut state, &mut buf);
        }
        assert_eq!(telem.alt_m, 85);
        assert_eq!(telem.vspeed_cms, 140);

        // 4. Bayang 0x09 telemetry: rx_v = 385 (3.85V -> 3850 mV), lqi = 88
        let bayang_pkt = [b'M', b'P', 0x09, 5, 0x81, 0x01, 0x00, 0x00, 88];
        for &b in &bayang_pkt {
            feed_telemetry_byte(b, 1030, &mut telem, &mut state, &mut buf);
        }
        assert_eq!(telem.rx_batt_mv, 3850);
        assert_eq!(telem.rssi, 88);

        // 5. Multiplex M-Link 0x0D telemetry: class 0x01 Voltage = 74 (7.4V), shifted left 1
        let mlink_v = (74u16 << 1).to_le_bytes();
        let mlink_pkt = [b'M', b'P', 0x0D, 3, 0x11, mlink_v[0], mlink_v[1]];
        for &b in &mlink_pkt {
            feed_telemetry_byte(b, 1040, &mut telem, &mut state, &mut buf);
        }
        assert_eq!(telem.rx_batt_mv, 7400);
    }
}
