//! On-radio SD-card Multi-Protocol Module (MPM / CC2500 / 4-in-1) STK500v1 flasher.
//!
//! Matches EdgeTX `multi_firmware_update.cpp` (`57600 8N1` STK500v1 over `USART1` for
//! internal MPMs, or external bay `USART2` S.Port / `USART6` full-duplex) so pilots
//! can update internal and external Multi-Modules directly from `/FIRMWARE/*.bin` on
//! the microSD card without any PC software or USB drivers.

use crate::fat::{BlockDevice, DirEntry, FatError, FatVolume, FileCursor, ListedFile};
use crate::hal::SerialFraming;

const STK_OK: u8 = 0x10;
const STK_INSYNC: u8 = 0x14;
const CRC_EOP: u8 = 0x20;
const STK_GET_SYNC: u8 = 0x30;
const STK_LEAVE_PROGMODE: u8 = 0x51;
const STK_LOAD_ADDRESS: u8 = 0x55;
const STK_PROG_PAGE: u8 = 0x64;
const STK_READ_SIGN: u8 = 0x75;

/// Maximum firmware file size accepted (256 KiB; STM32F103 MPM images are <= 128 KiB).
pub const MAX_FIRMWARE_BYTES: u32 = 256 * 1024;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FlashTarget {
    /// Internal Multi-Module (`USART1` PB6/PB7, `57600 8N1`, `INT_RF_PWR`).
    InternalMulti = 0,
    /// External Bay Pin 5 S.Port (`USART2` PD5/PD6 + PD4 dir, `57600 8N1`, `EXT_RF_PWR`).
    ExternalSport = 1,
    /// External Bay Pin 1/2 Full-Duplex (`USART6` PC6/PC7, `57600 8N1`, `EXT_RF_PWR`).
    ExternalFull = 2,
}

impl FlashTarget {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InternalMulti => "INT MULTI",
            Self::ExternalSport => "EXT S.PORT",
            Self::ExternalFull => "EXT FULL",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::InternalMulti => Self::ExternalSport,
            Self::ExternalSport => Self::ExternalFull,
            Self::ExternalFull => Self::InternalMulti,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::InternalMulti => Self::ExternalFull,
            Self::ExternalSport => Self::InternalMulti,
            Self::ExternalFull => Self::ExternalSport,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FlashError {
    SdMountFailed,
    FileReadError,
    InvalidFileSize,
    NoSync,
    BadSignature,
    AddressFailed,
    WriteFailed,
}

impl FlashError {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SdMountFailed => "SD MOUNT ERR",
            Self::FileReadError => "SD READ ERR",
            Self::InvalidFileSize => "BAD FILE SIZE",
            Self::NoSync => "NO MODULE SYNC",
            Self::BadSignature => "BAD SIGNATURE",
            Self::AddressFailed => "ADDR LOAD ERR",
            Self::WriteFailed => "PAGE WRITE ERR",
        }
    }
}

/// Detected bootloader chip family from `STK_READ_SIGN`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MultiChipKind {
    Stm32,
    Avr,
}

impl MultiChipKind {
    pub const fn page_size(self) -> usize {
        match self {
            Self::Stm32 => 256,
            Self::Avr => 128,
        }
    }

    pub const fn start_word_offset(self) -> u32 {
        match self {
            Self::Stm32 => 0x1000,
            Self::Avr => 0x0000,
        }
    }
}

/// Abstract serial transport for STK500v1 so the flasher can be unit-tested on host.
pub trait StkTransport {
    fn write_bytes(&mut self, data: &[u8]);
    fn read_byte_timeout(&mut self, timeout_ms: u32) -> Option<u8>;
    fn clear_rx(&mut self);
    fn delay_ms(&mut self, ms: u32);
    fn now_ms(&self) -> u32;
    fn feed_watchdog(&mut self);
}

/// Hardware UART + SysTick + IWDG transport for on-radio flashing.
pub struct HardwareStkTransport;

