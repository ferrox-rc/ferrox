# USB Subsystem Manual

This manual covers the direct PAC USB 2.0 stack in Ferrox across STM32F0 (`crates/ferrox-stm32f0/src/usb.rs`) and STM32F4 (`crates/ferrox-stm32f4/src/usb.rs`), including HID simulator mode, the CDC-ACM serial CLI, and USB-UART serial passthrough (`usb-passthrough`).

---

## 1. Architecture and Hardware

Ferrox implements its USB 2.0 Full-Speed (12 Mbps) device stack directly against STM32 PAC registers without external USB crates or heap allocations:

| Target Family | Peripheral | Pins | Clock Source |
| :--- | :--- | :--- | :--- |
| **STM32F072 / APM32F072** (FS-i6X, FS-i6S, Evolution) | USB Full-Speed + 1024 B PMA (`0x4000_6000`), internal 1.5 kOhm `DPPU` (`USB_BCDR` bit 15) | `PA11` (`DM`), `PA12` (`DP`) | 48 MHz PLLCLK (`RCC_CFGR3.USBSW = 1`) |
| **STM32F407 / STM32F405** (RadioMaster, Jumper, FrSky, RadioLink) | `OTG_FS` Device Core (top USB-C / data port) | `PA11` (`DM`), `PA12` (`DP`) | 48 MHz Main PLL (`PLLQ`) |

### Interrupt Priority and Flow Control
- USB interrupts run at lower NVIC priority (`0xC0`) than RF timing (`TIM16`, `EXTI2`) and RF UART RX interrupts so host traffic never stalls RF output.
- Bulk `EP2 OUT` holds hardware `NAK` whenever the passthrough RX ring has fewer than 64 free bytes and re-arms once drained, preventing dropped bytes during module flashing.

---

## 2. USB Modes (`Radio Setup -> USB Mode`)

| Mode | Value | HID Gamepad | CDC-ACM Serial | RF State When Connected | Typical Use |
| :--- | :---: | :---: | :---: | :--- | :--- |
| **`OFF`** | `0` | Off | Off | Active | Charge-only / no host enumeration |
| **`JOYSTICK`** | `1` | 100 Hz | Off | Silent standby (`0 mW`) | Flight simulators (Liftoff, Velocidrone, RealFlight, SeligSim) |
| **`SERIAL`** | `2` | Off | Active | Active | Telemetry streaming, diagnostics CLI, DFU reboot |
| **`COMPOSITE`** | `3` | 100 Hz | Active | Active | Simultaneous simulator and serial telemetry |

Changing `USB Mode` in `Radio Setup` triggers a brief USB disconnect so the host PC re-enumerates the new device without a radio reboot.

### USB Identities (`crates/ferrox-core/src/usb/descriptors.rs`)

| Mode | VID:PID | Compatibility |
| :--- | :--- | :--- |
| **Joystick (HID)** | `0x1209:0x4F54` | Standard OpenTX / EdgeTX HID joystick (driverless on Windows, macOS, Linux) |
| **Serial (CDC-ACM)** | `0x0483:0x5740` | Standard Virtual COM Port (`/dev/ttyACM0`, `COMx`) |
| **Composite** | `0x1209:0x4968` | HID + CDC-ACM via Interface Association Descriptor (IAD) |
| **Storage (MSC, STM32F4/H7)** | `0x0483:0x5720` | Standard Bulk-Only Transport (`0x08/0x06/0x50`) removable microSD disk (driverless) |

Product and serial strings come from `ActiveBoard` (or `Turnigy Evo *` when Evolution hardware is auto-detected).

---

## 3. USB HID Gamepad (Simulator Mode)

The 18-byte HID report sends 16 buttons and 8 analog axes at 100 Hz:
- **Bytes `0..2`:** 16 digital buttons (physical switches and channels 9 to 14; neutral switches UP report `0` released).
- **Bytes `2..18`:** 8 11-bit axes (`0..2047`, centered at `1024`) mapped from post-mixer channels `CH1..CH8` (`1000..2000 us`):
  ```text
  USB_Axis = ((Pulse_us - 1000) * 2047) / 1000
  ```

### Silent RF Standby
When `USB Mode` is `JOYSTICK` and a host cable is connected, Ferrox silences the active RF module (`0 mW`), pauses CPPM trainer output, and shows `U:SIM` on the dashboard. Unplugging USB or switching to `SERIAL` restores RF output automatically.

