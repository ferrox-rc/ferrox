//! Page 4 (P5/5): Telemetry, RF Diagnostics, and Custom Tile Dashboard.
//!
//! - Always available: 4-Tile (2x2) custom telemetry, Timers 1..4 (`11`, `29..=31`),
//!   and protocol-native diagnostics (CRSF Link Diag / Telemetry Sensors).
//! - With `advanced-telem` (default on STM32F4, opt-in on STM32F0): 6-Tile (2x3) and
//!   8-Tile (2x4) custom layouts plus per-sensor Session Min/Max (`LIVE`/`MIN`/`MAX`).

use crate::board::RfProtocol;
#[cfg(any(feature = "rf-crsf", test))]
use crate::crsf;
use crate::display::St7567;
use crate::rf::afhds2a::TelemetryData;
use crate::storage::RadioStorage;
#[cfg(feature = "advanced-telem")]
use crate::storage::{TELEM_LAYOUT_6, TELEM_LAYOUT_8};
use crate::timer::TimerBank;
#[cfg(feature = "advanced-telem")]
use crate::ui::dashboard::minmax::{
    SessionMinMax, TelemViewMode, SEEN_ALT, SEEN_CAP, SEEN_CELLS, SEEN_CURRENT, SEEN_GALT,
    SEEN_GSPD, SEEN_RPM, SEEN_RSSI, SEEN_RX_VBAT, SEEN_SATS, SEEN_TEMP, SEEN_TX_VBAT, SEEN_VSPD,
};
#[cfg(all(
    feature = "advanced-telem",
    any(feature = "rf-crsf", feature = "rf-cc2500", feature = "rf-mpm", test)
))]
use crate::ui::dashboard::minmax::{SEEN_TQLY, SEEN_TRSS};
#[cfg(all(feature = "advanced-telem", any(feature = "rf-crsf", test)))]
use crate::ui::dashboard::minmax::{SEEN_RSSI1, SEEN_RSSI2, SEEN_SNR, SEEN_TSNR, SEEN_TX_PWR};
use crate::ui::format::{
    ascii_as_str, format_fixed, format_timer, format_vbat, u32_to_dec_5, SignMode,
};
use crate::ui::widgets;

const FLAG_STALE: u8 = 1 << 0;
const FLAG_ALERT: u8 = 1 << 1;

/// Compact 2-byte return value for [`format_sensor_value`] (fits in a single Cortex-M0 register).
#[derive(Copy, Clone, Debug)]
pub struct ReadingMeta {
    pub len: u8,
    pub flags: u8,
}

impl ReadingMeta {
    #[inline(always)]
    pub const fn new(len: usize, is_stale: bool, is_alert: bool) -> Self {
        let mut flags = 0u8;
        if is_stale {
            flags |= FLAG_STALE;
        }
        if is_alert {
            flags |= FLAG_ALERT;
        }
        Self {
            len: len as u8,
            flags,
        }
    }

    #[inline(always)]
    pub const fn is_stale(self) -> bool {
        (self.flags & FLAG_STALE) != 0
    }

    #[inline(always)]
    pub const fn is_alert(self) -> bool {
        (self.flags & FLAG_ALERT) != 0
    }
}

const TILE_LABELS: [&str; 32] = [
    "RX BAT", "RSSI", "TX BAT", "CURRENT", "CAP mAh", "PWR mW", "SNR dB", "RATE", "ANTENNA",
    "PKTS TX", "PKTS RX", "TIMER 1", "VSPD", "ALT", "CELLS", "RPM", "TEMP", "GSPD", "SATS", "HDG",
    "PITCH", "ROLL", "SLOT OFF", "1RSS", "2RSS", "GALT", "TRSS", "TQLY", "TSNR", "TIMER 2",
    "TIMER 3", "TIMER 4",
];

#[cfg(feature = "advanced-telem")]
const TILE_SHORT_LABELS: [&str; 32] = [
    "RXV", "RSS", "TXV", "CUR", "CAP", "PWR", "SNR", "RAT", "ANT", "TXP", "RXP", "T1", "VSP",
    "ALT", "CEL", "RPM", "TMP", "GSP", "SAT", "HDG", "PIT", "ROL", "---", "1RS", "2RS", "GAL",
    "TRS", "TQL", "TSN", "T2", "T3", "T4",
];

#[inline(always)]
pub const fn tile_label(sensor_id: u8, is_crsf: bool) -> &'static str {
    if sensor_id == 1 && is_crsf {
        "LINK Q"
    } else if (sensor_id as usize) < TILE_LABELS.len() {
        TILE_LABELS[sensor_id as usize]
    } else {
        "SLOT OFF"
    }
}

#[cfg(feature = "advanced-telem")]
#[inline(always)]
const fn tile_short_label(sensor_id: u8, is_crsf: bool) -> &'static str {
    if sensor_id == 1 && is_crsf {
        "LQ"
    } else if (sensor_id as usize) < TILE_SHORT_LABELS.len() {
        TILE_SHORT_LABELS[sensor_id as usize]
    } else {
        "---"
    }
}

#[inline(never)]
fn check_sensor_status(last_ms: u32, now_ms: u32, connected: bool) -> (bool, bool) {
    if last_ms == 0 {
        (false, false)
    } else {
        let elapsed = now_ms.wrapping_sub(last_ms);
        let stale = !connected || (elapsed >= 2500);
        (true, stale)
    }
}

#[inline(never)]
fn append_stale<'a>(s: &'a str, is_stale: bool, buf: &'a mut [u8; 12]) -> &'a str {
    if !is_stale {
        return s;
    }
    let bytes = s.as_bytes();
    let copy_len = bytes.len().min(buf.len() - 1);
    buf[..copy_len].copy_from_slice(&bytes[..copy_len]);
    buf[copy_len] = b'*';
    ascii_as_str(&buf[..copy_len + 1])
}

#[inline(never)]
fn draw_diag_val(lcd: &mut St7567, x: i32, y: i32, val_str: &str, is_stale: bool) {
    let mut s_buf = [0u8; 12];
    let s = append_stale(val_str, is_stale, &mut s_buf);
    lcd.draw_str_6x10(x, y, s, false);
}

#[inline(never)]
fn draw_diag_stat(
    lcd: &mut St7567,
    x: i32,
    y: i32,
    has_data: bool,
    val_str: &str,
    placeholder: &str,
    is_stale: bool,
) {
    if has_data {
        draw_diag_val(lcd, x, y, val_str, is_stale);
    } else {
        lcd.draw_str_6x10(x, y, placeholder, false);
    }
}

#[inline(never)]
fn render_tile_4(lcd: &mut St7567, x: i32, y: i32, label: &str, val: &str, is_stale: bool) {
    lcd.draw_str_4x6(x, y, label, false);
    if is_stale {
        lcd.draw_str_4x6(x + 50, y, "*", false);
    }
    draw_diag_val(lcd, x, y + 7, val, is_stale);
}

