use core::marker::PhantomData;
use ferrox_core::hal::KeyDriver;
use ferrox_core::input::SwitchPos;
use stm32f4::stm32f407 as pac;

use crate::descriptor::{PocketHal, Qx7HalDescriptor};

pub struct Qx7KeyDriver<H: Qx7HalDescriptor = PocketHal> {
    prev_enc_state: u8,
    enc_acc: i8,
    _phantom: PhantomData<H>,
}

impl<H: Qx7HalDescriptor> Qx7KeyDriver<H> {
    pub const fn new() -> Self {
        Self {
            prev_enc_state: 0,
            enc_acc: 0,
            _phantom: PhantomData,
        }
    }
}

impl<H: Qx7HalDescriptor> Default for Qx7KeyDriver<H> {
    fn default() -> Self {
        Self::new()
    }
}

impl<H: Qx7HalDescriptor> KeyDriver for Qx7KeyDriver<H> {
    fn init(&mut self) {
        let rcc = unsafe { &*pac::RCC::ptr() };
        let gpioe = unsafe { &*pac::GPIOE::ptr() };

        // 1. Enable AHB1 GPIO clocks
        unsafe {
            rcc.ahb1enr().modify(|r, w| w.bits(r.bits() | 0x7F)); // GPIOA..GPIOG
        }

        // 2. Configure Trim Switches
        H::TRIM_T1.0.enable_clock_and_input_pullup();
        H::TRIM_T1.1.enable_clock_and_input_pullup();
        H::TRIM_T2.0.enable_clock_and_input_pullup();
        H::TRIM_T2.1.enable_clock_and_input_pullup();
        H::TRIM_T3.0.enable_clock_and_input_pullup();
        H::TRIM_T3.1.enable_clock_and_input_pullup();
        H::TRIM_T4.0.enable_clock_and_input_pullup();
        H::TRIM_T4.1.enable_clock_and_input_pullup();

        // 3. Configure Navigation Buttons
        H::KEY_ENTER.enable_clock_and_input_pullup();
        H::KEY_EXIT.enable_clock_and_input_pullup();
        H::KEY_PAGE_PREV.enable_clock_and_input_pullup();
        H::KEY_PAGE_NEXT.enable_clock_and_input_pullup();

        if let Some(pin) = H::KEY_SYS {
            pin.enable_clock_and_input_pullup();
        }
        if let Some(pin) = H::KEY_MDL {
            pin.enable_clock_and_input_pullup();
        }
        if let Some(pin) = H::KEY_TELE {
            pin.enable_clock_and_input_pullup();
        }
        if let Some(pin) = H::KEY_UP {
            pin.enable_clock_and_input_pullup();
        }
        if let Some(pin) = H::KEY_DOWN {
            pin.enable_clock_and_input_pullup();
        }

        // 4. Configure Rotary Encoder Pins on GPIOE: PE{ROTENC_PIN_A} (Enc A) + PE{ROTENC_PIN_B} (Enc B)
        if H::HAS_ROTARY_ENCODER {
            unsafe {
                let pin_a = H::ROTENC_PIN_A;
                let pin_b = H::ROTENC_PIN_B;
                let mask = (0x03 << (pin_a * 2)) | (0x03 << (pin_b * 2));
                let pullup = (0x01 << (pin_a * 2)) | (0x01 << (pin_b * 2));
                gpioe.moder().modify(|r, w| w.bits(r.bits() & !mask));
                gpioe
                    .pupdr()
                    .modify(|r, w| w.bits((r.bits() & !mask) | pullup));

                // Read initial encoder state
                let e_idr = gpioe.idr().read().bits();
                let a = (e_idr >> pin_a) & 1;
                let b = (e_idr >> pin_b) & 1;
                self.prev_enc_state = (a | (b << 1)) as u8;
            }
        } else {
            let _ = gpioe;
        }

        // 5. Configure Extended Switches (SE, SF, SG, SH)
        H::SW_SE.init();
        H::SW_SF.init();
        H::SW_SG.init();
        H::SW_SH.init();

        // 6. Configure 6-button Function Switches (SW1..SW6) and Indicator LEDs (e.g. T-Pro V2)
        if let Some(pins) = H::FUNC_SW_PINS {
            for pin in pins.iter() {
                pin.enable_clock_and_input_pullup();
            }
        }
        if let Some(leds) = H::FUNC_SW_LED_PINS {
            for led in leds.iter() {
                led.enable_clock_and_output(false);
            }
        }
        if H::HAS_WS2812_SWITCH_LEDS {
            crate::descriptor::ws2812::init();
        }
    }

