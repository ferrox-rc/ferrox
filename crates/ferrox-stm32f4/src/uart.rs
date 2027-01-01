use core::marker::PhantomData;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use ferrox_core::hal::{SerialFraming, SerialPort};
use stm32f4::stm32f407 as pac;
use stm32f4::stm32f407::interrupt;

use crate::descriptor::{
    ExternalRfTxPin, InternalRfUart, PinDef, PocketHal, Port, Qx7HalDescriptor,
};

const RX_BUF_SIZE: usize = 256;
static mut RX_DMA_BUF: [u8; RX_BUF_SIZE] = [0; RX_BUF_SIZE];
static mut RX_TAIL: usize = 0;

/// Interrupt-driven RX ring buffer for `USART2` (External Bay Pin 5 telemetry / S.Port),
/// avoiding DMA1 Stream 5 conflict with DAC1 audio while preventing RX overruns during LCD draws.
static mut USART2_RX_BUF: [u8; RX_BUF_SIZE] = [0; RX_BUF_SIZE];
static USART2_RX_HEAD: AtomicUsize = AtomicUsize::new(0);
static USART2_RX_TAIL: AtomicUsize = AtomicUsize::new(0);

/// Max pulse transitions for a 35-byte extended MPM frame (`27B + 8B trailer = 350`, padded to `384`).
const SOFT_PULSE_BUF_SIZE: usize = 384;
static mut TIM8_PULSE_BUF: [u16; SOFT_PULSE_BUF_SIZE] = [0; SOFT_PULSE_BUF_SIZE];
static SOFT_TX_BUSY: AtomicBool = AtomicBool::new(false);

/// External bay S.Port direction control pin (`PD4` on STM32F4 Taranis / RadioMaster / Jumper).
const TELEMETRY_DIR_PIN: PinDef = PinDef::new(Port::D, 4);

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum BusMode {
    /// Internal RF module: `USART1` (`PB6` TX / `PB7` RX), DMA2 Stream 2 Ch 4, `INT_RF_PWR`.
    InternalUsart1,
    /// Internal RF module: `USART3` (`PB10` TX / `PB11` RX), DMA1 Stream 1 Ch 4, `INT_RF_PWR` (T-Pro V2 / T12).
    InternalUsart3,
    /// External JR/Nano bay CRSF Half-Duplex (Pins 3, 4, 5 `S.Port`):
    /// `USART2` (`PD5` TX / `PD6` RX) + `PD4` hardware direction toggle, `EXT_RF_PWR`.
    ExternalSportUsart2,
    /// External JR/Nano bay CRSF Full-Duplex (Pins 1, 2, 3, 4):
    /// `USART6` (`PC6` TX / `PC7` RX), DMA2 Stream 1 Ch 5, `EXT_RF_PWR`.
    ExternalFullUsart6,
    /// External JR/Nano bay MPM 4-in-1 / CC2500 / DSM (Pin 1 TX + Pin 5 RX):
    /// Inverted TX on `PC6` (`TIM8_CH1`) or `PA7` (`TIM8_CH1N`) + `DMA2_Stream1` Ch 7
    /// (or `USART6` on `PC6` if non-inverted), plus `USART2` RX on `PD6` (`PD4` held in RX mode).
    ExternalSplitMpm,
}

/// Multi-bus serial port driver for STM32F407 radios.
///
/// Supports internal RF (`USART1` or `USART3`) and all 5-pin JR/Nano external module bay configurations
/// (`USART2` Pin 5 S.Port half-duplex with `PD4` direction control, `USART6` Pin 1/2 full-duplex,
/// and split `TIM8_CH1`/`TIM8_CH1N` inverted TX on Pin 1 + `USART2` RX on Pin 5 for 4-in-1 / CC2500 / DSM).
pub struct Stm32f4SerialPort<H: Qx7HalDescriptor = PocketHal> {
    active: bool,
    route: u8,
    bus_mode: BusMode,
    tx_inverted: bool,
    framing: SerialFraming,
    active_high_polarity: bool,
    last_baud_idx: u8,
    last_half_duplex: bool,
    last_cfg: Option<ferrox_core::hal::SerialRouteConfig>,
    rx_bytes: u32,
    tx_errors: u32,
    _phantom: PhantomData<H>,
}

impl<H: Qx7HalDescriptor> Stm32f4SerialPort<H> {
    pub const fn new() -> Self {
        Self {
            active: false,
            route: 0,
            bus_mode: match H::INT_RF_UART {
                InternalRfUart::Usart1Pb6Pb7 => BusMode::InternalUsart1,
                InternalRfUart::Usart3Pb10Pb11 => BusMode::InternalUsart3,
            },
            tx_inverted: false,
            framing: SerialFraming::Format8N1,
            active_high_polarity: true,
            last_baud_idx: 1,
            last_half_duplex: false,
            last_cfg: None,
            rx_bytes: 0,
            tx_errors: 0,
            _phantom: PhantomData,
        }
    }

    #[inline(always)]
    fn set_sport_dir_tx() {
        if H::TELEMETRY_DIR_TX_HIGH {
            TELEMETRY_DIR_PIN.set_high();
        } else {
            TELEMETRY_DIR_PIN.set_low();
        }
    }

    #[inline(always)]
    fn set_sport_dir_rx() {
        if H::TELEMETRY_DIR_TX_HIGH {
            TELEMETRY_DIR_PIN.set_low();
        } else {
            TELEMETRY_DIR_PIN.set_high();
        }
    }

    /// Switch `PC6` alternate function between `AF3` (`TIM8_CH1`) and `AF8` (`USART6_TX`).
    /// No-op on boards where `PC6` is `INT_RF_PWR` (`ExternalRfTxPin::Tim8Ch1nPa7`).
    #[inline(always)]
    unsafe fn set_pc6_af(af: u32) {
        if H::EXT_RF_TX != ExternalRfTxPin::Usart6Pc6Pc7 {
            return;
        }
        let gpioc = &*pac::GPIOC::ptr();
        gpioc.afrl().modify(|r, w| {
            let mask = 0x0Fu32 << 24;
            w.bits((r.bits() & !mask) | ((af & 0x0F) << 24))
        });
    }

    /// Stop `TIM8` soft-serial TX and `DMA2_Stream1`, holding TX pin in `FORCED_INACTIVE`.
    unsafe fn stop_tim8_softserial() {
        cortex_m::peripheral::NVIC::mask(pac::Interrupt::DMA2_STREAM1);
        cortex_m::peripheral::NVIC::mask(pac::Interrupt::TIM8_UP_TIM13);

        let tim8 = &*pac::TIM8::ptr();
        let dma2 = &*pac::DMA2::ptr();

        tim8.cr1().write(|w| w.bits(0));
        tim8.dier().write(|w| w.bits(0));
        // OC1M = 0b100 (Forced Inactive -> OC1Ref = 0), OC1PE = 1
        tim8.ccmr1_output().write(|w| w.bits((0x04 << 4) | (1 << 3)));
        tim8.sr().write(|w| w.bits(0));

        let stream1 = &dma2.st(1);
        stream1.cr().write(|w| w.bits(0));
        let mut timeout = 50_000u32;
        while (stream1.cr().read().bits() & 0x01) != 0 && timeout > 0 {
            timeout -= 1;
        }
        dma2.lifcr().write(|w| w.bits(0x3D << 6));

        cortex_m::peripheral::NVIC::unpend(pac::Interrupt::DMA2_STREAM1);
        cortex_m::peripheral::NVIC::unpend(pac::Interrupt::TIM8_UP_TIM13);
        SOFT_TX_BUSY.store(false, Ordering::Release);
    }

