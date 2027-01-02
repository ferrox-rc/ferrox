//! Radio settings and Protocol configuration screens.

#[cfg(feature = "rf-dsm")]
use crate::board::DsmSubProtocol;
use crate::board::{
    ActiveBoard, BoardProfile, HardwareExtItem, RadioSetupItem, RfProtocol,
};
use crate::buzzer::Buzzer;
use crate::display::St7567;
use crate::menu::format::{
    ascii_as_str, format_deci_volt, format_pct_3, format_servo_hz, format_u8_2, u32_to_hex,
    SWITCH_COND_NAMES,
};
use crate::menu::widgets;
use crate::menu::{MenuController, MenuState, NavKeys};
use crate::storage::{self, RadioStorage};
use crate::trim::TrimController;

#[inline(never)]
pub fn update_radio_setup(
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

    let items = ActiveBoard::RADIO_SETUP_ITEMS;
    let item_count = items.len();

    widgets::navigate_4slot_list(
        &mut ctrl.selected_item,
        &mut ctrl.scroll_offset,
        item_count,
        keys.up,
        keys.down,
        buzzer,
    );

    if keys.ok && ctrl.selected_item < item_count {
        match items[ctrl.selected_item] {
            RadioSetupItem::ThrottleTrim => {
                buzzer.click();
                storage.active_model.trim_mode = (storage.active_model.trim_mode + 1) % 3;
                trims.throttle_enabled = storage.active_model.trim_mode != 0;
                storage::save_active_model(storage);
            }
            RadioSetupItem::Beeper => {
                storage.radio.audio_enabled = if storage.radio.audio_enabled == 0 {
                    1
                } else {
                    0
                };
                buzzer.enabled = storage.radio.audio_enabled != 0;
                if buzzer.enabled {
                    buzzer.click();
                }
                storage::save_radio_config(storage);
            }
            RadioSetupItem::BeepVolume => {
                storage.radio.cycle_beep_volume();
                buzzer.set_volume(storage.radio.beep_volume_pct());
                buzzer.click();
                storage::save_radio_config(storage);
            }
            RadioSetupItem::VarioVolume => {
                storage.radio.cycle_vario_volume();
                buzzer.set_vario_volume(storage.radio.vario_volume_pct());
                buzzer.preview_vario_volume();
                storage::save_radio_config(storage);
            }
            RadioSetupItem::MasterVolPot => {
                storage.radio.cycle_master_vol_pot();
                buzzer.click();
                storage::save_radio_config(storage);
            }
            RadioSetupItem::ToneStyle => {
                storage.radio.tone_style = if storage.radio.tone_style == 0 { 1 } else { 0 };
                buzzer.tone_style = crate::buzzer::ToneStyle::from_u8(storage.radio.tone_style);
                storage::save_radio_config(storage);
                if buzzer.tone_style == crate::buzzer::ToneStyle::Rich {
                    buzzer.chime_armed();
                } else {
                    buzzer.click();
                }
            }
            RadioSetupItem::BacklightTimeout => {
                buzzer.click();
                storage.radio.backlight_timeout = (storage.radio.backlight_timeout + 1) % 4;
                storage::save_radio_config(storage);
            }
            RadioSetupItem::BacklightBrightness => {
                buzzer.click();
                storage.radio.backlight_brightness = if storage.radio.backlight_brightness >= 10 {
                    1
                } else {
                    storage.radio.backlight_brightness + 1
                };
                lcd.set_backlight_level(storage.radio.backlight_brightness * 10);
                storage::save_radio_config(storage);
            }
            RadioSetupItem::LcdContrast => {
                buzzer.click();
                storage.radio.lcd_contrast = if storage.radio.lcd_contrast >= 50 {
                    20
                } else {
                    (storage.radio.lcd_contrast + 3).min(50)
                };
                lcd.set_contrast(storage.radio.lcd_contrast);
                storage::save_radio_config(storage);
            }
            RadioSetupItem::BatteryWarn => {
                buzzer.click();
                storage.radio.vbat_warn_deci =
                    if storage.radio.vbat_warn_deci >= crate::board::ActiveBoard::VBAT_WARN_MAX_DECI
                    {
                        crate::board::ActiveBoard::VBAT_WARN_MIN_DECI
                    } else {
                        storage.radio.vbat_warn_deci + 1
                    };
                storage::save_radio_config(storage);
            }
            RadioSetupItem::UsbMode => {
                buzzer.click();
                storage.radio.usb_mode = (storage.radio.usb_mode + 1) % 4;
                storage::save_radio_config(storage);
                crate::usb::request_init(storage.radio.usb_mode);
            }
            RadioSetupItem::UsbPassthrough => {
                #[cfg(any(feature = "usb-passthrough", test))]
                {
                    buzzer.click();
                    ctrl.state = MenuState::UsbPassthrough;
                    ctrl.sub_idx =
                        crate::usb::passthrough::PassthroughTarget::default_for_board() as usize;
                    return;
                }
            }
            #[cfg(any(feature = "usb-msc", test))]
            RadioSetupItem::UsbStorage => {
                buzzer.click();
                usb_storage_ui::reset();
                ctrl.state = MenuState::UsbStorage;
                return;
            }
            RadioSetupItem::FlashMulti => {
                buzzer.click();
                #[cfg(any(feature = "sd-logging", test))]
                reset_multi_flash_ui();
                ctrl.state = MenuState::MultiFlash;
                ctrl.selected_item = 0;
                ctrl.scroll_offset = 0;
                return;
            }
            RadioSetupItem::HardwareSetupSubmenu => {
                buzzer.click();
                ctrl.state = MenuState::HardwareSetup;
                ctrl.selected_item = 0;
                ctrl.scroll_offset = 0;
                return;
            }
            RadioSetupItem::RearLeftFunc => {
                buzzer.click();
                storage.radio.rear_left_func = (storage.radio.rear_left_func + 1) % 3;
                storage::save_radio_config(storage);
            }
            RadioSetupItem::RearRightFunc => {
                buzzer.click();
                storage.radio.rear_right_func = (storage.radio.rear_right_func + 1) % 3;
                storage::save_radio_config(storage);
            }
            RadioSetupItem::TouchEnabled => {
                buzzer.click();
                storage.radio.touch_disabled = if storage.radio.touch_disabled == 0 {
                    1
                } else {
                    0
                };
                storage::save_radio_config(storage);
            }
            RadioSetupItem::StickMode => {
                buzzer.click();
                storage.radio.stick_mode = (storage.radio.stick_mode + 1) % 4;
                storage::save_radio_config(storage);
            }
            RadioSetupItem::GimbalType => {
                buzzer.click();
                storage.radio.gimbal_type = if storage.radio.gimbal_type == 0 { 1 } else { 0 };
                crate::input::apply_calibration(&storage.radio);
                storage::save_radio_config(storage);
            }
            RadioSetupItem::SwitchBeep => {
                buzzer.click();
                storage.radio.switch_beep = if storage.radio.switch_beep == 0 { 1 } else { 0 };
                storage::save_radio_config(storage);
            }
            RadioSetupItem::VoiceVolume => {
                buzzer.click();
                storage.radio.cycle_voice_volume();
                storage::save_radio_config(storage);
            }
            RadioSetupItem::VoiceInterval => {
                buzzer.click();
                storage.radio.cycle_voice_interval();
                storage::save_radio_config(storage);
            }
            RadioSetupItem::VoiceLang => {
                buzzer.click();
                storage.radio.cycle_voice_lang();
                storage::save_radio_config(storage);
            }
            RadioSetupItem::Units => {
                buzzer.click();
                storage.radio.toggle_unit_system();
                storage::save_radio_config(storage);
            }
            RadioSetupItem::StartupPage => {
                buzzer.click();
                storage.radio.cycle_startup_page();
                storage::save_radio_config(storage);
            }
            RadioSetupItem::InputSetupSubmenu => {
                buzzer.click();
                ctrl.state = MenuState::InputSetup;
                ctrl.selected_item = 0;
                ctrl.scroll_offset = 0;
                return;
            }
        }
    }

    widgets::draw_header(lcd, "RADIO SETUP");

    for slot in 0..4 {
        let idx = ctrl.scroll_offset + slot;
        if idx >= item_count {
            break;
        }
        let is_sel = idx == ctrl.selected_item;
        render_radio_setup_item(lcd, slot, items[idx], is_sel, storage);
    }

    widgets::draw_footer(lcd, "[OK] Toggle/Cycle   [ESC] Back");
}

#[inline(never)]
fn render_radio_setup_item(
    lcd: &mut St7567,
    slot: usize,
    item: RadioSetupItem,
    is_sel: bool,
    storage: &RadioStorage,
) {
    match item {
        RadioSetupItem::ThrottleTrim => {
            let val_str = match storage.active_model.trim_mode {
                1 => "IDLE",
                2 => "LINEAR",
                _ => "OFF (Lock)",
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "Thr Trim:", Some(val_str));
        }
        RadioSetupItem::Beeper => {
            let beeper_str = if storage.radio.audio_enabled != 0 {
                "ENABLED"
            } else {
                "MUTED"
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "Beeper:", Some(beeper_str));
        }
        RadioSetupItem::BeepVolume => {
            let mut v_buf = [0u8; 4];
            let v_str = format_pct_3(storage.radio.beep_volume_pct(), &mut v_buf);
            widgets::draw_list_row_right(lcd, slot, is_sel, "Beep Vol:", Some(v_str));
        }
        RadioSetupItem::VarioVolume => {
            let pct = storage.radio.vario_volume_pct();
            let mut v_buf = [0u8; 4];
            let v_str = if pct == 0 {
                "OFF"
            } else {
                format_pct_3(pct, &mut v_buf)
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "Vario Vol:", Some(v_str));
        }
        RadioSetupItem::MasterVolPot => {
            let pot_lbl = storage.radio.master_vol_pot_label();
            widgets::draw_list_row_right(lcd, slot, is_sel, "Vol Pot:", Some(pot_lbl));
        }
        RadioSetupItem::ToneStyle => {
            let tone_str = if storage.radio.tone_style != 0 {
                "RICH"
            } else {
                "SIMPLE"
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "Tones:", Some(tone_str));
        }
        RadioSetupItem::VoiceVolume => {
            let mut v_buf = [0u8; 4];
            let v_str = format_pct_3(storage.radio.voice_volume_pct(), &mut v_buf);
            widgets::draw_list_row_right(lcd, slot, is_sel, "Voice Vol:", Some(v_str));
        }
        RadioSetupItem::VoiceInterval => {
            widgets::draw_list_row_right(
                lcd,
                slot,
                is_sel,
                "Voice Intv:",
                Some(storage.radio.voice_interval_label()),
            );
        }
        RadioSetupItem::VoiceLang => {
            let lang = storage.radio.voice_lang().as_bytes();
            let upper = [lang[0].to_ascii_uppercase(), lang[1].to_ascii_uppercase()];
            let lang_str = core::str::from_utf8(&upper).unwrap_or("EN");
            widgets::draw_list_row_right(lcd, slot, is_sel, "Voice Lang:", Some(lang_str));
        }
        RadioSetupItem::BacklightTimeout => {
            let timer_str = match storage.radio.backlight_timeout {
                1 => "15 SEC",
                2 => "30 SEC",
                3 => "60 SEC",
                _ => "ALWAYS ON",
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "BL Timer:", Some(timer_str));
        }
        RadioSetupItem::BacklightBrightness => {
            let mut b_buf = [0u8; 4];
            let pct = (storage.radio.backlight_brightness * 10).min(100);
            let b_str = format_pct_3(pct, &mut b_buf);
            widgets::draw_list_row_right(lcd, slot, is_sel, "BL Level:", Some(b_str));
        }
        RadioSetupItem::LcdContrast => {
            let mut c_buf = [0u8; 2];
            let c_str = format_u8_2(storage.radio.lcd_contrast, &mut c_buf);
            widgets::draw_list_row_right(lcd, slot, is_sel, "Contrast:", Some(c_str));
        }
        RadioSetupItem::BatteryWarn => {
            let mut v_buf = [0u8; 4];
            let v_str = format_deci_volt(storage.radio.vbat_warn_deci, &mut v_buf);
            widgets::draw_list_row_right(lcd, slot, is_sel, "Bat Warn:", Some(v_str));
        }
        RadioSetupItem::UsbMode => {
            let usb_str = match storage.radio.usb_mode {
                1 => "JOYSTICK",
                2 => "SERIAL",
                3 => "COMPOSITE",
                _ => "OFF",
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "USB Mode:", Some(usb_str));
        }
        RadioSetupItem::UsbPassthrough => {
            widgets::draw_list_row_right(lcd, slot, is_sel, "USB Passthru", Some(">"));
        }
        #[cfg(any(feature = "usb-msc", test))]
        RadioSetupItem::UsbStorage => {
            widgets::draw_list_row_right(lcd, slot, is_sel, "USB Storage", Some(">"));
        }
        RadioSetupItem::FlashMulti => {
            widgets::draw_list_row_right(lcd, slot, is_sel, "Flash Multi", Some(">"));
        }
        RadioSetupItem::HardwareSetupSubmenu => {
            widgets::draw_list_row_right(lcd, slot, is_sel, "Hardware Ext", Some(">"));
        }
        RadioSetupItem::RearLeftFunc => {
            let s = match storage.radio.rear_left_func {
                1 => "TIMR RST",
                2 => "TRIM MOD",
                _ => "SWE (2P)",
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "Rear L (SWE):", Some(s));
        }
        RadioSetupItem::RearRightFunc => {
            let s = match storage.radio.rear_right_func {
                1 => "INST TRIM",
                2 => "TRIM MOD",
                _ => "SWF (MOM)",
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "Rear R (SWF):", Some(s));
        }
        RadioSetupItem::TouchEnabled => {
            let t_str = if storage.radio.touch_disabled == 0 {
                "ENABLED"
            } else {
                "DISABLED"
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "Touch Scr:", Some(t_str));
        }
        RadioSetupItem::StickMode => {
            let mode_str = match storage.radio.stick_mode {
                0 => "MODE 1",
                1 => "MODE 2",
                2 => "MODE 3",
                _ => "MODE 4",
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "Stick Mode:", Some(mode_str));
        }
        RadioSetupItem::GimbalType => {
            let gmb_str = if storage.radio.is_hall_gimbals() {
                "HALL"
            } else {
                "POT"
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "Gimbals:", Some(gmb_str));
        }
        RadioSetupItem::SwitchBeep => {
            let swb_str = if storage.radio.switch_beep != 0 {
                "ENABLED"
            } else {
                "MUTED"
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "Switch Beep:", Some(swb_str));
        }
        RadioSetupItem::Units => {
            let u_str = if storage.radio.is_imperial() {
                "IMPERIAL"
            } else {
                "METRIC"
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "Units:", Some(u_str));
        }
        RadioSetupItem::StartupPage => {
            widgets::draw_list_row_right(
                lcd,
                slot,
                is_sel,
                "Start Pg:",
                Some(storage.radio.startup_page_label()),
            );
        }
        RadioSetupItem::InputSetupSubmenu => {
            widgets::draw_list_row_right(lcd, slot, is_sel, "Input Modes", Some(">"));
        }
    }
}

/// Standalone declarative Hardware Extensions configuration screen.
#[inline(never)]
pub fn update_hardware_setup(
    ctrl: &mut MenuController,
    lcd: &mut St7567,
    keys: &NavKeys,
    storage: &mut RadioStorage,
    buzzer: &mut Buzzer,
) {
    if keys.cancel {
        ctrl.state = MenuState::RadioSetup;
        // Return to the HardwareSetupSubmenu slot in RadioSetup
        let items = ActiveBoard::RADIO_SETUP_ITEMS;
        let pos = items
            .iter()
            .position(|&it| it == RadioSetupItem::HardwareSetupSubmenu)
            .unwrap_or(0);
        ctrl.selected_item = pos;
        ctrl.scroll_offset = pos.saturating_sub(2);
        buzzer.click();
        return;
    }

    let items = ActiveBoard::HARDWARE_EXT_ITEMS;
    let item_count = items.len();

    widgets::navigate_4slot_list(
        &mut ctrl.selected_item,
        &mut ctrl.scroll_offset,
        item_count,
        keys.up,
        keys.down,
        buzzer,
    );

    if keys.ok && ctrl.selected_item < item_count {
        match items[ctrl.selected_item] {
            HardwareExtItem::ExtModulePwr => {
                buzzer.click();
                storage.radio.ext_module_pwr = if storage.radio.ext_module_pwr == 0 {
                    1
                } else {
                    0
                };
                crate::crsf::set_power_polarity(storage.radio.ext_module_pwr == 0);
                storage::save_radio_config(storage);
            }
            HardwareExtItem::ExtSwitches => {
                buzzer.click();
                storage.radio.ext_switches = if storage.radio.ext_switches == 0 {
                    1
                } else {
                    0
                };
                crate::input::set_ext_switches_enabled(storage.radio.ext_switches != 0);
                storage::save_radio_config(storage);
            }
            HardwareExtItem::J4Mode => {
                buzzer.click();
                storage.radio.j4_sg_sh_en = if storage.radio.j4_sg_sh_en == 0 { 1 } else { 0 };
                ActiveBoard::set_j4_mode_enabled(storage.radio.j4_sg_sh_en != 0);
                storage::save_radio_config(storage);
            }
            HardwareExtItem::ExtAdc => {
                buzzer.click();
                storage.radio.ext_adc = if storage.radio.ext_adc == 0 { 1 } else { 0 };
                crate::adc::set_ext_adc_enabled(storage.radio.ext_adc != 0);
                crate::input::set_ext_adc_enabled(storage.radio.ext_adc != 0);
                crate::input::apply_calibration(&storage.radio);
                storage::save_radio_config(storage);
            }
            HardwareExtItem::PpmOut => {
                buzzer.click();
                let en = !storage.radio.is_ppm_out_enabled();
                storage.radio.set_ppm_out_enabled(en);
                crate::trainer::set_ppm_out(en);
                storage::save_radio_config(storage);
            }
            HardwareExtItem::PpmIn => {
                buzzer.click();
                storage.radio.cycle_trainer_in_mode();
                let ppm_en = storage.radio.is_ppm_in_enabled();
                crate::trainer::set_ppm_in(ppm_en);
                storage::save_radio_config(storage);
            }
        }
    }

    widgets::draw_header(lcd, "HARDWARE EXT");

    for slot in 0..4 {
        let idx = ctrl.scroll_offset + slot;
        if idx >= item_count {
            break;
        }
        let is_sel = idx == ctrl.selected_item;
        render_hardware_ext_item(lcd, slot, items[idx], is_sel, storage);
    }

    widgets::draw_footer(lcd, "[OK] Toggle/Cycle   [ESC] Back");
}

