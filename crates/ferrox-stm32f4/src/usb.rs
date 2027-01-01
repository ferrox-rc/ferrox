//! Bare-metal USB 2.0 Full-Speed (`OTG_FS` / DWC2) device driver for STM32F407.
//!
//! Implements [`UsbDriver`] supporting HID Joystick, CDC-ACM Serial CLI / Telemetry,
//! Composite (HID + CDC-ACM), and raw USB-UART Serial Passthrough (GitHub Issue #58)
//! across all STM32F407 radios (`Pocket`, `TX12`, `Zorro`, `Boxer`, `QX7`, `T-Pro V2`, etc.).
//!
//! Verified against RM0090 §34 (USB OTG_FS) and ES0182:
//! - Uses `PLL48CLK` (`48 MHz`, configured in `chip.rs`) with `RCC_AHB2ENR.OTGFSEN`.
//! - Disables VBUS sensing (`GCCFG.NOVBUSSENS = 1`, `PWRDWN = 1`) so `PA9` wiring
//!   differences across boards never block enumeration.
//! - Forces device mode (`GUSBCFG.FDMOD = 1`, `TRDT = 6` for `168 MHz` HCLK per RM0090 Table 218).
//! - Allocates 272 / 320 FIFO words (`128` RX + `32` EP0 + `32` EP1 + `64` EP2 + `16` EP3).

#![allow(static_mut_refs, dead_code)]

use ferrox_core::hal::{UsbDriver, UsbLineCoding};
use ferrox_core::input::Switches;
use ferrox_core::rf::afhds2a::TelemetryData;
use ferrox_core::usb::descriptors::{
    config_descriptor, device_descriptor, string_descriptor, CDC_PACKET_SIZE, CONTROL_PACKET_SIZE,
};
use ferrox_core::usb::hid;
use ferrox_core::usb::serial::{ResetAction, SerialHandler};
use ferrox_core::usb::UsbMode;
use stm32f4::stm32f407 as pac;
use stm32f4::stm32f407::interrupt;

// OTG_FS register base addresses (RM0090 §34.16)
const OTG_FS_BASE: usize = 0x5000_0000;
const OTG_GAHBCFG: usize = OTG_FS_BASE + 0x008;
const OTG_GUSBCFG: usize = OTG_FS_BASE + 0x00C;
const OTG_GRSTCTL: usize = OTG_FS_BASE + 0x010;
const OTG_GINTSTS: usize = OTG_FS_BASE + 0x014;
const OTG_GINTMSK: usize = OTG_FS_BASE + 0x018;
const OTG_GRXSTSP: usize = OTG_FS_BASE + 0x020;
const OTG_GRXFSIZ: usize = OTG_FS_BASE + 0x024;
const OTG_DIEPTXF0: usize = OTG_FS_BASE + 0x028;
const OTG_GCCFG: usize = OTG_FS_BASE + 0x038;
const OTG_DIEPTXF1: usize = OTG_FS_BASE + 0x104;
const OTG_DIEPTXF2: usize = OTG_FS_BASE + 0x108;
const OTG_DIEPTXF3: usize = OTG_FS_BASE + 0x10C;

const OTG_DCFG: usize = OTG_FS_BASE + 0x800;
const OTG_DCTL: usize = OTG_FS_BASE + 0x804;
const OTG_DIEPMSK: usize = OTG_FS_BASE + 0x810;
const OTG_DOEPMSK: usize = OTG_FS_BASE + 0x814;
const OTG_DAINT: usize = OTG_FS_BASE + 0x818;
const OTG_DAINTMSK: usize = OTG_FS_BASE + 0x81C;

const OTG_DIEPCTL_BASE: usize = OTG_FS_BASE + 0x900;
const OTG_DOEPCTL_BASE: usize = OTG_FS_BASE + 0xB00;
const OTG_PCGCCTL: usize = OTG_FS_BASE + 0xE00;
const OTG_FIFO_BASE: usize = OTG_FS_BASE + 0x1000;

// GINTSTS / GINTMSK bit masks
const GINT_RXFLVL: u32 = 1 << 4;
const GINT_USBRST: u32 = 1 << 12;
const GINT_ENUMDNE: u32 = 1 << 13;
const GINT_IEPINT: u32 = 1 << 18;
const GINT_OEPINT: u32 = 1 << 19;

// Endpoint control/interrupt bit masks
const EPCTL_USBAEP: u32 = 1 << 15;
const EPCTL_STALL: u32 = 1 << 21;
const EPCTL_CNAK: u32 = 1 << 26;
const EPCTL_SNAK: u32 = 1 << 27;
const EPCTL_SD0PID: u32 = 1 << 28;
const EPCTL_EPENA: u32 = 1 << 31;

const EP_TYPE_BULK: u32 = 2 << 18;
const EP_TYPE_INTR: u32 = 3 << 18;

const EPINT_XFRC: u32 = 1 << 0;
const DOEPINT_STUP: u32 = 1 << 3;

#[derive(Copy, Clone, PartialEq, Eq)]
enum ControlStage {
    Idle,
    DataIn,
    DataOut,
    StatusIn,
    StatusOut,
}

static mut CURRENT_MODE: UsbMode = UsbMode::Off;
static mut CONFIG_VALUE: u8 = 0;
static mut CONTROL_STAGE: ControlStage = ControlStage::Idle;
static mut CONTROL_DATA: [u8; 128] = [0; 128];
static mut CONTROL_DATA_LEN: usize = 0;
static mut CONTROL_DATA_POS: usize = 0;
static mut CONTROL_ZLP: bool = false;
static mut PENDING_SET_LINE_CODING: bool = false;

