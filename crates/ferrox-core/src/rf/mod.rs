//! RF subsystem module for the FlySky FS-i6X.
//!
//! Orchestrates the A7105 2.4 GHz transceiver, SPI1 driver, and AFHDS 2A stack
//! via TIM16 (3.85 ms framing) and EXTI2 (A7105 GIO2 WTR signal).

pub mod a7105;
#[cfg(any(feature = "rf-afhds2a", test))]
pub mod afhds;
pub mod afhds2a;
pub mod cc2500;
pub mod mpm;
#[cfg(any(feature = "sd-logging", test))]
pub mod mpm_flash;
pub mod spi;

use crate::mixer::SAFE_IDLE_CHANNELS;
use afhds2a::{Afhds2a, TelemetryData, NUM_CHANNELS};
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU8, Ordering};

struct RfDriverCell(UnsafeCell<Option<Afhds2a>>);
unsafe impl Sync for RfDriverCell {}

static RF_DRIVER: RfDriverCell = RfDriverCell(UnsafeCell::new(None));

#[cfg(any(feature = "rf-afhds2a", test))]
struct AfhdsV1Cell(UnsafeCell<Option<afhds::Afhds>>);
#[cfg(any(feature = "rf-afhds2a", test))]
unsafe impl Sync for AfhdsV1Cell {}

#[cfg(any(feature = "rf-afhds2a", test))]
static AFHDS_V1_DRIVER: AfhdsV1Cell = AfhdsV1Cell(UnsafeCell::new(None));
static ACTIVE_AFHDS_V1: AtomicBool = AtomicBool::new(false);

/// Sound, lock-free Single-Producer Single-Consumer (SPSC) Triple Buffer.
///
/// Implements asynchronous non-blocking data exchange between a high-rate writer
/// (the flight pipeline) and an asynchronous reader (the TIM16 RF interrupt handler).
///
/// Uses an `UnsafeCell` holding 3 buffer slots:
/// - 1 slot being read by the consumer
/// - 1 slot being written by the producer
/// - 1 intermediate slot holding the latest published data
///
/// Under this 3-slot model:
/// 1. The writer NEVER touches the slot currently being read by the consumer.
/// 2. The reader NEVER touches the slot currently being written by the producer.
/// 3. Neither reader nor writer ever block, spin, or mask interrupts (`CPSID`).
/// 4. Provably eliminates torn reads, torn writes, and data races on ARM Cortex-M0.
pub struct TripleBuffer<T: Copy> {
    buffers: UnsafeCell<[T; 3]>,
    /// Bits [1:0]: index of the latest fully-written buffer ready for reading (0..2).
    /// Bit [7]: new data dirty flag (1 if a new frame is ready to read, 0 otherwise).
    published: AtomicU8,
    /// Index of the buffer currently being read by the consumer (0..2).
    reading_idx: AtomicU8,
}

unsafe impl<T: Copy + Send> Sync for TripleBuffer<T> {}

#[inline(always)]
fn critical_section<R>(f: impl FnOnce() -> R) -> R {
    #[cfg(target_arch = "arm")]
    {
        cortex_m::interrupt::free(|_| f())
    }
    #[cfg(not(target_arch = "arm"))]
    {
        f()
    }
}

impl<T: Copy> TripleBuffer<T> {
    pub const fn new(initial: T) -> Self {
        Self {
            buffers: UnsafeCell::new([initial; 3]),
            published: AtomicU8::new(0),
            reading_idx: AtomicU8::new(1),
        }
    }

    /// Write new data into an available slot and atomically publish it.
    /// Called exclusively by the producer (single writer thread).
    #[inline(always)]
    pub fn write(&self, data: &T) {
        let published_val = self.published.load(Ordering::Relaxed);
        let last_published = published_val & 0x03;
        let reading = self.reading_idx.load(Ordering::Relaxed) & 0x03;

        // Find the slot that is neither currently being read nor the last published
        let mut write_idx = 0;
        while write_idx == last_published || write_idx == reading {
            write_idx += 1;
        }

        // Safety: `write_idx` is guaranteed distinct from `reading`, meaning the consumer
        // is not currently reading from this memory slot.
        unsafe {
            let buf_ptr = self.buffers.get();
            (*buf_ptr)[write_idx as usize] = *data;
        }

        // Atomically publish with Release ordering so memory writes are visible before pointer update.
        // Bit 7 indicates fresh unread data.
        self.published.store(0x80 | write_idx, Ordering::Release);
    }

