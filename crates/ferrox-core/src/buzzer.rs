//! Hardware Piezo Buzzer driver using TIM1 Channel 1 on PA8.
//!
//! Pin PA8 is configured as Alternate Function 2 (TIM1_CH1).
//! TIM1 is clocked at 48 MHz from APB2 with PSC=47 (1 MHz tick).
//! Outputs clean hardware PWM tones with programmable frequency and duration.

use crate::hal::ToneOutput;

static mut TONE_OUTPUT: Option<&'static mut dyn ToneOutput> = None;

/// Register the target MCU's hardware tone output driver.
pub fn register_tone_output(output: &'static mut dyn ToneOutput) {
    unsafe {
        TONE_OUTPUT = Some(output);
    }
}

pub const BEEP_DEFAULT_FREQ: u16 = 2250;
pub const BEEP_CENTER_FREQ: u16 = 2800;
pub const BEEP_LIMIT_FREQ: u16 = 1100;

/// A single musical note or chime element in a melody sequence.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub freq_hz: u16,
    pub duration_ms: u16,
    pub pause_ms: u16,
}

impl Note {
    pub const fn new(freq_hz: u16, duration_ms: u16, pause_ms: u16) -> Self {
        Self {
            freq_hz,
            duration_ms,
            pause_ms,
        }
    }
}

const MAX_SEQ_NOTES: usize = 8;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ToneStyle {
    Simple = 0,
    Rich = 1,
}

impl ToneStyle {
    pub const fn from_u8(val: u8) -> Self {
        match val {
            0 => ToneStyle::Simple,
            _ => ToneStyle::Rich,
        }
    }
}

pub struct Buzzer {
    pub enabled: bool,
    pub tone_style: ToneStyle,
    beep_volume: u8,
    vario_volume: u8,
    master_volume: u8,
    hw_volume: u8,
    remaining_ms: u16,
    pause_ms: u16,
    repeat_count: u8,
    active_freq: u16,
    active_len_ms: u16,
    active_pause_ms: u16,
    // Note sequence state machine
    seq_notes: [Note; MAX_SEQ_NOTES],
    seq_len: u8,
    seq_idx: u8,
    // Vario background tone state
    vario_freq: u16,
    vario_pulse_ms: u16,
    vario_pause_ms: u16,
    vario_rem_ms: u16,
    vario_is_pause: bool,
}

impl Default for Buzzer {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(dead_code)]
impl Buzzer {
    pub const fn new() -> Self {
        Self {
            enabled: true,
            tone_style: ToneStyle::Rich,
            beep_volume: 50,
            vario_volume: 50,
            master_volume: 100,
            hw_volume: 0xFF,
            remaining_ms: 0,
            pause_ms: 0,
            repeat_count: 0,
            active_freq: 0,
            active_len_ms: 0,
            active_pause_ms: 0,
            seq_notes: [Note::new(0, 0, 0); MAX_SEQ_NOTES],
            seq_len: 0,
            seq_idx: 0,
            vario_freq: 0,
            vario_pulse_ms: 0,
            vario_pause_ms: 0,
            vario_rem_ms: 0,
            vario_is_pause: false,
        }
    }

    /// Initialize audio hardware timer / GPIO via registered driver.
    pub fn init(&mut self) {
        unsafe {
            if let Some(ref mut out) = TONE_OUTPUT {
                out.init();
            }
        }
    }

    /// Effective foreground beep/chime volume (`0..=100%`) after master scaling.
    #[inline(always)]
    pub const fn effective_beep_volume(&self) -> u8 {
        crate::storage::RadioConfig::scale_audio_volume(self.beep_volume, self.master_volume)
    }

    /// Effective background variometer volume (`0..=100%`) after master scaling.
    #[inline(always)]
    pub const fn effective_vario_volume(&self) -> u8 {
        crate::storage::RadioConfig::scale_audio_volume(self.vario_volume, self.master_volume)
    }

    #[inline(always)]
    fn is_foreground_busy(&self) -> bool {
        self.remaining_ms > 0 || self.pause_ms > 0 || self.seq_len > 0
    }

