//! USB CDC-ACM to RF Bay UART Serial Passthrough bridge (GitHub Issue #58).
//!
//! Bridges raw USB Virtual COM Port traffic directly to the Internal (`USART1`) or
//! External (`USART6` full-duplex / `USART2` S.Port half-duplex) RF bay UART,
//! dynamically applying host `SET_LINE_CODING` baud rate and parity changes so PC
//! flashers (`Flash-Multi`, `stm32flash`, `ExpressLRS Configurator`, WebSerial)
//! can update internal CC2500/MPM and internal/external ELRS modules over USB.

#![allow(static_mut_refs)]

use crate::board::{ActiveBoard, BoardProfile};
use crate::hal::{SerialFraming, UsbLineCoding};
use crate::uart;
use crate::usb::{self, UsbMode};

/// Safe baud rate bounds for passthrough UART reconfiguration.
pub const MIN_PASSTHROUGH_BAUD: u32 = 9_600;
pub const MAX_PASSTHROUGH_BAUD: u32 = 2_000_000;

/// Selectable physical RF bay passthrough targets.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PassthroughTarget {
    /// Internal RF bay (`USART1` PB6/PB7) with `INT_RF_BOOTCMD` (`PB1`) HIGH power-cycle
    /// for STM32 AN3155 ROM bootloader (`Flash-Multi` / `stm32flash`, default `57600 8E1`).
    IntMpmBoot = 0,
    /// Internal RF bay (`USART1` PB6/PB7) normal boot (`BOOTCMD` LOW, default `400000 8N1`).
    IntUart = 1,
    /// External JR/Nano bay full-duplex (`USART6` PC6/PC7 on F4, external UART on F0, default `115200 8N1`).
    ExtFull = 2,
    /// External JR/Nano bay Pin 5 S.Port half-duplex (`USART2` PD5/PD6 + PD4 dir, default `400000 8N1`).
    ExtSport = 3,
}