    #[inline(always)]
    fn internal_bus_mode() -> BusMode {
        match H::INT_RF_UART {
            InternalRfUart::Usart1Pb6Pb7 => BusMode::InternalUsart1,
            InternalRfUart::Usart3Pb10Pb11 => BusMode::InternalUsart3,
        }
    }

    #[inline(always)]
    fn bus_mode_from_route(cfg: ferrox_core::hal::SerialRouteConfig) -> BusMode {
        if !cfg.external_bay {
            Self::internal_bus_mode()
        } else {
            match cfg.duplex {
                ferrox_core::hal::SerialDuplex::FullDuplex => {
                    if H::EXT_RF_TX == ExternalRfTxPin::Usart6Pc6Pc7 {
                        BusMode::ExternalFullUsart6
                    } else {
                        // Boards without USART6 on PC6/PC7 use Pin 5 S.Port half-duplex (USART2)
                        BusMode::ExternalSportUsart2
                    }
                }
                ferrox_core::hal::SerialDuplex::HalfDuplexSport => BusMode::ExternalSportUsart2,
                ferrox_core::hal::SerialDuplex::SplitTxPin1RxPin5 => BusMode::ExternalSplitMpm,
            }
        }
    }

    #[inline(always)]
    const fn framing_cr_bits(framing: SerialFraming) -> (u32, u32) {
        match framing {
            SerialFraming::Format8N1 => (0u32, 0u32),
            SerialFraming::Format8E2 => (
                (1 << 12) | (1 << 10), // M=1 (9-bit), PCE=1 (even parity)
                0x02 << 12,            // STOP=2 (2 stop bits)
            ),
            SerialFraming::Format8E1 => (
                (1 << 12) | (1 << 10), // M=1 (9-bit), PCE=1, PS=0 (even parity)
                0u32,                  // STOP=0 (1 stop bit)
            ),
            SerialFraming::Format8O1 => (
                (1 << 12) | (1 << 10) | (1 << 9), // M=1 (9-bit), PCE=1, PS=1 (odd parity)
                0u32,                             // STOP=0 (1 stop bit)
            ),
        }
    }

    /// Configure `USART3` (`PB10`/`PB11`, APB1 42 MHz) + `DMA1_Stream1` Ch 4 RX circular ring.
    unsafe fn enable_internal_usart3(
        brr_apb1: u32,
        over8_apb1: bool,
        cr1_extra: u32,
        cr2_extra: u32,
        hdsel: bool,
    ) {
        let usart3 = &*pac::USART3::ptr();
        let dma1 = &*pac::DMA1::ptr();

        // RM0090 §30.6.4: write OVER8 while UE = 0 before programming BRR and enabling UE.
        let over8_bit = if over8_apb1 { 1u32 << 15 } else { 0u32 };
        if over8_apb1 {
            usart3.cr1().write(|w| w.bits(over8_bit as u16));
        }
        usart3.cr2().write(|w| w.bits(cr2_extra as u16));
        let hdsel_bit = if hdsel { 1 << 3 } else { 0 };
        usart3.cr3().write(|w| w.bits((1 << 6) | hdsel_bit)); // DMAR (+ optional HDSEL)
        usart3.brr().write(|w| w.bits(brr_apb1 as u16));

        let stream1 = &dma1.st(1);
        stream1.cr().write(|w| w.bits(0));
        let mut dma_timeout = 50_000u32;
        while (stream1.cr().read().bits() & 0x01) != 0 && dma_timeout > 0 {
            dma_timeout -= 1;
        }
        // RM0090 §10.5.4: DMA1 Stream 1 flag clear bits in LIFCR = 0x3D << 6
        dma1.lifcr().write(|w| w.bits(0x3D << 6));
        stream1
            .par()
            .write(|w| w.bits(usart3.dr().as_ptr() as u32));
        stream1
            .m0ar()
            .write(|w| w.bits(core::ptr::addr_of_mut!(RX_DMA_BUF) as u32));
        stream1.ndtr().write(|w| w.bits(RX_BUF_SIZE as u32));
        // RM0090 Table 42: DMA1 Stream 1 Channel 4 = USART3_RX; MINC=1, CIRC=1, PL=01, EN=1
        stream1.cr().write(|w| {
            w.bits((4 << 25) | (0x01 << 16) | (1 << 10) | (1 << 8) | (1 << 0))
        });

        RX_TAIL = 0;
        usart3
            .cr1()
            .write(|w| w.bits((over8_bit | (1 << 13) | (1 << 3) | (1 << 2) | cr1_extra) as u16));
    }

