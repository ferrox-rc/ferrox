use core::marker::PhantomData;
use ferrox_core::hal::DisplayBus;
use stm32f4::stm32f407 as pac;

use crate::descriptor::{PocketHal, Qx7HalDescriptor};

pub struct St7567SpiBus<H: Qx7HalDescriptor = PocketHal> {
    _phantom: PhantomData<H>,
}

impl<H: Qx7HalDescriptor> St7567SpiBus<H> {
    pub const fn new() -> Self {
        Self {
            _phantom: PhantomData,
        }
    }

    #[inline(always)]
    fn delay_cycles(&self, count: u32) {
        cortex_m::asm::delay(count);
    }

    #[inline]
    fn write_byte(&self, byte: u8, is_data: bool) {
        let gpioc = unsafe { &*pac::GPIOC::ptr() };
        let spi3 = unsafe { &*pac::SPI3::ptr() };

        unsafe {
            if is_data {
                // PC11 HIGH for Data
                gpioc.bsrr().write(|w| w.bits(1 << 11));
            } else {
                // PC11 LOW for Command
                gpioc.bsrr().write(|w| w.bits(1 << (11 + 16)));
            }

            // Assert NCS LOW
            H::LCD_NCS_PIN.set_low();

            // Wait until TX buffer empty (TXE = bit 1 in SPI_SR)
            let mut timeout = 50_000u32;
            while (spi3.sr().read().bits() & (1 << 1)) == 0 && timeout > 0 {
                timeout -= 1;
            }
            if timeout > 0 {
                // Drain any stale RXNE before starting transfer (RM0090 28.3.3)
                let _ = spi3.dr().read().bits();
                spi3.dr().write(|w| w.bits((byte as u32) as u16));

                // Wait for RXNE (bit 0) — only set after all 8 SCK bits finish
                timeout = 50_000;
                while (spi3.sr().read().bits() & (1 << 0)) == 0 && timeout > 0 {
                    timeout -= 1;
                }
                let _ = spi3.dr().read().bits();
            }

            // Wait until SPI3 is no longer busy before deasserting NCS (RM0090 28.3.3)
            timeout = 50_000;
            while (spi3.sr().read().bits() & (1 << 7)) != 0 && timeout > 0 {
                timeout -= 1;
            }

            // Deassert NCS HIGH
            H::LCD_NCS_PIN.set_high();
        }
    }

    pub fn write_data_burst(&self, data: &[u8]) {
        let gpioc = unsafe { &*pac::GPIOC::ptr() };
        let spi3 = unsafe { &*pac::SPI3::ptr() };

        unsafe {
            gpioc.bsrr().write(|w| w.bits(1 << 11)); // A0 = HIGH (Data)
            H::LCD_NCS_PIN.set_low();

            let _ = spi3.dr().read().bits(); // Clear any stale RXNE
            for &byte in data {
                let mut timeout = 50_000u32;
                while (spi3.sr().read().bits() & (1 << 1)) == 0 && timeout > 0 {
                    timeout -= 1;
                }
                if timeout == 0 {
                    break;
                }
                spi3.dr().write(|w| w.bits((byte as u32) as u16));

                timeout = 50_000;
                while (spi3.sr().read().bits() & (1 << 0)) == 0 && timeout > 0 {
                    timeout -= 1;
                }
                let _ = spi3.dr().read().bits();
            }

            let mut timeout = 50_000u32;
            while (spi3.sr().read().bits() & (1 << 7)) != 0 && timeout > 0 {
                timeout -= 1;
            }

            H::LCD_NCS_PIN.set_high();
        }
    }

    #[inline]
    pub fn write_cmd(&self, cmd: u8) {
        self.write_byte(cmd, false);
    }
}

impl<H: Qx7HalDescriptor> Default for St7567SpiBus<H> {
    fn default() -> Self {
        Self::new()
    }
}

