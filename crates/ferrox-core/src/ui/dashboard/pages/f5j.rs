//! Dedicated F5J Competition Flight Display, Landing-Bonus Prompt & 15-Minute Altitude Graph.
//!
//! Renders cleanly below the status bar (`y = 11..63`) across 128x64 and 212x64 displays:
//! - **Dedicated F5J HUD (Default):** Large `12x20` working-time countdown (`MM:SS` / overtime),
//!   phase & motor/zoom timer block, frozen/live FAI start height, flight elapsed timer,
//!   and live altitude / vario / RX battery readout. Short-press `OK`/`ENT` toggles to Graph view.
//! - **Automatic Touchdown Prompt:** On confirmed landing, switches to the F5J page and prompts
//!   for landing bonus points (`0..=50` in 5-pt steps via `UP`/`DOWN`, `OK` to confirm) with
//!   live net FAI F5J score preview.
//! - **15-Minute Altitude Graph:** 110-sample connected altitude trace with MAX/MIN markers.

use crate::board::{ActiveBoard, BoardProfile};
use crate::display::St7567;
use crate::rf::afhds2a::TelemetryData;
use crate::soaring::f5j::graph::MAX_SAMPLES;
use crate::soaring::f5j::{F5jEngine, F5jPhase};
use crate::storage::RadioStorage;
use crate::ui::format::{ascii_as_str, format_vbat};

fn push_u32_ascii(buf: &mut [u8], mut pos: usize, mut val: u32) -> usize {
    if val == 0 {
        if pos < buf.len() {
            buf[pos] = b'0';
            pos += 1;
        }
        return pos;
    }
    let mut tmp = [0u8; 10];
    let mut len = 0;
    while val > 0 && len < tmp.len() {
        tmp[len] = b'0' + (val % 10) as u8;
        val /= 10;
        len += 1;
    }
    while len > 0 && pos < buf.len() {
        len -= 1;
        buf[pos] = tmp[len];
        pos += 1;
    }
    pos
}

fn push_u32_pad2(buf: &mut [u8], mut pos: usize, val: u32) -> usize {
    if val < 10 {
        pos = push_str_ascii(buf, pos, b"0");
    }
    push_u32_ascii(buf, pos, val)
}

fn push_str_ascii(buf: &mut [u8], mut pos: usize, s: &[u8]) -> usize {
    for &b in s {
        if pos >= buf.len() {
            break;
        }
        buf[pos] = b;
        pos += 1;
    }
    pos
}

fn push_mmss(buf: &mut [u8], mut pos: usize, total_secs: u32) -> usize {
    let mins = (total_secs / 60).min(99);
    let secs = total_secs % 60;
    pos = push_u32_pad2(buf, pos, mins);
    pos = push_str_ascii(buf, pos, b":");
    push_u32_pad2(buf, pos, secs)
}

#[inline(never)]
pub fn render(
    lcd: &mut St7567,
    storage: &RadioStorage,
    telem: &TelemetryData,
    f5j: &F5jEngine,
    now_ms: u32,
    graph_view: bool,
) {
    if f5j.landed && f5j.landing_prompt_active {
        render_landing_prompt(lcd, storage, f5j);
    } else if graph_view {
        render_graph(lcd, storage, telem, f5j, now_ms);
    } else {
        render_hud(lcd, storage, telem, f5j, now_ms);
    }
}