static mut SETUP_BUF: [u8; 8] = [0; 8];
static mut SETUP_VALID: bool = false;
static mut EP0_OUT_BUF: [u8; 64] = [0; 64];
static mut EP0_OUT_LEN: usize = 0;

static mut EP_IN_BUSY: [bool; 4] = [false; 4];

static mut CURRENT_LINE_CODING: UsbLineCoding = UsbLineCoding::DEFAULT;
static mut LINE_CODING_CHANGED: bool = false;
static mut PASSTHROUGH_ACTIVE: bool = false;

const PT_RX_CAP: usize = 512;
static mut PT_RX_BUF: [u8; PT_RX_CAP] = [0; PT_RX_CAP];
static mut PT_RX_HEAD: usize = 0;
static mut PT_RX_TAIL: usize = 0;

static mut MSC_RX_BUF: [u8; CDC_PACKET_SIZE] = [0; CDC_PACKET_SIZE];
static mut MSC_RX_LEN: usize = 0;
static mut MSC_RX_READY: bool = false;
static mut MSC_RESET_PENDING: bool = false;

static mut LAST_REPORT: [u8; hid::REPORT_SIZE] = [0; hid::REPORT_SIZE];
static mut LAST_HID_POLL_MS: u32 = 0;
static mut LAST_TELEM_POLL_MS: u32 = 0;

static mut SERIAL_HANDLER: SerialHandler = SerialHandler::new();

#[inline(always)]
unsafe fn reg_read(addr: usize) -> u32 {
    core::ptr::read_volatile(addr as *const u32)
}

#[inline(always)]
unsafe fn reg_write(addr: usize, val: u32) {
    core::ptr::write_volatile(addr as *mut u32, val);
}

#[inline(always)]
unsafe fn diepctl(ep: u8) -> usize {
    OTG_DIEPCTL_BASE + (ep as usize) * 0x20
}

#[inline(always)]
unsafe fn diepint(ep: u8) -> usize {
    OTG_DIEPCTL_BASE + (ep as usize) * 0x20 + 0x08
}

#[inline(always)]
unsafe fn dieptsiz(ep: u8) -> usize {
    OTG_DIEPCTL_BASE + (ep as usize) * 0x20 + 0x10
}

#[inline(always)]
unsafe fn doepctl(ep: u8) -> usize {
    OTG_DOEPCTL_BASE + (ep as usize) * 0x20
}

#[inline(always)]
unsafe fn doepint(ep: u8) -> usize {
    OTG_DOEPCTL_BASE + (ep as usize) * 0x20 + 0x08
}

#[inline(always)]
unsafe fn doeptsiz(ep: u8) -> usize {
    OTG_DOEPCTL_BASE + (ep as usize) * 0x20 + 0x10
}

#[inline(always)]
unsafe fn fifo_read_bytes(dst: &mut [u8], len: usize) {
    let fifo = OTG_FIFO_BASE as *const u32;
    let mut i = 0usize;
    while i < len {
        let word = core::ptr::read_volatile(fifo);
        let bytes = word.to_le_bytes();
        let copy = (len - i).min(4);
        dst[i..i + copy].copy_from_slice(&bytes[..copy]);
        i += 4;
    }
}

#[inline(always)]
unsafe fn fifo_discard(len: usize) {
    let fifo = OTG_FIFO_BASE as *const u32;
    let words = len.div_ceil(4);
    for _ in 0..words {
        let _ = core::ptr::read_volatile(fifo);
    }
}

unsafe fn flush_tx_fifos() {
    reg_write(OTG_GRSTCTL, (0x10 << 6) | (1 << 5));
    let mut timeout = 200_000u32;
    while (reg_read(OTG_GRSTCTL) & (1 << 5)) != 0 && timeout > 0 {
        timeout -= 1;
    }
}

unsafe fn flush_rx_fifo() {
    reg_write(OTG_GRSTCTL, 1 << 4);
    let mut timeout = 200_000u32;
    while (reg_read(OTG_GRSTCTL) & (1 << 4)) != 0 && timeout > 0 {
        timeout -= 1;
    }
}

unsafe fn ep0_arm_out() {
    // STUPCNT = 3, PKTCNT = 1, XFRSIZ = 64
    reg_write(doeptsiz(0), (3 << 29) | (1 << 19) | 64);
    let cur = reg_read(doepctl(0));
    reg_write(
        doepctl(0),
        (cur & !(EPCTL_STALL | (1 << 30))) | EPCTL_EPENA | EPCTL_CNAK,
    );
}

unsafe fn ep2_arm_out() {
    // PKTCNT = 1, XFRSIZ = 64
    reg_write(doeptsiz(2), (1 << 19) | (CDC_PACKET_SIZE as u32));
    let cur = reg_read(doepctl(2));
    reg_write(
        doepctl(2),
        (cur & !(EPCTL_STALL | (1 << 30))) | EPCTL_EPENA | EPCTL_CNAK,
    );
}

unsafe fn ep_in_send(ep: u8, data: &[u8]) -> bool {
    let idx = ep as usize;
    if idx >= EP_IN_BUSY.len() || EP_IN_BUSY[idx] {
        return false;
    }
    EP_IN_BUSY[idx] = true;

    let len = data.len();
    reg_write(dieptsiz(ep), (1 << 19) | (len as u32));
    let cur = reg_read(diepctl(ep));
    reg_write(diepctl(ep), (cur & !EPCTL_STALL) | EPCTL_EPENA | EPCTL_CNAK);

    if len > 0 {
        let fifo = (OTG_FIFO_BASE + idx * 0x1000) as *mut u32;
        let mut i = 0usize;
        while i < len {
            let mut b = [0u8; 4];
            let copy = (len - i).min(4);
            b[..copy].copy_from_slice(&data[i..i + copy]);
            core::ptr::write_volatile(fifo, u32::from_le_bytes(b));
            i += 4;
        }
    }
    true
}

