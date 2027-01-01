use core::marker::PhantomData;
use ferrox_core::hal::StorageBus;
use stm32f4::stm32f407 as pac;

use crate::descriptor::{PinDef, PocketHal, Qx7HalDescriptor};
use crate::sdcard::{SpiSdCard, FERROX_TELEM_SECTOR_BASE, SD_SECTOR_SIZE};

const EEPROM_ADDR: u8 = 0x51; // 7-bit I2C address for M24256 on Q X7 family

pub struct PocketEepromI2cBus<H: Qx7HalDescriptor = PocketHal> {
    has_i2c_eeprom: bool,
    using_sd: bool,
    sd_card: SpiSdCard<H>,
    raw_gap: Option<ferrox_core::storage::SdRawGap>,
    active_telem_sector: u32,
    _phantom: PhantomData<H>,
}

impl<H: Qx7HalDescriptor> PocketEepromI2cBus<H> {
    pub const fn new() -> Self {
        Self {
            has_i2c_eeprom: false,
            using_sd: false,
            sd_card: SpiSdCard::new(),
            raw_gap: None,
            active_telem_sector: FERROX_TELEM_SECTOR_BASE,
            _phantom: PhantomData,
        }
    }

    fn wait_while_busy(&self) {
        let i2c1 = unsafe { &*pac::I2C1::ptr() };
        let mut timeout = 100_000u32;
        while (i2c1.sr2().read().bits() & (1 << 1)) != 0 && timeout > 0 {
            timeout -= 1;
        }
    }

    fn send_start(&self) -> Result<(), ()> {
        let i2c1 = unsafe { &*pac::I2C1::ptr() };
        i2c1.cr1()
            .modify(|r, w| unsafe { w.bits(r.bits() | (1 << 8)) }); // START
        let mut timeout = 100_000u32;
        while (i2c1.sr1().read().bits() & (1 << 0)) == 0 {
            // SB bit
            timeout -= 1;
            if timeout == 0 {
                return Err(());
            }
        }
        Ok(())
    }

    fn send_addr(&self, addr_7bit: u8, is_read: bool) -> Result<(), ()> {
        let i2c1 = unsafe { &*pac::I2C1::ptr() };
        let val = (addr_7bit << 1) | (is_read as u8);
        i2c1.dr().write(|w| unsafe { w.bits((val as u32) as u16) });

        let mut timeout = 100_000u32;
        while (i2c1.sr1().read().bits() & (1 << 1)) == 0 {
            // ADDR bit
            timeout -= 1;
            if (i2c1.sr1().read().bits() & (1 << 10)) != 0 {
                // AF bit (NACK)
                i2c1.sr1()
                    .modify(|r, w| unsafe { w.bits(r.bits() & !(1 << 10)) });
                return Err(());
            }
            if timeout == 0 {
                return Err(());
            }
        }
        // Clear ADDR flag by reading SR1 and SR2
        let _ = i2c1.sr1().read();
        let _ = i2c1.sr2().read();
        Ok(())
    }

    fn write_byte(&self, byte: u8) -> Result<(), ()> {
        let i2c1 = unsafe { &*pac::I2C1::ptr() };
        let mut timeout = 100_000u32;
        while (i2c1.sr1().read().bits() & (1 << 7)) == 0 {
            // TXE bit
            timeout -= 1;
            if timeout == 0 {
                return Err(());
            }
        }
        i2c1.dr().write(|w| unsafe { w.bits((byte as u32) as u16) });

        timeout = 100_000;
        while (i2c1.sr1().read().bits() & (1 << 2)) == 0 {
            // BTF bit
            timeout -= 1;
            if (i2c1.sr1().read().bits() & (1 << 10)) != 0 {
                // AF bit (NACK)
                i2c1.sr1()
                    .modify(|r, w| unsafe { w.bits(r.bits() & !(1 << 10)) });
                return Err(());
            }
            if timeout == 0 {
                return Err(());
            }
        }
        Ok(())
    }