#[cfg(feature = "advanced-telem")]
#[inline(never)]
fn render_tile_compact(lcd: &mut St7567, x: i32, y: i32, label: &str, val: &str, is_stale: bool) {
    lcd.draw_str_4x6(x, y + 2, label, false);
    let label_end = x + (label.len() as i32 * 4) + 2;
    let col_right = x + 60;
    let mut s_buf = [0u8; 12];
    let s = append_stale(val, is_stale, &mut s_buf);
    let w6 = s.len() as i32 * 6;
    if label_end + w6 <= col_right {
        lcd.draw_str_6x10(col_right - w6, y, s, false);
    } else {
        let w4 = s.len() as i32 * 4;
        lcd.draw_str_4x6((col_right - w4).max(label_end), y + 2, s, false);
    }
}

#[inline(never)]
fn meters_to_feet(m: i32) -> i32 {
    let half = if m >= 0 { 50 } else { -50 };
    (m * 328 + half) / 100
}

#[cfg(any(feature = "rf-crsf", test))]
#[inline(never)]
fn format_dbm_signed(val_dbm: i8, buf: &mut [u8; 12]) -> usize {
    let mag = val_dbm.unsigned_abs() as i32;
    buf[0] = b'-';
    let s = format_fixed(mag, 0, 0, false, SignMode::None, "dB", &mut buf[1..]);
    1 + s.len()
}

#[inline(never)]
fn write_str(src: &str, buf: &mut [u8; 12]) -> usize {
    let bytes = src.as_bytes();
    let len = bytes.len().min(buf.len());
    buf[..len].copy_from_slice(&bytes[..len]);
    len
}

#[inline(never)]
fn write_vbat(mv: u16, buf: &mut [u8; 12]) -> usize {
    let mut v_buf = [0u8; 6];
    let s = format_vbat(mv, &mut v_buf);
    write_str(s, buf)
}

#[inline(never)]
fn write_pct_padded(val: u8, buf: &mut [u8; 12]) -> usize {
    let v = val.min(100);
    buf[0..4].copy_from_slice(b"100%");
    if v < 100 {
        buf[0] = b' ';
        buf[1] = if v >= 10 { b'0' + (v / 10) } else { b' ' };
        buf[2] = b'0' + (v % 10);
    }
    4
}

#[inline(never)]
fn format_timer_into(
    t_idx: usize,
    storage: &RadioStorage,
    timers: &TimerBank,
    buf: &mut [u8; 12],
) -> ReadingMeta {
    let cfg = storage.active_model().timer_config(t_idx);
    if let Some((secs, expired)) = timers.display_value(t_idx, &cfg) {
        let mut t_buf = [0u8; 8];
        let s = format_timer(secs, expired, &mut t_buf);
        ReadingMeta::new(write_str(s, buf), false, expired)
    } else {
        ReadingMeta::new(write_str("--:--", buf), false, false)
    }
}

