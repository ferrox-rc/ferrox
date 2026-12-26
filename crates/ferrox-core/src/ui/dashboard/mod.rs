//! Live Flight Dashboard subsystem for FlySky FS-i6X.
//!
//! Provides the primary 4-page flight display:
//! - Page 0 (P1/5): Primary Gimbals, Trims, Switches, Pots
//! - Page 1 (P2/5): 18-Channel Dual-Column Live Monitor
//! - Page 2 (P3/5): 18-Channel Dual-Column Live Monitor cont.
//! - Page 3 (P4/5): Model Dashboard, Type, RX ID, Throttle Curve
//! - Page 4 (P5/5): Telemetry & RF Diagnostics (CRSF Link Diag / AFHDS 2A)

pub mod pages;
pub mod status_bar;

use crate::board::BoardProfile;
use crate::buzzer::Buzzer;
use crate::display::St7567;
use crate::input::InputState;
use crate::rf::afhds2a::TelemetryData;
use crate::storage::RadioStorage;
use crate::trim::TrimController;

pub struct DashboardController {
    pub page: usize,
    pub blink_phase: u8,
    pub vbat_alarm_timer: u32,
    pub rssi_alarm_timer: u32,
    pub min_rssi: u8,
    pub min_rx_v_mv: u16,
    pub telem_seen: bool,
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
        self.rssi_alarm_timer = 0;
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
        is_binding: bool,
        telem: &TelemetryData,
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
            3 => pages::model::render(lcd, storage, telem, is_binding, now_ms),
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
                    self.min_rssi,
                    self.min_rx_v_mv,
                    self.telem_seen,
                    is_binding,
                    timer_str,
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

        storage.active_model.telem_slots = [4, 5, 6, 11]; // Custom slots: CAPACITY, TX POWER, SNR, TIMER

        pages::telemetry::render(
            &mut lcd,
            &storage,
            false,
            &telem,
            4100,
            0,
            0,
            false,
            false,
            Some("05:32"),
            10000,
        );
    }

    #[test]
    fn test_dashboard_stale_telemetry_indicator() {
        let mut lcd = St7567::new();
        let mut storage = RadioStorage::default_factory();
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

        // Render at 2000ms: only 1000ms elapsed (< 2500ms) -> Live, no stale indicator
        pages::telemetry::render(
            &mut lcd, &storage, false, &telem, 4000, 100, 4000, true, false, None, 2000,
        );

        // Render at 5000ms: 4000ms elapsed (>= 2500ms) -> Stale, displays last known values with *
        pages::telemetry::render(
            &mut lcd, &storage, false, &telem, 4000, 100, 4000, true, false, None, 5000,
        );
    }

    #[test]
    fn test_model_dashboard_stale_telemetry_indicator() {
        let mut lcd = St7567::new();
        let storage = RadioStorage::default_factory();

        let telem = TelemetryData {
            connected: true,
            rx_voltage_mv: 12600,
            last_rx_voltage_ms: 1000,
            rssi: 99,
            ..Default::default()
        };

        // Render at 2000ms: 1000ms elapsed (< 2500ms) -> Live, no stale indicator
        pages::model::render(&mut lcd, &storage, &telem, false, 2000);

        // Render at 5000ms: 4000ms elapsed (>= 2500ms) -> Stale, displays last known values with *
        pages::model::render(&mut lcd, &storage, &telem, false, 5000);

        // Also test CRSF mode (rf_protocol = 1)
        let mut storage_crsf = RadioStorage::default_factory();
        storage_crsf.active_model.rf_protocol = 1;
        pages::model::render(&mut lcd, &storage_crsf, &telem, false, 2000);
        pages::model::render(&mut lcd, &storage_crsf, &telem, false, 5000);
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
}
