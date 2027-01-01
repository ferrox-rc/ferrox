//! Hardware descriptors and pin configuration traits for Q X7 STM32F407 derivative targets.

use ferrox_core::input::SwitchPos;
use stm32f4::stm32f407 as pac;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Port {
    A,
    B,
    C,
    D,
    E,
    F,
    G,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PinDef {
    pub port: Port,
    pub pin: u8,
}

impl PinDef {
    pub const fn new(port: Port, pin: u8) -> Self {
        Self { port, pin }
    }

    #[inline(always)]
    pub fn gpio_ptr(&self) -> *const pac::gpioa::RegisterBlock {
        match self.port {
            Port::A => pac::GPIOA::ptr(),
            Port::B => pac::GPIOB::ptr() as *const _,
            Port::C => pac::GPIOC::ptr() as *const _,
            Port::D => pac::GPIOD::ptr() as *const _,
            Port::E => pac::GPIOE::ptr() as *const _,
            Port::F => pac::GPIOF::ptr() as *const _,
            Port::G => pac::GPIOG::ptr() as *const _,
        }
    }

    #[inline(always)]
    pub fn rcc_ahb1_bit(&self) -> u32 {
        match self.port {
            Port::A => 1 << 0,
            Port::B => 1 << 1,
            Port::C => 1 << 2,
            Port::D => 1 << 3,
            Port::E => 1 << 4,
            Port::F => 1 << 5,
            Port::G => 1 << 6,
        }
    }

    pub fn enable_clock_and_input_pullup(&self) {
        unsafe {
            let rcc = &*pac::RCC::ptr();
            rcc.ahb1enr()
                .modify(|r, w| w.bits(r.bits() | self.rcc_ahb1_bit()));
            let _ = rcc.ahb1enr().read().bits();
            let gpio = &*self.gpio_ptr();
            let shift = self.pin * 2;
            gpio.moder()
                .modify(|r, w| w.bits(r.bits() & !(0x03 << shift)));
            gpio.pupdr()
                .modify(|r, w| w.bits((r.bits() & !(0x03 << shift)) | (0x01 << shift)));
        }
    }

    pub fn enable_clock_and_output(&self, default_high: bool) {
        unsafe {
            let rcc = &*pac::RCC::ptr();
            rcc.ahb1enr()
                .modify(|r, w| w.bits(r.bits() | self.rcc_ahb1_bit()));
            let _ = rcc.ahb1enr().read().bits();
            let gpio = &*self.gpio_ptr();
            if default_high {
                gpio.bsrr().write(|w| w.bits(1 << self.pin));
            } else {
                gpio.bsrr().write(|w| w.bits(1 << (self.pin + 16)));
            }
            let shift = self.pin * 2;
            gpio.moder()
                .modify(|r, w| w.bits((r.bits() & !(0x03 << shift)) | (0x01 << shift)));
        }
    }

    #[inline(always)]
    pub fn is_low(&self) -> bool {
        unsafe {
            let gpio = &*self.gpio_ptr();
            (gpio.idr().read().bits() & (1 << self.pin)) == 0
        }
    }

    #[inline(always)]
    pub fn set_high(&self) {
        unsafe {
            let gpio = &*self.gpio_ptr();
            gpio.bsrr().write(|w| w.bits(1 << self.pin));
        }
    }

    #[inline(always)]
    pub fn set_low(&self) {
        unsafe {
            let gpio = &*self.gpio_ptr();
            gpio.bsrr().write(|w| w.bits(1 << (self.pin + 16)));
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SwitchDef {
    None,
    TwoPos(PinDef),
    ThreePos { high: PinDef, low: PinDef },
}

impl SwitchDef {
    pub fn init(&self) {
        match self {
            SwitchDef::None => {}
            SwitchDef::TwoPos(pin) => pin.enable_clock_and_input_pullup(),
            SwitchDef::ThreePos { high, low } => {
                high.enable_clock_and_input_pullup();
                low.enable_clock_and_input_pullup();
            }
        }
    }

    #[inline]
    pub fn read_virtual_adc(&self) -> u16 {
        match self {
            SwitchDef::None => 2048,
            SwitchDef::TwoPos(pin) => {
                if pin.is_low() {
                    4000
                } else {
                    100
                }
            }
            SwitchDef::ThreePos { high, low } => {
                if high.is_low() {
                    100
                } else if low.is_low() {
                    4000
                } else {
                    2048
                }
            }
        }
    }

    #[inline]
    pub fn read_switch_pos(&self) -> SwitchPos {
        match self {
            SwitchDef::None => SwitchPos::Up,
            SwitchDef::TwoPos(pin) => {
                if pin.is_low() {
                    SwitchPos::Down
                } else {
                    SwitchPos::Up
                }
            }
            SwitchDef::ThreePos { high, low } => {
                if high.is_low() {
                    SwitchPos::Up
                } else if low.is_low() {
                    SwitchPos::Down
                } else {
                    SwitchPos::Mid
                }
            }
        }
    }
}

/// Internal RF UART peripheral & pin mapping for STM32F407 targets.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum InternalRfUart {
    /// `USART1` on `PB6` (TX) / `PB7` (RX), APB2 (84 MHz), `DMA2_Stream2` Ch 4.
    Usart1Pb6Pb7,
    /// `USART3` on `PB10` (TX) / `PB11` (RX), APB1 (42 MHz), `DMA1_Stream1` Ch 4 (Jumper T-Pro V2 / T12).
    Usart3Pb10Pb11,
}

/// External module bay Pin 1 TX hardware mapping for STM32F407 targets.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ExternalRfTxPin {
    /// `PC6` (`USART6_TX` AF8 / `TIM8_CH1` AF3) + `PC7` (`USART6_RX` AF8).
    Usart6Pc6Pc7,
    /// `PA7` (`TIM8_CH1N` AF3); no `USART6` (frees `PC6` for `INT_RF_PWR` on Jumper T-Pro V2 / T12).
    Tim8Ch1nPa7,
}

/// Shared trait defining hardware pinouts and inversions for STM32F407 Q X7 family boards.
pub trait Qx7HalDescriptor: 'static {
    /// Invert stick axes: `[RV, RH, LV, LH]`.
    const STICK_INVERT: [bool; 4] = [false, true, false, true];

    /// Whether S1 (P1) potentiometer is physically present (`false` on Jumper T-Lite).
    const HAS_S1: bool = true;

    /// Invert S1 (P1) potentiometer.
    const S1_INVERT: bool = true;

    /// Whether S2 (P2) potentiometer is physically present.
    const HAS_S2: bool = true;

    /// Invert S2 (P2) potentiometer.
    const S2_INVERT: bool = false;

    /// Swap S1 and S2 ADC channels (e.g. Jumper T-Pro V2, Taranis X9D+ pre-'19).
    const SWAP_S1_S2_ADC: bool = false;
    /// Swap LH (PA2) and LV (PA3) ADC channels (Taranis X9D+ pre-'19 per EdgeTX `x9d+.json`).
    const SWAP_LH_LV_ADC: bool = false;
    /// FrSky X9 Lite / X9 Lite S ADC layout: PA0=LH, PA1=LV, PA2=RV, PA3=RH, PC1=S1, PC0=VBAT.
    /// Does NOT touch PA6 (`PWR_ON`) or PB0 (`TRIM_T2`).
    const IS_X9LITE_ADC_LAYOUT: bool = false;

    /// LCD scan inversions.
    const LCD_VERT_INVERT: bool = true;
    const LCD_HORIZ_INVERT: bool = false;
    const LCD_CONTRAST_OFFSET: i8 = 0;
    /// SPI3 LCD chip-select pin (`PA15` on standard Q X7/X9D+, `PD3` on X9 Lite where `PA15` is `INT_RF_PWR`).
    const LCD_NCS_PIN: PinDef = PinDef::new(Port::A, 15);
    /// SPI3 LCD hardware reset pin (`PD12` on standard Q X7/X9D+, `PD2` on X9 Lite where `PD12` is Trainer Out).
    const LCD_RST_PIN: PinDef = PinDef::new(Port::D, 12);
    /// True if display is the 212x64 4-bit grayscale SPI3 controller (Taranis X9D+ / X9E).
    const IS_212X64_GRAY4: bool = false;
    /// True if backlight uses dual TIM4 channels PD13 (CH2) + PD15 (CH4) (Taranis X9D+).
    const HAS_DUAL_BACKLIGHT_PD13_PD15: bool = false;
    /// True if backlight uses TIM1_CH3 on PA10 (AF1 + `TIM_BDTR.MOE`) instead of TIM4_CH2 on PD13 (X9 Lite / X9 Lite S).
    const HAS_TIM1_CH3_PA10_BACKLIGHT: bool = false;
    /// True if I2C1 has a CAT5137 digital volume pot at address 0x2E (classic X9D+ pre-'19).
    const HAS_I2C_VOLUME_POT: bool = false;

    /// EEPROM pins.
    const EEPROM_SCL: PinDef = PinDef::new(Port::B, 8);
    const EEPROM_SDA: PinDef = PinDef::new(Port::B, 9);
    const EEPROM_WP: PinDef = PinDef::new(Port::D, 10);

    /// MicroSD card SPI2 pins (`SD_DETECT` is `None` on boards with soldered SPI storage like GX12).
    const SD_CS: PinDef = PinDef::new(Port::B, 12);
    const SD_SCK: PinDef = PinDef::new(Port::B, 13);
    const SD_MISO: PinDef = PinDef::new(Port::B, 14);
    const SD_MOSI: PinDef = PinDef::new(Port::B, 15);
    const SD_DETECT: Option<PinDef> = Some(PinDef::new(Port::D, 9));

    /// Whether a quadrature rotary encoder is attached on PE{ROTENC_PIN_A} / PE{ROTENC_PIN_B}.
    /// Set `false` on button-only radios (classic X9D+, Jumper T12, T-Lite) to prevent pin collisions.
    const HAS_ROTARY_ENCODER: bool = true;
    /// Rotary encoder primary pin on GPIOE (PE9 on RM/QX7, PE10 on X9D+ 2019 / X9 Lite).
    const ROTENC_PIN_A: u8 = 9;
    /// Rotary encoder secondary pin on GPIOE (PE10 on RM, PE11 on QX7/X9D+ 2019, PE12 on X9 Lite).
    const ROTENC_PIN_B: u8 = 10;
    const ROTENC_INVERT: bool = true;

    /// Optional Up (+) / Down (-) navigation keys for button-only radios (`HAS_ROTARY_ENCODER == false`).
    const KEY_UP: Option<PinDef> = None;
    const KEY_DOWN: Option<PinDef> = None;

    /// Navigation keys.
    const KEY_ENTER: PinDef = PinDef::new(Port::A, 13);
    const KEY_EXIT: PinDef = PinDef::new(Port::C, 5);
    const KEY_PAGE_PREV: PinDef = PinDef::new(Port::D, 3);
    const KEY_PAGE_NEXT: PinDef = PinDef::new(Port::D, 7);

    /// 6-button navigation keys (None on 3-button QX7/T-Pro V2).
    const KEY_SYS: Option<PinDef> = Some(PinDef::new(Port::B, 4));
    const KEY_MDL: Option<PinDef> = Some(PinDef::new(Port::E, 11));
    const KEY_TELE: Option<PinDef> = Some(PinDef::new(Port::D, 2));

    /// Trim switches `(Dec, Inc)`.
    const TRIM_T1: (PinDef, PinDef) = (PinDef::new(Port::D, 15), PinDef::new(Port::C, 1));
    const TRIM_T2: (PinDef, PinDef) = (PinDef::new(Port::E, 6), PinDef::new(Port::E, 5));
    const TRIM_T3: (PinDef, PinDef) = (PinDef::new(Port::C, 3), PinDef::new(Port::C, 2));
    const TRIM_T4: (PinDef, PinDef) = (PinDef::new(Port::E, 3), PinDef::new(Port::E, 4));

    /// Primary switches SA..SD.
    const SW_SA: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::C, 13));
    const SW_SB: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::A, 5),
        low: PinDef::new(Port::E, 15),
    };
    const SW_SC: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::D, 11),
        low: PinDef::new(Port::E, 0),
    };
    const SW_SD: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::E, 8));

    /// Extended switches SE..SH.
    const SW_SE: SwitchDef = SwitchDef::None;
    const SW_SF: SwitchDef = SwitchDef::None;
    const SW_SG: SwitchDef = SwitchDef::None;
    const SW_SH: SwitchDef = SwitchDef::None;

    /// 6-button customizable Function Switch GPIO inputs (`SW1..SW6`, active LOW, e.g. T-Pro V2 `PG7..PG2`).
    const FUNC_SW_PINS: Option<[PinDef; 6]> = None;
    /// 6-button Function Switch indicator LEDs (`LED1..LED6`, active HIGH, e.g. T-Pro V2 `PF5..PF0`).
    const FUNC_SW_LED_PINS: Option<[PinDef; 6]> = None;

    /// True if `PA5` (`ADC1_IN5`) is wired as an extra analog input (Boxer 6-pos block / GX12 SL2).
    const HAS_PA5_EXTRA_ADC: bool = false;
    /// True if primary gimbals use FlySky serial Hall protocol on `UART4` (`PA0`/`PA1`, `HALL_SYNC = PE7`, GX12).
    const HAS_FLYSKY_HALL_GIMBALS: bool = false;

    /// Soft-power latch output pin (`PD0` on Q X7 / Pocket / Zorro / Boxer / GX12).
    const PWR_ON_PIN: PinDef = PinDef::new(Port::D, 0);
    /// Soft-power button input pin (`PD1` on Q X7 / Pocket / Zorro / Boxer / GX12).
    const PWR_SWITCH_PIN: PinDef = PinDef::new(Port::D, 1);

    /// True if display controller is a 128x64 SSD1309 SPI OLED (GX12) instead of ST7567 LCD.
    const IS_OLED_SSD1309: bool = false;
    /// Optional OLED VCC enable pin (`PD11` active HIGH on GX12 per EdgeTX `hal.h:696-698`).
    const OLED_VCC_CS: Option<PinDef> = None;

    /// True if switches SA..SH and SW1..SW6 are attached to PCA9555/TCA9539 I2C2 expanders on PB10/PB11 (GX12).
    const HAS_PCA9555_SWITCHES: bool = false;

    /// Whether switch/function-button indicator LEDs are driven via WS2812 strip on `PA8` (`TIM1_CH1` + `DMA2_Stream5` Ch 6, e.g. GX12).
    const HAS_WS2812_SWITCH_LEDS: bool = false;

    /// Status LED pin.
    const LED_STATUS: Option<PinDef> = Some(PinDef::new(Port::E, 2));

    /// Internal RF power and bootloader control pins.
    const INT_RF_PWR: PinDef = PinDef::new(Port::C, 4);
    const INT_RF_BOOTCMD: Option<PinDef> = Some(PinDef::new(Port::B, 1));
    /// Internal RF module UART peripheral & pin mapping.
    const INT_RF_UART: InternalRfUart = InternalRfUart::Usart1Pb6Pb7;

    /// External RF module bay power switch pin (`PD8` on most STM32F4 radios, `PE0` on GX12).
    const EXT_RF_PWR: PinDef = PinDef::new(Port::D, 8);
    /// External RF bay Pin 1 TX hardware mapping.
    const EXT_RF_TX: ExternalRfTxPin = ExternalRfTxPin::Usart6Pc6Pc7;

    /// External S.Port (`PD4`) direction polarity: `true` = HIGH for TX / LOW for RX (RadioMaster/Jumper),
    /// `false` = LOW for TX / HIGH for RX (FrSky Q X7 ACCESS / X9D+ 2019).
    const TELEMETRY_DIR_TX_HIGH: bool = true;
}

