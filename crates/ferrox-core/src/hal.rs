//! Hardware Abstraction Layer Traits for Ferrox.
//!
//! Decouples core logic from microcontrollers (STM32F0, STM32F4, etc.)
//! and allows testable, modular driver substitution.

/// Hardware audio / tone generator output.
pub trait ToneOutput {
    /// Initialize audio hardware timer / GPIO.
    fn init(&mut self);

    /// Turn on hardware audio generation at `freq_hz`.
    fn on(&mut self, freq_hz: u16);

    /// Turn off hardware audio generation.
    fn off(&mut self);

    /// Set hardware tone volume percentage (`0..=100`, default `50`).
    fn set_volume(&mut self, _volume_pct: u8) {}

    /// Periodic tick for drivers that manage amplifier warm-up or delayed auto-mute.
    fn tick(&mut self, _elapsed_ms: u16) {}

    /// Returns `true` while an external audio amplifier is still waking from mute.
    /// When `true`, `Buzzer` holds the active tone countdown so short tones are not clipped.
    fn is_warming_up(&self) -> bool {
        false
    }
}

/// Dummy no-op tone output for tests and quiet operation.
#[derive(Copy, Clone, Debug, Default)]
pub struct NullToneOutput;

impl ToneOutput for NullToneOutput {
    fn init(&mut self) {}
    fn on(&mut self, _freq_hz: u16) {}
    fn off(&mut self) {}
}

/// Hardware PCM/DAC audio streaming driver (e.g., 12-bit DAC + DMA on STM32F4).
pub trait AudioOutput {
    /// Initialize audio DAC/DMA hardware (kept muted until playback starts).
    fn init(&mut self);

    /// Configure sample rate, unmute amplifier, and start DMA streaming.
    fn start(&mut self, sample_rate_hz: u32) -> bool;

    /// Stop DMA streaming, mute amplifier, and release shared pin if needed.
    fn stop(&mut self);

    /// Non-blocking write of 12-bit unsigned PCM samples (`0..=4095`, midpoint `2048`).
    /// Returns the number of samples accepted into the hardware buffer.
    fn write_samples(&mut self, samples: &[u16]) -> usize;

    /// Number of 12-bit samples that can be written immediately without blocking.
    fn free_space(&self) -> usize;

    /// Returns true while audio playback is active or queued in DMA.
    fn is_playing(&self) -> bool;
}

/// Dummy no-op PCM audio output for targets without DAC audio.
#[derive(Copy, Clone, Debug, Default)]
pub struct NullAudioOutput;

impl AudioOutput for NullAudioOutput {
    fn init(&mut self) {}
    fn start(&mut self, _sample_rate_hz: u32) -> bool {
        false
    }
    fn stop(&mut self) {}
    fn write_samples(&mut self, _samples: &[u16]) -> usize {
        0
    }
    fn free_space(&self) -> usize {
        0
    }
    fn is_playing(&self) -> bool {
        false
    }
}

/// Hardware LCD display bus flush and backlight driver.
pub trait DisplayBus {
    /// Initialize GPIOs and controller registers.
    fn init(&mut self);

    /// Flush the framebuffer to the screen.
    fn flush(&mut self, framebuffer: &[u8]);

    /// Set display contrast value (0..63).
    fn set_contrast(&mut self, contrast: u8);

    /// Set backlight brightness level (0..100%).
    fn set_backlight_level(&mut self, pct: u8);

    /// Flush a 4-bit indexed framebuffer expanded via a 16-entry RGB565 look-up table.
    fn flush_indexed_rgb565(&mut self, _fb_4bpp: &[u8], _palette: &[u16; 16]) {}
}

/// Dummy display bus for tests.
#[derive(Copy, Clone, Debug, Default)]
pub struct NullDisplayBus;

impl DisplayBus for NullDisplayBus {
    fn init(&mut self) {}
    fn flush(&mut self, _framebuffer: &[u8]) {}
    fn set_contrast(&mut self, _contrast: u8) {}
    fn set_backlight_level(&mut self, _pct: u8) {}
}

