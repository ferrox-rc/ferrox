<p align="center">
  <img src="docs/img/logo.png" alt="Ferrox RC Logo" width="160" />
</p>

<h1 align="center">ferrox</h1>

<p align="center">
  <a href="https://discord.gg/Gw4JS7skCq"><img src="https://img.shields.io/badge/Discord-Join%20Ferrox%20RC-5865F2?style=for-the-badge&logo=discord&logoColor=white" alt="Discord" /></a>
  <a href="https://github.com/ferrox-rc/ferrox/releases"><img src="https://img.shields.io/github/v/release/ferrox-rc/ferrox?include_prereleases&style=for-the-badge&label=Release" alt="Release" /></a>
  <a href="https://github.com/ferrox-rc/ferrox/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/ferrox-rc/ferrox/ci.yml?branch=main&style=for-the-badge&label=CI" alt="CI" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0-blue?style=for-the-badge" alt="License: GPL-3.0" /></a>
</p>

<p align="center">
  <strong>Bare-metal RC transmitter operating system written in <code>no_std</code> Rust.</strong>
</p>

Ferrox is open-source firmware for RC transmitters. It runs without a heap allocator (`no_std`), keeps RF packet timing deterministic, and supports both 128 KB Cortex-M0 radios (FlySky) and Cortex-M4F radios (RadioMaster, Jumper, FrSky, RadioLink).

---

## Quick Start

### Flash in a Browser (Recommended)