#[inline(never)]
fn render_hardware_ext_item(
    lcd: &mut St7567,
    slot: usize,
    item: HardwareExtItem,
    is_sel: bool,
    storage: &RadioStorage,
) {
    match item {
        HardwareExtItem::ExtModulePwr => {
            let pwr_str = if storage.radio.ext_module_pwr == 0 {
                "HIGH (N)"
            } else {
                "LOW (P)"
            };
            widgets::draw_list_row_right(
                lcd,
                slot,
                is_sel,
                ActiveBoard::EXT_PWR_LABEL,
                Some(pwr_str),
            );
        }
        HardwareExtItem::ExtSwitches => {
            let sw_str = if storage.radio.ext_switches != 0 {
                "PC12+PC15"
            } else {
                "OFF"
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "Ext Sw:", Some(sw_str));
        }
        HardwareExtItem::J4Mode => {
            let j4_str = if storage.radio.j4_sg_sh_en != 0 {
                "SG/SH BTN"
            } else {
                "SWD (DBG)"
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "J4 Mode:", Some(j4_str));
        }
        HardwareExtItem::ExtAdc => {
            let adc_str = if storage.radio.ext_adc != 0 {
                ActiveBoard::EXT_ADC_ON_STR
            } else {
                ActiveBoard::EXT_ADC_OFF_STR
            };
            widgets::draw_list_row_right(
                lcd,
                slot,
                is_sel,
                ActiveBoard::EXT_ADC_LABEL,
                Some(adc_str),
            );
        }
        HardwareExtItem::PpmOut => {
            let out_str = if storage.radio.is_ppm_out_enabled() {
                ActiveBoard::PPM_OUT_ON_STR
            } else {
                "OFF"
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "PPM Out:", Some(out_str));
        }
        HardwareExtItem::PpmIn => {
            let in_str = if storage.radio.is_ppm_in_enabled() {
                ActiveBoard::PPM_IN_ON_STR
            } else if storage.radio.is_dsm_sat_in_enabled() {
                "DSMX SAT"
            } else {
                "OFF"
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "Trainer In:", Some(in_str));
        }
    }
}

const MODE_STRS: [&str; 8] = [
    "DEFAULT",
    "OFF",
    "2-POS",
    "3-POS",
    "6-POS",
    "POT",
    "POT-D",
    "INST-TRIM",
];

const FUNC_SW_MODE_STRS: [&str; 3] = ["6-POS", "MOMENT", "LATCH"];

#[inline(never)]
pub fn update_input_setup(
    ctrl: &mut MenuController,
    lcd: &mut St7567,
    keys: &NavKeys,
    storage: &mut RadioStorage,
    buzzer: &mut Buzzer,
) {
    use crate::board::InputModeKind;

    let (rows, row_count) =
        ActiveBoard::input_mode_rows(storage.radio.ext_switches != 0, storage.radio.ext_adc != 0);
    if ctrl.selected_item >= row_count {
        ctrl.selected_item = row_count.saturating_sub(1);
    }
    if ctrl.scroll_offset > ctrl.selected_item {
        ctrl.scroll_offset = ctrl.selected_item;
    }

    if keys.cancel {
        if ctrl.editing {
            ctrl.editing = false;
            ctrl.edit_val = 0;
            crate::input::apply_calibration(&storage.radio);
            storage::save_radio_config(storage);
            buzzer.click();
            return;
        }
        ctrl.state = MenuState::RadioSetup;
        let items = ActiveBoard::RADIO_SETUP_ITEMS;
        let pos = items
            .iter()
            .position(|&it| it == RadioSetupItem::InputSetupSubmenu)
            .unwrap_or(0);
        ctrl.selected_item = pos;
        ctrl.scroll_offset = pos.saturating_sub(2);
        buzzer.click();
        return;
    }

    let sel_row = if ctrl.selected_item < row_count {
        rows[ctrl.selected_item]
    } else {
        crate::board::InputModeRow::EMPTY
    };

    if !ctrl.editing {
        widgets::navigate_4slot_list(
            &mut ctrl.selected_item,
            &mut ctrl.scroll_offset,
            row_count,
            keys.up,
            keys.down,
            buzzer,
        );

        if keys.ok && ctrl.selected_item < row_count {
            match sel_row.kind {
                InputModeKind::ExtSwitch(sw_idx) => {
                    buzzer.click();
                    storage.radio.toggle_aux_invert(11 + sw_idx as usize);
                    crate::input::apply_calibration(&storage.radio);
                    storage::save_radio_config(storage);
                }
                InputModeKind::Adc(_) | InputModeKind::FuncSwitchArray => {
                    ctrl.editing = true;
                    ctrl.edit_val = 0; // 0 = Mode, 1 = Direction (NORM / REV)
                    buzzer.click();
                }
            }
        }
    } else {
        let inv_bit = match sel_row.kind {
            InputModeKind::Adc(ch) => ch as usize,
            InputModeKind::ExtSwitch(sw) => 11 + sw as usize,
            InputModeKind::FuncSwitchArray => 15,
        };
        if ctrl.edit_val == 0 {
            if keys.up || keys.down {
                match sel_row.kind {
                    InputModeKind::Adc(ch) => {
                        let cur = storage.radio.get_adc_mode_val(ch as usize);
                        let n = MODE_STRS.len() as u8;
                        let next = if keys.up {
                            (cur + 1) % n
                        } else {
                            (cur + n - 1) % n
                        };
                        storage.radio.set_adc_mode_val(ch as usize, next);
                    }
                    InputModeKind::FuncSwitchArray => {
                        let cur = storage.radio.func_sw_mode();
                        let n = FUNC_SW_MODE_STRS.len() as u8;
                        let next = if keys.up {
                            (cur + 1) % n
                        } else {
                            (cur + n - 1) % n
                        };
                        storage.radio.set_func_sw_mode(next);
                    }
                    InputModeKind::ExtSwitch(_) => {}
                }
                crate::input::apply_calibration(&storage.radio);
                buzzer.play_tone(2200, 20);
            }
            if keys.ok {
                ctrl.edit_val = 1; // Advance to Direction (NORM / REV)
                buzzer.click();
            }
        } else {
            if keys.up || keys.down {
                storage.radio.toggle_aux_invert(inv_bit);
                crate::input::apply_calibration(&storage.radio);
                buzzer.play_tone(2200, 20);
            }
            if keys.ok {
                ctrl.editing = false;
                ctrl.edit_val = 0;
                crate::input::apply_calibration(&storage.radio);
                storage::save_radio_config(storage);
                buzzer.click();
            }
        }
    }

    widgets::draw_header(lcd, "INPUT MODES");

    for slot in 0..4 {
        let idx = ctrl.scroll_offset + slot;
        if idx >= row_count {
            break;
        }
        let row = rows[idx];
        let is_sel = idx == ctrl.selected_item;
        let is_ed = ctrl.editing && is_sel;

        let mut buf = [0u8; 16];
        let val_str: &str = match row.kind {
            InputModeKind::ExtSwitch(sw_idx) => {
                if storage.radio.is_aux_inverted(11 + sw_idx as usize) {
                    "REV"
                } else {
                    "NORM"
                }
            }
            InputModeKind::Adc(ch) => {
                let mode_idx = (storage.radio.get_adc_mode_val(ch as usize) as usize)
                    .min(MODE_STRS.len() - 1);
                let inv = storage.radio.is_aux_inverted(ch as usize);
                if is_ed && ctrl.edit_val == 1 {
                    if inv { "[REV]" } else { "[NORM]" }
                } else {
                    let base = MODE_STRS[mode_idx].as_bytes();
                    let mut pos = 0usize;
                    if is_ed {
                        buf[pos] = b'[';
                        pos += 1;
                    }
                    let copy_len = base.len().min(buf.len().saturating_sub(pos + 3));
                    buf[pos..pos + copy_len].copy_from_slice(&base[..copy_len]);
                    pos += copy_len;
                    if is_ed {
                        buf[pos] = b']';
                        pos += 1;
                    } else if inv && pos + 2 <= buf.len() {
                        buf[pos] = b' ';
                        buf[pos + 1] = b'R';
                        pos += 2;
                    }
                    core::str::from_utf8(&buf[..pos]).unwrap_or("DEFAULT")
                }
            }
            InputModeKind::FuncSwitchArray => {
                let mode_idx = (storage.radio.func_sw_mode() as usize)
                    .min(FUNC_SW_MODE_STRS.len() - 1);
                let inv = storage.radio.is_aux_inverted(15);
                if is_ed && ctrl.edit_val == 1 {
                    if inv { "[REV]" } else { "[NORM]" }
                } else {
                    let base = FUNC_SW_MODE_STRS[mode_idx].as_bytes();
                    let mut pos = 0usize;
                    if is_ed {
                        buf[pos] = b'[';
                        pos += 1;
                    }
                    let copy_len = base.len().min(buf.len().saturating_sub(pos + 3));
                    buf[pos..pos + copy_len].copy_from_slice(&base[..copy_len]);
                    pos += copy_len;
                    if is_ed {
                        buf[pos] = b']';
                        pos += 1;
                    } else if inv && pos + 2 <= buf.len() {
                        buf[pos] = b' ';
                        buf[pos + 1] = b'R';
                        pos += 2;
                    }
                    core::str::from_utf8(&buf[..pos]).unwrap_or("6-POS")
                }
            }
        };

        widgets::draw_list_row_right(lcd, slot, is_sel, row.label, Some(val_str));
    }

    let footer = if ctrl.editing {
        if ctrl.edit_val == 0 {
            "[UP/DN] Mode  [OK] Dir"
        } else {
            "[UP/DN] Rev   [OK] Save"
        }
    } else if matches!(sel_row.kind, InputModeKind::ExtSwitch(_)) {
        "[OK] Toggle Rev   [ESC] Back"
    } else {
        "[OK] Mode/Rev     [ESC] Back"
    };
    widgets::draw_footer(lcd, footer);
}

pub const TELEM_SENSOR_NAMES: [&str; 32] = [
    "RX BAT", "LQ/RSSI", "TX BAT", "CURRENT", "CAP mAh", "TX PWR", "SNR", "PKT RATE", "ANTENNA",
    "PKTS TX", "PKTS RX", "TIMER 1", "VSPD", "ALT", "CELLS", "RPM", "TEMP", "GSPD", "SATS", "HDG",
    "PITCH", "ROLL", "OFF", "1RSS dBm", "2RSS dBm", "GALT", "TRSS dBm", "TQLY", "TSNR", "TIMER 2",
    "TIMER 3", "TIMER 4",
];

/// Return `true` if telemetry sensor index `sensor_id` is applicable for `proto`.
pub const fn is_sensor_supported_for_protocol(sensor_id: u8, proto: RfProtocol) -> bool {
    match sensor_id {
        // Universal core sensors (RX BAT, LQ/RSSI, TX BAT, TIMERS 1..4, VSPD, ALT, RPM, TEMP, OFF)
        0 | 1 | 2 | 11 | 12 | 13 | 15 | 16 | 22 | 29 | 30 | 31 => true,
        // Current, Capacity, Cells, GPS sensors (CRSF, MPM, CC2500, AFHDS2A)
        3 | 4 | 14 | 17 | 18 | 25 => !matches!(proto, RfProtocol::Dsm),
        // Heading (CRSF, MPM, CC2500, PXX2)
        19 => matches!(
            proto,
            RfProtocol::Crsf | RfProtocol::Mpm | RfProtocol::Cc2500 | RfProtocol::Pxx2
        ),
        // Downlink RSSI & LQI/VFR (CRSF, MPM, CC2500, PXX2)
        26 | 27 => matches!(
            proto,
            RfProtocol::Crsf | RfProtocol::Mpm | RfProtocol::Cc2500 | RfProtocol::Pxx2
        ),
        // CRSF / ELRS link & attitude sensors
        5 | 6 | 7 | 8 | 20 | 21 | 23 | 24 | 28 => matches!(proto, RfProtocol::Crsf),
        // AFHDS 2A raw RF packet counters (not applicable to ELRS / MPM / DSM)
        9 | 10 => matches!(proto, RfProtocol::Afhds2a),
        _ => false,
    }
}

/// Protocol-specific display label for Telem Dash Setup rows.
pub const fn sensor_label_for_protocol(sensor_id: u8, proto: RfProtocol) -> &'static str {
    if sensor_id == 1 {
        match proto {
            RfProtocol::Crsf => "LINK Q %",
            RfProtocol::Mpm | RfProtocol::Cc2500 | RfProtocol::Pxx2 => "RSSI dB",
            RfProtocol::Afhds2a | RfProtocol::Dsm => "RSSI %",
        }
    } else if sensor_id == 26 {
        match proto {
            RfProtocol::Crsf => "TRSS dBm",
            RfProtocol::Mpm | RfProtocol::Cc2500 | RfProtocol::Pxx2 => "TRSS dB",
            _ => "TRSS",
        }
    } else if (sensor_id as usize) < TELEM_SENSOR_NAMES.len() {
        TELEM_SENSOR_NAMES[sensor_id as usize]
    } else {
        "OFF"
    }
}

/// Advance to the next sensor ID supported by `proto`.
pub fn next_sensor_for_protocol(current: u8, proto: RfProtocol) -> u8 {
    let count = TELEM_SENSOR_NAMES.len() as u8;
    let mut next = (current + 1) % count;
    for _ in 0..count {
        if is_sensor_supported_for_protocol(next, proto) {
            return next;
        }
        next = (next + 1) % count;
    }
    22 // OFF fallback
}

/// Step backward to the previous sensor ID supported by `proto`.
pub fn prev_sensor_for_protocol(current: u8, proto: RfProtocol) -> u8 {
    let count = TELEM_SENSOR_NAMES.len() as u8;
    let mut prev = if current == 0 { count - 1 } else { current - 1 };
    for _ in 0..count {
        if is_sensor_supported_for_protocol(prev, proto) {
            return prev;
        }
        prev = if prev == 0 { count - 1 } else { prev - 1 };
    }
    22 // OFF fallback
}

pub const SLOT_NAMES: [&str; 4] = ["Top-L:", "Top-R:", "Btm-L:", "Btm-R:"];
#[cfg(feature = "advanced-telem")]
pub const SLOT_NAMES_EXT: [&str; 8] = [
    "Slot 1:", "Slot 2:", "Slot 3:", "Slot 4:", "Slot 5:", "Slot 6:", "Slot 7:", "Slot 8:",
];

#[derive(Copy, Clone, PartialEq, Eq)]
enum TelemSetupRow {
    #[cfg(feature = "advanced-telem")]
    Layout,
    Slot(u8),
    #[cfg(feature = "advanced-telem")]
    FlightViewMode,
    #[cfg(feature = "advanced-telem")]
    FlightViewSlot(u8),
    ResetSw,
    ResetAction,
    RssiLow,
    RssiCrit,
}

#[inline(never)]
fn build_telem_rows(model: &storage::ModelConfig, rows: &mut [TelemSetupRow; 16]) -> usize {
    let mut n = 0usize;
    let mut push = |r: TelemSetupRow| {
        rows[n] = r;
        n += 1;
    };
    #[cfg(feature = "advanced-telem")]
    {
        push(TelemSetupRow::Layout);
        for i in 0..model.telem_slot_count() {
            push(TelemSetupRow::Slot(i as u8));
        }
        push(TelemSetupRow::FlightViewMode);
        if model.flight_view_mode == storage::FLIGHT_VIEW_MODE_FLIGHT {
            push(TelemSetupRow::FlightViewSlot(0));
            push(TelemSetupRow::FlightViewSlot(1));
        }
    }
    #[cfg(not(feature = "advanced-telem"))]
    {
        let _ = model;
        for i in 0..4u8 {
            push(TelemSetupRow::Slot(i));
        }
    }
    push(TelemSetupRow::ResetSw);
    push(TelemSetupRow::ResetAction);
    push(TelemSetupRow::RssiLow);
    push(TelemSetupRow::RssiCrit);
    n
}

fn format_bracketed_str<'a>(s: &'a str, bracketed: bool, buf: &'a mut [u8; 14]) -> &'a str {
    if !bracketed {
        return s;
    }
    let bytes = s.as_bytes();
    let len = bytes.len().min(buf.len() - 2);
    buf[0] = b'[';
    buf[1..1 + len].copy_from_slice(&bytes[..len]);
    buf[1 + len] = b']';
    ascii_as_str(&buf[..len + 2])
}

