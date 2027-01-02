# Changelog

All notable changes to the `ferrox` project (unifying `flysky-i6s-rs` and `flysky-i6x-rs`) will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.1.0-rc.1] - 2027-01-01

First release candidate for Ferrox `v1.1.0`. Adds STM32F205 hardware support and 8 new targets, FrSky ISRM PXX2 & unified receiver configuration, USB Mass Storage mode & portable FXM3/FXR3 backups, high-speed CRSF bauds, expanded telemetry/F5J HUD, and core STM32F4 HAL stability fixes. No EEPROM schema migration (`SCHEMA_VERSION = 3` unchanged).

### Added
- **STM32F205 120 MHz HAL & 8 New Targets**: Added STM32F205 HAL and legacy targets (FrSky Taranis X9D+, Q X7, X9 Lite, X9 Lite S; RadioMaster TX12; Jumper T12, T-Lite) plus Jumper T-Lite V2 (STM32F407).
- **FrSky ISRM PXX2 & Unified RX Configuration (#65, #68)**: Added FrSky internal ISRM PXX2 protocol, ACCESS RX pin channel mapping editor, and unified receiver configuration framework for FrSky ACCESS, Gyro Suite, and HoTT.
- **USB Mass Storage Mode & Portable Backups (#79, #86)**: Added STM32F4 USB Mass Storage (MSC) mode with PA9 VBUS detection and `USB CONNECTED` mode selector popup, plus portable FXM3/FXR3 model and radio backup/restore via USB CLI and microSD.
- **Unified Per-Channel Failsafe Menu (#70)**: Added a unified per-channel failsafe editor across all RF protocols.
- **High-Speed CRSF Bauds (#84)**: Added 2.25M, 3.75M, and 5.25M CRSF UART baud rates with `OVER8` support (capped at exact 3.75M on STM32F205).
- **Telemetry Dashboard, Flight View & Timers 1–4 (#76, #88)**: Added Timers 1–4, session min/max tracking, 6- and 8-tile telemetry layouts, Flight View, and configurable startup page.
- **F5J Competition HUD (#77, #87)**: Added dedicated F5J competition HUD with native 11×19 font and touchdown bonus prompt.
- **Voice & Audio Controls (#85)**: Added EdgeTX named unit prompts, independent `Vario Vol`, and pot master volume control.
- **UI Walkthrough & Hardware Docs (#89, #94)**: Added ASCII UI walkthrough (`docs/UI_WALKTHROUGH.md`) with per-Stick-Mode calibration step-2 labels and updated `docs/USER_GUIDE.md`.

### Fixed
- **DSM Forward Programming over MULTI-Module (#93)**: Framed FP commands as a single 27+7 byte MULTI frame with real `0x70 | len` payload length, queued commands while module firmware < 1.3 or buffer-full (`0x80`), kept MPM FP timers ticking while busy, added an unsupported-firmware notice, and hid `[Forward Prog]` on Native 125k serial. *(Host-tested; real Spektrum RX hardware verification pending.)*
- **STM32F4 Soft-Power Shutdown & Calibration (#80)**: Debounced power-button release, masked IRQs and stopped SysTick before dropping `PWR_ON`, turned off backlight/RF and fed IWDG during shutdown, flushed 100% shutdown progress bar, and matched calibration step-2 stick labels to the configured Stick Mode (Modes 1–4).
- **Per-Board Hardware Parity (#79, #80)**: Fixed STM32F4 OTG_FS attach/init order, EP0 stall recovery, and SD CMD9 capacity read; aligned battery dividers and X9D+ 2019 HAL pins with EdgeTX; set 1S battery warning range and skipped floating S1/S2 ADC scan on T-Lite; set `HAS_ROTARY_ENCODER = false` on button-only F205 targets.

## [1.0.1] - 2027-01-01

Bugfix patch release addressing STM32F4 ADC channel glitching and RadioMaster TX12 stick/trim polarity.

### Fixed
- **STM32F4 ADC Channel Glitching & Servo Twitching (#91)**: Increased STM32F4 ADC sample time to 480 cycles across all channels, added 4× circular DMA oversampling with a trimmed-mean spike filter (`trimmed_mean_4`, discarding min/max outliers), added RM0090 `t_STAB` delay before `SWSTART`, and added `ADC_SR.OVR` DMA re-sync recovery.
- **RadioMaster TX12 Aileron/Elevator Inversion (#90)**: Aligned `Tx12Hal::STICK_INVERT` (`[false, true, false, true]`) with `PocketHal`/`ZorroHal` so Aileron and Elevator stick movement matches trims and the P1/P2 channel monitor.

## [1.0.0] - 2026-12-25

First stable production release of Ferrox across STM32F072 / APM32F072 (FlySky FS-i6X, FS-i6S, Turnigy i6S, Turnigy Evolution) and STM32F407 / STM32F405 (RadioMaster, Jumper, FrSky, RadioLink) transmitters. Consolidates all work from `v1.0.0-rc1` through `v1.0.0-rc16` plus final pre-release fixes below.

### Fixed
- **FrSky Q X7 ACCESS Mirrored Display (#68)**: Enabled `LCD_HORIZ_INVERT = true` (`ST7567` `MX=1` + 4-column offset) on `Qx7Hal` to match EdgeTX `x7` / `x7access` display orientation.
- **APM32F072 System Memory DFU Jump (#69)**: Jump to `0x1FFFC800` on APM32F072 clones so software DFU reboot works reliably on FlySky FS-i6X and FS-i6S clone MCUs.

### Changed
- **Documentation Sync**: Updated `README.md`, `CHANGELOG.md`, `TODO.md`, `CONTRIBUTING.md`, and `docs/` to match `SCHEMA_VERSION = 3`, 85-protocol MPM / 16-protocol CC2500 tables, `USART3` internal RF routing on T-Pro V2 and T12, and USB-UART passthrough. Removed stray scratch files.

## [1.0.0-rc16] - 2026-12-18

### Added
- **Hardware Support Matrix & Board Parity (#63, #64)**: Added `docs/HARDWARE_SUPPORT.md` (Verified vs. Experimental targets), wired 6-button function arrays (`SW1..SW6` / Boxer `6P`) with `6-POS` / `MOMENT` / `LATCH` modes, expanded `Radio Setup -> INPUT MODES` to list every physical switch and pot on `ActiveBoard` with `NORM`/`REV` direction reverse, and drove the RadioMaster GX12 8-LED WS2812 switch strip on `PA8` (`TIM1_CH1` + `DMA2_Stream5`).
- **Expanded MPM/CC2500 Catalog & DSM Forward Prog over MPM (#65)**: Expanded the MPM catalog to 85 protocols (16 on CC2500) matching upstream v1.3.4+, added `ProtoValid` status reporting, extended MPM bind timeouts, and enabled Spektrum Forward Programming over 4-in-1 MPM in `DSMX`/`DSM2` modes.
- **Beep Volume Control & Touch Trim Page**: Added independent `Beep Vol` control in Radio Setup and a blind-tappable 3x2 Touch Trim dashboard page on FS-i6S and Turnigy Evolution.
- **AFHDS 2A 1-Way Mode & F0 UART Hardware Inversion**: Added 1-way AFHDS 2A mode (`FS-A3`), hardware UART TX/RX inversion on STM32F0 for external MPM/DSM bays, and a status-bar PPM indicator.

### Fixed
- **Jumper T-Pro V2 & T12 Internal RF Routing (#63)**: Routed internal RF on T-Pro V2 and T12 to `USART3` (`PB10`/`PB11`, `PC6` power) and fixed custom STM32F4 feature-gate builds.
- **Telemetry, Units & Alarms (#61, #62)**: Decoded signed ELRS `1RSS`/`2RSS`/`TRSS` dBm values, exposed Multi/FrSky `TRSS dB` and `TQLY %` in Telem Dash Setup, filtered selectable sensors by active RF protocol, added auto-zeroed GPS altitude (`GAlt`) and Metric/Imperial units, reduced low-RSSI alarm debounce to 500 ms, added status-bar RX link bars, and gated the CRSF MultiSwitch dashboard page to CRSF models.
- **ELRS GemX Menu & FlySky Fixes (#67)**: Fixed ELRS GemX configurator menu reload and `RX Num` Model Match, fixed i-BUS sensor parsing and FS-iA10B RSSI stability, and fixed FS-i6S/Evolution Ail/Ele polarity, USB charging standby, and Evolution USB HID reliability.

## [1.0.0-rc15] - 2026-12-09

### Added
- **USB-UART Serial Passthrough & On-Radio SD MPM Flasher (#58)**: Implemented direct PAC STM32F4 OTG_FS USB driver, USB CDC-ACM to RF UART passthrough (`usb-passthrough` feature), and on-radio microSD STK500 Multi-Module flashing.
- **Storage Schema v3 & Turnigy Evolution Support**: Added `SCHEMA_VERSION = 3` with 1-byte MultiSwitch preset labels (+101 B reserved tail) and automatic `v2 -> v3` migration; added unified Turnigy i6S and auto-detected Turnigy Evolution support in `ferrox-i6s`.
- **Full RF Protocol Completion**: Added CRSF `0x3A` dynamic sync, `0x32` Model Match, `crsf-full`/`crsf-lite` profiles (`FLOAT`/`STRING` editing), native 125k 8N1 DSM serial TX mode with full Spektrum telemetry, AFHDS 2A configurable failsafe / i-BUS current & GPS telemetry / Range Test, and MPM/CC2500 sub-protocol selectors with motor-mask failsafe.
- **Universal Logical Switch Pickers (#46)**: Enabled `L1..L8` across mixer, timer, arm, and telemetry triggers, and added `STKY` and `EDGE` logical switch functions.

### Fixed
- **STM32F0 & STM32F4 Hardware Audit**: Applied USB `EP2 OUT` NAK flow control, `ADC` `CHSELR`/`SMPR2` fixes, 1-wire CRSF half-duplex routing on F0, `A7105` `GIO2` sleep masking, `TIM1` buzzer idle polarity, Q X7 polarity fixes, 64-bit division removal, `ModelConfig::sanitize()` hardening, and RF silencing during SD MPM flashing.
- **F072 128 KB Flash Headroom**: Gated CRSF, MPM/CC2500, and `usb-passthrough` code paths and moved `CONFIG_ENGINE` to `.bss` so FS-i6S/FS-i6X builds fit cleanly inside 128 KB Flash.

## [1.0.0-rc14] - 2026-12-01

### Added
- **Outputs Screen, EdgeTX WAV & Configurable Link Alerts (#51, #53, #54)**: Added the Outputs screen (subtrim, endpoints, reverse), expanded EdgeTX WAV callouts, added configurable low/critical RSSI/LQ thresholds, switch-selectable telemetry reset and altitude zeroing, MPM DSM telemetry decoding, and FS-i6S touch-to-toggle MultiSwitch support.

## [1.0.0-rc13] - 2026-11-24

### Added
- **MPM Failsafe & Telemetry Reconnect**: Added Failsafe and `FS Thr` settings to MPM/CC2500 Protocol Setup, Multi v1.3+ byte-26 flags, FrSky D16 bind options, `ThC` source naming, telemetry reconnect chime, and `internal-*` feature implications on STM32F4.

### Fixed
- **STM32F4 External Bay & Audio Stability (#45, #47, #48)**: Added inverted `TIM8_CH1` soft-serial TX for external MPM/DSM bays, `USART2` `ONEBIT` + `RXNEIE` ring buffer, `PE12` amp mute warm-up lead-in, and eliminated RC dropouts during voice and menu I/O.
- **Mixer, Timer & F5J Polish**: Renamed menu labels to `Mixer` / `Channels`, fixed timer latch and arm gating, unified horizontal roller edit polarity, and updated F5J timer steps to 10 s with the `ZOOM` phase label.

## [1.0.0-rc12] - 2026-11-21

### Added
- **Division-Free ±1024 Q10 Fixed-Point 11-Stage Mixer Engine (`crates/ferrox-core/src/mixer/`, `curve.rs`)**: Replaced the monolithic mixer with modular `fx`, `sources`, `switches`, `predefined`, and `pipeline` modules. Eliminated runtime divisions in curves/expo, added symmetric `to_us` / `to_crsf` conversion, proportional pair saturation, and a static `PredefMixer` registry (`Delta`, `VTail`, `Flaperon`, `DiffThrust`, `Tank`, `MTail`, `Crow`).
- **Tank Mixer & `AUX_SOURCES` Stick Parity (#38, #40)**: Folded PR #38 tracked-vehicle mixer (`MixerKind::Tank` with reverse-steering inversion) into `mixer/predefined.rs` and added primary stick sources (`Ail/Ele/Thr/Rud`, `ThC = 58`) to `AUX_SOURCES` across all 11 STM32F4 boards.
- **CRSF MultiSwitch `Set4` & Non-Blocking UART TX (#37) (`crsf/protocol.rs`, `multiswitch.rs`, `hal.rs`, `uart.rs`)**: Added CRSF `0x32`/`0xA1` double-CRC (`0xBA`/`0xD5`) `Set4` frame builder, `MultiSwitchController` (4×8 switch banks, momentary/toggle modes, non-blocking retry, `--features multiswitch`), and `SerialPort::try_write_bytes()` / `tx_error_count()` / `rx_byte_count()`.
- **Declarative RF/UART Board Profiles & Diagnostic Page (#45, #47, #48) (`board/mod.rs`, `qx7_family.rs`, `uart.rs`, `ferrox-stm32f4/src/uart.rs`, `diag.rs`)**:
  - Added `BayConnectorKind` (`Jr5Pin`, `Nano8Pin`, `AuxHeader`) and `InternalModuleKind` (`Elrs`, `Cc2500`, `Mpm`, `Afhds2a`, `None`) with OEM build feature overrides (`internal-elrs`, `internal-cc2500`, `internal-mpm`).
  - Replaced `baud_idx` heuristics in `Stm32f4SerialPort` with host-tested `resolve_serial_route()` and `SerialPort::configure_route()`.
  - Added on-radio **`System -> Diagnostics -> RF / UART`** page displaying bay connector, internal module, active USART/duplex, baud/framing, and live `RXB`/`TXE` counters.
- **Dedicated `rf/cc2500.rs` & Table-Driven `rf/mpm.rs` Catalogs**: Fully separated 13 genuine TI CC2500 protocols (`Cc2500Protocol`) from 25 4-in-1 MPM protocols (`MpmProtocol`) with automatic 27-byte extended frame support for MULTI IDs `>= 64`.

### Changed
- **Clean `SCHEMA_VERSION = 2` Storage Layout (`storage.rs`)**: Upgraded to `SCHEMA_VERSION = 2` (`RadioConfig` 160 B, `ModelConfig` 760 B, exact 768 B model slot fit), embedding Mixer v2 and MultiSwitch banks while dropping ~400 lines of legacy v1 migration shims.
- **Documentation Prune & `USER_GUIDE.md` Streamlining**: Removed obsolete pre-`v1.0.0-rc1` docs (`HAL_ABSTRACTION_PLAN.md`, `FIRMWARE_COMPARISON.md`, `ROADMAP.md`, `CRSF_PROTOCOL_SPEC.md`), updated technical docs for `SCHEMA_VERSION = 2` / Q10 mixer / multi-board RF/UART matrix, and streamlined `docs/USER_GUIDE.md` from 807 to ~210 crisp lines.

### Fixed
- **Safety-After-Reverse Throttle Interlock (`mixer/pipeline.rs`)**: Applied unidirectional (`988 µs`) and bidirectional (`1500 µs`) safety overrides *after* channel reversing so reversing CH3 never outputs `2012 µs` when disarmed.

## [1.0.0-rc11] - 2026-11-19

### Added
- **STM32F4 Full External JR/Nano Bay Bus Support (#45) (`crates/ferrox-stm32f4/src/uart.rs`, `descriptor.rs`, `lib.rs`)**: Renamed `PocketSerialPort` to `Stm32f4SerialPort` and implemented all 5-pin JR/Nano bay configurations:
  - **External CRSF Half-Duplex (Pins 3, 4, 5 `S.Port`):** `USART2` (`PD5` TX / `PD6` RX, APB1 42 MHz) with hardware `PD4` (`TELEMETRY_DIR_GPIO`) TX/RX direction toggling (`TELEMETRY_DIR_TX_HIGH` per board) and zero DMA conflict with `DAC1` audio.
  - **External CRSF Full-Duplex (Pins 1, 2, 3, 4):** `USART6` (`PC6` TX / `PC7` RX) with DMA2 Stream 1 RX.
  - **External 4-in-1 MPM / CC2500 / DSM (Pin 1 TX + Pin 5 RX):** Split `USART6` TX (`PC6`, 100k 8E2) + `USART2` RX (`PD6`, `PD4` held in RX mode).
- **MULTI-Module Naming & Separate `CC2500` vs. `MPM 4-in-1` Sub-Protocol Lists (#47) (`rf/mpm.rs`, `setup.rs`)**: Added `FrSkyX2` / `FrSkyX2 LBT` (D16 V2, MULTI ID 64), adopted standard MULTI-Module names (`FrSkyX`, `FrSkyX LBT`, `FrSkyX2`, `FrSkyX2 LBT`, `FrSkyD`, `HoTT`, `SFHSS`, `AFHDS2A`, `AFHDS`, `DSMX`, `Corona`, `Hitec`), and filtered `CC2500` to native CC2500 protocols while `MPM 4-in-1` exposes the full 4-in-1 set.

### Fixed
- **MPM 100k 8E2 Baud Index Mismatch (`rf/mpm.rs`)**: Pointed `mpm::BAUD_IDX_MULTI_100K_8E2` at `crate::uart::BAUD_IDX_MULTI_100K_8E2` (`5` = 100,000 baud 8E2) instead of stale duplicate `4` (1.875 Mbaud 8N1).
- **`MPM 4-in-1` Resetting to `CRSF` on Reboot (#47) (`board/mod.rs`, `storage.rs`)**: Added `RfProtocol::MAX_VALUE` and replaced the hardcoded `m.rf_protocol > 3` bound in `ModelConfig::sanitize()`.
- **In-Menu Binding UX for `CC2500` / `MPM` (#47) (`setup.rs`)**: Clicking `[Bind Receiver]` now toggles binding in-place (`[Binding... (OK)]`) instead of closing Protocol Setup, and automatically stops bind mode when exiting the menu.

## [1.0.0-rc10] - 2026-11-18

### Added
- **`CC2500` vs. `4-in-1 (MPM)` Protocol & Build Feature Split (`crates/ferrox-core/Cargo.toml`, `boards/ferrox-f4/Cargo.toml`, `board/mod.rs`, `qx7_family.rs`, `runtime.rs`, `setup.rs`)**: Separated single-chip `CC2500` (`rf-cc2500`) and full `4-in-1 Multi-Protocol Module` (`rf-mpm`, `RfProtocol::Mpm = 4`) into distinct selectable protocols and Cargo features with zero EEPROM migration.
- **Dual-Module UART UI Parity & Dynamic `DEFAULT_PROTOCOL` (`setup.rs`, `qx7_family.rs`)**: Exposed `"Module: Internal / External (Bay)"` selection across `CRSF`, `CC2500`, `MPM 4-in-1`, and `DSM`, and derived `DEFAULT_PROTOCOL` from `SUPPORTED_PROTOCOLS[0]` so single-protocol custom builds automatically default to their compiled-in protocol.

### Fixed
- **False `"LINK ACTIVE!"` Shutdown Warning on CRSF/ELRS (#44) (`crsf/mod.rs`, `crsf/protocol.rs`)**: Stopped marking `TELEMETRY.connected = true` on TX-only `ELRS_STATUS` heartbeats and required `uplink_link_quality > 0` in `LINK_STATISTICS` to report an active RX link.
- **Vario Switch Assignment & Preview (#43) (`ui/menu/screens/model.rs`, `runtime.rs`)**: Added `[...]` edit brackets on the `Switch:` row in `VARIO SETUP` and respected `sw_active` during `VARIO SETUP` preview so users can test their assigned switch live.
- **Channel Assignments Resetting from `None` on Reboot (`storage.rs`)**: Removed the `aux_channels[0..6] == [0; 6]` overwrite in `ModelConfig::sanitize()` that clobbered intentional `None` (`0`) channel assignments after power cycling.
- **Mode 1 Trim Mapping, STM32F4 Trim Direction & Zorro Trim Beeps (`trim.rs`, `runtime.rs`, `ferrox-stm32f4/src/keys.rs`, `buzzer.rs`)**: Passed active `StickMode` into `TrimController::update()` so trims follow `Mode 1..4`, fixed inverted STM32F4 trim bit polarity (`Inc` on even bits, `Dec` on odd bits), and bumped `trim_step` tone duration to `65 ms` for Zorro speaker amp wake-up.

## [1.0.0-rc9] - 2026-11-18

### Added
- **Dual-Module UART Hardware Routing (`crates/ferrox-stm32f4/src/uart.rs`, `descriptor.rs`)**: Implemented dynamic hardware UART and DMA multiplexing between internal RF modules (`USART1` on `PB6`/`PB7` via `DMA2 Stream 2 Channel 4`, energized by `INT_RF_PWR` on `PC4`) and external module bays (`USART6` on `PC6`/`PC7` via `DMA2 Stream 1 Channel 5`, energized by `EXT_RF_PWR` on `PD8`).
- **Module Route Selection in Model Setup (`crates/ferrox-core/src/ui/menu/screens/setup.rs`, `storage.rs`)**: Exposed dynamic `"Module: Internal"` vs. `"Module: External (Bay)"` route selection for boards equipped with external bays (`HAS_EXTERNAL_MODULE_BAY = true` on `qx7_family`), persisting to bit 6 of model configuration header without EEPROM layout migration.
- **Runtime Route Synchronization (`crates/ferrox-core/src/runtime.rs`, `hal.rs`, `uart.rs`)**: Added `SerialPort::set_port_route()` abstraction invoked during flight execution loop to automatically select baud rate, duplex mode, and active UART hardware transceiver per model.

### Changed
- **CI / Release Workflow (`.github/workflows/ci.yml`)**: Renamed rolling pre-release tag from `dev-nightly` to `dev-latest` to avoid misleading temporal implications on continuous builds.

## [1.0.0-rc6] - 2026-11-14

### Fixed
- **STM32F4 Battery Warning Range (`crates/ferrox-core/src/board/qx7_family.rs`, `storage.rs`, `setup.rs`)**: Added board-specific `VBAT_WARN_MIN_DECI` / `MAX_DECI` / `DEFAULT_DECI` bounds to `BoardProfile`, setting `5.8V..8.0V` (default `6.6V`) for 2S/NiMH STM32F4 radios while preserving `4.0V..5.0V` on FS-i6S/FS-i6X.
- **STM32F4 Return Long-Press Timer Reset (`crates/ferrox-core/src/runtime.rs`, `qx7_family.rs`)**: Added `ALLOW_CANCEL_HOLD_TIMER_RESET` to `BoardProfile` and disabled it on `Qx7FamilySpec` so long-pressing Return/`EXIT` on the dashboard no longer resets flight timers.
- **STM32F4 Rotary Encoder Debounce & Value Editing (`crates/ferrox-stm32f4/src/keys.rs`, `crates/ferrox-core/src/ui/menu/mod.rs`)**: Added a quadrature accumulator (`enc_acc`, `±2` threshold) to cancel contact bounce, and fixed `MenuController::update` so consecutive-frame rotary pulses are not dropped and do not trigger button-hold auto-repeat.

## [1.0.0-rc5] - 2026-11-14

### Added
- **Standalone SD Telemetry Logging (`sd-logging`)**: Decoupled `TelemetryLogger` from `voice-audio` into its own `sd-logging` Cargo feature (enabled on all STM32F4 boards, `SD` tag in System Info) and added an `SD Log:` setting (`OFF`, `ARMED`, or physical/logical switch) directly in **Model Setup** (`crates/ferrox-core/src/ui/menu/screens/model.rs`, `crates/ferrox-core/src/storage.rs`, `crates/ferrox-core/src/runtime.rs`).

### Fixed
- **STM32F4 Variometer Tone (`crates/ferrox-stm32f4/src/buzzer.rs`)**: Stopped `DacToneBuzzer::on()` from unconditionally writing `TIM5.EGR = 1` on every tick when `TIM5` is already running, preventing counter/phase resets that chopped or silenced variometer tones on the speaker.

## [1.0.0-rc4] - 2026-11-14

### Added
- **Multi-Protocol Module (MPM) 100k 8E2 Link (`crates/ferrox-core/src/rf/mpm.rs`)**: Wired 100,000 baud 8E2 UART transport, FrSky S.Port / Graupner HoTT telemetry decoding, CC2500 HoTT & FrSky LBT options, RX Num, Freq Tune, and Range Check; enabled `rf-cc2500` by default on `ferrox-i6s` and `ferrox-i6x`.
- **Programmable Logical Switches (`L1..L8`)**: Added `logical-switches` feature with 8 programmable logical switches and menu editor (`crates/ferrox-core/src/mixer.rs`, `crates/ferrox-core/src/ui/menu/screens/mixer.rs`).
- **Soaring Enhancements**: Added V-Tail/M-Tail roll-assist, crow switch, F3K throw, and F5J score display (`crates/ferrox-core/src/soaring/`).
- **Voice Audio Enhancements**: Added configurable voice volume, callout repeat interval, F5J/timer voice cues, and selectable EdgeTX voice pack language folder (`/SOUNDS/<lang>/`) in Radio Setup (`crates/ferrox-core/src/audio/mod.rs`).
- **GX12 & SD Telemetry Logger**: Implemented GX12 PCA9555/SSD1309/power drivers (`crates/ferrox-stm32f4`) and wired background SD `TelemetryLogger` (`crates/ferrox-core/src/runtime.rs`).
- **System Info & Build**: Added compile-time enabled features line to System Info, exposed individual selectable Cargo features on `boards/ferrox-i6s` and `boards/ferrox-i6x`, and consolidated STM32F4 targets into `boards/ferrox-f4`.

### Fixed
- **STM32F0 UART & CRSF Configurator**: Prevented `I6X_TX_BUSY` timeout wedge in `uart.rs` and auto-started device discovery (`crsf::start_config()`) when opening the CRSF setup menu.
- **RadioMaster Zorro**: Flipped roller direction, prevented `RTN` long-press menu exit from resetting timer, fixed `TELE` key, `SE..SH` display, 2S battery voltage divider, stick mode in Analog Diag, and build script commit hash output.
- **FlySky FS-i6S & UI**: Restored full 7-byte FT6236 touch packet driver without gating on `TOUCH_INT` (`PC12`), fixed `AUX_SOURCES` mapping, right-aligned `[ESC]`-only footers, renamed `Aux Channels` to `Channels`, and shifted Channel Monitor rows down 1px.
- **GX12 Hardware Hardening**: Added `I2C2` `STOP`/`POS`/`AF` error recovery, set `I2C2_TRISE = 14`, and set `BSRR` before `MODER` in `PinDef::enable_clock_and_output`.

## [1.0.0-rc3] - 2026-11-10

### Added
- **RadioMaster Pocket Hardware Bring-Up & EdgeTX SD Bootloader Dual-Boot**:
  - Automated linker script generation in `boards/ferrox-pocket/build.rs` switching memory layout between direct DFU (`0x08000000`, 512 KB) and the stock EdgeTX SD card bootloader (`0x08008000`, 480 KB) via `CARGO_FEATURE_EDGETX_BOOTLOADER`.
  - Bare-metal SPI2 microSD card block driver in `crates/ferrox-stm32f4/src/sdcard.rs` (`CMD0`, `CMD8`, `ACMD41`, `CMD58`, `CMD17`, `CMD24`) on `PB12` CS, `PB13` SCK, `PB14` MISO, `PB15` MOSI, `PD9` Card Detect.
  - Hybrid storage fallback in `PocketEepromI2cBus`: probes physical I2C1 EEPROM -> falls back to SPI2 microSD `/FERROX/` -> in-RAM defaults.
  - Zero-heap 512-byte sector buffered flight telemetry CSV logger (`crates/ferrox-core/src/telemetry_log.rs`).
  - Added build aliases `cargo build-pocket` (direct DFU) and `cargo build-pocket-sd` (EdgeTX SD bootloader).
- **Jumper T12 Board Specification**:
  - Implemented `T12Spec` in `crates/ferrox-core/src/board/t12.rs` with `Qx7FamilyProfile`.
  - Added `T12Hal` in `ferrox-stm32f4::descriptor` and dispatch macro in `ferrox-stm32f4::lib`.
  - Added build alias `cargo build-t12`.
- **Responsive 212x64 Wide Monochrome UI (FrSky Taranis X9D / X9E)**:
  - Parameterized `DISPLAY_WIDTH` and `DISPLAY_HEIGHT` associated constants in `BoardProfile`.
  - Scaled ST7567 driver to dynamically handle 128x64 (1024 B) and 212x64 (1696 B) framebuffers with page-stride math.
  - Responsive header, footer, status bar, splash screen, and multi-column dashboard layouts.
  - Implemented `X9dSpec` (`crates/ferrox-core/src/board/x9d.rs`) and `X9eSpec` (`crates/ferrox-core/src/board/x9e.rs`).
  - Added build aliases `cargo build-x9d` and `cargo build-x9e`.
- **RadioLink AT9S Pro (320x240 Color TFT)**:
  - Implemented `ColorIndex` (16 semantic UI colors) and `ColorCanvas<W, H, BUF_SIZE>` (38,400 B for 320x240, fitting within STM32F4 CCM RAM).
  - Added `DARK_PALETTE` and `DAYLIGHT_PALETTE` RGB565 look-up tables with `BinaryColorAdapter` for backward compatibility with existing monochrome drawing routines.
  - Added `flush_indexed_rgb565` hook to `DisplayBus`.
  - Implemented RadioLink `At9sProSpec` (`crates/ferrox-core/src/board/at9spro.rs`) and `At9sProHal`.
  - Added build alias `cargo build-at9spro`.
- **RadioMaster GX12 Board Support**:
  - Implemented `Gx12Spec` profile in `crates/ferrox-core/src/board/gx12.rs` using `Qx7FamilyProfile`.
  - Added `Gx12Hal` in `crates/ferrox-stm32f4/src/descriptor.rs` and platform context dispatch in `crates/ferrox-stm32f4/src/lib.rs`.
  - Configured optical scroll wheel, dual-band ExpressLRS Gemini internal CRSF UART1 (`PB6`/`PB7`), dual PCA9555 I2C switch expanders (`0x74`/`0x75`), 8 switches (`SA..SH`), and 2 detented rotary pots (`S1`/`S2`).
  - Added build alias `cargo build-gx12` and host test alias `cargo test-host-gx12`.
- **Gimbal Release Option (Primary Flight Channel Decoupling)**:
  - Added `WingTailTemplate::Freeform = 4` to allow decoupling physical gimbals from primary channels CH1..CH4 without assigning sticks.
  - Channels 1..4 default to center (1500 us) and can be mapped freely via matrix mixer lines or auxiliary channel assignments. Digital stick trims and default CH3 throttle lockout are bypassed in this mode.
  - Dynamic channel label resolution displays active mixer source names or "None" in the Channels menu.
  - Preserved exact 368-byte size of `ModelConfig` and storage backward compatibility.

## [1.0.0-rc2] - 2026-11-08

### Added
- **Hardware-Agnostic HAL Extraction (`crates/ferrox-stm32f0`)**:
  - Extracted all STM32F072 / APM32F072 PAC drivers into a dedicated `crates/ferrox-stm32f0` crate (`adc`, `buzzer`, `chip`, `display`, `keys`, `power`, `rf`, `storage`, `time`, `touch`, `trainer`, `uart`, `usb`, `watchdog`).
  - Introduced `PlatformContext` ([`crates/ferrox-core/src/hal.rs`](crates/ferrox-core/src/hal.rs)) for explicit hardware driver injection at startup (`create_i6x_context`, `create_i6s_context`), leaving `ferrox-core` completely free of target MCU PAC dependencies.
  - Generalized `DisplayBus` and `AdcDriver` HAL contracts to slice-based interfaces so `ferrox-core` makes no target-specific assumptions about display geometry or analog channel counts.

### Fixed
- **DFU Bootloader Entry Across Soft Reset ([`crates/ferrox-stm32f0/src/chip.rs`](crates/ferrox-stm32f0/src/chip.rs), [`crates/ferrox-core/src/boot.rs`](crates/ferrox-core/src/boot.rs))**:
  - Relocated the retained DFU magic flag (`0xDEAD_BEEF`) from hardcoded top-of-SRAM (`0x2000_3FF0`) into a dedicated `.uninit` section (`DFU_RETAINED_FLAG`), preventing the larger `PlatformContext` startup stack frame from overwriting the flag during `SCB::sys_reset()`.
  - Rendered the `BOOTLOADER` splash screen on both soft-reset and cold-boot key-combo DFU entry while preserving `GPIOB..GPIOF` clocks (`PB15` power latch on FS-i6S, `PB4` LCD `RST`, and `PC9`/`PF3` LCD backlight) in `rcc_deinit()`.
- **System Initialization & UID Read Fixes ([`crates/ferrox-stm32f0/src/chip.rs`](crates/ferrox-stm32f0/src/chip.rs), [`crates/ferrox-core/src/runtime.rs`](crates/ferrox-core/src/runtime.rs))**:
  - Fixed SysTick monotonic timer initialization ordering and deferred peripheral bus initialization until after `PlatformContext` registration.
  - Resolved recursive call in `Stm32f0SystemDriver::read_uid`.

## [1.0.0-rc1] - 2026-11-03

### Added
- **Unified Monorepo Architecture (`ferrox`)**:
  - Unified `flysky-i6s-rs` and `flysky-i6x-rs` into a single, cohesive Cargo workspace repository at `/home/bryansouza/Repos/ferrox`.
  - Preserved complete Git commit histories from both repositories via merge commit `06834e0`.
  - Structured workspace with root `Cargo.toml`, `crates/ferrox-core`, `boards/ferrox-i6s`, and `boards/ferrox-i6x`.
- **Compile-Time `BoardProfile` Const Trait Architecture ([`crates/ferrox-core/src/board.rs`](crates/ferrox-core/src/board.rs))**:
  - Implemented zero-cost `BoardProfile` const trait parameterized with `I6sSpec` and `I6xSpec`.
  - Enforces compile-time constants for hardware parameters: `NAME`, `HAS_TOUCH`, `HAS_POWER_LATCH`, `NUM_ANALOG_CHANNELS`, `HAS_EXT_ADC`, `HAS_SWD_BUTTONS`, `HAS_JOG_WHEEL`, `DEFAULT_STICK_MODE`, `DEFAULT_USB_MODE`, `EEPROM_CRC_POLYNOMIAL`, and `EEPROM_SAFE_SAVE_PAGES`.
  - Guarantees 100% zero-cost abstraction with zero runtime branch overhead and zero dynamic dispatch.
- **Direct PAC USB 2.0 Full-Speed Driver ([`crates/ferrox-core/src/usb/`](crates/ferrox-core/src/usb/))**:
  - Completely eliminated 4 third-party USB crates (`usb-device`, `stm32-usbd`, `usbd-hid`, `usbd-serial`).
  - Implemented direct PAC USB peripheral driver directly mapping STM32F072 dedicated 1 KB USB SRAM (PMA at `0x4000_6000`, BTABLE offset 0).
  - Supports Joystick HID (100 Hz), Serial CDC-ACM with CLI and 10 Hz telemetry streaming, Composite mode, and deferred DFU/Reboot timer.
  - Eliminated ~4 KB of Flash memory and all dynamic/generic dispatch overhead.
- **Circular DMA CRSF UART with Hardware Half-Duplex Gating ([`crates/ferrox-core/src/hw/i6s/uart.rs`](crates/ferrox-core/src/hw/i6s/uart.rs), [`crates/ferrox-core/src/hw/i6x/uart.rs`](crates/ferrox-core/src/hw/i6x/uart.rs))**:
  - Implemented 256-byte circular RX DMA and 64-byte linear TX DMA across both targets (`DMA1_Channel3`/`2` on i6S `USART1`, `DMA1_Channel6`/`7` with `USART2_DMA_RMP` on i6x `USART2`).
  - Hardware half-duplex receiver gating: automatically clears `USART_CR1_RE` prior to DMA TX trigger and re-enables `RE` upon DMA `TC` interrupt, completely eliminating UART self-echo without software skip counters.
- **Zero-Allocation Flash & SRAM Optimizations**:
  - Relocated large static lookup tables (`parent_map: [u8; 1024]` and EEPROM flash mirrors) from `.data` to zero-initialized `.bss`, saving 3,768 bytes of initial Flash footprint.
  - Replaced 64-bit runtime division in `decode_packed_vspeed` with compile-time precomputed `PACKED_VSPEED` LUT, eliminating compiler 64-bit helper builtins (`__aeabi_ldivmod`).
  - Applied `#[inline(never)]` to complex dashboard page rendering to curb Cortex-M0 inlining bloat.

### Fixed
- **Warm-Reboot DFU Entry Reliability**:
  - Prioritized SRAM magic signature detection (`0xDEAD_BEEF` at `0x2000_3FF0`) before watchdog reset flags in `main.rs`, ensuring reliable DFU bootloader jumps during warm reboots and USB CLI requests.
- **RF Transceiver & Trainer Concurrency Hardening**:
  - Hardened `TripleBuffer` publication with atomic `Release` ordering on `reading_idx` to prevent race conditions during rapid RF reads.
  - Enforced RF silencing delays (72,000 cycles) and critical sections (`cortex_m::interrupt::free`) during `STROBE_STANDBY` and `STROBE_SLEEP` transitions.
  - Wrapped `trainer::read_input()` in critical sections to eliminate concurrency hazards with `TIM15` trainer interrupts.
  - Relocated 3ms mid-frame stall detection in CRSF telemetry polling to run after byte draining.
- **UI & Audio Engine Polish**:
  - Corrected `MixerLineEdit` return row index for differential thrust configurations.
  - Restored proper return row index when cancelling Global Variable adjustments in the mixer.
  - Fixed 7-point curve dashboard page label.
  - Fixed buzzer sequencer stalling on zero-duration pauses (`pause_ms == 0`).

### Changed
- Target version locked to `1.0.0-rc1` across the workspace.
- Retained full EEPROM CRC-16 backwards compatibility (`0x1021` on i6S, `0x8005` on i6x).


### Added
- **ExpressLRS / CRSF Switch-Based Arming (`0x16` Extended Frame) ([`src/crsf/protocol.rs`](src/crsf/protocol.rs), [`src/crsf/mod.rs`](src/crsf/mod.rs), [`src/storage.rs`](src/storage.rs), [`src/ui/menu/screens/setup.rs`](src/ui/menu/screens/setup.rs))**:
  - Implemented the ExpressLRS 4.0+ extended `0x16` RC channels packet appending a 23rd payload status byte (`CRSF_CHANNELS_STATUS_ARMED`, 27-byte wire frame) to communicate arming state directly from the transmitter.
  - Added configurable `Arm Mode: CH5 (Std) / Switch` toggle under `PROTOCOL SETUP -> CRSF` to freely select between legacy Channel 5 arming and switch-based arming without locking `CH5` (`AUX1`).
  - Extended arm switch selection to all 28 transmitter switch positions (`SA^`..`SWMv`), enabling `SG`/`SH` on header `J4` or `SWI`..`SWM` on `PC1..PC5` to act as dedicated arm switches.
- **Extended Telemetry Sensors & Staleness Indicators ([`src/crsf/mod.rs`](src/crsf/mod.rs), [`src/ui/dashboard/pages/telemetry.rs`](src/ui/dashboard/pages/telemetry.rs), [`src/ui/dashboard/pages/model.rs`](src/ui/dashboard/pages/model.rs))**:
  - Added visual staleness indicator (`*`) after 2.5 seconds of silence across custom telemetry tiles and the Model Dashboard RX battery display.
  - Added CRSF individual cell voltage decoding (`0x0E` `CELLS` frame) and dedicated `CELLS` telemetry sensor display.
  - Added full support for extended sensors: GPS (`0x02`), Attitude / Pitch / Roll (`0x1E`), Flight Mode (`0x21`), RPM, and Temperature.
  - Unified CRSF and AFHDS 2A RX battery staleness timestamping across both protocols.
- **Upstream Feature Sync from `flysky-i6x-rs` v0.26.0**:
  - Global Variables (`GV1..GV5`) in matrix mixer source and weight modulation.
  - Aftermarket Hall effect gimbal support with anti-jitter center deadband and adaptive calibration limits.
  - Barometric and variometer telemetry decoding (`vspeed` and `altitude`) with acoustic tone synthesis and `VARIO SETUP` UI.
  - EEPROM Diagnostics page 4 with real-time I2C status.

### Fixed
- **Variometer & Altitude Filtering**:
  - Improved climb/sink rate calculation with 0.1m decimeter altitude differential tracking.
  - Retained 4-tap Exponential Moving Average (EMA) filtering during 0 cm/s sensor reports to ensure smooth leveling decay.
- **Telemetry Frame Dispatching**:
  - Ensured all CRSF telemetry frames are fully processed and stored even under rapid bursts.

### Performance
- **LCD Formatting & UI Flash Savings (-6.3 KB)**:
  - Consolidated number and fixed-point string formatters into zero-allocation `format_fixed`, `format_vbat`, and `u32_to_dec_5` helpers.
  - Unified menu row rendering and custom telemetry tile blitters.
  - Expanded free flash headroom on STM32F072 (128 KB) from 8,884 B (6.8%) to **13,416 B (10.2%)**.

### Changed
- Converted all documentation formulas and LaTeX KaTeX math to clean, universally compatible Markdown.


## [0.3.0] - 2026-10-20

### Added
- **32-Line Free-Matrix Mixing & Complex Curves Subsystem ([`src/mixer.rs`](src/mixer.rs), [`src/curve.rs`](src/curve.rs), [`src/ui/menu/screens/mixer.rs`](src/ui/menu/screens/mixer.rs))**:
  - Expanded mixer capacity from 8 to 32 cascading lines (`NUM_MIXES = 32`) supporting all 18 output channels.
  - Added dynamic weight modulation (`weight_src`): allow any stick, pot, switch, or channel to modulate mixer line weight in real time.
  - Implemented configurable 5-point, 7-point, and 9-point spline and linear throttle/pitch curves with smooth natural-cubic interpolation.
  - Added dedicated curve editor screen with visual preview and real-time point adjustments.
- **Hardware Expansion & Pin Remapping ([`src/hw/mod.rs`](src/hw/mod.rs), [`src/hw/adc.rs`](src/hw/adc.rs), [`src/input.rs`](src/input.rs), [`src/storage.rs`](src/storage.rs))**:
  - Remapped 5-channel extended ADC inputs to `PC1..PC5` (ADC channels 11..15) exposing up to 7 potentiometers (`VRA..VRG`) and 13 switches (`SA..SF`, `SG/SH` on J4, `SWI..SWM`).
  - Added configurable `AdcInputMode::Off` mode to disable unused auxiliary channels and cleanly filter them from menus, telemetry, and dashboard screens.
  - Added J4 SWD dual-button mod (`SG`/`SH` on `PA13`/`PA14`) with runtime SWD/GPIO toggle in Radio Setup.
- **I2C EEPROM Storage Architecture ([`src/storage.rs`](src/storage.rs), [`docs/CALIBRATION_AND_STORAGE.md`](docs/CALIBRATION_AND_STORAGE.md))**:
  - Integrated external 16 KB I2C EEPROM driver (FT24C128A / 24AA128) supporting 20 model configurations (768 B slots) with fast model switching.
  - Dual-slot A/B safe save for `RadioConfig` preventing corruption during unexpected power cuts.
  - Adaptive bus & address probe: auto-detects EEPROM on primary I2C2 (`PB10`/`PB11`) with fallback to I2C1 (`PB8`/`PB9`) across addresses `0x50..0x57`.
  - Transparent in-place migration from legacy v1 (128 B) model format to v2 (348 B).
- **Diagnostics Screen Enhancements ([`src/ui/menu/screens/diag.rs`](src/ui/menu/screens/diag.rs))**:
  - Added real-time I2C EEPROM bus status, detected 7-bit slave address, read verified OK indicator, and write error diagnostics.

### Fixed
- **I2C Bus Fault Recovery & RCC Reset (`recover_i2c`) ([`src/storage.rs`](src/storage.rs), [`src/hw/touch/ft6236.rs`](src/hw/touch/ft6236.rs))**:
  - Implemented hardware APB1 peripheral reset via RCC (`apb1rstr` bits 21 & 22) for both I2C1 and I2C2 peripherals following bus stalls or framing errors.
  - Added bounded STOP sequence to release stuck bus lines.
  - Comprehensive bus error checking (`BERRF`, `ARLOCF`, `OVRCF`, `NACKCF`, timeout) across probe, sequential read, page write, and ACK polling routines.
- **Switch Toggle Audio Beep ([`src/main.rs`](src/main.rs))**:
  - Wired `RadioConfig::switch_beep` to trigger short audio confirmation upon any physical switch state transition.

## [0.2.0] - 2026-10-19

### Added
- **Unified `ferrox` Core Architecture & `src/hw/` HAL Isolation ([`src/lib.rs`](src/lib.rs), [`src/hw/mod.rs`](src/hw/mod.rs), [`src/hw/power.rs`](src/hw/power.rs), [`src/hw/touch.rs`](src/hw/touch.rs))**:
  - Unified the core crate name (`ferrox`) and 100% of shared flight control, protocol, storage, mixer, UI, and USB modules across `flysky-i6s-rs` and `flysky-i6x-rs`.
  - Isolated all board-specific constants, peripheral pin definitions, power latching (`src/hw/power.rs`), and FT6236 capacitive touch / nav driver (`src/hw/touch.rs`) inside `src/hw/`.
- **Configurable 4-Tile Telemetry Dashboard (`CUSTOM TELEM`) ([`src/ui/dashboard/pages/telemetry.rs`](src/ui/dashboard/pages/telemetry.rs), [`src/ui/menu/screens/setup.rs`](src/ui/menu/screens/setup.rs))**:
  - Implemented high-visibility 2x2 quadrant telemetry dashboard on Flight Page 5/5 (`CUSTOM TELEM`) with centered vertical ($x=64$) and horizontal ($y=31$) divider lines.
  - Added **`TELEM DASH SETUP`** configuration screen under `Radio Setup` (item 17) supporting 13 selectable telemetry sensors (`RX BAT`, `LQ/RSSI`, `TX BAT`, `CURRENT`, `CAP mAh`, `TX PWR`, `SNR`, `PKT RATE`, `ANTENNA`, `PKTS TX`, `PKTS RX`, `TIMER`, and `OFF`).
- **Hardware `TIM15` Trainer Subsystem (CPPM Output & Student Input Capture) ([`src/trainer.rs`](src/trainer.rs), [`src/main.rs`](src/main.rs), [`src/ui/menu/screens/setup.rs`](src/ui/menu/screens/setup.rs))**:
  - Unified `TIM15` (1 MHz / 1 µs resolution) trainer driver supporting both 8-channel CPPM Output on `PF10` (`TIM15_CH2`, 22.5 ms frame, 300 µs sync pulse) and CPPM Student Input Capture on `PF9` (`TIM15_CH1`, `TIM15` IRQ 20).
  - Implemented instructor handover switch: holding **`SD` Down (`SDv`)** when `Trainer In` is enabled and a valid student PPM stream is present (< 100 ms age) overrides primary flight axes (`CH1..CH4`).
  - Enforced mutual exclusion between `PPM Out` (item 18) and `Trainer In` (item 19) in `Radio Setup`.
- **Universal Configurable ADC Input Modes (`AdcInputMode`) ([`src/storage.rs`](src/storage.rs), [`src/input.rs`](src/input.rs), [`src/calib.rs`](src/calib.rs), [`src/ui/menu/screens/setup.rs`](src/ui/menu/screens/setup.rs))**:
  - Added universal decoding modes (`DEFAULT`, `2-POS`, `3-POS`, `6-POS`, `POT`, `POT-D`, `INST TRM`) across all 10 auxiliary analog channels (`SA`..`SD`, `VRA`..`VRB`, and `VRC`..`VRF` on `PC1`..`PC4`).
  - Added dedicated **`INPUT MODES`** configuration screen under `Radio Setup` (item 15) and `Ext ADC (PC)` 15-channel DMA toggle (item 16).
  - Dynamic adaptive calibration wizard and non-overlapping main flight dashboard switches/pots layout (`draw_pots`).
- **AFHDS 2A Transmitter RF Power Configuration & A7105 Deep Sleep ([`src/rf/mod.rs`](src/rf/mod.rs), [`src/storage.rs`](src/storage.rs), [`src/ui/menu/screens/setup.rs`](src/ui/menu/screens/setup.rs))**:
  - Added per-model configurable AFHDS 2A RF output power under `Protocol Setup`: `100mW (HI)`, `10mW (MID)`, `1mW (LOW)`, and `100uW (TST)` (range-test mode).
  - Automatically commands internal A7105 transceiver into deep sleep (`0x0F`) when operating in CRSF mode.
- **5 Ascending CRSF Baud Rates & Single-Wire Half-Duplex (`HDSEL`) ([`src/hw/uart.rs`](src/hw/uart.rs), [`src/ui/menu/screens/setup.rs`](src/ui/menu/screens/setup.rs))**:
  - Standardized 5 ascending CRSF baud rates (`0 = 115.2k`, `1 = 416.6k`, `2 = 420k`, `3 = 921.6k`, `4 = 1.875M`) and per-model `Duplex: Full (2W) / Half (1W)` selection in `Protocol Setup`.
- **In-Tree Bare-Metal 1bpp Glyph Tables ([`src/display/fonts.rs`](src/display/fonts.rs), [`src/display/st7567.rs`](src/display/st7567.rs))**:
  - Replaced `embedded-graphics` runtime font tables with pixel-exact in-tree 1bpp glyph lookup tables (`FONT_4X6_DATA` and `FONT_6X10_DATA`), saving ~8.6 KB of Flash memory.
- **Expanded Host Test Suite**:
  - Expanded test suite to **143 unit tests** verifying core logic, storage serialization, input modes, calibration, and UI layouts.

### Fixed
- **Jog Wheel Incremental Navigation & Center Beep Hysteresis ([`src/ui/menu/mod.rs`](src/ui/menu/mod.rs), [`src/main.rs`](src/main.rs))**:
  - Unified jog wheel and potentiometer navigation across `Default`, `Pot`, and `PotDetent` into button-like incremental stepping with neutral deadband re-arming.
  - Restricted center crossing beeps to continuous pots (`AdcInputMode::Pot`) with hysteresis window `[20 .. 40]` counts to eliminate jitter.
- **Mixer Source & Switch Condition Alignment ([`src/ui/format.rs`](src/ui/format.rs), [`src/mixer.rs`](src/mixer.rs))**:
  - Removed non-existent extended switches `SWK`/`SWL` from UI lists and remapped extended analog pots `VRC..VRF` to sources `37..40`.

## [0.1.2] - 2026-10-09

### Added
- **Stick Modes 1–4 & Decoupled Logical Controls ([`src/safety.rs`](src/safety.rs), [`src/input.rs`](src/input.rs), [`src/storage.rs`](src/storage.rs), [`src/ui/menu/screens/setup.rs`](src/ui/menu/screens/setup.rs))**:
  - Decoupled physical gimbals (`rh`, `rv`, `lv`, `lh`) from model-type and control axis assumptions.
  - Added full support for Stick Modes 1, 2, 3, and 4 in `RadioConfig`, selectable via the Radio Setup menu.
  - Logical primary flight controls (`aileron`, `elevator`, `throttle`, `rudder`) dynamically map according to active stick mode.
  - Preflight safety checks evaluate model-type requirements (Airplane, Heli, Multirotor, General) against physical throttle stick position across all 4 modes.
- **Complete 3-Axis Instant Trim Support ([`src/main.rs`](src/main.rs))**:
  - Added Yaw (Rudder) to Instant Trim evaluation alongside Roll (Aileron) and Pitch (Elevator) via Right Rear Button.
  - Implemented symmetric nearest-step rounding (`((val ± 20) / 40)`) so stick deflections snap to their closest trim step.
  - Activated dashboard trim status overlay (`trims.last_active`, `trims.active_timer_ms = 1500`) upon Instant Trim activation.
  - Added neutral-stick reset capability: toggling Instant Trim with sticks at neutral center resets all primary flight trims to zero (`0, 0, 0`) with the center audio chime (`buzzer.trim_center()`).

## [0.1.1] - 2026-10-03

### Fixed
- **Fast Panic Reset & Boot-Loop Protection ([`src/main.rs`](src/main.rs), [`src/chip/mod.rs`](src/chip/mod.rs))**:
  - Replaced infinite `panic_halt` loop with immediate NVIC system reset.
  - Implemented uninitialized SRAM boot-loop guard (`BOOT_CRASH_COUNTER` at `0x2000_3FE0`). Rapid crashes (>3 successive faults within 5 seconds) automatically fall back into STM32 ROM DFU recovery mode.
- **RF Transmission Gating & Bounded Staleness ([`src/main.rs`](src/main.rs), [`src/mixer.rs`](src/mixer.rs), [`src/rf/mod.rs`](src/rf/mod.rs))**:
  - Gated RF frame broadcast until mixer publishes its first valid channel packet, preventing transmission of uninitialized zero-frames on cold boot.
  - Added transmission staleness timeout bounding maximum AFHDS 2A telemetry/link hold to ~115 ms.
- **Telemetry Triple Buffer Preemption Race Decoupling ([`src/rf/mod.rs`](src/rf/mod.rs))**:
  - Decoupled telemetry consumer index from shared atomics, preventing preemption races between high-frequency RF ISRs and main-loop telemetry readers.
- **AFHDS 2A RX ID Flash Persistence on Disarm ([`src/main.rs`](src/main.rs))**:
  - Persists newly bound receiver IDs to non-volatile flash storage upon throttle disarm.
  - Guarded flash write calls against redundant re-flashing and reentrancy.
- **Debounced Model Trim Auto-Save ([`src/main.rs`](src/main.rs))**:
  - Implemented a 3-second debounced background timer that flushes modified model trims to flash outside of ISR / flight-critical code paths when disarmed or idle.

### Added
- **Dynamic Channel Monitor Labels ([`src/ui/menu/screens/channels.rs`](src/ui/menu/screens/channels.rs))**:
  - Channel Monitor screen now dynamically resolves channel names based on active model wing/tail mixers (Elevon, V-Tail) and auxiliary channel mappings (CH5–CH18) instead of generic channel indices.
- **PA15 Touch Reset Electrical Dynamics & CRSF Wiring Guide ([`docs/HARDWARE_REFERENCE.md`](docs/HARDWARE_REFERENCE.md), [`docs/CRSF_ELRS_GUIDE.md`](docs/CRSF_ELRS_GUIDE.md))**:
  - Documented PCB test pads `TX` (`PD5`) and `RX` (`PA15`) adjacent to internal connector `J15`.
  - Added electrical timing and baud rate sensitivity analysis for the FT6236 $\ge 1.0\text{ ms}$ active-low reset threshold versus UART framing bit times across 115.2k, 416.6k, 420k, and 921.6k baud.
  - Documented passive RC low-pass filter ($\tau = 1.0\text{ ms}$), VDD tie-high, and single-wire half-duplex decoupling strategies.

## [0.1.0] - 2026-10-01

### Added
- **Initial FlySky FS-i6S Standalone Firmware Bring-Up**:
  - Dedicated, standalone open-source firmware for the FlySky FS-i6S transmitter with touchscreen, forked from `flysky-i6x-rs` v0.19.1.
  - Initialized crate naming `flysky-i6s-rs` and initial semantic version `v0.1.0`.
- **Electronic Power Latching & Soft Shutdown Subsystem ([`src/power.rs`](src/power.rs), [`src/main.rs`](src/main.rs))**:
  - Hardware electronic latch on `PB15` driven HIGH as the first instruction in `main()` to maintain the transmitter power rail.
  - Push-button shutdown monitoring on `PB14` with boot-release debounce protection and hold threshold (>= 1.5s).
  - Safe Flash storage compaction and flush before de-asserting `PB15` to power down.
  - Graphical shutdown confirmation modal with real-time countdown progress bar.
  - Dual power button blue status LEDs on `PD10` and `PD11`.
- **FocalTech FT6236 Capacitive Touchscreen Driver ([`src/touch/ft6236.rs`](src/touch/ft6236.rs), [`src/touch/mod.rs`](src/touch/mod.rs))**:
  - Hardware I2C1 master driver on `PB8` (SCL) and `PB9` (SDA) operating at 400 kHz Fast Mode.
  - Active-low hardware reset on `PA15` and interrupt line monitoring on `PC12`.
  - Non-blocking 7-byte register packet reader parsing touch points, event kinds, and gesture directions.
  - Coordinate mapping and 90° axis swap converting raw 320x320 touch coordinates to 128x64 LCD display geometry.
- **Touch Navigation & Virtual / Modifier Digital Trims ([`src/touch/nav.rs`](src/touch/nav.rs))**:
  - Touch-to-nav translator converting Swipe gestures (Up/Down/Left/Right) and Direct Tap zones (Top/Bottom/Left/Right/Center) into UI navigation events.
  - Front tactile push-buttons: Left Front (`PA9`) mapped to Cancel/Back and Right Front (`PA10`) mapped to OK/Select (integrated with dual power button switches).
  - Dual digital trim methods replacing mechanical rockers:
    1. **Stick Modifier Mode**: Hold Left Front (`PA9`) + Left Stick for Yaw and Throttle trims; hold Right Front (`PA10`) + Right Stick for Roll and Pitch trims.
    2. **Virtual Touch Targets**: Perimeter taps on the flight dashboard nudge trim axes directly.
- **Zero-Disassembly DFU Bootloader Manager ([`src/boot.rs`](src/boot.rs), [`src/chip/mod.rs`](src/chip/mod.rs), [`src/usb/serial.rs`](src/usb/serial.rs), [`src/ui/menu/screens/diag.rs`](src/ui/menu/screens/diag.rs))**:
  - Cold-boot combo: Hold both Front Buttons (`PA9` + `PA10`) during power-on to jump directly into the factory ROM DFU bootloader without opening the transmitter case.
  - Soft reboot to DFU: Magic flag `0xDEADBEEF` at SRAM `0x2000_3FF0` checked on reset.
  - Touch Menu option: `Diagnostics -> [OK] Reboot DFU`.
  - USB CDC CLI commands: `dfu`, `reboot bootloader`, and `reboot-bootloader`.
  - Power latch preservation: `rcc_deinit()` preserves `GPIOB` clock (`0x0004_0014`) and re-latches `PB15` HIGH before and after RCC de-initialization so the device remains powered in ROM DFU.
- **FS-i6S Battery Voltage Sensing Scaling ([`src/input.rs`](src/input.rs))**:
  - Updated battery ADC divider formula for the FS-i6S $10\text{ k}\Omega / 5.1\text{ k}\Omega$ resistive divider ($V_{bat} = V_{adc} \times 2.9608$, integer ratio `(raw * 977064) / 409500`).
- **Complete Documentation Overhaul**:
  - Updated `README.md`, `CHANGELOG.md`, `CONTRIBUTING.md`, and all guides in `docs/` to reflect the FS-i6S hardware architecture, pinout, touchscreen navigation, and electronic power management.

## [flysky-i6x-rs Heritage]

### Added
- **Per-Model AFHDS 2A / i-BUS Receiver Settings in Protocol Setup ([`src/storage.rs`](src/storage.rs), [`src/main.rs`](src/main.rs), [`src/ui/menu/screens/setup.rs`](src/ui/menu/screens/setup.rs), [`src/ui/menu/screens/model.rs`](src/ui/menu/screens/model.rs))**:
  - Relocated receiver refresh rate (`servo_rate_hz`), output mode (`rx_out_mode`), and serial protocol (`rx_serial_proto`) from global **Radio Setup** into model-specific **Protocol Setup** under `Proto: AFHDS 2A`.
  - Stored receiver configuration per-model in `ModelConfig` (`rx_out_mode: u8`, `servo_rate_hz: u16`, `rx_serial_proto: u8`, `_reserved: [u8; 1]`) with natural 2-byte alignment, preserving strict 128-byte `ModelConfig` and 2,688-byte `RadioStorage` guarantees without padding.
  - Dynamically updates active hardware receiver settings on model change and boot-up.
  - Streamlined **Radio Setup** from 12 items to 9 pure radio/system configuration items.
- **CRSF Protocol Universal Naming**:
  - Renamed `CRSF/ELRS` to **`CRSF`** throughout the UI and documentation, reflecting universal compatibility across Crossfire, ExpressLRS, and third-party CRSF systems.

## [0.19.0] - 2026-09-30

### Added
- **CRSF Multi-Device Discovery Expansion & Scrollable Device Picker ([`src/crsf/mod.rs`](src/crsf/mod.rs), [`src/ui/menu/screens/elrs.rs`](src/ui/menu/screens/elrs.rs), [`docs/CRSF_ELRS_GUIDE.md`](docs/CRSF_ELRS_GUIDE.md))**:
  - Expanded `MAX_DISCOVERED_DEVICES` from 4 to 16 devices (+288 bytes `.bss`), enabling full auto-discovery for complex multi-node setups (TX module, RX, FC, VTX, 4x ESCs, PDB, telemetry sensors, lighting controllers, and sound modules common on giant-scale aircraft and scale model boats).
  - Added right-edge vertical scrollbar indicator (`widgets::draw_scrollbar`) on the `CRSF DEVICES` selection screen when more than 4 devices are discovered.
  - Implemented dynamic row highlight width (121px vs 124px) and right-aligned role tag offset adjustment to prevent visual collisions with the scrollbar track.
  - Added boundary defensive scroll offset clamping on device list count changes.
  - Added unit test `test_multi_device_discovery_capacity_and_scroll` verifying 16-device discovery, deduplication, full index scroll selection, and safe rejection of capacity overflows.
- **Ferrox-RC Power-On Splash Screen & Synchronized Fanfare ([`src/ui/splash.rs`](src/ui/splash.rs), [`src/ui/glyphs.rs`](src/ui/glyphs.rs), [`src/main.rs`](src/main.rs))**:
  - Kinetic 28x27 Ferrox-RC delta logo emblem rendered directly on LCD initialization with firmware name (`flysky-i6x-rs`) and version display.
  - 1200 ms non-blocking splash screen hold while ADC, DMA, and RF peripherals initialize in parallel.
  - Concurrently triggered 4-note ascending fanfare chime ($C_6 \to E_6 \to G_6 \to C_7$, 660 ms) under `ToneStyle::Rich` (or tactile click under `Simple`).
  - Monotonic SysTick delta-time updates (`now.wrapping_sub(buzzer_last_ms)`) maintaining consistent musical cadence independent of MCU load or flash reads.
  - DO-178C safety principle: warm watchdog recovery completely bypasses splash hold and melody to restore active RF control in $<2$ ms.
- **12x12 Material Design Glyph Icon System ([`src/ui/glyphs.rs`](src/ui/glyphs.rs))**:
  - Dedicated 12x12 vector glyphs for all model types: Airplane, Helicopter, Multirotor/Quad, Glider, and General/Boat.
  - System and telemetry glyphs for RF signal, battery level, timers, gimbals, channels, switches, settings, curves, and matrix mixer.
- **3-Slot Main Settings Icon Menu & Proportional Scrollbar ([`src/ui/menu/mod.rs`](src/ui/menu/mod.rs), [`src/ui/menu/screens/main_menu.rs`](src/ui/menu/screens/main_menu.rs), [`src/ui/widgets.rs`](src/ui/widgets.rs))**:
  - Replaced legacy text list with a modern 3-slot graphical list viewport (14px row height) featuring 12x12 MDI glyphs and high-contrast selection highlights.
  - Right-edge proportional scrollbar widget displaying relative list position (`1/13`).
  - Menu return preservation: exiting any sub-menu preserves the exact cursor and scroll slot rather than resetting to slot 0.
- **5-Page Flight Dashboard & 18-Channel Split Monitor ([`src/ui/dashboard/mod.rs`](src/ui/dashboard/mod.rs), [`src/ui/dashboard/pages/channels.rs`](src/ui/dashboard/pages/channels.rs))**:
  - Split 18-channel live monitor into Page 2/5 (Primary Channels 1..10) and Page 3/5 (Auxiliary Channels 11..18), providing dedicated horizontal bar graphs and exact microsecond readouts (988..2012 µs).
  - Mode 2 natural stick layout: right-aligned throttle bar on Page 1/5.
  - Dual split horizontal potentiometer bar on Page 1/5: top bar displays VRa and bottom bar displays VRb, each with center tick marks.
  - High-visibility switch position arrow glyphs (`^` UP, `-` MID, `v` DOWN).
- **Procedural Continuous Battery Gauge & Status Bar Layout Alignment ([`src/ui/glyphs.rs`](src/ui/glyphs.rs), [`src/ui/dashboard/status_bar.rs`](src/ui/dashboard/status_bar.rs), [`docs/USER_GUIDE.md`](docs/USER_GUIDE.md))**:
  - Implemented continuous procedural min-max subtraction algorithm (`((val_mv.saturating_sub(min_mv) * 8) / span).min(8)`) rendering an 8-pixel solid fill cavity without interior gap columns.
  - Linear right-to-left fill orientation: fills from base ($x+9$) towards tip ($x+2$) as battery charges, emptying tip-to-base as cells deplete.
  - Zero `.rodata` tables: compiles down to ~32 bytes of Thumb-1 instructions, saving flash over bitmap tables and multi-branch match statements.
  - Right-aligned power indicator cluster ($x=93..126$): voltage readout text (`X.YYV`, $x=93$) positioned left of the right-edge battery gauge ($x=116..126$), equalizing margins with the center RF/link status block ($x=64..83$) and left-aligned model name ($x=2..61$).
- **`ModelType::General` Support ([`src/storage.rs`](src/storage.rs), [`src/main.rs`](src/main.rs), [`src/ui/menu/screens/model_setup.rs`](src/ui/menu/screens/model_setup.rs))**:
  - Added `General` model type for surface models (boats, rovers, cars, robotics) with dedicated ship icon glyph.
  - Pre-flight throttle safety interlocks adapted to bypass raised throttle warnings for spring-centered surface throttles.
- **DFU Bootloader Troubleshooting Documentation ([`docs/USER_GUIDE.md`](docs/USER_GUIDE.md), [`README.md`](README.md))**:
  - Documented recovery from `dfuERROR` / corrupt firmware state via `dfu-util -a 0 -e` clear status command.

## [0.18.1] - 2026-09-30

### Fixed
- **AFHDS 2A Servo Refresh Rate Safety ([`src/rf/afhds2a.rs`](src/rf/afhds2a.rs), [`src/storage.rs`](src/storage.rs), [`src/ui/menu/screens/setup.rs`](src/ui/menu/screens/setup.rs))**:
  - Replaced hardcoded 400 Hz servo refresh rate in `build_settings_packet` with a safe default of **50 Hz** (20 ms period) to prevent jitter, overheating, and burnout of standard analog servos.
  - Added configurable servo rate in **Radio Setup** (`Servo Hz:`) cycling safely through `50 Hz`, `60 Hz`, `100 Hz`, `150 Hz`, `200 Hz`, `250 Hz`, `300 Hz`, `350 Hz`, and `400 Hz`.
  - Added hardware bounds checking in `storage.sanitize()` clamping values strictly to `50..=400 Hz` (defaulting to 50 Hz on uninitialized flash).
- **Configurable AFHDS 2A Output Modes**:
  - Added receiver output mode selection in **Radio Setup** (`RX Out:`): toggle between **PWM** (`0x00`) and **PPM** (`0x01`).
  - Added receiver serial telemetry protocol selection in **Radio Setup** (`Serial:`): toggle between **i-BUS** (`0xDE`) and **S.BUS** (`0xDD`).
  - Implemented dynamic over-the-air synchronization via `PacketType::Settings` to reconfigure receiver hardware on the fly without power cycling.
  - Preserved strict 128-byte `RadioConfig` flash layout by allocating 4 bytes from `_reserved`.

### Added
- **CRSF / ELRS Integer Parameter Support ([`src/crsf/mod.rs`](src/crsf/mod.rs), [`src/crsf/protocol.rs`](src/crsf/protocol.rs), [`src/ui/menu/screens/elrs.rs`](src/ui/menu/screens/elrs.rs))**:
  - Full decoding and parsing for CRSF integer parameters: `CRSF_TYPE_UINT8` (0), `CRSF_TYPE_INT8` (1), `CRSF_TYPE_UINT16` (2), and `CRSF_TYPE_INT16` (3).
  - Captures value, min, max, default bounds, and unit strings (e.g., `ch`, `%`, `mW`, `us`).
  - Added in-place modal editing (`[OK]` to edit, `[UP]`/`[DOWN]` clamped to `[min, max]`, `[OK]` to commit write, `[ESC]` to cancel).
  - Multi-byte parameter write frame builder (`build_param_write_frame_multi`) supporting 1-byte and 2-byte big-endian writes.
  - Implemented `i32_to_dec` formatting helper supporting negative, zero, and positive decimal numbers without 64-bit division.
- **Configurator Buffer Unification & Expansion**:
  - Unified parameter capacity to `MAX_PARAMS = 48` per folder (removing the obsolete 26-param limit).
  - Expanded device-wide parent mapping to `MAX_PARAM_MAP = 96`.
  - Unified string pool to `STRING_POOL_SIZE = 1280` bytes (1.25 KB) for parameter names, options, and units.
  - Replaced magic numbers with `MAX_FOLDER_NAME_LEN = 32` and `MAX_FOLDER_DEPTH = 6`.

### Fixed
- **Nested Subfolder Navigation Header Title ([`src/crsf/mod.rs`](src/crsf/mod.rs))**:
  - Fixed issue where ascending from a sub-subfolder to a subfolder reverted the top header title to `"Folder"`.
  - Introduced `FolderStackItem` storing both folder ID and folder name buffer on the navigation stack, restoring parent titles accurately across up to 6 levels of nesting.

## [0.18.0] - 2026-09-29

### Summary
Major feature release delivering 18-channel i-BUS over-the-air encoding and mixer expansion, `ModelConfig` v5 with backward-compatible v4 flash migration, CRSF Parameter 0 root-folder querying with selective child-ID discovery, dynamic CRSF command polling with live info text feedback, clamped info and string parameter rendering, expanded TBS device role identifiers, system info git commit hash display, and Phase 19 EdgeTX flight countdown/stopwatch timers, unipolar throttle compensation mixing, wing/tail differential mixing, physical switch auto-detection, and model duplication.

### Added
- **18-Channel i-BUS & AFHDS 2A Subsystem ([`src/rf/afhds2a.rs`](src/rf/afhds2a.rs), [`src/mixer.rs`](src/mixer.rs), [`src/storage.rs`](src/storage.rs))**:
  - **Over-the-Air 18-Channel Encoding**: Implemented interleaved payload encoding matching Betaflight/iNav `rx/ibus.c` `updateChannelData`, transmitting all 18 channels reliably over standard AFHDS 2A links.
  - **`ModelConfig` v5 Architecture**: Expanded `channel_reverse` to a 32-bit bitmask and increased auxiliary channel mappings to 14 channels (`aux_channels: [u8; 14]`), preserving the 128-byte alignment invariant with automatic v4-to-v5 sequential storage migration on first boot.
  - **18-Channel Mixer Engine**: Expanded mixer outputs and matrix mixer sources to support `CH1..CH18` and `Thr+` unipolar throttle, with dual-column channel monitor display on flight dashboard Page 2/4.
  - **CRSF Alignment**: Mapped channels 1..16 directly to the 16-channel CRSF stream with zero channel clipping or protocol conflicts.
  - **Failsafe Packet Clamping**: Clamped over-the-air failsafe frames to the standard 14-channel frame bounds to avoid RF receiver sync faults.
- **CRSF Parameter 0 Root-Folder Querying & Selective Child Discovery ([`src/crsf/mod.rs`](src/crsf/mod.rs))**:
  - Automatically queries Parameter 0 (Root Folder descriptor) upon device connection per the TBS CRSF specification.
  - Parses `0x0B FOLDER` child ID lists (`List_of_children`) to discover and query only root items, eliminating full 59-parameter sequential scans and speeding up device initial connection by >80%.
  - Maintains automatic retry fallback (up to 2 retries) for legacy devices lacking Parameter 0 support.
- **Dynamic CRSF Command Polling & Live Feedback ([`src/crsf/mod.rs`](src/crsf/mod.rs), [`src/ui/menu/screens/elrs.rs`](src/ui/menu/screens/elrs.rs))**:
  - Obeyed `Timeout` byte (in units of 100 ms) in `0x0D COMMAND` replies to dynamically pace `0x2D STATUS_POLL` frames (with a safe 250 ms fallback when `timeout == 0`, avoiding tight loops per ExpressLRS Lua Issue #16).
  - Displays live device `Info` text feedback during execution (e.g. `[Binding]`, `[Erasing]`, `[45%]`) instead of static `[Executing...]`.
  - Custom confirmation modal questions (e.g. `"Erase model?"`) derived directly from device-supplied `Info` strings.
  - Dedicated `ActiveCommandState::Completed` state displaying final status strings (e.g. `[OK]`, `[Done]`, `[Failed]`) for ~2.5s or dismissed immediately on `[OK]` / `[ESC]` (per ExpressLRS Lua Issue #17).
- **Clamped Info & String Parameter Rendering ([`src/ui/menu/screens/elrs.rs`](src/ui/menu/screens/elrs.rs))**:
  - Parsed `0x0C INFO` and `0x0A STRING` parameter values into the unified string pool.
  - Right-aligned info values at $x = 124$ with dynamic character clamping and automatic fallback to `FONT_4X6` for long strings, strictly preventing right-edge display overflow.
  - Integrated split footer display (`draw_footer_split`) showing complete, un-truncated info strings when highlighted.
- **Expanded CRSF Device Role Tags ([`src/crsf/protocol.rs`](src/crsf/protocol.rs), [`src/ui/menu/screens/elrs.rs`](src/ui/menu/screens/elrs.rs))**:
  - Expanded role tag strings from the TBS CRSF specification (`[TX]`, `[RX]`, `[FC]`, `[VTX]`, `[WIFI]`, `[ESC1..4]`, `[OSD]`, `[GIMB]`, `[BLU]`).
  - Added hex fallback (`[0x..]`) and `FONT_4X6` rendering to prevent display overflow on unknown device IDs.
- **System Info Git Commit Hash Display ([`src/ui/menu/screens/diag.rs`](src/ui/menu/screens/diag.rs), [`build.rs`](build.rs))**:
  - Captured current shortened git commit hash during build and rendered `v0.18.0 (<hash>)` in small font on the System Info screen.
- **EdgeTX-Parity Flight Timer Subsystem ([`src/main.rs`](src/main.rs), [`src/mixer.rs`](src/mixer.rs), [`src/storage.rs`](src/storage.rs))**:
  - **Multi-Trigger Engine (`is_timer_active`)**: Supports `OFF`, `THs (RUN)` (active while throttle $> 5\%$), `THt (LTCH)` (latched running once throttle $> 5\%$), `ALWAYS ON` (continuous stopwatch), and switch conditions `SA^` through `SDv`.
  - **Arm Switch Integration**: Disarming unlatches and pauses the timer (freezing final flight time for post-landing review). Re-arming automatically resets the timer back to its configured duration and clears elapsed seconds for the next flight pack.
  - **Visual Hold-to-Reset HUD Progress Modal**: Holding `[CANCEL]` for $\ge 1.0\text{ s}$ on any flight dashboard displays a centered modal with a 0..100% animated progress bar, confirmation tone, and `"TIMER RESET!"` toast.
  - **Acoustic Countdown & Alarms**: 1-minute warning chimes, 10s..1s countdown tick beeps, zero-second elapsed alarm, and inverted/blinking negative overdue time display.
  - **Dashboard Navigation**: Added `[UP]` / `[DOWN]` keys to step between flight dashboard pages 1–4.
- **Unipolar Throttle Mixer Source (`Thr+`) ([`src/mixer.rs`](src/mixer.rs))**:
  - Implemented `MixSource::ThrUnipolar` (ID 26) scaling linearly from 0 at idle to +1000 at full throttle, preventing negative pitch-down compensation at idle throttle on aircraft mixes.
- **Physical Switch Auto-Detection ([`src/ui/menu/screens/model.rs`](src/ui/menu/screens/model.rs), [`src/ui/menu/screens/mixer.rs`](src/ui/menu/screens/mixer.rs))**:
  - Automatically selects the flipped physical switch and its active position condition when editing `Arm Sw`, `T-Trig`, or mixer line activation switches.
- **Model Copy / Duplicate Utility ([`src/ui/menu/screens/model.rs`](src/ui/menu/screens/model.rs))**:
  - Added Field 5 (`Copy -> Mxx`) to `MODEL SETUP` allowing instant cloning of model configurations to other slots.
- **Potentiometer Center Acoustic Detent ([`src/input.rs`](src/input.rs), [`src/buzzer.rs`](src/buzzer.rs))**:
  - Emits a crisp non-blocking click tone (`2200 Hz`, 10 ms) whenever `VRA` or `VRB` crosses through neutral center ($0$).
- **Wing/Tail Differential Mixing ([`src/mixer.rs`](src/mixer.rs))**:
  - Enabled active differential throw scaling using the `template_diff` parameter.

## [0.17.0] - 2026-09-28

### Summary
Major protocol and architecture release delivering full TBS Crossfire Protocol Rev 08 and ExpressLRS parameter synchronization specification adherence, FlySky standard channel conversion (988–2012 µs), dynamic physical wire routing with `0xC8` wire sync framing, full TBS-Agent style multi-device discovery with dynamic disconnect pruning, Unified 255-Parameter Pool with 3.5 KB static string pool, hidden parameter suppression, LCD text overlap and clipping fixes, subfolder hierarchy navigation, modal in-place parameter editing, immediate high-speed query dispatch, hardware interrupt-driven USART2 RX with a 128-byte lock-free ring buffer, framing inter-byte resynchronization timeouts, and a dual-target host test harness (`cargo test-host`) with 48 automated unit tests.

### Added
- **Unified 255-Parameter Pool ([`src/crsf/mod.rs`](src/crsf/mod.rs))**:
  - Expanded parameter capacity from 24 to the full protocol ceiling of **255 parameters** using an ultra-compact 12-byte descriptor table and a centralized 3.5 KB static string pool (`STRING_POOL`). Fully accommodates complex flight controllers (80+ parameters) and multi-channel PWM receivers (35+ parameters) while leaving $> 6.5\text{ KB}$ of free SRAM stack headroom.
- **CRSF / ExpressLRS Hidden Parameter Flag Support ([`src/crsf/mod.rs`](src/crsf/mod.rs))**:
  - Obeyed bit 7 (`0x80`) of the parameter type byte (`is_hidden()`) to filter out internal/unintended receiver configuration fields (such as internal UIDs) from folder navigation views.
- **128×64 LCD Parameter Layout & Overlap Bugfix ([`src/ui/menu/screens/elrs.rs`](src/ui/menu/screens/elrs.rs))**:
  - Dynamically calculated maximum name widths based on value length, right-aligned values ending cleanly at $x = 124$, eliminated the off-screen clipping bug, and cleanly stripped parenthetical sensitivity suffixes (e.g. `250Hz(-108dBm)` $\to$ `250Hz`) when line space is constrained.
- **Immediate High-Speed Query Dispatch ([`src/crsf/mod.rs`](src/crsf/mod.rs))**:
  - Outbound sequential parameter queries and multi-chunk requests are dispatched immediately upon receipt and validation of preceding chunks/parameters, eliminating artificial pacing delays and matching native TBS-Agent and ELRS Lua wire performance.
- **Dynamic Device List Auto-Pruning ([`src/crsf/mod.rs`](src/crsf/mod.rs), [`src/ui/menu/screens/elrs.rs`](src/ui/menu/screens/elrs.rs))**:
  - Implemented automatic heartbeat tracking for all discovered devices. Devices not responding to 1 Hz pings for > 3000 ms (3 missed pings) are pruned from the `CRSF DEVICES` list, with list bounds and UI cursor selection safely clamped.
- **Hardware Interrupt-Driven USART2 RX Subsystem ([`src/crsf/uart.rs`](src/crsf/uart.rs))**:
  - **Atomic Lock-Free Ring Buffer**: Implemented 128-byte `RX_RING` with volatile pointer synchronization, safely decoupling high-speed 420,000 baud byte ingestion from the main loop and eliminating `USART_ISR_ORE` hardware overruns during long operations (e.g. LCD flushing).
  - **NVIC Priority Configuration**: Unmasks IRQ 28 in the NVIC with high priority (`0x40`) when CRSF mode is enabled, and masks it when disabled.
  - **Hardware ORE Auto-Clearing**: ISR detects and clears `USART_ISR_ORE` to prevent receiver lockups.
- **Dual-Target Host Unit Test Harness ([`.cargo/config.toml`](.cargo/config.toml), [`Cargo.toml`](Cargo.toml))**:
  - Established `cargo test-host` alias targeting `x86_64-unknown-linux-gnu` with `#![cfg_attr(not(test), no_std)]` in `src/lib.rs`.
  - Expanded host unit test suite to 48 passing tests covering 255-parameter pooling, hidden flag filtering, device pruning, and framing validation with zero hardware dependencies.
- **TBS-Agent Style Multi-Device Discovery & Device Picker ([`src/crsf/mod.rs`](src/crsf/mod.rs), [`src/ui/menu/screens/elrs.rs`](src/ui/menu/screens/elrs.rs))**:
  - Broadcasts 1 Hz discovery pings and registers all responding bus devices (transmitters `0xEE`, receivers `0xEC`, flight controllers `0xC8`) into a deduplicated table (`DiscoveredDevice`).
  - Presents an interactive `CRSF DEVICES` screen with role tags (`[TX]`, `[RX]`, `[FC]`), allowing pilots to configure either the transmitter module or over-the-air receiver directly.
- **Hierarchical Subfolder Tree Navigation ([`src/crsf/mod.rs`](src/crsf/mod.rs), [`src/ui/menu/screens/elrs.rs`](src/ui/menu/screens/elrs.rs))**:
  - Filters parameters by `parent` ID, rendering folder items (`CRSF_TYPE_FOLDER`) with trailing chevron (`>`).
  - Pressing `[OK]` drills down into subfolders; pressing `[ESC]` ascends to the parent folder or returns to the Device Picker at root level.
- **Modal In-Place Parameter Option Editing ([`src/crsf/mod.rs`](src/crsf/mod.rs), [`src/ui/menu/screens/elrs.rs`](src/ui/menu/screens/elrs.rs))**:
  - Pressing `[OK]` on a `SELECT` parameter enters Edit Mode, displaying the tentative value with `< Option >` brackets.
  - `[UP]` / `[DOWN]` cycles options locally without transmitting premature serial packets; pressing `[OK]` commits and transmits `0x2D Param Write` frame; `[ESC]` cancels without changes.
- **Comprehensive CRSF Protocol Documentation ([`docs/CRSF_PROTOCOL_SPEC.md`](docs/CRSF_PROTOCOL_SPEC.md), [`docs/CRSF_ELRS_GUIDE.md`](docs/CRSF_ELRS_GUIDE.md))**:
  - Detailed byte-level framing breakdown, wire timing diagrams, CRC-8 DVB-S2 poly formulas, parameter state machine transitions, command action lifecycle, and manual verification walkthrough.

### Changed
- **FlySky Standard Microsecond Channel Conversion ([`src/crsf/protocol.rs`](src/crsf/protocol.rs))**:
  - Replaced magic numbers and aligned CRSF 11-bit scaling to standard FlySky microsecond boundaries: `988 µs` (172 counts), `1500 µs` (992 counts), and `2012 µs` (1811 counts).
  - Applied global constants across mixer, trim, and protocol modules.
- **TBS CRSF Wire Framing Specification Adherence ([`src/crsf/protocol.rs`](src/crsf/protocol.rs))**:
  - Aligned all outbound parameter read, parameter write, and command frames to begin with wire sync byte `0xC8` (`CRSF_SYNC_BYTE`) per TBS CRSF specification rather than the target address, resolving over-the-air receiver parameter loading.
- **Dynamic Wire Destination Addressing ([`src/crsf/protocol.rs`](src/crsf/protocol.rs))**:
  - Changed `build_param_ext_frame()` to dynamically assign payload destination byte (`out_frame[3] = target;`), properly routing frames to transmitter modules (`0xEE`), receivers (`0xEC`), or flight controllers (`0xC8`).

### Fixed
- **CRSF Target Device ID Isolation & Remote Receiver Hijack Prevention ([`src/crsf/mod.rs`](src/crsf/mod.rs))**:
  - Filtered `handle_device_info_frame()` and `handle_param_entry_frame()` to strictly match `CONFIG_ENGINE.device_id` (`0xEE`). Previously, when a bound remote receiver (`0xEC`, e.g. `RM RP4TD-M 2400`) broadcast `DEVICE_INFO` over the air, `CONFIG_ENGINE.device_id` was overwritten mid-handshake from `0xEE` to `0xEC` and `param_count` was overwritten from 21 to 11. This caused subsequent chunk requests to be sent over the air to `0xEC` instead of the local TX module, causing parameter 1 to stall and fail with `"No parameters found"`.
- **Multi-Frame Parameter Accumulator & Option Buffer Expansion ([`src/crsf/mod.rs`](src/crsf/mod.rs))**:
  - Expanded `CHUNK_BUF` from 96 bytes to 320 bytes to safely reassemble full 4-chunk parameter streams (e.g. ExpressLRS `"Packet Rate"` with 10 options).
  - Expanded `Parameter.options` and parsing buffers from 48 bytes to 160 bytes so long option lists are not truncated.
  - Increased `MAX_PARAMS` from 16 to 24 to fully accommodate modules with 21 parameters (such as RadioMaster RP2).
- **Over-The-Air Chunk Sequencing and Duplicate Filtering ([`src/crsf/mod.rs`](src/crsf/mod.rs))**:
  - Added `expect_chunks_remain` sequence checking in `handle_param_entry_frame()`, safely discarding duplicate or out-of-order chunks from RF re-transmissions without corrupting the chunk accumulator buffer.
- **Parameter Read Timeout and Retry Recovery ([`src/crsf/mod.rs`](src/crsf/mod.rs))**:
  - Implemented timeout tracking (500 ms for local TX `0xEE`, 1000 ms for remote receivers `0xEC`) with up to 4 retries before automatically advancing to the next parameter, preventing the handset from locking up indefinitely on `"loading parameter 01 of 11"`.
- **UI Menu Button Debounce on Configuration Launch ([`src/ui/menu/screens/setup.rs`](src/ui/menu/screens/setup.rs), [`src/ui/menu/screens/elrs.rs`](src/ui/menu/screens/elrs.rs))**:
  - Set `ctrl.waiting_release = true` when triggering `[Configure Module]` and retry clicks to prevent 700 µs loop repeat invocations while the physical `[OK]` button is held down.
- **CRSF Receiver Wire Filter Acceptance ([`src/crsf/mod.rs`](src/crsf/mod.rs))**:
  - Added `CRSF_ADDRESS_CRSF_RECEIVER` (`0xEC`) to the frame start address filter in `poll_telemetry()`.
- **Parser Inter-Byte Framing Timeout ([`src/crsf/mod.rs`](src/crsf/mod.rs))**:
  - Added `LAST_RX_BYTE_MS` tracking. If $\ge 3\text{ ms}$ of bus silence elapses with an incomplete frame in `RX_BUF`, `RX_LEN` automatically resets to 0 to prevent parser desynchronization.
- **RadioMaster RP2 Receiver Device Info Ingestion ([`src/crsf/mod.rs`](src/crsf/mod.rs))**:
  - Verified and regression-tested real-world 27-byte capture from RadioMaster RP2 ExpressLRS receiver (`0xC8 0x19 0x29 0xEA 0xEE 52 4D 20 52 50 32 ... 15 00 0D`), ensuring proper parsing of `"RM RP2"`, 21 parameters, and generation of the outbound parameter read response.

---

## [0.16.0-rc.5] - 2026-09-24

### Summary
Safety-critical release resolving the watchdog in-flight trap hazard by introducing hardware reset cause inspection via `RCC_CSR` (`IWDGRSTF` / `WWDGRSTF`), bypassing startup throttle/switch interlocks and DFU settling delays on warm reboot to guarantee deterministic flight recovery in under 2 ms, and adding comprehensive safety architecture documentation.

### Fixed
- **Watchdog In-Flight Trap Resolution (`862dd55`)**:
  - **Hardware Reset Cause Latching ([`src/chip/mod.rs`](src/chip/mod.rs))**: Implemented `chip::check_and_clear_reset_flags()` to inspect STM32 `RCC_CSR` for `IWDGRSTF` (Independent Watchdog) and `WWDGRSTF` (Window Watchdog) status bits before atomically clearing all reset flags via `RMVF`.
  - **$< 2\text{ ms}$ Flight Recovery Pipeline ([`src/main.rs`](src/main.rs))**:
    - **DFU Settling Delay Bypass**: Skips `boot::check_dfu_entry` (eliminating ~6.25 ms contact debounce delay and preventing unintentional System ROM bootloader entry mid-flight) and calls `boot::init_keys()` directly.
    - **Interlock Invalidation**: Inhibits bind-on-boot and direct calibration wizard modal entry when rebooting from a watchdog event.
    - **Pre-Flight Safety Check Bypass**: Bypasses the throttle-at-idle and switch-position warning loop (`SAFETY WARNING!`), which previously trapped the transmitter in an infinite warning state with over-the-air channels locked to 1000 µs failsafe during mid-flight reboots.
    - **Immediate Acoustic Warning**: Replaces the blocking melodic startup chime with a non-blocking 3-beep alarm pattern (`buzzer.play_tone_pattern(2600, 60, 40, 3)`), providing clear acoustic feedback to the pilot while immediately resuming the 100 Hz flight control loop.

### Documentation
- **Safety Architecture & Recovery Flowchart (`27a2e6e`)**:
  - **Watchdog Recovery Architecture ([`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md))**: Added Section 2.1 detailing hardware IWDG configuration (40 kHz LSI oscillator isolation, prescaler `/64`, reload `1250`, 2.0s timeout), bounded `IWDG_SR` synchronization (`10_000` iteration cap), debug halt freeze (`DBGMCU_APB1_FZ.DBG_IWDG_STOP`), and a complete recovery flowchart.
  - **Pilot Safety Alarms ([`docs/USER_GUIDE.md`](docs/USER_GUIDE.md))**: Added Level 5 to Section 8 detailing in-flight watchdog reset detection, interlock bypass, and acoustic alarms.
  - **Hardware Map & Roadmap ([`README.md`](README.md))**: Updated peripheral specifications and completed milestones in Phase 15.

---

## [0.16.0-rc.4] - 2026-09-23

### Summary
Comprehensive architectural upgrade migrating the peripheral driver layer to direct register access via the Peripheral Access Crate (`pac`), implementing a 2.0-second hardware watchdog with debug halt freezing, introducing an 8 KB 4-page append-only log storage engine powered by `sequential-storage` (yielding sub-3ms non-blocking saves with zero page erases on edits), refining USB composite mode with silent CLI connection, and synchronizing all project documentation.

### Added
- **Pure PAC Hardware Peripheral Architecture (`7c45a2c`)**:
  - **System Clock & LSI Stabilization ([`src/chip/mod.rs`](src/chip/mod.rs))**: Migrated clock configuration and flash latency setup to pure PAC (`pac::RCC` and `pac::FLASH`). Added explicit LSI enable (`RCC_CSR.lsion`) with bounded wait loop on `RCC_CSR.lsirdy` to guarantee the 40 kHz internal low-speed oscillator is stable prior to peripheral and watchdog activation.
  - **Key Matrix Scanning ([`src/boot.rs`](src/boot.rs))**: Migrated `init_keys()` and `scan_keys()` to `pac::GPIOC`, `pac::GPIOD`, `pac::GPIOF`, and `pac::RCC`.
  - **Piezo PWM Buzzer ([`src/buzzer.rs`](src/buzzer.rs))**: Migrated PA8 alternate function routing and TIM1 PWM setup to `pac::GPIOA`, `pac::TIM1`, and `pac::RCC`.
  - **ST7567 LCD Driver ([`src/display/st7567.rs`](src/display/st7567.rs))**: Migrated 8-bit parallel bus control (`GPIOE->ODR`) and control strobe sequencing to direct PAC registers. Framebuffer is explicitly cleared (`clear_buffer()`) and pushed to the display (`flush()`) *before* backlight PWM is turned on, preventing power-on visual noise.
- **Deterministic 2.0s Hardware Watchdog (`b4deb69`)**:
  - Independent hardware watchdog implemented via `pac::IWDG` clocked by the 40 kHz LSI oscillator with prescaler `/128` (PR=5, 312.5 Hz tick rate) and reload count `625` (exact 2.000s timeout).
  - **Debug Halt Freezing**: Sets `DBGMCU_APB1_FZ.DBG_IWDG_STOP` with `RCC_APB2ENR.DBGMCUEN` pre-enabled, allowing SWD debuggers (ST-Link, probe-rs, GDB) to pause CPU execution on breakpoints without triggering watchdog resets.
  - **Standalone Zero-Cost Feed**: Inlined `watchdog::feed()` writing key `0xAAAA` to `IWDG_KR`, called at ~500 Hz at the bottom of the main execution loop and during storage operations.
- **Log-Structured Append-Only Flash Storage Engine (`832a72b`)**:
  - **4-Page Memory Allocation**: Pages 60, 61, 62, and 63 (`0x0801_E000 .. 0x0802_0000`, 8,192 bytes total) reserved exclusively for non-volatile storage.
  - **Log-Structured Engine**: Powered by `sequential-storage` (`sequential_storage::map`), mapping Key 0 to `RadioConfig` (128 bytes) and Keys 1..20 to `ModelConfig` profiles (128 bytes each).
  - **Sub-3ms Non-Blocking Saves**: Incremental updates append only ~132 bytes to the open log page in **~2.8 ms with zero page erases**, eliminating the ~50 ms UI stall and loop jitter of whole-page erasing.
  - **Automatic Wear-Levelled Compaction**: When all 4 sectors become full of historical revisions, `sequential-storage` automatically compacts active records into a newly erased page, rotating evenly across Pages 60–63.
  - **Multi-Tier Legacy Migration**: Probes sequential storage first; if empty, automatically imports legacy v3 snapshot data from Page 62 (`0x0801_F000`) or legacy v1/v2 data from Page 63 (`0x0801_F800`) before committing factory defaults.
- **Pure PAC Flash Driver (`FlashStorage`)**:
  - Direct PAC register implementation of `embedded_storage::nor_flash::NorFlash` and `MultiwriteNorFlash` using `pac::FLASH`.
  - Flash unlock sequence via `FLASH_KEYR` (`0x4567_0123`, `0xCDEF_89AB`) and status flag hygiene (`EOP`, `WRPRTERR`, `PGERR`).
- **Main Event Loop & Safety Lifecycle Integration (`1fd6a85`)**:
  - Deterministic boot order: early watchdog feed -> DFU check -> clock init & LSI stabilization -> SysTick -> clean LCD wipe -> watchdog start -> peripheral init -> pre-flight check -> main loop.
  - 100% stick throw preservation with adaptive pre-flight checks: uncalibrated checks raw ADC counts (`state.raw[2] > 1400`), calibrated checks normalized pulses (`state.sticks.throttle > -900`).
- **USB Composite Mode & Silent CLI Experience (`fc8c88f`)**:
  - EdgeTX composite device identity (`0x1209:0x4968`) with Interface Association Descriptors (IAD) enabling simultaneous 100 Hz HID Gamepad and CDC-ACM Virtual COM port.
  - Silent terminal connection: eliminated unsolicited banner transmission on USB enumeration, preventing buffer stalls, FIFO packet drops, and truncated greetings in terminal emulators (`picocom`, `minicom`, PuTTY).
  - Interactive prompt `i6x> ` rendered upon `[Enter]`, with built-in commands: `help`, `status`, `channels`, `telem`, `stream` (continuous 10 Hz JSON telemetry streaming, any key to pause), and `reboot`.

### Changed
- **Memory Map Partitioning (`memory.x`)**:
  - Clamped application flash partition `FLASH (rx)` to `120K` (`0x0800_0000 .. 0x0801_DFFF`, Pages 0–59), physically preventing linker code overflow from invading the storage sector at `0x0801_E000`.
- **Comprehensive Documentation Synchronization (`14874cf`)**:
  - Fully updated [`README.md`](README.md), [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md), [`docs/CALIBRATION_AND_STORAGE.md`](docs/CALIBRATION_AND_STORAGE.md), [`docs/HARDWARE_REFERENCE.md`](docs/HARDWARE_REFERENCE.md), [`docs/USB_SUBSYSTEM.md`](docs/USB_SUBSYSTEM.md), [`docs/MIXER.md`](docs/MIXER.md), and [`docs/USER_GUIDE.md`](docs/USER_GUIDE.md) to reflect PAC drivers, watchdog timing, 4-page sequential storage, and USB composite CLI.

### Fixed
- **Flash Control Register LOCK Bit Re-Assertion (`d6bea38`)**:
  - **Issue**: Standard `modify()` writes on `FLASH_CR` in `stm32f0xx-hal` re-wrote the read state of bit 7 (`LOCK`), inadvertently re-locking the flash peripheral before page erase or halfword programming could execute.
  - **Resolution**: Implemented PAC register writes using `write_with_zero` on `FLASH_CR` with `LOCK = 0`, ensuring flash remains unlocked throughout erase and write sequences.
- **Flash Status Register Error Flag Clearing & Page Erase Sequence (`4d3e244`)**:
  - **Issue**: Lingering `PGERR` or `WRPRTERR` flags from prior power cycles blocked subsequent erase operations.
  - **Resolution**: Cleared all status flags prior to operation and followed ST programming manual sequence (`PER` set, `AR` address write, `STRT` assert, `BSY` poll, `PER` clear).
- **Watchdog APB1 Freeze HardFault (`b4deb69`)**:
  - **Issue**: Writing to `DBGMCU_APB1_FZ` during startup caused an immediate bus fault and continuous buzzer lockup because the DBGMCU clock was not enabled.
  - **Resolution**: Asserted `RCC_APB2ENR.DBGMCUEN` before setting `DBGMCU_APB1_FZ.DBG_IWDG_STOP`.
- **USB Terminal Corrupted Greeting Banner (`fc8c88f`)**:
  - **Issue**: Sending an unsolicited 160-byte greeting banner immediately upon USB bus configuration caused terminal emulators connected later (via `picocom /dev/ttyACM0`) to display partial leftover fragments (`================================`).
  - **Resolution**: Removed automatic enumeration banner; terminal connects silently and provides clean interactive CLI on demand.

### Firmware Footprint Verification
```text
   text    data     bss     dec     hex filename
  89432    1876    1128   92436   16914 flysky-i6x-rs
```
- **Application Flash (.text + .data)**: **91,308 bytes (~89.2 KB)** used out of **120 KB (122,880 bytes)** code partition (**>30.8 KB / 25.7% free headroom**).
- **Static RAM (.data + .bss)**: **3,004 bytes (~2.9 KB)** out of **16 KB (16,384 bytes)** total SRAM (**>81% free**, >6.3 KB stack margin).
- **Non-Volatile Storage**: **8,192 bytes** (Pages 60–63, `0x0801_E000 .. 0x0802_0000`).

---

## [0.16.0-rc.1] - 2026-09-21

### Added
- **Unified UI Subsystem (`src/ui/`)**:
  - `src/ui/widgets.rs`: Shared zero-allocation UI components (`draw_header`, `draw_footer`, `draw_footer_split`, `draw_bar_gauge`, `draw_channel_gauge`, `draw_progress_bar`, `draw_list_row`, `navigate_4slot_list`).
  - `src/ui/format.rs`: Shared zero-allocation stack formatters (`format_vbat`, `format_percent`, `format_throttle_percent`, `format_trim`, `u32_to_hex`, `u32_to_dec_5`, `u16_to_dec_4`, `i8_to_dec`, `u8_to_dec`).
  - `src/ui/dashboard/`: Modular 4-page live flight dashboard (`pages/gimbals.rs`, `pages/channels.rs`, `pages/model.rs`, `pages/telemetry.rs`, `status_bar.rs`).
  - `src/ui/menu/`: Modular settings menu decomposed into discrete screen controllers.
  - Standardized 8-pixel footer geometry ($y = 55$ divider, $y = 62$ `FONT_4X6` baseline) across all flight dashboards and settings screens, eliminating text clipping on 128px displays.
- **Rich Audio & Switch Chimes (PR #4)**:
  - Melodic welcome and goodbye chimes with selectable tone styles (`RICH` vs `SIMPLE`).
  - Per-model configurable arm switch assignments and armed/disarmed audio notifications.
- **ExpressLRS / CRSF Integration & Hardened Command Lifecycle**:
  - Native ELRS configuration engine with 8 parameter slots (`CRSF_FRAMETYPE_PARAMETER_READ` 0x2C / `PARAMETER_WRITE` 0x2D / `PARAMETER_ENTRY` 0x2B), labeled `ELRS Setup (Beta)`.
  - Robust non-blocking `ActiveCommandState` machine for actions (Wi-Fi, Bind, etc.) with automatic 250ms periodic `STATUS_POLL` transmission, watchdog timeouts, and interactive modal confirmation dialogs.
  - Unified extended parameter wire frame serialization via `build_param_ext_frame`.
  - Native CRSF telemetry sensor dashboard on Flight Page 3 (LQ, RSSI dBm, SNR, Antenna, Output Power, RF Rate, Battery Voltage, Capacity consumed).
  - Live JSON telemetry streaming over USB CDC Serial including CRSF telemetry fields.
  - Configurable external module power switch polarity (PC13 Active HIGH / Active LOW).

### Changed
- Slimmed `src/main.rs` by over 570 lines, delegating inline display rendering to `DashboardController`.
- Reduced Flash `.text` footprint by ~984 bytes via formatter and widget deduplication.

### Fixed
- **Critical Boot Stack Overflow & Reverse Throttle Fix (`dev-crsf`)**:
  - **Incident Summary**: When building the `dev-crsf` branch, the throttle stick was consistently inverted at boot (causing the "THROTTLE NOT AT IDLE!" startup alarm to require full stick-up to pass, channel 3 showing 2000 µs at idle, and Flight Page 1 showing 100% with stick down). Rerunning gimbal calibration completed successfully but did not resolve the inversion.
  - **Root Cause Analysis**:
    - During system boot, nested calls from `main()` -> `input::init()` -> `storage::load_config()` -> `storage::load_storage()` -> `RadioStorage::default_factory()` repeatedly allocated 2,688-byte `RadioStorage` instances by value on the stack.
    - Combined with `main()`'s 7.3 KB stack allocation, this pushed the call-chain stack depth to **15,428 bytes**—on an STM32F072 microcontroller with only **16,384 bytes (16 KB) of total SRAM**.
    - In commit `66a0b94`, the addition of `CONFIG_ENGINE` (896 bytes in `.data`) shifted static variables higher in memory, placing `THROTTLE_CALIB` at `0x2000_0a10`.
    - When the stack reached down to `0x2000_03dc` during `load_config()`, stack frames directly collided with and corrupted static RAM, specifically writing non-zero data into `0x2000_0a1a` (`THROTTLE_CALIB.invert = true`).
    - Because `apply_calibration()` only updated `min`, `center`, and `max` endpoints, `THROTTLE_CALIB.invert` remained permanently set to `true`, causing `normalize()` to negate -1000 to +1000.
  - **Resolution**:
    - **In-Place Storage Loading (`load_storage_into`)**: Eliminated pass-by-value stack instantiation of 2,688-byte `RadioStorage`. Flash data is read directly into caller-provided memory.
    - **Lightweight `load_config()`**: Refactored `storage::load_config()` to read only the 128-byte `RadioConfig` header directly from Flash without instantiating full 20-model `RadioStorage`.
    - **Lightweight `load_saved_rx_id()`**: Refactored AFHDS 2A receiver ID loading to read the 4-byte `rx_id` directly from Flash without stack allocations.
    - **BSS Relocation & Downsizing of `CONFIG_ENGINE`**: Relocated `CONFIG_ENGINE` from `.data` to `.bss` (setting `device_id` to 0 in const constructor and assigning `0xEE` on handshake start). Reduced `MAX_PARAMS` to 8 and optimized option buffers, reducing size from 952 bytes to 516 bytes and shrinking `.data` back to 1,776 bytes.
    - **Immutable Axis Inversion Flags**: Updated `input::apply_calibration()` to explicitly enforce `invert = false` on `THROTTLE_CALIB` and `YAW_CALIB`, and `invert = true` on `ROLL_CALIB` and `PITCH_CALIB`.
    - **Stack Safety Margin Restored**: Maximum boot stack usage dropped from **15.4 KB down to ~7.2 KB**, leaving **> 6.3 KB of guaranteed uncorrupted safety margin** between the stack and static RAM.
- **CRSF Protocol Framing & Sync Byte Compliance (`tbs-fpv/tbs-crsf-spec`)**:
  - **Serial Sync Byte Compliance (`0xC8`)**: Conformed all outgoing extended frames (`DEVICE_PING` 0x28, `PARAMETER_READ` 0x2C, `PARAMETER_WRITE` 0x2D) to start with `0xC8` (`CRSF_SYNC_BYTE`). Previously `build_ping_frame` emitted broadcast `0x00` on the wire and parameter frames emitted destination `0xEE`, causing external module serial parsers to discard packets.
  - **Frame Length Field Off-By-One Fix**: Corrected length field (`out_frame[1]`) from 5 to 6 in `build_param_read_frame()` and `build_param_write_frame()` to accurately encompass `Type (1) + Dest (1) + Origin (1) + Param (1) + Chunk/Val (1) + CRC (1) = 6` per TBS specification.
  - **Unbounded Null-Terminator Search**: Fixed premature loop exit when scanning device and parameter names with lengths $\ge$ 20 or $\ge$ 16 bytes, preventing memory offset miscalculations when parsing parameter counts, options lists, and current values.
  - **Multi-Chunk Parameter Retrieval & Rapid Pipeline**: Automatically request subsequent parameter chunks when `chunks_remain > 0`, and immediately dispatch parameter 1 request upon receiving device info `0x29`.
  - **ELRS Status Keep-Alive**: Extended telemetry parser to accept and keep the telemetry connection alive on incoming `0x2E` (`CRSF_FRAMETYPE_ELRS_STATUS`) packets.
---

## [0.15.1] - 2026-09-19

### Changed
- Bumped version and refreshed release artifacts.
- Clippy `-D warnings` cleanup across telemetry match guards.
- Cargo bare-metal harness configuration updates.

---

## [0.15.0] - 2026-09-19

### Added
- USB composite device mode (HID Joystick + CDC Serial simultaneous operation).
- Matrix mixer engine with 16 configurable mix rules.
- AFHDS 2A autonomous continuous telemetry stream and sensor parsing.
