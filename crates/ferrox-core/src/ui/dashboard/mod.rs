//! Live Flight Dashboard subsystem for FlySky FS-i6X.
//!
//! Provides the primary 4-page flight display:
//! - Page 0 (P1/5): Primary Gimbals, Trims, Switches, Pots
//! - Page 1 (P2/5): 18-Channel Dual-Column Live Monitor
//! - Page 2 (P3/5): 18-Channel Dual-Column Live Monitor cont.
//! - Page 3 (P4/5): Customizable Flight View / Model Dashboard
//! - Page 4 (P5/5): Telemetry & RF Diagnostics (4/6/8-Tile Custom + Session Min/Max)

#[cfg(feature = "advanced-telem")]
pub mod minmax;
pub mod pages;
pub mod status_bar;

use crate::board::BoardProfile;
use crate::buzzer::Buzzer;
use crate::display::St7567;
use crate::input::InputState;
use crate::rf::afhds2a::TelemetryData;
use crate::storage::RadioStorage;
use crate::timer::TimerBank;
use crate::trim::TrimController;
#[cfg(feature = "advanced-telem")]
use minmax::{SessionMinMax, TelemViewMode, SEEN_RSSI, SEEN_RX_VBAT};

pub struct DashboardController {
    pub page: usize,
    pub blink_phase: u8,
    pub vbat_alarm_timer: u32,
    pub rssi_alarm_timer: u32,
    pub min_rssi: u8,
    pub min_rx_v_mv: u16,
    pub telem_seen: bool,
    #[cfg(feature = "advanced-telem")]
    pub telem_minmax: SessionMinMax,
    #[cfg(feature = "advanced-telem")]
    pub telem_view_mode: TelemViewMode,
    pub max_pages: usize,
    #[cfg(feature = "multiswitch")]
    pub multiswitch_states: [u8; crate::multiswitch::MAX_PAGES],
    #[cfg(feature = "multiswitch")]
    pub multiswitch_selected: u8,
    #[cfg(any(feature = "soaring", test))]
    pub f5j_graph_view: bool,
}

impl Default for DashboardController {
    fn default() -> Self {
        Self::new()
    }
}

impl DashboardController {
    pub fn new() -> Self {
        Self {
            page: 0,
            blink_phase: 0,
            vbat_alarm_timer: 7000,
            rssi_alarm_timer: 0,
            min_rssi: 100,
            min_rx_v_mv: 0xFFFF,
            telem_seen: false,
            #[cfg(feature = "advanced-telem")]
            telem_minmax: SessionMinMax::new(),
            #[cfg(feature = "advanced-telem")]
            telem_view_mode: TelemViewMode::Live,
            max_pages: 5,
            #[cfg(feature = "multiswitch")]
            multiswitch_states: [0; crate::multiswitch::MAX_PAGES],
            #[cfg(feature = "multiswitch")]
            multiswitch_selected: 0,
            #[cfg(any(feature = "soaring", test))]
            f5j_graph_view: false,
        }
    }

    /// Reset session telemetry min/max tracking and alarm timers.
    pub fn reset_telemetry(&mut self) {
        self.min_rssi = 100;
        self.min_rx_v_mv = 0xFFFF;
        self.telem_seen = false;
        #[cfg(feature = "advanced-telem")]
        {
            self.telem_minmax.reset();
            self.telem_view_mode = TelemViewMode::Live;
        }
        self.rssi_alarm_timer = 0;
    }

    /// Apply the user-configured default startup page from `RadioConfig`.
    pub fn apply_startup_page(&mut self, storage: &RadioStorage) {
        self.configure_pages(storage);
        let desired = storage.radio.startup_page() as usize;
        self.page = desired.min(self.max_pages.saturating_sub(1));
    }

    /// Cycle P5 telemetry view mode: `Live -> Min -> Max -> Live`.
    #[cfg(feature = "advanced-telem")]
    pub fn cycle_telem_view_mode(&mut self, buzzer: &mut Buzzer) {
        self.telem_view_mode = self.telem_view_mode.next();
        buzzer.click();
    }