#[inline(never)]
pub fn update_telem_setup(
    ctrl: &mut MenuController,
    lcd: &mut St7567,
    keys: &NavKeys,
    storage: &mut RadioStorage,
    buzzer: &mut Buzzer,
) {
    let proto = ActiveBoard::resolve_protocol(storage.active_model.rf_protocol);
    let mut rows = [TelemSetupRow::Slot(0); 16];
    #[allow(unused_mut)]
    let mut row_count = build_telem_rows(&storage.active_model, &mut rows);

    if ctrl.selected_item >= row_count {
        ctrl.selected_item = row_count.saturating_sub(1);
    }
    if ctrl.scroll_offset > ctrl.selected_item {
        ctrl.scroll_offset = ctrl.selected_item;
    }

    if keys.cancel {
        if ctrl.editing {
            ctrl.editing = false;
            storage::save_active_model(storage);
            buzzer.click();
        } else {
            ctrl.state = MenuState::ModelSetup;
            ctrl.selected_item = 6;
            ctrl.scroll_offset = 3;
            buzzer.click();
            return;
        }
    }

    let cur_row = rows[ctrl.selected_item];

    if !ctrl.editing {
        widgets::navigate_4slot_list(
            &mut ctrl.selected_item,
            &mut ctrl.scroll_offset,
            row_count,
            keys.up,
            keys.down,
            buzzer,
        );

        if keys.ok {
            match cur_row {
                #[cfg(feature = "advanced-telem")]
                TelemSetupRow::Layout => {
                    buzzer.click();
                    storage.active_model.ensure_ext_telem_init();
                    storage.active_model.telem_layout =
                        (storage.active_model.telem_layout + 1) % 3;
                    storage::save_active_model(storage);
                }
                #[cfg(feature = "advanced-telem")]
                TelemSetupRow::FlightViewMode => {
                    buzzer.click();
                    storage.active_model.ensure_flight_view_init();
                    storage.active_model.flight_view_mode =
                        if storage.active_model.flight_view_mode == storage::FLIGHT_VIEW_MODE_FLIGHT
                        {
                            storage::FLIGHT_VIEW_MODE_MODEL
                        } else {
                            storage::FLIGHT_VIEW_MODE_FLIGHT
                        };
                    storage::save_active_model(storage);
                }
                TelemSetupRow::Slot(_)
                | TelemSetupRow::ResetSw
                | TelemSetupRow::RssiLow
                | TelemSetupRow::RssiCrit => {
                    ctrl.editing = true;
                    buzzer.click();
                }
                #[cfg(feature = "advanced-telem")]
                TelemSetupRow::FlightViewSlot(_) => {
                    ctrl.editing = true;
                    buzzer.click();
                }
                TelemSetupRow::ResetAction => {
                    ctrl.request_telem_reset = true;
                    buzzer.play_tone(2400, 100);
                }
            }
        }
    } else {
        match cur_row {
            TelemSetupRow::Slot(idx) => {
                let cur = storage.active_model.effective_telem_slot(idx as usize);
                if keys.up {
                    let next = next_sensor_for_protocol(cur, proto);
                    storage.active_model.set_telem_slot(idx as usize, next);
                    buzzer.play_tone(2200, 20);
                } else if keys.down {
                    let prev = prev_sensor_for_protocol(cur, proto);
                    storage.active_model.set_telem_slot(idx as usize, prev);
                    buzzer.play_tone(2200, 20);
                }
                if keys.ok {
                    ctrl.editing = false;
                    storage::save_active_model(storage);
                    buzzer.click();
                }
            }
            #[cfg(feature = "advanced-telem")]
            TelemSetupRow::FlightViewSlot(idx) => {
                let cur = storage.active_model.effective_flight_view_slots()[idx as usize];
                if keys.up {
                    let next = next_sensor_for_protocol(cur, proto);
                    storage.active_model.set_flight_view_slot(idx as usize, next);
                    buzzer.play_tone(2200, 20);
                } else if keys.down {
                    let prev = prev_sensor_for_protocol(cur, proto);
                    storage.active_model.set_flight_view_slot(idx as usize, prev);
                    buzzer.play_tone(2200, 20);
                }
                if keys.ok {
                    ctrl.editing = false;
                    storage::save_active_model(storage);
                    buzzer.click();
                }
            }
            TelemSetupRow::ResetSw => {
                let cur = storage.active_model.telem_reset_src;
                if let Some(sw) = keys.sw_change {
                    storage.active_model.telem_reset_src = sw;
                    buzzer.play_tone(2400, 40);
                } else if keys.up {
                    storage.active_model.telem_reset_src =
                        storage.next_available_switch_cond(cur, SWITCH_COND_NAMES.len());
                    buzzer.play_tone(2200, 20);
                } else if keys.down {
                    storage.active_model.telem_reset_src =
                        storage.prev_available_switch_cond(cur, SWITCH_COND_NAMES.len());
                    buzzer.play_tone(2200, 20);
                }
                if keys.ok {
                    ctrl.editing = false;
                    storage::save_active_model(storage);
                    buzzer.click();
                }
            }
            TelemSetupRow::RssiLow | TelemSetupRow::RssiCrit => {
                let val = if cur_row == TelemSetupRow::RssiLow {
                    &mut storage.active_model.rssi_warn_low
                } else {
                    &mut storage.active_model.rssi_warn_crit
                };
                if keys.up {
                    *val = (*val + 1).min(99);
                    buzzer.play_tone(2200, 20);
                } else if keys.down {
                    *val = val.saturating_sub(1);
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

    #[cfg(feature = "advanced-telem")]
    {
        row_count = build_telem_rows(&storage.active_model, &mut rows);
        if ctrl.selected_item >= row_count {
            ctrl.selected_item = row_count.saturating_sub(1);
        }
    }

    widgets::draw_header(lcd, "TELEM DASH SETUP");

    let is_crsf = proto == RfProtocol::Crsf;
    let (eff_low, eff_crit) = storage.active_model.effective_rssi_thresholds();
    #[cfg(feature = "advanced-telem")]
    let slot_count = storage.active_model.telem_slot_count();

    for slot in 0..4 {
        let idx = ctrl.scroll_offset + slot;
        if idx >= row_count {
            break;
        }
        let is_sel = idx == ctrl.selected_item;
        let is_ed = ctrl.editing && is_sel;
        let mut s_buf = [0u8; 14];
        match rows[idx] {
            #[cfg(feature = "advanced-telem")]
            TelemSetupRow::Layout => {
                let val_str = match storage.active_model.telem_layout {
                    storage::TELEM_LAYOUT_6 => "6-TILE",
                    storage::TELEM_LAYOUT_8 => "8-TILE",
                    _ => "4-TILE",
                };
                widgets::draw_list_row_right(lcd, slot, is_sel, "P5 Layout:", Some(val_str));
            }
            TelemSetupRow::Slot(i) => {
                let sensor_id = storage.active_model.effective_telem_slot(i as usize);
                #[cfg(feature = "advanced-telem")]
                let label = if slot_count == 4 {
                    SLOT_NAMES[i as usize]
                } else {
                    SLOT_NAMES_EXT[i as usize]
                };
                #[cfg(not(feature = "advanced-telem"))]
                let label = SLOT_NAMES[i as usize];
                let raw_val = sensor_label_for_protocol(sensor_id, proto);
                let val_str = format_bracketed_str(raw_val, is_ed, &mut s_buf);
                widgets::draw_list_row_right(lcd, slot, is_sel, label, Some(val_str));
            }
            #[cfg(feature = "advanced-telem")]
            TelemSetupRow::FlightViewMode => {
                let val_str =
                    if storage.active_model.flight_view_mode == storage::FLIGHT_VIEW_MODE_FLIGHT {
                        "FLIGHT"
                    } else {
                        "MODEL"
                    };
                widgets::draw_list_row_right(lcd, slot, is_sel, "P4 View:", Some(val_str));
            }
            #[cfg(feature = "advanced-telem")]
            TelemSetupRow::FlightViewSlot(i) => {
                let sensor_id = storage.active_model.effective_flight_view_slots()[i as usize];
                let label = if i == 0 { "P4 Left:" } else { "P4 Rght:" };
                let raw_val = sensor_label_for_protocol(sensor_id, proto);
                let val_str = format_bracketed_str(raw_val, is_ed, &mut s_buf);
                widgets::draw_list_row_right(lcd, slot, is_sel, label, Some(val_str));
            }
            TelemSetupRow::ResetSw => {
                let sw = storage.active_model.telem_reset_src as usize;
                let raw_val = if sw == 0 || sw >= SWITCH_COND_NAMES.len() {
                    "NONE"
                } else {
                    SWITCH_COND_NAMES[sw]
                };
                let val_str = format_bracketed_str(raw_val, is_ed, &mut s_buf);
                widgets::draw_list_row_right(lcd, slot, is_sel, "Reset Sw:", Some(val_str));
            }
            TelemSetupRow::ResetAction => {
                widgets::draw_list_row_right(lcd, slot, is_sel, "Action:", Some("[Reset]"));
            }
            TelemSetupRow::RssiLow | TelemSetupRow::RssiCrit => {
                let (label, raw, eff) = if rows[idx] == TelemSetupRow::RssiLow {
                    (
                        if is_crsf { "LQ Low:" } else { "RSSI Low:" },
                        storage.active_model.rssi_warn_low,
                        eff_low,
                    )
                } else {
                    (
                        if is_crsf { "LQ Crit:" } else { "RSSI Crit:" },
                        storage.active_model.rssi_warn_crit,
                        eff_crit,
                    )
                };
                let mut buf = [0u8; 11];
                let mut pos = 0;
                if is_ed {
                    buf[pos] = b'[';
                    pos += 1;
                }
                if raw == 0 {
                    buf[pos..pos + 5].copy_from_slice(b"AUTO ");
                    pos += 5;
                }
                if eff >= 10 {
                    buf[pos] = b'0' + (eff / 10);
                    pos += 1;
                }
                buf[pos] = b'0' + (eff % 10);
                pos += 1;
                if is_ed {
                    buf[pos] = b']';
                    pos += 1;
                }
                let val_str = core::str::from_utf8(&buf[..pos]).unwrap_or("AUTO");
                widgets::draw_list_row_right(lcd, slot, is_sel, label, Some(val_str));
            }
        }
    }

    if ctrl.editing {
        widgets::draw_footer(lcd, "[OK] Save   [UP/DN] Value");
    } else {
        widgets::draw_footer(lcd, "[OK] Edit/Cycle    [ESC] Back");
    }
}

#[inline(never)]
/// Forward Programming rides on the MULTI 27 + 7 byte frame trailer. The native 125k
/// serial DSM frame has no room for one, so on that bus there is nothing to open.
#[cfg(feature = "dsm-fwd-prog")]
fn dsm_fwd_prog_available(storage: &RadioStorage) -> bool {
    !crate::dsm::is_native_serial(storage.active_model.dsm_sub_proto)
}

pub fn update_rx_setup(
    ctrl: &mut MenuController,
    lcd: &mut St7567,
    keys: &NavKeys,
    storage: &mut RadioStorage,
    buzzer: &mut Buzzer,
) {
    let current_proto = ActiveBoard::resolve_protocol(storage.active_model.rf_protocol);
    if storage.active_model.rf_protocol != current_proto as u8 {
        storage.active_model.rf_protocol = current_proto as u8;
        storage::save_active_model(storage);
    }

    const HAS_EXT_BAY: bool = ActiveBoard::HAS_EXTERNAL_MODULE_BAY;
    let has_ext_bay = HAS_EXT_BAY;
    let ext_off = usize::from(HAS_EXT_BAY);
    let active_mpm_spec: Option<&'static crate::rf::mpm::MultiProtoSpec> = match current_proto {
        #[cfg(feature = "rf-mpm")]
        RfProtocol::Mpm => Some(
            crate::rf::mpm::MpmProtocol::from_u8(storage.active_model.rx_serial_proto).spec(),
        ),
        #[cfg(feature = "rf-cc2500")]
        RfProtocol::Cc2500 => Some(
            crate::rf::cc2500::Cc2500Protocol::from_u8(storage.active_model.rx_serial_proto).spec(),
        ),
        _ => None,
    };
    #[cfg(any(feature = "rf-mpm", feature = "rf-cc2500"))]
    let mpm_subs: &'static [&'static str] = match active_mpm_spec {
        Some(spec) => crate::rf::mpm::sub_protocols_for(spec.wire_id),
        None => &[],
    };
    #[cfg(not(any(feature = "rf-mpm", feature = "rf-cc2500")))]
    let mpm_subs: &'static [&'static str] = &[];
    let has_sub_opt = mpm_subs.len() > 1;
    let has_d16_opt = match active_mpm_spec {
        Some(spec) => crate::rf::mpm::is_d16_protocol(spec.wire_id),
        None => false,
    };
    #[cfg(feature = "dsm-fwd-prog")]
    let has_mpm_dsm_tools = current_proto == RfProtocol::Mpm
        && matches!(
            active_mpm_spec,
            Some(spec) if spec.wire_id == crate::rf::mpm::MPM_PROTO_DSM
        );
    #[cfg(not(feature = "dsm-fwd-prog"))]
    let has_mpm_dsm_tools = false;
    #[cfg(any(
        feature = "rx-cfg-access",
        feature = "rx-cfg-frsky-gyro",
        feature = "rx-cfg-hott"
    ))]
    #[allow(unused_variables)]
    let (rx_tools, rx_tool_count) =
        crate::rx_config::available_tools_for_model(&storage.active_model);

    #[derive(Copy, Clone, PartialEq, Eq)]
    enum MpmRow {
        Proto,
        Module,
        Status,
        Mode,
        Sub,
        ChMode,
        BindOpt,
        Bind,
        RxNum,
        FreqTune,
        AutoBind,
        LowPower,
        RangeCheck,
        Failsafe,
        #[cfg(feature = "dsm-fwd-prog")]
        DsmTools,
        #[cfg(any(
            feature = "rx-cfg-access",
            feature = "rx-cfg-frsky-gyro",
            feature = "rx-cfg-hott"
        ))]
        RxTool(u8),
    }

    let mut mpm_rows = [MpmRow::Proto; 17];
    let mut mpm_row_count = 0usize;
    {
        let mut push = |r: MpmRow| {
            mpm_rows[mpm_row_count] = r;
            mpm_row_count += 1;
        };
        push(MpmRow::Proto);
        push(MpmRow::Module);
        push(MpmRow::Status);
        push(MpmRow::Mode);
        if has_sub_opt {
            push(MpmRow::Sub);
        }
        if has_d16_opt {
            push(MpmRow::ChMode);
            push(MpmRow::BindOpt);
        }
        push(MpmRow::Bind);
        push(MpmRow::RxNum);
        push(MpmRow::FreqTune);
        push(MpmRow::AutoBind);
        push(MpmRow::LowPower);
        push(MpmRow::RangeCheck);
        push(MpmRow::Failsafe);
        #[cfg(feature = "dsm-fwd-prog")]
        if has_mpm_dsm_tools {
            push(MpmRow::DsmTools);
        }
        #[cfg(any(
            feature = "rx-cfg-access",
            feature = "rx-cfg-frsky-gyro",
            feature = "rx-cfg-hott"
        ))]
        for ti in 0..rx_tool_count {
            push(MpmRow::RxTool(ti as u8));
        }
        let _ = has_mpm_dsm_tools;
    }
    let mpm_row_at = |idx: usize| -> Option<MpmRow> {
        if idx < mpm_row_count {
            Some(mpm_rows[idx])
        } else {
            None
        }
    };

    #[cfg(feature = "rf-pxx2")]
    #[derive(Copy, Clone, PartialEq, Eq)]
    enum Pxx2Row {
        Proto,
        Module,
        Status,
        Mode,
        RegId,
        BindOpt,
        Bind,
        RxNum,
        RangeCheck,
        Failsafe,
        Tools,
    }

    #[cfg(feature = "rf-pxx2")]
    let pxx2_is_access = crate::rf::pxx2::IsrmSubProtocol::from_u8(
        storage.active_model.rx_serial_proto,
    )
    .is_access();
    #[cfg(feature = "rf-pxx2")]
    let mut pxx2_rows = [Pxx2Row::Proto; 11];
    #[cfg(feature = "rf-pxx2")]
    let mut pxx2_row_count = 0usize;
    #[cfg(feature = "rf-pxx2")]
    {
        let mut push = |r: Pxx2Row| {
            pxx2_rows[pxx2_row_count] = r;
            pxx2_row_count += 1;
        };
        push(Pxx2Row::Proto);
        if HAS_EXT_BAY {
            push(Pxx2Row::Module);
        }
        push(Pxx2Row::Status);
        push(Pxx2Row::Mode);
        if pxx2_is_access {
            push(Pxx2Row::RegId);
        } else {
            push(Pxx2Row::BindOpt);
        }
        push(Pxx2Row::Bind);
        push(Pxx2Row::RxNum);
        push(Pxx2Row::RangeCheck);
        push(Pxx2Row::Failsafe);
        push(Pxx2Row::Tools);
    }
    #[cfg(feature = "rf-pxx2")]
    let pxx2_row_at = |idx: usize| -> Option<Pxx2Row> {
        if idx < pxx2_row_count {
            Some(pxx2_rows[idx])
        } else {
            None
        }
    };

    // DSM / MPM / CC2500 always expose Module: Internal vs External Bay (selecting
    // hardware UART inversion on modded FS-i6X/FS-i6S bays as well as physical bay
    // routing on STM32F4 targets).
    const DSM_MOD_OFF: usize = 1;
    let item_count = match current_proto {
        #[cfg(any(feature = "rf-afhds2a", test))]
        RfProtocol::Afhds2a => 9,
        #[cfg(feature = "rf-crsf")]
        RfProtocol::Crsf => 7 + ext_off,
        #[cfg(feature = "rf-pxx2")]
        RfProtocol::Pxx2 => pxx2_row_count,
        #[cfg(any(feature = "rf-cc2500", feature = "rf-mpm"))]
        RfProtocol::Cc2500 | RfProtocol::Mpm => mpm_row_count,
        #[cfg(feature = "rf-dsm")]
        RfProtocol::Dsm => {
            // `[Forward Prog]` is the last row, so dropping it moves no other row.
            #[cfg(feature = "dsm-fwd-prog")]
            {
                if dsm_fwd_prog_available(storage) {
                    8 + DSM_MOD_OFF
                } else {
                    7 + DSM_MOD_OFF
                }
            }
            #[cfg(not(feature = "dsm-fwd-prog"))]
            {
                7 + DSM_MOD_OFF
            }
        }
        #[allow(unreachable_patterns)]
        _ => 1,
    };

    if ctrl.selected_item >= item_count {
        ctrl.selected_item = item_count.saturating_sub(1);
    }
    if ctrl.scroll_offset > ctrl.selected_item {
        ctrl.scroll_offset = ctrl.selected_item;
    }

    if keys.cancel {
        if ctrl.editing {
            ctrl.editing = false;
            buzzer.click();
        } else {
            ctrl.state = MenuState::ModelSetup;
            ctrl.selected_item = 6;
            ctrl.scroll_offset = 3;
            storage.active_model.set_mpm_range_check(false);
            crate::rf::set_rf_power(storage.active_model.rf_power);
            crate::rf::set_bind_mode(false);
            #[cfg(feature = "rf-pxx2")]
            crate::rf::pxx2::set_accst_bind(false);
            buzzer.click();
            return;
        }
    }

    if !ctrl.editing {
        widgets::navigate_4slot_list(
            &mut ctrl.selected_item,
            &mut ctrl.scroll_offset,
            item_count,
            keys.up,
            keys.down,
            buzzer,
        );

        if keys.ok {
            match (current_proto, ctrl.selected_item) {
                (_, 0) => {
                    // Enter edit mode for Protocol
                    ctrl.editing = true;
                    buzzer.click();
                }
                (RfProtocol::Afhds2a, 1) => {
                    ctrl.request_bind = true;
                    ctrl.state = MenuState::Closed;
                    buzzer.click();
                    return;
                }
                (RfProtocol::Afhds2a, 2) => {
                    buzzer.click();
                    let next_one_way = storage.active_model.afhds2a_one_way == 0;
                    storage.active_model.afhds2a_one_way = u8::from(next_one_way);
                    crate::rf::set_one_way(next_one_way);
                    if next_one_way {
                        storage.active_model.rx_id = 0xFFFF_FFFF;
                        crate::rf::set_rx_id(0xFFFF_FFFF);
                    }
                    storage::save_active_model(storage);
                }
                (RfProtocol::Afhds2a, 3) => {
                    buzzer.click();
                    storage.active_model.rf_power = (storage.active_model.rf_power + 1) % 4;
                    storage::save_active_model(storage);
                }
                (RfProtocol::Afhds2a, 4) => {
                    buzzer.click();
                    storage.active_model.servo_rate_hz = match storage.active_model.servo_rate_hz {
                        50 => 100,
                        100 => 200,
                        200 => 333,
                        333 => 400,
                        _ => 50,
                    };
                    storage::save_active_model(storage);
                }
                (RfProtocol::Afhds2a, 5) => {
                    buzzer.click();
                    storage.active_model.rx_out_mode = if storage.active_model.rx_out_mode == 0 {
                        1
                    } else {
                        0
                    };
                    storage::save_active_model(storage);
                }
                (RfProtocol::Afhds2a, 6) => {
                    buzzer.click();
                    storage.active_model.rx_serial_proto =
                        if storage.active_model.rx_serial_proto == 0 {
                            1
                        } else {
                            0
                        };
                    storage::save_active_model(storage);
                }
                (RfProtocol::Afhds2a, 7) => {
                    open_failsafe_setup(ctrl, storage, buzzer);
                    return;
                }
                (RfProtocol::Afhds2a, 8) => {
                    buzzer.click();
                    let next_rc = !storage.active_model.mpm_range_check();
                    storage.active_model.set_mpm_range_check(next_rc);
                    crate::rf::set_rf_power(if next_rc {
                        3
                    } else {
                        storage.active_model.rf_power
                    });
                }
                (RfProtocol::Crsf, item) => {
                    if has_ext_bay {
                        match item {
                            1 => {
                                buzzer.click();
                                let next_target = if storage.active_model.rf_module_target() == 0 { 1 } else { 0 };
                                storage.active_model.set_rf_module_target(next_target);
                                storage.active_model.crsf_baud = crate::uart::clamp_crsf_baud_idx(
                                    storage.active_model.crsf_baud,
                                    next_target != 0,
                                    storage.active_model.crsf_half_duplex != 0,
                                );
                                storage::save_active_model(storage);
                            }
                            2 => {
                                ctrl.editing = true;
                                buzzer.click();
                            }
                            3 => {
                                buzzer.click();
                                storage.active_model.crsf_half_duplex =
                                    if storage.active_model.crsf_half_duplex == 0 { 1 } else { 0 };
                                storage.active_model.crsf_baud = crate::uart::clamp_crsf_baud_idx(
                                    storage.active_model.crsf_baud,
                                    storage.active_model.rf_module_target() != 0,
                                    storage.active_model.crsf_half_duplex != 0,
                                );
                                storage::save_active_model(storage);
                            }
                            4 => {
                                buzzer.click();
                                storage.active_model.crsf_arm_mode =
                                    if storage.active_model.crsf_arm_mode == 0 { 1 } else { 0 };
                                storage::save_active_model(storage);
                            }
                            5 => {
                                ctrl.editing = true;
                                buzzer.click();
                            }
                            6 => {
                                open_failsafe_setup(ctrl, storage, buzzer);
                                return;
                            }
                            7 => {
                                buzzer.click();
                                crate::crsf::start_config();
                                ctrl.state = MenuState::CrsfSetup;
                                ctrl.selected_item = 0;
                                ctrl.scroll_offset = 0;
                                return;
                            }
                            _ => {}
                        }
                    } else {
                        match item {
                            1 => {
                                ctrl.editing = true;
                                buzzer.click();
                            }
                            2 => {
                                buzzer.click();
                                storage.active_model.crsf_half_duplex =
                                    if storage.active_model.crsf_half_duplex == 0 { 1 } else { 0 };
                                storage.active_model.crsf_baud = crate::uart::clamp_crsf_baud_idx(
                                    storage.active_model.crsf_baud,
                                    false,
                                    storage.active_model.crsf_half_duplex != 0,
                                );
                                storage::save_active_model(storage);
                            }
                            3 => {
                                buzzer.click();
                                storage.active_model.crsf_arm_mode =
                                    if storage.active_model.crsf_arm_mode == 0 { 1 } else { 0 };
                                storage::save_active_model(storage);
                            }
                            4 => {
                                ctrl.editing = true;
                                buzzer.click();
                            }
                            5 => {
                                open_failsafe_setup(ctrl, storage, buzzer);
                                return;
                            }
                            6 => {
                                buzzer.click();
                                crate::crsf::start_config();
                                ctrl.state = MenuState::CrsfSetup;
                                ctrl.selected_item = 0;
                                ctrl.scroll_offset = 0;
                                return;
                            }
                            _ => {}
                        }
                    }
                }
                (RfProtocol::Dsm | RfProtocol::Cc2500 | RfProtocol::Mpm, 1) => {
                    buzzer.click();
                    let next_target = if storage.active_model.rf_module_target() == 0 {
                        1
                    } else {
                        0
                    };
                    storage.active_model.set_rf_module_target(next_target);
                    storage::save_active_model(storage);
                }
                #[cfg(feature = "rf-dsm")]
                (RfProtocol::Dsm, idx) if idx == 1 + DSM_MOD_OFF => {
                    buzzer.click();
                    let native_bit = storage.active_model.dsm_sub_proto & crate::dsm::DSM_NATIVE_SERIAL_BIT;
                    let cur = DsmSubProtocol::from_u8(storage.active_model.dsm_sub_proto);
                    storage.active_model.dsm_sub_proto = (cur.next() as u8) | native_bit;
                    storage::save_active_model(storage);
                }
                #[cfg(feature = "rf-dsm")]
                (RfProtocol::Dsm, idx) if idx == 2 + DSM_MOD_OFF => {
                    buzzer.click();
                    storage.active_model.dsm_sub_proto ^= crate::dsm::DSM_NATIVE_SERIAL_BIT;
                    storage::save_active_model(storage);
                }
                (RfProtocol::Dsm, idx) if idx == 3 + DSM_MOD_OFF => {
                    buzzer.click();
                    let next_rx = (storage.active_model.mpm_rx_num() + 1) & 0x0F;
                    storage.active_model.set_mpm_rx_num(next_rx);
                    storage::save_active_model(storage);
                }
                (RfProtocol::Dsm, idx) if idx == 4 + DSM_MOD_OFF => {
                    buzzer.click();
                    ctrl.request_bind = true;
                    ctrl.state = MenuState::Closed;
                    return;
                }
                (RfProtocol::Dsm, idx) if idx == 5 + DSM_MOD_OFF => {
                    buzzer.click();
                    storage.active_model.rf_power = if storage.active_model.rf_power == 0 {
                        1
                    } else {
                        0
                    };
                    storage::save_active_model(storage);
                }
                (RfProtocol::Dsm, idx) if idx == 6 + DSM_MOD_OFF => {
                    open_failsafe_setup(ctrl, storage, buzzer);
                    return;
                }
                (RfProtocol::Dsm, idx) if idx == 7 + DSM_MOD_OFF => {
                    #[cfg(feature = "dsm-fwd-prog")]
                    {
                        ctrl.state = MenuState::DsmSetup;
                        ctrl.return_state = MenuState::RxSetup;
                        ctrl.selected_item = 0;
                        ctrl.scroll_offset = 0;
                        ctrl.waiting_release = true;
                        crate::dsm::start_forward_prog();
                        buzzer.click();
                        return;
                    }
                    #[cfg(not(feature = "dsm-fwd-prog"))]
                    {
                        buzzer.click();
                    }
                }
                #[cfg(any(feature = "rf-cc2500", feature = "rf-mpm"))]
                (RfProtocol::Cc2500 | RfProtocol::Mpm, idx) => match mpm_row_at(idx) {
                    Some(MpmRow::Mode | MpmRow::Sub | MpmRow::RxNum | MpmRow::FreqTune) => {
                        ctrl.editing = true;
                        buzzer.click();
                    }
                    Some(MpmRow::ChMode) => {
                        buzzer.click();
                        let next = !storage.active_model.mpm_ch8_mode();
                        storage.active_model.set_mpm_ch8_mode(next);
                        storage::save_active_model(storage);
                    }
                    Some(MpmRow::BindOpt) => {
                        buzzer.click();
                        let next_opt = (storage.active_model.mpm_d16_bind_opt() + 1) & 0x03;
                        storage.active_model.set_mpm_d16_bind_opt(next_opt);
                        storage::save_active_model(storage);
                    }
                    Some(MpmRow::Bind) => {
                        buzzer.click();
                        let next_bind = !crate::rf::is_binding();
                        crate::rf::set_bind_mode(next_bind);
                    }
                    Some(MpmRow::AutoBind) => {
                        buzzer.click();
                        let next = !storage.active_model.mpm_autobind();
                        storage.active_model.set_mpm_autobind(next);
                        storage::save_active_model(storage);
                    }
                    Some(MpmRow::LowPower) => {
                        buzzer.click();
                        let next = !storage.active_model.mpm_low_power();
                        storage.active_model.set_mpm_low_power(next);
                        storage::save_active_model(storage);
                    }
                    Some(MpmRow::RangeCheck) => {
                        buzzer.click();
                        let next_rc = !storage.active_model.mpm_range_check();
                        storage.active_model.set_mpm_range_check(next_rc);
                        storage.active_model.rf_power = if next_rc { 1 } else { 0 };
                        storage::save_active_model(storage);
                    }
                    Some(MpmRow::Failsafe) => {
                        open_failsafe_setup(ctrl, storage, buzzer);
                        return;
                    }
                    #[cfg(feature = "dsm-fwd-prog")]
                    Some(MpmRow::DsmTools) => {
                        ctrl.state = MenuState::DsmSetup;
                        ctrl.return_state = MenuState::RxSetup;
                        ctrl.selected_item = 0;
                        ctrl.scroll_offset = 0;
                        ctrl.waiting_release = true;
                        crate::dsm::start_forward_prog();
                        buzzer.click();
                        return;
                    }
                    #[cfg(any(
                        feature = "rx-cfg-access",
                        feature = "rx-cfg-frsky-gyro",
                        feature = "rx-cfg-hott"
                    ))]
                    Some(MpmRow::RxTool(ti)) => {
                        if let Some(kind) = rx_tools.get(ti as usize).and_then(|&k| k) {
                            ctrl.sub_idx = ctrl.selected_item;
                            ctrl.state = MenuState::RxConfig;
                            ctrl.return_state = MenuState::RxSetup;
                            ctrl.selected_item = 0;
                            ctrl.scroll_offset = 0;
                            ctrl.editing = false;
                            ctrl.waiting_release = true;
                            crate::rx_config::open_tool(kind, crate::time::millis());
                            buzzer.click();
                            return;
                        }
                    }
                    _ => {}
                },
                #[cfg(feature = "rf-pxx2")]
                (RfProtocol::Pxx2, idx) => match pxx2_row_at(idx) {
                    Some(Pxx2Row::Module) => {
                        buzzer.click();
                        let next_target = if storage.active_model.rf_module_target() == 0 {
                            1
                        } else {
                            0
                        };
                        storage.active_model.set_rf_module_target(next_target);
                        storage::save_active_model(storage);
                    }
                    Some(Pxx2Row::Status) => {
                        buzzer.click();
                        crate::rf::pxx2::request_hw_info();
                    }
                    Some(Pxx2Row::Mode | Pxx2Row::RxNum) => {
                        ctrl.editing = true;
                        buzzer.click();
                    }
                    Some(Pxx2Row::BindOpt) => {
                        buzzer.click();
                        let next_opt = (storage.active_model.mpm_d16_bind_opt() + 1) & 0x03;
                        storage.active_model.set_mpm_d16_bind_opt(next_opt);
                        storage::save_active_model(storage);
                    }
                    Some(Pxx2Row::Bind) => {
                        buzzer.click();
                        if pxx2_is_access {
                            ctrl.sub_idx = ctrl.selected_item;
                            ctrl.state = MenuState::Pxx2Setup;
                            ctrl.return_state = MenuState::RxSetup;
                            ctrl.page_idx = 0;
                            ctrl.selected_item = 4;
                            ctrl.scroll_offset = 1;
                            ctrl.waiting_release = true;
                            crate::ui::menu::screens::pxx2::reset_entry_state();
                            return;
                        } else {
                            let active = crate::rf::pxx2::is_binding_or_registering();
                            crate::rf::pxx2::set_accst_bind(!active);
                        }
                    }
                    Some(Pxx2Row::RangeCheck) => {
                        buzzer.click();
                        let next_rc = !storage.active_model.mpm_range_check();
                        storage.active_model.set_mpm_range_check(next_rc);
                        storage::save_active_model(storage);
                    }
                    Some(Pxx2Row::Failsafe) => {
                        open_failsafe_setup(ctrl, storage, buzzer);
                        return;
                    }
                    Some(Pxx2Row::Tools) => {
                        ctrl.sub_idx = ctrl.selected_item;
                        ctrl.state = MenuState::Pxx2Setup;
                        ctrl.return_state = MenuState::RxSetup;
                        ctrl.page_idx = 0;
                        ctrl.selected_item = 0;
                        ctrl.scroll_offset = 0;
                        ctrl.waiting_release = true;
                        crate::ui::menu::screens::pxx2::reset_entry_state();
                        buzzer.click();
                        return;
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    } else {
        // Editing Phase
        let is_mpm_family = cfg!(any(feature = "rf-cc2500", feature = "rf-mpm"))
            && matches!(current_proto, RfProtocol::Cc2500 | RfProtocol::Mpm);
        match ctrl.selected_item {
            0 => {
                if keys.up {
                    let next = ActiveBoard::next_protocol(storage.active_model.rf_protocol);
                    storage.active_model.rf_protocol = next as u8;
                    buzzer.play_tone(2200, 30);
                } else if keys.down {
                    let prev = ActiveBoard::prev_protocol(storage.active_model.rf_protocol);
                    storage.active_model.rf_protocol = prev as u8;
                    buzzer.play_tone(2200, 30);
                }
            }
            idx if current_proto == RfProtocol::Crsf && idx == 1 + ext_off => {
                let ext = has_ext_bay && storage.active_model.rf_module_target() != 0;
                let hd = storage.active_model.crsf_half_duplex != 0;
                let max_baud = crate::uart::max_crsf_baud_idx(ext, hd);
                let cur = crate::uart::clamp_crsf_baud_idx(storage.active_model.crsf_baud, ext, hd);
                if keys.up {
                    storage.active_model.crsf_baud = if cur >= max_baud { 0 } else { cur + 1 };
                    buzzer.play_tone(2200, 30);
                } else if keys.down {
                    storage.active_model.crsf_baud = if cur > 0 { cur - 1 } else { max_baud };
                    buzzer.play_tone(2200, 30);
                }
            }
            idx if current_proto == RfProtocol::Crsf && idx == 4 + ext_off => {
                let cur = storage.active_model.crsf_rx_num();
                if keys.up {
                    storage.active_model.set_crsf_rx_num((cur + 1) & 0x3F);
                    buzzer.play_tone(2200, 30);
                } else if keys.down {
                    storage.active_model.set_crsf_rx_num(cur.wrapping_sub(1) & 0x3F);
                    buzzer.play_tone(2200, 30);
                }
            }
            idx if is_mpm_family && mpm_row_at(idx) == Some(MpmRow::Mode) => {
                #[cfg(feature = "rf-mpm")]
                if current_proto == RfProtocol::Mpm {
                    let cur = crate::rf::mpm::MpmProtocol::from_u8(
                        storage.active_model.rx_serial_proto,
                    );
                    if keys.up {
                        let next = cur.next();
                        storage.active_model.rx_serial_proto = next.as_u8();
                        storage.active_model.rx_out_mode = next.default_sub_proto();
                        buzzer.play_tone(2200, 30);
                    } else if keys.down {
                        let prev = cur.prev();
                        storage.active_model.rx_serial_proto = prev.as_u8();
                        storage.active_model.rx_out_mode = prev.default_sub_proto();
                        buzzer.play_tone(2200, 30);
                    }
                }
                #[cfg(feature = "rf-cc2500")]
                if current_proto == RfProtocol::Cc2500 {
                    let cur = crate::rf::cc2500::Cc2500Protocol::from_u8(
                        storage.active_model.rx_serial_proto,
                    );
                    if keys.up {
                        let next = cur.next();
                        storage.active_model.rx_serial_proto = next as u8;
                        storage.active_model.rx_out_mode = next.default_sub_proto();
                        buzzer.play_tone(2200, 30);
                    } else if keys.down {
                        let prev = cur.prev();
                        storage.active_model.rx_serial_proto = prev as u8;
                        storage.active_model.rx_out_mode = prev.default_sub_proto();
                        buzzer.play_tone(2200, 30);
                    }
                }
            }
            idx if is_mpm_family && mpm_row_at(idx) == Some(MpmRow::Sub) => {
                let n = mpm_subs.len() as u8;
                if n > 1 {
                    let cur = storage.active_model.rx_out_mode % n;
                    if keys.up {
                        storage.active_model.rx_out_mode = (cur + 1) % n;
                        buzzer.play_tone(2200, 30);
                    } else if keys.down {
                        storage.active_model.rx_out_mode = (cur + n - 1) % n;
                        buzzer.play_tone(2200, 30);
                    }
                }
            }
            idx if is_mpm_family && mpm_row_at(idx) == Some(MpmRow::RxNum) => {
                let cur = storage.active_model.mpm_rx_num();
                if keys.up {
                    storage.active_model.set_mpm_rx_num((cur + 1) & 0x0F);
                    buzzer.play_tone(2200, 30);
                } else if keys.down {
                    storage.active_model.set_mpm_rx_num(cur.wrapping_sub(1) & 0x0F);
                    buzzer.play_tone(2200, 30);
                }
            }
            idx if is_mpm_family && mpm_row_at(idx) == Some(MpmRow::FreqTune) => {
                let cur = storage.active_model.mpm_freq_tune();
                if keys.up {
                    storage.active_model.set_mpm_freq_tune(cur.saturating_add(1));
                    buzzer.play_tone(2200, 30);
                } else if keys.down {
                    storage.active_model.set_mpm_freq_tune(cur.saturating_sub(1));
                    buzzer.play_tone(2200, 30);
                }
            }
            #[cfg(feature = "rf-pxx2")]
            idx if current_proto == RfProtocol::Pxx2 && pxx2_row_at(idx) == Some(Pxx2Row::Mode) => {
                let cur = crate::rf::pxx2::IsrmSubProtocol::from_u8(
                    storage.active_model.rx_serial_proto,
                );
                if keys.up {
                    storage.active_model.rx_serial_proto = cur.next() as u8;
                    buzzer.play_tone(2200, 30);
                } else if keys.down {
                    storage.active_model.rx_serial_proto = cur.prev() as u8;
                    buzzer.play_tone(2200, 30);
                }
            }
            #[cfg(feature = "rf-pxx2")]
            idx if current_proto == RfProtocol::Pxx2
                && pxx2_row_at(idx) == Some(Pxx2Row::RxNum) =>
            {
                let cur = storage.active_model.crsf_rx_num();
                if keys.up {
                    storage.active_model.set_crsf_rx_num((cur + 1) & 0x3F);
                    buzzer.play_tone(2200, 30);
                } else if keys.down {
                    storage.active_model.set_crsf_rx_num(cur.wrapping_sub(1) & 0x3F);
                    buzzer.play_tone(2200, 30);
                }
            }
            _ => {}
        }

        if keys.ok {
            ctrl.editing = false;
            storage::save_storage(storage);
            buzzer.click();
        }
    }

    widgets::draw_header(lcd, "PROTOCOL SETUP");

    match current_proto {
        RfProtocol::Afhds2a => {
            for slot in 0..4 {
                let idx = ctrl.scroll_offset + slot;
                if idx >= item_count {
                    break;
                }
                render_afhds_row(
                    lcd,
                    slot,
                    idx,
                    idx == ctrl.selected_item,
                    ctrl.editing,
                    storage,
                );
            }
            let footer = if ctrl.editing {
                "[OK] Save   [UP/DN] Change"
            } else if ctrl.selected_item == 1 {
                "[OK] Start Bind   [ESC] Exit"
            } else if ctrl.selected_item == 7 {
                "[OK] Open Config  [ESC] Exit"
            } else if ctrl.selected_item >= 2 {
                "[OK] Toggle/Cycle [ESC] Exit"
            } else {
                "[OK] Edit   [ESC] Exit"
            };
            widgets::draw_footer(lcd, footer);
        }
        RfProtocol::Crsf => {
            for slot in 0..4 {
                let idx = ctrl.scroll_offset + slot;
                if idx >= item_count {
                    break;
                }
                render_crsf_row(
                    lcd,
                    slot,
                    idx,
                    idx == ctrl.selected_item,
                    ctrl.editing,
                    storage,
                );
            }
            let footer = if ctrl.editing {
                "[OK] Save   [UP/DN] Change"
            } else if has_ext_bay && ctrl.selected_item == 1 {
                "[OK] Toggle Module [ESC] Exit"
            } else if ctrl.selected_item == 2 + ext_off || ctrl.selected_item == 3 + ext_off {
                "[OK] Toggle Mode  [ESC] Exit"
            } else if ctrl.selected_item == 5 + ext_off || ctrl.selected_item == 6 + ext_off {
                "[OK] Open Config  [ESC] Exit"
            } else {
                "[OK] Edit   [ESC] Exit"
            };
            widgets::draw_footer(lcd, footer);
        }
        #[cfg(any(feature = "rf-cc2500", feature = "rf-mpm"))]
        RfProtocol::Cc2500 | RfProtocol::Mpm => {
            for slot in 0..4 {
                let idx = ctrl.scroll_offset + slot;
                if idx >= item_count {
                    break;
                }
                let Some(row) = mpm_row_at(idx) else {
                    continue;
                };
                match row {
                    MpmRow::Proto => {
                        let proto_val =
                            match (current_proto, ctrl.editing && idx == ctrl.selected_item) {
                                (RfProtocol::Mpm, true) => "[MPM 4-in-1]",
                                (RfProtocol::Mpm, false) => "MPM 4-in-1",
                                (_, true) => "[CC2500]",
                                (_, false) => "CC2500",
                            };
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "Proto:",
                            Some(proto_val),
                        );
                    }
                    MpmRow::Module => {
                        let target_str = if storage.active_model.rf_module_target() == 0 {
                            "Internal"
                        } else if has_ext_bay {
                            "External (Bay)"
                        } else {
                            "Ext Bay (Inv)"
                        };
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "Module:",
                            Some(target_str),
                        );
                    }
                    MpmRow::Status => {
                        let mt = crate::rf::mpm::get_telemetry();
                        let mut buf = [0u8; 20];
                        let status_str = if mt.has_module_status {
                            let mut pos = 0;
                            buf[pos] = b'v';
                            pos += 1;
                            for (i, &v) in mt.fw_ver.iter().enumerate() {
                                if i > 0 && pos < buf.len() {
                                    buf[pos] = b'.';
                                    pos += 1;
                                }
                                if v >= 100 && pos < buf.len() {
                                    buf[pos] = b'0' + (v / 100);
                                    pos += 1;
                                }
                                if v >= 10 && pos < buf.len() {
                                    buf[pos] = b'0' + ((v / 10) % 10);
                                    pos += 1;
                                }
                                if pos < buf.len() {
                                    buf[pos] = b'0' + (v % 10);
                                    pos += 1;
                                }
                            }
                            if (mt.status_flags & 0x04) == 0 && pos + 4 <= buf.len() {
                                buf[pos..pos + 4].copy_from_slice(b" INV");
                                pos += 4;
                            }
                            core::str::from_utf8(&buf[..pos]).unwrap_or("OK")
                        } else {
                            "No Telem"
                        };
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "Status:",
                            Some(status_str),
                        );
                    }
                    MpmRow::Mode => {
                        let proto_name = match current_proto {
                            #[cfg(feature = "rf-mpm")]
                            RfProtocol::Mpm => crate::rf::mpm::MpmProtocol::from_u8(
                                storage.active_model.rx_serial_proto,
                            )
                            .name(),
                            #[cfg(feature = "rf-cc2500")]
                            RfProtocol::Cc2500 => crate::rf::cc2500::Cc2500Protocol::from_u8(
                                storage.active_model.rx_serial_proto,
                            )
                            .name(),
                            _ => "",
                        };
                        let mut buf = [0u8; 16];
                        let val_str = if ctrl.editing && idx == ctrl.selected_item {
                            let s = proto_name.as_bytes();
                            let len = s.len().min(14);
                            buf[0] = b'[';
                            buf[1..1 + len].copy_from_slice(&s[..len]);
                            buf[1 + len] = b']';
                            core::str::from_utf8(&buf[..2 + len]).unwrap_or(proto_name)
                        } else {
                            proto_name
                        };
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "Mode:",
                            Some(val_str),
                        );
                    }
                    MpmRow::Sub => {
                        let sub_idx = if let Some(spec) = active_mpm_spec {
                            crate::rf::mpm::resolve_sub_proto(
                                spec,
                                storage.active_model.rx_out_mode,
                                false,
                            ) as usize
                        } else {
                            0
                        };
                        let sub_name = mpm_subs.get(sub_idx).copied().unwrap_or("Default");
                        let mut buf = [0u8; 16];
                        let val_str = if ctrl.editing && idx == ctrl.selected_item {
                            let s = sub_name.as_bytes();
                            let len = s.len().min(14);
                            buf[0] = b'[';
                            buf[1..1 + len].copy_from_slice(&s[..len]);
                            buf[1 + len] = b']';
                            core::str::from_utf8(&buf[..2 + len]).unwrap_or(sub_name)
                        } else {
                            sub_name
                        };
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "Sub:",
                            Some(val_str),
                        );
                    }
                    MpmRow::ChMode => {
                        let ch_str = if storage.active_model.mpm_ch8_mode() {
                            "CH_8 (1-8)"
                        } else {
                            "CH_16 (1-16)"
                        };
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "Ch. Mode:",
                            Some(ch_str),
                        );
                    }
                    MpmRow::BindOpt => {
                        let opt_str = crate::rf::mpm::d16_bind_opt_name(
                            storage.active_model.mpm_d16_bind_opt(),
                        );
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "Bind Opt:",
                            Some(opt_str),
                        );
                    }
                    MpmRow::Bind => {
                        let bind_lbl = if crate::rf::is_binding() {
                            "[Binding... (OK)]"
                        } else {
                            "[Bind Receiver]"
                        };
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            bind_lbl,
                            None,
                        );
                    }
                    MpmRow::RxNum => {
                        let rx_num = storage.active_model.mpm_rx_num();
                        let mut buf = [0u8; 8];
                        let val_str = if ctrl.editing && idx == ctrl.selected_item {
                            buf[0] = b'[';
                            buf[1] = b'0' + (rx_num / 10);
                            buf[2] = b'0' + (rx_num % 10);
                            buf[3] = b']';
                            core::str::from_utf8(&buf[..4]).unwrap_or("[00]")
                        } else {
                            buf[0] = b'0' + (rx_num / 10);
                            buf[1] = b'0' + (rx_num % 10);
                            core::str::from_utf8(&buf[..2]).unwrap_or("00")
                        };
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "RX Num:",
                            Some(val_str),
                        );
                    }
                    MpmRow::FreqTune => {
                        let tune = storage.active_model.mpm_freq_tune();
                        let abs = tune.unsigned_abs();
                        let mut buf = [0u8; 8];
                        let mut pos = 0;
                        if ctrl.editing && idx == ctrl.selected_item {
                            buf[pos] = b'[';
                            pos += 1;
                        }
                        if tune < 0 {
                            buf[pos] = b'-';
                            pos += 1;
                        } else if tune > 0 {
                            buf[pos] = b'+';
                            pos += 1;
                        }
                        if abs >= 100 {
                            buf[pos] = b'0' + (abs / 100);
                            pos += 1;
                        }
                        if abs >= 10 {
                            buf[pos] = b'0' + ((abs / 10) % 10);
                            pos += 1;
                        }
                        buf[pos] = b'0' + (abs % 10);
                        pos += 1;
                        if ctrl.editing && idx == ctrl.selected_item {
                            buf[pos] = b']';
                            pos += 1;
                        }
                        let val_str = core::str::from_utf8(&buf[..pos]).unwrap_or("0");
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "Freq Tune:",
                            Some(val_str),
                        );
                    }
                    MpmRow::AutoBind => {
                        let ab_str = if storage.active_model.mpm_autobind() {
                            "ON"
                        } else {
                            "OFF"
                        };
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "AutoBind:",
                            Some(ab_str),
                        );
                    }
                    MpmRow::LowPower => {
                        let lp_str = if storage.active_model.mpm_low_power() {
                            "ON"
                        } else {
                            "OFF"
                        };
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "Low Pwr:",
                            Some(lp_str),
                        );
                    }
                    MpmRow::RangeCheck => {
                        let pwr_str = if storage.active_model.mpm_range_check() {
                            "ON (LOW)"
                        } else {
                            "OFF"
                        };
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "Range Check:",
                            Some(pwr_str),
                        );
                    }
                    MpmRow::Failsafe => {
                        let supports_fs = active_mpm_spec
                            .map(|s| crate::rf::mpm::supports_failsafe(s.wire_id))
                            .unwrap_or(false);
                        let fs_str = if !supports_fs {
                            "RX/Bind >"
                        } else {
                            match storage.active_model.failsafe_mode {
                                storage::FAILSAFE_MODE_CUSTOM => "Custom >",
                                storage::FAILSAFE_MODE_NOPULSE => "NoPulse >",
                                storage::FAILSAFE_MODE_RECEIVER => "RX >",
                                _ => "Hold >",
                            }
                        };
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "Failsafe:",
                            Some(fs_str),
                        );
                    }
                    #[cfg(feature = "dsm-fwd-prog")]
                    MpmRow::DsmTools => {
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "DSM Tools:",
                            Some("[Fwd Prog]"),
                        );
                    }
                    #[cfg(any(
                        feature = "rx-cfg-access",
                        feature = "rx-cfg-frsky-gyro",
                        feature = "rx-cfg-hott"
                    ))]
                    MpmRow::RxTool(ti) => {
                        let lbl = rx_tools
                            .get(ti as usize)
                            .and_then(|&k| k)
                            .map(|k| k.menu_label())
                            .unwrap_or("[RX Config]");
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            lbl,
                            Some(">"),
                        );
                    }
                }
            }
            let footer = if ctrl.editing {
                "[OK] Save   [UP/DN] Change"
            } else {
                match mpm_row_at(ctrl.selected_item) {
                    Some(MpmRow::Module) => "[OK] Toggle Module [ESC] Exit",
                    Some(MpmRow::Bind) => "[OK] Start Bind   [ESC] Exit",
                    Some(MpmRow::Failsafe) => "[OK] Open Config  [ESC] Exit",
                    Some(
                        MpmRow::ChMode
                        | MpmRow::BindOpt
                        | MpmRow::AutoBind
                        | MpmRow::LowPower
                        | MpmRow::RangeCheck,
                    ) => "[OK] Toggle       [ESC] Exit",
                    #[cfg(feature = "dsm-fwd-prog")]
                    Some(MpmRow::DsmTools) => "[OK] Open FwdProg [ESC] Exit",
                    _ => "[OK] Edit         [ESC] Exit",
                }
            };
            widgets::draw_footer(lcd, footer);
        }
        #[cfg(feature = "rf-dsm")]
        RfProtocol::Dsm => {
            for slot in 0..4 {
                let idx = ctrl.scroll_offset + slot;
                if idx >= item_count {
                    break;
                }
                if idx == 0 {
                    let proto_val = if ctrl.editing && idx == ctrl.selected_item {
                        "[SPEKTRUM DSM]"
                    } else {
                        "SPEKTRUM DSM"
                    };
                    widgets::draw_list_row_right(
                        lcd,
                        slot,
                        idx == ctrl.selected_item,
                        "Proto:",
                        Some(proto_val),
                    );
                    continue;
                }
                if idx == 1 {
                    let target_str = if storage.active_model.rf_module_target() == 0 {
                        "Internal"
                    } else if has_ext_bay {
                        "External (Bay)"
                    } else {
                        "Ext Bay (Inv)"
                    };
                    widgets::draw_list_row_right(
                        lcd,
                        slot,
                        idx == ctrl.selected_item,
                        "Module:",
                        Some(target_str),
                    );
                    continue;
                }
                match idx - DSM_MOD_OFF {
                    1 => {
                        let sub = DsmSubProtocol::from_u8(storage.active_model.dsm_sub_proto);
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "Mode:",
                            Some(sub.name()),
                        );
                    }
                    2 => {
                        let bus_str = if crate::dsm::is_native_serial(storage.active_model.dsm_sub_proto) {
                            "Native 125k"
                        } else {
                            "MPM 100k"
                        };
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "Bus:",
                            Some(bus_str),
                        );
                    }
                    3 => {
                        let rx_num = storage.active_model.mpm_rx_num();
                        let buf = [b'0' + (rx_num / 10), b'0' + (rx_num % 10)];
                        let rx_str = core::str::from_utf8(&buf).unwrap_or("00");
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "RX Num:",
                            Some(rx_str),
                        );
                    }
                    4 => {
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "[Bind DSM Receiver]",
                            None,
                        );
                    }
                    5 => {
                        let pwr = if storage.active_model.rf_power == 0 {
                            "NORMAL"
                        } else {
                            "RANGE TEST"
                        };
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "Power:",
                            Some(pwr),
                        );
                    }
                    6 => {
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "Failsafe:",
                            Some("RX/Bind >"),
                        );
                    }
                    7 => {
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            idx == ctrl.selected_item,
                            "[Forward Prog]",
                            Some(">"),
                        );
                    }
                    _ => {}
                }
            }
            let footer = if ctrl.editing {
                "[OK] Save   [UP/DN] Change"
            } else if ctrl.selected_item == 1 {
                "[OK] Toggle Module [ESC] Exit"
            } else if ctrl.selected_item == 1 + DSM_MOD_OFF
                || ctrl.selected_item == 2 + DSM_MOD_OFF
                || ctrl.selected_item == 3 + DSM_MOD_OFF
                || ctrl.selected_item == 5 + DSM_MOD_OFF
            {
                "[OK] Cycle Mode   [ESC] Exit"
            } else if ctrl.selected_item == 4 + DSM_MOD_OFF {
                "[OK] Start Bind   [ESC] Exit"
            } else if ctrl.selected_item == 6 + DSM_MOD_OFF
                || ctrl.selected_item == 7 + DSM_MOD_OFF
            {
                "[OK] Open Config  [ESC] Exit"
            } else {
                "[OK] Edit   [ESC] Exit"
            };
            widgets::draw_footer(lcd, footer);
        }
        #[cfg(feature = "rf-pxx2")]
        RfProtocol::Pxx2 => {
            let snap = crate::rf::pxx2::snapshot();
            for slot in 0..4 {
                let idx = ctrl.scroll_offset + slot;
                if idx >= item_count {
                    break;
                }
                let Some(row) = pxx2_row_at(idx) else {
                    continue;
                };
                let is_sel = idx == ctrl.selected_item;
                match row {
                    Pxx2Row::Proto => {
                        let val = if ctrl.editing && is_sel {
                            "[ISRM PXX2]"
                        } else {
                            "ISRM PXX2"
                        };
                        widgets::draw_list_row_right(lcd, slot, is_sel, "Proto:", Some(val));
                    }
                    Pxx2Row::Module => {
                        let tgt = if storage.active_model.rf_module_target() == 0 {
                            "Internal"
                        } else {
                            "External Bay"
                        };
                        widgets::draw_list_row_right(lcd, slot, is_sel, "Module:", Some(tgt));
                    }
                    Pxx2Row::Status => {
                        if snap.hw_info.valid {
                            let mut sbuf = [b' '; 18];
                            let mname = snap.hw_info.module_name().as_bytes();
                            let reg = snap.hw_info.variant.short_name().as_bytes();
                            let mlen = mname.len().min(10);
                            sbuf[..mlen].copy_from_slice(&mname[..mlen]);
                            sbuf[mlen] = b' ';
                            let rlen = reg.len().min(18 - (mlen + 1));
                            sbuf[mlen + 1..mlen + 1 + rlen].copy_from_slice(&reg[..rlen]);
                            let status = ascii_as_str(&sbuf[..mlen + 1 + rlen]);
                            widgets::draw_list_row_right(lcd, slot, is_sel, "ISRM:", Some(status));
                        } else {
                            widgets::draw_list_row_right(
                                lcd,
                                slot,
                                is_sel,
                                "ISRM:",
                                Some("WAIT/POLL"),
                            );
                        }
                    }
                    Pxx2Row::Mode => {
                        let sub = crate::rf::pxx2::IsrmSubProtocol::from_u8(
                            storage.active_model.rx_serial_proto,
                        );
                        let mut buf = [b' '; 16];
                        let s = if ctrl.editing && is_sel {
                            let b = sub.name().as_bytes();
                            let n = b.len().min(14);
                            buf[0] = b'[';
                            buf[1..1 + n].copy_from_slice(&b[..n]);
                            buf[1 + n] = b']';
                            ascii_as_str(&buf[..n + 2])
                        } else {
                            sub.name()
                        };
                        widgets::draw_list_row_right(lcd, slot, is_sel, "Mode:", Some(s));
                    }
                    Pxx2Row::RegId => {
                        let reg_id = crate::rf::pxx2::format_reg_id(crate::rf::pxx2::radio_tx_id());
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            is_sel,
                            "Reg ID:",
                            Some(ascii_as_str(&reg_id)),
                        );
                    }
                    Pxx2Row::BindOpt => {
                        let opt = crate::rf::mpm::d16_bind_opt_name(
                            storage.active_model.mpm_d16_bind_opt(),
                        );
                        widgets::draw_list_row_right(lcd, slot, is_sel, "Bind Opt:", Some(opt));
                    }
                    Pxx2Row::Bind => {
                        if pxx2_is_access {
                            widgets::draw_list_row_right(
                                lcd,
                                slot,
                                is_sel,
                                "[Reg / Bind]",
                                Some(">"),
                            );
                        } else {
                            let lbl = if crate::rf::pxx2::is_binding_or_registering() {
                                "[BINDING...]"
                            } else {
                                "[Bind ACCST]"
                            };
                            widgets::draw_list_row_right(lcd, slot, is_sel, lbl, None);
                        }
                    }
                    Pxx2Row::RxNum => {
                        let mut buf = [0u8; 6];
                        let n = storage.active_model.crsf_rx_num();
                        let s = if ctrl.editing && is_sel {
                            buf[0] = b'[';
                            let len = if n >= 10 {
                                crate::ui::format::write_dec2(n, &mut buf[1..3]);
                                2
                            } else {
                                buf[1] = b'0' + n;
                                1
                            };
                            buf[1 + len] = b']';
                            ascii_as_str(&buf[..len + 2])
                        } else if n >= 10 {
                            crate::ui::format::write_dec2(n, &mut buf[0..2]);
                            ascii_as_str(&buf[..2])
                        } else {
                            buf[0] = b'0' + n;
                            ascii_as_str(&buf[..1])
                        };
                        widgets::draw_list_row_right(lcd, slot, is_sel, "RX Num:", Some(s));
                    }
                    Pxx2Row::RangeCheck => {
                        let rc = if storage.active_model.mpm_range_check() {
                            "ACTIVE"
                        } else {
                            "OFF"
                        };
                        widgets::draw_list_row_right(lcd, slot, is_sel, "Range Chk:", Some(rc));
                    }
                    Pxx2Row::Failsafe => {
                        let fs_lbl = match storage.active_model.failsafe_mode {
                            storage::FAILSAFE_MODE_CUSTOM => "Custom >",
                            storage::FAILSAFE_MODE_NOPULSE => "NoPulses >",
                            storage::FAILSAFE_MODE_RECEIVER => "Receiver >",
                            _ => "Hold >",
                        };
                        widgets::draw_list_row_right(lcd, slot, is_sel, "Failsafe:", Some(fs_lbl));
                    }
                    Pxx2Row::Tools => {
                        widgets::draw_list_row_right(
                            lcd,
                            slot,
                            is_sel,
                            "[ISRM / RX Tools]",
                            Some(">"),
                        );
                    }
                }
            }
            let footer = if ctrl.editing {
                "[OK] Save   [UP/DN] Change"
            } else {
                match pxx2_row_at(ctrl.selected_item) {
                    Some(Pxx2Row::Module) => "[OK] Toggle Module [ESC] Exit",
                    Some(Pxx2Row::Status) => "[OK] Poll ISRM    [ESC] Exit",
                    Some(Pxx2Row::BindOpt | Pxx2Row::RangeCheck) => {
                        "[OK] Toggle/Cycle [ESC] Exit"
                    }
                    Some(Pxx2Row::Bind) => "[OK] Bind/Reg     [ESC] Exit",
                    Some(Pxx2Row::Failsafe | Pxx2Row::Tools) => "[OK] Open Config  [ESC] Exit",
                    _ => "[OK] Edit   [ESC] Exit",
                }
            };
            widgets::draw_footer(lcd, footer);
        }
        #[allow(unreachable_patterns)]
        _ => {}
    }
}

