//! Platform-agnostic flight runtime execution pipeline and background idle manager.
//!
//! Orchestrates:
//! - Multi-kHz Flight Pipeline: stick reading, mixing, curves, trims, RF publication, and USB polling.
//! - 30 Hz Background Idle Manager: inactivity alarms, backlight auto-dim, timer engine,
//!   pot center haptic/audio clicks, bind gestures, debounced flash saves, and display frame dispatch.
//! - Startup Pre-flight Safety Interlock: throttle at idle and switch safety verification.

use crate::board::{ActiveBoard, BoardIdleHook, BoardProfile};
use crate::buzzer::Buzzer;
use crate::calib::CalibWizard;
#[cfg(feature = "rf-crsf")]
use crate::crsf;
use crate::display::St7567;
#[cfg(feature = "rf-dsm")]
use crate::dsm;
use crate::input::{self, InputState, SwitchPos};
use crate::mixer::{self, SAFE_IDLE_CHANNELS};
use crate::rf::{self, afhds2a::TelemetryData};
use crate::safety::{self, StickMode};
use crate::storage::{self, AdcInputMode, RadioStorage};
use crate::time;
use crate::trainer;
use crate::trim::{ActiveTrim, TrimController};
use crate::ui::dashboard::DashboardController;
use crate::ui::format;
use crate::ui::menu::MenuController;
use crate::usb;
use crate::vario::Vario;
use crate::watchdog;

pub const MAX_POTS: usize = 7;

/// Returns `true` when internal/serial RF links should transmit.
/// Silenced during USB simulator mode, USB-UART passthrough, or trainer/external PPM Out.
#[inline(always)]
pub(crate) const fn is_rf_active(sim_mode: bool, passthrough: bool, ppm_out_active: bool) -> bool {
    !sim_mode && !passthrough && !ppm_out_active
}

/// Returns `true` when the internal A7105 transceiver (AFHDS 2A / AFHDS v1) should be held in deep sleep.
#[inline(always)]
pub(crate) const fn should_silence_afhds2a(
    proto: crate::board::RfProtocol,
    rf_active: bool,
) -> bool {
    !rf_active
        || !matches!(
            proto,
            crate::board::RfProtocol::Afhds2a | crate::board::RfProtocol::Afhds
        )
}

/// High-rate flight pipeline state and outputs.
pub struct FlightSnapshot {
    pub state: InputState,
    pub rf_chs: [u16; mixer::NUM_CHANNELS],
    pub telem: TelemetryData,
    pub is_binding: bool,
    pub is_armed: bool,
    pub just_armed: bool,
    pub just_disarmed: bool,
    pub just_telem_reset: bool,
}

/// Flight pipeline context: manages stick sampling, mixing, and RF/USB publication.
pub struct FlightPipeline {
    pub prev_armed: bool,
    pub prev_active_model: u8,
    pub telem_reading_idx: u8,
    pub vario: Vario,
    pub logical_bank: mixer::LogicalSwitchBank,
    pub last_tick_ms: u32,
    pub prev_telem_reset_active: bool,
    pub alt_zero_dm: i16,
    pub alt_zero_pending: bool,
    pub pkts_tx_zero: u32,
    pub pkts_rx_zero: u32,
    #[cfg(any(feature = "multiswitch", test))]
    pub multiswitch: crate::multiswitch::MultiSwitchController,
}

impl FlightPipeline {
    pub fn new(storage: &RadioStorage, init_state: &InputState) -> Self {
        let active = storage.active_model();
        let prev_armed = mixer::eval_arm_switch(active.arm_switch, &init_state.switches);
        let prev_telem_reset_active = active.telem_reset_src > 0
            && active.telem_reset_src <= 44
            && mixer::is_switch_active(active.telem_reset_src, &init_state.switches);
        Self {
            prev_armed,
            prev_active_model: storage.radio.active_model,
            telem_reading_idx: 1,
            vario: Vario::new(),
            logical_bank: mixer::LogicalSwitchBank::new(),
            last_tick_ms: 0,
            prev_telem_reset_active,
            alt_zero_dm: 0,
            alt_zero_pending: false,
            pkts_tx_zero: 0,
            pkts_rx_zero: 0,
            #[cfg(any(feature = "multiswitch", test))]
            multiswitch: crate::multiswitch::MultiSwitchController::new(),
        }
    }

    /// Reset external telemetry offsets, protocol caches, and variometer state.
    pub fn perform_telemetry_reset(
        &mut self,
        proto: crate::board::RfProtocol,
        has_alt: bool,
        raw_alt_dm: i16,
        raw_pkts_tx: u32,
        raw_pkts_rx: u32,
    ) {
        if has_alt {
            self.alt_zero_dm = raw_alt_dm;
            self.alt_zero_pending = false;
        } else {
            self.alt_zero_dm = 0;
            self.alt_zero_pending = true;
        }
        self.pkts_tx_zero = raw_pkts_tx;
        self.pkts_rx_zero = raw_pkts_rx;

        match proto {
            #[cfg(feature = "rf-crsf")]
            crate::board::RfProtocol::Crsf => crsf::reset_telemetry(),
            #[cfg(feature = "rf-dsm")]
            crate::board::RfProtocol::Dsm => dsm::reset_telemetry(),
            #[cfg(any(feature = "rf-cc2500", feature = "rf-mpm"))]
            crate::board::RfProtocol::Cc2500 | crate::board::RfProtocol::Mpm => {
                rf::mpm::reset_telemetry()
            }
            _ => {}
        }
        self.vario.reset();
    }