    fn apply_hw_volume(&mut self, target_pct: u8) {
        let pct = target_pct.min(100);
        if self.hw_volume != pct {
            self.hw_volume = pct;
            unsafe {
                if let Some(ref mut out) = TONE_OUTPUT {
                    out.set_volume(pct);
                }
            }
        }
    }

    /// Set foreground beep/alarm volume (`0..=100%`).
    pub fn set_volume(&mut self, volume_pct: u8) {
        self.beep_volume = volume_pct.min(100);
        if self.is_foreground_busy() || !self.is_vario_active() {
            let eff = self.effective_beep_volume();
            self.apply_hw_volume(eff);
        }
    }

    /// Set background variometer tone volume (`0..=100%`, `0` = muted).
    pub fn set_vario_volume(&mut self, volume_pct: u8) {
        self.vario_volume = volume_pct.min(100);
        if !self.is_foreground_busy() && self.is_vario_active() {
            let eff = self.effective_vario_volume();
            self.apply_hw_volume(eff);
            if eff == 0 {
                self.hardware_off();
            }
        }
    }

    /// Set live master volume scale (`0..=100%`, typically driven by a physical potentiometer).
    pub fn set_master_volume(&mut self, master_pct: u8) {
        let clamped = master_pct.min(100);
        if self.master_volume == clamped {
            return;
        }
        self.master_volume = clamped;
        let eff = if !self.is_foreground_busy() && self.is_vario_active() {
            self.effective_vario_volume()
        } else {
            self.effective_beep_volume()
        };
        self.apply_hw_volume(eff);
        if eff == 0 {
            self.hardware_off();
        }
    }

    /// Play a short variometer-level preview chirp at the current `vario_volume` (used in Setup).
    pub fn preview_vario_volume(&mut self) {
        let eff = self.effective_vario_volume();
        if !self.enabled || eff == 0 {
            return;
        }
        self.apply_hw_volume(eff);
        self.seq_len = 0;
        self.seq_idx = 0;
        self.active_freq = 1500;
        self.active_len_ms = 55;
        self.active_pause_ms = 0;
        self.remaining_ms = 55;
        self.pause_ms = 0;
        self.repeat_count = 0;
        self.hardware_on_raw(1500);
    }

    /// Turn on the hardware tone generator without changing hardware volume.
    fn hardware_on_raw(&self, freq_hz: u16) {
        if self.enabled && freq_hz >= 100 {
            unsafe {
                if let Some(ref mut out) = TONE_OUTPUT {
                    out.on(freq_hz);
                }
            }
        }
    }

    /// Turn on the hardware PWM/DAC generator at foreground beep volume.
    fn hardware_on(&mut self, freq_hz: u16) {
        let eff = self.effective_beep_volume();
        if self.enabled && freq_hz >= 100 && eff > 0 {
            self.apply_hw_volume(eff);
            self.hardware_on_raw(freq_hz);
        }
    }

    /// Turn on the hardware PWM/DAC generator at background vario volume.
    fn hardware_on_vario(&mut self, freq_hz: u16) {
        let eff = self.effective_vario_volume();
        if self.enabled && freq_hz >= 100 && eff > 0 {
            self.apply_hw_volume(eff);
            self.hardware_on_raw(freq_hz);
        } else {
            self.hardware_off();
        }
    }

    /// Turn off the hardware PWM generator.
    fn hardware_off(&self) {
        unsafe {
            if let Some(ref mut out) = TONE_OUTPUT {
                out.off();
            }
        }
    }

    /// Advance hardware driver timers (e.g. amp warm-up / delayed auto-mute).
    /// Returns `true` if the hardware amplifier is still warming up from mute.
    fn hardware_tick(&self, elapsed_ms: u16) -> bool {
        unsafe {
            if let Some(ref mut out) = TONE_OUTPUT {
                out.tick(elapsed_ms);
                return out.is_warming_up();
            }
        }
        false
    }