    fn apply_passthrough_config(
        &mut self,
        enabled: bool,
        external_bay: bool,
        half_duplex_sport: bool,
        baud_rate: u32,
        framing: SerialFraming,
    ) {
        self.route = u8::from(external_bay);
        self.last_half_duplex = half_duplex_sport;
        self.tx_inverted = false;
        self.framing = framing;
        self.last_cfg = None;

        let usart1 = unsafe { &*pac::USART1::ptr() };
        let usart2 = unsafe { &*pac::USART2::ptr() };
        let usart3 = unsafe { &*pac::USART3::ptr() };
        let usart6 = unsafe { &*pac::USART6::ptr() };
        let dma1 = unsafe { &*pac::DMA1::ptr() };
        let dma2 = unsafe { &*pac::DMA2::ptr() };

        unsafe {
            Self::stop_tim8_softserial();
            cortex_m::peripheral::NVIC::mask(pac::Interrupt::USART2);
            cortex_m::peripheral::NVIC::unpend(pac::Interrupt::USART2);
            USART2_RX_HEAD.store(0, Ordering::Release);
            USART2_RX_TAIL.store(0, Ordering::Release);
            usart1.cr1().write(|w| w.bits(0));
            usart2.cr1().write(|w| w.bits(0));
            if H::INT_RF_UART == InternalRfUart::Usart3Pb10Pb11 {
                usart3.cr1().write(|w| w.bits(0));
                dma1.st(1).cr().write(|w| w.bits(0));
            }
            if H::EXT_RF_TX == ExternalRfTxPin::Usart6Pc6Pc7 {
                usart6.cr1().write(|w| w.bits(0));
            }
            dma2.st(2).cr().write(|w| w.bits(0));
            dma2.st(1).cr().write(|w| w.bits(0));
        }
        Self::set_sport_dir_rx();

        if !enabled {
            self.active = false;
            return;
        }

        let baud = baud_rate.clamp(9_600, 2_000_000);
        let (brr_apb2, over8_apb2) =
            ferrox_core::uart::compute_usart_brr(crate::chip::APB2_HZ, baud);
        let (brr_apb1, over8_apb1) =
            ferrox_core::uart::compute_usart_brr(crate::chip::APB1_HZ, baud);
        let over8_apb2_bit = if over8_apb2 { 1u32 << 15 } else { 0u32 };
        let over8_apb1_bit = if over8_apb1 { 1u32 << 15 } else { 0u32 };
        let brr_apb2 = brr_apb2 as u32;
        let brr_apb1 = brr_apb1 as u32;
        let (cr1_extra, cr2_extra) = Self::framing_cr_bits(framing);

        let mode = if !external_bay {
            Self::internal_bus_mode()
        } else if half_duplex_sport || H::EXT_RF_TX != ExternalRfTxPin::Usart6Pc6Pc7 {
            BusMode::ExternalSportUsart2
        } else {
            BusMode::ExternalFullUsart6
        };
        self.bus_mode = mode;

        unsafe {
            match mode {
                BusMode::InternalUsart1 => {
                    if over8_apb2 {
                        usart1.cr1().write(|w| w.bits(over8_apb2_bit as u16));
                    }
                    usart1.cr2().write(|w| w.bits(cr2_extra as u16));
                    usart1.cr3().write(|w| w.bits(1 << 6)); // DMAR, full-duplex
                    usart1.brr().write(|w| w.bits(brr_apb2 as u16));

                    let stream2 = &dma2.st(2);
                    let mut dma_timeout = 50_000u32;
                    while (stream2.cr().read().bits() & 0x01) != 0 && dma_timeout > 0 {
                        dma_timeout -= 1;
                    }
                    dma2.lifcr().write(|w| w.bits(0x3D << 16));
                    stream2
                        .par()
                        .write(|w| w.bits(usart1.dr().as_ptr() as u32));
                    stream2
                        .m0ar()
                        .write(|w| w.bits(core::ptr::addr_of_mut!(RX_DMA_BUF) as u32));
                    stream2.ndtr().write(|w| w.bits(RX_BUF_SIZE as u32));
                    stream2.cr().write(|w| {
                        w.bits((4 << 25) | (0x01 << 16) | (1 << 10) | (1 << 8) | (1 << 0))
                    });

                    RX_TAIL = 0;
                    usart1.cr1().write(|w| {
                        w.bits((over8_apb2_bit | (1 << 13) | (1 << 3) | (1 << 2) | cr1_extra) as u16)
                    });
                }
                BusMode::InternalUsart3 => {
                    Self::enable_internal_usart3(brr_apb1, over8_apb1, cr1_extra, cr2_extra, false);
                }
                BusMode::ExternalSportUsart2 => {
                    if over8_apb1 {
                        usart2.cr1().write(|w| w.bits(over8_apb1_bit as u16));
                    }
                    usart2.cr2().write(|w| w.bits(cr2_extra as u16));
                    usart2.cr3().write(|w| w.bits(1 << 11)); // ONEBIT = 1
                    usart2.brr().write(|w| w.bits(brr_apb1 as u16));
                    let _ = usart2.sr().read().bits();
                    let _ = usart2.dr().read().bits();
                    usart2.cr1().write(|w| {
                        w.bits(
                            (over8_apb1_bit | (1 << 13) | (1 << 5) | (1 << 3) | (1 << 2) | cr1_extra) as u16,
                        )
                    });
                    let mut cp = cortex_m::peripheral::Peripherals::steal();
                    cp.NVIC.set_priority(pac::Interrupt::USART2, 0x30);
                    cortex_m::peripheral::NVIC::unpend(pac::Interrupt::USART2);
                    cortex_m::peripheral::NVIC::unmask(pac::Interrupt::USART2);
                }
                BusMode::ExternalFullUsart6 => {
                    Self::set_pc6_af(8);
                    if over8_apb2 {
                        usart6.cr1().write(|w| w.bits(over8_apb2_bit as u16));
                    }
                    usart6.cr2().write(|w| w.bits(cr2_extra as u16));
                    usart6.cr3().write(|w| w.bits(1 << 6)); // DMAR
                    usart6.brr().write(|w| w.bits(brr_apb2 as u16));

                    let stream1 = &dma2.st(1);
                    let mut dma_timeout = 50_000u32;
                    while (stream1.cr().read().bits() & 0x01) != 0 && dma_timeout > 0 {
                        dma_timeout -= 1;
                    }
                    dma2.lifcr().write(|w| w.bits(0x3D << 6));
                    stream1
                        .par()
                        .write(|w| w.bits(usart6.dr().as_ptr() as u32));
                    stream1
                        .m0ar()
                        .write(|w| w.bits(core::ptr::addr_of_mut!(RX_DMA_BUF) as u32));
                    stream1.ndtr().write(|w| w.bits(RX_BUF_SIZE as u32));
                    stream1.cr().write(|w| {
                        w.bits((5 << 25) | (0x01 << 16) | (1 << 10) | (1 << 8) | (1 << 0))
                    });

                    RX_TAIL = 0;
                    usart6.cr1().write(|w| {
                        w.bits((over8_apb2_bit | (1 << 13) | (1 << 3) | (1 << 2) | cr1_extra) as u16)
                    });
                }
                BusMode::ExternalSplitMpm => {}
            }
        }
        self.active = true;
    }