impl<H: Qx7HalDescriptor> DisplayBus for St7567SpiBus<H> {
    fn init(&mut self) {
        let rcc = unsafe { &*pac::RCC::ptr() };
        let gpioa = unsafe { &*pac::GPIOA::ptr() };
        let gpioc = unsafe { &*pac::GPIOC::ptr() };
        let gpiod = unsafe { &*pac::GPIOD::ptr() };
        let tim4 = unsafe { &*pac::TIM4::ptr() };
        let spi3 = unsafe { &*pac::SPI3::ptr() };

        unsafe {
            // 1. Enable Clocks: GPIOA, GPIOC, GPIOD (AHB1) + SPI3, TIM4 (APB1)
            rcc.ahb1enr()
                .modify(|r, w| w.bits(r.bits() | (1 << 0) | (1 << 2) | (1 << 3)));
            let _ = rcc.ahb1enr().read().bits();
            rcc.apb1enr()
                .modify(|r, w| w.bits(r.bits() | (1 << 15) | (1 << 2)));
            let _ = rcc.apb1enr().read().bits();

            // 2. LCD NCS: GPIO Output, High Speed, default HIGH (deselected)
            H::LCD_NCS_PIN.enable_clock_and_output(true);
            let ncs_gpio = &*H::LCD_NCS_PIN.gpio_ptr();
            ncs_gpio
                .ospeedr()
                .modify(|r, w| w.bits(r.bits() | (0x03 << (H::LCD_NCS_PIN.pin * 2))));

            // 3. PC11 (A0/DC): GPIO Output, High Speed
            gpioc
                .moder()
                .modify(|r, w| w.bits((r.bits() & !(0x03 << 22)) | (0x01 << 22)));
            gpioc.ospeedr().modify(|r, w| w.bits(r.bits() | (0x03 << 22)));

            // 4. LCD RST: GPIO Output, default HIGH
            H::LCD_RST_PIN.enable_clock_and_output(true);

            // 5. PC10 (SCK), PC12 (MOSI): AF6 (SPI3), Very High Speed
            gpioc.moder().modify(|r, w| {
                w.bits((r.bits() & !((0x03 << 20) | (0x03 << 24))) | (0x02 << 20) | (0x02 << 24))
            });
            gpioc
                .ospeedr()
                .modify(|r, w| w.bits(r.bits() | (0x03 << 20) | (0x03 << 24)));
            gpioc.afrh().modify(|r, w| {
                let mask = (0x0F << 8) | (0x0F << 16);
                let af6 = (0x06 << 8) | (0x06 << 16);
                w.bits((r.bits() & !mask) | af6)
            });

            // 6. Reset SPI3 to clear any bootloader DMA/IRQ state, then configure Master 8-bit
            rcc.apb1rstr().modify(|r, w| w.bits(r.bits() | (1 << 15)));
            rcc.apb1rstr().modify(|r, w| w.bits(r.bits() & !(1 << 15)));
            spi3.cr1().write(|w| w.bits(0));
            spi3.cr2().write(|w| w.bits(0));
            spi3.cr1().write(|w| {
                w.bits(
                    (1 << 9)   // SSM
                    | (1 << 8) // SSI
                    | (1 << 2) // MSTR
                    | (1 << 1) // CPOL
                    | (1 << 0) // CPHA
                    | (0x02 << 3) // BR = /8 (42 MHz / 8 = 5.25 MHz, within 10 MHz ST7567 spec)
                    | (1 << 6), // SPE
                )
            });

            // 7. Backlight PWM: TIM1_CH3 on PA10 (X9 Lite / X9 Lite S) or TIM4_CH2 on PD13 (+ CH4 PD15 on X9D+)
            if H::HAS_TIM1_CH3_PA10_BACKLIGHT {
                rcc.apb2enr().modify(|r, w| w.bits(r.bits() | (1 << 0))); // TIM1EN
                let _ = rcc.apb2enr().read().bits();
                gpioa
                    .moder()
                    .modify(|r, w| w.bits((r.bits() & !(0x03 << 20)) | (0x02 << 20)));
                gpioa
                    .afrh()
                    .modify(|r, w| w.bits((r.bits() & !(0x0F << 8)) | (0x01 << 8))); // AF1 TIM1
                let tim1 = &*pac::TIM1::ptr();
                let psc = (crate::chip::TIM_APB2_HZ / 1_000_000) - 1;
                tim1.psc().write(|w| w.bits(psc));
                tim1.arr().write(|w| w.bits(999));
                tim1.ccr3().write(|w| w.bits(999)); // Initial 100% duty
                tim1.ccmr2_output()
                    .modify(|r, w| w.bits((r.bits() & !0x7F) | (0x06 << 4) | (1 << 3))); // OC3M=PWM1, OC3PE
                tim1.ccer().modify(|r, w| w.bits(r.bits() | (1 << 8))); // CC3E
                tim1.bdtr().modify(|r, w| w.bits(r.bits() | (1 << 15))); // MOE (required on TIM1)
                tim1.egr().write(|w| w.bits(1));
                tim1.cr1().modify(|r, w| w.bits(r.bits() | 0x01)); // CEN
            } else {
                gpiod
                    .moder()
                    .modify(|r, w| w.bits((r.bits() & !(0x03 << 26)) | (0x02 << 26)));
                gpiod
                    .afrh()
                    .modify(|r, w| w.bits((r.bits() & !(0x0F << 20)) | (0x02 << 20)));
                if H::HAS_DUAL_BACKLIGHT_PD13_PD15 {
                    gpiod
                        .moder()
                        .modify(|r, w| w.bits((r.bits() & !(0x03 << 30)) | (0x02 << 30)));
                    gpiod
                        .afrh()
                        .modify(|r, w| w.bits((r.bits() & !(0x0F << 28)) | (0x02 << 28)));
                }

                // TIM4 PWM Setup: TIM_APB1_HZ / 1 MHz -> 1 kHz PWM (ARR = 999)
                let psc = (crate::chip::TIM_APB1_HZ / 1_000_000) - 1;
                tim4.psc().write(|w| w.bits(psc));
                tim4.arr().write(|w| w.bits(999));
                tim4.ccr2().write(|w| w.bits(999)); // Initial 100% duty
                tim4.ccmr1_output()
                    .modify(|r, w| w.bits((r.bits() & !(0x7F << 8)) | (0x06 << 12) | (1 << 11)));
                let mut ccer_bits = 1 << 4; // CC2E
                if H::HAS_DUAL_BACKLIGHT_PD13_PD15 {
                    tim4.ccr4().write(|w| w.bits(999));
                    tim4.ccmr2_output()
                        .modify(|r, w| w.bits((r.bits() & !(0x7F << 8)) | (0x06 << 12) | (1 << 11)));
                    ccer_bits |= 1 << 12; // CC4E
                }
                tim4.ccer().modify(|r, w| w.bits(r.bits() | ccer_bits));
                tim4.egr().write(|w| w.bits(1));
                tim4.cr1().modify(|r, w| w.bits(r.bits() | 0x01)); // CEN
            }

            // 8. Hardware Reset Pulse
            H::LCD_RST_PIN.set_low();
            self.delay_cycles(crate::chip::CYCLES_PER_MS * 15); // ~15ms
            H::LCD_RST_PIN.set_high();
            self.delay_cycles(crate::chip::CYCLES_PER_MS * 150); // ~150ms
        }

        if H::IS_212X64_GRAY4 {
            // 9a. Taranis X9D+ / X9E 212x64 4-bit Grayscale SPI3 Controller (EdgeTX lcd_driver_spi.cpp:215)
            self.write_cmd(0x2F); // Internal pump control
            self.delay_cycles(crate::chip::CYCLES_PER_MS * 20);
            self.write_cmd(0x24); // Temperature compensation
            self.write_cmd(0xE9); // Set bias = 1/10
            self.write_cmd(0x81); // Set Vop
            self.write_cmd(160u8.saturating_add(25)); // Default contrast
            self.write_cmd(0xA2); // Set line rate: 28 KLPS
            self.write_cmd(0x28); // Set panel loading
            self.write_cmd(0x40); // Scroll line LSB
            self.write_cmd(0x50); // Scroll line MSB
            self.write_cmd(0x89); // RAM address control
            self.write_cmd(0xC0); // LCD mapping control
            self.write_cmd(0x04); // MX = 0, MY = 1
            self.write_cmd(0xD0); // Display pattern = 16-scale gray
            self.write_cmd(0xF1); // Set COM end
            self.write_cmd(0x3F); // 64
            self.write_cmd(0xF8); // Window program disable
            self.write_cmd(0xF5); // Start row = 0
            self.write_cmd(0x00);
            self.write_cmd(0xF7); // End row = 31 (64 / 2)
            self.write_cmd(0x1F);
            self.write_cmd(0xF4); // Start col = 0
            self.write_cmd(0x00);
            self.write_cmd(0xF6); // End col = 211 (0xD3)
            self.write_cmd(0xD3);
            self.write_cmd(0xAF); // Exit sleep / display ON
            self.delay_cycles(crate::chip::CYCLES_PER_MS * 20);
        } else if H::IS_OLED_SSD1309 {
            // 9b. SSD1309 128x64 SPI OLED Controller Initialization Sequence (GX12)
            let seg_cmd = if H::LCD_HORIZ_INVERT { 0xA0 } else { 0xA1 };
            let com_cmd = if H::LCD_VERT_INVERT { 0xC0 } else { 0xC8 };

            self.write_cmd(0xAE); // Display OFF
            self.write_cmd(0xFD); // Set Command Lock
            self.write_cmd(0x12); // Unlock OLED driver IC
            self.write_cmd(0xD5); // Set Display Clock Divide Ratio / Oscillator Frequency
            self.write_cmd(0x80);
            self.write_cmd(0xA8); // Set Multiplex Ratio
            self.write_cmd(0x3F); // 1/64 duty (64MUX)
            self.write_cmd(0xD3); // Set Display Offset
            self.write_cmd(0x00);
            self.write_cmd(0x40); // Set Display Start Line = 0
            self.write_cmd(0x8D); // Set Charge Pump
            self.write_cmd(0x10); // External VCC (EdgeTX lcd_driver_spi.cpp:176)
            self.write_cmd(0x20); // Set Memory Addressing Mode
            self.write_cmd(0x02); // Page Addressing Mode (0xB0..0xB7)
            self.write_cmd(seg_cmd);
            self.write_cmd(com_cmd);
            self.write_cmd(0xDA); // Set COM Pins Hardware Configuration
            self.write_cmd(0x12);
            self.write_cmd(0x81); // Set Contrast Control
            self.write_cmd(0xCF);
            self.write_cmd(0xD9); // Set Pre-Charge Period
            self.write_cmd(0x4F);
            self.write_cmd(0xDB); // Set VCOMH Deselect Level
            self.write_cmd(0x20);
            self.write_cmd(0xA4); // Entire Display ON from RAM
            self.write_cmd(0xA6); // Normal Display (not inverse)
            self.write_cmd(0x2E); // Deactivate scroll
            if let Some(vcc_pin) = H::OLED_VCC_CS {
                vcc_pin.enable_clock_and_output(false);
                self.delay_cycles(crate::chip::CYCLES_PER_MS * 100); // 100ms power rail settle
                vcc_pin.set_high();
            }
            self.write_cmd(0xAF); // Display ON
            self.delay_cycles(crate::chip::CYCLES_PER_MS * 20);
        } else {
            // 9c. ST7567 Controller Initialization Sequence
            let seg_cmd = if H::LCD_HORIZ_INVERT { 0xA1 } else { 0xA0 };
            let com_cmd = if H::LCD_VERT_INVERT { 0xC8 } else { 0xC0 };
            let contrast_val = (0x25 as i16 + H::LCD_CONTRAST_OFFSET as i16).clamp(0, 0x3F) as u8;

            self.write_cmd(0xE2); // Soft reset
            self.delay_cycles(crate::chip::CYCLES_PER_MS * 10);
            self.write_cmd(seg_cmd);
            self.write_cmd(com_cmd);
            self.write_cmd(0xF8); // Set booster ratio
            self.write_cmd(0x00); // 5x
            self.write_cmd(0xA3); // Bias = 1/6
            self.write_cmd(0x22); // Rb/Ra = 5.0
            self.write_cmd(0x2F); // Power circuits ON
            self.write_cmd(0x81); // Set contrast command
            self.write_cmd(contrast_val);
            self.write_cmd(0xA6); // Normal display (not inverse)
            self.write_cmd(0xAF); // Display ON
            self.delay_cycles(crate::chip::CYCLES_PER_MS * 20); // 20ms for internal DC-DC converter startup
        }
    }

