//! Backend 4: Futaba T-FHSS / S.BUS2 Telemetry Sensor Configurator (`rx-cfg-futaba-sbus2`).
//!
//! Native `no_std`, zero-heap replacement for DIY-Multiprotocol `Lua_scripts/Futaba sensors.lua`
//! paired with EdgeTX's `radio/src/telemetry/futaba.cpp` Type `0x13` slot decoder.
//!
//! Futaba S.BUS2 sensors do not announce their type over the air—each occupies 1..3 contiguous
//! slots (`1..=31`, while Slot `0` belongs to the receiver itself). This module:
//! 1. Tracks all live S.BUS2 slots arriving via MPM Type `0x13` (`FutabaTelemetry`).
//! 2. Decodes typed sensors (`SBS-01T`, `SBS-01TE`, `SBS-01RM`, `SBS-01V`, `SBS-01C`) directly
//!    into `MpmTelemetry` (`temp_c_x10`, `rpm`, `rx_batt_mv`, `current_ma`, `capacity_mah`).
//! 3. Provides an on-radio `ParamList` UI (including `ESCape32 ID1..4` presets and offline slot
//!    assignment) that persists per-model slot maps into `ModelConfig::futaba_sbus2_slots`.

use crate::rf::mpm::MpmTelemetry;
use crate::rx_config::{ParamAction, ParamRow, RxConfigBackend, RxConfigView};
use crate::ui::format::{ascii_as_str, format_fixed, SignMode};

/// Number of Futaba S.BUS2 telemetry slots (`0` = receiver, `1..=31` = external sensors).
pub const FUTABA_SLOTS: usize = 32;

/// Packed 4-bit sensor type codes stored in `ModelConfig::futaba_sbus2_slots`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Sbus2SensorType {
    Raw = 0,
    Temp = 1,    // SBS-01T (1 slot): (LE & 0x7FFF) - 100 °C
    Temp125 = 2, // SBS-01TE (1 slot): (BE & 0x3FFF) °C
    Rpm = 3,     // SBS-01RM (1 slot): LE * 6 RPM
    Volt = 4,    // SBS-01V (2 slots): BE & 0x1FFF (0.1 V) x2
    Curr = 5,    // SBS-01C (3 slots): BE&0x3FFF (0.01 A), BE (0.01 V), BE (1 mAh)
}

impl Sbus2SensorType {
    pub const MAX_CODE: u8 = 5;

    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Temp,
            2 => Self::Temp125,
            3 => Self::Rpm,
            4 => Self::Volt,
            5 => Self::Curr,
            _ => Self::Raw,
        }
    }

    /// Number of consecutive S.BUS2 slots claimed by this sensor type.
    #[inline]
    pub const fn span(self) -> u8 {
        match self {
            Self::Volt => 2,
            Self::Curr => 3,
            _ => 1,
        }
    }

    /// Compact name displayed in inline edit mode and when offline.
    #[inline]
    pub const fn edit_label(self) -> &'static str {
        match self {
            Self::Raw => "Raw",
            Self::Temp => "SBS-01T Tmp",
            Self::Temp125 => "SBS-01TE",
            Self::Rpm => "SBS-01RM",
            Self::Volt => "SBS-01V 2sl",
            Self::Curr => "SBS-01C 3sl",
        }
    }

    #[inline]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Raw => "Raw",
            Self::Temp => "SBS-01T",
            Self::Temp125 => "SBS-01TE",
            Self::Rpm => "SBS-01RM",
            Self::Volt => "SBS-01V",
            Self::Curr => "SBS-01C",
        }
    }
}

/// Read packed 4-bit sensor type for `slot` (`0..=31`) from a 16-byte slot map.
#[inline]
pub const fn get_packed_slot(map: &[u8; 16], slot: u8) -> Sbus2SensorType {
    if slot == 0 || slot >= 32 {
        return Sbus2SensorType::Raw;
    }
    let b = map[(slot >> 1) as usize];
    let nib = if (slot & 1) == 0 {
        b & 0x0F
    } else {
        (b >> 4) & 0x0F
    };
    Sbus2SensorType::from_u8(nib)
}