    /// Play a single tone of `freq_hz` for `duration_ms`.
    pub fn play_tone(&mut self, freq_hz: u16, duration_ms: u16) {
        self.seq_len = 0;
        self.seq_idx = 0;
        self.play_tone_pattern(freq_hz, duration_ms, 0, 0);
    }

    /// Play a repeating pattern of `freq_hz` for `duration_ms` with `pause_ms` between repeats.
    pub fn play_tone_pattern(
        &mut self,
        freq_hz: u16,
        duration_ms: u16,
        pause_ms: u16,
        repeats: u8,
    ) {
        self.seq_len = 0;
        self.seq_idx = 0;
        self.active_freq = freq_hz;
        self.active_len_ms = duration_ms;
        self.active_pause_ms = pause_ms;
        self.remaining_ms = duration_ms;
        self.pause_ms = pause_ms;
        self.repeat_count = repeats;

        self.hardware_on(freq_hz);
    }

    /// Play an ordered sequence of melodic notes.
    pub fn play_sequence(&mut self, notes: &[Note]) {
        if !self.enabled || notes.is_empty() {
            return;
        }

        let count = notes.len().min(MAX_SEQ_NOTES);
        self.seq_notes[..count].copy_from_slice(&notes[..count]);
        self.seq_len = count as u8;
        self.seq_idx = 0;
        self.repeat_count = 0;

        let first = self.seq_notes[0];
        self.active_freq = first.freq_hz;
        self.active_len_ms = first.duration_ms;
        self.active_pause_ms = first.pause_ms;
        self.remaining_ms = first.duration_ms;
        self.pause_ms = first.pause_ms;

        self.hardware_on(first.freq_hz);
    }

    /// Immediate silence and clear queues.
    pub fn stop(&mut self) {
        self.remaining_ms = 0;
        self.pause_ms = 0;
        self.repeat_count = 0;
        self.seq_len = 0;
        self.seq_idx = 0;
        self.vario_freq = 0;
        self.vario_pulse_ms = 0;
        self.vario_pause_ms = 0;
        self.vario_rem_ms = 0;
        self.vario_is_pause = false;
        self.hardware_off();
    }

    /// Update continuous background vario tone parameters.
    ///
    /// Yields completely to priority event chimes and alarms without blocking.
    /// When `freq_hz < 100` or `pulse_ms == 0`, vario is silenced.
    pub fn set_vario(&mut self, freq_hz: u16, pulse_ms: u16, pause_ms: u16) {
        if freq_hz < 100 || pulse_ms == 0 {
            if self.vario_freq != 0 {
                self.vario_freq = 0;
                self.vario_rem_ms = 0;
                self.vario_is_pause = false;
                if self.remaining_ms == 0 && self.pause_ms == 0 && self.seq_len == 0 {
                    self.hardware_off();
                }
            }
            return;
        }

        let params_changed = self.vario_freq != freq_hz
            || self.vario_pulse_ms != pulse_ms
            || self.vario_pause_ms != pause_ms;

        self.vario_freq = freq_hz;
        self.vario_pulse_ms = pulse_ms;
        self.vario_pause_ms = pause_ms;

        if params_changed && self.vario_rem_ms == 0 {
            self.vario_is_pause = false;
            self.vario_rem_ms = pulse_ms;
            if self.remaining_ms == 0 && self.pause_ms == 0 && self.seq_len == 0 {
                self.hardware_on_vario(freq_hz);
            }
        }
    }

    /// Check if background vario is currently configured with an audible tone.
    pub fn is_vario_active(&self) -> bool {
        self.vario_freq >= 100
    }