// ============================================================================
// Derivative HAL Descriptors
// ============================================================================

/// RadioMaster Pocket HAL Descriptor.
#[derive(Copy, Clone, Debug, Default)]
pub struct PocketHal;

impl Qx7HalDescriptor for PocketHal {
    const HAS_S2: bool = false;
    const SW_SE: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::E, 7));
}

/// RadioMaster Boxer HAL Descriptor.
#[derive(Copy, Clone, Debug, Default)]
pub struct BoxerHal;

impl Qx7HalDescriptor for BoxerHal {
    const STICK_INVERT: [bool; 4] = [false, true, true, false];
    const S2_INVERT: bool = true;
    const HAS_PA5_EXTRA_ADC: bool = true; // P3 6-pos push-button ladder on PA5 (ADC1_IN5)
    const KEY_ENTER: PinDef = PinDef::new(Port::A, 10);
    const SW_SB: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 7),
        low: PinDef::new(Port::E, 15),
    };
    const SW_SE: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::E, 14));
    const SW_SF: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::E, 1));
    const LED_STATUS: Option<PinDef> = Some(PinDef::new(Port::A, 7));
}
/// RadioMaster Zorro HAL Descriptor.
#[derive(Copy, Clone, Debug, Default)]
pub struct ZorroHal;

impl Qx7HalDescriptor for ZorroHal {
    const ROTENC_INVERT: bool = false;
    const SW_SE: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::E, 7));
    const SW_SF: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::E, 1));
    const SW_SG: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::E, 14));
    const SW_SH: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::D, 14));
}

/// RadioMaster TX12 MKII HAL Descriptor.
#[derive(Copy, Clone, Debug, Default)]
pub struct Tx12Hal;

impl Qx7HalDescriptor for Tx12Hal {
    // Matches PocketHal / ZorroHal: RV=false, RH=true, LV=false, LH=true (fixes A/E inversion #90)
    const STICK_INVERT: [bool; 4] = [false, true, false, true];
    const S1_INVERT: bool = false;
    const S2_INVERT: bool = true;
    const KEY_ENTER: PinDef = PinDef::new(Port::A, 10);
    const SW_SE: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 14),
        low: PinDef::new(Port::E, 7),
    };
    const SW_SF: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 1),
        low: PinDef::new(Port::D, 14),
    };
    const LED_STATUS: Option<PinDef> = Some(PinDef::new(Port::A, 7));
}
/// FrSky Taranis Q X7 / X7S ACCESS HAL Descriptor.
#[derive(Copy, Clone, Debug, Default)]
pub struct Qx7Hal;

