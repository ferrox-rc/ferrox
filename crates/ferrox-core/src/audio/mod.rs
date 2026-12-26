//! Non-blocking WAV/PCM voice audio playback and telemetry speech callouts.
//!
//! Reads EdgeTX-compatible `/SOUNDS/en/` WAV files from microSD via [`crate::fat`]
//! and streams 12-bit unsigned PCM samples to [`crate::hal::AudioOutput`] from the
//! background idle loop without blocking the 4 ms RF flight loop.

pub mod wav;

use crate::fat::{BlockDevice, FatVolume, FileCursor};
use crate::hal::AudioOutput;
use wav::{decode_pcm_to_dac12, parse_wav_header, WavFormat};

static mut AUDIO_OUTPUT: Option<&'static mut dyn AudioOutput> = None;

/// Register the target MCU's PCM/DAC audio driver.
pub fn register_audio_output(driver: &'static mut dyn AudioOutput) {
    unsafe {
        AUDIO_OUTPUT = Some(driver);
    }
}

/// Returns `true` if a hardware PCM audio driver is registered.
pub fn has_audio_output() -> bool {
    unsafe { AUDIO_OUTPUT.is_some() }
}

/// Spoken unit suffix for numeric telemetry & timer callouts.
///
/// Maps directly to modern EdgeTX 2.x+ named unit files under `/SOUNDS/<lang>/SYSTEM/`
/// (`*0.wav` singular / `*1.wav` plural, e.g., `minute0.wav`, `minute1.wav`, `meter1.wav`,
/// `volt1.wav`) with automatic fallback to legacy OpenTX numeric IDs where unambiguous.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum VoiceUnit {
    Volts,
    Amps,
    MetersPerSec,
    FeetPerSec,
    Kmh,
    Mph,
    Meters,
    Feet,
    Celsius,
    Fahrenheit,
    Percent,
    Mah,
    Watts,
    Milliwatts,
    Decibels,
    Rpm,
    Hours,
    Minutes,
    Seconds,
}

impl VoiceUnit {
    /// Modern EdgeTX `/SOUNDS/<lang>/SYSTEM/` filename (`plural == false` -> `*0.wav`, `true` -> `*1.wav`).
    pub const fn edgetx_filename(self, plural: bool) -> &'static str {
        match (self, plural) {
            (Self::Volts, false) => "volt0.wav",
            (Self::Volts, true) => "volt1.wav",
            (Self::Amps, false) => "amp0.wav",
            (Self::Amps, true) => "amp1.wav",
            (Self::MetersPerSec, false) => "mps0.wav",
            (Self::MetersPerSec, true) => "mps1.wav",
            (Self::FeetPerSec, false) => "fps0.wav",
            (Self::FeetPerSec, true) => "fps1.wav",
            (Self::Kmh, false) => "kph0.wav",
            (Self::Kmh, true) => "kph1.wav",
            (Self::Mph, false) => "mph0.wav",
            (Self::Mph, true) => "mph1.wav",
            (Self::Meters, false) => "meter0.wav",
            (Self::Meters, true) => "meter1.wav",
            (Self::Feet, false) => "foot0.wav",
            (Self::Feet, true) => "foot1.wav",
            (Self::Celsius, false) => "celsius0.wav",
            (Self::Celsius, true) => "celsius1.wav",
            (Self::Fahrenheit, false) => "fahr0.wav",
            (Self::Fahrenheit, true) => "fahr1.wav",
            (Self::Percent, false) => "percent0.wav",
            (Self::Percent, true) => "percent1.wav",
            (Self::Mah, false) => "mamph0.wav",
            (Self::Mah, true) => "mamph1.wav",
            (Self::Watts, false) => "watt0.wav",
            (Self::Watts, true) => "watt1.wav",
            (Self::Milliwatts, false) => "mwatt0.wav",
            (Self::Milliwatts, true) => "mwatt1.wav",
            (Self::Decibels, false) => "db0.wav",
            (Self::Decibels, true) => "db1.wav",
            (Self::Rpm, false) => "rpm0.wav",
            (Self::Rpm, true) => "rpm1.wav",
            (Self::Hours, false) => "hour0.wav",
            (Self::Hours, true) => "hour1.wav",
            (Self::Minutes, false) => "minute0.wav",
            (Self::Minutes, true) => "minute1.wav",
            (Self::Seconds, false) => "second0.wav",
            (Self::Seconds, true) => "second1.wav",
        }
    }

    /// Legacy OpenTX numeric SYSTEM ID fallback (`None` for time units whose legacy IDs
    /// overlap modern EdgeTX `0167..=0176` decimal `"point zero".."point nine"` clips).
    pub const fn legacy_system_id(self, plural: bool) -> Option<u16> {
        let base = match self {
            Self::Volts => 113,
            Self::Amps => 115,
            Self::MetersPerSec => 121,
            Self::FeetPerSec => 123,
            Self::Kmh => 125,
            Self::Mph => 127,
            Self::Meters => 129,
            Self::Feet => 131,
            Self::Celsius => 133,
            Self::Fahrenheit => 135,
            Self::Percent => 137,
            Self::Mah => 139,
            Self::Watts => 141,
            Self::Milliwatts => 143,
            Self::Decibels => 145,
            Self::Rpm => 147,
            Self::Hours | Self::Minutes | Self::Seconds => return None,
        };
        Some(if plural { base + 1 } else { base })
    }
}

