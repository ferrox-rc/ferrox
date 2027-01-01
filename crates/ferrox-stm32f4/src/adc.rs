use core::marker::PhantomData;
use ferrox_core::hal::AdcDriver;
use stm32f4::stm32f407 as pac;

use crate::descriptor::{PinDef, PocketHal, Port, Qx7HalDescriptor};

const MAX_SCAN_CHANNELS: usize = 8;
const OVERSAMPLE_COUNT: usize = 4;
static mut ADC_DMA_BUFFER: [u16; MAX_SCAN_CHANNELS * OVERSAMPLE_COUNT] =
    [2048; MAX_SCAN_CHANNELS * OVERSAMPLE_COUNT];
static mut ACTIVE_SCAN_COUNT: usize = 7;

// ============================================================================
// FlySky Serial Hall Gimbal Receiver (GX12: UART4 PA0/PA1, DMA1_Stream2 Ch 4)
// ============================================================================
const HALL_RING_LEN: usize = 64;
static mut HALL_DMA_RING: [u8; HALL_RING_LEN] = [0; HALL_RING_LEN];
static mut HALL_READ_POS: usize = 0;
static mut HALL_FRAME_BUF: [u8; 32] = [0; 32];
static mut HALL_FRAME_IDX: usize = 0;
static mut HALL_FRAME_EXPECTED: usize = 0;
/// Latest decoded 12-bit stick values `[LH, LV, RV, RH]` from FlySky Hall gimbals.
static mut HALL_STICKS: [u16; 4] = [2048; 4];

fn init_flysky_hall_uart4() {
    unsafe {
        let rcc = &*pac::RCC::ptr();
        let gpioa = &*pac::GPIOA::ptr();
        let uart4 = &*pac::UART4::ptr();
        let dma1 = &*pac::DMA1::ptr();

        // 1. Enable GPIOA (AHB1 bit 0), DMA1 (AHB1 bit 21), UART4 (APB1 bit 19) with ES0182 read-backs
        rcc.ahb1enr()
            .modify(|r, w| w.bits(r.bits() | (1 << 0) | (1 << 21)));
        let _ = rcc.ahb1enr().read().bits();
        rcc.apb1enr().modify(|r, w| w.bits(r.bits() | (1 << 19)));
        let _ = rcc.apb1enr().read().bits();

        // 2. Configure PA0 (UART4_TX) and PA1 (UART4_RX) as AF8, pull-up, very high speed
        gpioa.ospeedr().modify(|r, w| w.bits(r.bits() | 0x0F));
        gpioa
            .pupdr()
            .modify(|r, w| w.bits((r.bits() & !0x0F) | (0x01 << 0) | (0x01 << 2)));
        gpioa
            .afrl()
            .modify(|r, w| w.bits((r.bits() & !0xFF) | (0x08 << 0) | (0x08 << 4)));
        gpioa
            .moder()
            .modify(|r, w| w.bits((r.bits() & !0x0F) | (0x02 << 0) | (0x02 << 2)));

        // 3. Configure DMA1_Stream2 Channel 4 (RM0090 Table 42: UART4_RX) circular RX
        let stream2 = &dma1.st(2);
        stream2.cr().write(|w| w.bits(0));
        let mut timeout = 50_000u32;
        while (stream2.cr().read().bits() & 0x01) != 0 && timeout > 0 {
            timeout -= 1;
        }
        dma1.lifcr().write(|w| w.bits(0x3D << 16)); // Clear Stream 2 flags
        stream2
            .par()
            .write(|w| w.bits(uart4.dr().as_ptr() as u32));
        stream2
            .m0ar()
            .write(|w| w.bits(core::ptr::addr_of_mut!(HALL_DMA_RING) as u32));
        stream2.ndtr().write(|w| w.bits(HALL_RING_LEN as u32));
        stream2.cr().write(|w| {
            w.bits(
                (4 << 25)      // Channel 4 (UART4_RX)
                | (0x02 << 16) // Priority High
                | (1 << 10)    // MINC
                | (1 << 8)     // CIRC
                | (1 << 0),    // EN
            )
        });
        HALL_READ_POS = 0;
        HALL_FRAME_IDX = 0;
        HALL_FRAME_EXPECTED = 0;

        // 4. Configure UART4: 921,600 baud 8N1 on APB1 (42 MHz -> USARTDIV = 2.8483 -> BRR = 0x2E), DMAR = 1
        uart4.cr1().write(|w| w.bits(0));
        uart4.cr2().write(|w| w.bits(0));
        uart4.cr3().write(|w| w.bits(1 << 6)); // DMAR = 1
        uart4.brr().write(|w| w.bits(0x2E));
        uart4.cr1().write(|w| w.bits((1 << 13) | (1 << 3) | (1 << 2))); // UE | TE | RE

        // 5. Pulse HALL_SYNC (PE7) HIGH then LOW to wake V1/V2 FlySky Hall gimbals (EdgeTX flysky_gimbal_driver.cpp:271)
        let sync_pin = PinDef::new(Port::E, 7);
        sync_pin.enable_clock_and_output(false);
        for _ in 0..8 {
            sync_pin.set_high();
            cortex_m::asm::delay(crate::chip::CYCLES_PER_MS); // ~1 ms
            sync_pin.set_low();
            cortex_m::asm::delay(crate::chip::CYCLES_PER_MS);
        }
    }
}

