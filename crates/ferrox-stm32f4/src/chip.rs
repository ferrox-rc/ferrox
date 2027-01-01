use ferrox_core::hal::SystemDriver;
use stm32f4::stm32f407 as pac;

/// Core & bus clock constants (RM0033 STM32F205 @ 120 MHz vs RM0090 STM32F407 @ 168 MHz).
#[cfg(feature = "mcu-f205")]
pub const SYSCLK_HZ: u32 = 120_000_000;
#[cfg(not(feature = "mcu-f205"))]
pub const SYSCLK_HZ: u32 = 168_000_000;

/// APB1 peripheral clock (`PPRE1 = /4`: 30 MHz F205, 42 MHz F407).
pub const APB1_HZ: u32 = SYSCLK_HZ / 4;
/// APB2 peripheral clock (`PPRE2 = /2`: 60 MHz F205, 84 MHz F407).
pub const APB2_HZ: u32 = SYSCLK_HZ / 2;
/// APB1 timer clock (`2 * APB1`: 60 MHz F205, 84 MHz F407).
pub const TIM_APB1_HZ: u32 = APB1_HZ * 2;
/// APB2 timer clock (`2 * APB2`: 120 MHz F205, 168 MHz F407).
pub const TIM_APB2_HZ: u32 = APB2_HZ * 2;
/// CPU cycles per microsecond (`cortex_m::asm::delay`).
pub const CYCLES_PER_US: u32 = SYSCLK_HZ / 1_000_000;
/// CPU cycles per millisecond (`cortex_m::asm::delay`).
pub const CYCLES_PER_MS: u32 = SYSCLK_HZ / 1_000;
/// I2C `CR2.FREQ` in MHz (`30` F205, `42` F407).
pub const I2C_APB1_MHZ: u32 = APB1_HZ / 1_000_000;
/// I2C 400 kHz Fast Mode (Duty = 0) `CCR = APB1 / (3 * 400 kHz)` (`25` F205, `35` F407).
pub const I2C_CCR_400K: u32 = APB1_HZ / 1_200_000;
/// I2C 400 kHz Fast Mode `TRISE = (300 ns * APB1_MHZ) + 1` (`10` F205, `14` F407).
pub const I2C_TRISE_400K: u32 = (I2C_APB1_MHZ * 300) / 1_000 + 1;

#[cfg(feature = "mcu-f205")]
const PLL_N: u32 = 240; // 12 MHz / 12 * 240 / 2 = 120 MHz SYSCLK
#[cfg(not(feature = "mcu-f205"))]
const PLL_N: u32 = 336; // 12 MHz / 12 * 336 / 2 = 168 MHz SYSCLK

#[cfg(feature = "mcu-f205")]
const PLL_Q: u32 = 5; // 240 MHz / 5 = 48.000 MHz USB OTG FS
#[cfg(not(feature = "mcu-f205"))]
const PLL_Q: u32 = 7; // 336 MHz / 7 = 48.000 MHz USB OTG FS

#[cfg(feature = "mcu-f205")]
const FLASH_LATENCY: u32 = 3; // RM0033 Table 4: 3 WS for 90 < HCLK <= 120 MHz (2.7-3.6 V)
#[cfg(not(feature = "mcu-f205"))]
const FLASH_LATENCY: u32 = 5; // RM0090 Table 10: 5 WS for 150 < HCLK <= 168 MHz (2.7-3.6 V)

pub struct Stm32f4SystemDriver;

impl Stm32f4SystemDriver {
    pub const fn new() -> Self {
        Self
    }
}

impl Default for Stm32f4SystemDriver {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "edgetx-bootloader")]
const EDGETX_FLAVOUR: &str = if cfg!(feature = "board-zorro") {
    "zorro"
} else if cfg!(feature = "board-boxer") {
    "boxer"
} else if cfg!(feature = "board-tx12") {
    "tx12mk2"
} else if cfg!(feature = "board-qx7") {
    "x7"
} else if cfg!(feature = "board-tprov2") {
    "tprov2"
} else if cfg!(feature = "board-t12") {
    "t12"
} else if cfg!(feature = "board-x9d") {
    "x9d+2019"
} else if cfg!(feature = "board-x9e") {
    "x9e"
} else if cfg!(feature = "board-gx12") {
    "gx12"
} else if cfg!(feature = "board-at9spro") {
    "at9spro"
} else if cfg!(feature = "board-x9dp-f2") {
    "x9d+"
} else if cfg!(feature = "board-qx7-f2") {
    "x7"
} else if cfg!(feature = "board-tx12-f2") {
    "tx12"
} else if cfg!(feature = "board-t12-f2") {
    "t12"
} else if cfg!(feature = "board-tlite-f4") {
    "tlitef4"
} else if cfg!(feature = "board-tlite-f2") {
    "tlite"
} else if cfg!(feature = "board-x9lite-f2") {
    "x9lite"
} else if cfg!(feature = "board-x9lites-f2") {
    "x9lites"
} else {
    "pocket"
};

