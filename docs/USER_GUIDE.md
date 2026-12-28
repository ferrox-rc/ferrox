# Ferrox User Guide

This manual explains controls, dashboard pages, menus, RF setup, and flashing for Ferrox on STM32F4 (RadioMaster, Jumper, FrSky, RadioLink) and STM32F0 (FlySky FS-i6X, FS-i6S, Turnigy i6S, Turnigy Evolution) transmitters.

---

## 1. Controls and Navigation

| Radio Family | Navigation Input | Open Menu | Confirm / Edit | Back / Cancel | Cycle Dashboard |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **STM32F4 Rotary** (TX12 MKII, T-Pro V2, Pocket, Boxer, Zorro, GX12, T12, QX7, X9D+, X9E, AT9S Pro) | Scroll wheel and push buttons (`MDL`, `SYS`, `RTN`) | Press `MDL` or `SYS`, or hold wheel | Press wheel or `ENT` | `RTN` or `EXIT` | Scroll wheel on dashboard |
| **FlySky FS-i6X** | 4-key keypad (`UP`, `DN`, `OK`, `CANCEL`) | Hold `OK` | Press `OK` | `CANCEL` | Press `UP` or `DOWN` on dashboard |
| **FlySky FS-i6S / Turnigy Evolution** | Capacitive touch and rear/front buttons (`PA9`, `PA10`) | Tap center or hold `OK` | Tap row or press `OK` | Swipe left or press `CANCEL` | Swipe up/down or tap screen edges |

### Power-On and Pre-Flight Interlock

Hold the power button until the Ferrox splash screen appears, then release. If throttle is not at minimum or an assigned switch is out of its safe position, Ferrox holds RF output disabled and displays the warning until you clear the control.

---

## 2. Flight Dashboard Pages

Cycle through the standard dashboard pages during flight:

1. **Page 1 (Gimbals and Trims):** Live stick crosshairs, digital trim bars, active model name, battery voltage, RX link bars, PPM indicator (when active), and flight timer.
2. **Page 2 (Primary Channels `CH1..CH10`):** Real-time bar graphs (`988..2012 us`) after mixing, reversing, and safety overrides.
3. **Page 3 (Auxiliary Channels `CH11..CH18`):** Real-time bar graphs for channels 11 through 18.
4. **Page 4 (Flight View / Model Summary):** On STM32F4 (and STM32F0 builds with `advanced-telem`), defaults to the customizable large-font **Flight View** (`8x12` bold hero tiles for any two sensors/timers — default Timer 1 and RX Battery — plus compact trims, Arm/Safe badge, and live switch/pot strip). Switch between `FLIGHT` and classic `MODEL` view and pick `P4 Left` / `P4 Rght` sensors in `Model Setup -> Telemetry`. Default STM32F0 builds show the compact classic **Model Dashboard**.
5. **Page 5 (Telemetry and Custom Telemetry Dashboard):** Shows protocol-filtered signal, battery, GPS, vario, and individual **Timers 1–4** (`TIMER 1`..`TIMER 4`) across 4 tiles on all radios, expanding to `6-TILE` (2x3) and `8-TILE` (2x4) layouts plus **Session Min/Max** (`OK` / `ENT` short-press cycles `LIVE`, `MIN`, `MAX`) on STM32F4 and `advanced-telem` STM32F0 builds. Configure in `Model Setup -> Telemetry`. Stale live telemetry (> 2.5 s without packets) displays a `*` marker.
6. **Configurable Startup Page:** Choose which dashboard page (`P1 GIMBALS` through `P5 TELEM`) opens automatically at power-on in `Radio Setup -> Start Pg`.
7. **Optional Extra Pages:**
   - **Touch Trim Page (FS-i6S / Evolution):** Blind-tappable 3x2 grid for direct trim steps.
   - **MultiSwitch Page (CRSF models with `multiswitch`):** Direct toggle grid for CRSF MultiSwitch banks.
   - **F5J Altitude Page (models with `Soaring` enabled):** 10-minute altitude graph, 30 s motor timer, 10 s zoom window, and launch height score.