    /// Sample live telemetry into the session min/max tracker regardless of active page.
    #[cfg(feature = "advanced-telem")]
    pub fn update_telem_minmax(
        &mut self,
        proto: crate::board::RfProtocol,
        telem: &TelemetryData,
        battery_mv: u16,
    ) {
        self.telem_minmax.update(proto, telem, battery_mv);
        if self.telem_minmax.has(SEEN_RSSI) {
            self.telem_seen = true;
            self.min_rssi = self.telem_minmax.min_rssi;
        }
        if self.telem_minmax.has(SEEN_RX_VBAT) {
            self.min_rx_v_mv = self.telem_minmax.min_rx_vbat_mv;
        }
    }

    /// Dedicated blind-tappable Touch Trim page index (active only on `HAS_TOUCH` boards).
    pub const TOUCH_TRIM_PAGE: usize = 5;

    #[inline]
    pub fn base_page_count() -> usize {
        if crate::board::ActiveBoard::HAS_TOUCH {
            6
        } else {
            5
        }
    }

    #[inline]
    pub fn is_touch_trim_page(&self) -> bool {
        crate::board::ActiveBoard::HAS_TOUCH && self.page == Self::TOUCH_TRIM_PAGE
    }

    #[allow(unused_mut, unused_variables)]
    pub fn configure_pages(&mut self, storage: &RadioStorage) {
        let mut pages = Self::base_page_count();
        #[cfg(feature = "multiswitch")]
        {
            let is_crsf = crate::board::ActiveBoard::resolve_protocol(
                storage.active_model().rf_protocol,
            ) == crate::board::RfProtocol::Crsf;
            if is_crsf {
                pages += crate::multiswitch::enabled_count(
                    &storage.active_model().multiswitch_addresses,
                );
            }
        }
        #[cfg(any(feature = "soaring", test))]
        if storage.active_model().soaring.is_active() {
            pages += 1;
        }
        self.max_pages = pages;
        if self.page >= self.max_pages {
            self.page = 0;
        }
    }

    /// Return the dashboard page index of the F5J/F3K soaring display if active on the current model.
    #[cfg(any(feature = "soaring", test))]
    #[allow(unused_mut)]
    pub fn f5j_page_index(&self, storage: &RadioStorage) -> Option<usize> {
        if !storage.active_model().soaring.is_active() {
            return None;
        }
        let mut idx = Self::base_page_count();
        #[cfg(feature = "multiswitch")]
        {
            let is_crsf = crate::board::ActiveBoard::resolve_protocol(
                storage.active_model().rf_protocol,
            ) == crate::board::RfProtocol::Crsf;
            if is_crsf {
                idx += crate::multiswitch::enabled_count(
                    &storage.active_model().multiswitch_addresses,
                );
            }
        }
        Some(idx)
    }

    #[cfg(any(feature = "soaring", test))]
    pub fn is_f5j_page(&self, storage: &RadioStorage) -> bool {
        self.f5j_page_index(storage) == Some(self.page)
    }

    #[cfg(any(feature = "soaring", test))]
    pub fn jump_to_f5j_page(&mut self, storage: &RadioStorage) {
        self.configure_pages(storage);
        if let Some(idx) = self.f5j_page_index(storage) {
            self.page = idx;
        }
    }

    #[cfg(feature = "multiswitch")]
    pub fn multiswitch_slot(&self, storage: &RadioStorage) -> Option<usize> {
        let base = Self::base_page_count();
        let is_crsf = crate::board::ActiveBoard::resolve_protocol(
            storage.active_model().rf_protocol,
        ) == crate::board::RfProtocol::Crsf;
        if !is_crsf || self.page < base {
            None
        } else {
            crate::multiswitch::slot_at(
                &storage.active_model().multiswitch_addresses,
                self.page - base,
            )
        }
    }

    #[cfg(feature = "multiswitch")]
    pub fn multiswitch_key_slot(&self, storage: &RadioStorage) -> Option<usize> {
        if crate::board::ActiveBoard::HAS_TOUCH
            || crate::usb::is_sim_mode()
            || crate::board::ActiveBoard::resolve_protocol(storage.active_model().rf_protocol)
                != crate::board::RfProtocol::Crsf
        {
            None
        } else {
            self.multiswitch_slot(storage)
        }
    }

