# System Architecture and Timing Model

Ferrox is a bare-metal `#![no_std]` RC transmitter operating system built on a shared core crate (`ferrox-core`) and two MCU HAL crates (`ferrox-stm32f0` and `ferrox-stm32f4`). All buffers, framebuffers, and queues are allocated statically at compile time.

---

## 1. Workspace Layout and Clock Trees

### Workspace Crates

| Layer | Crate / Path | Responsibility |
| :--- | :--- | :--- |
| **Core Engine** | [`crates/ferrox-core/`](../crates/ferrox-core/) | `BoardProfile` traits, Q10 18-channel mixer (`mixer/`), Catmull-Rom curves, `SCHEMA_VERSION = 3` storage, pre-flight safety, calibration wizard, audio/WAV scheduler, SD telemetry logger, USB descriptors/HID/CLI/passthrough, RF protocol drivers (`rf/`, `crsf/`, `multiswitch.rs`), display renderers, and menu/dashboard UI. |
| **STM32F0 HAL** | [`crates/ferrox-stm32f0/`](../crates/ferrox-stm32f0/) | Direct PAC peripheral drivers for STM32F072 / APM32F072 (Cortex-M0 @ 48 MHz): clocks, ADC+DMA, A7105 SPI1, USART1/USART2 with hardware inversion, I2C2 EEPROM, FT6236 touch, ST7567 parallel LCD, TIM1 buzzer, TIM15 trainer CPPM, direct PMA USB 2.0, and IWDG. |
| **STM32F4 HAL** | [`crates/ferrox-stm32f4/`](../crates/ferrox-stm32f4/) | Direct PAC peripheral drivers for STM32F407 / STM32F405 (Cortex-M4F @ 168 MHz): `Qx7HalDescriptor` board table, dual-module UART/DMA (`USART1`/`USART3`/`USART2`/`USART6` + `TIM8_CH1` soft-serial), SPI2 microSD, I2C EEPROM, DAC1+DMA1 audio and tone buzzer, direct OTG_FS USB 2.0, WS2812 DMA strip (GX12), and IWDG. |
| **STM32F0 Boards** | [`boards/ferrox-i6s/`](../boards/ferrox-i6s/), [`boards/ferrox-i6x/`](../boards/ferrox-i6x/) | Entry crates for FlySky FS-i6S (plus Turnigy i6S and auto-detected Turnigy Evolution) and FlySky FS-i6X. |
| **STM32F4 Board Crate** | [`boards/ferrox-f4/`](../boards/ferrox-f4/) | Feature-selected entry crate for all 11 STM32F4 targets (TX12 MKII, T-Pro V2, Pocket, Boxer, Zorro, GX12, T12, QX7, X9D+, X9E, AT9S Pro), supporting direct DFU (`0x08000000`) and EdgeTX SD bootloader (`0x08008000`) linking. |

### MCU Clock Configuration

| Architecture | Core Clock | Oscillator / PLL | USB 48 MHz Clock | Implementation |
| :--- | :--- | :--- | :--- | :--- |
| **STM32F072 / APM32F072** | 48 MHz (AHB/APB = 48 MHz, 1 Flash wait state) | 8 MHz HSE x 6 | `USBSW = 1` (PLLCLK via `RCC_CFGR3`) | [`crates/ferrox-stm32f0/src/chip.rs`](../crates/ferrox-stm32f0/src/chip.rs) |
| **STM32F407 / STM32F405** | 168 MHz (AHB = 168 MHz, APB1 = 42 MHz, APB2 = 84 MHz) | 12 MHz HSE + Main PLL (`PLLQ = 7`) | PLL 48 MHz output to `OTG_FS` | [`crates/ferrox-stm32f4/src/chip.rs`](../crates/ferrox-stm32f4/src/chip.rs) |

---

## 2. Real-Time Execution and Interrupt Priorities

Ferrox separates deterministic RF packet output from UI rendering, storage I/O, and USB traffic.

