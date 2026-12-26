//! Model selection and configuration screens.

use crate::board::BoardProfile;
use crate::buzzer::Buzzer;
use crate::display::St7567;
use crate::menu::format::{ascii_as_str, next_ascii, prev_ascii};
use crate::menu::widgets;
use crate::menu::{MenuController, MenuState, NavKeys};
use crate::rf;
use crate::storage::{self, ModelConfig, RadioStorage, NUM_MODELS};
use crate::trim::TrimController;
use crate::ui::format::{format_timer, write_dec2};

#[inline(never)]
pub fn update_select(
    ctrl: &mut MenuController,
    lcd: &mut St7567,
    keys: &NavKeys,
    storage: &mut RadioStorage,
    trims: &mut TrimController,
    buzzer: &mut Buzzer,
) {
    if keys.cancel {
        ctrl.return_to_main_menu();
        buzzer.click();
        return;
    }

    widgets::navigate_4slot_list(
        &mut ctrl.selected_item,
        &mut ctrl.scroll_offset,
        NUM_MODELS,
        keys.up,
        keys.down,
        buzzer,
    );

    if keys.ok {
        // Save active trims into current model before switching
        storage.active_model.trims = [
            trims.values.roll,
            trims.values.pitch,
            trims.values.throttle,
            trims.values.yaw,
        ];
        storage::save_active_model(storage);

        // Switch active model
        let new_idx = ctrl.selected_item;
        storage.radio.active_model = new_idx as u8;
        storage::save_radio_config(storage);

        // Load new model into active cache
        storage::load_active_model(storage);

        // Load new model's trims
        trims.values.roll = storage.active_model.trims[0];
        trims.values.pitch = storage.active_model.trims[1];
        trims.values.throttle = storage.active_model.trims[2];
        trims.values.yaw = storage.active_model.trims[3];

        // Update RF driver receiver ID, 1-way mode, RF power, and receiver settings
        rf::set_one_way(storage.active_model.afhds2a_one_way != 0);
        rf::set_rx_id(storage.active_model.rx_id);
        rf::set_rf_power(storage.active_model.rf_power);
        rf::set_rx_settings(
            storage.active_model.servo_rate_hz,
            storage.active_model.rx_out_mode,
            storage.active_model.rx_serial_proto,
        );

        buzzer.play_tone_pattern(2400, 60, 40, 2);
        ctrl.waiting_release = true;
    }

    // Render Header
    widgets::draw_header(lcd, "SELECT MODEL (1-20)");

    for slot in 0..4 {
        let idx = ctrl.scroll_offset + slot;
        if idx >= NUM_MODELS {
            break;
        }
        let is_cursor = idx == ctrl.selected_item;
        let is_active = idx == (storage.radio.active_model as usize);

        let mut line_buf = [b' '; 18];
        line_buf[0] = b'M';
        write_dec2((idx + 1) as u8, &mut line_buf[1..3]);
        line_buf[3] = b':';
        if is_active {
            line_buf[4..14].copy_from_slice(&storage.active_model.name);
        } else if let Some(peeked) = storage::peek_model_name(idx) {
            line_buf[4..14].copy_from_slice(&peeked);
        } else {
            let default_name = ModelConfig::default_for_index(idx).name;
            line_buf[4..14].copy_from_slice(&default_name);
        }
        if is_active {
            line_buf[15..18].copy_from_slice(b"[*]");
        }
        let line_str = ascii_as_str(&line_buf);

        widgets::draw_list_row(lcd, slot, is_cursor, line_str, None, 0);
    }

    widgets::draw_footer(lcd, "[OK] Load     [ESC] Back");
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum SetupItem {
    Name,
    Type,
    ArmSw,
    Timers,
    Copy,
    Protocol,
    Telemetry,
    Vario,
    #[cfg(any(feature = "sd-logging", test))]
    SdLog,
    #[cfg(any(feature = "sd-logging", test))]
    SdBackup,
    #[cfg(any(feature = "soaring", test))]
    Soaring,
        LogicalSwitches,
    Reset,
}

const SETUP_ITEMS: &[SetupItem] = &[
    SetupItem::Name,
    SetupItem::Type,
    SetupItem::ArmSw,
    SetupItem::Timers,
    SetupItem::Copy,
    SetupItem::Protocol,
    SetupItem::Telemetry,
    SetupItem::Vario,
    #[cfg(any(feature = "sd-logging", test))]
    SetupItem::SdLog,
    #[cfg(any(feature = "sd-logging", test))]
    SetupItem::SdBackup,
    #[cfg(any(feature = "soaring", test))]
    SetupItem::Soaring,
        SetupItem::LogicalSwitches,
    SetupItem::Reset,
];

fn edit_switch_mode(
    val: &mut u8,
    keys: &NavKeys,
    storage: &RadioStorage,
    buzzer: &mut Buzzer,
) -> bool {
    if let Some(sw) = keys.sw_change {
        if sw > 0 && storage.is_switch_cond_available(sw) {
            *val = sw + 1;
            buzzer.chime_armed();
        }
    } else if keys.up {
        let cur = *val;
        let mut cand = (cur + 1) % 46;
        while cand != cur {
            if cand <= 1 || storage.is_switch_cond_available(cand - 1) {
                break;
            }
            cand = (cand + 1) % 46;
        }
        *val = cand;
        buzzer.play_tone(2200, 20);
    } else if keys.down {
        let cur = *val;
        let mut cand = if cur == 0 { 45 } else { cur - 1 };
        while cand != cur {
            if cand <= 1 || storage.is_switch_cond_available(cand - 1) {
                break;
            }
            cand = if cand == 0 { 45 } else { cand - 1 };
        }
        *val = cand;
        buzzer.play_tone(2200, 20);
    }
    keys.ok || keys.cancel
}

fn switch_mode_label(val: u8, one_label: &'static str) -> &'static str {
    match val {
        0 => "OFF",
        1 => one_label,
        s if (s as usize) <= crate::ui::format::SWITCH_COND_NAMES.len() => {
            crate::ui::format::SWITCH_COND_NAMES[(s - 1) as usize]
        }
        _ => "OFF",
    }
}

fn render_setup_row(
    lcd: &mut St7567,
    slot: usize,
    item: SetupItem,
    is_sel: bool,
    is_edit: bool,
    sub_idx: usize,
    storage: &RadioStorage,
) {
    let inverted = is_sel || is_edit;
    let y = 14 + (slot as i32 * 9);
    match item {
        SetupItem::Name => {
            widgets::draw_list_row(
                lcd,
                slot,
                inverted,
                "Name:",
                Some(ascii_as_str(&storage.active_model.name)),
                40,
            );
            if is_edit {
                let char_x = 40 + (sub_idx as i32 * 6);
                lcd.fill_rect(char_x - 1, y, 8, 9, true);
                let single_char = [storage.active_model.name[sub_idx]];
                lcd.draw_str_6x10(char_x, y, ascii_as_str(&single_char), true);
            }
        }
        SetupItem::Type => {
            widgets::draw_list_row(
                lcd,
                slot,
                inverted,
                "Type:",
                Some(storage.active_model.model_type().as_str()),
                40,
            );
        }
        SetupItem::ArmSw => {
            let arm_idx = (storage.active_model.arm_switch as usize)
                .min(crate::ui::format::SWITCH_COND_NAMES.len() - 1);
            let arm_str = if arm_idx == 0 {
                "NONE"
            } else {
                crate::ui::format::SWITCH_COND_NAMES[arm_idx]
            };
            widgets::draw_list_row(lcd, slot, inverted, "Arm Sw:", Some(arm_str), 52);
        }
        SetupItem::Timers => {
            widgets::draw_list_row(lcd, slot, inverted, "Timers: [SETUP]", None, 0);
        }
        SetupItem::Copy => {
            if is_edit {
                let mut cp_buf = *b"Copy -> M00";
                write_dec2((sub_idx + 1) as u8, &mut cp_buf[9..11]);
                widgets::draw_list_row(lcd, slot, inverted, ascii_as_str(&cp_buf), None, 0);
            } else {
                widgets::draw_list_row(lcd, slot, inverted, "Copy: [OK Duplicate]", None, 0);
            }
        }
        SetupItem::Protocol => {
            let proto =
                crate::board::ActiveBoard::resolve_protocol(storage.active_model.rf_protocol);
            widgets::draw_list_row(lcd, slot, inverted, "Protocol:", Some(proto.name()), 64);
        }
        SetupItem::Telemetry => {
            widgets::draw_list_row(lcd, slot, inverted, "Telemetry: [SETUP]", None, 0);
        }
        SetupItem::Vario => {
            widgets::draw_list_row(lcd, slot, inverted, "Vario: [SETUP]", None, 0);
        }
        #[cfg(any(feature = "sd-logging", test))]
        SetupItem::SdLog => {
            let log_str = switch_mode_label(storage.active_model.sd_log_mode, "ARMED");
            widgets::draw_list_row(lcd, slot, inverted, "SD Log:", Some(log_str), 52);
        }
        #[cfg(any(feature = "sd-logging", test))]
        SetupItem::SdBackup => {
            widgets::draw_list_row(lcd, slot, inverted, "SD Backup: [EXP/IMP]", None, 0);
        }
        #[cfg(any(feature = "soaring", test))]
        SetupItem::Soaring => {
            widgets::draw_list_row(
                lcd,
                slot,
                inverted,
                "Soaring:",
                Some(storage.active_model.soaring.discipline_enum().as_str()),
                64,
            );
        }
                SetupItem::LogicalSwitches => {
            widgets::draw_list_row(lcd, slot, inverted, "Logic Sw: [L1..L8]", None, 0);
        }
        SetupItem::Reset => {
            widgets::draw_list_row(lcd, slot, inverted, "Reset: [OK Defaults]", None, 0);
        }
    }
}

#[inline(never)]
pub fn update_setup(
    ctrl: &mut MenuController,
    lcd: &mut St7567,
    keys: &NavKeys,
    storage: &mut RadioStorage,
    buzzer: &mut Buzzer,
) {
    let active_idx = storage.radio.active_model as usize;
    let field_count = SETUP_ITEMS.len();
    let cur_item = SETUP_ITEMS[ctrl.selected_item.min(field_count - 1)];

    if !ctrl.editing {
        if keys.cancel {
            storage::save_active_model(storage);
            ctrl.return_to_main_menu();
            buzzer.click();
            return;
        }

        widgets::navigate_4slot_list(
            &mut ctrl.selected_item,
            &mut ctrl.scroll_offset,
            field_count,
            keys.up,
            keys.down || keys.bind,
            buzzer,
        );

        if keys.ok {
            match cur_item {
                SetupItem::Name => {
                    ctrl.editing = true;
                    ctrl.sub_idx = 0;
                    buzzer.click();
                }
                SetupItem::Type => {
                    let next_type = storage.active_model.model_type().next();
                    storage.active_model.set_model_type(next_type);
                    storage::save_active_model(storage);
                    buzzer.click();
                }
                SetupItem::ArmSw => {
                    // Arm switch edit
                    ctrl.editing = true;
                    buzzer.click();
                }
                SetupItem::Timers => {
                    // Open Timers (1..4) submenu
                    ctrl.state = MenuState::TimerSetup;
                    ctrl.selected_item = 0;
                    ctrl.scroll_offset = 0;
                    ctrl.sub_idx = 0; // Timer 1..4 selector (0 = Timer 1)
                    buzzer.click();
                }
                SetupItem::Copy => {
                    // Model duplicate/copy edit
                    ctrl.editing = true;
                    ctrl.sub_idx = (active_idx + 1) % NUM_MODELS;
                    buzzer.click();
                }
                SetupItem::Protocol => {
                    // Open Protocol Setup submenu (RxSetup)
                    ctrl.state = MenuState::RxSetup;
                    ctrl.selected_item = 0;
                    ctrl.scroll_offset = 0;
                    buzzer.click();
                }
                SetupItem::Telemetry => {
                    // Open Telemetry Setup submenu
                    ctrl.state = MenuState::TelemSetup;
                    ctrl.selected_item = 0;
                    ctrl.scroll_offset = 0;
                    buzzer.click();
                }
                SetupItem::Vario => {
                    // Open Vario Setup submenu
                    ctrl.state = MenuState::VarioSetup;
                    ctrl.selected_item = 0;
                    ctrl.scroll_offset = 0;
                    buzzer.click();
                }
                #[cfg(any(feature = "sd-logging", test))]
                SetupItem::SdLog => {
                    ctrl.editing = true;
                    buzzer.click();
                }
                #[cfg(any(feature = "sd-logging", test))]
                SetupItem::SdBackup => {
                    ctrl.state = MenuState::ModelSdBackup;
                    ctrl.selected_item = 0;
                    ctrl.scroll_offset = 0;
                    ctrl.sub_idx = 0;
                    ctrl.page_idx = 0;
                    ctrl.editing = false;
                    sd_backup_ui::reset_status();
                    buzzer.click();
                }
                #[cfg(any(feature = "soaring", test))]
                SetupItem::Soaring => {
                    // Open Soaring / F5J Setup submenu
                    ctrl.state = MenuState::SoaringSetup;
                    ctrl.selected_item = 0;
                    ctrl.scroll_offset = 0;
                    buzzer.click();
                }
                                SetupItem::LogicalSwitches => {
                    // Open Logical Switches (L1..L8) submenu
                    ctrl.state = MenuState::LogicalSwitches;
                    ctrl.selected_item = 0;
                    ctrl.scroll_offset = 0;
                    ctrl.sub_idx = 0;
                    buzzer.click();
                }
                SetupItem::Reset => {
                    storage.active_model = ModelConfig::default_for_index(active_idx);
                    storage::save_active_model(storage);
                    buzzer.play_tone_pattern(2200, 80, 50, 2);
                    ctrl.waiting_release = true;
                }
            }
        }
    } else {
        match cur_item {
            SetupItem::Name => {
                // Name editing mode
                if keys.cancel {
                    ctrl.editing = false;
                    storage::save_active_model(storage);
                    buzzer.click();
                } else if keys.bind {
                    ctrl.sub_idx = (ctrl.sub_idx + 1) % 10;
                    buzzer.click();
                } else if keys.ok {
                    if ctrl.sub_idx + 1 < 10 {
                        ctrl.sub_idx += 1;
                        buzzer.click();
                    } else {
                        ctrl.editing = false;
                        ctrl.selected_item = 1;
                        storage::save_active_model(storage);
                        buzzer.play_tone(2600, 40);
                    }
                } else if keys.up {
                    let c = storage.active_model.name[ctrl.sub_idx];
                    storage.active_model.name[ctrl.sub_idx] = next_ascii(c);
                    buzzer.play_tone(2200, 20);
                } else if keys.down {
                    let c = storage.active_model.name[ctrl.sub_idx];
                    storage.active_model.name[ctrl.sub_idx] = prev_ascii(c);
                    buzzer.play_tone(2200, 20);
                }
            }
            SetupItem::ArmSw => {
                // Arm switch editing mode (with switch auto-detection)
                if let Some(sw) = keys.sw_change {
                    if storage.is_arm_switch_available(sw) {
                        storage.active_model.arm_switch = sw;
                        buzzer.chime_armed();
                    }
                } else if keys.up {
                    storage.active_model.arm_switch =
                        storage.next_available_arm_switch(storage.active_model.arm_switch);
                    buzzer.play_tone(2200, 20);
                } else if keys.down {
                    storage.active_model.arm_switch =
                        storage.prev_available_arm_switch(storage.active_model.arm_switch);
                    buzzer.play_tone(2200, 20);
                }
                if keys.ok || keys.cancel {
                    ctrl.editing = false;
                    storage::save_active_model(storage);
                    buzzer.click();
                }
            }
            SetupItem::Copy => {
                // Model duplicate target selection
                if keys.up {
                    ctrl.sub_idx = (ctrl.sub_idx + 1) % NUM_MODELS;
                    buzzer.play_tone(2200, 20);
                } else if keys.down {
                    ctrl.sub_idx = if ctrl.sub_idx == 0 {
                        NUM_MODELS - 1
                    } else {
                        ctrl.sub_idx - 1
                    };
                    buzzer.play_tone(2200, 20);
                }
                if keys.cancel {
                    ctrl.editing = false;
                    buzzer.click();
                } else if keys.ok {
                    let dst = ctrl.sub_idx.min(NUM_MODELS - 1);
                    storage::save_model_to_slot(dst, &storage.active_model);
                    buzzer.play_tone_pattern(2400, 60, 40, 2);
                    ctrl.editing = false;
                }
            }
            #[cfg(any(feature = "sd-logging", test))]
            SetupItem::SdLog => {
                let mut val = storage.active_model.sd_log_mode;
                let done = edit_switch_mode(&mut val, keys, storage, buzzer);
                storage.active_model.sd_log_mode = val;
                if done {
                    ctrl.editing = false;
                    storage::save_active_model(storage);
                    buzzer.click();
                }
            }
            _ => {
                ctrl.editing = false;
            }
        }
    }

    widgets::draw_header(lcd, "MODEL SETUP");

    for slot in 0..4 {
        let idx = ctrl.scroll_offset + slot;
        if idx >= field_count {
            break;
        }
        let is_sel = !ctrl.editing && idx == ctrl.selected_item;
        let is_edit = ctrl.editing && idx == ctrl.selected_item;
        render_setup_row(
            lcd,
            slot,
            SETUP_ITEMS[idx],
            is_sel,
            is_edit,
            ctrl.sub_idx,
            storage,
        );
    }

    if ctrl.editing {
        if cur_item == SetupItem::Name {
            widgets::draw_footer(lcd, "[OK] Next Char [ESC] Done");
        } else if cur_item == SetupItem::Copy {
            widgets::draw_footer(lcd, "[OK] Duplicate [ESC] Cancel");
        } else {
            widgets::draw_footer(lcd, "[OK] Done   [UP/DN] Value");
        }
    } else {
        widgets::draw_footer(lcd, "[OK] Select    [ESC] Back");
    }
}

#[inline(never)]
pub fn update_vario_setup(
    ctrl: &mut MenuController,
    lcd: &mut St7567,
    keys: &NavKeys,
    storage: &mut RadioStorage,
    buzzer: &mut Buzzer,
) {
    const FIELD_COUNT: usize = 5;

    if !ctrl.editing {
        if keys.cancel {
            ctrl.state = MenuState::ModelSetup;
            ctrl.selected_item = 7;
            ctrl.scroll_offset = 4;
            buzzer.click();
            return;
        }

        widgets::navigate_4slot_list(
            &mut ctrl.selected_item,
            &mut ctrl.scroll_offset,
            FIELD_COUNT,
            keys.up,
            keys.down || keys.bind,
            buzzer,
        );

        if keys.ok {
            match ctrl.selected_item {
                0 => {
                    // Edit activation switch
                    ctrl.editing = true;
                    buzzer.click();
                }
                1 => {
                    // Climb deadband: cycle 1..10 (0.1..1.0 m/s)
                    let cur = storage.active_model.vario_climb_deadband;
                    storage.active_model.vario_climb_deadband = if cur >= 10 { 1 } else { cur + 1 };
                    storage::save_active_model(storage);
                    buzzer.click();
                }
                2 => {
                    // Sink deadband: cycle 1..20 (0.1..2.0 m/s)
                    let cur = storage.active_model.vario_sink_deadband;
                    storage.active_model.vario_sink_deadband = if cur >= 20 { 2 } else { cur + 2 };
                    storage::save_active_model(storage);
                    buzzer.click();
                }
                3 => {
                    // Sink mode: cycle Pulse(1) -> Continuous(2) -> Mute(0)
                    let cur = storage.active_model.vario_sink_mode;
                    storage.active_model.vario_sink_mode = (cur + 1) % 3;
                    storage::save_active_model(storage);
                    buzzer.click();
                }
                4 => {
                    // Motor mute toggle
                    storage.active_model.vario_motor_mute =
                        if storage.active_model.vario_motor_mute == 0 {
                            1
                        } else {
                            0
                        };
                    storage::save_active_model(storage);
                    buzzer.click();
                }
                _ => {}
            }
        }
    } else {
        let mut val = storage.active_model.vario_switch;
        let done = edit_switch_mode(&mut val, keys, storage, buzzer);
        storage.active_model.vario_switch = val;
        if done {
            ctrl.editing = false;
            storage::save_active_model(storage);
            buzzer.click();
        }
    }

    widgets::draw_header(lcd, "VARIO SETUP");

    for slot in 0..4 {
        let idx = ctrl.scroll_offset + slot;
        if idx >= FIELD_COUNT {
            break;
        }

        match idx {
            0 => {
                let sw_str = switch_mode_label(storage.active_model.vario_switch, "ON");
                let is_sel = idx == ctrl.selected_item;
                if ctrl.editing && is_sel {
                    let mut buf = [0u8; 16];
                    buf[0] = b'[';
                    let len = sw_str.len().min(14);
                    buf[1..1 + len].copy_from_slice(&sw_str.as_bytes()[..len]);
                    buf[1 + len] = b']';
                    widgets::draw_list_row_right(
                        lcd,
                        slot,
                        is_sel,
                        "Switch:",
                        Some(ascii_as_str(&buf[..2 + len])),
                    );
                } else {
                    widgets::draw_list_row_right(lcd, slot, is_sel, "Switch:", Some(sw_str));
                }
            }
            1 => {
                let climb_val = storage.active_model.vario_climb_deadband;
                let mut buf = *b"+0.0m/s";
                buf[1] = b'0' + (climb_val / 10);
                buf[3] = b'0' + (climb_val % 10);
                let s = ascii_as_str(&buf);
                let is_sel = idx == ctrl.selected_item;
                widgets::draw_list_row_right(lcd, slot, is_sel, "Climb Dead:", Some(s));
            }
            2 => {
                let sink_val = storage.active_model.vario_sink_deadband;
                let mut buf = *b"-0.0m/s";
                buf[1] = b'0' + (sink_val / 10);
                buf[3] = b'0' + (sink_val % 10);
                let s = ascii_as_str(&buf);
                let is_sel = idx == ctrl.selected_item;
                widgets::draw_list_row_right(lcd, slot, is_sel, "Sink Dead:", Some(s));
            }
            3 => {
                let mode_str = match storage.active_model.vario_sink_mode {
                    0 => "MUTE",
                    1 => "PULSE",
                    _ => "DRONE",
                };
                let is_sel = idx == ctrl.selected_item;
                widgets::draw_list_row_right(lcd, slot, is_sel, "Sink Mode:", Some(mode_str));
            }
            4 => {
                let mute_str = if storage.active_model.vario_motor_mute != 0 {
                    "ENABLED"
                } else {
                    "DISABLED"
                };
                let is_sel = idx == ctrl.selected_item;
                widgets::draw_list_row_right(lcd, slot, is_sel, "Motor Mute:", Some(mute_str));
            }
            _ => {}
        }
    }

    if ctrl.editing {
        widgets::draw_footer(lcd, "[OK] Done   [UP/DN] Switch");
    } else {
        widgets::draw_footer(lcd, "[OK] Edit/Cycle    [ESC] Back");
    }
}

/// Interactive 4-Timer Configuration Screen.
///
/// Features:
/// - Timer Select: T1, T2, T3, T4
/// - Target duration: 00:00 (Count-Up) .. 60:00 (Countdown) in 30s steps
/// - Mode: Level (Run while active) vs Latch (Start/Stop switches)
/// - Start Sw: OFF, THs, THt, ALWAYS, SA^..SWMv (with live switch flick detection)
/// - Stop Sw: NONE, SA^..SWMv (with live switch flick detection)
/// - Reset Sw: NONE, SA^..SWMv (with live switch flick detection)
/// - Beeps: ON / OFF
/// - [Reset Timer] action
#[inline(never)]
pub fn update_timer_setup(
    ctrl: &mut MenuController,
    lcd: &mut St7567,
    keys: &NavKeys,
    storage: &mut RadioStorage,
    buzzer: &mut Buzzer,
) {
    const FIELD_COUNT: usize = 8;
    let timer_idx = ctrl.sub_idx.min(3);
    let mut cfg = storage.active_model.timer_config(timer_idx);

    if keys.cancel {
        if ctrl.editing {
            ctrl.editing = false;
            storage.active_model.set_timer_config(timer_idx, cfg);
            storage::save_active_model(storage);
            buzzer.click();
        } else {
            ctrl.state = MenuState::ModelSetup;
            ctrl.selected_item = 3;
            ctrl.scroll_offset = 0;
            storage::save_active_model(storage);
            buzzer.click();
            return;
        }
    }

    if !ctrl.editing {
        widgets::navigate_4slot_list(
            &mut ctrl.selected_item,
            &mut ctrl.scroll_offset,
            FIELD_COUNT,
            keys.up,
            keys.down,
            buzzer,
        );

        if keys.ok {
            match ctrl.selected_item {
                0 => {
                    // Timer Selector: cycle T1 -> T2 -> T3 -> T4 -> T1
                    ctrl.sub_idx = (ctrl.sub_idx + 1) % 4;
                    buzzer.click();
                }
                1 => {
                    // Target duration edit
                    ctrl.editing = true;
                    buzzer.click();
                }
                2 => {
                    // Toggle latch mode vs level mode
                    let is_latched = cfg.is_latch_mode();
                    cfg.set_latch_mode(!is_latched);
                    storage.active_model.set_timer_config(timer_idx, cfg);
                    storage::save_active_model(storage);
                    buzzer.click();
                }
                3 => {
                    // Start Switch edit
                    ctrl.editing = true;
                    buzzer.click();
                }
                4 => {
                    // Stop Switch edit
                    ctrl.editing = true;
                    buzzer.click();
                }
                5 => {
                    // Reset Switch edit
                    ctrl.editing = true;
                    buzzer.click();
                }
                6 => {
                    // Toggle audio beeps
                    let beeps = cfg.has_audio_beeps();
                    cfg.set_audio_beeps(!beeps);
                    storage.active_model.set_timer_config(timer_idx, cfg);
                    storage::save_active_model(storage);
                    buzzer.click();
                }
                7 => {
                    // Manual reset action
                    buzzer.play_tone(2400, 100);
                    ctrl.waiting_release = true;
                }
                _ => {}
            }
        }
    } else {
        match ctrl.selected_item {
            1 => {
                // Target duration edit in 10-sec increments
                if keys.up && cfg.secs <= 3590 {
                    cfg.secs += 10;
                    storage.active_model.set_timer_config(timer_idx, cfg);
                    buzzer.play_tone(2200, 20);
                } else if keys.down && cfg.secs >= 10 {
                    cfg.secs -= 10;
                    storage.active_model.set_timer_config(timer_idx, cfg);
                    buzzer.play_tone(2200, 20);
                }
                if keys.ok {
                    ctrl.editing = false;
                    storage::save_active_model(storage);
                    buzzer.click();
                }
            }
            3 => {
                // Start switch selection with switch flick detection (0..=3: Off/THs/THt/Always, 4..=47: SA^..!L8)
                if let Some(sw) = keys.sw_change {
                    if storage.is_switch_cond_available(sw) {
                        cfg.start_src = sw + 3;
                        storage.active_model.set_timer_config(timer_idx, cfg);
                        buzzer.play_tone(2400, 40);
                    }
                } else if keys.up {
                    let cur = cfg.start_src;
                    let mut cand = (cur + 1) % 48;
                    while cand != cur {
                        if cand <= 3 || storage.is_switch_cond_available(cand - 3) {
                            break;
                        }
                        cand = (cand + 1) % 48;
                    }
                    cfg.start_src = cand;
                    storage.active_model.set_timer_config(timer_idx, cfg);
                    buzzer.play_tone(2200, 20);
                } else if keys.down {
                    let cur = cfg.start_src;
                    let mut cand = if cur == 0 { 47 } else { cur - 1 };
                    while cand != cur {
                        if cand <= 3 || storage.is_switch_cond_available(cand - 3) {
                            break;
                        }
                        cand = if cand == 0 { 47 } else { cand - 1 };
                    }
                    cfg.start_src = cand;
                    storage.active_model.set_timer_config(timer_idx, cfg);
                    buzzer.play_tone(2200, 20);
                }
                if keys.ok {
                    ctrl.editing = false;
                    storage::save_active_model(storage);
                    buzzer.click();
                }
            }
            4 => {
                // Stop switch selection with switch flick detection (0: None, 1..=44: SA^..!L8)
                if let Some(sw) = keys.sw_change {
                    if storage.is_switch_cond_available(sw) {
                        cfg.stop_src = sw;
                        storage.active_model.set_timer_config(timer_idx, cfg);
                        buzzer.play_tone(2400, 40);
                    }
                } else if keys.up {
                    cfg.stop_src = storage.next_available_switch_cond(
                        cfg.stop_src,
                        crate::ui::format::SWITCH_COND_NAMES.len(),
                    );
                    storage.active_model.set_timer_config(timer_idx, cfg);
                    buzzer.play_tone(2200, 20);
                } else if keys.down {
                    cfg.stop_src = storage.prev_available_switch_cond(
                        cfg.stop_src,
                        crate::ui::format::SWITCH_COND_NAMES.len(),
                    );
                    storage.active_model.set_timer_config(timer_idx, cfg);
                    buzzer.play_tone(2200, 20);
                }
                if keys.ok {
                    ctrl.editing = false;
                    storage::save_active_model(storage);
                    buzzer.click();
                }
            }
            5 => {
                // Reset switch selection with switch flick detection (0: None, 1..=44: SA^..!L8)
                if let Some(sw) = keys.sw_change {
                    if storage.is_switch_cond_available(sw) {
                        cfg.reset_src = sw;
                        storage.active_model.set_timer_config(timer_idx, cfg);
                        buzzer.play_tone(2400, 40);
                    }
                } else if keys.up {
                    cfg.reset_src = storage.next_available_switch_cond(
                        cfg.reset_src,
                        crate::ui::format::SWITCH_COND_NAMES.len(),
                    );
                    storage.active_model.set_timer_config(timer_idx, cfg);
                    buzzer.play_tone(2200, 20);
                } else if keys.down {
                    cfg.reset_src = storage.prev_available_switch_cond(
                        cfg.reset_src,
                        crate::ui::format::SWITCH_COND_NAMES.len(),
                    );
                    storage.active_model.set_timer_config(timer_idx, cfg);
                    buzzer.play_tone(2200, 20);
                }
                if keys.ok {
                    ctrl.editing = false;
                    storage::save_active_model(storage);
                    buzzer.click();
                }
            }
            _ => {
                ctrl.editing = false;
            }
        }
    }

    let mut header_buf = *b"TIMER 1 SETUP   ";
    header_buf[6] = b'1' + timer_idx as u8;
    widgets::draw_header(lcd, ascii_as_str(&header_buf));

    for slot in 0..4 {
        let idx = ctrl.scroll_offset + slot;
        if idx >= FIELD_COUNT {
            break;
        }

        let is_sel = idx == ctrl.selected_item;
        match idx {
            0 => {
                let mut sel_buf = *b"TIMER 1";
                sel_buf[6] = b'1' + timer_idx as u8;
                widgets::draw_list_row_right(
                    lcd,
                    slot,
                    is_sel,
                    "Timer:",
                    Some(ascii_as_str(&sel_buf)),
                );
            }
            1 => {
                let mut t_buf = [0u8; 8];
                let t_str = if cfg.secs == 0 {
                    "00:00 (UP)"
                } else {
                    format_timer(cfg.secs, false, &mut t_buf)
                };
                widgets::draw_list_row_right(lcd, slot, is_sel, "Target:", Some(t_str));
            }
            2 => {
                let mode_str = if cfg.is_latch_mode() {
                    "LATCH"
                } else {
                    "LEVEL"
                };
                widgets::draw_list_row_right(lcd, slot, is_sel, "Mode:", Some(mode_str));
            }
            3 => {
                let trig_str = match cfg.start_src {
                    0 => "OFF",
                    1 => "THs (RUN)",
                    2 => "THt (LTCH)",
                    3 => "ALWAYS",
                    s if (4..=31).contains(&s) => {
                        crate::ui::format::SWITCH_COND_NAMES[(s - 3) as usize]
                    }
                    _ => "OFF",
                };
                widgets::draw_list_row_right(lcd, slot, is_sel, "Start:", Some(trig_str));
            }
            4 => {
                let stop_str = if cfg.stop_src == 0 {
                    "NONE"
                } else {
                    crate::ui::format::SWITCH_COND_NAMES[cfg.stop_src as usize]
                };
                widgets::draw_list_row_right(lcd, slot, is_sel, "Stop:", Some(stop_str));
            }
            5 => {
                let rst_str = if cfg.reset_src == 0 {
                    "NONE"
                } else {
                    crate::ui::format::SWITCH_COND_NAMES[cfg.reset_src as usize]
                };
                widgets::draw_list_row_right(lcd, slot, is_sel, "Reset:", Some(rst_str));
            }
            6 => {
                let beep_str = if cfg.has_audio_beeps() { "ON" } else { "OFF" };
                widgets::draw_list_row_right(lcd, slot, is_sel, "Beeps:", Some(beep_str));
            }
            7 => {
                widgets::draw_list_row_right(lcd, slot, is_sel, "Action:", Some("[Reset]"));
            }
            _ => {}
        }
    }

    if ctrl.editing {
        widgets::draw_footer(lcd, "[OK] Save   [UP/DN] Value");
    } else {
        widgets::draw_footer(lcd, "[OK] Edit/Cycle    [ESC] Back");
    }
}

#[cfg(any(feature = "sd-logging", test))]
mod sd_backup_ui {
    use super::*;
    use crate::backup;
    use crate::fat::ListedFile;

    const MAX_FILES: usize = 16;
    static mut SD_FILES: [ListedFile; MAX_FILES] = [ListedFile::EMPTY; MAX_FILES];
    static mut SD_FILE_COUNT: usize = 0;
    static mut STATUS_BUF: [u8; 24] = [0u8; 24];
    static mut STATUS_LEN: usize = 0;

    pub fn reset_status() {
        unsafe {
            STATUS_LEN = 0;
            SD_FILE_COUNT = 0;
        }
    }

    fn set_status(msg: &str) {
        unsafe {
            let bytes = msg.as_bytes();
            let n = bytes.len().min(STATUS_BUF.len());
            STATUS_BUF[..n].copy_from_slice(&bytes[..n]);
            STATUS_LEN = n;
        }
    }

    fn set_err_status(err: backup::BackupError) {
        let mut buf = [b' '; 24];
        buf[0..4].copy_from_slice(b"ERR:");
        let e = err.as_str().as_bytes();
        let n = e.len().min(19);
        buf[5..5 + n].copy_from_slice(&e[..n]);
        unsafe {
            STATUS_BUF[..5 + n].copy_from_slice(&buf[..5 + n]);
            STATUS_LEN = 5 + n;
        }
    }

    fn status_str() -> &'static str {
        unsafe {
            if STATUS_LEN == 0 {
                ""
            } else {
                core::str::from_utf8(&STATUS_BUF[..STATUS_LEN]).unwrap_or("")
            }
        }
    }

    #[inline(never)]
    pub fn update(
        ctrl: &mut MenuController,
        lcd: &mut St7567,
        keys: &NavKeys,
        storage: &mut RadioStorage,
        buzzer: &mut Buzzer,
    ) {
        let active_idx = (storage.radio.active_model as usize).min(NUM_MODELS - 1);

        if ctrl.editing {
            // File picker for /MODELS/*.FXM
            let count = unsafe { SD_FILE_COUNT };
            if keys.cancel || count == 0 {
                ctrl.editing = false;
                buzzer.click();
                return;
            }
            widgets::navigate_4slot_list(
                &mut ctrl.sub_idx,
                &mut ctrl.page_idx,
                count,
                keys.up,
                keys.down,
                buzzer,
            );
            if keys.ok {
                let file = unsafe { SD_FILES[ctrl.sub_idx.min(count - 1)] };
                match backup::import_model_from_sd_entry(active_idx, file.entry) {
                    Ok(_) => {
                        set_status("MODEL IMPORTED OK");
                        buzzer.play_tone_pattern(2400, 60, 40, 2);
                    }
                    Err(e) => {
                        set_err_status(e);
                        buzzer.play_tone(600, 120);
                    }
                }
                ctrl.editing = false;
                ctrl.waiting_release = true;
            }

            let mut hdr = *b"IMPORT SD -> M00";
            write_dec2((active_idx + 1) as u8, &mut hdr[14..16]);
            widgets::draw_header(lcd, ascii_as_str(&hdr));

            for slot in 0..4 {
                let idx = ctrl.page_idx + slot;
                if idx >= count {
                    break;
                }
                let name = unsafe { SD_FILES[idx].name_str() };
                widgets::draw_list_row(lcd, slot, idx == ctrl.sub_idx, name, None, 0);
            }
            widgets::draw_footer(lcd, "[OK] Import   [ESC] Back");
            return;
        }

        const FIELD_COUNT: usize = 4;
        if keys.cancel {
            ctrl.state = MenuState::ModelSetup;
            ctrl.selected_item = 9;
            ctrl.scroll_offset = 6;
            buzzer.click();
            return;
        }

        if keys.up || keys.down {
            reset_status();
        }
        widgets::navigate_4slot_list(
            &mut ctrl.selected_item,
            &mut ctrl.scroll_offset,
            FIELD_COUNT,
            keys.up,
            keys.down,
            buzzer,
        );

        if keys.ok {
            match ctrl.selected_item {
                0 => {
                    // Export active model -> /MODELS/Mxx.FXM
                    storage::save_active_model(storage);
                    match backup::export_model_to_sd(active_idx) {
                        Ok(_) => {
                            let fname = backup::format_model_filename(active_idx);
                            let mut msg = *b"SAVED M00.FXM";
                            msg[6..13].copy_from_slice(&fname);
                            set_status(ascii_as_str(&msg));
                            buzzer.play_tone_pattern(2400, 60, 40, 2);
                        }
                        Err(e) => {
                            set_err_status(e);
                            buzzer.play_tone(600, 120);
                        }
                    }
                }
                1 => {
                    // Scan /MODELS/*.FXM and open file picker
                    let res = unsafe { backup::list_sd_model_files(&mut SD_FILES) };
                    match res {
                        Ok(0) => {
                            set_status("NO .FXM IN /MODELS");
                            buzzer.play_tone(600, 100);
                        }
                        Ok(n) => {
                            unsafe {
                                SD_FILE_COUNT = n;
                            }
                            ctrl.sub_idx = 0;
                            ctrl.page_idx = 0;
                            ctrl.editing = true;
                            buzzer.click();
                        }
                        Err(e) => {
                            set_err_status(e);
                            buzzer.play_tone(600, 120);
                        }
                    }
                }
                2 => {
                    // Export RadioConfig -> /MODELS/RADIO.FXR
                    match backup::export_radio_to_sd() {
                        Ok(_) => {
                            set_status("SAVED RADIO.FXR");
                            buzzer.play_tone_pattern(2400, 60, 40, 2);
                        }
                        Err(e) => {
                            set_err_status(e);
                            buzzer.play_tone(600, 120);
                        }
                    }
                }
                3 => {
                    // Import RadioConfig <- /MODELS/RADIO.FXR (preserving local calibration)
                    match backup::import_radio_from_sd(true) {
                        Ok(_) => {
                            set_status("RADIO RESTORED OK");
                            buzzer.play_tone_pattern(2400, 60, 40, 2);
                        }
                        Err(e) => {
                            set_err_status(e);
                            buzzer.play_tone(600, 120);
                        }
                    }
                }
                _ => {}
            }
            ctrl.waiting_release = true;
        }

        widgets::draw_header(lcd, "SD MODEL BACKUP");
        const LABELS: [&str; 4] = [
            "Export Model -> SD",
            "Import Model <- SD",
            "Export Radio -> SD",
            "Import Radio <- SD",
        ];
        for slot in 0..4 {
            let idx = ctrl.scroll_offset + slot;
            if idx >= FIELD_COUNT {
                break;
            }
            widgets::draw_list_row(lcd, slot, idx == ctrl.selected_item, LABELS[idx], None, 0);
        }

        let st = status_str();
        if !st.is_empty() {
            widgets::draw_footer(lcd, st);
        } else {
            widgets::draw_footer(lcd, "[OK] Run      [ESC] Back");
        }
    }
}

#[cfg(any(feature = "sd-logging", test))]
#[inline(never)]
pub fn update_sd_backup(
    ctrl: &mut MenuController,
    lcd: &mut St7567,
    keys: &NavKeys,
    storage: &mut RadioStorage,
    buzzer: &mut Buzzer,
) {
    sd_backup_ui::update(ctrl, lcd, keys, storage, buzzer);
}
