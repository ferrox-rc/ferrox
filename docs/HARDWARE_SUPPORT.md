# Hardware Support Matrix

This document tracks the verification status, physical control support, RF routing, and known limitations for every transmitter target supported by Ferrox.

> **Status definitions**
> - **Verified** — Flashed and verified on physical radio hardware (controls, display, storage, and RF link).
> - **Experimental** — Hardware descriptors and drivers are aligned to upstream board schematics/EdgeTX pinouts and compile cleanly, but are pending full on-hardware field verification. Enable the **Experimental** toggle in the [Ferrox Web Flasher](https://ferroxrc.com/flasher) to flash or build these targets.

---

## Transmitter Support Matrix

| Transmitter | Status | MCU / Display | Physical Controls | Internal RF | External Bay | Notes |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **FlySky FS-i6X** | **Verified** | STM32F072 / 128×64 LCD | 4 sticks, `SA–SD`, `VRA/VRB` (+ optional `SE/SF` & `P7` ADC mod) | AFHDS 2A (SPI A7105) | Aux header (`CRSF`, `CC2500`, `DSM`, `MPM`) | Full v1.0.0 feature set for F0 |
| **FlySky FS-i6S / Turnigy i6S / Evolution** | **Verified** | STM32F072 / 128×64 Touch + Jog | 4 sticks, `SA–SD`, `VRA/VRB`, rear `SE/SF`, J4 `SG/SH`, optional `PC1–5` ADC | AFHDS 2A (SPI A7105) | Aux header (`CRSF`, `CC2500`, `DSM`, `MPM`) | Turnigy Evolution auto-detected |
| **RadioMaster TX12 MKII** | **Verified** | STM32F407 / 128×64 LCD + Roller | 4 sticks, `SA–SF`, `S1/S2` | ELRS (`USART1`) / CC2500 | Full JR 5-pin (`USART6` / S.Port `USART2`) | Field-tested on hardware |
| **Jumper T-Pro V2** | **Verified** | STM32F407 / 128×64 OLED + Roller | 4 sticks, `SA–SH`, `S1/S2`, **6-button array (`SW1–SW6` + LEDs)** | ELRS / CC2500 / 4-in-1 MPM (`USART3`, `PC6` PWR, `PF11` BOOT) | Nano 8-pin (`PA7` TIM8_CH1N / S.Port `USART2`) | `SW1–SW6` configurable in `INPUT MODES` (`6-POS`, `MOMENT`, `LATCH`) |
| **RadioMaster Pocket** | **Experimental** | STM32F407 / 128×64 LCD + Roller | 4 sticks, `SA–SE`, `S1` | ELRS / CC2500 (`USART1`) | Nano 8-pin | Pinout verified vs. EdgeTX `pocket.json`; awaiting field verification |
| **RadioMaster Zorro** | **Experimental** | STM32F407 / 128×64 LCD + Roller | 4 sticks, `SA–SH`, `S1/S2` | ELRS / CC2500 / 4-in-1 MPM (`USART1`) | Nano 8-pin | Pinout verified vs. EdgeTX `zorro.json`; awaiting field verification |
| **RadioMaster Boxer** | **Experimental** | STM32F407 / 128×64 LCD + Roller | 4 sticks, `SA–SF`, `S1/S2`, **6-pos push-button block (`PA5` / `6P`)** | ELRS / CC2500 / 4-in-1 MPM (`USART1`) | Full JR 5-pin | Pinout + `PA5` 6-pos ladder verified vs. EdgeTX `boxer.json`; awaiting field verification |
| **RadioMaster GX12** | **Experimental** | STM32F407 / 128×64 SSD1309 OLED + Roller | FlySky serial Hall gimbals (`UART4`), `SA–SH` + `SW1–SW6` (dual PCA9555), `P1/P2/SL1/SL2` | ELRS Gemini (`USART1`, `PC4` PWR) | Nano 8-pin (`PE0` PWR) | OLED `PD11` VCC, dual PCA9555 + `PE15` reset, `UART4` Hall gimbals wired vs. EdgeTX `gx12.json`; awaiting field verification |
| **Jumper T12 / T12 Pro** | **Experimental** | STM32F407 / 128×64 LCD | 4 sticks, `SA–SF`, `S1/S2` | CC2500 / 4-in-1 MPM (`USART3`, `PC6` PWR) | Full JR 5-pin (`PA7` TIM8_CH1N) | Internal `USART3` + EEPROM `PB6/PB7` aligned to EdgeTX; awaiting field verification |
| **FrSky Taranis Q X7 / X7S ACCESS** | **Experimental** | STM32F407 / 128×64 LCD + Roller | 4 sticks, `SA–SD`, `SF`, `SH`, `S1/S2` | Internal UART (`USART1`, `PC5` PWR) | Full JR 5-pin (inverted S.Port dir) | Awaiting field verification |
| **FrSky Taranis X9D / X9D+** | **Experimental** | STM32F407 / 212×64 Wide LCD | 4 sticks, `SA–SH`, `S1/S2` | Internal UART (`USART1`) | Full JR 5-pin | STM32F407 (`2019`) target; awaiting field verification |
| **FrSky Taranis X9E** | **Experimental** | STM32F407 / 212×64 Wide LCD | 4 sticks, `SA–SH`, `S1/S2` | Internal UART (`USART1`) | Full JR 5-pin | Tray radio; secondary top LCD & extra ADC3 sliders not yet wired |
| **RadioLink AT9S Pro / AT10II** | **Experimental** | STM32F405/407 / 320×240 TFT | 4 sticks, `SA–SH`, `S1/S2` | Multi-Protocol / External CRSF | External bay | Awaiting field verification |

---

## Physical Input Configuration (`INPUT MODES`)

Every radio's physical switches, potentiometers/sliders, and 6-button arrays are configurable in **`Radio Setup -> INPUT MODES`**:

- **Per-input direction reverse (`NORM` / `REV`)**: Available on every physical switch (`SA–SH`), potentiometer/slider (`S1`, `S2`, `SL1`, `SL2`, `6P`), and 6-button function switch array (`SW1–SW6`). Reversing a switch flips `Up ↔ Down`; reversing a pot negates its travel; reversing `6-POS` mirrors positions `1..6 → 6..1`.
- **6-Button Function Switch Array (`SW1–SW6` on T-Pro V2 & GX12)**:
  - **`6-POS`** *(factory default)* — Mutually-exclusive 6-position group (lights active LED `PF5–PF0` on T-Pro V2; feeds the `6POS` channel/mix source and `FS1–FS6` switch conditions).
  - **`MOMENT`** — Each button acts as an independent momentary switch (`FS1–FS6`).
  - **`LATCH`** — Pressing a button toggles its independent latched state (`FS1–FS6`).
- **Boxer 6-Position Block (`6P`)**: Connected to `PA5` (`ADC1_IN5`), defaults to `6-POS` mode and feeds both `VRC` (`6P`) and `6POS` / `FS1–FS6`.

---

## Protocol & Receiver Tooling Notes

- **ExpressLRS / Crossfire (`CRSF`)**: Native built-in on-radio CRSF/ELRS parameter configurator (no Lua scripts required). Exposes `LQ %`, `1RSS -dBm`, `2RSS -dBm`, `SNR`, `TX PWR`, `PKT RATE`, `TRSS`, `TQLY`, `TSNR`, and GPS `GAlt` (auto-zeroed to launch altitude).
- **4-in-1 Multi-Protocol Module (`MPM`)**: Supports 85 protocols matching upstream DIY-Multiprotocol-TX-Module v1.3.4+ (including `FrSkyX`, `FrSkyX2`, `FrSkyA`, `AFHDS2A`, `DSMX/DSM2`, `SFHSS`, `HoTT`, `M-Link`, `Corona`, `Hitec`, `FlySky`, and more).
- **Spektrum DSM Forward Programming (`dsm-fwd-prog`)**: Works both on dedicated `SPEKTRUM DSM` modules **and** directly over a **4-in-1 MPM** when set to `DSMX` or `DSM2` mode (`Protocol Setup -> DSM Tools: [Fwd Prog]`).

---

## Known Limitations & Post-`v1.0.0` Roadmap

The following hardware features are intentionally deferred beyond `v1.0.0` so the initial release stays focused and thoroughly verified:

- **Internal Bluetooth Module (`v1.1.0+`, board-gated)**: Optional internal BT modules on Pocket, Boxer, GX12, and Taranis radios are planned alongside the `v1.1.0` wireless Trainer screen.
- **Protocol-Specific Receiver Config Modules (post-`v1.0.0` optional custom builds)**: Native replacements for EdgeTX Lua receiver scripts (FrSky SxR/SRx gyro calibration, HoTT, Futaba, and ACCESS receiver tools) are planned as optional custom-build modules rather than blocking `v1.0.0`.
- **GX12 RGB Switch LEDs (`v1.1.0+`)**: GX12's WS2812/TIM1 addressable RGB switch ring LEDs on `PA8` are not yet driven in `v1.0.0` (the 6 switches `SW1–SW6` and all 8 toggle switches `SA–SH` work via PCA9555).
- **X9E Secondary Top LCD & ADC3 Extra Sliders (`v1.1.0+`)**: Only the main 212×64 display and primary ADC1 inputs are wired in `v1.0.0`.