/// Automatic post-touchdown landing bonus selection prompt with live FAI net score calculation.
#[inline(never)]
fn render_landing_prompt(lcd: &mut St7567, storage: &RadioStorage, f5j: &F5jEngine) {
    let w = ActiveBoard::DISPLAY_WIDTH as i32;
    let target_sec = (storage.active_model().soaring.target_time_mins.max(1) as u32) * 60;
    let score_tenths = crate::soaring::f5j::score::calculate_net_score_tenths(
        f5j.final_flight_sec,
        target_sec,
        f5j.f5j_start_height_m,
        f5j.landing_bonus_pts,
        f5j.is_restart,
    );

    // Inverted touchdown banner
    lcd.fill_rect(0, 11, w as u32, 8, true);
    let title = if f5j.is_restart {
        "TOUCHDOWN! (RESTART)"
    } else {
        "TOUCHDOWN! LAND BONUS"
    };
    let title_x = ((w - (title.len() as i32 * 4)) / 2).max(2);
    lcd.draw_str_4x6(title_x, 12, title, true);

    // Large crisp 11x19 landing bonus selector: "< 50 >"
    let mut b_buf = [b' '; 8];
    let mut bp = push_str_ascii(&mut b_buf, 0, b"< ");
    bp = push_u32_pad2(&mut b_buf, bp, f5j.landing_bonus_pts as u32);
    bp = push_str_ascii(&mut b_buf, bp, b" >");
    let b_str = ascii_as_str(&b_buf[..bp]);
    let bx = ((w - St7567::measure_str_12x20(b_str)) / 2).max(2);
    lcd.draw_str_12x20(bx, 22, b_str, false);

    // Flight summary + live net score line (y = 45)
    let mut s_buf = [b' '; 36];
    let mut sp = push_str_ascii(&mut s_buf, 0, b"T:");
    sp = push_mmss(&mut s_buf, sp, f5j.final_flight_sec);
    sp = push_str_ascii(&mut s_buf, sp, b" ST:");
    sp = push_u32_ascii(&mut s_buf, sp, f5j.f5j_start_height_m as u32);
    sp = push_str_ascii(&mut s_buf, sp, b"m NET:");
    sp = crate::soaring::f5j::score::push_tenths(&mut s_buf, sp, score_tenths);
    let sx = ((w - (sp as i32 * 4)) / 2).max(1);
    lcd.draw_str_4x6(sx, 45, ascii_as_str(&s_buf[..sp]), false);

    // Bottom prompt hint (y = 55)
    lcd.draw_hline(0, 53, w as u32, true);
    let hint = "[UP/DN] +/-5   [OK] Save";
    let hx = ((w - (hint.len() as i32 * 4)) / 2).max(2);
    lcd.draw_str_4x6(hx, 56, hint, false);
}