#[cfg(feature = "edgetx-bootloader")]
const fn make_fw_version_tag(flavour: &str, version: &str) -> [u8; 48] {
    let mut buf = [0u8; 48];
    let prefix = b"edgetx-";
    let mut i = 0;
    while i < prefix.len() && i < 47 {
        buf[i] = prefix[i];
        i += 1;
    }
    let fb = flavour.as_bytes();
    let mut j = 0;
    while j < fb.len() && i < 47 {
        buf[i] = fb[j];
        i += 1;
        j += 1;
    }
    if i < 47 {
        buf[i] = b'-';
        i += 1;
    }
    let vb = version.as_bytes();
    let mut k = 0;
    while k < vb.len() && i < 47 {
        buf[i] = vb[k];
        i += 1;
        k += 1;
    }
    buf
}

#[cfg(feature = "edgetx-bootloader")]
#[used]
#[link_section = ".fwversiondata"]
static EDGETX_FW_VERSION: [u8; 48] = make_fw_version_tag(
    EDGETX_FLAVOUR,
    concat!("ferrox-", env!("CARGO_PKG_VERSION")),
);

const UID_BASE_ADDR: usize = 0x1FFF_7A10;
const DFU_BOOTLOADER_ADDR: usize = 0x1FFF_0000;

impl SystemDriver for Stm32f4SystemDriver {
    fn pre_init(&mut self) {
        #[cfg(feature = "edgetx-bootloader")]
        unsafe {
            // 1. Keep interrupts disabled while tearing down bootloader state
            cortex_m::interrupt::disable();

            // 2. Disable SysTick left running by the bootloader
            let syst = &*cortex_m::peripheral::SYST::PTR;
            syst.csr.write(0);
            syst.rvr.write(0);
            syst.cvr.write(0);

            // 3. Disable and clear all pending NVIC interrupts from the bootloader
            let nvic = &*cortex_m::peripheral::NVIC::PTR;
            for i in 0..8 {
                nvic.icer[i].write(0xFFFF_FFFF);
                nvic.icpr[i].write(0xFFFF_FFFF);
            }

            // 4. Relocate vector table to 0x0800_8000 with memory barriers
            let scb = &*cortex_m::peripheral::SCB::PTR;
            scb.vtor.write(0x0800_8000);
            cortex_m::asm::dsb();
            cortex_m::asm::isb();

            // 5. Re-enable interrupts now that vector table and NVIC are clean
            cortex_m::interrupt::enable();
        }
    }

    fn check_and_clear_reset_flags(&mut self) -> bool {
        check_and_clear_reset_flags()
    }

    fn init_system_clock(&mut self) {
        init_system_clock();
    }

    fn mcu_name(&self) -> &'static str {
        #[cfg(feature = "mcu-f205")]
        {
            "STM32F205RET6"
        }
        #[cfg(not(feature = "mcu-f205"))]
        {
            "STM32F407VET6"
        }
    }

    fn read_uid(&mut self) -> [u8; 12] {
        unsafe { ferrox_core::chip::read_uid_from_addr(UID_BASE_ADDR) }
    }

    fn init_time(&mut self) {
        crate::time::init();
    }

    fn enter_dfu_bootloader(&mut self) -> ! {
        enter_dfu_bootloader()
    }
}