    fn flush(&mut self, framebuffer: &[u8]) {
        if H::IS_212X64_GRAY4 {
            // 212x64 4-bit grayscale controller (EdgeTX lcd_driver_spi.cpp + gui/212x64/lcd.cpp):
            // Set column=0, row=0 then stream 32 row-pairs (even y = low nibble 0x0F, odd y = high nibble 0xF0).
            self.write_cmd(0x00); // Col LSB
            self.write_cmd(0x10); // Col MSB
            self.write_cmd(0x60); // Row LSB
            self.write_cmd(0x70); // Row MSB
            let cols = (framebuffer.len() / 8).min(212);
            let mut row_buf = [0u8; 212];
            for row_pair in 0..32usize {
                let y0 = row_pair * 2;
                let page_off = (y0 / 8) * cols;
                let bit0 = 1u8 << (y0 & 7);
                let bit1 = 1u8 << ((y0 + 1) & 7);
                for x in 0..cols {
                    let b = framebuffer[page_off + x];
                    let lo = if (b & bit0) != 0 { 0x0F } else { 0x00 };
                    let hi = if (b & bit1) != 0 { 0xF0 } else { 0x00 };
                    row_buf[x] = lo | hi;
                }
                self.write_data_burst(&row_buf[..cols]);
            }
            return;
        }

        let col_offset: u8 = if !H::IS_OLED_SSD1309 && H::LCD_HORIZ_INVERT {
            4
        } else {
            0
        };
        let cols_per_page = framebuffer.len() / 8;

        for page in 0..8 {
            self.write_cmd(0x10 | (col_offset >> 4));
            self.write_cmd(0xB0 | page as u8);
            self.write_cmd(col_offset & 0x0F);

            let page_offset = page * cols_per_page;
            self.write_data_burst(&framebuffer[page_offset..page_offset + cols_per_page]);
        }
    }

