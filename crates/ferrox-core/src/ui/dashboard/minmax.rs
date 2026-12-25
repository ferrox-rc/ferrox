//! Temporary per-session telemetry Min/Max tracker.
//!
//! Tracks session minimums and maximums across all numeric telemetry sensors
//! in ~80 bytes of SRAM (`no_std`, zero allocations). Reset automatically on
//! model change, telemetry reset switch, or `Telem Dash Setup -> [Reset]`.

use crate::board::RfProtocol;
#[cfg(any(feature = "rf-crsf", test))]
use crate::crsf;
use crate::rf::afhds2a::TelemetryData;

/// Display mode for the P5 Telemetry page (cycled via short-press OK/ENTER).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum TelemViewMode {
    #[default]
    Live = 0,
    Min = 1,
    Max = 2,
}

impl TelemViewMode {
    #[inline(always)]
    pub const fn next(self) -> Self {
        match self {
            Self::Live => Self::Min,
            Self::Min => Self::Max,
            Self::Max => Self::Live,
        }
    }

    #[inline(always)]
    pub const fn is_min(self) -> bool {
        matches!(self, Self::Min)
    }

    #[inline(always)]
    pub const fn is_max(self) -> bool {
        matches!(self, Self::Max)
    }

    #[inline(always)]
    pub const fn badge(self) -> &'static str {
        match self {
            Self::Live => "",
            Self::Min => "MIN",
            Self::Max => "MAX",
        }
    }
}

/// Bitmask flags indicating which sensors have recorded at least one valid sample.
pub const SEEN_RX_VBAT: u32 = 1 << 0;
pub const SEEN_RSSI: u32 = 1 << 1;
pub const SEEN_TX_VBAT: u32 = 1 << 2;
pub const SEEN_CURRENT: u32 = 1 << 3;
pub const SEEN_CAP: u32 = 1 << 4;
pub const SEEN_TX_PWR: u32 = 1 << 5;
pub const SEEN_SNR: u32 = 1 << 6;
pub const SEEN_VSPD: u32 = 1 << 7;
pub const SEEN_ALT: u32 = 1 << 8;
pub const SEEN_CELLS: u32 = 1 << 9;
pub const SEEN_RPM: u32 = 1 << 10;
pub const SEEN_TEMP: u32 = 1 << 11;
pub const SEEN_GSPD: u32 = 1 << 12;
pub const SEEN_SATS: u32 = 1 << 13;
pub const SEEN_RSSI1: u32 = 1 << 14;
pub const SEEN_RSSI2: u32 = 1 << 15;
pub const SEEN_GALT: u32 = 1 << 16;
pub const SEEN_TRSS: u32 = 1 << 17;
pub const SEEN_TQLY: u32 = 1 << 18;
pub const SEEN_TSNR: u32 = 1 << 19;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SessionMinMax {
    pub seen_mask: u32,

    pub min_rx_vbat_mv: u16,
    pub max_rx_vbat_mv: u16,
    pub min_tx_vbat_mv: u16,
    pub max_tx_vbat_mv: u16,

    pub min_rssi: u8,
    pub max_rssi: u8,
    pub min_rssi1_dbm: i8,
    pub max_rssi1_dbm: i8,
    pub min_rssi2_dbm: i8,
    pub max_rssi2_dbm: i8,
    pub min_snr: i8,
    pub max_snr: i8,
    pub min_tsnr: i8,
    pub max_tsnr: i8,
    pub min_tqly: u8,
    pub max_tqly: u8,
    pub min_sats: u8,
    pub max_sats: u8,

    pub min_trss: i16,
    pub max_trss: i16,
    pub min_tx_pwr_mw: u16,
    pub max_tx_pwr_mw: u16,
    pub min_current_ma: u16,
    pub max_current_ma: u16,
    pub min_cell_mv: u16,
    pub max_cell_mv: u16,
    pub min_gspd_kmh_x10: u16,
    pub max_gspd_kmh_x10: u16,

    pub min_vspeed_cms: i16,
    pub max_vspeed_cms: i16,
    pub min_alt_m: i16,
    pub max_alt_m: i16,
    pub min_galt_m: i16,
    pub max_galt_m: i16,
    pub min_temp_c_x10: i16,
    pub max_temp_c_x10: i16,

    pub min_capacity_mah: u32,
    pub max_capacity_mah: u32,
    pub min_rpm: u32,
    pub max_rpm: u32,
}

