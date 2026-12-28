//! Shared monochrome UI Renderer for the Unified Receiver Config Framework (#65).
//!
//! Renders `RxConfigView::Status`, `ParamList`, `TextGrid` (8×21 inverse-capable matrix),
//! and `CalibWizard` (6-position accelerometer wizard with procedural orientation wireframe)
//! for all compiled `rx-cfg-*` protocol backends with zero duplicated screen code.

use crate::board::BoardProfile;
use crate::buzzer::Buzzer;
use crate::display::St7567;
use crate::rx_config::{self, CalibPose, ParamAction, RxConfigView, RxKey};
use crate::ui::format::{ascii_as_str, format_fixed, SignMode};
use crate::ui::menu::{MenuController, MenuState, NavKeys};
use crate::ui::widgets;

/// Skip section header rows when scrolling `ParamList` up or down.
fn step_selectable_row(
    ctrl: &mut MenuController,
    backend: &dyn rx_config::RxConfigBackend,
    count: usize,
    dir: i8,
) {
    if count == 0 {
        return;
    }
    let mut cand = ctrl.selected_item;
    let mut buf = [0u8; 20];
    for _ in 0..count {
        if dir > 0 {
            if cand + 1 < count {
                cand += 1;
            } else {
                break;
            }
        } else if cand > 0 {
            cand -= 1;
        } else {
            break;
        }
        if !backend.param_row(cand, &mut buf).is_section {
            ctrl.selected_item = cand;
            break;
        }
    }
    if ctrl.selected_item < ctrl.scroll_offset {
        ctrl.scroll_offset = ctrl.selected_item;
    } else if ctrl.selected_item >= ctrl.scroll_offset + 4 {
        ctrl.scroll_offset = ctrl.selected_item - 3;
    }
}

/// Draw a compact 28×20 monochrome wireframe aircraft/RX orientation icon at `(ox, oy)`
/// replacing EdgeTX's color `.bmp`/`.png` SD assets.
fn draw_pose_wireframe(lcd: &mut St7567, ox: i32, oy: i32, pose: CalibPose) {
    // Outer reference frame
    lcd.draw_rect(ox, oy, 28, 20, true);
    let cx = ox + 14;
    let cy = oy + 10;
    match pose {
        CalibPose::LabelUp => {
            // Flat RX box with solid top label bar & upward arrow
            lcd.draw_rect(ox + 5, cy + 1, 18, 5, true);
            lcd.draw_hline(ox + 6, cy + 2, 16, true);
            lcd.draw_vline(cx, oy + 3, 7, true);
            lcd.set_pixel(cx - 2, oy + 5, true);
            lcd.set_pixel(cx - 1, oy + 4, true);
            lcd.set_pixel(cx + 1, oy + 4, true);
            lcd.set_pixel(cx + 2, oy + 5, true);
        }
        CalibPose::LabelDown => {
            // Flat RX box with downward arrow (inverted)
            lcd.draw_rect(ox + 5, oy + 4, 18, 5, true);
            lcd.draw_hline(ox + 6, oy + 7, 16, true);
            lcd.draw_vline(cx, oy + 10, 7, true);
            lcd.set_pixel(cx - 2, oy + 14, true);
            lcd.set_pixel(cx - 1, oy + 15, true);
            lcd.set_pixel(cx + 1, oy + 15, true);
            lcd.set_pixel(cx + 2, oy + 14, true);
        }
        CalibPose::LeftDown => {
            // 90° left bank: vertical wing line + fuselage dot + 'L' marker
            lcd.draw_vline(ox + 9, oy + 3, 14, true);
            lcd.fill_rect(ox + 7, cy - 2, 5, 5, true);
            lcd.draw_str_4x6(ox + 16, oy + 7, "L", false);
        }
        CalibPose::RightDown => {
            // 90° right bank: vertical wing line + fuselage dot + 'R' marker
            lcd.draw_vline(ox + 18, oy + 3, 14, true);
            lcd.fill_rect(ox + 16, cy - 2, 5, 5, true);
            lcd.draw_str_4x6(ox + 6, oy + 7, "R", false);
        }
        CalibPose::NoseUp => {
            // Vertical fuselage nose pointing UP + wings horizontal near bottom
            lcd.draw_vline(cx, oy + 3, 14, true);
            lcd.draw_hline(ox + 7, oy + 13, 15, true);
            lcd.set_pixel(cx - 2, oy + 5, true);
            lcd.set_pixel(cx - 1, oy + 4, true);
            lcd.set_pixel(cx + 1, oy + 4, true);
            lcd.set_pixel(cx + 2, oy + 5, true);
        }
        CalibPose::NoseDown => {
            // Vertical fuselage nose pointing DOWN + wings horizontal near top
            lcd.draw_vline(cx, oy + 3, 14, true);
            lcd.draw_hline(ox + 7, oy + 6, 15, true);
            lcd.set_pixel(cx - 2, oy + 14, true);
            lcd.set_pixel(cx - 1, oy + 15, true);
            lcd.set_pixel(cx + 1, oy + 15, true);
            lcd.set_pixel(cx + 2, oy + 14, true);
        }
    }
}