    fn scan_keys(&mut self) -> u16 {
        let mut keys = 0u16;

        // Trims (active LOW): even bits = Inc (+1), odd bits = Dec (-1)
        // T4 (RH): Inc (bit 0), Dec (bit 1)
        if H::TRIM_T4.1.is_low() {
            keys |= 1 << 0;
        }
        if H::TRIM_T4.0.is_low() {
            keys |= 1 << 1;
        }
        // T3 (RV): Inc (bit 2), Dec (bit 3)
        if H::TRIM_T3.1.is_low() {
            keys |= 1 << 2;
        }
        if H::TRIM_T3.0.is_low() {
            keys |= 1 << 3;
        }
        // T2 (LV): Inc (bit 4), Dec (bit 5)
        if H::TRIM_T2.1.is_low() {
            keys |= 1 << 4;
        }
        if H::TRIM_T2.0.is_low() {
            keys |= 1 << 5;
        }
        // T1 (LH): Inc (bit 6), Dec (bit 7)
        if H::TRIM_T1.1.is_low() {
            keys |= 1 << 6;
        }
        if H::TRIM_T1.0.is_low() {
            keys |= 1 << 7;
        }

        // Rotary Encoder Navigation (PE{H::ROTENC_PIN_A} / PE{H::ROTENC_PIN_B}) or direct Up/Down buttons:
        if H::HAS_ROTARY_ENCODER {
            unsafe {
                let gpioe = &*pac::GPIOE::ptr();
                let e_idr = gpioe.idr().read().bits();
                let a = (e_idr >> H::ROTENC_PIN_A) & 1;
                let b = (e_idr >> H::ROTENC_PIN_B) & 1;
                let enc_cur = (a | (b << 1)) as u8;

                if enc_cur != self.prev_enc_state {
                    let transition = (self.prev_enc_state << 2) | enc_cur;
                    self.prev_enc_state = enc_cur;
                    let raw_delta: i8 = match transition {
                        0b0001 | 0b0111 | 0b1110 | 0b1000 => 1,
                        0b0010 | 0b1011 | 0b1101 | 0b0100 => -1,
                        _ => 0,
                    };
                    let delta = if H::ROTENC_INVERT { -raw_delta } else { raw_delta };
                    self.enc_acc = (self.enc_acc + delta).clamp(-4, 4);
                    if self.enc_acc >= 2 {
                        self.enc_acc -= 2;
                        keys |= 1 << 9; // Up
                    } else if self.enc_acc <= -2 {
                        self.enc_acc += 2;
                        keys |= 1 << 8; // Down
                    }
                }
            }
        } else {
            if H::KEY_UP.map_or(false, |p| p.is_low()) {
                keys |= 1 << 9; // Up / (+)
            }
            if H::KEY_DOWN.map_or(false, |p| p.is_low()) {
                keys |= 1 << 8; // Down / (-)
            }
        }

        // Navigation Buttons (standard 16-bit mask: Roller Up/Down, ENTER=OK, EXIT=Cancel):
        if H::KEY_ENTER.is_low() {
            keys |= 1 << 10;
        }
        if H::KEY_EXIT.is_low() {
            keys |= 1 << 11;
        }

        keys
    }

    fn scan_edgetx_keys(&mut self) -> u8 {
        use ferrox_core::boot::{
            EDGETX_IS_3BTN, EDGETX_KEY_MDL, EDGETX_KEY_PAGE_NEXT, EDGETX_KEY_PAGE_PREV,
            EDGETX_KEY_SYS, EDGETX_KEY_TELE,
        };
        let mut ext = 0u8;
        if H::KEY_SYS.map_or(false, |p| p.is_low()) {
            ext |= EDGETX_KEY_SYS;
        }
        if H::KEY_MDL.map_or(false, |p| p.is_low()) {
            ext |= EDGETX_KEY_MDL;
        }
        if H::KEY_TELE.map_or(false, |p| p.is_low()) {
            ext |= EDGETX_KEY_TELE;
        }
        if H::KEY_PAGE_PREV.is_low() {
            ext |= EDGETX_KEY_PAGE_PREV;
        }
        if H::KEY_PAGE_NEXT.is_low() {
            ext |= EDGETX_KEY_PAGE_NEXT;
        }
        if H::KEY_MDL.is_none() && H::KEY_SYS.is_none() {
            ext |= EDGETX_IS_3BTN;
        }
        ext
    }

    fn read_ext_switches(&mut self) -> (SwitchPos, SwitchPos, SwitchPos, SwitchPos) {
        if H::HAS_PCA9555_SWITCHES {
            crate::descriptor::pca9555::read_ext_switches()
        } else {
            let se = H::SW_SE.read_switch_pos();
            let sf = H::SW_SF.read_switch_pos();
            let sg = H::SW_SG.read_switch_pos();
            let sh = H::SW_SH.read_switch_pos();
            (se, sf, sg, sh)
        }
    }

    fn read_func_switches(&mut self) -> u8 {
        if H::HAS_PCA9555_SWITCHES {
            crate::descriptor::pca9555::read_func_switches()
        } else if let Some(pins) = H::FUNC_SW_PINS {
            let mut mask = 0u8;
            for (i, pin) in pins.iter().enumerate() {
                if pin.is_low() {
                    mask |= 1u8 << i;
                }
            }
            mask
        } else {
            0
        }
    }

    fn set_func_switch_leds(&mut self, mask: u8) {
        if H::HAS_WS2812_SWITCH_LEDS {
            let sa_sd = if H::HAS_PCA9555_SWITCHES {
                crate::descriptor::pca9555::read_sa_sd_led_bits()
            } else {
                0
            };
            crate::descriptor::ws2812::update((mask & 0x3F) | sa_sd);
        } else if let Some(leds) = H::FUNC_SW_LED_PINS {
            for (i, led) in leds.iter().enumerate() {
                if (mask & (1u8 << i)) != 0 {
                    led.set_high();
                } else {
                    led.set_low();
                }
            }
        }
    }
}

pub type PocketKeyDriver = Qx7KeyDriver<PocketHal>;