/// Block-level non-volatile storage driver.
pub trait StorageBus {
    /// Initialize bus interface and verify storage chip presence.
    fn init(&mut self) -> bool;

    /// Read a slice of bytes from non-volatile storage.
    #[allow(clippy::result_unit_err)]
    fn read(&mut self, addr: u16, buf: &mut [u8]) -> Result<(), ()>;

    /// Write a slice of bytes to non-volatile storage.
    #[allow(clippy::result_unit_err)]
    fn write(&mut self, addr: u16, buf: &[u8]) -> Result<(), ()>;

    /// Optional append hook for streaming a 512-byte telemetry sector (e.g. to SD card).
    #[allow(clippy::result_unit_err)]
    fn append_telemetry_sector(&mut self, _sector: &[u8; 512]) -> Result<(), ()> {
        Ok(())
    }

    /// Initialize SD card for read-only FAT access (e.g. /SOUNDS/ playback), if present.
    fn init_sd_readonly(&mut self) -> bool {
        false
    }

    /// Read a raw 512-byte sector at `lba` from the SD card, if present.
    #[allow(clippy::result_unit_err)]
    fn read_raw_sector(&mut self, _lba: u32, _buf: &mut [u8; 512]) -> Result<(), ()> {
        Err(())
    }

    /// Write a raw 512-byte sector at `lba` to the SD card, if present.
    /// Implementations must guard against overwriting MBR (LBA 0) or raw EEPROM regions.
    #[allow(clippy::result_unit_err)]
    fn write_raw_sector(&mut self, _lba: u32, _buf: &[u8; 512]) -> Result<(), ()> {
        Err(())
    }

    /// Return the total number of 512-byte sectors on the SD card (`0` if unavailable).
    fn sd_sector_count(&mut self) -> u32 {
        0
    }
}

/// Dummy no-op storage bus for tests and simulated environments.
#[derive(Copy, Clone, Debug, Default)]
pub struct NullStorageBus;

impl StorageBus for NullStorageBus {
    fn init(&mut self) -> bool {
        false
    }
    fn read(&mut self, _addr: u16, _buf: &mut [u8]) -> Result<(), ()> {
        Err(())
    }
    fn write(&mut self, _addr: u16, _buf: &[u8]) -> Result<(), ()> {
        Err(())
    }
}

/// Serial wire framing format.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SerialFraming {
    Format8N1,
    Format8E2,
    Format8E1,
    Format8O1,
}

/// Physical duplex & bus topology for RF UART routing.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SerialDuplex {
    /// Full-duplex TX+RX on a single USART (Internal USART1 PB6/PB7 or External USART6 PC6/PC7).
    FullDuplex,
    /// Single-wire half-duplex S.Port on External Bay Pin 5 (USART2 PD5/PD6 + PD4 dir).
    HalfDuplexSport,
    /// Split External Bay: Pin 1 TX (USART6 PC6) + Pin 5 RX (USART2 PD5/PD6 held in RX).
    SplitTxPin1RxPin5,
}

/// Explicit typed RF serial route descriptor resolved by `ferrox_core::uart::resolve_serial_route`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SerialRouteConfig {
    pub external_bay: bool,
    pub baud_idx: u8,
    pub framing: SerialFraming,
    pub duplex: SerialDuplex,
    pub tx_inverted: bool,
}

impl SerialRouteConfig {
    pub const fn default_internal_crsf() -> Self {
        Self {
            external_bay: false,
            baud_idx: 2,
            framing: SerialFraming::Format8N1,
            duplex: SerialDuplex::FullDuplex,
            tx_inverted: false,
        }
    }
}

/// Asynchronous serial communication port driver (e.g., CRSF / MPM / CC2500 / DSM UART).
pub trait SerialPort {
    /// Initialize UART peripheral and power supply pin.
    fn init(&mut self, active_high: bool);

    /// Set power control pin polarity.
    fn set_power_polarity(&mut self, active_high: bool);

