# Hardware Reference and Bring-Up Notes

Technical hardware reference for Ferrox transmitters on STM32F407 / STM32F405 and STM32F072 / APM32F072 microcontrollers.

---

## 1. RF Module and External Bay UART Matrix

Every STM32F4 target declares its physical bay (`BayConnectorKind`) and default internal module (`InternalModuleKind`) in [`crates/ferrox-core/src/board/qx7_family.rs`](../crates/ferrox-core/src/board/qx7_family.rs) and hardware pins in [`crates/ferrox-stm32f4/src/descriptor.rs`](../crates/ferrox-stm32f4/src/descriptor.rs). Inspect active routing live on the radio in `Diagnostics -> RF / UART`.

| Board(s) | External Bay | Internal RF UART | External CRSF Half-Duplex | External CRSF Full-Duplex | External MPM / CC2500 / DSM |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Pocket, Zorro, GX12** | 8-pin Nano | `USART1` (`PB6`/`PB7`) | `USART2` (`PD5`/`PD6` + `PD4` dir) | `USART6` (`PC6`/`PC7`) | Split `USART6` TX (`PC6`) + `USART2` RX (`PD6`) |
| **Jumper T-Pro V2** | 8-pin Nano | `USART3` (`PB10`/`PB11`, `PC6` PWR, `PF11` BOOT) | `USART2` (`PD5`/`PD6` + `PD4` dir) | `USART6` / `PA7` | Inverted `TIM8_CH1N` TX (`PA7`) + `USART2` RX (`PD6`) |
| **TX12 MKII, Boxer, QX7, X9D+ 2019, X9E, AT9S Pro** | 5-pin JR | `USART1` (`PB6`/`PB7`) | `USART2` (`PD5`/`PD6` + `PD4` dir) on Pin 5 | `USART6` (`PC6`/`PC7`) on Pins 1/2 | Split `USART6` TX (`PC6`, Pin 1) + `USART2` RX (`PD6`, Pin 5) |
| **Jumper T12 / T12 Pro** | 5-pin JR | `USART3` (`PB10`/`PB11`, `PC6` PWR) | `USART2` (`PD5`/`PD6` + `PD4` dir) on Pin 5 | `USART6` / `PA7` | Inverted `TIM8_CH1N` TX (`PA7`, Pin 1) + `USART2` RX (`PD6`, Pin 5) |
| **FlySky FS-i6X / FS-i6S / Evolution** | Aux Header | Internal A7105 (`SPI1`) | `USART2` (i6X) / `USART1` (i6S) `HDSEL` | Full-duplex on same USART | Hardware UART inversion (`TXINV`/`RXINV`) on same USART |

> **OEM Internal-Module Build Flags (`ferrox-f4`):** Override the default internal RF module at compile time with `internal-elrs`, `internal-cc2500`, or `internal-mpm` (for example `--features "pocket,internal-cc2500"`).

---

## 2. FlySky STM32F072 / APM32F072 Hardware

### Silicon Variants and Memory Map

- **Flash:** 128 KB (`0x0800_0000..0x0801_FFFF`, 64 pages of 2048 bytes).
- **SRAM:** 16 KB (`0x2000_0000..0x2000_3FFF`).
- **External Non-Volatile Storage:** 16 KB I2C EEPROM on `I2C2` (`PB10`/`PB11`, auto-probed `0x50..=0x57`).

| Parameter | STM32F072VB | APM32F072VB |
| :--- | :--- | :--- |
| **96-bit Silicon UID** | `0x1FFFF7AC` | `0x1FFFF7E8` |
| **System Memory ROM (DFU)** | `0x1FFFC800` | `0x1FFFC800` |
| **USB DFU VID:PID** | `0483:df11` | `314b:0106` |

### FS-i6S Power Latch, Touchscreen, and Front Buttons

- **Power Latch (`PB15`):** Must be driven HIGH first in `main()` (`power::init()`). If `PB15` floats or goes LOW, battery power drops immediately. `rcc_deinit()` preserves the `GPIOB` clock gate before jumping to ROM DFU so the radio stays powered over USB.
- **Power Sense (`PB14`):** Active LOW with internal pull-up. Holding for >= 1.5 s flushes pending storage and clears `PB15` to power off.
- **Blue Power LEDs:** `PD10` and `PD11` (active HIGH).
- **FT6236 Capacitive Touch (`I2C1` @ 400 kHz):** `PB8` (`SCL`), `PB9` (`SDA`), `PA15` (`TOUCH_RST` active LOW), `PC12` (`TOUCH_INT` active LOW), 7-bit address `0x38`. Native 320x320 touch coordinates map to the 128x64 LCD with a 90-degree swap:
  ```text
  x_lcd = (raw_y * 128) / 320
  y_lcd = 63 - (raw_x * 64) / 320
  ```
