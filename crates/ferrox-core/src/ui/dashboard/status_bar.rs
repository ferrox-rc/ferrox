//! Top status bar widget for the flight dashboard.

use crate::ui::glyphs::draw_battery_gauge;

use crate::board::BoardProfile;
use crate::buzzer::Buzzer;
use crate::display::St7567;
use crate::rf::{self, afhds2a::TelemetryData};
use crate::storage::RadioStorage;
use crate::ui::format::{ascii_as_str, format_vbat, write_dec2};
use crate::usb;

const HEX_CHARS: &[u8; 16] = b"0123456789ABCDEF";

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub fn render(
    lcd: &mut St7567,
    storage: &RadioStorage,
    battery_mv: u16,
    rf_ok: bool,
    is_binding: bool,
    telem: &TelemetryData,
    buzzer: &mut Buzzer,
    blink_phase: u8,
    vbat_alarm_timer: &mut u32,
    rssi_alarm_timer: &mut u32,
    min_rssi: &mut u8,
    min_rx_v_mv: &mut u16,
    telem_seen: &mut bool,
) {
    let proto = crate::board::ActiveBoard::resolve_protocol(storage.active_model().rf_protocol);
    let is_crsf = proto == crate::board::RfProtocol::Crsf;
    let is_db_rssi = matches!(
        proto,
        crate::board::RfProtocol::Mpm
            | crate::board::RfProtocol::Cc2500
            | crate::board::RfProtocol::Pxx2
    );

    // --- Model Name (x = 2..61, y = 2; up to 10 chars @ 6px = 60px) ---
    let act_idx = storage.radio.active_model as usize;
    let raw_name = ascii_as_str(&storage.active_model().name).trim();
    let mut m_buf = *b"M00";
    write_dec2((act_idx + 1) as u8, &mut m_buf[1..3]);
    let m_fallback = ascii_as_str(&m_buf);
    let m_display = if raw_name.is_empty() {
        m_fallback
    } else {
        raw_name
    };
    lcd.draw_str_6x10(2, 2, m_display, false);

    // --- RX Signal Bars (x = 63..69, y = 2..8) + Link Status (x = 72..91, y = 3) ---
    // 4 crisp 1px bars (1px gap) show RX connection state on every dashboard page including P1/5.
    let active_bars: u8 = if telem.connected {
        let sig = telem.rssi.min(100);
        if sig >= 80 {
            4
        } else if sig >= 55 {
            3
        } else if sig >= 30 {
            2
        } else {
            1
        }
    } else {
        0
    };
    const BAR_HEIGHTS: [u32; 4] = [2, 4, 6, 7];
    for (i, &h) in BAR_HEIGHTS.iter().enumerate() {
        let bx = 63 + (i as i32) * 2;
        if (i as u8) < active_bars {
            lcd.draw_vline(bx, 9 - h as i32, h, true);
        } else {
            // 1px baseline dot when bar inactive / RX disconnected
            lcd.set_pixel(bx, 8, true);
        }
    }

    if !rf_ok && !is_crsf {
        let id = rf::get_last_chip_id();
        let mut err_buf = *b"E:00";
        err_buf[2] = HEX_CHARS[((id >> 4) & 0x0F) as usize];
        err_buf[3] = HEX_CHARS[(id & 0x0F) as usize];
        let err_str = ascii_as_str(&err_buf);
        lcd.draw_str_4x6(72, 3, err_str, false);
    } else if is_binding {
        lcd.draw_str_4x6(72, 3, "BIND", false);
    } else if usb::is_sim_mode() {
        lcd.draw_str_4x6(72, 3, "U:SIM", false);
    } else if storage.radio.is_ppm_out_enabled() {
        lcd.draw_str_4x6(72, 3, "PPM", false);
    } else if telem.connected {
        let r = telem.rssi.min(100);
        if is_crsf {
            if r >= 100 {
                lcd.draw_str_4x6(72, 3, "L:100", false);
            } else {
                let mut lq_buf = *b"L:  %";
                write_dec2(r, &mut lq_buf[2..4]);
                lcd.draw_str_4x6(72, 3, ascii_as_str(&lq_buf), false);
            }
        } else if is_db_rssi {
            if r >= 100 {
                lcd.draw_str_4x6(72, 3, "100dB", false);
            } else {
                let mut db_buf = *b"  dB";
                write_dec2(r, &mut db_buf[0..2]);
                lcd.draw_str_4x6(72, 3, ascii_as_str(&db_buf), false);
            }
        } else if r >= 100 {
            lcd.draw_str_4x6(72, 3, "R:100", false);
        } else {
            let mut rssi_buf = *b"R:  %";
            write_dec2(r, &mut rssi_buf[2..4]);
            lcd.draw_str_4x6(72, 3, ascii_as_str(&rssi_buf), false);
        }
    } else {
        lcd.draw_str_4x6(72, 3, "NO RX", false);
    }

    // --- Battery Voltage Alarm & Display (Right-aligned, x = 93..126, y = 3) ---
    // Battery text: 5 chars with 4x6 (20px wide, e.g. "4.12V"), (93, 3) -> x = 93..112.
    // Battery gauge: x = 116..126, y = 2..8 (11x7 px with tip on left at 116, body at 117..126).
    let mut vbat_buf = [0u8; 6];
    let vbat_str = format_vbat(battery_mv, &mut vbat_buf);
    let vbat_warn_mv = (storage.radio.vbat_warn_deci as u16) * 100;
    let vbat_is_low = battery_mv < vbat_warn_mv;

    let vbat_max_mv = if crate::board::is_evolution_variant() {
        4200u16.max(vbat_warn_mv.saturating_add(700))
    } else {
        6000u16.max(vbat_warn_mv.saturating_add(1600))
    };

    if vbat_is_low {
        if (blink_phase & 0x10) != 0 {
            lcd.fill_rect(92, 1, 22, 8, true);
            lcd.draw_str_4x6(93, 3, vbat_str, true);
        } else {
            draw_battery_gauge(lcd, 116, 2, battery_mv, vbat_warn_mv, vbat_max_mv);
            lcd.draw_str_4x6(93, 3, vbat_str, false);
        }
    } else {
        *vbat_alarm_timer = 7000;
        draw_battery_gauge(lcd, 116, 2, battery_mv, vbat_warn_mv, vbat_max_mv);
        lcd.draw_str_4x6(93, 3, vbat_str, false);
    }

    // --- Telemetry Min-Stats Tracking ---
    let _ = (buzzer, rssi_alarm_timer);
    if telem.connected {
        if !*telem_seen {
            *telem_seen = true;
            *min_rssi = telem.rssi;
            if telem.rx_voltage_mv > 0 {
                *min_rx_v_mv = telem.rx_voltage_mv;
            }
        } else {
            if telem.rssi < *min_rssi {
                *min_rssi = telem.rssi;
            }
            if telem.rx_voltage_mv > 0 && telem.rx_voltage_mv < *min_rx_v_mv {
                *min_rx_v_mv = telem.rx_voltage_mv;
            }
        }
    }

    // Header divider line (y = 11)
    lcd.draw_hline(0, 11, crate::display::st7567::WIDTH as u32, true);
}