    /// Enable or disable UART reception/transmission at `baud_idx`.
    fn set_uart_enabled(&mut self, enabled: bool, baud_idx: u8, half_duplex: bool);

    /// Control external RF module power rail.
    fn set_module_power(&mut self, enabled: bool);

    /// Write a slice of bytes to the transmit buffer/DMA.
    fn write_bytes(&mut self, bytes: &[u8]);

    /// Submit a complete frame without blocking; returns `false` if TX is busy so caller can retry.
    fn try_write_bytes(&mut self, bytes: &[u8]) -> bool {
        self.write_bytes(bytes);
        true
    }

    /// Cumulative failed TX waits or DMA errors since boot.
    fn tx_error_count(&self) -> u32 {
        0
    }

    /// Cumulative RX bytes received by the active UART ISR since boot.
    fn rx_byte_count(&self) -> u32 {
        0
    }

    /// Read a single byte from the receive buffer, if available.
    fn read_byte(&mut self) -> Option<u8>;

    /// Set internal vs external module physical route (0 = Internal, 1 = External).
    fn set_port_route(&mut self, _route: u8) {}

    /// Apply an explicit typed route configuration atomically (overrides `baud_idx` heuristics on F4).
    fn configure_route(&mut self, enabled: bool, cfg: SerialRouteConfig) {
        self.set_port_route(if cfg.external_bay { 1 } else { 0 });
        self.set_uart_enabled(
            enabled,
            cfg.baud_idx,
            cfg.duplex == SerialDuplex::HalfDuplexSport,
        );
        self.set_module_power(enabled);
    }

    /// Configure the target UART directly with an arbitrary baud rate and framing for USB-UART passthrough.
    /// Does not toggle module power; callers manage power sequencing separately.
    fn configure_passthrough(
        &mut self,
        _enabled: bool,
        _external_bay: bool,
        _half_duplex_sport: bool,
        _baud_rate: u32,
        _framing: SerialFraming,
    ) {
    }

    /// Drive the internal RF module bootloader pin (`INT_RF_BOOTCMD`), if wired on this board.
    fn set_internal_boot_pin(&mut self, _high: bool) {}

    /// Returns `true` if this board has a wired internal RF bootloader pin (`INT_RF_BOOTCMD`).
    fn has_internal_boot_pin(&self) -> bool {
        false
    }
}

/// Dummy serial port for tests.
#[derive(Copy, Clone, Debug, Default)]
pub struct NullSerialPort;

impl SerialPort for NullSerialPort {
    fn init(&mut self, _active_high: bool) {}
    fn set_power_polarity(&mut self, _active_high: bool) {}
    fn set_uart_enabled(&mut self, _enabled: bool, _baud_idx: u8, _half_duplex: bool) {}
    fn set_module_power(&mut self, _enabled: bool) {}
    fn write_bytes(&mut self, _bytes: &[u8]) {}
    fn read_byte(&mut self) -> Option<u8> {
        None
    }
}

pub const MAX_ADC_CHANNELS: usize = 16;

/// Analog-to-digital converter scanner driver.
pub trait AdcDriver {
    /// Initialize ADC peripheral and autonomous DMA scanning.
    fn init(&mut self, ext_adc: bool);

    /// Read raw 12-bit ADC values into the provided destination channel slice.
    fn read_channels(&mut self, dest: &mut [u16]);

    /// Read the latest raw 12-bit ADC snapshot across all scanned channels.
    fn read_raw(&mut self) -> [u16; MAX_ADC_CHANNELS] {
        let mut buf = [2048u16; MAX_ADC_CHANNELS];
        self.read_channels(&mut buf);
        buf
    }

    /// Block until the first full ADC conversion sequence finishes.
    fn wait_first_conversion(&mut self);
}

/// Dummy ADC driver returning centered sticks (2048).
#[derive(Copy, Clone, Debug, Default)]
pub struct NullAdcDriver;