impl Qx7HalDescriptor for Qx7Hal {
    const STICK_INVERT: [bool; 4] = [true, false, false, true];
    const S1_INVERT: bool = false;
    const S2_INVERT: bool = false;
    const LCD_VERT_INVERT: bool = false;
    // ST7567 MX=1 (0xA1) + 4-column RAM offset matches EdgeTX x7/x7access (!LCD_VERTICAL_INVERT)
    const LCD_HORIZ_INVERT: bool = true;
    const EEPROM_WP: PinDef = PinDef::new(Port::B, 5);
    const ROTENC_PIN_B: u8 = 11;
    const ROTENC_INVERT: bool = false;
    const KEY_ENTER: PinDef = PinDef::new(Port::E, 10);
    const KEY_EXIT: PinDef = PinDef::new(Port::D, 2);
    const KEY_PAGE_PREV: PinDef = PinDef::new(Port::D, 7); // MENU
    const KEY_PAGE_NEXT: PinDef = PinDef::new(Port::D, 3); // PAGE
    const KEY_SYS: Option<PinDef> = None;
    const KEY_MDL: Option<PinDef> = None;
    const KEY_TELE: Option<PinDef> = None;
    const TRIM_T1: (PinDef, PinDef) = (PinDef::new(Port::C, 1), PinDef::new(Port::D, 15));
    const TRIM_T4: (PinDef, PinDef) = (PinDef::new(Port::E, 4), PinDef::new(Port::E, 3));
    const SW_SA: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 13),
        low: PinDef::new(Port::E, 7),
    };
    const SW_SC: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::D, 10),
        low: PinDef::new(Port::D, 11),
    };
    const SW_SD: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 2),
        low: PinDef::new(Port::E, 1),
    };
    const SW_SF: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::E, 14));
    const SW_SH: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::D, 14));
    const LED_STATUS: Option<PinDef> = Some(PinDef::new(Port::B, 1));
    const INT_RF_PWR: PinDef = PinDef::new(Port::C, 5);
    const INT_RF_BOOTCMD: Option<PinDef> = None;
    const TELEMETRY_DIR_TX_HIGH: bool = false;
}

/// Jumper T-Pro V2 HAL Descriptor.
#[derive(Copy, Clone, Debug, Default)]
pub struct TProV2Hal;

impl Qx7HalDescriptor for TProV2Hal {
    const STICK_INVERT: [bool; 4] = [false, true, true, false];
    const SWAP_S1_S2_ADC: bool = true;
    const LCD_VERT_INVERT: bool = true;
    const LCD_HORIZ_INVERT: bool = true;
    const EEPROM_SCL: PinDef = PinDef::new(Port::B, 6);
    const EEPROM_SDA: PinDef = PinDef::new(Port::B, 7);
    const EEPROM_WP: PinDef = PinDef::new(Port::B, 9);
    const ROTENC_PIN_B: u8 = 11;
    const ROTENC_INVERT: bool = false;
    const KEY_ENTER: PinDef = PinDef::new(Port::E, 10);
    const KEY_EXIT: PinDef = PinDef::new(Port::D, 2);
    const KEY_PAGE_PREV: PinDef = PinDef::new(Port::D, 7);
    const KEY_PAGE_NEXT: PinDef = PinDef::new(Port::D, 3);
    const KEY_SYS: Option<PinDef> = None;
    const KEY_MDL: Option<PinDef> = None;
    const KEY_TELE: Option<PinDef> = None;
    const SW_SA: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 7),
        low: PinDef::new(Port::E, 13),
    };
    const SW_SB: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 2),
        low: PinDef::new(Port::E, 1),
    };
    const SW_SC: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::E, 14));
    const SW_SD: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::D, 14));
    const SW_SE: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::G, 0));
    const SW_SF: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::G, 1));
    const SW_SG: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::G, 10));
    const SW_SH: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::G, 9));
    // 6 front customizable Function Switches (EdgeTX tprov2.json: SW1..SW6 = PG7..PG2)
    const FUNC_SW_PINS: Option<[PinDef; 6]> = Some([
        PinDef::new(Port::G, 7),
        PinDef::new(Port::G, 6),
        PinDef::new(Port::G, 5),
        PinDef::new(Port::G, 4),
        PinDef::new(Port::G, 3),
        PinDef::new(Port::G, 2),
    ]);
    // 6 front Function Switch LEDs (EdgeTX hal.h:161-168: FSLED 1..6 = PF5..PF0, active HIGH)
    const FUNC_SW_LED_PINS: Option<[PinDef; 6]> = Some([
        PinDef::new(Port::F, 5),
        PinDef::new(Port::F, 4),
        PinDef::new(Port::F, 3),
        PinDef::new(Port::F, 2),
        PinDef::new(Port::F, 1),
        PinDef::new(Port::F, 0),
    ]);
    const LED_STATUS: Option<PinDef> = Some(PinDef::new(Port::B, 1));
    const INT_RF_PWR: PinDef = PinDef::new(Port::C, 6);
    const INT_RF_BOOTCMD: Option<PinDef> = Some(PinDef::new(Port::F, 11));
    const INT_RF_UART: InternalRfUart = InternalRfUart::Usart3Pb10Pb11;
    const EXT_RF_TX: ExternalRfTxPin = ExternalRfTxPin::Tim8Ch1nPa7;
}

/// Jumper T12 HAL Descriptor.
#[derive(Copy, Clone, Debug, Default)]
pub struct T12Hal;

impl Qx7HalDescriptor for T12Hal {
    const STICK_INVERT: [bool; 4] = [false, true, false, true];
    const S1_INVERT: bool = false;
    const S2_INVERT: bool = false;
    const LCD_VERT_INVERT: bool = true;
    const LCD_HORIZ_INVERT: bool = false;
    const EEPROM_SCL: PinDef = PinDef::new(Port::B, 6);
    const EEPROM_SDA: PinDef = PinDef::new(Port::B, 7);
    const EEPROM_WP: PinDef = PinDef::new(Port::B, 9);
    const SW_SE: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::E, 14));
    const SW_SF: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::E, 1));
    const INT_RF_PWR: PinDef = PinDef::new(Port::C, 6);
    const INT_RF_BOOTCMD: Option<PinDef> = None;
    const INT_RF_UART: InternalRfUart = InternalRfUart::Usart3Pb10Pb11;
    const EXT_RF_TX: ExternalRfTxPin = ExternalRfTxPin::Tim8Ch1nPa7;
}

/// FrSky Taranis X9D+ 2019 ACCESS HAL Descriptor (STM32F407, verified against EdgeTX `x9d+2019.json` & `hal.h`).
#[derive(Copy, Clone, Debug, Default)]
pub struct X9dHal;

impl Qx7HalDescriptor for X9dHal {
    const STICK_INVERT: [bool; 4] = [false, true, true, false];
    const S1_INVERT: bool = false;
    const S2_INVERT: bool = false;
    const SWAP_S1_S2_ADC: bool = true; // P1(S1)=PA6, P2(S2)=PB0 per x9d+2019.json
    const SWAP_LH_LV_ADC: bool = true; // LH=PA2, LV=PA3 per x9d+2019.json
    const LCD_VERT_INVERT: bool = false;
    const LCD_HORIZ_INVERT: bool = false;
    const IS_212X64_GRAY4: bool = true;
    const HAS_DUAL_BACKLIGHT_PD13_PD15: bool = true;
    const EEPROM_WP: PinDef = PinDef::new(Port::F, 0); // EdgeTX hal.h:2994 (PD10 is SW_SI)
    const ROTENC_PIN_A: u8 = 10; // PE10 per x9d+2019.json (PE9 is SG high)
    const ROTENC_PIN_B: u8 = 11; // PE11 per x9d+2019.json
    const ROTENC_INVERT: bool = false;
    const KEY_ENTER: PinDef = PinDef::new(Port::E, 12);
    const KEY_EXIT: PinDef = PinDef::new(Port::D, 7);
    const KEY_PAGE_PREV: PinDef = PinDef::new(Port::D, 2); // MENU
    const KEY_PAGE_NEXT: PinDef = PinDef::new(Port::D, 3); // PAGE
    const KEY_SYS: Option<PinDef> = None;
    const KEY_MDL: Option<PinDef> = None;
    const KEY_TELE: Option<PinDef> = None;
    const TRIM_T1: (PinDef, PinDef) = (PinDef::new(Port::E, 3), PinDef::new(Port::E, 4));
    const TRIM_T2: (PinDef, PinDef) = (PinDef::new(Port::E, 6), PinDef::new(Port::E, 5));
    const TRIM_T3: (PinDef, PinDef) = (PinDef::new(Port::C, 3), PinDef::new(Port::C, 2));
    const TRIM_T4: (PinDef, PinDef) = (PinDef::new(Port::C, 13), PinDef::new(Port::C, 1));
    const SW_SA: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::B, 5),
        low: PinDef::new(Port::E, 0),
    };
    const SW_SB: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 1),
        low: PinDef::new(Port::E, 2),
    };
    const SW_SC: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 15),
        low: PinDef::new(Port::A, 5),
    };
    const SW_SD: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 7),
        low: PinDef::new(Port::E, 13),
    };
    const SW_SE: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::B, 3),
        low: PinDef::new(Port::B, 4),
    };
    const SW_SF: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::E, 14));
    const SW_SG: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 9),
        low: PinDef::new(Port::E, 8),
    };
    const SW_SH: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::D, 14));
    const LED_STATUS: Option<PinDef> = None;
    // EdgeTX RADIO_X9DP2019 (taranis/hal.h:2226): internal ISRM power on PA7 (PC4/PC5 are LS/RS sliders), inverted S.Port dir
    const INT_RF_PWR: PinDef = PinDef::new(Port::A, 7);
    const INT_RF_BOOTCMD: Option<PinDef> = None;
    const TELEMETRY_DIR_TX_HIGH: bool = false;
}

/// FrSky Taranis X9E Tray Radio HAL Descriptor (STM32F407).
#[derive(Copy, Clone, Debug, Default)]
pub struct X9eHal;

