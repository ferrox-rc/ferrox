//! Physical switch conditions, arming/feature switch helpers, timer triggers,
//! and delayed/pulsed Logical Switches (`L1..L8`).

use super::fx::{pct_to_q10, stick_1000_to_q10};
use super::sources::evaluate_source_q10;
use super::NUM_CHANNELS;
use crate::input::{SwitchPos, Switches};
use crate::storage::{LogicalSwitch, ModelConfig, NUM_LOGICAL_SWITCHES};

/// Check if a physical or logical switch satisfies a mixer activation condition (`0..=44`).
pub fn is_switch_active(condition: u8, switches: &Switches) -> bool {
    match condition {
        0 => true,
        1 => switches.sa == SwitchPos::Up,
        2 => switches.sa == SwitchPos::Down,
        3 => switches.sb == SwitchPos::Up,
        4 => switches.sb == SwitchPos::Mid,
        5 => switches.sb == SwitchPos::Down,
        6 => switches.sc == SwitchPos::Up,
        7 => switches.sc == SwitchPos::Mid,
        8 => switches.sc == SwitchPos::Down,
        9 => switches.sd == SwitchPos::Up,
        10 => switches.sd == SwitchPos::Down,
        11 => switches.se == SwitchPos::Up,
        12 => switches.se == SwitchPos::Down,
        13 => switches.sf == SwitchPos::Up,
        14 => switches.sf == SwitchPos::Down,
        15 => switches.sg == SwitchPos::Up,
        16 => switches.sg == SwitchPos::Down,
        17 => switches.sh == SwitchPos::Up,
        18 => switches.sh == SwitchPos::Down,
        19 => switches.swi == SwitchPos::Up,
        20 => switches.swi == SwitchPos::Down,
        21 => switches.swj == SwitchPos::Up,
        22 => switches.swj == SwitchPos::Down,
        23 => switches.swk == SwitchPos::Up,
        24 => switches.swk == SwitchPos::Down,
        25 => switches.swl == SwitchPos::Up,
        26 => switches.swl == SwitchPos::Down,
        27 => switches.swm == SwitchPos::Up,
        28 => switches.swm == SwitchPos::Down,
        29..=36 => (switches.logical & (1 << (condition - 29))) != 0,
        37..=44 => (switches.logical & (1 << (condition - 37))) == 0,
        45..=50 => (switches.func_sw_mask & (1 << (condition - 45))) != 0,
        _ => true,
    }
}

/// Evaluate arm switch condition with bounds validation.
/// Returns false if `arm_switch` is 0 (unassigned) or out of range.
#[inline]
pub fn eval_arm_switch(arm_switch: u8, switches: &Switches) -> bool {
    if arm_switch > 0 && arm_switch <= 50 {
        is_switch_active(arm_switch, switches)
    } else {
        false
    }
}

/// Evaluate a 3-mode feature switch setting (`0 = Off`, `1 = On / Armed`, `2..=max+1 = Switch (sw - 1)`).
#[inline]
pub fn eval_feature_switch(
    sw_mode: u8,
    on_when_one: bool,
    max_mix_switch: u8,
    switches: &Switches,
) -> bool {
    match sw_mode {
        0 => false,
        1 => on_when_one,
        sw if sw <= (max_mix_switch + 1) || (30..=51).contains(&sw) => {
            eval_arm_switch(sw - 1, switches)
        }
        _ => false,
    }
}

/// Determine whether High Rates (true) or Low Rates (false) are active for legacy D/R switch IDs (`0..=6`)
/// or full switch condition IDs (`0..=44`).
#[inline]
pub fn is_dr_high(dr_switch: u8, switches: &Switches) -> bool {
    match dr_switch {
        0 => true,
        1 => switches.sa == SwitchPos::Up,
        2 => switches.sb == SwitchPos::Up,
        3 => switches.sc == SwitchPos::Up,
        4 => switches.sd == SwitchPos::Up,
        5 => switches.se == SwitchPos::Up,
        6 => switches.sf == SwitchPos::Up,
        _ => true,
    }
}

/// Evaluate whether a flight timer trigger condition is satisfied.
pub fn is_timer_active(
    timer_source: u8,
    throttle: i16,
    latched: &mut bool,
    switches: &Switches,
    is_armed: bool,
) -> bool {
    if !is_armed {
        return false;
    }
    match timer_source {
        0 => false,
        1 => throttle > -900,
        2 => {
            if throttle > -900 {
                *latched = true;
            }
            *latched
        }
        3 => true,
        sw if (4..=17).contains(&sw) => is_switch_active(sw - 3, switches),
        _ => false,
    }
}

