# Ferrox Roadmap & Task Tracker

The single source of truth for post-`v1.0.0` features is GitHub Issue [#66 (v1.1.0+ Roadmap)](https://github.com/ferrox-rc/ferrox/issues/66). Open dedicated sub-issues and feature branches off `dev` as work starts on each item.

---

## Release Status

- **`v1.0.0` (Released):** Feature-complete (`SCHEMA_VERSION = 3` with automatic `v2 -> v3` migration). Verified on 6 radios (FlySky FS-i6X, FlySky FS-i6S / Turnigy i6S / Evolution, RadioMaster TX12 MKII, Jumper T-Pro V2, RadioMaster Pocket, and RadioMaster Zorro), with 7 additional STM32F4 radios available under the Experimental flag.
- **`v1.0.x` (Patch Branch if Needed):** Create `release/1.0` from tag `v1.0.0` only if a patch release is needed after `dev` starts taking `v1.1.0` changes.
- **`v1.1.0` (Active Development on `dev`):** Tracked in [Issue #66](https://github.com/ferrox-rc/ferrox/issues/66) using dedicated `feat/<topic>` branches off `dev`.

---

## Post-`v1.0.0` Roadmap Summary (Mirrors Issue #66)

### Wave 1: `v1.1.0` Schema-Free Additions
- [ ] **Model Backup and Transfer (#56):** Export and import model memories via microSD, USB CLI, or Web Flasher (`feat/model-backup-transfer`).
- [ ] **Telemetry and Dashboard Expansion (#52, #60, #61, #62):** Select individual Timers 1 to 4 in Telem Dash Setup, track session Min/Max per sensor, add a larger-font Flight View on `P4/5` with a configurable startup page, and expand Custom Telemetry beyond 4 slots (`feat/telem-dashboard-v11`).
- [ ] **Voice Prompt Units and Audio Mixing (#43, #46, #52, #60):** Speak units and labels with telemetry numbers, add separate `Vario Vol`, and allow potentiometer master volume control (`feat/audio-voice-v11`).
- [ ] **FlySky AFHDS v1:** Legacy 1-way AFHDS support on internal A7105 targets (`feat/rf-afhds-v1`).
- [ ] **Dedicated F5J Flight Display:** Large-font countdown window timer, motor/flight timers, and automatic landing-bonus prompt on touchdown (`feat/f5j-flight-hud`).

### Wave 2: `v1.1.0` New Protocols and Optional RX Config Modules
- [ ] **FrSky Internal ISRM (`PXX2`, #68):** Native `USART1` (`450,000` baud 8N1) support on STM32F4 FrSky ACCESS / 2019 radios (`Q X7 ACCESS`, `X9D+ 2019`). Phase 1: ACCESS and ACCST D16 channels, Register/Bind, Failsafe, S.Port telemetry. Phase 2: RX settings and FCC/LBT region readout (`feat/rf-isrm-pxx2`).
- [ ] **Optional Receiver Config Modules (#65):** Feature-gated custom-build modules for FrSky ACCESS (`LuaPipe` `0x12`), FrSky SxR/SRx/Archer Plus gyro wizard (`0x30`/`0x31`/`0x32`), HoTT text-mode menu, and Futaba S.Bus2 tools.

### Wave 3: `v1.1.0` Storage Schema v4 Bundle (Single Migration)
Bundle schema-expanding items so `SCHEMA_VERSION` increments once (`v3 -> v4` automatic migration):
- [ ] **Switch Actions (Special Functions, #46, #60):** 6 to 8 slot action screen for on-demand voice callouts, timer/vario actions, and overrides (`feat/switch-actions`).
- [ ] **Opt-In Flight Modes (#57):** 3 to 4 switch-triggered flight modes with per-mode trim offsets, fade transitions, and a dashboard indicator (`feat/flight-modes`).
- [ ] **Controls and Calibration Parity (#40):** Unrestricted `CH1..CH4` assignment outside `Freeform`, software latch mode for momentary switches, and a battery voltage calibration offset menu.

### Wave 4: `v1.1.x` / `v1.2.0+` Hardware and Platform Expansion
- [ ] **Dedicated Trainer Screen and Wireless BT Trainer (#55, #64):** Dedicated Trainer menu and board-gated internal Bluetooth module support on Pocket, Boxer, and GX12.
- [ ] **X9E Hardware Extras (#64):** Secondary top LCD and extra ADC3 sliders on Taranis X9E.
- [ ] **Dynamic Telemetry Sensor Discovery (#61):** Evaluate lightweight sensor discovery and renaming for ELRS and MPM within STM32F0 RAM/Flash limits.
- [ ] **STM32F205 Legacy EdgeTX Targets (`v1.2.0+`):** Port `ferrox-stm32f4` peripherals to `STM32F205` (Cortex-M3 @ 120 MHz, no FPU) for FrSky Q X7 ACCST, X9D/X9D+, X9 Lite/S, X-Lite, Jumper T-Lite, older Jumper T8/T12, and RadioMaster TX12 Mk1.