---

## 3. Digital Trims, Audio, Voice, and Variometer

- **Digital Trims:** Tone pitch shifts with trim offset, plays a center chirp at `0`, and sounds a low buzz at travel limits (`+/-25` steps). Trim changes auto-save after a 2-second idle delay when disarmed.
- **Throttle Trim (`Radio Setup -> Thr Trim`):** Choose `OFF` (locked), `IDLE` (adjusts low end only), or `LINEAR` (shifts full throttle travel).
- **Volume Controls (`Radio Setup`):** Set `Beep Vol` (10% to 100%), `Vario Vol` (`OFF` or 10% to 100%), and `Voice Vol` (STM32F4) independently, plus assign `Vol Pot` to any active potentiometer or slider for live master volume control across beeps, variometer tones, and voice prompts. Set `Voice Intv` to control how often periodic telemetry callouts repeat.
- **Voice Packs (STM32F4 with `voice-audio`):** Place standard EdgeTX voice files under `/SOUNDS/<lang>/` on the microSD card and pick the language in `Radio Setup`. Timer and telemetry readouts announce spoken units and labels (`minute0/1.wav`, `second0/1.wav`, `meter0/1.wav`, `foot0/1.wav`, `volt0/1.wav`, `percent0/1.wav`, `db0/1.wav`, `timovr1..3.wav`) with decimal voltage support (`0167..0176.wav`).
- **Variometer (`Model Setup -> Vario`):** Uses telemetry vertical speed or altitude delta. Configure climb/sink deadbands, sink mode (`Mute`, `Pulse`, `Continuous`), switch trigger, and motor-run mute.

---

## 4. Menu Reference

| Menu | Main Functions |
| :--- | :--- |
| **Model Select** | Switch among 20 CRC16-protected model slots (`SCHEMA_VERSION = 3`). Rename, copy, or reset models. |
| **Model Setup** | Set model name, model type, RF protocol, internal or external bay route, arm switch, motor safety mask (unidirectional `988 us` or bidirectional `1500 us`), timers 1 to 4, telemetry tiles, telemetry reset switch, RSSI/LQ thresholds, vario, SD log trigger, **SD Backup** (export/import `.FXM`/`.FXR` on STM32F4), and soaring options. |
| **Dual Rate / Expo** | Configure High and Low rates (`30..100%`), cubic expo (`-100..+100%`), and the D/R switch per axis. |
| **Throttle Curve** | Edit 5-, 7-, or 9-point linear or Catmull-Rom spline curves (`ThC`, source ID `58`). |
| **Mixer** | Pick a predefined template (`Normal`, `Delta`, `VTail`, `Flaperon`, `DiffThrust`, `Tank`, `MTail`, `Crow`) and configure up to 32 freeform mix lines (`Add`, `Mult`, `Repl`). |
| **Channels** | Map channels `CH1..CH18` to sticks, `ThC`, pots, sliders, 6-pos arrays, physical switches, logical switches (`L1..L8`), or `Off`. |
| **Outputs** | Set per-channel subtrim, min/max endpoints, and channel reversing. Safety-after-reverse keeps disarmed throttle safe even when CH3 is reversed. |
| **Logical Switches** | Configure 8 logical switches (`L1..L8`) with comparators, `STKY`, `EDGE`, delay/duration timers, and boolean gates. |
| **Protocol Setup** | Open the native **CRSF / ELRS Configurator**, **CC2500** (16 protocols), **MPM 4-in-1** (85 protocols + optional DSM Forward Prog, FrSky ACCESS RX Options, FrSky Gyro Suite, HoTT RX Menu, Futaba S.BUS2, and SD MPM flashing), **Spektrum DSM** (125k native or MPM + Forward Prog), or **AFHDS 2A** (2-way, 1-way `FS-A3`, power, range test), plus the unified per-model **Failsafe** submenu (`Hold` / `Custom` / `No Pulses` / `Receiver` with per-channel `850..2150 us` & stick latch where supported over the air, or direct RX/FC shortcuts on CRSF/DSM). |
| **Radio Setup** | Set stick mode (1 to 4), `INPUT MODES` (board-aware switch/pot/6-button modes and `NORM`/`REV` reverse), display contrast and backlight, battery warning voltage, `Metric` / `Imperial` units, default dashboard `Start Pg` (`P1..P5`), audio/voice levels, trainer CPPM, and USB mode. |
| **Stick Calibration** | Run the 2-step center and endpoint calibration wizard for gimbals and pots. |
| **Diagnostics** | Inspect live ADC values, switch states, LCD pixels, **RF / UART** routing (`BAY`, `INT`, active `USART`, baud/framing, `RXB`/`TXE` counters), and **USB Serial Passthrough**. |
| **System Info** | View firmware version, enabled feature tags, storage health, MCU UID, and trigger software DFU reboot. |