impl AdcDriver for NullAdcDriver {
    fn init(&mut self, _ext_adc: bool) {}
    fn read_channels(&mut self, dest: &mut [u16]) {
        dest.fill(2048);
    }
    fn read_raw(&mut self) -> [u16; MAX_ADC_CHANNELS] {
        [2048; MAX_ADC_CHANNELS]
    }
    fn wait_first_conversion(&mut self) {}
}

/// Physical button and switch matrix scanner driver.
pub trait KeyDriver {
    /// Initialize GPIO inputs and matrix rows/cols.
    fn init(&mut self);

    /// Scan all physical buttons and return 16-bit key bitmask.
    fn scan_keys(&mut self) -> u16;

    /// Scan EdgeTX-style dedicated navigation keys (`SYS`, `MDL`, `TELE`, `PAGE<`, `PAGE>`).
    fn scan_edgetx_keys(&mut self) -> u8 {
        0
    }

    /// Read auxiliary external digital switches (e.g. SE, SF, SG, SH).
    fn read_ext_switches(
        &mut self,
    ) -> (
        crate::input::SwitchPos,
        crate::input::SwitchPos,
        crate::input::SwitchPos,
        crate::input::SwitchPos,
    ) {
        (
            crate::input::SwitchPos::Up,
            crate::input::SwitchPos::Up,
            crate::input::SwitchPos::Up,
            crate::input::SwitchPos::Up,
        )
    }

    /// Read front left and right buttons (FS-i6S).
    fn read_front_buttons(&mut self) -> (bool, bool) {
        (false, false)
    }

    /// Read J4 tactile buttons (FS-i6S: PA13/PA14).
    fn read_j4_buttons(&mut self) -> (bool, bool) {
        (false, false)
    }

    /// Configure J4 pins as GPIO inputs with pull-ups.
    fn init_j4_keys(&mut self, _enabled: bool) {}

    /// Read 6-button customizable function switch array raw pressed bitmask (bits 0..5 = SW1..SW6).
    fn read_func_switches(&mut self) -> u8 {
        0
    }

    /// Drive 6-button indicator LEDs bitmask (bits 0..5 = LED1..LED6, 1 = ON).
    fn set_func_switch_leds(&mut self, _mask: u8) {}
}

/// Dummy key driver returning no keys pressed (0).
#[derive(Copy, Clone, Debug, Default)]
pub struct NullKeyDriver;

impl KeyDriver for NullKeyDriver {
    fn init(&mut self) {}
    fn scan_keys(&mut self) -> u16 {
        0
    }
}

/// Electronic power latch and power button driver.
pub trait PowerDriver {
    /// Initialize power latch and power button GPIOs.
    fn init(&mut self);

    /// Assert power latch to keep board powered on.
    fn latch_on(&mut self);

    /// Release power latch to power down board.
    fn latch_off(&mut self);

    /// Check if physical power button is currently pressed.
    fn is_power_key_pressed(&mut self) -> bool;

    /// Control power button LED backlight.
    fn set_leds(&mut self, on: bool);
}

/// Dummy power driver.
#[derive(Copy, Clone, Debug, Default)]
pub struct NullPowerDriver;

impl PowerDriver for NullPowerDriver {
    fn init(&mut self) {}
    fn latch_on(&mut self) {}
    fn latch_off(&mut self) {}
    fn is_power_key_pressed(&mut self) -> bool {
        false
    }
    fn set_leds(&mut self, _on: bool) {}
}

static mut POWER_DRIVER: Option<&'static mut dyn PowerDriver> = None;

/// Register platform-specific power driver.
pub fn register_power_driver(driver: &'static mut dyn PowerDriver) {
    unsafe { POWER_DRIVER = Some(driver) };
}

pub fn get_power_driver<'a>() -> Option<&'a mut dyn PowerDriver> {
    unsafe {
        if let Some(ref mut d) = POWER_DRIVER {
            Some(&mut **d)
        } else {
            None
        }
    }
}

/// Capacitive touchscreen driver.
pub trait TouchDriver {
    /// Initialize touch controller communication and interrupt pin.
    fn init(&mut self);

