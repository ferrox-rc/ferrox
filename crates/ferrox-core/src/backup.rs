//! Portable model and radio backup/transfer codec (`.fxm` / `.fxr`).
//!
//! Uses a board-independent framing header with canonical CRC-16/CCITT-FALSE
//! (`0x1021`, init `0xFFFF`) so backups exported from any Ferrox transmitter
//! (e.g., FlySky FS-i6X using ARC EEPROM CRC) import cleanly onto any other
//! transmitter (e.g., RadioMaster Pocket, TX12, Zorro, QX7, FS-i6S) with
//! automatic target-board RF protocol resolution and parameter sanitization.
//!
//! Binary layout:
//! - `[0..4]` magic: `b"FXM3"` (`ModelConfig`, 760 B) or `b"FXR3"` (`RadioConfig`, 160 B)
//! - `[4..6]` payload length (`u16` little-endian)
//! - `[6..8]` canonical CRC-16/CCITT-FALSE over payload (`u16` little-endian)
//! - `[8..8+len]` raw `#[repr(C)]` `SCHEMA_VERSION = 3` payload

use core::sync::atomic::{AtomicBool, Ordering};

use crate::board::{ActiveBoard, BoardProfile};
use crate::storage::{
    self, crc16_ccitt_false, ModelConfig, RadioConfig, RadioStorage, NUM_MODELS,
};

pub const MODEL_MAGIC: [u8; 4] = *b"FXM3";
pub const RADIO_MAGIC: [u8; 4] = *b"FXR3";
pub const BACKUP_HEADER_SIZE: usize = 8;

pub const MODEL_PAYLOAD_SIZE: usize = core::mem::size_of::<ModelConfig>();
pub const MODEL_BACKUP_SIZE: usize = BACKUP_HEADER_SIZE + MODEL_PAYLOAD_SIZE;

pub const RADIO_PAYLOAD_SIZE: usize = core::mem::size_of::<RadioConfig>();
pub const RADIO_BACKUP_SIZE: usize = BACKUP_HEADER_SIZE + RADIO_PAYLOAD_SIZE;

const _: () = assert!(MODEL_PAYLOAD_SIZE == 760);
const _: () = assert!(MODEL_BACKUP_SIZE == 768);
const _: () = assert!(RADIO_PAYLOAD_SIZE == 160);
const _: () = assert!(RADIO_BACKUP_SIZE == 168);

static IS_ARMED: AtomicBool = AtomicBool::new(false);
static ACTIVE_MODEL_RELOADED: AtomicBool = AtomicBool::new(false);
static RADIO_RELOADED: AtomicBool = AtomicBool::new(false);

/// Shared static transfer staging buffer (768 B in BSS) to keep stack usage minimal on STM32F0.
static mut STAGING_BUF: [u8; MODEL_BACKUP_SIZE] = [0u8; MODEL_BACKUP_SIZE];

/// Obtain mutable access to the shared 768-byte backup staging buffer.
///
/// # Safety
/// Must only be called from the single-threaded main loop (USB CLI `update` or Menu UI),
/// never re-entrantly or from an interrupt handler.
#[inline]
#[allow(static_mut_refs)]
pub unsafe fn staging_buf() -> &'static mut [u8; MODEL_BACKUP_SIZE] {
    &mut STAGING_BUF
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BackupError {
    InvalidSlot,
    EmptySlot,
    BadMagic,
    BadLength,
    CrcMismatch,
    Armed,
    StorageFailed,
    SdUnavailable,
    SdError,
}

impl BackupError {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidSlot => "BAD_SLOT",
            Self::EmptySlot => "EMPTY_SLOT",
            Self::BadMagic => "BAD_MAGIC",
            Self::BadLength => "BAD_LEN",
            Self::CrcMismatch => "BAD_CRC",
            Self::Armed => "ARMED",
            Self::StorageFailed => "EEPROM_ERR",
            Self::SdUnavailable => "NO_SD",
            Self::SdError => "SD_ERR",
        }
    }
}