/// Telemetry parameter and system event kind for spoken callouts.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum TelemetryCallout {
    Altitude,
    AltitudeFeet,
    Distance,
    Rssi,
    LinkQuality,
    RxBat,
    TxBat,
    Current,
    SpeedKmh,
    SpeedMph,
    TempC,
    TempF,
    TelemetryConnected,
    TelemetryLost,
    TelemetryRestored,
    RssiLow,
    RssiCritical,
    LowBattery,
    Inactivity,
    Armed,
    Disarmed,
    Timer1Elapsed,
    Timer2Elapsed,
    Timer3Elapsed,
}

impl TelemetryCallout {
    /// Primary filename under `/SOUNDS/<lang>/SYSTEM/` or `/SOUNDS/<lang>/`.
    pub const fn filename(self) -> &'static str {
        match self {
            Self::Altitude | Self::AltitudeFeet => "altitude.wav",
            Self::Distance => "distance.wav",
            Self::Rssi => "rssi.wav",
            Self::LinkQuality => "lq.wav",
            Self::RxBat => "rxbat.wav",
            Self::TxBat => "txbat.wav",
            Self::Current => "current.wav",
            Self::SpeedKmh | Self::SpeedMph => "speed.wav",
            Self::TempC | Self::TempF => "temp.wav",
            Self::TelemetryConnected => "telemco.wav",
            Self::TelemetryLost => "telemko.wav",
            Self::TelemetryRestored => "telemok.wav",
            Self::RssiLow => "rssi_org.wav",
            Self::RssiCritical => "rssi_red.wav",
            Self::LowBattery => "lowbatt.wav",
            Self::Inactivity => "inactiv.wav",
            Self::Armed => "armed.wav",
            Self::Disarmed => "disarm.wav",
            Self::Timer1Elapsed => "timovr1.wav",
            Self::Timer2Elapsed => "timovr2.wav",
            Self::Timer3Elapsed => "timovr3.wav",
        }
    }

    /// Optional alternate EdgeTX/legacy filename fallback.
    pub const fn fallback_filename(self) -> Option<&'static str> {
        match self {
            Self::LinkQuality => Some("rssi.wav"),
            Self::TelemetryConnected => Some("telemok.wav"),
            Self::TelemetryLost => Some("telem_lost.wav"),
            Self::RssiLow => Some("siglow.wav"),
            Self::RssiCritical => Some("sigcrt.wav"),
            Self::LowBattery => Some("lowbat.wav"),
            _ => None,
        }
    }

    /// Unit naturally spoken after this callout's numeric reading, if any.
    pub const fn unit(self) -> Option<VoiceUnit> {
        match self {
            Self::Altitude | Self::Distance => Some(VoiceUnit::Meters),
            Self::AltitudeFeet => Some(VoiceUnit::Feet),
            Self::Rssi => Some(VoiceUnit::Decibels),
            Self::LinkQuality => Some(VoiceUnit::Percent),
            Self::RxBat | Self::TxBat => Some(VoiceUnit::Volts),
            Self::Current => Some(VoiceUnit::Amps),
            Self::SpeedKmh => Some(VoiceUnit::Kmh),
            Self::SpeedMph => Some(VoiceUnit::Mph),
            Self::TempC => Some(VoiceUnit::Celsius),
            Self::TempF => Some(VoiceUnit::Fahrenheit),
            Self::TelemetryConnected
            | Self::TelemetryLost
            | Self::TelemetryRestored
            | Self::RssiLow
            | Self::RssiCritical
            | Self::LowBattery
            | Self::Inactivity
            | Self::Armed
            | Self::Disarmed
            | Self::Timer1Elapsed
            | Self::Timer2Elapsed
            | Self::Timer3Elapsed => None,
        }
    }
}

/// Fixed-capacity clip path entry (`no_std`, zero-heap).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum QueuedClip {
    Path { buf: [u8; 40], len: u8 },
    Label(TelemetryCallout),
    Unit { unit: VoiceUnit, plural: bool },
    SystemId(u16),
}

impl QueuedClip {
    fn from_path(path: &str) -> Option<Self> {
        let bytes = path.as_bytes();
        if bytes.is_empty() || bytes.len() > 40 {
            return None;
        }
        let mut buf = [0u8; 40];
        buf[..bytes.len()].copy_from_slice(bytes);
        Some(Self::Path {
            buf,
            len: bytes.len() as u8,
        })
    }
}

const QUEUE_CAP: usize = 24;

/// Non-blocking audio clip queue and WAV sector streamer.
pub struct AudioPlayer {
    queue: [Option<QueuedClip>; QUEUE_CAP],
    q_head: usize,
    q_tail: usize,
    q_count: usize,
    lang: [u8; 2],
    volume: Option<FatVolume>,
    sd_probed: bool,
    sd_available: bool,
    cursor: Option<FileCursor>,
    fmt: Option<WavFormat>,
    sector_buf: [u8; 512],
    sector_pos: usize,
    sector_len: usize,
    pcm_bytes_left: u32,
    carry: [u8; 4],
    carry_len: usize,
}

impl AudioPlayer {
    pub const fn new() -> Self {
        Self {
            queue: [None; QUEUE_CAP],
            q_head: 0,
            q_tail: 0,
            q_count: 0,
            lang: *b"en",
            volume: None,
            sd_probed: false,
            sd_available: false,
            cursor: None,
            fmt: None,
            sector_buf: [0u8; 512],
            sector_pos: 0,
            sector_len: 0,
            pcm_bytes_left: 0,
            carry: [0u8; 4],
            carry_len: 0,
        }
    }