impl HardwareStkTransport {
    pub fn begin_session(target: FlashTarget) {
        let external = !matches!(target, FlashTarget::InternalMulti);
        let sport = matches!(target, FlashTarget::ExternalSport);

        // 0. Silence all RF engines so background hooks (e.g. mpm::pump_if_due during SD reads)
        // cannot inject RC frames into the 57600 8N1 STK500v1 bootloader stream.
        crate::rf::set_silenced(true);
        crate::rf::mpm::set_enabled(false);
        crate::crsf::set_enabled(false, 0, false);
        #[cfg(feature = "rf-dsm")]
        crate::dsm::set_enabled(false);

        // 1. Clean power-off for 100 ms with BOOTCMD low (normal Multi-Module STK500 boot)
        crate::uart::configure_passthrough(false, external, sport, 57_600, SerialFraming::Format8N1);
        crate::uart::set_internal_boot_pin(false);
        crate::uart::set_port_route(u8::from(external));
        crate::uart::set_module_power(false);
        delay_feeding_watchdog(100);

        // 2. Enable 57600 8N1 UART and power on target module
        crate::uart::configure_passthrough(true, external, sport, 57_600, SerialFraming::Format8N1);
        crate::uart::set_module_power(true);
        // EdgeTX waits 500 ms after power-on for the Multi-Module bootloader to initialize
        delay_feeding_watchdog(500);
    }

    pub fn end_session(target: FlashTarget) {
        let external = !matches!(target, FlashTarget::InternalMulti);
        let sport = matches!(target, FlashTarget::ExternalSport);
        crate::uart::configure_passthrough(false, external, sport, 57_600, SerialFraming::Format8N1);
        crate::uart::set_module_power(false);
        crate::uart::set_internal_boot_pin(false);
        crate::uart::invalidate_route_cache();
        crate::rf::set_silenced(false);
    }
}

fn delay_feeding_watchdog(ms: u32) {
    let start = crate::time::millis();
    while crate::time::millis().wrapping_sub(start) < ms {
        crate::watchdog::feed();
    }
}

impl StkTransport for HardwareStkTransport {
    fn write_bytes(&mut self, data: &[u8]) {
        // Chunk writes so both F4 (polled) and F0 (64B DMA) stay within buffer bounds
        for chunk in data.chunks(64) {
            crate::uart::write_bytes(chunk);
            crate::watchdog::feed();
        }
    }

    fn read_byte_timeout(&mut self, timeout_ms: u32) -> Option<u8> {
        let start = crate::time::millis();
        loop {
            if let Some(b) = crate::uart::read_byte() {
                return Some(b);
            }
            crate::watchdog::feed();
            if crate::time::millis().wrapping_sub(start) >= timeout_ms {
                return None;
            }
        }
    }

    fn clear_rx(&mut self) {
        for _ in 0..512 {
            if crate::uart::read_byte().is_none() {
                break;
            }
        }
    }

    fn delay_ms(&mut self, ms: u32) {
        delay_feeding_watchdog(ms);
    }

    fn now_ms(&self) -> u32 {
        crate::time::millis()
    }

    fn feed_watchdog(&mut self) {
        crate::watchdog::feed();
    }
}

fn wait_for_sync<T: StkTransport>(tr: &mut T) -> Result<(), FlashError> {
    tr.clear_rx();
    let start = tr.now_ms();
    loop {
        tr.write_bytes(&[STK_GET_SYNC, CRC_EOP]);
        if let Some(b) = tr.read_byte_timeout(100) {
            if b == STK_INSYNC {
                if tr.read_byte_timeout(100) == Some(STK_OK) {
                    tr.delay_ms(1);
                    return Ok(());
                }
                return Err(FlashError::NoSync);
            }
        }
        tr.feed_watchdog();
        if tr.now_ms().wrapping_sub(start) >= 5_000 {
            return Err(FlashError::NoSync);
        }
    }
}

fn read_signature<T: StkTransport>(tr: &mut T) -> Result<MultiChipKind, FlashError> {
    tr.clear_rx();
    tr.write_bytes(&[STK_READ_SIGN, CRC_EOP]);
    if tr.read_byte_timeout(100) != Some(STK_INSYNC) {
        return Err(FlashError::NoSync);
    }
    let mut sig = [0u8; 4];
    for slot in &mut sig {
        *slot = tr
            .read_byte_timeout(100)
            .ok_or(FlashError::BadSignature)?;
    }
    if sig[0] != 0x1E || sig[3] != STK_OK {
        return Err(FlashError::BadSignature);
    }
    if sig[1] == 0x55 && sig[2] == 0xAA {
        Ok(MultiChipKind::Stm32)
    } else {
        Ok(MultiChipKind::Avr)
    }
}

fn load_address<T: StkTransport>(tr: &mut T, word_offset: u32) -> Result<(), FlashError> {
    tr.write_bytes(&[
        STK_LOAD_ADDRESS,
        (word_offset & 0xFF) as u8,
        ((word_offset >> 8) & 0xFF) as u8,
        CRC_EOP,
    ]);
    if tr.read_byte_timeout(100) != Some(STK_INSYNC) || tr.read_byte_timeout(100) != Some(STK_OK) {
        return Err(FlashError::AddressFailed);
    }
    tr.delay_ms(1);
    Ok(())
}