#[inline(never)]
fn render_afhds_row(
    lcd: &mut St7567,
    slot: usize,
    idx: usize,
    is_sel: bool,
    editing: bool,
    storage: &RadioStorage,
) {
    match idx {
        0 => {
            let val_str = if editing && is_sel {
                "[AFHDS 2A]"
            } else {
                "AFHDS 2A"
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "Proto:", Some(val_str));
        }
        1 => {
            if storage.active_model.afhds2a_one_way != 0 {
                widgets::draw_list_row_right(lcd, slot, is_sel, "[Bind: 1-Way A3]", None);
            } else {
                let mut hex_buf = [b'0'; 8];
                u32_to_hex(storage.active_model.rx_id, &mut hex_buf);
                let mut bind_buf = *b"[Bind: 00000000]";
                bind_buf[7..15].copy_from_slice(&hex_buf);
                let bind_str = ascii_as_str(&bind_buf);
                widgets::draw_list_row_right(lcd, slot, is_sel, bind_str, None);
            }
        }
        2 => {
            let link_str = if storage.active_model.afhds2a_one_way != 0 {
                "1-Way (A3)"
            } else {
                "2-Way (Tlm)"
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "Link:", Some(link_str));
        }
        3 => {
            let pwr_str = match storage.active_model.rf_power {
                0 => "100mW (HI)",
                1 => "10mW (MID)",
                2 => "1mW (LOW)",
                3 => "100uW (TST)",
                _ => "100mW (HI)",
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "Power:", Some(pwr_str));
        }
        4 => {
            let mut hz_buf = [0u8; 8];
            let hz_str = format_servo_hz(storage.active_model.servo_rate_hz, &mut hz_buf);
            widgets::draw_list_row_right(lcd, slot, is_sel, "Servo Hz:", Some(hz_str));
        }
        5 => {
            let out_str = if storage.active_model.rx_out_mode == 0 {
                "PWM"
            } else {
                "PPM"
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "RX Out:", Some(out_str));
        }
        6 => {
            let serial_str = if storage.active_model.rx_serial_proto == 0 {
                "i-BUS"
            } else {
                "S.BUS"
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "Serial:", Some(serial_str));
        }
        7 => {
            let fs_str = if storage.active_model.failsafe_mode == storage::FAILSAFE_MODE_CUSTOM {
                "Custom >"
            } else {
                "Hold >"
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "Failsafe:", Some(fs_str));
        }
        8 => {
            let rc_str = if storage.active_model.mpm_range_check() {
                "ACTIVE"
            } else {
                "OFF"
            };
            widgets::draw_list_row_right(lcd, slot, is_sel, "Range Test:", Some(rc_str));
        }
        _ => {}
    }
}