    pub fn set_lang(&mut self, lang: &str) {
        let bytes = lang.as_bytes();
        if bytes.len() >= 2 {
            self.lang = [bytes[0].to_ascii_lowercase(), bytes[1].to_ascii_lowercase()];
        }
    }

    pub fn is_busy(&self) -> bool {
        self.cursor.is_some() || self.q_count > 0
    }

    pub fn clear_queue(&mut self) {
        self.q_head = 0;
        self.q_tail = 0;
        self.q_count = 0;
    }

    pub fn push_clip(&mut self, path: &str) -> bool {
        let Some(clip) = QueuedClip::from_path(path) else {
            return false;
        };
        self.push_item(clip)
    }

    pub fn push_system_id(&mut self, id: u16) -> bool {
        self.push_item(QueuedClip::SystemId(id))
    }

    fn push_item(&mut self, item: QueuedClip) -> bool {
        if self.q_count >= QUEUE_CAP {
            return false;
        }
        self.queue[self.q_tail] = Some(item);
        self.q_tail = (self.q_tail + 1) % QUEUE_CAP;
        self.q_count += 1;
        true
    }

    fn pop_item(&mut self) -> Option<QueuedClip> {
        if self.q_count == 0 {
            return None;
        }
        let item = self.queue[self.q_head].take();
        self.q_head = (self.q_head + 1) % QUEUE_CAP;
        self.q_count -= 1;
        item
    }

    /// Decompose a signed integer (`-9999..=9999`) into EdgeTX `SYSTEM/XXXX.wav` clips
    /// followed by a singular/plural named EdgeTX unit clip (`*0.wav` / `*1.wav`).
    pub fn speak_number(&mut self, value: i32, unit: Option<VoiceUnit>) {
        let plural = value.unsigned_abs() != 1;
        let mut n = value;
        if n < 0 {
            self.push_system_id(111); // "minus"
            n = n.saturating_abs();
        }
        if n > 9999 {
            n = 9999;
        }
        if n == 0 {
            self.push_system_id(0);
        } else {
            let thousands = (n / 1000) as u16;
            let rem_th = n % 1000;
            if thousands > 0 {
                self.push_system_id(thousands);
                self.push_system_id(109); // "thousand"
            }
            let hundreds = (rem_th / 100) as u16;
            let rem_hu = rem_th % 100;
            if hundreds > 0 {
                // EdgeTX `en`: 0100="one hundred", 0101="two hundred", ..., 0108="nine hundred"
                self.push_system_id(100 + (hundreds - 1));
            }
            if rem_hu > 0 || (thousands == 0 && hundreds == 0) {
                self.push_system_id(rem_hu as u16);
            }
        }
        if let Some(u) = unit {
            self.push_item(QueuedClip::Unit { unit: u, plural });
        }
    }

    /// Speak a 1-decimal fixed-point value (`tenths`, e.g., `126` -> `"twelve point six volts"`).
    /// Uses EdgeTX `SYSTEM/0167.wav..0176.wav` (`"point zero".."point nine"`).
    pub fn speak_fixed_1(&mut self, tenths: i32, unit: Option<VoiceUnit>) {
        let mut mag = tenths;
        if mag < 0 {
            self.push_system_id(111); // "minus"
            mag = mag.saturating_abs();
        }
        let whole = (mag / 10).min(9999);
        let frac = (mag % 10) as u16;
        self.speak_number(whole, None);
        if frac > 0 {
            self.push_system_id(167 + frac); // 0168="point one" .. 0176="point nine"
        }
        if let Some(u) = unit {
            let plural = !(whole == 1 && frac == 0);
            self.push_item(QueuedClip::Unit { unit: u, plural });
        }
    }

    /// Speak a duration in seconds with hours/minutes/seconds units matching EdgeTX `playDuration`
    /// (e.g., `600` -> `"ten minutes"`, `65` -> `"one minute and five seconds"`, `3660` -> `"one hour one minute"`).
    pub fn speak_duration(&mut self, total_secs: u32) {
        if total_secs == 0 {
            self.speak_number(0, Some(VoiceUnit::Seconds));
            return;
        }
        let hours = total_secs / 3600;
        let rem = total_secs % 3600;
        let mins = rem / 60;
        let secs = rem % 60;

        if hours > 0 {
            self.speak_number(hours as i32, Some(VoiceUnit::Hours));
        }
        if mins > 0 {
            self.speak_number(mins as i32, Some(VoiceUnit::Minutes));
        }
        if secs > 0 {
            if hours > 0 || mins > 0 {
                self.push_system_id(110); // "and"
            }
            self.speak_number(secs as i32, Some(VoiceUnit::Seconds));
        }
    }

    /// Queue a telemetry label + integer value + unit sequence.
    pub fn announce_telemetry(&mut self, kind: TelemetryCallout, value: i32) {
        self.push_item(QueuedClip::Label(kind));
        self.speak_number(value, kind.unit());
    }

    /// Queue a telemetry label + 1-decimal value (`tenths`) + unit sequence (e.g., `RxBat` `126` -> `"12.6 volts"`).
    pub fn announce_telemetry_fixed_1(&mut self, kind: TelemetryCallout, tenths: i32) {
        self.push_item(QueuedClip::Label(kind));
        self.speak_fixed_1(tenths, kind.unit());
    }