#[inline]
pub fn set_armed(armed: bool) {
    IS_ARMED.store(armed, Ordering::Relaxed);
}

#[inline]
pub fn is_armed() -> bool {
    IS_ARMED.load(Ordering::Relaxed)
}

#[inline]
pub fn mark_active_model_reloaded() {
    ACTIVE_MODEL_RELOADED.store(true, Ordering::Relaxed);
}

#[inline]
pub fn take_active_model_reloaded() -> bool {
    if ACTIVE_MODEL_RELOADED.load(Ordering::Relaxed) {
        ACTIVE_MODEL_RELOADED.store(false, Ordering::Relaxed);
        true
    } else {
        false
    }
}

#[inline]
pub fn mark_radio_reloaded() {
    RADIO_RELOADED.store(true, Ordering::Relaxed);
}

#[inline]
pub fn take_radio_reloaded() -> bool {
    if RADIO_RELOADED.load(Ordering::Relaxed) {
        RADIO_RELOADED.store(false, Ordering::Relaxed);
        true
    } else {
        false
    }
}

#[inline(never)]
fn encode_frame(magic: [u8; 4], payload: &[u8], out: &mut [u8]) -> u16 {
    let crc = crc16_ccitt_false(payload);
    out[0..4].copy_from_slice(&magic);
    out[4..6].copy_from_slice(&(payload.len() as u16).to_le_bytes());
    out[6..8].copy_from_slice(&crc.to_le_bytes());
    out[BACKUP_HEADER_SIZE..BACKUP_HEADER_SIZE + payload.len()].copy_from_slice(payload);
    crc
}

#[inline(never)]
fn validate_frame(
    magic: [u8; 4],
    expected_payload_len: usize,
    data: &[u8],
) -> Result<(&[u8], u16), BackupError> {
    if data.len() != BACKUP_HEADER_SIZE + expected_payload_len {
        return Err(BackupError::BadLength);
    }
    if data[0..4] != magic {
        return Err(BackupError::BadMagic);
    }
    let declared_len = u16::from_le_bytes([data[4], data[5]]) as usize;
    if declared_len != expected_payload_len {
        return Err(BackupError::BadLength);
    }
    let expected_crc = u16::from_le_bytes([data[6], data[7]]);
    let payload = &data[BACKUP_HEADER_SIZE..BACKUP_HEADER_SIZE + expected_payload_len];
    if crc16_ccitt_false(payload) != expected_crc {
        return Err(BackupError::CrcMismatch);
    }
    Ok((payload, expected_crc))
}

/// Encode a `ModelConfig` into a portable 768-byte `FXM3` frame. Returns canonical CRC-16.
pub fn encode_model(model: &ModelConfig, out: &mut [u8; MODEL_BACKUP_SIZE]) -> u16 {
    let payload = unsafe {
        core::slice::from_raw_parts(model as *const ModelConfig as *const u8, MODEL_PAYLOAD_SIZE)
    };
    encode_frame(MODEL_MAGIC, payload, out)
}

/// Decode and validate a portable 768-byte `FXM3` frame into a `ModelConfig` and canonical CRC-16.
pub fn decode_model(data: &[u8]) -> Result<(ModelConfig, u16), BackupError> {
    let (payload, crc) = validate_frame(MODEL_MAGIC, MODEL_PAYLOAD_SIZE, data)?;
    let mut uninit = core::mem::MaybeUninit::<ModelConfig>::uninit();
    unsafe {
        core::ptr::copy_nonoverlapping(
            payload.as_ptr(),
            uninit.as_mut_ptr() as *mut u8,
            MODEL_PAYLOAD_SIZE,
        );
        Ok((uninit.assume_init(), crc))
    }
}