    /// Periodic update advancing active tone playback (called from main loop).
    pub fn tick(&mut self, elapsed_ms: u16) {
        let warming_up = self.hardware_tick(elapsed_ms);
        if warming_up && self.remaining_ms > 0 {
            return;
        }
        if self.remaining_ms > 0 {
            if self.remaining_ms <= elapsed_ms {
                self.remaining_ms = 0;
                self.hardware_off();

                // If repeats remain, start inter-beep pause or immediately re-trigger
                if self.repeat_count > 0 {
                    if self.active_pause_ms > 0 {
                        self.pause_ms = self.active_pause_ms;
                    } else {
                        self.repeat_count -= 1;
                        self.remaining_ms = self.active_len_ms;
                        self.hardware_on(self.active_freq);
                    }
                } else if self.seq_len > 0 {
                    if self.active_pause_ms > 0 {
                        self.pause_ms = self.active_pause_ms;
                    } else {
                        // Advance to next note in sequence without pause gap
                        self.seq_idx += 1;
                        if self.seq_idx < self.seq_len {
                            let note = self.seq_notes[self.seq_idx as usize];
                            self.active_freq = note.freq_hz;
                            self.active_len_ms = note.duration_ms;
                            self.active_pause_ms = note.pause_ms;
                            self.remaining_ms = note.duration_ms;
                            self.pause_ms = note.pause_ms;
                            self.hardware_on(note.freq_hz);
                        } else {
                            self.seq_len = 0;
                            self.seq_idx = 0;
                        }
                    }
                }
            } else {
                self.remaining_ms -= elapsed_ms;
            }
        } else if self.pause_ms > 0 {
            if self.pause_ms <= elapsed_ms {
                self.pause_ms = 0;
                if self.repeat_count > 0 {
                    self.repeat_count -= 1;
                    self.remaining_ms = self.active_len_ms;
                    self.hardware_on(self.active_freq);
                } else if self.seq_len > 0 {
                    // Advance to next note in sequence
                    self.seq_idx += 1;
                    if self.seq_idx < self.seq_len {
                        let note = self.seq_notes[self.seq_idx as usize];
                        self.active_freq = note.freq_hz;
                        self.active_len_ms = note.duration_ms;
                        self.active_pause_ms = note.pause_ms;
                        self.remaining_ms = note.duration_ms;
                        self.pause_ms = note.pause_ms;
                        self.hardware_on(note.freq_hz);
                    } else {
                        // Sequence completed
                        self.seq_len = 0;
                        self.seq_idx = 0;
                    }
                }
            } else {
                self.pause_ms -= elapsed_ms;
            }
        } else if self.vario_freq >= 100 {
            // Foreground is completely idle: service background vario stream at vario_volume!
            if !self.vario_is_pause {
                self.hardware_on_vario(self.vario_freq);
                if self.vario_rem_ms <= elapsed_ms {
                    let excess = elapsed_ms - self.vario_rem_ms;
                    if self.vario_pause_ms > 0 {
                        self.vario_is_pause = true;
                        self.vario_rem_ms = self.vario_pause_ms.saturating_sub(excess);
                        self.hardware_off();
                    } else {
                        // Continuous drone tone (pause_ms == 0)
                        self.vario_rem_ms = self.vario_pulse_ms.max(100).saturating_sub(excess);
                    }
                } else {
                    self.vario_rem_ms -= elapsed_ms;
                }
            } else {
                self.hardware_off();
                if self.vario_rem_ms <= elapsed_ms {
                    let excess = elapsed_ms - self.vario_rem_ms;
                    self.vario_is_pause = false;
                    self.vario_rem_ms = self.vario_pulse_ms.saturating_sub(excess);
                    self.hardware_on_vario(self.vario_freq);
                } else {
                    self.vario_rem_ms -= elapsed_ms;
                }
            }
        }
    }

    // --- Sound presets ---

    /// Short tactile button click.
    pub fn click(&mut self) {
        self.play_tone(BEEP_DEFAULT_FREQ, 15);
    }

    /// Power-on welcome chime: pleasant 4-note ascending fanfare (C6 -> E6 -> G6 -> C7).
    pub fn chime_welcome(&mut self) {
        if self.tone_style == ToneStyle::Rich {
            static MELODY: [Note; 4] = [
                Note::new(1046, 110, 25), // C6
                Note::new(1318, 110, 25), // E6
                Note::new(1568, 120, 30), // G6
                Note::new(2093, 240, 0),  // C7 (drawn-out final resolving note)
            ];
            self.play_sequence(&MELODY);
        } else {
            self.click();
        }
    }

