# Stick Calibration and Non-Volatile Storage (`SCHEMA_VERSION = 3`)

This document describes the `SCHEMA_VERSION = 3` non-volatile storage layout in [`crates/ferrox-core/src/storage.rs`](../crates/ferrox-core/src/storage.rs) and the interactive calibration wizard in [`crates/ferrox-core/src/calib.rs`](../crates/ferrox-core/src/calib.rs).

---

## 1. Storage Architecture

Ferrox accesses non-volatile memory through the `StorageBus` trait. Board HAL crates bind `StorageBus` to the radio's physical storage:
- **STM32F0 (FS-i6X, FS-i6S, Turnigy Evolution):** External 16 KB I2C EEPROM on `I2C2` (`PB10`/`PB11`, auto-probed `0x50..=0x57`, 64-byte page writes).
- **STM32F4 (RadioMaster, Jumper, FrSky, RadioLink):** On-board I2C EEPROM, falling back to SPI2 microSD (`/FERROX/`) or internal SPI flash when no EEPROM is present.

All radio and model slots use an 8-byte `SlotHeader` (`magic = 0x4658` `"FX"`, `version`, `generation`, `len`, `crc16`) with compile-time size assertions:

| Constant / Type | Size / Value | Address / Layout |
| :--- | :--- | :--- |
| `SLOT_MAGIC` | `0x4658` (`"FX"`) | 2-byte header magic |
| `SCHEMA_VERSION` | `3` (`SCHEMA_VERSION_V2 = 2`) | Auto-migrates v2 (`rc12..rc14`) to v3 in place |
| `HEADER_SIZE` | `8 bytes` | Prepended to every radio and model slot |
| `RadioConfig` | `160 bytes` | Ping-pong Slot A (`0x0000`) and Slot B (`0x0100`), 256-byte slots |
| `ModelConfig` | `760 bytes` | 20 slots (`NUM_MODELS = 20`) at `0x0200 + i * 768` (`MODEL_SLOT_SIZE = 768 B`) |
| `RadioStorage` (RAM cache) | `920 bytes` | Holds `RadioConfig` (160 B) + active `ModelConfig` (760 B) only |

### Schema v2 to v3 Migration
- **From `SCHEMA_VERSION = 2` (`rc12` to `rc14`):** `RadioConfig` shares an identical 160-byte layout, so Ferrox upgrades it in place without losing stick calibration. `ModelConfig` slots run `migrate_model_v2_to_v3()` on load, converting MultiSwitch labels to 1-byte preset IDs and freeing a 101-byte `_reserved` tail for `v1.x` extensions.
- **From `SCHEMA_VERSION = 1` (`rc11` and earlier):** Rejected with `StorageError::VersionMismatch` and initialized to clean v3 factory defaults.

---

## 2. Binary Struct Layouts (`#[repr(C)]`)

### `RadioConfig` (160 Bytes, 4-Byte Aligned)

| Offset | Field(s) | Purpose |
| :--- | :--- | :--- |
| `0..8` | `magic`, `version` | `0x4653_4B59` (`"FSKY"`), `CONFIG_VERSION = 5` |
| `8..40` | `sticks: [ChannelCalib; 4]` | Min, center, max ADC counts for Roll, Pitch, Throttle, Yaw |
| `40..106` | `aux_pots: [PotCalib; 11]` | Min, center, max ADC counts for 11 auxiliary analog channels |
| `106..121` | `servo_rate_hz`, `active_model`, `audio_enabled`, `backlight_*`, `vbat_warn_deci`, `lcd_contrast`, `usb_mode`, `ext_module_pwr`, `tone_style`, `rx_out_mode`, `rx_serial_proto`, `ext_switches`, `ext_adc` | Core system, display, USB, and hardware option flags |
| `121..132` | `adc_modes: [u8; 11]` | `AdcInputMode` per auxiliary analog input |
| `132..144` | `stick_mode`, `trainer_config`, `rear_left_func`, `rear_right_func`, `touch_disabled`, `j4_sg_sh_en`, `switch_beep`, `gimbal_type`, `stick_invert_mask`, `voice_cfg`, `voice_interval`, `unit_system` | Stick mode, trainer, audio/voice, Metric/Imperial units |
| `144..148` | `aux_invert_mask: u16`, `func_sw_mode`, `beep_volume` | Per-input `NORM`/`REV` bitmask, 6-button array mode (`6-POS`/`MOMENT`/`LATCH`), `Beep Vol` (`1..=10`) |
| `148..160` | `_reserved: [u8; 12]` | Zero-initialized tail reserved for `v1.x` additions |

### `ModelConfig` (760 Bytes, Exact 768-Byte Slot with 8-Byte Header)