/// Write packed 4-bit sensor type for `slot` (`1..=31`) into a 16-byte slot map,
/// clearing any overwritten continuation slots if `ty` spans 2 or 3 slots.
pub fn set_packed_slot(map: &mut [u8; 16], slot: u8, ty: Sbus2SensorType) {
    if slot == 0 || (slot as usize) + (ty.span() as usize) > FUTABA_SLOTS {
        return;
    }
    write_nibble(map, slot, ty as u8);
    for k in 1..ty.span() {
        write_nibble(map, slot + k, 0);
    }
}

#[inline]
fn write_nibble(map: &mut [u8; 16], slot: u8, val: u8) {
    let idx = (slot >> 1) as usize;
    let nib = val & 0x0F;
    if (slot & 1) == 0 {
        map[idx] = (map[idx] & 0xF0) | nib;
    } else {
        map[idx] = (map[idx] & 0x0F) | (nib << 4);
    }
}

/// If `slot` is a continuation slot (`+1` or `+2`) of an earlier multi-slot sensor in `map`,
/// return the starting slot index; otherwise `None`.
pub fn covered_by_slot(map: &[u8; 16], slot: u8) -> Option<u8> {
    if slot <= 1 || slot >= 32 {
        return None;
    }
    let start_min = slot.saturating_sub(2).max(1);
    for s in (start_min..slot).rev() {
        let ty = get_packed_slot(map, s);
        if ty != Sbus2SensorType::Raw && s + ty.span() > slot {
            return Some(s);
        }
    }
    None
}

/// Apply one of the 5 built-in presets (`0..=3`: `ESCape32 ID1..4`, `4`: `Clear All`).
pub fn apply_preset(map: &mut [u8; 16], preset_idx: u8) {
    if preset_idx >= 4 {
        *map = [0u8; 16];
        return;
    }
    let base = preset_idx * 8;
    // Clear the 8-slot group first so stale mappings inside that ID group don't conflict
    for off in 1u8..=7 {
        let s = base + off;
        if s < 32 {
            write_nibble(map, s, 0);
        }
    }
    // Upstream ESCape32 layout (`Futaba sensors.lua`):
    // +2: TEsc (SBS-01T), +3: TMot (SBS-01T), +4..6: Curr/VEsc/Capa (SBS-01C), +7: RPM (SBS-01RM)
    set_packed_slot(map, base + 2, Sbus2SensorType::Temp);
    set_packed_slot(map, base + 3, Sbus2SensorType::Temp);
    set_packed_slot(map, base + 4, Sbus2SensorType::Curr);
    set_packed_slot(map, base + 7, Sbus2SensorType::Rpm);
}

/// Persistent + live S.BUS2 bus state shared between `rf::mpm` Type `0x13` RX and `FutabaSbus2Tool`.
struct Sbus2Runtime {
    model_slots: [u8; 16],
    pending_save: bool,
    slot_data: [u16; FUTABA_SLOTS],
    slot_seen: u32,
    slot_active: u32,
    rx_bars: u8,
    rx_batt_dv: u8,
    rx_lq: u8,
    tx_rssi_dbm: i8,
    last_rx_ms: u32,
}

impl Sbus2Runtime {
    const fn new() -> Self {
        Self {
            model_slots: [0u8; 16],
            pending_save: false,
            slot_data: [0u16; FUTABA_SLOTS],
            slot_seen: 0,
            slot_active: 0,
            rx_bars: 0,
            rx_batt_dv: 0,
            rx_lq: 0xFF,
            tx_rssi_dbm: 0,
            last_rx_ms: 0,
        }
    }
}

static mut RT: Sbus2Runtime = Sbus2Runtime::new();

/// Sync the active model's saved S.BUS2 slot map into the runtime decoder.
/// Pass `reset_live = true` on model switch so stale slot readings from the previous model clear.
pub fn sync_model_slots(packed: &[u8; 16], reset_live: bool) {
    unsafe {
        if !RT.pending_save {
            RT.model_slots = *packed;
        }
        if reset_live {
            RT.slot_data = [0u16; FUTABA_SLOTS];
            RT.slot_seen = 0;
            RT.slot_active = 0;
            RT.rx_bars = 0;
            RT.rx_batt_dv = 0;
            RT.rx_lq = 0xFF;
            RT.last_rx_ms = 0;
        }
    }
}