    /// High-rate flight pipeline execution tick (multi-kHz execution speed).
    /// Polls physical sticks, evaluates throttle curves, computes matrix mixer,
    /// checks arm status, and publishes channels to RF (AFHDS 2A / CRSF) and USB.
    #[inline(never)]
    pub fn tick(
        &mut self,
        now: u32,
        storage: &RadioStorage,
        trims: &TrimController,
        menu_active: bool,
        vario_preview: bool,
        buzzer: &mut Buzzer,
    ) -> FlightSnapshot {
        // 1. Poll continuous DMA analog and digital inputs (sub-microsecond)
        let mut state = input::read();
        ActiveBoard::update_flight_switches(&mut state, storage, menu_active);

        let active_model = storage.active_model();
        let stick_mode = StickMode::from_u8(storage.radio.stick_mode);
        let controls = state.flight_controls(stick_mode);

        // 1b. Update Logical Switches L1..L8 with millisecond delay & duration timers
            {
            let dt_ms = if self.last_tick_ms == 0 {
                0
            } else {
                now.wrapping_sub(self.last_tick_ms).min(100) as u16
            };
            if dt_ms > 0 || self.last_tick_ms == 0 {
                self.last_tick_ms = now.max(1);
            }
            let raw_sticks = [
                controls.aileron,
                controls.elevator,
                controls.throttle,
                controls.rudder,
            ];
            let dummy_chs = [0i32; mixer::NUM_CHANNELS];
            self.logical_bank.update(
                dt_ms,
                &raw_sticks,
                &state.aux_pots[4..],
                &mut state.switches,
                &dummy_chs,
                active_model,
            );
        }

        // 2. Resynchronize arm state when active model changes or when exiting settings menu
        let model_changed = storage.radio.active_model != self.prev_active_model;
        if model_changed {
            self.prev_active_model = storage.radio.active_model;
            self.logical_bank.reset();
            self.prev_armed = mixer::eval_arm_switch(active_model.arm_switch, &state.switches);
            self.vario.reset();
            self.alt_zero_dm = 0;
            self.alt_zero_pending = false;
            self.pkts_tx_zero = 0;
            self.pkts_rx_zero = 0;
            self.prev_telem_reset_active = active_model.telem_reset_src > 0
                && active_model.telem_reset_src <= 44
                && mixer::is_switch_active(active_model.telem_reset_src, &state.switches);
        }

        // 3. Check configured Arm Switch condition and play Armed/Disarmed chimes
        let mut just_armed = false;
        let mut just_disarmed = false;
        let is_armed = mixer::eval_arm_switch(active_model.arm_switch, &state.switches);
        if active_model.arm_switch > 0
            && active_model.arm_switch <= 44
            && is_armed != self.prev_armed
        {
            if is_armed {
                just_armed = true;
                if !menu_active {
                    buzzer.chime_armed();
                }
            } else {
                just_disarmed = true;
                if !menu_active {
                    buzzer.chime_disarmed();
                }
            }
            self.prev_armed = is_armed;
        }

        // 4. Compute all 18 channels via the 11-stage ±1024 fixed-point pipeline
        let mut rf_chs = mixer::compute_channels(
            controls.aileron,
            controls.elevator,
            controls.throttle,
            controls.rudder,
            &state.aux_pots[4..],
            &state.switches,
            active_model,
            trims,
            false,
        );

        // 5b. Safety Handover: Process student PPM input if Trainer In is enabled
        if storage.radio.is_ppm_in_enabled() {
            let trainer_switch_active = state.switches.sd == SwitchPos::Down;
            let mut handover_chs = rf_chs;
            trainer::process_handover(trainer_switch_active, &rf_chs, &mut handover_chs);
            rf_chs = handover_chs;
        }

        let sim_mode = usb::is_sim_mode();
        let passthrough = usb::passthrough::is_active();
        let ppm_out_active = !sim_mode && !passthrough && storage.radio.is_ppm_out_enabled();

        // 5c. PPM Output: Update 22.5ms CPPM stream on PF10 if PPM Out is enabled
        if ppm_out_active {
            trainer::update_out_channels(&rf_chs);
        }

        // 6. Publish channels to active RF subsystem via typed SerialRouteConfig.
        // Silence internal and serial RF during USB sim, passthrough, or PPM Out
        // (avoids 2.4 GHz interference with external PPM modules and buddy-box RF leakage).
        let proto = ActiveBoard::resolve_protocol(active_model.rf_protocol);
        let is_crsf = proto == crate::board::RfProtocol::Crsf;
        let rf_active = is_rf_active(sim_mode, passthrough, ppm_out_active);

        if !passthrough {
            let serial_route = if proto == crate::board::RfProtocol::Dsm {
                #[cfg(feature = "rf-dsm")]
                {
                    crate::uart::resolve_dsm_route(
                        active_model.rf_module_target() != 0,
                        dsm::is_native_serial(active_model.dsm_sub_proto),
                    )
                }
                #[cfg(not(feature = "rf-dsm"))]
                {
                    crate::uart::resolve_dsm_route(active_model.rf_module_target() != 0, false)
                }
            } else {
                crate::uart::resolve_serial_route(
                    proto,
                    active_model.rf_module_target() != 0,
                    active_model.crsf_half_duplex != 0,
                    active_model.crsf_baud,
                )
            };
            let serial_active = rf_active
                && !matches!(
                    proto,
                    crate::board::RfProtocol::Afhds2a | crate::board::RfProtocol::Afhds
                );
            crate::uart::configure_route(serial_active, serial_route);
        }

        #[cfg(feature = "rf-crsf")]
        crsf::set_enabled(
            is_crsf && rf_active,
            active_model.crsf_baud,
            active_model.crsf_half_duplex != 0,
        );
        #[cfg(not(feature = "rf-crsf"))]
        let _ = is_crsf;
        #[cfg(feature = "rf-dsm")]
        dsm::set_enabled(proto == crate::board::RfProtocol::Dsm && rf_active);
        #[cfg(any(feature = "rf-cc2500", feature = "rf-mpm"))]
        rf::mpm::set_enabled(
            matches!(
                proto,
                crate::board::RfProtocol::Cc2500 | crate::board::RfProtocol::Mpm
            ) && rf_active,
        );
        rf::set_silenced(should_silence_afhds2a(proto, rf_active));

        if rf_active {
            match proto {
                #[cfg(feature = "rf-crsf")]
                crate::board::RfProtocol::Crsf => {
                    crsf::send_model_id(active_model.crsf_rx_num(), model_changed);
                    let arm_mode_switch = active_model.crsf_arm_mode != 0;
                    crsf::update_channels(now, &rf_chs, arm_mode_switch, is_armed);
                    #[cfg(any(feature = "multiswitch", test))]
                    let _ = self.multiswitch.tick(now, active_model, true);
                    crsf::poll_telemetry(now);
                }
                #[cfg(not(feature = "rf-crsf"))]
                crate::board::RfProtocol::Crsf => {}
                #[cfg(feature = "rf-dsm")]
                crate::board::RfProtocol::Dsm => {
                    dsm::set_bind_mode(rf::is_binding());
                    dsm::set_range_check(active_model.rf_power != 0);
                    let sub_proto =
                        crate::board::DsmSubProtocol::from_u8(active_model.dsm_sub_proto);
                    let native_serial = dsm::is_native_serial(active_model.dsm_sub_proto);
                    dsm::update_link(
                        now,
                        &rf_chs,
                        sub_proto,
                        active_model.mpm_rx_num(),
                        active_model.rf_module_target() != 0,
                        native_serial,
                    );
                    if !native_serial {
                        dsm::poll_telemetry(now);
                    }
                    rf::set_channels(&rf_chs);
                }
                #[cfg(not(feature = "rf-dsm"))]
                crate::board::RfProtocol::Dsm => {}
                #[cfg(any(feature = "rf-cc2500", feature = "rf-mpm"))]
                crate::board::RfProtocol::Cc2500 | crate::board::RfProtocol::Mpm => {
                    let spec = {
                        #[cfg(feature = "rf-mpm")]
                        {
                            if proto == crate::board::RfProtocol::Mpm {
                                rf::mpm::MpmProtocol::from_u8(active_model.rx_serial_proto).spec()
                            } else {
                                rf::cc2500::Cc2500Protocol::from_u8(active_model.rx_serial_proto)
                                    .spec()
                            }
                        }
                        #[cfg(not(feature = "rf-mpm"))]
                        {
                            rf::cc2500::Cc2500Protocol::from_u8(active_model.rx_serial_proto).spec()
                        }
                    };
                    let fs_chs = active_model.effective_failsafe_channels();
                    rf::mpm::update_link(
                        now,
                        &rf_chs,
                        spec,
                        active_model.rx_out_mode,
                        active_model.mpm_rx_num,
                        active_model.mpm_freq_tune(),
                        rf::is_binding(),
                        active_model.mpm_range_check(),
                        active_model.rf_module_target,
                        active_model.failsafe_mode,
                        &fs_chs,
                    );
                    rf::mpm::poll_telemetry(now);
                    rf::set_channels(&rf_chs);
                }
                #[cfg(not(any(feature = "rf-cc2500", feature = "rf-mpm")))]
                crate::board::RfProtocol::Cc2500 | crate::board::RfProtocol::Mpm => {}
                crate::board::RfProtocol::Afhds2a => {
                    rf::set_protocol_v1(false);
                    let fs_chs = active_model.effective_failsafe_channels();
                    rf::set_failsafe_config(active_model.failsafe_mode, &fs_chs);
                    let eff_pwr = if active_model.mpm_range_check() {
                        3 // TEST (100 uW) during Range Test
                    } else {
                        active_model.rf_power
                    };
                    rf::set_rf_power(eff_pwr);
                    rf::set_channels(&rf_chs);
                }
                crate::board::RfProtocol::Afhds => {
                    rf::set_protocol_v1(true);
                    let eff_pwr = if active_model.mpm_range_check() {
                        3 // TEST (100 uW) during Range Test
                    } else {
                        active_model.rf_power
                    };
                    rf::set_rf_power(eff_pwr);
                    rf::set_channels(&rf_chs);
                }
            }
        }

        // 7. Map telemetry data based on active protocol
        let mut telem = if !rf_active {
            TelemetryData::new()
        } else {
            match proto {
                #[cfg(feature = "rf-crsf")]
                crate::board::RfProtocol::Crsf => TelemetryData::from_crsf(&crsf::get_telemetry()),
                #[cfg(feature = "rf-dsm")]
                crate::board::RfProtocol::Dsm => {
                    TelemetryData::from_dsm(&dsm::get_telemetry(), now)
                }
                #[cfg(any(feature = "rf-cc2500", feature = "rf-mpm"))]
                crate::board::RfProtocol::Cc2500 | crate::board::RfProtocol::Mpm => {
                    TelemetryData::from_mpm(&rf::mpm::get_telemetry())
                }
                crate::board::RfProtocol::Afhds => TelemetryData::new(),
                _ => rf::get_telemetry_local(&mut self.telem_reading_idx),
            }
        };

        // 7b. Evaluate Telemetry Reset Switch (rising edge) and apply altitude/packet offsets
        let mut just_telem_reset = model_changed;
        let reset_src = active_model.telem_reset_src;
        if reset_src > 0
            && (reset_src <= ActiveBoard::MAX_MIX_SWITCH || (29..=50).contains(&reset_src))
        {
            let reset_active = mixer::is_switch_active(reset_src, &state.switches);
            if !menu_active && reset_active && !self.prev_telem_reset_active {
                just_telem_reset = true;
                self.perform_telemetry_reset(
                    proto,
                    telem.last_alt_ms > 0,
                    telem.alt_dm,
                    telem.packets_sent,
                    telem.packets_received,
                );
                if proto != crate::board::RfProtocol::Afhds2a {
                    telem = TelemetryData::new();
                } else {
                    telem.alt_dm = 0;
                    telem.alt_m = 0;
                    telem.packets_sent = 0;
                    telem.packets_received = 0;
                }
            }
            self.prev_telem_reset_active = reset_active;
        } else {
            self.prev_telem_reset_active = false;
        }

        if !just_telem_reset {
            if telem.last_alt_ms > 0 {
                if self.alt_zero_pending {
                    self.alt_zero_dm = telem.alt_dm;
                    self.alt_zero_pending = false;
                }
                telem.alt_dm = telem.alt_dm.saturating_sub(self.alt_zero_dm);
                telem.alt_m = telem.alt_dm / 10;
            }
            if telem.packets_sent >= self.pkts_tx_zero {
                telem.packets_sent -= self.pkts_tx_zero;
            } else {
                self.pkts_tx_zero = 0;
            }
            if telem.packets_received >= self.pkts_rx_zero {
                telem.packets_received -= self.pkts_rx_zero;
            } else {
                self.pkts_rx_zero = 0;
            }
        }
        let is_binding = rf_active && !is_crsf && rf::is_binding();

        // 8. Poll USB subsystem (Joystick HID @ 100Hz, Serial CLI / Telemetry)
        crate::backup::set_armed(is_armed);
        if !passthrough {
            usb::poll(now, &rf_chs, &state.switches, &telem, state.battery_mv);
        }

        // 9. Variometer Acoustic Evaluation & Background Audio Generation
        if !menu_active || vario_preview {
            let vario_cfg = storage.vario_config();
            let sw_active = mixer::eval_feature_switch(
                vario_cfg.switch,
                true,
                ActiveBoard::MAX_MIX_SWITCH,
                &state.switches,
            );
            let thr_ch = rf_chs[2]; // CH3 Throttle in µs (1000..2000)
            let tone = self.vario.update(
                now,
                telem.alt_m,
                telem.alt_dm,
                telem.vspeed_cms,
                telem.has_vspeed,
                telem.connected,
                sw_active,
                thr_ch,
                &vario_cfg,
            );
            buzzer.set_vario(tone.freq_hz, tone.pulse_ms, tone.pause_ms);
        } else {
            buzzer.set_vario(0, 0, 0);
        }

        FlightSnapshot {
            state,
            rf_chs,
            telem,
            is_binding,
            is_armed,
            just_armed,
            just_disarmed,
            just_telem_reset,
        }
    }
}

