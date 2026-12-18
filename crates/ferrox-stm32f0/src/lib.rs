//! Shared hardware peripheral drivers for STM32F072 / APM32F072 targets.
//!
//! Provides hardware-level implementations of ferrox HAL traits:
//! - TIM1 PWM Buzzer (`buzzer`)
//! - ST7567 8080 8-bit parallel display controller & TIM3 backlight (`display`)
//! - I2C1 / I2C2 EEPROM storage driver (`storage`)
//! - SysTick hardware monotonic timer & delay (`time`)
//! - Independent Watchdog (IWDG) (`watchdog`)
//! - System clock, reset flags, and DFU bootloader jump (`chip`)
//! - TIM15 PPM in/out trainer driver (`trainer`)
//! - SPI1 & TIM16 RF transceiver frontend (`rf`)
//! - USB 2.0 Full-Speed controller (`usb`)
//! - ADC1 & DMA1 scanner (`adc`)
//! - Key matrix & button drivers (`keys`)
//! - CRSF USART DMA serial ports (`uart`)
//! - Electronic power latch (`power`)
//! - FT6236 capacitive touch controller (`touch`)

#![no_std]
#![allow(static_mut_refs)]

pub mod adc;
pub mod buzzer;
pub mod chip;
pub mod display;
pub mod keys;
pub mod power;
pub mod rf;
pub mod storage;
pub mod time;
pub mod touch;
pub mod trainer;
pub mod uart;
pub mod usb;
pub mod watchdog;

pub use adc::Stm32f0AdcDriver;
pub use buzzer::Tim1Buzzer;
pub use chip::{
    check_and_clear_reset_flags, enter_dfu_bootloader, init_system_clock, Stm32f0SystemDriver,
};
pub use display::St7567ParallelBus;
pub use keys::{I6sKeyDriver, I6xKeyDriver};
pub use power::Stm32f0PowerDriver;
pub use rf::Stm32f0RfBus;
pub use storage::EepromI2cBus;
pub use touch::Stm32f0TouchDriver;
pub use trainer::Stm32f0TrainerDriver;
pub use uart::{I6sSerialPort, I6xSerialPort};
pub use usb::Stm32f0UsbDriver;
pub use watchdog::{feed as watchdog_feed, start as watchdog_start, WatchdogManager};

use core::sync::atomic::{AtomicBool, Ordering};

/// Create PlatformContext for FlySky FS-i6X.
///
/// # Panics
/// Panics if called more than once (would alias `&mut` singleton drivers).
pub fn create_i6x_context() -> ferrox_core::hal::PlatformContext {
    static INITIALIZED: AtomicBool = AtomicBool::new(false);
    cortex_m::interrupt::free(|_| {
        assert!(
            !INITIALIZED.load(Ordering::Relaxed),
            "create_i6x_context called more than once"
        );
        INITIALIZED.store(true, Ordering::Relaxed);
    });

    static mut SYSTEM_DRIVER: Stm32f0SystemDriver = Stm32f0SystemDriver;
    static mut BUZZER: Tim1Buzzer = Tim1Buzzer::new();
    static mut DISPLAY: St7567ParallelBus = St7567ParallelBus;
    static mut STORAGE: EepromI2cBus = EepromI2cBus;
    static mut TRAINER: Stm32f0TrainerDriver = Stm32f0TrainerDriver::new();
    static mut RF_BUS: Stm32f0RfBus = Stm32f0RfBus;
    static mut USB: Stm32f0UsbDriver = Stm32f0UsbDriver;
    static mut ADC: Stm32f0AdcDriver = Stm32f0AdcDriver::new(false);
    static mut KEYS: I6xKeyDriver = I6xKeyDriver::new();
    static mut UART: I6xSerialPort = I6xSerialPort::new();

    unsafe {
        ferrox_core::watchdog::register_watchdog(watchdog_start, watchdog_feed);
        ferrox_core::hal::PlatformContext {
            system: &mut SYSTEM_DRIVER,
            tone: &mut BUZZER,
            display: &mut DISPLAY,
            storage: &mut STORAGE,
            trainer: &mut TRAINER,
            rf_bus: &mut RF_BUS,
            usb: &mut USB,
            adc: &mut ADC,
            keys: &mut KEYS,
            serial: &mut UART,
            power: None,
            touch: None,
            watchdog: None,
            audio: None,
        }
    }
}

static IS_EVOLUTION: AtomicBool = AtomicBool::new(false);

/// Returns `true` when the unified `ferrox-i6s` firmware detected a Turnigy Evolution board.
pub fn is_evolution() -> bool {
    IS_EVOLUTION.load(Ordering::Relaxed)
}