    fn send_stop(&self) {
        let i2c1 = unsafe { &*pac::I2C1::ptr() };
        i2c1.cr1()
            .modify(|r, w| unsafe { w.bits(r.bits() | (1 << 9)) }); // STOP
    }

    fn poll_ack(&self) -> bool {
        for _ in 0..100 {
            if self.send_start().is_err() {
                continue;
            }
            if self.send_addr(EEPROM_ADDR, false).is_ok() {
                self.send_stop();
                return true;
            }
            self.send_stop();
            cortex_m::asm::delay(crate::chip::CYCLES_PER_MS); // 1ms delay between retries
        }
        false
    }

    fn init_i2c(&mut self) -> bool {
        let rcc = unsafe { &*pac::RCC::ptr() };
        let i2c1 = unsafe { &*pac::I2C1::ptr() };

        unsafe {
            // Enable I2C1 (bit 21) in APB1ENR
            rcc.apb1enr().modify(|r, w| w.bits(r.bits() | (1 << 21)));
            let _ = rcc.apb1enr().read().bits();

            // Configure Write Protect pin: Push-Pull Output, driven LOW (write enabled)
            H::EEPROM_WP.enable_clock_and_output(false);

            // Configure SCL and SDA pins: AF4 Open-Drain with pull-up
            let configure_i2c_pin = |pin_def: PinDef| {
                rcc.ahb1enr()
                    .modify(|r, w| w.bits(r.bits() | pin_def.rcc_ahb1_bit()));
                let _ = rcc.ahb1enr().read().bits();
                let gpio = &*pin_def.gpio_ptr();
                let pin = pin_def.pin;
                let shift = pin * 2;
                gpio.moder()
                    .modify(|r, w| w.bits((r.bits() & !(0x03 << shift)) | (0x02 << shift)));
                gpio.otyper().modify(|r, w| w.bits(r.bits() | (1 << pin)));
                gpio.pupdr()
                    .modify(|r, w| w.bits((r.bits() & !(0x03 << shift)) | (0x01 << shift)));
                if pin < 8 {
                    let af_shift = pin * 4;
                    gpio.afrl().modify(|r, w| {
                        w.bits((r.bits() & !(0x0F << af_shift)) | (0x04 << af_shift))
                    });
                } else {
                    let af_shift = (pin - 8) * 4;
                    gpio.afrh().modify(|r, w| {
                        w.bits((r.bits() & !(0x0F << af_shift)) | (0x04 << af_shift))
                    });
                }
            };

            configure_i2c_pin(H::EEPROM_SCL);
            configure_i2c_pin(H::EEPROM_SDA);

            // Software reset I2C1
            i2c1.cr1().modify(|r, w| w.bits(r.bits() | (1 << 15)));
            cortex_m::asm::delay(crate::chip::CYCLES_PER_US * 10);
            i2c1.cr1().modify(|r, w| w.bits(r.bits() & !(1 << 15)));

            // Configure I2C1: 400 kHz Fast Mode (30 MHz APB1 on F205, 42 MHz APB1 on F407)
            i2c1.cr2().write(|w| w.bits(crate::chip::I2C_APB1_MHZ as u16));
            i2c1.ccr().write(|w| w.bits((0x8000 | crate::chip::I2C_CCR_400K) as u16));
            i2c1.trise().write(|w| w.bits(crate::chip::I2C_TRISE_400K as u16));
            // Enable peripheral
            i2c1.cr1().modify(|r, w| w.bits(r.bits() | 0x01));
        }

        // On classic X9D+ (pre-2019), initialize CAT5137 I2C digital volume pot (0x2E) so speaker audio is audible
        if H::HAS_I2C_VOLUME_POT {
            let _ = (|| -> Result<(), ()> {
                self.wait_while_busy();
                self.send_start()?;
                self.send_addr(0x2E, false)?;
                self.write_byte(0x00)?;
                self.write_byte(112)?; // ~88% volume wiper (EdgeTX volume_i2c.cpp)
                self.send_stop();
                Ok(())
            })();
        }

        self.poll_ack()
    }