```mermaid
flowchart TD
    subgraph Interrupts ["Hardware Interrupts and DMA"]
        UART_RX["RF UART RX ISR / DMA (High Priority)<br>Buffers CRSF, S.Port, HoTT, and DSM telemetry"]
        RF_TIM["RF Frame Timer (TIM16 @ 259.74 Hz on F0)<br>Reads lock-free CHANNEL_BUFFER and clocks A7105"]
        EXTI_RF["A7105 GIO2 EXTI (F0)<br>Handles TX complete and RX telemetry windows"]
        ADC_DMA["ADC1 Circular DMA<br>Samples sticks, pots, switches, and VBAT autonomously"]
        TRAINER["Trainer Timer (TIM15 on F0 / TIM12 on F4)<br>CPPM output and 0.5 us input capture"]
        AUDIO_DMA["Audio Output (TIM1 PWM on F0 / DAC1+DMA1 on F4)<br>Non-blocking tones and WAV playback"]
        USB_IRQ["USB Interrupt (Lowest Peripheral Priority)<br>HID gamepad, CDC-ACM CLI, and UART passthrough"]
        IWDG["Hardware Watchdog (IWDG on 40 kHz / 32 kHz LSI)<br>Autonomous reset guard"]
    end

    subgraph Main_Loop ["Main Loop"]
        FEED["1. Feed IWDG"]
        KEYS["2. Poll keys, roller, or touch"]
        FLIGHT["3. FlightPipeline::tick (fast path)<br>Filter ADC -> Mixer Q10 -> Publish triple buffer"]
        IDLE["4. BackgroundIdleManager::tick (~30 Hz)<br>Power manager, UI screens, LCD flush, WAV streaming, SD log"]
    end

    ADC_DMA -.-> FLIGHT
    FEED --> KEYS --> FLIGHT --> IDLE
    FLIGHT -. Lock-free triple buffer .-> RF_TIM
    FLIGHT -. Channel frames .-> UART_RX
    FEED -. Reload .-> IWDG
```

### Priority Rules
- **RF Serial Telemetry RX (`USART1`/`USART2`/`USART3`/`USART6`):** Assigned high NVIC priority (and circular DMA on STM32F4) so high-rate CRSF frames (up to 5.25 Mbaud internal / 3.75 Mbaud external 1-wire on STM32F4, 2.25 Mbaud on STM32F0) never overrun during LCD flushes or SD reads.
- **RF Packet Timing (`TIM16` and `EXTI2_3` on STM32F0):** Priority `0x80` fires every `3.850 ms` (`259.74 Hz`) for AFHDS 2A hopping and reads channel pulses from the lock-free SPSC triple buffer (`CHANNEL_BUFFER`) without disabling interrupts.
- **USB Full-Speed / OTG_FS:** Assigned lower priority (`0xC0`) than RF timing and UART RX so host stalls or bulk transfers cannot delay an RF frame.
- **Flight Pipeline vs. UI:** `FlightPipeline::tick` computes conditioned inputs and Q10 mixer outputs every main loop pass, while `BackgroundIdleManager::tick` throttles LCD rendering to ~30 Hz and defers EEPROM/SD writes until the model is disarmed.

---

## 3. Hardware Watchdog and In-Flight Recovery

The Independent Watchdog (`IWDG`) runs on the internal low-speed RC oscillator (`LSI`), independent of the main crystal (`HSE`) and PLL.

```mermaid
flowchart TD
    BOOT["MCU Reset Vector"] --> LATCH["Latch soft power pin immediately"]
    LATCH --> CSR["Read and clear RCC_CSR reset flags"]
    CSR --> CHECK{"IWDG or WWDG Reset?"}

    CHECK -- "No (Cold Boot)" --> DFU["Check DFU combo / magic flag"]
    DFU --> CLOCKS1["Init clocks, storage, splash screen, safety interlock"]
    CLOCKS1 --> LOOP["Enter FlightPipeline"]

    CHECK -- "Yes (In-Flight Recovery)" --> FAST["Bypass DFU wait, splash, bind-on-boot, and safety trap"]
    FAST --> ALERT["Play non-blocking alert chirp"]
    ALERT --> LOOP
```

