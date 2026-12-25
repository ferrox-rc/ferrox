//! Page 3 (P4/5): Large-Font Customizable Flight View & Classic Model Dashboard.
//!
//! - `FLIGHT_VIEW_MODE_FLIGHT` (default): 2 large-font (`8x12`) customizable hero tiles
//!   (default Timer 1 + RX Battery), live trim readout + Arm/Type badge, and the adaptive
//!   switch/pot strip.
//! - `FLIGHT_VIEW_MODE_MODEL`: Classic model info (Name, Type, RxID, Throttle Curve, RX V, RSSI/LQ).

use crate::board::BoardProfile;
use crate::display::St7567;
use crate::input::InputState;
use crate::rf::afhds2a::TelemetryData;
use crate::storage::{RadioStorage, FLIGHT_VIEW_MODE_MODEL};
use crate::timer::TimerBank;
use crate::trim::TrimController;
use crate::ui::dashboard::minmax::{SessionMinMax, TelemViewMode};
use crate::ui::dashboard::pages::{gimbals, telemetry};
use crate::ui::format::{ascii_as_str, format_vbat, u32_to_hex};
use crate::ui::widgets;

fn write_trim_token(axis: u8, val: i8, out: &mut [u8], mut pos: usize) -> usize {
    if pos + 3 > out.len() {
        return pos;
    }
    out[pos] = axis;
    out[pos + 1] = b':';
    pos += 2;
    if val < 0 && pos < out.len() {
        out[pos] = b'-';
        pos += 1;
    } else if val > 0 && pos < out.len() {
        out[pos] = b'+';
        pos += 1;
    }
    let mag = val.unsigned_abs();
    if mag >= 10 && pos + 2 <= out.len() {
        out[pos] = b'0' + (mag / 10);
        out[pos + 1] = b'0' + (mag % 10);
        pos += 2;
    } else if pos < out.len() {
        out[pos] = b'0' + mag;
        pos += 1;
    }
    pos
}