/// Background idle and UI context: tracks inactivity, backlight timers, user input, and screen rendering.
pub struct BackgroundIdleManager {
    pub prev_stick_samples: [u16; 6],
    pub prev_pots: [i16; MAX_POTS],
    pub pot_center_armed: [bool; MAX_POTS],
    pub prev_switches: input::Switches,
    pub prev_bind_key: bool,
    pub bind_hold_ms: u32,
    pub bind_was_held: bool,
    pub ok_hold_ms: u16,
    pub cancel_hold_ms: u16,
    pub timers: crate::timer::TimerBank,
    #[cfg(any(feature = "soaring", test))]
    pub f5j: crate::soaring::f5j::F5jEngine,
    pub timer_remaining_secs: u16,
    pub timer_elapsed_secs: u16,
    pub timer_ms_acc: u16,
    pub timer_latched: bool,
    pub timer_reset_toast_ms: u16,
    pub timer_reset_cooldown_ms: u16,
    pub cancel_waiting_release: bool,
    pub prev_timer_model: u8,
    pub prev_up_key: bool,
    pub prev_down_key: bool,
    pub bl_timer_ms: u32,
    pub inactivity_timer_ms: u32,
    pub inactivity_beep_timer: u32,
    pub last_display_ms: u32,
    pub menu_was_active: bool,
    pub rx_id_dirty: bool,
    pub trim_dirty: bool,
    pub trim_save_cooldown_ms: u16,
    pub prev_instant_trim_active: bool,
    pub prev_telem_connected: bool,
    pub telem_was_seen: bool,
    pub vbat_alarm_timer_ms: u32,
    pub rssi_alarm_timer_ms: u32,
    pub rssi_alarm_active: bool,
    #[cfg(any(feature = "sd-logging", test))]
    pub telemetry_logger: crate::telemetry_log::TelemetryLogger,
    #[cfg(any(feature = "sd-logging", test))]
    pub last_telem_log_ms: u32,
    #[cfg(feature = "voice-audio")]
    pub audio_callouts: crate::audio::CalloutScheduler,
    #[cfg(feature = "multiswitch")]
    pub prev_ms_ok: bool,
    #[cfg(all(feature = "multiswitch", feature = "touch"))]
    pub prev_ms_touch: Option<(usize, usize)>,
    pub board_idle: <ActiveBoard as BoardProfile>::IdleState,
}

#[inline]
fn tick_periodic_alarm(timer_ms: &mut u32, period_ms: u32, dt_ms: u16) -> bool {
    if *timer_ms >= period_ms {
        *timer_ms = 0;
        true
    } else {
        *timer_ms = timer_ms.saturating_add(dt_ms as u32);
        false
    }
}

impl BackgroundIdleManager {
    pub fn new(init_state: &InputState, bind_on_boot: bool) -> Self {
        let pot_count = init_state.aux_pots.len().min(MAX_POTS);
        let mut prev_pots = [0i16; MAX_POTS];
        let mut pot_center_armed = [false; MAX_POTS];
        for i in 0..pot_count {
            if i + 4 < init_state.aux_pots.len() {
                let val = init_state.aux_pots[i + 4];
                prev_pots[i] = val;
                pot_center_armed[i] = val.abs() >= 40;
            }
        }

        Self {
            prev_stick_samples: [
                init_state.raw[0],
                init_state.raw[1],
                init_state.raw[2],
                init_state.raw[3],
                init_state.raw[6],
                init_state.raw[7],
            ],
            prev_pots,
            pot_center_armed,
            prev_switches: init_state.switches,
            prev_bind_key: bind_on_boot,
            bind_hold_ms: 0,
            bind_was_held: false,
            ok_hold_ms: 0,
            cancel_hold_ms: 0,
            timers: crate::timer::TimerBank::new(),
            #[cfg(any(feature = "soaring", test))]
            f5j: crate::soaring::f5j::F5jEngine::new(),
            timer_remaining_secs: 0,
            timer_elapsed_secs: 0,
            timer_ms_acc: 0,
            timer_latched: false,
            timer_reset_toast_ms: 0,
            timer_reset_cooldown_ms: 0,
            cancel_waiting_release: false,
            prev_timer_model: 0xFF,
            prev_up_key: false,
            prev_down_key: false,
            bl_timer_ms: 30_000,
            inactivity_timer_ms: 0,
            inactivity_beep_timer: 0,
            last_display_ms: 0,
            menu_was_active: false,
            rx_id_dirty: false,
            trim_dirty: false,
            trim_save_cooldown_ms: 0,
            prev_instant_trim_active: false,
            prev_telem_connected: false,
            telem_was_seen: false,
            vbat_alarm_timer_ms: 0,
            rssi_alarm_timer_ms: 0,
            rssi_alarm_active: false,
            #[cfg(any(feature = "sd-logging", test))]
            telemetry_logger: crate::telemetry_log::TelemetryLogger::new(),
            #[cfg(any(feature = "sd-logging", test))]
            last_telem_log_ms: 0,
            #[cfg(feature = "voice-audio")]
            audio_callouts: crate::audio::CalloutScheduler::new(),
            #[cfg(feature = "multiswitch")]
            prev_ms_ok: false,
            #[cfg(all(feature = "multiswitch", feature = "touch"))]
            prev_ms_touch: None,
            board_idle: ActiveBoard::create_idle_state(),
        }
    }

