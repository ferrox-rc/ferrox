//! Hardware USART drivers for CRSF / ExpressLRS on STM32F072.

use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
#[cfg(feature = "usb-passthrough")]
use ferrox_core::hal::SerialFraming;
use ferrox_core::hal::{SerialDuplex, SerialPort, SerialRouteConfig};
use stm32f0xx_hal::pac::{self, interrupt};

/// RM0091 §27.8.2 (`USART_CR2`): 2 stop bits (`STOP[1:0] = 10` at bits 13:12),
/// plus hardware RX/TX pin inversion (`RXINV` bit 16, `TXINV` bit 17; written while `UE = 0`).
#[inline(always)]
const fn f0_cr2_bits(baud_idx: u8, inverted: bool) -> u32 {
    let stop_bits = if baud_idx == 5 { 2u32 << 12 } else { 0u32 };
    let inv_bits = if inverted {
        (1u32 << 16) | (1u32 << 17)
    } else {
        0u32
    };
    stop_bits | inv_bits
}

#[inline(always)]
#[cfg(feature = "usb-passthrough")]
const fn f0_framing_cr_bits(framing: SerialFraming) -> (u32, u32) {
    match framing {
        SerialFraming::Format8N1 => (0u32, 0u32),
        SerialFraming::Format8E2 => ((1 << 12) | (1 << 10), 2 << 12),
        SerialFraming::Format8E1 => ((1 << 12) | (1 << 10), 0u32),
        SerialFraming::Format8O1 => ((1 << 12) | (1 << 10) | (1 << 9), 0u32),
    }
}

const RX_BUF_SIZE: usize = 256;
const TX_BUF_SIZE: usize = 64;

const DMA_CCR_EN: u32 = 1 << 0;
const DMA_CCR_DIR: u32 = 1 << 4;
const DMA_CCR_CIRC: u32 = 1 << 5;
const DMA_CCR_MINC: u32 = 1 << 7;

static mut RX_DMA_BUF: [u8; RX_BUF_SIZE] = [0; RX_BUF_SIZE];
static mut TX_DMA_BUF: [u8; TX_BUF_SIZE] = [0; TX_BUF_SIZE];
static I6X_RX_TAIL: AtomicUsize = AtomicUsize::new(0);
static I6X_TX_BUSY: AtomicBool = AtomicBool::new(false);

static I6S_RX_TAIL: AtomicUsize = AtomicUsize::new(0);
static I6S_TX_BUSY: AtomicBool = AtomicBool::new(false);

/// USART2 CRSF / MPM / DSM driver for FlySky FS-i6X (PD5 TX / PA15 RX, PC13 Power).
pub struct I6xSerialPort {
    active_high: bool,
    power_on: bool,
    half_duplex: bool,
}

impl I6xSerialPort {
    pub const fn new() -> Self {
        Self {
            active_high: true,
            power_on: false,
            half_duplex: false,
        }
    }

    unsafe fn apply_power_pin(&self) {
        let pin_high = if self.active_high {
            self.power_on
        } else {
            !self.power_on
        };

        let gpioc = &*pac::GPIOC::ptr();
        if pin_high {
            gpioc.bsrr.write(|w| w.bs13().set_bit());
        } else {
            gpioc.bsrr.write(|w| w.br13().set_bit());
        }
    }