    /// Shutdown requested while the receiver link or model arm state is active.
    pub fn warn_shutdown_link_active(&mut self) {
        static MELODY: [Note; 4] = [
            Note::new(2600, 65, 45),
            Note::new(2600, 65, 180),
            Note::new(2600, 65, 45),
            Note::new(2600, 90, 0),
        ];
        self.play_sequence(&MELODY);
    }

    /// Arming confirmation: crisp 2-note rising chirp.
    pub fn chime_armed(&mut self) {
        if self.tone_style == ToneStyle::Rich {
            static MELODY: [Note; 2] = [Note::new(1800, 45, 10), Note::new(2600, 75, 0)];
            self.play_sequence(&MELODY);
        } else {
            self.play_tone(2400, 80);
        }
    }

    /// Disarming confirmation: crisp 2-note falling chirp.
    pub fn chime_disarmed(&mut self) {
        if self.tone_style == ToneStyle::Rich {
            static MELODY: [Note; 2] = [Note::new(2600, 45, 10), Note::new(1800, 75, 0)];
            self.play_sequence(&MELODY);
        } else {
            self.play_tone(1800, 80);
        }
    }

    /// Trim position adjustment step. Pitch scales with trim value (-25..+25).
    pub fn trim_step(&mut self, step: i8) {
        let freq = (2000i32 + (step as i32 * 20)).clamp(1500, 2500) as u16;
        self.play_tone(freq, 25);
    }

    /// Trim center reference confirmed. Higher pitch distinct tone.
    pub fn trim_center(&mut self) {
        if self.tone_style == ToneStyle::Rich {
            static MELODY: [Note; 2] = [Note::new(2400, 30, 10), Note::new(3000, 50, 0)];
            self.play_sequence(&MELODY);
        } else {
            self.play_tone(BEEP_CENTER_FREQ, 60);
        }
    }

    /// Trim limit reached (cannot increment/decrement further).
    pub fn trim_limit(&mut self) {
        if self.tone_style == ToneStyle::Rich {
            static MELODY: [Note; 2] = [Note::new(1100, 40, 15), Note::new(900, 60, 0)];
            self.play_sequence(&MELODY);
        } else {
            self.play_tone(BEEP_LIMIT_FREQ, 45);
        }
    }

    /// Low battery warning alert: melodic 3-tone escalating chirp.
    pub fn warn_battery(&mut self) {
        if self.tone_style == ToneStyle::Rich {
            static MELODY: [Note; 3] = [
                Note::new(2000, 60, 30),
                Note::new(2300, 60, 30),
                Note::new(2600, 90, 0),
            ];
            self.play_sequence(&MELODY);
        } else {
            self.play_tone_pattern(2400, 70, 50, 1);
        }
    }

    /// Critical battery / failsafe urgent 2-tone siren.
    pub fn warn_critical(&mut self) {
        if self.tone_style == ToneStyle::Rich {
            static MELODY: [Note; 4] = [
                Note::new(2800, 70, 20),
                Note::new(1800, 70, 20),
                Note::new(2800, 70, 20),
                Note::new(1800, 70, 0),
            ];
            self.play_sequence(&MELODY);
        } else {
            self.play_tone_pattern(2800, 80, 40, 2);
        }
    }

    /// Pre-flight throttle / switch startup safety alarm (urgent alert).
    pub fn warn_preflight(&mut self) {
        if self.tone_style == ToneStyle::Rich {
            static MELODY: [Note; 3] = [
                Note::new(2600, 70, 25),
                Note::new(2600, 70, 25),
                Note::new(2900, 90, 0),
            ];
            self.play_sequence(&MELODY);
        } else {
            self.play_tone_pattern(2600, 80, 50, 2);
        }
    }

    /// Radio inactivity idle alarm (gentle reminder chirp).
    pub fn warn_inactivity(&mut self) {
        if self.tone_style == ToneStyle::Rich {
            static MELODY: [Note; 2] = [Note::new(1600, 70, 30), Note::new(2000, 100, 0)];
            self.play_sequence(&MELODY);
        } else {
            self.play_tone(1800, 250);
        }
    }