    /// Background idle execution tick: manages timers, power save, bind key gestures, Flash saves, and display frames.
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        now: u32,
        dt_ms: u16,
        keys: u16,
        flight: &FlightSnapshot,
        pipeline: &mut FlightPipeline,
        storage: &mut RadioStorage,
        trims: &mut TrimController,
        lcd: &mut St7567,
        buzzer: &mut Buzzer,
        dashboard: &mut DashboardController,
        menu_controller: &mut MenuController,
        calib_wizard: &mut CalibWizard,
        rf_ok: bool,
    ) {
        let menu_active = menu_controller.is_active() || calib_wizard.is_active();

        let shutdown_ok = !flight.telem.connected && !flight.is_armed;
        let mut guard_reasons = 0u8;
        if flight.telem.connected {
            guard_reasons |= 0x01;
        }
        if flight.is_armed {
            guard_reasons |= 0x02;
        }

        let (ok_held, timer_reset_clicked, instant_trim_clicked) = self.board_idle.update(
            now,
            dt_ms,
            keys,
            menu_active,
            storage,
            buzzer,
            shutdown_ok,
            guard_reasons,
        );

        // 1. Resynchronize arm tracking when exiting settings menu
        if self.menu_was_active && !menu_active {
            let active = storage.active_model();
            pipeline.prev_armed = mixer::eval_arm_switch(active.arm_switch, &flight.state.switches);
        }
        self.menu_was_active = menu_active;

        // Pot Center Crossing Haptic/Audio Feedback (VRA..VRG)
        let max_pot = if storage.radio.ext_adc != 0 {
            ActiveBoard::EXT_ADC_COUNT + 2
        } else {
            2
        }
        .min(MAX_POTS);

        for idx in 0..max_pot {
            let curr = flight.state.aux_pots[idx + 4];
            let mode = storage.radio.get_adc_mode(idx + 4);

            if ActiveBoard::HAS_JOG_WHEELS {
                // FS-i6S: Only continuous pots beep on center, detented pots and spring wheels do not.
                // Uses hysteresis deadband: arms when outside ±40, beeps once upon entering ±20.
                if mode == AdcInputMode::Pot {
                    if curr.abs() >= 40 {
                        self.pot_center_armed[idx] = true;
                    } else if self.pot_center_armed[idx] && curr.abs() <= 20 {
                        buzzer.pot_center_click();
                        self.pot_center_armed[idx] = false;
                    }
                } else {
                    self.pot_center_armed[idx] = false;
                }
            } else {
                // Standard FS-i6X: Detect transitions across deadband ±25 from outside (|prev| >= 25 && |curr| < 25)
                let prev = &mut self.prev_pots[idx];
                if prev.abs() >= 25 && curr.abs() < 25 {
                    buzzer.pot_center_click();
                }
            }
            self.prev_pots[idx] = curr;
        }

        // 2. Physical activity & inactivity tracking
        let stick_moved = (flight.state.raw[0] as i32 - self.prev_stick_samples[0] as i32).abs()
            > 30
            || (flight.state.raw[1] as i32 - self.prev_stick_samples[1] as i32).abs() > 30
            || (flight.state.raw[2] as i32 - self.prev_stick_samples[2] as i32).abs() > 30
            || (flight.state.raw[3] as i32 - self.prev_stick_samples[3] as i32).abs() > 30
            || (flight.state.raw[6] as i32 - self.prev_stick_samples[4] as i32).abs() > 40
            || (flight.state.raw[7] as i32 - self.prev_stick_samples[5] as i32).abs() > 40;
        self.prev_stick_samples[0] = flight.state.raw[0];
        self.prev_stick_samples[1] = flight.state.raw[1];
        self.prev_stick_samples[2] = flight.state.raw[2];
        self.prev_stick_samples[3] = flight.state.raw[3];
        self.prev_stick_samples[4] = flight.state.raw[6];
        self.prev_stick_samples[5] = flight.state.raw[7];

        let sw_changed = flight.state.switches != self.prev_switches;
        if sw_changed && storage.radio.switch_beep != 0 && !menu_active {
            buzzer.play_tone(2200, 20);
        }
        self.prev_switches = flight.state.switches;

        let user_active = keys != 0 || stick_moved || sw_changed;

        // 3. Backlight auto-dim timeout tracking
        if user_active {
            let timeout_ms: u32 = match storage.radio.backlight_timeout {
                1 => 15_000,
                2 => 30_000,
                3 => 60_000,
                _ => 0,
            };
            self.bl_timer_ms = timeout_ms;
            lcd.set_backlight_level(storage.radio.backlight_brightness * 10);
        } else if storage.radio.backlight_timeout != 0 && dt_ms > 0 {
            if self.bl_timer_ms > dt_ms as u32 {
                self.bl_timer_ms -= dt_ms as u32;
            } else {
                self.bl_timer_ms = 0;
                lcd.set_backlight_level(0);
            }
        }

        // 4. Radio Inactivity Alarm (10 minutes without physical control activity)
        if user_active {
            self.inactivity_timer_ms = 0;
            self.inactivity_beep_timer = 0;
        } else if dt_ms > 0 {
            self.inactivity_timer_ms = self.inactivity_timer_ms.saturating_add(dt_ms as u32);
            if self.inactivity_timer_ms >= 600_000
                && tick_periodic_alarm(&mut self.inactivity_beep_timer, 30_000, dt_ms)
            {
                buzzer.warn_inactivity();
                #[cfg(feature = "voice-audio")]
                if storage.radio.audio_enabled != 0 {
                    crate::audio::play_alert(crate::audio::TelemetryCallout::Inactivity);
                }
            }
        }

        // 4b. Telemetry Lost/Restored Edge Detection & RSSI Range Alarms (checked on all screens)
        if flight.telem.connected {
            #[cfg(feature = "voice-audio")]
            let first_connect = !self.telem_was_seen;
            self.telem_was_seen = true;
            if !self.prev_telem_connected && !flight.is_binding && rf_ok {
                buzzer.chime_telemetry_reconnected();
                #[cfg(feature = "voice-audio")]
                if storage.radio.audio_enabled != 0 {
                    let clip = if first_connect {
                        crate::audio::TelemetryCallout::TelemetryConnected
                    } else {
                        crate::audio::TelemetryCallout::TelemetryRestored
                    };
                    crate::audio::play_alert(clip);
                }
            }
            let (warn_low, warn_crit) = storage.active_model().effective_rssi_thresholds();
            if flight.telem.rssi < warn_crit {
                let period = if self.rssi_alarm_active { 3000 } else { 500 };
                if tick_periodic_alarm(&mut self.rssi_alarm_timer_ms, period, dt_ms) {
                    self.rssi_alarm_active = true;
                    buzzer.warn_rssi_critical();
                    #[cfg(feature = "voice-audio")]
                    if storage.radio.audio_enabled != 0 {
                        crate::audio::play_alert(crate::audio::TelemetryCallout::RssiCritical);
                    }
                }
            } else if flight.telem.rssi < warn_low {
                let period = if self.rssi_alarm_active { 6000 } else { 500 };
                if tick_periodic_alarm(&mut self.rssi_alarm_timer_ms, period, dt_ms) {
                    self.rssi_alarm_active = true;
                    buzzer.warn_rssi_low();
                    #[cfg(feature = "voice-audio")]
                    if storage.radio.audio_enabled != 0 {
                        crate::audio::play_alert(crate::audio::TelemetryCallout::RssiLow);
                    }
                }
            } else if flight.telem.rssi >= warn_low.saturating_add(2) {
                self.rssi_alarm_timer_ms = 0;
                self.rssi_alarm_active = false;
            }
        } else {
            self.rssi_alarm_timer_ms = 0;
            self.rssi_alarm_active = false;
            if self.prev_telem_connected && self.telem_was_seen && !flight.is_binding && rf_ok {
                buzzer.warn_telemetry_lost();
                #[cfg(feature = "voice-audio")]
                if storage.radio.audio_enabled != 0 {
                    crate::audio::play_alert(crate::audio::TelemetryCallout::TelemetryLost);
                }
            }
        }
        self.prev_telem_connected = flight.telem.connected;

        // 4c. Transmitter Low Battery Alarm (checked on all screens)
        let vbat_warn_mv = (storage.radio.vbat_warn_deci as u16) * 100;
        if flight.state.battery_mv < vbat_warn_mv {
            if tick_periodic_alarm(&mut self.vbat_alarm_timer_ms, 8000, dt_ms) {
                buzzer.warn_battery();
                #[cfg(feature = "voice-audio")]
                if storage.radio.audio_enabled != 0 {
                    crate::audio::play_alert(crate::audio::TelemetryCallout::LowBattery);
                }
            }
        } else {
            self.vbat_alarm_timer_ms = 7000;
        }

        // 5. Keys handling (Bind, Cancel, Up, Down)
        let bind_key_raw = (keys & (1 << 12)) != 0;
        let bind_pressed = bind_key_raw && !self.prev_bind_key;
        self.prev_bind_key = bind_key_raw;

        let up_key_raw = (keys & (1 << 9)) != 0;
        let up_pressed = up_key_raw && !self.prev_up_key;
        self.prev_up_key = up_key_raw;

        let down_key_raw = (keys & (1 << 8)) != 0;
        let down_pressed = down_key_raw && !self.prev_down_key;
        self.prev_down_key = down_key_raw;

        let cancel_key = (keys & (1 << 11)) != 0;

        if flight.is_binding {
            if cancel_key || bind_pressed {
                rf::set_bind_mode(false);
                buzzer.click();
            }
        } else if self.board_idle.handle_board_keys(
            dt_ms,
            keys,
            crate::boot::scan_edgetx_keys(),
            menu_active,
            storage,
            dashboard,
            menu_controller,
            buzzer,
        ) || menu_active
        {
            self.bind_hold_ms = 0;
            self.bind_was_held = false;
        } else {
            // Dashboard page cycling via UP/DOWN keys (intercepted by F5J touchdown landing-bonus prompt)
            #[cfg(any(feature = "soaring", test))]
            let f5j_prompt = dashboard.is_f5j_page(storage) && self.f5j.landing_prompt_active;
            #[cfg(not(any(feature = "soaring", test)))]
            let f5j_prompt = false;

            if f5j_prompt {
                #[cfg(any(feature = "soaring", test))]
                if up_pressed {
                    self.f5j.adjust_landing_bonus(5);
                    buzzer.play_tone(2200, 25);
                } else if down_pressed {
                    self.f5j.adjust_landing_bonus(-5);
                    buzzer.play_tone(2000, 25);
                }
            } else if up_pressed {
                dashboard.navigate(false, storage, buzzer);
            } else if down_pressed {
                dashboard.navigate(true, storage, buzzer);
            }

            if bind_key_raw {
                self.bind_hold_ms = self.bind_hold_ms.saturating_add(dt_ms as u32);
                if self.bind_hold_ms >= 1000 && !self.bind_was_held {
                    rf::set_bind_mode(true);
                    buzzer.play_tone(2400, 150);
                    self.bind_was_held = true;
                }
            } else {
                if !self.bind_was_held && self.bind_hold_ms >= 40 {
                    dashboard.next_page(buzzer);
                }
                self.bind_hold_ms = 0;
                self.bind_was_held = false;
            }
        }

        #[cfg(feature = "multiswitch")]
        {
            let ok_raw = (keys & (1 << 10)) != 0;
            if !menu_active {
                if let Some(slot) = dashboard.multiswitch_key_slot(storage) {
                    let sw = dashboard.multiswitch_selected as usize;
                    let is_momentary =
                        (storage.active_model().multiswitch_momentary[slot] & (1 << sw)) != 0;
                    if is_momentary {
                        if ok_raw != self.prev_ms_ok {
                            pipeline.multiswitch.set_switch(slot, sw, ok_raw);
                            if ok_raw {
                                buzzer.click();
                            }
                        }
                    } else if ok_raw && !self.prev_ms_ok {
                        pipeline.multiswitch.toggle(slot, sw);
                        buzzer.click();
                    }
                }
            }
            self.prev_ms_ok = ok_raw;

            #[cfg(feature = "touch")]
            {
                let tap_point = crate::touch::nav::take_tap_point();
                if !menu_active {
                    if let Some(slot) = dashboard.multiswitch_touch_slot(storage) {
                        let active_sw = crate::touch::nav::active_touch_point()
                            .and_then(|(x, y)| crate::multiswitch::switch_at_point(x as i32, y as i32));
                        let active_momentary = active_sw.and_then(|sw| {
                            if (storage.active_model().multiswitch_momentary[slot] & (1 << sw)) != 0 {
                                Some((slot, sw))
                            } else {
                                None
                            }
                        });

                        if let Some((prev_slot, prev_sw)) = self.prev_ms_touch {
                            if active_momentary != Some((prev_slot, prev_sw)) {
                                pipeline.multiswitch.set_switch(prev_slot, prev_sw, false);
                                self.prev_ms_touch = None;
                            }
                        }

                        if let Some((m_slot, m_sw)) = active_momentary {
                            if self.prev_ms_touch != Some((m_slot, m_sw)) {
                                pipeline.multiswitch.set_switch(m_slot, m_sw, true);
                                buzzer.click();
                                self.prev_ms_touch = Some((m_slot, m_sw));
                            }
                        }

                        if let Some((tap_x, tap_y)) = tap_point {
                            if let Some(sw) =
                                crate::multiswitch::switch_at_point(tap_x as i32, tap_y as i32)
                            {
                                let is_momentary =
                                    (storage.active_model().multiswitch_momentary[slot] & (1 << sw))
                                        != 0;
                                if !is_momentary {
                                    pipeline.multiswitch.toggle(slot, sw);
                                    buzzer.click();
                                }
                            }
                        }
                    } else if let Some((prev_slot, prev_sw)) = self.prev_ms_touch.take() {
                        pipeline.multiswitch.set_switch(prev_slot, prev_sw, false);
                    }
                } else if let Some((prev_slot, prev_sw)) = self.prev_ms_touch.take() {
                    pipeline.multiswitch.set_switch(prev_slot, prev_sw, false);
                }
            }

            dashboard.multiswitch_states = pipeline.multiswitch.states;
        }

        // 6. Persist newly bound RX ID safely to Flash outside ISR (inhibit while armed)
        if let Some(new_rx_id) = rf::take_pending_rx_save() {
            if new_rx_id != 0
                && new_rx_id != 0xFFFF_FFFF
                && storage.active_model().rx_id != new_rx_id
            {
                storage.active_model_mut().rx_id = new_rx_id;
                self.rx_id_dirty = true;
            }
        }
        if self.rx_id_dirty && !pipeline.prev_armed && storage::save_active_model(storage) {
            self.rx_id_dirty = false;
            buzzer.play_tone_pattern(2400, 70, 50, 2);
        }

        // 7. Instant Trim Evaluation: Check if any auxiliary channel configured as InstantTrim went active
        let mut instant_trim_active = false;
        let max_adc = if storage.radio.ext_adc != 0 {
            6 + ActiveBoard::EXT_ADC_COUNT
        } else {
            6
        };
        for ch in 0..max_adc {
            let mode = AdcInputMode::resolve(ch, storage.radio.adc_modes[ch]);
            if matches!(mode, AdcInputMode::InstantTrim) {
                // Active when switch is toggled down (raw reading > 2048)
                let raw_val = flight.state.raw[input::aux_index_to_raw_adc(ch)];
                if raw_val >= 2048 {
                    instant_trim_active = true;
                    break;
                }
            }
        }

        let instant_trim_triggered = instant_trim_active && !self.prev_instant_trim_active;
        self.prev_instant_trim_active = instant_trim_active;

        if instant_trim_clicked || (!menu_active && instant_trim_triggered) {
            let stick_mode = StickMode::from_u8(storage.radio.stick_mode);
            let controls = flight.state.flight_controls(stick_mode);
            // Apply symmetric rounding to nearest trim step (40 counts per trim step: -1000..+1000 -> -25..+25)
            let round_step = |val: i16| -> i8 {
                if val >= 0 {
                    ((val + 20) / 40) as i8
                } else {
                    ((val - 20) / 40) as i8
                }
            };
            let delta_roll = round_step(controls.aileron);
            let delta_pitch = round_step(controls.elevator);
            let delta_yaw = round_step(controls.rudder);

            if delta_roll != 0 || delta_pitch != 0 || delta_yaw != 0 {
                // Sticks deflected: adjust trims toward the stick deflection
                trims.values.roll = (trims.values.roll + delta_roll).clamp(-25, 25);
                trims.values.pitch = (trims.values.pitch + delta_pitch).clamp(-25, 25);
                trims.values.yaw = (trims.values.yaw + delta_yaw).clamp(-25, 25);

                // Set active trim indicator so the dashboard footer immediately shows the updated trim value
                if delta_roll != 0 {
                    trims.last_active = ActiveTrim::Roll;
                } else if delta_pitch != 0 {
                    trims.last_active = ActiveTrim::Pitch;
                } else {
                    trims.last_active = ActiveTrim::Yaw;
                }
                trims.active_timer_ms = 1500;

                self.trim_dirty = true;
                self.trim_save_cooldown_ms = 1000;
                buzzer.play_tone_pattern(2400, 60, 40, 2);
            } else if trims.values.roll != 0 || trims.values.pitch != 0 || trims.values.yaw != 0 {
                // Sticks centered and trims were non-zero: reset all primary flight trims back to neutral
                trims.values.roll = 0;
                trims.values.pitch = 0;
                trims.values.yaw = 0;

                trims.last_active = ActiveTrim::Roll;
                trims.active_timer_ms = 1500;

                self.trim_dirty = true;
                self.trim_save_cooldown_ms = 1000;
                buzzer.trim_center();
            }
        }

        // 8. Debounced auto-save of active model trims to Flash (inhibit while armed)
        let active_trims = [
            trims.values.roll,
            trims.values.pitch,
            trims.values.throttle,
            trims.values.yaw,
        ];
        if storage.active_model().trims != active_trims {
            storage.active_model_mut().trims = active_trims;
            self.trim_dirty = true;
            self.trim_save_cooldown_ms = 2000;
        }

        if self.trim_save_cooldown_ms > 0 {
            self.trim_save_cooldown_ms = self.trim_save_cooldown_ms.saturating_sub(dt_ms);
        }

        if self.trim_dirty
            && self.trim_save_cooldown_ms == 0
            && !pipeline.prev_armed
            && storage::save_active_model(storage)
        {
            self.trim_dirty = false;
        }

        // 8b. Long-press OK (1.2s) from flight dashboard opens Settings Menu;
        //     Short-press OK on F5J dashboard when landed cycles landing bonus points
        if !menu_active {
            if ok_held {
                self.ok_hold_ms = self.ok_hold_ms.saturating_add(dt_ms);
                if self.ok_hold_ms >= 1200 {
                    menu_controller.open(buzzer);
                    self.ok_hold_ms = 0;
                    self.board_idle.clear_menu_open_state();
                }
            } else {
                #[cfg(feature = "advanced-telem")]
                if self.ok_hold_ms > 0 && self.ok_hold_ms < 500 && dashboard.page == 4 {
                    dashboard.cycle_telem_view_mode(buzzer);
                }
                #[cfg(any(feature = "soaring", test))]
                if self.ok_hold_ms > 0
                    && self.ok_hold_ms < 500
                    && dashboard.is_f5j_page(storage)
                {
                    if self.f5j.landing_prompt_active {
                        self.f5j.confirm_landing_bonus();
                        buzzer.play_tone_pattern(2400, 50, 30, 2);
                    } else {
                        dashboard.f5j_graph_view = !dashboard.f5j_graph_view;
                        buzzer.click();
                    }
                }
                self.ok_hold_ms = 0;
                self.board_idle.clear_menu_open_state();
            }
        }

        // 8c. Flight Timer Engine (4 Independent Timers)
        let active_idx = storage.radio.active_model;
        let model = storage.active_model();
        let timer_configs = model.all_timer_configs();
        #[cfg(feature = "advanced-telem")]
        let active_proto = ActiveBoard::resolve_protocol(model.rf_protocol);

        let model_changed = self.prev_timer_model != active_idx;
        if flight.just_telem_reset {
            dashboard.reset_telemetry();
            if !menu_active && !model_changed {
                buzzer.play_tone(2400, 100);
            }
        } else {
            #[cfg(feature = "advanced-telem")]
            dashboard.update_telem_minmax(active_proto, &flight.telem, flight.state.battery_mv);
        }

        if model_changed {
            self.prev_timer_model = active_idx;
            self.timers.reset_all(&timer_configs);
            #[cfg(any(feature = "soaring", test))]
            self.f5j.reset_to_ready(flight.telem.alt_dm);
        }

        // Cooldown timer, toast duration, and key release guard for timer reset
        if self.timer_reset_toast_ms > 0 {
            self.timer_reset_toast_ms = self.timer_reset_toast_ms.saturating_sub(dt_ms);
        }
        if self.timer_reset_cooldown_ms > 0 {
            self.timer_reset_cooldown_ms = self.timer_reset_cooldown_ms.saturating_sub(dt_ms);
        }
        if !cancel_key {
            self.cancel_waiting_release = false;
        }

        // Check for manual reset via assigned button or [CANCEL] held for >= 1.0s on flight dashboard
        if timer_reset_clicked && self.timer_reset_cooldown_ms == 0 {
            self.timers.reset_all(&timer_configs);
            #[cfg(any(feature = "soaring", test))]
            self.f5j.reset_to_ready(flight.telem.alt_dm);
            self.cancel_hold_ms = 0;
            self.cancel_waiting_release = true;
            self.timer_reset_toast_ms = 800;
            self.timer_reset_cooldown_ms = 1500;
            buzzer.play_tone(2400, 100);
        } else if ActiveBoard::ALLOW_CANCEL_HOLD_TIMER_RESET
            && !menu_active
            && cancel_key
            && !self.cancel_waiting_release
            && self.timer_reset_cooldown_ms == 0
        {
            self.cancel_hold_ms = self.cancel_hold_ms.saturating_add(dt_ms);
            if self.cancel_hold_ms >= 1000 {
                self.timers.reset_all(&timer_configs);
                #[cfg(any(feature = "soaring", test))]
                self.f5j.reset_to_ready(flight.telem.alt_dm);
                self.cancel_hold_ms = 0;
                self.cancel_waiting_release = true;
                self.timer_reset_toast_ms = 800;
                self.timer_reset_cooldown_ms = 1500;
                buzzer.play_tone(2400, 100);
            }
        } else {
            self.cancel_hold_ms = 0;
            if menu_active && cancel_key {
                self.cancel_waiting_release = true;
            }
        }

        // Evaluate timer triggers and update all 4 timers
        let is_armed_or_unassigned = if model.arm_switch > 0
            && (model.arm_switch <= ActiveBoard::MAX_MIX_SWITCH
                || (29..=50).contains(&model.arm_switch))
        {
            flight.is_armed
        } else {
            true
        };
        let stick_mode = StickMode::from_u8(storage.radio.stick_mode);
        let controls = flight.state.flight_controls(stick_mode);

        self.timers.update(
            dt_ms,
            &timer_configs,
            controls.throttle,
            &flight.state.switches,
            is_armed_or_unassigned,
            flight.just_armed,
            flight.just_disarmed,
            buzzer,
        );

        #[cfg(any(feature = "soaring", test))]
        let _was_landed = self.f5j.landed;
        #[cfg(any(feature = "soaring", test))]
        self.f5j
            .update(now, &flight.rf_chs, &flight.telem, &model.soaring, buzzer);
        #[cfg(any(feature = "soaring", test))]
        if !_was_landed && self.f5j.landed {
            // Auto-switch to the F5J display to present the touchdown landing-bonus prompt
            dashboard.jump_to_f5j_page(storage);
        }

        // 8d. Periodic 512-byte sector CSV telemetry logging to SD card
        #[cfg(any(feature = "sd-logging", test))]
        {
            let sd_sw_active = mixer::eval_feature_switch(
                model.sd_log_mode,
                is_armed_or_unassigned,
                ActiveBoard::MAX_MIX_SWITCH,
                &flight.state.switches,
            );
            #[cfg(any(feature = "soaring", test))]
            let soaring_auto = model.soaring.auto_log_enabled() && is_armed_or_unassigned;
            #[cfg(not(any(feature = "soaring", test)))]
            let soaring_auto = false;
            let sd_log_active = sd_sw_active || soaring_auto;

            if flight.just_armed {
                self.telemetry_logger.reset();
                self.last_telem_log_ms = now;
            } else if flight.just_disarmed {
                let logger = &mut self.telemetry_logger;
                let _ = crate::storage::with_storage_bus(|bus| logger.flush(bus));
            } else {
                #[cfg(any(feature = "soaring", test))]
                if !_was_landed && self.f5j.landed && sd_log_active {
                    let logger = &mut self.telemetry_logger;
                    let _ = crate::storage::with_storage_bus(|bus| logger.flush(bus));
                }
                if sd_log_active
                    && flight.telem.connected
                    && now.wrapping_sub(self.last_telem_log_ms) >= 500
                {
                    self.last_telem_log_ms = now;
                    let frame = crate::telemetry_log::FlightLogFrame {
                        time_ms: now,
                        rqly: flight.telem.rssi,
                        rssi_dbm: 0,
                        snr_db: 0,
                        tx_pwr: model.rf_power,
                        rx_vbat_mv: flight.telem.rx_voltage_mv,
                        curr_ma: 0,
                        mah: 0,
                        lat: 0,
                        lon: 0,
                        alt_m: flight.telem.alt_m,
                        spd_kt: 0,
                        sats: 0,
                        vspd_cms: flight.telem.vspeed_cms,
                        ch1: flight.rf_chs[0],
                        ch2: flight.rf_chs[1],
                        ch3: flight.rf_chs[2],
                        ch4: flight.rf_chs[3],
                    };
                    let logger = &mut self.telemetry_logger;
                    let _ = crate::storage::with_storage_bus(|bus| logger.log_frame(&frame, bus));
                }
            }
        }

        // Keep legacy Timer 1 scalar fields in sync for telemetry/logging
        self.timer_remaining_secs = self.timers.timers[0].remaining_secs;
        self.timer_elapsed_secs = self.timers.timers[0].elapsed_secs;
        self.timer_ms_acc = self.timers.timers[0].ms_acc;
        self.timer_latched = self.timers.timers[0].latched_running;

        // 9. Display Frame Rendering (~30 Hz)
        let run_display = now.wrapping_sub(self.last_display_ms) >= 33;
        if !run_display {
            return;
        }
        self.last_display_ms = now;

        let frame_keys = self.board_idle.take_frame_keys(keys, menu_active);

        self.render_display_frame(
            now,
            lcd,
            frame_keys,
            dt_ms,
            flight,
            storage,
            trims,
            buzzer,
            dashboard,
            menu_controller,
            calib_wizard,
            rf_ok,
        );

        if menu_controller.request_telem_reset {
            menu_controller.request_telem_reset = false;
            let proto = ActiveBoard::resolve_protocol(storage.active_model().rf_protocol);
            let raw_alt_dm = flight.telem.alt_dm.saturating_add(pipeline.alt_zero_dm);
            let raw_pkts_tx = flight.telem.packets_sent.saturating_add(pipeline.pkts_tx_zero);
            let raw_pkts_rx = flight.telem.packets_received.saturating_add(pipeline.pkts_rx_zero);
            pipeline.perform_telemetry_reset(
                proto,
                flight.telem.last_alt_ms > 0,
                raw_alt_dm,
                raw_pkts_tx,
                raw_pkts_rx,
            );
            dashboard.reset_telemetry();
        }
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn render_display_frame(
        &mut self,
        now: u32,
        lcd: &mut St7567,
        keys: u16,
        dt_ms: u16,
        flight: &FlightSnapshot,
        storage: &mut RadioStorage,
        trims: &mut TrimController,
        buzzer: &mut Buzzer,
        dashboard: &mut DashboardController,
        menu_controller: &mut MenuController,
        calib_wizard: &mut CalibWizard,
        rf_ok: bool,
    ) {
        if menu_controller.is_active() {
            menu_controller.update(
                lcd,
                keys,
                &flight.state.switches,
                &flight.state.pots,
                storage,
                trims,
                &flight.state.raw,
                &flight.rf_chs,
                buzzer,
            );

            if menu_controller.request_calibration {
                calib_wizard.start(buzzer);
                menu_controller.request_calibration = false;
            }

            if menu_controller.request_bind {
                rf::set_bind_mode(true);
                menu_controller.request_bind = false;
                buzzer.play_tone(2400, 150);
            }
        } else if calib_wizard.is_active() {
            calib_wizard.update(lcd, storage, &flight.state.raw, keys, dt_ms.max(20), buzzer);
        } else {
            let model = storage.active_model();
            let mut timer_buf = [0u8; 8];
            let timer_display = if model.timer_source != 0 {
                let (disp_secs, expired) = if model.timer_secs > 0 {
                    if self.timer_remaining_secs > 0 {
                        (self.timer_remaining_secs, false)
                    } else {
                        (self.timer_elapsed_secs, true)
                    }
                } else {
                    (self.timer_elapsed_secs, false)
                };
                let formatted = format::format_timer(disp_secs, expired, &mut timer_buf);
                Some((formatted, expired))
            } else {
                None
            };

            let (timer_str, timer_expired) = match timer_display {
                Some((s, exp)) => (Some(s), exp),
                None => (None, false),
            };

            dashboard.render(
                lcd,
                &flight.state,
                storage,
                trims,
                &flight.rf_chs,
                rf_ok,
                flight.is_armed,
                flight.is_binding,
                &flight.telem,
                &self.timers,
                #[cfg(any(feature = "soaring", test))]
                &self.f5j,
                timer_str,
                timer_expired,
                buzzer,
                now,
            );

            if self.timer_reset_toast_ms > 0 {
                draw_timer_reset_modal(lcd, 100, true);
            } else if self.cancel_hold_ms > 80 {
                let pct = ((self.cancel_hold_ms as u32 * 100) / 1000).min(100) as u8;
                draw_timer_reset_modal(lcd, pct, false);
            }
        }

        self.board_idle.render_overlay(lcd);
        lcd.flush();
    }
}