    /// Advance playback state machine by reading/decoding up to 4 sectors per tick.
    pub fn tick_with<D: BlockDevice>(
        &mut self,
        dev: &mut D,
        out: &mut dyn AudioOutput,
        volume_pct: u8,
        ensure_sd: impl FnOnce() -> bool,
    ) {
        if self.cursor.is_none() {
            if self.q_count == 0 {
                if out.is_playing() {
                    // Let DMA drain naturally before muting and releasing PA4.
                    return;
                }
                out.stop();
                return;
            }
            if !self.sd_probed {
                self.sd_probed = true;
                self.sd_available = ensure_sd();
                if self.sd_available {
                    self.volume = FatVolume::mount(dev).ok();
                }
            }
            if self.volume.is_none() {
                self.clear_queue();
                out.stop();
                return;
            }
            while let Some(item) = self.pop_item() {
                if self.open_clip(dev, out, item) {
                    break;
                }
            }
            if self.cursor.is_none() && self.q_count == 0 && !out.is_playing() {
                out.stop();
                return;
            }
        }

        // Stream at most 1 sector per background tick (~0.5 ms) so we never stall the RF loop.
        let mut sectors_this_tick = 0usize;
        let mut dac_buf = [0u16; 256];
        while self.cursor.is_some() && out.free_space() >= 64 && sectors_this_tick < 1 {
            let Some(fmt) = self.fmt else {
                self.cursor = None;
                break;
            };
            if self.sector_pos >= self.sector_len {
                if self.pcm_bytes_left == 0 {
                    self.cursor = None;
                    self.fmt = None;
                    break;
                }
                let Some(ref mut vol) = self.volume else {
                    self.cursor = None;
                    break;
                };
                let Some(ref mut cursor) = self.cursor else {
                    break;
                };
                match cursor.read_next_sector(vol, dev, &mut self.sector_buf) {
                    Ok(0) | Err(_) => {
                        self.cursor = None;
                        self.fmt = None;
                        break;
                    }
                    Ok(n) => {
                        let valid = n.min(self.pcm_bytes_left as usize);
                        self.sector_pos = 0;
                        self.sector_len = valid;
                        self.pcm_bytes_left = self.pcm_bytes_left.saturating_sub(valid as u32);
                        sectors_this_tick += 1;
                    }
                }
            }

            let bpf = fmt.bytes_per_frame();
            if self.carry_len > 0 && self.sector_pos < self.sector_len {
                let need = bpf.saturating_sub(self.carry_len);
                let avail = self.sector_len - self.sector_pos;
                let take = need.min(avail);
                let start = self.carry_len;
                self.carry[start..start + take]
                    .copy_from_slice(&self.sector_buf[self.sector_pos..self.sector_pos + take]);
                self.carry_len += take;
                self.sector_pos += take;
                if self.carry_len >= bpf {
                    let (written, _) = decode_pcm_to_dac12(
                        &self.carry[..bpf],
                        &fmt,
                        volume_pct,
                        &mut dac_buf[..1],
                    );
                    if written > 0 {
                        let accepted = out.write_samples(&dac_buf[..written]);
                        if accepted == 0 {
                            // Rewind not needed if free_space >= 64, but guard anyway
                            break;
                        }
                    }
                    self.carry_len = 0;
                }
            }

            let free = out.free_space().min(dac_buf.len());
            if free == 0 || self.sector_pos >= self.sector_len {
                continue;
            }
            let avail_bytes = self.sector_len - self.sector_pos;
            if avail_bytes < bpf {
                self.carry[..avail_bytes]
                    .copy_from_slice(&self.sector_buf[self.sector_pos..self.sector_len]);
                self.carry_len = avail_bytes;
                self.sector_pos = self.sector_len;
                continue;
            }
            let (written, consumed) = decode_pcm_to_dac12(
                &self.sector_buf[self.sector_pos..self.sector_len],
                &fmt,
                volume_pct,
                &mut dac_buf[..free],
            );
            if written == 0 {
                break;
            }
            let accepted = out.write_samples(&dac_buf[..written]);
            if accepted == 0 {
                break;
            }
            let bytes_used = if accepted == written {
                consumed
            } else {
                accepted * bpf
            };
            self.sector_pos += bytes_used;
        }
    }