    fn configure_uart(&mut self, enabled: bool, baud_idx: u8, half_duplex: bool, inverted: bool) {
        self.half_duplex = half_duplex;
        unsafe {
            let rcc = &*pac::RCC::ptr();
            let usart2 = &*pac::USART2::ptr();
            let dma = &*pac::DMA1::ptr();
            let syscfg = &*pac::SYSCFG::ptr();
            let gpiod = &*pac::GPIOD::ptr();
            let gpioa = &*pac::GPIOA::ptr();

            if !enabled {
                cortex_m::peripheral::NVIC::mask(pac::Interrupt::USART2);
                usart2.cr1.write(|w| w.bits(0));
                rcc.apb1enr.modify(|r, w| w.bits(r.bits() & !(1 << 17)));
                dma.ch6.cr.write(|w| w.bits(0));
                dma.ch7.cr.write(|w| w.bits(0));
                gpiod.moder.modify(|_, w| w.moder5().input());
                gpiod.otyper.modify(|_, w| w.ot5().push_pull());
                gpioa.moder.modify(|_, w| w.moder15().input());
                I6X_TX_BUSY.store(false, Ordering::Release);
                return;
            }

            rcc.ahbenr
                .modify(|r, w| w.bits(r.bits() | (1 << 0) | (1 << 17) | (1 << 20)));
            let _ = rcc.ahbenr.read().bits();
            rcc.apb1enr.modify(|r, w| w.bits(r.bits() | (1 << 17)));
            let _ = rcc.apb1enr.read().bits();
            rcc.apb2enr.modify(|r, w| w.bits(r.bits() | (1 << 0)));
            let _ = rcc.apb2enr.read().bits();

            // RM0091 §9.1.1: SYSCFG_CFGR1 bit 25 (USART2_DMA_RMP) remaps
            // USART2_RX -> DMA1 Ch6 and USART2_TX -> DMA1 Ch7.
            syscfg.cfgr1.modify(|_, w| w.usart2_dma_rmp().remapped());

            gpiod.moder.modify(|_, w| w.moder5().alternate());
            gpiod.ospeedr.modify(|_, w| w.ospeedr5().high_speed());
            gpiod.afrl.modify(|_, w| w.afrl5().af0());

            if half_duplex {
                gpiod.otyper.modify(|_, w| w.ot5().open_drain());
                gpiod.pupdr.modify(|_, w| w.pupdr5().pull_up());
                gpioa.moder.modify(|_, w| w.moder15().input());
            } else {
                gpiod.otyper.modify(|_, w| w.ot5().push_pull());
                gpiod.pupdr.modify(|_, w| w.pupdr5().floating());

                gpioa.moder.modify(|_, w| w.moder15().alternate());
                // Match RX idle bias to polarity: pull-down when RXINV=1 (idle LOW), pull-up otherwise.
                if inverted {
                    gpioa.pupdr.modify(|_, w| w.pupdr15().pull_down());
                } else {
                    gpioa.pupdr.modify(|_, w| w.pupdr15().pull_up());
                }
                gpioa.afrh.modify(|_, w| w.afrh15().af1());
            }

            // Disable USART (UE = 0) before writing OVER8, BRR, CR2 (STOP/RXINV/TXINV), and CR3.
            // RM0091 §27.8.1: OVER8 can only be written while UE = 0, before BRR and enabling UE.
            usart2.cr1.write(|w| w.bits(0));

            let (brr, over8) = ferrox_core::uart::route_brr_for_clock(48_000_000, baud_idx);
            let over8_bit = if over8 { 1u32 << 15 } else { 0u32 };
            if over8 {
                usart2.cr1.write(|w| w.bits(over8_bit));
            }
            usart2.brr.write(|w| w.bits(brr as u32));

            // CR2: STOP bits (13:12) + optional hardware RXINV (16) / TXINV (17)
            usart2.cr2.write(|w| w.bits(f0_cr2_bits(baud_idx, inverted)));

            if half_duplex {
                usart2.cr3.write(|w| w.bits((1 << 3) | (1 << 6) | (1 << 7)));
            } else {
                usart2.cr3.write(|w| w.bits((1 << 6) | (1 << 7)));
            }

            // RX DMA (Channel 6)
            dma.ch6.cr.write(|w| w.bits(0));
            dma.ch6
                .par
                .write(|w| w.bits(core::ptr::addr_of!(usart2.rdr) as u32));
            dma.ch6.mar.write(|w| w.bits(RX_DMA_BUF.as_ptr() as u32));
            dma.ch6.ndtr.write(|w| w.bits(RX_BUF_SIZE as u32));
            dma.ch6
                .cr
                .write(|w| w.bits(DMA_CCR_CIRC | DMA_CCR_MINC | DMA_CCR_EN));

            // TX DMA (Channel 7)
            dma.ch7.cr.write(|w| w.bits(0));
            dma.ch7
                .par
                .write(|w| w.bits(core::ptr::addr_of!(usart2.tdr) as u32));
            dma.ch7.mar.write(|w| w.bits(TX_DMA_BUF.as_ptr() as u32));

            I6X_RX_TAIL.store(0, Ordering::Release);
            I6X_TX_BUSY.store(false, Ordering::Release);

            usart2.icr.write(|w| w.bits(0x0012_1B5F));

            cortex_m::peripheral::NVIC::unpend(pac::Interrupt::USART2);
            let mut cp = cortex_m::peripheral::Peripherals::steal();
            cp.NVIC.set_priority(pac::Interrupt::USART2, 0x40);
            cortex_m::peripheral::NVIC::unmask(pac::Interrupt::USART2);

            // Enable USART, TX, RX, TCIE (+ OVER8 if required)
            // If baud_idx == 5 (100k 8E2): M0=1 (bit 12, 9 data bits), PCE=1 (bit 10, parity enable), PS=0 (even parity)
            let cr1_flags = if baud_idx == 5 {
                (1 << 0) | (1 << 2) | (1 << 3) | (1 << 6) | (1 << 10) | (1 << 12)
            } else {
                (1 << 0) | (1 << 2) | (1 << 3) | (1 << 6)
            };
            usart2.cr1.write(|w| w.bits(over8_bit | cr1_flags));
        }
    }
}

