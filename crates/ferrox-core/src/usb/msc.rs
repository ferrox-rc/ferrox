//! USB Mass Storage Class (MSC) Bulk-Only Transport (BOT 1.0) + SCSI Engine.
//!
//! Exposes the STM32F4 / H7 microSD card as a standard driverless removable USB disk
//! so users and web tools (such as `edgetx-workbench.org`) can directly read/write
//! `/MODELS/*.FXM`, `/MODELS/RADIO.FXR`, `/SOUNDS/`, and `/FIRMWARE/` over USB.
//!
//! Safety guarantees:
//! - Only active on-demand from `Radio Setup -> USB Storage`; exiting restores the
//!   previous `usb_mode` so the transmitter never boots stuck in storage mode.
//! - Silences RF (`0 mW`), pauses CPPM Trainer Out, and pauses internal audio/SD logging
//!   while mounted so the MCU and host OS never contend on SPI2 or FAT32.
//! - Underlying `StorageBus::write_raw_sector` write-protects LBA 0 (MBR) and the
//!   pre-partition raw EEPROM/telemetry gap on SD-backed radios.

#![allow(static_mut_refs)]

use core::sync::atomic::{AtomicBool, Ordering};

use crate::storage;
use crate::usb::{self, descriptors::CDC_PACKET_SIZE, UsbMode};

static IS_ARMED: AtomicBool = AtomicBool::new(false);

#[inline]
pub fn set_armed(armed: bool) {
    IS_ARMED.store(armed, Ordering::Relaxed);
}

#[inline]
pub fn is_armed() -> bool {
    IS_ARMED.load(Ordering::Relaxed)
}

const CBW_SIGNATURE: u32 = 0x4342_5355; // "USBC"
const CSW_SIGNATURE: u32 = 0x5342_5355; // "USBS"
const CBW_LEN: usize = 31;
const CSW_LEN: usize = 13;

const CSW_STATUS_PASSED: u8 = 0x00;
const CSW_STATUS_FAILED: u8 = 0x01;
const CSW_STATUS_PHASE_ERR: u8 = 0x02;

// SCSI opcodes (SPC-4 / SBC-3 minimal removable disk profile)
const SCSI_TEST_UNIT_READY: u8 = 0x00;
const SCSI_REQUEST_SENSE: u8 = 0x03;
const SCSI_INQUIRY: u8 = 0x12;
const SCSI_MODE_SENSE_6: u8 = 0x1A;
const SCSI_START_STOP_UNIT: u8 = 0x1B;
const SCSI_PREVENT_ALLOW_REMOVAL: u8 = 0x1E;
const SCSI_READ_FORMAT_CAPACITIES: u8 = 0x23;
const SCSI_READ_CAPACITY_10: u8 = 0x25;
const SCSI_READ_10: u8 = 0x28;
const SCSI_WRITE_10: u8 = 0x2A;
const SCSI_VERIFY_10: u8 = 0x2F;
const SCSI_MODE_SENSE_10: u8 = 0x5A;

// Sense keys / ASC
const SENSE_NONE: (u8, u8, u8) = (0x00, 0x00, 0x00);
const SENSE_NOT_READY: (u8, u8, u8) = (0x02, 0x3A, 0x00); // Medium not present
const SENSE_MEDIUM_ERROR: (u8, u8, u8) = (0x03, 0x11, 0x00); // Unrecovered read error
const SENSE_ILLEGAL_CMD: (u8, u8, u8) = (0x05, 0x20, 0x00); // Invalid command operation code
const SENSE_LBA_OUT_OF_RANGE: (u8, u8, u8) = (0x05, 0x21, 0x00);
const SENSE_INVALID_FIELD: (u8, u8, u8) = (0x05, 0x24, 0x00);
const SENSE_WRITE_PROTECT: (u8, u8, u8) = (0x07, 0x27, 0x00); // Data protect / write protected