/// Format any telemetry sensor (`0..=31`) into `buf` and return compact [`ReadingMeta`].
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub fn format_sensor_value(
    sensor_id: u8,
    proto: RfProtocol,
    is_imperial: bool,
    telem: &TelemetryData,
    battery_mv: u16,
    storage: &RadioStorage,
    timers: &TimerBank,
    #[cfg(feature = "advanced-telem")] minmax: &SessionMinMax,
    #[cfg(feature = "advanced-telem")] view_mode: TelemViewMode,
    now_ms: u32,
    buf: &mut [u8; 12],
) -> ReadingMeta {
    #[cfg(any(feature = "rf-crsf", test))]
    let is_crsf = proto == RfProtocol::Crsf;
    #[cfg(not(any(feature = "rf-crsf", test)))]
    let is_crsf = false;
    #[cfg(not(any(feature = "rf-crsf", test)))]
    let _ = is_crsf;
    let is_db_rssi = matches!(proto, RfProtocol::Mpm | RfProtocol::Cc2500);
    #[cfg(any(feature = "rf-crsf", test))]
    let ct = crsf::get_telemetry();
    #[cfg(feature = "advanced-telem")]
    let use_mm = view_mode != TelemViewMode::Live;

    match sensor_id {
        0 => {
            #[cfg(feature = "advanced-telem")]
            if use_mm {
                return match minmax.pick_u16(
                    SEEN_RX_VBAT,
                    minmax.min_rx_vbat_mv,
                    minmax.max_rx_vbat_mv,
                    view_mode,
                ) {
                    Some(v) if v > 0 => ReadingMeta::new(write_vbat(v, buf), false, false),
                    _ => ReadingMeta::new(write_str("----", buf), false, false),
                };
            }
            #[cfg(any(feature = "rf-crsf", test))]
            let (last_ms, connected, mv) = if is_crsf {
                (ct.last_vbat_ms, ct.connected, ct.rx_battery_mv)
            } else {
                (telem.last_rx_voltage_ms, telem.connected, telem.rx_voltage_mv)
            };
            #[cfg(not(any(feature = "rf-crsf", test)))]
            let (last_ms, connected, mv) =
                (telem.last_rx_voltage_ms, telem.connected, telem.rx_voltage_mv);
            let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
            let len = if has && mv > 0 {
                write_vbat(mv, buf)
            } else {
                write_str("----", buf)
            };
            ReadingMeta::new(len, stale, false)
        }
        1 => {
            #[cfg(feature = "advanced-telem")]
            if use_mm {
                let len = match minmax.pick_u8(SEEN_RSSI, minmax.min_rssi, minmax.max_rssi, view_mode) {
                    Some(r) if is_db_rssi && !is_crsf => {
                        format_fixed(r as i32, 0, 0, false, SignMode::None, "dB", buf).len()
                    }
                    Some(r) => write_pct_padded(r, buf),
                    None if is_db_rssi && !is_crsf => write_str("--dB", buf),
                    None => write_str("---%", buf),
                };
                return ReadingMeta::new(len, false, false);
            }
            #[cfg(any(feature = "rf-crsf", test))]
            if is_crsf {
                let (has, stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
                let len = if has {
                    write_pct_padded(ct.uplink_link_quality, buf)
                } else {
                    write_str("---%", buf)
                };
                return ReadingMeta::new(len, stale, false);
            }
            let last_ms = if telem.last_rssi_ms != 0 {
                telem.last_rssi_ms
            } else {
                telem.last_rx_voltage_ms
            };
            let (mut has, stale) = check_sensor_status(last_ms, now_ms, telem.connected);
            if telem.connected && last_ms == 0 {
                has = true;
            }
            let len = if is_db_rssi {
                if has {
                    format_fixed(
                        telem.rssi.min(100) as i32,
                        0,
                        0,
                        false,
                        SignMode::None,
                        "dB",
                        buf,
                    )
                    .len()
                } else {
                    write_str("--dB", buf)
                }
            } else if has {
                write_pct_padded(telem.rssi, buf)
            } else {
                write_str("---%", buf)
            };
            ReadingMeta::new(len, stale, false)
        }
        2 => {
            #[cfg(feature = "advanced-telem")]
            if use_mm {
                let len = match minmax.pick_u16(
                    SEEN_TX_VBAT,
                    minmax.min_tx_vbat_mv,
                    minmax.max_tx_vbat_mv,
                    view_mode,
                ) {
                    Some(mv) => write_vbat(mv, buf),
                    None => write_str("----", buf),
                };
                return ReadingMeta::new(len, false, false);
            }
            ReadingMeta::new(write_vbat(battery_mv, buf), false, false)
        }
        3 => {
            #[cfg(feature = "advanced-telem")]
            if use_mm {
                let len = match minmax.pick_u16(
                    SEEN_CURRENT,
                    minmax.min_current_ma,
                    minmax.max_current_ma,
                    view_mode,
                ) {
                    Some(ma) => format_fixed((ma / 100) as i32, 1, 0, false, SignMode::None, "A", buf).len(),
                    None => write_str("0.0A", buf),
                };
                return ReadingMeta::new(len, false, false);
            }
            #[cfg(any(feature = "rf-crsf", test))]
            let (last_ms, connected, ma) = if is_crsf {
                (ct.last_vbat_ms, ct.connected, ct.rx_current_ma)
            } else {
                (telem.last_current_ms, telem.connected, telem.current_ma)
            };
            #[cfg(not(any(feature = "rf-crsf", test)))]
            let (last_ms, connected, ma) =
                (telem.last_current_ms, telem.connected, telem.current_ma);
            let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
            let len = if has {
                format_fixed((ma / 100) as i32, 1, 0, false, SignMode::None, "A", buf).len()
            } else {
                write_str("0.0A", buf)
            };
            ReadingMeta::new(len, stale, false)
        }
        4 => {
            #[cfg(feature = "advanced-telem")]
            if use_mm {
                let len = match minmax.pick_u32(
                    SEEN_CAP,
                    minmax.min_capacity_mah,
                    minmax.max_capacity_mah,
                    view_mode,
                ) {
                    Some(cap) => format_fixed(cap.min(99999) as i32, 0, 0, false, SignMode::None, "", buf).len(),
                    None => write_str("0", buf),
                };
                return ReadingMeta::new(len, false, false);
            }
            #[cfg(any(feature = "rf-crsf", test))]
            let (last_ms, connected, cap) = if is_crsf {
                (ct.last_vbat_ms, ct.connected, ct.rx_capacity_mah)
            } else {
                (telem.last_current_ms, telem.connected, telem.capacity_mah)
            };
            #[cfg(not(any(feature = "rf-crsf", test)))]
            let (last_ms, connected, cap) =
                (telem.last_current_ms, telem.connected, telem.capacity_mah);
            let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
            let len = if (has || cap > 0) && cap > 0 {
                format_fixed(cap.min(99999) as i32, 0, 0, false, SignMode::None, "", buf).len()
            } else {
                write_str("0", buf)
            };
            ReadingMeta::new(len, stale, false)
        }
        #[cfg(any(feature = "rf-crsf", test))]
        5 => {
            #[cfg(feature = "advanced-telem")]
            if use_mm {
                let len = match minmax.pick_u16(
                    SEEN_TX_PWR,
                    minmax.min_tx_pwr_mw,
                    minmax.max_tx_pwr_mw,
                    view_mode,
                ) {
                    Some(mw) => format_fixed(mw as i32, 0, 0, false, SignMode::None, "", buf).len(),
                    None => write_str("---", buf),
                };
                return ReadingMeta::new(len, false, false);
            }
            let (has, stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
            let len = if is_crsf && has && ct.tx_power_mw > 0 {
                format_fixed(ct.tx_power_mw as i32, 0, 0, false, SignMode::None, "", buf).len()
            } else {
                write_str("---", buf)
            };
            ReadingMeta::new(len, stale, false)
        }
        #[cfg(any(feature = "rf-crsf", test))]
        6 => {
            #[cfg(feature = "advanced-telem")]
            if use_mm {
                let len = match minmax.pick_i8(SEEN_SNR, minmax.min_snr, minmax.max_snr, view_mode)
                {
                    Some(snr) => {
                        format_fixed(snr as i32, 0, 2, true, SignMode::Force, "dB", buf).len()
                    }
                    None => write_str("--dB", buf),
                };
                return ReadingMeta::new(len, false, false);
            }
            let (has, stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
            let len = if is_crsf && has {
                format_fixed(ct.uplink_snr as i32, 0, 2, true, SignMode::Force, "dB", buf).len()
            } else {
                write_str("--dB", buf)
            };
            ReadingMeta::new(len, stale, false)
        }
        #[cfg(any(feature = "rf-crsf", test))]
        7 => {
            let (has, stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
            let s = if is_crsf && has {
                crsf::protocol::rf_mode_to_str(ct.rf_mode)
            } else {
                "---"
            };
            #[cfg(feature = "advanced-telem")]
            let stale = !use_mm && stale;
            ReadingMeta::new(write_str(s, buf), stale, false)
        }
        #[cfg(any(feature = "rf-crsf", test))]
        8 => {
            let (has, stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
            let s = if is_crsf && has {
                if ct.active_antenna == 0 {
                    "ANT 1"
                } else {
                    "ANT 2"
                }
            } else {
                "ANT -"
            };
            #[cfg(feature = "advanced-telem")]
            let stale = !use_mm && stale;
            ReadingMeta::new(write_str(s, buf), stale, false)
        }
        9 => ReadingMeta::new(
            format_fixed(telem.packets_sent as i32, 0, 0, false, SignMode::None, "", buf).len(),
            false,
            false,
        ),
        10 => ReadingMeta::new(
            format_fixed(
                telem.packets_received as i32,
                0,
                0,
                false,
                SignMode::None,
                "",
                buf,
            )
            .len(),
            false,
            false,
        ),
        11 => format_timer_into(0, storage, timers, buf),
        29 => format_timer_into(1, storage, timers, buf),
        30 => format_timer_into(2, storage, timers, buf),
        31 => format_timer_into(3, storage, timers, buf),
        12 => {
            let unit = if is_imperial { "f/s" } else { "m/s" };
            let fmt_vspd = |cms: i16, b: &mut [u8; 12]| {
                let raw_dm_s = cms as i32 / 10;
                let disp = if is_imperial {
                    meters_to_feet(raw_dm_s)
                } else {
                    raw_dm_s
                };
                format_fixed(disp, 1, 0, false, SignMode::Force, unit, b).len()
            };
            #[cfg(feature = "advanced-telem")]
            if use_mm {
                let len = match minmax.pick_i16(
                    SEEN_VSPD,
                    minmax.min_vspeed_cms,
                    minmax.max_vspeed_cms,
                    view_mode,
                ) {
                    Some(cms) => fmt_vspd(cms, buf),
                    None => write_str(if is_imperial { "---f/s" } else { "---m/s" }, buf),
                };
                return ReadingMeta::new(len, false, false);
            }
            #[cfg(any(feature = "rf-crsf", test))]
            let (last_ms, connected) = if is_crsf {
                (ct.last_vspd_ms, ct.connected)
            } else {
                (telem.last_vspd_ms, telem.connected)
            };
            #[cfg(not(any(feature = "rf-crsf", test)))]
            let (last_ms, connected) = (telem.last_vspd_ms, telem.connected);
            let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
            let len = if has {
                fmt_vspd(telem.vspeed_cms, buf)
            } else {
                write_str(if is_imperial { "---f/s" } else { "---m/s" }, buf)
            };
            ReadingMeta::new(len, stale, false)
        }
        13 => {
            let unit = if is_imperial { "ft" } else { "m" };
            let fmt_alt = |m: i16, b: &mut [u8; 12]| {
                let disp = if is_imperial {
                    meters_to_feet(m as i32)
                } else {
                    m as i32
                };
                format_fixed(disp, 0, 0, false, SignMode::None, unit, b).len()
            };
            #[cfg(feature = "advanced-telem")]
            if use_mm {
                let len = match minmax.pick_i16(SEEN_ALT, minmax.min_alt_m, minmax.max_alt_m, view_mode)
                {
                    Some(m) => fmt_alt(m, buf),
                    None => write_str(if is_imperial { "---ft" } else { "---m" }, buf),
                };
                return ReadingMeta::new(len, false, false);
            }
            #[cfg(any(feature = "rf-crsf", test))]
            let (last_ms, connected) = if is_crsf {
                (ct.last_alt_ms, ct.connected)
            } else {
                (telem.last_alt_ms, telem.connected)
            };
            #[cfg(not(any(feature = "rf-crsf", test)))]
            let (last_ms, connected) = (telem.last_alt_ms, telem.connected);
            let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
            let len = if has {
                fmt_alt(telem.alt_m, buf)
            } else {
                write_str(if is_imperial { "---ft" } else { "---m" }, buf)
            };
            ReadingMeta::new(len, stale, false)
        }
        14 => {
            #[cfg(feature = "advanced-telem")]
            if use_mm {
                let len = if let Some(mv) = minmax.pick_u16(
                    SEEN_CELLS,
                    minmax.min_cell_mv,
                    minmax.max_cell_mv,
                    view_mode,
                ) {
                    format_fixed((mv / 10) as i32, 2, 0, false, SignMode::None, "V", buf).len()
                } else if let Some(mv) = minmax.pick_u16(
                    SEEN_RX_VBAT,
                    minmax.min_rx_vbat_mv,
                    minmax.max_rx_vbat_mv,
                    view_mode,
                ) {
                    write_vbat(mv, buf)
                } else {
                    write_str("---V", buf)
                };
                return ReadingMeta::new(len, false, false);
            }
            #[cfg(any(feature = "rf-crsf", test))]
            if is_crsf {
                let (has, stale) = check_sensor_status(ct.last_cells_ms, now_ms, ct.connected);
                let len = if has && ct.cell_count > 0 && ct.cell_min_mv > 0 {
                    let mut pos = 0;
                    if ct.cell_count > 1 && ct.cell_count < 10 {
                        buf[0] = b'0' + ct.cell_count;
                        buf[1] = b'S';
                        buf[2] = b' ';
                        pos = 3;
                    }
                    pos + format_fixed(
                        (ct.cell_min_mv / 10) as i32,
                        2,
                        0,
                        false,
                        SignMode::None,
                        "V",
                        &mut buf[pos..],
                    )
                    .len()
                } else if has && ct.rx_battery_mv > 0 {
                    write_vbat(ct.rx_battery_mv, buf)
                } else {
                    write_str("---V", buf)
                };
                return ReadingMeta::new(len, stale, false);
            }
            let (has, stale) =
                check_sensor_status(telem.last_rx_voltage_ms, now_ms, telem.connected);
            let len = if has && telem.rx_voltage_mv > 0 {
                write_vbat(telem.rx_voltage_mv, buf)
            } else {
                write_str("---V", buf)
            };
            ReadingMeta::new(len, stale, false)
        }
        15 => {
            let fmt_rpm = |rpm: u32, b: &mut [u8; 12]| {
                if rpm >= 100_000 {
                    format_fixed((rpm / 1000) as i32, 0, 0, false, SignMode::None, "k", b).len()
                } else {
                    format_fixed(rpm as i32, 0, 0, false, SignMode::None, "", b).len()
                }
            };
            #[cfg(feature = "advanced-telem")]
            if use_mm {
                let len = match minmax.pick_u32(SEEN_RPM, minmax.min_rpm, minmax.max_rpm, view_mode)
                {
                    Some(r) => fmt_rpm(r, buf),
                    None => write_str("----", buf),
                };
                return ReadingMeta::new(len, false, false);
            }
            #[cfg(any(feature = "rf-crsf", test))]
            let (last_ms, connected, rpm) = if is_crsf {
                (ct.last_rpm_ms, ct.connected, ct.rpm)
            } else {
                (telem.last_rpm_ms, telem.connected, telem.rpm)
            };
            #[cfg(not(any(feature = "rf-crsf", test)))]
            let (last_ms, connected, rpm) = (telem.last_rpm_ms, telem.connected, telem.rpm);
            let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
            let len = if has {
                fmt_rpm(rpm, buf)
            } else {
                write_str("----", buf)
            };
            ReadingMeta::new(len, stale, false)
        }
        16 => {
            let unit = if is_imperial { "F" } else { "C" };
            let fmt_temp = |tx10: i16, b: &mut [u8; 12]| {
                let disp = if is_imperial {
                    ((tx10 as i32) * 9) / 5 + 320
                } else {
                    tx10 as i32
                };
                format_fixed(disp, 1, 0, false, SignMode::None, unit, b).len()
            };
            #[cfg(feature = "advanced-telem")]
            if use_mm {
                let len = match minmax.pick_i16(
                    SEEN_TEMP,
                    minmax.min_temp_c_x10,
                    minmax.max_temp_c_x10,
                    view_mode,
                ) {
                    Some(t) => fmt_temp(t, buf),
                    None => write_str(if is_imperial { "---F" } else { "---C" }, buf),
                };
                return ReadingMeta::new(len, false, false);
            }
            #[cfg(any(feature = "rf-crsf", test))]
            let (last_ms, connected, tx10) = if is_crsf {
                (ct.last_temp_ms, ct.connected, ct.temp_c_x10)
            } else {
                (telem.last_temp_ms, telem.connected, telem.temp_c_x10)
            };
            #[cfg(not(any(feature = "rf-crsf", test)))]
            let (last_ms, connected, tx10) =
                (telem.last_temp_ms, telem.connected, telem.temp_c_x10);
            let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
            let len = if has {
                fmt_temp(tx10, buf)
            } else {
                write_str(if is_imperial { "---F" } else { "---C" }, buf)
            };
            ReadingMeta::new(len, stale, false)
        }
        17 => {
            let unit = if is_imperial { "mph" } else { "kmh" };
            let fmt_spd = |kmh_x10: u16, b: &mut [u8; 12]| {
                let kmh = (kmh_x10 / 10) as i32;
                let spd = if is_imperial {
                    (kmh * 621 + 500) / 1000
                } else {
                    kmh
                };
                format_fixed(spd, 0, 0, false, SignMode::None, unit, b).len()
            };
            #[cfg(feature = "advanced-telem")]
            if use_mm {
                let len = match minmax.pick_u16(
                    SEEN_GSPD,
                    minmax.min_gspd_kmh_x10,
                    minmax.max_gspd_kmh_x10,
                    view_mode,
                ) {
                    Some(v) => fmt_spd(v, buf),
                    None => write_str(if is_imperial { "---mp" } else { "---km" }, buf),
                };
                return ReadingMeta::new(len, false, false);
            }
            #[cfg(any(feature = "rf-crsf", test))]
            let (last_ms, connected, kmh_x10) = if is_crsf {
                (ct.last_gps_ms, ct.connected, ct.gps_groundspeed_kmh_x10)
            } else {
                (telem.last_gps_ms, telem.connected, telem.gps_speed_kmh_x10)
            };
            #[cfg(not(any(feature = "rf-crsf", test)))]
            let (last_ms, connected, kmh_x10) =
                (telem.last_gps_ms, telem.connected, telem.gps_speed_kmh_x10);
            let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
            let len = if has {
                fmt_spd(kmh_x10, buf)
            } else {
                write_str(if is_imperial { "---mp" } else { "---km" }, buf)
            };
            ReadingMeta::new(len, stale, false)
        }
        18 => {
            #[cfg(feature = "advanced-telem")]
            if use_mm {
                let len = match minmax.pick_u8(SEEN_SATS, minmax.min_sats, minmax.max_sats, view_mode)
                {
                    Some(s) => format_fixed(s as i32, 0, 0, false, SignMode::None, "", buf).len(),
                    None => write_str("--", buf),
                };
                return ReadingMeta::new(len, false, false);
            }
            #[cfg(any(feature = "rf-crsf", test))]
            let (last_ms, connected, sats) = if is_crsf {
                (ct.last_gps_ms, ct.connected, ct.gps_satellites)
            } else {
                (telem.last_gps_ms, telem.connected, telem.gps_satellites)
            };
            #[cfg(not(any(feature = "rf-crsf", test)))]
            let (last_ms, connected, sats) =
                (telem.last_gps_ms, telem.connected, telem.gps_satellites);
            let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
            let len = if has {
                format_fixed(sats as i32, 0, 0, false, SignMode::None, "", buf).len()
            } else {
                write_str("--", buf)
            };
            ReadingMeta::new(len, stale, false)
        }
        19 => {
            #[cfg(any(feature = "rf-crsf", test))]
            let (last_ms, connected, deg) = if is_crsf {
                if ct.last_gps_ms > 0 {
                    (ct.last_gps_ms, ct.connected, ct.gps_heading_cdeg / 100)
                } else {
                    (
                        ct.last_att_ms,
                        ct.connected,
                        (ct.yaw_cdeg / 10).rem_euclid(360) as u16,
                    )
                }
            } else {
                (
                    telem.last_gps_ms,
                    telem.connected,
                    telem.gps_heading_cdeg / 100,
                )
            };
            #[cfg(not(any(feature = "rf-crsf", test)))]
            let (last_ms, connected, deg) = (
                telem.last_gps_ms,
                telem.connected,
                telem.gps_heading_cdeg / 100,
            );
            let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
            let len = if has {
                format_fixed(deg as i32, 0, 0, false, SignMode::None, "D", buf).len()
            } else {
                write_str("---", buf)
            };
            #[cfg(feature = "advanced-telem")]
            let stale = !use_mm && stale;
            ReadingMeta::new(len, stale, false)
        }
        #[cfg(any(feature = "rf-crsf", test))]
        20 | 21 => {
            let (has, stale) = check_sensor_status(ct.last_att_ms, now_ms, ct.connected);
            let cdeg = if sensor_id == 20 {
                ct.pitch_cdeg
            } else {
                ct.roll_cdeg
            };
            let len = if is_crsf && has {
                format_fixed((cdeg / 10) as i32, 0, 0, false, SignMode::Force, "D", buf).len()
            } else {
                write_str("---", buf)
            };
            #[cfg(feature = "advanced-telem")]
            let stale = !use_mm && stale;
            ReadingMeta::new(len, stale, false)
        }
        #[cfg(any(feature = "rf-crsf", test))]
        23 | 24 => {
            #[cfg(feature = "advanced-telem")]
            if use_mm {
                let dbm_opt = if sensor_id == 23 {
                    minmax.pick_i8(
                        SEEN_RSSI1,
                        minmax.min_rssi1_dbm,
                        minmax.max_rssi1_dbm,
                        view_mode,
                    )
                } else {
                    minmax.pick_i8(
                        SEEN_RSSI2,
                        minmax.min_rssi2_dbm,
                        minmax.max_rssi2_dbm,
                        view_mode,
                    )
                };
                let len = match dbm_opt {
                    Some(dbm) => format_dbm_signed(dbm, buf),
                    None => write_str("---dB", buf),
                };
                return ReadingMeta::new(len, false, false);
            }
            let (has, stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
            let dbm = if sensor_id == 23 {
                ct.uplink_rssi_1
            } else {
                ct.uplink_rssi_2
            };
            let len = if is_crsf && has {
                format_dbm_signed(dbm, buf)
            } else {
                write_str("---dB", buf)
            };
            ReadingMeta::new(len, stale, false)
        }
        25 => {
            let unit = if is_imperial { "ft" } else { "m" };
            let fmt_galt = |m: i16, b: &mut [u8; 12]| {
                let disp = if is_imperial {
                    meters_to_feet(m as i32)
                } else {
                    m as i32
                };
                format_fixed(disp, 0, 0, false, SignMode::None, unit, b).len()
            };
            #[cfg(feature = "advanced-telem")]
            if use_mm {
                let len =
                    match minmax.pick_i16(SEEN_GALT, minmax.min_galt_m, minmax.max_galt_m, view_mode)
                    {
                        Some(m) => fmt_galt(m, buf),
                        None => write_str(if is_imperial { "---ft" } else { "---m" }, buf),
                    };
                return ReadingMeta::new(len, false, false);
            }
            #[cfg(any(feature = "rf-crsf", test))]
            let (last_ms, connected, alt_m) = if is_crsf {
                (ct.last_gps_ms, ct.connected, ct.gps_alt_rel_m())
            } else {
                (telem.last_gps_ms, telem.connected, telem.gps_alt_m)
            };
            #[cfg(not(any(feature = "rf-crsf", test)))]
            let (last_ms, connected, alt_m) =
                (telem.last_gps_ms, telem.connected, telem.gps_alt_m);
            let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
            let len = if has {
                fmt_galt(alt_m, buf)
            } else {
                write_str(if is_imperial { "---ft" } else { "---m" }, buf)
            };
            ReadingMeta::new(len, stale, false)
        }
        #[cfg(any(feature = "rf-crsf", feature = "rf-cc2500", feature = "rf-mpm", test))]
        26 => {
            #[cfg(feature = "advanced-telem")]
            if use_mm {
                let len = match minmax.pick_i16(SEEN_TRSS, minmax.min_trss, minmax.max_trss, view_mode) {
                    #[cfg(any(feature = "rf-crsf", test))]
                    Some(v) if is_crsf => format_dbm_signed(v as i8, buf),
                    Some(v) => format_fixed(v as i32, 0, 0, false, SignMode::None, "dB", buf).len(),
                    None => write_str("---dB", buf),
                };
                return ReadingMeta::new(len, false, false);
            }
            #[cfg(any(feature = "rf-crsf", test))]
            if is_crsf {
                let (has, stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
                let len = if has {
                    format_dbm_signed(ct.downlink_rssi, buf)
                } else {
                    write_str("---dB", buf)
                };
                return ReadingMeta::new(len, stale, false);
            }
            #[cfg(any(feature = "rf-cc2500", feature = "rf-mpm"))]
            if matches!(proto, RfProtocol::Mpm | RfProtocol::Cc2500) {
                let mt = crate::rf::mpm::get_telemetry();
                let (has, stale) = check_sensor_status(mt.last_rssi_ms, now_ms, mt.connected);
                let len = if has {
                    format_fixed(mt.tx_rssi as i32, 0, 0, false, SignMode::None, "dB", buf).len()
                } else {
                    write_str("---dB", buf)
                };
                return ReadingMeta::new(len, stale, false);
            }
            ReadingMeta::new(write_str("---dB", buf), false, false)
        }
        #[cfg(any(feature = "rf-crsf", feature = "rf-cc2500", feature = "rf-mpm", test))]
        27 => {
            #[cfg(feature = "advanced-telem")]
            if use_mm {
                let len =
                    match minmax.pick_u8(SEEN_TQLY, minmax.min_tqly, minmax.max_tqly, view_mode) {
                        Some(q) => format_fixed(q as i32, 0, 0, false, SignMode::None, "%", buf).len(),
                        None => write_str("---%", buf),
                    };
                return ReadingMeta::new(len, false, false);
            }
            #[cfg(any(feature = "rf-crsf", test))]
            if is_crsf {
                let (has, stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
                let len = if has {
                    format_fixed(
                        ct.downlink_link_quality.min(100) as i32,
                        0,
                        0,
                        false,
                        SignMode::None,
                        "%",
                        buf,
                    )
                    .len()
                } else {
                    write_str("---%", buf)
                };
                return ReadingMeta::new(len, stale, false);
            }
            #[cfg(any(feature = "rf-cc2500", feature = "rf-mpm"))]
            if matches!(proto, RfProtocol::Mpm | RfProtocol::Cc2500) {
                let mt = crate::rf::mpm::get_telemetry();
                let (has, stale) = check_sensor_status(mt.last_rssi_ms, now_ms, mt.connected);
                let len = if has {
                    format_fixed(mt.tx_lqi.min(100) as i32, 0, 0, false, SignMode::None, "%", buf)
                        .len()
                } else {
                    write_str("---%", buf)
                };
                return ReadingMeta::new(len, stale, false);
            }
            ReadingMeta::new(write_str("---%", buf), false, false)
        }
        #[cfg(any(feature = "rf-crsf", test))]
        28 => {
            #[cfg(feature = "advanced-telem")]
            if use_mm {
                let len =
                    match minmax.pick_i8(SEEN_TSNR, minmax.min_tsnr, minmax.max_tsnr, view_mode) {
                        Some(snr) => {
                            format_fixed(snr as i32, 0, 2, true, SignMode::Force, "dB", buf).len()
                        }
                        None => write_str("--dB", buf),
                    };
                return ReadingMeta::new(len, false, false);
            }
            let (has, stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
            let len = if is_crsf && has {
                format_fixed(ct.downlink_snr as i32, 0, 2, true, SignMode::Force, "dB", buf).len()
            } else {
                write_str("--dB", buf)
            };
            ReadingMeta::new(len, stale, false)
        }
        _ => ReadingMeta::new(0, false, false),
    }
}

#[cfg(feature = "advanced-telem")]
fn draw_p5_footer(lcd: &mut St7567, is_binding: bool, view_mode: TelemViewMode, _title: &str) {
    if is_binding {
        widgets::draw_footer(lcd, "[ESC] Finish Bind");
    } else if view_mode != TelemViewMode::Live {
        widgets::draw_footer_three(lcd, "P5/5", view_mode.badge(), "OK:Mode", true);
    } else {
        widgets::draw_footer_three(lcd, "P5/5", "LIVE", "OK:Min/Max", false);
    }
}

#[cfg(not(feature = "advanced-telem"))]
fn draw_p5_footer(lcd: &mut St7567, is_binding: bool, title: &str) {
    if is_binding {
        widgets::draw_footer(lcd, "[ESC] Finish Bind");
    } else {
        widgets::draw_footer_split(lcd, "P5/5", title);
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub fn render(
    lcd: &mut St7567,
    storage: &RadioStorage,
    is_crsf: bool,
    telem: &TelemetryData,
    battery_mv: u16,
    timers: &TimerBank,
    #[cfg(feature = "advanced-telem")] minmax: &SessionMinMax,
    #[cfg(feature = "advanced-telem")] view_mode: TelemViewMode,
    #[cfg(not(feature = "advanced-telem"))] min_rssi: u8,
    #[cfg(not(feature = "advanced-telem"))] min_rx_v_mv: u16,
    #[cfg(not(feature = "advanced-telem"))] telem_seen: bool,
    is_binding: bool,
    now_ms: u32,
) {
    use crate::board::BoardProfile;
    let model = storage.active_model();
    let proto = if is_crsf {
        RfProtocol::Crsf
    } else {
        crate::board::ActiveBoard::resolve_protocol(model.rf_protocol)
    };
    let is_imperial = storage.radio.is_imperial();

    #[cfg(feature = "advanced-telem")]
    let is_custom = model.is_custom_telem_active();
    #[cfg(not(feature = "advanced-telem"))]
    let is_custom = model.telem_slots != [0, 1, 2, 3];

    if is_custom {
        let mut buf = [0u8; 12];
        #[cfg(feature = "advanced-telem")]
        match model.telem_layout {
            TELEM_LAYOUT_6 => {
                const ROW_Y: [i32; 3] = [14, 27, 40];
                for i in 0..6 {
                    let x = if (i & 1) == 0 { 2 } else { 66 };
                    let sensor_id = model.effective_telem_slot(i);
                    let meta = format_sensor_value(
                        sensor_id, proto, is_imperial, telem, battery_mv, storage, timers, minmax,
                        view_mode, now_ms, &mut buf,
                    );
                    render_tile_compact(
                        lcd,
                        x,
                        ROW_Y[i >> 1],
                        tile_short_label(sensor_id, is_crsf),
                        ascii_as_str(&buf[..meta.len as usize]),
                        meta.is_stale(),
                    );
                }
                lcd.draw_vline(64, 12, 42, true);
                lcd.draw_hline(2, 25, 124, true);
                lcd.draw_hline(2, 38, 124, true);
                draw_p5_footer(lcd, is_binding, view_mode, "CUSTOM 6-TILE");
                return;
            }
            TELEM_LAYOUT_8 => {
                const ROW_Y: [i32; 4] = [13, 23, 33, 43];
                for i in 0..8 {
                    let x = if (i & 1) == 0 { 2 } else { 66 };
                    let sensor_id = model.effective_telem_slot(i);
                    let meta = format_sensor_value(
                        sensor_id, proto, is_imperial, telem, battery_mv, storage, timers, minmax,
                        view_mode, now_ms, &mut buf,
                    );
                    render_tile_compact(
                        lcd,
                        x,
                        ROW_Y[i >> 1],
                        tile_short_label(sensor_id, is_crsf),
                        ascii_as_str(&buf[..meta.len as usize]),
                        meta.is_stale(),
                    );
                }
                lcd.draw_vline(64, 12, 42, true);
                draw_p5_footer(lcd, is_binding, view_mode, "CUSTOM 8-TILE");
                return;
            }
            _ => {}
        }

        const POS: [(i32, i32); 4] = [(4, 14), (68, 14), (4, 33), (68, 33)];
        for (i, &(x, y)) in POS.iter().enumerate() {
            let sensor_id = model.telem_slots[i];
            let meta = format_sensor_value(
                sensor_id,
                proto,
                is_imperial,
                telem,
                battery_mv,
                storage,
                timers,
                #[cfg(feature = "advanced-telem")]
                minmax,
                #[cfg(feature = "advanced-telem")]
                view_mode,
                now_ms,
                &mut buf,
            );
            render_tile_4(
                lcd,
                x,
                y,
                tile_label(sensor_id, is_crsf),
                ascii_as_str(&buf[..meta.len as usize]),
                meta.is_stale(),
            );
        }
        lcd.draw_vline(64, 12, 42, true);
        lcd.draw_hline(2, 31, 124, true);
        #[cfg(feature = "advanced-telem")]
        draw_p5_footer(lcd, is_binding, view_mode, "CUSTOM TELEM");
        #[cfg(not(feature = "advanced-telem"))]
        draw_p5_footer(lcd, is_binding, "CUSTOM TELEM");
        return;
    }

    #[cfg(feature = "advanced-telem")]
    let use_mm = view_mode != TelemViewMode::Live;

    #[cfg(any(feature = "rf-crsf", test))]
    if is_crsf {
        let ct = crsf::get_telemetry();
        let (link_has, link_stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
        let (vbat_has, vbat_stale) = check_sensor_status(ct.last_vbat_ms, now_ms, ct.connected);

        #[cfg(feature = "advanced-telem")]
        let (lq_opt, rssi1_opt, snr_opt, pwr_opt, bat_opt, cap_opt, diag_link_stale, diag_vbat_stale) = if use_mm {
            (
                minmax.pick_u8(SEEN_RSSI, minmax.min_rssi, minmax.max_rssi, view_mode),
                minmax.pick_i8(SEEN_RSSI1, minmax.min_rssi1_dbm, minmax.max_rssi1_dbm, view_mode),
                minmax.pick_i8(SEEN_SNR, minmax.min_snr, minmax.max_snr, view_mode),
                minmax.pick_u16(SEEN_TX_PWR, minmax.min_tx_pwr_mw, minmax.max_tx_pwr_mw, view_mode),
                minmax.pick_u16(SEEN_RX_VBAT, minmax.min_rx_vbat_mv, minmax.max_rx_vbat_mv, view_mode),
                minmax.pick_u32(SEEN_CAP, minmax.min_capacity_mah, minmax.max_capacity_mah, view_mode),
                false,
                false,
            )
        } else {
            (
                link_has.then_some(ct.uplink_link_quality.min(100)),
                link_has.then_some(ct.uplink_rssi_1),
                link_has.then_some(ct.uplink_snr),
                (link_has && ct.tx_power_mw > 0).then_some(ct.tx_power_mw),
                (vbat_has && ct.rx_battery_mv > 0).then_some(ct.rx_battery_mv),
                (vbat_has && ct.rx_capacity_mah > 0).then_some(ct.rx_capacity_mah),
                link_stale,
                vbat_stale,
            )
        };
        #[cfg(not(feature = "advanced-telem"))]
        let (lq_opt, rssi1_opt, snr_opt, pwr_opt, bat_opt, cap_opt, diag_link_stale, diag_vbat_stale) = (
            link_has.then_some(ct.uplink_link_quality.min(100)),
            link_has.then_some(ct.uplink_rssi_1),
            link_has.then_some(ct.uplink_snr),
            (link_has && ct.tx_power_mw > 0).then_some(ct.tx_power_mw),
            (vbat_has && ct.rx_battery_mv > 0).then_some(ct.rx_battery_mv),
            (vbat_has && ct.rx_capacity_mah > 0).then_some(ct.rx_capacity_mah),
            link_stale,
            vbat_stale,
        );

        let mut lq_buf = [0u8; 12];
        lq_buf[0..3].copy_from_slice(b"LQ:");
        if let Some(lq) = lq_opt {
            format_fixed(lq as i32, 0, 3, false, SignMode::None, "%", &mut lq_buf[3..]);
        }
        draw_diag_stat(lcd, 2, 14, lq_opt.is_some(), ascii_as_str(&lq_buf[..7]), "LQ: ---%", diag_link_stale);

        let mut rssi_buf = [0u8; 12];
        rssi_buf[0..5].copy_from_slice(b"RS: -");
        if let Some(r1) = rssi1_opt {
            format_fixed(r1.unsigned_abs() as i32, 0, 3, true, SignMode::None, "dB", &mut rssi_buf[5..]);
        }
        draw_diag_stat(lcd, 2, 24, rssi1_opt.is_some(), ascii_as_str(&rssi_buf[..10]), "RS: ---dB", diag_link_stale);

        let mut snr_buf = [0u8; 12];
        snr_buf[0..4].copy_from_slice(b"SNR:");
        if let Some(snr) = snr_opt {
            format_fixed(snr as i32, 0, 2, true, SignMode::Force, "dB", &mut snr_buf[4..]);
        }
        draw_diag_stat(lcd, 2, 34, snr_opt.is_some(), ascii_as_str(&snr_buf[..9]), "SNR: --dB", diag_link_stale);

        let ant_str = if ct.connected {
            if ct.active_antenna == 0 { "ANT: 1" } else { "ANT: 2" }
        } else {
            "ANT: -"
        };
        lcd.draw_str_6x10(2, 44, ant_str, false);
        lcd.draw_vline(64, 12, 42, true);

        let mut pwr_buf = [0u8; 12];
        pwr_buf[0..4].copy_from_slice(b"PWR:");
        if let Some(mw) = pwr_opt {
            format_fixed(mw as i32, 0, 4, false, SignMode::None, "mW", &mut pwr_buf[4..]);
        }
        draw_diag_stat(lcd, 66, 14, pwr_opt.is_some(), ascii_as_str(&pwr_buf[..10]), "PWR: ---", diag_link_stale);

        let rate_name = if link_has { crsf::protocol::rf_mode_to_str(ct.rf_mode) } else { "---" };
        lcd.draw_str_6x10(66, 24, "RATE:", false);
        lcd.draw_str_6x10(98, 24, rate_name, false);

        #[cfg(feature = "advanced-telem")]
        let show_cells_lbl = !use_mm && vbat_has && ct.cell_count > 1 && ct.cell_count < 10;
        #[cfg(not(feature = "advanced-telem"))]
        let show_cells_lbl = vbat_has && ct.cell_count > 1 && ct.cell_count < 10;
        if show_cells_lbl {
            let mut label_buf = *b"0S: ";
            label_buf[0] = b'0' + ct.cell_count;
            lcd.draw_str_6x10(66, 34, ascii_as_str(&label_buf), false);
        } else {
            lcd.draw_str_6x10(66, 34, "BAT:", false);
        }
        let mut rxv_buf = [0u8; 6];
        let rxv_str = format_vbat(bat_opt.unwrap_or(0), &mut rxv_buf);
        draw_diag_stat(lcd, 92, 34, bat_opt.is_some(), rxv_str, "----", diag_vbat_stale);

        lcd.draw_str_6x10(66, 44, "CAP:", false);
        let mut cap_buf = [b' '; 5];
        u32_to_dec_5(cap_opt.unwrap_or(0).min(99999), &mut cap_buf);
        draw_diag_stat(lcd, 92, 44, cap_opt.is_some(), ascii_as_str(&cap_buf), "----", diag_vbat_stale);

        #[cfg(feature = "advanced-telem")]
        draw_p5_footer(lcd, is_binding, view_mode, "CRSF LINK DIAG");
        #[cfg(not(feature = "advanced-telem"))]
        draw_p5_footer(lcd, is_binding, "CRSF LINK DIAG");
        return;
    }

    let is_db_rssi = matches!(proto, RfProtocol::Mpm | RfProtocol::Cc2500);
    let (rxv_has, rxv_stale) =
        check_sensor_status(telem.last_rx_voltage_ms, now_ms, telem.connected);

    #[cfg(feature = "advanced-telem")]
    let (rssi_opt, rxv_opt, txv_mv, mr_has, mr_val, mrx_has, mrx_val, diag_rxv_stale) = (
        if use_mm {
            minmax.pick_u8(SEEN_RSSI, minmax.min_rssi, minmax.max_rssi, view_mode)
        } else {
            telem.connected.then_some(telem.rssi.min(100))
        },
        if use_mm {
            minmax.pick_u16(SEEN_RX_VBAT, minmax.min_rx_vbat_mv, minmax.max_rx_vbat_mv, view_mode)
        } else {
            (rxv_has && telem.rx_voltage_mv > 0).then_some(telem.rx_voltage_mv)
        },
        if use_mm {
            minmax
                .pick_u16(SEEN_TX_VBAT, minmax.min_tx_vbat_mv, minmax.max_tx_vbat_mv, view_mode)
                .unwrap_or(battery_mv)
        } else {
            battery_mv
        },
        minmax.has(SEEN_RSSI),
        minmax.min_rssi,
        minmax.has(SEEN_RX_VBAT) && minmax.min_rx_vbat_mv > 0,
        minmax.min_rx_vbat_mv,
        !use_mm && rxv_stale,
    );
    #[cfg(not(feature = "advanced-telem"))]
    let (rssi_opt, rxv_opt, txv_mv, mr_has, mr_val, mrx_has, mrx_val, diag_rxv_stale) = (
        telem.connected.then_some(telem.rssi.min(100)),
        (rxv_has && telem.rx_voltage_mv > 0).then_some(telem.rx_voltage_mv),
        battery_mv,
        telem_seen,
        min_rssi,
        min_rx_v_mv != 0xFFFF && min_rx_v_mv > 0,
        min_rx_v_mv,
        rxv_stale,
    );

    let mut r_buf = [0u8; 12];
    r_buf[0..5].copy_from_slice(b"RSSI:");
    let r_unit = if is_db_rssi { "dB" } else { "%" };
    let r_len = if let Some(rv) = rssi_opt {
        5 + format_fixed(
            rv as i32,
            0,
            if is_db_rssi { 2 } else { 3 },
            false,
            SignMode::None,
            r_unit,
            &mut r_buf[5..],
        )
        .len()
    } else {
        5
    };
    draw_diag_stat(
        lcd,
        2,
        14,
        rssi_opt.is_some(),
        ascii_as_str(&r_buf[..r_len]),
        if is_db_rssi { "RSSI:--dB" } else { "RSSI: --%" },
        false,
    );

    lcd.draw_str_6x10(2, 24, if telem.connected { "LINK: OK" } else { "LINK: DISC" }, false);

    let mut tx_p_buf = [b' '; 5];
    u32_to_dec_5(telem.packets_sent, &mut tx_p_buf);
    lcd.draw_str_6x10(2, 34, "TX:", false);
    lcd.draw_str_6x10(24, 34, ascii_as_str(&tx_p_buf), false);

    let mut rx_p_buf = [b' '; 5];
    u32_to_dec_5(telem.packets_received, &mut rx_p_buf);
    lcd.draw_str_6x10(2, 44, "RX:", false);
    lcd.draw_str_6x10(24, 44, ascii_as_str(&rx_p_buf), false);

    lcd.draw_vline(64, 12, 42, true);

    lcd.draw_str_6x10(66, 14, "RX:", false);
    let mut rxv_buf = [0u8; 6];
    let rxv_str = format_vbat(rxv_opt.unwrap_or(0), &mut rxv_buf);
    draw_diag_stat(lcd, 88, 14, rxv_opt.is_some(), rxv_str, "----", diag_rxv_stale);

    lcd.draw_str_6x10(66, 24, "TX:", false);
    let mut txv_buf = [0u8; 6];
    let txv_str = format_vbat(txv_mv, &mut txv_buf);
    lcd.draw_str_6x10(88, 24, txv_str, false);

    lcd.draw_str_6x10(66, 34, "mRSS:", false);
    let mut mr_buf = [0u8; 6];
    let mr_str = format_fixed(
        mr_val.min(100) as i32,
        0,
        if is_db_rssi { 2 } else { 3 },
        false,
        SignMode::None,
        r_unit,
        &mut mr_buf,
    );
    draw_diag_stat(
        lcd,
        98,
        34,
        mr_has,
        mr_str,
        if is_db_rssi { "--dB" } else { " --%" },
        false,
    );

    lcd.draw_str_6x10(66, 44, "mRX:", false);
    let mut mrxv_buf = [0u8; 6];
    let mrxv_str = format_vbat(mrx_val, &mut mrxv_buf);
    draw_diag_stat(lcd, 92, 44, mrx_has, mrxv_str, "----", diag_rxv_stale);

    #[cfg(feature = "advanced-telem")]
    draw_p5_footer(lcd, is_binding, view_mode, "TELEMETRY SENSORS");
    #[cfg(not(feature = "advanced-telem"))]
    draw_p5_footer(lcd, is_binding, "TELEMETRY SENSORS");
}