unsafe fn ep0_send_next() {
    let rem = CONTROL_DATA_LEN - CONTROL_DATA_POS;
    let chunk = rem.min(CONTROL_PACKET_SIZE);
    let _ = ep_in_send(0, &CONTROL_DATA[CONTROL_DATA_POS..CONTROL_DATA_POS + chunk]);
    CONTROL_DATA_POS += chunk;
}

unsafe fn ep0_start_in(data: &[u8], req_len: u16) {
    let send_len = data.len().min(req_len as usize).min(CONTROL_DATA.len());
    CONTROL_DATA[..send_len].copy_from_slice(&data[..send_len]);
    CONTROL_DATA_LEN = send_len;
    CONTROL_DATA_POS = 0;
    CONTROL_ZLP = (send_len < req_len as usize) && send_len.is_multiple_of(CONTROL_PACKET_SIZE);
    CONTROL_STAGE = ControlStage::DataIn;
    ep0_send_next();
}

unsafe fn ep0_send_zlp() {
    CONTROL_STAGE = ControlStage::StatusIn;
    let _ = ep_in_send(0, &[]);
}

unsafe fn ep0_stall() {
    CONTROL_STAGE = ControlStage::Idle;
    EP_IN_BUSY[0] = false;
    let in0 = reg_read(diepctl(0));
    reg_write(diepctl(0), (in0 & !(EPCTL_EPENA | (1 << 30))) | EPCTL_STALL);
    let out0 = reg_read(doepctl(0));
    reg_write(
        doepctl(0),
        (out0 & !(EPCTL_EPENA | (1 << 30))) | EPCTL_STALL,
    );
    // Keep STUPCNT=3 armed so DWC2 accepts the next SETUP packet (which auto-clears STALL)
    // without re-enabling EP0 OUT while STALL is active.
    reg_write(doeptsiz(0), (3 << 29) | (1 << 19) | 64);
}

unsafe fn configure_endpoints_for_mode(mode: UsbMode) {
    // Enable EP1 IN (HID Interrupt, 16 B) if Joystick or Composite
    if mode == UsbMode::Joystick || mode == UsbMode::Composite {
        reg_write(
            diepctl(1),
            (hid::REPORT_SIZE as u32)
                | EPCTL_USBAEP
                | EP_TYPE_INTR
                | (1 << 22) // TXFNUM = 1
                | EPCTL_SD0PID
                | EPCTL_SNAK,
        );
    }

    // Enable EP2 IN/OUT (Bulk, 64 B) for Serial, Composite, or Mass Storage
    if mode == UsbMode::Serial || mode == UsbMode::Composite || mode == UsbMode::Storage {
        reg_write(
            diepctl(2),
            (CDC_PACKET_SIZE as u32)
                | EPCTL_USBAEP
                | EP_TYPE_BULK
                | (2 << 22) // TXFNUM = 2
                | EPCTL_SD0PID
                | EPCTL_SNAK,
        );
        reg_write(
            doepctl(2),
            (CDC_PACKET_SIZE as u32) | EPCTL_USBAEP | EP_TYPE_BULK | EPCTL_SD0PID,
        );
        ep2_arm_out();
    }

    // Enable EP3 IN (CDC Notify Interrupt, 8 B) for Serial or Composite
    if mode == UsbMode::Serial || mode == UsbMode::Composite {
        reg_write(
            diepctl(3),
            8u32 | EPCTL_USBAEP | EP_TYPE_INTR | (3 << 22) | EPCTL_SD0PID | EPCTL_SNAK,
        );
    }
}

pub struct Stm32f4UsbDriver;

impl Stm32f4UsbDriver {
    pub const fn new() -> Self {
        Self
    }
}

impl Default for Stm32f4UsbDriver {
    fn default() -> Self {
        Self::new()
    }
}