---

## 4. CDC-ACM Serial CLI (`crates/ferrox-core/src/usb/serial.rs`)

Connect at `115200 8N1` (no flow control). The port starts silent; press `Enter` to show the prompt.

| Command | Action |
| :--- | :--- |
| `help` | List all CLI commands |
| `status` | Print firmware version, active RF protocol, and a single telemetry frame |
| `channels` | Print all 18 post-mixer channel values (`CH1..CH18`) as JSON |
| `storage` | Print EEPROM bus detection, I2C address, and read/write diagnostics |
| `telem` | Print one JSON telemetry frame (`vbat`, `rssi`, `rx_v`, packet counters, CRSF block if active, `ch`) |
| `stream` | Stream JSON Lines (`ndjson`) telemetry at 10 Hz (press any key to stop) |
| `dfu` | Reboot into the MCU factory System ROM DFU bootloader |
| `reboot` | Trigger a clean software reset |

---

## 5. USB-UART Serial Passthrough (`usb-passthrough`)

Enabled by default in `full-f4` builds (opt-in on STM32F0 via `--features usb-passthrough`), [`crates/ferrox-core/src/usb/passthrough.rs`](../crates/ferrox-core/src/usb/passthrough.rs) bridges the USB CDC-ACM virtual COM port directly to the radio's internal or external RF UART and forwards USB `SET_LINE_CODING` baud, parity, and stop-bit changes.

Open `Diagnostics -> USB Passthrough` and pick a target:

| Target | Label | Default Framing | Purpose |
| :--- | :--- | :--- | :--- |
| `IntMpmBoot` | `INT MPM BOOT` | `57600 8E1` | Power-cycles internal RF with `BOOTCMD` HIGH for STM32 AN3155 flashing (`Flash-Multi` / `stm32flash`) |
| `IntUart` | `INT UART` | `400000 8N1` | Normal internal RF UART bridge (ELRS Configurator, diagnostics) |
| `ExtFull` | `EXT FULL` | `115200 8N1` | External JR/Nano full-duplex UART (`USART6` on F4, external UART on F0) |
| `ExtSport` | `EXT S.PORT` | `400000 8N1` | External Pin 5 S.Port half-duplex (`USART2` + `PD4` dir on F4) |

While passthrough is active, Ferrox silences normal RF polling so PC flashing tools have clean access to the module UART. Press `ESC`/`RTN` to exit passthrough and restore the prior USB mode.

---

## 6. USB Mass Storage (`usb-msc`, STM32F4 / H7)

Enabled by default in `full-f4` builds (0 bytes on STM32F0), [`crates/ferrox-core/src/usb/msc.rs`](../crates/ferrox-core/src/usb/msc.rs) implements USB Mass Storage Class Bulk-Only Transport (`BOT 1.0`) with a minimal SCSI removable disk profile (`INQUIRY`, `TEST UNIT READY`, `REQUEST SENSE`, `READ CAPACITY (10)`, `READ FORMAT CAPACITIES`, `MODE SENSE (6)/(10)`, `READ (10)`, `WRITE (10)`, `START STOP UNIT`, `PREVENT ALLOW MEDIUM REMOVAL`, `VERIFY (10)`).

Open **`Radio Setup -> USB Storage`** and press `OK` to mount the microSD card on Windows, macOS, Linux, or ChromeOS:
- **Armed Lockout & Exclusive Access:** Refuses to mount while armed, silences RF (`0 mW`), pauses CPPM Trainer Out, and pauses voice playback and SD telemetry logging while mounted.
- **Pre-Partition Raw EEPROM Protection:** Allows full host read/write inside the FAT16/FAT32 partition (`/MODELS/`, `/SOUNDS/`, `/FIRMWARE/`) while write-protecting LBA `0` (MBR) and the pre-partition raw virtual EEPROM gap on SD-backed radios.
- **Clean Unmount:** Supports host SCSI eject (`EJECTED` indicator) and restores the previous `USB Mode` on `ESC`/`RTN`.
- See [`docs/BACKUP_FORMAT.md`](BACKUP_FORMAT.md) for the portable `FXM3` / `FXR3` binary schema used by `/MODELS/*.FXM` and `/MODELS/RADIO.FXR`.