    /// Check if touch interrupt line is asserted.
    fn is_touch_int_asserted(&mut self) -> bool;

    /// Read raw 7-byte FT6236 packet (`0x00..0x06`) if available.
    fn read_touch(&mut self) -> Option<[u8; 7]>;
}

/// Dummy touch driver.
#[derive(Copy, Clone, Debug, Default)]
pub struct NullTouchDriver;

impl TouchDriver for NullTouchDriver {
    fn init(&mut self) {}
    fn is_touch_int_asserted(&mut self) -> bool {
        false
    }
    fn read_touch(&mut self) -> Option<[u8; 7]> {
        None
    }
}

static mut TOUCH_DRIVER: Option<&'static mut dyn TouchDriver> = None;

/// Register platform-specific touch controller driver.
pub fn register_touch_driver(driver: &'static mut dyn TouchDriver) {
    unsafe { TOUCH_DRIVER = Some(driver) };
}

pub fn get_touch_driver<'a>() -> Option<&'a mut dyn TouchDriver> {
    unsafe {
        if let Some(ref mut d) = TOUCH_DRIVER {
            Some(&mut **d)
        } else {
            None
        }
    }
}

/// Hardware Watchdog (IWDG) driver.
pub trait WatchdogDriver {
    /// Initialize and start hardware watchdog timer.
    fn init(&mut self);

    /// Refresh / feed the watchdog counter to prevent reset.
    fn feed(&mut self);
}

/// Dummy watchdog for tests.
#[derive(Copy, Clone, Debug, Default)]
pub struct NullWatchdog;

impl WatchdogDriver for NullWatchdog {
    fn init(&mut self) {}
    fn feed(&mut self) {}
}

/// Low-level MCU system clock, reset flag query, and silicon UID reader.
pub trait SystemDriver {
    /// Early board pre-initialization (e.g. electronic power latch).
    fn pre_init(&mut self);

    /// Check if boot was caused by watchdog reset and clear RCC flags.
    fn check_and_clear_reset_flags(&mut self) -> bool;

    /// Configure PLL system clock to target frequency (e.g. 48 MHz).
    fn init_system_clock(&mut self);

    /// Name of the MCU silicon (e.g. "STM32F072VB", "APM32F072VB", "STM32F407VG").
    fn mcu_name(&self) -> &'static str {
        "ARM Cortex-M"
    }

    /// Read 96-bit (12-byte) silicon Unique Device ID.
    fn read_uid(&mut self) -> [u8; 12];

    /// Initialize SysTick monotonic 1.000 ms timekeeper.
    fn init_time(&mut self);

    /// Spin-delay for a given number of processor cycles / microsecond loops.
    fn delay_cycles(&mut self, n: u32) {
        cortex_m::asm::delay(n);
    }

    /// Check if high SRAM retained memory contains a pending DFU boot request.
    fn has_retained_dfu_flag(&mut self) -> bool {
        crate::chip::has_sram_dfu_magic()
    }

    /// Set retained flag in high SRAM to request DFU on next reset.
    fn set_retained_dfu_flag(&mut self) {
        crate::chip::set_sram_dfu_magic();
    }

    /// Set retained flag and perform rapid system reset into DFU bootloader.
    fn reboot_to_dfu(&mut self) -> ! {
        self.set_retained_dfu_flag();
        cortex_m::peripheral::SCB::sys_reset()
    }

    /// Clear retained flag.
    fn clear_retained_dfu_flag(&mut self) {
        crate::chip::clear_sram_dfu_magic();
    }

    /// Jump directly into ROM DFU bootloader.
    fn enter_dfu_bootloader(&mut self) -> !;
}

/// Dummy system driver for tests.
#[derive(Copy, Clone, Debug, Default)]
pub struct NullSystemDriver;

