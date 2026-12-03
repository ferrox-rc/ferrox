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
    static mut BUZZER: Tim1Buzzer = Tim1Buzzer;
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

/// Auto-detect Turnigy Evolution vs FlySky/Turnigy i6S before RF init.
///
/// Turnigy Evolution has a hardware pulldown resistor on `PE10` (`RF0`), whereas
/// FlySky FS-i6S / Turnigy i6S leave `PE10` without a pulldown so it reads HIGH
/// when the internal pull-up is enabled.
fn detect_evolution() -> bool {
    unsafe {
        let rcc = &*stm32f0xx_hal::pac::RCC::ptr();
        let gpioe = &*stm32f0xx_hal::pac::GPIOE::ptr();

        // Enable GPIOE clock (bit 21 = IOPEEN) + dummy read-back per ES0260
        rcc.ahbenr.modify(|r, w| w.bits(r.bits() | (1 << 21)));
        let _ = rcc.ahbenr.read().bits();

        // PE10: input (MODER bits 21:20 = 0b00) with internal pull-up (PUPDR bits 21:20 = 0b01)
        gpioe.moder.modify(|r, w| w.bits(r.bits() & !(0b11 << 20)));
        gpioe
            .pupdr
            .modify(|r, w| w.bits((r.bits() & !(0b11 << 20)) | (0b01 << 20)));

        // Allow ~100 us at 8 MHz HSI (~16 us at 48 MHz) for ~40 kOhm pull-up to settle
        cortex_m::asm::delay(800);

        let is_evo = (gpioe.idr.read().bits() & (1 << 10)) == 0;

        // Restore floating state before RF init configures PE10 as output
        gpioe.pupdr.modify(|r, w| w.bits(r.bits() & !(0b11 << 20)));
        is_evo
    }
}

/// Create PlatformContext for FlySky FS-i6S, Turnigy i6S, and Turnigy Evolution.
///
/// Auto-detects Turnigy Evolution at boot via the `PE10` pulldown resistor so a
/// single `ferrox-i6s` firmware image supports all three transmitters.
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
    static mut BUZZER: Tim1Buzzer = Tim1Buzzer;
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