    #[cfg(feature = "multiswitch")]
    pub fn multiswitch_touch_slot(&self, storage: &RadioStorage) -> Option<usize> {
        if !crate::board::ActiveBoard::HAS_TOUCH
            || crate::usb::is_sim_mode()
            || crate::board::ActiveBoard::resolve_protocol(storage.active_model().rf_protocol)
                != crate::board::RfProtocol::Crsf
        {
            None
        } else {
            self.multiswitch_slot(storage)
        }
    }

    /// Advance to the next dashboard page.
    pub fn next_page(&mut self, buzzer: &mut Buzzer) {
        self.page = (self.page + 1) % self.max_pages.max(1);
        #[cfg(feature = "multiswitch")]
        {
            self.multiswitch_selected = 0;
        }
        buzzer.play_tone(2200, 30);
    }

    /// Return to the previous dashboard page.
    #[allow(dead_code)]
    pub fn prev_page(&mut self, buzzer: &mut Buzzer) {
        self.page = if self.page == 0 {
            self.max_pages.saturating_sub(1)
        } else {
            self.page - 1
        };
        #[cfg(feature = "multiswitch")]
        {
            self.multiswitch_selected = crate::multiswitch::SWITCH_COUNT - 1;
        }
        buzzer.play_tone(2200, 30);
    }

    /// Navigate forward/backward across MultiSwitch tiles and dashboard pages.
    pub fn navigate(&mut self, forward: bool, storage: &RadioStorage, buzzer: &mut Buzzer) {
        #[cfg(feature = "multiswitch")]
        if !crate::board::ActiveBoard::HAS_TOUCH && self.multiswitch_slot(storage).is_some() {
            if forward && self.multiswitch_selected + 1 < crate::multiswitch::SWITCH_COUNT {
                self.multiswitch_selected += 1;
                buzzer.click();
                return;
            }
            if !forward && self.multiswitch_selected > 0 {
                self.multiswitch_selected -= 1;
                buzzer.click();
                return;
            }
        }
        #[cfg(not(feature = "multiswitch"))]
        let _ = storage;
        if forward {
            self.next_page(buzzer);
        } else {
            self.prev_page(buzzer);
        }
    }

    /// Handle UP/DOWN key presses to cycle dashboard pages (0..3).
    #[allow(dead_code)]
    pub fn handle_keys(&mut self, newly_pressed: u16, buzzer: &mut Buzzer) {
        if newly_pressed & (1 << 9) != 0 {
            // Up
            self.prev_page(buzzer);
        } else if newly_pressed & (1 << 8) != 0 {
            // Down
            self.next_page(buzzer);
        }
    }