    /// Telemetry RSSI low warning alert (range warning < 40%).
    pub fn warn_rssi_low(&mut self) {
        if self.tone_style == ToneStyle::Rich {
            static MELODY: [Note; 2] = [Note::new(1900, 50, 20), Note::new(1700, 70, 0)];
            self.play_sequence(&MELODY);
        } else {
            self.play_tone(2000, 80);
        }
    }

    /// Telemetry RSSI critical alarm (range critical < 20%).
    pub fn warn_rssi_critical(&mut self) {
        if self.tone_style == ToneStyle::Rich {
            static MELODY: [Note; 4] = [
                Note::new(2600, 40, 20),
                Note::new(1800, 40, 20),
                Note::new(2600, 40, 20),
                Note::new(1800, 60, 0),
            ];
            self.play_sequence(&MELODY);
        } else {
            self.play_tone_pattern(2800, 50, 40, 2);
        }
    }

    /// Telemetry reconnected chime (ascending two-tone chirp when RF telemetry link recovers).
    pub fn chime_telemetry_reconnected(&mut self) {
        if self.tone_style == ToneStyle::Rich {
            static MELODY: [Note; 2] = [Note::new(1600, 45, 25), Note::new(2200, 65, 0)];
            self.play_sequence(&MELODY);
        } else {
            self.play_tone_pattern(2000, 50, 30, 2);
        }
    }

    /// Telemetry lost warning alert (recurring alarm when RF telemetry connection drops).
    pub fn warn_telemetry_lost(&mut self) {
        if self.tone_style == ToneStyle::Rich {
            static MELODY: [Note; 3] = [
                Note::new(2200, 70, 30),
                Note::new(1700, 70, 30),
                Note::new(1300, 110, 0),
            ];
            self.play_sequence(&MELODY);
        } else {
            self.play_tone_pattern(1800, 80, 50, 2);
        }
    }

    /// Calibration wizard start confirmation chirp.
    pub fn chime_calib_start(&mut self) {
        if self.tone_style == ToneStyle::Rich {
            static MELODY: [Note; 2] = [Note::new(2000, 50, 15), Note::new(2500, 80, 0)];
            self.play_sequence(&MELODY);
        } else {
            self.play_tone(2200, 100);
        }
    }

    /// Calibration wizard success fanfare.
    pub fn chime_calib_success(&mut self) {
        if self.tone_style == ToneStyle::Rich {
            static MELODY: [Note; 3] = [
                Note::new(2000, 40, 15),
                Note::new(2500, 40, 15),
                Note::new(3100, 100, 0),
            ];
            self.play_sequence(&MELODY);
        } else {
            self.play_tone(2800, 150);
        }
    }

    /// Subtle acoustic tick when a rotary potentiometer passes through mechanical center.
    pub fn pot_center_click(&mut self) {
        self.play_tone(3200, 10);
    }

    /// Flight timer 1-minute alert: distinctive dual-tone chirp.
    pub fn timer_minute_beep(&mut self) {
        if self.tone_style == ToneStyle::Rich {
            static MELODY: [Note; 2] = [Note::new(2200, 40, 15), Note::new(2800, 60, 0)];
            self.play_sequence(&MELODY);
        } else {
            self.play_tone(2400, 60);
        }
    }

    /// Flight timer final countdown tick (10s..1s): short urgent beep.
    pub fn timer_countdown_beep(&mut self) {
        self.play_tone(2600, 35);
    }