impl Qx7HalDescriptor for X9eHal {
    const STICK_INVERT: [bool; 4] = [true, false, false, true];
    const S1_INVERT: bool = false;
    const S2_INVERT: bool = false;
    const LCD_VERT_INVERT: bool = false;
    const LCD_HORIZ_INVERT: bool = false;
    const IS_212X64_GRAY4: bool = true;
    const SW_SE: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 14),
        low: PinDef::new(Port::E, 7),
    };
    const SW_SF: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::E, 1));
    const SW_SG: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 2),
        low: PinDef::new(Port::E, 0),
    };
    const SW_SH: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::D, 14));
    const LED_STATUS: Option<PinDef> = None;
}

/// RadioLink AT9S Pro HAL Descriptor.
#[derive(Copy, Clone, Debug, Default)]
pub struct At9sProHal;

impl Qx7HalDescriptor for At9sProHal {
    const STICK_INVERT: [bool; 4] = [false, true, false, true];
    const S1_INVERT: bool = false;
    const S2_INVERT: bool = false;
    const LCD_VERT_INVERT: bool = false;
    const LCD_HORIZ_INVERT: bool = false;
    const ROTENC_PIN_B: u8 = 11;
    const ROTENC_INVERT: bool = false;
    const KEY_MDL: Option<PinDef> = None;
    const SW_SE: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 14),
        low: PinDef::new(Port::E, 7),
    };
    const SW_SF: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::E, 1));
    const SW_SG: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 2),
        low: PinDef::new(Port::E, 0),
    };
    const SW_SH: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::D, 14));
    const LED_STATUS: Option<PinDef> = None;
}

/// RadioMaster GX12 HAL Descriptor (verified against EdgeTX `hal.h`, `gx12.json`, and `gx12/bsp_io.cpp`).
#[derive(Copy, Clone, Debug, Default)]
pub struct Gx12Hal;

impl Qx7HalDescriptor for Gx12Hal {
    const STICK_INVERT: [bool; 4] = [false, false, false, false];
    const S1_INVERT: bool = true; // P1 (PA2) inverted per gx12.json
    const S2_INVERT: bool = true; // P2 (PA3) inverted per gx12.json
    const SD_DETECT: Option<PinDef> = None; // Soldered SPI flash chip (PD9 is BT RX)
    const LCD_VERT_INVERT: bool = false;
    const LCD_HORIZ_INVERT: bool = false;
    const IS_OLED_SSD1309: bool = true;
    const OLED_VCC_CS: Option<PinDef> = Some(PinDef::new(Port::D, 11)); // OLED VCC enable (EdgeTX hal.h:697)
    const HAS_PCA9555_SWITCHES: bool = true;
    const HAS_WS2812_SWITCH_LEDS: bool = true; // 8-LED WS2812 strip on PA8 (TIM1_CH1 + DMA2_Stream5 Ch6)
    const HAS_PA5_EXTRA_ADC: bool = true; // SL2 slider on PA5 (ADC1_IN5)
    const HAS_FLYSKY_HALL_GIMBALS: bool = true; // UART4 PA0/PA1 + HALL_SYNC PE7
    const EXT_RF_PWR: PinDef = PinDef::new(Port::E, 0);
    const KEY_ENTER: PinDef = PinDef::new(Port::A, 10);
    const SW_SA: SwitchDef = SwitchDef::None;
    const SW_SB: SwitchDef = SwitchDef::None;
    const SW_SC: SwitchDef = SwitchDef::None;
    const SW_SD: SwitchDef = SwitchDef::None;
    const SW_SE: SwitchDef = SwitchDef::None;
    const SW_SF: SwitchDef = SwitchDef::None;
    const SW_SG: SwitchDef = SwitchDef::None;
    const SW_SH: SwitchDef = SwitchDef::None;
    const LED_STATUS: Option<PinDef> = Some(PinDef::new(Port::A, 7));
}

// ============================================================================
// STM32F205 (Cortex-M3 @ 120 MHz) Legacy EdgeTX / OpenTX HAL Descriptors
// Verified pin-by-pin against EdgeTX `targets/taranis/hal.h` & `boards/hw_defs/*.json`
// ============================================================================

/// FrSky Taranis X9D+ (pre-2019, STM32F205xE) HAL Descriptor.
/// 212x64 4-bit grayscale SPI3 LCD, 6-button keypad, dual TIM4 backlight, CAT5137 I2C volume,
/// external JR bay on PA7 (`TIM8_CH1N`) + PD8 power + USART2 telemetry.
#[derive(Copy, Clone, Debug, Default)]
pub struct X9dpF2Hal;

impl Qx7HalDescriptor for X9dpF2Hal {
    const STICK_INVERT: [bool; 4] = [false, true, true, false];
    const S1_INVERT: bool = false;
    const S2_INVERT: bool = false;
    const SWAP_S1_S2_ADC: bool = true; // P1(S1)=PA6, P2(S2)=PB0 per x9d+.json
    const SWAP_LH_LV_ADC: bool = true; // LH=PA2, LV=PA3 per x9d+.json
    const LCD_VERT_INVERT: bool = false;
    const LCD_HORIZ_INVERT: bool = false;
    const IS_212X64_GRAY4: bool = true;
    const HAS_DUAL_BACKLIGHT_PD13_PD15: bool = true;
    const HAS_I2C_VOLUME_POT: bool = true; // CAT5137 @ 0x2E on I2C1
    const EEPROM_SCL: PinDef = PinDef::new(Port::B, 6);
    const EEPROM_SDA: PinDef = PinDef::new(Port::B, 7);
    const EEPROM_WP: PinDef = PinDef::new(Port::B, 9);
    const HAS_ROTARY_ENCODER: bool = false;
    const KEY_UP: Option<PinDef> = Some(PinDef::new(Port::E, 10)); // (+)
    const KEY_DOWN: Option<PinDef> = Some(PinDef::new(Port::E, 11)); // (-)
    const KEY_ENTER: PinDef = PinDef::new(Port::E, 12);
    const KEY_EXIT: PinDef = PinDef::new(Port::D, 2);
    const KEY_PAGE_PREV: PinDef = PinDef::new(Port::D, 7); // MENU
    const KEY_PAGE_NEXT: PinDef = PinDef::new(Port::D, 3); // PAGE
    const KEY_SYS: Option<PinDef> = None;
    const KEY_MDL: Option<PinDef> = None;
    const KEY_TELE: Option<PinDef> = None;
    const TRIM_T1: (PinDef, PinDef) = (PinDef::new(Port::E, 4), PinDef::new(Port::E, 3));
    const TRIM_T2: (PinDef, PinDef) = (PinDef::new(Port::E, 6), PinDef::new(Port::E, 5));
    const TRIM_T3: (PinDef, PinDef) = (PinDef::new(Port::C, 3), PinDef::new(Port::C, 2));
    const TRIM_T4: (PinDef, PinDef) = (PinDef::new(Port::C, 1), PinDef::new(Port::C, 13));
    const SW_SA: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::B, 5),
        low: PinDef::new(Port::E, 0),
    };
    const SW_SB: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 1),
        low: PinDef::new(Port::E, 2),
    };
    const SW_SC: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 15),
        low: PinDef::new(Port::A, 5),
    };
    const SW_SD: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 7),
        low: PinDef::new(Port::E, 13),
    };
    const SW_SE: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::B, 3),
        low: PinDef::new(Port::B, 4),
    };
    const SW_SF: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::E, 14));
    const SW_SG: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 9),
        low: PinDef::new(Port::E, 8),
    };
    const SW_SH: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::D, 14));
    const LED_STATUS: Option<PinDef> = None;
    const INT_RF_PWR: PinDef = PinDef::new(Port::C, 6);
    const INT_RF_BOOTCMD: Option<PinDef> = None;
    const EXT_RF_PWR: PinDef = PinDef::new(Port::D, 8);
    const EXT_RF_TX: ExternalRfTxPin = ExternalRfTxPin::Tim8Ch1nPa7;
    const TELEMETRY_DIR_TX_HIGH: bool = true;
}

/// FrSky Taranis Q X7 / X7S ACCST (STM32F205xE) HAL Descriptor (EdgeTX `x7.json`).
#[derive(Copy, Clone, Debug, Default)]
pub struct Qx7F2Hal;

impl Qx7HalDescriptor for Qx7F2Hal {
    const STICK_INVERT: [bool; 4] = [true, false, false, true];
    const S1_INVERT: bool = false;
    const S2_INVERT: bool = false;
    const LCD_VERT_INVERT: bool = false;
    const LCD_HORIZ_INVERT: bool = true;
    const EEPROM_SCL: PinDef = PinDef::new(Port::B, 6);
    const EEPROM_SDA: PinDef = PinDef::new(Port::B, 7);
    const EEPROM_WP: PinDef = PinDef::new(Port::B, 9);
    const ROTENC_PIN_B: u8 = 11;
    const ROTENC_INVERT: bool = false;
    const KEY_ENTER: PinDef = PinDef::new(Port::E, 10);
    const KEY_EXIT: PinDef = PinDef::new(Port::D, 2);
    const KEY_PAGE_PREV: PinDef = PinDef::new(Port::D, 7); // MENU
    const KEY_PAGE_NEXT: PinDef = PinDef::new(Port::D, 3); // PAGE
    const KEY_SYS: Option<PinDef> = None;
    const KEY_MDL: Option<PinDef> = None;
    const KEY_TELE: Option<PinDef> = None;
    const SW_SA: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 13),
        low: PinDef::new(Port::E, 7),
    };
    const SW_SB: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::A, 5),
        low: PinDef::new(Port::E, 15),
    };
    const SW_SC: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 0),
        low: PinDef::new(Port::D, 11),
    };
    const SW_SD: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 2),
        low: PinDef::new(Port::E, 1),
    };
    const SW_SF: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::E, 14));
    const SW_SH: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::D, 14));
    const LED_STATUS: Option<PinDef> = Some(PinDef::new(Port::C, 4));
    const INT_RF_PWR: PinDef = PinDef::new(Port::C, 6);
    const INT_RF_BOOTCMD: Option<PinDef> = None;
    const EXT_RF_PWR: PinDef = PinDef::new(Port::D, 8);
    const EXT_RF_TX: ExternalRfTxPin = ExternalRfTxPin::Tim8Ch1nPa7;
    const TELEMETRY_DIR_TX_HIGH: bool = true;
}

