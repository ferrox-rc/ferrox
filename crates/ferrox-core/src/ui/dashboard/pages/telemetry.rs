//! Page 4 (P5/5): Telemetry, RF Diagnostics, and Custom 4/6/8-Tile Dashboard.
//!
//! Supports:
//! - Live, Session Min, and Session Max view modes (cycled via short-press OK/ENTER)
//! - 4-Tile (2x2), 6-Tile (2x3), and 8-Tile (2x4) custom telemetry layouts
//! - Individual Timers 1..4 selection (`sensor_id` 11, 29, 30, 31)
//! - Shared `format_sensor_reading` reused by the P4/5 Flight View hero tiles

use crate::board::RfProtocol;
use crate::crsf;
use crate::display::St7567;
use crate::rf::afhds2a::TelemetryData;
use crate::storage::{RadioStorage, TELEM_LAYOUT_6, TELEM_LAYOUT_8};
use crate::timer::TimerBank;
use crate::ui::dashboard::minmax::{
    SessionMinMax, TelemViewMode, SEEN_ALT, SEEN_CAP, SEEN_CELLS, SEEN_CURRENT, SEEN_GALT,
    SEEN_GSPD, SEEN_RPM, SEEN_RSSI, SEEN_RSSI1, SEEN_RSSI2, SEEN_RX_VBAT, SEEN_SATS, SEEN_SNR,
    SEEN_TEMP, SEEN_TQLY, SEEN_TRSS, SEEN_TSNR, SEEN_TX_PWR, SEEN_TX_VBAT, SEEN_VSPD,
};
use crate::ui::format::{
    ascii_as_str, format_fixed, format_timer, format_vbat, u32_to_dec_5, SignMode,
};
use crate::ui::widgets;

/// Formatted telemetry tile reading shared between P5 (4/6/8 tiles) and P4 Flight View.
pub struct SensorReading<'a> {
    pub label: &'a str,
    pub short_label: &'a str,
    pub val: &'a str,
    pub is_stale: bool,
    pub is_alert: bool,
}

#[inline(always)]
fn check_sensor_status(last_ms: u32, now_ms: u32, connected: bool) -> (bool, bool) {
    if last_ms == 0 {
        (false, false)
    } else {
        let elapsed = now_ms.wrapping_sub(last_ms);
        let stale = !connected || (elapsed >= 2500);
        (true, stale)
    }
}

#[inline(always)]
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
fn render_tile_4(lcd: &mut St7567, x: i32, y: i32, reading: &SensorReading<'_>) {
    lcd.draw_str_4x6(x, y, reading.label, false);
    if reading.is_stale {
        lcd.draw_str_4x6(x + 50, y, "*", false);
    }
    draw_diag_val(lcd, x, y + 7, reading.val, reading.is_stale);
}

#[inline(never)]
fn render_tile_compact(lcd: &mut St7567, x: i32, y: i32, reading: &SensorReading<'_>) {
    lcd.draw_str_4x6(x, y + 2, reading.short_label, false);
    let label_end = x + (reading.short_label.len() as i32 * 4) + 2;
    let col_right = x + 60;
    let mut s_buf = [0u8; 12];
    let s = append_stale(reading.val, reading.is_stale, &mut s_buf);
    let w6 = s.len() as i32 * 6;
    if label_end + w6 <= col_right {
        lcd.draw_str_6x10(col_right - w6, y, s, false);
    } else {
        let w4 = s.len() as i32 * 4;
        lcd.draw_str_4x6((col_right - w4).max(label_end), y + 2, s, false);
    }
}

#[inline(always)]
fn meters_to_feet(m: i32) -> i32 {
    let half = if m >= 0 { 50 } else { -50 };
    (m * 328 + half) / 100
}

#[inline(always)]
fn format_dbm_signed(val_dbm: i8, buf: &mut [u8; 12]) -> &str {
    let mag = val_dbm.unsigned_abs() as i32;
    buf[0] = b'-';
    let s = format_fixed(mag, 0, 0, false, SignMode::None, "dB", &mut buf[1..]);
    let total = 1 + s.len();
    ascii_as_str(&buf[..total])
}

#[inline(always)]
fn copy_str_to_buf<'a>(src: &str, buf: &'a mut [u8; 12]) -> &'a str {
    let bytes = src.as_bytes();
    let len = bytes.len().min(buf.len());
    buf[..len].copy_from_slice(&bytes[..len]);
    ascii_as_str(&buf[..len])
}

#[inline(always)]
fn format_pct_padded(val: u8, buf: &mut [u8; 12]) -> &str {
    let v = val.min(100);
    buf[0..4].copy_from_slice(b"100%");
    if v < 100 {
        buf[0] = b' ';
        buf[1] = if v >= 10 { b'0' + (v / 10) } else { b' ' };
        buf[2] = b'0' + (v % 10);
    }
    ascii_as_str(&buf[..4])
}

#[inline(never)]
fn format_timer_tile<'a>(
    t_idx: usize,
    label: &'static str,
    short_label: &'static str,
    storage: &RadioStorage,
    timers: &TimerBank,
    buf: &'a mut [u8; 12],
) -> SensorReading<'a> {
    let cfg = storage.active_model().timer_config(t_idx);
    if let Some((secs, expired)) = timers.display_value(t_idx, &cfg) {
        let mut t_buf = [0u8; 8];
        let s = format_timer(secs, expired, &mut t_buf);
        let val = copy_str_to_buf(s, buf);
        SensorReading {
            label,
            short_label,
            val,
            is_stale: false,
            is_alert: expired,
        }
    } else {
        SensorReading {
            label,
            short_label,
            val: "--:--",
            is_stale: false,
            is_alert: false,
        }
    }
}