/// Consume a pending save triggered by `[Save to Model]` inside `FutabaSbus2Tool`.
pub fn take_pending_model_save() -> Option<[u8; 16]> {
    unsafe {
        if RT.pending_save {
            RT.pending_save = false;
            Some(RT.model_slots)
        } else {
            None
        }
    }
}

/// Reset live slot readings (e.g. on telemetry reset or test isolation).
pub fn reset_runtime() {
    unsafe {
        RT = Sbus2Runtime::new();
    }
}

/// Decode a single MPM Type `0x13` (`FutabaTelemetry`) payload (`len >= 3`),
/// updating live S.BUS2 slot buffers and feeding mapped typed sensors into `telem`.
pub fn process_packet(payload: &[u8], now_ms: u32, telem: &mut MpmTelemetry) {
    if payload.len() < 3 {
        return;
    }
    let first = payload[0];
    let rssi_dbm = payload[1] as i8;
    let lq = payload[2];
    let slots = (payload.len() - 3) / 2;

    unsafe {
        RT.tx_rssi_dbm = rssi_dbm;
        if lq != 0xFF {
            RT.rx_lq = lq.min(100);
        }
        RT.last_rx_ms = now_ms;

        if first == 0 && slots >= 1 {
            let b0 = payload[3];
            let b1 = payload[4];
            RT.rx_bars = b0 >> 6;
            if (b0 & 0x04) == 0 {
                RT.rx_batt_dv = b1;
            }
        }

        if slots == 0 || (first as usize) >= FUTABA_SLOTS {
            return;
        }

        let last = ((first as usize) + slots - 1).min(FUTABA_SLOTS - 1) as u8;
        for slot in first..=last {
            let off = 3 + 2 * ((slot - first) as usize);
            let word = u16::from_be_bytes([payload[off], payload[off + 1]]);
            RT.slot_data[slot as usize] = word;
            RT.slot_seen |= 1u32 << slot;
            if slot >= 1 && word != 0 {
                RT.slot_active |= 1u32 << slot;
            }
        }

        // Bitmask of slots present in this reply (`first..=last`)
        let hi_mask = if last >= 31 {
            0xFFFF_FFFFu32
        } else {
            (1u32 << (last + 1)) - 1
        };
        let in_reply = hi_mask & !((1u32 << first) - 1);

        // Decode every mapped S.BUS2 sensor whose contiguous slots have all been seen
        // and at least one of its slots arrived in this reply (matches EdgeTX `processSlots`).
        let mut slot = 1u8;
        while (slot as usize) < FUTABA_SLOTS {
            let ty = get_packed_slot(&RT.model_slots, slot);
            if ty == Sbus2SensorType::Raw {
                slot += 1;
                continue;
            }
            let n = ty.span();
            if (slot as usize) + (n as usize) > FUTABA_SLOTS {
                slot += 1;
                continue;
            }
            let span_mask = ((1u32 << n) - 1) << slot;
            if (span_mask & RT.slot_seen) == span_mask && (span_mask & in_reply) != 0 {
                decode_sensor_into_telem(ty, slot, &RT.slot_data, now_ms, telem);
            }
            slot += n;
        }
    }
}