/// Initialize system clocks: 12 MHz HSE -> 168 MHz SYSCLK, 42 MHz APB1, 84 MHz APB2, 48 MHz USB.
pub fn init_system_clock() {
    let rcc = unsafe { &*pac::RCC::ptr() };
    let pwr = unsafe { &*pac::PWR::ptr() };
    let flash = unsafe { &*pac::FLASH::ptr() };

    unsafe {
        // 0. If a bootloader left PLL active as SYSCLK, switch back to HSI and disable PLL
        //    so RCC_PLLCFGR can be written cleanly.
        rcc.cr().modify(|r, w| w.bits(r.bits() | (1 << 0))); // HSION
        let mut hsi_timeout = 100_000u32;
        while (rcc.cr().read().bits() & (1 << 1)) == 0 && hsi_timeout > 0 {
            hsi_timeout -= 1;
        }
        rcc.cfgr().modify(|r, w| w.bits(r.bits() & !0x03)); // SW = 0b00 (HSI)
        let mut sw_timeout = 100_000u32;
        while (rcc.cfgr().read().bits() & 0x0C) != 0 && sw_timeout > 0 {
            sw_timeout -= 1;
        }
        rcc.cr().modify(|r, w| w.bits(r.bits() & !(1 << 24))); // PLLON = 0
        let mut pll_off_timeout = 100_000u32;
        while (rcc.cr().read().bits() & (1 << 25)) != 0 && pll_off_timeout > 0 {
            pll_off_timeout -= 1;
        }

        // 1. Enable PWR clock in RCC_APB1ENR (bit 28)
        rcc.apb1enr().modify(|r, w| w.bits(r.bits() | (1 << 28)));
        let _ = rcc.apb1enr().read().bits();

        // 2. STM32F407 only: Set Voltage Scale 1 (VOS = 1, bit 14 in PWR_CR) for 168 MHz.
        //    On STM32F205 (RM0033 §5.4.1), bit 14 is RESERVED and must remain 0.
        #[cfg(not(feature = "mcu-f205"))]
        pwr.cr().modify(|r, w| w.bits(r.bits() | (1 << 14)));
        #[cfg(feature = "mcu-f205")]
        let _ = pwr;

        // 3. Enable HSE (12 MHz external crystal on Taranis/Q X7/Pocket family)
        rcc.cr().modify(|r, w| w.bits(r.bits() | (1 << 16))); // HSEON

        let mut timeout = 100_000u32;
        while (rcc.cr().read().bits() & (1 << 17)) == 0 && timeout > 0 {
            timeout -= 1;
        }

        if timeout > 0 {
            // 4. Configure Flash latency (3 WS F205 / 5 WS F407), enable PRFTEN, ICEN, DCEN
            flash
                .acr()
                .write(|w| w.bits(FLASH_LATENCY | (1 << 8) | (1 << 9) | (1 << 10)));

            // 5. Configure PLL: HSE (12 MHz) / 12 * PLL_N / 2 = SYSCLK (120 MHz F205 / 168 MHz F407);
            //    / PLL_Q = exact 48.000 MHz USB OTG FS.
            rcc.pllcfgr()
                .write(|w| w.bits(12 | (PLL_N << 6) | (0 << 16) | (1 << 22) | (PLL_Q << 24)));

            // 6. Enable PLL (PLLON = bit 24)
            rcc.cr().modify(|r, w| w.bits(r.bits() | (1 << 24)));

            timeout = 100_000;
            while (rcc.cr().read().bits() & (1 << 25)) == 0 && timeout > 0 {
                timeout -= 1;
            }

            if timeout > 0 {
                // 7. Configure Prescalers: HPRE = /1 (168MHz), PPRE1 = /4 (42MHz), PPRE2 = /2 (84MHz)
                // RCC_CFGR: bits 10..12 = 0b101 (/4), bits 13..15 = 0b100 (/2)
                let cfgr = rcc.cfgr().read().bits();
                let clean_cfgr = cfgr & !(0xF0 | (0x07 << 10) | (0x07 << 13));
                rcc.cfgr()
                    .write(|w| w.bits(clean_cfgr | (0x05 << 10) | (0x04 << 13)));

                // 8. Select PLL as system clock source (SW = 0b10)
                rcc.cfgr().modify(|r, w| w.bits((r.bits() & !0x03) | 0x02));

                timeout = 100_000;
                while (rcc.cfgr().read().bits() & 0x0C) != 0x08 && timeout > 0 {
                    timeout -= 1;
                }
            }
        }

        // 9. Enable LSI (32 kHz internal oscillator) for hardware watchdog
        rcc.csr().modify(|r, w| w.bits(r.bits() | (1 << 0))); // LSION
        let mut lsi_timeout = 100_000u32;
        while (rcc.csr().read().bits() & (1 << 1)) == 0 && lsi_timeout > 0 {
            lsi_timeout -= 1;
        }
    }
}