impl SystemDriver for NullSystemDriver {
    fn pre_init(&mut self) {}
    fn check_and_clear_reset_flags(&mut self) -> bool {
        false
    }
    fn init_system_clock(&mut self) {}
    fn read_uid(&mut self) -> [u8; 12] {
        [0u8; 12]
    }
    fn init_time(&mut self) {}
    fn delay_cycles(&mut self, _n: u32) {}
    fn has_retained_dfu_flag(&mut self) -> bool {
        false
    }
    fn set_retained_dfu_flag(&mut self) {}
    #[allow(clippy::empty_loop)]
    fn reboot_to_dfu(&mut self) -> ! {
        loop {}
    }
    fn clear_retained_dfu_flag(&mut self) {}
    #[allow(clippy::empty_loop)]
    fn enter_dfu_bootloader(&mut self) -> ! {
        loop {}
    }
}

/// Trainer and PPM input/output hardware driver.
pub trait TrainerDriver {
    /// Initialize timer and GPIO pins for PPM out/in.
    fn init(&mut self, ppm_out_en: bool, ppm_in_en: bool);

    /// Enable or disable PPM output pin and timer interrupt.
    fn set_ppm_out(&mut self, enabled: bool);

    /// Enable or disable PPM input capture pin and timer interrupt.
    fn set_ppm_in(&mut self, enabled: bool);
}

/// Dummy trainer driver for tests.
#[derive(Copy, Clone, Debug, Default)]
pub struct NullTrainerDriver;

impl TrainerDriver for NullTrainerDriver {
    fn init(&mut self, _ppm_out_en: bool, _ppm_in_en: bool) {}
    fn set_ppm_out(&mut self, _enabled: bool) {}
    fn set_ppm_in(&mut self, _enabled: bool) {}
}

/// RF transceiver SPI bus and hardware control lines (A7105 / CC2500).
pub trait RfBus {
    /// Initialize SPI peripheral, CSN, TX/RX enable pins, GIO2/IRQ pin, and protocol timer.
    fn init(&mut self);

    /// Initialize periodic protocol frame timer (e.g. 3850 µs for AFHDS 2A).
    fn init_timer(&mut self, period_us: u16);

    /// Clear timer update interrupt flag.
    fn clear_timer_flag(&mut self);

    /// Assert Chip Select (Active Low).
    fn csn_low(&mut self);

    /// Deassert Chip Select (High).
    fn csn_high(&mut self);

    /// Full duplex single-byte transfer over SPI.
    fn transfer_byte(&mut self, data: u8) -> u8;

    /// Set frontend PA/LNA mode (RX, TX, or OFF).
    fn set_tx_rx_mode(&mut self, mode: u8);

    /// Toggle antenna diversity switch between primary and secondary antenna.
    fn switch_antenna(&mut self);

    /// Enable transceiver GIO2/IRQ line interrupt.
    fn enable_gio2_irq(&mut self);

    /// Disable transceiver GIO2/IRQ line interrupt.
    fn disable_gio2_irq(&mut self);
}

/// Dummy RF bus for tests.
#[derive(Copy, Clone, Debug, Default)]
pub struct NullRfBus;

impl RfBus for NullRfBus {
    fn init(&mut self) {}
    fn init_timer(&mut self, _period_us: u16) {}
    fn clear_timer_flag(&mut self) {}
    fn csn_low(&mut self) {}
    fn csn_high(&mut self) {}
    fn transfer_byte(&mut self, _data: u8) -> u8 {
        0
    }
    fn set_tx_rx_mode(&mut self, _mode: u8) {}
    fn switch_antenna(&mut self) {}
    fn enable_gio2_irq(&mut self) {}
    fn disable_gio2_irq(&mut self) {}
}

/// USB CDC-ACM PSTN line coding (`SET_LINE_CODING` / `GET_LINE_CODING`, 7-byte little-endian).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct UsbLineCoding {
    pub baud_rate: u32,
    /// `0` = 1 stop bit, `1` = 1.5 stop bits, `2` = 2 stop bits.
    pub stop_bits: u8,
    /// `0` = None, `1` = Odd, `2` = Even.
    pub parity: u8,
    /// Typically `8`.
    pub data_bits: u8,
}

