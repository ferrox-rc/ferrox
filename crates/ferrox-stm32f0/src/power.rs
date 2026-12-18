//! Electronic power management subsystem for FlySky FS-i6S on STM32F072.
//!
//! Pin mapping:
//! - PB15: Hardware power latch (Push-Pull, High = Latch Power ON)
//! - PB14: Dual power button sense line (Input with Pull-Up, Active LOW)
//! - PD10, PD11: Power button blue illumination LEDs (Push-Pull, High = ON)

use ferrox_core::hal::PowerDriver;
use stm32f0xx_hal::pac;

pub struct Stm32f0PowerDriver;

impl Stm32f0PowerDriver {
    pub const fn new() -> Self {
        Self
    }
}

impl Default for Stm32f0PowerDriver {
    fn default() -> Self {
        Self::new()
    }
}

impl PowerDriver for Stm32f0PowerDriver {
    fn init(&mut self) {
        unsafe {
            let rcc = &*pac::RCC::ptr();
            let gpiob = &*pac::GPIOB::ptr();
            let gpiod = &*pac::GPIOD::ptr();

            // Enable GPIOB (bit 18) and GPIOD (bit 20) in RCC_AHBENR
            rcc.ahbenr
                .modify(|r, w| w.bits(r.bits() | (1 << 18) | (1 << 20)));

            // Configure PB15 as push-pull output (MODER bits 31:30 = 01)
            gpiob.moder.modify(|r, w| {
                let val = r.bits();
                w.bits((val & !(3 << 30)) | (1 << 30))
            });

            // Latch power ON immediately by driving PB15 HIGH
            gpiob.bsrr.write(|w| w.bits(1 << 15));

            // Configure PB14 as input (MODER bits 29:28 = 00) with pull-up (PUPDR bits 29:28 = 01)
            gpiob.moder.modify(|r, w| w.bits(r.bits() & !(3 << 28)));
            gpiob.pupdr.modify(|r, w| {
                let val = r.bits();
                w.bits((val & !(3 << 28)) | (1 << 28))
            });

            // Configure PD10 and PD11 as push-pull outputs
            gpiod.moder.modify(|r, w| {
                let val = r.bits();
                w.bits((val & !(0x0F << 20)) | (0x05 << 20))
            });

            // Turn on power button blue LEDs
            gpiod.bsrr.write(|w| w.bits((1 << 10) | (1 << 11)));
        }
    }

    fn latch_on(&mut self) {
        unsafe {
            let rcc = &*pac::RCC::ptr();
            let gpiob = &*pac::GPIOB::ptr();

            rcc.ahbenr.modify(|r, w| w.bits(r.bits() | (1 << 18)));
            gpiob.moder.modify(|r, w| {
                let val = r.bits();
                w.bits((val & !(3 << 30)) | (1 << 30))
            });
            gpiob.bsrr.write(|w| w.bits(1 << 15));
        }
    }

    fn latch_off(&mut self) {
        unsafe {
            cortex_m::interrupt::disable();

            let rcc = &*pac::RCC::ptr();
            let gpiob = &*pac::GPIOB::ptr();
            let gpioc = &*pac::GPIOC::ptr();
            let gpiod = &*pac::GPIOD::ptr();
            let gpiof = &*pac::GPIOF::ptr();

            // Enable GPIOB/C/D/F clocks + dummy read-back per ES0260
            rcc.ahbenr.modify(|r, w| {
                w.bits(r.bits() | (1 << 18) | (1 << 19) | (1 << 20) | (1 << 22))
            });
            let _ = rcc.ahbenr.read().bits();

            // Turn off power-button LEDs (PD10/PD11) and LCD backlight (PC9/PF3)
            gpiod.bsrr.write(|w| w.bits(((1 << 10) | (1 << 11)) << 16));
            gpioc
                .moder
                .modify(|r, w| w.bits((r.bits() & !(3 << 18)) | (1 << 18)));
            gpioc.bsrr.write(|w| w.bits(1 << (9 + 16)));
            gpiof
                .moder
                .modify(|r, w| w.bits((r.bits() & !(3 << 6)) | (1 << 6)));
            gpiof.bsrr.write(|w| w.bits(1 << (3 + 16)));

            // Detach USB D+ pull-up cleanly if USB peripheral is clocked
            if (rcc.apb1enr.read().bits() & (1 << 23)) != 0 {
                let usb = &*pac::USB::ptr();
                usb.bcdr.write(|w| w.bits(0));
            }

            // Release hardware battery power latch (PB15 LOW).
            // On battery power this immediately cuts power to the MCU.
            gpiob.bsrr.write(|w| w.bits(1 << 31));

            // If USB 5V keeps the MCU alive (Turnigy Evolution charging while OFF):
            // drop to 125 kHz HSI so the LiPo charger reaches 4.20 V cleanly, feed IWDG
            // so the watchdog never reboots the radio back ON, and wake on a fresh
            // ~250 ms hold of PB14 after release.
            rcc.cr.modify(|_, w| w.hsion().set_bit());
            let mut t = 100_000u32;
            while rcc.cr.read().hsirdy().bit_is_clear() && t > 0 {
                t -= 1;
            }
            rcc.cfgr.modify(|r, w| w.bits(r.bits() & !0x03));
            t = 100_000;
            while (rcc.cfgr.read().bits() & 0x0C) != 0 && t > 0 {
                t -= 1;
            }
            rcc.cr
                .modify(|_, w| w.pllon().clear_bit().hseon().clear_bit());
            #[cfg(not(feature = "apm32"))]
            rcc.cr2.modify(|_, w| w.hsi48on().clear_bit());

            // HPRE = /64 (125 kHz)
            rcc.cfgr
                .modify(|r, w| w.bits((r.bits() & !0xF0) | (0b1100 << 4)));

            let mut released = false;
            let mut hold_ticks = 0u8;
            loop {
                crate::watchdog::feed();
                cortex_m::asm::delay(1_250); // ~10 ms @ 125 kHz
                let pressed = (gpiob.idr.read().bits() & (1 << 14)) == 0;
                if !released {
                    if !pressed {
                        released = true;
                    }
                } else if pressed {
                    hold_ticks = hold_ticks.saturating_add(1);
                    if hold_ticks >= 25 {
                        cortex_m::peripheral::SCB::sys_reset();
                    }
                } else {
                    hold_ticks = 0;
                }
            }
        }
    }

    fn is_power_key_pressed(&mut self) -> bool {
        unsafe {
            let gpiob = &*pac::GPIOB::ptr();
            (gpiob.idr.read().bits() & (1 << 14)) == 0
        }
    }

    fn set_leds(&mut self, on: bool) {
        unsafe {
            let gpiod = &*pac::GPIOD::ptr();
            if on {
                gpiod.bsrr.write(|w| w.bits((1 << 10) | (1 << 11)));
            } else {
                gpiod.bsrr.write(|w| w.bits(((1 << 10) | (1 << 11)) << 16));
            }
        }
    }
}