    fn apply_route_config(
        &mut self,
        enabled: bool,
        cfg: ferrox_core::hal::SerialRouteConfig,
    ) {
        use ferrox_core::hal::SerialDuplex;

        self.last_baud_idx = cfg.baud_idx;
        self.last_half_duplex = matches!(cfg.duplex, SerialDuplex::HalfDuplexSport);
        self.route = u8::from(cfg.external_bay);
        self.tx_inverted = cfg.tx_inverted;
        self.framing = cfg.framing;
        self.last_cfg = Some(cfg);

        let usart1 = unsafe { &*pac::USART1::ptr() };
        let usart2 = unsafe { &*pac::USART2::ptr() };
        let usart3 = unsafe { &*pac::USART3::ptr() };
        let usart6 = unsafe { &*pac::USART6::ptr() };
        let tim8 = unsafe { &*pac::TIM8::ptr() };
        let dma1 = unsafe { &*pac::DMA1::ptr() };
        let dma2 = unsafe { &*pac::DMA2::ptr() };

        // Disable active USARTs, TIM8 soft-serial, USART2 RX IRQ, and DMA streams before reconfiguring
        unsafe {
            Self::stop_tim8_softserial();
            cortex_m::peripheral::NVIC::mask(pac::Interrupt::USART2);
            cortex_m::peripheral::NVIC::unpend(pac::Interrupt::USART2);
            USART2_RX_HEAD.store(0, Ordering::Release);
            USART2_RX_TAIL.store(0, Ordering::Release);
            usart1.cr1().write(|w| w.bits(0));
            usart2.cr1().write(|w| w.bits(0));
            if H::INT_RF_UART == InternalRfUart::Usart3Pb10Pb11 {
                usart3.cr1().write(|w| w.bits(0));
                dma1.st(1).cr().write(|w| w.bits(0));
            }
            if H::EXT_RF_TX == ExternalRfTxPin::Usart6Pc6Pc7 {
                usart6.cr1().write(|w| w.bits(0));
            }
            dma2.st(2).cr().write(|w| w.bits(0));
            dma2.st(1).cr().write(|w| w.bits(0));
        }
        Self::set_sport_dir_rx();

        if !enabled {
            self.active = false;
            return;
        }

        // APB2 = 60 MHz F205 / 84 MHz F407 (USART1, USART6);
        // APB1 = 30 MHz F205 / 42 MHz F407 (USART2, USART3).
        // Uses OVER8=0 whenever N>=16, and OVER8=1 with BRR[3]=0 for high rates
        // (e.g. F407 APB1 3.75M -> 0x13, 5.25M -> 0x10; F205 APB1 3.75M -> 0x10) per RM0090/RM0033.
        let (brr_apb2, over8_apb2) =
            ferrox_core::uart::route_brr_for_clock(crate::chip::APB2_HZ, cfg.baud_idx);
        let (brr_apb1, over8_apb1) =
            ferrox_core::uart::route_brr_for_clock(crate::chip::APB1_HZ, cfg.baud_idx);
        let over8_apb2_bit = if over8_apb2 { 1u32 << 15 } else { 0u32 };
        let over8_apb1_bit = if over8_apb1 { 1u32 << 15 } else { 0u32 };
        let brr_apb2 = brr_apb2 as u32;
        let brr_apb1 = brr_apb1 as u32;
        let (cr1_extra, cr2_extra) = Self::framing_cr_bits(cfg.framing);

        let mode = Self::bus_mode_from_route(cfg);
        self.bus_mode = mode;

        unsafe {
            match mode {
                BusMode::InternalUsart1 => {
                    if over8_apb2 {
                        usart1.cr1().write(|w| w.bits(over8_apb2_bit as u16));
                    }
                    usart1.cr2().write(|w| w.bits(cr2_extra as u16));
                    let hdsel = if self.last_half_duplex { 1 << 3 } else { 0 };
                    usart1.cr3().write(|w| w.bits((1 << 6) | hdsel));
                    usart1.brr().write(|w| w.bits(brr_apb2 as u16));

                    let stream2 = &dma2.st(2);
                    let mut dma_timeout = 50_000u32;
                    while (stream2.cr().read().bits() & 0x01) != 0 && dma_timeout > 0 {
                        dma_timeout -= 1;
                    }
                    dma2.lifcr().write(|w| w.bits(0x3D << 16)); // Clear Stream 2 flags
                    stream2
                        .par()
                        .write(|w| w.bits(usart1.dr().as_ptr() as u32));
                    stream2
                        .m0ar()
                        .write(|w| w.bits(core::ptr::addr_of_mut!(RX_DMA_BUF) as u32));
                    stream2.ndtr().write(|w| w.bits(RX_BUF_SIZE as u32));
                    // CHSEL = 4 (USART1_RX), MINC = 1, CIRC = 1, PL = 01, EN = 1
                    stream2.cr().write(|w| {
                        w.bits((4 << 25) | (0x01 << 16) | (1 << 10) | (1 << 8) | (1 << 0))
                    });

                    RX_TAIL = 0;
                    usart1.cr1().write(|w| {
                        w.bits((over8_apb2_bit | (1 << 13) | (1 << 3) | (1 << 2) | cr1_extra) as u16)
                    });
                }
                BusMode::InternalUsart3 => {
                    Self::enable_internal_usart3(
                        brr_apb1,
                        over8_apb1,
                        cr1_extra,
                        cr2_extra,
                        self.last_half_duplex,
                    );
                }
                BusMode::ExternalSportUsart2 => {
                    // External CRSF Half-Duplex on JR Pin 5 (S.Port):
                    // USART2 (PD5 TX / PD6 RX) with external PD4 direction buffer.
                    // ONEBIT=1 (RM0090 §30.6.6) tolerates slow S.Port transistor inverter edges;
                    // RXNEIE ISR feeds a 256-byte ring buffer (avoids DMA1 Stream 5 DAC1 conflict).
                    if over8_apb1 {
                        usart2.cr1().write(|w| w.bits(over8_apb1_bit as u16));
                    }
                    usart2.cr2().write(|w| w.bits(cr2_extra as u16));
                    usart2.cr3().write(|w| w.bits(1 << 11)); // ONEBIT = 1
                    usart2.brr().write(|w| w.bits(brr_apb1 as u16));
                    let _ = usart2.sr().read().bits();
                    let _ = usart2.dr().read().bits();
                    usart2.cr1().write(|w| {
                        w.bits(
                            (over8_apb1_bit | (1 << 13) | (1 << 5) | (1 << 3) | (1 << 2) | cr1_extra) as u16,
                        )
                    });
                    let mut cp = cortex_m::peripheral::Peripherals::steal();
                    cp.NVIC.set_priority(pac::Interrupt::USART2, 0x30);
                    cortex_m::peripheral::NVIC::unpend(pac::Interrupt::USART2);
                    cortex_m::peripheral::NVIC::unmask(pac::Interrupt::USART2);
                }
                BusMode::ExternalFullUsart6 => {
                    // External CRSF Full-Duplex on JR Pins 1/2: USART6 (PC6 TX / PC7 RX)
                    Self::set_pc6_af(8);
                    if over8_apb2 {
                        usart6.cr1().write(|w| w.bits(over8_apb2_bit as u16));
                    }
                    usart6.cr2().write(|w| w.bits(cr2_extra as u16));
                    usart6.cr3().write(|w| w.bits(1 << 6)); // DMAR
                    usart6.brr().write(|w| w.bits(brr_apb2 as u16));

                    let stream1 = &dma2.st(1);
                    let mut dma_timeout = 50_000u32;
                    while (stream1.cr().read().bits() & 0x01) != 0 && dma_timeout > 0 {
                        dma_timeout -= 1;
                    }
                    dma2.lifcr().write(|w| w.bits(0x3D << 6)); // Clear Stream 1 flags
                    stream1
                        .par()
                        .write(|w| w.bits(usart6.dr().as_ptr() as u32));
                    stream1
                        .m0ar()
                        .write(|w| w.bits(core::ptr::addr_of_mut!(RX_DMA_BUF) as u32));
                    stream1.ndtr().write(|w| w.bits(RX_BUF_SIZE as u32));
                    // CHSEL = 5 (USART6_RX), MINC = 1, CIRC = 1, PL = 01, EN = 1
                    stream1.cr().write(|w| {
                        w.bits((5 << 25) | (0x01 << 16) | (1 << 10) | (1 << 8) | (1 << 0))
                    });

                    RX_TAIL = 0;
                    usart6.cr1().write(|w| {
                        w.bits((over8_apb2_bit | (1 << 13) | (1 << 3) | (1 << 2) | cr1_extra) as u16)
                    });
                }
                BusMode::ExternalSplitMpm => {
                    // External MPM 4-in-1 / CC2500 / DSM:
                    // - Pin 1 TX: TIM8_CH1 (PC6, AF3) or TIM8_CH1N (PA7, AF3) + DMA2_Stream1 Ch 7
                    //   (or USART6 on PC6 if non-inverted and board has USART6).
                    // - Pin 5 RX (PD6): normal-polarity telemetry via USART2_RX (PD4 held in RX).
                    let use_tim8 = cfg.tx_inverted || H::EXT_RF_TX == ExternalRfTxPin::Tim8Ch1nPa7;
                    if use_tim8 {
                        Self::set_pc6_af(3); // AF3 = TIM8_CH1 (no-op on Tim8Ch1nPa7)

                        // TIM8 clock = TIM_APB2_HZ (120 MHz F205 / 168 MHz F407)
                        let psc: u32 = match cfg.baud_idx {
                            5 => (crate::chip::TIM_APB2_HZ / 1_600_000) - 1, // 16x 100,000 baud (74 F205 / 104 F407, 0.00% err)
                            6 => ((crate::chip::TIM_APB2_HZ + 921_600) / 1_843_200) - 1, // 16x 115,200 baud (64 F205 / 90 F407)
                            7 => (crate::chip::TIM_APB2_HZ / 2_000_000) - 1, // 16x 125,000 baud (59 F205 / 83 F407, 0.00% err)
                            _ => (crate::chip::TIM_APB2_HZ / 1_600_000) - 1,
                        };
                        tim8.cr1().write(|w| w.bits(0));
                        tim8.psc().write(|w| w.bits(psc));
                        tim8.arr().write(|w| w.bits(0xFFFF));
                        tim8.ccr1().write(|w| w.bits(0));
                        // OC1M = 0b100 (Forced Inactive -> OC1Ref = 0), OC1PE = 1
                        tim8.ccmr1_output()
                            .write(|w| w.bits((0x04 << 4) | (1 << 3)));
                        // RM0090 Table 93:
                        // - CH1 (PC6): CC1E=1, CC1P=0 -> OC1 = OC1Ref (idle LOW for inverted TX)
                        // - CH1N (PA7): CC1E=0, CC1NE=1 -> OC1N = OC1Ref XOR CC1NP
                        //   (CC1NP=0 -> idle LOW inverted TX; CC1NP=1 -> idle HIGH non-inverted TX)
                        let ccer_bits = match H::EXT_RF_TX {
                            ExternalRfTxPin::Usart6Pc6Pc7 => 1 << 0,
                            ExternalRfTxPin::Tim8Ch1nPa7 => {
                                if cfg.tx_inverted {
                                    1 << 2
                                } else {
                                    (1 << 2) | (1 << 3)
                                }
                            }
                        };
                        tim8.ccer().write(|w| w.bits(ccer_bits));
                        // MOE = 1 (Main Output Enable, required for advanced timer TIM8)
                        tim8.bdtr().write(|w| w.bits(1 << 15));
                        // Latch prescaler shadow register via UG, then clear UIF
                        tim8.egr().write(|w| w.bits(1 << 0));
                        tim8.sr().write(|w| w.bits(0));

                        // Unmask high-priority DMA2_Stream1 and TIM8_UP_TIM13 IRQs
                        let mut cp = cortex_m::peripheral::Peripherals::steal();
                        cp.NVIC.set_priority(pac::Interrupt::DMA2_STREAM1, 0x20);
                        cp.NVIC.set_priority(pac::Interrupt::TIM8_UP_TIM13, 0x20);
                        cortex_m::peripheral::NVIC::unpend(pac::Interrupt::DMA2_STREAM1);
                        cortex_m::peripheral::NVIC::unpend(pac::Interrupt::TIM8_UP_TIM13);
                        cortex_m::peripheral::NVIC::unmask(pac::Interrupt::DMA2_STREAM1);
                        cortex_m::peripheral::NVIC::unmask(pac::Interrupt::TIM8_UP_TIM13);
                    } else {
                        Self::set_pc6_af(8); // AF8 = USART6_TX
                        usart6.cr2().write(|w| w.bits(cr2_extra as u16));
                        usart6.cr3().write(|w| w.bits(0));
                        usart6.brr().write(|w| w.bits(brr_apb2 as u16));
                        usart6
                            .cr1()
                            .write(|w| w.bits(((1 << 13) | (1 << 3) | cr1_extra) as u16)); // UE | TE
                    }

                    // Pin 5 RX telemetry via USART2: ONEBIT=1 (RM0090 §30.6.6) ignores slow
                    // discrete S.Port inverter edges; RXNEIE ISR captures every byte without
                    // overruns during LCD draws.
                    usart2.cr2().write(|w| w.bits(cr2_extra as u16));
                    usart2.cr3().write(|w| w.bits(1 << 11)); // ONEBIT = 1
                    usart2.brr().write(|w| w.bits(brr_apb1 as u16));
                    let _ = usart2.sr().read().bits();
                    let _ = usart2.dr().read().bits();
                    usart2
                        .cr1()
                        .write(|w| w.bits(((1 << 13) | (1 << 5) | (1 << 2) | cr1_extra) as u16)); // UE | RXNEIE | RE
                    let mut cp = cortex_m::peripheral::Peripherals::steal();
                    cp.NVIC.set_priority(pac::Interrupt::USART2, 0x30);
                    cortex_m::peripheral::NVIC::unpend(pac::Interrupt::USART2);
                    cortex_m::peripheral::NVIC::unmask(pac::Interrupt::USART2);
                }
            }
        }

        self.active = true;
    }

