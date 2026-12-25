# Hardware Support Matrix

This matrix lists verification status, physical controls, RF routing, and deferred hardware features for every Ferrox transmitter target.

> **Status Definitions**
> - **Verified:** Flashed and tested on physical radio hardware (controls, display, storage, and RF link).
> - **Experimental:** Drivers and pinouts match board schematics and EdgeTX targets and compile cleanly, but still need full on-hardware field verification. Enable the **Experimental** toggle in the [Ferrox Web Flasher](https://ferroxrc.com/flasher) to flash or build these targets.

---

## Transmitter Support Matrix

| Transmitter | Status | MCU / Display | Physical Controls | Internal RF | External Bay | Notes |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **FlySky FS-i6X** | Verified | STM32F072 / APM32F072, 128x64 LCD | 4 sticks, `SA..SD`, `VRA/VRB` (+ optional `SE/SF`, `P7` ADC mod) | AFHDS 2A (SPI A7105) | Aux header (`CRSF`, `CC2500`, `DSM`, `MPM`) | Full STM32F0 feature set |
| **FlySky FS-i6S / Turnigy i6S / Evolution** | Verified | STM32F072 / APM32F072, 128x64 Touch + Jog | 4 sticks, `SA..SD`, `VRA/VRB`, rear `SE/SF`, J4 `SG/SH`, optional `PC1..PC5` ADC | AFHDS 2A (SPI A7105) | Aux header (`CRSF`, `CC2500`, `DSM`, `MPM`) | Turnigy Evolution auto-detected at boot |
| **RadioMaster TX12 MKII** | Verified | STM32F407, 128x64 LCD + Roller | 4 sticks, `SA..SF`, `S1/S2` | ELRS / CC2500 (`USART1`) | 5-pin JR (`USART6` / S.Port `USART2`) | Field-tested on hardware |
| **Jumper T-Pro V2** | Verified | STM32F407, 128x64 OLED + Roller | 4 sticks, `SA..SH`, `S1/S2`, 6-button array (`SW1..SW6` + LEDs) | ELRS / CC2500 / 4-in-1 MPM (`USART3`, `PC6` PWR, `PF11` BOOT) | 8-pin Nano (`PA7` TIM8_CH1N / S.Port `USART2`) | `SW1..SW6` configurable in `INPUT MODES` (`6-POS`, `MOMENT`, `LATCH`) |
| **RadioMaster Pocket** | Experimental | STM32F407, 128x64 LCD + Roller | 4 sticks, `SA..SE`, `S1` | ELRS / CC2500 (`USART1`) | 8-pin Nano | Pinout aligned to EdgeTX `pocket.json`; awaiting field verification |
| **RadioMaster Zorro** | Experimental | STM32F407, 128x64 LCD + Roller | 4 sticks, `SA..SH`, `S1/S2` | ELRS / CC2500 / 4-in-1 MPM (`USART1`) | 8-pin Nano | Pinout aligned to EdgeTX `zorro.json`; awaiting field verification |
| **RadioMaster Boxer** | Experimental | STM32F407, 128x64 LCD + Roller | 4 sticks, `SA..SF`, `S1/S2`, 6-pos push-button block (`PA5` / `6P`) | ELRS / CC2500 / 4-in-1 MPM (`USART1`) | 5-pin JR | Pinout and `PA5` 6-pos ladder aligned to EdgeTX `boxer.json`; awaiting field verification |
| **RadioMaster GX12** | Experimental | STM32F407, 128x64 SSD1309 OLED + Roller | FlySky serial Hall gimbals (`UART4`), `SA..SH` + `SW1..SW6` (dual PCA9555), WS2812 switch LEDs (`PA8`), `P1/P2/SL1/SL2` | ELRS Gemini (`USART1`, `PC4` PWR) | 8-pin Nano (`PE0` PWR) | OLED `PD11` VCC, dual PCA9555 + `PE15` reset, `UART4` Hall gimbals, and 8-LED WS2812 strip wired vs. EdgeTX `gx12.json`; awaiting field verification |
| **Jumper T12 / T12 Pro** | Experimental | STM32F407, 128x64 LCD | 4 sticks, `SA..SF`, `S1/S2` | CC2500 / 4-in-1 MPM (`USART3`, `PC6` PWR) | 5-pin JR (`PA7` TIM8_CH1N) | Internal `USART3` and EEPROM `PB6/PB7` aligned to EdgeTX; awaiting field verification |
| **FrSky Taranis Q X7 / X7S ACCESS** | Experimental | STM32F407, 128x64 LCD + Roller | 4 sticks, `SA..SD`, `SF`, `SH`, `S1/S2` | Internal UART (`USART1`, `PC5` PWR); ISRM `PXX2` planned for `v1.1.0` | 5-pin JR (inverted S.Port dir) | External JR bay works in `v1.0.0`; internal ISRM planned for `v1.1.0` (#68) |
| **FrSky Taranis X9D+ 2019** | Experimental | STM32F407, 212x64 Wide LCD | 4 sticks, `SA..SH`, `S1/S2` | Internal UART (`USART1`); ISRM `PXX2` planned for `v1.1.0` | 5-pin JR | STM32F407 (`2019`) target; awaiting field verification |
| **FrSky Taranis X9E** | Experimental | STM32F407, 212x64 Wide LCD | 4 sticks, `SA..SH`, `S1/S2` | Internal UART (`USART1`) | 5-pin JR | Tray radio; secondary top LCD and extra ADC3 sliders deferred to `v1.1.0+` |
| **RadioLink AT9S Pro / AT10II** | Experimental | STM32F405/407, 320x240 TFT | 4 sticks, `SA..SH`, `S1/S2` | Multi-Protocol / External CRSF | External bay | Awaiting field verification |

---

## Physical Input Configuration (`INPUT MODES`)

Configure every switch, potentiometer, slider, and 6-button array on your radio in `Radio Setup -> INPUT MODES`:

- **Direction Reverse (`NORM` / `REV`):** Available on all physical switches (`SA..SH`), pots/sliders (`S1`, `S2`, `SL1`, `SL2`, `6P`), and 6-button arrays (`SW1..SW6`). Reversing a switch swaps Up and Down; reversing a pot negates travel; reversing `6-POS` mirrors positions `1..6` to `6..1`.
- **6-Button Function Switch Array (`SW1..SW6` on T-Pro V2 and GX12):**
  - `6-POS` (default): Mutually exclusive 6-position group driving active LEDs (`PF5..PF0` on T-Pro V2, WS2812 strip on GX12 `PA8`) and feeding the `6POS` source plus `FS1..FS6`.
  - `MOMENT`: Six independent momentary switches (`FS1..FS6`).
  - `LATCH`: Six independent push-on / push-off latched switches (`FS1..FS6`).
- **Boxer 6-Position Block (`6P`):** Connected to `PA5` (`ADC1_IN5`). Defaults to `6-POS` mode and feeds `VRC` (`6P`), `6POS`, and `FS1..FS6`.

---

## Protocol and Receiver Tooling

- **ExpressLRS / Crossfire (`CRSF`):** Built-in on-radio parameter configurator (no Lua scripts). Exposes `LQ %`, `1RSS -dBm`, `2RSS -dBm`, `SNR`, `TX PWR`, `PKT RATE`, `TRSS`, `TQLY`, `TSNR`, and auto-zeroed GPS `GAlt`.
- **4-in-1 Multi-Protocol Module (`MPM`):** 85 protocols aligned with upstream DIY-Multiprotocol-TX-Module v1.3.4+, including `FrSkyX`, `FrSkyX2`, `FrSkyA`, `AFHDS2A`, `DSMX/DSM2`, `SFHSS`, `HoTT`, `M-Link`, `Corona`, `Hitec`, and `FlySky`.
- **Spektrum DSM Forward Programming (`dsm-fwd-prog`):** Works on dedicated `SPEKTRUM DSM` modules and directly over a 4-in-1 MPM in `DSMX` or `DSM2` mode (`Protocol Setup -> DSM Tools: [Fwd Prog]`).

---

## Deferred Hardware Features (Post-`v1.0.0`)

These features are tracked in GitHub Issue [#66](https://github.com/ferrox-rc/ferrox/issues/66) and intentionally deferred past `v1.0.0`:

- **Internal FrSky ISRM (`PXX2`, `v1.1.0`, #68):** Native internal ISRM support on STM32F4 FrSky ACCESS/2019 radios (`Q X7 ACCESS`, `X9D+ 2019`) over `USART1` (`450,000` baud 8N1). Phase 1 covers ACCESS and ACCST D16 channels, Register/Bind, Failsafe, and S.Port telemetry. Phase 2 adds RX settings and FCC/LBT region readout (OTA RX flashing deferred).
- **STM32F205 Legacy EdgeTX Radios (`v1.2.0+`):** Porting `ferrox-stm32f4` peripherals to `STM32F205` (Cortex-M3 @ 120 MHz) to support FrSky Q X7 ACCST, X9D/X9D+, X9 Lite/S, X-Lite, Jumper T-Lite, older Jumper T8/T12, and RadioMaster TX12 Mk1.
- **Internal Bluetooth Module (`v1.1.0+`, board-gated):** Optional internal BT modules on Pocket, Boxer, GX12, and Taranis radios, planned with the `v1.1.0` wireless Trainer screen.
- **Protocol-Specific Receiver Config Modules (`v1.1.0+`, optional custom builds):** Native custom-build replacements for EdgeTX Lua receiver tools (FrSky ACCESS LuaPipe, SxR/SRx gyro wizard, HoTT text screen, Futaba S.Bus2).
- **X9E Secondary Top LCD and ADC3 Extra Sliders (`v1.1.0+`):** `v1.0.0` wires only the main 212x64 LCD and primary ADC1 inputs.