### Why Recovery Bypasses Pre-Flight Checks
If ESD or a voltage sag triggers an unexpected watchdog reset mid-flight, the pilot's throttle is already raised and flight switches are active. Running cold-boot safety interlocks would lock RF output to failsafe and trap the pilot on a warning screen.

When `check_and_clear_reset_flags()` detects `IWDGRSTF` or `WWDGRSTF`:
1. The boot sequence skips DFU contact-settling waits, bind-on-boot, calibration prompts, and the startup splash screen.
2. Ferrox initializes clocks, ADC/DMA, storage, and RF immediately and bypasses the pre-flight safety modal.
3. The buzzer plays a non-blocking alert pattern while active RF packets resume within milliseconds, well inside standard receiver failsafe windows.

During SWD debugging, `DBGMCU` halts the IWDG counter whenever the core pauses at a breakpoint.

---

## 4. Memory Budgets and Zero-Heap Guarantees

Ferrox links no allocator (`alloc` is not used). Framebuffers, DMA ring buffers, and configuration caches occupy fixed static memory:

| Target Family | Flash Budget | SRAM Budget | Non-Volatile Storage |
| :--- | :--- | :--- | :--- |
| **STM32F072 / APM32F072** (FS-i6X, FS-i6S, Evolution) | 128 KB | 16 KB | External 16 KB I2C2 EEPROM (`0x50..=0x57`) |
| **STM32F407 / STM32F405** (TX12, T-Pro V2, Pocket, Boxer, Zorro, T12, QX7, X9D+, X9E, AT9S Pro) | 512 KB (480 KB with EdgeTX bootloader) | 128 KB + 64 KB CCM | I2C EEPROM + SPI2 microSD fallback (`/FERROX/`) |
| **STM32F407xG** (RadioMaster GX12) | 1024 KB | 128 KB + 64 KB CCM | I2C EEPROM + internal SPI flash |

Inspect live section sizes for any build with `cargo size`:

```bash
cargo size -p ferrox-i6s --bin ferrox-i6s --release --target thumbv6m-none-eabi -- -A
cargo size -p ferrox-i6x --bin ferrox-i6x --release --target thumbv6m-none-eabi -- -A
cargo size -p ferrox-f4 --bin ferrox-f4 --release --target thumbv7em-none-eabihf -- -A
```

---

## 5. Key Subsystems

- **Q10 Fixed-Point Mixer (`crates/ferrox-core/src/mixer/`):** Division-free `+/-1024` Q10 11-stage pipeline with Catmull-Rom throttle curves (`curve.rs`), 8 logical switches (`L1..L8`), 32 mix lines, and safety-after-reverse output clamping. See [MIXER.md](MIXER.md).
- **Voice Audio and FAT16/FAT32 Streaming (`crates/ferrox-core/src/fat.rs`, `audio/`):** Zero-heap FAT reader streams `/SOUNDS/<lang>/*.wav` one 512-byte sector at a time during idle ticks into `DAC1` (`PA4`) + `TIM6_TRGO` + `DMA1_Stream5` on STM32F4, sharing `PE12` (`AUDIO_MUTE`) with `DacToneBuzzer`.
- **RF Protocol Suite (`crates/ferrox-core/src/rf/`, `crsf/`):** Feature-gated `rf-afhds2a`, `rf-crsf` (`crsf-full`/`crsf-lite`), `rf-cc2500` (16 protocols), `rf-mpm` (85 protocols), `rf-dsm` (`dsm-fwd-prog`), and `multiswitch`.
- **SD Telemetry Logger (`crates/ferrox-core/src/telemetry_log.rs`, `sd-logging`):** Buffers 512-byte CSV flight log sectors to `/FERROX/` on microSD during idle ticks without blocking RF loops.
- **USB 2.0 and Module Flashing (`crates/ferrox-core/src/usb/`, `rf/mpm_flash.rs`):** Direct PAC USB HID gamepad, CDC-ACM CLI, USB-UART serial passthrough (`usb-passthrough`), and on-radio SD-card STK500 Multi-Module flashing.
