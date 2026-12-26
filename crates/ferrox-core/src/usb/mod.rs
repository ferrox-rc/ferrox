//! USB subsystem: HID descriptors, CDC-ACM serial protocol, and USB mode handling.

#![allow(static_mut_refs, dead_code)]

pub mod descriptors;
pub mod hid;
#[cfg(any(feature = "usb-msc", test))]
pub mod msc;
#[cfg(not(any(feature = "usb-msc", test)))]
pub mod msc {
    #[inline(always)]
    pub fn is_active() -> bool {
        false
    }
    #[inline(always)]
    pub fn tick() {}
    #[inline(always)]
    pub fn stop() {}
}
#[cfg(any(feature = "usb-passthrough", test))]
pub mod passthrough;
#[cfg(not(any(feature = "usb-passthrough", test)))]
pub mod passthrough {
    #[inline(always)]
    pub fn is_active() -> bool {
        false
    }
    #[inline(always)]
    pub fn tick(_now_ms: u32) {}
    #[inline(always)]
    pub fn stop() {}
}
pub mod serial;

use crate::hal::{UsbDriver, UsbLineCoding};
use crate::input::Switches;
use crate::rf::afhds2a::TelemetryData;

pub use serial::ResetAction;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum UsbMode {
    Off = 0,       // USB disconnected / charging only (Default)
    Joystick = 1,  // Native USB Gamepad (RF disabled for simulator play)
    Serial = 2,    // Virtual COM Port (RF active with live telemetry streaming)
    Composite = 3, // Both Joystick and Serial active simultaneously
    Storage = 4,   // USB Mass Storage (microSD card over BOT + SCSI; RF & audio silenced)
}

impl UsbMode {
    pub fn from_u8(val: u8) -> Self {
        match val {
            1 => Self::Joystick,
            2 => Self::Serial,
            3 => Self::Composite,
            4 => Self::Storage,
            _ => Self::Off,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Joystick => "JOYSTICK",
            Self::Serial => "SERIAL",
            Self::Composite => "COMPOSITE",
            Self::Storage => "STORAGE",
        }
    }
}

static mut USB_DRIVER: Option<&'static mut dyn UsbDriver> = None;
static mut PENDING_INIT_MODE: Option<u8> = None;

/// Register platform-specific USB hardware driver.
pub fn register_usb_driver(driver: &'static mut dyn UsbDriver) {
    unsafe { USB_DRIVER = Some(driver) };
}

/// Request deferred USB re-initialization.
pub fn request_init(mode: u8) {
    cortex_m::interrupt::free(|_| unsafe {
        PENDING_INIT_MODE = Some(mode);
    });
}

/// Retrieve and clear any pending USB re-initialization request.
pub fn take_pending_init() -> Option<u8> {
    cortex_m::interrupt::free(|_| unsafe { PENDING_INIT_MODE.take() })
}

/// Initialize USB peripheral in the requested mode.
pub fn init(mode_u8: u8) {
    if let Some(ref mut driver) = unsafe { USB_DRIVER.as_mut() } {
        driver.init(mode_u8);
    }
}

/// Returns true if USB is in active flight simulator mode (Joystick configured and attached).
pub fn is_sim_mode() -> bool {
    if let Some(driver) = unsafe { USB_DRIVER.as_ref() } {
        driver.is_sim_mode()
    } else {
        false
    }
}

/// Returns true if USB enumeration (`SET_CONFIGURATION`) has completed.
pub fn is_configured() -> bool {
    if let Some(driver) = unsafe { USB_DRIVER.as_ref() } {
        driver.is_configured()
    } else {
        false
    }
}

/// Enable or disable raw CDC-ACM passthrough mode on the active USB driver.
pub fn set_passthrough_mode(enabled: bool) {
    if let Some(ref mut driver) = unsafe { USB_DRIVER.as_mut() } {
        driver.set_passthrough_mode(enabled);
    }
}

/// Return current host-configured CDC-ACM line coding.
pub fn current_line_coding() -> UsbLineCoding {
    if let Some(driver) = unsafe { USB_DRIVER.as_ref() } {
        driver.current_line_coding()
    } else {
        UsbLineCoding::DEFAULT
    }
}

/// Consume any pending `SET_LINE_CODING` update from the USB host.
pub fn take_line_coding_changed() -> Option<UsbLineCoding> {
    if let Some(ref mut driver) = unsafe { USB_DRIVER.as_mut() } {
        driver.take_line_coding_changed()
    } else {
        None
    }
}

/// Read raw CDC-ACM OUT bytes during passthrough mode.
pub fn read_raw(buf: &mut [u8]) -> usize {
    if let Some(ref mut driver) = unsafe { USB_DRIVER.as_mut() } {
        driver.read_raw(buf)
    } else {
        0
    }
}

/// Write raw CDC-ACM / Bulk IN bytes during passthrough or MSC mode.
pub fn write_raw(data: &[u8]) -> usize {
    if let Some(ref mut driver) = unsafe { USB_DRIVER.as_mut() } {
        driver.write_raw(data)
    } else {
        0
    }
}

/// Consume any pending USB MSC Bulk-Only Mass Storage Reset (class request 0xFF).
pub fn take_msc_reset() -> bool {
    if let Some(ref mut driver) = unsafe { USB_DRIVER.as_mut() } {
        driver.take_msc_reset()
    } else {
        false
    }
}

/// Stall Bulk IN (EP2 IN) for MSC BOT error recovery.
pub fn stall_bulk_in() {
    if let Some(ref mut driver) = unsafe { USB_DRIVER.as_mut() } {
        driver.stall_bulk_in();
    }
}

/// Periodic USB task (called from the main loop).
pub fn poll(
    now_ms: u32,
    rf_chs: &[u16; crate::mixer::NUM_CHANNELS],
    switches: &Switches,
    telem: &TelemetryData,
    battery_mv: u16,
) {
    if let Some(ref mut driver) = unsafe { USB_DRIVER.as_mut() } {
        driver.poll(now_ms, rf_chs, switches, telem, battery_mv);
    }
}