#[inline(never)]
fn render_hero_tile(
    lcd: &mut St7567,
    x: i32,
    reading: &telemetry::SensorReading<'_>,
    blink_on: bool,
) {
    lcd.draw_str_4x6(x, 13, reading.label, false);
    if reading.is_stale {
        lcd.draw_str_4x6(x + 54, 13, "*", false);
    }

    let val = reading.val;
    let invert_alert = reading.is_alert && blink_on;
    // Use crisp 2x bold 8x12 font when value fits inside 60px column (<= 7 chars)
    if val.len() <= 7 {
        let w = (val.len() as u32) * 8;
        if invert_alert && w > 0 {
            lcd.fill_rect(x - 1, 20, w + 2, 13, true);
            lcd.draw_str_8x12(x, 21, val, true);
        } else {
            lcd.draw_str_8x12(x, 21, val, false);
        }
    } else {
        let w = (val.len() as u32) * 6;
        if invert_alert && w > 0 {
            lcd.fill_rect(x - 1, 21, w + 2, 11, true);
            lcd.draw_str_6x10(x, 22, val, true);
        } else {
            lcd.draw_str_6x10(x, 22, val, false);
        }
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn render_flight_view(
    lcd: &mut St7567,
    state: &InputState,
    storage: &RadioStorage,
    trims: &TrimController,
    telem: &TelemetryData,
    timers: &TimerBank,
    minmax: &SessionMinMax,
    is_armed: bool,
    is_binding: bool,
    blink_on: bool,
    now_ms: u32,
) {
    let active = storage.active_model();
    let proto = crate::board::ActiveBoard::resolve_protocol(active.rf_protocol);
    let is_imperial = storage.radio.is_imperial();
    let slots = active.effective_flight_view_slots();

    // Top half (y = 13..34): 2 large-font customizable hero tiles
    let mut buf = [0u8; 12];
    let left_reading = telemetry::format_sensor_reading(
        slots[0],
        proto,
        is_imperial,
        telem,
        state.battery_mv,
        storage,
        timers,
        minmax,
        TelemViewMode::Live,
        now_ms,
        &mut buf,
    );
    render_hero_tile(lcd, 3, &left_reading, blink_on);

    let mut buf2 = [0u8; 12];
    let right_reading = telemetry::format_sensor_reading(
        slots[1],
        proto,
        is_imperial,
        telem,
        state.battery_mv,
        storage,
        timers,
        minmax,
        TelemViewMode::Live,
        now_ms,
        &mut buf2,
    );
    render_hero_tile(lcd, 67, &right_reading, blink_on);

    lcd.draw_vline(64, 12, 23, true);
    lcd.draw_hline(2, 35, 124, true);

    // Middle strip (y = 37..43): Compact trim summary + Arm/Safe (or Model Type) badge
    let mut trm_buf = [b' '; 24];
    let mut pos = 0;
    pos = write_trim_token(b'A', trims.values.roll, &mut trm_buf, pos);
    if pos < trm_buf.len() {
        trm_buf[pos] = b' ';
        pos += 1;
    }
    pos = write_trim_token(b'E', trims.values.pitch, &mut trm_buf, pos);
    if pos < trm_buf.len() {
        trm_buf[pos] = b' ';
        pos += 1;
    }
    pos = write_trim_token(b'T', trims.values.throttle, &mut trm_buf, pos);
    if pos < trm_buf.len() {
        trm_buf[pos] = b' ';
        pos += 1;
    }
    pos = write_trim_token(b'R', trims.values.yaw, &mut trm_buf, pos);
    lcd.draw_str_4x6(2, 37, ascii_as_str(&trm_buf[..pos]), false);

    let screen_w = crate::display::st7567::WIDTH as i32;
    if active.arm_switch > 0 {
        let badge = if is_armed { "ARM" } else { "SAFE" };
        let bw = (badge.len() as i32 * 4) + 2;
        let bx = screen_w - bw - 1;
        if is_armed {
            lcd.fill_rect(bx, 36, bw as u32, 7, true);
            lcd.draw_str_4x6(bx + 1, 37, badge, true);
        } else {
            lcd.draw_str_4x6(bx + 1, 37, badge, false);
        }
    } else {
        let mtype = active.model_type().as_str();
        let bx = (screen_w - 2 - (mtype.len() as i32 * 4)).max(94);
        lcd.draw_str_4x6(bx, 37, mtype, false);
    }

    // Bottom strip (y = 46..53): Live Switches & Pots (board-adaptive)
    let ext_adc = storage.radio.ext_adc != 0;
    let has_custom_modes = storage.radio.adc_modes.iter().any(|&m| m != 0);
    if !has_custom_modes && !ext_adc {
        gimbals::render_default_layout(lcd, state, storage);
    } else {
        gimbals::render_adaptive_layout(lcd, state, storage);
    }

    // Standardized Footer (y = 55..63)
    if is_binding {
        widgets::draw_footer(lcd, "[ESC] Finish Bind");
    } else {
        widgets::draw_footer_split(lcd, "P4/5", "FLIGHT VIEW");
    }
}

#[inline(never)]
pub fn render_model_info(
    lcd: &mut St7567,
    storage: &RadioStorage,
    telem: &TelemetryData,
    is_binding: bool,
    now_ms: u32,
) {
    let active = storage.active_model();
    let proto = crate::board::ActiveBoard::resolve_protocol(active.rf_protocol);
    let is_crsf = proto == crate::board::RfProtocol::Crsf;

    // Line 1 (y = 14): Model Name & Type
    let m_name = ascii_as_str(&active.name);
    lcd.draw_str_6x10(2, 14, m_name, false);

    let type_str = active.model_type().as_str();
    lcd.draw_str_6x10(74, 14, type_str, false);

    // Line 2 (y = 24): Receiver ID
    let mut rx_buf = [b'0'; 8];
    u32_to_hex(active.rx_id, &mut rx_buf);
    let rx_str = ascii_as_str(&rx_buf);
    lcd.draw_str_6x10(2, 24, "RxID:", false);
    lcd.draw_str_6x10(36, 24, rx_str, false);

    // Line 3 (y = 34): Throttle Curve info
    let c_pts = match active.thr_curve_pts {
        9 => "9-PT",
        7 => "7-PT",
        _ => "5-PT",
    };
    let c_sm = if active.thr_curve_smooth != 0 {
        "SMOOTH"
    } else {
        "LINEAR"
    };
    lcd.draw_str_6x10(2, 34, "TCrv:", false);
    lcd.draw_str_6x10(36, 34, c_pts, false);
    lcd.draw_str_6x10(74, 34, c_sm, false);

    // Line 4 (y = 44): Telemetry Voltage & RSSI
    if telem.connected {
        lcd.draw_str_6x10(2, 44, "RX:", false);
        if telem.rx_voltage_mv > 0 {
            let mut rxv_buf = [0u8; 6];
            let rxv_str = format_vbat(telem.rx_voltage_mv, &mut rxv_buf);
            let elapsed = now_ms.wrapping_sub(telem.last_rx_voltage_ms);
            let is_stale = (telem.last_rx_voltage_ms == 0) || (elapsed >= 2500);
            if is_stale {
                let mut s_buf = [0u8; 8];
                let len = rxv_str.len();
                s_buf[..len].copy_from_slice(rxv_str.as_bytes());
                s_buf[len] = b'*';
                lcd.draw_str_6x10(22, 44, ascii_as_str(&s_buf[..len + 1]), false);
            } else {
                lcd.draw_str_6x10(22, 44, rxv_str, false);
            }
        } else {
            lcd.draw_str_6x10(22, 44, "----", false);
        }

        if is_crsf {
            let mut lq_buf = *b"LQ:   %";
            let lq = telem.rssi.min(100);
            if lq >= 100 {
                lq_buf[3] = b'1';
                lq_buf[4] = b'0';
                lq_buf[5] = b'0';
            } else if lq >= 10 {
                lq_buf[4] = b'0' + (lq / 10);
                lq_buf[5] = b'0' + (lq % 10);
            } else {
                lq_buf[4] = b' ';
                lq_buf[5] = b'0' + lq;
            }
            let lq_str = ascii_as_str(&lq_buf);
            lcd.draw_str_6x10(70, 44, lq_str, false);
        } else {
            let mut r_buf = *b"RSSI:   %";
            let r = telem.rssi.min(100);
            if r >= 100 {
                r_buf[5] = b'1';
                r_buf[6] = b'0';
                r_buf[7] = b'0';
            } else if r >= 10 {
                r_buf[5] = b'0' + (r / 10);
                r_buf[6] = b'0' + (r % 10);
            } else {
                r_buf[5] = b' ';
                r_buf[6] = b'0' + r;
            }
            let r_str = ascii_as_str(&r_buf);
            lcd.draw_str_6x10(64, 44, r_str, false);
        }
    } else {
        let disc_str = match proto {
            crate::board::RfProtocol::Crsf => "CRSF: DISCONNECTED",
            crate::board::RfProtocol::Cc2500 => "CC2500: NO TELEM",
            crate::board::RfProtocol::Mpm => "MPM: NO TELEM",
            crate::board::RfProtocol::Dsm => "DSM: NO TELEM",
            crate::board::RfProtocol::Afhds2a => "AFHDS2A: DISCONNECTED",
        };
        lcd.draw_str_6x10(2, 44, disc_str, false);
    }

    // Standardized Footer (y = 55..63)
    if is_binding {
        widgets::draw_footer(lcd, "[ESC] Finish Bind");
    } else {
        widgets::draw_footer_split(lcd, "P4/5", "MODEL DASHBOARD");
    }
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub fn render(
    lcd: &mut St7567,
    state: &InputState,
    storage: &RadioStorage,
    trims: &TrimController,
    telem: &TelemetryData,
    timers: &TimerBank,
    minmax: &SessionMinMax,
    is_armed: bool,
    is_binding: bool,
    blink_on: bool,
    now_ms: u32,
) {
    if storage.active_model().flight_view_mode == FLIGHT_VIEW_MODE_MODEL {
        render_model_info(lcd, storage, telem, is_binding, now_ms);
    } else {
        render_flight_view(
            lcd, state, storage, trims, telem, timers, minmax, is_armed, is_binding, blink_on,
            now_ms,
        );
    }
}