/// Encode a `RadioConfig` into a portable 168-byte `FXR3` frame. Returns canonical CRC-16.
pub fn encode_radio(radio: &RadioConfig, out: &mut [u8; RADIO_BACKUP_SIZE]) -> u16 {
    let payload = unsafe {
        core::slice::from_raw_parts(radio as *const RadioConfig as *const u8, RADIO_PAYLOAD_SIZE)
    };
    encode_frame(RADIO_MAGIC, payload, out)
}

/// Decode and validate a portable 168-byte `FXR3` frame into a `RadioConfig` and canonical CRC-16.
pub fn decode_radio(data: &[u8]) -> Result<(RadioConfig, u16), BackupError> {
    let (payload, crc) = validate_frame(RADIO_MAGIC, RADIO_PAYLOAD_SIZE, data)?;
    let mut uninit = core::mem::MaybeUninit::<RadioConfig>::uninit();
    unsafe {
        core::ptr::copy_nonoverlapping(
            payload.as_ptr(),
            uninit.as_mut_ptr() as *mut u8,
            RADIO_PAYLOAD_SIZE,
        );
        Ok((uninit.assume_init(), crc))
    }
}

/// Adapt an imported `ModelConfig` to the current target board and slot index.
pub fn sanitize_imported_model(model: &mut ModelConfig, slot_idx: usize) {
    model.rf_protocol = ActiveBoard::resolve_protocol(model.rf_protocol) as u8;
    RadioStorage::sanitize_model(model, slot_idx);
}

/// Apply an imported `RadioConfig` into `dst`, optionally preserving physical hardware calibration
/// and the active USB mode so cross-radio imports never break gimbals or drop the USB link.
pub fn apply_imported_radio(
    dst: &mut RadioStorage,
    incoming: &RadioConfig,
    preserve_calib: bool,
) {
    let saved_sticks = dst.radio.sticks;
    let saved_pots = dst.radio.aux_pots;
    let saved_gimbal = dst.radio.gimbal_type;
    let saved_stick_inv = dst.radio.stick_invert_mask;
    let saved_aux_inv = dst.radio.aux_invert_mask;
    let saved_usb_mode = dst.radio.usb_mode;

    dst.radio = *incoming;
    if preserve_calib {
        dst.radio.sticks = saved_sticks;
        dst.radio.aux_pots = saved_pots;
        dst.radio.gimbal_type = saved_gimbal;
        dst.radio.stick_invert_mask = saved_stick_inv;
        dst.radio.aux_invert_mask = saved_aux_inv;
        dst.radio.usb_mode = saved_usb_mode;
    }
    dst.sanitize();
}

/// Export model slot `slot_idx` (`0..NUM_MODELS`) into `out` as a portable 768-byte `FXM3` frame.
#[inline(never)]
pub fn export_model_slot(
    slot_idx: usize,
    out: &mut [u8; MODEL_BACKUP_SIZE],
) -> Result<u16, BackupError> {
    if slot_idx >= NUM_MODELS {
        return Err(BackupError::InvalidSlot);
    }
    let storage = storage::get_storage();
    if slot_idx == (storage.radio.active_model as usize) {
        return Ok(encode_model(&storage.active_model, out));
    }
    let addr = storage::model_slot_addr(slot_idx).ok_or(BackupError::InvalidSlot)?;
    let mut tmp = ModelConfig::default_for_index(slot_idx);
    match storage::load_model_slot(addr, &mut tmp) {
        Ok(()) => Ok(encode_model(&tmp, out)),
        Err(storage::StorageError::EmptySlot) => Err(BackupError::EmptySlot),
        Err(_) => Err(BackupError::StorageFailed),
    }
}

/// Validate, sanitize, and import a portable 768-byte `FXM3` frame into `slot_idx` (`0..NUM_MODELS`).
#[inline(never)]
pub fn import_model_slot(slot_idx: usize, data: &[u8]) -> Result<([u8; 10], u16), BackupError> {
    if is_armed() {
        return Err(BackupError::Armed);
    }
    if slot_idx >= NUM_MODELS {
        return Err(BackupError::InvalidSlot);
    }
    let (mut model, crc) = decode_model(data)?;
    sanitize_imported_model(&mut model, slot_idx);
    if !storage::save_model_to_slot(slot_idx, &model) {
        return Err(BackupError::StorageFailed);
    }
    let storage = storage::get_storage();
    if slot_idx == (storage.radio.active_model as usize) {
        storage.active_model = model;
        mark_active_model_reloaded();
    }
    Ok((model.name, crc))
}