#[inline(never)]
fn render_crsf_row(
    lcd: &mut St7567,
    slot: usize,
    idx: usize,
    is_sel: bool,
    editing: bool,
    storage: &RadioStorage,
) {
    let has_ext = ActiveBoard::HAS_EXTERNAL_MODULE_BAY;
    if has_ext {
        match idx {
            0 => {
                let proto_val = if editing && is_sel { "[CRSF]" } else { "CRSF" };
                widgets::draw_list_row_right(lcd, slot, is_sel, "Proto:", Some(proto_val));
            }
            1 => {
                let target_str = if storage.active_model.rf_module_target() == 0 {
                    "Internal"
                } else {
                    "External (Bay)"
                };
                widgets::draw_list_row_right(lcd, slot, is_sel, "Module:", Some(target_str));
            }
            2 => {
                let baud_idx = crate::uart::clamp_crsf_baud_idx(
                    storage.active_model.crsf_baud,
                    storage.active_model.rf_module_target() != 0,
                    storage.active_model.crsf_half_duplex != 0,
                ) as usize;
                let name = crate::uart::CRSF_BAUD_MENU_NAMES[baud_idx];
                if editing && is_sel {
                    let mut b_buf = [0u8; 20];
                    b_buf[0] = b'[';
                    let len = name.len().min(18);
                    b_buf[1..1 + len].copy_from_slice(&name.as_bytes()[..len]);
                    b_buf[1 + len] = b']';
                    let s = ascii_as_str(&b_buf[..2 + len]);
                    widgets::draw_list_row_right(lcd, slot, is_sel, "Baud:", Some(s));
                } else {
                    widgets::draw_list_row_right(lcd, slot, is_sel, "Baud:", Some(name));
                }
            }
            3 => {
                let duplex_val = if storage.active_model.crsf_half_duplex == 0 {
                    "Full (2W)"
                } else {
                    "Half (1W)"
                };
                widgets::draw_list_row_right(lcd, slot, is_sel, "Duplex:", Some(duplex_val));
            }
            4 => {
                let arm_val = if storage.active_model.crsf_arm_mode == 0 {
                    "CH5 (Std)"
                } else {
                    "Switch"
                };
                widgets::draw_list_row_right(lcd, slot, is_sel, "Arm Mode:", Some(arm_val));
            }
            5 => {
                let rx_num = storage.active_model.crsf_rx_num();
                let mut buf = [0u8; 4];
                let val_str = if editing && is_sel {
                    buf[0] = b'[';
                    buf[1] = b'0' + (rx_num / 10);
                    buf[2] = b'0' + (rx_num % 10);
                    buf[3] = b']';
                    ascii_as_str(&buf)
                } else {
                    buf[0] = b'0' + (rx_num / 10);
                    buf[1] = b'0' + (rx_num % 10);
                    ascii_as_str(&buf[..2])
                };
                widgets::draw_list_row_right(lcd, slot, is_sel, "RX Num:", Some(val_str));
            }
            6 => {
                widgets::draw_list_row_right(lcd, slot, is_sel, "Failsafe:", Some("RX / FC >"));
            }
            7 => {
                widgets::draw_list_row_right(lcd, slot, is_sel, "[Configure Module]", None);
            }
            _ => {}
        }
    } else {
        match idx {
            0 => {
                let proto_val = if editing && is_sel { "[CRSF]" } else { "CRSF" };
                widgets::draw_list_row_right(lcd, slot, is_sel, "Proto:", Some(proto_val));
            }
            1 => {
                let baud_idx = crate::uart::clamp_crsf_baud_idx(
                    storage.active_model.crsf_baud,
                    false,
                    storage.active_model.crsf_half_duplex != 0,
                ) as usize;
                let name = crate::uart::CRSF_BAUD_MENU_NAMES[baud_idx];
                if editing && is_sel {
                    let mut b_buf = [0u8; 20];
                    b_buf[0] = b'[';
                    let len = name.len().min(18);
                    b_buf[1..1 + len].copy_from_slice(&name.as_bytes()[..len]);
                    b_buf[1 + len] = b']';
                    let s = ascii_as_str(&b_buf[..2 + len]);
                    widgets::draw_list_row_right(lcd, slot, is_sel, "Baud:", Some(s));
                } else {
                    widgets::draw_list_row_right(lcd, slot, is_sel, "Baud:", Some(name));
                }
            }
            2 => {
                let duplex_val = if storage.active_model.crsf_half_duplex == 0 {
                    "Full (2W)"
                } else {
                    "Half (1W)"
                };
                widgets::draw_list_row_right(lcd, slot, is_sel, "Duplex:", Some(duplex_val));
            }
            3 => {
                let arm_val = if storage.active_model.crsf_arm_mode == 0 {
                    "CH5 (Std)"
                } else {
                    "Switch"
                };
                widgets::draw_list_row_right(lcd, slot, is_sel, "Arm Mode:", Some(arm_val));
            }
            4 => {
                let rx_num = storage.active_model.crsf_rx_num();
                let mut buf = [0u8; 4];
                let val_str = if editing && is_sel {
                    buf[0] = b'[';
                    buf[1] = b'0' + (rx_num / 10);
                    buf[2] = b'0' + (rx_num % 10);
                    buf[3] = b']';
                    ascii_as_str(&buf)
                } else {
                    buf[0] = b'0' + (rx_num / 10);
                    buf[1] = b'0' + (rx_num % 10);
                    ascii_as_str(&buf[..2])
                };
                widgets::draw_list_row_right(lcd, slot, is_sel, "RX Num:", Some(val_str));
            }
            5 => {
                widgets::draw_list_row_right(lcd, slot, is_sel, "Failsafe:", Some("RX / FC >"));
            }
            6 => {
                widgets::draw_list_row_right(lcd, slot, is_sel, "[Configure Module]", None);
            }
            _ => {}
        }
    }
}