fn prog_page<T: StkTransport>(tr: &mut T, page: &[u8]) -> Result<(), FlashError> {
    let size = page.len();
    tr.write_bytes(&[
        STK_PROG_PAGE,
        ((size >> 8) & 0xFF) as u8,
        (size & 0xFF) as u8,
        0x00, // flash memory flag
    ]);
    tr.write_bytes(page);
    tr.write_bytes(&[CRC_EOP]);

    if tr.read_byte_timeout(150) != Some(STK_INSYNC) {
        return Err(FlashError::WriteFailed);
    }

    // Flash page erase/write on STM32 can take up to ~400 ms
    for _ in 0..5 {
        tr.feed_watchdog();
        if let Some(b) = tr.read_byte_timeout(100) {
            if b == STK_OK {
                return Ok(());
            }
            return Err(FlashError::WriteFailed);
        }
    }
    Err(FlashError::WriteFailed)
}

fn leave_prog_mode<T: StkTransport>(tr: &mut T) {
    tr.write_bytes(&[STK_LEAVE_PROGMODE, CRC_EOP]);
    let _ = tr.read_byte_timeout(100);
}

/// Core STK500v1 streaming flasher generic over [`BlockDevice`] and [`StkTransport`].
pub fn flash_from_cursor<D, T, F>(
    vol: &mut FatVolume,
    dev: &mut D,
    entry: DirEntry,
    tr: &mut T,
    mut on_progress: F,
) -> Result<MultiChipKind, FlashError>
where
    D: BlockDevice,
    T: StkTransport,
    F: FnMut(u32, u32),
{
    if entry.size == 0 || entry.size > MAX_FIRMWARE_BYTES {
        return Err(FlashError::InvalidFileSize);
    }

    wait_for_sync(tr)?;
    let chip = match read_signature(tr) {
        Ok(c) => c,
        Err(e) => {
            leave_prog_mode(tr);
            return Err(e);
        }
    };

    let page_size = chip.page_size();
    let mut write_offset = chip.start_word_offset();
    let mut cursor = FileCursor::new(entry);
    let mut sector = [0u8; 512];
    let mut page = [0u8; 256];
    let mut written: u32 = 0;

    let mut result = Ok(chip);

    while cursor.remaining() > 0 {
        let valid = match cursor.read_next_sector(vol, dev, &mut sector) {
            Ok(n) => n,
            Err(_) => {
                result = Err(FlashError::FileReadError);
                break;
            }
        };
        if valid == 0 {
            break;
        }

        let mut pos = 0usize;
        while pos < valid {
            on_progress(written, entry.size);
            tr.feed_watchdog();

            let chunk = (valid - pos).min(page_size);
            page[..page_size].fill(0);
            page[..chunk].copy_from_slice(&sector[pos..pos + chunk]);
            pos += chunk;

            tr.clear_rx();
            if let Err(e) = load_address(tr, write_offset) {
                result = Err(e);
                break;
            }
            if let Err(e) = prog_page(tr, &page[..page_size]) {
                result = Err(e);
                break;
            }

            write_offset = write_offset.wrapping_add((page_size / 2) as u32);
            written = written.saturating_add(chunk as u32).min(entry.size);
        }
        if result.is_err() {
            break;
        }
    }

    if result.is_ok() {
        on_progress(entry.size, entry.size);
    }
    leave_prog_mode(tr);
    result
}

struct SdStorageDevice;

impl BlockDevice for SdStorageDevice {
    fn read_sector(&mut self, lba: u32, buf: &mut [u8; 512]) -> Result<(), ()> {
        crate::watchdog::feed();
        crate::storage::read_raw_sd_sector(lba, buf)
    }
}

/// Scan `/FIRMWARE` (falling back to `/`) on the microSD card for `.bin` firmware files.
pub fn list_firmware_files(out: &mut [ListedFile]) -> Result<usize, FatError> {
    if !crate::storage::init_sd_readonly() {
        return Err(FatError::Io);
    }
    let mut dev = SdStorageDevice;
    let mut vol = FatVolume::mount(&mut dev)?;
    match vol.list_files_in_dir(&mut dev, "/FIRMWARE", ".bin", out) {
        Ok(n) if n > 0 => Ok(n),
        Ok(_) | Err(FatError::NotFound) => vol.list_files_in_dir(&mut dev, "/", ".bin", out),
        Err(e) => Err(e),
    }
}