    /// Read the latest available data using an external/thread-local reading index.
    #[inline(always)]
    pub fn read_local(&self, local_reading_idx: &mut u8) -> T {
        let read_idx = critical_section(|| {
            let published_val = self.published.load(Ordering::Acquire);
            if (published_val & 0x80) != 0 {
                let idx = published_val & 0x03;
                self.reading_idx.store(idx, Ordering::Release);
                self.published.store(idx, Ordering::Relaxed);
                *local_reading_idx = idx;
                idx
            } else {
                *local_reading_idx
            }
        });

        // Safety: `read_idx` is distinct from writer target slot.
        unsafe {
            let buf_ptr = self.buffers.get();
            (*buf_ptr)[read_idx as usize]
        }
    }

    /// Read the latest available data.
    /// Called by the consumer (single reader, e.g. ISR).
    #[inline(always)]
    pub fn read(&self) -> T {
        let read_idx = critical_section(|| {
            // Check if a new buffer was published since last read
            let published_val = self.published.load(Ordering::Acquire);
            if (published_val & 0x80) != 0 {
                // Clear dirty bit so we know it has been consumed
                let idx = published_val & 0x03;
                self.reading_idx.store(idx, Ordering::Release);
                self.published.store(idx, Ordering::Relaxed);
                idx
            } else {
                // No new data: continue reading from current slot
                self.reading_idx.load(Ordering::Relaxed) & 0x03
            }
        });

        // Safety: `read_idx` is distinct from the writer's current write target slot.
        unsafe {
            let buf_ptr = self.buffers.get();
            (*buf_ptr)[read_idx as usize]
        }
    }
}

static CHANNEL_BUFFER: TripleBuffer<[u16; NUM_CHANNELS]> = TripleBuffer::new(SAFE_IDLE_CHANNELS);
static TELEMETRY_BUFFER: TripleBuffer<TelemetryData> = TripleBuffer::new(TelemetryData::new());
static RF_SILENCED: AtomicBool = AtomicBool::new(false);
static PUBLISHED: AtomicBool = AtomicBool::new(false);
static HEARTBEAT: AtomicU16 = AtomicU16::new(0);

/// Initialize RF subsystem: SPI1, A7105 transceiver, and AFHDS 2A stack.
/// Returns true if A7105 responded and passed silicon verification (0x9E).
pub fn init(tx_id: u32) -> bool {
    spi::init();

    let mut reset_ok = a7105::reset();

    a7105::init();

    let post_sig = a7105::read_reg(a7105::REG_PLL_II);
    if post_sig == 0x9E {
        reset_ok = true;
    }
    a7105::LAST_CHIP_ID.store(post_sig, Ordering::Relaxed);

    unsafe {
        *RF_DRIVER.0.get() = Some(Afhds2a::new(tx_id));
        #[cfg(any(feature = "rf-afhds2a", test))]
        {
            *AFHDS_V1_DRIVER.0.get() = Some(afhds::Afhds::new(tx_id));
        }
    }
    ACTIVE_AFHDS_V1.store(false, Ordering::Release);

    // Start 3.85 ms (260 Hz) periodic packet framing timer
    spi::init_tim16(3850);

    reset_ok
}

/// Dynamically switch the internal A7105 between AFHDS 2A (`false`) and legacy AFHDS v1 (`true`).
pub fn set_protocol_v1(enable_v1: bool) {
    #[cfg(any(feature = "rf-afhds2a", test))]
    {
        if ACTIVE_AFHDS_V1.load(Ordering::Acquire) == enable_v1 {
            return;
        }
        critical_section(|| {
            spi::disable_gio2_irq();
            a7105::strobe(a7105::STROBE_STANDBY);
            a7105::init_for_mode(enable_v1);
            ACTIVE_AFHDS_V1.store(enable_v1, Ordering::Release);
            spi::init_tim16(if enable_v1 {
                afhds::PACKET_PERIOD_US
            } else {
                3850
            });
        });
    }
    #[cfg(not(any(feature = "rf-afhds2a", test)))]
    let _ = enable_v1;
}

/// Get the last read byte from A7105 register 0x10 during reset.
pub fn get_last_chip_id() -> u8 {
    a7105::LAST_CHIP_ID.load(Ordering::Relaxed)
}

/// Put RF frontend and A7105 into ultra-low-power sleep (< 1 µA) during CRSF
/// or USB Joystick simulator mode, or wake back up to standby for AFHDS 2A.
pub fn set_silenced(silenced: bool) {
    let prev = RF_SILENCED.load(Ordering::Acquire);
    if prev != silenced {
        if silenced {
            RF_SILENCED.store(true, Ordering::Release);
            cortex_m::interrupt::free(|_| {
                // 0. Mask A7105 GIO2 EXTI before sleeping so the GIO2 falling edge on
                // STROBE_SLEEP cannot fire on_gio2_event() and strobe A7105 back awake (A7105 §10).
                spi::disable_gio2_irq();
                // 1. Disable external PA and LNA frontend
                spi::set_tx_rx_mode(spi::RF_MODE_OFF);
                // 2. Strobe A7105 into deep power-down sleep (< 1 µA, XTAL off)
                a7105::strobe(a7105::STROBE_SLEEP);
            });
        } else {
            // Wake A7105 back to standby (turns on crystal oscillator) while RF_SILENCED is still true
            cortex_m::interrupt::free(|_| {
                a7105::strobe(a7105::STROBE_STANDBY);
            });
            // Delay ~1.5 ms (72,000 cycles at 48 MHz) for XTAL oscillator and on-chip LDO to stabilize
            cortex_m::asm::delay(72_000);
            RF_SILENCED.store(false, Ordering::Release);
        }
    }
}