impl UsbDriver for Stm32f4UsbDriver {
    fn init(&mut self, mode: u8) {
        let usb_mode = UsbMode::from_u8(mode);
        unsafe {
            cortex_m::peripheral::NVIC::mask(pac::Interrupt::OTG_FS);

            CURRENT_MODE = usb_mode;
            CONFIG_VALUE = 0;
            CONTROL_STAGE = ControlStage::Idle;
            PENDING_SET_LINE_CODING = false;
            SETUP_VALID = false;
            EP0_OUT_LEN = 0;
            EP_IN_BUSY = [false; 4];
            MSC_RX_LEN = 0;
            MSC_RX_READY = false;
            MSC_RESET_PENDING = false;
            PT_RX_HEAD = 0;
            PT_RX_TAIL = 0;
            SERIAL_HANDLER = SerialHandler::new();

            let rcc = &*pac::RCC::ptr();

            // Always enable GPIOA and configure PA9 (USB_VBUS, 5V-tolerant FT pin per RM0090)
            // as floating input so cable plug-in is detected even when usb_mode == Off.
            rcc.ahb1enr().modify(|r, w| w.bits(r.bits() | (1 << 0)));
            let _ = rcc.ahb1enr().read().bits();
            let gpioa = &*pac::GPIOA::ptr();
            gpioa.moder().modify(|r, w| w.bits(r.bits() & !(0x03 << 18)));
            gpioa.pupdr().modify(|r, w| w.bits(r.bits() & !(0x03 << 18)));

            if usb_mode == UsbMode::Off {
                if (rcc.ahb2enr().read().bits() & (1 << 7)) != 0 {
                    // Soft-disconnect D+ pull-up long enough for host detach (>= 20 ms SE0)
                    let dctl = reg_read(OTG_DCTL);
                    reg_write(OTG_DCTL, dctl | (1 << 1));
                    reg_write(OTG_GAHBCFG, 0);
                    (&*pac::IWDG::ptr()).kr().write(|w| w.bits(0xAAAA));
                    cortex_m::asm::delay(crate::chip::CYCLES_PER_MS * 20);
                }
                rcc.ahb2enr().modify(|r, w| w.bits(r.bits() & !(1 << 7)));
                let _ = rcc.ahb2enr().read().bits();
                return;
            }

            // If OTG_FS was already active (mode switch or bootloader state), hold soft-disconnect
            // for >= 25 ms so the USB host registers a clean detach before re-enumeration.
            if (rcc.ahb2enr().read().bits() & (1 << 7)) != 0 {
                let dctl = reg_read(OTG_DCTL);
                reg_write(OTG_DCTL, dctl | (1 << 1));
                reg_write(OTG_GAHBCFG, 0);
                (&*pac::IWDG::ptr()).kr().write(|w| w.bits(0xAAAA));
                cortex_m::asm::delay(crate::chip::CYCLES_PER_MS * 25);
            }

            // 1. Enable GPIOA (AHB1 bit 0) and OTG_FS (AHB2 bit 7) with read-back delay (ES0182 §2.1.13)
            rcc.ahb1enr().modify(|r, w| w.bits(r.bits() | (1 << 0)));
            let _ = rcc.ahb1enr().read().bits();
            rcc.ahb2enr().modify(|r, w| w.bits(r.bits() | (1 << 7)));
            let _ = rcc.ahb2enr().read().bits();

            // 2. Configure PA11 (DM) and PA12 (DP) as AF10, Push-Pull, Very High Speed, No Pull
            let gpioa = &*pac::GPIOA::ptr();
            gpioa.moder().modify(|r, w| {
                let mask = (0x03 << 22) | (0x03 << 24);
                w.bits((r.bits() & !mask) | (0x02 << 22) | (0x02 << 24))
            });
            gpioa.otyper().modify(|r, w| w.bits(r.bits() & !((1 << 11) | (1 << 12))));
            gpioa
                .ospeedr()
                .modify(|r, w| w.bits(r.bits() | (0x03 << 22) | (0x03 << 24)));
            gpioa
                .pupdr()
                .modify(|r, w| w.bits(r.bits() & !((0x03 << 22) | (0x03 << 24))));
            gpioa.afrh().modify(|r, w| {
                let mask = (0x0F << 12) | (0x0F << 16);
                let af10 = (0x0A << 12) | (0x0A << 16);
                w.bits((r.bits() & !mask) | af10)
            });

            // 3. Reset OTG_FS peripheral via RCC_AHB2RSTR for a clean re-enumeration
            rcc.ahb2rstr().modify(|r, w| w.bits(r.bits() | (1 << 7)));
            cortex_m::asm::delay(crate::chip::CYCLES_PER_US * 10);
            rcc.ahb2rstr().modify(|r, w| w.bits(r.bits() & !(1 << 7)));
            let _ = rcc.ahb2rstr().read().bits();

            // 4. Ungate PHY clock and select internal FS PHY (PHYSEL=1) before CSRST (RM0090 §34.17.1)
            reg_write(OTG_PCGCCTL, 0);
            reg_write(OTG_GUSBCFG, 1 << 6);
            let mut timeout = 200_000u32;
            while (reg_read(OTG_GRSTCTL) & (1 << 31)) == 0 && timeout > 0 {
                timeout -= 1;
            }

            // 5. Core soft reset (CSRST)
            reg_write(OTG_GRSTCTL, 1 << 0);
            timeout = 200_000;
            while (reg_read(OTG_GRSTCTL) & (1 << 0)) != 0 && timeout > 0 {
                timeout -= 1;
            }
            timeout = 200_000;
            while (reg_read(OTG_GRSTCTL) & (1 << 31)) == 0 && timeout > 0 {
                timeout -= 1;
            }

            // 6. Keep D+ disconnected (SDIS=1), then activate FS transceiver with NOVBUSSENS=1
            //    (RM0090 §34.16.12: PWRDWN=1 wakes the 48 MHz PHY clock needed for FIFO flushes,
            //    while SDIS=1 keeps the D+ pull-up detached until all registers/IRQs are ready).
            reg_write(OTG_DCTL, 1 << 1);
            reg_write(OTG_GCCFG, (1 << 16) | (1 << 21));

            // 7. Force Device Mode (FDMOD=1), PHYSEL=1, TRDT=6 (valid for HCLK >= 32 MHz, RM0033/RM0090)
            reg_write(OTG_GUSBCFG, (1 << 30) | (6 << 10) | (1 << 6));
            // RM0033/RM0090 §34.17.3: wait >= 25 ms after forcing device mode (D+ remains detached via SDIS=1)
            (&*pac::IWDG::ptr()).kr().write(|w| w.bits(0xAAAA));
            cortex_m::asm::delay(crate::chip::CYCLES_PER_MS * 30);

            // 8. Device configuration: Full-Speed (DSPD = 0b11), keep SDIS=1 during FIFO/IRQ setup
            reg_write(OTG_DCFG, 0x03);
            reg_write(OTG_DCTL, 1 << 1);

            // 9. Configure RX & TX FIFOs (total = 272 <= 320 words)
            reg_write(OTG_GRXFSIZ, 128);
            reg_write(OTG_DIEPTXF0, (32 << 16) | 128);
            reg_write(OTG_DIEPTXF1, (32 << 16) | 160);
            reg_write(OTG_DIEPTXF2, (64 << 16) | 192);
            reg_write(OTG_DIEPTXF3, (16 << 16) | 256);

            flush_tx_fifos();
            flush_rx_fifo();

            // 10. Clear pending endpoint/global interrupts and unmask device events
            for ep in 0..4u8 {
                reg_write(diepint(ep), 0xFF);
                reg_write(doepint(ep), 0xFF);
            }
            reg_write(OTG_GINTSTS, 0xFFFF_FFFF);
            reg_write(OTG_DIEPMSK, EPINT_XFRC);
            reg_write(OTG_DOEPMSK, EPINT_XFRC | DOEPINT_STUP);
            reg_write(OTG_DAINTMSK, 0x000F | (0x0005 << 16));
            reg_write(
                OTG_GINTMSK,
                GINT_RXFLVL | GINT_USBRST | GINT_ENUMDNE | GINT_IEPINT | GINT_OEPINT,
            );
            reg_write(OTG_GAHBCFG, 1 << 0); // Global interrupt enable

            // 11. Set NVIC priority (below SysTick/USART2) and unmask OTG_FS IRQ before attaching D+
            let mut cp = cortex_m::peripheral::Peripherals::steal();
            cp.NVIC.set_priority(pac::Interrupt::OTG_FS, 0x50);
            cortex_m::peripheral::NVIC::unpend(pac::Interrupt::OTG_FS);
            cortex_m::peripheral::NVIC::unmask(pac::Interrupt::OTG_FS);

            // 12. Clear SDIS to attach the internal 1.5 kOhm D+ pull-up and trigger host enumeration
            reg_write(OTG_DCTL, 0);
        }
    }

