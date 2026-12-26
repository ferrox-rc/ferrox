# Ferrox Portable Backup Format Specification (`FXM3` / `FXR3`)

This specification documents Ferrox's portable model (`.fxm`) and radio (`.fxr`) binary backup format (`SCHEMA_VERSION = 3`) for external tools such as **EdgeTX Workbench** (`edgetx-workbench.org`), Web Serial utilities, and microSD card managers.

---

## 1. microSD Directory & USB Mass Storage Layout (STM32F4 / H7)

When an STM32F4/H7 Ferrox transmitter is mounted via **`Radio Setup -> USB Storage`** (USB Mass Storage Class `0x08/0x06/0x50`, Bulk-Only Transport), the microSD card's FAT16/FAT32 partition is exposed as a standard removable disk:

| Path | Contents |
| :--- | :--- |
| `/MODELS/M01.FXM` .. `/MODELS/M20.FXM` | Exported 768-byte portable model backups (`FXM3`) |
| `/MODELS/RADIO.FXR` | Exported 168-byte portable radio settings backup (`FXR3`) |
| `/SOUNDS/<lang>/SYSTEM/*.wav` | EdgeTX 2.x compatible 16-bit mono PCM voice packs |
| `/FIRMWARE/*.bin` | EdgeTX SD Bootloader (`-sd.bin`) & Multi-Module (`MPM`) firmware images |

> [!NOTE]
> On SD-backed transmitters without an onboard I2C EEPROM (RadioMaster Pocket, Boxer, Zorro, TX12), Ferrox stores its live 16 KB virtual EEPROM in a pre-partition raw gap (`LBA 256..287`) before Partition 1. USB Mass Storage strictly write-protects LBA 0 and all sectors preceding Partition 1 so host operating systems cannot corrupt live radio storage.

---

## 2. Portable Framing Envelope (8-Byte Header)

Every `.fxm` and `.fxr` file uses a board-independent 8-byte little-endian header followed by the exact `#[repr(C)]` `SCHEMA_VERSION = 3` struct payload:

| Offset | Size | Type | Description |
| :---: | :---: | :--- | :--- |
| `0` | 4 B | `[u8; 4]` | ASCII magic: `"FXM3"` (`ModelConfig`) or `"FXR3"` (`RadioConfig`) |
| `4` | 2 B | `u16` LE | Payload byte length: `760` (`0x02F8`) for `FXM3`, `160` (`0x00A0`) for `FXR3` |
| `6` | 2 B | `u16` LE | Canonical **CRC-16/CCITT-FALSE** over `payload[0..len]` (poly `0x1021`, init `0xFFFF`, no reflection, no final XOR; check vector `"123456789"` = `0x29B1`) |
| `8` | `len` B | `[u8]` | Raw little-endian `ModelConfig` (760 B) or `RadioConfig` (160 B) |

- **Total file sizes:** `.fxm` = **768 bytes**; `.fxr` = **168 bytes**.
- **Cross-transmitter portability:** Canonical `CRC-16/CCITT-FALSE` is always used in `.fxm`/`.fxr` files regardless of the transmitter's internal EEPROM CRC polynomial. On import, Ferrox automatically resolves `rf_protocol` to a protocol supported by the target radio, clamps fields to valid bounds, and preserves local stick/pot calibration on `.fxr` restores (unless `raw` restore is requested).

---

## 3. `ModelConfig` Payload (`760` Bytes, `FXM3`)

All multi-byte integers are **little-endian** (`#[repr(C)]`, 4-byte aligned, `size_of == 760`). Field definitions live in [`crates/ferrox-core/src/storage.rs`](../crates/ferrox-core/src/storage.rs).