impl Default for SessionMinMax {
    fn default() -> Self {
        Self::new()
    }
}

#[inline(never)]
fn rec_u8(mask: &mut u32, bit: u32, min_v: &mut u8, max_v: &mut u8, val: u8) {
    if (*mask & bit) == 0 {
        *mask |= bit;
        *min_v = val;
        *max_v = val;
    } else {
        if val < *min_v {
            *min_v = val;
        }
        if val > *max_v {
            *max_v = val;
        }
    }
}

#[cfg(any(feature = "rf-crsf", test))]
#[inline(never)]
fn rec_i8(mask: &mut u32, bit: u32, min_v: &mut i8, max_v: &mut i8, val: i8) {
    if (*mask & bit) == 0 {
        *mask |= bit;
        *min_v = val;
        *max_v = val;
    } else {
        if val < *min_v {
            *min_v = val;
        }
        if val > *max_v {
            *max_v = val;
        }
    }
}

#[inline(never)]
fn rec_u16(mask: &mut u32, bit: u32, min_v: &mut u16, max_v: &mut u16, val: u16) {
    if (*mask & bit) == 0 {
        *mask |= bit;
        *min_v = val;
        *max_v = val;
    } else {
        if val < *min_v {
            *min_v = val;
        }
        if val > *max_v {
            *max_v = val;
        }
    }
}

#[inline(never)]
fn rec_i16(mask: &mut u32, bit: u32, min_v: &mut i16, max_v: &mut i16, val: i16) {
    if (*mask & bit) == 0 {
        *mask |= bit;
        *min_v = val;
        *max_v = val;
    } else {
        if val < *min_v {
            *min_v = val;
        }
        if val > *max_v {
            *max_v = val;
        }
    }
}

#[inline(never)]
fn rec_u32(mask: &mut u32, bit: u32, min_v: &mut u32, max_v: &mut u32, val: u32) {
    if (*mask & bit) == 0 {
        *mask |= bit;
        *min_v = val;
        *max_v = val;
    } else {
        if val < *min_v {
            *min_v = val;
        }
        if val > *max_v {
            *max_v = val;
        }
    }
}

