//! STM32F407 12-bit DAC1 (`PA4`) Tone Buzzer using `TIM5_TRGO` + `DMA1_Stream5`.
//!
//! On STM32F407 radios (TX12v2, RadioMaster Pocket, Zorro), `PA4` is connected to the
//! audio power amplifier input and lacks any hardware timer alternate function.
//! This driver outputs clean hardware-timed acoustic tones and melodies by triggering
//! circular DMA transfers of a 32-sample sine table from `DMA1_Stream5` to `DAC_DHR12R1`
//! using `TIM5` TRGO update events. It coordinates seamlessly with the streaming PCM
//! voice driver in [`crate::audio`], muting `PE12` (`AUDIO_MUTE`) when silent to prevent hiss.

use ferrox_core::hal::ToneOutput;
use stm32f4::stm32f407 as pac;

const SINE_SAMPLES: usize = 32;
const DAC_MIDPOINT: i32 = 2048;

/// Normalized 32-point signed sine wave (peak amplitude ±1500 out of 2048).
const BASE_SINE_OFFSETS: [i16; SINE_SAMPLES] = [
    0, 293, 574, 833, 1061, 1247, 1386, 1471, 1500, 1471, 1386, 1247, 1061, 833, 574, 293,
    0, -293, -574, -833, -1061, -1247, -1386, -1471, -1500, -1471, -1386, -1247, -1061, -833,
    -574, -293,
];

/// Perceptual peak-amplitude table for 0%, 10%, ..., 100% (~3–4 dB/step, 50% default ≈ −12.6 dB).
const VOLUME_PEAK_AMP: [i32; 11] = [0, 45, 85, 145, 230, 350, 510, 710, 950, 1220, 1500];

/// Active DMA sine table centered at 2048, initialized to the 50% default amplitude (±350).
#[repr(align(4))]
struct SineLut([u16; SINE_SAMPLES]);

static mut SCALED_SINE_LUT: SineLut = SineLut([
    2048, 2116, 2182, 2242, 2296, 2339, 2371, 2391, 2398, 2391, 2371, 2339, 2296, 2242, 2182,
    2116, 2048, 1980, 1914, 1854, 1800, 1757, 1725, 1705, 1698, 1705, 1725, 1757, 1800, 1854,
    1914, 1980,
]);

pub struct DacToneBuzzer {
    is_playing: bool,
    volume_pct: u8,
}

impl DacToneBuzzer {
    pub const fn new() -> Self {
        Self {
            is_playing: false,
            volume_pct: 50,
        }
    }

    fn apply_volume_lut(volume_pct: u8) {
        let pct = volume_pct.min(100);
        let step = ((pct as usize) + 5) / 10;
        let peak = VOLUME_PEAK_AMP[step.min(10)];
        for (i, &base) in BASE_SINE_OFFSETS.iter().enumerate() {
            let scaled = (base as i32 * peak) / 1500;
            let sample = (DAC_MIDPOINT + scaled).clamp(0, 4095) as u16;
            unsafe {
                // Volatile 16-bit half-word store (STRH) is safe while DMA1_Stream5 reads the LUT.
                core::ptr::write_volatile(&mut SCALED_SINE_LUT.0[i], sample);
            }
        }
    }
}

impl Default for DacToneBuzzer {
    fn default() -> Self {
        Self::new()
    }
}

impl ToneOutput for DacToneBuzzer {
    fn init(&mut self) {
        unsafe {
            crate::audio::init_dac1_hw();
        }
    }

    fn on(&mut self, freq_hz: u16) {
        if crate::audio::is_active() {
            self.is_playing = false;
            return;
        }
        if freq_hz < 100 || self.volume_pct == 0 {
            self.off();
            return;
        }

        let tim5 = unsafe { &*pac::TIM5::ptr() };

        // APB1 timer clock for TIM5 (`TIM_APB1_HZ`: 60 MHz F205 / 84 MHz F407).
        // With 32 samples per wave cycle, sample frequency is freq_hz * 32.
        let target_rate = (freq_hz as u32).saturating_mul(SINE_SAMPLES as u32);
        let arr = (crate::chip::TIM_APB1_HZ / target_rate).saturating_sub(1).max(1);

        unsafe {
            if self.is_playing {
                tim5.arr().write(|w| w.bits(arr));
                if tim5.cnt().read().bits() > arr {
                    tim5.cnt().write(|w| w.bits(0));
                }
                return;
            }

            tim5.cr1().write(|w| w.bits(0));
            let lut_ptr = core::ptr::addr_of!(SCALED_SINE_LUT.0) as u32;
            crate::audio::start_dac1_circular_dma(lut_ptr, SINE_SAMPLES as u32, 0b011); // TSEL1 = 011 (TIM5_TRGO)

            // Configure TIM5: PSC = 0, ARR = arr, MMS = 0b010 (Update -> TRGO), CEN = 1
            tim5.psc().write(|w| w.bits(0));
            tim5.arr().write(|w| w.bits(arr));
            tim5.cr2().write(|w| w.bits(0b010 << 4)); // MMS = Update
            tim5.egr().write(|w| w.bits(1));
            tim5.cr1().write(|w| w.bits(1)); // CEN

            crate::audio::unmute_amp();
        }

        self.is_playing = true;
    }

    fn off(&mut self) {
        if crate::audio::is_active() {
            self.is_playing = false;
            return;
        }

        let tim5 = unsafe { &*pac::TIM5::ptr() };

        unsafe {
            tim5.cr1().write(|w| w.bits(0));
            crate::audio::stop_dac1_dma_keep_amp_warm();
        }

        self.is_playing = false;
    }

    fn set_volume(&mut self, volume_pct: u8) {
        self.volume_pct = volume_pct.min(100);
        Self::apply_volume_lut(self.volume_pct);
        if self.volume_pct == 0 && self.is_playing {
            self.off();
        }
    }

    fn tick(&mut self, elapsed_ms: u16) {
        unsafe {
            crate::audio::tick_amp_power(elapsed_ms, self.is_playing);
        }
    }

    fn is_warming_up(&self) -> bool {
        crate::audio::is_amp_warming_up()
    }
}