    /// Flight timer expired alarm: alternating urgent tone pattern.
    pub fn timer_elapsed_alarm(&mut self) {
        if self.tone_style == ToneStyle::Rich {
            const MELODY: [Note; 3] = [
                Note::new(3000, 70, 20),
                Note::new(2200, 70, 20),
                Note::new(3000, 120, 0),
            ];
            self.play_sequence(&MELODY);
        } else {
            self.play_tone(2800, 150);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_buzzer_vario_lifecycle() {
        let mut buzzer = Buzzer::new();
        assert!(!buzzer.is_vario_active());

        // Configure vario lift tone: 1800 Hz, 100ms pulse, 100ms pause
        buzzer.set_vario(1800, 100, 100);
        assert!(buzzer.is_vario_active());
        assert_eq!(buzzer.vario_freq, 1800);
        assert!(!buzzer.vario_is_pause);

        // Tick 60ms into pulse
        buzzer.tick(60);
        assert_eq!(buzzer.vario_rem_ms, 40);
        assert!(!buzzer.vario_is_pause);

        // Tick 50ms (crosses pulse boundary, enters pause)
        buzzer.tick(50);
        assert!(buzzer.vario_is_pause);
        assert_eq!(buzzer.vario_rem_ms, 90);

        // Tick 100ms (crosses pause boundary, enters next pulse)
        buzzer.tick(100);
        assert!(!buzzer.vario_is_pause);

        // Mute vario
        buzzer.set_vario(0, 0, 0);
        assert!(!buzzer.is_vario_active());
    }

    #[test]
    fn test_buzzer_foreground_tone_preempts_vario() {
        let mut buzzer = Buzzer::new();
        buzzer.set_vario(2000, 100, 100);
        assert!(buzzer.is_vario_active());

        // Pilot clicks a button or trim -> high priority click (15ms)
        buzzer.click();
        assert_eq!(buzzer.remaining_ms, 15);
        assert_eq!(buzzer.active_freq, BEEP_DEFAULT_FREQ);

        // Tick 10ms -> foreground click is still running
        buzzer.tick(10);
        assert_eq!(buzzer.remaining_ms, 5);

        // Tick 10ms -> foreground click finishes, background vario smoothly resumes!
        buzzer.tick(10);
        assert_eq!(buzzer.remaining_ms, 0);
        assert!(buzzer.is_vario_active());
    }

    #[test]
    fn test_zero_pause_sequence_advances() {
        let mut buzzer = Buzzer::new();
        let notes = [
            Note::new(1000, 50, 0), // 50ms pulse, 0ms pause (legato)
            Note::new(2000, 50, 0),
        ];
        buzzer.play_sequence(&notes);
        assert_eq!(buzzer.active_freq, 1000);
        assert_eq!(buzzer.remaining_ms, 50);

        // Tick 50ms: note 1 finishes, note 2 should immediately activate without being stuck
        buzzer.tick(50);
        assert_eq!(buzzer.active_freq, 2000);
        assert_eq!(buzzer.remaining_ms, 50);
        assert_eq!(buzzer.seq_idx, 1);

        // Tick 50ms: note 2 finishes, sequence completes
        buzzer.tick(50);
        assert_eq!(buzzer.remaining_ms, 0);
        assert_eq!(buzzer.seq_len, 0);
    }

    #[test]
    fn test_separate_beep_vario_and_master_volumes() {
        let mut buzzer = Buzzer::new();
        buzzer.set_volume(80);
        buzzer.set_vario_volume(30);
        buzzer.set_master_volume(100);
        assert_eq!(buzzer.effective_beep_volume(), 80);
        assert_eq!(buzzer.effective_vario_volume(), 30);

        // Master volume pot turned to 50% scales both categories independently
        buzzer.set_master_volume(50);
        assert_eq!(buzzer.effective_beep_volume(), 40);
        assert_eq!(buzzer.effective_vario_volume(), 15);

        // Vario switches hw_volume to vario level; foreground click preempts at beep level
        buzzer.set_vario(1600, 100, 100);
        buzzer.tick(10);
        assert_eq!(buzzer.hw_volume, 15);

        buzzer.click();
        assert_eq!(buzzer.hw_volume, 40);

        // Once foreground click finishes, next vario tick restores vario hw_volume
        buzzer.tick(20);
        buzzer.tick(10);
        assert_eq!(buzzer.hw_volume, 15);

        // Muting master pot silences both
        buzzer.set_master_volume(0);
        assert_eq!(buzzer.effective_beep_volume(), 0);
        assert_eq!(buzzer.effective_vario_volume(), 0);
        assert_eq!(buzzer.hw_volume, 0);
    }
}