fn open_failsafe_setup(ctrl: &mut MenuController, storage: &mut RadioStorage, buzzer: &mut Buzzer) {
    if storage.active_model.failsafe_mode == storage::FAILSAFE_MODE_CUSTOM {
        storage.active_model.ensure_custom_failsafe_init();
    }
    ctrl.return_state = MenuState::RxSetup;
    ctrl.sub_idx = ctrl.selected_item;
    ctrl.state = MenuState::FailsafeSetup;
    ctrl.selected_item = 0;
    ctrl.scroll_offset = 0;
    ctrl.editing = false;
    buzzer.click();
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum FailsafeKind {
    Afhds2a,
    Multi,
    MultiRxOnly,
    Crsf,
    Dsm,
}

fn step_failsafe_channel(cur: u16, up: bool, allow_nopulse: bool) -> u16 {
    if up {
        match cur {
            storage::FAILSAFE_CH_HOLD => {
                if allow_nopulse {
                    storage::FAILSAFE_CH_NOPULSE
                } else {
                    storage::FAILSAFE_MIN_US
                }
            }
            storage::FAILSAFE_CH_NOPULSE => storage::FAILSAFE_MIN_US,
            v if v >= storage::FAILSAFE_MAX_US => storage::FAILSAFE_CH_HOLD,
            v => {
                let next = ((v / 10) + 1) * 10;
                next.clamp(storage::FAILSAFE_MIN_US, storage::FAILSAFE_MAX_US)
            }
        }
    } else {
        match cur {
            storage::FAILSAFE_CH_HOLD => storage::FAILSAFE_MAX_US,
            storage::FAILSAFE_CH_NOPULSE => storage::FAILSAFE_CH_HOLD,
            v if v <= storage::FAILSAFE_MIN_US => {
                if allow_nopulse {
                    storage::FAILSAFE_CH_NOPULSE
                } else {
                    storage::FAILSAFE_CH_HOLD
                }
            }
            v => {
                let prev = if v % 10 == 0 { v - 10 } else { (v / 10) * 10 };
                prev.clamp(storage::FAILSAFE_MIN_US, storage::FAILSAFE_MAX_US)
            }
        }
    }
}

fn format_failsafe_val(val: u16, editing: bool, buf: &mut [u8; 10]) -> &str {
    match val {
        storage::FAILSAFE_CH_HOLD => {
            if editing {
                "[HOLD]"
            } else {
                "HOLD"
            }
        }
        storage::FAILSAFE_CH_NOPULSE => {
            if editing {
                "[NO PLS]"
            } else {
                "NO PLS"
            }
        }
        us => {
            let clamped = us.clamp(storage::FAILSAFE_MIN_US, storage::FAILSAFE_MAX_US);
            let mut pos = 0usize;
            if editing {
                buf[pos] = b'[';
                pos += 1;
            }
            if clamped >= 1000 {
                buf[pos] = b'0' + ((clamped / 1000) % 10) as u8;
                pos += 1;
            }
            buf[pos] = b'0' + ((clamped / 100) % 10) as u8;
            buf[pos + 1] = b'0' + ((clamped / 10) % 10) as u8;
            buf[pos + 2] = b'0' + (clamped % 10) as u8;
            buf[pos + 3] = b'u';
            buf[pos + 4] = b's';
            pos += 5;
            if editing {
                buf[pos] = b']';
                pos += 1;
            }
            ascii_as_str(&buf[..pos])
        }
    }
}

/// Unified Failsafe Configuration screen reachable from Protocol Setup on every RF protocol.
#[inline(never)]
pub fn update_failsafe_setup(
    ctrl: &mut MenuController,
    lcd: &mut St7567,
    keys: &NavKeys,
    storage: &mut RadioStorage,
    rf_chs: &[u16; crate::mixer::NUM_CHANNELS],
    buzzer: &mut Buzzer,
) {
    let current_proto = ActiveBoard::resolve_protocol(storage.active_model.rf_protocol);
    let kind = match current_proto {
        RfProtocol::Afhds2a => FailsafeKind::Afhds2a,
        RfProtocol::Crsf => FailsafeKind::Crsf,
        RfProtocol::Dsm => FailsafeKind::Dsm,
        RfProtocol::Pxx2 => FailsafeKind::Multi,
        RfProtocol::Cc2500 | RfProtocol::Mpm => {
            #[cfg(any(feature = "rf-cc2500", feature = "rf-mpm"))]
            {
                let spec: Option<&'static crate::rf::mpm::MultiProtoSpec> = match current_proto {
                    #[cfg(feature = "rf-mpm")]
                    RfProtocol::Mpm => Some(
                        crate::rf::mpm::MpmProtocol::from_u8(storage.active_model.rx_serial_proto)
                            .spec(),
                    ),
                    #[cfg(feature = "rf-cc2500")]
                    RfProtocol::Cc2500 => Some(
                        crate::rf::cc2500::Cc2500Protocol::from_u8(
                            storage.active_model.rx_serial_proto,
                        )
                        .spec(),
                    ),
                    _ => None,
                };
                if spec
                    .map(|s| crate::rf::mpm::supports_failsafe(s.wire_id))
                    .unwrap_or(false)
                {
                    FailsafeKind::Multi
                } else {
                    FailsafeKind::MultiRxOnly
                }
            }
            #[cfg(not(any(feature = "rf-cc2500", feature = "rf-mpm")))]
            {
                FailsafeKind::MultiRxOnly
            }
        }
    };

    if keys.cancel {
        if ctrl.editing {
            ctrl.editing = false;
            storage::save_active_model(storage);
            buzzer.click();
            return;
        }
        ctrl.state = MenuState::RxSetup;
        ctrl.selected_item = ctrl.sub_idx;
        ctrl.scroll_offset = ctrl.sub_idx.saturating_sub(3);
        buzzer.click();
        return;
    }

    match kind {
        FailsafeKind::Afhds2a | FailsafeKind::Multi => {
            let is_multi = kind == FailsafeKind::Multi;
            let num_ch = if is_multi { 16usize } else { 14usize };
            let mode = if is_multi {
                storage.active_model.failsafe_mode
            } else if storage.active_model.failsafe_mode == storage::FAILSAFE_MODE_CUSTOM {
                storage::FAILSAFE_MODE_CUSTOM
            } else {
                storage::FAILSAFE_MODE_HOLD
            };
            let is_custom = mode == storage::FAILSAFE_MODE_CUSTOM;
            let item_count = if is_custom { 3 + num_ch } else { 1 };

            if ctrl.selected_item >= item_count {
                ctrl.selected_item = item_count.saturating_sub(1);
            }
            if ctrl.scroll_offset > ctrl.selected_item {
                ctrl.scroll_offset = ctrl.selected_item;
            }

            if !ctrl.editing {
                widgets::navigate_4slot_list(
                    &mut ctrl.selected_item,
                    &mut ctrl.scroll_offset,
                    item_count,
                    keys.up,
                    keys.down,
                    buzzer,
                );

                if keys.ok {
                    match ctrl.selected_item {
                        0 => {
                            let next_mode = if is_multi {
                                match mode {
                                    storage::FAILSAFE_MODE_HOLD => storage::FAILSAFE_MODE_CUSTOM,
                                    storage::FAILSAFE_MODE_CUSTOM => storage::FAILSAFE_MODE_NOPULSE,
                                    storage::FAILSAFE_MODE_NOPULSE => {
                                        storage::FAILSAFE_MODE_RECEIVER
                                    }
                                    _ => storage::FAILSAFE_MODE_HOLD,
                                }
                            } else if mode == storage::FAILSAFE_MODE_CUSTOM {
                                storage::FAILSAFE_MODE_HOLD
                            } else {
                                storage::FAILSAFE_MODE_CUSTOM
                            };
                            storage.active_model.failsafe_mode = next_mode;
                            if next_mode == storage::FAILSAFE_MODE_CUSTOM {
                                storage.active_model.failsafe_flags |=
                                    storage::FAILSAFE_FLAG_CUSTOM_INIT;
                            }
                            storage::save_active_model(storage);
                            buzzer.click();
                        }
                        1 if is_custom => {
                            for (dst, &src) in storage.active_model.failsafe_channels[..num_ch]
                                .iter_mut()
                                .zip(rf_chs[..num_ch].iter())
                            {
                                *dst = src.clamp(storage::FAILSAFE_MIN_US, storage::FAILSAFE_MAX_US);
                            }
                            storage.active_model.failsafe_flags |=
                                storage::FAILSAFE_FLAG_CUSTOM_INIT;
                            storage::save_active_model(storage);
                            buzzer.play_tone(2400, 50);
                        }
                        2 if is_custom => {
                            storage.active_model.failsafe_channels[..num_ch]
                                .fill(storage::FAILSAFE_CH_HOLD);
                            storage.active_model.failsafe_flags |=
                                storage::FAILSAFE_FLAG_CUSTOM_INIT;
                            storage::save_active_model(storage);
                            buzzer.click();
                        }
                        idx if is_custom && idx >= 3 && idx < 3 + num_ch => {
                            ctrl.editing = true;
                            buzzer.click();
                        }
                        _ => {}
                    }
                }
            } else if is_custom && ctrl.selected_item >= 3 && ctrl.selected_item < 3 + num_ch {
                let ch = ctrl.selected_item - 3;
                if keys.up || keys.down {
                    let cur = storage.active_model.failsafe_channels[ch];
                    let next = step_failsafe_channel(cur, keys.up, is_multi);
                    storage.active_model.failsafe_channels[ch] = next;
                    storage.active_model.failsafe_flags |= storage::FAILSAFE_FLAG_CUSTOM_INIT;
                    buzzer.play_tone(2200, 30);
                }
                if keys.ok {
                    ctrl.editing = false;
                    storage::save_active_model(storage);
                    buzzer.click();
                }
            } else {
                ctrl.editing = false;
            }

            widgets::draw_header(lcd, "FAILSAFE SETUP");

            let mode_str = match mode {
                storage::FAILSAFE_MODE_CUSTOM => "Custom",
                storage::FAILSAFE_MODE_NOPULSE => "No Pulses",
                storage::FAILSAFE_MODE_RECEIVER => "Receiver",
                _ => "Hold",
            };

            for slot in 0..4 {
                let idx = ctrl.scroll_offset + slot;
                if idx >= item_count {
                    break;
                }
                let is_sel = idx == ctrl.selected_item;
                match idx {
                    0 => widgets::draw_list_row_right(lcd, slot, is_sel, "Mode:", Some(mode_str)),
                    1 => widgets::draw_list_row_right(lcd, slot, is_sel, "[Set Current Chs]", None),
                    2 => widgets::draw_list_row_right(lcd, slot, is_sel, "[Reset All Hold]", None),
                    n => {
                        let ch = n - 3;
                        let ch_num = (ch + 1) as u8;
                        let mut lbl_buf = *b"CH00:";
                        let lbl = if ch_num < 10 {
                            lbl_buf[2] = b'0' + ch_num;
                            lbl_buf[3] = b':';
                            ascii_as_str(&lbl_buf[..4])
                        } else {
                            lbl_buf[2] = b'0' + (ch_num / 10);
                            lbl_buf[3] = b'0' + (ch_num % 10);
                            ascii_as_str(&lbl_buf[..5])
                        };
                        let raw_val = storage.active_model.failsafe_channels[ch];
                        let disp_val = if !is_multi && raw_val == storage::FAILSAFE_CH_NOPULSE {
                            storage::FAILSAFE_CH_HOLD
                        } else {
                            raw_val
                        };
                        let mut vbuf = [0u8; 10];
                        let vstr = format_failsafe_val(disp_val, ctrl.editing && is_sel, &mut vbuf);
                        widgets::draw_list_row_right(lcd, slot, is_sel, lbl, Some(vstr));
                    }
                }
            }

            if !is_custom {
                match (is_multi, mode) {
                    (false, _) => {
                        lcd.draw_str_4x6(4, 29, "PWM:NoPls  iBUS:Hold", false);
                        lcd.draw_str_4x6(4, 39, "Use Custom for INAV/FC", false);
                    }
                    (true, storage::FAILSAFE_MODE_NOPULSE) => {
                        lcd.draw_str_4x6(4, 29, "RX stops all pulses on", false);
                        lcd.draw_str_4x6(4, 39, "signal loss (2047).", false);
                    }
                    (true, storage::FAILSAFE_MODE_RECEIVER) => {
                        lcd.draw_str_4x6(4, 29, "TX failsafe disabled;", false);
                        lcd.draw_str_4x6(4, 39, "uses RX saved failsafe.", false);
                    }
                    (true, _) => {
                        lcd.draw_str_4x6(4, 29, "All 16ch hold last val.", false);
                        lcd.draw_str_4x6(4, 39, "Cycle Mode for Custom.", false);
                    }
                }
            }

            let footer = if ctrl.editing {
                "[OK] Save   [UP/DN] Change"
            } else {
                match ctrl.selected_item {
                    0 => "[OK] Cycle Mode   [ESC] Back",
                    1 => "[OK] Latch Sticks [ESC] Back",
                    2 => "[OK] Reset All    [ESC] Back",
                    _ => "[OK] Edit Channel [ESC] Back",
                }
            };
            widgets::draw_footer(lcd, footer);
        }
        FailsafeKind::Crsf => {
            ctrl.selected_item = 0;
            ctrl.scroll_offset = 0;
            if keys.ok {
                #[cfg(feature = "rf-crsf")]
                {
                    buzzer.click();
                    crate::crsf::start_config();
                    ctrl.state = MenuState::CrsfSetup;
                    ctrl.selected_item = 0;
                    ctrl.scroll_offset = 0;
                    return;
                }
                #[cfg(not(feature = "rf-crsf"))]
                {
                    buzzer.click();
                }
            }
            widgets::draw_header(lcd, "CRSF FAILSAFE");
            lcd.draw_str_4x6(4, 17, "CRSF/ELRS sets failsafe", false);
            lcd.draw_str_4x6(4, 26, "in FC or ELRS RX menu.", false);
            widgets::draw_list_row_right(lcd, 3, true, "[Configure Module]", Some(">"));
            widgets::draw_footer(lcd, "[OK] ELRS Config  [ESC] Back");
        }
        FailsafeKind::Dsm => {
            #[cfg(feature = "dsm-fwd-prog")]
            let fwd_prog = dsm_fwd_prog_available(storage);
            #[cfg(feature = "dsm-fwd-prog")]
            let item_count = if fwd_prog { 2usize } else { 1 };
            #[cfg(not(feature = "dsm-fwd-prog"))]
            let item_count = 1usize;

            if ctrl.selected_item >= item_count {
                ctrl.selected_item = 0;
            }
            widgets::navigate_4slot_list(
                &mut ctrl.selected_item,
                &mut ctrl.scroll_offset,
                item_count,
                keys.up,
                keys.down,
                buzzer,
            );
            if keys.ok {
                if ctrl.selected_item == 0 {
                    ctrl.request_bind = true;
                    ctrl.state = MenuState::Closed;
                    buzzer.click();
                    return;
                }
                #[cfg(feature = "dsm-fwd-prog")]
                if fwd_prog && ctrl.selected_item == 1 {
                    ctrl.state = MenuState::DsmSetup;
                    ctrl.return_state = MenuState::RxSetup;
                    ctrl.selected_item = 0;
                    ctrl.scroll_offset = 0;
                    ctrl.waiting_release = true;
                    crate::dsm::start_forward_prog();
                    buzzer.click();
                    return;
                }
            }
            widgets::draw_header(lcd, "DSM FAILSAFE");
            lcd.draw_str_4x6(4, 17, "DSM latches sticks at", false);
            lcd.draw_str_4x6(4, 25, "Bind (SmartSafe/Preset).", false);
            widgets::draw_list_row_right(lcd, 2, ctrl.selected_item == 0, "[Start Bind]", None);
            #[cfg(feature = "dsm-fwd-prog")]
            if fwd_prog {
                widgets::draw_list_row_right(
                    lcd,
                    3,
                    ctrl.selected_item == 1,
                    "[Forward Prog]",
                    Some(">"),
                );
            }
            widgets::draw_footer(lcd, "[OK] Select       [ESC] Back");
        }
        FailsafeKind::MultiRxOnly => {
            widgets::draw_header(lcd, "FAILSAFE SETUP");
            lcd.draw_str_4x6(4, 18, "OTA failsafe is not", false);
            lcd.draw_str_4x6(4, 28, "supported for this sub-", false);
            lcd.draw_str_4x6(4, 38, "protocol. Set on RX/Bind.", false);
            widgets::draw_footer(lcd, "[ESC] Back");
        }
    }
}

