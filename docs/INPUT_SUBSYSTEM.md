# Flight Inputs and Digital Trims

This document explains gimbal sampling, filtering, `INPUT MODES`, digital trim controls, and audio feedback in Ferrox (`crates/ferrox-core/src/input.rs`, `crates/ferrox-core/src/trim.rs`, and the STM32F0/STM32F4 HAL ADC drivers).

---

## 1. Stick Modes (Mode 1 to Mode 4)

Physical gimbals (`RH`, `RV`, `LV`, `LH`) map to logical flight controls (`Aileron`, `Elevator`, `Throttle`, `Rudder`) according to `Radio Setup -> Stick Mode`:

| Stick Mode | Left Vertical (`LV`) | Left Horizontal (`LH`) | Right Vertical (`RV`) | Right Horizontal (`RH`) |
| :--- | :--- | :--- | :--- | :--- |
| **Mode 1** | Elevator (Pitch) | Rudder (Yaw) | Throttle | Aileron (Roll) |
| **Mode 2 (Default)** | Throttle | Rudder (Yaw) | Elevator (Pitch) | Aileron (Roll) |
| **Mode 3** | Elevator (Pitch) | Aileron (Roll) | Throttle | Rudder (Yaw) |
| **Mode 4** | Throttle | Aileron (Roll) | Elevator (Pitch) | Rudder (Yaw) |

Physical trim rockers and touch trim zones automatically follow the active stick mode.

---

## 2. Board-Aware `INPUT MODES` and Per-Input Reverse

Open `Radio Setup -> INPUT MODES` to configure every physical switch, potentiometer, slider, and 6-button array declared by `ActiveBoard`:

### Auxiliary Analog Modes (`AdcInputMode`)

| Value | Label | Behavior |
| :---: | :--- | :--- |
| `0` | `DEFAULT` | Stock board assignment |
| `1` | `OFF` | Disables the input and hides it from mixer, switch, and channel pickers |
| `2` | `2-POS` | 2-position switch (`-1000` / `+1000`) |
| `3` | `3-POS` | 3-position switch (`-1000` / `0` / `+1000`) |
| `4` | `6-POS` | 6-position resistor-ladder switch (`1..6` across `-1000..+1000`) |
| `5` | `POT` | Continuous potentiometer or slider without center detent |
| `6` | `POT-D` | Continuous potentiometer with calibrated center detent and center click (`2200 Hz`, 10 ms) |
| `7` | `INST-TRIM` | Momentary trigger for 3-axis Instant Trim |

### Direction Reverse (`NORM` / `REV`)
Every physical switch (`SA..SH`), pot/slider (`VRA/VRB`, `S1/S2`, `SL1/SL2`, `6P`), and 6-button function switch array (`SW1..SW6`) supports `NORM` / `REV` inversion persisted in `RadioConfig.aux_invert_mask`.

### 6-Button Function Arrays (`SW1..SW6` on T-Pro V2 & GX12, `6P` on Boxer)
- **`6-POS` (Default):** Mutually exclusive 6-position group driving active LEDs and feeding `6POS` + `FS1..FS6`.
- **`MOMENT`:** Six independent momentary switches (`FS1..FS6`).
- **`LATCH`:** Six independent toggle switches (`FS1..FS6`).

---

## 3. ADC Filtering

### Gimbal Jitter Filter (OpenTX Modified Moving Average)
To remove potentiometer electrical noise without adding lag:
- Changes >= `20` ADC counts pass through immediately with zero latency.
- Micro-fluctuations (< `20` counts) pass through an integer 16x MMA filter:
  ```text
  filtered = filtered - prev + raw
  ```
- Enabling `Radio Setup -> Gimbals: HALL` adds a `+/-3` count center deadband to suppress Hall-sensor magnetic ripple.

### Battery Voltage EMA Filter
Battery ADC readings pass through an integer IIR filter (`alpha = 1/32`) to stabilize the hundredths display (`X.YY V`):
```text
EMA_k = EMA_{k-1} - (EMA_{k-1} >> 5) + (Sample_k << 3)
```

---

## 4. Digital Trims and 3-Axis Instant Trim

Each flight axis supports `+/-25` steps (`+/-100 us` authority), auto-repeating every 90 ms while held and auto-saving after a 2-second idle delay when disarmed.

### Trim Controls by Radio Family
- **STM32F4 Radios and FlySky FS-i6X:** Dedicated hardware trim rockers mapped to the active Stick Mode.
- **FlySky FS-i6S and Turnigy Evolution (No Mechanical Trim Rockers):**
  1. **Touch Trim Dashboard Page:** Dedicated blind-tappable 3x2 grid for direct trim steps.
  2. **Virtual Touch Perimeter:** Tap left/right/bottom screen edges on Page 1.
  3. **Stick Modifier Mode:** Hold `PA9` or `PA10` (when configured as `TRIMS MOD`) and deflect the corresponding stick > `350` counts from center.

### 3-Axis Instant Trim
Trigger via `PA10` (`INSTANT TRIM`) or any input set to `INST-TRIM`:
- **Deflected Sticks:** Captures current Roll, Pitch, and Yaw stick positions (`(val +/- 20) / 40`) and adds them to the model's trims (clamped to `+/-25`).
- **Centered Sticks:** Triggering while all three axes are neutral (`0, 0, 0`) resets Roll, Pitch, and Yaw trims to `0` and plays the center chime (`2800 Hz`).

### Throttle Trim Modes (`Radio Setup -> Thr Trim`)
- **`OFF` (Default):** Locks throttle trim and sounds a limit buzz if pressed.
- **`IDLE`:** Full trim authority at idle, tapering linearly to 0% at full throttle.
- **`LINEAR`:** Uniform `+/-100 us` offset across the full throttle range.

---

## 5. Audio Feedback

- **Welcome Tone:** 4-note ascending chime (`ToneStyle::Rich`) or single 15 ms click (`ToneStyle::Simple`).
- **Trim Feedback:** Pitch scales across `1500..2500 Hz` with trim offset, plays a `2800 Hz` center chirp at `0`, and sounds a `1100 Hz` limit buzz at `+/-25`.
- **Switch & Arm Cues:** Optional switch toggle click (`Sw Sound`), rising/falling arm and disarm tones, and independent `Beep Vol` (10% to 100%) in `Radio Setup`.