    /// Render the current dashboard page onto the LCD.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        lcd: &mut St7567,
        state: &InputState,
        storage: &RadioStorage,
        trims: &TrimController,
        rf_chs: &[u16; crate::mixer::NUM_CHANNELS],
        rf_ok: bool,
        is_armed: bool,
        is_binding: bool,
        telem: &TelemetryData,
        timers: &TimerBank,
        #[cfg(any(feature = "soaring", test))] f5j: &crate::soaring::f5j::F5jEngine,
        timer_str: Option<&str>,
        timer_expired: bool,
        buzzer: &mut Buzzer,
        now_ms: u32,
    ) {
        self.configure_pages(storage);

        lcd.clear_buffer();

        status_bar::render(
            lcd,
            storage,
            state.battery_mv,
            rf_ok,
            is_binding,
            telem,
            buzzer,
            self.blink_phase,
            &mut self.vbat_alarm_timer,
            &mut self.rssi_alarm_timer,
            &mut self.min_rssi,
            &mut self.min_rx_v_mv,
            &mut self.telem_seen,
        );

        let blink_on = (self.blink_phase & 0x08) != 0;
        self.blink_phase = self.blink_phase.wrapping_add(1);

        #[cfg(feature = "multiswitch")]
        if let Some(slot) = self.multiswitch_slot(storage) {
            pages::multiswitch::render(
                lcd,
                storage,
                self.multiswitch_states[slot],
                slot,
                self.page,
                self.max_pages,
                self.multiswitch_selected,
            );
            return;
        }

        match self.page {
            0 => pages::gimbals::render(
                lcd,
                state,
                storage,
                trims,
                is_binding,
                timer_str,
                timer_expired,
                blink_on,
            ),
            1 => pages::channels::render(lcd, rf_chs, is_binding, 0),
            2 => pages::channels::render(lcd, rf_chs, is_binding, 1),
            3 => {
                #[cfg(feature = "advanced-telem")]
                pages::model::render(
                    lcd,
                    state,
                    storage,
                    trims,
                    telem,
                    timers,
                    &self.telem_minmax,
                    is_armed,
                    is_binding,
                    blink_on,
                    now_ms,
                );
                #[cfg(not(feature = "advanced-telem"))]
                {
                    let _ = is_armed;
                    pages::model::render(lcd, storage, telem, is_binding, now_ms);
                }
            }
            4 => {
                let proto =
                    crate::board::ActiveBoard::resolve_protocol(storage.active_model().rf_protocol);
                let is_crsf = proto == crate::board::RfProtocol::Crsf;
                pages::telemetry::render(
                    lcd,
                    storage,
                    is_crsf,
                    telem,
                    state.battery_mv,
                    timers,
                    #[cfg(feature = "advanced-telem")]
                    &self.telem_minmax,
                    #[cfg(feature = "advanced-telem")]
                    self.telem_view_mode,
                    #[cfg(not(feature = "advanced-telem"))]
                    self.min_rssi,
                    #[cfg(not(feature = "advanced-telem"))]
                    self.min_rx_v_mv,
                    #[cfg(not(feature = "advanced-telem"))]
                    self.telem_seen,
                    is_binding,
                    now_ms,
                );
            }
            5 if crate::board::ActiveBoard::HAS_TOUCH => {
                pages::touch_trim::render(lcd, trims);
            }
            #[cfg(any(feature = "soaring", test))]
            _ => pages::f5j::render(lcd, storage, telem, f5j, now_ms, self.f5j_graph_view),
            #[cfg(not(any(feature = "soaring", test)))]
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dashboard_5page_cycling() {
        let mut dash = DashboardController::new();
        let mut buzzer = Buzzer::new();

        assert_eq!(dash.page, 0);

        // Next page advances through all 5 pages and wraps
        dash.next_page(&mut buzzer);
        assert_eq!(dash.page, 1);
        dash.next_page(&mut buzzer);
        assert_eq!(dash.page, 2);
        dash.next_page(&mut buzzer);
        assert_eq!(dash.page, 3);
        dash.next_page(&mut buzzer);
        assert_eq!(dash.page, 4);
        dash.next_page(&mut buzzer);
        assert_eq!(dash.page, 0);

        // Prev page wraps backwards from 0 to 4
        dash.prev_page(&mut buzzer);
        assert_eq!(dash.page, 4);
        dash.prev_page(&mut buzzer);
        assert_eq!(dash.page, 3);
        dash.prev_page(&mut buzzer);
        assert_eq!(dash.page, 2);
        dash.prev_page(&mut buzzer);
        assert_eq!(dash.page, 1);
        dash.prev_page(&mut buzzer);
        assert_eq!(dash.page, 0);
    }

    #[test]
    fn test_dashboard_custom_telemetry_render() {
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();
        let telem = TelemetryData::default();
        let mut timers = TimerBank::new();

        storage.active_model.telem_slots = [4, 5, 6, 11]; // Custom slots: CAPACITY, TX POWER, SNR, TIMER 1
        timers.timers[0].remaining_secs = 332;

        #[cfg(feature = "advanced-telem")]
        let minmax = SessionMinMax::new();

        pages::telemetry::render(
            &mut lcd,
            &storage,
            false,
            &telem,
            4100,
            &timers,
            #[cfg(feature = "advanced-telem")]
            &minmax,
            #[cfg(feature = "advanced-telem")]
            TelemViewMode::Live,
            #[cfg(not(feature = "advanced-telem"))]
            0,
            #[cfg(not(feature = "advanced-telem"))]
            0,
            #[cfg(not(feature = "advanced-telem"))]
            false,
            false,
            10000,
        );
    }

    #[test]
    fn test_dashboard_stale_telemetry_indicator() {
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();
        let timers = TimerBank::new();
        // Custom slots: RPM (15), TEMP (16), VSPD (12), ALT (13)
        storage.active_model.telem_slots = [15, 16, 12, 13];

        let telem = TelemetryData {
            connected: true,
            rpm: 4500,
            last_rpm_ms: 1000,
            temp_c_x10: 350, // 35.0 C
            last_temp_ms: 1000,
            vspeed_cms: 150,
            last_vspd_ms: 1000,
            alt_m: 120,
            last_alt_ms: 1000,
            ..Default::default()
        };
        #[cfg(feature = "advanced-telem")]
        let mut minmax = SessionMinMax::new();
        #[cfg(feature = "advanced-telem")]
        minmax.update(crate::board::RfProtocol::Afhds2a, &telem, 4000);

        // Render at 2000ms: only 1000ms elapsed (< 2500ms) -> Live, no stale indicator
        pages::telemetry::render(
            &mut lcd,
            &storage,
            false,
            &telem,
            4000,
            &timers,
            #[cfg(feature = "advanced-telem")]
            &minmax,
            #[cfg(feature = "advanced-telem")]
            TelemViewMode::Live,
            #[cfg(not(feature = "advanced-telem"))]
            100,
            #[cfg(not(feature = "advanced-telem"))]
            4000,
            #[cfg(not(feature = "advanced-telem"))]
            true,
            false,
            2000,
        );

        // Render at 5000ms: 4000ms elapsed (>= 2500ms) -> Stale, displays last known values with *
        pages::telemetry::render(
            &mut lcd,
            &storage,
            false,
            &telem,
            4000,
            &timers,
            #[cfg(feature = "advanced-telem")]
            &minmax,
            #[cfg(feature = "advanced-telem")]
            TelemViewMode::Live,
            #[cfg(not(feature = "advanced-telem"))]
            100,
            #[cfg(not(feature = "advanced-telem"))]
            4000,
            #[cfg(not(feature = "advanced-telem"))]
            true,
            false,
            5000,
        );
    }

    #[test]
    fn test_model_dashboard_stale_telemetry_indicator() {
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();
        let telem = TelemetryData {
            connected: true,
            rx_voltage_mv: 12600,
            last_rx_voltage_ms: 1000,
            rssi: 99,
            ..Default::default()
        };

        #[cfg(feature = "advanced-telem")]
        {
            let state = InputState {
                gimbals: Default::default(),
                pots: Default::default(),
                switches: Default::default(),
                battery_mv: 4100,
                aux_pots: [0; 11],
                raw: [2048; crate::adc::NUM_CHANNELS],
            };
            let trims = TrimController::new();
            let timers = TimerBank::new();
            let minmax = SessionMinMax::new();

            // Flight View (default mode 0)
            pages::model::render(
                &mut lcd, &state, &storage, &trims, &telem, &timers, &minmax, true, false, false,
                2000,
            );
            pages::model::render(
                &mut lcd, &state, &storage, &trims, &telem, &timers, &minmax, false, false, true,
                5000,
            );

            // Classic Model Info (mode 1)
            storage.active_model.flight_view_mode = crate::storage::FLIGHT_VIEW_MODE_MODEL;
            pages::model::render(
                &mut lcd, &state, &storage, &trims, &telem, &timers, &minmax, false, false, false,
                2000,
            );
            pages::model::render(
                &mut lcd, &state, &storage, &trims, &telem, &timers, &minmax, false, false, false,
                5000,
            );

            let mut storage_crsf = RadioStorage::default_factory();
            storage_crsf.active_model.rf_protocol = 1;
            storage_crsf.active_model.flight_view_mode = crate::storage::FLIGHT_VIEW_MODE_MODEL;
            pages::model::render(
                &mut lcd,
                &state,
                &storage_crsf,
                &trims,
                &telem,
                &timers,
                &minmax,
                false,
                false,
                false,
                2000,
            );
            pages::model::render(
                &mut lcd,
                &state,
                &storage_crsf,
                &trims,
                &telem,
                &timers,
                &minmax,
                false,
                false,
                false,
                5000,
            );
        }

        #[cfg(not(feature = "advanced-telem"))]
        {
            let _ = &mut storage;
            pages::model::render(&mut lcd, &storage, &telem, false, 2000);
            pages::model::render(&mut lcd, &storage, &telem, false, 5000);
            let mut storage_crsf = RadioStorage::default_factory();
            storage_crsf.active_model.rf_protocol = 1;
            pages::model::render(&mut lcd, &storage_crsf, &telem, false, 2000);
            pages::model::render(&mut lcd, &storage_crsf, &telem, false, 5000);
        }
    }

    #[cfg(feature = "multiswitch")]
    #[test]
    fn test_multiswitch_page_gated_on_crsf_only() {
        let mut dash = DashboardController::new();
        let mut storage = RadioStorage::default_factory();
        let base = DashboardController::base_page_count();
        storage.active_model.multiswitch_addresses[0] = 0x20; // Enable 1 MultiSwitch page

        // On CRSF, MultiSwitch page appears right after base pages
        storage.active_model.rf_protocol = crate::board::RfProtocol::Crsf as u8;
        dash.configure_pages(&storage);
        assert_eq!(dash.max_pages, base + 1);
        dash.page = base;
        assert_eq!(dash.multiswitch_slot(&storage), Some(0));

        // On MPM, MultiSwitch page is hidden (base pages only)
        storage.active_model.rf_protocol = crate::board::RfProtocol::Mpm as u8;
        dash.configure_pages(&storage);
        assert_eq!(dash.max_pages, base);
        assert_eq!(dash.multiswitch_slot(&storage), None);
    }

    #[test]
    fn test_startup_page_and_telem_layouts_and_timers() {
        let mut dash = DashboardController::new();
        let mut storage = RadioStorage::default_factory();

        // Startup page selection applies P4 Flight View / P5 Telem
        storage.radio.startup_page = 3;
        dash.apply_startup_page(&storage);
        assert_eq!(dash.page, 3);

        storage.radio.startup_page = 4;
        dash.apply_startup_page(&storage);
        assert_eq!(dash.page, 4);

        // Configure Timers 1..4 and verify format_sensor_value outputs all 4 independently
        let mut timers = TimerBank::new();
        let mut t2 = crate::timer::TimerConfig::disabled();
        t2.secs = 120;
        t2.start_src = 3;
        storage.active_model.set_timer_config(1, t2);
        let mut t3 = crate::timer::TimerConfig::disabled();
        t3.secs = 0; // count up
        t3.start_src = 3;
        storage.active_model.set_timer_config(2, t3);
        let configs = storage.active_model.all_timer_configs();
        timers.reset_all(&configs);
        timers.timers[0].remaining_secs = 245; // 04:05
        timers.timers[1].remaining_secs = 0;
        timers.timers[1].elapsed_secs = 12; // +00:12 overtime
        timers.timers[2].elapsed_secs = 75; // 01:15

        let telem = TelemetryData {
            connected: true,
            rx_voltage_mv: 5050,
            last_rx_voltage_ms: 1000,
            alt_m: 140,
            last_alt_ms: 1000,
            rssi: 95,
            ..Default::default()
        };
        #[cfg(feature = "advanced-telem")]
        let mut minmax = SessionMinMax::new();
        #[cfg(feature = "advanced-telem")]
        minmax.update(crate::board::RfProtocol::Afhds2a, &telem, 4120);

        let mut buf = [0u8; 12];
        let m1 = pages::telemetry::format_sensor_value(
            11,
            crate::board::RfProtocol::Afhds2a,
            false,
            &telem,
            4120,
            &storage,
            &timers,
            #[cfg(feature = "advanced-telem")]
            &minmax,
            #[cfg(feature = "advanced-telem")]
            TelemViewMode::Live,
            1500,
            &mut buf,
        );
        assert_eq!(pages::telemetry::tile_label(11, false), "TIMER 1");
        assert_eq!(crate::ui::format::ascii_as_str(&buf[..m1.len as usize]), "04:05");
        assert!(!m1.is_alert());

        let m2 = pages::telemetry::format_sensor_value(
            29,
            crate::board::RfProtocol::Afhds2a,
            false,
            &telem,
            4120,
            &storage,
            &timers,
            #[cfg(feature = "advanced-telem")]
            &minmax,
            #[cfg(feature = "advanced-telem")]
            TelemViewMode::Live,
            1500,
            &mut buf,
        );
        assert_eq!(pages::telemetry::tile_label(29, false), "TIMER 2");
        assert_eq!(crate::ui::format::ascii_as_str(&buf[..m2.len as usize]), "+00:12");
        assert!(m2.is_alert());

        let m3 = pages::telemetry::format_sensor_value(
            30,
            crate::board::RfProtocol::Afhds2a,
            false,
            &telem,
            4120,
            &storage,
            &timers,
            #[cfg(feature = "advanced-telem")]
            &minmax,
            #[cfg(feature = "advanced-telem")]
            TelemViewMode::Live,
            1500,
            &mut buf,
        );
        assert_eq!(pages::telemetry::tile_label(30, false), "TIMER 3");
        assert_eq!(crate::ui::format::ascii_as_str(&buf[..m3.len as usize]), "01:15");

        let m4 = pages::telemetry::format_sensor_value(
            31,
            crate::board::RfProtocol::Afhds2a,
            false,
            &telem,
            4120,
            &storage,
            &timers,
            #[cfg(feature = "advanced-telem")]
            &minmax,
            #[cfg(feature = "advanced-telem")]
            TelemViewMode::Live,
            1500,
            &mut buf,
        );
        assert_eq!(pages::telemetry::tile_label(31, false), "TIMER 4");
        assert_eq!(crate::ui::format::ascii_as_str(&buf[..m4.len as usize]), "--:--");

        #[cfg(feature = "advanced-telem")]
        {
            let mut buzzer = Buzzer::new();
            assert_eq!(dash.telem_view_mode, TelemViewMode::Live);
            dash.cycle_telem_view_mode(&mut buzzer);
            assert_eq!(dash.telem_view_mode, TelemViewMode::Min);
            dash.cycle_telem_view_mode(&mut buzzer);
            assert_eq!(dash.telem_view_mode, TelemViewMode::Max);
            dash.reset_telemetry();
            assert_eq!(dash.telem_view_mode, TelemViewMode::Live);

            let mut lcd = St7567::new();
            storage.active_model.telem_layout = crate::storage::TELEM_LAYOUT_6;
            storage.active_model.telem_slots = [11, 29, 0, 1];
            storage.active_model.set_telem_slot(4, 13);
            storage.active_model.set_telem_slot(5, 30);
            for mode in [TelemViewMode::Live, TelemViewMode::Min, TelemViewMode::Max] {
                lcd.clear_buffer();
                pages::telemetry::render(
                    &mut lcd, &storage, false, &telem, 4120, &timers, &minmax, mode, false, 1500,
                );
                assert!(lcd.framebuffer().iter().any(|&b| b != 0));
            }

            storage.active_model.telem_layout = crate::storage::TELEM_LAYOUT_8;
            storage.active_model.set_telem_slot(6, 2);
            storage.active_model.set_telem_slot(7, 31);
            for mode in [TelemViewMode::Live, TelemViewMode::Min, TelemViewMode::Max] {
                lcd.clear_buffer();
                pages::telemetry::render(
                    &mut lcd, &storage, false, &telem, 4120, &timers, &minmax, mode, false, 1500,
                );
                assert!(lcd.framebuffer().iter().any(|&b| b != 0));
            }
        }
    }
}