---

## 5. Gimbal and Potentiometer Calibration

1. Open `Radio Setup -> Stick Calibration` (or hold `OK` at power-on on FlySky radios).
2. **Step 1 (Center):** Center all gimbals and center-detent pots. Set the throttle stick to 50%. Press `OK`.
3. **Step 2 (Endpoints):** Move both sticks in full circles touching all corners. Sweep every active pot and slider from stop to stop. Confirm all 4 sticks show `OK`, then press `OK` to save.
4. Press `CANCEL` / `RTN` at any time to exit without saving.

---

## 6. RF Protocols and Module Bay Routing

### Supported Protocols
- **CRSF / ExpressLRS:** Runs from `115.2k` up to `2.25M` (STM32F0), `3.75M` (STM32F4 external 1-wire S.Port), and `5.25M` (STM32F4 internal / external 2-wire) 8N1. Open `Protocol Setup -> Configure Module` to edit ELRS/Crossfire settings without Lua scripts. Exposes `LQ`, `1RSS`, `2RSS`, `SNR`, `TX PWR`, `PKT RATE`, `TRSS`, `TQLY`, `TSNR`, and auto-zeroed GPS altitude (`GAlt`).
- **CC2500 (`rf-cc2500`):** 16 native TI CC2500 protocols over `100k 8E2` with RX Num, Freq Tune, Failsafe, and Range Check.
- **MPM 4-in-1 (`rf-mpm`):** 85 protocols aligned with DIY-Multiprotocol-TX-Module v1.3.4+, including extended IDs (`>= 64`), FrSky S.Port (`RSSI`, `TRSS`, `TQLY`), HoTT, and DSM telemetry. Supports **DSM Forward Programming** directly over MPM in `DSMX`/`DSM2` mode, plus optional native receiver configuration tools (`rx-config` umbrella or individually toggleable Cargo features):
  - **`[ACCESS RX Opts]` (`rx-cfg-access`):** Over-the-air telemetry/F.Port/S.Bus24/power options and CH1..CH8 pin mapping on `FrSkyA` receivers via MPM `LuaPipe` (`0x12`).
  - **`[FrSky Gyro Suite]` (`rx-cfg-frsky-gyro`):** Auto-detecting S.Port (`0x30`/`0x31`/`0x32`, `0x0C30`) stabilizer setup and 6-axis accelerometer calibration wizard for `S6R`/`S8R` and `SRx`/`Archer Plus` receivers on `FrSkyX`, `FrSkyX2`, and `FrSkyA`.
  - **`[HoTT RX Menu]` (`rx-cfg-hott`):** Graupner HoTT `8x21` text-mode receiver and sensor (`RX`, `Vario`, `GPS`, `Cust`, `ESC`, `GAM`, `EAM`) programming over MPM `0x0E`.
  - **`[Futaba S.BUS2]` (`rx-cfg-futaba-sbus2`):** Futaba T-FHSS (`SFHSS` sub-protocols `TFHSS`, `TFHSS_SR`, `TFHSS_Air`) S.BUS2 telemetry slot mapper (`SBS-01T`, `SBS-01TE`, `SBS-01RM`, `SBS-01V`, `SBS-01C`, and `ESCape32 ID1..4` presets) over MPM `0x13`, persisted per model.