impl Default for I6xSerialPort {
    fn default() -> Self {
        Self::new()
    }
}

impl SerialPort for I6xSerialPort {
    fn init(&mut self, active_high: bool) {
        self.active_high = active_high;
        self.power_on = false;

        unsafe {
            let rcc = &*pac::RCC::ptr();
            let gpioc = &*pac::GPIOC::ptr();

            rcc.ahbenr.modify(|r, w| w.bits(r.bits() | (1 << 19)));
            let _ = rcc.ahbenr.read().bits();

            gpioc.moder.modify(|r, w| {
                let val = r.bits();
                w.bits((val & !(3 << 26)) | (1 << 26))
            });

            self.apply_power_pin();
        }
    }

    fn set_power_polarity(&mut self, active_high: bool) {
        self.active_high = active_high;
        unsafe {
            self.apply_power_pin();
        }
    }

    fn set_module_power(&mut self, enabled: bool) {
        self.power_on = enabled;
        unsafe {
            self.apply_power_pin();
        }
    }

    fn set_uart_enabled(&mut self, enabled: bool, baud_idx: u8, half_duplex: bool) {
        self.configure_uart(enabled, baud_idx, half_duplex, false);
    }

    fn configure_route(&mut self, enabled: bool, cfg: SerialRouteConfig) {
        let half_duplex = cfg.duplex == SerialDuplex::HalfDuplexSport;
        self.configure_uart(enabled, cfg.baud_idx, half_duplex, cfg.tx_inverted);
        self.set_module_power(enabled);
    }

    #[cfg(feature = "usb-passthrough")]
    fn configure_passthrough(
        &mut self,
        enabled: bool,
        _external_bay: bool,
        half_duplex_sport: bool,
        baud_rate: u32,
        framing: SerialFraming,
    ) {
        self.set_uart_enabled(enabled, 0, half_duplex_sport);
        if !enabled {
            return;
        }
        let baud = baud_rate.clamp(9_600, 2_000_000);
        let (brr, over8) = ferrox_core::uart::compute_usart_brr(48_000_000, baud);
        let over8_bit = if over8 { 1u32 << 15 } else { 0u32 };
        let (cr1_extra, cr2_extra) = f0_framing_cr_bits(framing);
        unsafe {
            let usart2 = &*pac::USART2::ptr();
            usart2.cr1.write(|w| w.bits(0));
            if over8 {
                usart2.cr1.write(|w| w.bits(over8_bit));
            }
            usart2.brr.write(|w| w.bits(brr as u32));
            usart2.cr2.write(|w| w.bits(cr2_extra));
            usart2.cr1.write(|w| {
                w.bits(over8_bit | (1 << 0) | (1 << 2) | (1 << 3) | (1 << 6) | cr1_extra)
            });
        }
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        if bytes.is_empty() || bytes.len() > TX_BUF_SIZE {
            return;
        }

        unsafe {
            let usart2 = &*pac::USART2::ptr();
            let dma = &*pac::DMA1::ptr();

            let mut timeout = 200_000u32;
            while I6X_TX_BUSY.load(Ordering::Acquire) && timeout > 0 {
                timeout -= 1;
            }
            if I6X_TX_BUSY.load(Ordering::Acquire) {
                return;
            }

            I6X_TX_BUSY.store(true, Ordering::Release);

            if self.half_duplex {
                usart2.cr1.modify(|r, w| w.bits(r.bits() & !(1 << 2)));
            }

            usart2.icr.write(|w| w.tccf().clear());

            TX_DMA_BUF[..bytes.len()].copy_from_slice(bytes);

            dma.ch7.cr.write(|w| w.bits(0));
            dma.ifcr.write(|w| w.bits(0x0F << 24));
            dma.ch7.ndtr.write(|w| w.bits(bytes.len() as u32));
            dma.ch7
                .cr
                .write(|w| w.bits(DMA_CCR_DIR | DMA_CCR_MINC | DMA_CCR_EN));
        }
    }

