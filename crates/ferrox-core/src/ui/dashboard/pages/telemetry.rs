//! Page 3 (P4/4): Telemetry and RF Diagnostics (CRSF & AFHDS 2A).

use crate::crsf;
use crate::display::St7567;
use crate::rf::afhds2a::TelemetryData;
use crate::storage::RadioStorage;
use crate::ui::format::{ascii_as_str, format_fixed, format_vbat, u32_to_dec_5, SignMode};
use crate::ui::widgets;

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
fn render_tile(lcd: &mut St7567, x: i32, y: i32, label: &str, val: &str, is_stale: bool) {
    lcd.draw_str_4x6(x, y, label, false);
    if is_stale {
        lcd.draw_str_4x6(x + 50, y, "*", false);
    }
    draw_diag_val(lcd, x, y + 7, val, is_stale);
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

#[allow(clippy::too_many_arguments)]
fn render_sensor_tile(
    lcd: &mut St7567,
    sensor_id: u8,
    x: i32,
    y: i32,
    proto: crate::board::RfProtocol,
    is_imperial: bool,
    telem: &TelemetryData,
    battery_mv: u16,
    timer_str: Option<&str>,
    now_ms: u32,
) {
    let is_crsf = proto == crate::board::RfProtocol::Crsf;
    let is_db_rssi = matches!(
        proto,
        crate::board::RfProtocol::Mpm
            | crate::board::RfProtocol::Cc2500
            | crate::board::RfProtocol::Pxx2
    );
    let ct = crsf::get_telemetry();
    let mut buf = [0u8; 12];
    match sensor_id {
        0 => {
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
            let (has_data, is_stale) = check_sensor_status(last_ms, now_ms, connected);
            let val = if has_data && mv > 0 {
                let mut v_buf = [0u8; 6];
                format_vbat(mv, &mut v_buf);
                v_buf
            } else {
                *b"----\0\0"
            };
            render_tile(
                lcd,
                x,
                y,
                "RX BAT",
                ascii_as_str(&val[..4.max(val.iter().position(|&b| b == 0).unwrap_or(val.len()))]),
                is_stale,
            );
        }
        1 => {
            if is_crsf {
                let (has_data, is_stale) =
                    check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
                let val = if has_data {
                    let mut b = *b"100%";
                    let lq = ct.uplink_link_quality.min(100);
                    if lq < 100 {
                        b[0] = b' ';
                        b[1] = if lq >= 10 { b'0' + (lq / 10) } else { b' ' };
                        b[2] = b'0' + (lq % 10);
                    }
                    b
                } else {
                    *b"---%"
                };
                render_tile(lcd, x, y, "LINK Q", ascii_as_str(&val), is_stale);
            } else {
                let last_ms = if telem.last_rssi_ms != 0 {
                    telem.last_rssi_ms
                } else {
                    telem.last_rx_voltage_ms
                };
                let (mut has_data, is_stale) = check_sensor_status(last_ms, now_ms, telem.connected);
                if telem.connected && last_ms == 0 {
                    has_data = true;
                }
                if is_db_rssi {
                    if has_data {
                        let s = format_fixed(
                            telem.rssi.min(100) as i32,
                            0,
                            0,
                            false,
                            SignMode::None,
                            "dB",
                            &mut buf,
                        );
                        render_tile(lcd, x, y, "RSSI", s, is_stale);
                    } else {
                        render_tile(lcd, x, y, "RSSI", "--dB", false);
                    }
                } else {
                    let val = if has_data {
                        let mut b = *b"100%";
                        let r = telem.rssi.min(100);
                        if r < 100 {
                            b[0] = b' ';
                            b[1] = if r >= 10 { b'0' + (r / 10) } else { b' ' };
                            b[2] = b'0' + (r % 10);
                        }
                        b
                    } else {
                        *b"---%"
                    };
                    render_tile(lcd, x, y, "RSSI", ascii_as_str(&val), is_stale);
                }
            }
        }
        2 => {
            let mut v_buf = [0u8; 6];
            let s = format_vbat(battery_mv, &mut v_buf);
            render_tile(lcd, x, y, "TX BAT", s, false);
        }
        3 => {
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
            let (has_data, is_stale) = check_sensor_status(last_ms, now_ms, connected);
            let cur_deci_a = if is_crsf {
                ct.rx_current_ma / 100
            } else {
                telem.current_ma / 100
            };
            if has_data {
                let s = format_fixed(
                    cur_deci_a as i32,
                    1,
                    0,
                    false,
                    SignMode::None,
                    "A",
                    &mut buf,
                );
                render_tile(lcd, x, y, "CURRENT", s, is_stale);
            } else {
                render_tile(lcd, x, y, "CURRENT", "0.0A", false);
            }
        }
        4 => {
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
            let (has_data, is_stale) = check_sensor_status(last_ms, now_ms, connected);
            if (has_data || cap > 0) && cap > 0 {
                let s = format_fixed(
                    cap.min(99999) as i32,
                    0,
                    0,
                    false,
                    SignMode::None,
                    "",
                    &mut buf,
                );
                render_tile(lcd, x, y, "CAP mAh", s, is_stale);
            } else {
                render_tile(lcd, x, y, "CAP mAh", "0", false);
            }
        }
        5 => {
            let (has_data, is_stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
            if is_crsf && has_data && ct.tx_power_mw > 0 {
                let s = format_fixed(
                    ct.tx_power_mw as i32,
                    0,
                    0,
                    false,
                    SignMode::None,
                    "",
                    &mut buf,
                );
                render_tile(lcd, x, y, "PWR mW", s, is_stale);
            } else {
                render_tile(lcd, x, y, "PWR mW", "---", false);
            }
        }
        6 => {
            let (has_data, is_stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
            if is_crsf && has_data {
                let s = format_fixed(
                    ct.uplink_snr as i32,
                    0,
                    2,
                    true,
                    SignMode::Force,
                    "dB",
                    &mut buf,
                );
                render_tile(lcd, x, y, "SNR dB", s, is_stale);
            } else {
                render_tile(lcd, x, y, "SNR dB", "--dB", false);
            }
        }
        7 => {
            let (has_data, is_stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
            let s = if is_crsf && has_data {
                crsf::protocol::rf_mode_to_str(ct.rf_mode)
            } else {
                "---"
            };
            render_tile(lcd, x, y, "RATE", s, is_stale);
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
            render_tile(lcd, x, y, "ANTENNA", s, is_stale);
        }
        9 => {
            let s = format_fixed(
                telem.packets_sent as i32,
                0,
                0,
                false,
                SignMode::None,
                "",
                &mut buf,
            );
            render_tile(lcd, x, y, "PKTS TX", s, false);
        }
        10 => {
            let s = format_fixed(
                telem.packets_received as i32,
                0,
                0,
                false,
                SignMode::None,
                "",
                &mut buf,
            );
            render_tile(lcd, x, y, "PKTS RX", s, false);
        }
        11 => {
            render_tile(lcd, x, y, "TIMER", timer_str.unwrap_or("00:00"), false);
        }
        12 => {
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
            let (has_data, is_stale) = check_sensor_status(last_ms, now_ms, connected);
            let unit = if is_imperial { "f/s" } else { "m/s" };
            if has_data {
                let raw_dm_s = telem.vspeed_cms as i32 / 10;
                let disp = if is_imperial {
                    meters_to_feet(raw_dm_s)
                } else {
                    raw_dm_s
                };
                let s = format_fixed(disp, 1, 0, false, SignMode::Force, unit, &mut buf);
                render_tile(lcd, x, y, "VSPD", s, is_stale);
            } else {
                render_tile(
                    lcd,
                    x,
                    y,
                    "VSPD",
                    if is_imperial { "---f/s" } else { "---m/s" },
                    false,
                );
            }
        }
        13 => {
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
            let (has_data, is_stale) = check_sensor_status(last_ms, now_ms, connected);
            let unit = if is_imperial { "ft" } else { "m" };
            if has_data {
                let alt_disp = if is_imperial {
                    meters_to_feet(telem.alt_m as i32)
                } else {
                    telem.alt_m as i32
                };
                let s = format_fixed(alt_disp, 0, 0, false, SignMode::None, unit, &mut buf);
                render_tile(lcd, x, y, "ALT", s, is_stale);
            } else {
                render_tile(
                    lcd,
                    x,
                    y,
                    "ALT",
                    if is_imperial { "---ft" } else { "---m" },
                    false,
                );
            }
        }
        14 => {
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
            if is_crsf {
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
                    render_tile(lcd, x, y, "CELLS", ascii_as_str(&buf[..pos]), is_stale);
                } else if has_data && ct.rx_battery_mv > 0 {
                    let mut v_buf = [0u8; 6];
                    let s = format_vbat(ct.rx_battery_mv, &mut v_buf);
                    render_tile(lcd, x, y, "CELLS", s, is_stale);
                } else {
                    render_tile(lcd, x, y, "CELLS", "---V", false);
                }
            } else if has_data && telem.rx_voltage_mv > 0 {
                let mut v_buf = [0u8; 6];
                let s = format_vbat(telem.rx_voltage_mv, &mut v_buf);
                render_tile(lcd, x, y, "CELLS", s, is_stale);
            } else {
                render_tile(lcd, x, y, "CELLS", "---V", false);
            }
        }
        15 => {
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
            let (has_data, is_stale) = check_sensor_status(last_ms, now_ms, connected);
            let rpm = if is_crsf { ct.rpm } else { telem.rpm };
            if has_data {
                let s = if rpm >= 100_000 {
                    format_fixed(
                        (rpm / 1000) as i32,
                        0,
                        0,
                        false,
                        SignMode::None,
                        "k",
                        &mut buf,
                    )
                } else {
                    format_fixed(rpm as i32, 0, 0, false, SignMode::None, "", &mut buf)
                };
                render_tile(lcd, x, y, "RPM", s, is_stale);
            } else {
                render_tile(lcd, x, y, "RPM", "----", false);
            }
        }
        16 => {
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
            let (has_data, is_stale) = check_sensor_status(last_ms, now_ms, connected);
            let temp_x10 = if is_crsf {
                ct.temp_c_x10
            } else {
                telem.temp_c_x10
            };
            let unit = if is_imperial { "F" } else { "C" };
            if has_data {
                let disp_x10 = if is_imperial {
                    ((temp_x10 as i32) * 9) / 5 + 320
                } else {
                    temp_x10 as i32
                };
                let s = format_fixed(disp_x10, 1, 0, false, SignMode::None, unit, &mut buf);
                render_tile(lcd, x, y, "TEMP", s, is_stale);
            } else {
                render_tile(
                    lcd,
                    x,
                    y,
                    "TEMP",
                    if is_imperial { "---F" } else { "---C" },
                    false,
                );
            }
        }
        17 => {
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
            let (has_data, is_stale) = check_sensor_status(last_ms, now_ms, connected);
            let unit = if is_imperial { "mph" } else { "kmh" };
            if has_data {
                let kmh = (kmh_x10 / 10) as i32;
                let spd = if is_imperial {
                    (kmh * 621 + 500) / 1000
                } else {
                    kmh
                };
                let s = format_fixed(spd, 0, 0, false, SignMode::None, unit, &mut buf);
                render_tile(lcd, x, y, "GSPD", s, is_stale);
            } else {
                render_tile(
                    lcd,
                    x,
                    y,
                    "GSPD",
                    if is_imperial { "---mp" } else { "---km" },
                    false,
                );
            }
        }
        18 => {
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
            let (has_data, is_stale) = check_sensor_status(last_ms, now_ms, connected);
            if has_data {
                let s = format_fixed(sats as i32, 0, 0, false, SignMode::None, "", &mut buf);
                render_tile(lcd, x, y, "SATS", s, is_stale);
            } else {
                render_tile(lcd, x, y, "SATS", "--", false);
            }
        }
        19 => {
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
            if has_data {
                let deg = if is_crsf {
                    if ct.last_gps_ms > 0 {
                        ct.gps_heading_cdeg / 100
                    } else {
                        (ct.yaw_cdeg / 10).rem_euclid(360) as u16
                    }
                } else {
                    telem.gps_heading_cdeg / 100
                };
                let s = format_fixed(deg as i32, 0, 0, false, SignMode::None, "D", &mut buf);
                render_tile(lcd, x, y, "HDG", s, is_stale);
            } else {
                render_tile(lcd, x, y, "HDG", "---", false);
            }
        }
        20 => {
            let (has_data, is_stale) = check_sensor_status(ct.last_att_ms, now_ms, ct.connected);
            if is_crsf && has_data {
                let s = format_fixed(
                    (ct.pitch_cdeg / 10) as i32,
                    0,
                    0,
                    false,
                    SignMode::Force,
                    "D",
                    &mut buf,
                );
                render_tile(lcd, x, y, "PITCH", s, is_stale);
            } else {
                render_tile(lcd, x, y, "PITCH", "---", false);
            }
        }
        21 => {
            let (has_data, is_stale) = check_sensor_status(ct.last_att_ms, now_ms, ct.connected);
            if is_crsf && has_data {
                let s = format_fixed(
                    (ct.roll_cdeg / 10) as i32,
                    0,
                    0,
                    false,
                    SignMode::Force,
                    "D",
                    &mut buf,
                );
                render_tile(lcd, x, y, "ROLL", s, is_stale);
            } else {
                render_tile(lcd, x, y, "ROLL", "---", false);
            }
        }
        23 => {
            // ELRS / CRSF Antenna 1 Uplink RSSI (-dBm)
            let (has_data, is_stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
            if is_crsf && has_data {
                let s = format_dbm_signed(ct.uplink_rssi_1, &mut buf);
                render_tile(lcd, x, y, "1RSS", s, is_stale);
            } else {
                render_tile(lcd, x, y, "1RSS", "---dB", false);
            }
        }
        24 => {
            // ELRS / CRSF Antenna 2 Uplink RSSI (-dBm)
            let (has_data, is_stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
            if is_crsf && has_data {
                let s = format_dbm_signed(ct.uplink_rssi_2, &mut buf);
                render_tile(lcd, x, y, "2RSS", s, is_stale);
            } else {
                render_tile(lcd, x, y, "2RSS", "---dB", false);
            }
        }
        25 => {
            // GPS Altitude (relative to auto-latched launch ground elevation)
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
            let (has_data, is_stale) = check_sensor_status(last_ms, now_ms, connected);
            let unit = if is_imperial { "ft" } else { "m" };
            if has_data {
                let alt_m = if is_crsf {
                    ct.gps_alt_rel_m() as i32
                } else {
                    telem.gps_alt_m as i32
                };
                let alt_disp = if is_imperial {
                    meters_to_feet(alt_m)
                } else {
                    alt_m
                };
                let s = format_fixed(alt_disp, 0, 0, false, SignMode::None, unit, &mut buf);
                render_tile(lcd, x, y, "GALT", s, is_stale);
            } else {
                render_tile(
                    lcd,
                    x,
                    y,
                    "GALT",
                    if is_imperial { "---ft" } else { "---m" },
                    false,
                );
            }
        }
        26 => {
            // Downlink RSSI: ELRS/CRSF (-dBm) or Multi/FrSky (dB)
            if is_crsf {
                let (has_data, is_stale) =
                    check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
                if has_data {
                    let s = format_dbm_signed(ct.downlink_rssi, &mut buf);
                    render_tile(lcd, x, y, "TRSS", s, is_stale);
                } else {
                    render_tile(lcd, x, y, "TRSS", "---dB", false);
                }
            } else {
                #[cfg(any(feature = "rf-cc2500", feature = "rf-mpm"))]
                if matches!(
                    proto,
                    crate::board::RfProtocol::Mpm | crate::board::RfProtocol::Cc2500
                ) {
                    let mt = crate::rf::mpm::get_telemetry();
                    let (has_data, is_stale) =
                        check_sensor_status(mt.last_rssi_ms, now_ms, mt.connected);
                    if has_data {
                        let s = format_fixed(
                            mt.tx_rssi as i32,
                            0,
                            0,
                            false,
                            SignMode::None,
                            "dB",
                            &mut buf,
                        );
                        render_tile(lcd, x, y, "TRSS", s, is_stale);
                    } else {
                        render_tile(lcd, x, y, "TRSS", "---dB", false);
                    }
                } else {
                    render_tile(lcd, x, y, "TRSS", "---dB", false);
                }
                #[cfg(not(any(feature = "rf-cc2500", feature = "rf-mpm")))]
                render_tile(lcd, x, y, "TRSS", "---dB", false);
            }
        }
        27 => {
            // Downlink Link Quality (TQly, %): ELRS/CRSF or Multi/FrSky
            if is_crsf {
                let (has_data, is_stale) =
                    check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
                if has_data {
                    let s = format_fixed(
                        ct.downlink_link_quality.min(100) as i32,
                        0,
                        0,
                        false,
                        SignMode::None,
                        "%",
                        &mut buf,
                    );
                    render_tile(lcd, x, y, "TQLY", s, is_stale);
                } else {
                    render_tile(lcd, x, y, "TQLY", "---%", false);
                }
            } else {
                #[cfg(feature = "rf-pxx2")]
                if proto == crate::board::RfProtocol::Pxx2 {
                    let mt = crate::rf::pxx2::get_telemetry();
                    let (has_data, is_stale) =
                        check_sensor_status(mt.last_rssi_ms, now_ms, mt.connected);
                    if has_data {
                        let s = format_fixed(
                            mt.tx_lqi.min(100) as i32,
                            0,
                            0,
                            false,
                            SignMode::None,
                            "%",
                            &mut buf,
                        );
                        render_tile(lcd, x, y, "TQLY", s, is_stale);
                    } else {
                        render_tile(lcd, x, y, "TQLY", "---%", false);
                    }
                } else {
                    #[cfg(any(feature = "rf-cc2500", feature = "rf-mpm"))]
                    if matches!(
                        proto,
                        crate::board::RfProtocol::Mpm | crate::board::RfProtocol::Cc2500
                    ) {
                        let mt = crate::rf::mpm::get_telemetry();
                        let (has_data, is_stale) =
                            check_sensor_status(mt.last_rssi_ms, now_ms, mt.connected);
                        if has_data {
                            let s = format_fixed(
                                mt.tx_lqi.min(100) as i32,
                                0,
                                0,
                                false,
                                SignMode::None,
                                "%",
                                &mut buf,
                            );
                            render_tile(lcd, x, y, "TQLY", s, is_stale);
                        } else {
                            render_tile(lcd, x, y, "TQLY", "---%", false);
                        }
                    } else {
                        render_tile(lcd, x, y, "TQLY", "---%", false);
                    }
                    #[cfg(not(any(feature = "rf-cc2500", feature = "rf-mpm")))]
                    render_tile(lcd, x, y, "TQLY", "---%", false);
                }
                #[cfg(not(feature = "rf-pxx2"))]
                {
                    #[cfg(any(feature = "rf-cc2500", feature = "rf-mpm"))]
                    if matches!(
                        proto,
                        crate::board::RfProtocol::Mpm | crate::board::RfProtocol::Cc2500
                    ) {
                        let mt = crate::rf::mpm::get_telemetry();
                        let (has_data, is_stale) =
                            check_sensor_status(mt.last_rssi_ms, now_ms, mt.connected);
                        if has_data {
                            let s = format_fixed(
                                mt.tx_lqi.min(100) as i32,
                                0,
                                0,
                                false,
                                SignMode::None,
                                "%",
                                &mut buf,
                            );
                            render_tile(lcd, x, y, "TQLY", s, is_stale);
                        } else {
                            render_tile(lcd, x, y, "TQLY", "---%", false);
                        }
                    } else {
                        render_tile(lcd, x, y, "TQLY", "---%", false);
                    }
                    #[cfg(not(any(feature = "rf-cc2500", feature = "rf-mpm")))]
                    render_tile(lcd, x, y, "TQLY", "---%", false);
                }
            }
        }
        28 => {
            // ELRS / CRSF Downlink SNR (TSNR, dB)
            let (has_data, is_stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
            if is_crsf && has_data {
                let s = format_fixed(
                    ct.downlink_snr as i32,
                    0,
                    2,
                    true,
                    SignMode::Force,
                    "dB",
                    &mut buf,
                );
                render_tile(lcd, x, y, "TSNR", s, is_stale);
            } else {
                render_tile(lcd, x, y, "TSNR", "--dB", false);
            }
        }
        _ => {
            lcd.draw_str_4x6(x, y, "SLOT OFF", false);
        }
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
    min_rssi: u8,
    min_rx_v_mv: u16,
    telem_seen: bool,
    is_binding: bool,
    timer_str: Option<&str>,
    now_ms: u32,
) {
    use crate::board::BoardProfile;
    let proto = if is_crsf {
        crate::board::RfProtocol::Crsf
    } else {
        crate::board::ActiveBoard::resolve_protocol(storage.active_model().rf_protocol)
    };
    let is_imperial = storage.radio.is_imperial();
    let slots = storage.active_model.telem_slots;
    let is_custom = slots != [0, 1, 2, 3];

    if is_custom {
        // Render 4 custom configurable telemetry tiles (2x2 grid)
        render_sensor_tile(
            lcd, slots[0], 4, 14, proto, is_imperial, telem, battery_mv, timer_str, now_ms,
        );
        render_sensor_tile(
            lcd, slots[1], 68, 14, proto, is_imperial, telem, battery_mv, timer_str, now_ms,
        );
        render_sensor_tile(
            lcd, slots[2], 4, 33, proto, is_imperial, telem, battery_mv, timer_str, now_ms,
        );
        render_sensor_tile(
            lcd, slots[3], 68, 33, proto, is_imperial, telem, battery_mv, timer_str, now_ms,
        );

        // Grid divider lines
        lcd.draw_vline(64, 12, 42, true);
        lcd.draw_hline(2, 31, 124, true);

        // Standardized Footer
        if is_binding {
            widgets::draw_footer(lcd, "[ESC] Finish Bind");
        } else {
            widgets::draw_footer_split(lcd, "P5/5", "CUSTOM TELEM");
        }
        return;
    }
    if is_crsf {
        let ct = crsf::get_telemetry();
        let (link_has, link_stale) = check_sensor_status(ct.last_link_ms, now_ms, ct.connected);
        let (vbat_has, vbat_stale) = check_sensor_status(ct.last_vbat_ms, now_ms, ct.connected);

        // Left Column (x = 2..62)
        // Row 1 (y = 14): Link Quality (0..100%)
        let lq = ct.uplink_link_quality.min(100);
        let mut lq_buf = [0u8; 12];
        lq_buf[0..3].copy_from_slice(b"LQ:");
        format_fixed(
            lq as i32,
            0,
            3,
            false,
            SignMode::None,
            "%",
            &mut lq_buf[3..],
        );
        draw_diag_stat(
            lcd,
            2,
            14,
            link_has,
            ascii_as_str(&lq_buf[..7]),
            "LQ: ---%",
            link_stale,
        );

        // Row 2 (y = 24): Uplink RSSI 1 (dBm)
        let rssi_val = ct.uplink_rssi_1.unsigned_abs();
        let mut rssi_buf = [0u8; 12];
        rssi_buf[0..5].copy_from_slice(b"RS: -");
        format_fixed(
            rssi_val as i32,
            0,
            3,
            true,
            SignMode::None,
            "dB",
            &mut rssi_buf[5..],
        );
        draw_diag_stat(
            lcd,
            2,
            24,
            link_has,
            ascii_as_str(&rssi_buf[..10]),
            "RS: ---dB",
            link_stale,
        );

        // Row 3 (y = 34): Uplink SNR (dB)
        let mut snr_buf = [0u8; 12];
        snr_buf[0..4].copy_from_slice(b"SNR:");
        format_fixed(
            ct.uplink_snr as i32,
            0,
            2,
            true,
            SignMode::Force,
            "dB",
            &mut snr_buf[4..],
        );
        draw_diag_stat(
            lcd,
            2,
            34,
            link_has,
            ascii_as_str(&snr_buf[..9]),
            "SNR: --dB",
            link_stale,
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
        let mut pwr_buf = [0u8; 12];
        pwr_buf[0..4].copy_from_slice(b"PWR:");
        format_fixed(
            ct.tx_power_mw as i32,
            0,
            4,
            false,
            SignMode::None,
            "mW",
            &mut pwr_buf[4..],
        );
        draw_diag_stat(
            lcd,
            66,
            14,
            link_has && ct.tx_power_mw > 0,
            ascii_as_str(&pwr_buf[..10]),
            "PWR: ---",
            link_stale,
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
        if vbat_has && ct.cell_count > 1 && ct.cell_count < 10 {
            let mut label_buf = *b"0S: ";
            label_buf[0] = b'0' + ct.cell_count;
            lcd.draw_str_6x10(66, 34, ascii_as_str(&label_buf), false);
        } else {
            lcd.draw_str_6x10(66, 34, "BAT:", false);
        }
        let mut rxv_buf = [0u8; 6];
        let rxv_str = format_vbat(ct.rx_battery_mv, &mut rxv_buf);
        draw_diag_stat(
            lcd,
            92,
            34,
            vbat_has && ct.rx_battery_mv > 0,
            rxv_str,
            "----",
            vbat_stale,
        );

        // Row 4 (y = 44): Consumed Capacity (mAh)
        lcd.draw_str_6x10(66, 44, "CAP:", false);
        let mut cap_buf = [b' '; 5];
        u32_to_dec_5(ct.rx_capacity_mah.min(99999), &mut cap_buf);
        draw_diag_stat(
            lcd,
            92,
            44,
            vbat_has && ct.rx_capacity_mah > 0,
            ascii_as_str(&cap_buf),
            "----",
            vbat_stale,
        );

        // Standardized Footer
        widgets::draw_footer_split(lcd, "P5/5", "CRSF LINK DIAG");
    } else {
        let is_db_rssi = matches!(
            proto,
            crate::board::RfProtocol::Mpm
                | crate::board::RfProtocol::Cc2500
                | crate::board::RfProtocol::Pxx2
        );
        let (rxv_has, rxv_stale) =
            check_sensor_status(telem.last_rx_voltage_ms, now_ms, telem.connected);

        // Left Column (x = 2..62)
        // Row 1 (y = 14): RSSI
        let mut r_buf = [0u8; 12];
        r_buf[0..5].copy_from_slice(b"RSSI:");
        let r_unit = if is_db_rssi { "dB" } else { "%" };
        let r_s = format_fixed(
            telem.rssi.min(100) as i32,
            0,
            if is_db_rssi { 2 } else { 3 },
            false,
            SignMode::None,
            r_unit,
            &mut r_buf[5..],
        );
        let r_len = 5 + r_s.len();
        draw_diag_stat(
            lcd,
            2,
            14,
            telem.connected,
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
        lcd.draw_str_6x10(66, 14, "RX:", false);
        let mut rxv_buf = [0u8; 6];
        let rxv_str = format_vbat(telem.rx_voltage_mv, &mut rxv_buf);
        draw_diag_stat(
            lcd,
            88,
            14,
            rxv_has && telem.rx_voltage_mv > 0,
            rxv_str,
            "----",
            rxv_stale,
        );

        // Row 2 (y = 24): TX Battery Voltage
        lcd.draw_str_6x10(66, 24, "TX:", false);
        let mut txv_buf = [0u8; 6];
        let txv_str = format_vbat(battery_mv, &mut txv_buf);
        lcd.draw_str_6x10(88, 24, txv_str, false);

        // Row 3 (y = 34): Min Session RSSI
        lcd.draw_str_6x10(66, 34, "mRSS:", false);
        let mut mr_buf = [0u8; 6];
        let mr_str = format_fixed(
            min_rssi.min(100) as i32,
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
            telem_seen,
            mr_str,
            if is_db_rssi { "--dB" } else { " --%" },
            false,
        );

        // Row 4 (y = 44): Min Session RX Voltage
        lcd.draw_str_6x10(66, 44, "mRX:", false);
        let mut mrxv_buf = [0u8; 6];
        let mrxv_str = format_vbat(min_rx_v_mv, &mut mrxv_buf);
        draw_diag_stat(
            lcd,
            92,
            44,
            min_rx_v_mv != 0xFFFF && min_rx_v_mv > 0,
            mrxv_str,
            "----",
            rxv_stale,
        );

        // Standardized Footer
        if is_binding {
            widgets::draw_footer(lcd, "[ESC] Finish Bind");
        } else {
            widgets::draw_footer_split(lcd, "P5/5", "TELEMETRY SENSORS");
        }
    }
}