#[cfg(any(feature = "usb-passthrough", feature = "sd-logging", feature = "usb-msc", test))]
fn format_u32_dec(mut val: u32, buf: &mut [u8; 10]) -> &str {
    if val == 0 {
        buf[0] = b'0';
        return core::str::from_utf8(&buf[..1]).unwrap_or("0");
    }
    let mut i = 10usize;
    while val > 0 && i > 0 {
        i -= 1;
        buf[i] = b'0' + (val % 10) as u8;
        val /= 10;
    }
    core::str::from_utf8(&buf[i..]).unwrap_or("0")
}

#[cfg(any(feature = "usb-passthrough", test))]
pub fn update_usb_passthrough(
    ctrl: &mut MenuController,
    lcd: &mut St7567,
    nav: &NavKeys,
    storage: &RadioStorage,
    buzzer: &mut Buzzer,
) {
    use crate::usb::passthrough::{self, PassthroughPhase, PassthroughTarget};

    let mut target = match ctrl.sub_idx {
        0 => PassthroughTarget::IntMpmBoot,
        1 => PassthroughTarget::IntUart,
        2 => PassthroughTarget::ExtFull,
        3 => PassthroughTarget::ExtSport,
        _ => PassthroughTarget::default_for_board(),
    };
    if !PassthroughTarget::has_internal_uart() && !target.is_external() {
        target = PassthroughTarget::ExtFull;
        ctrl.sub_idx = target as usize;
    }

    let active = passthrough::is_active();

    if nav.cancel {
        buzzer.click();
        if active {
            passthrough::stop();
        } else {
            ctrl.state = MenuState::RadioSetup;
        }
        return;
    }

    if !active {
        if nav.up {
            buzzer.click();
            target = target.prev();
            ctrl.sub_idx = target as usize;
        } else if nav.down {
            buzzer.click();
            target = target.next();
            ctrl.sub_idx = target as usize;
        } else if nav.ok {
            buzzer.click();
            passthrough::start(target, storage.radio.usb_mode, crate::time::millis());
        }
    } else if nav.ok {
        buzzer.click();
        passthrough::reboot_module(crate::time::millis());
    }

    let st = passthrough::status();

    lcd.clear_buffer();
    widgets::draw_header(lcd, "USB PASSTHROUGH");

    if !st.active {
        widgets::draw_list_row_right(lcd, 0, true, "Port:", Some(target.as_str()));

        let hint = match target {
            PassthroughTarget::IntMpmBoot => {
                if crate::uart::has_internal_boot_pin() {
                    "MPM STM32 Boot0 Flash"
                } else {
                    "Int USART1 (No BootPin)"
                }
            }
            PassthroughTarget::IntUart => "Int ELRS / MPM Direct",
            PassthroughTarget::ExtFull => "Ext Bay Pin1/2 UART",
            PassthroughTarget::ExtSport => "Ext Bay Pin5 S.Port",
        };
        lcd.draw_str_4x6(4, 26, hint, false);
        lcd.draw_str_4x6(4, 37, "RF paused while active", false);
        widgets::draw_footer(lcd, "[OK] Start   [ESC] Back");
    } else {
        lcd.draw_str_4x6(4, 14, "PORT:", false);
        lcd.draw_str_4x6(32, 14, st.target.as_str(), false);

        let stat_str = match st.phase {
            PassthroughPhase::PowerOffWait { .. } | PassthroughPhase::BootHoldWait { .. } => {
                "BOOTING..."
            }
            PassthroughPhase::Bridging => {
                if st.usb_connected {
                    "ACTIVE"
                } else {
                    "WAIT USB"
                }
            }
            PassthroughPhase::Idle => "IDLE",
        };
        lcd.draw_str_4x6(4, 24, "STAT:", false);
        lcd.draw_str_4x6(32, 24, stat_str, false);

        let mut baud_buf = [0u8; 10];
        let baud_str = format_u32_dec(st.line_coding.baud_rate, &mut baud_buf);
        lcd.draw_str_4x6(4, 34, "LINE:", false);
        lcd.draw_str_4x6(32, 34, baud_str, false);
        let fx = 32 + (baud_str.len() as i32) * 5 + 4;
        lcd.draw_str_4x6(fx, 34, st.line_coding.framing_str(), false);

        let mut tx_buf = [0u8; 10];
        let mut rx_buf = [0u8; 10];
        let tx_str = format_u32_dec(st.tx_bytes, &mut tx_buf);
        let rx_str = format_u32_dec(st.rx_bytes, &mut rx_buf);
        lcd.draw_str_4x6(4, 44, "TX:", false);
        lcd.draw_str_4x6(20, 44, tx_str, false);
        lcd.draw_str_4x6(66, 44, "RX:", false);
        lcd.draw_str_4x6(82, 44, rx_str, false);

        widgets::draw_footer(lcd, "[OK] Reboot  [ESC] Stop");
    }
}

#[cfg(any(feature = "sd-logging", test))]
mod multi_flash_ui {
    use super::*;
    use crate::fat::{FatError, ListedFile};
    use crate::rf::mpm_flash::{self, FlashError, FlashTarget, MultiChipKind};

    const MAX_FILES: usize = 16;

    #[derive(Copy, Clone, PartialEq, Eq)]
    enum Stage {
        NeedScan,
        PickFile,
        ConfirmTarget,
        DoneOk(MultiChipKind),
        DoneErr(FlashError),
    }

    struct MultiFlashUiState {
        stage: Stage,
        files: [ListedFile; MAX_FILES],
        file_count: usize,
        selected_file: usize,
        target: FlashTarget,
        last_err: Option<FatError>,
    }

    impl MultiFlashUiState {
        const fn new() -> Self {
            Self {
                stage: Stage::NeedScan,
                files: [ListedFile::EMPTY; MAX_FILES],
                file_count: 0,
                selected_file: 0,
                target: FlashTarget::InternalMulti,
                last_err: None,
            }
        }
    }

    static mut UI: MultiFlashUiState = MultiFlashUiState::new();

    pub fn reset() {
        unsafe {
            UI.stage = Stage::NeedScan;
            UI.file_count = 0;
            UI.selected_file = 0;
            UI.target = FlashTarget::InternalMulti;
            UI.last_err = None;
        }
    }

    fn scan_sd() {
        unsafe {
            match mpm_flash::list_firmware_files(&mut UI.files) {
                Ok(n) => {
                    UI.file_count = n;
                    UI.selected_file = 0;
                    UI.last_err = None;
                    UI.stage = Stage::PickFile;
                }
                Err(e) => {
                    UI.file_count = 0;
                    UI.last_err = Some(e);
                    UI.stage = Stage::PickFile;
                }
            }
        }
    }

    fn draw_progress_screen(lcd: &mut St7567, target: FlashTarget, done: u32, total: u32) {
        lcd.clear_buffer();
        widgets::draw_header(lcd, "FLASHING MULTI");
        lcd.draw_str_4x6(4, 15, "BAY:", false);
        lcd.draw_str_4x6(28, 15, target.as_str(), false);

        let pct = done.saturating_mul(100).checked_div(total).unwrap_or(0).min(100);
        let mut pbuf = [0u8; 10];
        let pstr = format_u32_dec(pct, &mut pbuf);
        lcd.draw_str_4x6(4, 26, "PROG:", false);
        lcd.draw_str_4x6(32, 26, pstr, false);
        let px = 32 + (pstr.len() as i32) * 5;
        lcd.draw_str_4x6(px, 26, "%", false);

        // Progress bar frame (x=4..124, y=38..46)
        lcd.draw_rect(4, 38, 120, 8, true);
        let fill_w = (pct * 116) / 100;
        if fill_w > 0 {
            lcd.fill_rect(6, 40, fill_w, 4, true);
        }

        widgets::draw_footer(lcd, "DO NOT POWER OFF!");
        lcd.flush();
    }

    pub fn update(
        ctrl: &mut MenuController,
        lcd: &mut St7567,
        nav: &NavKeys,
        buzzer: &mut Buzzer,
    ) {
        unsafe {
            if UI.stage == Stage::NeedScan {
                scan_sd();
            }

            match UI.stage {
                Stage::NeedScan => {}
                Stage::PickFile => {
                    if nav.cancel {
                        buzzer.click();
                        ctrl.state = MenuState::RadioSetup;
                        return;
                    }
                    if UI.file_count == 0 {
                        if nav.ok {
                            buzzer.click();
                            scan_sd();
                        }
                    } else {
                        if nav.up {
                            buzzer.click();
                            ctrl.selected_item = if ctrl.selected_item == 0 {
                                UI.file_count - 1
                            } else {
                                ctrl.selected_item - 1
                            };
                        } else if nav.down {
                            buzzer.click();
                            ctrl.selected_item = (ctrl.selected_item + 1) % UI.file_count;
                        } else if nav.ok {
                            buzzer.click();
                            UI.selected_file = ctrl.selected_item.min(UI.file_count - 1);
                            UI.stage = Stage::ConfirmTarget;
                        }
                        if ctrl.selected_item < ctrl.scroll_offset {
                            ctrl.scroll_offset = ctrl.selected_item;
                        } else if ctrl.selected_item >= ctrl.scroll_offset + 3 {
                            ctrl.scroll_offset = ctrl.selected_item - 2;
                        }
                    }

                    lcd.clear_buffer();
                    widgets::draw_header(lcd, "FLASH MULTI (SD)");
                    if UI.file_count == 0 {
                        let (line1, line2) = match UI.last_err {
                            None => ("No .bin in /FIRMWARE", "Copy MPM .bin to SD"),
                            Some(FatError::Io) => ("SD card not ready", "Check SD & retry"),
                            Some(FatError::InvalidBootSector) => {
                                ("SD: bad boot sector", "Format FAT32/FAT16")
                            }
                            Some(FatError::UnsupportedFormat) => {
                                ("SD: unsupported FS", "Use FAT32 or FAT16")
                            }
                            Some(FatError::CorruptFat) => ("SD: corrupt FAT", "Check card on PC"),
                            Some(FatError::NotFound) => {
                                ("/FIRMWARE not found", "Copy MPM .bin to SD")
                            }
                            Some(_) => ("SD scan failed", "Check card & retry"),
                        };
                        lcd.draw_str_4x6(4, 22, line1, false);
                        lcd.draw_str_4x6(4, 34, line2, false);
                        widgets::draw_footer(lcd, "[OK] Retry   [ESC] Back");
                    } else {
                        for slot in 0..3 {
                            let idx = ctrl.scroll_offset + slot;
                            if idx >= UI.file_count {
                                break;
                            }
                            let is_sel = idx == ctrl.selected_item;
                            let name = UI.files[idx].name_str();
                            let short = if name.len() > 20 { &name[..20] } else { name };
                            widgets::draw_list_row_right(lcd, slot, is_sel, short, None);
                        }
                        widgets::draw_footer(lcd, "[OK] Select  [ESC] Back");
                    }
                }
                Stage::ConfirmTarget => {
                    if nav.cancel {
                        buzzer.click();
                        UI.stage = Stage::PickFile;
                        return;
                    }
                    if nav.up {
                        buzzer.click();
                        UI.target = UI.target.prev();
                    } else if nav.down {
                        buzzer.click();
                        UI.target = UI.target.next();
                    } else if nav.ok {
                        buzzer.click();
                        let entry = UI.files[UI.selected_file].entry;
                        let target = UI.target;
                        draw_progress_screen(lcd, target, 0, entry.size);
                        let mut page_tick = 0u32;
                        let res = mpm_flash::flash_module_from_sd(entry, target, |done, total| {
                            if done == 0 || done == total || page_tick.is_multiple_of(4) {
                                draw_progress_screen(lcd, target, done, total);
                            }
                            page_tick = page_tick.wrapping_add(1);
                        });
                        match res {
                            Ok(chip) => {
                                buzzer.click();
                                UI.stage = Stage::DoneOk(chip);
                            }
                            Err(err) => {
                                buzzer.click();
                                UI.stage = Stage::DoneErr(err);
                            }
                        }
                        return;
                    }

                    let file = &UI.files[UI.selected_file];
                    let name = file.name_str();
                    let short = if name.len() > 22 { &name[..22] } else { name };
                    let mut kb_buf = [0u8; 10];
                    let kb_str = format_u32_dec(file.entry.size.div_ceil(1024), &mut kb_buf);

                    lcd.clear_buffer();
                    widgets::draw_header(lcd, "CONFIRM FLASH");
                    lcd.draw_str_4x6(4, 14, short, false);
                    lcd.draw_str_4x6(4, 24, "SIZE:", false);
                    lcd.draw_str_4x6(32, 24, kb_str, false);
                    let kx = 32 + (kb_str.len() as i32) * 5 + 2;
                    lcd.draw_str_4x6(kx, 24, "KB", false);
                    widgets::draw_list_row_right(lcd, 2, true, "Bay:", Some(UI.target.as_str()));
                    widgets::draw_footer(lcd, "[OK] Flash   [ESC] Back");
                }
                Stage::DoneOk(chip) => {
                    if nav.cancel || nav.ok {
                        buzzer.click();
                        ctrl.state = MenuState::RadioSetup;
                        return;
                    }
                    lcd.clear_buffer();
                    widgets::draw_header(lcd, "FLASH COMPLETE");
                    lcd.draw_str_4x6(4, 20, "Multi-Module Updated!", false);
                    let chip_str = match chip {
                        MultiChipKind::Stm32 => "CHIP: STM32 (256B)",
                        MultiChipKind::Avr => "CHIP: AVR (128B)",
                    };
                    lcd.draw_str_4x6(4, 32, chip_str, false);
                    widgets::draw_footer(lcd, "[OK/ESC] Done");
                }
                Stage::DoneErr(err) => {
                    if nav.cancel || nav.ok {
                        buzzer.click();
                        UI.stage = Stage::ConfirmTarget;
                        return;
                    }
                    lcd.clear_buffer();
                    widgets::draw_header(lcd, "FLASH FAILED");
                    lcd.draw_str_4x6(4, 22, err.as_str(), false);
                    lcd.draw_str_4x6(4, 34, "Check bay & .bin file", false);
                    widgets::draw_footer(lcd, "[OK/ESC] Back");
                }
            }
        }
    }
}