| Payload Offset | Size | Type | Field | Notes |
| :---: | :---: | :--- | :--- | :--- |
| `0` | 4 B | `u32` | `rx_id` | Bound AFHDS 2A receiver ID |
| `4` | 4 B | `u32` | `channel_reverse` | Bitmask for CH1..CH18 (`bit i = 1` reversed) |
| `8` | 4 B | `u32` | `motor_mask` | Bitmask for motor safety channels (default `1 << 2` = CH3) |
| `12` | 4 B | `u32` | `bidir_mask` | Bitmask for bidirectional motors (neutral `1500 us`) |
| `16` | 10 B | `[i16; 5]` | `gvars` | Global Variables GV1..GV5 (`-1000..=1000`) |
| `26` | 8 B | `[i16; 4]` | `multiswitch_addresses` | CRSF MultiSwitch slot addresses (`-1` = disabled) |
| `34` | 2 B | `u16` | `timer_secs` | Timer 1 target seconds (`0` = count-up, `1..=3600` = countdown) |
| `36` | 2 B | `u16` | `failsafe_thr` | Failsafe throttle pulse (`850..=2150 us`) |
| `38` | 2 B | `u16` | `servo_rate_hz` | AFHDS 2A servo rate (`50..=400 Hz`) |
| `40` | 18 B | `[TimerConfig; 3]` | `timers_ext` | Timers 2..4 (`secs: u16, start_src: u8, stop_src: u8, reset_src: u8, flags: u8`) |
| `58` | 10 B | `[u8; 10]` | `name` | Space-padded 10-character ASCII model name |
| `68` | 1 B | `u8` | `model_type` | `0`: Airplane, `1`: Glider, `2`: Heli, `3`: Quad, `4`: General, `5`: Baitboat |
| `69` | 1 B | `u8` | `rf_protocol` | `0`: AFHDS 2A, `1`: CRSF, `2`: CC2500, `3`: DSM, `4`: MPM |
| `70` | 1 B | `u8` | `rf_module_target` | `0`: Internal, `1`: External Bay |
| `71` | 1 B | `u8` | `rf_power` | AFHDS 2A TX power index (`0..=3`) |
| `72` | 1 B | `u8` | `crsf_baud` | CRSF baud index (`0..=7`) |
| `73` | 1 B | `u8` | `crsf_half_duplex` | `0`: Full-duplex, `1`: S.Port Pin 5 half-duplex |
| `74` | 1 B | `u8` | `crsf_arm_mode` | `0`: CH5 arming, `1`: Switch arming (ELRS 4.0) |
| `75` | 1 B | `u8` | `dsm_sub_proto` | DSM sub-protocol (`0..=3`, bit 7 = native serial) |
| `76` | 1 B | `u8` | `mpm_rx_num` | MPM/CC2500 receiver number (`0..=15`) |
| `77` | 1 B | `u8` | `mpm_range_check` | Transient range-check flag (cleared on load) |
| `78` | 1 B | `i8` | `mpm_freq_tune` | CC2500/MPM fine frequency tune (`-127..=127`) |
| `79` | 1 B | `u8` | `rx_out_mode` | AFHDS 2A PWM/PPM or MPM sub-protocol index |
| `80` | 1 B | `u8` | `rx_serial_proto` | AFHDS 2A i-BUS/S.BUS or MPM sub-type index |
| `81` | 1 B | `u8` | `failsafe_mode` | `0`: Hold, `1`: Custom, `2`: NoPulse, `3`: Receiver |
| `82` | 1 B | `u8` | `failsafe_timeout` | Failsafe timeout in `0.1 s` units (`10..=50`) |
| `83` | 1 B | `u8` | `arm_switch` | Arm switch condition ID (`0` = none) |
| `84` | 1 B | `u8` | `sd_log_mode` | SD logging trigger (`0`: Off, `1`: Armed, `2..`: switch) |
| `85..89` | 4 B | `[u8; 4]` | `timer_source`, `timer1_stop_src`, `timer1_reset_src`, `timer1_flags` | Timer 1 triggers & flags |
| `89..94` | 5 B | `[u8; 5]` | `vario_switch`, `vario_climb_deadband`, `vario_sink_deadband`, `vario_sink_mode`, `vario_motor_mute` | Variometer parameters |
| `94` | 4 B | `[u8; 4]` | `telem_slots` | Custom telemetry tile sensor IDs (slots 1..4) |
| `98` | 4 B | `[i8; 4]` | `trims` | Roll, Pitch, Throttle, Yaw trim steps (`-25..=25`) |
| `102` | 4 B | `[u8; 4]` | `trim_map` | Physical trim axis mapping |
| `106` | 1 B | `u8` | `trim_mode` | `0`: Normal, `1`: Throttle trim enabled, `2`: Extended |
| `107..117` | 10 B | `u8` + `[u8; 9]` | `thr_curve_pts`, `thr_curve` | 5/7/9-point throttle curve (`0..=100%`) |
| `117..128` | 11 B | `SoaringConfig` | `soaring` | F5J / DLG soaring configuration |
| `128..616` | 488 B | Q10 Mixer v2 | `channels[18]`, `input_mods[4]`, `mixers[4]`, `chan_mods[4]`, `mixes[32]`, `logical_switches[8]` | Endpoints, subtrim, D/R, expo, 32 free mixes (`8 B` each), 8 logical switches (`6 B` each) |
| `616..652` | 36 B | MultiSwitch | `multiswitch_momentary[4]`, `multiswitch_labels[4][8]` | CRSF MultiSwitch button config & label preset IDs |
| `652..692` | 40 B | Telemetry & Failsafe | `telem_reset_src`, `rssi_warn_low`, `rssi_warn_crit`, `afhds2a_one_way`, `crsf_rx_num`, `failsafe_flags`, `failsafe_channels[16]` | Telemetry alarms, 1-way mode, ELRS Model Match ID, 16-ch custom failsafe pulses |
| `692..760` | 68 B | `[u8; 68]` | `_reserved` | Zero-initialized v1.x extension tail (preserve unknown bytes on round-trip) |