/// Dedicated F5J Competition HUD: large 12x20 working-time countdown, motor/zoom timers,
/// start height, flight duration, and live altitude/vario.
#[inline(never)]
fn render_hud(
    lcd: &mut St7567,
    storage: &RadioStorage,
    telem: &TelemetryData,
    f5j: &F5jEngine,
    now_ms: u32,
) {
    let w = ActiveBoard::DISPLAY_WIDTH as i32;
    let soaring = &storage.active_model().soaring;
    let target_mins = soaring.target_time_mins.max(1);
    let rem_sec = f5j.working_remaining_sec(now_ms, target_mins);
    let overtime = rem_sec < 0;
    let abs_rem = rem_sec.unsigned_abs();

    // --- 1. Left Hero Zone: Large 12x20 Working-Time Countdown ("09:42" or "+0:12") ---
    let mut cd_buf = [b' '; 6];
    let mut cp = 0;
    if overtime {
        cp = push_str_ascii(&mut cd_buf, cp, b"+");
        let om = (abs_rem / 60).min(9);
        let os = abs_rem % 60;
        cp = push_u32_ascii(&mut cd_buf, cp, om);
        cp = push_str_ascii(&mut cd_buf, cp, b":");
        cp = push_u32_pad2(&mut cd_buf, cp, os);
    } else {
        cp = push_mmss(&mut cd_buf, cp, abs_rem);
    }
    let cd_str = ascii_as_str(&cd_buf[..cp]);
    let cd_w = St7567::measure_str_12x20(cd_str);
    if overtime {
        lcd.fill_rect(1, 12, (cd_w + 6) as u32, 23, true);
        lcd.draw_str_12x20(4, 14, cd_str, true);
    } else {
        lcd.draw_str_12x20(4, 14, cd_str, false);
    }

    // --- 2. Right Status Column (x >= 68): Phase Badge + Active Motor/Zoom/Start Readout ---
    let right_x = if w >= 180 { 80 } else { 68 };
    let badge_w = (w - right_x - 2).max(40);

    // Top phase pill (y = 12..19)
    let mut ph_buf = [b' '; 16];
    let mut pp = push_str_ascii(
        &mut ph_buf,
        0,
        if soaring.is_f3k() { b"F3K " } else { b"F5J " },
    );
    pp = push_str_ascii(&mut ph_buf, pp, f5j.phase.as_str().as_bytes());
    if f5j.is_restart {
        pp = push_str_ascii(&mut ph_buf, pp, b"!");
    }
    let invert_badge =
        matches!(f5j.phase, F5jPhase::Motor | F5jPhase::Zoom | F5jPhase::Landed);
    if invert_badge {
        lcd.fill_rect(right_x, 12, badge_w as u32, 8, true);
        lcd.draw_str_4x6(right_x + 2, 13, ascii_as_str(&ph_buf[..pp]), true);
    } else {
        lcd.draw_rect(right_x, 12, badge_w as u32, 8, true);
        lcd.draw_str_4x6(right_x + 2, 13, ascii_as_str(&ph_buf[..pp]), false);
    }

    // Secondary big-ish status line (6x10 at y = 23): Motor timer, Zoom countdown, Start Height, or Net Score
    let mut r2_buf = [b' '; 16];
    let mut r2p = 0;
    match f5j.phase {
        F5jPhase::Motor => {
            r2p = push_str_ascii(&mut r2_buf, r2p, b"M:");
            r2p = push_u32_pad2(&mut r2_buf, r2p, f5j.motor_elapsed_sec(now_ms) as u32);
            r2p = push_str_ascii(&mut r2_buf, r2p, b"/30s");
        }
        F5jPhase::Zoom => {
            r2p = push_str_ascii(&mut r2_buf, r2p, b"Z:");
            r2p = push_u32_pad2(&mut r2_buf, r2p, f5j.zoom_remaining_sec(now_ms) as u32);
            r2p = push_str_ascii(&mut r2_buf, r2p, b"s");
        }
        F5jPhase::Landed => {
            let target_sec = (target_mins as u32) * 60;
            let score_tenths = crate::soaring::f5j::score::calculate_net_score_tenths(
                f5j.final_flight_sec,
                target_sec,
                f5j.f5j_start_height_m,
                f5j.landing_bonus_pts,
                f5j.is_restart,
            );
            r2p = push_str_ascii(&mut r2_buf, r2p, b"S:");
            r2p = crate::soaring::f5j::score::push_tenths(&mut r2_buf, r2p, score_tenths);
        }
        F5jPhase::Idle | F5jPhase::Glide => {
            r2p = push_str_ascii(&mut r2_buf, r2p, b"ST:");
            r2p = push_u32_ascii(&mut r2_buf, r2p, f5j.display_f5j_m() as u32);
            r2p = push_str_ascii(&mut r2_buf, r2p, b"m");
        }
    }
    lcd.draw_str_6x10(right_x, 23, ascii_as_str(&r2_buf[..r2p]), false);

    // --- 3. Mid Divider & Dual-Column Telemetry Strip (y = 36..54) ---
    lcd.draw_hline(0, 36, w as u32, true);
    let col2_x = w / 2 + 2;
    lcd.draw_vline(w / 2, 36, 18, true);

    // Row A (y = 39): Left = Flight Elapsed Timer, Right = Motor Burn / Landing Bonus
    let mut flt_buf = [b' '; 16];
    let mut fp = push_str_ascii(&mut flt_buf, 0, b"FLT ");
    fp = push_mmss(&mut flt_buf, fp, f5j.flight_elapsed_sec(now_ms));
    lcd.draw_str_4x6(2, 39, ascii_as_str(&flt_buf[..fp]), false);

    let mut mot_buf = [b' '; 16];
    let mut mp = 0;
    if f5j.landed {
        mp = push_str_ascii(&mut mot_buf, mp, b"BNS ");
        mp = push_u32_ascii(&mut mot_buf, mp, f5j.landing_bonus_pts as u32);
        mp = push_str_ascii(&mut mot_buf, mp, b"pt");
    } else {
        mp = push_str_ascii(&mut mot_buf, mp, b"MOT ");
        mp = push_u32_pad2(&mut mot_buf, mp, f5j.motor_elapsed_sec(now_ms) as u32);
        mp = push_str_ascii(&mut mot_buf, mp, b"s");
    }
    lcd.draw_str_4x6(col2_x, 39, ascii_as_str(&mot_buf[..mp]), false);

    // Row B (y = 47): Left = Live Altitude, Right = Vario (m/s) or RX Voltage
    let mut alt_buf = [b' '; 16];
    let mut ap = push_str_ascii(&mut alt_buf, 0, b"ALT ");
    ap = push_u32_ascii(&mut alt_buf, ap, (f5j.rel_alt_dm.max(0) / 10) as u32);
    ap = push_str_ascii(&mut alt_buf, ap, b"m");
    lcd.draw_str_4x6(2, 47, ascii_as_str(&alt_buf[..ap]), false);

    let mut r_buf = [b' '; 16];
    let mut rp = 0;
    if telem.has_vspeed {
        rp = push_str_ascii(&mut r_buf, rp, b"VAR ");
        let vs = telem.vspeed_cms as i32;
        if vs < 0 {
            rp = push_str_ascii(&mut r_buf, rp, b"-");
        } else {
            rp = push_str_ascii(&mut r_buf, rp, b"+");
        }
        let abs_dm = (vs.unsigned_abs() + 5) / 10;
        rp = push_u32_ascii(&mut r_buf, rp, abs_dm / 10);
        rp = push_str_ascii(&mut r_buf, rp, b".");
        rp = push_u32_ascii(&mut r_buf, rp, abs_dm % 10);
    } else if telem.rx_voltage_mv > 0 {
        let mut rx_buf = [0u8; 6];
        let rx_str = format_vbat(telem.rx_voltage_mv, &mut rx_buf);
        rp = push_str_ascii(&mut r_buf, rp, b"RX ");
        rp = push_str_ascii(&mut r_buf, rp, rx_str.as_bytes());
    } else {
        rp = push_str_ascii(&mut r_buf, rp, b"MAX ");
        rp = push_u32_ascii(&mut r_buf, rp, (f5j.graph.max_val_dm.max(0) / 10) as u32);
        rp = push_str_ascii(&mut r_buf, rp, b"m");
    }
    lcd.draw_str_4x6(col2_x, 47, ascii_as_str(&r_buf[..rp]), false);

    // --- 4. Footer Bar (y = 56) ---
    lcd.draw_hline(0, 54, w as u32, true);
    let footer = "[OK] Graph   [HOLD ESC] Rst";
    let fx = ((w - (footer.len() as i32 * 4)) / 2).max(2);
    lcd.draw_str_4x6(fx, 57, footer, false);
}

