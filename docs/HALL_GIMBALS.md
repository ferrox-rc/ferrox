# Aftermarket Hall Effect Gimbal Guide

This guide explains how to wire, configure, and calibrate aftermarket 3-wire analog Hall effect gimbals in Ferrox (for example when upgrading a FlySky FS-i6X or FS-i6S).

---

## 1. Compatible Analog Hall Gimbals

Ferrox works with standard 3-wire ratiometric analog Hall effect gimbals, including:
- RadioMaster AG01 Mini (TX12 / Zorro)
- RadioMaster Pocket Hall Gimbals
- FlySky FS-HZCZ03-ADJ (Nirvana / Paladin)
- Jumper T-Pro / T-Lite Hall Gimbals

*(Note: Digital serial Hall gimbals on the RadioMaster GX12 connect over `UART4` and are handled automatically by the GX12 board driver.)*

---

## 2. Electrical Wiring (FlySky STM32F072)

Each gimbal axis uses a 3-pin harness:

1. **`VCC` (3.3 V):** Connect only to the regulated `3.3 V` rail on the mainboard.
   > [!CAUTION]
   > Never power Hall sensor boards from battery voltage (`4.0 V` to `6.0 V`). STM32F072 ADC pins have an absolute maximum rating of `VDDA + 0.3 V` (~`3.6 V`). Connecting battery voltage to an ADC pin destroys the microcontroller.
2. **`GND`:** Connect to mainboard ground.
3. **`SIGNAL` (ADC Input):**
   - Right Horizontal (`RH`): `PA0` (`ADC_IN0`)
   - Right Vertical (`RV`): `PA1` (`ADC_IN1`)
   - Left Vertical (`LV`): `PA2` (`ADC_IN2`)
   - Left Horizontal (`LH`): `PA3` (`ADC_IN3`)

---

## 3. Firmware Setup and Calibration

### Enable `HALL` Mode

1. Open `Radio Setup`.
2. Scroll to `Gimbals:`.
3. Press `OK` to switch between:
   - `POT`: Zero center deadband for standard resistive potentiometers.
   - `HALL`: Adds a 3-count center deadband to suppress magnetic ripple and relaxes calibration travel minimums to 200 counts per side.

> [!TIP]
> `HALL` mode is a software-only ADC filter. You can safely enable it on worn potentiometers to quiet center jitter while keeping full `-1000..+1000` travel.

### Calibrate the New Gimbals

1. Open `Radio Setup -> Stick Calibration` (or hold `OK` during power-on on FlySky radios).
2. Center all spring sticks and place throttle at 50%, then press `OK`.
3. Move both sticks through full circular and diagonal travel until all 4 sticks show `OK`.
4. Press `OK` to save calibration to storage.

---

## 4. Mechanical Notes

- Mini Hall gimbals (TX12, Zorro, and Pocket size) need a 3D-printed adapter plate to match FlySky case screw posts.
- Leave enough slack in the gimbal harness at full corner deflection so wires never pull or pinch.
