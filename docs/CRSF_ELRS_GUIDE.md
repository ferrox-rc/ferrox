# CRSF and ExpressLRS Subsystem Guide

This guide covers hardware wiring, UART settings, telemetry decoding, and the built-in CRSF / ExpressLRS parameter configurator in Ferrox across STM32F4 and STM32F0 transmitters.

> [!IMPORTANT]
> **Bench Test Before Flying:** Perform bench failsafe checks and a physical ground range check whenever you configure a new RF module or receiver. Open-source RC firmware is provided as-is without warranty.

---

## 1. Hardware Interfaces and Routing

### STM32F4 Transmitters (`crates/ferrox-stm32f4/src/uart.rs`)
- **Internal ELRS / CRSF Module:** `USART1` (`PB6` TX / `PB7` RX) on RadioMaster Pocket, Zorro, Boxer, TX12 MKII, GX12, FrSky QX7/X9D+/X9E, and AT9S Pro; `USART3` (`PB10` TX / `PB11` RX, `PC6` power) on Jumper T-Pro V2 and T12.
- **External Bay Half-Duplex (S.Port / Pin 5):** `USART2` (`PD5` TX / `PD6` RX + `PD4` direction pin).
- **External Bay Full-Duplex (JR/Nano Pins 1/2):** `USART6` (`PC6` TX / `PC7` RX) with DMA RX.

Select internal or external bay per model in `Model Setup -> Module:`. Verify live route, baud rate, and `RXB`/`TXE` counters in `Diagnostics -> RF / UART`.

### FlySky STM32F0 Transmitters (`crates/ferrox-stm32f0/src/uart.rs`)
- **FS-i6S / Turnigy Evolution:** `USART1` on expansion connector `J15` (`PB6` TX or 1-wire half-duplex, `PB7` RX), module power on header `H1` (`PF6`, configurable active HIGH or active LOW in `Radio Setup -> H1 PF6 Pwr`).
- **FS-i6X:** `USART2` on the rear aux header.
- **Duplex Mode (`Protocol Setup -> Duplex:`):** Choose `Full (2W)` (separate TX/RX wires) or `Half (1W)` (single-wire open-drain `HDSEL` with self-echo suppression).
- **A7105 Deep Sleep:** Selecting `CRSF` automatically places the internal A7105 transceiver into deep sleep (`0x0F`) and turns off its PA/LNA switches.

### Supported Baud Rates
Set per model in `Protocol Setup -> Baud:` (automatically capped to each board and bus ceiling):
- `115.2k (Low)`: Legacy or bench debugging
- `400k (ELRS)`: Standard ExpressLRS / TBS Crossfire
- `420k (CRSF)`: Default CRSF legacy rate
- `921.6k (Fast)`: High-rate ExpressLRS (up to 500 Hz)
- `1.87M (1kHz)`: Minimum ExpressLRS baud rate for 1000 Hz (`F1000`)
- `2.25M`: High-speed ExpressLRS (max on STM32F072 `FS-i6S`/`FS-i6X`, `OVER8 = 0`)
- `3.75M`: High-speed STM32F4 ExpressLRS (max on STM32F4 external 1-wire S.Port Pin 5)
- `5.25M (Max)`: Maximum STM32F4 ExpressLRS (internal `USART1`/`USART3` DMA & external 2-wire `USART6` DMA)

### Arming Mode (`Protocol Setup -> Arm Mode:`)
- **`CH5 (Std)`:** Standard 26-byte `0x16` channel frame using `CH5` (`AUX1`) for arming.
- **`Switch`:** ExpressLRS 4.0+ 27-byte `0x16` frame carrying `CRSF_CHANNELS_STATUS_ARMED` driven by the model's `Arm Sw`, freeing `CH5` as a full proportional channel.

### Model Match (`RX Num`) and Dynamic Sync
- Ferrox supports `0x32` CRSF Model Match (`RX Num` `0..=63`) and `0x3A` OpenTX/ELRS dynamic sync frames so packet timing locks to the module's RF rate.
- `crsf-full` (default on STM32F4) enables `FLOAT` and `STRING` parameter editing and larger parameter caches; `crsf-lite` keeps STM32F072 builds compact inside 128 KB Flash.

---

## 2. Decoded CRSF Telemetry