/// Block I/O abstraction used by [`MscEngine`] (backed by microSD on hardware, RAM disk in tests).
pub trait MscBlockIo {
    fn sector_count(&self) -> u32;
    #[allow(clippy::result_unit_err)]
    fn read_sector(&mut self, lba: u32, buf: &mut [u8; 512]) -> Result<(), ()>;
    #[allow(clippy::result_unit_err)]
    fn write_sector(&mut self, lba: u32, buf: &[u8; 512]) -> Result<(), ()>;
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum BotPhase {
    ExpectCbw,
    SendSmallIn {
        len: usize,
        pos: usize,
    },
    ReadBlocks {
        next_lba: u32,
        remaining_blocks: u32,
        sector_off: usize,
    },
    WriteBlocks {
        next_lba: u32,
        remaining_blocks: u32,
        sector_off: usize,
        failed: bool,
    },
    SendCsw,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MscStatus {
    pub active: bool,
    pub usb_connected: bool,
    pub ejected: bool,
    pub sector_count: u32,
    pub read_sectors: u32,
    pub write_sectors: u32,
}

/// Self-contained USB Mass Storage BOT + SCSI state machine (zero heap allocation).
pub struct MscEngine {
    phase: BotPhase,
    cbw_tag: u32,
    cbw_data_len: u32,
    transferred: u32,
    csw_status: u8,
    sense: (u8, u8, u8),
    ejected: bool,
    small_buf: [u8; 64],
    sector_buf: [u8; 512],
    read_sectors: u32,
    write_sectors: u32,
}

impl Default for MscEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl MscEngine {
    pub const fn new() -> Self {
        Self {
            phase: BotPhase::ExpectCbw,
            cbw_tag: 0,
            cbw_data_len: 0,
            transferred: 0,
            csw_status: CSW_STATUS_PASSED,
            sense: SENSE_NONE,
            ejected: false,
            small_buf: [0u8; 64],
            sector_buf: [0u8; 512],
            read_sectors: 0,
            write_sectors: 0,
        }
    }

    pub fn reset_bot(&mut self) {
        self.phase = BotPhase::ExpectCbw;
        self.cbw_tag = 0;
        self.cbw_data_len = 0;
        self.transferred = 0;
        self.csw_status = CSW_STATUS_PASSED;
    }

    pub fn reset_session(&mut self) {
        self.reset_bot();
        self.sense = SENSE_NONE;
        self.ejected = false;
        self.read_sectors = 0;
        self.write_sectors = 0;
    }

    pub fn is_ejected(&self) -> bool {
        self.ejected
    }

    pub fn read_sectors(&self) -> u32 {
        self.read_sectors
    }

    pub fn write_sectors(&self) -> u32 {
        self.write_sectors
    }

    /// Returns `true` when the engine is ready to accept the next USB Bulk OUT packet.
    pub fn wants_rx(&self) -> bool {
        matches!(self.phase, BotPhase::ExpectCbw | BotPhase::WriteBlocks { .. })
    }

    fn finish_csw(&mut self, status: u8) {
        self.csw_status = status;
        self.phase = BotPhase::SendCsw;
    }

    fn fail_with_sense(&mut self, sense: (u8, u8, u8)) {
        self.sense = sense;
        self.finish_csw(CSW_STATUS_FAILED);
    }

    /// Process one USB Bulk OUT packet (31-byte CBW or up to 64-byte `WRITE (10)` payload).
    /// Returns `true` if Bulk IN should be stalled before the CSW (BOT §6.7.2 zero-length IN failure).
    #[inline(never)]
    pub fn on_rx_packet(&mut self, packet: &[u8], io: &mut dyn MscBlockIo) -> bool {
        match self.phase {
            BotPhase::ExpectCbw => self.handle_cbw(packet, io),
            BotPhase::WriteBlocks {
                mut next_lba,
                mut remaining_blocks,
                mut sector_off,
                mut failed,
            } => {
                let mut src_off = 0usize;
                while src_off < packet.len() && remaining_blocks > 0 {
                    let take = (512 - sector_off).min(packet.len() - src_off);
                    self.sector_buf[sector_off..sector_off + take]
                        .copy_from_slice(&packet[src_off..src_off + take]);
                    sector_off += take;
                    src_off += take;
                    self.transferred = self.transferred.saturating_add(take as u32);

                    if sector_off == 512 {
                        if !failed {
                            if io.write_sector(next_lba, &self.sector_buf).is_ok() {
                                self.write_sectors = self.write_sectors.saturating_add(1);
                            } else {
                                failed = true;
                                self.sense = SENSE_WRITE_PROTECT;
                            }
                        }
                        next_lba = next_lba.wrapping_add(1);
                        remaining_blocks -= 1;
                        sector_off = 0;
                    }
                }

                if remaining_blocks == 0 {
                    let status = if failed {
                        CSW_STATUS_FAILED
                    } else {
                        self.sense = SENSE_NONE;
                        CSW_STATUS_PASSED
                    };
                    self.finish_csw(status);
                } else {
                    self.phase = BotPhase::WriteBlocks {
                        next_lba,
                        remaining_blocks,
                        sector_off,
                        failed,
                    };
                }
                false
            }
            _ => false,
        }
    }

    /// Produce the next Bulk IN packet (up to 64 bytes) into `dst`. Returns byte count (`0` if none).
    #[inline(never)]
    pub fn poll_tx_packet(&mut self, dst: &mut [u8; CDC_PACKET_SIZE], io: &mut dyn MscBlockIo) -> usize {
        match self.phase {
            BotPhase::SendSmallIn { len, pos } => {
                let rem = len.saturating_sub(pos);
                let chunk = rem.min(CDC_PACKET_SIZE);
                if chunk > 0 {
                    dst[..chunk].copy_from_slice(&self.small_buf[pos..pos + chunk]);
                    self.transferred = self.transferred.saturating_add(chunk as u32);
                }
                let next_pos = pos + chunk;
                if next_pos >= len {
                    self.finish_csw(CSW_STATUS_PASSED);
                } else {
                    self.phase = BotPhase::SendSmallIn { len, pos: next_pos };
                }
                chunk
            }
            BotPhase::ReadBlocks {
                mut next_lba,
                mut remaining_blocks,
                mut sector_off,
            } => {
                if remaining_blocks == 0 {
                    self.finish_csw(CSW_STATUS_PASSED);
                    return 0;
                }
                if sector_off >= 512 {
                    if io.read_sector(next_lba, &mut self.sector_buf).is_err() {
                        self.fail_with_sense(SENSE_MEDIUM_ERROR);
                        return 0;
                    }
                    self.read_sectors = self.read_sectors.saturating_add(1);
                    sector_off = 0;
                }

                let chunk = (512 - sector_off).min(CDC_PACKET_SIZE);
                dst[..chunk].copy_from_slice(&self.sector_buf[sector_off..sector_off + chunk]);
                self.transferred = self.transferred.saturating_add(chunk as u32);
                sector_off += chunk;

                if sector_off >= 512 {
                    next_lba = next_lba.wrapping_add(1);
                    remaining_blocks -= 1;
                }

                if remaining_blocks == 0 {
                    self.sense = SENSE_NONE;
                    self.finish_csw(CSW_STATUS_PASSED);
                } else {
                    self.phase = BotPhase::ReadBlocks {
                        next_lba,
                        remaining_blocks,
                        sector_off,
                    };
                }
                chunk
            }
            BotPhase::SendCsw => {
                let residue = self.cbw_data_len.saturating_sub(self.transferred);
                dst[0..4].copy_from_slice(&CSW_SIGNATURE.to_le_bytes());
                dst[4..8].copy_from_slice(&self.cbw_tag.to_le_bytes());
                dst[8..12].copy_from_slice(&residue.to_le_bytes());
                dst[12] = self.csw_status;
                self.phase = BotPhase::ExpectCbw;
                CSW_LEN
            }
            BotPhase::ExpectCbw | BotPhase::WriteBlocks { .. } => 0,
        }
    }

    #[inline(never)]
    fn handle_cbw(&mut self, pkt: &[u8], io: &mut dyn MscBlockIo) -> bool {
        if pkt.len() != CBW_LEN {
            return false;
        }
        let sig = u32::from_le_bytes([pkt[0], pkt[1], pkt[2], pkt[3]]);
        if sig != CBW_SIGNATURE {
            return false;
        }
        self.cbw_tag = u32::from_le_bytes([pkt[4], pkt[5], pkt[6], pkt[7]]);
        self.cbw_data_len = u32::from_le_bytes([pkt[8], pkt[9], pkt[10], pkt[11]]);
        let flags = pkt[12];
        let lun = pkt[13] & 0x0F;
        let cb_len = pkt[14] & 0x1F;
        let cdb = &pkt[15..31];

        self.transferred = 0;
        self.csw_status = CSW_STATUS_PASSED;

        if lun != 0 || cb_len == 0 || cb_len > 16 {
            self.sense = SENSE_INVALID_FIELD;
            self.finish_csw(CSW_STATUS_PHASE_ERR);
            return false;
        }

        let is_data_in = (flags & 0x80) != 0;
        let total_sectors = io.sector_count();
        let ready = total_sectors > 0 && !self.ejected;
        let opcode = cdb[0];

        match opcode {
            SCSI_TEST_UNIT_READY => {
                if ready {
                    self.sense = SENSE_NONE;
                    self.finish_csw(CSW_STATUS_PASSED);
                } else {
                    self.fail_with_sense(SENSE_NOT_READY);
                }
                false
            }
            SCSI_INQUIRY => {
                if (cdb[1] & 0x01) != 0 {
                    self.fail_with_sense(SENSE_INVALID_FIELD);
                    return is_data_in && self.cbw_data_len > 0;
                }
                self.small_buf[..36].fill(0);
                self.small_buf[0] = 0x00; // Direct-access block device
                self.small_buf[1] = 0x80; // Removable media (RMB = 1)
                self.small_buf[2] = 0x02; // SPC / SCSI-2
                self.small_buf[3] = 0x02; // Response data format = 2
                self.small_buf[4] = 31; // Additional length (36 - 5)
                self.small_buf[8..16].copy_from_slice(b"FERROX  ");
                self.small_buf[16..32].copy_from_slice(b"SD Card Storage ");
                self.small_buf[32..36].copy_from_slice(b"1.10");

                let alloc = (cdb[4] as usize).min(self.cbw_data_len as usize).min(36);
                self.sense = SENSE_NONE;
                if alloc == 0 {
                    self.finish_csw(CSW_STATUS_PASSED);
                } else {
                    self.phase = BotPhase::SendSmallIn { len: alloc, pos: 0 };
                }
                false
            }
            SCSI_REQUEST_SENSE => {
                let (key, asc, ascq) = self.sense;
                self.small_buf[..18].fill(0);
                self.small_buf[0] = 0x70; // Current error, fixed format
                self.small_buf[2] = key;
                self.small_buf[7] = 10; // Additional sense length (18 - 8)
                self.small_buf[12] = asc;
                self.small_buf[13] = ascq;
                self.sense = SENSE_NONE;

                let alloc = (cdb[4] as usize).min(self.cbw_data_len as usize).min(18);
                if alloc == 0 {
                    self.finish_csw(CSW_STATUS_PASSED);
                } else {
                    self.phase = BotPhase::SendSmallIn { len: alloc, pos: 0 };
                }
                false
            }
            SCSI_READ_CAPACITY_10 => {
                if !ready {
                    self.fail_with_sense(SENSE_NOT_READY);
                    return is_data_in && self.cbw_data_len > 0;
                }
                let last_lba = total_sectors - 1;
                self.small_buf[0..4].copy_from_slice(&last_lba.to_be_bytes());
                self.small_buf[4..8].copy_from_slice(&512u32.to_be_bytes());
                let len = (self.cbw_data_len as usize).min(8);
                self.sense = SENSE_NONE;
                self.phase = BotPhase::SendSmallIn { len, pos: 0 };
                false
            }
            SCSI_READ_FORMAT_CAPACITIES => {
                if !ready {
                    self.fail_with_sense(SENSE_NOT_READY);
                    return is_data_in && self.cbw_data_len > 0;
                }
                self.small_buf[0..4].copy_from_slice(&[0x00, 0x00, 0x00, 0x08]);
                self.small_buf[4..8].copy_from_slice(&total_sectors.to_be_bytes());
                // Descriptor code 0x02 = Formatted Media, 512-byte block length
                self.small_buf[8..12].copy_from_slice(&[0x02, 0x00, 0x02, 0x00]);
                let alloc = u16::from_be_bytes([cdb[7], cdb[8]]) as usize;
                let len = alloc.min(self.cbw_data_len as usize).min(12);
                self.sense = SENSE_NONE;
                if len == 0 {
                    self.finish_csw(CSW_STATUS_PASSED);
                } else {
                    self.phase = BotPhase::SendSmallIn { len, pos: 0 };
                }
                false
            }
            SCSI_MODE_SENSE_6 => {
                if !ready {
                    self.fail_with_sense(SENSE_NOT_READY);
                    return is_data_in && self.cbw_data_len > 0;
                }
                self.small_buf[0..4].copy_from_slice(&[0x03, 0x00, 0x00, 0x00]);
                let len = (cdb[4] as usize).min(self.cbw_data_len as usize).min(4);
                self.sense = SENSE_NONE;
                if len == 0 {
                    self.finish_csw(CSW_STATUS_PASSED);
                } else {
                    self.phase = BotPhase::SendSmallIn { len, pos: 0 };
                }
                false
            }
            SCSI_MODE_SENSE_10 => {
                if !ready {
                    self.fail_with_sense(SENSE_NOT_READY);
                    return is_data_in && self.cbw_data_len > 0;
                }
                self.small_buf[0..8].copy_from_slice(&[0x00, 0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
                let alloc = u16::from_be_bytes([cdb[7], cdb[8]]) as usize;
                let len = alloc.min(self.cbw_data_len as usize).min(8);
                self.sense = SENSE_NONE;
                if len == 0 {
                    self.finish_csw(CSW_STATUS_PASSED);
                } else {
                    self.phase = BotPhase::SendSmallIn { len, pos: 0 };
                }
                false
            }
            SCSI_PREVENT_ALLOW_REMOVAL | SCSI_VERIFY_10 => {
                self.sense = SENSE_NONE;
                self.finish_csw(CSW_STATUS_PASSED);
                false
            }
            SCSI_START_STOP_UNIT => {
                let loej_start = cdb[4] & 0x03;
                if loej_start == 0x02 {
                    self.ejected = true;
                } else if loej_start == 0x03 {
                    self.ejected = false;
                }
                self.sense = SENSE_NONE;
                self.finish_csw(CSW_STATUS_PASSED);
                false
            }
            SCSI_READ_10 => {
                if !ready {
                    self.fail_with_sense(SENSE_NOT_READY);
                    return is_data_in && self.cbw_data_len > 0;
                }
                let lba = u32::from_be_bytes([cdb[2], cdb[3], cdb[4], cdb[5]]);
                let blocks = u16::from_be_bytes([cdb[7], cdb[8]]) as u32;
                let end = lba.checked_add(blocks);
                if end.is_none() || end.unwrap() > total_sectors {
                    self.fail_with_sense(SENSE_LBA_OUT_OF_RANGE);
                    return is_data_in && self.cbw_data_len > 0;
                }
                if blocks == 0 {
                    self.sense = SENSE_NONE;
                    self.finish_csw(CSW_STATUS_PASSED);
                } else {
                    self.phase = BotPhase::ReadBlocks {
                        next_lba: lba,
                        remaining_blocks: blocks,
                        sector_off: 512,
                    };
                }
                false
            }
            SCSI_WRITE_10 => {
                if !ready {
                    self.fail_with_sense(SENSE_NOT_READY);
                    return false;
                }
                let lba = u32::from_be_bytes([cdb[2], cdb[3], cdb[4], cdb[5]]);
                let blocks = u16::from_be_bytes([cdb[7], cdb[8]]) as u32;
                let end = lba.checked_add(blocks);
                if end.is_none() || end.unwrap() > total_sectors {
                    self.fail_with_sense(SENSE_LBA_OUT_OF_RANGE);
                    return false;
                }
                if blocks == 0 {
                    self.sense = SENSE_NONE;
                    self.finish_csw(CSW_STATUS_PASSED);
                } else {
                    self.phase = BotPhase::WriteBlocks {
                        next_lba: lba,
                        remaining_blocks: blocks,
                        sector_off: 0,
                        failed: false,
                    };
                }
                false
            }
            _ => {
                self.fail_with_sense(SENSE_ILLEGAL_CMD);
                is_data_in && self.cbw_data_len > 0
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Global On-Demand USB Storage Session Controller
// ---------------------------------------------------------------------------

struct StorageSdBlockIo {
    sectors: u32,
}

impl MscBlockIo for StorageSdBlockIo {
    fn sector_count(&self) -> u32 {
        self.sectors
    }

    fn read_sector(&mut self, lba: u32, buf: &mut [u8; 512]) -> Result<(), ()> {
        storage::read_raw_sd_sector(lba, buf)
    }

    fn write_sector(&mut self, lba: u32, buf: &[u8; 512]) -> Result<(), ()> {
        storage::write_raw_sd_sector(lba, buf)
    }
}

struct MscSession {
    active: bool,
    saved_usb_mode: u8,
    sector_count: u32,
    pending_tx: [u8; CDC_PACKET_SIZE],
    pending_tx_len: usize,
    engine: MscEngine,
}

impl MscSession {
    const fn new() -> Self {
        Self {
            active: false,
            saved_usb_mode: 0,
            sector_count: 0,
            pending_tx: [0u8; CDC_PACKET_SIZE],
            pending_tx_len: 0,
            engine: MscEngine::new(),
        }
    }
}

static mut SESSION: MscSession = MscSession::new();

/// Returns `true` while USB Mass Storage mode is actively mounted.
#[inline]
pub fn is_active() -> bool {
    unsafe { SESSION.active }
}

/// Snapshot of live USB Mass Storage session telemetry for the UI screen.
pub fn status() -> MscStatus {
    unsafe {
        MscStatus {
            active: SESSION.active,
            usb_connected: SESSION.active && usb::is_configured(),
            ejected: SESSION.engine.is_ejected(),
            sector_count: SESSION.sector_count,
            read_sectors: SESSION.engine.read_sectors(),
            write_sectors: SESSION.engine.write_sectors(),
        }
    }
}

/// Start USB Mass Storage mode, exposing the microSD card over USB Bulk-Only Transport.
/// Returns `Err` message if the aircraft is armed or no microSD card is available.
pub fn start(current_usb_mode: u8) -> Result<(), &'static str> {
    if is_armed() {
        return Err("DISARM FIRST");
    }
    if !storage::init_sd_readonly() {
        return Err("NO SD CARD");
    }
    let sectors = storage::sd_sector_count();
    if sectors == 0 {
        return Err("SD READ ERR");
    }
    unsafe {
        SESSION.saved_usb_mode = current_usb_mode;
        SESSION.sector_count = sectors;
        SESSION.pending_tx_len = 0;
        SESSION.engine.reset_session();
        SESSION.active = true;
    }
    usb::request_init(UsbMode::Storage as u8);
    Ok(())
}

/// Stop USB Mass Storage mode and restore the radio's previous `USB Mode`.
pub fn stop() {
    unsafe {
        if !SESSION.active {
            return;
        }
        let restore = SESSION.saved_usb_mode;
        SESSION.active = false;
        SESSION.pending_tx_len = 0;
        SESSION.engine.reset_session();
        usb::request_init(restore);
    }
}

/// High-rate main-loop pump for USB Mass Storage BOT/SCSI transfers.
/// Runs outside interrupt context so SPI2 SD card reads/writes never stall `OTG_FS` IRQ.
#[inline(never)]
pub fn tick() {
    unsafe {
        if !SESSION.active || !usb::is_configured() {
            return;
        }

        if usb::take_msc_reset() {
            SESSION.pending_tx_len = 0;
            SESSION.engine.reset_bot();
        }

        let mut io = StorageSdBlockIo {
            sectors: SESSION.sector_count,
        };

        // 1. Flush any staged Bulk IN packet if EP2 IN was previously busy
        if SESSION.pending_tx_len > 0 {
            let sent = usb::write_raw(&SESSION.pending_tx[..SESSION.pending_tx_len]);
            if sent > 0 {
                SESSION.pending_tx_len = 0;
            } else {
                return;
            }
        }

        // 2. Service up to 8 packets per tick for snappy host throughput while keeping UI responsive
        for _ in 0..8 {
            if SESSION.engine.wants_rx() {
                let mut rx = [0u8; CDC_PACKET_SIZE];
                let n = usb::read_raw(&mut rx);
                if n > 0 {
                    let stall_in = SESSION.engine.on_rx_packet(&rx[..n], &mut io);
                    if stall_in {
                        usb::stall_bulk_in();
                    }
                    continue;
                }
            }

            let mut tx = [0u8; CDC_PACKET_SIZE];
            let n = SESSION.engine.poll_tx_packet(&mut tx, &mut io);
            if n == 0 {
                break;
            }
            let sent = usb::write_raw(&tx[..n]);
            if sent == 0 {
                SESSION.pending_tx[..n].copy_from_slice(&tx[..n]);
                SESSION.pending_tx_len = n;
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockDisk {
        sectors: [[u8; 512]; 16],
        write_protect_below: u32,
    }

    impl MockDisk {
        fn new() -> Self {
            let mut d = Self {
                sectors: [[0u8; 512]; 16],
                write_protect_below: 4, // Protect MBR (0) and mock raw EEPROM gap (1..3)
            };
            d.sectors[0][510] = 0x55;
            d.sectors[0][511] = 0xAA;
            d.sectors[5].fill(0xA5);
            d.sectors[6].fill(0x5A);
            d
        }
    }

    impl MscBlockIo for MockDisk {
        fn sector_count(&self) -> u32 {
            self.sectors.len() as u32
        }

        fn read_sector(&mut self, lba: u32, buf: &mut [u8; 512]) -> Result<(), ()> {
            let idx = lba as usize;
            if idx >= self.sectors.len() {
                return Err(());
            }
            buf.copy_from_slice(&self.sectors[idx]);
            Ok(())
        }

        fn write_sector(&mut self, lba: u32, buf: &[u8; 512]) -> Result<(), ()> {
            if lba < self.write_protect_below {
                return Err(());
            }
            let idx = lba as usize;
            if idx >= self.sectors.len() {
                return Err(());
            }
            self.sectors[idx].copy_from_slice(buf);
            Ok(())
        }
    }

    fn make_cbw(tag: u32, data_len: u32, data_in: bool, cdb: &[u8]) -> [u8; 31] {
        let mut cbw = [0u8; 31];
        cbw[0..4].copy_from_slice(&CBW_SIGNATURE.to_le_bytes());
        cbw[4..8].copy_from_slice(&tag.to_le_bytes());
        cbw[8..12].copy_from_slice(&data_len.to_le_bytes());
        cbw[12] = if data_in { 0x80 } else { 0x00 };
        cbw[13] = 0; // LUN 0
        cbw[14] = cdb.len() as u8;
        cbw[15..15 + cdb.len()].copy_from_slice(cdb);
        cbw
    }

    fn drain_in(engine: &mut MscEngine, io: &mut MockDisk) -> (std::vec::Vec<u8>, [u8; 13]) {
        let mut data = std::vec::Vec::new();
        let mut csw = [0u8; 13];
        let mut pkt = [0u8; 64];
        loop {
            let n = engine.poll_tx_packet(&mut pkt, io);
            assert!(n > 0, "expected IN data or CSW");
            if n == 13 && u32::from_le_bytes([pkt[0], pkt[1], pkt[2], pkt[3]]) == CSW_SIGNATURE {
                csw.copy_from_slice(&pkt[..13]);
                break;
            }
            data.extend_from_slice(&pkt[..n]);
        }
        (data, csw)
    }

    #[test]
    fn test_inquiry_and_read_capacity() {
        let mut disk = MockDisk::new();
        let mut eng = MscEngine::new();

        // INQUIRY (36 bytes)
        let cbw = make_cbw(0x11, 36, true, &[SCSI_INQUIRY, 0, 0, 0, 36, 0]);
        assert!(!eng.on_rx_packet(&cbw, &mut disk));
        let (inq, csw) = drain_in(&mut eng, &mut disk);
        assert_eq!(inq.len(), 36);
        assert_eq!(inq[1], 0x80); // Removable
        assert_eq!(&inq[8..16], b"FERROX  ");
        assert_eq!(csw[12], CSW_STATUS_PASSED);
        assert_eq!(u32::from_le_bytes([csw[4], csw[5], csw[6], csw[7]]), 0x11);

        // READ CAPACITY (10)
        let cbw = make_cbw(0x22, 8, true, &[SCSI_READ_CAPACITY_10, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(!eng.on_rx_packet(&cbw, &mut disk));
        let (cap, csw) = drain_in(&mut eng, &mut disk);
        assert_eq!(cap.len(), 8);
        assert_eq!(u32::from_be_bytes([cap[0], cap[1], cap[2], cap[3]]), 15);
        assert_eq!(u32::from_be_bytes([cap[4], cap[5], cap[6], cap[7]]), 512);
        assert_eq!(csw[12], CSW_STATUS_PASSED);
    }

    #[test]
    fn test_read10_and_write10_with_protected_gap() {
        let mut disk = MockDisk::new();
        let mut eng = MscEngine::new();

        // READ (10): 2 sectors starting at LBA 5 (1024 bytes = 16 x 64 B packets)
        let cbw = make_cbw(
            0x33,
            1024,
            true,
            &[SCSI_READ_10, 0, 0, 0, 0, 5, 0, 0, 2, 0],
        );
        assert!(!eng.on_rx_packet(&cbw, &mut disk));
        let (data, csw) = drain_in(&mut eng, &mut disk);
        assert_eq!(data.len(), 1024);
        assert!(data[..512].iter().all(|&b| b == 0xA5));
        assert!(data[512..].iter().all(|&b| b == 0x5A));
        assert_eq!(csw[12], CSW_STATUS_PASSED);
        assert_eq!(eng.read_sectors(), 2);

        // WRITE (10): 1 sector to allowed LBA 7
        let cbw = make_cbw(
            0x44,
            512,
            false,
            &[SCSI_WRITE_10, 0, 0, 0, 0, 7, 0, 0, 1, 0],
        );
        assert!(!eng.on_rx_packet(&cbw, &mut disk));
        let chunk = [0xC3u8; 64];
        for _ in 0..8 {
            assert!(!eng.on_rx_packet(&chunk, &mut disk));
        }
        let (extra, csw) = drain_in(&mut eng, &mut disk);
        assert!(extra.is_empty());
        assert_eq!(csw[12], CSW_STATUS_PASSED);
        assert!(disk.sectors[7].iter().all(|&b| b == 0xC3));
        assert_eq!(eng.write_sectors(), 1);

        // WRITE (10): 1 sector to protected raw EEPROM gap LBA 2 -> fails with WRITE PROTECT sense
        let cbw = make_cbw(
            0x55,
            512,
            false,
            &[SCSI_WRITE_10, 0, 0, 0, 0, 2, 0, 0, 1, 0],
        );
        assert!(!eng.on_rx_packet(&cbw, &mut disk));
        for _ in 0..8 {
            assert!(!eng.on_rx_packet(&chunk, &mut disk));
        }
        let (_, csw) = drain_in(&mut eng, &mut disk);
        assert_eq!(csw[12], CSW_STATUS_FAILED);
        assert!(disk.sectors[2].iter().all(|&b| b == 0));

        // REQUEST SENSE confirms DATA PROTECT (0x07 / 0x27)
        let cbw = make_cbw(0x66, 18, true, &[SCSI_REQUEST_SENSE, 0, 0, 0, 18, 0]);
        assert!(!eng.on_rx_packet(&cbw, &mut disk));
        let (sense, csw) = drain_in(&mut eng, &mut disk);
        assert_eq!(csw[12], CSW_STATUS_PASSED);
        assert_eq!(sense[2], 0x07);
        assert_eq!(sense[12], 0x27);
    }

    #[test]
    fn test_eject_and_test_unit_ready() {
        let mut disk = MockDisk::new();
        let mut eng = MscEngine::new();

        // START STOP UNIT (LoEj=1, Start=0 -> Eject)
        let cbw = make_cbw(0x77, 0, false, &[SCSI_START_STOP_UNIT, 0, 0, 0, 0x02, 0]);
        assert!(!eng.on_rx_packet(&cbw, &mut disk));
        let (_, csw) = drain_in(&mut eng, &mut disk);
        assert_eq!(csw[12], CSW_STATUS_PASSED);
        assert!(eng.is_ejected());

        // Subsequent TEST UNIT READY fails with NOT READY
        let cbw = make_cbw(0x88, 0, false, &[SCSI_TEST_UNIT_READY, 0, 0, 0, 0, 0]);
        assert!(!eng.on_rx_packet(&cbw, &mut disk));
        let (_, csw) = drain_in(&mut eng, &mut disk);
        assert_eq!(csw[12], CSW_STATUS_FAILED);
    }
}
