//! Page 3 (P4/5): Large-Font Customizable Flight View (`advanced-telem`) & Classic Model Dashboard.

use crate::board::BoardProfile;
use crate::display::St7567;
#[cfg(feature = "advanced-telem")]
use crate::input::InputState;
use crate::rf::afhds2a::TelemetryData;
use crate::storage::RadioStorage;
#[cfg(feature = "advanced-telem")]
use crate::storage::FLIGHT_VIEW_MODE_MODEL;
#[cfg(feature = "advanced-telem")]
use crate::timer::TimerBank;
#[cfg(feature = "advanced-telem")]
use crate::trim::TrimController;
#[cfg(feature = "advanced-telem")]
use crate::ui::dashboard::minmax::{SessionMinMax, TelemViewMode};
#[cfg(feature = "advanced-telem")]
use crate::ui::dashboard::pages::{gimbals, telemetry};
use crate::ui::format::{ascii_as_str, format_vbat, u32_to_hex};
use crate::ui::widgets;

#[cfg(feature = "advanced-telem")]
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

#[cfg(feature = "advanced-telem")]
#[inline(never)]
fn render_hero_tile(
    lcd: &mut St7567,
    x: i32,
    label: &str,
    val: &str,
    meta: telemetry::ReadingMeta,
    blink_on: bool,
) {
    lcd.draw_str_4x6(x, 13, label, false);
    if meta.is_stale() {
        lcd.draw_str_4x6(x + 54, 13, "*", false);
    }

    let invert_alert = meta.is_alert() && blink_on;
    let w8 = St7567::measure_str_8x12(val);
    if w8 <= 58 {
        if invert_alert && w8 > 0 {
            lcd.fill_rect(x - 1, 20, w8 as u32 + 2, 13, true);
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

#[cfg(feature = "advanced-telem")]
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
    let is_crsf = proto == crate::board::RfProtocol::Crsf;
    let is_imperial = storage.radio.is_imperial();
    let slots = active.effective_flight_view_slots();

    let mut buf = [0u8; 12];
    for (i, &x) in [3i32, 67i32].iter().enumerate() {
        let sensor_id = slots[i];
        let meta = telemetry::format_sensor_value(
            sensor_id,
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
        render_hero_tile(
            lcd,
            x,
            telemetry::tile_label(sensor_id, is_crsf),
            ascii_as_str(&buf[..meta.len as usize]),
            meta,
            blink_on,
        );
    }

    lcd.draw_vline(64, 12, 23, true);
    lcd.draw_hline(2, 35, 124, true);

    let mut trm_buf = [b' '; 24];
    let mut pos = 0;
    for &(axis, val) in &[
        (b'A', trims.values.roll),
        (b'E', trims.values.pitch),
        (b'T', trims.values.throttle),
        (b'R', trims.values.yaw),
    ] {
        if pos > 0 && pos < trm_buf.len() {
            trm_buf[pos] = b' ';
            pos += 1;
        }
        pos = write_trim_token(axis, val, &mut trm_buf, pos);
    }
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

    let ext_adc = storage.radio.ext_adc != 0;
    let has_custom_modes = storage.radio.adc_modes.iter().any(|&m| m != 0);
    if !has_custom_modes && !ext_adc {
        gimbals::render_default_layout(lcd, state, storage);
    } else {
        gimbals::render_adaptive_layout(lcd, state, storage);
    }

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

    let m_name = ascii_as_str(&active.name);
    lcd.draw_str_6x10(2, 14, m_name, false);

    let type_str = active.model_type().as_str();
    lcd.draw_str_6x10(74, 14, type_str, false);

    let mut rx_buf = [b'0'; 8];
    u32_to_hex(active.rx_id, &mut rx_buf);
    let rx_str = ascii_as_str(&rx_buf);
    lcd.draw_str_6x10(2, 24, "RxID:", false);
    lcd.draw_str_6x10(36, 24, rx_str, false);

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
            lcd.draw_str_6x10(70, 44, ascii_as_str(&lq_buf), false);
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
            lcd.draw_str_6x10(64, 44, ascii_as_str(&r_buf), false);
        }
    } else {
        let disc_str = match proto {
            crate::board::RfProtocol::Crsf => "CRSF: DISCONNECTED",
            crate::board::RfProtocol::Cc2500 => "CC2500: NO TELEM",
            crate::board::RfProtocol::Mpm => "MPM: NO TELEM",
            crate::board::RfProtocol::Dsm => "DSM: NO TELEM",
            crate::board::RfProtocol::Afhds2a => "AFHDS2A: DISCONNECTED",
            crate::board::RfProtocol::Afhds => "AFHDS v1: 1-WAY 8CH",
        };
        lcd.draw_str_6x10(2, 44, disc_str, false);
    }

    if is_binding {
        widgets::draw_footer(lcd, "[ESC] Finish Bind");
    } else {
        widgets::draw_footer_split(lcd, "P4/5", "MODEL DASHBOARD");
    }
}

#[cfg(feature = "advanced-telem")]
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

#[cfg(not(feature = "advanced-telem"))]
#[inline(always)]
pub fn render(
    lcd: &mut St7567,
    storage: &RadioStorage,
    telem: &TelemetryData,
    is_binding: bool,
    now_ms: u32,
) {
    render_model_info(lcd, storage, telem, is_binding, now_ms);
}