    fn poll(
        &mut self,
        now_ms: u32,
        rf_chs: &[u16; ferrox_core::mixer::NUM_CHANNELS],
        switches: &Switches,
        telem: &TelemetryData,
        battery_mv: u16,
    ) {
        unsafe {
            let mode = CURRENT_MODE;
            if mode == UsbMode::Off
                || mode == UsbMode::Storage
                || CONFIG_VALUE == 0
                || PASSTHROUGH_ACTIVE
            {
                return;
            }

            let pending = cortex_m::interrupt::free(|_| SERIAL_HANDLER.pending_reset());
            match pending {
                ResetAction::Reboot(at) => {
                    if now_ms.wrapping_sub(at) < 0x8000_0000 {
                        cortex_m::peripheral::SCB::sys_reset();
                    }
                }
                ResetAction::Dfu(at) => {
                    if now_ms.wrapping_sub(at) < 0x8000_0000 {
                        ferrox_core::chip::reboot_to_dfu();
                    }
                }
                ResetAction::None => {}
            }

            // 1. HID Gamepad report transmission (~100 Hz / 10 ms interval)
            if (mode == UsbMode::Joystick || mode == UsbMode::Composite)
                && now_ms.wrapping_sub(LAST_HID_POLL_MS) >= 10
            {
                LAST_HID_POLL_MS = now_ms;
                cortex_m::interrupt::free(|_| {
                    if !EP_IN_BUSY[1] {
                        hid::build_gamepad_report(rf_chs, switches, &mut LAST_REPORT);
                        let _ = ep_in_send(1, &LAST_REPORT);
                    }
                });
            }

            // 2. Serial CDC-ACM CLI & telemetry streaming
            if mode == UsbMode::Serial || mode == UsbMode::Composite {
                cortex_m::interrupt::free(|_| {
                    SERIAL_HANDLER.update(now_ms, rf_chs, telem, battery_mv);

                    if SERIAL_HANDLER.is_streaming()
                        && now_ms.wrapping_sub(LAST_TELEM_POLL_MS) >= 100
                    {
                        LAST_TELEM_POLL_MS = now_ms;
                        SERIAL_HANDLER.send_telemetry_line(rf_chs, telem, battery_mv);
                    }

                    if !EP_IN_BUSY[2] && SERIAL_HANDLER.has_pending_tx() {
                        let mut chunk = [0u8; CDC_PACKET_SIZE];
                        let n = SERIAL_HANDLER.pop_tx(&mut chunk);
                        if n > 0 {
                            let _ = ep_in_send(2, &chunk[..n]);
                        }
                    }

                    if SERIAL_HANDLER.rx_free() >= CDC_PACKET_SIZE
                        && (reg_read(doepctl(2)) & EPCTL_EPENA) == 0
                    {
                        ep2_arm_out();
                    }
                });
            }
        }
    }

    fn is_sim_mode(&self) -> bool {
        unsafe { CURRENT_MODE == UsbMode::Joystick && CONFIG_VALUE != 0 }
    }

    fn is_configured(&self) -> bool {
        unsafe { CONFIG_VALUE != 0 }
    }

    fn is_vbus_present(&self) -> bool {
        unsafe {
            let rcc = &*pac::RCC::ptr();
            if (rcc.ahb1enr().read().bits() & (1 << 0)) == 0 {
                return false;
            }
            let gpioa = &*pac::GPIOA::ptr();
            (gpioa.idr().read().bits() & (1 << 9)) != 0
        }
    }

    fn set_passthrough_mode(&mut self, enabled: bool) {
        cortex_m::interrupt::free(|_| unsafe {
            PASSTHROUGH_ACTIVE = enabled;
            PT_RX_HEAD = 0;
            PT_RX_TAIL = 0;
        });
    }