#[inline(never)]
fn render_graph(
    lcd: &mut St7567,
    storage: &RadioStorage,
    telem: &TelemetryData,
    f5j: &F5jEngine,
    now_ms: u32,
) {
    let w = ActiveBoard::DISPLAY_WIDTH as i32;
    let x_axis_left: i32 = 15;
    let graph_x_start: i32 = 16;
    let x_axis_right: i32 = (w - 3).max(graph_x_start + MAX_SAMPLES as i32 - 1);
    let plot_w: i32 = x_axis_right - graph_x_start;

    let y_top: i32 = 19;
    let y_bottom: i32 = 56;
    let y_axis_base: i32 = 57;
    let chart_h: i32 = y_bottom - y_top; // 37 px

    // --- 1. Row 1 (y = 12): F5J/F3K Start, MAX, MIN Altitudes ---
    let mut hdr_buf = [b' '; 32];
    let mut p = 0;
    let prefix: &[u8] = if storage.active_model().soaring.is_f3k() {
        b"F3K:"
    } else {
        b"F5J:"
    };
    p = push_str_ascii(&mut hdr_buf, p, prefix);
    p = push_u32_ascii(&mut hdr_buf, p, f5j.display_f5j_m() as u32);
    if f5j.is_restart {
        p = push_str_ascii(&mut hdr_buf, p, b"!");
    }
    p = push_str_ascii(&mut hdr_buf, p, b" M:");
    p = push_u32_ascii(&mut hdr_buf, p, (f5j.graph.max_val_dm.max(0) / 10) as u32);
    p = push_str_ascii(&mut hdr_buf, p, b" m:");
    if f5j.graph.min_val_idx.is_some() {
        p = push_u32_ascii(&mut hdr_buf, p, (f5j.graph.min_val_dm.max(0) / 10) as u32);
    } else {
        p = push_str_ascii(&mut hdr_buf, p, b"--");
    }
    lcd.draw_str_4x6(1, 12, ascii_as_str(&hdr_buf[..p]), false);

    // --- 2. Right-aligned Phase & Flight Duration Badge (y = 11..17) ---
    let mut t_buf = [b' '; 12];
    let mut tp = 0;
    let elapsed_sec = f5j.flight_elapsed_sec(now_ms);
    let disp_secs = match f5j.phase {
        F5jPhase::Idle => (storage.active_model().soaring.target_time_mins.max(1) as u32) * 60,
        _ => elapsed_sec,
    };
    let mins = disp_secs / 60;
    let secs = disp_secs % 60;
    tp = push_str_ascii(&mut t_buf, tp, f5j.phase.as_str().as_bytes());
    tp = push_str_ascii(&mut t_buf, tp, b" ");
    tp = push_u32_ascii(&mut t_buf, tp, mins);
    tp = push_str_ascii(&mut t_buf, tp, b":");
    if secs < 10 {
        tp = push_str_ascii(&mut t_buf, tp, b"0");
    }
    tp = push_u32_ascii(&mut t_buf, tp, secs);
    let t_str = ascii_as_str(&t_buf[..tp]);
    let badge_w = (tp as i32) * 4 + 2;
    let badge_x = (w - badge_w - 1).max(0);
    let invert_badge = f5j.phase == F5jPhase::Motor || f5j.phase == F5jPhase::Zoom || f5j.landed;
    if invert_badge {
        lcd.fill_rect(badge_x, 11, badge_w as u32, 7, true);
        lcd.draw_str_4x6(badge_x + 1, 12, t_str, true);
    } else {
        lcd.draw_str_4x6(badge_x + 1, 12, t_str, false);
    }

    // --- 3. Auto-Scaling Y-Axis Labels ---
    let display_max_m = ((f5j.graph.graph_max_dm.max(10) + 9) / 10) as u32;
    let max_dm = (display_max_m as i32 * 10).max(10);
    let mut ymax_buf = [0u8; 8];
    let ymax_len = push_u32_ascii(&mut ymax_buf, 0, display_max_m);
    lcd.draw_str_4x6(1, y_top, ascii_as_str(&ymax_buf[..ymax_len]), false);
    lcd.draw_str_4x6(5, 51, "0", false);

    // --- 4. Coordinate Axes & Timeline Grid (5m, 10m, 15m) ---
    lcd.draw_vline(x_axis_left, y_top, (y_axis_base - y_top + 1) as u32, true);
    lcd.draw_hline(
        x_axis_left,
        y_axis_base,
        (x_axis_right - x_axis_left + 1) as u32,
        true,
    );

    let x_5m = graph_x_start + (plot_w / 3);
    let x_10m = graph_x_start + (plot_w * 2 / 3);
    let x_15m = x_axis_right;

    // 5m tick + label
    lcd.draw_vline(x_5m, y_axis_base, 2, true);
    lcd.draw_str_4x6(x_5m - 3, 59, "5m", false);

    // 10m dotted vertical guide + tick + label
    let mut gy = y_top + 1;
    while gy <= y_bottom {
        lcd.set_pixel(x_10m, gy, true);
        if gy < y_bottom {
            lcd.set_pixel(x_10m, gy + 1, true);
        }
        gy += 4;
    }
    lcd.draw_vline(x_10m, y_axis_base, 2, true);
    lcd.draw_str_4x6(x_10m - 5, 59, "10m", false);

    // 15m terminal tick + label
    lcd.draw_vline(x_15m, y_axis_base, 2, true);
    lcd.draw_str_4x6(x_15m - 12, 59, "15m", false);

    // --- 5. Post-Flight Net Score + Landing Bonus OR Live RX Voltage Overlay ---
    if f5j.landed {
        let target_sec = (storage.active_model().soaring.target_time_mins.max(1) as u32) * 60;
        let score_tenths = crate::soaring::f5j::score::calculate_net_score_tenths(
            f5j.final_flight_sec,
            target_sec,
            f5j.f5j_start_height_m,
            f5j.landing_bonus_pts,
            f5j.is_restart,
        );
        let mut s_buf = [b' '; 20];
        let mut sp = push_str_ascii(&mut s_buf, 0, b"B:");
        sp = push_u32_ascii(&mut s_buf, sp, f5j.landing_bonus_pts as u32);
        sp = push_str_ascii(&mut s_buf, sp, b" S:");
        sp = crate::soaring::f5j::score::push_tenths(&mut s_buf, sp, score_tenths);
        lcd.draw_str_4x6(
            w - (sp as i32 * 4) - 2,
            y_top,
            ascii_as_str(&s_buf[..sp]),
            false,
        );
    } else if telem.rx_voltage_mv > 0 {
        let mut rx_buf = [0u8; 6];
        let rx_str = format_vbat(telem.rx_voltage_mv, &mut rx_buf);
        let mut lbl = [b' '; 8];
        let mut lp = push_str_ascii(&mut lbl, 0, b"R:");
        lp = push_str_ascii(&mut lbl, lp, rx_str.as_bytes());
        lcd.draw_str_4x6(
            w - (lp as i32 * 4) - 2,
            y_top,
            ascii_as_str(&lbl[..lp]),
            false,
        );
    }

    // --- 6. Helper to map sample index & decimeter alt to pixel coordinates ---
    let map_x = |idx: usize| -> i32 {
        if MAX_SAMPLES <= 1 {
            graph_x_start
        } else {
            graph_x_start + ((idx as i32 * plot_w) / (MAX_SAMPLES as i32 - 1))
        }
    };
    let map_y = |alt_dm: i16| -> i32 {
        let clamped_dm = (alt_dm as i32).max(0);
        let y = y_bottom - ((clamped_dm * chart_h) / max_dm);
        y.clamp(y_top, y_bottom)
    };

    // --- 7. Plot Connected 110-Sample Altitude Curve ---
    let count = f5j.graph.sample_count.min(MAX_SAMPLES);
    if count >= 1 {
        for i in 0..count.saturating_sub(1) {
            let x1 = map_x(i);
            let y1 = map_y(f5j.graph.avg_samples_dm[i]);
            let x2 = map_x(i + 1);
            let y2 = map_y(f5j.graph.avg_samples_dm[i + 1]);
            lcd.draw_line(x1, y1, x2, y2, true);
        }

        // Emphasize current leading point
        let cur_idx = count - 1;
        let cx = map_x(cur_idx);
        let cy = map_y(f5j.graph.avg_samples_dm[cur_idx]);
        lcd.set_pixel(cx, (cy - 1).max(y_top), true);
        lcd.set_pixel(cx, (cy + 1).min(y_bottom), true);
    }

    // --- 8. Visual Marker for MAX Thermal Peak ---
    if let Some(max_idx) = f5j.graph.max_val_idx {
        if max_idx < count && f5j.graph.max_val_dm > 0 {
            let x_max = map_x(max_idx);
            let y_max = map_y(f5j.graph.avg_samples_dm[max_idx]);

            let mut my = y_top;
            while my <= y_bottom {
                lcd.set_pixel(x_max, my, true);
                my += 3;
            }
            lcd.draw_rect(x_max - 1, y_max - 1, 3, 3, true);
            lcd.draw_hline(x_max - 1, y_top, 3, true);
        }
    }

    // --- 9. Visual Marker for MIN Real-Flight Altitude (>90s) ---
    if let Some(min_idx) = f5j.graph.min_val_idx {
        if min_idx < count && f5j.graph.min_val_dm < i16::MAX {
            let x_min = map_x(min_idx);
            let y_min = map_y(f5j.graph.min_samples_dm[min_idx]);

            let mut my = y_top;
            while my <= y_bottom {
                lcd.set_pixel(x_min, my, true);
                my += 3;
            }
            lcd.draw_rect(x_min - 1, y_min - 1, 3, 3, true);
            lcd.draw_hline(x_min - 1, y_axis_base, 3, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buzzer::Buzzer;
    use crate::mixer::NUM_CHANNELS;
    use crate::soaring::SoaringConfig;

    #[test]
    fn test_f5j_dashboard_pixel_rendering() {
        let mut lcd = St7567::new();
        let storage = RadioStorage::default_factory();
        let mut f5j = F5jEngine::new();
        let mut buzzer = Buzzer::new();
        let cfg = SoaringConfig::default_f5j();
        let mut chs = [988u16; NUM_CHANNELS];

        // Launch and populate 25 samples (~204s flight)
        let mut telem = TelemetryData::default();
        telem.connected = true;
        telem.rx_voltage_mv = 5050;
        chs[2] = 2000;
        f5j.update(0, &chs, &telem, &cfg, &mut buzzer);
        chs[2] = 988;

        for i in 1..=25 {
            let t = i * crate::soaring::f5j::graph::SAMPLE_INTERVAL_MS;
            telem.alt_dm = ((i % 12) as i16 + 1) * 150;
            f5j.update(t, &chs, &telem, &cfg, &mut buzzer);
        }

        // 1. Dedicated HUD view (default)
        lcd.clear_buffer();
        render(&mut lcd, &storage, &telem, &f5j, 210_000, false);
        let hud_lit = lcd
            .framebuffer()
            .iter()
            .map(|b| b.count_ones())
            .sum::<u32>();
        assert!(hud_lit > 200);

        // 2. Altitude Graph view
        lcd.clear_buffer();
        render(&mut lcd, &storage, &telem, &f5j, 210_000, true);
        let graph_lit = lcd
            .framebuffer()
            .iter()
            .map(|b| b.count_ones())
            .sum::<u32>();
        assert!(graph_lit > 100);

        // 3. Overtime inverted countdown box clears glyph pixels to OFF (not solid black)
        lcd.clear_buffer();
        render(&mut lcd, &storage, &telem, &f5j, 615_000, false);
        let mut box_off = 0u32;
        let mut box_on = 0u32;
        for y in 12..35usize {
            let page = y / 8;
            let bit = 1u8 << (y % 8);
            for x in 1..62usize {
                if (lcd.framebuffer()[page * ActiveBoard::DISPLAY_WIDTH + x] & bit) != 0 {
                    box_on += 1;
                } else {
                    box_off += 1;
                }
            }
        }
        assert!(box_on > 500 && box_off > 150);
    }

    #[test]
    fn test_f5j_touchdown_prompt_and_bonus_adjustment() {
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();
        storage.active_model.soaring = SoaringConfig::default_f5j();
        let mut f5j = F5jEngine::new();
        let mut buzzer = Buzzer::new();
        let cfg = SoaringConfig::default_f5j();
        let mut chs = [988u16; NUM_CHANNELS];
        let mut telem = TelemetryData::default();
        telem.connected = true;

        // Motor launch -> 12s motor run -> 10s zoom -> climb >= 15m -> touchdown
        f5j.update(0, &chs, &telem, &cfg, &mut buzzer);
        chs[2] = 2000;
        f5j.update(1_000, &chs, &telem, &cfg, &mut buzzer);
        telem.alt_dm = 900; // 90m
        f5j.update(13_000, &chs, &telem, &cfg, &mut buzzer);
        assert_eq!(f5j.motor_elapsed_sec(13_000), 12);

        chs[2] = 988; // Cut motor
        f5j.update(14_000, &chs, &telem, &cfg, &mut buzzer);
        assert_eq!(f5j.phase, F5jPhase::Zoom);
        assert_eq!(f5j.zoom_remaining_sec(17_000), 7);

        // Finish 10s zoom window
        telem.alt_dm = 1100;
        f5j.update(24_000, &chs, &telem, &cfg, &mut buzzer);
        assert_eq!(f5j.phase, F5jPhase::Glide);
        assert_eq!(f5j.f5j_start_height_m, 110);
        assert_eq!(f5j.working_remaining_sec(61_000, 10), 540); // 9:00 left

        // Touchdown confirmation (3 consecutive stable ground checks)
        telem.alt_dm = 10;
        for s in 100..=104 {
            f5j.update(s * 1000, &chs, &telem, &cfg, &mut buzzer);
        }
        assert!(f5j.landed);
        assert!(f5j.landing_prompt_active);

        // Adjust landing bonus down/up and confirm
        assert_eq!(f5j.landing_bonus_pts, 50);
        f5j.adjust_landing_bonus(-5);
        assert_eq!(f5j.landing_bonus_pts, 45);
        f5j.adjust_landing_bonus(5);
        assert_eq!(f5j.landing_bonus_pts, 50);

        lcd.clear_buffer();
        render(&mut lcd, &storage, &telem, &f5j, 105_000, false);
        let prompt_lit = lcd
            .framebuffer()
            .iter()
            .map(|b| b.count_ones())
            .sum::<u32>();
        assert!(prompt_lit > 250);

        f5j.confirm_landing_bonus();
        assert!(!f5j.landing_prompt_active);
    }
}
