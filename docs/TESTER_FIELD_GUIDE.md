# Pilot Hardware Tester Field Guide

This guide explains how to test Ferrox on STM32F4 radios safely, verify core hardware in 5 minutes, and roll back to stock EdgeTX in seconds. For current Verified vs. Experimental status across all 13 targets, see the [Hardware Support Matrix](HARDWARE_SUPPORT.md).

> [!IMPORTANT]
> **Safe Rollback:** Every supported STM32F4 radio includes a read-only ST System ROM bootloader in silicon. Flashing through the **EdgeTX SD Bootloader** does not overwrite that bootloader, requires no PC drivers, and lets you revert to stock EdgeTX directly on the radio.

---

## 1. Prepare the Test Binary

Download `ferrox-<board>-sd.bin` from [GitHub Releases](https://github.com/ferrox-rc/ferrox/releases), build a custom branch binary on [ferroxrc.com/flasher](https://ferroxrc.com/flasher) (with `edgetx-bootloader` checked), or build locally:

> [!NOTE]
> The EdgeTX bootloader skips the first 32 KiB (`32,768` bytes) of any `.bin` file on the SD card before checking the vector table at `0x08008000`. Always use the helper scripts in `tools/`, which build with `edgetx-bootloader` and prepend the 32 KiB pad.

```bash
# Install required tools once:
rustup component add llvm-tools-preview
cargo install cargo-binutils

# Linux / macOS:
./tools/build-sd-bin.sh pocket

# Windows (cmd or PowerShell):
.\tools\build-sd-bin.bat pocket

# Cross-platform Python:
python3 tools/build-sd-bin.py pocket
```

Supported STM32F4 board names: `tx12`, `tprov2`, `pocket`, `boxer`, `zorro`, `gx12`, `t12`, `qx7`, `x9d`, `x9e`, `at9spro`.

Record the branch and commit before filing a report:

```bash
git branch --show-current && git rev-parse --short HEAD
```

---

## 2. Flash via EdgeTX SD Bootloader (Recommended)

1. Mount the radio microSD card on your computer.
2. Copy `ferrox-<board>-sd.bin` into `/FIRMWARE/`.
3. Verify your stock EdgeTX binary (for example `edgetx-pocket.bin`) is also in `/FIRMWARE/`.
4. Turn the radio off.
5. Hold both horizontal trims inward and press Power to enter the EdgeTX bootloader.
6. Select **Write Firmware**, choose `ferrox-<board>-sd.bin`, and confirm.
7. Select **Exit** or power cycle the radio. Ferrox boots immediately.

---

## 3. Alternative: Direct USB DFU Flashing

Use this method if your radio does not have an EdgeTX bootloader installed:

1. Turn the radio off and remove the microSD card.
2. Connect a USB-C data cable to the top USB data port. The screen stays off and the MCU enumerates as ST DFU (`0483:df11`).
3. Back up stock flash first (`524288` bytes for 512 KB parts, `1048576` bytes for 1 MB GX12):
   ```bash
   dfu-util -a 0 -s 0x08000000:524288 -U stock_backup.bin
   ```
4. Flash the standalone `.bin` (built without `edgetx-bootloader`):
   ```bash
   dfu-util -a 0 -s 0x08000000:leave -D ferrox-<board>.bin
   ```

---

## 4. Five-Minute Sanity Checklist

Run through these 7 checks on the bench (props off, motor disconnected) and include the results in your GitHub issue report:

| Step | Test Area | Pass Criteria | Result |
| :---: | :--- | :--- | :---: |
| **1** | **Display and Contrast** | Screen lights up right-side up with no mirrored text, shifted columns, or ghosting. | `[ ] PASS / [ ] FAIL` |
| **2** | **Audio and Buzzer** | Button clicks, scroll ticks, trim beeps, and startup tones sound clean through the speaker. | `[ ] PASS / [ ] FAIL` |
| **3** | **Navigation and Roller** | Scroll wheel moves one row per detent without skipping. `MDL`, `SYS`, `RTN`, and wheel click respond reliably. | `[ ] PASS / [ ] FAIL` |
| **4** | **Gimbals and Calibration** | Open `Radio Setup -> Stick Calibration` or `Diagnostics -> Analog`. All 4 stick axes move smoothly from 0% to 100% and center near 50%. | `[ ] PASS / [ ] FAIL` |
| **5** | **Switches, Pots, and LEDs** | Open `Diagnostics -> Switches`. Verify every switch (`SA..SH`), pot/slider (`S1`, `S2`, `SL1`, `SL2`), and 6-button array (`SW1..SW6` / `6P` + LEDs where present). | `[ ] PASS / [ ] FAIL` |
| **6** | **RF Link and Telemetry** | Select the active protocol and internal or external bay in `Model Setup`. Verify link, binding, telemetry updates, and `Diagnostics -> RF / UART` counters (`RXB` increments, `TXE` stays 0). | `[ ] PASS / [ ] FAIL` |
| **7** | **Shutdown and Rollback** | Hold Power to shut down cleanly. Re-enter the EdgeTX bootloader and confirm rollback to stock EdgeTX works. | `[ ] PASS / [ ] FAIL` |

---

## 5. Roll Back to Stock EdgeTX

1. Turn the radio off.
2. Hold both horizontal trims inward and press Power.
3. Select **Write Firmware**, pick your stock EdgeTX `.bin`, and confirm.
4. Power cycle the radio. Your original EdgeTX firmware and SD models remain intact.

---

## 6. Test Report Template

Open a new issue at [github.com/ferrox-rc/ferrox/issues](https://github.com/ferrox-rc/ferrox/issues) using this template:

```markdown
### Ferrox Hardware Test Report

- **Radio Model:** (e.g., RadioMaster Boxer 4-in-1 / FrSky Q X7 ACCESS)
- **Flashing Method:** [ ] Web Flasher  [ ] EdgeTX SD Bootloader  [ ] Direct USB DFU
- **Version / Branch / Commit:**

#### Checklist
- [ ] Display and Contrast: PASS / FAIL (Notes: )
- [ ] Audio and Buzzer: PASS / FAIL (Notes: )
- [ ] Navigation and Roller: PASS / FAIL (Notes: )
- [ ] Gimbals and Calibration: PASS / FAIL (Notes: )
- [ ] Switches, Pots, and LEDs: PASS / FAIL (Notes: )
- [ ] RF Link and Telemetry (Protocol / Bay): PASS / FAIL (Notes: )
- [ ] Shutdown and Rollback: PASS / FAIL

#### Notes
(Describe any reversed axes, missing switches, display artifacts, or protocol issues.)
```