/// Exact EdgeTX `futaba.cpp::decodeSbs` wire decoders mapped into `MpmTelemetry`.
fn decode_sensor_into_telem(
    ty: Sbus2SensorType,
    slot: u8,
    data: &[u16; FUTABA_SLOTS],
    now_ms: u32,
    telem: &mut MpmTelemetry,
) {
    let s = slot as usize;
    match ty {
        Sbus2SensorType::Raw => {}
        Sbus2SensorType::Temp => {
            // SBS-01T: little-endian 15-bit, offset -100 °C
            let temp_c = ((data[s].swap_bytes() & 0x7FFF) as i32) - 100;
            telem.temp_c_x10 = (temp_c.saturating_mul(10))
                .clamp(i16::MIN as i32, i16::MAX as i32) as i16;
            telem.last_temp_ms = now_ms;
        }
        Sbus2SensorType::Temp125 => {
            // SBS-01TE: big-endian 14-bit °C
            let temp_c = (data[s] & 0x3FFF) as i32;
            telem.temp_c_x10 = (temp_c.saturating_mul(10))
                .clamp(i16::MIN as i32, i16::MAX as i32) as i16;
            telem.last_temp_ms = now_ms;
        }
        Sbus2SensorType::Rpm => {
            // SBS-01RM: little-endian * 6 RPM
            let rpm = (data[s].swap_bytes() as u32).saturating_mul(6);
            telem.rpm = rpm.min(u16::MAX as u32) as u16;
            telem.last_rpm_ms = now_ms;
        }
        Sbus2SensorType::Volt => {
            // SBS-01V: 2 slots, big-endian 13-bit in 0.1 V units (prefer slot+0 if non-zero)
            let v1_dv = data[s] & 0x1FFF;
            let v2_dv = data[s + 1] & 0x1FFF;
            let chosen_dv = if v1_dv > 0 { v1_dv } else { v2_dv };
            if chosen_dv > 0 {
                telem.rx_batt_mv = chosen_dv.saturating_mul(100);
                telem.last_rx_batt_ms = now_ms;
            }
        }
        Sbus2SensorType::Curr => {
            // SBS-01C: 3 slots — [0]=BE&0x3FFF (0.01A), [1]=BE (0.01V), [2]=BE (1mAh)
            let curr_ca = data[s] & 0x3FFF;
            telem.current_ma = (curr_ca as u32).saturating_mul(10).min(u16::MAX as u32) as u16;
            telem.last_current_ms = now_ms;
            let volt_cv = data[s + 1];
            if volt_cv > 0 {
                telem.rx_batt_mv = (volt_cv as u32).saturating_mul(10).min(u16::MAX as u32) as u16;
                telem.last_rx_batt_ms = now_ms;
            }
            telem.capacity_mah = data[s + 2] as u32;
        }
    }
}

const SLOT_LABELS: [&str; FUTABA_SLOTS] = [
    "Slot 00", "Slot 01", "Slot 02", "Slot 03", "Slot 04", "Slot 05", "Slot 06", "Slot 07",
    "Slot 08", "Slot 09", "Slot 10", "Slot 11", "Slot 12", "Slot 13", "Slot 14", "Slot 15",
    "Slot 16", "Slot 17", "Slot 18", "Slot 19", "Slot 20", "Slot 21", "Slot 22", "Slot 23",
    "Slot 24", "Slot 25", "Slot 26", "Slot 27", "Slot 28", "Slot 29", "Slot 30", "Slot 31",
];

const PRESET_NAMES: [&str; 5] = [
    "ESCape32 ID1",
    "ESCape32 ID2",
    "ESCape32 ID3",
    "ESCape32 ID4",
    "Clear All",
];

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum RowKind {
    SecLink,
    RxLink,
    SecPresets,
    PresetSelect,
    ApplyPreset,
    SecSlots,
    Slot(u8),
    AddSlot,
    SaveModel,
}

const MAX_ROWS: usize = 40;

pub struct FutabaSbus2Tool {
    working_slots: [u8; 16],
    rows: [RowKind; MAX_ROWS],
    row_count: usize,
    preset_idx: u8,
    add_slot: u8,
    pinned_mask: u32,
    last_active_mask: u32,
    editing_slot: u8,
    dirty: bool,
    status_saved: bool,
    preset_just_applied: bool,
}

impl Default for FutabaSbus2Tool {
    fn default() -> Self {
        Self::new()
    }
}

impl FutabaSbus2Tool {
    pub const fn new() -> Self {
        Self {
            working_slots: [0u8; 16],
            rows: [RowKind::SecLink; MAX_ROWS],
            row_count: 0,
            preset_idx: 0,
            add_slot: 1,
            pinned_mask: 0,
            last_active_mask: 0,
            editing_slot: 0,
            dirty: false,
            status_saved: false,
            preset_just_applied: false,
        }
    }