    fn set_contrast(&mut self, contrast: u8) {
        if H::IS_212X64_GRAY4 {
            let val = 160u8.saturating_add(contrast.min(60));
            self.write_cmd(0x81);
            self.write_cmd(val);
        } else if H::IS_OLED_SSD1309 {
            let scaled = ((contrast.clamp(15, 55) as u16 - 15) * 239 / 40 + 16).min(255) as u8;
            self.write_cmd(0x81);
            self.write_cmd(scaled);
        } else {
            let val = (contrast.min(63) as i16 + H::LCD_CONTRAST_OFFSET as i16).clamp(0, 63) as u8;
            self.write_cmd(0x81);
            self.write_cmd(val);
        }
    }

    fn set_backlight_level(&mut self, pct: u8) {
        if H::IS_OLED_SSD1309 {
            if pct == 0 {
                self.write_cmd(0xAE); // OLED sleep when backlight timeout expires
            } else {
                self.write_cmd(0xAF);
                let val = ((pct.min(100) as u16 * 239) / 100 + 16).min(255) as u8;
                self.write_cmd(0x81);
                self.write_cmd(val);
            }
        }
        let duty = (pct.min(100) as u32 * 999) / 100;
        if H::HAS_TIM1_CH3_PA10_BACKLIGHT {
            let tim1 = unsafe { &*pac::TIM1::ptr() };
            tim1.ccr3().write(|w| unsafe { w.bits(duty) });
        } else {
            let tim4 = unsafe { &*pac::TIM4::ptr() };
            tim4.ccr2().write(|w| unsafe { w.bits(duty) });
            if H::HAS_DUAL_BACKLIGHT_PD13_PD15 {
                tim4.ccr4().write(|w| unsafe { w.bits(duty) });
            }
        }
    }
}
