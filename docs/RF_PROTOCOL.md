# AFHDS 2A Protocol and A7105 RF Driver

Technical reference for the Amiccom A7105 2.4 GHz FSK transceiver driver ([`crates/ferrox-core/src/rf/a7105.rs`](../crates/ferrox-core/src/rf/a7105.rs), [`crates/ferrox-stm32f0/src/rf.rs`](../crates/ferrox-stm32f0/src/rf.rs)) and the FlySky AFHDS 2A protocol ([`crates/ferrox-core/src/rf/afhds2a.rs`](../crates/ferrox-core/src/rf/afhds2a.rs)) on STM32F072 transmitters.

---

## 1. Hardware Interface (FlySky FS-i6X / FS-i6S / Evolution)

| Pin | Function | Description |
| :--- | :--- | :--- |
| `PE13` | `SPI1_SCK` | SPI clock (AF1, up to 12 MHz) |
| `PE14` | `SPI1_MISO` | A7105 data out (AF1) |
| `PE15` | `SPI1_MOSI` | A7105 data in (AF1) |
| `PE12` | `CSN` | Chip select (active LOW) |
| `PB2` | `GIO2` (`EXTI2`) | Active LOW interrupt for TX complete and RX sync |
| `PE8` | `RF_RX_EN` | Front-end LNA enable |
| `PE9` | `RF_TX_EN` | Front-end PA enable |
| `PE10`, `PE11` | `RF_RF0`, `RF_RF1` | TR antenna switch (`0/1` = TX, `1/0` = RX, `0/0` = Sleep) |

---

## 2. Frequency Hopping (FHSS)

AFHDS 2A hops across 16 channels in the 2.400 to 2.483 GHz band. Ferrox generates the 16-channel hopping table deterministically from the 32-bit transmitter ID (XOR-folded from the 96-bit MCU UID) with at least 5 channels of spacing between consecutive hops.

`TIM16` (`PSC = 47`, `ARR = 3849`) triggers a hop and transmission every `3.850 ms` (`259.74 Hz`).

---

## 3. Packet Format and Power Control

AFHDS 2A frames carry a 38-byte payload:
- Bytes `0..4`: 32-bit little-endian Transmitter ID.
- Bytes `4..8`: 32-bit little-endian Receiver ID (`0xFFFF_FFFF` during bind or 1-way mode).
- Byte `8`: Command byte (`0x58` Sticks, `0x56` Failsafe, `0xAA` RX Settings, `0xBB` Bind 1, `0xBC` Bind 2).
- Bytes `9..37`: Command payload.
- Byte `37`: Checksum.

### Key Packet Capabilities
- **18-Channel Output (`0x58`):** Sends 14 base 16-bit channels (`988..2012 us`) plus 4 interleaved upper-nibble channels (`CH15..CH18`) matching Betaflight and INAV i-BUS receivers.
- **Configurable Per-Channel Failsafe (`0x56`):** Configured per model in `Protocol Setup -> Failsafe` (`Hold` or `Custom` for `CH1..CH14`, `HOLD` or `850..2150 us`, plus `[Set Current Chs]` and `[Reset All Hold]`). Broadcasts immediately on change, periodically (~6 s), and on receiver `0xAA`/`0xFD` requests. Note: the AFHDS 2A `0x56` wire format has no separate code for `No Pulses` vs `Hold` (`0xFFFF` disables per-channel failsafe, which stops PWM on `FS-iA6B` while holding i-BUS); for INAV/Betaflight i-BUS failsafe detection, set `Mode: Custom` with throttle `< 885 us` (e.g., `860 us`) or an AUX `FAILSAFE` switch channel.
- **RX Output Settings (`0xAA`):** Configures receiver `PWM`/`PPM`, `i-BUS`/`S.BUS`, and servo refresh rate (`50..400 Hz`).
- **TX Power and Range Test:** Set `100 mW`, `10 mW`, `1 mW`, or `100 uW` per model in `Protocol Setup`, or toggle Range Test mode.
- **Deep Sleep and RF Silencing:** Selecting an external protocol (`CRSF`, `CC2500`, `MPM`, `DSM`) or entering USB Simulator / Passthrough mode strobes A7105 deep sleep (`0x0F`), masks `GIO2` EXTI interrupts, and powers down the PA/LNA switches.

---

## 4. Binding Modes (2-Way and 1-Way)

```mermaid
sequenceDiagram
    participant TX as Ferrox Transmitter
    participant RX as Receiver (FS-iA6B / FS-iA10B)

    TX->>RX: PACKET_BIND1 (0xBB, RX ID = 0xFFFFFFFF)
    RX-->>TX: Reply with Receiver 32-bit ID
    TX->>RX: PACKET_BIND2 (0xBC + 16-ch hopping table)
    RX-->>TX: Acknowledge hopping table
    Note over TX: Save rx_id to active ModelConfig and start normal hopping
```

- **2-Way Telemetry Receivers (`FS-iA6B`, `FS-iA10B`):** Complete the 4-phase handshake automatically, store the receiver's `rx_id` in the active model slot for per-model telemetry filtering, play the confirmation chime, and switch to normal hopping.
- **1-Way Receivers (`FS-A3`, `FS-A8S`, `Fli14`, `FS-iA6`):** Enable `1-Way` mode in `Protocol Setup` (`ModelConfig.afhds2a_one_way = 1`, `rx_id = 0xFFFF_FFFF`). Bind until the receiver LED turns solid, then press `ESC` to exit bind mode and save.

---

## 5. Downlink i-BUS Telemetry

After each stick frame in 2-way mode, the A7105 listens for ~1.2 ms to decode incoming i-BUS telemetry packets:
- Receiver RSSI (0..100%) and link-loss timeout (> 52 missed frames, ~200 ms).
- Internal receiver battery voltage (`RxBat`) and external i-BUS voltage, current, consumed capacity, and GPS sensors.

---

## 6. Legacy FlySky AFHDS v1 (`crates/ferrox-core/src/rf/afhds.rs`)

Internal A7105 targets (`FS-i6X`, `FS-i6S`, `Turnigy Evolution`) also support 1st-generation 1-way **AFHDS v1** (`Protocol Setup -> Proto: AFHDS v1`) for legacy receivers (`FS-R6B`, `FS-R9B`, `FS-GR3E`, `FS-GR3C`, `HK-TR6A V2`):
- **A7105 Configuration:** Reconfigures the A7105 dynamically (`21`-byte FIFO, CRC enabled without whitening, `0x5475_C52A` sync ID) and switches `TIM16` framing to `1.510 ms` (`~662 Hz` across 16 hop channels).
- **Packet Format (`21` bytes):** Header (`0xAA` bind on RF channel `0x01`, `0x55` flight data on 16-ch hop sequence), 4-byte LE normalized TX ID (`chanoffset <= 9`), and 8 little-endian microsecond channels (`CH1..CH8`, `988..=2012 us`).
- **Binding:** Select `[Bind: 1-Way v1]` in `Protocol Setup` with the receiver's bind plug installed; Ferrox transmits `2500` low-power bind packets (~3.8 s) on channel `0x01` and automatically returns to normal hopping.
- **RF Power & Range Test:** Supports all 4 A7105 power levels (`100 mW`, `10 mW`, `1 mW`, `100 uW`) and Range Check mode.