/// Auto-detect Turnigy Evolution vs FlySky/Turnigy i6S before ADC/RF init.
///
/// Detection succeeds if either:
/// 1. `PE10` (`RF0`) is pulled low against the internal ~40 kOhm pull-up (OpenGround-modded boards), OR
/// 2. Both `PA7` (`VRB`) and `PB1` (`SD`) — which are populated low-impedance inputs on FS-i6S /
///    Turnigy i6S but unpopulated (NC / floating) on Turnigy Evolution — follow both internal
///    pull-up (`HIGH`) and pull-down (`LOW`).
fn detect_evolution() -> bool {
    macro_rules! pin_is_floating {
        ($port:expr, $pin:expr) => {{
            let shift: u32 = ($pin) * 2;
            let mask: u32 = 0b11u32 << shift;
            let bit: u32 = 1u32 << ($pin);

            // Digital input mode (MODER = 0b00)
            $port.moder.modify(|r, w| w.bits(r.bits() & !mask));

            // Pull-up (PUPDR = 0b01) -> reads HIGH if floating (64,000 cycles ~= 8 ms @ 8 MHz HSI
            // so 10..100 nF PCB ADC filter capacitors settle across the 40 kOhm internal pull-up).
            $port
                .pupdr
                .modify(|r, w| w.bits((r.bits() & !mask) | (0b01 << shift)));
            cortex_m::asm::delay(64_000);
            let high = ($port.idr.read().bits() & bit) != 0;

            // Pull-down (PUPDR = 0b10) -> reads LOW if floating
            $port
                .pupdr
                .modify(|r, w| w.bits((r.bits() & !mask) | (0b10 << shift)));
            cortex_m::asm::delay(64_000);
            let low = ($port.idr.read().bits() & bit) == 0;

            // Restore floating state before ADC init
            $port.pupdr.modify(|r, w| w.bits(r.bits() & !mask));
            high && low
        }};
    }

    unsafe {
        let rcc = &*stm32f0xx_hal::pac::RCC::ptr();
        let gpioa = &*stm32f0xx_hal::pac::GPIOA::ptr();
        let gpiob = &*stm32f0xx_hal::pac::GPIOB::ptr();
        let gpioe = &*stm32f0xx_hal::pac::GPIOE::ptr();

        // Enable GPIOA (bit 17), GPIOB (bit 18), GPIOE (bit 21) + dummy read-back per ES0260
        rcc.ahbenr
            .modify(|r, w| w.bits(r.bits() | (1 << 17) | (1 << 18) | (1 << 21)));
        let _ = rcc.ahbenr.read().bits();

        // Configure PB14 (dual power buttons, Active LOW) as input with pull-up BEFORE
        // latching PB15 HIGH. Do NOT clear RCC_CSR here so check_and_clear_reset_flags()
        // still observes warm-reset flags later in runtime::run().
        gpiob.moder.modify(|r, w| w.bits(r.bits() & !(0b11 << 28)));
        gpiob
            .pupdr
            .modify(|r, w| w.bits((r.bits() & !(0b11 << 28)) | (0b01 << 28)));

        let csr = rcc.csr.read();
        let was_warm_reset = csr.iwdgrstf().bit_is_set()
            || csr.wwdgrstf().bit_is_set()
            || csr.sftrstf().bit_is_set();

        if !was_warm_reset {
            // Sample PB14 over ~2 ms (5 x 400 us @ 8 MHz HSI) to tolerate switch bounce.
            let mut power_btn_seen = false;
            for _ in 0..5 {
                cortex_m::asm::delay(3_200);
                if (gpiob.idr.read().bits() & (1 << 14)) == 0 {
                    power_btn_seen = true;
                    break;
                }
            }

            if !power_btn_seen {
                // Cold boot with power buttons NOT pressed: USB 5V woke the MCU (e.g., Turnigy
                // Evolution plugged into a USB charger while OFF). Keep PB15 explicitly LOW and
                // divide HCLK by 64 (125 kHz HSI, < 1.5 mA) so the internal 1S LiPo charger can
                // reach full 4.20 V termination instead of stalling under TX/backlight load.
                gpiob.bsrr.write(|w| w.br15().set_bit());
                gpiob
                    .moder
                    .modify(|r, w| w.bits((r.bits() & !(0b11 << 30)) | (0b01 << 30)));
                rcc.cfgr
                    .modify(|r, w| w.bits((r.bits() & !0xF0) | (0b1100 << 4)));

                // Wait until the user holds the dual power buttons (~250 ms) to power ON.
                // If USB is unplugged during charging, power drops cleanly with PB15 LOW.
                let mut hold_ticks = 0u8;
                loop {
                    cortex_m::asm::delay(1_250); // ~10 ms @ 125 kHz
                    if (gpiob.idr.read().bits() & (1 << 14)) == 0 {
                        hold_ticks = hold_ticks.saturating_add(1);
                        if hold_ticks >= 25 {
                            break;
                        }
                    } else {
                        hold_ticks = 0;
                    }
                }

                // Restore HCLK = SYSCLK / 1 (8 MHz HSI) before continuing normal boot.
                rcc.cfgr.modify(|r, w| w.bits(r.bits() & !0xF0));
            }
        }

        // Latch PB15 soft-power HIGH immediately before the multi-ms probe so warm resets
        // and short button presses cannot drop board power while PA7/PB1 settle.
        gpiob.bsrr.write(|w| w.bs15().set_bit());
        gpiob
            .moder
            .modify(|r, w| w.bits((r.bits() & !(0b11 << 30)) | (0b01 << 30)));

        // 1. Check PE10 (RF0) hardware pulldown
        gpioe.moder.modify(|r, w| w.bits(r.bits() & !(0b11 << 20)));
        gpioe
            .pupdr
            .modify(|r, w| w.bits((r.bits() & !(0b11 << 20)) | (0b01 << 20)));
        cortex_m::asm::delay(8_000);
        let pe10_pulled_down = (gpioe.idr.read().bits() & (1 << 10)) == 0;
        gpioe.pupdr.modify(|r, w| w.bits(r.bits() & !(0b11 << 20)));

        if pe10_pulled_down {
            return true;
        }

        // 2. Check if both PA7 (VRB) and PB1 (SD) are unpopulated/floating
        let pa7_floating = pin_is_floating!(gpioa, 7);
        let pb1_floating = pin_is_floating!(gpiob, 1);

        pa7_floating && pb1_floating
    }
}