- **Spektrum DSM (`rf-dsm`, `dsm-fwd-prog`):** Supports native `125k 8N1` serial modules and `100k 8E2` MPM buses with on-radio Forward Programming.
- **FlySky AFHDS 2A (`rf-afhds2a`):** Native internal A7105 driver on STM32F0 radios with 18-channel i-BUS output, 2-way telemetry (`FS-iA6B`, `FS-iA10B`), 1-way mode (`FS-A3`), configurable failsafe, and range test.

### STM32F4 Internal and External UART Routing
Ferrox configures UART peripherals automatically for both **8-pin Nano** (Pocket, Zorro, GX12, T-Pro V2) and **5-pin JR** (TX12 MKII, Boxer, QX7, T12, X9D+, X9E, AT9S Pro) bays:
- **Internal RF:** `USART1` (`PB6`/`PB7`) on most STM32F4 boards; `USART3` (`PB10`/`PB11`, `PC6` power) on Jumper T-Pro V2 and Jumper T12 / T12 Pro.
- **External CRSF Half-Duplex (S.Port / Pin 5):** `USART2` (`PD5`/`PD6` + `PD4` direction pin).
- **External CRSF Full-Duplex:** `USART6` (`PC6`/`PC7`).
- **External MPM / CC2500 / DSM:** Split TX (`USART6` `PC6` or `TIM8_CH1N` `PA7` inverted soft-serial on T-Pro V2 / T12) + `USART2` RX (`PD6`).

Check live route state, baud rate, and byte counters in `Diagnostics -> RF / UART`.

---

## 7. Flashing, Backup, and Recovery

> [!NOTE]
> `SCHEMA_VERSION = 3` automatically migrates `SCHEMA_VERSION = 2` (`rc12` to `rc14`) radio and model slots on first boot. Upgrading from `rc11` or earlier resets models to factory defaults.