- **Front / Rear Buttons:** `PA9` (Left = Cancel / Trim Mod / `SE`), `PA10` (Right = OK / Instant Trim / Trim Mod / `SF`). Holding `PA9` + `PA10` during power-on jumps directly to ROM DFU (`0x1FFFC800`).

### ST7567 128x64 Parallel LCD (FS-i6S / FS-i6X)

| Signal | MCU Pin | Function |
| :--- | :--- | :--- |
| `D0..D7` | `PE0..PE7` | 8-bit 6800-mode parallel bus (`GPIOE->ODR[7:0]`) |
| `RS` | `PB3` | Low = Command, High = Graphic data |
| `RST` | `PB4` | Active LOW reset pulse (>= 20 us) |
| `RW` | `PB5` | Held LOW for write mode |
| `CS` | `PD2` | Held LOW |
| `E` | `PD7` | Data latched on High -> Low transition |

The ST7567 driver has 132 segment columns; the 128-pixel panel starts at Column 4 (`0x04`), organized as 8 vertical pages (1024-byte framebuffer).

### Backlight and Piezo Buzzer

- **Backlight:** Stock digital ON/OFF on `PF3` (active HIGH). Optional hardware PWM dimming mod wires `PC9` (`TIM3_CH4`, AF0) to the backlight base pad. Firmware drives both `PF3` and `PC9` so stock and modded radios both work. Do not wire to `PB1` (`PB1` is Switch `SD` / `ADC_IN9`).
- **Piezo Buzzer (`PA8`, `TIM1_CH1`, AF2):** `PSC = 47` (1.0 us tick), `ARR = 1_000_000 / freq_hz`, 50% duty cycle, `TIM1.BDTR.MOE = 1`.

### Safe DFU Jump Procedure (STM32F0)

1. Keep `GPIOB` enabled in `RCC_AHBENR` and keep `PB15` latched HIGH.
2. Disable `SysTick` and clear pending NVIC interrupts.
3. Remap System Memory to `0x0000_0000` (`SYSCFG_CFGR1.MEM_MODE = 0b01`).
4. Re-enable global interrupts (`cortex_m::interrupt::enable()`) so the ROM USB stack can enumerate.
5. Load `MSP` from `0x1FFFC800` and branch to `0x1FFFC804`.

### FS-i6S Analog Input Map (`crates/ferrox-stm32f0/src/adc.rs`)

| ADC Ch | Pin | Default Function | Notes |
| :--- | :--- | :--- | :--- |
| `CH0..CH3` | `PA0..PA3` | `RH`, `RV`, `LV`, `LH` gimbals | 12-bit circular DMA1 CH1 |
| `CH4..CH5` | `PA4`, `PA5` | `SA` (2-pos), `SB` (3-pos) | Configurable via `INPUT MODES` |
| `CH6..CH7` | `PA6`, `PA7` | `VRA`, `VRB` pots | Configurable via `INPUT MODES` |
| `CH8..CH9` | `PB0`, `PB1` | `SC` (3-pos), `SD` (2-pos) | Configurable via `INPUT MODES` |
| `CH10` | `PC0` | Battery voltage sense | 10 kOhm / 5.1 kOhm divider: `(raw * 977064) / 409500` mV |
| `CH11..CH15` | `PC1..PC5` | Extended `VRC..VRG` / `SWI..SWM` | Enabled when `Ext ADC (PC)` is on |

### Unified `ferrox-i6s` Image: Turnigy i6S and Turnigy Evolution

A single `ferrox-i6s` binary runs on FlySky FS-i6S, Turnigy i6S, and Turnigy Evolution:
- **Turnigy i6S:** Identical hardware to FS-i6S. Stock units often ship with STM32 Readout Protection (RDP) enabled; unlock once via STM32CubeProgrammer (*Read Unprotect*) or `dfu-util` before WebUSB DFU flashing.
- **Turnigy Evolution:** Auto-detected at boot after latching `PB15` via `PE10` pulldown or open-pin pull-up/pull-down probing on unpopulated `PA7` + `PB1`. Remaps and inverts gimbals (`PA3..PA0` -> `RH/RV/LV/LH`), clamps unpopulated `PA7`/`PB1`, and sets 1S LiPo battery warning defaults (`3.5 V`, gauge `4.2 V` max). Enter DFU by pulling `BOOT0` (`R59`) high while connecting USB.