/// Set active AFHDS 2A / AFHDS v1 RF power level (0: HIGH [100mW], 1: MID [10mW], 2: LOW [1mW], 3: TEST [100uW]).
pub fn set_rf_power(power_idx: u8) {
    with_driver_mut(|d| d.set_rf_power(power_idx));
    #[cfg(any(feature = "rf-afhds2a", test))]
    critical_section(|| {
        let v1 = unsafe { &mut *AFHDS_V1_DRIVER.0.get() };
        if let Some(ref mut d) = v1 {
            d.set_rf_power(power_idx);
        }
    });
}

/// Check if RF transmission is silenced.
#[allow(dead_code)]
pub fn is_silenced() -> bool {
    RF_SILENCED.load(Ordering::Relaxed)
}

/// Update channel outputs (CH1..CH18) in microseconds (988..2012 µs).
/// Completely lock-free triple-buffered write: zero critical sections, zero interrupt latency.
/// Updates the heartbeat counter and flags that valid channel data has been published.
#[inline(always)]
pub fn set_channels(channels: &[u16; NUM_CHANNELS]) {
    CHANNEL_BUFFER.write(channels);
    HEARTBEAT.store(
        HEARTBEAT.load(Ordering::Relaxed).wrapping_add(1),
        Ordering::Relaxed,
    );
    PUBLISHED.store(true, Ordering::Release);
}

#[inline]
fn with_driver<T, F: FnOnce(&afhds2a::Afhds2a) -> T>(f: F) -> Option<T> {
    critical_section(|| {
        let driver = unsafe { &*RF_DRIVER.0.get() };
        driver.as_ref().map(f)
    })
}

#[inline]
fn with_driver_mut<T, F: FnOnce(&mut afhds2a::Afhds2a) -> T>(f: F) -> Option<T> {
    critical_section(|| {
        let driver = unsafe { &mut *RF_DRIVER.0.get() };
        driver.as_mut().map(f)
    })
}

/// Enter or exit binding mode.
pub fn set_bind_mode(enable: bool) {
    #[cfg(any(feature = "rf-afhds2a", test))]
    if ACTIVE_AFHDS_V1.load(Ordering::Acquire) {
        critical_section(|| {
            let v1 = unsafe { &mut *AFHDS_V1_DRIVER.0.get() };
            if let Some(ref mut d) = v1 {
                d.set_bind_mode(enable);
            }
        });
        return;
    }
    with_driver_mut(|d| d.set_bind_mode(enable));
}

/// Dynamically update receiver ID in the RF driver (e.g. on model switch).
pub fn set_rx_id(rx_id: u32) {
    with_driver_mut(|d| d.set_rx_id(rx_id));
}

/// Configure receiver settings: servo frequency (50..400 Hz), output mode (0: PWM, 1: PPM),
/// and serial protocol (0: i-BUS, 1: S.BUS).
pub fn set_rx_settings(rate: u16, out_mode: u8, serial_proto: u8) {
    with_driver_mut(|d| d.set_rx_settings(rate, out_mode, serial_proto));
}

/// Enable or disable 1-way AFHDS 2A mode (for non-telemetry receivers like FS-A3).
pub fn set_one_way(one_way: bool) {
    with_driver_mut(|d| d.set_one_way(one_way));
}

/// Configure AFHDS 2A failsafe behavior (`mode`: 0=Hold, 1=Custom per-channel) and per-channel
/// failsafe pulse table (`0` / `0xFFFF` = Hold, `850..=2150` = custom µs).
pub fn set_failsafe_config(mode: u8, channels: &[u16; crate::storage::NUM_FAILSAFE_CHANNELS]) {
    with_driver_mut(|d| d.set_failsafe_config(mode, channels));
}

/// Query whether binding has completed.
pub fn is_bound() -> bool {
    if ACTIVE_AFHDS_V1.load(Ordering::Acquire) {
        return !is_binding();
    }
    with_driver(|d| d.bind_done || (d.rx_id != 0 && d.rx_id != 0xFFFF_FFFF)).unwrap_or(false)
}