Use the [Ferrox-RC Web Flasher](https://ferroxrc.com/flasher) in Chrome, Edge, or Opera over WebUSB DFU. You do not need CLI tools or driver installers.

1. Put the transmitter into bootloader mode (see [Transmitter Shortcuts and Bootloader Entry](#transmitter-shortcuts-and-bootloader-entry)).
2. Connect the transmitter USB data port to your computer or phone.
3. Open [ferroxrc.com/flasher](https://ferroxrc.com/flasher), select your radio model, and click **Flash**.
4. Optional: open the **Custom Build** tab to choose only the protocols and features you need (`CRSF`, `CC2500`, `MPM 4-in-1`, `DSM Forward Prog`, `Soaring`, `Voice Audio`, `USB Passthrough`). Leave `edgetx-bootloader` unchecked for direct WebUSB DFU, or check it to download an `-sd.bin` file for SD card flashing.

### Flash with the EdgeTX SD Bootloader

Use this method on STM32F4 radios that already run EdgeTX.

1. Download or build `ferrox-<board>-sd.bin` from [Releases](https://github.com/ferrox-rc/ferrox/releases).
2. Copy `ferrox-<board>-sd.bin` to the `/FIRMWARE/` folder on the microSD card.
3. Hold both horizontal trims inward and press Power to enter the EdgeTX bootloader.
4. Select **Write Firmware**, pick the binary, and confirm.
5. Keep your stock EdgeTX `.bin` file in `/FIRMWARE/` so you can revert in seconds.

### First Power-On and Calibration

1. Turn the transmitter on.
2. Open the calibration wizard: hold `OK` at boot (FlySky) or open `Radio Setup -> Stick Calibration`.
3. Center all gimbals and pots (set throttle to 50%), then press `OK`.
4. Move every stick through its full corners and rotate every pot from stop to stop, then press `OK` to save.
5. Open `Model Setup` to select your model slot and RF protocol.

For full menus and operating instructions, read the [User Guide](docs/USER_GUIDE.md).

---

## Supported Radios

Ferrox selects hardware pinouts and UI layouts at compile time. For per-board switches, RF routing, and deferred features, see the [Hardware Support Matrix](docs/HARDWARE_SUPPORT.md).

| Transmitter Target | Status | Architecture | Display | RF Protocol Support | Storage |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **FlySky FS-i6X** | Verified | STM32F072 / APM32F072 (M0 @ 48 MHz) | 128x64 Mono LCD | Internal AFHDS 2A + External CRSF/ELRS, CC2500, DSM, MPM | 16 KB EEPROM |
| **FlySky FS-i6S / Turnigy i6S / Turnigy Evolution** | Verified (Evolution auto-detected) | STM32F072 / APM32F072 (M0 @ 48 MHz) | 128x64 Touch + Jog | Internal AFHDS 2A + External CRSF/ELRS, CC2500, DSM, MPM | 16 KB EEPROM |
| **RadioMaster TX12 MKII** | Verified | STM32F407 (M4F @ 168 MHz) | 128x64 Mono LCD + Roller | Internal ELRS / CC2500 (`USART1`) + JR Bay | EEPROM + MicroSD |
| **Jumper T-Pro V2** | Verified | STM32F407 (M4F @ 168 MHz) | 128x64 Mono OLED + Roller | Internal ELRS / CC2500 / 4-in-1 MPM (`USART3`) + Nano Bay | EEPROM + MicroSD |
| **RadioMaster Pocket** | Verified | STM32F407 (M4F @ 168 MHz) | 128x64 Mono LCD + Roller | Internal ELRS / CC2500 (`USART1`) + Nano Bay | EEPROM + MicroSD |
| **RadioMaster Zorro** | Verified | STM32F407 (M4F @ 168 MHz) | 128x64 Mono LCD + Roller | Internal ELRS / CC2500 / 4-in-1 MPM (`USART1`) + Nano Bay | EEPROM + MicroSD |
| **RadioMaster Boxer** | Experimental | STM32F407 (M4F @ 168 MHz) | 128x64 Mono LCD + Roller | Internal ELRS / CC2500 / 4-in-1 MPM (`USART1`) + JR Bay | EEPROM + MicroSD |
| **RadioMaster GX12** | Experimental | STM32F407 (M4F @ 168 MHz) | 128x64 Mono OLED + Roller | Internal ELRS Gemini (`USART1`) + Nano Bay | EEPROM + SPI Flash |
| **Jumper T12 / T12 Pro** | Experimental | STM32F407 (M4F @ 168 MHz) | 128x64 Mono LCD + Roller | Internal CC2500 / MPM (`USART3`) + JR Bay | EEPROM + MicroSD |
| **FrSky Taranis Q X7 / X7S ACCESS** | Experimental | STM32F407 (M4F @ 168 MHz) | 128x64 Mono LCD + Roller | External JR Bay (internal ISRM PXX2 planned for v1.1.0) | EEPROM + MicroSD |
| **FrSky Taranis X9D+ 2019** | Experimental | STM32F407 (M4F @ 168 MHz) | 212x64 Wide Mono LCD | External JR Bay (internal ISRM PXX2 planned for v1.1.0) | EEPROM + MicroSD |
| **FrSky Taranis X9E** | Experimental | STM32F407 (M4F @ 168 MHz) | 212x64 Wide Mono LCD | External JR Bay | EEPROM + MicroSD |
| **RadioLink AT9S Pro / AT10II** | Experimental | STM32F405/407 (M4F @ 168 MHz) | 320x240 Color TFT (4bpp) | Multi-Protocol + External CRSF/ELRS Bay | EEPROM + SPI Flash |

---

## Key Capabilities

### Flight Control and Mixing
- 18-channel Q10 fixed-point mixer with 32 freeform mix lines (`Add`, `Multiply`, `Replace`), curves, subtrim, endpoints, and safety-after-reverse throttle lockouts.
- Built-in mixer templates: Normal, Delta (Elevon), V-Tail, Flaperon, Differential Thrust, Tank, M-Tail, and Crow.
- Integer cubic exponential curves and 5-, 7-, or 9-point Catmull-Rom throttle curves (`ThC`).
- Stick Modes 1 to 4, 3-axis Instant Trim, digital trims with center and limit tones, and a dedicated Touch Trim page on FS-i6S and Turnigy Evolution.
- Eight logical switches (`L1..L8`) supporting comparators, sticky/edge triggers, timers, and boolean gates across mixers, timers, arm switches, and audio.
- F5J soaring suite with 30 s motor cutoff, 10 s zoom window, 10-minute working timer, launch height scoring, and altitude graph.

### RF Protocols (Native Configurators, No Lua)
- Dual-module UART routing on STM32F4 lets each model select the internal module or external JR/Nano bay.
- CRSF and ExpressLRS up to 5.25 Mbaud on STM32F4 (3.75 Mbaud external 1-wire S.Port, 2.25 Mbaud on STM32F0) with a built-in parameter configurator, Model Match (`RX Num`), signed RSSI/LQ/SNR/GAlt telemetry, and optional CRSF MultiSwitch (`Set4`).
- Dedicated CC2500 catalog (16 TI CC2500 protocols) and 4-in-1 Multi-Protocol Module catalog (85 protocols aligned with upstream v1.3.4+) with FrSky S.Port, HoTT, and DSM telemetry.
- Spektrum DSM2 and DSMX over native 125k 8N1 serial or 4-in-1 MPM, including on-radio Spektrum Forward Programming (`dsm-fwd-prog`).
- FlySky AFHDS 2A over internal A7105 SPI on STM32F0 radios, supporting 18-channel output, 2-way i-BUS telemetry, 1-way receivers (`FS-A3`), and range test mode.

### Audio, Variometer, and Logging
- Non-blocking WAV voice playback on STM32F4 using EdgeTX `/SOUNDS/<lang>/` voice packs, with separate `Voice Vol` and `Beep Vol` controls.
- Acoustic variometer with climb and sink deadbands, sink tone modes, switch assignment, and motor-run mute.
- Background CSV telemetry logging to microSD (`sd-logging`) triggered by arming or a switch.

### USB Simulator, CLI, and Module Flashing
- Direct PAC USB 2.0 stack (STM32F0 PMA and STM32F4 OTG_FS) with zero external USB crate dependencies.
- 100 Hz USB HID gamepad (8 axes, 16 buttons) that places the RF module into silent standby during simulator use.
- CDC-ACM serial CLI for live telemetry streaming, diagnostics, and software DFU reboot.
- USB-UART Serial Passthrough (`usb-passthrough`) and on-radio SD-card STK500 flashing to update internal and external RF modules.
- 8-channel CPPM Trainer Out and 0.5 us hardware capture Trainer In with instructor takeover.

---

## Transmitter Shortcuts and Bootloader Entry

| Action | FlySky FS-i6S / Evolution | FlySky FS-i6X | STM32F4 Radios |
| :--- | :--- | :--- | :--- |
| **Power ON** | Hold front power buttons | Slide power switch ON | Press and hold power button |
| **Power OFF** | Hold power buttons (>= 1.5 s) | Slide power switch OFF | Hold power button (>= 1.5 s) |
| **Cycle Dashboard** | Swipe UP/DOWN or edge tap | Press UP / DOWN | Scroll wheel or press PAGE |
| **Open Menu** | Tap center or hold `OK` | Hold `OK` | Press `SYS` / `MDL` or hold roller |
| **Calibrate Gimbals** | Hold `OK` at power-on | Hold `OK` at power-on | `Radio Setup -> Stick Calibration` |
| **EdgeTX Bootloader** | N/A | N/A | Hold both horizontal trims inward at power-on |
| **ROM DFU Bootloader** | Hold `PA9` + `PA10` at power-on (Evolution: pull `BOOT0` high) | Hold horizontal trims inward at power-on | Power off, connect top USB data port (or hold boot button) |
| **Software DFU Jump** | `System Info -> [OK] Reboot DFU` | `System Info -> [OK] Reboot DFU` | `System Info -> [OK] Reboot DFU` or CLI `dfu` |

---

## Building from Source

Install the bare-metal Rust targets and `cargo-binutils`:

```bash
rustup target add thumbv6m-none-eabi thumbv7em-none-eabihf
rustup component add llvm-tools-preview
cargo install cargo-binutils
```

Clone the repository and build a single board target (do not run a bare `cargo build --workspace` on embedded targets, because Cargo merges board features):

```bash
git clone https://github.com/ferrox-rc/ferrox.git
cd ferrox

# STM32F0 targets (FlySky)
cargo build-i6x
cargo build-i6s

# STM32F4 targets (direct DFU at 0x08000000)
cargo build-tx12
cargo build-tprov2
cargo build-pocket
cargo build-boxer
cargo build-zorro
cargo build-gx12
cargo build-t12
cargo build-qx7
cargo build-x9d
cargo build-x9e
cargo build-at9spro

# STM32F4 EdgeTX SD bootloader build (0x08008000)
cargo build-pocket-sd
```

### Creating `.bin` Images

```bash
# FlySky raw binaries
cargo objcopy -p ferrox-i6x --bin ferrox-i6x --release --target thumbv6m-none-eabi -- -O binary ferrox-i6x.bin
cargo objcopy -p ferrox-i6s --bin ferrox-i6s --release --target thumbv6m-none-eabi -- -O binary ferrox-i6s.bin

# STM32F4 EdgeTX SD bootloader images (adds required 32 KiB header padding)
./tools/build-sd-bin.sh tx12      # Linux / macOS
.\tools\build-sd-bin.bat tx12     # Windows
python3 tools/build-sd-bin.py tx12
```

---

## Documentation Index

### User and Hardware Support Guides
- [User Guide](docs/USER_GUIDE.md): Controls, dashboard pages, menu tree, timers, flashing, and safety interlocks.
- [Hardware Support Matrix](docs/HARDWARE_SUPPORT.md): Verified vs. Experimental status, per-board controls, RF routing, and deferred hardware features.
- [Pilot Hardware Tester Field Guide](docs/TESTER_FIELD_GUIDE.md): SD bootloader flashing, 5-minute test checklist, and rollback steps.
- [Hall Effect Gimbal Upgrade Guide](docs/HALL_GIMBALS.md): 3.3 V wiring, `HALL` mode toggle, and calibration.

### Hardware and Storage Reference
- [Hardware Reference](docs/HARDWARE_REFERENCE.md): STM32F4 and STM32F0 pinouts, UART matrices, displays, audio, and DFU boot behavior.
- [Flight Inputs and Digital Trims](docs/INPUT_SUBSYSTEM.md): ADC DMA mapping, `INPUT MODES`, filtering, and trim controls.
- [Calibration and Non-Volatile Storage](docs/CALIBRATION_AND_STORAGE.md): `SCHEMA_VERSION = 3` EEPROM/SD slot layout, CRC16 framing, and calibration wizard.

### Protocols and Subsystems
- [CRSF and ExpressLRS Guide](docs/CRSF_ELRS_GUIDE.md): High-speed UART DMA, telemetry fields, and native parameter configurator.
- [AFHDS 2A Protocol and A7105 Driver](docs/RF_PROTOCOL.md): SPI1 interface, FHSS hopping, 4-phase bind, and i-BUS telemetry.
- [Flight Control and 18-Channel Mixer](docs/MIXER.md): 11-stage Q10 pipeline, dual rates, expo, templates, and 32-line matrix mixer.
- [USB Subsystem Manual](docs/USB_SUBSYSTEM.md): Direct PAC USB 2.0 driver, HID simulator mode, CDC-ACM CLI, and USB-UART passthrough.

### Architecture, Testing, and Contributing
- [System Architecture and Timing Model](docs/ARCHITECTURE.md): Workspace crates, interrupt priorities, watchdog recovery, and audio streaming.
- [Testing Methodology](docs/TESTING.md): Host unit test harness, peripheral mocks, and adversarial protocol tests.
- [Contributing Guide](CONTRIBUTING.md): Branch naming, commit conventions, and pre-PR verification commands.
- [Changelog](CHANGELOG.md) and [Roadmap Tracker](TODO.md).

---

## License

Ferrox is licensed under the [GNU General Public License v3.0 (GPL-3.0)](LICENSE).