/// Format any telemetry sensor (`0..=31`) into a display-ready `SensorReading`.
///
/// Handles Live, Session Min, and Session Max modes cleanly without heap allocation.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub fn format_sensor_reading<'a>(
    sensor_id: u8,
    proto: RfProtocol,
    is_imperial: bool,
    telem: &TelemetryData,
    battery_mv: u16,
    storage: &RadioStorage,
    timers: &TimerBank,
    minmax: &SessionMinMax,
    view_mode: TelemViewMode,
    now_ms: u32,
    buf: &'a mut [u8; 12],
) -> SensorReading<'a> {
    let is_crsf = proto == RfProtocol::Crsf;
    let is_db_rssi = matches!(proto, RfProtocol::Mpm | RfProtocol::Cc2500);
    let ct = crsf::get_telemetry();
    let use_mm = view_mode != TelemViewMode::Live;

    match sensor_id {
        0 => {
            // RX BAT
            let (mv, has_data, is_stale) = if use_mm {
                match minmax.pick_u16(
                    SEEN_RX_VBAT,
                    minmax.min_rx_vbat_mv,
                    minmax.max_rx_vbat_mv,
                    view_mode,
                ) {
                    Some(v) if v > 0 => (v, true, false),
                    _ => (0, false, false),
                }
            } else {
                let last_ms = if is_crsf {
                    ct.last_vbat_ms
                } else {
                    telem.last_rx_voltage_ms
                };
                let connected = if is_crsf {
                    ct.connected
                } else {
                    telem.connected
                };
                let mv = if is_crsf {
                    ct.rx_battery_mv
                } else {
                    telem.rx_voltage_mv
                };
                let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
                (mv, has && mv > 0, stale)
            };
            let val = if has_data {
                let mut v_buf = [0u8; 6];
                let s = format_vbat(mv, &mut v_buf);
                copy_str_to_buf(s, buf)
            } else {
                "----"
            };
            SensorReading {
                label: "RX BAT",
                short_label: "RXV",
                val,
                is_stale,
                is_alert: false,
            }
        }
        1 => {
            // LINK Q (%) / RSSI (dB or %)
            let (label, short_label) = if is_crsf {
                ("LINK Q", "LQ")
            } else {
                ("RSSI", "RSS")
            };
            let (val_opt, is_stale) = if use_mm {
                (
                    minmax.pick_u8(SEEN_RSSI, minmax.min_rssi, minmax.max_rssi, view_mode),
                    false,
                )
            } else if is_crsf {
                let (has, stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
                (has.then_some(ct.uplink_link_quality.min(100)), stale)
            } else {
                let last_ms = if telem.last_rssi_ms != 0 {
                    telem.last_rssi_ms
                } else {
                    telem.last_rx_voltage_ms
                };
                let (mut has, stale) = check_sensor_status(last_ms, now_ms, telem.connected);
                if telem.connected && last_ms == 0 {
                    has = true;
                }
                (has.then_some(telem.rssi.min(100)), stale)
            };

            let val = match val_opt {
                Some(r) if is_db_rssi && !is_crsf => {
                    format_fixed(r as i32, 0, 0, false, SignMode::None, "dB", buf)
                }
                Some(r) => format_pct_padded(r, buf),
                None if is_db_rssi && !is_crsf => "--dB",
                None => "---%",
            };
            SensorReading {
                label,
                short_label,
                val,
                is_stale,
                is_alert: false,
            }
        }
        2 => {
            // TX BAT
            let mv_opt = if use_mm {
                minmax.pick_u16(
                    SEEN_TX_VBAT,
                    minmax.min_tx_vbat_mv,
                    minmax.max_tx_vbat_mv,
                    view_mode,
                )
            } else {
                Some(battery_mv)
            };
            let val = if let Some(mv) = mv_opt {
                let mut v_buf = [0u8; 6];
                let s = format_vbat(mv, &mut v_buf);
                copy_str_to_buf(s, buf)
            } else {
                "----"
            };
            SensorReading {
                label: "TX BAT",
                short_label: "TXV",
                val,
                is_stale: false,
                is_alert: false,
            }
        }
        3 => {
            // CURRENT
            let (ma_opt, is_stale) = if use_mm {
                (
                    minmax.pick_u16(
                        SEEN_CURRENT,
                        minmax.min_current_ma,
                        minmax.max_current_ma,
                        view_mode,
                    ),
                    false,
                )
            } else {
                let last_ms = if is_crsf {
                    ct.last_vbat_ms
                } else {
                    telem.last_current_ms
                };
                let connected = if is_crsf {
                    ct.connected
                } else {
                    telem.connected
                };
                let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
                let ma = if is_crsf {
                    ct.rx_current_ma
                } else {
                    telem.current_ma
                };
                (has.then_some(ma), stale)
            };
            let val = if let Some(ma) = ma_opt {
                format_fixed((ma / 100) as i32, 1, 0, false, SignMode::None, "A", buf)
            } else {
                "0.0A"
            };
            SensorReading {
                label: "CURRENT",
                short_label: "CUR",
                val,
                is_stale,
                is_alert: false,
            }
        }
        4 => {
            // CAP mAh
            let (cap_opt, is_stale) = if use_mm {
                (
                    minmax.pick_u32(
                        SEEN_CAP,
                        minmax.min_capacity_mah,
                        minmax.max_capacity_mah,
                        view_mode,
                    ),
                    false,
                )
            } else {
                let last_ms = if is_crsf {
                    ct.last_vbat_ms
                } else {
                    telem.last_current_ms
                };
                let connected = if is_crsf {
                    ct.connected
                } else {
                    telem.connected
                };
                let cap = if is_crsf {
                    ct.rx_capacity_mah
                } else {
                    telem.capacity_mah
                };
                let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
                (((has || cap > 0) && cap > 0).then_some(cap), stale)
            };
            let val = if let Some(cap) = cap_opt {
                format_fixed(cap.min(99999) as i32, 0, 0, false, SignMode::None, "", buf)
            } else {
                "0"
            };
            SensorReading {
                label: "CAP mAh",
                short_label: "CAP",
                val,
                is_stale,
                is_alert: false,
            }
        }
        5 => {
            // TX PWR mW
            let (pwr_opt, is_stale) = if use_mm {
                (
                    minmax.pick_u16(
                        SEEN_TX_PWR,
                        minmax.min_tx_pwr_mw,
                        minmax.max_tx_pwr_mw,
                        view_mode,
                    ),
                    false,
                )
            } else {
                let (has, stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
                (
                    (is_crsf && has && ct.tx_power_mw > 0).then_some(ct.tx_power_mw),
                    stale,
                )
            };
            let val = if let Some(mw) = pwr_opt {
                format_fixed(mw as i32, 0, 0, false, SignMode::None, "", buf)
            } else {
                "---"
            };
            SensorReading {
                label: "PWR mW",
                short_label: "PWR",
                val,
                is_stale,
                is_alert: false,
            }
        }
        6 => {
            // SNR dB
            let (snr_opt, is_stale) = if use_mm {
                (
                    minmax.pick_i8(SEEN_SNR, minmax.min_snr, minmax.max_snr, view_mode),
                    false,
                )
            } else {
                let (has, stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
                ((is_crsf && has).then_some(ct.uplink_snr), stale)
            };
            let val = if let Some(snr) = snr_opt {
                format_fixed(snr as i32, 0, 2, true, SignMode::Force, "dB", buf)
            } else {
                "--dB"
            };
            SensorReading {
                label: "SNR dB",
                short_label: "SNR",
                val,
                is_stale,
                is_alert: false,
            }
        }
        7 => {
            let (has_data, is_stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
            let s = if is_crsf && has_data {
                crsf::protocol::rf_mode_to_str(ct.rf_mode)
            } else {
                "---"
            };
            SensorReading {
                label: "RATE",
                short_label: "RAT",
                val: s,
                is_stale: !use_mm && is_stale,
                is_alert: false,
            }
        }
        8 => {
            let (has_data, is_stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
            let s = if is_crsf && has_data {
                if ct.active_antenna == 0 {
                    "ANT 1"
                } else {
                    "ANT 2"
                }
            } else {
                "ANT -"
            };
            SensorReading {
                label: "ANTENNA",
                short_label: "ANT",
                val: s,
                is_stale: !use_mm && is_stale,
                is_alert: false,
            }
        }
        9 => {
            let s = format_fixed(
                telem.packets_sent as i32,
                0,
                0,
                false,
                SignMode::None,
                "",
                buf,
            );
            SensorReading {
                label: "PKTS TX",
                short_label: "TXP",
                val: s,
                is_stale: false,
                is_alert: false,
            }
        }
        10 => {
            let s = format_fixed(
                telem.packets_received as i32,
                0,
                0,
                false,
                SignMode::None,
                "",
                buf,
            );
            SensorReading {
                label: "PKTS RX",
                short_label: "RXP",
                val: s,
                is_stale: false,
                is_alert: false,
            }
        }
        11 => format_timer_tile(0, "TIMER 1", "T1", storage, timers, buf),
        29 => format_timer_tile(1, "TIMER 2", "T2", storage, timers, buf),
        30 => format_timer_tile(2, "TIMER 3", "T3", storage, timers, buf),
        31 => format_timer_tile(3, "TIMER 4", "T4", storage, timers, buf),
        12 => {
            // VSPD
            let (vspd_opt, is_stale) = if use_mm {
                (
                    minmax.pick_i16(
                        SEEN_VSPD,
                        minmax.min_vspeed_cms,
                        minmax.max_vspeed_cms,
                        view_mode,
                    ),
                    false,
                )
            } else {
                let last_ms = if is_crsf {
                    ct.last_vspd_ms
                } else {
                    telem.last_vspd_ms
                };
                let connected = if is_crsf {
                    ct.connected
                } else {
                    telem.connected
                };
                let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
                (has.then_some(telem.vspeed_cms), stale)
            };
            let unit = if is_imperial { "f/s" } else { "m/s" };
            let val = if let Some(cms) = vspd_opt {
                let raw_dm_s = cms as i32 / 10;
                let disp = if is_imperial {
                    meters_to_feet(raw_dm_s)
                } else {
                    raw_dm_s
                };
                format_fixed(disp, 1, 0, false, SignMode::Force, unit, buf)
            } else if is_imperial {
                "---f/s"
            } else {
                "---m/s"
            };
            SensorReading {
                label: "VSPD",
                short_label: "VSP",
                val,
                is_stale,
                is_alert: false,
            }
        }
        13 => {
            // ALT
            let (alt_opt, is_stale) = if use_mm {
                (
                    minmax.pick_i16(SEEN_ALT, minmax.min_alt_m, minmax.max_alt_m, view_mode),
                    false,
                )
            } else {
                let last_ms = if is_crsf {
                    ct.last_alt_ms
                } else {
                    telem.last_alt_ms
                };
                let connected = if is_crsf {
                    ct.connected
                } else {
                    telem.connected
                };
                let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
                (has.then_some(telem.alt_m), stale)
            };
            let unit = if is_imperial { "ft" } else { "m" };
            let val = if let Some(alt_m) = alt_opt {
                let alt_disp = if is_imperial {
                    meters_to_feet(alt_m as i32)
                } else {
                    alt_m as i32
                };
                format_fixed(alt_disp, 0, 0, false, SignMode::None, unit, buf)
            } else if is_imperial {
                "---ft"
            } else {
                "---m"
            };
            SensorReading {
                label: "ALT",
                short_label: "ALT",
                val,
                is_stale,
                is_alert: false,
            }
        }
        14 => {
            // CELLS
            if use_mm {
                let val = if let Some(mv) = minmax.pick_u16(
                    SEEN_CELLS,
                    minmax.min_cell_mv,
                    minmax.max_cell_mv,
                    view_mode,
                ) {
                    format_fixed((mv / 10) as i32, 2, 0, false, SignMode::None, "V", buf)
                } else if let Some(mv) = minmax.pick_u16(
                    SEEN_RX_VBAT,
                    minmax.min_rx_vbat_mv,
                    minmax.max_rx_vbat_mv,
                    view_mode,
                ) {
                    let mut v_buf = [0u8; 6];
                    copy_str_to_buf(format_vbat(mv, &mut v_buf), buf)
                } else {
                    "---V"
                };
                return SensorReading {
                    label: "CELLS",
                    short_label: "CEL",
                    val,
                    is_stale: false,
                    is_alert: false,
                };
            }
            let last_ms = if is_crsf {
                ct.last_cells_ms
            } else {
                telem.last_rx_voltage_ms
            };
            let connected = if is_crsf {
                ct.connected
            } else {
                telem.connected
            };
            let (has_data, is_stale) = check_sensor_status(last_ms, now_ms, connected);
            let val = if is_crsf {
                if has_data && ct.cell_count > 0 && ct.cell_min_mv > 0 {
                    let mut pos = 0;
                    if ct.cell_count > 1 && ct.cell_count < 10 {
                        buf[pos] = b'0' + ct.cell_count;
                        pos += 1;
                        buf[pos] = b'S';
                        pos += 1;
                        buf[pos] = b' ';
                        pos += 1;
                    }
                    let cell_v = format_fixed(
                        (ct.cell_min_mv / 10) as i32,
                        2,
                        0,
                        false,
                        SignMode::None,
                        "V",
                        &mut buf[pos..],
                    );
                    pos += cell_v.len();
                    ascii_as_str(&buf[..pos])
                } else if has_data && ct.rx_battery_mv > 0 {
                    let mut v_buf = [0u8; 6];
                    copy_str_to_buf(format_vbat(ct.rx_battery_mv, &mut v_buf), buf)
                } else {
                    "---V"
                }
            } else if has_data && telem.rx_voltage_mv > 0 {
                let mut v_buf = [0u8; 6];
                copy_str_to_buf(format_vbat(telem.rx_voltage_mv, &mut v_buf), buf)
            } else {
                "---V"
            };
            SensorReading {
                label: "CELLS",
                short_label: "CEL",
                val,
                is_stale,
                is_alert: false,
            }
        }
        15 => {
            // RPM
            let (rpm_opt, is_stale) = if use_mm {
                (
                    minmax.pick_u32(SEEN_RPM, minmax.min_rpm, minmax.max_rpm, view_mode),
                    false,
                )
            } else {
                let last_ms = if is_crsf {
                    ct.last_rpm_ms
                } else {
                    telem.last_rpm_ms
                };
                let connected = if is_crsf {
                    ct.connected
                } else {
                    telem.connected
                };
                let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
                let rpm = if is_crsf { ct.rpm } else { telem.rpm };
                (has.then_some(rpm), stale)
            };
            let val = if let Some(rpm) = rpm_opt {
                if rpm >= 100_000 {
                    format_fixed((rpm / 1000) as i32, 0, 0, false, SignMode::None, "k", buf)
                } else {
                    format_fixed(rpm as i32, 0, 0, false, SignMode::None, "", buf)
                }
            } else {
                "----"
            };
            SensorReading {
                label: "RPM",
                short_label: "RPM",
                val,
                is_stale,
                is_alert: false,
            }
        }
        16 => {
            // TEMP
            let (temp_opt, is_stale) = if use_mm {
                (
                    minmax.pick_i16(
                        SEEN_TEMP,
                        minmax.min_temp_c_x10,
                        minmax.max_temp_c_x10,
                        view_mode,
                    ),
                    false,
                )
            } else {
                let last_ms = if is_crsf {
                    ct.last_temp_ms
                } else {
                    telem.last_temp_ms
                };
                let connected = if is_crsf {
                    ct.connected
                } else {
                    telem.connected
                };
                let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
                let t = if is_crsf {
                    ct.temp_c_x10
                } else {
                    telem.temp_c_x10
                };
                (has.then_some(t), stale)
            };
            let unit = if is_imperial { "F" } else { "C" };
            let val = if let Some(temp_x10) = temp_opt {
                let disp_x10 = if is_imperial {
                    ((temp_x10 as i32) * 9) / 5 + 320
                } else {
                    temp_x10 as i32
                };
                format_fixed(disp_x10, 1, 0, false, SignMode::None, unit, buf)
            } else if is_imperial {
                "---F"
            } else {
                "---C"
            };
            SensorReading {
                label: "TEMP",
                short_label: "TMP",
                val,
                is_stale,
                is_alert: false,
            }
        }
        17 => {
            // GSPD
            let (spd_opt, is_stale) = if use_mm {
                (
                    minmax.pick_u16(
                        SEEN_GSPD,
                        minmax.min_gspd_kmh_x10,
                        minmax.max_gspd_kmh_x10,
                        view_mode,
                    ),
                    false,
                )
            } else {
                let last_ms = if is_crsf {
                    ct.last_gps_ms
                } else {
                    telem.last_gps_ms
                };
                let connected = if is_crsf {
                    ct.connected
                } else {
                    telem.connected
                };
                let kmh_x10 = if is_crsf {
                    ct.gps_groundspeed_kmh_x10
                } else {
                    telem.gps_speed_kmh_x10
                };
                let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
                (has.then_some(kmh_x10), stale)
            };
            let unit = if is_imperial { "mph" } else { "kmh" };
            let val = if let Some(kmh_x10) = spd_opt {
                let kmh = (kmh_x10 / 10) as i32;
                let spd = if is_imperial {
                    (kmh * 621 + 500) / 1000
                } else {
                    kmh
                };
                format_fixed(spd, 0, 0, false, SignMode::None, unit, buf)
            } else if is_imperial {
                "---mp"
            } else {
                "---km"
            };
            SensorReading {
                label: "GSPD",
                short_label: "GSP",
                val,
                is_stale,
                is_alert: false,
            }
        }
        18 => {
            // SATS
            let (sats_opt, is_stale) = if use_mm {
                (
                    minmax.pick_u8(SEEN_SATS, minmax.min_sats, minmax.max_sats, view_mode),
                    false,
                )
            } else {
                let last_ms = if is_crsf {
                    ct.last_gps_ms
                } else {
                    telem.last_gps_ms
                };
                let connected = if is_crsf {
                    ct.connected
                } else {
                    telem.connected
                };
                let sats = if is_crsf {
                    ct.gps_satellites
                } else {
                    telem.gps_satellites
                };
                let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
                (has.then_some(sats), stale)
            };
            let val = if let Some(sats) = sats_opt {
                format_fixed(sats as i32, 0, 0, false, SignMode::None, "", buf)
            } else {
                "--"
            };
            SensorReading {
                label: "SATS",
                short_label: "SAT",
                val,
                is_stale,
                is_alert: false,
            }
        }
        19 => {
            // HDG (live orientation)
            let last_hdg_ms = if is_crsf {
                if ct.last_gps_ms > 0 {
                    ct.last_gps_ms
                } else {
                    ct.last_att_ms
                }
            } else {
                telem.last_gps_ms
            };
            let connected = if is_crsf {
                ct.connected
            } else {
                telem.connected
            };
            let (has_data, is_stale) = check_sensor_status(last_hdg_ms, now_ms, connected);
            let val = if has_data {
                let deg = if is_crsf {
                    if ct.last_gps_ms > 0 {
                        ct.gps_heading_cdeg / 100
                    } else {
                        (ct.yaw_cdeg / 10).rem_euclid(360) as u16
                    }
                } else {
                    telem.gps_heading_cdeg / 100
                };
                format_fixed(deg as i32, 0, 0, false, SignMode::None, "D", buf)
            } else {
                "---"
            };
            SensorReading {
                label: "HDG",
                short_label: "HDG",
                val,
                is_stale: !use_mm && is_stale,
                is_alert: false,
            }
        }
        20 => {
            let (has_data, is_stale) = check_sensor_status(ct.last_att_ms, now_ms, ct.connected);
            let val = if is_crsf && has_data {
                format_fixed(
                    (ct.pitch_cdeg / 10) as i32,
                    0,
                    0,
                    false,
                    SignMode::Force,
                    "D",
                    buf,
                )
            } else {
                "---"
            };
            SensorReading {
                label: "PITCH",
                short_label: "PIT",
                val,
                is_stale: !use_mm && is_stale,
                is_alert: false,
            }
        }
        21 => {
            let (has_data, is_stale) = check_sensor_status(ct.last_att_ms, now_ms, ct.connected);
            let val = if is_crsf && has_data {
                format_fixed(
                    (ct.roll_cdeg / 10) as i32,
                    0,
                    0,
                    false,
                    SignMode::Force,
                    "D",
                    buf,
                )
            } else {
                "---"
            };
            SensorReading {
                label: "ROLL",
                short_label: "ROL",
                val,
                is_stale: !use_mm && is_stale,
                is_alert: false,
            }
        }
        23 => {
            // 1RSS (-dBm)
            let (dbm_opt, is_stale) = if use_mm {
                (
                    minmax.pick_i8(
                        SEEN_RSSI1,
                        minmax.min_rssi1_dbm,
                        minmax.max_rssi1_dbm,
                        view_mode,
                    ),
                    false,
                )
            } else {
                let (has, stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
                ((is_crsf && has).then_some(ct.uplink_rssi_1), stale)
            };
            let val = if let Some(dbm) = dbm_opt {
                format_dbm_signed(dbm, buf)
            } else {
                "---dB"
            };
            SensorReading {
                label: "1RSS",
                short_label: "1RS",
                val,
                is_stale,
                is_alert: false,
            }
        }
        24 => {
            // 2RSS (-dBm)
            let (dbm_opt, is_stale) = if use_mm {
                (
                    minmax.pick_i8(
                        SEEN_RSSI2,
                        minmax.min_rssi2_dbm,
                        minmax.max_rssi2_dbm,
                        view_mode,
                    ),
                    false,
                )
            } else {
                let (has, stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
                ((is_crsf && has).then_some(ct.uplink_rssi_2), stale)
            };
            let val = if let Some(dbm) = dbm_opt {
                format_dbm_signed(dbm, buf)
            } else {
                "---dB"
            };
            SensorReading {
                label: "2RSS",
                short_label: "2RS",
                val,
                is_stale,
                is_alert: false,
            }
        }
        25 => {
            // GALT (relative GPS altitude)
            let (alt_opt, is_stale) = if use_mm {
                (
                    minmax.pick_i16(SEEN_GALT, minmax.min_galt_m, minmax.max_galt_m, view_mode),
                    false,
                )
            } else {
                let last_ms = if is_crsf {
                    ct.last_gps_ms
                } else {
                    telem.last_gps_ms
                };
                let connected = if is_crsf {
                    ct.connected
                } else {
                    telem.connected
                };
                let (has, stale) = check_sensor_status(last_ms, now_ms, connected);
                let alt_m = if is_crsf {
                    ct.gps_alt_rel_m()
                } else {
                    telem.gps_alt_m
                };
                (has.then_some(alt_m), stale)
            };
            let unit = if is_imperial { "ft" } else { "m" };
            let val = if let Some(alt_m) = alt_opt {
                let alt_disp = if is_imperial {
                    meters_to_feet(alt_m as i32)
                } else {
                    alt_m as i32
                };
                format_fixed(alt_disp, 0, 0, false, SignMode::None, unit, buf)
            } else if is_imperial {
                "---ft"
            } else {
                "---m"
            };
            SensorReading {
                label: "GALT",
                short_label: "GAL",
                val,
                is_stale,
                is_alert: false,
            }
        }
        26 => {
            // TRSS: CRSF (-dBm) or Multi/FrSky (dB)
            let (trss_opt, is_stale) = if use_mm {
                (
                    minmax.pick_i16(SEEN_TRSS, minmax.min_trss, minmax.max_trss, view_mode),
                    false,
                )
            } else if is_crsf {
                let (has, stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
                (has.then_some(ct.downlink_rssi as i16), stale)
            } else {
                #[cfg(any(feature = "rf-cc2500", feature = "rf-mpm"))]
                if matches!(proto, RfProtocol::Mpm | RfProtocol::Cc2500) {
                    let mt = crate::rf::mpm::get_telemetry();
                    let (has, stale) = check_sensor_status(mt.last_rssi_ms, now_ms, mt.connected);
                    (has.then_some(mt.tx_rssi as i16), stale)
                } else {
                    (None, false)
                }
                #[cfg(not(any(feature = "rf-cc2500", feature = "rf-mpm")))]
                (None, false)
            };
            let val = match trss_opt {
                Some(v) if is_crsf => format_dbm_signed(v as i8, buf),
                Some(v) => format_fixed(v as i32, 0, 0, false, SignMode::None, "dB", buf),
                None => "---dB",
            };
            SensorReading {
                label: "TRSS",
                short_label: "TRS",
                val,
                is_stale,
                is_alert: false,
            }
        }
        27 => {
            // TQLY (%)
            let (tqly_opt, is_stale) = if use_mm {
                (
                    minmax.pick_u8(SEEN_TQLY, minmax.min_tqly, minmax.max_tqly, view_mode),
                    false,
                )
            } else if is_crsf {
                let (has, stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
                (has.then_some(ct.downlink_link_quality.min(100)), stale)
            } else {
                #[cfg(any(feature = "rf-cc2500", feature = "rf-mpm"))]
                if matches!(proto, RfProtocol::Mpm | RfProtocol::Cc2500) {
                    let mt = crate::rf::mpm::get_telemetry();
                    let (has, stale) = check_sensor_status(mt.last_rssi_ms, now_ms, mt.connected);
                    (has.then_some(mt.tx_lqi.min(100)), stale)
                } else {
                    (None, false)
                }
                #[cfg(not(any(feature = "rf-cc2500", feature = "rf-mpm")))]
                (None, false)
            };
            let val = if let Some(q) = tqly_opt {
                format_fixed(q as i32, 0, 0, false, SignMode::None, "%", buf)
            } else {
                "---%"
            };
            SensorReading {
                label: "TQLY",
                short_label: "TQL",
                val,
                is_stale,
                is_alert: false,
            }
        }
        28 => {
            // TSNR (dB)
            let (tsnr_opt, is_stale) = if use_mm {
                (
                    minmax.pick_i8(SEEN_TSNR, minmax.min_tsnr, minmax.max_tsnr, view_mode),
                    false,
                )
            } else {
                let (has, stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
                ((is_crsf && has).then_some(ct.downlink_snr), stale)
            };
            let val = if let Some(snr) = tsnr_opt {
                format_fixed(snr as i32, 0, 2, true, SignMode::Force, "dB", buf)
            } else {
                "--dB"
            };
            SensorReading {
                label: "TSNR",
                short_label: "TSN",
                val,
                is_stale,
                is_alert: false,
            }
        }
        _ => SensorReading {
            label: "SLOT OFF",
            short_label: "---",
            val: "",
            is_stale: false,
            is_alert: false,
        },
    }
}

fn draw_p5_footer(lcd: &mut St7567, is_binding: bool, view_mode: TelemViewMode, title: &str) {
    if is_binding {
        widgets::draw_footer(lcd, "[ESC] Finish Bind");
    } else if view_mode != TelemViewMode::Live {
        widgets::draw_footer_three(lcd, "P5/5", view_mode.badge(), "OK:Mode", true);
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
    minmax: &SessionMinMax,
    view_mode: TelemViewMode,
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

    if model.is_custom_telem_active() {
        let mut buf = [0u8; 12];
        match model.telem_layout {
            TELEM_LAYOUT_6 => {
                // 6-Tile (2 columns x 3 rows)
                const ROW_Y: [i32; 3] = [14, 27, 40];
                for i in 0..6 {
                    let col = i & 1;
                    let row = i >> 1;
                    let x = if col == 0 { 2 } else { 66 };
                    let sensor_id = model.effective_telem_slot(i);
                    let reading = format_sensor_reading(
                        sensor_id,
                        proto,
                        is_imperial,
                        telem,
                        battery_mv,
                        storage,
                        timers,
                        minmax,
                        view_mode,
                        now_ms,
                        &mut buf,
                    );
                    render_tile_compact(lcd, x, ROW_Y[row], &reading);
                }
                lcd.draw_vline(64, 12, 42, true);
                lcd.draw_hline(2, 25, 124, true);
                lcd.draw_hline(2, 38, 124, true);
                draw_p5_footer(lcd, is_binding, view_mode, "CUSTOM 6-TILE");
            }
            TELEM_LAYOUT_8 => {
                // 8-Tile (2 columns x 4 rows)
                const ROW_Y: [i32; 4] = [13, 23, 33, 43];
                for i in 0..8 {
                    let col = i & 1;
                    let row = i >> 1;
                    let x = if col == 0 { 2 } else { 66 };
                    let sensor_id = model.effective_telem_slot(i);
                    let reading = format_sensor_reading(
                        sensor_id,
                        proto,
                        is_imperial,
                        telem,
                        battery_mv,
                        storage,
                        timers,
                        minmax,
                        view_mode,
                        now_ms,
                        &mut buf,
                    );
                    render_tile_compact(lcd, x, ROW_Y[row], &reading);
                }
                lcd.draw_vline(64, 12, 42, true);
                draw_p5_footer(lcd, is_binding, view_mode, "CUSTOM 8-TILE");
            }
            _ => {
                // 4-Tile (2x2 grid)
                const POS: [(i32, i32); 4] = [(4, 14), (68, 14), (4, 33), (68, 33)];
                for (i, &(x, y)) in POS.iter().enumerate() {
                    let sensor_id = model.effective_telem_slot(i);
                    let reading = format_sensor_reading(
                        sensor_id,
                        proto,
                        is_imperial,
                        telem,
                        battery_mv,
                        storage,
                        timers,
                        minmax,
                        view_mode,
                        now_ms,
                        &mut buf,
                    );
                    render_tile_4(lcd, x, y, &reading);
                }
                lcd.draw_vline(64, 12, 42, true);
                lcd.draw_hline(2, 31, 124, true);
                draw_p5_footer(lcd, is_binding, view_mode, "CUSTOM TELEM");
            }
        }
        return;
    }

    let use_mm = view_mode != TelemViewMode::Live;

    if is_crsf {
        let ct = crsf::get_telemetry();
        let (link_has, link_stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
        let (vbat_has, vbat_stale) = check_sensor_status(ct.last_vbat_ms, now_ms, ct.connected);

        // Left Column (x = 2..62)
        // Row 1 (y = 14): Link Quality (0..100%)
        let lq_opt = if use_mm {
            minmax.pick_u8(SEEN_RSSI, minmax.min_rssi, minmax.max_rssi, view_mode)
        } else {
            link_has.then_some(ct.uplink_link_quality.min(100))
        };
        let mut lq_buf = [0u8; 12];
        lq_buf[0..3].copy_from_slice(b"LQ:");
        if let Some(lq) = lq_opt {
            format_fixed(lq as i32, 0, 3, false, SignMode::None, "%", &mut lq_buf[3..]);
        }
        draw_diag_stat(
            lcd,
            2,
            14,
            lq_opt.is_some(),
            ascii_as_str(&lq_buf[..7]),
            "LQ: ---%",
            !use_mm && link_stale,
        );

        // Row 2 (y = 24): Uplink RSSI 1 (dBm)
        let rssi1_opt = if use_mm {
            minmax.pick_i8(
                SEEN_RSSI1,
                minmax.min_rssi1_dbm,
                minmax.max_rssi1_dbm,
                view_mode,
            )
        } else {
            link_has.then_some(ct.uplink_rssi_1)
        };
        let mut rssi_buf = [0u8; 12];
        rssi_buf[0..5].copy_from_slice(b"RS: -");
        if let Some(r1) = rssi1_opt {
            format_fixed(
                r1.unsigned_abs() as i32,
                0,
                3,
                true,
                SignMode::None,
                "dB",
                &mut rssi_buf[5..],
            );
        }
        draw_diag_stat(
            lcd,
            2,
            24,
            rssi1_opt.is_some(),
            ascii_as_str(&rssi_buf[..10]),
            "RS: ---dB",
            !use_mm && link_stale,
        );

        // Row 3 (y = 34): Uplink SNR (dB)
        let snr_opt = if use_mm {
            minmax.pick_i8(SEEN_SNR, minmax.min_snr, minmax.max_snr, view_mode)
        } else {
            link_has.then_some(ct.uplink_snr)
        };
        let mut snr_buf = [0u8; 12];
        snr_buf[0..4].copy_from_slice(b"SNR:");
        if let Some(snr) = snr_opt {
            format_fixed(snr as i32, 0, 2, true, SignMode::Force, "dB", &mut snr_buf[4..]);
        }
        draw_diag_stat(
            lcd,
            2,
            34,
            snr_opt.is_some(),
            ascii_as_str(&snr_buf[..9]),
            "SNR: --dB",
            !use_mm && link_stale,
        );

        // Row 4 (y = 44): Active Antenna
        let ant_str = if ct.connected {
            if ct.active_antenna == 0 {
                "ANT: 1"
            } else {
                "ANT: 2"
            }
        } else {
            "ANT: -"
        };
        lcd.draw_str_6x10(2, 44, ant_str, false);

        // Vertical divider line between columns
        lcd.draw_vline(64, 12, 42, true);

        // Right Column (x = 66..126)
        // Row 1 (y = 14): TX Power (mW)
        let pwr_opt = if use_mm {
            minmax.pick_u16(
                SEEN_TX_PWR,
                minmax.min_tx_pwr_mw,
                minmax.max_tx_pwr_mw,
                view_mode,
            )
        } else {
            (link_has && ct.tx_power_mw > 0).then_some(ct.tx_power_mw)
        };
        let mut pwr_buf = [0u8; 12];
        pwr_buf[0..4].copy_from_slice(b"PWR:");
        if let Some(mw) = pwr_opt {
            format_fixed(mw as i32, 0, 4, false, SignMode::None, "mW", &mut pwr_buf[4..]);
        }
        draw_diag_stat(
            lcd,
            66,
            14,
            pwr_opt.is_some(),
            ascii_as_str(&pwr_buf[..10]),
            "PWR: ---",
            !use_mm && link_stale,
        );

        // Row 2 (y = 24): RF Mode / Packet Rate
        let rate_name = if link_has {
            crsf::protocol::rf_mode_to_str(ct.rf_mode)
        } else {
            "---"
        };
        lcd.draw_str_6x10(66, 24, "RATE:", false);
        lcd.draw_str_6x10(98, 24, rate_name, false);

        // Row 3 (y = 34): Flight Battery Voltage
        let bat_opt = if use_mm {
            minmax.pick_u16(
                SEEN_RX_VBAT,
                minmax.min_rx_vbat_mv,
                minmax.max_rx_vbat_mv,
                view_mode,
            )
        } else {
            (vbat_has && ct.rx_battery_mv > 0).then_some(ct.rx_battery_mv)
        };
        if !use_mm && vbat_has && ct.cell_count > 1 && ct.cell_count < 10 {
            let mut label_buf = *b"0S: ";
            label_buf[0] = b'0' + ct.cell_count;
            lcd.draw_str_6x10(66, 34, ascii_as_str(&label_buf), false);
        } else {
            lcd.draw_str_6x10(66, 34, "BAT:", false);
        }
        let mut rxv_buf = [0u8; 6];
        let rxv_str = format_vbat(bat_opt.unwrap_or(0), &mut rxv_buf);
        draw_diag_stat(
            lcd,
            92,
            34,
            bat_opt.is_some(),
            rxv_str,
            "----",
            !use_mm && vbat_stale,
        );

        // Row 4 (y = 44): Consumed Capacity (mAh)
        let cap_opt = if use_mm {
            minmax.pick_u32(
                SEEN_CAP,
                minmax.min_capacity_mah,
                minmax.max_capacity_mah,
                view_mode,
            )
        } else {
            (vbat_has && ct.rx_capacity_mah > 0).then_some(ct.rx_capacity_mah)
        };
        lcd.draw_str_6x10(66, 44, "CAP:", false);
        let mut cap_buf = [b' '; 5];
        u32_to_dec_5(cap_opt.unwrap_or(0).min(99999), &mut cap_buf);
        draw_diag_stat(
            lcd,
            92,
            44,
            cap_opt.is_some(),
            ascii_as_str(&cap_buf),
            "----",
            !use_mm && vbat_stale,
        );

        draw_p5_footer(lcd, is_binding, view_mode, "CRSF LINK DIAG");
    } else {
        let is_db_rssi = matches!(proto, RfProtocol::Mpm | RfProtocol::Cc2500);
        let (rxv_has, rxv_stale) =
            check_sensor_status(telem.last_rx_voltage_ms, now_ms, telem.connected);

        // Left Column (x = 2..62)
        // Row 1 (y = 14): RSSI
        let rssi_opt = if use_mm {
            minmax.pick_u8(SEEN_RSSI, minmax.min_rssi, minmax.max_rssi, view_mode)
        } else {
            telem.connected.then_some(telem.rssi.min(100))
        };
        let mut r_buf = [0u8; 12];
        r_buf[0..5].copy_from_slice(b"RSSI:");
        let r_unit = if is_db_rssi { "dB" } else { "%" };
        let r_len = if let Some(rv) = rssi_opt {
            let r_s = format_fixed(
                rv as i32,
                0,
                if is_db_rssi { 2 } else { 3 },
                false,
                SignMode::None,
                r_unit,
                &mut r_buf[5..],
            );
            5 + r_s.len()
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

        // Row 2 (y = 24): Link Status
        let link_str = if telem.connected {
            "LINK: OK"
        } else {
            "LINK: DISC"
        };
        lcd.draw_str_6x10(2, 24, link_str, false);

        // Row 3 (y = 34): Packets Sent
        let mut tx_p_buf = [b' '; 5];
        u32_to_dec_5(telem.packets_sent, &mut tx_p_buf);
        lcd.draw_str_6x10(2, 34, "TX:", false);
        lcd.draw_str_6x10(24, 34, ascii_as_str(&tx_p_buf), false);

        // Row 4 (y = 44): Packets Received
        let mut rx_p_buf = [b' '; 5];
        u32_to_dec_5(telem.packets_received, &mut rx_p_buf);
        lcd.draw_str_6x10(2, 44, "RX:", false);
        lcd.draw_str_6x10(24, 44, ascii_as_str(&rx_p_buf), false);

        // Vertical divider line between columns
        lcd.draw_vline(64, 12, 42, true);

        // Right Column (x = 66..126)
        // Row 1 (y = 14): RX Battery Voltage
        let rxv_opt = if use_mm {
            minmax.pick_u16(
                SEEN_RX_VBAT,
                minmax.min_rx_vbat_mv,
                minmax.max_rx_vbat_mv,
                view_mode,
            )
        } else {
            (rxv_has && telem.rx_voltage_mv > 0).then_some(telem.rx_voltage_mv)
        };
        lcd.draw_str_6x10(66, 14, "RX:", false);
        let mut rxv_buf = [0u8; 6];
        let rxv_str = format_vbat(rxv_opt.unwrap_or(0), &mut rxv_buf);
        draw_diag_stat(
            lcd,
            88,
            14,
            rxv_opt.is_some(),
            rxv_str,
            "----",
            !use_mm && rxv_stale,
        );

        // Row 2 (y = 24): TX Battery Voltage
        let txv_mv = if use_mm {
            minmax
                .pick_u16(
                    SEEN_TX_VBAT,
                    minmax.min_tx_vbat_mv,
                    minmax.max_tx_vbat_mv,
                    view_mode,
                )
                .unwrap_or(battery_mv)
        } else {
            battery_mv
        };
        lcd.draw_str_6x10(66, 24, "TX:", false);
        let mut txv_buf = [0u8; 6];
        let txv_str = format_vbat(txv_mv, &mut txv_buf);
        lcd.draw_str_6x10(88, 24, txv_str, false);

        // Row 3 (y = 34): Min Session RSSI
        lcd.draw_str_6x10(66, 34, "mRSS:", false);
        let mut mr_buf = [0u8; 6];
        let mr_has = minmax.has(SEEN_RSSI);
        let mr_str = format_fixed(
            minmax.min_rssi.min(100) as i32,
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

        // Row 4 (y = 44): Min Session RX Voltage
        lcd.draw_str_6x10(66, 44, "mRX:", false);
        let mut mrxv_buf = [0u8; 6];
        let mrx_has = minmax.has(SEEN_RX_VBAT) && minmax.min_rx_vbat_mv > 0;
        let mrxv_str = format_vbat(minmax.min_rx_vbat_mv, &mut mrxv_buf);
        draw_diag_stat(
            lcd,
            92,
            44,
            mrx_has,
            mrxv_str,
            "----",
            !use_mm && rxv_stale,
        );

        draw_p5_footer(lcd, is_binding, view_mode, "TELEMETRY SENSORS");
    }
}