/// Create PlatformContext for FlySky FS-i6S, Turnigy i6S, and Turnigy Evolution.
///
/// Auto-detects Turnigy Evolution at boot via `PE10` pulldown or unpopulated
/// `PA7`/`PB1` floating-pin probe so a single `ferrox-i6s` firmware image
/// supports all three transmitters.
///
/// # Panics
/// Panics if called more than once (would alias `&mut` singleton drivers).
pub fn create_i6s_context() -> ferrox_core::hal::PlatformContext {
    static INITIALIZED: AtomicBool = AtomicBool::new(false);
    cortex_m::interrupt::free(|_| {
        assert!(
            !INITIALIZED.load(Ordering::Relaxed),
            "create_i6s_context called more than once"
        );
        INITIALIZED.store(true, Ordering::Relaxed);
    });

    let evolution = detect_evolution();
    IS_EVOLUTION.store(evolution, Ordering::Relaxed);
    ferrox_core::board::set_evolution_variant(evolution);

    static mut SYSTEM_DRIVER: Stm32f0SystemDriver = Stm32f0SystemDriver;
    static mut BUZZER: Tim1Buzzer = Tim1Buzzer::new();
    static mut DISPLAY: St7567ParallelBus = St7567ParallelBus;
    static mut STORAGE: EepromI2cBus = EepromI2cBus;
    static mut TRAINER: Stm32f0TrainerDriver = Stm32f0TrainerDriver::new();
    static mut RF_BUS: Stm32f0RfBus = Stm32f0RfBus;
    static mut USB: Stm32f0UsbDriver = Stm32f0UsbDriver;
    static mut ADC: Stm32f0AdcDriver = Stm32f0AdcDriver::new(true);
    static mut KEYS: I6sKeyDriver = I6sKeyDriver::new();
    static mut UART: I6sSerialPort = I6sSerialPort::new();
    static mut POWER: Stm32f0PowerDriver = Stm32f0PowerDriver;
    static mut TOUCH: Stm32f0TouchDriver = Stm32f0TouchDriver;

    unsafe {
        ADC.set_evolution(evolution);
        ferrox_core::watchdog::register_watchdog(watchdog_start, watchdog_feed);
        ferrox_core::hal::PlatformContext {
            system: &mut SYSTEM_DRIVER,
            tone: &mut BUZZER,
            display: &mut DISPLAY,
            storage: &mut STORAGE,
            trainer: &mut TRAINER,
            rf_bus: &mut RF_BUS,
            usb: &mut USB,
            adc: &mut ADC,
            keys: &mut KEYS,
            serial: &mut UART,
            power: Some(&mut POWER),
            touch: Some(&mut TOUCH),
            watchdog: None,
            audio: None,
        }
    }
}