    fn read_byte(&mut self) -> Option<u8> {
        unsafe {
            let usart2 = &*pac::USART2::ptr();
            if usart2.isr.read().ore().bit_is_set() {
                usart2.icr.write(|w| w.orecf().clear());
            }

            let dma = &*pac::DMA1::ptr();
            let remaining = dma.ch6.ndtr.read().bits() as usize;
            let head = (RX_BUF_SIZE - remaining) & (RX_BUF_SIZE - 1);
            let tail = I6X_RX_TAIL.load(Ordering::Relaxed);

            if tail == head {
                None
            } else {
                let byte = core::ptr::read_volatile(&RX_DMA_BUF[tail]);
                I6X_RX_TAIL.store((tail + 1) & (RX_BUF_SIZE - 1), Ordering::Release);
                Some(byte)
            }
        }
    }
}

#[interrupt]
fn USART2() {
    unsafe {
        let usart2 = &*pac::USART2::ptr();
        let isr = usart2.isr.read();

        if isr.ore().bit_is_set() {
            usart2.icr.write(|w| w.orecf().clear());
        }

        if isr.tc().bit_is_set() {
            usart2.icr.write(|w| w.tccf().clear());
            usart2.cr1.modify(|r, w| w.bits(r.bits() | (1 << 2)));
            I6X_TX_BUSY.store(false, Ordering::Release);
        }

        if isr.idle().bit_is_set() {
            usart2.icr.write(|w| w.idlecf().clear());
        }
    }
}

/// USART1 CRSF / MPM / DSM driver for FlySky FS-i6S (PB6 TX / PB7 RX, PF6 Power).
pub struct I6sSerialPort {
    active_high: bool,
    power_on: bool,
    half_duplex: bool,
}

impl I6sSerialPort {
    pub const fn new() -> Self {
        Self {
            active_high: true,
            power_on: false,
            half_duplex: false,
        }
    }

    unsafe fn apply_power_pin(&self) {
        let pin_high = if self.active_high {
            self.power_on
        } else {
            !self.power_on
        };

        let gpiof = &*pac::GPIOF::ptr();
        if pin_high {
            gpiof.bsrr.write(|w| w.bits(1 << 6));
        } else {
            gpiof.bsrr.write(|w| w.bits(1 << (6 + 16)));
        }
    }

