# Flight Control and 18-Channel Mixer Architecture

This reference documents the 11-stage Q10 fixed-point mixer in [`crates/ferrox-core/src/mixer/`](../crates/ferrox-core/src/mixer/), covering dual rates, cubic expo, throttle curves, predefined templates, logical switches, and the 32-line freeform matrix mixer.

---

## 1. 11-Stage Q10 Fixed-Point Pipeline

Every main-loop flight tick evaluates all 18 channels using division-free signed Q10 (`-1024..+1024`) integer math:

1. **Acquisition and Logical Switches:** Normalizes sticks (`Ail`, `Ele`, `Thr`, `Rud`), pots/sliders, physical switches (`SA..SH`, `FS1..FS6`), and logical switches (`L1..L8`) to Q10 (`-1024..+1024`).
2. **Input Conditioning:** Applies per-stick Dual Rate (`30..100%`) and cubic Expo (`-100..+100%`) using Q10 bit shifts (`>> 10` / `>> 20`, zero runtime division).
3. **Throttle Curve (`ThC`, Source ID `58`):** Evaluates the 5-, 7-, or 9-point linear or Catmull-Rom spline in Q10 (`curve.rs`).
4. **Channel Base Assignment (`Channels` menu):** Assigns each channel `CH1..CH18` from any stick, `ThC`, pot/slider, 6-pos array, physical switch, logical switch, or `Off`.
5. **Predefined Mixers (`Mixer` menu):** Evaluates the selected template (`Normal`, `Delta`, `VTail`, `Flaperon`, `DiffThrust`, `Tank`, `MTail`, or `Crow`) with proportional pair saturation (`proportional_saturate_pair`).
6. **32 Freeform Mix Lines:** Accumulates active mix rules in unclamped `i32` (`Add`, `Multiply`, `Replace`) with weights (`-125..+125%`), offsets, dynamic weight modulation, and switch/curve gating.
7. **Digital Trims:** Adds Roll, Pitch, Throttle (`Off`/`Idle`/`Linear`), and Yaw trims in Q10.
8. **Subtrim and Endpoints (`Outputs` menu):** Applies per-channel subtrim (`-125..+125`) and asymmetric min/max travel limits.
9. **Channel Reversing (`Outputs` menu):** Applies the 18-bit `channel_reverse` mask around center (`1500 us`).
10. **Safety-After-Reverse Override:** Applies arm / throttle-cut overrides (`988 us` unidirectional or `1500 us` bidirectional per `motor_mask` and `bidir_mask`) *after* reversing so reversing `CH3` never outputs `2012 us` when disarmed.
11. **Protocol Scaling:** Converts Q10 symmetrically to microseconds (`to_us`, `988..2012 us`) or 11-bit CRSF ticks (`to_crsf`, `172..1811`).

```mermaid
flowchart TD
    S1["1. Acquisition & Logical Switches (Q10 +/-1024)"] --> S2["2. Dual Rate & Cubic Expo (Q10)"]
    S2 --> S3["3. Throttle Curve (ThC = 58)"]
    S3 --> S4["4. Channel Base & Predefined Mixers"]
    S4 --> S5["5. 32 Freeform Mix Lines (Unclamped i32)"]
    S5 --> S6["6. Trims -> Subtrim/Endpoints -> Reverse"]
    S6 --> S7["7. Safety-After-Reverse -> us / CRSF Output"]
```

---

## 2. Dual Rates and Cubic Exponential

Aileron, Elevator, and Rudder each support independent High and Low Dual Rates (`30..100%`) and cubic Expo (`-100..+100%`), selected by a hardware or logical switch in `Dual Rate / Expo`:

- **Positive Expo (> 0%):** Softens stick response around center while keeping full travel at endpoints.
- **Negative Expo (< 0%):** Sharpens stick response around center for 3D maneuvers.

Conceptual formula (computed in Q10 shifts without division in `mixer/fx.rs`):

```text
x_scaled = x * Rate
x_cubic  = x_scaled^3
output   = x_scaled * (1 - Expo) + x_cubic * Expo     (for Expo >= 0)
```

---

## 3. Predefined Templates (`Mixer -> Type:`)