/// Evaluate the raw boolean condition of a single `LogicalSwitch` (`L1..L8`) in Q10.
pub fn evaluate_logical_switch_raw_q10(
    ls: &LogicalSwitch,
    sticks_q10: &[i32; 5],
    pots_q10: &[i32],
    switches: &Switches,
    channels: &[i32; NUM_CHANNELS],
    gvars: &[i16; 5],
    mixer_outs: &[i32; 12],
) -> bool {
    if ls.func == 0 {
        return false;
    }

    if ls.and_sw > 0 && !is_switch_active(ls.and_sw, switches) {
        return false;
    }

    match ls.func {
        1..=4 => {
            let a = evaluate_source_q10(
                ls.v1, sticks_q10, pots_q10, switches, channels, gvars, mixer_outs,
            );
            let x = pct_to_q10(ls.v2 as i32);
            match ls.func {
                1 => a > x,
                2 => a < x,
                3 => a.abs() > x,
                4 => a.abs() < x,
                _ => false,
            }
        }
        5..=7 => {
            let s1 = ls.v1 > 0 && is_switch_active(ls.v1, switches);
            let s2 = ls.v2 > 0 && is_switch_active(ls.v2 as u8, switches);
            match ls.func {
                5 => s1 && s2,
                6 => s1 || s2,
                7 => s1 != s2,
                _ => false,
            }
        }
        8..=10 => {
            let a = evaluate_source_q10(
                ls.v1, sticks_q10, pots_q10, switches, channels, gvars, mixer_outs,
            );
            let b = evaluate_source_q10(
                ls.v2.max(0) as u8,
                sticks_q10,
                pots_q10,
                switches,
                channels,
                gvars,
                mixer_outs,
            );
            match ls.func {
                8 => (a - b).abs() <= 21, // ±2% tolerance in Q10
                9 => a > b,
                10 => a < b,
                _ => false,
            }
        }
        _ => false,
    }
}

/// Real-time state bank for `L1..L8` Delay, Duration, Sticky, and Edge timers.
#[derive(Copy, Clone, Debug, Default)]
pub struct LogicalSwitchBank {
    delay_ms: [u16; NUM_LOGICAL_SWITCHES],
    duration_ms: [u16; NUM_LOGICAL_SWITCHES],
    edge_ms: [u16; NUM_LOGICAL_SWITCHES],
    prev_raw: u8,
    prev_v1: u8,
    prev_v2: u8,
    sticky_state: u8,
    edge_fired: u8,
    active_mask: u8,
}