/// Pre-flight safety check: verifies throttle at idle and switches in safe UP positions.
#[inline(never)]
pub fn run_preflight_check(
    storage: &RadioStorage,
    buzzer: &mut Buzzer,
    lcd: &mut St7567,
    calib_wizard: &CalibWizard,
    was_watchdog_reset: bool,
) {
    if calib_wizard.is_active() || was_watchdog_reset {
        return;
    }

    let mut preflight_beep_timer: u32 = 0;
    let mut preflight_last_render: u32 = 0;
    let mut warned = false;

    loop {
        watchdog::feed();

        let now = time::millis();
        let state = input::read();
        let keys = crate::boot::scan_keys();

        let raw_adc = [state.raw[0], state.raw[1], state.raw[2], state.raw[3]];
        let model_type = storage.active_model().model_type();
        let stick_mode = StickMode::from_u8(storage.radio.stick_mode);
        let cal = [
            safety::ChannelCalibration::from_channel_calib(&storage.radio.sticks[0]),
            safety::ChannelCalibration::from_channel_calib(&storage.radio.sticks[1]),
            safety::ChannelCalibration::from_channel_calib(&storage.radio.sticks[2]),
            safety::ChannelCalibration::from_channel_calib(&storage.radio.sticks[3]),
        ];
        let thr_hold = state.switches.sa == SwitchPos::Down;

        let thr_result = safety::check_preflight_throttle(
            &raw_adc,
            Some(&cal),
            stick_mode,
            model_type,
            thr_hold,
        );
        let thr_unsafe = thr_result.is_err();

        // For helicopters, SA Down is the required Throttle Hold position.
        // For all other models, SA Up is the safe position.
        let is_heli = model_type == safety::ModelType::Heli;
        let sa_unsafe = if is_heli {
            state.switches.sa != SwitchPos::Down
        } else {
            state.switches.sa != SwitchPos::Up
        };
        let sb_unsafe = state.switches.sb != SwitchPos::Up;
        let sc_unsafe = state.switches.sc != SwitchPos::Up;
        let sd_unsafe = state.switches.sd != SwitchPos::Up;
        let sw_unsafe = sa_unsafe || sb_unsafe || sc_unsafe || sd_unsafe;

        let cancel_pressed = (keys & (1 << 11)) != 0;

        if (!thr_unsafe && !sw_unsafe) || cancel_pressed {
            if warned {
                buzzer.play_tone(2200, 40);
            }
            break;
        }
        warned = true;

        // Lock RF transmission to safe idle/failsafe during warning
        rf::set_channels(&SAFE_IDLE_CHANNELS);
        usb::poll(
            now,
            &SAFE_IDLE_CHANNELS,
            &state.switches,
            &rf::get_telemetry(),
            state.battery_mv,
        );

        if now.wrapping_sub(preflight_beep_timer) >= 800 {
            preflight_beep_timer = now;
            buzzer.warn_preflight();
        }

        if now.wrapping_sub(preflight_last_render) >= 33 {
            let dt = (now.wrapping_sub(preflight_last_render)).min(100) as u16;
            preflight_last_render = now;
            buzzer.tick(dt);

            lcd.clear_buffer();
            lcd.draw_str_6x10(16, 2, "SAFETY WARNING!", false);
            lcd.draw_hline(0, 11, 128, true);

            if let Err(err) = thr_result {
                let msg = match err {
                    safety::PreflightError::ThrottleHigh { .. } => "THROTTLE NOT AT IDLE!",
                    safety::PreflightError::ThrottleNotCentered { .. } => "CENTER THROTTLE STICK!",
                    safety::PreflightError::ThrottleHoldDisengaged => "THROTTLE HOLD OFF!",
                };
                lcd.draw_str_6x10(2, 16, msg, false);
            }

            if sw_unsafe {
                lcd.draw_str_6x10(2, 27, "SWITCH WARNING:", false);
                let mut sw_warn = [b' '; 20];
                let mut col = 0;
                for &(unsafe_flag, label) in &[
                    (sa_unsafe, b"[SA]"),
                    (sb_unsafe, b"[SB]"),
                    (sc_unsafe, b"[SC]"),
                    (sd_unsafe, b"[SD]"),
                ] {
                    if unsafe_flag && col + 4 <= sw_warn.len() {
                        sw_warn[col..col + 4].copy_from_slice(label);
                        col += 4;
                        if col < sw_warn.len() {
                            sw_warn[col] = b' ';
                            col += 1;
                        }
                    }
                }
                let sw_str = format::ascii_as_str(&sw_warn[..col.saturating_sub(1).min(16)]);
                lcd.draw_str_6x10(2, 37, sw_str, false);
            }

            lcd.draw_hline(0, 55, 128, true);
            let footer = match thr_result {
                Err(safety::PreflightError::ThrottleNotCentered { .. }) => {
                    "Center Thr/Safe SW [ESC]Skip"
                }
                Err(safety::PreflightError::ThrottleHoldDisengaged) => {
                    "Hold Thr/Safe SW   [ESC]Skip"
                }
                _ => "Lower Thr/Safe SW  [ESC]Skip",
            };
            lcd.draw_str_4x6(2, 57, footer, false);
            lcd.flush();
        }
    }
}