### FS-i6S Expansion Headers (`J15`, `H1`, `J4`)

- **`J15`:** `PB6` (`USART1_TX` / 1-wire CRSF), `PB7` (`USART1_RX`), `PF10` (`TIM15_CH2` CPPM Out), `PF9` (`TIM15_CH1` Trainer In).
- **`H1`:** Right pin `PF6` (external module power, configurable `HIGH (N)` or `LOW (P)` in `Radio Setup -> H1 PF6 Pwr`), left pin `GND`.
- **`J4`:** 4-pin SWD header (`GND`, `PA14`/SH, `PA13`/SG, `3.3V`). Switch between `SWD (DBG)` and `SG/SH BTN` in `Radio Setup -> J4 Mode`.

---

## 3. STM32F4 Hardware Reference (Cortex-M4F @ 168 MHz)

`crates/ferrox-stm32f4/` implements all 11 Cortex-M4F transmitters through compile-time `Qx7HalDescriptor` descriptors (`descriptor.rs`).

### Common STM32F4 Subsystems
- **USB OTG_FS:** Top USB-C / data port (`PA11`/`PA12`). Powering off and plugging in USB enters ST System ROM DFU (`0483:df11`).
- **Audio and Tone Output:** `DAC1_OUT` (`PA4`) + `TIM6_TRGO` (WAV) / `TIM5_TRGO` (tones) + `DMA1_Stream5` + `PE12` (`AUDIO_MUTE` with amp warm-up lead-in).
- **microSD (SPI2):** `PB12` (`CS`), `PB13` (`SCK`), `PB14` (`MISO`), `PB15` (`MOSI`), `PD9` (`SD_DETECT`). Raw 512-byte sector driver (`sdcard.rs`) backs storage fallback, WAV playback, CSV logs, and SD MPM flashing.
- **DFU Entry:** `enter_dfu_bootloader()` resets USB OTG_FS and PLL while preserving the power-latch GPIO bank before jumping to `0x1FFF_0000`.

### Board-Specific Highlights

- **RadioMaster TX12 MKII and Pocket:** `STM32F407VET6` (512 KB Flash), 128x64 ST7567 SPI LCD, rotary encoder, internal ELRS/CC2500 on `USART1`, 5-pin JR bay (TX12) or 8-pin Nano bay (Pocket).
- **RadioMaster Boxer and Zorro:** `STM32F407VET6`, 128x64 ST7567 LCD, internal ELRS/CC2500/MPM on `USART1`. Boxer adds the 6-position button block on `PA5` (`ADC1_IN5`).
- **Jumper T-Pro V2 and T12 / T12 Pro:** `STM32F407VET6`, internal RF on `USART3` (`PB10`/`PB11`, `PC6` power), external bay TX on `PA7` (`TIM8_CH1N`). T-Pro V2 adds 128x64 OLED and 6 push-buttons with `PF5..PF0` LEDs.
- **RadioMaster GX12:** `STM32F407xG` (1024 KB Flash), 128x64 SSD1309 OLED (`PD11` VCC), FlySky serial Hall gimbals on `UART4`, dual PCA9555 I2C2 expanders (`0x74`/`0x75`, `PE15` reset) for `SA..SH` + `SW1..SW6`, 8-LED WS2812 strip on `PA8` (`TIM1_CH1` + `DMA2_Stream5`), internal ELRS Gemini on `USART1` (`PC4` PWR, `PB1` BOOT), and 8-pin Nano bay (`PE0` PWR).
- **FrSky Taranis Q X7 / X7S ACCESS, X9D+ 2019, and X9E:** `STM32F407VET6`, 128x64 LCD (Q X7) or 212x64 wide LCD (X9D+/X9E, 1696-byte framebuffer), inverted `PD4` S.Port direction on ACCESS/2019 hardware. External JR bay works in `v1.0.0`; internal ISRM `PXX2` is scheduled for `v1.1.0` (#68).
- **RadioLink AT9S Pro / AT10II:** `STM32F405/407`, 320x240 4bpp indexed color TFT canvas (`38,400` bytes in CCM RAM) expanded on the fly to RGB565 (`DARK_PALETTE` / `DAYLIGHT_PALETTE`).