/// Flash a Multi-Module `.bin` [`DirEntry`] from microSD onto `target` with live progress callback.
pub fn flash_module_from_sd<F>(
    entry: DirEntry,
    target: FlashTarget,
    on_progress: F,
) -> Result<MultiChipKind, FlashError>
where
    F: FnMut(u32, u32),
{
    if !crate::storage::init_sd_readonly() {
        return Err(FlashError::SdMountFailed);
    }
    let mut dev = SdStorageDevice;
    let mut vol = FatVolume::mount(&mut dev).map_err(|_| FlashError::SdMountFailed)?;

    HardwareStkTransport::begin_session(target);
    let mut tr = HardwareStkTransport;
    let res = flash_from_cursor(&mut vol, &mut dev, entry, &mut tr, on_progress);
    HardwareStkTransport::end_session(target);
    res
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::collections::VecDeque;
    use std::vec;
    use std::vec::Vec;

    struct MockStkBootloader {
        rx_queue: VecDeque<u8>,
        tx_buf: Vec<u8>,
        sig: [u8; 3],
        pages_written: Vec<(u32, Vec<u8>)>,
        current_addr: u32,
        left_prog_mode: bool,
        now: u32,
    }

    impl MockStkBootloader {
        fn new_stm32() -> Self {
            Self {
                rx_queue: VecDeque::new(),
                tx_buf: Vec::new(),
                sig: [0x1E, 0x55, 0xAA],
                pages_written: Vec::new(),
                current_addr: 0,
                left_prog_mode: false,
                now: 0,
            }
        }

        fn process_tx(&mut self) {
            loop {
                if self.tx_buf.is_empty() {
                    return;
                }
                match self.tx_buf[0] {
                    STK_GET_SYNC if self.tx_buf.len() >= 2 => {
                        assert_eq!(self.tx_buf[1], CRC_EOP);
                        self.tx_buf.drain(..2);
                        self.rx_queue.push_back(STK_INSYNC);
                        self.rx_queue.push_back(STK_OK);
                    }
                    STK_READ_SIGN if self.tx_buf.len() >= 2 => {
                        assert_eq!(self.tx_buf[1], CRC_EOP);
                        self.tx_buf.drain(..2);
                        self.rx_queue.push_back(STK_INSYNC);
                        self.rx_queue.push_back(self.sig[0]);
                        self.rx_queue.push_back(self.sig[1]);
                        self.rx_queue.push_back(self.sig[2]);
                        self.rx_queue.push_back(STK_OK);
                    }
                    STK_LOAD_ADDRESS if self.tx_buf.len() >= 4 => {
                        assert_eq!(self.tx_buf[3], CRC_EOP);
                        self.current_addr = u16::from_le_bytes([self.tx_buf[1], self.tx_buf[2]]) as u32;
                        self.tx_buf.drain(..4);
                        self.rx_queue.push_back(STK_INSYNC);
                        self.rx_queue.push_back(STK_OK);
                    }
                    STK_PROG_PAGE if self.tx_buf.len() >= 4 => {
                        let sz = u16::from_be_bytes([self.tx_buf[1], self.tx_buf[2]]) as usize;
                        let total = 4 + sz + 1;
                        if self.tx_buf.len() < total {
                            return;
                        }
                        assert_eq!(self.tx_buf[3], 0x00);
                        assert_eq!(self.tx_buf[4 + sz], CRC_EOP);
                        let payload = self.tx_buf[4..4 + sz].to_vec();
                        self.pages_written.push((self.current_addr, payload));
                        self.tx_buf.drain(..total);
                        self.rx_queue.push_back(STK_INSYNC);
                        self.rx_queue.push_back(STK_OK);
                    }
                    STK_LEAVE_PROGMODE if self.tx_buf.len() >= 2 => {
                        assert_eq!(self.tx_buf[1], CRC_EOP);
                        self.tx_buf.drain(..2);
                        self.left_prog_mode = true;
                        self.rx_queue.push_back(STK_INSYNC);
                        self.rx_queue.push_back(STK_OK);
                    }
                    _ => return,
                }
            }
        }
    }

    impl StkTransport for MockStkBootloader {
        fn write_bytes(&mut self, data: &[u8]) {
            self.tx_buf.extend_from_slice(data);
            self.process_tx();
        }
        fn read_byte_timeout(&mut self, _timeout_ms: u32) -> Option<u8> {
            self.rx_queue.pop_front()
        }
        fn clear_rx(&mut self) {
            self.rx_queue.clear();
        }
        fn delay_ms(&mut self, ms: u32) {
            self.now = self.now.wrapping_add(ms);
        }
        fn now_ms(&self) -> u32 {
            self.now
        }
        fn feed_watchdog(&mut self) {}
    }

    struct MemDisk(Vec<[u8; 512]>);
    impl BlockDevice for MemDisk {
        fn read_sector(&mut self, lba: u32, buf: &mut [u8; 512]) -> Result<(), ()> {
            if (lba as usize) < self.0.len() {
                *buf = self.0[lba as usize];
                Ok(())
            } else {
                Err(())
            }
        }
    }

    fn make_fat32_with_bin(file_bytes: &[u8]) -> (MemDisk, DirEntry) {
        // Minimal superfloppy FAT32 image with 1 sector/cluster, root at cluster 2, file at cluster 3..
        let mut sectors = vec![[0u8; 512]; 64];
        let vbr = &mut sectors[0];
        vbr[0] = 0xEB;
        vbr[1] = 0x58;
        vbr[2] = 0x90;
        vbr[11..13].copy_from_slice(&512u16.to_le_bytes());
        vbr[13] = 1; // 1 sector per cluster
        vbr[14..16].copy_from_slice(&1u16.to_le_bytes()); // reserved = 1
        vbr[16] = 1; // 1 FAT
        vbr[21] = 0xF8; // media descriptor
        vbr[32..36].copy_from_slice(&70_000u32.to_le_bytes()); // total sectors (>= 65525 clusters -> FAT32)
        vbr[36..40].copy_from_slice(&1u32.to_le_bytes()); // fat_sz32 = 1
        vbr[44..48].copy_from_slice(&2u32.to_le_bytes()); // root_cluster = 2
        vbr[510] = 0x55;
        vbr[511] = 0xAA;

        // FAT at LBA 1: cluster 2 = EOC, cluster 3 -> 4 -> EOC
        let fat = &mut sectors[1];
        fat[8..12].copy_from_slice(&0x0FFF_FFFFu32.to_le_bytes()); // cl 2 EOC
        fat[12..16].copy_from_slice(&4u32.to_le_bytes()); // cl 3 -> 4
        fat[16..20].copy_from_slice(&0x0FFF_FFFFu32.to_le_bytes()); // cl 4 EOC

        // Data starts at LBA 2 (cl 2 = LBA 2, cl 3 = LBA 3, cl 4 = LBA 4)
        let first_len = file_bytes.len().min(512);
        sectors[3][..first_len].copy_from_slice(&file_bytes[..first_len]);
        if file_bytes.len() > 512 {
            let rem = file_bytes.len() - 512;
            sectors[4][..rem].copy_from_slice(&file_bytes[512..]);
        }

        let entry = DirEntry {
            first_cluster: 3,
            size: file_bytes.len() as u32,
            is_dir: false,
        };
        (MemDisk(sectors), entry)
    }

    #[test]
    fn test_stk500_stm32_multi_flash_end_to_end() {
        // 600-byte firmware image -> 3 STM32 pages (256 + 256 + 88 zero-padded to 256)
        let mut fw = vec![0u8; 600];
        for (i, b) in fw.iter_mut().enumerate() {
            *b = (i & 0xFF) as u8;
        }
        let (mut disk, entry) = make_fat32_with_bin(&fw);
        let mut vol = FatVolume::mount(&mut disk).unwrap();
        let mut mock = MockStkBootloader::new_stm32();
        let mut last_progress = (0u32, 0u32);

        let chip = flash_from_cursor(&mut vol, &mut disk, entry, &mut mock, |done, total| {
            last_progress = (done, total);
        })
        .unwrap();

        assert_eq!(chip, MultiChipKind::Stm32);
        assert!(mock.left_prog_mode);
        assert_eq!(last_progress, (600, 600));
        assert_eq!(mock.pages_written.len(), 3);
        // Word addresses start at 0x1000 and increment by 256/2 = 0x80
        assert_eq!(mock.pages_written[0].0, 0x1000);
        assert_eq!(mock.pages_written[1].0, 0x1080);
        assert_eq!(mock.pages_written[2].0, 0x1100);
        assert_eq!(&mock.pages_written[0].1[..], &fw[0..256]);
        assert_eq!(&mock.pages_written[1].1[..], &fw[256..512]);
        assert_eq!(&mock.pages_written[2].1[..88], &fw[512..600]);
        assert!(mock.pages_written[2].1[88..].iter().all(|&b| b == 0));
    }
}