    fn configure_uart(&mut self, enabled: bool, baud_idx: u8, half_duplex: bool, inverted: bool) {
        self.half_duplex = half_duplex;
        unsafe {
            let rcc = &*pac::RCC::ptr();
            let usart1 = &*pac::USART1::ptr();
            let dma = &*pac::DMA1::ptr();
            let gpiob = &*pac::GPIOB::ptr();

            if !enabled {
                cortex_m::peripheral::NVIC::mask(pac::Interrupt::USART1);
                usart1.cr1.write(|w| w.bits(0));
                rcc.apb2enr.modify(|r, w| w.bits(r.bits() & !(1 << 14)));
                dma.ch3.cr.write(|w| w.bits(0));
                dma.ch2.cr.write(|w| w.bits(0));
                gpiob.moder.modify(|_, w| w.moder6().input().moder7().input());
                gpiob.otyper.modify(|_, w| w.ot6().push_pull());
                I6S_TX_BUSY.store(false, Ordering::Release);
                return;
            }

            rcc.ahbenr
                .modify(|r, w| w.bits(r.bits() | (1 << 0) | (1 << 18)));
            let _ = rcc.ahbenr.read().bits();
            rcc.apb2enr.modify(|r, w| w.bits(r.bits() | (1 << 14)));
            let _ = rcc.apb2enr.read().bits();

            // PB6 = AF0 (USART1_TX), high speed
            gpiob.moder.modify(|_, w| w.moder6().alternate());
            gpiob.ospeedr.modify(|_, w| w.ospeedr6().high_speed());
            gpiob.afrl.modify(|_, w| w.afrl6().af0());

            if half_duplex {
                gpiob.otyper.modify(|_, w| w.ot6().open_drain());
                gpiob.pupdr.modify(|_, w| w.pupdr6().pull_up());
                gpiob.moder.modify(|_, w| w.moder7().input());
            } else {
                gpiob.otyper.modify(|_, w| w.ot6().push_pull());
                gpiob.pupdr.modify(|_, w| w.pupdr6().floating());

                gpiob.moder.modify(|_, w| w.moder7().alternate());
                // Match RX idle bias to polarity: pull-down when RXINV=1 (idle LOW), pull-up otherwise.
                if inverted {
                    gpiob.pupdr.modify(|_, w| w.pupdr7().pull_down());
                } else {
                    gpiob.pupdr.modify(|_, w| w.pupdr7().pull_up());
                }
                gpiob.afrl.modify(|_, w| w.afrl7().af0());
            }

            // Disable USART (UE = 0) before writing OVER8, BRR, CR2 (STOP/RXINV/TXINV), and CR3.
            // RM0091 §27.8.1: OVER8 can only be written while UE = 0, before BRR and enabling UE.
            usart1.cr1.write(|w| w.bits(0));

            let (brr, over8) = ferrox_core::uart::route_brr_for_clock(48_000_000, baud_idx);
            let over8_bit = if over8 { 1u32 << 15 } else { 0u32 };
            if over8 {
                usart1.cr1.write(|w| w.bits(over8_bit));
            }
            usart1.brr.write(|w| w.bits(brr as u32));

            // CR2: STOP bits (13:12) + optional hardware RXINV (16) / TXINV (17)
            usart1.cr2.write(|w| w.bits(f0_cr2_bits(baud_idx, inverted)));

            if half_duplex {
                usart1.cr3.write(|w| w.bits((1 << 3) | (1 << 6) | (1 << 7)));
            } else {
                usart1.cr3.write(|w| w.bits((1 << 6) | (1 << 7)));
            }

            // RX DMA (Channel 3 for USART1_RX)
            dma.ch3.cr.write(|w| w.bits(0));
            dma.ch3
                .par
                .write(|w| w.bits(core::ptr::addr_of!(usart1.rdr) as u32));
            dma.ch3.mar.write(|w| w.bits(RX_DMA_BUF.as_ptr() as u32));
            dma.ch3.ndtr.write(|w| w.bits(RX_BUF_SIZE as u32));
            dma.ch3
                .cr
                .write(|w| w.bits(DMA_CCR_CIRC | DMA_CCR_MINC | DMA_CCR_EN));

            // TX DMA (Channel 2 for USART1_TX)
            dma.ch2.cr.write(|w| w.bits(0));
            dma.ch2
                .par
                .write(|w| w.bits(core::ptr::addr_of!(usart1.tdr) as u32));
            dma.ch2.mar.write(|w| w.bits(TX_DMA_BUF.as_ptr() as u32));

            I6S_RX_TAIL.store(0, Ordering::Release);
            I6S_TX_BUSY.store(false, Ordering::Release);

            usart1.icr.write(|w| w.bits(0x0012_1B5F));

            cortex_m::peripheral::NVIC::unpend(pac::Interrupt::USART1);
            let mut cp = cortex_m::peripheral::Peripherals::steal();
            cp.NVIC.set_priority(pac::Interrupt::USART1, 0x40);
            cortex_m::peripheral::NVIC::unmask(pac::Interrupt::USART1);

            // Enable USART, TX, RX, TCIE (+ OVER8 if required)
            // If baud_idx == 5 (100k 8E2): M0=1 (bit 12, 9 data bits), PCE=1 (bit 10, parity enable), PS=0 (even parity)
            let cr1_flags = if baud_idx == 5 {
                (1 << 0) | (1 << 2) | (1 << 3) | (1 << 6) | (1 << 10) | (1 << 12)
            } else {
                (1 << 0) | (1 << 2) | (1 << 3) | (1 << 6)
            };
            usart1.cr1.write(|w| w.bits(over8_bit | cr1_flags));
        }
    }
}

impl Default for I6sSerialPort {
    fn default() -> Self {
        Self::new()
    }
}

impl SerialPort for I6sSerialPort {
    fn init(&mut self, active_high: bool) {
        self.active_high = active_high;
        self.power_on = false;

        unsafe {
            let rcc = &*pac::RCC::ptr();
            let gpiof = &*pac::GPIOF::ptr();

            rcc.ahbenr.modify(|r, w| w.bits(r.bits() | (1 << 22)));
            let _ = rcc.ahbenr.read().bits();

            gpiof.moder.modify(|r, w| {
                let val = r.bits();
                w.bits((val & !(3 << 12)) | (1 << 12))
            });

            self.apply_power_pin();
        }
    }

    fn set_power_polarity(&mut self, active_high: bool) {
        self.active_high = active_high;
        unsafe {
            self.apply_power_pin();
        }
    }