fn exit_rx_config(ctrl: &mut MenuController, buzzer: &mut Buzzer) {
    rx_config::close_tool();
    ctrl.editing = false;
    ctrl.state = MenuState::RxSetup;
    ctrl.selected_item = ctrl.sub_idx;
    ctrl.scroll_offset = ctrl.sub_idx.saturating_sub(3);
    ctrl.waiting_release = true;
    buzzer.click();
}

#[inline(never)]
pub fn update(
    ctrl: &mut MenuController,
    lcd: &mut St7567,
    keys: &NavKeys,
    storage: &mut crate::storage::RadioStorage,
    now_ms: u32,
    buzzer: &mut Buzzer,
) {
    let _ = storage;
    rx_config::tick_active_tool(now_ms);

    let mut request_close = false;
    let handled = rx_config::with_active_backend(|backend| {
        // Determine current view mode before processing keys
        enum ModeKind {
            Status(bool),
            ParamList(usize),
            DirectKey,
        }
        let mode_kind = match backend.view() {
            RxConfigView::Status { can_retry, .. } => ModeKind::Status(can_retry),
            RxConfigView::ParamList { count, .. } => ModeKind::ParamList(count),
            RxConfigView::TextGrid { .. } | RxConfigView::CalibWizard { .. } => ModeKind::DirectKey,
        };

        // 1. Key Handling
        match mode_kind {
            ModeKind::Status(can_retry) => {
                if keys.cancel {
                    request_close = true;
                    return;
                }
                if keys.ok && can_retry {
                    let _ = backend.param_activate(0, now_ms);
                    buzzer.click();
                }
            }
            ModeKind::ParamList(count) => {
                if ctrl.selected_item >= count && count > 0 {
                    ctrl.selected_item = count - 1;
                }
                if !ctrl.editing {
                    if keys.cancel {
                        if !backend.handle_key(RxKey::Cancel, now_ms) {
                            request_close = true;
                            return;
                        }
                        buzzer.click();
                    } else if keys.up {
                        let prev = ctrl.selected_item;
                        step_selectable_row(ctrl, backend, count, -1);
                        if ctrl.selected_item != prev {
                            buzzer.play_tone(1800, 15);
                        }
                    } else if keys.down {
                        let prev = ctrl.selected_item;
                        step_selectable_row(ctrl, backend, count, 1);
                        if ctrl.selected_item != prev {
                            buzzer.play_tone(1800, 15);
                        }
                    } else if keys.ok && count > 0 {
                        match backend.param_activate(ctrl.selected_item, now_ms) {
                            ParamAction::EnterEdit => {
                                ctrl.editing = true;
                            }
                            ParamAction::Handled => {
                                backend.param_commit(ctrl.selected_item, now_ms);
                            }
                        }
                        buzzer.click();
                    }
                } else if keys.up {
                    backend.param_step(ctrl.selected_item, 1, now_ms);
                    buzzer.play_tone(2200, 20);
                } else if keys.down {
                    backend.param_step(ctrl.selected_item, -1, now_ms);
                    buzzer.play_tone(2200, 20);
                } else if keys.ok || keys.cancel {
                    ctrl.editing = false;
                    backend.param_commit(ctrl.selected_item, now_ms);
                    buzzer.click();
                }
            }
            ModeKind::DirectKey => {
                let mut sent = false;
                let mut consumed_cancel = true;
                if keys.cancel {
                    consumed_cancel = backend.handle_key(RxKey::Cancel, now_ms);
                    sent = true;
                } else if keys.ok {
                    let _ = backend.handle_key(RxKey::Ok, now_ms);
                    sent = true;
                } else if keys.up {
                    let _ = backend.handle_key(RxKey::Up, now_ms);
                    sent = true;
                } else if keys.down {
                    let _ = backend.handle_key(RxKey::Down, now_ms);
                    sent = true;
                }
                if sent {
                    buzzer.click();
                }
                if !consumed_cancel {
                    request_close = true;
                    return;
                }
            }
        }

        // 2. Render Active View
        match backend.view() {
            RxConfigView::Status {
                title,
                headline,
                detail,
                can_retry,
            } => {
                widgets::draw_header(lcd, title);
                lcd.draw_str_6x10(4, 19, headline, false);
                lcd.draw_str_4x6(4, 34, detail, false);
                widgets::draw_footer(
                    lcd,
                    if can_retry {
                        "[OK] Retry   [ESC] Back"
                    } else {
                        "Please wait... [ESC] Back"
                    },
                );
            }
            RxConfigView::ParamList { title, count } => {
                widgets::draw_header(lcd, title);
                for slot in 0..4 {
                    let idx = ctrl.scroll_offset + slot;
                    if idx >= count {
                        break;
                    }
                    let mut vbuf = [0u8; 20];
                    let row = backend.param_row(idx, &mut vbuf);
                    let is_sel = idx == ctrl.selected_item;
                    if row.is_section {
                        widgets::draw_list_row_right(lcd, slot, false, row.label, None);
                    } else if ctrl.editing && is_sel {
                        let mut bbuf = [b' '; 22];
                        let vb = row.value.as_bytes();
                        let n = vb.len().min(20);
                        bbuf[0] = b'[';
                        bbuf[1..1 + n].copy_from_slice(&vb[..n]);
                        bbuf[1 + n] = b']';
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            true,
                            row.label,
                            Some(ascii_as_str(&bbuf[..n + 2])),
                        );
                    } else {
                        let right = if row.value.is_empty() {
                            None
                        } else {
                            Some(row.value)
                        };
                        widgets::draw_list_row_right(lcd, slot, is_sel, row.label, right);
                    }
                }
                if count > 4 {
                    widgets::draw_scrollbar(lcd, ctrl.selected_item, count, 14, 36);
                }
                widgets::draw_footer(
                    lcd,
                    if ctrl.editing {
                        "[OK] Save    [UP/DN] Edit"
                    } else {
                        "[OK] Select  [ESC] Back"
                    },
                );
            }
            RxConfigView::TextGrid {
                title,
                cells,
                footer,
            } => {
                // Compact 8px header + 8 rows x 6px (y = 8..56) + 8px footer fits 128x64 cleanly!
                let lcd_w = crate::board::ActiveBoard::DISPLAY_WIDTH as u32;
                lcd.fill_rect(0, 0, lcd_w, 8, true);
                lcd.draw_str_4x6(2, 1, title, true);
                for (r, row_cells) in cells.iter().enumerate() {
                    let y = 8 + (r as i32) * 6;
                    for (c, &raw_ch) in row_cells.iter().enumerate() {
                        let inv = (raw_ch & 0x80) != 0;
                        let ch_b = [raw_ch & 0x7F];
                        let x = 1 + (c as i32) * 6;
                        if inv {
                            lcd.fill_rect(x - 1, y, 6, 6, true);
                        }
                        if ch_b[0] > b' ' {
                            lcd.draw_str_4x6(x, y, ascii_as_str(&ch_b), inv);
                        }
                    }
                }
                widgets::draw_footer(lcd, footer);
            }
            RxConfigView::CalibWizard {
                title,
                step,
                pose,
                xyz_pct,
                target_pct,
                has_live_xyz,
                busy,
            } => {
                widgets::draw_header(lcd, title);
                if step >= 6 {
                    lcd.draw_str_6x10(10, 22, "CALIBRATION OK!", false);
                    lcd.draw_str_4x6(10, 37, "All 6 orientations saved", false);
                    widgets::draw_footer(lcd, "[OK/ESC] Done");
                } else {
                    lcd.draw_str_4x6(2, 13, pose.instruction(), false);
                    draw_pose_wireframe(lcd, 3, 22, pose);
                    if has_live_xyz {
                        const AXES: [&str; 3] = ["X:", "Y:", "Z:"];
                        for a in 0..3 {
                            let y = 22 + (a as i32) * 7;
                            lcd.draw_str_4x6(36, y, AXES[a], false);
                            let mut nbuf = [0u8; 10];
                            let s = format_fixed(
                                xyz_pct[a] as i32,
                                0,
                                3,
                                false,
                                SignMode::Pad,
                                "%",
                                &mut nbuf,
                            );
                            lcd.draw_str_4x6(46, y, s, false);
                            let aligned = (xyz_pct[a] - target_pct[a]).abs() <= 15;
                            lcd.draw_str_4x6(90, y, if aligned { "OK" } else { ".." }, false);
                        }
                    } else {
                        lcd.draw_str_4x6(36, 25, "Place RX steady in", false);
                        lcd.draw_str_4x6(36, 34, "shown orientation", false);
                    }
                    widgets::draw_footer(
                        lcd,
                        if busy {
                            "Capturing...  [ESC] Abort"
                        } else {
                            "[OK] Capture  [ESC] Back"
                        },
                    );
                }
            }
        }
    });

    #[cfg(feature = "rx-cfg-futaba-sbus2")]
    if let Some(slots) = crate::rx_config::futaba_sbus2::take_pending_model_save() {
        storage.active_model.futaba_sbus2_slots = slots;
        let _ = crate::storage::save_active_model(storage);
    }

    if handled.is_none() || request_close {
        exit_rx_config(ctrl, buzzer);
    }
}