#[cfg(any(feature = "sd-logging", test))]
fn reset_multi_flash_ui() {
    multi_flash_ui::reset();
}

#[cfg(any(feature = "sd-logging", test))]
pub fn update_multi_flash(
    ctrl: &mut MenuController,
    lcd: &mut St7567,
    nav: &NavKeys,
    buzzer: &mut Buzzer,
) {
    multi_flash_ui::update(ctrl, lcd, nav, buzzer);
}

#[cfg(any(feature = "usb-msc", test))]
mod usb_storage_ui {
    use super::*;
    use crate::usb::msc;

    static mut LAST_ERR: Option<&'static str> = None;
    static mut FROM_POPUP: bool = false;

    pub fn reset() {
        unsafe {
            LAST_ERR = None;
            FROM_POPUP = false;
        }
    }

    pub fn start_from_popup(
        ctrl: &mut MenuController,
        storage: &RadioStorage,
        buzzer: &mut Buzzer,
    ) {
        unsafe {
            LAST_ERR = None;
            FROM_POPUP = true;
        }
        ctrl.state = MenuState::UsbStorage;
        ctrl.waiting_release = true;
        match msc::start(storage.radio.usb_mode) {
            Ok(()) => {
                buzzer.play_tone_pattern(2400, 60, 40, 2);
            }
            Err(msg) => {
                unsafe { LAST_ERR = Some(msg) };
                buzzer.play_tone(600, 120);
            }
        }
    }

    #[inline(never)]
    pub fn update(
        ctrl: &mut MenuController,
        lcd: &mut St7567,
        nav: &NavKeys,
        storage: &mut RadioStorage,
        buzzer: &mut Buzzer,
    ) {
        let active = msc::is_active();

        if nav.cancel {
            buzzer.click();
            if active {
                msc::stop();
                if unsafe { FROM_POPUP } {
                    ctrl.state = MenuState::Closed;
                    ctrl.waiting_release = true;
                }
            } else {
                ctrl.state = if unsafe { FROM_POPUP } {
                    MenuState::Closed
                } else {
                    MenuState::RadioSetup
                };
            }
            return;
        }

        if !active && nav.ok {
            match msc::start(storage.radio.usb_mode) {
                Ok(()) => {
                    unsafe { LAST_ERR = None };
                    buzzer.play_tone_pattern(2400, 60, 40, 2);
                }
                Err(msg) => {
                    unsafe { LAST_ERR = Some(msg) };
                    buzzer.play_tone(600, 120);
                }
            }
            ctrl.waiting_release = true;
        }

        let st = msc::status();
        lcd.clear_buffer();
        widgets::draw_header(lcd, "USB STORAGE (SD)");

        if !st.active {
            if let Some(err) = unsafe { LAST_ERR } {
                lcd.draw_str_6x10(4, 16, err, false);
            } else {
                lcd.draw_str_4x6(4, 16, "Mount microSD over USB", false);
            }
            lcd.draw_str_4x6(4, 28, "RF, audio & SD log paused", false);
            lcd.draw_str_4x6(4, 38, "EEPROM gap write-protected", false);
            widgets::draw_footer(lcd, "[OK] Mount    [ESC] Back");
        } else {
            let stat_str = if st.ejected {
                "EJECTED"
            } else if st.usb_connected {
                "MOUNTED"
            } else {
                "WAIT USB"
            };
            lcd.draw_str_4x6(4, 15, "STAT:", false);
            lcd.draw_str_4x6(32, 15, stat_str, false);

            // Display capacity in MB (sectors / 2048)
            let mb = st.sector_count / 2048;
            let mut mb_buf = [0u8; 10];
            let mb_str = format_u32_dec(mb, &mut mb_buf);
            lcd.draw_str_4x6(4, 26, "SIZE:", false);
            lcd.draw_str_4x6(32, 26, mb_str, false);
            lcd.draw_str_4x6(32 + (mb_str.len() as i32) * 5 + 4, 26, "MB", false);

            let mut rd_buf = [0u8; 10];
            let rd_str = format_u32_dec(st.read_sectors, &mut rd_buf);
            lcd.draw_str_4x6(4, 37, "RD:", false);
            lcd.draw_str_4x6(22, 37, rd_str, false);

            let mut wr_buf = [0u8; 10];
            let wr_str = format_u32_dec(st.write_sectors, &mut wr_buf);
            lcd.draw_str_4x6(66, 37, "WR:", false);
            lcd.draw_str_4x6(84, 37, wr_str, false);

            widgets::draw_footer(lcd, "[ESC] Unmount & Exit");
        }
    }
}

#[cfg(any(feature = "usb-msc", test))]
pub fn update_usb_storage(
    ctrl: &mut MenuController,
    lcd: &mut St7567,
    nav: &NavKeys,
    storage: &mut RadioStorage,
    buzzer: &mut Buzzer,
) {
    usb_storage_ui::update(ctrl, lcd, nav, storage, buzzer);
}

#[cfg(any(feature = "usb-msc", test))]
pub fn update_usb_select(
    ctrl: &mut MenuController,
    lcd: &mut St7567,
    nav: &NavKeys,
    storage: &mut RadioStorage,
    buzzer: &mut Buzzer,
) {
    const ITEMS: [&str; 4] = [
        "USB Storage (SD)",
        "USB Joystick (HID)",
        "USB Serial (VCP)",
        "USB Composite",
    ];

    if nav.cancel {
        ctrl.close(buzzer);
        return;
    }

    if ctrl.selected_item >= ITEMS.len() {
        ctrl.selected_item = 0;
    }

    widgets::navigate_4slot_list(
        &mut ctrl.selected_item,
        &mut ctrl.scroll_offset,
        ITEMS.len(),
        nav.up,
        nav.down,
        buzzer,
    );

    if nav.ok {
        match ctrl.selected_item {
            0 => {
                usb_storage_ui::start_from_popup(ctrl, storage, buzzer);
                return;
            }
            1 => {
                crate::usb::request_init(1);
                ctrl.close(buzzer);
                return;
            }
            2 => {
                crate::usb::request_init(2);
                ctrl.close(buzzer);
                return;
            }
            _ => {
                crate::usb::request_init(3);
                ctrl.close(buzzer);
                return;
            }
        }
    }

    lcd.clear_buffer();
    widgets::draw_header(lcd, "USB CONNECTED");
    for (slot, label) in ITEMS.iter().enumerate() {
        widgets::draw_list_row_right(lcd, slot, slot == ctrl.selected_item, label, None);
    }
    widgets::draw_footer(lcd, "[OK] Select   [ESC] Cancel");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idle_keys() -> NavKeys {
        NavKeys {
            ok: false,
            cancel: false,
            up: false,
            down: false,
            bind: false,
            sw_change: None,
            dr_change: None,
            pot_change: None,
        }
    }

    #[test]
    fn test_step_and_format_failsafe_channel() {
        // AFHDS 2A (no per-channel NoPulse): HOLD -> UP -> 850 -> UP -> 860, HOLD -> DOWN -> 2150
        assert_eq!(
            step_failsafe_channel(storage::FAILSAFE_CH_HOLD, true, false),
            storage::FAILSAFE_MIN_US
        );
        assert_eq!(
            step_failsafe_channel(storage::FAILSAFE_MIN_US, true, false),
            storage::FAILSAFE_MIN_US + 10
        );
        assert_eq!(
            step_failsafe_channel(storage::FAILSAFE_MIN_US, false, false),
            storage::FAILSAFE_CH_HOLD
        );
        assert_eq!(
            step_failsafe_channel(storage::FAILSAFE_CH_HOLD, false, false),
            storage::FAILSAFE_MAX_US
        );
        assert_eq!(
            step_failsafe_channel(storage::FAILSAFE_MAX_US, true, false),
            storage::FAILSAFE_CH_HOLD
        );

        // Multi (with NoPulse): HOLD -> UP -> NO_PULSE -> UP -> 850 -> DOWN -> NO_PULSE -> DOWN -> HOLD
        assert_eq!(
            step_failsafe_channel(storage::FAILSAFE_CH_HOLD, true, true),
            storage::FAILSAFE_CH_NOPULSE
        );
        assert_eq!(
            step_failsafe_channel(storage::FAILSAFE_CH_NOPULSE, true, true),
            storage::FAILSAFE_MIN_US
        );
        assert_eq!(
            step_failsafe_channel(storage::FAILSAFE_MIN_US, false, true),
            storage::FAILSAFE_CH_NOPULSE
        );
        assert_eq!(
            step_failsafe_channel(storage::FAILSAFE_CH_NOPULSE, false, true),
            storage::FAILSAFE_CH_HOLD
        );

        let mut buf = [0u8; 10];
        assert_eq!(format_failsafe_val(storage::FAILSAFE_CH_HOLD, false, &mut buf), "HOLD");
        assert_eq!(format_failsafe_val(storage::FAILSAFE_CH_HOLD, true, &mut buf), "[HOLD]");
        assert_eq!(format_failsafe_val(storage::FAILSAFE_CH_NOPULSE, false, &mut buf), "NO PLS");
        assert_eq!(format_failsafe_val(860, false, &mut buf), "860us");
        assert_eq!(format_failsafe_val(1500, true, &mut buf), "[1500us]");
    }

    #[test]
    fn test_failsafe_setup_afhds2a_custom_latch_and_edit() {
        if ActiveBoard::resolve_protocol(RfProtocol::Afhds2a as u8) != RfProtocol::Afhds2a {
            return;
        }
        let mut ctrl = MenuController::new();
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();
        let mut buzzer = Buzzer::new();
        let mut rf_chs = [1500u16; crate::mixer::NUM_CHANNELS];
        rf_chs[2] = 988;
        rf_chs[5] = 2000;

        storage.active_model.rf_protocol = RfProtocol::Afhds2a as u8;
        storage.active_model.failsafe_mode = storage::FAILSAFE_MODE_HOLD;

        // Open FailsafeSetup from Protocol Setup row 7
        ctrl.state = MenuState::RxSetup;
        ctrl.selected_item = 7;
        let mut ok_key = idle_keys();
        ok_key.ok = true;
        update_rx_setup(&mut ctrl, &mut lcd, &ok_key, &mut storage, &mut buzzer);
        assert_eq!(ctrl.state, MenuState::FailsafeSetup);
        assert_eq!(ctrl.selected_item, 0);

        // Toggle Mode: Hold -> Custom
        update_failsafe_setup(&mut ctrl, &mut lcd, &ok_key, &mut storage, &rf_chs, &mut buzzer);
        assert_eq!(storage.active_model.failsafe_mode, storage::FAILSAFE_MODE_CUSTOM);

        // Move to [Set Current Chs] (row 1) and latch live outputs
        let mut dn_key = idle_keys();
        dn_key.down = true;
        update_failsafe_setup(&mut ctrl, &mut lcd, &dn_key, &mut storage, &rf_chs, &mut buzzer);
        assert_eq!(ctrl.selected_item, 1);
        update_failsafe_setup(&mut ctrl, &mut lcd, &ok_key, &mut storage, &rf_chs, &mut buzzer);
        assert_eq!(storage.active_model.failsafe_channels[2], 988);
        assert_eq!(storage.active_model.failsafe_channels[5], 2000);

        // Move to [Reset All Hold] (row 2) and clear
        update_failsafe_setup(&mut ctrl, &mut lcd, &dn_key, &mut storage, &rf_chs, &mut buzzer);
        assert_eq!(ctrl.selected_item, 2);
        update_failsafe_setup(&mut ctrl, &mut lcd, &ok_key, &mut storage, &rf_chs, &mut buzzer);
        assert_eq!(storage.active_model.failsafe_channels[2], storage::FAILSAFE_CH_HOLD);

        // Edit CH3 (row 5): OK -> UP (850us) -> UP (860us) -> OK
        ctrl.selected_item = 5;
        update_failsafe_setup(&mut ctrl, &mut lcd, &ok_key, &mut storage, &rf_chs, &mut buzzer);
        assert!(ctrl.editing);
        let mut up_key = idle_keys();
        up_key.up = true;
        update_failsafe_setup(&mut ctrl, &mut lcd, &up_key, &mut storage, &rf_chs, &mut buzzer);
        assert_eq!(storage.active_model.failsafe_channels[2], 850);
        update_failsafe_setup(&mut ctrl, &mut lcd, &up_key, &mut storage, &rf_chs, &mut buzzer);
        assert_eq!(storage.active_model.failsafe_channels[2], 860);
        update_failsafe_setup(&mut ctrl, &mut lcd, &ok_key, &mut storage, &rf_chs, &mut buzzer);
        assert!(!ctrl.editing);

        // ESC returns to Protocol Setup on row 7
        let mut esc_key = idle_keys();
        esc_key.cancel = true;
        update_failsafe_setup(&mut ctrl, &mut lcd, &esc_key, &mut storage, &rf_chs, &mut buzzer);
        assert_eq!(ctrl.state, MenuState::RxSetup);
        assert_eq!(ctrl.selected_item, 7);
    }

    #[cfg(any(feature = "rf-mpm", feature = "rf-crsf", feature = "rf-dsm"))]
    #[test]
    #[allow(unused_variables, unused_mut)]
    fn test_failsafe_setup_mpm_crsf_dsm_modes() {
        let mut ctrl = MenuController::new();
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();
        let mut buzzer = Buzzer::new();
        let rf_chs = [1500u16; crate::mixer::NUM_CHANNELS];
        let mut ok_key = idle_keys();
        ok_key.ok = true;
        let mut esc_key = idle_keys();
        esc_key.cancel = true;

        // MPM supported sub-protocol (FrSkyX): cycles Hold -> Custom -> NoPulses -> Receiver -> Hold
        #[cfg(feature = "rf-mpm")]
        if ActiveBoard::resolve_protocol(RfProtocol::Mpm as u8) == RfProtocol::Mpm {
            storage.active_model.rf_protocol = RfProtocol::Mpm as u8;
            storage.active_model.rx_serial_proto = 0; // FrSkyX (supports failsafe)
            storage.active_model.failsafe_mode = storage::FAILSAFE_MODE_HOLD;
            ctrl.state = MenuState::FailsafeSetup;
            ctrl.selected_item = 0;

            update_failsafe_setup(&mut ctrl, &mut lcd, &ok_key, &mut storage, &rf_chs, &mut buzzer);
            assert_eq!(storage.active_model.failsafe_mode, storage::FAILSAFE_MODE_CUSTOM);
            update_failsafe_setup(&mut ctrl, &mut lcd, &ok_key, &mut storage, &rf_chs, &mut buzzer);
            assert_eq!(storage.active_model.failsafe_mode, storage::FAILSAFE_MODE_NOPULSE);
            update_failsafe_setup(&mut ctrl, &mut lcd, &ok_key, &mut storage, &rf_chs, &mut buzzer);
            assert_eq!(storage.active_model.failsafe_mode, storage::FAILSAFE_MODE_RECEIVER);
            update_failsafe_setup(&mut ctrl, &mut lcd, &ok_key, &mut storage, &rf_chs, &mut buzzer);
            assert_eq!(storage.active_model.failsafe_mode, storage::FAILSAFE_MODE_HOLD);

            // Unsupported MPM sub-protocol (FrSkyD, index 4) renders RX-only info without changing mode
            storage.active_model.rx_serial_proto = 4;
            update_failsafe_setup(&mut ctrl, &mut lcd, &ok_key, &mut storage, &rf_chs, &mut buzzer);
            assert_eq!(storage.active_model.failsafe_mode, storage::FAILSAFE_MODE_HOLD);
        }

        // CRSF opens CrsfSetup on OK and returns to RxSetup on ESC
        #[cfg(feature = "rf-crsf")]
        if ActiveBoard::resolve_protocol(RfProtocol::Crsf as u8) == RfProtocol::Crsf {
            storage.active_model.rf_protocol = RfProtocol::Crsf as u8;
            ctrl.state = MenuState::FailsafeSetup;
            ctrl.sub_idx = 5;
            update_failsafe_setup(&mut ctrl, &mut lcd, &ok_key, &mut storage, &rf_chs, &mut buzzer);
            assert_eq!(ctrl.state, MenuState::CrsfSetup);

            ctrl.state = MenuState::FailsafeSetup;
            update_failsafe_setup(&mut ctrl, &mut lcd, &esc_key, &mut storage, &rf_chs, &mut buzzer);
            assert_eq!(ctrl.state, MenuState::RxSetup);
            assert_eq!(ctrl.selected_item, 5);
        }

        // DSM triggers bind on row 0 OK
        #[cfg(feature = "rf-dsm")]
        if ActiveBoard::resolve_protocol(RfProtocol::Dsm as u8) == RfProtocol::Dsm {
            storage.active_model.rf_protocol = RfProtocol::Dsm as u8;
            ctrl.state = MenuState::FailsafeSetup;
            ctrl.selected_item = 0;
            ctrl.request_bind = false;
            update_failsafe_setup(&mut ctrl, &mut lcd, &ok_key, &mut storage, &rf_chs, &mut buzzer);
            assert!(ctrl.request_bind);
            assert_eq!(ctrl.state, MenuState::Closed);
        }
    }

    #[cfg(feature = "dsm-fwd-prog")]
    #[test]
    fn test_dsm_fwd_prog_hidden_on_native_serial() {
        if ActiveBoard::resolve_protocol(RfProtocol::Dsm as u8) != RfProtocol::Dsm {
            return;
        }
        let mut ctrl = MenuController::new();
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();
        let mut buzzer = Buzzer::new();
        let rf_chs = [1500u16; crate::mixer::NUM_CHANNELS];
        let mut ok_key = idle_keys();
        ok_key.ok = true;
        storage.active_model.rf_protocol = RfProtocol::Dsm as u8;

        // MPM bus: [Forward Prog] is Protocol Setup row 8 and opens the DSM screen.
        storage.active_model.dsm_sub_proto = 0;
        ctrl.state = MenuState::RxSetup;
        ctrl.selected_item = 8;
        update_rx_setup(&mut ctrl, &mut lcd, &ok_key, &mut storage, &mut buzzer);
        assert_eq!(ctrl.state, MenuState::DsmSetup);
        crate::dsm::get_config_engine().exit();

        // Native 125k bus: there is no row 8; the cursor clamps to Failsafe (row 7).
        storage.active_model.dsm_sub_proto = crate::dsm::DSM_NATIVE_SERIAL_BIT;
        ctrl.state = MenuState::RxSetup;
        ctrl.selected_item = 8;
        update_rx_setup(&mut ctrl, &mut lcd, &ok_key, &mut storage, &mut buzzer);
        assert_ne!(ctrl.state, MenuState::DsmSetup);

        // DSM Failsafe screen: only [Start Bind], so item 1 can't open Forward Prog.
        ctrl.state = MenuState::FailsafeSetup;
        ctrl.selected_item = 1;
        ctrl.request_bind = false;
        update_failsafe_setup(&mut ctrl, &mut lcd, &ok_key, &mut storage, &rf_chs, &mut buzzer);
        assert_ne!(ctrl.state, MenuState::DsmSetup);
        assert_eq!(ctrl.selected_item, 0);

        *crate::dsm::get_config_engine() = crate::dsm::fwd_prog::DsmConfigEngine::new();
    }
}


