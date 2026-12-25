# Testing Methodology and Verification Guide

This guide describes the dual-target host test architecture, peripheral mocks, and pre-merge verification workflow for Ferrox (`ferrox-core`, `ferrox-stm32f0`, `ferrox-stm32f4`).

---

## 1. Dual-Target Host Testing

Bare-metal ARM targets (`thumbv6m-none-eabi` and `thumbv7em-none-eabihf`) have no `std` runtime or OS test runner, and direct MMIO register access faults on a host CPU.

`crates/ferrox-core/src/lib.rs` solves this with `#![cfg_attr(not(test), no_std)]`:
- **Firmware builds:** Compile strictly `#![no_std]` against `ferrox-stm32f0` or `ferrox-stm32f4` hardware drivers.
- **Host unit tests:** Compile `ferrox-core --lib` on `x86_64` with `std` enabled and mock bus/time backends so logic tests run in milliseconds without hardware attached.

---

## 2. Running Host Unit Tests

[`.cargo/config.toml`](../.cargo/config.toml) defines standard host test aliases:

```bash
cargo test-host-i6s
cargo test-host-i6x
cargo test-host-pocket
cargo test-host-zorro
cargo test-host-gx12
```

Filter to a single module when iterating:

```bash
cargo test -p ferrox-core --lib --features board-pocket,full-f4 --target x86_64-unknown-linux-gnu mixer -- --test-threads=1
cargo test -p ferrox-core --lib --features board-pocket,full-f4 --target x86_64-unknown-linux-gnu storage -- --test-threads=1
cargo test -p ferrox-core --lib --features board-pocket,full-f4 --target x86_64-unknown-linux-gnu crsf -- --test-threads=1
```

### Why `--test-threads=1` Is Required
Firmware subsystems such as `CONFIG_ENGINE`, `TELEMETRY`, mock UART queues, and mock clocks use static singletons. Running tests single-threaded prevents concurrent tests from overwriting shared state and keeps results deterministic.

---

## 3. Peripheral Mocks and Time Control

- **Trait-Abstracted Buses (`crates/ferrox-core/src/hal.rs`):** `StorageBus`, `SerialPort`, `DisplayBus`, `ToneOutput`, and `BlockDevice` let host tests inject mock EEPROM buffers, mock SD sectors, and mock UART byte streams without touching STM32 registers.
- **Mock Clocks (`crates/ferrox-core/src/time.rs`):** Tests call `set_millis()` and `advance_millis()` to jump past real-time timeouts (3 ms CRSF silence resync, 500 ms RSSI debounce, 1000 ms telemetry disconnect, command poll timeouts) in zero wall-clock time.

---

## 4. What the Test Suites Verify

| Subsystem | Key Coverage |
| :--- | :--- |
| **`mixer/` and `curve.rs`** | Q10 dual rates and cubic expo, Catmull-Rom spline clamping, predefined templates (`Delta`, `VTail`, `Flaperon`, `DiffThrust`, `Tank`, `MTail`, `Crow`), 32-line matrix modes (`ADD`, `MULT`, `REPLACE`), logical switches (`STKY`, `EDGE`), and safety-after-reverse CH3 lockouts. |
| **`storage.rs`** | `RadioConfig` (160 B) and `ModelConfig` (760 B) compile-time sizes, CRC16 validation, `SCHEMA_VERSION = 2 -> 3` in-place migration, `sanitize()` bounds, and MultiSwitch preset labels. |
| **`uart.rs`** | Deterministic `resolve_serial_route()` and `resolve_dsm_route()` mapping for internal and external bays across STM32F4 and STM32F0 profiles. |
| **`crsf/` and `multiswitch.rs`** | Real-world RadioMaster RP2 wire trace parsing, garbage/CRC-failure resync, inter-byte silence timeout, multi-frame parameter chunk reassembly, signed ELRS `int8` RSSI decoding, `0x32` Model Match, and `Set4` double-CRC framing. |
| **`rf/` (`mpm.rs`, `cc2500.rs`, `dsm.rs`, `afhds2a.rs`)** | 85-protocol MPM and 16-protocol CC2500 tables, extended 27-byte MULTI framing, S.Port/HoTT/DSM telemetry decoding, and AFHDS 2A packet encoding. |
| **`display/` and `telemetry_log.rs`** | 128x64 and 212x64 ST7567 bounds, 4bpp 320x240 color canvas clipping and RGB565 palettes, and zero-heap 512-byte CSV log buffering. |
| **`timer.rs`, `trim.rs`, `soaring/`** | Mode 1 to 4 trim mapping, throttle trim lockout/idle/linear rules, timer arm/latch triggers, and F5J phase/score math. |

---

## 5. CI and Pre-Commit Checklist

Run the same checks enforced by [`.github/workflows/ci.yml`](../.github/workflows/ci.yml):

```bash
# 1. Clippy with zero warnings
cargo clippy -p ferrox-i6s --target thumbv6m-none-eabi -- -D warnings
cargo clippy -p ferrox-i6x --target thumbv6m-none-eabi -- -D warnings
cargo clippy -p ferrox-f4 --target thumbv7em-none-eabihf -- -D warnings
cargo clippy -p ferrox-f4 --no-default-features --features zorro,full --target thumbv7em-none-eabihf -- -D warnings

# 2. Host unit tests
cargo test-host-i6s
cargo test-host-i6x
cargo test-host-pocket
cargo test-host-gx12

# 3. Bare-metal release builds
cargo build-i6s
cargo build-i6x
cargo build-tx12
cargo build-tprov2
cargo build-pocket
cargo build-pocket-sd
```

For on-radio bench verification steps, see [TESTER_FIELD_GUIDE.md](TESTER_FIELD_GUIDE.md).