    /// Transmit `bytes` via `TIM8_CH1`/`TIM8_CH1N` + `DMA2_Stream1` (Ch 7) soft-serial.
    fn try_write_tim8_inverted(&mut self, bytes: &[u8]) -> bool {
        if SOFT_TX_BUSY.load(Ordering::Acquire) {
            return false;
        }

        let pulse_len = unsafe {
            ferrox_core::uart::encode_softserial_pulses(bytes, self.framing, &mut TIM8_PULSE_BUF)
        };
        if pulse_len == 0 {
            return true;
        }

        SOFT_TX_BUSY.store(true, Ordering::Release);

        unsafe {
            let tim8 = &*pac::TIM8::ptr();
            let dma2 = &*pac::DMA2::ptr();
            let stream1 = &dma2.st(1);

            // Ensure DMA2 Stream 1 is disabled and flags cleared (RM0090 §10.3.17)
            stream1.cr().write(|w| w.bits(0));
            let mut timeout = 50_000u32;
            while (stream1.cr().read().bits() & 0x01) != 0 && timeout > 0 {
                timeout -= 1;
            }
            if timeout == 0 {
                SOFT_TX_BUSY.store(false, Ordering::Release);
                self.tx_errors = self.tx_errors.saturating_add(1);
                return false;
            }
            dma2.lifcr().write(|w| w.bits(0x3D << 6));

            stream1
                .par()
                .write(|w| w.bits(tim8.arr().as_ptr() as u32));
            stream1
                .m0ar()
                .write(|w| w.bits(core::ptr::addr_of!(TIM8_PULSE_BUF) as u32));
            stream1.ndtr().write(|w| w.bits(pulse_len as u32));

            // Prepare TIM8: CNT = 0xFFFF, ARR = 0xFFFF, CCR1 = 0, OC1M = TOGGLE (0b011).
            // On the first tick, CNT wraps 0xFFFF -> 0: UEV triggers DMA to load pulses[0]
            // into ARR while CNT == CCR1 == 0 toggles TX output (Start bit).
            tim8.cr1().write(|w| w.bits(0));
            tim8.dier().write(|w| w.bits(0));
            tim8.sr().write(|w| w.bits(0));
            tim8.ccr1().write(|w| w.bits(0));
            tim8.arr().write(|w| w.bits(0xFFFF));
            tim8.cnt().write(|w| w.bits(0xFFFF));
            tim8.ccmr1_output()
                .write(|w| w.bits((0x03 << 4) | (1 << 3))); // OC1M = TOGGLE, OC1PE = 1

            // Enable TIM8 Update DMA request (UDE, bit 8)
            tim8.dier().write(|w| w.bits(1 << 8));

            // CHSEL = 7 (TIM8_UP), PL = 11 (VeryHigh), MSIZE = 01 (16b), PSIZE = 01 (16b),
            // MINC = 1, DIR = 01 (M2P), TCIE = 1, EN = 1
            stream1.cr().write(|w| {
                w.bits(
                    (7 << 25)
                        | (0x03 << 16)
                        | (0x01 << 13)
                        | (0x01 << 11)
                        | (1 << 10)
                        | (0x01 << 6)
                        | (1 << 4)
                        | (1 << 0),
                )
            });

            // Start TIM8 counter
            tim8.cr1().write(|w| w.bits(1 << 0));
        }

        true
    }
}