fn poll_flysky_hall_uart4() {
    unsafe {
        let dma1 = &*pac::DMA1::ptr();
        let ndtr = (dma1.st(2).ndtr().read().bits() as usize).min(HALL_RING_LEN);
        let write_pos = (HALL_RING_LEN - ndtr) % HALL_RING_LEN;

        while HALL_READ_POS != write_pos {
            let b = core::ptr::read_volatile(HALL_DMA_RING.as_ptr().add(HALL_READ_POS));
            HALL_READ_POS = (HALL_READ_POS + 1) % HALL_RING_LEN;

            if HALL_FRAME_IDX == 0 {
                if b == 0x55 {
                    HALL_FRAME_BUF[0] = b;
                    HALL_FRAME_IDX = 1;
                    HALL_FRAME_EXPECTED = 0;
                }
            } else if HALL_FRAME_IDX == 1 {
                HALL_FRAME_BUF[1] = b;
                HALL_FRAME_IDX = 2;
            } else if HALL_FRAME_IDX == 2 {
                let len = b as usize;
                if len == 0 || len > HALL_FRAME_BUF.len() - 5 {
                    HALL_FRAME_IDX = 0;
                } else {
                    HALL_FRAME_BUF[2] = b;
                    HALL_FRAME_IDX = 3;
                    HALL_FRAME_EXPECTED = len + 5;
                }
            } else {
                HALL_FRAME_BUF[HALL_FRAME_IDX] = b;
                HALL_FRAME_IDX += 1;
                if HALL_FRAME_IDX >= HALL_FRAME_EXPECTED {
                    let payload_len = HALL_FRAME_BUF[2] as usize;
                    let rx_crc = u16::from_le_bytes([
                        HALL_FRAME_BUF[3 + payload_len],
                        HALL_FRAME_BUF[4 + payload_len],
                    ]);
                    let calc_crc = ferrox_core::storage::crc16_ccitt_false(
                        &HALL_FRAME_BUF[..3 + payload_len],
                    );
                    if rx_crc == calc_crc {
                        let id = HALL_FRAME_BUF[1];
                        let receiver_id = (id >> 2) & 0x03;
                        let packet_id = (id >> 4) & 0x0F;
                        // TRANSFER_DIR_TXMCU (1) or TRANSFER_DIR_RFMODULE (3), FLYSKY_PACKET_CHANNEL_ID (0x0C)
                        if (receiver_id == 1 || receiver_id == 3)
                            && packet_id == 0x0C
                            && payload_len >= 8
                        {
                            for i in 0..4usize {
                                let raw_s16 = i16::from_le_bytes([
                                    HALL_FRAME_BUF[3 + i * 2],
                                    HALL_FRAME_BUF[4 + i * 2],
                                ]);
                                // EdgeTX flysky_gimbal_driver.cpp:169: 13-bit (4096 - val) -> 12-bit 0..4095
                                let val12 = ((4096i32 - raw_s16 as i32) >> 1).clamp(0, 4095) as u16;
                                HALL_STICKS[i] = val12;
                            }
                        }
                    }
                    HALL_FRAME_IDX = 0;
                    HALL_FRAME_EXPECTED = 0;
                }
            }
        }
    }
}