    fn open_clip<D: BlockDevice>(
        &mut self,
        dev: &mut D,
        out: &mut dyn AudioOutput,
        item: QueuedClip,
    ) -> bool {
        let Some(ref mut vol) = self.volume else {
            return false;
        };

        let mut cursor = match item {
            QueuedClip::Path { buf, len } => {
                let Ok(path) = core::str::from_utf8(&buf[..len as usize]) else {
                    return false;
                };
                match vol.open_file(dev, path) {
                    Ok(c) => c,
                    Err(_) => return false,
                }
            }
            QueuedClip::Label(kind) => {
                let mut p = [0u8; 32];
                let sys_path = format_label_path(&mut p, self.lang, true, kind.filename());
                if let Ok(c) = vol.open_file(dev, sys_path) {
                    c
                } else {
                    let mut p2 = [0u8; 32];
                    let root_path = format_label_path(&mut p2, self.lang, false, kind.filename());
                    if let Ok(c) = vol.open_file(dev, root_path) {
                        c
                    } else if let Some(fb) = kind.fallback_filename() {
                        let mut p3 = [0u8; 32];
                        let fb_sys = format_label_path(&mut p3, self.lang, true, fb);
                        if let Ok(c) = vol.open_file(dev, fb_sys) {
                            c
                        } else {
                            let mut p4 = [0u8; 32];
                            let fb_path = format_label_path(&mut p4, self.lang, false, fb);
                            match vol.open_file(dev, fb_path) {
                                Ok(c) => c,
                                Err(_) => return false,
                            }
                        }
                    } else {
                        return false;
                    }
                }
            }
            QueuedClip::Unit { unit, plural } => {
                let name = unit.edgetx_filename(plural);
                let mut p1 = [0u8; 32];
                let sys_path = format_label_path(&mut p1, self.lang, true, name);
                if let Ok(c) = vol.open_file(dev, sys_path) {
                    c
                } else {
                    let mut p2 = [0u8; 32];
                    let root_path = format_label_path(&mut p2, self.lang, false, name);
                    if let Ok(c) = vol.open_file(dev, root_path) {
                        c
                    } else if !plural {
                        // Defensive fallback if pack only ships plural form
                        let alt = unit.edgetx_filename(true);
                        let mut p3 = [0u8; 32];
                        let alt_sys = format_label_path(&mut p3, self.lang, true, alt);
                        if let Ok(c) = vol.open_file(dev, alt_sys) {
                            c
                        } else if let Some(id) = unit.legacy_system_id(plural) {
                            let mut p4 = [0u8; 32];
                            let leg = format_system_path(&mut p4, self.lang, true, id);
                            match vol.open_file(dev, leg) {
                                Ok(c) => c,
                                Err(_) => return false,
                            }
                        } else {
                            return false;
                        }
                    } else if let Some(id) = unit.legacy_system_id(plural) {
                        let mut p3 = [0u8; 32];
                        let leg = format_system_path(&mut p3, self.lang, true, id);
                        match vol.open_file(dev, leg) {
                            Ok(c) => c,
                            Err(_) => return false,
                        }
                    } else {
                        return false;
                    }
                }
            }
            QueuedClip::SystemId(id) => {
                let mut p1 = [0u8; 32];
                let s1 = format_system_path(&mut p1, self.lang, true, id);
                if let Ok(c) = vol.open_file(dev, s1) {
                    c
                } else {
                    let mut p2 = [0u8; 32];
                    let s2 = format_system_path(&mut p2, self.lang, false, id);
                    match vol.open_file(dev, s2) {
                        Ok(c) => c,
                        Err(_) => return false,
                    }
                }
            }
        };

        let Ok(n) = cursor.read_next_sector(vol, dev, &mut self.sector_buf) else {
            return false;
        };
        let Ok(fmt) = parse_wav_header(&self.sector_buf[..n]) else {
            return false;
        };
        if fmt.data_offset > n || !out.start(fmt.sample_rate) {
            return false;
        }

        let first_pcm_bytes = (n - fmt.data_offset).min(fmt.data_size as usize);
        self.cursor = Some(cursor);
        self.fmt = Some(fmt);
        self.sector_pos = fmt.data_offset;
        self.sector_len = fmt.data_offset + first_pcm_bytes;
        self.pcm_bytes_left = fmt.data_size.saturating_sub(first_pcm_bytes as u32);
        self.carry_len = 0;
        true
    }
}

impl Default for AudioPlayer {
    fn default() -> Self {
        Self::new()
    }
}

fn write_lang_prefix(buf: &mut [u8; 32], lang: [u8; 2]) -> usize {
    buf[..8].copy_from_slice(b"/SOUNDS/");
    buf[8] = lang[0];
    buf[9] = lang[1];
    buf[10] = b'/';
    11
}

fn format_label_path<'a>(
    buf: &'a mut [u8; 32],
    lang: [u8; 2],
    with_system_dir: bool,
    filename: &str,
) -> &'a str {
    let mut n = write_lang_prefix(buf, lang);
    if with_system_dir {
        buf[n..n + 7].copy_from_slice(b"SYSTEM/");
        n += 7;
    }
    let fb = filename.as_bytes();
    let take = fb.len().min(buf.len() - n);
    buf[n..n + take].copy_from_slice(&fb[..take]);
    n += take;
    core::str::from_utf8(&buf[..n]).unwrap_or("")
}

fn format_system_path(buf: &mut [u8; 32], lang: [u8; 2], with_system_dir: bool, id: u16) -> &str {
    let mut n = write_lang_prefix(buf, lang);
    if with_system_dir {
        buf[n..n + 7].copy_from_slice(b"SYSTEM/");
        n += 7;
    }
    let d0 = ((id / 1000) % 10) as u8 + b'0';
    let d1 = ((id / 100) % 10) as u8 + b'0';
    let d2 = ((id / 10) % 10) as u8 + b'0';
    let d3 = (id % 10) as u8 + b'0';
    buf[n] = d0;
    buf[n + 1] = d1;
    buf[n + 2] = d2;
    buf[n + 3] = d3;
    n += 4;
    buf[n..n + 4].copy_from_slice(b".wav");
    n += 4;
    core::str::from_utf8(&buf[..n]).unwrap_or("")
}

struct StorageBusBlockDevice;