/// RadioMaster TX12 Mk1 (STM32F205xE) HAL Descriptor (EdgeTX `tx12.json`).
#[derive(Copy, Clone, Debug, Default)]
pub struct Tx12F2Hal;

impl Qx7HalDescriptor for Tx12F2Hal {
    // Matches PocketHal / ZorroHal: RV=false, RH=true, LV=false, LH=true (fixes A/E inversion #90)
    const STICK_INVERT: [bool; 4] = [false, true, false, true];
    const S1_INVERT: bool = true;
    const S2_INVERT: bool = true;
    const LCD_VERT_INVERT: bool = true;
    const LCD_HORIZ_INVERT: bool = false;
    const EEPROM_SCL: PinDef = PinDef::new(Port::B, 6);
    const EEPROM_SDA: PinDef = PinDef::new(Port::B, 7);
    const EEPROM_WP: PinDef = PinDef::new(Port::B, 9);
    const KEY_ENTER: PinDef = PinDef::new(Port::A, 13);
    const KEY_EXIT: PinDef = PinDef::new(Port::B, 3);
    const KEY_PAGE_PREV: PinDef = PinDef::new(Port::D, 3);
    const KEY_PAGE_NEXT: PinDef = PinDef::new(Port::D, 7);
    const KEY_SYS: Option<PinDef> = Some(PinDef::new(Port::B, 4));
    const KEY_MDL: Option<PinDef> = Some(PinDef::new(Port::E, 11));
    const KEY_TELE: Option<PinDef> = Some(PinDef::new(Port::D, 2));
    const SW_SA: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::C, 13));
    const SW_SB: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::A, 5),
        low: PinDef::new(Port::E, 15),
    };
    const SW_SC: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 0),
        low: PinDef::new(Port::D, 11),
    };
    const SW_SD: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::E, 8));
    const SW_SE: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 13),
        low: PinDef::new(Port::E, 7),
    };
    const SW_SF: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 2),
        low: PinDef::new(Port::E, 1),
    };
    const LED_STATUS: Option<PinDef> = Some(PinDef::new(Port::B, 1));
    const INT_RF_PWR: PinDef = PinDef::new(Port::C, 6);
    const INT_RF_BOOTCMD: Option<PinDef> = None;
    const INT_RF_UART: InternalRfUart = InternalRfUart::Usart3Pb10Pb11;
    const EXT_RF_PWR: PinDef = PinDef::new(Port::D, 8);
    const EXT_RF_TX: ExternalRfTxPin = ExternalRfTxPin::Tim8Ch1nPa7;
    const TELEMETRY_DIR_TX_HIGH: bool = true;
}

/// Jumper T12 (STM32F205xE) HAL Descriptor (EdgeTX `t12.json`, 6-button keypad, internal USART3 MPM).
#[derive(Copy, Clone, Debug, Default)]
pub struct T12F2Hal;

impl Qx7HalDescriptor for T12F2Hal {
    const STICK_INVERT: [bool; 4] = [true, false, false, true];
    const S1_INVERT: bool = false;
    const S2_INVERT: bool = false;
    const LCD_VERT_INVERT: bool = true;
    const LCD_HORIZ_INVERT: bool = false;
    const EEPROM_SCL: PinDef = PinDef::new(Port::B, 6);
    const EEPROM_SDA: PinDef = PinDef::new(Port::B, 7);
    const EEPROM_WP: PinDef = PinDef::new(Port::B, 9);
    const HAS_ROTARY_ENCODER: bool = false;
    const KEY_UP: Option<PinDef> = Some(PinDef::new(Port::E, 9));
    const KEY_DOWN: Option<PinDef> = Some(PinDef::new(Port::E, 11));
    const KEY_ENTER: PinDef = PinDef::new(Port::E, 10);
    const KEY_EXIT: PinDef = PinDef::new(Port::D, 2);
    const KEY_PAGE_PREV: PinDef = PinDef::new(Port::D, 7);
    const KEY_PAGE_NEXT: PinDef = PinDef::new(Port::D, 3);
    const KEY_SYS: Option<PinDef> = None;
    const KEY_MDL: Option<PinDef> = None;
    const KEY_TELE: Option<PinDef> = None;
    const SW_SA: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 13),
        low: PinDef::new(Port::E, 7),
    };
    const SW_SB: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::A, 5),
        low: PinDef::new(Port::E, 15),
    };
    const SW_SC: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 0),
        low: PinDef::new(Port::D, 11),
    };
    const SW_SD: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 2),
        low: PinDef::new(Port::E, 1),
    };
    const SW_SE: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::E, 14));
    const SW_SF: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::D, 14));
    const LED_STATUS: Option<PinDef> = Some(PinDef::new(Port::C, 4));
    const INT_RF_PWR: PinDef = PinDef::new(Port::C, 6);
    const INT_RF_BOOTCMD: Option<PinDef> = None;
    const INT_RF_UART: InternalRfUart = InternalRfUart::Usart3Pb10Pb11;
    const EXT_RF_PWR: PinDef = PinDef::new(Port::D, 8);
    const EXT_RF_TX: ExternalRfTxPin = ExternalRfTxPin::Tim8Ch1nPa7;
    const TELEMETRY_DIR_TX_HIGH: bool = true;
}

/// Jumper T-Lite (STM32F205xE) HAL Descriptor (EdgeTX `tlite.json`, 6-button keypad, internal USART3 MPM).
#[derive(Copy, Clone, Debug, Default)]
pub struct TLiteF2Hal;

impl Qx7HalDescriptor for TLiteF2Hal {
    const STICK_INVERT: [bool; 4] = [true, false, false, true];
    const HAS_S1: bool = false;
    const HAS_S2: bool = false;
    const LCD_VERT_INVERT: bool = true;
    const LCD_HORIZ_INVERT: bool = false;
    const EEPROM_SCL: PinDef = PinDef::new(Port::B, 6);
    const EEPROM_SDA: PinDef = PinDef::new(Port::B, 7);
    const EEPROM_WP: PinDef = PinDef::new(Port::B, 9);
    const HAS_ROTARY_ENCODER: bool = false;
    const KEY_UP: Option<PinDef> = Some(PinDef::new(Port::E, 9));
    const KEY_DOWN: Option<PinDef> = Some(PinDef::new(Port::E, 11));
    const KEY_ENTER: PinDef = PinDef::new(Port::E, 10);
    const KEY_EXIT: PinDef = PinDef::new(Port::D, 2);
    const KEY_PAGE_PREV: PinDef = PinDef::new(Port::D, 7);
    const KEY_PAGE_NEXT: PinDef = PinDef::new(Port::D, 3);
    const KEY_SYS: Option<PinDef> = None;
    const KEY_MDL: Option<PinDef> = None;
    const KEY_TELE: Option<PinDef> = None;
    const SW_SA: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 13),
        low: PinDef::new(Port::E, 7),
    };
    const SW_SB: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 2),
        low: PinDef::new(Port::E, 1),
    };
    const SW_SC: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::E, 14));
    const SW_SD: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::D, 14));
    const LED_STATUS: Option<PinDef> = Some(PinDef::new(Port::B, 1));
    const INT_RF_PWR: PinDef = PinDef::new(Port::C, 6);
    const INT_RF_BOOTCMD: Option<PinDef> = Some(PinDef::new(Port::A, 5));
    const INT_RF_UART: InternalRfUart = InternalRfUart::Usart3Pb10Pb11;
    const EXT_RF_PWR: PinDef = PinDef::new(Port::D, 8);
    const EXT_RF_TX: ExternalRfTxPin = ExternalRfTxPin::Tim8Ch1nPa7;
    const TELEMETRY_DIR_TX_HIGH: bool = true;
}

/// Jumper T-Lite V2 F4 (STM32F407xE) HAL Descriptor — identical pinout to `TLiteF2Hal` per EdgeTX `CMakeLists.txt:251`.
pub type TLiteF4Hal = TLiteF2Hal;

/// FrSky Taranis X9 Lite (STM32F205xE) HAL Descriptor (verified against EdgeTX `x9lite.json` & `hal.h`).
#[derive(Copy, Clone, Debug, Default)]
pub struct X9LiteF2Hal;