    fn read_i2c(&mut self, addr: u16, buf: &mut [u8]) -> Result<(), ()> {
        if buf.is_empty() {
            return Ok(());
        }
        let i2c1 = unsafe { &*pac::I2C1::ptr() };

        self.wait_while_busy();
        if let Err(e) = (|| -> Result<(), ()> {
            self.send_start()?;
            self.send_addr(EEPROM_ADDR, false)?;

            // Send 16-bit word address
            self.write_byte((addr >> 8) as u8)?;
            self.write_byte((addr & 0xFF) as u8)?;

            // Restart in Read mode
            self.send_start()?;

            let len = buf.len();
            if len == 1 {
                // RM0090 EV6_1: clear ACK and set STOP atomically with ADDR clear
                cortex_m::interrupt::free(|_| -> Result<(), ()> {
                    self.send_addr(EEPROM_ADDR, true)?;
                    i2c1.cr1()
                        .modify(|r, w| unsafe { w.bits(r.bits() & !(1 << 10)) });
                    self.send_stop();
                    Ok(())
                })?;

                let mut timeout = 100_000u32;
                while (i2c1.sr1().read().bits() & (1 << 6)) == 0 {
                    timeout -= 1;
                    if timeout == 0 {
                        return Err(());
                    }
                }
                buf[0] = i2c1.dr().read().bits() as u8;
                i2c1.cr1()
                    .modify(|r, w| unsafe { w.bits(r.bits() | (1 << 10)) });
                return Ok(());
            }

            if len == 2 {
                // RM0090 §27.3.3 2-byte master receive: set POS + ACK, clear ADDR atomically with ACK=0, wait BTF
                i2c1.cr1()
                    .modify(|r, w| unsafe { w.bits(r.bits() | (1 << 11) | (1 << 10)) }); // POS | ACK
                cortex_m::interrupt::free(|_| -> Result<(), ()> {
                    self.send_addr(EEPROM_ADDR, true)?;
                    i2c1.cr1()
                        .modify(|r, w| unsafe { w.bits(r.bits() & !(1 << 10)) }); // ACK = 0
                    Ok(())
                })?;

                let mut timeout = 100_000u32;
                while (i2c1.sr1().read().bits() & (1 << 2)) == 0 {
                    // BTF bit
                    timeout -= 1;
                    if timeout == 0 {
                        i2c1.cr1()
                            .modify(|r, w| unsafe { w.bits(r.bits() & !(1 << 11)) });
                        return Err(());
                    }
                }
                cortex_m::interrupt::free(|_| {
                    self.send_stop();
                    buf[0] = i2c1.dr().read().bits() as u8;
                });
                buf[1] = i2c1.dr().read().bits() as u8;
                i2c1.cr1()
                    .modify(|r, w| unsafe { w.bits((r.bits() & !(1 << 11)) | (1 << 10)) });
                return Ok(());
            }

            self.send_addr(EEPROM_ADDR, true)?;
            // Multiple bytes read (>2)
            i2c1.cr1()
                .modify(|r, w| unsafe { w.bits(r.bits() | (1 << 10)) }); // ACK enabled
            for (i, byte) in buf.iter_mut().enumerate() {
                if i == len - 1 {
                    // Disable ACK and send STOP on last byte
                    i2c1.cr1()
                        .modify(|r, w| unsafe { w.bits(r.bits() & !(1 << 10)) });
                    self.send_stop();
                }

                let mut timeout = 100_000u32;
                while (i2c1.sr1().read().bits() & (1 << 6)) == 0 {
                    // RXNE bit
                    timeout -= 1;
                    if timeout == 0 {
                        return Err(());
                    }
                }
                *byte = i2c1.dr().read().bits() as u8;
            }

            i2c1.cr1()
                .modify(|r, w| unsafe { w.bits(r.bits() | (1 << 10)) }); // Restore ACK
            Ok(())
        })() {
            self.send_stop();
            i2c1.cr1()
                .modify(|r, w| unsafe { w.bits((r.bits() & !(1 << 11)) | (1 << 10)) });
            return Err(e);
        }
        Ok(())
    }