    fn current_line_coding(&self) -> UsbLineCoding {
        cortex_m::interrupt::free(|_| unsafe { CURRENT_LINE_CODING })
    }

    fn take_line_coding_changed(&mut self) -> Option<UsbLineCoding> {
        cortex_m::interrupt::free(|_| unsafe {
            if LINE_CODING_CHANGED {
                LINE_CODING_CHANGED = false;
                Some(CURRENT_LINE_CODING)
            } else {
                None
            }
        })
    }

    fn read_raw(&mut self, buf: &mut [u8]) -> usize {
        cortex_m::interrupt::free(|_| unsafe {
            if CURRENT_MODE == UsbMode::Storage {
                if !MSC_RX_READY {
                    return 0;
                }
                let n = MSC_RX_LEN.min(buf.len());
                buf[..n].copy_from_slice(&MSC_RX_BUF[..n]);
                MSC_RX_READY = false;
                MSC_RX_LEN = 0;
                if (reg_read(doepctl(2)) & EPCTL_EPENA) == 0 {
                    ep2_arm_out();
                }
                return n;
            }

            let mut n = 0usize;
            while n < buf.len() && PT_RX_TAIL != PT_RX_HEAD {
                buf[n] = PT_RX_BUF[PT_RX_TAIL];
                PT_RX_TAIL = (PT_RX_TAIL + 1) % PT_RX_CAP;
                n += 1;
            }
            let used = (PT_RX_HEAD + PT_RX_CAP - PT_RX_TAIL) % PT_RX_CAP;
            let free = (PT_RX_CAP - 1).saturating_sub(used);
            if PASSTHROUGH_ACTIVE
                && free >= CDC_PACKET_SIZE
                && (reg_read(doepctl(2)) & EPCTL_EPENA) == 0
            {
                ep2_arm_out();
            }
            n
        })
    }

    fn write_raw(&mut self, data: &[u8]) -> usize {
        if data.is_empty() {
            return 0;
        }
        cortex_m::interrupt::free(|_| unsafe {
            if CONFIG_VALUE == 0 || EP_IN_BUSY[2] {
                return 0;
            }
            let len = data.len().min(CDC_PACKET_SIZE);
            if ep_in_send(2, &data[..len]) {
                len
            } else {
                0
            }
        })
    }

    fn take_msc_reset(&mut self) -> bool {
        cortex_m::interrupt::free(|_| unsafe { core::mem::take(&mut MSC_RESET_PENDING) })
    }

    fn stall_bulk_in(&mut self) {
        cortex_m::interrupt::free(|_| unsafe {
            if CURRENT_MODE == UsbMode::Storage {
                let cur = reg_read(diepctl(2));
                reg_write(diepctl(2), (cur & !(EPCTL_EPENA | (1 << 30))) | EPCTL_STALL);
                EP_IN_BUSY[2] = true;
            }
        });
    }
}