/// Draw centered modal overlay for timer reset hold progress or completion confirmation.
pub fn draw_timer_reset_modal(lcd: &mut St7567, progress_pct: u8, completed: bool) {
    lcd.fill_rect(18, 19, 92, 26, false);
    lcd.draw_rect(18, 19, 92, 26, true);

    if completed {
        lcd.draw_str_6x10(28, 28, "TIMER RESET!", false);
    } else {
        lcd.draw_str_6x10(31, 22, "RESET TIMER", false);

        // Progress bar container: 74 x 6, positioned at (27, 33)
        lcd.draw_rect(27, 33, 74, 6, true);

        // Progress fill: up to 70px wide
        let fill_w = ((progress_pct as u32 * 70) / 100).min(70);
        if fill_w > 0 {
            lcd.fill_rect(29, 35, fill_w, 2, true);
        }
    }
}

/// Unified entry point for Ferrox flight controller runtime execution.
///
/// Executes initialization stages, bootloader checks, peripheral discovery,
/// safety interlocks, and the dual-rate flight loop.
pub fn run(ctx: crate::hal::PlatformContext, on_stable_runtime: Option<fn()>) -> ! {
    // Register explicit platform context drivers
    ctx.register();

    // Relocate VTOR and sanitize bootloader interrupt/SysTick state before any init
    crate::chip::pre_init();

    // 0. Early board initialization (e.g. electronic power latch on FS-i6S)
    ActiveBoard::pre_init();

    // Standalone feed immediately refreshes any watchdog running across soft reboot
    watchdog::feed();

    // Check if reboot was triggered by hardware watchdog (IWDG or WWDG) and clear RCC flags.
    // Under DO-178C flight safety principles, a warm reboot caused by watchdog reset must bypass
    // the throttle-at-idle and switch interlocks to restore flight control in <10ms.
    let was_watchdog_reset = crate::chip::check_and_clear_reset_flags();

    // 1. Fast DFU Bootloader Check
    crate::boot::check_sram_dfu_entry();

    if !was_watchdog_reset {
        crate::boot::check_dfu_entry();
    } else {
        crate::boot::init_keys();
    }

    // 2. Initialize System Clock to 48 MHz using external 8 MHz crystal (HSE) + PLL
    // and wait for 40 kHz LSI oscillator to stabilize
    crate::chip::init_system_clock();

    // Initialize SysTick 1.000 ms hardware monotonic timekeeper
    time::init();

    // Initialize board-specific touch controller (if present)
    ActiveBoard::init_touch();

    // 3. Load persistent radio storage and 20-model configuration
    let storage = storage::get_storage();
    storage::load_storage_into(storage);

    // 4. Initialize Buzzer & Tone Style
    let mut buzzer = Buzzer::new();
    buzzer.init();
    buzzer.enabled = storage.radio.audio_enabled != 0;
    buzzer.tone_style = crate::buzzer::ToneStyle::from_u8(storage.radio.tone_style);
    buzzer.set_volume(storage.radio.beep_volume_pct());
    buzzer.set_vario_volume(storage.radio.vario_volume_pct());
    #[cfg(feature = "voice-audio")]
    crate::audio::init();

    // 5. Initialize ST7567 128×64 LCD (clears framebuffer and flushes before turning on backlight)
    let mut lcd = St7567::new();
    lcd.set_backlight_level(storage.radio.backlight_brightness * 10);
    lcd.set_contrast(storage.radio.lcd_contrast);

    // Render Ferrox-RC Splash Screen and trigger welcome chime simultaneously (bypassed on warm watchdog recovery)
    let splash_start_ms = time::millis();
    let mut buzzer_last_ms = splash_start_ms;
    if was_watchdog_reset {
        // Fast alarm warning chirp indicating watchdog recovery occurred
        buzzer.play_tone_pattern(2600, 60, 40, 3);
    } else {
        crate::ui::splash::draw_splash(&mut lcd);
        lcd.flush();
    }

    // 6. Start deterministic 2.0s Hardware Watchdog (IWDG) via PAC
    watchdog::start();

    #[inline]
    fn pump_boot_buzzer(buzzer: &mut Buzzer, buzzer_last_ms: &mut u32, min_dt_ms: u16) {
        watchdog::feed();
        let now = time::millis();
        let dt = now.wrapping_sub(*buzzer_last_ms) as u16;
        if dt >= min_dt_ms {
            buzzer.tick(dt);
            *buzzer_last_ms = now;
        }
    }

    // 7. Initialize ADC1 + DMA1 autonomous continuous scanner
    crate::adc::init(storage.radio.ext_adc != 0);
    pump_boot_buzzer(&mut buzzer, &mut buzzer_last_ms, 1);

    // 8. Initialize input calibration and capture resting stick centers
    input::init();
    input::apply_calibration(&storage.radio);
    ActiveBoard::init_board_keys(&storage.radio);
    pump_boot_buzzer(&mut buzzer, &mut buzzer_last_ms, 1);

    // 9. Initialize A7105 RF transceiver & AFHDS 2A stack
    let uid = crate::chip::read_uid();
    let w0 = u32::from_le_bytes([uid[0], uid[1], uid[2], uid[3]]);
    let w1 = u32::from_le_bytes([uid[4], uid[5], uid[6], uid[7]]);
    let w2 = u32::from_le_bytes([uid[8], uid[9], uid[10], uid[11]]);
    let tx_id = w0 ^ w1 ^ w2;

    let initial_keys = crate::boot::scan_keys();
    let bind_on_boot = (initial_keys & (1 << 12)) != 0 && !was_watchdog_reset;

    let rf_ok = rf::init(tx_id);
    if bind_on_boot {
        rf::set_bind_mode(true);
    }
    pump_boot_buzzer(&mut buzzer, &mut buzzer_last_ms, 1);

    // Initialize USB peripheral (Joystick / Serial / Composite / Off)
    usb::init(storage.radio.usb_mode);

    // Initialize CRSF / ExpressLRS expansion bay peripheral
    #[cfg(feature = "rf-crsf")]
    crsf::init(storage.radio.ext_module_pwr == 0);

    // Initialize Trainer / PPM subsystem (PPM Out generator and Student PPM In capture)
    trainer::init(
        storage.radio.is_ppm_out_enabled(),
        storage.radio.is_ppm_in_enabled(),
    );

    let mut trims = TrimController::new();
    trims.throttle_enabled = storage.active_model.trim_mode != 0;

    // Load active model trims and receiver ID
    let active = storage.active_model();
    trims.values.roll = active.trims[0];
    trims.values.pitch = active.trims[1];
    trims.values.throttle = active.trims[2];
    trims.values.yaw = active.trims[3];
    rf::set_one_way(active.afhds2a_one_way != 0);
    rf::set_rx_id(active.rx_id);
    rf::set_rf_power(active.rf_power);
    rf::set_rx_settings(
        active.servo_rate_hz,
        active.rx_out_mode,
        active.rx_serial_proto,
    );

    let mut calib_wizard = CalibWizard::new();
    let mut menu_controller = MenuController::new();

    // Check if OK button held at power-on to launch calibration directly
    if (initial_keys & (1 << 10)) != 0 && !was_watchdog_reset {
        calib_wizard.start(&mut buzzer);
    }

    // 10. Hold splash screen for ~1200ms (1.2s) total elapsed time since LCD initialization,
    // continuously advancing buzzer playback to maintain musical cadence
    if !was_watchdog_reset && !calib_wizard.is_active() {
        buzzer.chime_welcome();
        buzzer_last_ms = time::millis();
        while time::millis().wrapping_sub(splash_start_ms) < 1200 {
            pump_boot_buzzer(&mut buzzer, &mut buzzer_last_ms, 5);
        }
    }

    // 11. Pre-flight Startup Safety Check: Throttle at idle and switches in safe (UP) positions
    // Bypassed on watchdog reset to immediately resume RF control in flight
    run_preflight_check(
        storage,
        &mut buzzer,
        &mut lcd,
        &calib_wizard,
        was_watchdog_reset,
    );

    // Initialize execution tiers
    let init_state = input::read();
    let mut pipeline = FlightPipeline::new(storage, &init_state);
    let mut idle_manager = BackgroundIdleManager::new(&init_state, bind_on_boot);
    let mut dashboard = DashboardController::new();
    dashboard.apply_startup_page(storage);
    let mut last_tick_ms: u32 = 0;

    // Main event loop: decoupled into high-rate flight pipeline and 30 Hz background idle tasks
    loop {
        // Feed watchdog at loop start to guarantee active execution
        watchdog::feed();

        // Service deferred USB reconfiguration outside deep UI call stacks
        if let Some(mode) = usb::take_pending_init() {
            usb::init(mode);
        }

        // Sync runtime trims/RF/hardware state after an active-slot or radio backup import
        if crate::backup::take_radio_reloaded() {
            input::apply_calibration(&storage.radio);
            buzzer.enabled = storage.radio.audio_enabled != 0;
            buzzer.tone_style = crate::buzzer::ToneStyle::from_u8(storage.radio.tone_style);
            buzzer.set_volume(storage.radio.beep_volume_pct());
            lcd.set_backlight_level(storage.radio.backlight_brightness * 10);
            lcd.set_contrast(storage.radio.lcd_contrast);
        }
        if crate::backup::take_active_model_reloaded() {
            let active = storage.active_model();
            trims.throttle_enabled = active.trim_mode != 0;
            trims.values.roll = active.trims[0];
            trims.values.pitch = active.trims[1];
            trims.values.throttle = active.trims[2];
            trims.values.yaw = active.trims[3];
            rf::set_one_way(active.afhds2a_one_way != 0);
            rf::set_rx_id(active.rx_id);
            rf::set_rf_power(active.rf_power);
            rf::set_rx_settings(
                active.servo_rate_hz,
                active.rx_out_mode,
                active.rx_serial_proto,
            );
        }

        let now = time::millis();
        if usb::passthrough::is_active() {
            usb::passthrough::tick(now);
        }
        let dt_ms = (now.wrapping_sub(last_tick_ms)).min(100) as u16;

        let menu_active = menu_controller.is_active() || calib_wizard.is_active();
        if ActiveBoard::HAS_TOUCH {
            crate::touch::nav::set_touch_trim_mode(
                !menu_active && dashboard.is_touch_trim_page(),
                storage.radio.stick_mode,
            );
        }
        let keys = ActiveBoard::poll_keys(storage, menu_active);

        if dt_ms > 0 {
            last_tick_ms = now;
            buzzer.tick(dt_ms);
            trainer::tick_ms(dt_ms);
            if !menu_active {
                trims.update(
                    keys,
                    dt_ms,
                    StickMode::from_u8(storage.radio.stick_mode),
                    &mut buzzer,
                );
            }

            // Once the transmitter has been running steadily in the flight loop for >5 seconds,
            // clear the retained panic loop counter and invoke any optional board callback.
            if now > 5000 {
                crate::chip::clear_panic_count();
                if let Some(cb) = on_stable_runtime {
                    cb();
                }
            }
        }

        let is_vario_setup = menu_controller.is_vario_setup();
        // Tier 1: High-Rate Flight Pipeline Tick (multi-kHz)
        let flight_snapshot = pipeline.tick(
            now,
            storage,
            &trims,
            menu_active,
            is_vario_setup,
            &mut buzzer,
        );

        // Tier 2: Background Idle & UI Tick (30 Hz rate-governed)
        idle_manager.tick(
            now,
            dt_ms,
            keys,
            &flight_snapshot,
            &mut pipeline,
            storage,
            &mut trims,
            &mut lcd,
            &mut buzzer,
            &mut dashboard,
            &mut menu_controller,
            &mut calib_wizard,
            rf_ok,
        );

        // Live potentiometer-assigned master volume control (scales beeps, vario, and voice)
        let master_vol_pct = storage
            .radio
            .compute_master_volume_pct(&flight_snapshot.state.aux_pots);
        buzzer.set_master_volume(master_vol_pct);

        // Tier 3: Non-blocking WAV/PCM voice playback & periodic telemetry callouts
        #[cfg(feature = "voice-audio")]
        if storage.radio.audio_enabled != 0 {
            let alt_m = (flight_snapshot.telem.last_alt_ms != 0
                && now.wrapping_sub(flight_snapshot.telem.last_alt_ms) < 5000)
                .then_some(flight_snapshot.telem.alt_m);
            let proto = ActiveBoard::resolve_protocol(storage.active_model().rf_protocol);
            #[cfg(feature = "rf-crsf")]
            let rssi_dbm = if proto == crate::board::RfProtocol::Crsf {
                let ct = crsf::get_telemetry();
                if ct.connected && ct.last_link_ms != 0 {
                    ct.uplink_rssi_1
                } else {
                    0
                }
            } else {
                0
            };
            #[cfg(not(feature = "rf-crsf"))]
            let rssi_dbm = {
                let _ = proto;
                0i8
            };
            let rx_vbat_mv = if flight_snapshot.telem.last_rx_voltage_ms != 0
                && now.wrapping_sub(flight_snapshot.telem.last_rx_voltage_ms) < 5000
            {
                flight_snapshot.telem.rx_voltage_mv
            } else {
                0
            };
            idle_manager.audio_callouts.maybe_announce(
                now,
                storage.radio.voice_interval_secs(),
                flight_snapshot.telem.connected,
                alt_m,
                rssi_dbm,
                flight_snapshot.telem.rssi,
                rx_vbat_mv,
                storage.radio.is_imperial(),
            );
            crate::audio::set_lang(storage.radio.voice_lang());
            let eff_voice_vol = crate::storage::RadioConfig::scale_audio_volume(
                storage.radio.voice_volume_pct(),
                master_vol_pct,
            );
            crate::audio::tick(eff_voice_vol);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_flight_pipeline_telemetry_reset_zeros_altitude_and_dashboard() {
        let storage = RadioStorage::default_factory();
        let init_state = input::read();
        let mut pipeline = FlightPipeline::new(&storage, &init_state);
        let mut dashboard = DashboardController::new();

        dashboard.min_rssi = 42;
        dashboard.min_rx_v_mv = 4850;
        dashboard.telem_seen = true;

        // 1. Reset with active altitude reading (e.g., 145.3m due to air pressure)
        pipeline.perform_telemetry_reset(crate::board::RfProtocol::Afhds2a, true, 1453, 120, 95);
        dashboard.reset_telemetry();

        assert_eq!(pipeline.alt_zero_dm, 1453);
        assert!(!pipeline.alt_zero_pending);
        assert_eq!(pipeline.pkts_tx_zero, 120);
        assert_eq!(pipeline.pkts_rx_zero, 95);
        assert_eq!(dashboard.min_rssi, 100);
        assert_eq!(dashboard.min_rx_v_mv, 0xFFFF);
        assert!(!dashboard.telem_seen);

        // 2. Reset before any altitude packet arrived -> pending zeroing
        pipeline.perform_telemetry_reset(crate::board::RfProtocol::Crsf, false, 0, 0, 0);
        assert!(pipeline.alt_zero_pending);
        assert_eq!(pipeline.alt_zero_dm, 0);
    }

    #[test]
    fn test_ppm_out_silences_internal_and_serial_rf() {
        use crate::board::RfProtocol;

        // Normal flight mode: RF active, A7105 active only for AFHDS 2A
        assert!(is_rf_active(false, false, false));
        assert!(!should_silence_afhds2a(RfProtocol::Afhds2a, true));
        assert!(should_silence_afhds2a(RfProtocol::Crsf, true));
        assert!(should_silence_afhds2a(RfProtocol::Dsm, true));
        assert!(should_silence_afhds2a(RfProtocol::Mpm, true));

        // PPM Out enabled: RF inactive, A7105 silenced even when model protocol is AFHDS 2A
        assert!(!is_rf_active(false, false, true));
        assert!(should_silence_afhds2a(RfProtocol::Afhds2a, false));

        // USB Simulator & USB-UART Passthrough also silence RF
        assert!(!is_rf_active(true, false, false));
        assert!(!is_rf_active(false, true, false));
    }
}