impl Qx7HalDescriptor for X9LiteF2Hal {
    const STICK_INVERT: [bool; 4] = [true, false, false, true]; // [RV=inv, RH, LV, LH=inv]
    const S1_INVERT: bool = false;
    const HAS_S2: bool = false;
    const IS_X9LITE_ADC_LAYOUT: bool = true;
    const LCD_VERT_INVERT: bool = false;
    const LCD_HORIZ_INVERT: bool = true;
    const LCD_NCS_PIN: PinDef = PinDef::new(Port::D, 3); // PA15 is INT_RF_PWR
    const LCD_RST_PIN: PinDef = PinDef::new(Port::D, 2); // PD12 is Trainer Out
    const HAS_TIM1_CH3_PA10_BACKLIGHT: bool = true; // PA10 TIM1_CH3 + BDTR.MOE
    const EEPROM_SCL: PinDef = PinDef::new(Port::B, 8);
    const EEPROM_SDA: PinDef = PinDef::new(Port::B, 9);
    const EEPROM_WP: PinDef = PinDef::new(Port::D, 7);
    const SD_DETECT: Option<PinDef> = Some(PinDef::new(Port::D, 10)); // PD9 is Trim T4
    const ROTENC_PIN_A: u8 = 10; // PE10
    const ROTENC_PIN_B: u8 = 12; // PE12
    const ROTENC_INVERT: bool = false;
    const KEY_ENTER: PinDef = PinDef::new(Port::E, 11);
    const KEY_EXIT: PinDef = PinDef::new(Port::E, 9);
    const KEY_PAGE_PREV: PinDef = PinDef::new(Port::E, 7); // MENU
    const KEY_PAGE_NEXT: PinDef = PinDef::new(Port::E, 8); // PAGE
    const KEY_SYS: Option<PinDef> = None;
    const KEY_MDL: Option<PinDef> = None;
    const KEY_TELE: Option<PinDef> = None;
    const TRIM_T1: (PinDef, PinDef) = (PinDef::new(Port::C, 5), PinDef::new(Port::C, 4));
    const TRIM_T2: (PinDef, PinDef) = (PinDef::new(Port::B, 1), PinDef::new(Port::B, 0));
    const TRIM_T3: (PinDef, PinDef) = (PinDef::new(Port::E, 14), PinDef::new(Port::E, 13));
    const TRIM_T4: (PinDef, PinDef) = (PinDef::new(Port::D, 9), PinDef::new(Port::D, 8));
    const SW_SA: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 1),
        low: PinDef::new(Port::E, 0),
    };
    const SW_SB: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::B, 5),
        low: PinDef::new(Port::B, 4),
    };
    const SW_SC: SwitchDef = SwitchDef::ThreePos {
        high: PinDef::new(Port::E, 3),
        low: PinDef::new(Port::E, 2),
    };
    const SW_SD: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::C, 13));
    const SW_SE: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::A, 5));
    const PWR_ON_PIN: PinDef = PinDef::new(Port::A, 6);
    const PWR_SWITCH_PIN: PinDef = PinDef::new(Port::A, 7);
    const LED_STATUS: Option<PinDef> = Some(PinDef::new(Port::E, 6));
    const INT_RF_PWR: PinDef = PinDef::new(Port::A, 15);
    const INT_RF_BOOTCMD: Option<PinDef> = None;
    const INT_RF_UART: InternalRfUart = InternalRfUart::Usart1Pb6Pb7;
    const EXT_RF_PWR: PinDef = PinDef::new(Port::A, 8);
    const EXT_RF_TX: ExternalRfTxPin = ExternalRfTxPin::Usart6Pc6Pc7;
    const TELEMETRY_DIR_TX_HIGH: bool = false;
}

/// FrSky Taranis X9 Lite S (STM32F205xE) HAL Descriptor (EdgeTX `x9lites.json`: adds SF=PC3, SG=PC2).
#[derive(Copy, Clone, Debug, Default)]
pub struct X9LiteSF2Hal;

impl Qx7HalDescriptor for X9LiteSF2Hal {
    const STICK_INVERT: [bool; 4] = X9LiteF2Hal::STICK_INVERT;
    const S1_INVERT: bool = X9LiteF2Hal::S1_INVERT;
    const HAS_S2: bool = X9LiteF2Hal::HAS_S2;
    const IS_X9LITE_ADC_LAYOUT: bool = X9LiteF2Hal::IS_X9LITE_ADC_LAYOUT;
    const LCD_VERT_INVERT: bool = X9LiteF2Hal::LCD_VERT_INVERT;
    const LCD_HORIZ_INVERT: bool = X9LiteF2Hal::LCD_HORIZ_INVERT;
    const LCD_NCS_PIN: PinDef = X9LiteF2Hal::LCD_NCS_PIN;
    const LCD_RST_PIN: PinDef = X9LiteF2Hal::LCD_RST_PIN;
    const HAS_TIM1_CH3_PA10_BACKLIGHT: bool = X9LiteF2Hal::HAS_TIM1_CH3_PA10_BACKLIGHT;
    const EEPROM_SCL: PinDef = X9LiteF2Hal::EEPROM_SCL;
    const EEPROM_SDA: PinDef = X9LiteF2Hal::EEPROM_SDA;
    const EEPROM_WP: PinDef = X9LiteF2Hal::EEPROM_WP;
    const SD_DETECT: Option<PinDef> = X9LiteF2Hal::SD_DETECT;
    const ROTENC_PIN_A: u8 = X9LiteF2Hal::ROTENC_PIN_A;
    const ROTENC_PIN_B: u8 = X9LiteF2Hal::ROTENC_PIN_B;
    const ROTENC_INVERT: bool = X9LiteF2Hal::ROTENC_INVERT;
    const KEY_ENTER: PinDef = X9LiteF2Hal::KEY_ENTER;
    const KEY_EXIT: PinDef = X9LiteF2Hal::KEY_EXIT;
    const KEY_PAGE_PREV: PinDef = X9LiteF2Hal::KEY_PAGE_PREV;
    const KEY_PAGE_NEXT: PinDef = X9LiteF2Hal::KEY_PAGE_NEXT;
    const KEY_SYS: Option<PinDef> = X9LiteF2Hal::KEY_SYS;
    const KEY_MDL: Option<PinDef> = X9LiteF2Hal::KEY_MDL;
    const KEY_TELE: Option<PinDef> = X9LiteF2Hal::KEY_TELE;
    const TRIM_T1: (PinDef, PinDef) = X9LiteF2Hal::TRIM_T1;
    const TRIM_T2: (PinDef, PinDef) = X9LiteF2Hal::TRIM_T2;
    const TRIM_T3: (PinDef, PinDef) = X9LiteF2Hal::TRIM_T3;
    const TRIM_T4: (PinDef, PinDef) = X9LiteF2Hal::TRIM_T4;
    const SW_SA: SwitchDef = X9LiteF2Hal::SW_SA;
    const SW_SB: SwitchDef = X9LiteF2Hal::SW_SB;
    const SW_SC: SwitchDef = X9LiteF2Hal::SW_SC;
    const SW_SD: SwitchDef = X9LiteF2Hal::SW_SD;
    const SW_SE: SwitchDef = X9LiteF2Hal::SW_SE;
    const SW_SF: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::C, 3));
    const SW_SG: SwitchDef = SwitchDef::TwoPos(PinDef::new(Port::C, 2));
    const PWR_ON_PIN: PinDef = X9LiteF2Hal::PWR_ON_PIN;
    const PWR_SWITCH_PIN: PinDef = X9LiteF2Hal::PWR_SWITCH_PIN;
    const LED_STATUS: Option<PinDef> = X9LiteF2Hal::LED_STATUS;
    const INT_RF_PWR: PinDef = X9LiteF2Hal::INT_RF_PWR;
    const INT_RF_BOOTCMD: Option<PinDef> = X9LiteF2Hal::INT_RF_BOOTCMD;
    const INT_RF_UART: InternalRfUart = X9LiteF2Hal::INT_RF_UART;
    const EXT_RF_PWR: PinDef = X9LiteF2Hal::EXT_RF_PWR;
    const EXT_RF_TX: ExternalRfTxPin = X9LiteF2Hal::EXT_RF_TX;
    const TELEMETRY_DIR_TX_HIGH: bool = X9LiteF2Hal::TELEMETRY_DIR_TX_HIGH;
}

/// Dual PCA9555 / TCA9539 I2C2 (PB10 SCL, PB11 SDA) 16-bit GPIO switch expander driver for GX12.
/// - `0x74`: Primary switches SA..SH (EdgeTX `gx12.json` bit mapping)
/// - `0x75`: 6 Function Switches SW1..SW6 (bits 0..5, active LOW)
/// - `PE15`: Active-LOW hardware reset pin (`IO_RESET_GPIO`, driven HIGH during normal operation).
pub mod pca9555 {
    use super::*;

    const PCA9555_ADDR_SW: u8 = 0x74;
    const PCA9555_ADDR_FS: u8 = 0x75;
    const IO_RESET_PIN: PinDef = PinDef::new(Port::E, 15);
    const I2C_TIMEOUT: u32 = 15_000;

    static mut CACHED_SW_PORTS: u16 = 0xFFFF;
    static mut CACHED_FS_PORTS: u16 = 0xFFFF;