#[interrupt]
fn OTG_FS() {
    unsafe {
        let gintsts = reg_read(OTG_GINTSTS);

        // 1. USB Bus Reset
        if (gintsts & GINT_USBRST) != 0 {
            reg_write(OTG_GINTSTS, GINT_USBRST);
            CONFIG_VALUE = 0;
            CONTROL_STAGE = ControlStage::Idle;
            PENDING_SET_LINE_CODING = false;
            SETUP_VALID = false;
            EP0_OUT_LEN = 0;
            EP_IN_BUSY = [false; 4];
            MSC_RX_LEN = 0;
            MSC_RX_READY = false;
            MSC_RESET_PENDING = false;

            // Reset device address to 0
            let dcfg = reg_read(OTG_DCFG);
            reg_write(OTG_DCFG, dcfg & !(0x7F << 4));

            flush_tx_fifos();
            flush_rx_fifo();

            for ep in 0..4u8 {
                let in_ctl = reg_read(diepctl(ep));
                reg_write(diepctl(ep), (in_ctl & !(EPCTL_STALL | EPCTL_EPENA | (1 << 30))) | EPCTL_SNAK);
                let out_ctl = reg_read(doepctl(ep));
                reg_write(doepctl(ep), (out_ctl & !(EPCTL_STALL | EPCTL_EPENA | (1 << 30))) | EPCTL_SNAK);
                reg_write(diepint(ep), 0xFF);
                reg_write(doepint(ep), 0xFF);
            }
            reg_write(OTG_DAINTMSK, 0x000F | (0x0005 << 16));
            ep0_arm_out();
        }

        // 2. Enumeration Done (Full-Speed confirmed)
        if (gintsts & GINT_ENUMDNE) != 0 {
            reg_write(OTG_GINTSTS, GINT_ENUMDNE);
            // EP0 max packet size = 64 B (MPSIZ = 0b00)
            let diep0 = reg_read(diepctl(0));
            reg_write(diepctl(0), diep0 & !0x03);
            ep0_arm_out();
        }

        // 3. RX FIFO Non-Empty (drain all queued packets)
        if (gintsts & GINT_RXFLVL) != 0 {
            let mut guard = 32u32;
            while (reg_read(OTG_GINTSTS) & GINT_RXFLVL) != 0 && guard > 0 {
                guard -= 1;
                let grxstsp = reg_read(OTG_GRXSTSP);
                let ep = (grxstsp & 0x0F) as u8;
                let bcnt = ((grxstsp >> 4) & 0x07FF) as usize;
                let pktsts = (grxstsp >> 17) & 0x0F;

                match (ep, pktsts) {
                    (0, 6) => {
                        // SETUP data packet (8 bytes)
                        if bcnt == 8 {
                            fifo_read_bytes(&mut SETUP_BUF, 8);
                            SETUP_VALID = true;
                        } else if bcnt > 0 {
                            fifo_discard(bcnt);
                        }
                    }
                    (0, 2) => {
                        // EP0 OUT data packet (e.g. SET_LINE_CODING)
                        let take = bcnt.min(EP0_OUT_BUF.len());
                        if take > 0 {
                            fifo_read_bytes(&mut EP0_OUT_BUF, take);
                        }
                        if bcnt > take {
                            fifo_discard(bcnt - take);
                        }
                        EP0_OUT_LEN = take;
                    }
                    (2, 2) => {
                        // EP2 OUT bulk data packet (CDC-ACM)
                        let mut buf = [0u8; CDC_PACKET_SIZE];
                        let take = bcnt.min(CDC_PACKET_SIZE);
                        if take > 0 {
                            fifo_read_bytes(&mut buf, take);
                        }
                        if bcnt > take {
                            fifo_discard(bcnt - take);
                        }
                        if CURRENT_MODE == UsbMode::Storage {
                            if take > 0 && !MSC_RX_READY {
                                MSC_RX_BUF[..take].copy_from_slice(&buf[..take]);
                                MSC_RX_LEN = take;
                                MSC_RX_READY = true;
                            }
                        } else if PASSTHROUGH_ACTIVE {
                            for &b in &buf[..take] {
                                let next = (PT_RX_HEAD + 1) % PT_RX_CAP;
                                if next != PT_RX_TAIL {
                                    PT_RX_BUF[PT_RX_HEAD] = b;
                                    PT_RX_HEAD = next;
                                }
                            }
                        } else if take > 0 {
                            SERIAL_HANDLER.push_rx(&buf[..take]);
                        }
                    }
                    _ => {
                        if bcnt > 0 {
                            fifo_discard(bcnt);
                        }
                    }
                }
            }
        }

        // 4. OUT Endpoint Interrupts (re-read GINTSTS after draining RXFLVL so SETUP/XFRC
        //    latched during FIFO pop are serviced immediately on the same ISR entry)
        let gintsts_ep = reg_read(OTG_GINTSTS);
        if ((gintsts | gintsts_ep) & GINT_OEPINT) != 0 {
            let oep_bits = (reg_read(OTG_DAINT) >> 16) & 0xFFFF;

            if (oep_bits & (1 << 0)) != 0 {
                let flags = reg_read(doepint(0));
                reg_write(doepint(0), flags);

                if (flags & DOEPINT_STUP) != 0 && SETUP_VALID {
                    SETUP_VALID = false;
                    let setup = SETUP_BUF;
                    handle_setup_packet(&setup);
                } else if (flags & EPINT_XFRC) != 0 {
                    match CONTROL_STAGE {
                        ControlStage::DataOut => {
                            if PENDING_SET_LINE_CODING && EP0_OUT_LEN >= 7 {
                                let mut raw = [0u8; 7];
                                raw.copy_from_slice(&EP0_OUT_BUF[..7]);
                                CURRENT_LINE_CODING = UsbLineCoding::from_bytes(&raw);
                                LINE_CODING_CHANGED = true;
                            }
                            PENDING_SET_LINE_CODING = false;
                            EP0_OUT_LEN = 0;
                            ep0_send_zlp();
                        }
                        ControlStage::StatusOut => {
                            CONTROL_STAGE = ControlStage::Idle;
                            ep0_arm_out();
                        }
                        _ => {
                            ep0_arm_out();
                        }
                    }
                }
            }

            if (oep_bits & (1 << 2)) != 0 {
                let flags = reg_read(doepint(2));
                reg_write(doepint(2), flags);
                if (flags & EPINT_XFRC) != 0 {
                    if CURRENT_MODE == UsbMode::Storage {
                        if !MSC_RX_READY {
                            ep2_arm_out();
                        }
                    } else {
                        let can_arm = if PASSTHROUGH_ACTIVE {
                            let used = (PT_RX_HEAD + PT_RX_CAP - PT_RX_TAIL) % PT_RX_CAP;
                            let free = (PT_RX_CAP - 1).saturating_sub(used);
                            free >= CDC_PACKET_SIZE
                        } else {
                            SERIAL_HANDLER.rx_free() >= CDC_PACKET_SIZE
                        };
                        if can_arm {
                            ep2_arm_out();
                        }
                    }
                }
            }
        }

        // 5. IN Endpoint Interrupts
        if ((gintsts | gintsts_ep) & GINT_IEPINT) != 0 {
            let iep_bits = reg_read(OTG_DAINT) & 0xFFFF;

            for ep in 0..4u8 {
                if (iep_bits & (1 << ep)) != 0 {
                    let flags = reg_read(diepint(ep));
                    reg_write(diepint(ep), flags);
                    if (flags & EPINT_XFRC) != 0 {
                        EP_IN_BUSY[ep as usize] = false;
                        if ep == 0 {
                            on_ep0_tx_complete();
                        }
                    }
                }
            }
        }
    }
}

unsafe fn handle_setup_packet(data: &[u8; 8]) {
    PENDING_SET_LINE_CODING = false;
    EP0_OUT_LEN = 0;

    let bm_request_type = data[0];
    let b_request = data[1];
    let w_value = u16::from_le_bytes([data[2], data[3]]);
    let w_index = u16::from_le_bytes([data[4], data[5]]);
    let w_length = u16::from_le_bytes([data[6], data[7]]);

    let req_type = (bm_request_type >> 5) & 0x03;
    match req_type {
        0 => handle_standard_request(bm_request_type, b_request, w_value, w_index, w_length),
        1 => handle_class_request(bm_request_type, b_request, w_value, w_index, w_length),
        _ => ep0_stall(),
    }
}

