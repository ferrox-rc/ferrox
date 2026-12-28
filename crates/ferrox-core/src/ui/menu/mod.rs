//! Settings and Diagnostics Menu Subsystem.
//!
//! Provides navigation, 20-model memory management, channel reversing,
//! 5/9-point throttle curve editing with real-time spline visualization,
//! configuration editing with Flash persistence, live channel monitoring,
//! raw ADC diagnostics, and native ExpressLRS / CRSF configuration.

pub use crate::ui::format;
pub use crate::ui::widgets;
pub mod screens;

use crate::adc;
use crate::board::{ActiveBoard, BoardProfile};
use crate::buzzer::Buzzer;
use crate::display::St7567;
use crate::storage::RadioStorage;
use crate::trim::TrimController;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MenuState {
    Closed,
    MainMenu,
    ModelSelect,
    ModelSetup,
    DualRateExpo,
    ThrottleCurve,
    WingMixer,
    MixerLineEdit,
    GlobalVars,
    #[cfg(feature = "multiswitch")]
    MultiSwitchSetup,
    #[cfg(feature = "multiswitch")]
    MultiSwitchPageSetup,
    #[cfg(feature = "multiswitch")]
    MultiSwitchButtonSetup,
    LogicalSwitches,
    AuxChannels,
    ChannelReverse,
    OutputEdit,
    RadioSetup,
    HardwareSetup,
    UsbPassthrough,
    MultiFlash,
    InputSetup,
    TelemSetup,
    VarioSetup,
    TimerSetup,
    #[cfg(any(feature = "sd-logging", test))]
    ModelSdBackup,
    SoaringSetup,
    RxSetup,
    FailsafeSetup,
    CrsfSetup,
    DsmSetup,
    #[cfg(any(
        feature = "rx-cfg-access",
        feature = "rx-cfg-frsky-gyro",
        feature = "rx-cfg-hott",
        feature = "rx-cfg-futaba-sbus2"
    ))]
    RxConfig,
    ChannelMonitor,
    DiagAnas,
    SystemInfo,
}

#[derive(Copy, Clone, Debug)]
pub struct NavKeys {
    pub ok: bool,
    pub cancel: bool,
    pub up: bool,
    pub down: bool,
    pub bind: bool,
    pub sw_change: Option<u8>,
    pub dr_change: Option<u8>,
    pub pot_change: Option<u8>,
}

pub struct MenuController {
    pub state: MenuState,
    pub return_state: MenuState,
    pub selected_item: usize,
    pub scroll_offset: usize,
    pub main_menu_selected: usize,
    pub main_menu_scroll: usize,
    pub page_idx: usize,
    pub sub_idx: usize,
    pub edit_val: i32,
    pub editing: bool,
    pub request_calibration: bool,
    pub request_bind: bool,
    pub request_telem_reset: bool,
    #[cfg(feature = "multiswitch")]
    pub multiswitch_dirty: bool,
    prev_keys: u16,
    pub waiting_release: bool,
    up_hold_ms: u16,
    down_hold_ms: u16,
    repeat_timer_ms: u16,
    prev_switches: crate::input::Switches,
    prev_vr1: i16,
    prev_vr2: i16,
    jog_repeat_timer_ms: u16,
    jog_deflection_dir: i8,
}

impl Default for MenuController {
    fn default() -> Self {
        Self::new()
    }
}

impl MenuController {
    pub const fn new() -> Self {
        Self {
            state: MenuState::Closed,
            return_state: MenuState::Closed,
            selected_item: 0,
            scroll_offset: 0,
            main_menu_selected: 0,
            main_menu_scroll: 0,
            page_idx: 0,
            sub_idx: 0,
            edit_val: 0,
            editing: false,
            request_calibration: false,
            request_bind: false,
            request_telem_reset: false,
            #[cfg(feature = "multiswitch")]
            multiswitch_dirty: false,
            prev_keys: 0xFFFF,
            waiting_release: false,
            up_hold_ms: 0,
            down_hold_ms: 0,
            repeat_timer_ms: 0,
            prev_switches: crate::input::Switches::new(),
            prev_vr1: 0,
            prev_vr2: 0,
            jog_repeat_timer_ms: 0,
            jog_deflection_dir: 0,
        }
    }

    /// Open the main settings menu.
    pub fn open(&mut self, buzzer: &mut Buzzer) {
        self.open_at(MenuState::MainMenu, buzzer);
    }

    /// Open a specific menu screen directly (used by EdgeTX SYS/MDL/TELE/MENU shortcuts).
    pub fn open_at(&mut self, state: MenuState, buzzer: &mut Buzzer) {
        self.state = state;
        self.return_state = MenuState::Closed;
        self.selected_item = 0;
        self.scroll_offset = 0;
        self.main_menu_selected = 0;
        self.main_menu_scroll = 0;
        self.page_idx = 0;
        self.sub_idx = 0;
        self.edit_val = 0;
        self.editing = false;
        self.request_calibration = false;
        self.request_bind = false;
        self.request_telem_reset = false;
        self.waiting_release = true;
        self.prev_keys = 0xFFFF;
        self.up_hold_ms = 0;
        self.down_hold_ms = 0;
        self.repeat_timer_ms = 0;
        buzzer.click();
    }