    /// Initialize I2C2 on PB10 (SCL, AF4) and PB11 (SDA, AF4) at 400 kHz Fast Mode (APB1 = 42 MHz)
    /// and release the PCA9555/TCA9539 expanders from reset via `PE15` HIGH.
    pub fn init() {
        unsafe {
            let rcc = &*pac::RCC::ptr();
            let gpiob = &*pac::GPIOB::ptr();
            let i2c2 = &*pac::I2C2::ptr();

            // 0. Release PCA9555/TCA9539 expanders from reset (IO_RESET_GPIO = PE15 HIGH)
            IO_RESET_PIN.enable_clock_and_output(true);
            cortex_m::asm::delay(crate::chip::CYCLES_PER_US * 50); // ~50 us settle after reset release

            // 1. Enable GPIOB (bit 1) and I2C2 (APB1 bit 22) clocks with read-back (ES0182 2.1.13)
            rcc.ahb1enr().modify(|r, w| w.bits(r.bits() | (1 << 1)));
            let _ = rcc.ahb1enr().read().bits();
            rcc.apb1enr().modify(|r, w| w.bits(r.bits() | (1 << 22)));
            let _ = rcc.apb1enr().read().bits();

            // 2. Configure PB10 (SCL) and PB11 (SDA): AF4, Open-Drain, Pull-Up, Very High Speed
            gpiob
                .otyper()
                .modify(|r, w| w.bits(r.bits() | (1 << 10) | (1 << 11)));
            gpiob
                .ospeedr()
                .modify(|r, w| w.bits(r.bits() | (0x03 << 20) | (0x03 << 22)));
            gpiob.pupdr().modify(|r, w| {
                w.bits((r.bits() & !((0x03 << 20) | (0x03 << 22))) | (0x01 << 20) | (0x01 << 22))
            });
            gpiob.afrh().modify(|r, w| {
                let mask = (0x0F << 8) | (0x0F << 12);
                let af4 = (0x04 << 8) | (0x04 << 12);
                w.bits((r.bits() & !mask) | af4)
            });
            gpiob.moder().modify(|r, w| {
                w.bits((r.bits() & !((0x03 << 20) | (0x03 << 22))) | (0x02 << 20) | (0x02 << 22))
            });

            // 3. Reset and configure I2C2 for 400 kHz Fast Mode
            i2c2.cr1().write(|w| w.bits(1 << 15)); // SWRST = 1
            i2c2.cr1().write(|w| w.bits(0));
            i2c2.cr2().write(|w| w.bits(crate::chip::I2C_APB1_MHZ as u16));
            i2c2.ccr().write(|w| w.bits(((1 << 15) | crate::chip::I2C_CCR_400K) as u16));
            i2c2.trise().write(|w| w.bits(crate::chip::I2C_TRISE_400K as u16));
            i2c2.cr1().write(|w| w.bits(1 << 0)); // PE = 1

            // 4. Initial read of both switch expander (0x74) and function-switch expander (0x75)
            if let Some(val) = read_ports_raw(PCA9555_ADDR_SW) {
                CACHED_SW_PORTS = val;
            }
            if let Some(val) = read_ports_raw(PCA9555_ADDR_FS) {
                CACHED_FS_PORTS = val;
            }
        }
    }

    #[inline]
    unsafe fn abort_i2c2(i2c2: &pac::i2c1::RegisterBlock) {
        i2c2.sr1().write(|w| w.bits(0));
        i2c2.cr1()
            .modify(|r, w| w.bits((r.bits() & !(1 << 11)) | (1 << 9))); // POS = 0, STOP = 1
    }

    /// Perform RM0090 27.3.3 2-byte POS=1 Master Receiver read of Input Port 0 & 1 (`cmd = 0x00`).
    fn read_ports_raw(addr7: u8) -> Option<u16> {
        let i2c2 = unsafe { &*pac::I2C2::ptr() };
        unsafe {
            // Clear any sticky error flags (BERR, ARLO, AF, OVR)
            i2c2.sr1().write(|w| w.bits(0));

            // 1. Generate START
            i2c2.cr1().modify(|r, w| w.bits(r.bits() | (1 << 8)));
            let mut t = I2C_TIMEOUT;
            while (i2c2.sr1().read().bits() & (1 << 0)) == 0 {
                t -= 1;
                if t == 0 {
                    abort_i2c2(i2c2);
                    return None;
                }
            }

            // 2. Send slave address + Write
            i2c2.dr().write(|w| w.bits(((addr7 as u32) << 1) as u16));
            t = I2C_TIMEOUT;
            while (i2c2.sr1().read().bits() & (1 << 1)) == 0 {
                if (i2c2.sr1().read().bits() & (1 << 10)) != 0 {
                    abort_i2c2(i2c2);
                    return None;
                }
                t -= 1;
                if t == 0 {
                    abort_i2c2(i2c2);
                    return None;
                }
            }
            let _ = i2c2.sr1().read().bits();
            let _ = i2c2.sr2().read().bits();

            // 3. Write command byte 0x00 (Input Port 0)
            i2c2.dr().write(|w| w.bits(0x00));
            t = I2C_TIMEOUT;
            while (i2c2.sr1().read().bits() & (1 << 2)) == 0 {
                if (i2c2.sr1().read().bits() & (1 << 10)) != 0 {
                    abort_i2c2(i2c2);
                    return None;
                }
                t -= 1;
                if t == 0 {
                    abort_i2c2(i2c2);
                    return None;
                }
            }

            // 4. Generate Repeated START
            i2c2.cr1().modify(|r, w| w.bits(r.bits() | (1 << 8)));
            t = I2C_TIMEOUT;
            while (i2c2.sr1().read().bits() & (1 << 0)) == 0 {
                t -= 1;
                if t == 0 {
                    abort_i2c2(i2c2);
                    return None;
                }
            }

            // 5. Send slave address + Read
            i2c2.dr().write(|w| w.bits((((addr7 as u32) << 1) | 1) as u16));
            t = I2C_TIMEOUT;
            while (i2c2.sr1().read().bits() & (1 << 1)) == 0 {
                if (i2c2.sr1().read().bits() & (1 << 10)) != 0 {
                    abort_i2c2(i2c2);
                    return None;
                }
                t -= 1;
                if t == 0 {
                    abort_i2c2(i2c2);
                    return None;
                }
            }

            // 6. RM0090 27.3.3 2-byte reception: POS=1, clear ADDR, clear ACK, wait BTF, STOP, read 2 bytes
            i2c2.cr1()
                .modify(|r, w| w.bits(r.bits() | (1 << 11) | (1 << 10)));
            cortex_m::interrupt::free(|_| {
                let _ = i2c2.sr1().read().bits();
                let _ = i2c2.sr2().read().bits();
                i2c2.cr1().modify(|r, w| w.bits(r.bits() & !(1 << 10))); // ACK = 0
            });

            t = I2C_TIMEOUT;
            while (i2c2.sr1().read().bits() & (1 << 2)) == 0 {
                t -= 1;
                if t == 0 {
                    abort_i2c2(i2c2);
                    return None;
                }
            }

            i2c2.cr1().modify(|r, w| w.bits(r.bits() | (1 << 9))); // STOP = 1
            let port0 = (i2c2.dr().read().bits() & 0xFF) as u16;
            let port1 = (i2c2.dr().read().bits() & 0xFF) as u16;
            i2c2.cr1().modify(|r, w| w.bits(r.bits() & !(1 << 11))); // POS = 0

            Some(port0 | (port1 << 8))
        }
    }

    /// Pulse active-LOW `IO_RESET_GPIO` (`PE15`) to recover a wedged PCA9555/TCA9539 expander.
    #[inline]
    fn pulse_reset() {
        IO_RESET_PIN.set_low();
        cortex_m::asm::delay(crate::chip::CYCLES_PER_US * 2); // ~2 us (>= 6 ns datasheet min)
        IO_RESET_PIN.set_high();
    }

    /// Refresh cached switch (`0x74`) and function-switch (`0x75`) expander state and return
    /// `(SA_adc, SB_adc, SC_adc, SD_adc)` per EdgeTX `gx12.json` pinout.
    pub fn poll_primary_virtual_adc() -> (u16, u16, u16, u16) {
        let ports = unsafe {
            if let Some(val) = read_ports_raw(PCA9555_ADDR_SW) {
                CACHED_SW_PORTS = val;
            } else {
                pulse_reset();
            }
            if let Some(val) = read_ports_raw(PCA9555_ADDR_FS) {
                CACHED_FS_PORTS = val;
            }
            CACHED_SW_PORTS
        };

        let is_low = |bit: u8| ((ports >> bit) & 1) == 0;
        let two_pos_adc = |bit: u8| if is_low(bit) { 4000 } else { 100 };
        let three_pos_adc = |high_bit: u8, low_bit: u8| {
            if is_low(high_bit) {
                100
            } else if is_low(low_bit) {
                4000
            } else {
                2048
            }
        };

        (
            two_pos_adc(14),       // SA (PCA95XX_PIN_14)
            three_pos_adc(10, 11), // SB (high=PIN_10, low=PIN_11)
            three_pos_adc(5, 4),   // SC (high=PIN_5, low=PIN_4)
            two_pos_adc(1),        // SD (PCA95XX_PIN_1)
        )
    }

    /// Return decoded `(SE, SF, SG, SH)` from cached `0x74` PCA9555 state (EdgeTX `gx12.json`).
    pub fn read_ext_switches() -> (SwitchPos, SwitchPos, SwitchPos, SwitchPos) {
        let ports = unsafe { CACHED_SW_PORTS };
        let is_low = |bit: u8| ((ports >> bit) & 1) == 0;
        let two_pos = |bit: u8| {
            if is_low(bit) {
                SwitchPos::Down
            } else {
                SwitchPos::Up
            }
        };
        let three_pos = |high_bit: u8, low_bit: u8| {
            if is_low(high_bit) {
                SwitchPos::Up
            } else if is_low(low_bit) {
                SwitchPos::Down
            } else {
                SwitchPos::Mid
            }
        };

        (
            three_pos(12, 13), // SE (high=PIN_12, low=PIN_13)
            three_pos(3, 2),   // SF (high=PIN_3, low=PIN_2)
            two_pos(15),       // SG (PCA95XX_PIN_15)
            two_pos(0),        // SH (PCA95XX_PIN_0)
        )
    }