pub struct Stm32f4AdcDriver<H: Qx7HalDescriptor = PocketHal> {
    _phantom: PhantomData<H>,
}

impl<H: Qx7HalDescriptor> Stm32f4AdcDriver<H> {
    pub const fn new() -> Self {
        Self {
            _phantom: PhantomData,
        }
    }
}

impl<H: Qx7HalDescriptor> Default for Stm32f4AdcDriver<H> {
    fn default() -> Self {
        Self::new()
    }
}

impl<H: Qx7HalDescriptor> AdcDriver for Stm32f4AdcDriver<H> {
    fn init(&mut self, _ext_adc: bool) {
        let rcc = unsafe { &*pac::RCC::ptr() };
        let gpioa = unsafe { &*pac::GPIOA::ptr() };
        let gpiob = unsafe { &*pac::GPIOB::ptr() };
        let gpioc = unsafe { &*pac::GPIOC::ptr() };
        let adc1 = unsafe { &*pac::ADC1::ptr() };
        let dma2 = unsafe { &*pac::DMA2::ptr() };

        unsafe {
            // 1. Enable Clocks: GPIOA..GPIOE, DMA2 (AHB1) + ADC1 (APB2) with ES0182 read-backs
            rcc.ahb1enr().modify(|r, w| {
                w.bits(r.bits() | (1 << 0) | (1 << 1) | (1 << 2) | (1 << 3) | (1 << 4) | (1 << 22))
            });
            let _ = rcc.ahb1enr().read().bits();
            rcc.apb2enr().modify(|r, w| w.bits(r.bits() | (1 << 8)));
            let _ = rcc.apb2enr().read().bits();

            // 2. Configure Analog Pins (and UART4 for GX12 FlySky Hall serial gimbals)
            let scan_count: u32 = if H::HAS_FLYSKY_HALL_GIMBALS {
                // GX12: PA0/PA1 are UART4 Hall gimbals; PA2 (P1), PA3 (P2), PA5 (SL2), PB0 (SL1), PC0 (VBAT)
                init_flysky_hall_uart4();
                gpioa
                    .moder()
                    .modify(|r, w| w.bits(r.bits() | (0x03 << 4) | (0x03 << 6) | (0x03 << 10)));
                gpiob.moder().modify(|r, w| w.bits(r.bits() | 0x03));
                gpioc.moder().modify(|r, w| w.bits(r.bits() | 0x03));
                5
            } else if H::IS_X9LITE_ADC_LAYOUT {
                // X9 Lite / X9 Lite S: PA0..PA3 (sticks), PC1 (S1, IN11), PC0 (VBAT, IN10).
                // CRITICAL: Do NOT touch PA6 (PWR_ON latch!) or PB0 (Trim T2!).
                gpioa.moder().modify(|r, w| w.bits(r.bits() | 0xFF));
                gpioc.moder().modify(|r, w| w.bits(r.bits() | 0x0F));
                6
            } else if H::HAS_PA5_EXTRA_ADC {
                // Boxer: PA0..PA3 (sticks), PA5 (6P), PA6 (S2), PB0 (S1), PC0 (VBAT)
                gpioa
                    .moder()
                    .modify(|r, w| w.bits(r.bits() | 0xFF | (0x03 << 10) | (0x03 << 12)));
                gpiob.moder().modify(|r, w| w.bits(r.bits() | 0x03));
                gpioc.moder().modify(|r, w| w.bits(r.bits() | 0x03));
                8
            } else if !H::HAS_S1 && !H::HAS_S2 {
                // Pot-less boards (Jumper T-Lite V1/V2): PA0..PA3 (sticks), PC0 (VBAT) only.
                // Do NOT configure floating PB0/PA6 as analog inputs (prevents S&H charge coupling from PA3).
                gpioa.moder().modify(|r, w| w.bits(r.bits() | 0xFF));
                gpioc.moder().modify(|r, w| w.bits(r.bits() | 0x03));
                5
            } else {
                // Standard Q X7 family: PA0..PA3 (sticks), PA6 (S2), PB0 (S1), PC0 (VBAT)
                gpioa
                    .moder()
                    .modify(|r, w| w.bits(r.bits() | 0xFF | (0x03 << 12)));
                gpiob.moder().modify(|r, w| w.bits(r.bits() | 0x03));
                gpioc.moder().modify(|r, w| w.bits(r.bits() | 0x03));
                7
            };

            // 3. Configure Digital Switch Pins for virtual ADC conversion (Input with Pull-Up or PCA9555 I2C2)
            if H::HAS_PCA9555_SWITCHES {
                crate::descriptor::pca9555::init();
            } else {
                H::SW_SA.init();
                H::SW_SB.init();
                H::SW_SC.init();
                H::SW_SD.init();
            }

            // 4. Configure DMA2 Stream 4 (Channel 0): Circular, 16-bit, Memory increment
            let stream4 = &dma2.st(4);
            stream4.cr().write(|w| w.bits(0)); // Disable stream
            let mut dma_timeout = 50_000u32;
            while (stream4.cr().read().bits() & 0x01) != 0 && dma_timeout > 0 {
                dma_timeout -= 1;
            }

            dma2.hifcr().write(|w| w.bits(0x3D << 0)); // Clear Stream 4 flags

            ACTIVE_SCAN_COUNT = scan_count as usize;
            stream4
                .par()
                .write(|w| w.bits(adc1.dr().as_ptr() as u32));
            stream4
                .m0ar()
                .write(|w| w.bits(core::ptr::addr_of_mut!(ADC_DMA_BUFFER) as u32));
            stream4
                .ndtr()
                .write(|w| w.bits(scan_count * OVERSAMPLE_COUNT as u32));

            // CHSEL = 0, MSIZE = 01 (16-bit), PSIZE = 01 (16-bit), MINC = 1, CIRC = 1, PL = 10 (High)
            stream4.cr().write(|w| {
                w.bits(
                    (0 << 25)      // Channel 0
                    | (0x02 << 16) // Priority High
                    | (0x01 << 13) // MSIZE 16-bit
                    | (0x01 << 11) // PSIZE 16-bit
                    | (1 << 10)    // MINC
                    | (1 << 8)     // CIRC
                    | (1 << 0),    // EN
                )
            });

            // 5. Configure ADC1 Common: Prescaler /4 (84 MHz / 4 = 21 MHz)
            let ccr = &*pac::ADC_COMMON::ptr();
            ccr.ccr().write(|w| w.bits(0x01 << 16)); // ADCPRE /4

            // 6. Configure ADC1 regular sequence
            adc1.sqr1().write(|w| w.bits((scan_count - 1) << 20));
            if H::HAS_FLYSKY_HALL_GIMBALS {
                // GX12 5-ch scan: SQ1=IN2 (PA2 P1), SQ2=IN3 (PA3 P2), SQ3=IN8 (PB0 SL1), SQ4=IN5 (PA5 SL2), SQ5=IN10 (PC0 VBAT)
                adc1.sqr3()
                    .write(|w| w.bits(2 | (3 << 5) | (8 << 10) | (5 << 15) | (10 << 20)));
                adc1.sqr2().write(|w| w.bits(0));
            } else if H::IS_X9LITE_ADC_LAYOUT {
                // X9 Lite 6-ch scan: SQ1=IN0 (PA0 LH), SQ2=IN1 (PA1 LV), SQ3=IN2 (PA2 RV),
                // SQ4=IN3 (PA3 RH), SQ5=IN11 (PC1 S1), SQ6=IN10 (PC0 VBAT)
                adc1.sqr3().write(|w| {
                    w.bits(0 | (1 << 5) | (2 << 10) | (3 << 15) | (11 << 20) | (10 << 25))
                });
                adc1.sqr2().write(|w| w.bits(0));
            } else if H::HAS_PA5_EXTRA_ADC {
                // Boxer 8-ch scan: SQ1..6 = IN0,1,2,3,8,6; SQ7=IN10 (VBAT), SQ8=IN5 (PA5 6P)
                adc1.sqr3()
                    .write(|w| w.bits(0 | (1 << 5) | (2 << 10) | (3 << 15) | (8 << 20) | (6 << 25)));
                adc1.sqr2().write(|w| w.bits(10 | (5 << 5)));
            } else if !H::HAS_S1 && !H::HAS_S2 {
                // Pot-less 5-ch scan: SQ1..4 = IN0,1,2,3 (sticks), SQ5 = IN10 (PC0 VBAT)
                adc1.sqr3()
                    .write(|w| w.bits(0 | (1 << 5) | (2 << 10) | (3 << 15) | (10 << 20)));
                adc1.sqr2().write(|w| w.bits(0));
            } else {
                // Standard 7-ch scan: SQ1..6 = IN0,1,2,3,8,6; SQ7=IN10 (PC0 VBAT)
                adc1.sqr3()
                    .write(|w| w.bits(0 | (1 << 5) | (2 << 10) | (3 << 15) | (8 << 20) | (6 << 25)));
                adc1.sqr2().write(|w| w.bits(10 << 0));
            }

            // Sample time: 480 cycles (0b111) across all channels (~23 us @ 21 MHz / ~33 us @ 15 MHz)
            // eliminates mux charge-injection crosstalk and high-Z gimbal pot noise.
            adc1.smpr2().write(|w| w.bits(0o77_7777_7777));
            adc1.smpr1().write(|w| w.bits(0o77777777));

            // CR1: SCAN mode
            adc1.cr1().write(|w| w.bits(1 << 8));
            // CR2: ADON, CONT, DMA, DDS
            adc1.cr2()
                .write(|w| w.bits((1 << 0) | (1 << 1) | (1 << 8) | (1 << 9)));

            // RM0090 §13.3.1: wait t_STAB (~5 us) after ADON before starting conversions
            cortex_m::asm::delay(crate::chip::CYCLES_PER_MS / 100);

            // Start conversion (SWSTART = bit 30 in CR2)
            adc1.cr2().modify(|r, w| w.bits(r.bits() | (1 << 30)));
        }
    }