    fn write_i2c(&mut self, addr: u16, buf: &[u8]) -> Result<(), ()> {
        ferrox_core::storage::for_each_eeprom_page(addr, buf, |cur_addr, chunk| {
            self.wait_while_busy();
            if let Err(e) = (|| -> Result<(), ()> {
                self.send_start()?;
                self.send_addr(EEPROM_ADDR, false)?;

                // Send word address
                self.write_byte((cur_addr >> 8) as u8)?;
                self.write_byte((cur_addr & 0xFF) as u8)?;

                // Stream page chunk
                for &byte in chunk {
                    self.write_byte(byte)?;
                }
                Ok(())
            })() {
                self.send_stop();
                return Err(e);
            }
            self.send_stop();

            // Wait for internal write cycle to complete (~5ms)
            if !self.poll_ack() {
                return Err(());
            }
            Ok(())
        })
    }

    fn read_sd(&mut self, addr: u16, buf: &mut [u8]) -> Result<(), ()> {
        let gap = self.raw_gap.ok_or(())?;
        let mut cur_addr = addr as usize;
        let mut offset = 0;
        let total = buf.len();
        let mut sector_buf = [0u8; SD_SECTOR_SIZE];

        while offset < total {
            let sector_idx = gap.eeprom_base_sector + (cur_addr / SD_SECTOR_SIZE) as u32;
            if !gap.is_eeprom_sector_safe(sector_idx) {
                return Err(());
            }
            let sector_offset = cur_addr % SD_SECTOR_SIZE;
            let bytes_in_sector = SD_SECTOR_SIZE - sector_offset;
            let chunk_size = bytes_in_sector.min(total - offset);

            self.sd_card.read_sector(sector_idx, &mut sector_buf)?;
            buf[offset..offset + chunk_size]
                .copy_from_slice(&sector_buf[sector_offset..sector_offset + chunk_size]);

            cur_addr += chunk_size;
            offset += chunk_size;
        }
        Ok(())
    }

    fn write_sd(&mut self, addr: u16, buf: &[u8]) -> Result<(), ()> {
        let gap = self.raw_gap.ok_or(())?;
        let mut cur_addr = addr as usize;
        let mut offset = 0;
        let total = buf.len();
        let mut sector_buf = [0u8; SD_SECTOR_SIZE];

        while offset < total {
            let sector_idx = gap.eeprom_base_sector + (cur_addr / SD_SECTOR_SIZE) as u32;
            if !gap.is_eeprom_sector_safe(sector_idx) {
                return Err(());
            }
            let sector_offset = cur_addr % SD_SECTOR_SIZE;
            let bytes_in_sector = SD_SECTOR_SIZE - sector_offset;
            let chunk_size = bytes_in_sector.min(total - offset);

            // If updating partial sector, read previous sector contents first
            if chunk_size < SD_SECTOR_SIZE {
                self.sd_card.read_sector(sector_idx, &mut sector_buf)?;
            }

            sector_buf[sector_offset..sector_offset + chunk_size]
                .copy_from_slice(&buf[offset..offset + chunk_size]);
            self.sd_card.write_sector(sector_idx, &sector_buf)?;
            ferrox_core::rf::mpm::pump_if_due(ferrox_core::time::millis());

            cur_addr += chunk_size;
            offset += chunk_size;
        }
        Ok(())
    }
}