impl LogicalSwitchBank {
    pub const fn new() -> Self {
        Self {
            delay_ms: [0; NUM_LOGICAL_SWITCHES],
            duration_ms: [0; NUM_LOGICAL_SWITCHES],
            edge_ms: [0; NUM_LOGICAL_SWITCHES],
            prev_raw: 0,
            prev_v1: 0,
            prev_v2: 0,
            sticky_state: 0,
            edge_fired: 0,
            active_mask: 0,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Evaluate all 8 logical switches sequentially (`L1` -> `L8`) and advance timers.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        dt_ms: u16,
        cond_sticks: &[i16; 4],
        pots: &[i16],
        switches: &mut Switches,
        channels: &[i32; NUM_CHANNELS],
        model: &ModelConfig,
    ) -> u8 {
        let sticks_q10 = [
            stick_1000_to_q10(cond_sticks[0]),
            stick_1000_to_q10(cond_sticks[1]),
            stick_1000_to_q10(cond_sticks[2]),
            stick_1000_to_q10(cond_sticks[3]),
            stick_1000_to_q10(cond_sticks[2]),
        ];
        let mut pots_q10 = [0i32; 8];
        for (dst, &src) in pots_q10.iter_mut().zip(pots.iter()) {
            *dst = stick_1000_to_q10(src);
        }
        let zero_mix_outs = [0i32; 12];

        switches.logical = self.active_mask;
        for (i, ls) in model.logical_switches.iter().enumerate() {
            let bit = 1u8 << i;

            let out = if ls.func == 11 {
                // STKY (Sticky / Toggle Latch):
                // v1 rising edge sets (or toggles if v2 == 0 or v2 == v1); v2 rising edge resets.
                let v1_now = ls.v1 > 0 && is_switch_active(ls.v1, switches);
                let v2_sw = ls.v2.max(0) as u8;
                let v2_now = v2_sw > 0 && is_switch_active(v2_sw, switches);
                let v1_rise = v1_now && (self.prev_v1 & bit) == 0;
                let v2_rise = v2_now && (self.prev_v2 & bit) == 0;
                if v1_now {
                    self.prev_v1 |= bit;
                } else {
                    self.prev_v1 &= !bit;
                }
                if v2_now {
                    self.prev_v2 |= bit;
                } else {
                    self.prev_v2 &= !bit;
                }

                if v1_rise {
                    if v2_sw == 0 || v2_sw == ls.v1 {
                        self.sticky_state ^= bit;
                    } else {
                        self.sticky_state |= bit;
                    }
                } else if v2_rise && v2_sw != 0 && v2_sw != ls.v1 {
                    self.sticky_state &= !bit;
                }

                let and_ok = ls.and_sw == 0 || is_switch_active(ls.and_sw, switches);
                let raw = and_ok && (self.sticky_state & bit) != 0;
                let was_raw = (self.prev_raw & bit) != 0;
                if raw {
                    self.prev_raw |= bit;
                } else {
                    self.prev_raw &= !bit;
                }
                self.advance_delay_duration(i, dt_ms, raw, was_raw, ls.delay_tenths, ls.duration_tenths)
            } else if ls.func == 12 {
                // EDGE (Short-press / Long-press window):
                // v1 = trigger switch, v2 = t1 min hold (0.1s), delay_tenths = t2 window (0 = fire on hold >= t1; >0 = fire on release if t1 <= hold <= t1+t2)
                let and_ok = ls.and_sw == 0 || is_switch_active(ls.and_sw, switches);
                let v1_now = and_ok && ls.v1 > 0 && is_switch_active(ls.v1, switches);
                let v1_prev = (self.prev_v1 & bit) != 0;
                if v1_now {
                    self.prev_v1 |= bit;
                } else {
                    self.prev_v1 &= !bit;
                }

                let t1_ms = (ls.v2.max(0) as u16) * 100;
                let t2_ms = (ls.delay_tenths as u16) * 100;
                let mut fired = false;

                if v1_now {
                    self.edge_ms[i] = self.edge_ms[i].saturating_add(dt_ms);
                    if t2_ms == 0 && self.edge_ms[i] >= t1_ms && (self.edge_fired & bit) == 0 {
                        self.edge_fired |= bit;
                        fired = true;
                    }
                } else {
                    if v1_prev && t2_ms > 0 {
                        let held = self.edge_ms[i];
                        if held >= t1_ms && held <= t1_ms.saturating_add(t2_ms) {
                            fired = true;
                        }
                    }
                    self.edge_ms[i] = 0;
                    self.edge_fired &= !bit;
                }

                let dur_target_ms = if ls.duration_tenths == 0 {
                    200
                } else {
                    (ls.duration_tenths as u16) * 100
                };
                if fired {
                    self.duration_ms[i] = dur_target_ms;
                    true
                } else if self.duration_ms[i] > 0 {
                    self.duration_ms[i] = self.duration_ms[i].saturating_sub(dt_ms);
                    self.duration_ms[i] > 0
                } else {
                    false
                }
            } else {
                let raw = evaluate_logical_switch_raw_q10(
                    ls,
                    &sticks_q10,
                    &pots_q10[..pots.len().min(8)],
                    switches,
                    channels,
                    &model.gvars,
                    &zero_mix_outs,
                );
                let was_raw = (self.prev_raw & bit) != 0;
                if raw {
                    self.prev_raw |= bit;
                } else {
                    self.prev_raw &= !bit;
                }
                self.advance_delay_duration(i, dt_ms, raw, was_raw, ls.delay_tenths, ls.duration_tenths)
            };

            if out {
                self.active_mask |= bit;
                switches.logical |= bit;
            } else {
                self.active_mask &= !bit;
                switches.logical &= !bit;
            }
        }
        self.active_mask
    }

    fn advance_delay_duration(
        &mut self,
        i: usize,
        dt_ms: u16,
        raw: bool,
        was_raw: bool,
        delay_tenths: u8,
        duration_tenths: u8,
    ) -> bool {
        let delay_target_ms = (delay_tenths as u16) * 100;
        let dur_target_ms = (duration_tenths as u16) * 100;

        let triggered = if !raw {
            self.delay_ms[i] = 0;
            false
        } else if delay_target_ms == 0 {
            !was_raw || dur_target_ms == 0
        } else if self.delay_ms[i] < delay_target_ms {
            self.delay_ms[i] = self.delay_ms[i].saturating_add(dt_ms);
            self.delay_ms[i] >= delay_target_ms
        } else {
            dur_target_ms == 0
        };

        if dur_target_ms > 0 {
            if triggered {
                self.duration_ms[i] = dur_target_ms;
                true
            } else if self.duration_ms[i] > 0 {
                self.duration_ms[i] = self.duration_ms[i].saturating_sub(dt_ms);
                self.duration_ms[i] > 0
            } else {
                false
            }
        } else {
            raw && self.delay_ms[i] >= delay_target_ms
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{SwitchPos, Switches};

    #[test]
    fn test_sticky_toggle_and_set_reset() {
        let mut bank = LogicalSwitchBank::new();
        let mut model = ModelConfig::default_for_index(0);
        let mut switches = Switches::default();
        let channels = [0i32; NUM_CHANNELS];

        // L1: STKY toggle on SA^ (v1=1, v2=0 -> toggle)
        model.logical_switches[0] = LogicalSwitch {
            func: 11,
            v1: 1, // SA^
            v2: 0, // TOGL
            and_sw: 0,
            delay_tenths: 0,
            duration_tenths: 0,
        };
        // L2: STKY set=SA^ (1), reset=SB^ (3)
        model.logical_switches[1] = LogicalSwitch {
            func: 11,
            v1: 1, // SA^
            v2: 3, // SB^
            and_sw: 0,
            delay_tenths: 0,
            duration_tenths: 0,
        };

        // Start with SA down, SB down -> both off
        switches.sa = SwitchPos::Down;
        switches.sb = SwitchPos::Down;
        let m = bank.update(20, &[0; 4], &[], &mut switches, &channels, &model);
        assert_eq!(m & 0b11, 0b00);

        // Rising edge on SA^ -> L1 toggles ON, L2 sets ON
        switches.sa = SwitchPos::Up;
        let m = bank.update(20, &[0; 4], &[], &mut switches, &channels, &model);
        assert_eq!(m & 0b11, 0b11);

        // Release SA -> both stay latched ON
        switches.sa = SwitchPos::Down;
        let m = bank.update(20, &[0; 4], &[], &mut switches, &channels, &model);
        assert_eq!(m & 0b11, 0b11);

        // Second press on SA^ -> L1 toggles OFF, L2 stays ON
        switches.sa = SwitchPos::Up;
        let m = bank.update(20, &[0; 4], &[], &mut switches, &channels, &model);
        assert_eq!(m & 0b11, 0b10);

        // Press SB^ -> L2 resets OFF
        switches.sa = SwitchPos::Down;
        switches.sb = SwitchPos::Up;
        let m = bank.update(20, &[0; 4], &[], &mut switches, &channels, &model);
        assert_eq!(m & 0b11, 0b00);
    }

    #[test]
    fn test_edge_short_press_and_long_press_chained_to_sticky() {
        let mut bank = LogicalSwitchBank::new();
        let mut model = ModelConfig::default_for_index(0);
        let mut switches = Switches::default();
        let channels = [0i32; NUM_CHANNELS];

        // L1: EDGE short press on SA^ (t1=0.0s, t2=0.5s window, default 0.2s pulse)
        model.logical_switches[0] = LogicalSwitch {
            func: 12,
            v1: 1, // SA^
            v2: 0, // Min 0.0s
            and_sw: 0,
            delay_tenths: 5, // Max 0.5s (fires on release if held <= 500ms)
            duration_tenths: 0,
        };
        // L2: EDGE long press on SA^ (t1=0.6s, t2=0 -> fires while held at 600ms)
        model.logical_switches[1] = LogicalSwitch {
            func: 12,
            v1: 1, // SA^
            v2: 6, // Min 0.6s
            and_sw: 0,
            delay_tenths: 0, // HOLD mode
            duration_tenths: 0,
        };
        // L3: STKY toggled by L2 (cond 30 = L2)
        model.logical_switches[2] = LogicalSwitch {
            func: 11,
            v1: 30, // L2
            v2: 0,  // TOGL
            and_sw: 0,
            delay_tenths: 0,
            duration_tenths: 0,
        };

        // Short press: hold SA^ for 300ms then release
        switches.sa = SwitchPos::Up;
        bank.update(300, &[0; 4], &[], &mut switches, &channels, &model);
        assert_eq!(switches.logical & 0b111, 0b000);

        switches.sa = SwitchPos::Down;
        bank.update(20, &[0; 4], &[], &mut switches, &channels, &model);
        assert_eq!(switches.logical & 0b111, 0b001); // L1 pulsed, L2/L3 did not fire

        // Wait for L1 pulse to expire
        bank.update(250, &[0; 4], &[], &mut switches, &channels, &model);
        assert_eq!(switches.logical & 0b111, 0b000);

        // Long press: hold SA^ for 600ms -> L2 fires immediately and toggles L3 ON!
        switches.sa = SwitchPos::Up;
        bank.update(600, &[0; 4], &[], &mut switches, &channels, &model);
        assert_eq!(switches.logical & 0b111, 0b110); // L2 pulsed, L3 latched ON

        // Release after long press -> L1 must NOT fire (held > 500ms), L3 stays latched ON
        switches.sa = SwitchPos::Down;
        bank.update(250, &[0; 4], &[], &mut switches, &channels, &model);
        assert_eq!(switches.logical & 0b111, 0b100); // Only L3 latched ON
    }
}