impl BlockDevice for StorageBusBlockDevice {
    fn read_sector(&mut self, lba: u32, buf: &mut [u8; 512]) -> Result<(), ()> {
        let res = crate::storage::read_raw_sd_sector(lba, buf);
        crate::rf::mpm::pump_if_due(crate::time::millis());
        res
    }
}

static mut PLAYER: AudioPlayer = AudioPlayer::new();

/// Initialize the registered hardware PCM audio driver (if present).
pub fn init() {
    unsafe {
        if let Some(ref mut out) = AUDIO_OUTPUT {
            out.init();
        }
    }
}

/// Set the active EdgeTX voice pack 2-letter language folder (e.g. `"en"`, `"de"`, `"nl"`).
pub fn set_lang(lang: &str) {
    unsafe {
        PLAYER.set_lang(lang);
    }
}

/// Queue a WAV file path (e.g. `"/SOUNDS/en/altitude.wav"`) for playback.
pub fn play_file(path: &str) -> bool {
    if !has_audio_output() {
        return false;
    }
    unsafe { PLAYER.push_clip(path) }
}

/// Speak an integer value with optional EdgeTX unit suffix.
pub fn speak_number(value: i32, unit: Option<VoiceUnit>) {
    if !has_audio_output() {
        return;
    }
    unsafe {
        PLAYER.speak_number(value, unit);
    }
}

/// Speak a 1-decimal fixed-point value (`tenths`, e.g., `126` -> `"12.6 volts"`).
pub fn speak_fixed_1(tenths: i32, unit: Option<VoiceUnit>) {
    if !has_audio_output() {
        return;
    }
    unsafe {
        PLAYER.speak_fixed_1(tenths, unit);
    }
}

/// Speak a timer duration in seconds with hours/minutes/seconds units.
pub fn speak_duration(total_secs: u32) {
    if !has_audio_output() {
        return;
    }
    unsafe {
        PLAYER.speak_duration(total_secs);
    }
}

/// Speak a telemetry callout (label + integer value + unit).
pub fn announce_telemetry(kind: TelemetryCallout, value: i32) {
    if !has_audio_output() {
        return;
    }
    unsafe {
        PLAYER.announce_telemetry(kind, value);
    }
}

/// Speak a telemetry callout with 1-decimal precision (`tenths`, e.g., RX voltage in `0.1V`).
pub fn announce_telemetry_fixed_1(kind: TelemetryCallout, tenths: i32) {
    if !has_audio_output() {
        return;
    }
    unsafe {
        PLAYER.announce_telemetry_fixed_1(kind, tenths);
    }
}

/// Queue an alert voice clip (e.g. TelemetryLost, LowBattery) for immediate playback.
pub fn play_alert(kind: TelemetryCallout) {
    if !has_audio_output() {
        return;
    }
    unsafe {
        PLAYER.push_item(QueuedClip::Label(kind));
    }
}

/// Advance background WAV/PCM streaming (call from idle loop, never from 4 ms RF loop).
pub fn tick(volume_pct: u8) {
    unsafe {
        let Some(ref mut out) = AUDIO_OUTPUT else {
            return;
        };
        let mut dev = StorageBusBlockDevice;
        PLAYER.tick_with(&mut dev, *out, volume_pct, crate::storage::init_sd_readonly);
    }
}

/// Periodic telemetry voice callout scheduler.
pub struct CalloutScheduler {
    last_callout_ms: u32,
}

impl CalloutScheduler {
    pub const fn new() -> Self {
        Self { last_callout_ms: 0 }
    }

    /// Trigger periodic altitude/RSSI/LQ/RxBat callouts when `interval_s > 0` and link is active.
    #[allow(clippy::too_many_arguments)]
    pub fn maybe_announce(
        &mut self,
        now_ms: u32,
        interval_s: u8,
        link_active: bool,
        altitude_m: Option<i16>,
        rssi_dbm: i8,
        lq_pct: u8,
        rx_vbat_mv: u16,
        is_imperial: bool,
    ) {
        if interval_s == 0 || !link_active || !has_audio_output() {
            return;
        }
        let period_ms = (interval_s as u32) * 1000;
        if now_ms.wrapping_sub(self.last_callout_ms) < period_ms {
            return;
        }
        unsafe {
            if PLAYER.is_busy() {
                return;
            }
        }
        self.last_callout_ms = now_ms;
        if let Some(alt) = altitude_m {
            if is_imperial {
                let alt_ft = ((alt as i32) * 328 + if alt >= 0 { 50 } else { -50 }) / 100;
                announce_telemetry(TelemetryCallout::AltitudeFeet, alt_ft);
            } else {
                announce_telemetry(TelemetryCallout::Altitude, alt as i32);
            }
        } else if rx_vbat_mv > 0 {
            let tenths_v = ((rx_vbat_mv as i32) + 50) / 100;
            announce_telemetry_fixed_1(TelemetryCallout::RxBat, tenths_v);
        } else if rssi_dbm < 0 {
            announce_telemetry(TelemetryCallout::Rssi, rssi_dbm as i32);
        } else if lq_pct > 0 {
            announce_telemetry(TelemetryCallout::LinkQuality, lq_pct as i32);
        }
    }
}