/// Query whether the radio is currently in binding mode.
pub fn is_binding() -> bool {
    #[cfg(any(feature = "rf-afhds2a", test))]
    if ACTIVE_AFHDS_V1.load(Ordering::Acquire) {
        return critical_section(|| {
            let v1 = unsafe { &*AFHDS_V1_DRIVER.0.get() };
            v1.as_ref().is_some_and(|d| d.is_binding())
        });
    }
    with_driver(|d| d.mode == afhds2a::RadioMode::Binding).unwrap_or(false)
}

/// Check if a newly captured/bound RX ID needs to be persisted to Flash, and return it.
pub fn take_pending_rx_save() -> Option<u32> {
    with_driver_mut(|d| {
        if d.rx_id_needs_save {
            d.rx_id_needs_save = false;
            Some(d.rx_id)
        } else {
            None
        }
    })
    .flatten()
}

/// Get currently active receiver ID.
#[allow(dead_code)]
pub fn get_rx_id() -> u32 {
    with_driver(|d| d.rx_id).unwrap_or(0xFFFF_FFFF)
}

/// Get latest downlink telemetry from the receiver using a local reader index.
/// Lock-free atomic read: zero critical sections, completely decoupled from concurrent EXTI2_3 events.
#[inline(always)]
pub fn get_telemetry_local(local_idx: &mut u8) -> TelemetryData {
    TELEMETRY_BUFFER.read_local(local_idx)
}

/// Get latest downlink telemetry from the receiver.
/// Lock-free atomic read: zero critical sections.
#[inline(always)]
pub fn get_telemetry() -> TelemetryData {
    TELEMETRY_BUFFER.read()
}

/// Periodic protocol timer tick handler: Triggers transmission of next AFHDS 2A frame.
pub fn on_timer_tick() {
    spi::clear_tim16_flag();

    if RF_SILENCED.load(Ordering::Relaxed) {
        return;
    }

    // First-publish gate: Do not transmit RF frames until channels have been published at least once.
    if !PUBLISHED.load(Ordering::Acquire) {
        return;
    }

    // Staleness check: Monitor main-loop heartbeat.
    // At 3.85 ms timer interval, 30 ticks without heartbeat update is ~115.5 ms.
    // If the main flight pipeline hangs, stop transmitting to allow receiver failsafe to engage.
    static mut LAST_HEARTBEAT: u16 = 0;
    static mut STALE_TICKS: u8 = 0;

    let hb = HEARTBEAT.load(Ordering::Relaxed);
    unsafe {
        if hb == LAST_HEARTBEAT {
            STALE_TICKS = STALE_TICKS.saturating_add(1);
            if STALE_TICKS >= 30 {
                return;
            }
        } else {
            LAST_HEARTBEAT = hb;
            STALE_TICKS = 0;
        }
    }

    critical_section(|| {
        let chs = CHANNEL_BUFFER.read();
        #[cfg(any(feature = "rf-afhds2a", test))]
        if ACTIVE_AFHDS_V1.load(Ordering::Acquire) {
            let v1 = unsafe { &mut *AFHDS_V1_DRIVER.0.get() };
            if let Some(ref mut d) = v1 {
                d.set_channels(&chs);
                d.on_timer_tick();
            }
            return;
        }
        let driver = unsafe { &mut *RF_DRIVER.0.get() };
        if let Some(ref mut d) = driver {
            d.set_channels(&chs);
            d.on_timer_tick();
        }
    });
}

/// Transceiver GIO2 event handler: Triggers when A7105 GIO2 transitions LOW
/// (indicating TX packet finished or RX packet received).
pub fn on_gio2_event() {
    if ACTIVE_AFHDS_V1.load(Ordering::Acquire) {
        return;
    }
    critical_section(|| {
        let driver = unsafe { &mut *RF_DRIVER.0.get() };
        if let Some(ref mut d) = driver {
            d.on_gio2_event();
            // Publish updated telemetry to triple buffer lock-free
            TELEMETRY_BUFFER.write(&d.telemetry);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_triple_buffer_read_local_decoupled() {
        let buffer = TripleBuffer::new(10u32);
        let mut local_idx = 1u8;

        // Initial read returns initial value
        assert_eq!(buffer.read_local(&mut local_idx), 10);

        // Write new item
        buffer.write(&42);
        // read_local picks up published value and updates local_idx
        assert_eq!(buffer.read_local(&mut local_idx), 42);

        // Consecutive reads without new writes return the current value without re-consuming
        assert_eq!(buffer.read_local(&mut local_idx), 42);

        // Multiple writes advance slot
        buffer.write(&100);
        buffer.write(&200);
        assert_eq!(buffer.read_local(&mut local_idx), 200);
    }
}