impl PassthroughTarget {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::IntMpmBoot => "INT MPM BOOT",
            Self::IntUart => "INT UART",
            Self::ExtFull => "EXT FULL",
            Self::ExtSport => "EXT S.PORT",
        }
    }

    pub const fn is_external(self) -> bool {
        matches!(self, Self::ExtFull | Self::ExtSport)
    }

    pub const fn is_half_duplex_sport(self) -> bool {
        matches!(self, Self::ExtSport)
    }

    pub const fn asserts_boot_pin(self) -> bool {
        matches!(self, Self::IntMpmBoot)
    }

    pub const fn default_line_coding(self) -> UsbLineCoding {
        match self {
            Self::IntMpmBoot => UsbLineCoding {
                baud_rate: 57_600,
                stop_bits: 0,
                parity: 2, // Even -> 8E1 (STM32 AN3155 ROM bootloader)
                data_bits: 8,
            },
            Self::IntUart => UsbLineCoding {
                baud_rate: 400_000,
                stop_bits: 0,
                parity: 0, // None -> 8N1
                data_bits: 8,
            },
            Self::ExtFull => UsbLineCoding {
                baud_rate: 115_200,
                stop_bits: 0,
                parity: 0, // None -> 8N1
                data_bits: 8,
            },
            Self::ExtSport => UsbLineCoding {
                baud_rate: 400_000,
                stop_bits: 0,
                parity: 0, // None -> 8N1
                data_bits: 8,
            },
        }
    }

    pub fn has_internal_uart() -> bool {
        !ActiveBoard::HAS_INTERNAL_AFHDS2A
    }

    pub fn default_for_board() -> Self {
        if Self::has_internal_uart() {
            Self::IntMpmBoot
        } else {
            Self::ExtFull
        }
    }

    pub fn next(self) -> Self {
        if !Self::has_internal_uart() {
            return Self::ExtFull;
        }
        match self {
            Self::IntMpmBoot => Self::IntUart,
            Self::IntUart => Self::ExtFull,
            Self::ExtFull => Self::ExtSport,
            Self::ExtSport => Self::IntMpmBoot,
        }
    }

    pub fn prev(self) -> Self {
        if !Self::has_internal_uart() {
            return Self::ExtFull;
        }
        match self {
            Self::IntMpmBoot => Self::ExtSport,
            Self::IntUart => Self::IntMpmBoot,
            Self::ExtFull => Self::IntUart,
            Self::ExtSport => Self::ExtFull,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PassthroughPhase {
    Idle,
    PowerOffWait { start_ms: u32 },
    BootHoldWait { start_ms: u32 },
    Bridging,
}

#[derive(Copy, Clone, Debug)]
pub struct PassthroughStatus {
    pub active: bool,
    pub target: PassthroughTarget,
    pub phase: PassthroughPhase,
    pub usb_connected: bool,
    pub line_coding: UsbLineCoding,
    pub tx_bytes: u32,
    pub rx_bytes: u32,
}

struct PassthroughState {
    target: PassthroughTarget,
    phase: PassthroughPhase,
    line_coding: UsbLineCoding,
    tx_bytes: u32,
    rx_bytes: u32,
    saved_usb_mode: u8,
    changed_usb_mode: bool,
    /// Small staging buffer for UART RX -> USB IN so bytes are never dropped if EP2 IN is busy.
    usb_tx_buf: [u8; 128],
    usb_tx_len: usize,
}

impl PassthroughState {
    const fn new() -> Self {
        Self {
            target: PassthroughTarget::IntMpmBoot,
            phase: PassthroughPhase::Idle,
            line_coding: UsbLineCoding::DEFAULT,
            tx_bytes: 0,
            rx_bytes: 0,
            saved_usb_mode: 0,
            changed_usb_mode: false,
            usb_tx_buf: [0; 128],
            usb_tx_len: 0,
        }
    }
}

static mut STATE: PassthroughState = PassthroughState::new();

/// Clamp host-supplied baud rate into a safe hardware range.
pub const fn sanitize_baud_rate(baud: u32) -> u32 {
    if baud < MIN_PASSTHROUGH_BAUD {
        115_200
    } else if baud > MAX_PASSTHROUGH_BAUD {
        MAX_PASSTHROUGH_BAUD
    } else {
        baud
    }
}

/// Returns `true` while USB-UART passthrough owns the RF UART and USB CDC endpoints.
pub fn is_active() -> bool {
    unsafe { STATE.phase != PassthroughPhase::Idle }
}

/// Return a snapshot of the current passthrough session for UI rendering.
pub fn status() -> PassthroughStatus {
    unsafe {
        PassthroughStatus {
            active: STATE.phase != PassthroughPhase::Idle,
            target: STATE.target,
            phase: STATE.phase,
            usb_connected: usb::is_configured(),
            line_coding: STATE.line_coding,
            tx_bytes: STATE.tx_bytes,
            rx_bytes: STATE.rx_bytes,
        }
    }
}

/// Start a USB-UART passthrough session on `target`.
///
/// Automatically switches USB to `Serial` mode if the current saved mode does not expose CDC-ACM,
/// then performs a clean non-blocking module power-cycle (asserting `INT_RF_BOOTCMD` for
/// `PassthroughTarget::IntMpmBoot`).
pub fn start(target: PassthroughTarget, current_usb_mode: u8, now_ms: u32) {
    unsafe {
        STATE.target = target;
        STATE.line_coding = target.default_line_coding();
        STATE.tx_bytes = 0;
        STATE.rx_bytes = 0;
        STATE.usb_tx_len = 0;
        STATE.saved_usb_mode = current_usb_mode;

        let mode = UsbMode::from_u8(current_usb_mode);
        if mode != UsbMode::Serial && mode != UsbMode::Composite {
            STATE.changed_usb_mode = true;
            usb::request_init(UsbMode::Serial as u8);
        } else {
            STATE.changed_usb_mode = false;
        }

        usb::set_passthrough_mode(true);
        // Drain any stale line coding notification prior to starting
        let _ = usb::take_line_coding_changed();

        begin_power_cycle(now_ms);
    }
}

/// Re-run the module power-cycle / bootloader-entry sequence while staying in passthrough mode.
pub fn reboot_module(now_ms: u32) {
    unsafe {
        if STATE.phase == PassthroughPhase::Idle {
            return;
        }
        STATE.usb_tx_len = 0;
        begin_power_cycle(now_ms);
    }
}

unsafe fn begin_power_cycle(now_ms: u32) {
    let ext = STATE.target.is_external();
    let sport = STATE.target.is_half_duplex_sport();
    uart::configure_passthrough(false, ext, sport, 115_200, SerialFraming::Format8N1);
    uart::set_internal_boot_pin(false);
    uart::set_port_route(u8::from(ext));
    uart::set_module_power(false);
    STATE.phase = PassthroughPhase::PowerOffWait { start_ms: now_ms };
}

/// Stop passthrough mode, power down the target module cleanly, release `BOOTCMD`,
/// and restore the previous USB mode and normal RF UART ownership.
pub fn stop() {
    unsafe {
        if STATE.phase == PassthroughPhase::Idle {
            return;
        }
        let ext = STATE.target.is_external();
        let sport = STATE.target.is_half_duplex_sport();
        uart::configure_passthrough(false, ext, sport, 115_200, SerialFraming::Format8N1);
        uart::set_module_power(false);
        uart::set_internal_boot_pin(false);
        uart::invalidate_route_cache();

        usb::set_passthrough_mode(false);
        if STATE.changed_usb_mode {
            usb::request_init(STATE.saved_usb_mode);
            STATE.changed_usb_mode = false;
        }
        STATE.usb_tx_len = 0;
        STATE.phase = PassthroughPhase::Idle;
    }
}

/// High-rate passthrough tick called every main-loop iteration while active.
pub fn tick(now_ms: u32) {
    unsafe {
        match STATE.phase {
            PassthroughPhase::Idle => return,
            PassthroughPhase::PowerOffWait { start_ms } => {
                if now_ms.wrapping_sub(start_ms) >= 60 {
                    let ext = STATE.target.is_external();
                    if STATE.target.asserts_boot_pin() {
                        uart::set_internal_boot_pin(true);
                    } else {
                        uart::set_internal_boot_pin(false);
                    }
                    uart::set_port_route(u8::from(ext));
                    uart::set_module_power(true);
                    STATE.phase = PassthroughPhase::BootHoldWait { start_ms: now_ms };
                }
                return;
            }
            PassthroughPhase::BootHoldWait { start_ms } => {
                let hold_ms = if STATE.target.asserts_boot_pin() {
                    120
                } else {
                    80
                };
                if now_ms.wrapping_sub(start_ms) >= hold_ms {
                    let ext = STATE.target.is_external();
                    let sport = STATE.target.is_half_duplex_sport();
                    let coding = STATE.line_coding;
                    uart::configure_passthrough(
                        true,
                        ext,
                        sport,
                        sanitize_baud_rate(coding.baud_rate),
                        coding.to_serial_framing(),
                    );
                    STATE.phase = PassthroughPhase::Bridging;
                }
                return;
            }
            PassthroughPhase::Bridging => {}
        }

        // 1. Apply any host SET_LINE_CODING change immediately
        if let Some(mut new_coding) = usb::take_line_coding_changed() {
            new_coding.baud_rate = sanitize_baud_rate(new_coding.baud_rate);
            if new_coding != STATE.line_coding {
                STATE.line_coding = new_coding;
                uart::configure_passthrough(
                    true,
                    STATE.target.is_external(),
                    STATE.target.is_half_duplex_sport(),
                    new_coding.baud_rate,
                    new_coding.to_serial_framing(),
                );
            }
        }

        // 2. USB OUT -> RF UART TX
        let mut rx_chunk = [0u8; 64];
        let n = usb::read_raw(&mut rx_chunk);
        if n > 0 {
            uart::write_bytes(&rx_chunk[..n]);
            STATE.tx_bytes = STATE.tx_bytes.wrapping_add(n as u32);
        }

        // 3. RF UART RX -> staging buffer -> USB IN
        while STATE.usb_tx_len < STATE.usb_tx_buf.len() {
            if let Some(b) = uart::read_byte() {
                STATE.usb_tx_buf[STATE.usb_tx_len] = b;
                STATE.usb_tx_len += 1;
            } else {
                break;
            }
        }

        if STATE.usb_tx_len > 0 {
            let send_len = STATE.usb_tx_len.min(64);
            let sent = usb::write_raw(&STATE.usb_tx_buf[..send_len]);
            if sent > 0 {
                STATE.rx_bytes = STATE.rx_bytes.wrapping_add(sent as u32);
                let rem = STATE.usb_tx_len - sent;
                if rem > 0 {
                    STATE.usb_tx_buf.copy_within(sent..STATE.usb_tx_len, 0);
                }
                STATE.usb_tx_len = rem;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_usb_line_coding_roundtrip_and_framing() {
        let raw_57600_8e1 = [0x00, 0xE1, 0x00, 0x00, 0, 2, 8];
        let lc = UsbLineCoding::from_bytes(&raw_57600_8e1);
        assert_eq!(lc.baud_rate, 57_600);
        assert_eq!(lc.to_serial_framing(), SerialFraming::Format8E1);
        assert_eq!(lc.framing_str(), "8E1");
        assert_eq!(lc.to_bytes(), raw_57600_8e1);

        let raw_100k_8e2 = [0xA0, 0x86, 0x01, 0x00, 2, 2, 8];
        let lc2 = UsbLineCoding::from_bytes(&raw_100k_8e2);
        assert_eq!(lc2.baud_rate, 100_000);
        assert_eq!(lc2.to_serial_framing(), SerialFraming::Format8E2);
        assert_eq!(lc2.framing_str(), "8E2");

        let raw_400k_8n1 = [0x80, 0x1A, 0x06, 0x00, 0, 0, 8];
        let lc3 = UsbLineCoding::from_bytes(&raw_400k_8n1);
        assert_eq!(lc3.baud_rate, 400_000);
        assert_eq!(lc3.to_serial_framing(), SerialFraming::Format8N1);
        assert_eq!(lc3.framing_str(), "8N1");
    }

    #[test]
    fn test_sanitize_baud_rate_bounds() {
        assert_eq!(sanitize_baud_rate(0), 115_200);
        assert_eq!(sanitize_baud_rate(1_200), 115_200);
        assert_eq!(sanitize_baud_rate(57_600), 57_600);
        assert_eq!(sanitize_baud_rate(400_000), 400_000);
        assert_eq!(sanitize_baud_rate(921_600), 921_600);
        assert_eq!(sanitize_baud_rate(5_000_000), MAX_PASSTHROUGH_BAUD);
    }

    #[test]
    fn test_passthrough_target_defaults() {
        assert_eq!(
            PassthroughTarget::IntMpmBoot
                .default_line_coding()
                .to_serial_framing(),
            SerialFraming::Format8E1
        );
        assert!(PassthroughTarget::IntMpmBoot.asserts_boot_pin());
        assert!(!PassthroughTarget::IntUart.asserts_boot_pin());
        assert!(PassthroughTarget::ExtSport.is_half_duplex_sport());
        assert!(PassthroughTarget::ExtFull.is_external());
    }
}