    /// Return 6-button Function Switch pressed bitmask (bits 0..5 = SW1..SW6, active LOW on `0x75`).
    pub fn read_func_switches() -> u8 {
        let ports = unsafe { CACHED_FS_PORTS };
        ((!ports) & 0x3F) as u8
    }

    /// Return GX12 illuminated toggle switch bits for WS2812 indices 6 (`SD`, `PIN_1`) and 7 (`SA`, `PIN_14`).
    pub fn read_sa_sd_led_bits() -> u8 {
        let ports = unsafe { CACHED_SW_PORTS };
        let mut bits = 0u8;
        if ((ports >> 1) & 1) == 0 {
            bits |= 1 << 6; // SD active (cfs_idx = 6)
        }
        if ((ports >> 14) & 1) == 0 {
            bits |= 1 << 7; // SA active (cfs_idx = 7)
        }
        bits
    }
}

/// GX12 8-LED WS2812 switch strip driver on `PA8` (`TIM1_CH1` AF1 + `DMA2_Stream5` Ch 6).
///
/// Verified against STM32F407 RM0090 (Table 43, §10.3.17, §17.4) and EdgeTX `gx12.json` /
/// `stm32_rgbleds.cpp` (`RGB_LEDS_900NS` @ 168 MHz APB2 timer clock, `RGBLEDS_GRB` byte order):
/// - Period: `154` ticks (`ARR = 153`) = `916.7 ns` (spec `917 ns`)
/// - Bit `1` high: `98` ticks = `583.3 ns` (spec `583 ns`)
/// - Bit `0` high: `42` ticks = `250.0 ns` (spec `250 ns`)
/// - Indices `0..5`: `SW1..SW6`; index `6`: `SD`; index `7`: `SA`.
pub mod ws2812 {
    use core::sync::atomic::{fence, Ordering};
    use stm32f4::stm32f407 as pac;

    const LED_COUNT: usize = 8;
    const LEAD_ZERO_SLOTS: usize = 2;
    const TRAIL_ZERO_SLOTS: usize = 4;
    const FRAME_SLOTS: usize = LEAD_ZERO_SLOTS + (LED_COUNT * 24) + TRAIL_ZERO_SLOTS;

    const TIM1_ARR: u32 = 153; // 154 ticks @ 168 MHz = 916.7 ns
    const T1H_TICKS: u16 = 98; // 583.3 ns
    const T0H_TICKS: u16 = 42; // 250.0 ns

    static mut DMA_BUF: [u16; FRAME_SLOTS] = [0; FRAME_SLOTS];
    static mut INITIALIZED: bool = false;
    static mut LAST_MASK: u16 = 0xFFFF; // Sentinel forces initial flush after boot

    /// Initialize `PA8` (AF1, pull-down, high-speed), `TIM1_CH1` PWM1 (CCR1=0), and `DMA2` clock.
    /// Keeps `PA8` actively driven LOW (`CCR1 = 0`) between frames so the WS2812 reset latch holds.
    pub fn init() {
        unsafe {
            let rcc = &*pac::RCC::ptr();
            let gpioa = &*pac::GPIOA::ptr();
            let tim1 = &*pac::TIM1::ptr();

            // 1. Enable GPIOA (bit 0) + DMA2 (bit 22) and TIM1 (APB2 bit 0) clocks (ES0182 §2.1.13)
            rcc.ahb1enr()
                .modify(|r, w| w.bits(r.bits() | (1 << 0) | (1 << 22)));
            let _ = rcc.ahb1enr().read().bits();
            rcc.apb2enr().modify(|r, w| w.bits(r.bits() | (1 << 0)));
            let _ = rcc.apb2enr().read().bits();

            // 2. Configure PA8: AF1 (TIM1_CH1), push-pull, very high speed, pull-down
            gpioa
                .moder()
                .modify(|r, w| w.bits((r.bits() & !(0x03 << 16)) | (0x02 << 16)));
            gpioa.otyper().modify(|r, w| w.bits(r.bits() & !(1 << 8)));
            gpioa
                .ospeedr()
                .modify(|r, w| w.bits((r.bits() & !(0x03 << 16)) | (0x03 << 16)));
            gpioa
                .pupdr()
                .modify(|r, w| w.bits((r.bits() & !(0x03 << 16)) | (0x02 << 16)));
            gpioa
                .afrh()
                .modify(|r, w| w.bits((r.bits() & !0x0F) | 0x01));

            // 3. Configure TIM1_CH1 in PWM Mode 1 with preload and CCR1 = 0 (constant LOW)
            tim1.cr1().write(|w| w.bits(0));
            tim1.dier().write(|w| w.bits(0));
            tim1.psc().write(|w| w.bits(0));
            tim1.arr().write(|w| w.bits(TIM1_ARR));
            tim1.ccr1().write(|w| w.bits(0));
            tim1.ccmr1_output()
                .write(|w| w.bits((0b110 << 4) | (1 << 3))); // OC1M=PWM1, OC1PE=1
            tim1.ccer().write(|w| w.bits(1 << 0)); // CC1E=1, active high
            tim1.bdtr().write(|w| w.bits((1 << 15) | (1 << 11))); // MOE=1, OSSR=1
            tim1.egr().write(|w| w.bits(1 << 0)); // UG=1 to load shadow regs
            tim1.sr().write(|w| w.bits(0));
            tim1.cr1().write(|w| w.bits((1 << 7) | (1 << 0))); // ARPE=1, CEN=1

            INITIALIZED = true;
            LAST_MASK = 0xFFFF;
        }
    }

    #[inline]
    fn encode_byte(dst: *mut u16, offset: usize, mut val: u8) {
        for bit in 0..8 {
            let ticks = if (val & 0x80) != 0 {
                T1H_TICKS
            } else {
                T0H_TICKS
            };
            unsafe {
                core::ptr::write_volatile(dst.add(offset + bit), ticks);
            }
            val <<= 1;
        }
    }

    /// Update the 8 GX12 switch LEDs (`bits 0..5 = SW1..SW6`, `bit 6 = SD`, `bit 7 = SA`).
    /// Non-blocking: skips if a 180 us DMA frame is still in flight and retries on the next tick.
    pub fn update(mask: u8) {
        unsafe {
            if !INITIALIZED {
                return;
            }
            let dma2 = &*pac::DMA2::ptr();
            let tim1 = &*pac::TIM1::ptr();
            let stream5 = &dma2.st(5);

            // If previous DMA frame is still active, retry on the next tick.
            if (stream5.cr().read().bits() & 1) != 0 {
                return;
            }

            // DMA completed: disable UDE request source so TIM1 stays quiet with CCR1 = 0.
            tim1.dier().modify(|r, w| w.bits(r.bits() & !(1 << 8)));

            if LAST_MASK == mask as u16 {
                return;
            }

            // Fill DMA buffer (GRB byte order, 2 leading + 4 trailing zero slots)
            let buf_ptr = core::ptr::addr_of_mut!(DMA_BUF) as *mut u16;
            for i in 0..LEAD_ZERO_SLOTS {
                core::ptr::write_volatile(buf_ptr.add(i), 0);
            }
            for led in 0..LED_COUNT {
                let on = (mask & (1u8 << led)) != 0;
                let (r, g, b): (u8, u8, u8) = if !on {
                    (0, 0, 0)
                } else if led < 6 {
                    // SW1..SW6: crisp cyan-white
                    (0, 48, 64)
                } else if led == 6 {
                    // SD (cfs_idx 6): emerald green
                    (0, 56, 20)
                } else {
                    // SA (cfs_idx 7): warm amber/rust
                    (64, 24, 0)
                };
                let base = LEAD_ZERO_SLOTS + (led * 24);
                encode_byte(buf_ptr, base, g);
                encode_byte(buf_ptr, base + 8, r);
                encode_byte(buf_ptr, base + 16, b);
            }
            let trail_start = LEAD_ZERO_SLOTS + (LED_COUNT * 24);
            for i in 0..TRAIL_ZERO_SLOTS {
                core::ptr::write_volatile(buf_ptr.add(trail_start + i), 0);
            }

            fence(Ordering::Release);
            cortex_m::asm::dsb();

            // Clear DMA2 Stream 5 flags (HIFCR bits 11:6 = 0x3D << 6, RM0090 §10.5.4)
            dma2.hifcr().write(|w| w.bits(0x3D << 6));
            stream5.par().write(|w| w.bits(tim1.ccr1().as_ptr() as u32));
            stream5.m0ar().write(|w| w.bits(buf_ptr as u32));
            stream5.ndtr().write(|w| w.bits(FRAME_SLOTS as u32));
            stream5.cr().write(|w| {
                w.bits(
                    (6 << 25) // CHSEL = 6 (TIM1_UP, RM0090 Table 43)
                        | (2 << 16) // PL = High
                        | (1 << 13) // MSIZE = 16-bit
                        | (1 << 11) // PSIZE = 16-bit
                        | (1 << 10) // MINC = 1
                        | (1 << 6) // DIR = Memory-to-Peripheral
                        | (1 << 0), // EN = 1
                )
            });

            // Start frame on next TIM1 update event
            tim1.cnt().write(|w| w.bits(0));
            tim1.sr().write(|w| w.bits(0));
            tim1.dier().modify(|r, w| w.bits(r.bits() | (1 << 8))); // UDE = 1

            LAST_MASK = mask as u16;
        }
    }
}