| Group | Bytes | Contents |
| :--- | :--- | :--- |
| **4-byte aligned masks** | 16 B | `rx_id`, `channel_reverse`, `motor_mask`, `bidir_mask` |
| **2-byte aligned settings** | 42 B | `gvars: [i16; 5]`, `multiswitch_addresses: [i16; 4]`, `timer_secs`, `failsafe_thr`, `servo_rate_hz`, `timers_ext: [TimerConfig; 3]` |
| **Identity, RF, safety, timers, vario, trims, curve, soaring** | 72 B | `name[10]`, `model_type`, `rf_protocol`, `rf_module_target`, `rf_power`, CRSF/DSM/MPM parameters, `failsafe_*`, `arm_switch`, `sd_log_mode`, Timer 1 triggers, vario parameters, `telem_slots[4]`, `trims[4]`, `trim_map[4]`, `trim_mode`, 9-point `thr_curve`, `SoaringConfig` |
| **Q10 Mixer v2 arrays** | 488 B | `channels[18]` (72 B), `input_mods` (64 B), `mixers` (32 B), `chan_mods` (16 B), `mixes[32]` (256 B), `logical_switches[8]` (48 B) |
| **CRSF MultiSwitch** | 36 B | `multiswitch_momentary[4]` (4 B), `multiswitch_labels[4][8]` (32 B preset IDs) |
| **v1.x extension fields & tail** | 106 B | `telem_reset_src`, `rssi_warn_low`, `rssi_warn_crit`, `afhds2a_one_way`, `crsf_rx_num`, and `_reserved: [u8; 101]` |

---

## 3. Write Safety and Wear Minimization

- **In-Flight Write Lockout:** Ferrox blocks non-volatile writes (`save_active_model`, `save_radio_config`) while the aircraft is armed so EEPROM or SD writes cannot stall the control loop.
- **Debounced Trim Auto-Save:** Trim adjustments start a 2-second idle timer and save once settled while disarmed.
- **Safe Bind Persistence:** Receiver bind IDs captured inside RF handlers pass through an atomic flag to the background loop and write only outside interrupt context.
- **Active-Model RAM Cache:** `RadioStorage` caches only `RadioConfig` and the single active `ModelConfig` (920 bytes total) rather than all 20 models, keeping SRAM and stack usage low on STM32F072.
- **In-Place Loading:** Loaders populate `&mut RadioStorage`, `&mut RadioConfig`, or `&mut ModelConfig` directly to avoid large stack copies.
- **Portable `.FXM` / `.FXR` Backups (`crates/ferrox-core/src/backup.rs`):** Export frames wrap the 760-byte `ModelConfig` (`FXM3`, 768 B total) or 160-byte `RadioConfig` (`FXR3`, 168 B total) with an 8-byte header and canonical `CRC-16/CCITT-FALSE`, allowing cross-transmitter transfer even between boards with different native EEPROM CRC polynomials (e.g., `FS-i6X` ARC vs `FS-i6S`/STM32F4 CCITT-FALSE). On import, target RF protocols are resolved for `ActiveBoard`, fields are sanitized, and local stick/pot calibration and USB mode are preserved on radio restores unless `raw` mode is requested.

---

## 4. Interactive Calibration Wizard (`crates/ferrox-core/src/calib.rs`)

```mermaid
stateDiagram-v2
    [*] --> Inactive
    Inactive --> Step1_Center : Open Stick Calibration or hold OK on boot
    Step1_Center --> Step2_Limits : Center sticks & pots, press OK
    Step1_Center --> Inactive : Press CANCEL (discard)
    Step2_Limits --> Save : Move all sticks & pots to limits, press OK
    Step2_Limits --> Inactive : Press CANCEL (discard)
    Save --> Inactive : Write RadioConfig & return to flight screen
```

### Step 1: Center Capture
1. Release the entry button (a release guard prevents skipping Step 1 on long-press entry).
2. Leave spring sticks centered, set throttle to 50%, and center detented pots.
3. Press `OK` to record center counts and initialize min/max trackers for sticks and all configured continuous pots.

### Step 2: Endpoint Tracking and Margin
1. Move both gimbals in full circles touching all 4 corners and sweep every active pot from stop to stop.
2. Each stick axis changes from `--` to `OK` once travel reaches at least `250` counts per direction (`200` counts in `HALL` mode).
3. Press `OK` to apply the OpenTX 1/64 endpoint tolerance margin (`STICK_TOLERANCE = 64`):
   ```text
   effective_min = center - ((center - min) * 63) / 64
   effective_max = center + ((max - center) * 63) / 64
   ```
   This ~1.6% margin lets the sticks reach full `+/-100%` cleanly against the bezel without mechanical strain.
4. Ferrox updates active calibration in `input`, saves `RadioConfig`, plays the confirmation chime, and exits. Press `CANCEL` / `RTN` at any step to abort without changing saved data.