    fn read_channels(&mut self, dest: &mut [u16]) {
        // Recover cleanly if a transient AHB stall ever sets ADC_SR.OVR (bit 5):
        // re-sync DMA2_Stream4 NDTR so the circular scan slots can never shift out of order.
        let scan = unsafe { ACTIVE_SCAN_COUNT }.clamp(1, MAX_SCAN_CHANNELS);
        unsafe {
            let adc1 = &*pac::ADC1::ptr();
            if (adc1.sr().read().bits() & (1 << 5)) != 0 {
                let dma2 = &*pac::DMA2::ptr();
                let stream4 = &dma2.st(4);
                adc1.cr2().modify(|r, w| w.bits(r.bits() & !(1 << 8))); // DMA = 0
                stream4.cr().modify(|r, w| w.bits(r.bits() & !1)); // EN = 0
                let mut t = 10_000u32;
                while (stream4.cr().read().bits() & 1) != 0 && t > 0 {
                    t -= 1;
                }
                dma2.hifcr().write(|w| w.bits(0x3D << 0));
                stream4
                    .ndtr()
                    .write(|w| w.bits((scan * OVERSAMPLE_COUNT) as u32));
                stream4.cr().modify(|r, w| w.bits(r.bits() | 1)); // EN = 1
                adc1.sr().write(|w| w.bits(!(1 << 5))); // Clear OVR (rc_w0)
                adc1.cr2()
                    .modify(|r, w| w.bits(r.bits() | (1 << 8) | (1 << 30))); // DMA = 1 | SWSTART
            }
        }

        let raw_dma = unsafe { core::ptr::read_volatile(core::ptr::addr_of!(ADC_DMA_BUFFER)) };
        let sample = |ch: usize| -> u16 {
            ferrox_core::adc::trimmed_mean_4([
                raw_dma[ch],
                raw_dma[scan + ch],
                raw_dma[2 * scan + ch],
                raw_dma[3 * scan + ch],
            ])
        };

        if dest.len() >= 11 {
            let (raw_rv, raw_rh, raw_lv, raw_lh, raw_s1, raw_s2, raw_vbat) =
                if H::HAS_FLYSKY_HALL_GIMBALS {
                    poll_flysky_hall_uart4();
                    let hs = unsafe { HALL_STICKS };
                    // GX12: hs = [LH, LV, RV, RH]; ADC = [P1(PA2), P2(PA3), SL1(PB0), SL2(PA5), VBAT(PC0)]
                    if dest.len() >= 13 {
                        dest[11] = sample(2); // SL1 (PB0, normal per gx12.json)
                        dest[12] = 4095 - sample(3); // SL2 (PA5, inverted per gx12.json)
                    }
                    (
                        hs[2],
                        hs[3],
                        hs[1],
                        hs[0],
                        sample(0),
                        sample(1),
                        sample(4),
                    )
                } else if H::IS_X9LITE_ADC_LAYOUT {
                    // X9 Lite: [LH(PA0), LV(PA1), RV(PA2), RH(PA3), S1(PC1), VBAT(PC0)]
                    (
                        sample(2), // RV
                        sample(3), // RH
                        sample(1), // LV
                        sample(0), // LH
                        sample(4), // S1
                        2048,      // S2 (unused)
                        sample(5), // VBAT
                    )
                } else if !H::HAS_S1 && !H::HAS_S2 {
                    // Pot-less 5-ch scan: [RV(PA0), RH(PA1), LV(PA2), LH(PA3), VBAT(PC0)]
                    let raw_rv = sample(0);
                    let raw_rh = sample(1);
                    let (raw_lv, raw_lh) = if H::SWAP_LH_LV_ADC {
                        (sample(3), sample(2))
                    } else {
                        (sample(2), sample(3))
                    };
                    (raw_rv, raw_rh, raw_lv, raw_lh, 2048, 2048, sample(4))
                } else {
                    let raw_rv = sample(0);
                    let raw_rh = sample(1);
                    let (raw_lv, raw_lh) = if H::SWAP_LH_LV_ADC {
                        (sample(3), sample(2))
                    } else {
                        (sample(2), sample(3))
                    };
                    let raw_pb0 = sample(4);
                    let raw_pa6 = sample(5);
                    let raw_vbat = sample(6);

                    if H::HAS_PA5_EXTRA_ADC && dest.len() >= 12 {
                        dest[11] = sample(7); // Boxer P3 6-pos resistor ladder (PA5)
                    }

                    let (s1, s2) = if H::SWAP_S1_S2_ADC {
                        (raw_pa6, raw_pb0)
                    } else {
                        (raw_pb0, raw_pa6)
                    };
                    (raw_rv, raw_rh, raw_lv, raw_lh, s1, s2, raw_vbat)
                };

            // Gimbals per descriptor stick inversion:
            // dest[0]: RH
            dest[0] = if H::STICK_INVERT[1] {
                4095 - raw_rh
            } else {
                raw_rh
            };
            // dest[1]: RV
            dest[1] = if H::STICK_INVERT[0] {
                4095 - raw_rv
            } else {
                raw_rv
            };
            // dest[2]: LV
            dest[2] = if H::STICK_INVERT[2] {
                4095 - raw_lv
            } else {
                raw_lv
            };
            // dest[3]: LH
            dest[3] = if H::STICK_INVERT[3] {
                4095 - raw_lh
            } else {
                raw_lh
            };

            let (sa_adc, sb_adc, sc_adc, sd_adc) = if H::HAS_PCA9555_SWITCHES {
                crate::descriptor::pca9555::poll_primary_virtual_adc()
            } else {
                (
                    H::SW_SA.read_virtual_adc(),
                    H::SW_SB.read_virtual_adc(),
                    H::SW_SC.read_virtual_adc(),
                    H::SW_SD.read_virtual_adc(),
                )
            };

            // Switches synthesized as virtual ADC voltages:
            dest[4] = sa_adc;
            dest[5] = sb_adc;

            // S1 / P1 Pot (dest[6])
            dest[6] = if H::HAS_S1 {
                if H::S1_INVERT {
                    4095 - raw_s1
                } else {
                    raw_s1
                }
            } else {
                2048
            };

            // S2 / P2 Pot (dest[7])
            dest[7] = if H::HAS_S2 {
                if H::S2_INVERT {
                    4095 - raw_s2
                } else {
                    raw_s2
                }
            } else {
                2048
            };

            // SC and SD switches
            dest[8] = sc_adc;
            dest[9] = sd_adc;

            // VBAT (dest[10])
            dest[10] = raw_vbat;
        }
    }

    fn wait_first_conversion(&mut self) {
        cortex_m::asm::delay(crate::chip::CYCLES_PER_MS * 5); // ~5ms
    }
}