impl UsbLineCoding {
    pub const DEFAULT: Self = Self {
        baud_rate: 115_200,
        stop_bits: 0,
        parity: 0,
        data_bits: 8,
    };

    pub const fn from_bytes(b: &[u8; 7]) -> Self {
        let baud_rate = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        Self {
            baud_rate,
            stop_bits: b[4],
            parity: b[5],
            data_bits: b[6],
        }
    }

    pub const fn to_bytes(self) -> [u8; 7] {
        let br = self.baud_rate.to_le_bytes();
        [
            br[0],
            br[1],
            br[2],
            br[3],
            self.stop_bits,
            self.parity,
            self.data_bits,
        ]
    }

    pub const fn to_serial_framing(self) -> SerialFraming {
        match (self.parity, self.stop_bits) {
            (2, 2) => SerialFraming::Format8E2,
            (2, _) => SerialFraming::Format8E1,
            (1, _) => SerialFraming::Format8O1,
            _ => SerialFraming::Format8N1,
        }
    }

    pub const fn framing_str(self) -> &'static str {
        match self.to_serial_framing() {
            SerialFraming::Format8N1 => "8N1",
            SerialFraming::Format8E1 => "8E1",
            SerialFraming::Format8E2 => "8E2",
            SerialFraming::Format8O1 => "8O1",
        }
    }
}

/// USB hardware peripheral driver (transceiver, PMA endpoints, and enumeration).
pub trait UsbDriver {
    /// Initialize USB peripheral hardware in the specified mode (0=Off, 1=Joystick, 2=Serial, 3=Composite).
    fn init(&mut self, mode: u8);

    /// Poll and transmit pending HID report or telemetry packets.
    fn poll(
        &mut self,
        now_ms: u32,
        rf_chs: &[u16; crate::mixer::NUM_CHANNELS],
        switches: &crate::input::Switches,
        telem: &crate::rf::afhds2a::TelemetryData,
        battery_mv: u16,
    );

    /// Check if USB is configured and attached in Joystick simulation mode.
    fn is_sim_mode(&self) -> bool;

    /// Returns `true` if USB host enumeration (`SET_CONFIGURATION`) has completed.
    fn is_configured(&self) -> bool {
        false
    }

    /// Enable or disable raw CDC-ACM passthrough mode (bypasses CLI `SerialHandler`).
    fn set_passthrough_mode(&mut self, _enabled: bool) {}

    /// Return the current host-configured CDC-ACM line coding.
    fn current_line_coding(&self) -> UsbLineCoding {
        UsbLineCoding::DEFAULT
    }

    /// Consume and return any newly received `SET_LINE_CODING` update from the USB host.
    fn take_line_coding_changed(&mut self) -> Option<UsbLineCoding> {
        None
    }

    /// Read raw CDC-ACM OUT bytes received from the USB host during passthrough mode.
    fn read_raw(&mut self, _buf: &mut [u8]) -> usize {
        0
    }

    /// Queue raw CDC-ACM IN bytes to transmit to the USB host during passthrough or MSC mode.
    /// Returns the number of bytes accepted (0 if the IN endpoint is currently busy).
    fn write_raw(&mut self, _data: &[u8]) -> usize {
        0
    }

    /// Consume any pending USB MSC Bulk-Only Mass Storage Reset (class request 0xFF).
    fn take_msc_reset(&mut self) -> bool {
        false
    }

    /// Stall Bulk IN (EP2 IN) for MSC BOT error recovery (cleared by host CLEAR_FEATURE).
    fn stall_bulk_in(&mut self) {}
}

/// Dummy USB driver for tests.
#[derive(Copy, Clone, Debug, Default)]
pub struct NullUsbDriver;

impl UsbDriver for NullUsbDriver {
    fn init(&mut self, _mode: u8) {}
    fn poll(
        &mut self,
        _now_ms: u32,
        _rf_chs: &[u16; crate::mixer::NUM_CHANNELS],
        _switches: &crate::input::Switches,
        _telem: &crate::rf::afhds2a::TelemetryData,
        _battery_mv: u16,
    ) {
    }
    fn is_sim_mode(&self) -> bool {
        false
    }
}