impl<H: Qx7HalDescriptor> Default for Stm32f4SerialPort<H> {
    fn default() -> Self {
        Self::new()
    }
}

impl<H: Qx7HalDescriptor> SerialPort for Stm32f4SerialPort<H> {
    fn init(&mut self, active_high: bool) {
        self.active_high_polarity = active_high;
        let rcc = unsafe { &*pac::RCC::ptr() };
        let gpioa = unsafe { &*pac::GPIOA::ptr() };
        let gpiob = unsafe { &*pac::GPIOB::ptr() };
        let gpioc = unsafe { &*pac::GPIOC::ptr() };
        let gpiod = unsafe { &*pac::GPIOD::ptr() };

        unsafe {
            // Enable GPIOA..GPIOE, DMA1 (when USART3 used), DMA2 (AHB1)
            let dma1_bit = if H::INT_RF_UART == InternalRfUart::Usart3Pb10Pb11 {
                1 << 21
            } else {
                0
            };
            rcc.ahb1enr().modify(|r, w| {
                w.bits(
                    r.bits()
                        | (1 << 0) // GPIOA
                        | (1 << 1) // GPIOB
                        | (1 << 2) // GPIOC
                        | (1 << 3) // GPIOD
                        | (1 << 4) // GPIOE
                        | dma1_bit // DMA1
                        | (1 << 22), // DMA2
                )
            });
            let _ = rcc.ahb1enr().read().bits();

            // Enable TIM8 + USART1/USART6 (APB2 = 84 MHz; TIM8 clk = 168 MHz)
            let mut apb2_bits = 1 << 1; // TIM8
            if H::INT_RF_UART == InternalRfUart::Usart1Pb6Pb7 {
                apb2_bits |= 1 << 4; // USART1
            }
            if H::EXT_RF_TX == ExternalRfTxPin::Usart6Pc6Pc7 {
                apb2_bits |= 1 << 5; // USART6
            }
            rcc.apb2enr().modify(|r, w| w.bits(r.bits() | apb2_bits));
            let _ = rcc.apb2enr().read().bits();

            // Enable USART2 (+ USART3 when internal RF uses USART3) on APB1 (42 MHz)
            let mut apb1_bits = 1 << 17; // USART2
            if H::INT_RF_UART == InternalRfUart::Usart3Pb10Pb11 {
                apb1_bits |= 1 << 18; // USART3
            }
            rcc.apb1enr().modify(|r, w| w.bits(r.bits() | apb1_bits));
            let _ = rcc.apb1enr().read().bits();

            // Internal RF Boot pin (if present): GPIO Output, driven LOW (normal operation)
            if let Some(boot) = H::INT_RF_BOOTCMD {
                boot.enable_clock_and_output(false);
            }

            // Internal & External RF Power pins: GPIO Output, default OFF
            H::INT_RF_PWR.enable_clock_and_output(false);
            H::EXT_RF_PWR.enable_clock_and_output(false);

            // External S.Port direction pin (PD4): GPIO Output, default RX
            TELEMETRY_DIR_PIN.enable_clock_and_output(!H::TELEMETRY_DIR_TX_HIGH);

            // Configure Internal RF USART GPIOs without colliding with I2C1 (PB6/PB7) or I2C2 (PB10/PB11)
            match H::INT_RF_UART {
                InternalRfUart::Usart1Pb6Pb7 => {
                    // USART1: PB6 (TX), PB7 (RX, pull-up) -> AF7, Very High Speed
                    gpiob.moder().modify(|r, w| {
                        w.bits(
                            (r.bits() & !((0x03 << 12) | (0x03 << 14))) | (0x02 << 12) | (0x02 << 14),
                        )
                    });
                    gpiob
                        .ospeedr()
                        .modify(|r, w| w.bits(r.bits() | (0x03 << 12) | (0x03 << 14)));
                    gpiob
                        .pupdr()
                        .modify(|r, w| w.bits((r.bits() & !(0x03 << 14)) | (0x01 << 14)));
                    gpiob.afrl().modify(|r, w| {
                        let mask = (0x0F << 24) | (0x0F << 28);
                        let af7 = (0x07 << 24) | (0x07 << 28);
                        w.bits((r.bits() & !mask) | af7)
                    });
                }
                InternalRfUart::Usart3Pb10Pb11 => {
                    // USART3: PB10 (TX), PB11 (RX, pull-up) -> AF7, Very High Speed
                    gpiob.moder().modify(|r, w| {
                        w.bits(
                            (r.bits() & !((0x03 << 20) | (0x03 << 22))) | (0x02 << 20) | (0x02 << 22),
                        )
                    });
                    gpiob
                        .ospeedr()
                        .modify(|r, w| w.bits(r.bits() | (0x03 << 20) | (0x03 << 22)));
                    gpiob
                        .pupdr()
                        .modify(|r, w| w.bits((r.bits() & !(0x03 << 22)) | (0x01 << 22)));
                    gpiob.afrh().modify(|r, w| {
                        let mask = (0x0F << 8) | (0x0F << 12);
                        let af7 = (0x07 << 8) | (0x07 << 12);
                        w.bits((r.bits() & !mask) | af7)
                    });
                }
            }

            // Configure External Bay Pin 1 TX GPIOs without clobbering PC6 when PC6 is INT_RF_PWR
            match H::EXT_RF_TX {
                ExternalRfTxPin::Usart6Pc6Pc7 => {
                    // USART6/TIM8_CH1: PC6 (TX, AF8 or AF3), PC7 (RX, pull-up) -> Very High Speed
                    gpioc.moder().modify(|r, w| {
                        w.bits(
                            (r.bits() & !((0x03 << 12) | (0x03 << 14))) | (0x02 << 12) | (0x02 << 14),
                        )
                    });
                    gpioc
                        .ospeedr()
                        .modify(|r, w| w.bits(r.bits() | (0x03 << 12) | (0x03 << 14)));
                    gpioc
                        .pupdr()
                        .modify(|r, w| w.bits((r.bits() & !(0x03 << 14)) | (0x01 << 14)));
                    gpioc.afrl().modify(|r, w| {
                        let mask = (0x0F << 24) | (0x0F << 28);
                        let af8 = (0x08 << 24) | (0x08 << 28);
                        w.bits((r.bits() & !mask) | af8)
                    });
                }
                ExternalRfTxPin::Tim8Ch1nPa7 => {
                    // TIM8_CH1N: PA7 -> AF3, Very High Speed
                    gpioa
                        .moder()
                        .modify(|r, w| w.bits((r.bits() & !(0x03 << 14)) | (0x02 << 14)));
                    gpioa.ospeedr().modify(|r, w| w.bits(r.bits() | (0x03 << 14)));
                    gpioa
                        .afrl()
                        .modify(|r, w| w.bits((r.bits() & !(0x0F << 28)) | (0x03 << 28)));
                }
            }

            // Configure USART2 GPIOs: PD5 (TX), PD6 (RX, pull-up) -> AF7, Very High Speed
            gpiod.moder().modify(|r, w| {
                w.bits((r.bits() & !((0x03 << 10) | (0x03 << 12))) | (0x02 << 10) | (0x02 << 12))
            });
            gpiod
                .ospeedr()
                .modify(|r, w| w.bits(r.bits() | (0x03 << 10) | (0x03 << 12)));
            gpiod
                .pupdr()
                .modify(|r, w| w.bits((r.bits() & !(0x03 << 12)) | (0x01 << 12)));
            gpiod.afrl().modify(|r, w| {
                let mask = (0x0F << 20) | (0x0F << 24);
                let af7 = (0x07 << 20) | (0x07 << 24);
                w.bits((r.bits() & !mask) | af7)
            });
        }
    }