pub fn check_and_clear_reset_flags() -> bool {
    let rcc = unsafe { &*pac::RCC::ptr() };
    let csr = rcc.csr().read().bits();
    // IWDGRSTF = bit 29, WWDGRSTF = bit 30, SFTRSTF = bit 28
    let was_warm_reset = (csr & ((1 << 28) | (1 << 29) | (1 << 30))) != 0;

    // Clear reset flags by setting RMVF (bit 24)
    rcc.csr()
        .modify(|r, w| unsafe { w.bits(r.bits() | (1 << 24)) });

    was_warm_reset
}

unsafe fn rcc_deinit() {
    let rcc = &*pac::RCC::ptr();

    // Turn on HSI (16 MHz)
    rcc.cr().modify(|r, w| w.bits(r.bits() | (1 << 0)));
    let mut timeout = 100_000u32;
    while (rcc.cr().read().bits() & (1 << 1)) == 0 && timeout > 0 {
        timeout -= 1;
    }

    // Reset CFGR
    rcc.cfgr().write(|w| w.bits(0x0000_0000));

    // Disable HSE, CSS, PLL
    rcc.cr()
        .modify(|r, w| w.bits(r.bits() & !((1 << 16) | (1 << 19) | (1 << 24))));

    // Reset CIR
    rcc.cir().write(|w| w.bits(0x0000_0000));

    // Reset PLLCFGR to default reset value (0x2400_3010)
    rcc.pllcfgr().write(|w| w.bits(0x2400_3010));

    // Reset AHB2 peripherals (USB OTG FS on PA11/PA12/PA9) so USB hardware is cleanly unmounted
    rcc.ahb2rstr().write(|w| w.bits(0xFFFF_FFFF));
    rcc.ahb2rstr().write(|w| w.bits(0x0000_0000));

    // Reset APB1/APB2 peripherals
    rcc.apb2rstr().write(|w| w.bits(0xFFFF_FFFF));
    rcc.apb2rstr().write(|w| w.bits(0x0000_0000));
    rcc.apb1rstr().write(|w| w.bits(0xFFFF_FFFF));
    rcc.apb1rstr().write(|w| w.bits(0x0000_0000));

    // Reset unused GPIO ports via AHB1RSTR while preserving the board's soft-power latch port
    // (GPIOD on PD0 for most targets, GPIOA on PA6 for X9 Lite / X9 Lite S) so power never drops
    // during ROM DFU bootloader handover!
    #[cfg(any(feature = "board-x9lite-f2", feature = "board-x9lites-f2"))]
    {
        rcc.ahb1rstr().write(|w| w.bits((1 << 1) | (1 << 2))); // GPIOB | GPIOC only
        rcc.ahb1rstr().write(|w| w.bits(0x0000_0000));
        rcc.ahb1enr()
            .write(|w| w.bits((1 << 0) | (1 << 3) | (1 << 4))); // GPIOAEN | GPIODEN | GPIOEEN
    }
    #[cfg(not(any(feature = "board-x9lite-f2", feature = "board-x9lites-f2")))]
    {
        rcc.ahb1rstr()
            .write(|w| w.bits((1 << 0) | (1 << 1) | (1 << 2)));
        rcc.ahb1rstr().write(|w| w.bits(0x0000_0000));
        rcc.ahb1enr().write(|w| w.bits((1 << 3) | (1 << 4))); // GPIODEN | GPIOEEN
    }
    rcc.apb2enr().write(|w| w.bits(1 << 14)); // SYSCFGEN
    rcc.apb1enr().write(|w| w.bits(0x0000_0000));
    let _ = rcc.ahb1enr().read().bits();
    let _ = rcc.apb2enr().read().bits();
}

pub fn enter_dfu_bootloader() -> ! {
    unsafe {
        rcc_deinit();
        ferrox_core::chip::jump_to_system_bootloader(DFU_BOOTLOADER_ADDR, 8, || {
            let scb = &*cortex_m::peripheral::SCB::PTR;
            scb.vtor.write(0);
            cortex_m::asm::dsb();

            // Remap System Memory to 0x0000_0000 via SYSCFG_MEMRMP (MEM_MODE = 0b01)
            let syscfg = &*pac::SYSCFG::ptr();
            syscfg
                .memrmp()
                .modify(|r, w| w.bits((r.bits() & !0x03) | 0x01));
        })
    }
}