impl<H: Qx7HalDescriptor> Default for PocketEepromI2cBus<H> {
    fn default() -> Self {
        Self::new()
    }
}

impl<H: Qx7HalDescriptor> StorageBus for PocketEepromI2cBus<H> {
    fn init(&mut self) -> bool {
        // 1. Probe I2C1 EEPROM first (FrSky QX7 / X9D+ with onboard M24256)
        if self.init_i2c() {
            self.has_i2c_eeprom = true;
            self.using_sd = false;
            self.raw_gap = None;
            return true;
        }
        self.has_i2c_eeprom = false;

        // 2. Fall back to SPI2 SD card (RadioMaster Pocket, Boxer, Zorro, TX12 MKII),
        //    STRICTLY verifying a safe MBR pre-partition gap before enabling raw writes!
        if self.sd_card.init() {
            let mut sector0 = [0u8; SD_SECTOR_SIZE];
            if self.sd_card.read_sector(0, &mut sector0).is_ok() {
                if let Some(gap) = ferrox_core::storage::SdRawGap::from_mbr(&sector0) {
                    self.raw_gap = Some(gap);
                    self.using_sd = true;
                    self.active_telem_sector = FERROX_TELEM_SECTOR_BASE;
                    return true;
                }
            }
        }

        // 3. No hardware EEPROM or safe unallocated SD gap found (never corrupt FAT32 partitions!)
        self.using_sd = false;
        self.raw_gap = None;
        false
    }

    fn read(&mut self, addr: u16, buf: &mut [u8]) -> Result<(), ()> {
        if self.using_sd {
            self.read_sd(addr, buf)
        } else if self.has_i2c_eeprom {
            self.read_i2c(addr, buf)
        } else {
            Err(())
        }
    }

    fn write(&mut self, addr: u16, buf: &[u8]) -> Result<(), ()> {
        if self.using_sd {
            self.write_sd(addr, buf)
        } else if self.has_i2c_eeprom {
            self.write_i2c(addr, buf)
        } else {
            Err(())
        }
    }

    fn append_telemetry_sector(&mut self, sector: &[u8; 512]) -> Result<(), ()> {
        if self.using_sd {
            let Some(gap) = self.raw_gap else {
                return Ok(());
            };
            if !gap.has_safe_telem_ring() {
                return Ok(());
            }
            if self.active_telem_sector >= gap.limit_sector
                || self.active_telem_sector < FERROX_TELEM_SECTOR_BASE
            {
                self.active_telem_sector = FERROX_TELEM_SECTOR_BASE;
            }
            if !gap.is_telem_sector_safe(self.active_telem_sector) {
                return Ok(());
            }
            self.sd_card
                .write_sector(self.active_telem_sector, sector)?;
            self.active_telem_sector = self.active_telem_sector.saturating_add(1);
        }
        Ok(())
    }

    fn init_sd_readonly(&mut self) -> bool {
        if self.using_sd {
            return true;
        }
        self.sd_card.init()
    }

    fn read_raw_sector(&mut self, lba: u32, buf: &mut [u8; 512]) -> Result<(), ()> {
        self.sd_card.read_sector(lba, buf)
    }

    fn write_raw_sector(&mut self, lba: u32, buf: &[u8; 512]) -> Result<(), ()> {
        // Guard MBR (LBA 0) and any pre-partition raw EEPROM/telemetry gap against accidental host/FS overwrites
        if lba == 0 {
            return Err(());
        }
        if let Some(gap) = self.raw_gap {
            if lba < gap.limit_sector {
                return Err(());
            }
        }
        self.sd_card.write_sector(lba, buf)
    }

    fn sd_sector_count(&mut self) -> u32 {
        if self.sd_card.sector_count() == 0 {
            if self.using_sd {
                let _ = self.sd_card.refresh_sector_count();
            } else {
                let _ = self.sd_card.init();
            }
        }
        self.sd_card.sector_count()
    }
}