    fn set_power_polarity(&mut self, active_high: bool) {
        self.active_high_polarity = active_high;
    }

    fn set_port_route(&mut self, route: u8) {
        let new_route = if route != 0 { 1 } else { 0 };
        if self.route != new_route {
            let was_active = self.active;
            let b_idx = self.last_baud_idx;
            let hd = self.last_half_duplex;

            if was_active {
                self.set_uart_enabled(false, b_idx, hd);
                self.set_module_power(false);
            }

            self.route = new_route;

            if was_active {
                self.set_uart_enabled(true, b_idx, hd);
                self.set_module_power(true);
            }
        }
    }

    fn set_uart_enabled(&mut self, enabled: bool, baud_idx: u8, half_duplex: bool) {
        use ferrox_core::hal::{SerialDuplex, SerialRouteConfig};
        let external_bay = self.route != 0;
        let framing = if baud_idx == 5 {
            SerialFraming::Format8E2
        } else {
            SerialFraming::Format8N1
        };
        let duplex = if external_bay && (baud_idx == 5 || baud_idx == 6) {
            SerialDuplex::SplitTxPin1RxPin5
        } else if half_duplex {
            SerialDuplex::HalfDuplexSport
        } else {
            SerialDuplex::FullDuplex
        };
        let tx_inverted = duplex == SerialDuplex::SplitTxPin1RxPin5;
        self.apply_route_config(
            enabled,
            SerialRouteConfig {
                external_bay,
                baud_idx,
                framing,
                duplex,
                tx_inverted,
            },
        );
    }

    fn configure_route(&mut self, enabled: bool, cfg: ferrox_core::hal::SerialRouteConfig) {
        if self.active == enabled && self.last_cfg == Some(cfg) {
            return;
        }
        let target_route = u8::from(cfg.external_bay);
        if (self.route != target_route && self.active) || !enabled {
            self.set_module_power(false);
        }
        self.apply_route_config(enabled, cfg);
        self.set_module_power(enabled);
    }

    fn configure_passthrough(
        &mut self,
        enabled: bool,
        external_bay: bool,
        half_duplex_sport: bool,
        baud_rate: u32,
        framing: SerialFraming,
    ) {
        self.apply_passthrough_config(enabled, external_bay, half_duplex_sport, baud_rate, framing);
    }

    fn set_internal_boot_pin(&mut self, high: bool) {
        if let Some(boot) = H::INT_RF_BOOTCMD {
            if high {
                boot.set_high();
            } else {
                boot.set_low();
            }
        }
    }

    fn has_internal_boot_pin(&self) -> bool {
        H::INT_RF_BOOTCMD.is_some()
    }

    fn set_module_power(&mut self, enabled: bool) {
        if self.route == 0 {
            if enabled {
                H::INT_RF_PWR.set_high();
            } else {
                H::INT_RF_PWR.set_low();
            }
            if self.active_high_polarity {
                H::EXT_RF_PWR.set_low();
            } else {
                H::EXT_RF_PWR.set_high();
            }
        } else {
            if enabled {
                if self.active_high_polarity {
                    H::EXT_RF_PWR.set_high();
                } else {
                    H::EXT_RF_PWR.set_low();
                }
            } else if self.active_high_polarity {
                H::EXT_RF_PWR.set_low();
            } else {
                H::EXT_RF_PWR.set_high();
            }
            H::INT_RF_PWR.set_low();
        }
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        let _ = self.try_write_bytes(bytes);
    }

    fn try_write_bytes(&mut self, bytes: &[u8]) -> bool {
        if !self.active || bytes.is_empty() {
            return true;
        }

        match self.bus_mode {
            BusMode::InternalUsart1 => {
                let usart1 = unsafe { &*pac::USART1::ptr() };
                for &b in bytes {
                    let mut timeout = 300_000;
                    while (usart1.sr().read().bits() & (1 << 7)) == 0 && timeout > 0 {
                        timeout -= 1;
                    }
                    if timeout == 0 {
                        self.tx_errors = self.tx_errors.saturating_add(1);
                        return false;
                    }
                    unsafe {
                        let dr = usart1.dr().as_ptr() as *mut u8;
                        core::ptr::write_volatile(dr, b);
                    }
                }
                true
            }
            BusMode::InternalUsart3 => {
                let usart3 = unsafe { &*pac::USART3::ptr() };
                for &b in bytes {
                    let mut timeout = 300_000;
                    while (usart3.sr().read().bits() & (1 << 7)) == 0 && timeout > 0 {
                        timeout -= 1;
                    }
                    if timeout == 0 {
                        self.tx_errors = self.tx_errors.saturating_add(1);
                        return false;
                    }
                    unsafe {
                        let dr = usart3.dr().as_ptr() as *mut u8;
                        core::ptr::write_volatile(dr, b);
                    }
                }
                true
            }
            BusMode::ExternalSportUsart2 => {
                let usart2 = unsafe { &*pac::USART2::ptr() };
                // Pause RX/RXNEIE while PD4 drives TX so local echo never enters USART2_RX_BUF
                unsafe {
                    usart2
                        .cr1()
                        .modify(|r, w| w.bits(r.bits() & !((1 << 5) | (1 << 2))));
                }
                Self::set_sport_dir_tx();
                for &b in bytes {
                    let mut timeout = 300_000;
                    while (usart2.sr().read().bits() & (1 << 7)) == 0 && timeout > 0 {
                        timeout -= 1;
                    }
                    if timeout == 0 {
                        Self::set_sport_dir_rx();
                        unsafe {
                            usart2
                                .cr1()
                                .modify(|r, w| w.bits(r.bits() | (1 << 5) | (1 << 2)));
                        }
                        self.tx_errors = self.tx_errors.saturating_add(1);
                        return false;
                    }
                    unsafe {
                        let dr = usart2.dr().as_ptr() as *mut u8;
                        core::ptr::write_volatile(dr, b);
                    }
                }
                // Wait for Transmit Complete (TC, bit 6) before releasing Pin 5 back to RX
                let mut tc_timeout = 600_000;
                while (usart2.sr().read().bits() & (1 << 6)) == 0 && tc_timeout > 0 {
                    tc_timeout -= 1;
                }
                Self::set_sport_dir_rx();
                // Drain any residual RX byte and re-enable RE | RXNEIE
                while (usart2.sr().read().bits() & (1 << 5)) != 0 {
                    let _ = usart2.dr().read().bits();
                }
                unsafe {
                    usart2
                        .cr1()
                        .modify(|r, w| w.bits(r.bits() | (1 << 5) | (1 << 2)));
                }
                if tc_timeout == 0 {
                    self.tx_errors = self.tx_errors.saturating_add(1);
                    false
                } else {
                    true
                }
            }
            BusMode::ExternalSplitMpm
                if self.tx_inverted || H::EXT_RF_TX == ExternalRfTxPin::Tim8Ch1nPa7 =>
            {
                self.try_write_tim8_inverted(bytes)
            }
            BusMode::ExternalFullUsart6 | BusMode::ExternalSplitMpm => {
                let usart6 = unsafe { &*pac::USART6::ptr() };
                for &b in bytes {
                    let mut timeout = 300_000;
                    while (usart6.sr().read().bits() & (1 << 7)) == 0 && timeout > 0 {
                        timeout -= 1;
                    }
                    if timeout == 0 {
                        self.tx_errors = self.tx_errors.saturating_add(1);
                        return false;
                    }
                    unsafe {
                        let dr = usart6.dr().as_ptr() as *mut u8;
                        core::ptr::write_volatile(dr, b);
                    }
                }
                true
            }
        }
    }