| Template | Output Behavior |
| :--- | :--- |
| **`Normal`** | Standard 4-channel mapping (`CH1` Roll, `CH2` Pitch, `CH3` Throttle, `CH4` Yaw). |
| **`Delta` (Elevon)** | Mixes Pitch and Roll onto `CH1` (Left Elevon) and `CH2` (Right Elevon) with proportional saturation. |
| **`VTail`** | Mixes Pitch and Yaw onto `CH2` (Left V-Tail) and `CH4` (Right V-Tail). |
| **`Flaperon`** | Drives dual ailerons (`CH1`, `CH6`) with flap/camber mixing from the source assigned to `CH6`. |
| **`DiffThrust`** | Mixes throttle and rudder across twin motors for aircraft or bait boats. |
| **`Tank`** | Tracked-vehicle differential drive with automatic reverse-steering inversion when reversing. |
| **`MTail`** | V-Tail / M-Tail soaring mix with optional roll assist. |
| **`Crow`** | Butterfly sailplane braking (flaps down, ailerons up, elevator compensation). |
| **`Freeform`** | Enables direct `CH1..CH18` source mapping in `Channels` without template coupling. |

---

## 4. Freeform Matrix Mixer (32 Lines)

Every model stores 32 mix lines (`M01..M32`, 8 bytes each):
- **`target_ch`:** Disabled (`0`) or `CH1..CH18`.
- **`source`:** Any stick, `ThC`, pot/slider, `6POS`, switch, `MAX`, `Thr+`, logical switch, or channel `CH1..CH18`.
- **`weight` and `weight_src`:** Fixed weight or dynamic gain scaled by any channel (`CH1..CH18` bipolar or `CH1+..CH18+` unipolar).
- **`offset`:** Center shift.
- **`switch`:** Always ON or gated by any enabled physical switch or logical switch (`L1..L8`, `!L1..!L8`).
- **`mode`:** `ADD (+)`, `MULTIPLY (*)`, or `REPLACE (:=)`.

The mixer UI hides unpopulated hardware inputs and unconfigured channels automatically based on `ActiveBoard` and `RadioConfig`.

---

## 5. Logical Switches (`L1..L8`)

Eight programmable logical switches support threshold comparisons (`a>x`, `a<x`), boolean gates (`AND`, `OR`, `XOR`), sticky latches (`STKY`), and edge/duration timers (`EDGE`). Logical switches work as triggers across mix lines, timers, arm switches, telemetry reset, and variometer gating.

---

## 6. Common Mixer Recipes

### Throttle Cut Safety Mix
Locks `CH3` to minimum when `SD` is DOWN:
- Target: `CH3`, Source: `MAX`, Weight: `-100%`, Offset: `0%`, Switch: `SDv`, Mode: `REPLACE (:=)`

### Throttle-to-Elevator Pitch Compensation
Adds down-elevator smoothly as throttle rises without shifting idle trim:
- Target: `CH2`, Source: `Thr+`, Weight: `-10%`, Offset: `0%`, Switch: `ON`, Mode: `ADD (+)`

### Knob-Scaled Flap-to-Elevator Trim
Scales flap-to-elevator mix using a potentiometer on `CH7`:
- Target: `CH2`, Source: `CH6`, Weight Src: `CH7`, Weight: `-25%`, Offset: `0%`, Switch: `ON`, Mode: `ADD (+)`

### Twin-Motor Differential Thrust
Assign `Thr` to `CH5` in `Channels`, then add two yaw mixes:
- Mix 1: Target `CH3`, Source `Yaw`, Weight `+20%`, Mode `ADD (+)`
- Mix 2: Target `CH5`, Source `Yaw`, Weight `-20%`, Mode `ADD (+)`

---

## 7. Storage Footprint

All mixer arrays (`channels`, `input_mods`, `mixers`, `chan_mods`, `mixes[32]`, and `logical_switches[8]`) occupy 488 bytes inside each 760-byte `ModelConfig` (`SCHEMA_VERSION = 3`). Because `RadioStorage` caches only `RadioConfig` (160 B) and the single active `ModelConfig` (760 B), total RAM cache size is 920 bytes. See [CALIBRATION_AND_STORAGE.md](CALIBRATION_AND_STORAGE.md).