unsafe fn handle_standard_request(
    bm_request_type: u8,
    b_request: u8,
    w_value: u16,
    w_index: u16,
    w_length: u16,
) {
    let mode = CURRENT_MODE;
    match b_request {
        0x00 => {
            // GET_STATUS
            let zero = [0u8, 0u8];
            ep0_start_in(&zero, w_length);
        }
        0x01 => {
            // CLEAR_FEATURE (ENDPOINT_HALT for MSC BOT recovery)
            if (bm_request_type & 0x1F) == 0x02 && w_value == 0 {
                let ep = (w_index & 0x0F) as u8;
                let is_in = (w_index & 0x80) != 0;
                if ep == 2 {
                    if is_in {
                        let cur = reg_read(diepctl(2));
                        reg_write(
                            diepctl(2),
                            (cur & !(EPCTL_STALL | EPCTL_EPENA | (1 << 30)))
                                | EPCTL_SD0PID
                                | EPCTL_SNAK,
                        );
                        EP_IN_BUSY[2] = false;
                    } else {
                        let cur = reg_read(doepctl(2));
                        reg_write(
                            doepctl(2),
                            (cur & !(EPCTL_STALL | EPCTL_EPENA | (1 << 30))) | EPCTL_SD0PID,
                        );
                        if CURRENT_MODE == UsbMode::Storage && !MSC_RX_READY {
                            ep2_arm_out();
                        }
                    }
                }
                ep0_send_zlp();
            } else {
                ep0_stall();
            }
        }
        0x05 => {
            // SET_ADDRESS: on STM32 OTG_FS DWC2, write DCFG.DAD BEFORE Status IN ZLP (RM0090 §34.17.6)
            let addr = (w_value & 0x7F) as u32;
            let dcfg = reg_read(OTG_DCFG);
            reg_write(OTG_DCFG, (dcfg & !(0x7F << 4)) | (addr << 4));
            ep0_send_zlp();
        }
        0x06 => {
            // GET_DESCRIPTOR
            let desc_type = (w_value >> 8) as u8;
            let desc_index = (w_value & 0xFF) as u8;
            match desc_type {
                1 => {
                    let desc = device_descriptor(mode);
                    ep0_start_in(desc.as_slice(), w_length);
                }
                2 => {
                    let desc = config_descriptor(mode);
                    ep0_start_in(desc.as_slice(), w_length);
                }
                3 => {
                    let desc = string_descriptor(mode, desc_index);
                    if desc.len > 0 {
                        ep0_start_in(desc.as_slice(), w_length);
                    } else {
                        ep0_stall();
                    }
                }
                0x22 => {
                    if (mode == UsbMode::Joystick || mode == UsbMode::Composite) && w_index == 0 {
                        ep0_start_in(hid::GAMEPAD_REPORT_DESC, w_length);
                    } else {
                        ep0_stall();
                    }
                }
                _ => ep0_stall(),
            }
        }
        0x08 => {
            // GET_CONFIGURATION
            let cfg = [CONFIG_VALUE];
            ep0_start_in(&cfg, w_length);
        }
        0x09 => {
            // SET_CONFIGURATION
            CONFIG_VALUE = (w_value & 0xFF) as u8;
            if CONFIG_VALUE != 0 {
                configure_endpoints_for_mode(mode);
            }
            ep0_send_zlp();
        }
        _ => {
            let _ = (bm_request_type, w_index);
            ep0_stall();
        }
    }
}

unsafe fn handle_class_request(
    bm_request_type: u8,
    b_request: u8,
    _w_value: u16,
    _w_index: u16,
    w_length: u16,
) {
    if (bm_request_type & 0x80) != 0 {
        match b_request {
            0x21 => {
                // GET_LINE_CODING
                let bytes = CURRENT_LINE_CODING.to_bytes();
                ep0_start_in(&bytes, w_length);
            }
            0xFE if CURRENT_MODE == UsbMode::Storage => {
                // MSC GET_MAX_LUN (0 = single LUN)
                let max_lun = [0u8];
                ep0_start_in(&max_lun, w_length);
            }
            _ => ep0_stall(),
        }
    } else {
        match b_request {
            0x20 => {
                // SET_LINE_CODING
                PENDING_SET_LINE_CODING = true;
                CONTROL_STAGE = ControlStage::DataOut;
                ep0_arm_out();
            }
            0x22 => {
                // SET_CONTROL_LINE_STATE (DTR/RTS)
                ep0_send_zlp();
            }
            0xFF if CURRENT_MODE == UsbMode::Storage => {
                // MSC BULK_ONLY_MASS_STORAGE_RESET
                MSC_RESET_PENDING = true;
                MSC_RX_READY = false;
                MSC_RX_LEN = 0;
                EP_IN_BUSY[2] = false;
                ep2_arm_out();
                ep0_send_zlp();
            }
            _ => ep0_stall(),
        }
    }
}

unsafe fn on_ep0_tx_complete() {
    match CONTROL_STAGE {
        ControlStage::DataIn => {
            if CONTROL_DATA_POS < CONTROL_DATA_LEN {
                ep0_send_next();
            } else if CONTROL_ZLP {
                CONTROL_ZLP = false;
                let _ = ep_in_send(0, &[]);
            } else {
                CONTROL_STAGE = ControlStage::StatusOut;
                ep0_arm_out();
            }
        }
        ControlStage::StatusIn => {
            CONTROL_STAGE = ControlStage::Idle;
            ep0_arm_out();
        }
        _ => {
            ep0_arm_out();
        }
    }
}