    fn tx_error_count(&self) -> u32 {
        self.tx_errors
    }

    fn rx_byte_count(&self) -> u32 {
        self.rx_bytes
    }

    fn read_byte(&mut self) -> Option<u8> {
        if !self.active {
            return None;
        }

        let byte = match self.bus_mode {
            BusMode::InternalUsart1 => {
                let dma2 = unsafe { &*pac::DMA2::ptr() };
                let ndtr = dma2.st(2).ndtr().read().bits() as usize;
                let head = RX_BUF_SIZE.saturating_sub(ndtr) % RX_BUF_SIZE;
                unsafe {
                    if RX_TAIL != head {
                        let b = core::ptr::read_volatile(&RX_DMA_BUF[RX_TAIL]);
                        RX_TAIL = (RX_TAIL + 1) % RX_BUF_SIZE;
                        Some(b)
                    } else {
                        None
                    }
                }
            }
            BusMode::InternalUsart3 => {
                let dma1 = unsafe { &*pac::DMA1::ptr() };
                let ndtr = dma1.st(1).ndtr().read().bits() as usize;
                let head = RX_BUF_SIZE.saturating_sub(ndtr) % RX_BUF_SIZE;
                unsafe {
                    if RX_TAIL != head {
                        let b = core::ptr::read_volatile(&RX_DMA_BUF[RX_TAIL]);
                        RX_TAIL = (RX_TAIL + 1) % RX_BUF_SIZE;
                        Some(b)
                    } else {
                        None
                    }
                }
            }
            BusMode::ExternalFullUsart6 => {
                let dma2 = unsafe { &*pac::DMA2::ptr() };
                let ndtr = dma2.st(1).ndtr().read().bits() as usize;
                let head = RX_BUF_SIZE.saturating_sub(ndtr) % RX_BUF_SIZE;
                unsafe {
                    if RX_TAIL != head {
                        let b = core::ptr::read_volatile(&RX_DMA_BUF[RX_TAIL]);
                        RX_TAIL = (RX_TAIL + 1) % RX_BUF_SIZE;
                        Some(b)
                    } else {
                        None
                    }
                }
            }
            BusMode::ExternalSportUsart2 | BusMode::ExternalSplitMpm => {
                let tail = USART2_RX_TAIL.load(Ordering::Relaxed);
                let head = USART2_RX_HEAD.load(Ordering::Acquire);
                if tail != head {
                    let b = unsafe { core::ptr::read_volatile(&USART2_RX_BUF[tail]) };
                    USART2_RX_TAIL.store((tail + 1) & (RX_BUF_SIZE - 1), Ordering::Release);
                    Some(b)
                } else {
                    None
                }
            }
        };

        if byte.is_some() {
            self.rx_bytes = self.rx_bytes.wrapping_add(1);
        }
        byte
    }
}

/// USART2 RXNE ISR for External Bay Pin 5 telemetry (MPM 100k 8E2 and CRSF S.Port).
/// Drains every incoming byte into `USART2_RX_BUF` with zero DMA1 Stream 5 conflict.
#[interrupt]
fn USART2() {
    unsafe {
        let usart2 = &*pac::USART2::ptr();
        let sr = usart2.sr().read().bits();
        // Reading DR clears RXNE (bit 5) and any ORE/NE/FE error flags (RM0090 §30.6.1)
        if (sr & ((1 << 5) | (1 << 3) | (1 << 2) | (1 << 1))) != 0 {
            let b = (usart2.dr().read().bits() & 0xFF) as u8;
            if (sr & (1 << 5)) != 0 {
                let head = USART2_RX_HEAD.load(Ordering::Relaxed);
                let next = (head + 1) & (RX_BUF_SIZE - 1);
                if next != USART2_RX_TAIL.load(Ordering::Acquire) {
                    core::ptr::write_volatile(&mut USART2_RX_BUF[head], b);
                    USART2_RX_HEAD.store(next, Ordering::Release);
                }
            }
        }
    }
}

/// DMA2 Stream 1 Transfer Complete ISR for `TIM8_CH1` inverted soft-serial TX.
/// Switches `OC1M` to `PWM1` (`CCR1 = 0` -> `OC1Ref = 0` -> `PC6 = LOW`) and arms `TIM8`
/// update IRQ so `TIM8` stops cleanly at the end of the final stop bit with zero glitch.
#[interrupt]
fn DMA2_STREAM1() {
    unsafe {
        let dma2 = &*pac::DMA2::ptr();
        if (dma2.lisr().read().bits() & (1 << 11)) != 0 {
            dma2.lifcr().write(|w| w.bits(0x3D << 6));
            let tim8 = &*pac::TIM8::ptr();
            tim8.sr().write(|w| w.bits(0));
            // Switch OC1M from TOGGLE to PWM1 (0b110) with CCR1=0 -> holds OC1Ref=0 (PC6 LOW)
            tim8.ccr1().write(|w| w.bits(0));
            tim8.ccmr1_output()
                .write(|w| w.bits((0x06 << 4) | (1 << 3)));
            // Enable UIE (bit 0) and disable UDE (bit 8)
            tim8.dier().write(|w| w.bits(1 << 0));
        }
    }
}

/// TIM8 Update ISR: halts counter and forces `OC1M = FORCED_INACTIVE` (`PC6 = LOW`) once the
/// final stop bit finishes.
#[interrupt]
fn TIM8_UP_TIM13() {
    unsafe {
        let tim8 = &*pac::TIM8::ptr();
        if (tim8.sr().read().bits() & (1 << 0)) != 0 {
            tim8.sr().write(|w| w.bits(0));
            tim8.dier().write(|w| w.bits(0));
            tim8.ccmr1_output()
                .write(|w| w.bits((0x04 << 4) | (1 << 3))); // FORCED_INACTIVE -> PC6 LOW
            tim8.cr1().write(|w| w.bits(0));
            SOFT_TX_BUSY.store(false, Ordering::Release);
        }
    }
}