### Option A: Ferrox Web Flasher (Recommended)
1. Open [ferroxrc.com/flasher](https://ferroxrc.com/flasher) in Chrome, Edge, or Opera.
2. Put the transmitter into DFU mode and connect the top USB data port.
3. Back up stock flash if desired, select your radio (enable the Experimental toggle for experimental targets), and click **Flash**.

### Option B: EdgeTX SD Bootloader (STM32F4)
1. Download or build `ferrox-<board>-sd.bin`:
   ```bash
   ./tools/build-sd-bin.sh tx12
   ```
2. Copy the file to `/FIRMWARE/` on the microSD card alongside your stock EdgeTX `.bin`.
3. Hold both horizontal trims inward and press Power.
4. Select **Write Firmware** and pick `ferrox-<board>-sd.bin`.

### Option C: Direct USB DFU (`dfu-util`)
1. Enter DFU mode and connect USB.
2. Back up stock flash first:
   ```bash
   # STM32F4 (512 KB; use 1048576 for 1 MB GX12)
   dfu-util -a 0 -s 0x08000000:524288 -U stock_backup.bin

   # FlySky STM32F0 (128 KB)
   dfu-util -a 0 -s 0x08000000:131072 -U stock_backup.bin
   ```
3. Flash Ferrox:
   ```bash
   dfu-util -a 0 -s 0x08000000:leave -D ferrox-<board>.bin
   ```

### Model and Radio Backup & Transfer (`.FXM` / `.FXR`)
Ferrox exports models (`FXM3`, 768 B) and radio settings (`FXR3`, 168 B) in a portable, CRC-16/CCITT-FALSE validated format so models transfer cleanly between any Ferrox transmitters (e.g., FS-i6X, FS-i6S, RadioMaster Pocket, TX12, Boxer, Zorro, QX7, GX12). Target RF protocols and out-of-range settings are automatically adapted on import, and imports are locked out while armed.

- **Via microSD (STM32F4 with `sd-logging`):** Open `Model Setup -> SD Backup`:
  - `Export Model -> SD`: Saves the active model to `/MODELS/M01.FXM`..`M20.FXM`.
  - `Import Model <- SD`: Picks any `.FXM` file in `/MODELS/` and imports it into the active slot.
  - `Export Radio -> SD` / `Import Radio <- SD`: Saves or restores `/MODELS/RADIO.FXR` while preserving local stick/pot calibration and USB mode.
- **Via USB Serial CLI (All STM32F0 & STM32F4 targets):** Set `Radio Setup -> USB Mode` to `SERIAL` or `COMPOSITE`, connect at `115200 8N1`, and run:
  - `models` — list all 20 model slots (`M01..M20`).
  - `model export <1-20>` / `model import <1-20>` — stream or paste `BEGIN FXM3 ... D <hex> ... END`.
  - `radio export` / `radio import [raw]` — export or restore radio settings (preserves local stick/pot calibration unless `raw` is specified).

---

## 8. USB Modes and Module Flashing

Configure USB in `Radio Setup -> USB Mode`:
- **`OFF`:** Disables USB enumeration for charge-only use.
- **`JOYSTICK`:** 100 Hz USB HID gamepad (8 axes, 16 buttons). Places the RF module into silent standby (`0 mW`) while connected.
- **`SERIAL`:** CDC-ACM virtual COM port exposing interactive CLI commands (`help`, `status`, `channels`, `storage`, `telem`, `stream`, `models`, `model export|import`, `radio export|import`, `dfu`, `reboot`).
- **`COMPOSITE`:** Simultaneous HID gamepad and CDC-ACM serial port.

To flash an internal or external RF module without reinstalling EdgeTX:
- Use **USB Serial Passthrough** (`Diagnostics -> USB Passthrough`, enabled by `usb-passthrough`) to bridge the PC (`Flash-Multi`, ELRS Configurator) to the internal or external module UART.
- On STM32F4 radios with a microSD card, you can also flash a Multi-Module directly from `/FIRMWARE/*.bin` via `Protocol Setup -> Flash MPM`.

---

## 9. Safety Interlocks and Watchdog Recovery

- **Startup Check:** Blocks RF output if throttle is raised or a safety switch is active at boot.
- **Alarms:** Configurable low-battery voltage, inactivity timeout, and fast-response (500 ms debounce) RSSI/LQ and telemetry-lost alarms.
- **Hardware Watchdog (`IWDG`):** If the MCU resets mid-flight, Ferrox detects the watchdog flag, skips the splash screen and pre-flight check, sounds an alert chirp, and restores RF output in milliseconds.

---

## 10. Soaring and F5J Tools

Enable F5J/F3K tools in `Model Setup -> Soaring`:
- **Dedicated F5J Flight Display:** Large `12x20` working-time countdown (`MM:SS`, inverted overtime indicator), live 30 s motor burn timer, 10 s post-motor FAI zoom countdown, frozen start height, flight elapsed timer, and live altitude/vario. Short-press `OK`/`ENT` on the F5J page to toggle between the **Competition HUD** and the **15-Minute Altitude Graph**.
- **Automatic Touchdown Landing-Bonus Prompt:** On confirmed touchdown, Ferrox automatically switches to the F5J page and displays a landing-bonus selector (`0..50` pts in 5-pt steps via `UP`/`DOWN`, `OK` to save) with live FAI net score calculation. Hold `CANCEL`/`RTN` for 1.0 s to reset to `RDY` for the next round.
- **Lifecycle Phases:** `Ready` -> `Motor Run` (30 s auto-cutoff) -> `Zoom` (10 s max-altitude window) -> `Glide` (working window adjustable in 10 s steps) -> `Landed`.
- **Scoring:** Applies FAI launch height penalty (`0.5 pts/m` up to `200 m`, `3.0 pts/m` above `200 m`), invalidates score on motor restart, and plots the altitude profile on the F5J dashboard page.