impl SessionMinMax {
    pub const fn new() -> Self {
        Self {
            seen_mask: 0,
            min_rx_vbat_mv: 0xFFFF,
            max_rx_vbat_mv: 0,
            min_tx_vbat_mv: 0xFFFF,
            max_tx_vbat_mv: 0,
            min_rssi: 100,
            max_rssi: 0,
            min_rssi1_dbm: 0,
            max_rssi1_dbm: i8::MIN,
            min_rssi2_dbm: 0,
            max_rssi2_dbm: i8::MIN,
            min_snr: i8::MAX,
            max_snr: i8::MIN,
            min_tsnr: i8::MAX,
            max_tsnr: i8::MIN,
            min_tqly: 100,
            max_tqly: 0,
            min_sats: u8::MAX,
            max_sats: 0,
            min_trss: i16::MAX,
            max_trss: i16::MIN,
            min_tx_pwr_mw: u16::MAX,
            max_tx_pwr_mw: 0,
            min_current_ma: u16::MAX,
            max_current_ma: 0,
            min_cell_mv: u16::MAX,
            max_cell_mv: 0,
            min_gspd_kmh_x10: u16::MAX,
            max_gspd_kmh_x10: 0,
            min_vspeed_cms: i16::MAX,
            max_vspeed_cms: i16::MIN,
            min_alt_m: i16::MAX,
            max_alt_m: i16::MIN,
            min_galt_m: i16::MAX,
            max_galt_m: i16::MIN,
            min_temp_c_x10: i16::MAX,
            max_temp_c_x10: i16::MIN,
            min_capacity_mah: u32::MAX,
            max_capacity_mah: 0,
            min_rpm: u32::MAX,
            max_rpm: 0,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    #[inline(always)]
    pub const fn has(&self, bit: u32) -> bool {
        (self.seen_mask & bit) != 0
    }

    #[inline(never)]
    pub fn pick_u8(&self, bit: u32, min_v: u8, max_v: u8, mode: TelemViewMode) -> Option<u8> {
        if !self.has(bit) {
            return None;
        }
        Some(if mode.is_min() { min_v } else { max_v })
    }

    #[inline(never)]
    pub fn pick_i8(&self, bit: u32, min_v: i8, max_v: i8, mode: TelemViewMode) -> Option<i8> {
        if !self.has(bit) {
            return None;
        }
        Some(if mode.is_min() { min_v } else { max_v })
    }

    #[inline(never)]
    pub fn pick_u16(&self, bit: u32, min_v: u16, max_v: u16, mode: TelemViewMode) -> Option<u16> {
        if !self.has(bit) {
            return None;
        }
        Some(if mode.is_min() { min_v } else { max_v })
    }

    #[inline(never)]
    pub fn pick_i16(&self, bit: u32, min_v: i16, max_v: i16, mode: TelemViewMode) -> Option<i16> {
        if !self.has(bit) {
            return None;
        }
        Some(if mode.is_min() { min_v } else { max_v })
    }

    #[inline(never)]
    pub fn pick_u32(&self, bit: u32, min_v: u32, max_v: u32, mode: TelemViewMode) -> Option<u32> {
        if !self.has(bit) {
            return None;
        }
        Some(if mode.is_min() { min_v } else { max_v })
    }

    /// Sample current live telemetry and update session min/max bounds.
    #[inline(never)]
    pub fn update(&mut self, proto: RfProtocol, telem: &TelemetryData, battery_mv: u16) {
        if battery_mv >= 1000 {
            rec_u16(
                &mut self.seen_mask,
                SEEN_TX_VBAT,
                &mut self.min_tx_vbat_mv,
                &mut self.max_tx_vbat_mv,
                battery_mv,
            );
        }

        #[cfg(any(feature = "rf-crsf", test))]
        if proto == RfProtocol::Crsf {
            let ct = crsf::get_telemetry();
            self.update_from_crsf(&ct, telem);
            return;
        }
        self.update_from_telem(proto, telem);
    }

    /// Update CRSF-specific session min/max values from a snapshot.
    #[cfg(any(feature = "rf-crsf", test))]
    #[inline(never)]
    pub fn update_from_crsf(&mut self, ct: &crsf::protocol::CrsfTelemetry, telem: &TelemetryData) {
        if !ct.connected {
            return;
        }
        if ct.last_link_ms > 0 {
            rec_u8(
                &mut self.seen_mask,
                SEEN_RSSI,
                &mut self.min_rssi,
                &mut self.max_rssi,
                ct.uplink_link_quality.min(100),
            );
            rec_i8(
                &mut self.seen_mask,
                SEEN_RSSI1,
                &mut self.min_rssi1_dbm,
                &mut self.max_rssi1_dbm,
                ct.uplink_rssi_1,
            );
            rec_i8(
                &mut self.seen_mask,
                SEEN_RSSI2,
                &mut self.min_rssi2_dbm,
                &mut self.max_rssi2_dbm,
                ct.uplink_rssi_2,
            );
            rec_i8(
                &mut self.seen_mask,
                SEEN_SNR,
                &mut self.min_snr,
                &mut self.max_snr,
                ct.uplink_snr,
            );
            rec_i16(
                &mut self.seen_mask,
                SEEN_TRSS,
                &mut self.min_trss,
                &mut self.max_trss,
                ct.downlink_rssi as i16,
            );
            rec_u8(
                &mut self.seen_mask,
                SEEN_TQLY,
                &mut self.min_tqly,
                &mut self.max_tqly,
                ct.downlink_link_quality.min(100),
            );
            rec_i8(
                &mut self.seen_mask,
                SEEN_TSNR,
                &mut self.min_tsnr,
                &mut self.max_tsnr,
                ct.downlink_snr,
            );
            if ct.tx_power_mw > 0 {
                rec_u16(
                    &mut self.seen_mask,
                    SEEN_TX_PWR,
                    &mut self.min_tx_pwr_mw,
                    &mut self.max_tx_pwr_mw,
                    ct.tx_power_mw,
                );
            }
        }
        if ct.last_vbat_ms > 0 {
            if ct.rx_battery_mv > 0 {
                rec_u16(
                    &mut self.seen_mask,
                    SEEN_RX_VBAT,
                    &mut self.min_rx_vbat_mv,
                    &mut self.max_rx_vbat_mv,
                    ct.rx_battery_mv,
                );
            }
            rec_u16(
                &mut self.seen_mask,
                SEEN_CURRENT,
                &mut self.min_current_ma,
                &mut self.max_current_ma,
                ct.rx_current_ma,
            );
            if ct.rx_capacity_mah > 0 {
                rec_u32(
                    &mut self.seen_mask,
                    SEEN_CAP,
                    &mut self.min_capacity_mah,
                    &mut self.max_capacity_mah,
                    ct.rx_capacity_mah,
                );
            }
        }
        if ct.last_cells_ms > 0 && ct.cell_min_mv > 0 {
            rec_u16(
                &mut self.seen_mask,
                SEEN_CELLS,
                &mut self.min_cell_mv,
                &mut self.max_cell_mv,
                ct.cell_min_mv,
            );
        }
        if ct.last_vspd_ms > 0 {
            rec_i16(
                &mut self.seen_mask,
                SEEN_VSPD,
                &mut self.min_vspeed_cms,
                &mut self.max_vspeed_cms,
                telem.vspeed_cms,
            );
        }
        if ct.last_alt_ms > 0 {
            rec_i16(
                &mut self.seen_mask,
                SEEN_ALT,
                &mut self.min_alt_m,
                &mut self.max_alt_m,
                telem.alt_m,
            );
        }
        if ct.last_rpm_ms > 0 {
            rec_u32(
                &mut self.seen_mask,
                SEEN_RPM,
                &mut self.min_rpm,
                &mut self.max_rpm,
                ct.rpm,
            );
        }
        if ct.last_temp_ms > 0 {
            rec_i16(
                &mut self.seen_mask,
                SEEN_TEMP,
                &mut self.min_temp_c_x10,
                &mut self.max_temp_c_x10,
                ct.temp_c_x10,
            );
        }
        if ct.last_gps_ms > 0 {
            rec_u16(
                &mut self.seen_mask,
                SEEN_GSPD,
                &mut self.min_gspd_kmh_x10,
                &mut self.max_gspd_kmh_x10,
                ct.gps_groundspeed_kmh_x10,
            );
            rec_u8(
                &mut self.seen_mask,
                SEEN_SATS,
                &mut self.min_sats,
                &mut self.max_sats,
                ct.gps_satellites,
            );
            rec_i16(
                &mut self.seen_mask,
                SEEN_GALT,
                &mut self.min_galt_m,
                &mut self.max_galt_m,
                ct.gps_alt_rel_m(),
            );
        }
    }

    fn update_from_telem(&mut self, proto: RfProtocol, telem: &TelemetryData) {
        if !telem.connected {
            return;
        }
        rec_u8(
            &mut self.seen_mask,
            SEEN_RSSI,
            &mut self.min_rssi,
            &mut self.max_rssi,
            telem.rssi.min(100),
        );
        if telem.rx_voltage_mv > 0 {
            rec_u16(
                &mut self.seen_mask,
                SEEN_RX_VBAT,
                &mut self.min_rx_vbat_mv,
                &mut self.max_rx_vbat_mv,
                telem.rx_voltage_mv,
            );
        }
        if telem.last_current_ms > 0 {
            rec_u16(
                &mut self.seen_mask,
                SEEN_CURRENT,
                &mut self.min_current_ma,
                &mut self.max_current_ma,
                telem.current_ma,
            );
            if telem.capacity_mah > 0 {
                rec_u32(
                    &mut self.seen_mask,
                    SEEN_CAP,
                    &mut self.min_capacity_mah,
                    &mut self.max_capacity_mah,
                    telem.capacity_mah,
                );
            }
        }
        if telem.last_vspd_ms > 0 {
            rec_i16(
                &mut self.seen_mask,
                SEEN_VSPD,
                &mut self.min_vspeed_cms,
                &mut self.max_vspeed_cms,
                telem.vspeed_cms,
            );
        }
        if telem.last_alt_ms > 0 {
            rec_i16(
                &mut self.seen_mask,
                SEEN_ALT,
                &mut self.min_alt_m,
                &mut self.max_alt_m,
                telem.alt_m,
            );
        }
        if telem.last_rpm_ms > 0 {
            rec_u32(
                &mut self.seen_mask,
                SEEN_RPM,
                &mut self.min_rpm,
                &mut self.max_rpm,
                telem.rpm,
            );
        }
        if telem.last_temp_ms > 0 {
            rec_i16(
                &mut self.seen_mask,
                SEEN_TEMP,
                &mut self.min_temp_c_x10,
                &mut self.max_temp_c_x10,
                telem.temp_c_x10,
            );
        }
        if telem.last_gps_ms > 0 {
            rec_u16(
                &mut self.seen_mask,
                SEEN_GSPD,
                &mut self.min_gspd_kmh_x10,
                &mut self.max_gspd_kmh_x10,
                telem.gps_speed_kmh_x10,
            );
            rec_u8(
                &mut self.seen_mask,
                SEEN_SATS,
                &mut self.min_sats,
                &mut self.max_sats,
                telem.gps_satellites,
            );
            rec_i16(
                &mut self.seen_mask,
                SEEN_GALT,
                &mut self.min_galt_m,
                &mut self.max_galt_m,
                telem.gps_alt_m,
            );
        }

        #[cfg(any(feature = "rf-cc2500", feature = "rf-mpm"))]
        if matches!(proto, RfProtocol::Mpm | RfProtocol::Cc2500) {
            let mt = crate::rf::mpm::get_telemetry();
            if mt.connected && mt.last_rssi_ms > 0 {
                rec_i16(
                    &mut self.seen_mask,
                    SEEN_TRSS,
                    &mut self.min_trss,
                    &mut self.max_trss,
                    mt.tx_rssi as i16,
                );
                rec_u8(
                    &mut self.seen_mask,
                    SEEN_TQLY,
                    &mut self.min_tqly,
                    &mut self.max_tqly,
                    mt.tx_lqi.min(100),
                );
            }
        }
        #[cfg(not(any(feature = "rf-cc2500", feature = "rf-mpm")))]
        let _ = proto;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_session_minmax_tracking_and_reset() {
        let mut mm = SessionMinMax::new();
        assert_eq!(mm.seen_mask, 0);
        assert!(core::mem::size_of::<SessionMinMax>() <= 96);

        let mut t = TelemetryData::default();
        t.connected = true;
        t.rssi = 92;
        t.rx_voltage_mv = 5100;
        t.alt_m = 45;
        t.last_alt_ms = 1000;
        t.vspeed_cms = 220;
        t.last_vspd_ms = 1000;
        t.current_ma = 12400;
        t.capacity_mah = 150;
        t.last_current_ms = 1000;
        t.temp_c_x10 = 320;
        t.last_temp_ms = 1000;
        mm.update(RfProtocol::Afhds2a, &t, 4150);

        // Second sample: lower voltage/RSSI, higher altitude/current/temp, sinking vario
        t.rssi = 64;
        t.rx_voltage_mv = 4780;
        t.alt_m = 185;
        t.vspeed_cms = -140;
        t.current_ma = 34800;
        t.capacity_mah = 620;
        t.temp_c_x10 = 515;
        mm.update(RfProtocol::Afhds2a, &t, 3980);

        assert_eq!(
            mm.pick_u8(SEEN_RSSI, mm.min_rssi, mm.max_rssi, TelemViewMode::Min),
            Some(64)
        );
        assert_eq!(
            mm.pick_u8(SEEN_RSSI, mm.min_rssi, mm.max_rssi, TelemViewMode::Max),
            Some(92)
        );
        assert_eq!(mm.min_rx_vbat_mv, 4780);
        assert_eq!(mm.max_rx_vbat_mv, 5100);
        assert_eq!(mm.min_tx_vbat_mv, 3980);
        assert_eq!(mm.max_tx_vbat_mv, 4150);
        assert_eq!(mm.min_alt_m, 45);
        assert_eq!(mm.max_alt_m, 185);
        assert_eq!(mm.min_vspeed_cms, -140);
        assert_eq!(mm.max_vspeed_cms, 220);
        assert_eq!(mm.min_current_ma, 12400);
        assert_eq!(mm.max_current_ma, 34800);
        assert_eq!(mm.max_capacity_mah, 620);
        assert_eq!(mm.min_temp_c_x10, 320);
        assert_eq!(mm.max_temp_c_x10, 515);

        // Disconnected frame with zeros must NOT pollute min values
        let disc = TelemetryData::default();
        mm.update(RfProtocol::Afhds2a, &disc, 4000);
        assert_eq!(mm.min_rssi, 64);
        assert_eq!(mm.min_rx_vbat_mv, 4780);

        // Reset clears all tracked extremes
        mm.reset();
        assert_eq!(mm.seen_mask, 0);
        assert_eq!(
            mm.pick_u8(SEEN_RSSI, mm.min_rssi, mm.max_rssi, TelemViewMode::Min),
            None
        );
    }

    #[test]
    fn test_session_minmax_crsf_signed_rssi() {
        let mut mm = SessionMinMax::new();
        let mut ct = crsf::protocol::CrsfTelemetry::default();
        let telem = TelemetryData {
            connected: true,
            alt_m: 120,
            vspeed_cms: 80,
            ..Default::default()
        };
        ct.connected = true;
        ct.last_link_ms = 1000;
        ct.uplink_link_quality = 99;
        ct.uplink_rssi_1 = -58;
        ct.uplink_rssi_2 = -62;
        ct.downlink_rssi = -65;
        ct.uplink_snr = 9;
        ct.tx_power_mw = 25;
        mm.update_from_crsf(&ct, &telem);

        ct.uplink_link_quality = 72;
        ct.uplink_rssi_1 = -104;
        ct.uplink_rssi_2 = -98;
        ct.downlink_rssi = -101;
        ct.uplink_snr = -4;
        ct.tx_power_mw = 250;
        mm.update_from_crsf(&ct, &telem);

        assert_eq!(mm.min_rssi, 72);
        assert_eq!(mm.max_rssi, 99);
        assert_eq!(mm.min_rssi1_dbm, -104);
        assert_eq!(mm.max_rssi1_dbm, -58);
        assert_eq!(mm.min_rssi2_dbm, -98);
        assert_eq!(mm.max_rssi2_dbm, -62);
        assert_eq!(mm.min_trss, -101);
        assert_eq!(mm.max_trss, -65);
        assert_eq!(mm.min_snr, -4);
        assert_eq!(mm.max_snr, 9);
        assert_eq!(mm.min_tx_pwr_mw, 25);
        assert_eq!(mm.max_tx_pwr_mw, 250);
    }

    #[test]
    fn test_telem_view_mode_cycle() {
        let m = TelemViewMode::Live;
        assert_eq!(m.next(), TelemViewMode::Min);
        assert_eq!(m.next().next(), TelemViewMode::Max);
        assert_eq!(m.next().next().next(), TelemViewMode::Live);
    }
}