    fn set_module_power(&mut self, enabled: bool) {
        self.power_on = enabled;
        unsafe {
            self.apply_power_pin();
        }
    }

    fn set_uart_enabled(&mut self, enabled: bool, baud_idx: u8, half_duplex: bool) {
        self.configure_uart(enabled, baud_idx, half_duplex, false);
    }

    fn configure_route(&mut self, enabled: bool, cfg: SerialRouteConfig) {
        let half_duplex = cfg.duplex == SerialDuplex::HalfDuplexSport;
        self.configure_uart(enabled, cfg.baud_idx, half_duplex, cfg.tx_inverted);
        self.set_module_power(enabled);
    }

    #[cfg(feature = "usb-passthrough")]
    fn configure_passthrough(
        &mut self,
        enabled: bool,
        _external_bay: bool,
        half_duplex_sport: bool,
        baud_rate: u32,
        framing: SerialFraming,
    ) {
        self.set_uart_enabled(enabled, 0, half_duplex_sport);
        if !enabled {
            return;
        }
        let baud = baud_rate.clamp(9_600, 2_000_000);
        let (brr, over8) = ferrox_core::uart::compute_usart_brr(48_000_000, baud);
        let over8_bit = if over8 { 1u32 << 15 } else { 0u32 };
        let (cr1_extra, cr2_extra) = f0_framing_cr_bits(framing);
        unsafe {
            let usart1 = &*pac::USART1::ptr();
            usart1.cr1.write(|w| w.bits(0));
            if over8 {
                usart1.cr1.write(|w| w.bits(over8_bit));
            }
            usart1.brr.write(|w| w.bits(brr as u32));
            usart1.cr2.write(|w| w.bits(cr2_extra));
            usart1.cr1.write(|w| {
                w.bits(over8_bit | (1 << 0) | (1 << 2) | (1 << 3) | (1 << 6) | cr1_extra)
            });
        }
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        if bytes.is_empty() || bytes.len() > TX_BUF_SIZE {
            return;
        }

        unsafe {
            let usart1 = &*pac::USART1::ptr();
            let dma = &*pac::DMA1::ptr();

            let mut timeout = 20_000u32;
            while I6S_TX_BUSY.load(Ordering::Acquire) && timeout > 0 {
                timeout -= 1;
            }

            I6S_TX_BUSY.store(true, Ordering::Release);

            if self.half_duplex {
                usart1.cr1.modify(|r, w| w.bits(r.bits() & !(1 << 2)));
            }

            usart1.icr.write(|w| w.tccf().clear());

            TX_DMA_BUF[..bytes.len()].copy_from_slice(bytes);

            dma.ch2.cr.write(|w| w.bits(0));
            dma.ifcr.write(|w| w.bits(0x0F << 4));
            dma.ch2.ndtr.write(|w| w.bits(bytes.len() as u32));
            dma.ch2
                .cr
                .write(|w| w.bits(DMA_CCR_DIR | DMA_CCR_MINC | DMA_CCR_EN));
        }
    }

    fn read_byte(&mut self) -> Option<u8> {
        unsafe {
            let usart1 = &*pac::USART1::ptr();
            if usart1.isr.read().ore().bit_is_set() {
                usart1.icr.write(|w| w.orecf().clear());
            }

            let dma = &*pac::DMA1::ptr();
            let remaining = dma.ch3.ndtr.read().bits() as usize;
            let head = (RX_BUF_SIZE - remaining) & (RX_BUF_SIZE - 1);
            let tail = I6S_RX_TAIL.load(Ordering::Relaxed);

            if tail == head {
                None
            } else {
                let byte = core::ptr::read_volatile(&RX_DMA_BUF[tail]);
                I6S_RX_TAIL.store((tail + 1) & (RX_BUF_SIZE - 1), Ordering::Release);
                Some(byte)
            }
        }
    }
}

#[interrupt]
fn USART1() {
    unsafe {
        let usart1 = &*pac::USART1::ptr();
        let isr = usart1.isr.read();

        if isr.ore().bit_is_set() {
            usart1.icr.write(|w| w.orecf().clear());
        }

        if isr.tc().bit_is_set() {
            usart1.icr.write(|w| w.tccf().clear());
            usart1.cr1.modify(|r, w| w.bits(r.bits() | (1 << 2)));
            I6S_TX_BUSY.store(false, Ordering::Release);
        }

        if isr.idle().bit_is_set() {
            usart1.icr.write(|w| w.idlecf().clear());
        }
    }
}