    /// Close the menu immediately and return to the flight dashboard.
    pub fn close(&mut self, buzzer: &mut Buzzer) {
        if crate::usb::passthrough::is_active() {
            crate::usb::passthrough::stop();
        }
        #[cfg(any(
            feature = "rx-cfg-access",
            feature = "rx-cfg-frsky-gyro",
            feature = "rx-cfg-hott",
            feature = "rx-cfg-futaba-sbus2"
        ))]
        if crate::rx_config::is_active() {
            crate::rx_config::close_tool();
        }
        if self.state != MenuState::Closed {
            self.state = MenuState::Closed;
            self.editing = false;
            self.waiting_release = true;
            buzzer.click();
        }
    }

    /// Cycle between sibling EdgeTX Model or System menu screens when not editing.
    pub fn switch_edgetx_tab(&mut self, forward: bool, buzzer: &mut Buzzer) {
        if !self.is_active() || self.editing {
            return;
        }
        #[cfg(any(
            feature = "rx-cfg-access",
            feature = "rx-cfg-frsky-gyro",
            feature = "rx-cfg-hott",
            feature = "rx-cfg-futaba-sbus2"
        ))]
        if self.state == MenuState::RxConfig {
            let key = if forward {
                crate::rx_config::RxKey::PageNext
            } else {
                crate::rx_config::RxKey::PagePrev
            };
            let _ = crate::rx_config::with_active_backend(|b| {
                b.handle_key(key, crate::time::millis())
            });
            buzzer.play_tone(2200, 25);
            return;
        }
        const MDL_TABS: &[MenuState] = &[
            MenuState::ModelSetup,
            MenuState::WingMixer,
            MenuState::DualRateExpo,
            MenuState::ThrottleCurve,
            MenuState::AuxChannels,
            MenuState::ChannelReverse,
            MenuState::LogicalSwitches,
            MenuState::TimerSetup,
            MenuState::TelemSetup,
            MenuState::VarioSetup,
            MenuState::SoaringSetup,
            MenuState::GlobalVars,
            MenuState::RxSetup,
        ];
        const SYS_TABS: &[MenuState] = &[
            MenuState::RadioSetup,
            MenuState::HardwareSetup,
            MenuState::ChannelMonitor,
            MenuState::DiagAnas,
            MenuState::SystemInfo,
        ];

        let group = if let Some(idx) = MDL_TABS.iter().position(|&s| s == self.state) {
            Some((MDL_TABS, idx))
        } else {
            SYS_TABS
                .iter()
                .position(|&s| s == self.state)
                .map(|idx| (SYS_TABS, idx))
        };

        if let Some((tabs, idx)) = group {
            let next_idx = if forward {
                (idx + 1) % tabs.len()
            } else if idx == 0 {
                tabs.len() - 1
            } else {
                idx - 1
            };
            self.state = tabs[next_idx];
            self.selected_item = 0;
            self.scroll_offset = 0;
            self.page_idx = 0;
            self.sub_idx = 0;
            self.editing = false;
            buzzer.play_tone(2200, 30);
        }
    }

    /// Return safely to Main Menu, preserving cursor index and scroll offset.
    pub fn return_to_main_menu(&mut self) {
        self.state = MenuState::MainMenu;
        self.selected_item = self.main_menu_selected;
        self.scroll_offset = self.main_menu_scroll;
        self.editing = false;
        self.waiting_release = true;
    }

    /// Returns true if any menu or diagnostic screen is active.
    pub fn is_active(&self) -> bool {
        self.state != MenuState::Closed
    }

    /// Returns true if the vario setup screen is currently open.
    pub fn is_vario_setup(&self) -> bool {
        self.state == MenuState::VarioSetup
    }

    /// Process navigation keys, update menu state, and render display.
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        lcd: &mut St7567,
        keys: u16,
        switches: &crate::input::Switches,
        pots: &crate::input::Pots,
        storage: &mut RadioStorage,
        trims: &mut TrimController,
        raw_adc: &[u16; adc::NUM_CHANNELS],
        rf_chs: &[u16; crate::mixer::NUM_CHANNELS],
        buzzer: &mut Buzzer,
    ) {
        // Initialize jog wheel tracking positions on first update after menu opened
        if self.prev_keys == 0xFFFF {
            self.prev_vr1 = pots.vr1;
            self.prev_vr2 = pots.vr2;
        }

        // Key release tracking (bit 10: OK, bit 11: Cancel, bit 9: Up, bit 8: Down, bit 12: Bind)
        if self.waiting_release
            && (keys & ((1 << 8) | (1 << 9) | (1 << 10) | (1 << 11) | (1 << 12))) == 0
        {
            self.waiting_release = false;
        }

        let newly_pressed = if self.waiting_release {
            0
        } else {
            keys & !self.prev_keys
        };
        self.prev_keys = keys;

        let raw_down = !ActiveBoard::HAS_ROTARY_ENCODER
            && (keys & (1 << 8)) != 0
            && !self.waiting_release;
        let raw_up = !ActiveBoard::HAS_ROTARY_ENCODER
            && (keys & (1 << 9)) != 0
            && !self.waiting_release;

        let mut down_pressed = if ActiveBoard::HAS_ROTARY_ENCODER {
            !self.waiting_release && (keys & (1 << 8)) != 0
        } else {
            (newly_pressed & (1 << 8)) != 0
        };
        let mut up_pressed = if ActiveBoard::HAS_ROTARY_ENCODER {
            !self.waiting_release && (keys & (1 << 9)) != 0
        } else {
            (newly_pressed & (1 << 9)) != 0
        };

        // Auto-repeat when UP or DOWN is held (quick traversal of lists, values, and characters)
        if raw_down {
            self.down_hold_ms = self.down_hold_ms.saturating_add(20);
            if self.down_hold_ms >= 300 {
                self.repeat_timer_ms = self.repeat_timer_ms.saturating_add(20);
                if self.repeat_timer_ms >= 70 {
                    down_pressed = true;
                    self.repeat_timer_ms = 0;
                }
            }
        } else {
            self.down_hold_ms = 0;
        }

        if raw_up {
            self.up_hold_ms = self.up_hold_ms.saturating_add(20);
            if self.up_hold_ms >= 300 {
                self.repeat_timer_ms = self.repeat_timer_ms.saturating_add(20);
                if self.repeat_timer_ms >= 70 {
                    up_pressed = true;
                    self.repeat_timer_ms = 0;
                }
            }
        } else {
            self.up_hold_ms = 0;
        }

        if !raw_down && !raw_up {
            self.repeat_timer_ms = 0;
        }

        // Potentiometer / Jog Wheel auto-detection during source assignment
        let is_source_selection = self.editing
            && (self.state == MenuState::AuxChannels
                || (self.state == MenuState::MixerLineEdit && self.selected_item == 1));
        let mut pot_change = None;
        let vra_mode = storage.radio.get_raw_adc_mode(4);
        let vrb_mode = storage.radio.get_raw_adc_mode(5);

        if is_source_selection {
            if ActiveBoard::HAS_JOG_WHEELS && vra_mode.is_pot() && pots.vr1.abs() >= 300 {
                pot_change = Some(5); // MixSource::Vra
            } else if ActiveBoard::HAS_JOG_WHEELS && vrb_mode.is_pot() && pots.vr2.abs() >= 300 {
                pot_change = Some(6); // MixSource::Vrb
            } else if (pots.vr1 - self.prev_vr1).abs() >= 300 {
                pot_change = Some(5); // MixSource::Vra
                self.prev_vr1 = pots.vr1;
            } else if (pots.vr2 - self.prev_vr2).abs() >= 300 {
                pot_change = Some(6); // MixSource::Vrb
                self.prev_vr2 = pots.vr2;
            }
        }

        // Jog Wheel / Potentiometer Navigation
        // Incremental button-like mode:
        // - Deflecting to one end (> 300 or < -300) steps position by exactly one line.
        // - Holding at the end does NOT repeat.
        // - Must return to the neutral middle deadband ([-300, 300]) to re-arm for the next line change.
        // - Active for Default (spring wheels), Pot, and PotDetent (detented pots).
        // - Switch modes (TwoPos, ThreePos, etc.) and InputSetup screen are excluded to prevent runaway scrolling.
        if ActiveBoard::HAS_JOG_WHEELS
            && !is_source_selection
            && self.state != MenuState::InputSetup
        {
            let mut current_dir: i8 = 0;

            // Check VRA (Channel 4)
            match vra_mode {
                crate::storage::AdcInputMode::Default
                | crate::storage::AdcInputMode::Pot
                | crate::storage::AdcInputMode::PotDetent => {
                    if pots.vr1 > 300 {
                        current_dir = 1;
                    } else if pots.vr1 < -300 {
                        current_dir = -1;
                    }
                }
                _ => {}
            }

            // Check VRB (Channel 5) if VRA is centered / inactive
            if current_dir == 0 {
                match vrb_mode {
                    crate::storage::AdcInputMode::Default
                    | crate::storage::AdcInputMode::Pot
                    | crate::storage::AdcInputMode::PotDetent => {
                        if pots.vr2 > 300 {
                            current_dir = 1;
                        } else if pots.vr2 < -300 {
                            current_dir = -1;
                        }
                    }
                    _ => {}
                }
            }

            if current_dir != 0 {
                if self.jog_deflection_dir == 0 {
                    if current_dir == 1 {
                        down_pressed = true;
                    } else {
                        up_pressed = true;
                    }
                    self.jog_deflection_dir = current_dir;
                }
            } else {
                self.jog_deflection_dir = 0;
            }
            self.jog_repeat_timer_ms = 0;

            // Keep baseline tracking for jog wheels
            if vra_mode.is_pot() {
                self.prev_vr1 = pots.vr1;
            }
            if vrb_mode.is_pot() {
                self.prev_vr2 = pots.vr2;
            }
        } else {
            self.prev_vr1 = pots.vr1;
            self.prev_vr2 = pots.vr2;
            self.jog_deflection_dir = 0;
            self.jog_repeat_timer_ms = 0;
        }

        let sw_change = switches.detect_condition_change(&self.prev_switches);
        let dr_change = switches.detect_dr_switch_change(&self.prev_switches);
        self.prev_switches = *switches;

        // On rotary-encoder radios, rolling clockwise/right emits `down` (natural for
        // vertical list scrolling), whereas edit mode expects `up` to increment/advance.
        // Swap `up`/`down` while editing so clockwise/right consistently increments values.
        let (nav_up, nav_down) = if ActiveBoard::HAS_ROTARY_ENCODER && self.editing {
            (down_pressed, up_pressed)
        } else {
            (up_pressed, down_pressed)
        };

        let nav_keys = NavKeys {
            ok: (newly_pressed & (1 << 10)) != 0,
            cancel: (newly_pressed & (1 << 11)) != 0,
            up: nav_up,
            down: nav_down,
            bind: (newly_pressed & (1 << 12)) != 0,
            sw_change,
            dr_change,
            pot_change,
        };

        if self.state == MenuState::Closed {
            return;
        }

        lcd.clear_buffer();

        match self.state {
            MenuState::Closed => {}
            MenuState::MainMenu => {
                screens::main_menu::update(self, lcd, &nav_keys, storage, buzzer);
            }
            MenuState::ModelSelect => {
                screens::model::update_select(self, lcd, &nav_keys, storage, trims, buzzer);
            }
            MenuState::ModelSetup => {
                screens::model::update_setup(self, lcd, &nav_keys, storage, buzzer);
            }
            MenuState::DualRateExpo => {
                screens::mixer::update_dual_rate(self, lcd, &nav_keys, storage, buzzer);
            }
            MenuState::ThrottleCurve => {
                screens::mixer::update_throttle_curve(self, lcd, &nav_keys, storage, buzzer);
            }
            MenuState::WingMixer => {
                screens::mixer::update_wing_mixer(self, lcd, &nav_keys, storage, buzzer);
            }
            MenuState::MixerLineEdit => {
                screens::mixer::update_mixer_line_edit(self, lcd, &nav_keys, storage, buzzer);
            }
            MenuState::GlobalVars => {
                screens::mixer::update_global_vars(self, lcd, &nav_keys, storage, buzzer);
            }
            #[cfg(feature = "multiswitch")]
            MenuState::MultiSwitchSetup
            | MenuState::MultiSwitchPageSetup
            | MenuState::MultiSwitchButtonSetup => {
                screens::multiswitch::update(self, lcd, &nav_keys, storage, buzzer);
            }
            MenuState::LogicalSwitches => {
                screens::mixer::update_logical_switches(
                    self, lcd, &nav_keys, switches, storage, buzzer,
                );
            }
            MenuState::AuxChannels => {
                screens::channels::update_aux_channels(self, lcd, &nav_keys, storage, buzzer);
            }
            MenuState::ChannelReverse => {
                screens::channels::update_channel_reverse(self, lcd, &nav_keys, storage, buzzer);
            }
            MenuState::OutputEdit => {
                screens::channels::update_output_edit(self, lcd, &nav_keys, storage, buzzer);
            }
            MenuState::RadioSetup => {
                screens::setup::update_radio_setup(self, lcd, &nav_keys, storage, trims, buzzer);
            }
            MenuState::HardwareSetup => {
                screens::setup::update_hardware_setup(self, lcd, &nav_keys, storage, buzzer);
            }
            MenuState::UsbPassthrough => {
                #[cfg(any(feature = "usb-passthrough", test))]
                screens::setup::update_usb_passthrough(self, lcd, &nav_keys, storage, buzzer);
                #[cfg(not(any(feature = "usb-passthrough", test)))]
                {
                    self.state = MenuState::RadioSetup;
                }
            }
            MenuState::MultiFlash => {
                #[cfg(any(feature = "sd-logging", test))]
                screens::setup::update_multi_flash(self, lcd, &nav_keys, buzzer);
                #[cfg(not(any(feature = "sd-logging", test)))]
                {
                    let _ = (lcd, &nav_keys, buzzer);
                    self.state = MenuState::RadioSetup;
                }
            }
            MenuState::InputSetup => {
                screens::setup::update_input_setup(self, lcd, &nav_keys, storage, buzzer);
            }
            MenuState::TelemSetup => {
                screens::setup::update_telem_setup(self, lcd, &nav_keys, storage, buzzer);
            }
            MenuState::VarioSetup => {
                screens::model::update_vario_setup(self, lcd, &nav_keys, storage, buzzer);
            }
            MenuState::TimerSetup => {
                screens::model::update_timer_setup(self, lcd, &nav_keys, storage, buzzer);
            }
            #[cfg(any(feature = "sd-logging", test))]
            MenuState::ModelSdBackup => {
                screens::model::update_sd_backup(self, lcd, &nav_keys, storage, buzzer);
            }
            MenuState::SoaringSetup => {
                #[cfg(any(feature = "soaring", test))]
                screens::soaring::update_soaring_setup(self, lcd, &nav_keys, storage, buzzer);
                #[cfg(not(any(feature = "soaring", test)))]
                {
                    let _ = (lcd, &nav_keys, storage, buzzer);
                    self.state = MenuState::ModelSetup;
                }
            }
            MenuState::RxSetup => {
                screens::setup::update_rx_setup(self, lcd, &nav_keys, storage, buzzer);
            }
            MenuState::FailsafeSetup => {
                screens::setup::update_failsafe_setup(
                    self, lcd, &nav_keys, storage, rf_chs, buzzer,
                );
            }
            MenuState::CrsfSetup => {
                #[cfg(feature = "rf-crsf")]
                screens::crsf::update(self, lcd, &nav_keys, buzzer);
                #[cfg(not(feature = "rf-crsf"))]
                {
                    self.state = MenuState::RxSetup;
                }
            }
            MenuState::DsmSetup => {
                #[cfg(feature = "dsm-fwd-prog")]
                screens::dsm::update(self, lcd, &nav_keys, buzzer);
                #[cfg(not(feature = "dsm-fwd-prog"))]
                {
                    self.state = MenuState::RxSetup;
                }
            }
            #[cfg(any(
                feature = "rx-cfg-access",
                feature = "rx-cfg-frsky-gyro",
                feature = "rx-cfg-hott",
                feature = "rx-cfg-futaba-sbus2"
            ))]
            MenuState::RxConfig => {
                screens::rx_config::update(
                    self,
                    lcd,
                    &nav_keys,
                    storage,
                    crate::time::millis(),
                    buzzer,
                );
            }
            MenuState::ChannelMonitor => {
                screens::channels::update_channel_monitor(
                    self, lcd, &nav_keys, storage, rf_chs, buzzer,
                );
            }
            MenuState::DiagAnas => {
                screens::diag::update_diag_anas(
                    self,
                    lcd,
                    &nav_keys,
                    raw_adc,
                    switches,
                    storage.radio.stick_mode,
                    buzzer,
                );
            }
            MenuState::SystemInfo => {
                screens::diag::update_system_info(self, lcd, &nav_keys, buzzer);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_menu_return_to_main_menu_preserves_position() {
        let mut ctrl = MenuController::new();
        let mut buzzer = Buzzer::new();

        ctrl.open(&mut buzzer);
        assert_eq!(ctrl.state, MenuState::MainMenu);
        assert_eq!(ctrl.selected_item, 0);
        assert_eq!(ctrl.scroll_offset, 0);

        // Simulate navigating to item 7 ("Radio Setup")
        ctrl.selected_item = 7;
        ctrl.scroll_offset = 5;
        ctrl.main_menu_selected = 7;
        ctrl.main_menu_scroll = 5;

        // Enter sub-menu: indices reset
        ctrl.state = MenuState::RadioSetup;
        ctrl.selected_item = 0;
        ctrl.scroll_offset = 0;
        ctrl.editing = true;

        // Return to main menu
        ctrl.return_to_main_menu();

        assert_eq!(ctrl.state, MenuState::MainMenu);
        assert_eq!(ctrl.selected_item, 7);
        assert_eq!(ctrl.scroll_offset, 5);
        assert!(!ctrl.editing);
        assert!(ctrl.waiting_release);
    }

    #[test]
    fn test_jog_wheel_menu_navigation() {
        if !ActiveBoard::HAS_JOG_WHEELS {
            return;
        }
        let mut ctrl = MenuController::new();
        let mut buzzer = Buzzer::new();
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();
        let mut trims = TrimController::new();
        let switches = crate::input::Switches::new();
        let raw_adc = [2048u16; adc::NUM_CHANNELS];
        let rf_chs = [1500u16; crate::mixer::NUM_CHANNELS];

        ctrl.open(&mut buzzer);
        assert_eq!(ctrl.selected_item, 0);

        let mut pots = crate::input::Pots::default();
        ctrl.update(
            &mut lcd,
            0,
            &switches,
            &pots,
            &mut storage,
            &mut trims,
            &raw_adc,
            &rf_chs,
            &mut buzzer,
        );
        assert_eq!(ctrl.selected_item, 0);

        // Deflecting VR1 clockwise (> 300 counts) triggers DOWN
        pots.vr1 = 350;
        ctrl.update(
            &mut lcd,
            0,
            &switches,
            &pots,
            &mut storage,
            &mut trims,
            &raw_adc,
            &rf_chs,
            &mut buzzer,
        );
        assert_eq!(ctrl.selected_item, 1);

        // Holding VR1 deflected at 350 counts for multiple frames does NOT repeat (stays at 1)
        for _ in 0..10 {
            ctrl.update(
                &mut lcd,
                0,
                &switches,
                &pots,
                &mut storage,
                &mut trims,
                &raw_adc,
                &rf_chs,
                &mut buzzer,
            );
            assert_eq!(ctrl.selected_item, 1);
        }

        // Spring returns VR1 back to center (0 counts) -> position remains UNCHANGED, rearms trigger!
        pots.vr1 = 0;
        ctrl.update(
            &mut lcd,
            0,
            &switches,
            &pots,
            &mut storage,
            &mut trims,
            &raw_adc,
            &rf_chs,
            &mut buzzer,
        );
        assert_eq!(ctrl.selected_item, 1);

        // Deflecting VR2 clockwise (> 300 counts) triggers DOWN again
        pots.vr2 = 350;
        ctrl.update(
            &mut lcd,
            0,
            &switches,
            &pots,
            &mut storage,
            &mut trims,
            &raw_adc,
            &rf_chs,
            &mut buzzer,
        );
        assert_eq!(ctrl.selected_item, 2);

        // Spring returns VR2 back to center (0 counts) -> position remains UNCHANGED!
        pots.vr2 = 0;
        ctrl.update(
            &mut lcd,
            0,
            &switches,
            &pots,
            &mut storage,
            &mut trims,
            &raw_adc,
            &rf_chs,
            &mut buzzer,
        );
        assert_eq!(ctrl.selected_item, 2);

        // Deflecting VR1 counter-clockwise (< -300 counts) triggers UP
        pots.vr1 = -350;
        ctrl.update(
            &mut lcd,
            0,
            &switches,
            &pots,
            &mut storage,
            &mut trims,
            &raw_adc,
            &rf_chs,
            &mut buzzer,
        );
        assert_eq!(ctrl.selected_item, 1);
    }

    #[test]
    fn test_continuous_pot_detent_rotary_navigation() {
        if !ActiveBoard::HAS_JOG_WHEELS {
            return;
        }
        let mut ctrl = MenuController::new();
        let mut buzzer = Buzzer::new();
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();
        let mut trims = TrimController::new();
        let switches = crate::input::Switches::new();
        let raw_adc = [2048u16; adc::NUM_CHANNELS];
        let rf_chs = [1500u16; crate::mixer::NUM_CHANNELS];

        // Configure VRA (channel 4) as PotDetent (index 6)
        storage.radio.adc_modes[4] = 6;

        ctrl.open(&mut buzzer);
        assert_eq!(ctrl.selected_item, 0);

        let mut pots = crate::input::Pots::default();
        // Frame 1: establishes baseline prev_vr1 = 0
        ctrl.update(
            &mut lcd,
            0,
            &switches,
            &pots,
            &mut storage,
            &mut trims,
            &raw_adc,
            &rf_chs,
            &mut buzzer,
        );
        assert_eq!(ctrl.selected_item, 0);

        // Flick VRA clockwise (> 300 counts) -> triggers DOWN step to 1
        pots.vr1 = 350;
        ctrl.update(
            &mut lcd,
            0,
            &switches,
            &pots,
            &mut storage,
            &mut trims,
            &raw_adc,
            &rf_chs,
            &mut buzzer,
        );
        assert_eq!(ctrl.selected_item, 1);

        // Holding at 350 counts: no auto-repeat! Position remains 1!
        for _ in 0..10 {
            ctrl.update(
                &mut lcd,
                0,
                &switches,
                &pots,
                &mut storage,
                &mut trims,
                &raw_adc,
                &rf_chs,
                &mut buzzer,
            );
            assert_eq!(ctrl.selected_item, 1);
        }

        // Return to middle deadband (0 counts) -> position remains 1, rearms trigger!
        pots.vr1 = 0;
        ctrl.update(
            &mut lcd,
            0,
            &switches,
            &pots,
            &mut storage,
            &mut trims,
            &raw_adc,
            &rf_chs,
            &mut buzzer,
        );
        assert_eq!(ctrl.selected_item, 1);

        // Flick VRA counter-clockwise (< -300 counts) -> triggers UP step to 0
        pots.vr1 = -350;
        ctrl.update(
            &mut lcd,
            0,
            &switches,
            &pots,
            &mut storage,
            &mut trims,
            &raw_adc,
            &rf_chs,
            &mut buzzer,
        );
        assert_eq!(ctrl.selected_item, 0);
    }

    #[test]
    fn test_input_setup_cycling_does_not_trigger_jog_scroll() {
        if !ActiveBoard::HAS_JOG_WHEELS {
            return;
        }
        let mut ctrl = MenuController::new();
        let mut buzzer = Buzzer::new();
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();
        let mut trims = TrimController::new();
        let switches = crate::input::Switches::new();
        let raw_adc = [2048u16; adc::NUM_CHANNELS];
        let rf_chs = [1500u16; crate::mixer::NUM_CHANNELS];

        ctrl.state = MenuState::InputSetup;
        ctrl.selected_item = 4; // VRA

        let pots = crate::input::Pots {
            vr1: 1000,
            ..Default::default()
        };

        ctrl.update(
            &mut lcd,
            0,
            &switches,
            &pots,
            &mut storage,
            &mut trims,
            &raw_adc,
            &rf_chs,
            &mut buzzer,
        );

        // Position MUST stay rock-solid at 4, preventing runaway cursor jumping
        assert_eq!(ctrl.selected_item, 4);
    }

    #[test]
    fn test_switch_mode_on_pot_does_not_trigger_jog_scroll() {
        if !ActiveBoard::HAS_JOG_WHEELS {
            return;
        }
        let mut ctrl = MenuController::new();
        let mut buzzer = Buzzer::new();
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();
        let mut trims = TrimController::new();
        let switches = crate::input::Switches::new();
        let raw_adc = [2048u16; adc::NUM_CHANNELS];
        let rf_chs = [1500u16; crate::mixer::NUM_CHANNELS];

        // Configure VRA as a TwoPos switch (2)
        storage.radio.adc_modes[4] = 2;

        ctrl.open(&mut buzzer);
        assert_eq!(ctrl.selected_item, 0);

        let pots = crate::input::Pots {
            vr1: 1000,
            ..Default::default()
        };

        ctrl.update(
            &mut lcd,
            0,
            &switches,
            &pots,
            &mut storage,
            &mut trims,
            &raw_adc,
            &rf_chs,
            &mut buzzer,
        );

        // TwoPos switch MUST NOT be treated as a held jog wheel
        assert_eq!(ctrl.selected_item, 0);
    }

    #[test]
    fn test_pot_auto_assignment_in_aux_channels() {
        let mut ctrl = MenuController::new();
        let mut buzzer = Buzzer::new();
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();
        let mut trims = TrimController::new();
        let switches = crate::input::Switches::new();
        let raw_adc = [2048u16; adc::NUM_CHANNELS];
        let rf_chs = [1500u16; crate::mixer::NUM_CHANNELS];

        ctrl.state = MenuState::AuxChannels;
        ctrl.selected_item = 0; // CH5
        ctrl.editing = true;

        let mut pots = crate::input::Pots::default();
        ctrl.update(
            &mut lcd,
            0,
            &switches,
            &pots,
            &mut storage,
            &mut trims,
            &raw_adc,
            &rf_chs,
            &mut buzzer,
        );

        // Deflect VR1 past 300 counts -> auto-assigns MixSource::Vra (5)
        pots.vr1 = 350;
        ctrl.update(
            &mut lcd,
            0,
            &switches,
            &pots,
            &mut storage,
            &mut trims,
            &raw_adc,
            &rf_chs,
            &mut buzzer,
        );
        assert_eq!(storage.active_model.channels[0].source, 5);

        // Neutralize VR1 within deadband/delta, deflect VR2 past 300 counts -> auto-assigns MixSource::Vrb (6)
        pots.vr1 = 100;
        pots.vr2 = 350;
        ctrl.update(
            &mut lcd,
            0,
            &switches,
            &pots,
            &mut storage,
            &mut trims,
            &raw_adc,
            &rf_chs,
            &mut buzzer,
        );
        assert_eq!(storage.active_model.channels[0].source, 6);
    }

    #[test]
    fn test_telem_setup_navigation_and_cycling() {
        let mut ctrl = MenuController::new();
        let mut buzzer = Buzzer::new();
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();

        ctrl.state = MenuState::TelemSetup;
        ctrl.selected_item = 0;
        ctrl.scroll_offset = 0;

        assert_eq!(storage.active_model.telem_slots, [0, 1, 2, 3]);

        let mut nav = NavKeys {
            ok: true,
            cancel: false,
            up: false,
            down: false,
            bind: false,
            sw_change: None,
            dr_change: None,
            pot_change: None,
        };

        #[cfg(feature = "advanced-telem")]
        {
            assert_eq!(storage.active_model.telem_layout, crate::storage::TELEM_LAYOUT_4);
            // Press OK on row 0 (P5 Layout) -> 6-TILE, then 8-TILE, then back to 4-TILE
            screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
            assert_eq!(storage.active_model.telem_layout, crate::storage::TELEM_LAYOUT_6);
            screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
            assert_eq!(storage.active_model.telem_layout, crate::storage::TELEM_LAYOUT_8);
            screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
            assert_eq!(storage.active_model.telem_layout, crate::storage::TELEM_LAYOUT_4);

            // Move down to Slot 0 (row 1: Top-L)
            nav.ok = false;
            nav.down = true;
            screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
            assert_eq!(ctrl.selected_item, 1);
            nav.down = false;
            nav.ok = true;
        }

        let slot0_row = ctrl.selected_item;
        // Press OK to enter edit mode on Slot 0, then UP to advance 0 -> 1 (LQ/RSSI), then OK to save
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert!(ctrl.editing);
        nav.ok = false;
        nav.up = true;
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(storage.active_model.telem_slots[0], 1);
        nav.up = false;
        nav.ok = true;
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert!(!ctrl.editing);

        // Move down to Slot 1 (Top-R), enter edit mode, step UP 1 -> 2 (TX BAT), save
        nav.ok = false;
        nav.down = true;
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(ctrl.selected_item, slot0_row + 1);
        nav.down = false;
        nav.ok = true;
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        nav.ok = false;
        nav.up = true;
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(storage.active_model.telem_slots[1], 2);
        nav.up = false;
        nav.ok = true;
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert!(!ctrl.editing);

        // Press Cancel -> return to ModelSetup
        nav.ok = false;
        nav.cancel = true;
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(ctrl.state, MenuState::ModelSetup);
        assert_eq!(ctrl.selected_item, 6);
        assert_eq!(ctrl.scroll_offset, 3);
    }

    #[test]
    fn test_telem_setup_full_cycle_and_timer() {
        let mut ctrl = MenuController::new();
        let mut buzzer = Buzzer::new();
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();

        ctrl.state = MenuState::TelemSetup;
        #[cfg(feature = "advanced-telem")]
        {
            ctrl.selected_item = 1; // Slot 0 (Top-L)
        }
        #[cfg(not(feature = "advanced-telem"))]
        {
            ctrl.selected_item = 0; // Slot 0 (Top-L)
        }
        ctrl.scroll_offset = 0;

        let mut nav = NavKeys {
            ok: true,
            cancel: false,
            up: false,
            down: false,
            bind: false,
            sw_change: None,
            dr_change: None,
            pot_change: None,
        };

        // Enter edit mode on Slot 0
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert!(ctrl.editing);
        nav.ok = false;
        nav.up = true;

        // Cycle through all protocol-supported sensors on slot 0 and confirm wrap back to 0
        let proto = crate::board::ActiveBoard::resolve_protocol(storage.active_model.rf_protocol);
        let mut expected_list = [0u8; 32];
        let mut count = 0usize;
        for id in 1..(screens::setup::TELEM_SENSOR_NAMES.len() as u8) {
            if screens::setup::is_sensor_supported_for_protocol(id, proto) {
                expected_list[count] = id;
                count += 1;
            }
        }
        for &expected in &expected_list[..count] {
            screens::setup::update_telem_setup(
                &mut ctrl,
                &mut lcd,
                &nav,
                &mut storage,
                &mut buzzer,
            );
            assert_eq!(storage.active_model.telem_slots[0], expected);
        }
        assert_eq!(screens::setup::TELEM_SENSOR_NAMES[11], "TIMER 1");
        assert_eq!(screens::setup::TELEM_SENSOR_NAMES[12], "VSPD");
        assert_eq!(screens::setup::TELEM_SENSOR_NAMES[13], "ALT");
        assert_eq!(screens::setup::TELEM_SENSOR_NAMES[14], "CELLS");
        assert_eq!(screens::setup::TELEM_SENSOR_NAMES[15], "RPM");
        assert_eq!(screens::setup::TELEM_SENSOR_NAMES[16], "TEMP");
        assert_eq!(screens::setup::TELEM_SENSOR_NAMES[17], "GSPD");
        assert_eq!(screens::setup::TELEM_SENSOR_NAMES[18], "SATS");
        assert_eq!(screens::setup::TELEM_SENSOR_NAMES[19], "HDG");
        assert_eq!(screens::setup::TELEM_SENSOR_NAMES[20], "PITCH");
        assert_eq!(screens::setup::TELEM_SENSOR_NAMES[21], "ROLL");
        assert_eq!(screens::setup::TELEM_SENSOR_NAMES[22], "OFF");
        assert_eq!(screens::setup::TELEM_SENSOR_NAMES[23], "1RSS dBm");
        assert_eq!(screens::setup::TELEM_SENSOR_NAMES[24], "2RSS dBm");
        assert_eq!(screens::setup::TELEM_SENSOR_NAMES[25], "GALT");
        assert_eq!(screens::setup::TELEM_SENSOR_NAMES[29], "TIMER 2");
        assert_eq!(screens::setup::TELEM_SENSOR_NAMES[30], "TIMER 3");
        assert_eq!(screens::setup::TELEM_SENSOR_NAMES[31], "TIMER 4");

        // Next UP wraps back to 0 (RX BAT)
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(storage.active_model.telem_slots[0], 0);
        assert_eq!(screens::setup::TELEM_SENSOR_NAMES[0], "RX BAT");

        // Pressing DOWN steps backwards to Timer 4 (31), which is universal on all protocols
        nav.up = false;
        nav.down = true;
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(storage.active_model.telem_slots[0], 31);
    }

    #[test]
    fn test_telem_setup_no_text_overlap() {
        let all_labels = [
            "Top-L:", "Top-R:", "Btm-L:", "Btm-R:", "Slot 1:", "Slot 8:", "P4 Left:", "P4 Rght:",
        ];
        for slot in all_labels {
            let label_end_x = 4 + (slot.len() * 6);
            for sensor in screens::setup::TELEM_SENSOR_NAMES {
                // Include 2 extra chars for `[...]` edit brackets
                let val_start_x = 124 - ((sensor.len() + 2) * 6);
                assert!(
                    val_start_x > label_end_x,
                    "Bracketed sensor '[{}]' (starts at x={}) overlaps slot '{}' (ends at x={})",
                    sensor,
                    val_start_x,
                    slot,
                    label_end_x
                );
            }
        }
        // Check Startup Page radio setup row overlap
        let start_lbl_end = 4 + ("Start Pg:".len() * 6);
        let mut radio = crate::storage::RadioConfig::default_factory();
        for _ in 0..5 {
            let lbl = radio.startup_page_label();
            let val_start = 124 - (lbl.len() * 6);
            assert!(
                val_start > start_lbl_end,
                "Startup page '{}' overlaps 'Start Pg:'",
                lbl
            );
            radio.cycle_startup_page();
        }
    }

    #[test]
    fn test_telem_setup_reset_switch_and_action() {
        let mut ctrl = MenuController::new();
        let mut buzzer = Buzzer::new();
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();

        ctrl.state = MenuState::TelemSetup;
        #[cfg(feature = "advanced-telem")]
        let reset_row = 8usize;
        #[cfg(not(feature = "advanced-telem"))]
        let reset_row = 4usize;
        ctrl.selected_item = reset_row;
        ctrl.scroll_offset = reset_row.saturating_sub(3);

        let mut nav = NavKeys {
            ok: true,
            cancel: false,
            up: false,
            down: false,
            bind: false,
            sw_change: None,
            dr_change: None,
            pot_change: None,
        };

        // Press OK to edit Reset Sw
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert!(ctrl.editing);

        // Flick switch SA down (condition 2)
        nav.ok = false;
        nav.sw_change = Some(2);
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(storage.active_model.telem_reset_src, 2);

        // Press OK to save and exit edit mode
        nav.sw_change = None;
        nav.ok = true;
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert!(!ctrl.editing);

        // Move down to Action: [Reset] and press OK
        nav.ok = false;
        nav.down = true;
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(ctrl.selected_item, reset_row + 1);

        nav.down = false;
        nav.ok = true;
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert!(ctrl.request_telem_reset);
    }

    #[cfg(feature = "advanced-telem")]
    #[test]
    fn test_telem_setup_flight_view_and_ext_slots() {
        let mut ctrl = MenuController::new();
        let mut buzzer = Buzzer::new();
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();

        // Simulate legacy v1.0.0 model with zeroed _reserved tail
        storage.active_model.telem_flags = 0;
        storage.active_model.telem_slots_ext = [0; 4];
        storage.active_model.flight_view_slots = [0; 2];
        assert_eq!(
            storage.active_model.effective_telem_slot(4),
            crate::storage::TELEM_SENSOR_OFF
        );
        assert_eq!(storage.active_model.effective_flight_view_slots(), [11, 0]);

        ctrl.state = MenuState::TelemSetup;
        ctrl.selected_item = 0; // P5 Layout -> switch to 6-TILE
        let mut nav = NavKeys {
            ok: true,
            cancel: false,
            up: false,
            down: false,
            bind: false,
            sw_change: None,
            dr_change: None,
            pot_change: None,
        };
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(storage.active_model.telem_layout, crate::storage::TELEM_LAYOUT_6);
        assert_eq!(
            storage.active_model.telem_slots_ext,
            [crate::storage::TELEM_SENSOR_OFF; 4]
        );

        // Edit Slot 5 (row 5 in 6-tile mode): enter edit, step UP from OFF(22) -> next valid
        ctrl.selected_item = 5;
        ctrl.scroll_offset = 2;
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert!(ctrl.editing);
        nav.ok = false;
        nav.down = true;
        // Edit Slot 5 backward/forward and save
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_ne!(
            storage.active_model.effective_telem_slot(4),
            crate::storage::TELEM_SENSOR_OFF
        );
        nav.down = false;
        nav.ok = true;
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert!(!ctrl.editing);

        // Toggle P4 View (row 7 in 6-tile mode): FLIGHT -> MODEL -> FLIGHT
        ctrl.selected_item = 7;
        ctrl.scroll_offset = 4;
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(
            storage.active_model.flight_view_mode,
            crate::storage::FLIGHT_VIEW_MODE_MODEL
        );
        screens::setup::update_telem_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(
            storage.active_model.flight_view_mode,
            crate::storage::FLIGHT_VIEW_MODE_FLIGHT
        );
    }

    #[test]
    fn test_radio_setup_ppm_and_trainer_toggle() {
        let mut ctrl = MenuController::new();
        let mut buzzer = Buzzer::new();
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();

        ctrl.state = MenuState::HardwareSetup;
        let items = ActiveBoard::HARDWARE_EXT_ITEMS;
        let Some(ppm_out_pos) = items
            .iter()
            .position(|&it| it == crate::board::HardwareExtItem::PpmOut)
        else {
            return;
        };
        let ppm_in_pos = items
            .iter()
            .position(|&it| it == crate::board::HardwareExtItem::PpmIn)
            .unwrap();

        ctrl.selected_item = ppm_out_pos;
        ctrl.scroll_offset = ppm_out_pos.saturating_sub(2);

        assert!(!storage.radio.is_ppm_out_enabled());
        assert!(!storage.radio.is_ppm_in_enabled());

        let mut nav = NavKeys {
            ok: true,
            cancel: false,
            up: false,
            down: false,
            bind: false,
            sw_change: None,
            dr_change: None,
            pot_change: None,
        };

        // Press OK on PPM Out -> Toggle PPM Out ON
        screens::setup::update_hardware_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert!(storage.radio.is_ppm_out_enabled());
        assert!(!storage.radio.is_ppm_in_enabled());

        // Move to Trainer In
        ctrl.selected_item = ppm_in_pos;
        ctrl.scroll_offset = ppm_in_pos.saturating_sub(2);

        // Press OK on Trainer In -> Cycle to PPM In (ON)
        nav.ok = true;
        screens::setup::update_hardware_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert!(storage.radio.is_ppm_out_enabled());
        assert!(storage.radio.is_ppm_in_enabled());
        assert!(!storage.radio.is_dsm_sat_in_enabled());

        // Press OK again on Trainer In -> Cycle to DSMX SAT
        screens::setup::update_hardware_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert!(!storage.radio.is_ppm_in_enabled());
        assert!(storage.radio.is_dsm_sat_in_enabled());

        // Press OK again on Trainer In -> Cycle to OFF
        screens::setup::update_hardware_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert!(!storage.radio.is_ppm_in_enabled());
        assert!(!storage.radio.is_dsm_sat_in_enabled());
    }

    #[test]
    fn test_radio_setup_gimbal_toggle() {
        let mut ctrl = MenuController::new();
        let mut buzzer = Buzzer::new();
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();
        let mut trims = crate::trim::TrimController::new();

        ctrl.state = MenuState::RadioSetup;
        let items = ActiveBoard::RADIO_SETUP_ITEMS;
        let gimbal_pos = items
            .iter()
            .position(|&it| it == crate::board::RadioSetupItem::GimbalType)
            .unwrap();
        ctrl.selected_item = gimbal_pos;
        ctrl.scroll_offset = gimbal_pos.saturating_sub(2);

        assert_eq!(storage.radio.gimbal_type, 0);
        assert!(!storage.radio.is_hall_gimbals());

        let nav = NavKeys {
            ok: true,
            cancel: false,
            up: false,
            down: false,
            bind: false,
            sw_change: None,
            dr_change: None,
            pot_change: None,
        };

        // Press OK on Gimbals -> Toggle to Hall Effect
        screens::setup::update_radio_setup(
            &mut ctrl,
            &mut lcd,
            &nav,
            &mut storage,
            &mut trims,
            &mut buzzer,
        );
        assert_eq!(storage.radio.gimbal_type, 1);
        assert!(storage.radio.is_hall_gimbals());

        // Press OK again -> Toggle back to Potentiometers
        screens::setup::update_radio_setup(
            &mut ctrl,
            &mut lcd,
            &nav,
            &mut storage,
            &mut trims,
            &mut buzzer,
        );
        assert_eq!(storage.radio.gimbal_type, 0);
        assert!(!storage.radio.is_hall_gimbals());
    }

    #[test]
    fn test_vario_setup_navigation_and_cycling() {
        let mut ctrl = MenuController::new();
        let mut buzzer = Buzzer::new();
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();

        // 1. Enter ModelSetup, select item 7 (Vario)
        ctrl.state = MenuState::ModelSetup;
        ctrl.selected_item = 7;
        ctrl.scroll_offset = 4;

        let mut nav = NavKeys {
            ok: true,
            cancel: false,
            up: false,
            down: false,
            bind: false,
            sw_change: None,
            dr_change: None,
            pot_change: None,
        };

        // Press OK on Vario: [SETUP] -> transitions to MenuState::VarioSetup
        screens::model::update_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(ctrl.state, MenuState::VarioSetup);
        assert_eq!(ctrl.selected_item, 0);

        // 2. Move down to Climb Deadband (item 1)
        nav.ok = false;
        nav.down = true;
        screens::model::update_vario_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(ctrl.selected_item, 1);

        // Press OK on Climb Deadband -> cycles from 2 (+0.2) to 3 (+0.3)
        nav.down = false;
        nav.ok = true;
        screens::model::update_vario_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(storage.active_model.vario_climb_deadband, 3);

        // 3. Move down to Sink Deadband (item 2)
        nav.ok = false;
        nav.down = true;
        screens::model::update_vario_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(ctrl.selected_item, 2);

        // Press OK on Sink Deadband -> cycles from 5 (-0.5) to 7 (-0.7)
        nav.down = false;
        nav.ok = true;
        screens::model::update_vario_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(storage.active_model.vario_sink_deadband, 7);

        // 4. Move down to Sink Mode (item 3)
        nav.ok = false;
        nav.down = true;
        screens::model::update_vario_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(ctrl.selected_item, 3);

        // Press OK on Sink Mode -> cycles from 1 (Pulse) to 2 (Continuous)
        nav.down = false;
        nav.ok = true;
        screens::model::update_vario_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(storage.active_model.vario_sink_mode, 2);

        // 5. Move down to Motor Mute (item 4)
        nav.ok = false;
        nav.down = true;
        screens::model::update_vario_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(ctrl.selected_item, 4);

        // Press OK on Motor Mute -> toggles from 1 (Enabled) to 0 (Disabled)
        nav.down = false;
        nav.ok = true;
        screens::model::update_vario_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(storage.active_model.vario_motor_mute, 0);

        nav.ok = false;
        nav.cancel = true;
        screens::model::update_vario_setup(&mut ctrl, &mut lcd, &nav, &mut storage, &mut buzzer);
        assert_eq!(ctrl.state, MenuState::ModelSetup);
        assert_eq!(ctrl.selected_item, 7);
        assert_eq!(ctrl.scroll_offset, 4);
    }

    #[cfg(all(feature = "rf-dsm", feature = "rf-mpm"))]
    #[test]
    fn test_rx_setup_module_target_toggles_uart_inversion() {
        let mut ctrl = MenuController::new();
        let mut buzzer = Buzzer::new();
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();

        let nav_ok = NavKeys {
            ok: true,
            cancel: false,
            up: false,
            down: false,
            bind: false,
            sw_change: None,
            dr_change: None,
            pot_change: None,
        };

        for proto in [crate::board::RfProtocol::Dsm, crate::board::RfProtocol::Mpm] {
            storage.active_model.rf_protocol = proto as u8;
            storage.active_model.set_rf_module_target(0);
            ctrl.state = MenuState::RxSetup;
            ctrl.selected_item = 1; // Module: Internal / Ext Bay (Inv)
            ctrl.scroll_offset = 0;

            let int_route = crate::uart::resolve_serial_route(proto, false, false, 2);
            assert!(!int_route.tx_inverted);

            // Toggle to External Bay (inverted UART on modded FS-i6X/FS-i6S)
            screens::setup::update_rx_setup(&mut ctrl, &mut lcd, &nav_ok, &mut storage, &mut buzzer);
            assert_eq!(storage.active_model.rf_module_target(), 1);
            let ext_route = crate::uart::resolve_serial_route(proto, true, false, 2);
            assert!(ext_route.tx_inverted);

            // Toggle back to Internal (non-inverted UART)
            screens::setup::update_rx_setup(&mut ctrl, &mut lcd, &nav_ok, &mut storage, &mut buzzer);
            assert_eq!(storage.active_model.rf_module_target(), 0);
        }
    }
}