/// Unified platform services and peripheral drivers bundle.
pub struct PlatformContext {
    pub system: &'static mut dyn SystemDriver,
    pub tone: &'static mut dyn ToneOutput,
    pub display: &'static mut dyn DisplayBus,
    pub storage: &'static mut dyn StorageBus,
    pub trainer: &'static mut dyn TrainerDriver,
    pub rf_bus: &'static mut dyn RfBus,
    pub usb: &'static mut dyn UsbDriver,
    pub adc: &'static mut dyn AdcDriver,
    pub keys: &'static mut dyn KeyDriver,
    pub serial: &'static mut dyn SerialPort,
    pub power: Option<&'static mut dyn PowerDriver>,
    pub touch: Option<&'static mut dyn TouchDriver>,
    pub watchdog: Option<&'static mut dyn WatchdogDriver>,
    pub audio: Option<&'static mut dyn AudioOutput>,
}

impl PlatformContext {
    /// Register all drivers in this context with the runtime subsystems.
    pub fn register(self) {
        crate::chip::register_system_driver(self.system);
        crate::buzzer::register_tone_output(self.tone);
        crate::display::register_display_bus(self.display);
        crate::storage::register_storage_bus(self.storage);
        crate::trainer::register_trainer_driver(self.trainer);
        crate::rf::spi::register_rf_bus(self.rf_bus);
        crate::usb::register_usb_driver(self.usb);
        crate::adc::register_adc_driver(self.adc);
        crate::boot::register_key_driver(self.keys);
        crate::uart::register_serial_port(self.serial);
        if let Some(p) = self.power {
            register_power_driver(p);
        }
        if let Some(t) = self.touch {
            register_touch_driver(t);
        }
        if let Some(a) = self.audio {
            #[cfg(any(feature = "voice-audio", test))]
            crate::audio::register_audio_output(a);
            #[cfg(not(any(feature = "voice-audio", test)))]
            let _ = a;
        }
    }

    /// Construct a dummy PlatformContext backed by static Null drivers (for unit testing).
    pub fn null_context() -> Self {
        static mut NULL_SYS: NullSystemDriver = NullSystemDriver;
        static mut NULL_TONE: NullToneOutput = NullToneOutput;
        static mut NULL_DISP: NullDisplayBus = NullDisplayBus;
        static mut NULL_STORE: NullStorageBus = NullStorageBus;
        static mut NULL_TRAIN: NullTrainerDriver = NullTrainerDriver;
        static mut NULL_RF: NullRfBus = NullRfBus;
        static mut NULL_USB: NullUsbDriver = NullUsbDriver;
        static mut NULL_ADC: NullAdcDriver = NullAdcDriver;
        static mut NULL_KEYS: NullKeyDriver = NullKeyDriver;
        static mut NULL_SERIAL: NullSerialPort = NullSerialPort;
        static mut NULL_POWER: NullPowerDriver = NullPowerDriver;
        static mut NULL_TOUCH: NullTouchDriver = NullTouchDriver;
        static mut NULL_WDG: NullWatchdog = NullWatchdog;
        static mut NULL_AUDIO: NullAudioOutput = NullAudioOutput;

        unsafe {
            Self {
                system: &mut NULL_SYS,
                tone: &mut NULL_TONE,
                display: &mut NULL_DISP,
                storage: &mut NULL_STORE,
                trainer: &mut NULL_TRAIN,
                rf_bus: &mut NULL_RF,
                usb: &mut NULL_USB,
                adc: &mut NULL_ADC,
                keys: &mut NULL_KEYS,
                serial: &mut NULL_SERIAL,
                power: Some(&mut NULL_POWER),
                touch: Some(&mut NULL_TOUCH),
                watchdog: Some(&mut NULL_WDG),
                audio: Some(&mut NULL_AUDIO),
            }
        }
    }
}
