# Ferrox Roadmap & Task Tracker

The single source of truth for post-`v1.0.0` features is GitHub Issue [#66 (v1.1.0+ Roadmap)](https://github.com/ferrox-rc/ferrox/issues/66). Open dedicated sub-issues and feature branches off `dev` as work starts on each item.

---

## Release Status

- **`v1.0.1` (Released on `main`):** Production stable (`SCHEMA_VERSION = 3` with automatic `v2 -> v3` migration), including STM32F4 ADC oversampling/OVR recovery (#91) and TX12 stick polarity (#90).
- **`v1.1.0-rc1` (Feature-Frozen on `dev`):** Release candidate testing for `v1.1.0` (`SCHEMA_VERSION = 3` unchanged). Tracked in [Issue #66](https://github.com/ferrox-rc/ferrox/issues/66).
- **`v1.2.0+` (Next Cycle):** Remaining unchecked roadmap items below plus the held `stm32f4` PAC 0.16 upgrade (#92).

---

## Post-`v1.0.0` Roadmap Summary (Mirrors Issue #66)

### Wave 1: `v1.1.0` Schema-Free Additions (`v1.1.0-rc1`)
- [x] **CRSF High Baud Rates (#74, #84):** ExpressLRS / CRSF `2.25M` (STM32F0 `OVER8=0`), `3.75M` (STM32F4 external 1-wire S.Port and STM32F205), and `5.25M` (STM32F4 internal / external 2-wire DMA) with RM0090/RM0091 `OVER8` support, per-route ceilings, and synced `400k`/`1.87M` labels.
- [x] **Model Backup and Transfer (#56, #78, #86):** Export and import portable `FXM3`/`FXR3` model and radio memories via microSD, USB CLI, or Web Flasher.
- [x] **STM32F4 USB Mass Storage Mode (#79):** Expose microSD over USB MSC with PA9 VBUS detection and `USB CONNECTED` mode selector popup for `/SOUNDS/`, `/LOGS/`, `/MODELS/`, and third-party tooling interop.
- [x] **Telemetry and Dashboard Expansion (#52, #60, #61, #62, #76, #88):** Timers 1 to 4 picker, session Min/Max per sensor, larger-font Flight View on `P4/5` with configurable startup page, and 6/8-tile Custom Telemetry layouts.
- [x] **Voice Prompt Units and Audio Mixing (#43, #46, #52, #60, #75, #85):** Speak EdgeTX named units and labels with telemetry numbers, separate `Vario Vol`, and potentiometer master volume control.
- [x] **Dedicated F5J Flight Display (#77, #87):** Large-font 11×19 countdown window timer, motor/flight timers, and automatic landing-bonus prompt on touchdown.
- [x] **Unified Per-Channel Failsafe Menu (#70):** Unified per-channel failsafe editor across all RF protocols.
- [ ] **FlySky AFHDS v1 (#73, `v1.2.0+`):** Legacy 1-way AFHDS support on internal A7105 targets (`feat/rf-afhds-v1`).

### Wave 2: `v1.1.0` New Protocols and Optional RX Config Modules (`v1.1.0-rc1`)
- [x] **FrSky Internal ISRM (`PXX2`, #68):** Native `USART1` (`450,000` baud 8N1) support on STM32F4 FrSky ACCESS / 2019 radios (`Q X7 ACCESS`, `X9D+ 2019`) with ACCESS/ACCST D16 channels, Register/Bind, Failsafe, S.Port telemetry, ACCESS RX pin channel mapping editor, and FCC/LBT region readout.
- [x] **Optional Receiver Config Modules (#65, #71):** Feature-gated custom-build modules for FrSky ACCESS (`LuaPipe` `0x12`), FrSky SxR/SRx/Archer Plus gyro wizard (`0x30`/`0x31`/`0x32`), and HoTT text-mode menu.
- [ ] **Futaba T-FHSS & S.Bus2 Config Tools (#72, `v1.2.0+`):** MPM `SFHSS`/`TFHSS`/`TFHSS_SR`/`TFHSS_Air`, live telemetry decoding, and native S.BUS2 sensor slot tool (`feat/rx-cfg-futaba-sbus2`).

### Wave 3: `v1.2.0+` Storage Schema v4 Bundle (Single Migration)
Bundle schema-expanding items so `SCHEMA_VERSION` increments once (`v3 -> v4` automatic migration; layout spec on `docs/wave3-schema-v4-spec`):
- [ ] **Switch Actions (Special Functions, #46, #60):** 6 to 8 slot action screen for on-demand voice callouts, timer/vario actions, and overrides (`feat/switch-actions`).
- [ ] **Opt-In Flight Modes (#57):** 3 to 4 switch-triggered flight modes with per-mode trim offsets, fade transitions, and a dashboard indicator (`feat/flight-modes`).
- [ ] **Controls and Calibration Parity (#40):** Unrestricted `CH1..CH4` assignment outside `Freeform`, software latch mode for momentary switches, and a battery voltage calibration offset menu.

### Wave 4: Hardware and Platform Expansion
- [x] **STM32F205 Legacy EdgeTX Targets — Wave 1 (#80, `v1.1.0-rc1`):** Ported `ferrox-stm32f4` peripherals to `STM32F205` (Cortex-M3 @ 120 MHz, no FPU) with 7 F205 targets (`x9dp-f2`, `qx7-f2`, `tx12-f2`, `t12-f2`, `tlite-f2`, `x9lite-f2`, `x9lites-f2`) plus Jumper T-Lite V2 (`tlite-f4`, F407).
- [ ] **Remaining STM32F205 Follow-Up Targets (`v1.2.0+`):** `X-Lite`, `T8`, and 2013 soft-SPI `X9D`.
- [ ] **Dedicated Trainer Screen and Wireless BT Trainer (#55, #64, `v1.2.0+`):** Dedicated Trainer menu and board-gated internal Bluetooth module support on Pocket, Boxer, and GX12.
- [ ] **X9E Hardware Extras (#64, `v1.2.0+`):** Secondary top LCD and extra ADC3 sliders on Taranis X9E.
- [ ] **Dynamic Telemetry Sensor Discovery (#61, `v1.2.0+`):** Evaluate lightweight sensor discovery and renaming for ELRS and MPM within STM32F0 RAM/Flash limits.
- [ ] **`stm32f4` PAC 0.15 → 0.16 Upgrade (#92, `v1.2.0+`):** Held until after `v1.1.0` ships for full hardware soak time.
