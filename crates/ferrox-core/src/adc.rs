//! Platform-agnostic analog-to-digital conversion interface.

use crate::hal::{AdcDriver, MAX_ADC_CHANNELS};

pub const NUM_STD_CHANNELS: usize = 11;
pub const NUM_CHANNELS: usize = MAX_ADC_CHANNELS;

pub const ADC_MIN: u16 = 0;
pub const ADC_CENTER: u16 = 2048;
pub const ADC_MAX: u16 = 4095;

static mut ADC_DRIVER: Option<&'static mut dyn AdcDriver> = None;

#[cfg(test)]
static mut TEST_SNAPSHOT: [u16; NUM_CHANNELS] = [ADC_CENTER; NUM_CHANNELS];

/// Register platform-specific ADC scanner driver.
pub fn register_adc_driver(driver: &'static mut dyn AdcDriver) {
    unsafe { ADC_DRIVER = Some(driver) };
}

/// Initialize ADC peripheral and autonomous DMA scanning.
pub fn init(ext_adc: bool) {
    if let Some(ref mut d) = unsafe { ADC_DRIVER.as_mut() } {
        d.init(ext_adc);
    }
}

/// Wait for at least one complete conversion cycle.
pub fn wait_first_conversion() {
    if let Some(ref mut d) = unsafe { ADC_DRIVER.as_mut() } {
        d.wait_first_conversion();
    }
}

/// Read latest raw ADC channel values.
pub fn read_raw() -> [u16; NUM_CHANNELS] {
    #[cfg(test)]
    unsafe {
        TEST_SNAPSHOT
    }
    #[cfg(not(test))]
    if let Some(ref mut d) = unsafe { ADC_DRIVER.as_mut() } {
        d.read_raw()
    } else {
        [ADC_CENTER; NUM_CHANNELS]
    }
}

#[cfg(test)]
pub fn set_test_adc_snapshot(snapshot: [u16; NUM_CHANNELS]) {
    unsafe {
        TEST_SNAPSHOT = snapshot;
    }
}

#[inline(always)]
pub fn set_ext_adc_enabled(enabled: bool) {
    init(enabled);
}

#[inline(always)]
pub fn is_ext_adc_enabled() -> bool {
    false
}

/// Trimmed mean of 4 consecutive 12-bit ADC samples: discards the minimum and maximum
/// sample and averages the middle two. Rejects single-sample RF/EMI/mux spikes without
/// adding lag to real stick movement.
#[inline(always)]
pub fn trimmed_mean_4(samples: [u16; 4]) -> u16 {
    let s0 = samples[0].min(ADC_MAX) as u32;
    let s1 = samples[1].min(ADC_MAX) as u32;
    let s2 = samples[2].min(ADC_MAX) as u32;
    let s3 = samples[3].min(ADC_MAX) as u32;
    let min_v = s0.min(s1).min(s2).min(s3);
    let max_v = s0.max(s1).max(s2).max(s3);
    ((s0 + s1 + s2 + s3 - min_v - max_v) >> 1) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_trimmed_mean_4_rejects_spikes_and_averages_middle() {
        // Clean steady readings
        assert_eq!(trimmed_mean_4([2048, 2048, 2048, 2048]), 2048);
        assert_eq!(trimmed_mean_4([2046, 2048, 2050, 2052]), 2049);

        // Single high or low EMI spike completely rejected
        assert_eq!(trimmed_mean_4([2048, 4095, 2048, 2048]), 2048);
        assert_eq!(trimmed_mean_4([2048, 0, 2048, 2048]), 2048);

        // Simultaneous high and low outliers both rejected
        assert_eq!(trimmed_mean_4([0, 2040, 2056, 4095]), 2048);

        // Rail extremes and clamping
        assert_eq!(trimmed_mean_4([0, 0, 0, 0]), 0);
        assert_eq!(trimmed_mean_4([4095, 4095, 4095, 4095]), 4095);
        assert_eq!(trimmed_mean_4([5000, 4095, 4095, 4095]), 4095);
    }
}