    fn rebuild_rows(&mut self) {
        let active_mask = unsafe { RT.slot_active };
        self.last_active_mask = active_mask;

        let mut n = 0usize;
        let mut push = |r: RowKind| {
            if n < MAX_ROWS {
                self.rows[n] = r;
                n += 1;
            }
        };

        push(RowKind::SecLink);
        push(RowKind::RxLink);
        push(RowKind::SecPresets);
        push(RowKind::PresetSelect);
        push(RowKind::ApplyPreset);
        push(RowKind::SecSlots);

        for slot in 1u8..32 {
            let bit = 1u32 << slot;
            let mapped = get_packed_slot(&self.working_slots, slot) != Sbus2SensorType::Raw;
            let covered = covered_by_slot(&self.working_slots, slot).is_some();
            if mapped || covered || (active_mask & bit) != 0 || (self.pinned_mask & bit) != 0 {
                push(RowKind::Slot(slot));
            }
        }

        push(RowKind::AddSlot);
        push(RowKind::SaveModel);
        self.row_count = n;
    }

    fn cycle_slot_type(&mut self, slot: u8, dir: i8) {
        if covered_by_slot(&self.working_slots, slot).is_some() {
            return;
        }
        let mut cur = get_packed_slot(&self.working_slots, slot) as i16;
        let count = (Sbus2SensorType::MAX_CODE as i16) + 1;
        for _ in 0..count {
            cur = (cur + (dir as i16)).rem_euclid(count);
            let cand = Sbus2SensorType::from_u8(cur as u8);
            if (slot as usize) + (cand.span() as usize) <= FUTABA_SLOTS {
                set_packed_slot(&mut self.working_slots, slot, cand);
                self.pinned_mask |= 1u32 << slot;
                self.dirty = true;
                self.status_saved = false;
                break;
            }
        }
    }
}

fn push_bytes(dst: &mut [u8; 20], pos: &mut usize, src: &[u8]) {
    for &b in src {
        if *pos < dst.len() {
            dst[*pos] = b;
            *pos += 1;
        }
    }
}

fn push_u8_2d(dst: &mut [u8; 20], pos: &mut usize, val: u8) {
    let v = val.min(99);
    push_bytes(dst, pos, &[b'0' + (v / 10), b'0' + (v % 10)]);
}

fn push_hex16(dst: &mut [u8; 20], pos: &mut usize, val: u16) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let bytes = [
        HEX[((val >> 12) & 0xF) as usize],
        HEX[((val >> 8) & 0xF) as usize],
        HEX[((val >> 4) & 0xF) as usize],
        HEX[(val & 0xF) as usize],
    ];
    push_bytes(dst, pos, &bytes);
}

fn format_live_slot_value(
    ty: Sbus2SensorType,
    slot: u8,
    editing: bool,
    buf: &mut [u8; 20],
) -> &str {
    if editing {
        return ty.edit_label();
    }

    let (seen, data) = unsafe { (RT.slot_seen, RT.slot_data) };
    let n = ty.span();
    let span_mask = ((1u32 << n) - 1) << slot;
    let has_data = (seen & span_mask) == span_mask;

    if ty == Sbus2SensorType::Raw {
        if (seen & (1u32 << slot)) != 0 {
            let mut pos = 0usize;
            push_bytes(buf, &mut pos, b"Raw ");
            push_hex16(buf, &mut pos, data[slot as usize]);
            return ascii_as_str(&buf[..pos]);
        }
        return "Raw";
    }

    if !has_data {
        return ty.short_label();
    }

    let s = slot as usize;
    match ty {
        Sbus2SensorType::Raw => "Raw",
        Sbus2SensorType::Temp => {
            let temp_c = ((data[s].swap_bytes() & 0x7FFF) as i32) - 100;
            format_fixed(temp_c, 0, 1, false, SignMode::None, "C", buf)
        }
        Sbus2SensorType::Temp125 => {
            let temp_c = (data[s] & 0x3FFF) as i32;
            format_fixed(temp_c, 0, 1, false, SignMode::None, "C", buf)
        }
        Sbus2SensorType::Rpm => {
            let rpm = (data[s].swap_bytes() as i32) * 6;
            format_fixed(rpm, 0, 1, false, SignMode::None, "RPM", buf)
        }
        Sbus2SensorType::Volt => {
            let v1_dv = (data[s] & 0x1FFF) as i32;
            format_fixed(v1_dv, 1, 1, false, SignMode::None, "V", buf)
        }
        Sbus2SensorType::Curr => {
            // Show current in Amps (1 decimal) cleanly in narrow right column
            let curr_da = ((data[s] & 0x3FFF) as i32) / 10;
            format_fixed(curr_da, 1, 1, false, SignMode::None, "A", buf)
        }
    }
}