---

## 4. `RadioConfig` Payload (`160` Bytes, `FXR3`)

All multi-byte integers are **little-endian** (`#[repr(C)]`, 4-byte aligned, `size_of == 160`):

| Payload Offset | Size | Type | Field | Notes |
| :---: | :---: | :--- | :--- | :--- |
| `0` | 4 B | `u32` | `magic` | `0x4653_4B59` (`"FSKY"`) |
| `4` | 4 B | `u32` | `version` | `5` (`CONFIG_VERSION`) |
| `8` | 32 B | `[ChannelCalib; 4]` | `sticks` | `min, center, max, _pad` (`u16` each) for Roll, Pitch, Throttle, Yaw |
| `40` | 66 B | `[PotCalib; 11]` | `aux_pots` | `min, center, max` (`u16` each) for SA..SD, VRA..VRB, VRC..VRG |
| `106` | 2 B | `u16` | `servo_rate_hz` | Default servo rate (`50..=400 Hz`) |
| `108` | 1 B | `u8` | `active_model` | Active model index (`0..=19`) |
| `109..121` | 12 B | `u8` fields | `audio_enabled`, `backlight_timeout`, `backlight_brightness`, `vbat_warn_deci`, `lcd_contrast`, `usb_mode`, `ext_module_pwr`, `tone_style`, `rx_out_mode`, `rx_serial_proto`, `ext_switches`, `ext_adc` | System & hardware settings |
| `121` | 11 B | `[u8; 11]` | `adc_modes` | `AdcInputMode` (`0..=7`) per auxiliary analog input |
| `132` | 1 B | `u8` | `stick_mode` | `0`: Mode 1, `1`: Mode 2, `2`: Mode 3, `3`: Mode 4 |
| `133..144` | 11 B | `u8` fields | `trainer_config`, `rear_left_func`, `rear_right_func`, `touch_disabled`, `j4_sg_sh_en`, `switch_beep`, `gimbal_type`, `stick_invert_mask`, `voice_cfg`, `voice_interval`, `unit_system` | Trainer, switch/gimbal polarity, audio/voice, units (`0`: Metric, `1`: Imperial) |
| `144` | 2 B | `u16` | `aux_invert_mask` | Per-input `NORM`/`REV` bitmask |
| `146` | 1 B | `u8` | `func_sw_mode` | `0`: 6-Pos, `1`: Momentary, `2`: 2-Pos Latch |
| `147` | 1 B | `u8` | `beep_volume` | `0` = default (50%), `1..=10` = 10%..100% |
| `148..160` | 12 B | `[u8; 12]` | `_reserved` | Zero-initialized v1.x extension tail (preserve unknown bytes on round-trip) |

---

## 5. Third-Party Tool Guidance (e.g., `edgetx-workbench.org`)

1. **Preserve unknown `_reserved` tail bytes** when round-tripping an `.fxm` or `.fxr` file so v1.x extension fields remain intact across firmware point releases.
2. **Recompute `CRC-16/CCITT-FALSE`** over `bytes[8..]` and write it little-endian to `bytes[6..8]` after editing any payload field.
3. **Never touch raw pre-partition sectors** — only read/write normal files inside the FAT16/FAT32 `/MODELS/` directory on the mounted USB Mass Storage volume.