/// Export the active `RadioConfig` into `out` as a portable 168-byte `FXR3` frame.
#[inline(never)]
pub fn export_radio_config(out: &mut [u8; RADIO_BACKUP_SIZE]) -> u16 {
    let storage = storage::get_storage();
    encode_radio(&storage.radio, out)
}

/// Validate, sanitize, and import a portable 168-byte `FXR3` frame into radio EEPROM (Slot A & B).
#[inline(never)]
pub fn import_radio_config(data: &[u8], preserve_calib: bool) -> Result<u16, BackupError> {
    if is_armed() {
        return Err(BackupError::Armed);
    }
    let (incoming, crc) = decode_radio(data)?;
    let storage = storage::get_storage();
    apply_imported_radio(storage, &incoming, preserve_calib);
    if !storage::save_radio_config(storage) {
        return Err(BackupError::StorageFailed);
    }
    mark_radio_reloaded();
    Ok(crc)
}

/// Format a standard 8.3 model backup filename (`M01.FXM`..`M20.FXM`) for `slot_idx` (`0..NUM_MODELS`).
pub fn format_model_filename(slot_idx: usize) -> [u8; 7] {
    let num = (slot_idx.min(NUM_MODELS - 1) as u8) + 1;
    [
        b'M',
        b'0' + (num / 10),
        b'0' + (num % 10),
        b'.',
        b'F',
        b'X',
        b'M',
    ]
}

#[cfg(any(feature = "sd-logging", test))]
mod sd_io {
    use super::*;
    use crate::fat::{BlockDevice, BlockDeviceWrite, DirEntry, FatVolume, ListedFile};

    pub const MODELS_DIR: &str = "MODELS";
    pub const MODELS_PATH: &str = "/MODELS";
    pub const RADIO_FILENAME: &str = "RADIO.FXR";
    pub const RADIO_PATH: &str = "/MODELS/RADIO.FXR";

    struct StorageSdDev;

    impl BlockDevice for StorageSdDev {
        fn read_sector(&mut self, lba: u32, buf: &mut [u8; 512]) -> Result<(), ()> {
            storage::read_raw_sd_sector(lba, buf)
        }
    }

    impl BlockDeviceWrite for StorageSdDev {
        fn write_sector(&mut self, lba: u32, buf: &[u8; 512]) -> Result<(), ()> {
            storage::write_raw_sd_sector(lba, buf)
        }
    }

    fn mount_sd() -> Result<(StorageSdDev, FatVolume), BackupError> {
        if !storage::init_sd_readonly() {
            return Err(BackupError::SdUnavailable);
        }
        let mut dev = StorageSdDev;
        let vol = FatVolume::mount(&mut dev).map_err(|_| BackupError::SdError)?;
        Ok((dev, vol))
    }

    /// Export model slot `slot_idx` to `/MODELS/M01.FXM`..`M20.FXM` on microSD.
    #[inline(never)]
    pub fn export_model_to_sd(slot_idx: usize) -> Result<u16, BackupError> {
        let staging = unsafe { staging_buf() };
        let crc = export_model_slot(slot_idx, staging)?;
        let (mut dev, mut vol) = mount_sd()?;
        let dir = vol
            .ensure_root_dir(&mut dev, MODELS_DIR)
            .map_err(|_| BackupError::SdError)?;
        let fname = format_model_filename(slot_idx);
        let fname_str = core::str::from_utf8(&fname).map_err(|_| BackupError::SdError)?;
        vol.write_file_in_dir(&mut dev, dir.first_cluster, fname_str, staging)
            .map_err(|_| BackupError::SdError)?;
        Ok(crc)
    }