impl RxConfigBackend for FutabaSbus2Tool {
    fn open(&mut self, _now_ms: u32) {
        self.working_slots = unsafe { RT.model_slots };
        self.preset_idx = 0;
        self.add_slot = 1;
        self.pinned_mask = 0;
        self.editing_slot = 0;
        self.dirty = false;
        self.status_saved = false;
        self.preset_just_applied = false;
        self.rebuild_rows();
    }

    fn close(&mut self) {
        self.editing_slot = 0;
    }

    fn tick(&mut self, _now_ms: u32) {
        let active_mask = unsafe { RT.slot_active };
        if self.editing_slot == 0 && active_mask != self.last_active_mask {
            self.rebuild_rows();
        }
    }

    fn view(&self) -> RxConfigView<'_> {
        RxConfigView::ParamList {
            title: "FUTABA S.BUS2",
            count: self.row_count,
        }
    }

    fn param_row<'a>(&'a self, idx: usize, val_buf: &'a mut [u8; 20]) -> ParamRow<'a> {
        if idx >= self.row_count {
            return ParamRow::EMPTY;
        }
        match self.rows[idx] {
            RowKind::SecLink => ParamRow {
                label: "-- T-FHSS Link --",
                value: "",
                is_section: true,
                editable: false,
            },
            RowKind::RxLink => {
                let (last_ms, lq, bars, batt_dv) =
                    unsafe { (RT.last_rx_ms, RT.rx_lq, RT.rx_bars, RT.rx_batt_dv) };
                if last_ms == 0 {
                    ParamRow {
                        label: "RX Link",
                        value: "Waiting RX",
                        is_section: false,
                        editable: false,
                    }
                } else {
                    let mut pos = 0usize;
                    let mut tmp = [0u8; 10];
                    if lq != 0xFF {
                        let s = format_fixed(lq as i32, 0, 1, false, SignMode::None, "%", &mut tmp);
                        push_bytes(val_buf, &mut pos, s.as_bytes());
                    } else {
                        push_bytes(val_buf, &mut pos, &[b'0' + bars.min(3)]);
                        push_bytes(val_buf, &mut pos, b"bar");
                    }
                    if batt_dv > 0 {
                        push_bytes(val_buf, &mut pos, b" ");
                        let vs = format_fixed(
                            batt_dv as i32,
                            1,
                            1,
                            false,
                            SignMode::None,
                            "V",
                            &mut tmp,
                        );
                        push_bytes(val_buf, &mut pos, vs.as_bytes());
                    }
                    ParamRow {
                        label: "RX Link",
                        value: ascii_as_str(&val_buf[..pos]),
                        is_section: false,
                        editable: false,
                    }
                }
            }
            RowKind::SecPresets => ParamRow {
                label: "-- Presets --",
                value: "",
                is_section: true,
                editable: false,
            },
            RowKind::PresetSelect => ParamRow {
                label: "Preset",
                value: PRESET_NAMES[(self.preset_idx as usize).min(PRESET_NAMES.len() - 1)],
                is_section: false,
                editable: true,
            },
            RowKind::ApplyPreset => ParamRow {
                label: "[Apply Preset]",
                value: if self.preset_just_applied { "Done" } else { ">" },
                is_section: false,
                editable: false,
            },
            RowKind::SecSlots => ParamRow {
                label: "-- S.BUS2 Slots --",
                value: "",
                is_section: true,
                editable: false,
            },
            RowKind::Slot(slot) => {
                let label = SLOT_LABELS[slot as usize];
                if let Some(owner) = covered_by_slot(&self.working_slots, slot) {
                    let mut pos = 0usize;
                    push_bytes(val_buf, &mut pos, b"(of S");
                    push_u8_2d(val_buf, &mut pos, owner);
                    push_bytes(val_buf, &mut pos, b")");
                    ParamRow {
                        label,
                        value: ascii_as_str(&val_buf[..pos]),
                        is_section: false,
                        editable: false,
                    }
                } else {
                    let ty = get_packed_slot(&self.working_slots, slot);
                    let value =
                        format_live_slot_value(ty, slot, self.editing_slot == slot, val_buf);
                    ParamRow {
                        label,
                        value,
                        is_section: false,
                        editable: true,
                    }
                }
            }
            RowKind::AddSlot => {
                let mut pos = 0usize;
                push_bytes(val_buf, &mut pos, b"S");
                push_u8_2d(val_buf, &mut pos, self.add_slot);
                ParamRow {
                    label: "Add Slot",
                    value: ascii_as_str(&val_buf[..pos]),
                    is_section: false,
                    editable: true,
                }
            }
            RowKind::SaveModel => ParamRow {
                label: "[Save to Model]",
                value: if self.dirty {
                    "*SAVE*"
                } else if self.status_saved {
                    "Saved"
                } else {
                    "OK"
                },
                is_section: false,
                editable: false,
            },
        }
    }

    fn param_activate(&mut self, idx: usize, _now_ms: u32) -> ParamAction {
        if idx >= self.row_count {
            return ParamAction::Handled;
        }
        self.preset_just_applied = false;
        match self.rows[idx] {
            RowKind::PresetSelect | RowKind::AddSlot => ParamAction::EnterEdit,
            RowKind::Slot(slot) => {
                if covered_by_slot(&self.working_slots, slot).is_some() {
                    ParamAction::Handled
                } else {
                    self.editing_slot = slot;
                    ParamAction::EnterEdit
                }
            }
            RowKind::ApplyPreset => {
                apply_preset(&mut self.working_slots, self.preset_idx);
                self.dirty = true;
                self.status_saved = false;
                self.preset_just_applied = true;
                self.rebuild_rows();
                ParamAction::Handled
            }
            RowKind::SaveModel => {
                unsafe {
                    RT.model_slots = self.working_slots;
                    RT.pending_save = true;
                }
                self.dirty = false;
                self.status_saved = true;
                ParamAction::Handled
            }
            _ => ParamAction::Handled,
        }
    }

    fn param_step(&mut self, idx: usize, dir: i8, _now_ms: u32) {
        if idx >= self.row_count {
            return;
        }
        match self.rows[idx] {
            RowKind::PresetSelect => {
                let n = PRESET_NAMES.len() as i16;
                self.preset_idx = ((self.preset_idx as i16 + dir as i16).rem_euclid(n)) as u8;
            }
            RowKind::Slot(slot) => {
                self.cycle_slot_type(slot, dir);
            }
            RowKind::AddSlot => {
                let mut cand = self.add_slot as i16 + dir as i16;
                if cand < 1 {
                    cand = 31;
                } else if cand > 31 {
                    cand = 1;
                }
                self.add_slot = cand as u8;
            }
            _ => {}
        }
    }

    fn param_commit(&mut self, idx: usize, _now_ms: u32) {
        self.editing_slot = 0;
        if idx < self.row_count {
            match self.rows[idx] {
                RowKind::AddSlot => {
                    self.pinned_mask |= 1u32 << self.add_slot;
                    self.rebuild_rows();
                }
                RowKind::Slot(_) => {
                    self.rebuild_rows();
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rf::mpm::MpmTelemetry;

    #[test]
    fn test_sbus2_slot_packing_and_overlap_guard() {
        let mut map = [0u8; 16];
        set_packed_slot(&mut map, 4, Sbus2SensorType::Curr);
        assert_eq!(get_packed_slot(&map, 4), Sbus2SensorType::Curr);
        assert_eq!(covered_by_slot(&map, 5), Some(4));
        assert_eq!(covered_by_slot(&map, 6), Some(4));
        assert_eq!(covered_by_slot(&map, 7), None);

        // Slot 30 cannot hold a 3-slot SBS-01C (30+3=33 > 32)
        set_packed_slot(&mut map, 30, Sbus2SensorType::Curr);
        assert_eq!(get_packed_slot(&map, 30), Sbus2SensorType::Raw);
        // Slot 30 CAN hold a 2-slot SBS-01V (30+2=32)
        set_packed_slot(&mut map, 30, Sbus2SensorType::Volt);
        assert_eq!(get_packed_slot(&map, 30), Sbus2SensorType::Volt);
        assert_eq!(covered_by_slot(&map, 31), Some(30));
    }

    #[test]
    fn test_sbus2_escape32_preset_and_0x13_decoding() {
        reset_runtime();
        let mut map = [0u8; 16];
        apply_preset(&mut map, 0); // ESCape32 ID1: slots 2(T), 3(T), 4..6(C), 7(RPM)
        assert_eq!(get_packed_slot(&map, 2), Sbus2SensorType::Temp);
        assert_eq!(get_packed_slot(&map, 3), Sbus2SensorType::Temp);
        assert_eq!(get_packed_slot(&map, 4), Sbus2SensorType::Curr);
        assert_eq!(get_packed_slot(&map, 7), Sbus2SensorType::Rpm);
        sync_model_slots(&map, true);

        let mut telem = MpmTelemetry::new();
        // Reply 1: slots 0..4 (RX slot 0 + slot 2 Temp=35C + slot 3 Temp=62C + slot 4 Curr=12.34A)
        // SBS-01T: LE = temp + 100 -> 135 = 0x0087 -> wire bytes [0x87, 0x00]
        // SBS-01T: 162 = 0x00A2 -> wire bytes [0xA2, 0x00]
        // SBS-01C slot 4: BE 1234 (0x04D2) | 0x4000 flag -> [0x44, 0xD2]
        let pkt1: [u8; 13] = [
            0,      // first slot = 0
            (-65i8) as u8, // tx_rssi = -65 dBm
            97,     // rx_lq = 97%
            0xC0, 52, // slot 0: 3 bars, bit2=0, 5.2V
            0x00, 0x00, // slot 1: empty
            0x87, 0x00, // slot 2: SBS-01T 35°C
            0xA2, 0x00, // slot 3: SBS-01T 62°C
            0x44, 0xD2, // slot 4: SBS-01C current 12.34 A
        ];
        process_packet(&pkt1, 1000, &mut telem);
        assert_eq!(telem.temp_c_x10, 620); // slot 3 decoded after slot 2
        assert_eq!(telem.current_ma, 0); // slots 5..6 not seen yet!

        // Reply 2: slots 5..7 (completes SBS-01C across replies + SBS-01RM RPM = 12000)
        // SBS-01C slot 5: BE 1680 (16.80V = 0x0690)
        // SBS-01C slot 6: BE 450 (450 mAh = 0x01C2)
        // SBS-01RM slot 7: LE 2000 (2000 * 6 = 12000 RPM, 0x07D0 -> wire [0xD0, 0x07])
        let pkt2: [u8; 9] = [
            5,      // first slot = 5
            (-64i8) as u8,
            0xFF,   // no LQ in this reply
            0x06, 0x90, // slot 5: 16.80 V
            0x01, 0xC2, // slot 6: 450 mAh
            0xD0, 0x07, // slot 7: 12000 RPM
        ];
        process_packet(&pkt2, 1050, &mut telem);
        assert_eq!(telem.current_ma, 12340);
        assert_eq!(telem.rx_batt_mv, 16800);
        assert_eq!(telem.capacity_mah, 450);
        assert_eq!(telem.rpm, 12000);

        // Verify FutabaSbus2Tool UI renders live decoded rows and triggers ModelConfig save
        let mut tool = FutabaSbus2Tool::new();
        tool.open(1100);
        let mut buf = [0u8; 20];
        let link = tool.param_row(1, &mut buf);
        assert_eq!(link.value, "97% 5.2V");
        // Apply preset & save
        assert_eq!(tool.param_activate(4, 1110), ParamAction::Handled);
        let save_idx = tool.row_count - 1;
        assert_eq!(tool.param_activate(save_idx, 1120), ParamAction::Handled);
        let saved = take_pending_model_save().expect("expected pending save");
        assert_eq!(get_packed_slot(&saved, 4), Sbus2SensorType::Curr);
    }
}