impl Default for CalloutScheduler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockAudio {
        started_rate: Option<u32>,
        stopped: bool,
        samples: [u16; 2048],
        count: usize,
    }

    impl MockAudio {
        fn new() -> Self {
            Self {
                started_rate: None,
                stopped: false,
                samples: [0u16; 2048],
                count: 0,
            }
        }
    }

    impl AudioOutput for MockAudio {
        fn init(&mut self) {}
        fn start(&mut self, sample_rate_hz: u32) -> bool {
            self.started_rate = Some(sample_rate_hz);
            self.stopped = false;
            true
        }
        fn stop(&mut self) {
            self.stopped = true;
        }
        fn write_samples(&mut self, samples: &[u16]) -> usize {
            let room = self.samples.len() - self.count;
            let take = room.min(samples.len());
            self.samples[self.count..self.count + take].copy_from_slice(&samples[..take]);
            self.count += take;
            take
        }
        fn free_space(&self) -> usize {
            self.samples.len() - self.count
        }
        fn is_playing(&self) -> bool {
            false
        }
    }

    #[test]
    fn speak_number_decomposes_edgetx_ids() {
        let mut p = AudioPlayer::new();
        p.speak_number(235, Some(VoiceUnit::Meters));
        // 235 -> 0101 (200), 0035 (35), Unit(Meters, plural=true -> meter1.wav)
        assert_eq!(p.pop_item(), Some(QueuedClip::SystemId(101)));
        assert_eq!(p.pop_item(), Some(QueuedClip::SystemId(35)));
        assert_eq!(
            p.pop_item(),
            Some(QueuedClip::Unit {
                unit: VoiceUnit::Meters,
                plural: true
            })
        );
        assert!(p.pop_item().is_none());

        // Singular unit for 1 meter -> meter0.wav
        p.speak_number(1, Some(VoiceUnit::Meters));
        assert_eq!(p.pop_item(), Some(QueuedClip::SystemId(1)));
        assert_eq!(
            p.pop_item(),
            Some(QueuedClip::Unit {
                unit: VoiceUnit::Meters,
                plural: false
            })
        );
        assert!(p.pop_item().is_none());
    }

    #[test]
    fn speak_fixed_1_and_duration_with_edgetx_units() {
        let mut p = AudioPlayer::new();
        // 12.6 volts -> 0012, 0173 ("point six"), volt1.wav
        p.speak_fixed_1(126, Some(VoiceUnit::Volts));
        assert_eq!(p.pop_item(), Some(QueuedClip::SystemId(12)));
        assert_eq!(p.pop_item(), Some(QueuedClip::SystemId(173)));
        assert_eq!(
            p.pop_item(),
            Some(QueuedClip::Unit {
                unit: VoiceUnit::Volts,
                plural: true
            })
        );
        assert!(p.pop_item().is_none());

        // 600 seconds -> 10 minutes ("0010.wav", "minute1.wav")
        p.speak_duration(600);
        assert_eq!(p.pop_item(), Some(QueuedClip::SystemId(10)));
        assert_eq!(
            p.pop_item(),
            Some(QueuedClip::Unit {
                unit: VoiceUnit::Minutes,
                plural: true
            })
        );
        assert!(p.pop_item().is_none());

        // 3665 seconds -> 1 hour, 1 minute, "and", 5 seconds
        p.speak_duration(3665);
        assert_eq!(p.pop_item(), Some(QueuedClip::SystemId(1)));
        assert_eq!(
            p.pop_item(),
            Some(QueuedClip::Unit {
                unit: VoiceUnit::Hours,
                plural: false
            })
        );
        assert_eq!(p.pop_item(), Some(QueuedClip::SystemId(1)));
        assert_eq!(
            p.pop_item(),
            Some(QueuedClip::Unit {
                unit: VoiceUnit::Minutes,
                plural: false
            })
        );
        assert_eq!(p.pop_item(), Some(QueuedClip::SystemId(110)));
        assert_eq!(p.pop_item(), Some(QueuedClip::SystemId(5)));
        assert_eq!(
            p.pop_item(),
            Some(QueuedClip::Unit {
                unit: VoiceUnit::Seconds,
                plural: true
            })
        );
        assert!(p.pop_item().is_none());

        // Verify exact EdgeTX 2.x named unit filenames
        assert_eq!(VoiceUnit::Minutes.edgetx_filename(false), "minute0.wav");
        assert_eq!(VoiceUnit::Minutes.edgetx_filename(true), "minute1.wav");
        assert_eq!(VoiceUnit::Meters.edgetx_filename(true), "meter1.wav");
        assert_eq!(VoiceUnit::Feet.edgetx_filename(true), "foot1.wav");
        assert_eq!(VoiceUnit::Volts.edgetx_filename(true), "volt1.wav");
        assert_eq!(VoiceUnit::Seconds.edgetx_filename(true), "second1.wav");
        assert_eq!(VoiceUnit::Percent.edgetx_filename(true), "percent1.wav");
        assert_eq!(VoiceUnit::Decibels.edgetx_filename(true), "db1.wav");
    }

    #[test]
    fn speak_negative_zero_and_thousands() {
        let mut p = AudioPlayer::new();
        p.speak_number(-1042, None);
        // -1042 -> 0111 (minus), 0001 (1), 0109 (thousand), 0042 (42)
        assert!(matches!(p.pop_item(), Some(QueuedClip::SystemId(111))));
        assert!(matches!(p.pop_item(), Some(QueuedClip::SystemId(1))));
        assert!(matches!(p.pop_item(), Some(QueuedClip::SystemId(109))));
        assert!(matches!(p.pop_item(), Some(QueuedClip::SystemId(42))));
        assert!(p.pop_item().is_none());
    }

    #[test]
    fn system_path_formatting() {
        let mut b = [0u8; 32];
        assert_eq!(
            format_system_path(&mut b, *b"en", true, 42),
            "/SOUNDS/en/SYSTEM/0042.wav"
        );
        let mut b2 = [0u8; 32];
        assert_eq!(
            format_system_path(&mut b2, *b"de", false, 123),
            "/SOUNDS/de/0123.wav"
        );
        let mut b3 = [0u8; 32];
        assert_eq!(
            format_label_path(&mut b3, *b"nl", false, TelemetryCallout::Altitude.filename()),
            "/SOUNDS/nl/altitude.wav"
        );
        let mut b4 = [0u8; 32];
        assert_eq!(
            format_label_path(&mut b4, *b"en", true, TelemetryCallout::TelemetryLost.filename()),
            "/SOUNDS/en/SYSTEM/telemko.wav"
        );
        let mut b5 = [0u8; 32];
        assert_eq!(
            format_label_path(&mut b5, *b"en", true, TelemetryCallout::RssiLow.filename()),
            "/SOUNDS/en/SYSTEM/rssi_org.wav"
        );
    }

    #[test]
    fn end_to_end_wav_stream_from_fat32_to_mock_audio() {
        struct Disk {
            sectors: [[u8; 512]; 32],
        }
        impl BlockDevice for Disk {
            fn read_sector(&mut self, lba: u32, buf: &mut [u8; 512]) -> Result<(), ()> {
                buf.copy_from_slice(&self.sectors[lba as usize]);
                Ok(())
            }
        }
        let mut disk = Disk {
            sectors: [[0u8; 512]; 32],
        };
        // Superfloppy FAT32 at LBA 0
        let vbr = &mut disk.sectors[0];
        vbr[0] = 0xEB;
        vbr[11..13].copy_from_slice(&512u16.to_le_bytes());
        vbr[13] = 1;
        vbr[14..16].copy_from_slice(&1u16.to_le_bytes());
        vbr[16] = 1;
        vbr[32..36].copy_from_slice(&70000u32.to_le_bytes());
        vbr[36..40].copy_from_slice(&1u32.to_le_bytes()); // FAT at LBA 1, data at LBA 2
        vbr[44..48].copy_from_slice(&2u32.to_le_bytes());
        vbr[510] = 0x55;
        vbr[511] = 0xAA;

        // FAT at LBA 1: cl2,3,4,5 = EOC
        for cl in 2..=5 {
            let off = cl * 4;
            disk.sectors[1][off..off + 4].copy_from_slice(&0x0FFF_FFFFu32.to_le_bytes());
        }
        // Root (cl2 -> LBA 2): SOUNDS dir (cl3)
        disk.sectors[2][0..11].copy_from_slice(b"SOUNDS     ");
        disk.sectors[2][11] = 0x10;
        disk.sectors[2][26..28].copy_from_slice(&3u16.to_le_bytes());
        // SOUNDS (cl3 -> LBA 3): EN dir (cl4)
        disk.sectors[3][0..11].copy_from_slice(b"EN         ");
        disk.sectors[3][11] = 0x10;
        disk.sectors[3][26..28].copy_from_slice(&4u16.to_le_bytes());
        // EN (cl4 -> LBA 4): 0001.WAV (cl5, size 48 = 44 hdr + 4 bytes = 2 samples)
        disk.sectors[4][0..11].copy_from_slice(b"0001    WAV");
        disk.sectors[4][11] = 0x20;
        disk.sectors[4][26..28].copy_from_slice(&5u16.to_le_bytes());
        disk.sectors[4][28..32].copy_from_slice(&48u32.to_le_bytes());

        // 0001.WAV at cl5 (LBA 5)
        let w = &mut disk.sectors[5];
        w[0..4].copy_from_slice(b"RIFF");
        w[4..8].copy_from_slice(&40u32.to_le_bytes());
        w[8..12].copy_from_slice(b"WAVE");
        w[12..16].copy_from_slice(b"fmt ");
        w[16..20].copy_from_slice(&16u32.to_le_bytes());
        w[20..22].copy_from_slice(&1u16.to_le_bytes());
        w[22..24].copy_from_slice(&1u16.to_le_bytes());
        w[24..28].copy_from_slice(&16000u32.to_le_bytes());
        w[28..32].copy_from_slice(&32000u32.to_le_bytes());
        w[32..34].copy_from_slice(&2u16.to_le_bytes());
        w[34..36].copy_from_slice(&16u16.to_le_bytes());
        w[36..40].copy_from_slice(b"data");
        w[40..44].copy_from_slice(&4u32.to_le_bytes());
        w[44..46].copy_from_slice(&0i16.to_le_bytes());
        w[46..48].copy_from_slice(&32767i16.to_le_bytes());

        let mut player = AudioPlayer::new();
        let mut out = MockAudio::new();
        player.push_system_id(1);
        player.tick_with(&mut disk, &mut out, 100, || true);
        assert_eq!(out.started_rate, Some(16000));
        assert_eq!(out.count, 2);
        assert_eq!(out.samples[0], 2048);
        assert_eq!(out.samples[1], 4095);

        // Next tick drains & stops
        player.tick_with(&mut disk, &mut out, 100, || true);
        assert!(out.stopped);
    }
}