    /// List `.FXM` backup files in `/MODELS/` on microSD.
    #[inline(never)]
    pub fn list_sd_model_files(out: &mut [ListedFile]) -> Result<usize, BackupError> {
        let (mut dev, mut vol) = mount_sd()?;
        match vol.list_files_in_dir(&mut dev, MODELS_PATH, ".fxm", out) {
            Ok(n) => Ok(n),
            Err(crate::fat::FatError::NotFound) => Ok(0),
            Err(_) => Err(BackupError::SdError),
        }
    }

    /// Import a `.FXM` file entry from microSD into `slot_idx` (`0..NUM_MODELS`).
    #[inline(never)]
    pub fn import_model_from_sd_entry(
        slot_idx: usize,
        entry: DirEntry,
    ) -> Result<([u8; 10], u16), BackupError> {
        if is_armed() {
            return Err(BackupError::Armed);
        }
        let (mut dev, mut vol) = mount_sd()?;
        let staging = unsafe { staging_buf() };
        vol.read_file_exact(&mut dev, entry, staging)
            .map_err(|_| BackupError::BadLength)?;
        import_model_slot(slot_idx, staging)
    }

    /// Export `RadioConfig` to `/MODELS/RADIO.FXR` on microSD.
    #[inline(never)]
    pub fn export_radio_to_sd() -> Result<u16, BackupError> {
        let mut buf = [0u8; RADIO_BACKUP_SIZE];
        let crc = export_radio_config(&mut buf);
        let (mut dev, mut vol) = mount_sd()?;
        let dir = vol
            .ensure_root_dir(&mut dev, MODELS_DIR)
            .map_err(|_| BackupError::SdError)?;
        vol.write_file_in_dir(&mut dev, dir.first_cluster, RADIO_FILENAME, &buf)
            .map_err(|_| BackupError::SdError)?;
        Ok(crc)
    }

    /// Import `RadioConfig` from `/MODELS/RADIO.FXR` on microSD (preserving local calibration).
    #[inline(never)]
    pub fn import_radio_from_sd(preserve_calib: bool) -> Result<u16, BackupError> {
        if is_armed() {
            return Err(BackupError::Armed);
        }
        let (mut dev, mut vol) = mount_sd()?;
        let entry = vol
            .find_path(&mut dev, RADIO_PATH)
            .map_err(|_| BackupError::EmptySlot)?;
        let mut buf = [0u8; RADIO_BACKUP_SIZE];
        vol.read_file_exact(&mut dev, entry, &mut buf)
            .map_err(|_| BackupError::BadLength)?;
        import_radio_config(&buf, preserve_calib)
    }
}

#[cfg(any(feature = "sd-logging", test))]
pub use sd_io::{
    export_model_to_sd, export_radio_to_sd, import_model_from_sd_entry, import_radio_from_sd,
    list_sd_model_files,
};