When a model uses `CRSF`, `Model Setup -> Telem Setup` filters selectable tiles to CRSF metrics:

| Sensor | Source Frame | Display |
| :--- | :--- | :--- |
| `LQ` | `0x14` Link Statistics | Uplink link quality (`0..100%`) |
| `1RSS`, `2RSS` | `0x14` Link Statistics | Signed antenna 1 and 2 RSSI (`-dBm`, handles signed ELRS `int8` and unsigned CRSF magnitudes) |
| `SNR` | `0x14` Link Statistics | Uplink signal-to-noise ratio (`dB`) |
| `TRSS`, `TQLY`, `TSNR` | `0x14` Link Statistics | Downlink telemetry RSSI (`-dBm`), quality (`%`), and SNR (`dB`) |
| `TX PWR` | `0x14` / ELRS Status | Transmit power (`mW`) |
| `PKT RATE` | `0x14` `rf_mode` | Active packet rate (`50Hz`, `100Hz`, `150Hz`, `250Hz`, `333Hz`, `500Hz`, `D250`, `D500`, `F500`, `F1000`, etc.) |
| `RxBat`, `Curr`, `Cap` | `0x08` Battery Sensor | Flight battery voltage (`0.1 V`), current (`0.1 A`), capacity (`mAh`) |
| `GAlt` | `0x02` GPS | GPS altitude auto-zeroed to launch ground elevation (`m` or `ft` per `Radio Setup` units) |
| `VSpd` / `Alt` | `0x07` / `0x09` Vario / Baro | Vertical speed and barometric altitude |

---

## 3. Native On-Radio Configurator (`crates/ferrox-core/src/ui/menu/screens/crsf.rs`)

Ferrox implements the bidirectional CRSF parameter protocol (`0x28` Ping, `0x29` Device Info, `0x2B` Param Entry, `0x2C` Param Read, `0x2D` Param Write) directly in `#![no_std]` Rust with zero heap allocation and no Lua scripts.

### Opening and Selecting Devices
1. Open `Protocol Setup -> Configure Module`.
2. Ferrox broadcasts `0x28` device pings and lists up to 16 discovered devices (`[TX]`, `[RX]`, `[FC]`, `[VTX]`, `[WIFI]`, `[ESC1..4]`, `[OSD]`, etc.). Disconnected devices drop off after 3 seconds.
3. Highlight a device and press `OK` to load its root folder (`Param ID 0`).

### Folders, Parameters, and Commands
- **Folders (`>`):** Press `OK` to enter subfolders (up to 6 levels deep). Press `ESC`/`RTN` to return to the parent folder, or exit to the device picker from the root level.
- **Selections and Integers (`UINT8`, `INT8`, `UINT16`, `INT16`, plus `FLOAT`/`STRING` with `crsf-full`):** Press `OK` to enter edit mode (`< value >`), scroll to pick a value, press `OK` to send `0x2D Param Write`, or press `ESC` to cancel.
- **Commands (`[Bind]`, `[Wi-Fi Mode]`, etc.):** Press `OK` to trigger the command. When the module requests confirmation, Ferrox displays the module's confirmation prompt and polls status until completion.

### CRSF MultiSwitch (`--features multiswitch`)
Enable `multiswitch` to send CRSF `0x32`/`0xA1` double-CRC (`0xBA`/`0xD5`) `Set4` frames for up to 4x8 switch banks with preset labels (`SCHEMA_VERSION = 3`) and a dedicated dashboard toggle page (visible only on CRSF models).

---

## 4. USB Serial Telemetry JSON

In `SERIAL` or `COMPOSITE` USB mode, run `telem` or `stream` in the CLI to inspect live CRSF JSON output:

```json
{
  "vbat": 7.82,
  "rssi": 98,
  "rx_v": 16.40,
  "tx": 15820,
  "rx": 15798,
  "err": 0,
  "crsf": {
    "conn": true,
    "lq": 100,
    "rssi_dbm": -72,
    "snr_db": 12,
    "ant": 1,
    "pwr_mw": 100,
    "rf_rate": "250Hz",
    "rx_vbat_mv": 16400,
    "rx_cap_mah": 450
  },
  "ch": [1500, 1500, 1000, 1500, 1500, 1500, 1500, 1500, 1500, 1500, 1500, 1500, 1500, 1500, 1500, 1500, 1500, 1500]
}
```