#[cfg(test)]
pub(crate) static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_model_backup_roundtrip_and_crc_validation() {
        let mut model = ModelConfig::default_for_index(3);
        model.name = *b"WING 1200 ";
        model.rx_id = 0x1234_5678;
        model.failsafe_thr = 1050;
        model.trims = [12, -8, 0, 5];

        let mut buf = [0u8; MODEL_BACKUP_SIZE];
        let crc = encode_model(&model, &mut buf);
        assert_eq!(&buf[0..4], &MODEL_MAGIC);
        assert_eq!(u16::from_le_bytes([buf[4], buf[5]]), 760);
        assert_eq!(u16::from_le_bytes([buf[6], buf[7]]), crc);

        let (decoded, dec_crc) = decode_model(&buf).expect("valid FXM3 frame");
        assert_eq!(dec_crc, crc);
        assert_eq!(decoded.name, model.name);
        assert_eq!(decoded.rx_id, model.rx_id);
        assert_eq!(decoded.failsafe_thr, model.failsafe_thr);
        assert_eq!(decoded.trims, model.trims);

        // Corrupt a single payload bit -> CrcMismatch
        buf[BACKUP_HEADER_SIZE + 42] ^= 0x01;
        assert_eq!(decode_model(&buf), Err(BackupError::CrcMismatch));

        // Bad magic
        buf[0] = b'X';
        assert_eq!(decode_model(&buf), Err(BackupError::BadMagic));

        // Bad length
        assert_eq!(decode_model(&buf[..100]), Err(BackupError::BadLength));
    }

    #[test]
    fn test_radio_backup_roundtrip_and_preserve_calib() {
        let mut src = RadioConfig::default_factory();
        src.sticks[0].min = 111;
        src.sticks[0].center = 2000;
        src.sticks[0].max = 3999;
        src.stick_mode = 2;
        src.lcd_contrast = 44;
        src.usb_mode = 1;
        src.unit_system = 1;

        let mut buf = [0u8; RADIO_BACKUP_SIZE];
        let crc = encode_radio(&src, &mut buf);
        let (decoded, dec_crc) = decode_radio(&buf).expect("valid FXR3 frame");
        assert_eq!(dec_crc, crc);
        assert_eq!(decoded.lcd_contrast, 44);

        let mut dst = RadioStorage::empty();
        dst.init_default();
        dst.radio.sticks[0].min = 250;
        dst.radio.sticks[0].center = 2048;
        dst.radio.sticks[0].max = 3850;
        dst.radio.usb_mode = 2; // Serial active
        dst.radio.stick_invert_mask = 0x05;

        // Safe cross-radio restore preserves local calibration and USB mode
        apply_imported_radio(&mut dst, &decoded, true);
        assert_eq!(dst.radio.sticks[0].min, 250);
        assert_eq!(dst.radio.sticks[0].max, 3850);
        assert_eq!(dst.radio.usb_mode, 2);
        assert_eq!(dst.radio.stick_invert_mask, 0x05);
        assert_eq!(dst.radio.stick_mode, 2);
        assert_eq!(dst.radio.lcd_contrast, 44);
        assert_eq!(dst.radio.unit_system, 1);

        // Raw restore overwrites calibration too
        apply_imported_radio(&mut dst, &decoded, false);
        assert_eq!(dst.radio.sticks[0].min, 111);
        assert_eq!(dst.radio.sticks[0].max, 3999);
        assert_eq!(dst.radio.usb_mode, 1);
    }

    #[test]
    fn test_cross_board_model_sanitization_and_armed_guard() {
        let _guard = TEST_LOCK.lock().unwrap();
        let mut model = ModelConfig::default_for_index(0);
        model.rf_protocol = 99; // Invalid/unsupported protocol ID
        model.failsafe_thr = 5000; // Out of range
        model.name = [0u8; 10]; // Blank name

        sanitize_imported_model(&mut model, 4);
        assert_eq!(
            model.rf_protocol,
            ActiveBoard::resolve_protocol(99) as u8
        );
        assert_eq!(model.failsafe_thr, 1000);
        assert_eq!(&model.name, b"MODEL 05  ");

        // Armed guard rejects imports
        let mut buf = [0u8; MODEL_BACKUP_SIZE];
        let _ = encode_model(&model, &mut buf);
        set_armed(true);
        assert_eq!(import_model_slot(0, &buf), Err(BackupError::Armed));
        set_armed(false);

        let (name, _crc) = import_model_slot(0, &buf).expect("import while disarmed");
        assert_eq!(&name, b"MODEL 05  ");
        assert!(take_active_model_reloaded());
        assert!(!take_active_model_reloaded());
    }

    #[test]
    fn test_format_model_filename() {
        assert_eq!(&format_model_filename(0), b"M01.FXM");
        assert_eq!(&format_model_filename(9), b"M10.FXM");
        assert_eq!(&format_model_filename(19), b"M20.FXM");
    }
}
