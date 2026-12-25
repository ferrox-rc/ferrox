//! AFHDS 2A (Automatic Frequency Hopping Digital System 2nd Gen) Protocol.
//!
//! Implements:
//! - Deterministic 16-channel spread-spectrum frequency hopping from TX ID
//! - 14-channel 38-byte control frame generation (988..2012 µs pulse widths)
//! - 4-phase bidirectional bind sequence
//! - 37-byte telemetry frame parsing (RSSI, RX battery voltage)

#![allow(dead_code)]

use super::{a7105, spi};
use crate::mixer::{CHANNEL_CENTER_US, CHANNEL_MAX_US, CHANNEL_MIN_US};

pub const NUM_CHANNELS: usize = 18;
pub const NUM_FREQ: usize = 16;
pub const TX_PACKET_SIZE: usize = 38;
pub const RX_PACKET_SIZE: usize = 37;
pub const FAILSAFE_THROTTLE_US: u16 = CHANNEL_MIN_US; // 988 µs motor cutoff

// Packet command bytes
pub const PACKET_STICKS: u8 = 0x58;
pub const PACKET_FAILSAFE: u8 = 0x56;
pub const PACKET_SETTINGS: u8 = 0xAA;
pub const PACKET_BIND1: u8 = 0xBB;
pub const PACKET_BIND2: u8 = 0xBC;

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum RadioMode {
    Normal,
    Binding,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum PacketType {
    Sticks,
    Settings,
    Failsafe,
}

#[derive(Copy, Clone, Debug, PartialEq)]
enum SubState {
    WaitingTxDone,
    ListeningRx,
    Idle,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TelemetryData {
    pub connected: bool,
    pub rssi: u8,               // 0..100%
    pub rx_voltage_mv: u16,     // in millivolts (e.g. 5000 for 5.00V)
    pub current_ma: u16,        // current in mA (clamped to u16::MAX)
    pub capacity_mah: u32,      // consumed capacity in mAh
    pub alt_m: i16,             // in meters (e.g. 150 for 150m)
    pub alt_dm: i16,            // in decimeters (0.1m, e.g. 1500 for 150.0m)
    pub vspeed_cms: i16,        // in cm/s (e.g. +120 for +1.2 m/s)
    pub has_vspeed: bool,       // true if explicit vertical speed is reported by telemetry
    pub rpm: u32,               // RPM decoded from sensor 0x02
    pub temp_c_x10: i16,        // Temperature in 0.1 deg C decoded from sensor 0x01
    pub gps_satellites: u8,     // GPS satellite count
    pub gps_speed_kmh_x10: u16, // Groundspeed in 0.1 km/h
    pub gps_heading_cdeg: u16,  // GPS heading in 0.01 deg
    pub gps_alt_m: i16,         // Relative GPS altitude in meters (auto-offset)
    pub last_rssi_ms: u32,
    pub last_rx_voltage_ms: u32,
    pub last_current_ms: u32,
    pub last_alt_ms: u32,
    pub last_vspd_ms: u32,
    pub last_rpm_ms: u32,
    pub last_temp_ms: u32,
    pub last_gps_ms: u32,
    pub packets_sent: u32,
    pub packets_received: u32,
}

impl Default for TelemetryData {
    fn default() -> Self {
        Self::new()
    }
}

impl TelemetryData {
    pub const fn new() -> Self {
        Self {
            connected: false,
            rssi: 0,
            rx_voltage_mv: 0,
            current_ma: 0,
            capacity_mah: 0,
            alt_m: 0,
            alt_dm: 0,
            vspeed_cms: 0,
            has_vspeed: false,
            rpm: 0,
            temp_c_x10: 0,
            gps_satellites: 0,
            gps_speed_kmh_x10: 0,
            gps_heading_cdeg: 0,
            gps_alt_m: 0,
            last_rssi_ms: 0,
            last_rx_voltage_ms: 0,
            last_current_ms: 0,
            last_alt_ms: 0,
            last_vspd_ms: 0,
            last_rpm_ms: 0,
            last_temp_ms: 0,
            last_gps_ms: 0,
            packets_sent: 0,
            packets_received: 0,
        }
    }

    pub const fn from_crsf(ct: &crate::crsf::protocol::CrsfTelemetry) -> Self {
        Self {
            connected: ct.connected,
            rssi: ct.uplink_link_quality,
            rx_voltage_mv: ct.rx_battery_mv,
            current_ma: ct.rx_current_ma,
            capacity_mah: ct.rx_capacity_mah,
            alt_m: ct.baro_alt_m,
            alt_dm: ct.baro_alt_dm,
            vspeed_cms: ct.vspeed_cms,
            has_vspeed: ct.has_vspeed,
            rpm: ct.rpm,
            temp_c_x10: ct.temp_c_x10,
            gps_satellites: ct.gps_satellites,
            gps_speed_kmh_x10: ct.gps_groundspeed_kmh_x10,
            gps_heading_cdeg: ct.gps_heading_cdeg,
            gps_alt_m: ct.gps_alt_rel_m(),
            last_rssi_ms: ct.last_link_ms,
            last_rx_voltage_ms: ct.last_vbat_ms,
            last_current_ms: ct.last_vbat_ms,
            last_alt_ms: ct.last_alt_ms,
            last_vspd_ms: ct.last_vspd_ms,
            last_rpm_ms: ct.last_rpm_ms,
            last_temp_ms: ct.last_temp_ms,
            last_gps_ms: ct.last_gps_ms,
            ..Self::new()
        }
    }

    pub const fn from_mpm(mt: &super::mpm::MpmTelemetry) -> Self {
        Self {
            connected: mt.connected,
            rssi: mt.rssi,
            rx_voltage_mv: mt.rx_batt_mv,
            current_ma: mt.current_ma,
            capacity_mah: mt.capacity_mah,
            alt_m: mt.alt_m,
            alt_dm: mt.alt_dm,
            vspeed_cms: mt.vspeed_cms,
            has_vspeed: mt.has_vspeed,
            rpm: mt.rpm as u32,
            temp_c_x10: mt.temp_c_x10,
            gps_satellites: mt.gps_satellites,
            gps_speed_kmh_x10: mt.gps_speed_kmh_x10,
            gps_heading_cdeg: mt.gps_heading_cdeg,
            gps_alt_m: mt.gps_alt_rel_m(),
            last_rssi_ms: mt.last_rssi_ms,
            last_rx_voltage_ms: mt.last_rx_batt_ms,
            last_current_ms: mt.last_current_ms,
            last_alt_ms: mt.last_alt_ms,
            last_vspd_ms: mt.last_vspd_ms,
            last_rpm_ms: mt.last_rpm_ms,
            last_temp_ms: mt.last_temp_ms,
            last_gps_ms: mt.last_gps_ms,
            packets_sent: mt.packets_sent as u32,
            packets_received: mt.packets_received as u32,
        }
    }

    #[cfg(feature = "rf-dsm")]
    pub const fn from_dsm(dt: &crate::dsm::DsmTelemetry, now: u32) -> Self {
        let ts = if dt.connected { now } else { 0 };
        Self {
            connected: dt.connected,
            rssi: dt.rssi_pct,
            rx_voltage_mv: dt.rx_voltage_mv,
            alt_m: dt.alt_m,
            alt_dm: dt.alt_dm,
            vspeed_cms: dt.vspeed_cms,
            has_vspeed: dt.has_vspeed,
            rpm: dt.rpm,
            temp_c_x10: dt.temp_c_x10,
            last_rssi_ms: ts,
            last_rx_voltage_ms: ts,
            last_alt_ms: ts,
            last_vspd_ms: if dt.has_vspeed { ts } else { 0 },
            last_rpm_ms: if dt.rpm > 0 { ts } else { 0 },
            last_temp_ms: if dt.temp_c_x10 != 0 { ts } else { 0 },
            ..Self::new()
        }
    }
}

/// Read persisted receiver ID from Flash if previously bound.
pub fn load_saved_rx_id() -> Option<u32> {
    #[cfg(test)]
    return None;

    #[cfg(not(test))]
    crate::storage::load_saved_rx_id()
}

pub struct Afhds2a {
    pub tx_id: u32,
    pub rx_id: u32,
    pub hopping_table: [u8; NUM_FREQ],
    pub hopping_idx: u8,
    pub mode: RadioMode,
    sub_state: SubState,
    bind_phase: u8,
    pub bind_confirm_count: u8,
    pub bind_done: bool,
    pub rx_id_needs_save: bool,
    pub next_packet_type: PacketType,
    pub channels: [u16; NUM_CHANNELS],
    pub telemetry: TelemetryData,
    loss_counter: u16,
    pub servo_rate_hz: u16,
    pub rx_out_mode: u8,
    pub rx_serial_proto: u8,
    pub rf_power_idx: u8,
    pub failsafe_mode: u8,
    pub failsafe_channels: [u16; 14],
    pub one_way: bool,
    one_way_bind_count: u16,
    last_lqi_ms: u32,
    last_ext_temp_ms: u32,
    baro_base_alt_cm: i32,
    baro_base_set: bool,
}

impl Afhds2a {
    /// Number of 3.85 ms `0xBB` bind packets broadcast in 1-way mode (~2.0 s, >5x RX threshold).
    pub const ONE_WAY_BIND_PACKETS: u16 = 520;

    pub fn new(tx_id: u32) -> Self {
        let hopping_table = calculate_hopping_table(tx_id);
        let rx_id = load_saved_rx_id().unwrap_or(0xFFFF_FFFF);
        let is_initially_bound = rx_id != 0xFFFF_FFFF && rx_id != 0;
        Self {
            tx_id,
            rx_id,
            hopping_table,
            hopping_idx: 0,
            mode: RadioMode::Normal,
            sub_state: SubState::Idle,
            bind_phase: 0,
            bind_confirm_count: 0,
            bind_done: is_initially_bound,
            rx_id_needs_save: false,
            next_packet_type: PacketType::Sticks,
            channels: [CHANNEL_CENTER_US; NUM_CHANNELS], // All centered CHANNEL_CENTER_US µs
            telemetry: TelemetryData::new(),
            loss_counter: 0,
            servo_rate_hz: 50,
            rx_out_mode: 0,
            rx_serial_proto: 0,
            rf_power_idx: 0,
            failsafe_mode: crate::storage::FAILSAFE_MODE_CUSTOM,
            failsafe_channels: {
                let mut chs = [crate::storage::FAILSAFE_CH_HOLD; 14];
                chs[2] = FAILSAFE_THROTTLE_US;
                chs
            },
            one_way: false,
            one_way_bind_count: 0,
            last_lqi_ms: 0,
            last_ext_temp_ms: 0,
            baro_base_alt_cm: 0,
            baro_base_set: false,
        }
    }

    /// Enable or disable 1-way AFHDS 2A mode (for non-telemetry receivers such as FS-A3).
    pub fn set_one_way(&mut self, one_way: bool) {
        self.one_way = one_way;
        if one_way {
            self.rx_id = 0xFFFF_FFFF;
            self.bind_done = true;
            self.telemetry.connected = false;
            self.telemetry.rssi = 0;
        }
    }

    /// Set RF output power level (0: HIGH [100mW], 1: MID [10mW], 2: LOW [1mW], 3: TEST [100uW]).
    pub fn set_rf_power(&mut self, power_idx: u8) {
        let valid_idx = if power_idx <= 3 { power_idx } else { 0 };
        if valid_idx == self.rf_power_idx {
            return;
        }
        self.rf_power_idx = valid_idx;
        #[cfg(not(test))]
        if self.mode != RadioMode::Binding {
            a7105::set_power(a7105::power_from_index(valid_idx));
        }
    }

    /// Configure AFHDS 2A failsafe mode (`0`: Hold, `1`: Custom per-channel) and 14-channel
    /// failsafe values (`0` / `0xFFFF` = Hold/unset, `850..=2150` = custom pulse width in µs).
    pub fn set_failsafe_config(
        &mut self,
        mode: u8,
        channels: &[u16; crate::storage::NUM_FAILSAFE_CHANNELS],
    ) {
        let mut normalized = [crate::storage::FAILSAFE_CH_HOLD; 14];
        for (dst, &src) in normalized.iter_mut().zip(channels[..14].iter()) {
            *dst = if src == crate::storage::FAILSAFE_CH_HOLD
                || src == crate::storage::FAILSAFE_CH_NOPULSE
            {
                crate::storage::FAILSAFE_CH_HOLD
            } else {
                src.clamp(
                    crate::storage::FAILSAFE_MIN_US,
                    crate::storage::FAILSAFE_MAX_US,
                )
            };
        }
        if self.failsafe_mode != mode || self.failsafe_channels != normalized {
            self.failsafe_mode = mode;
            self.failsafe_channels = normalized;
            self.next_packet_type = PacketType::Failsafe;
        }
    }

    /// Update 18 RC channel pulse widths (988..2012 µs).
    pub fn set_channels(&mut self, chs: &[u16; NUM_CHANNELS]) {
        self.channels.copy_from_slice(chs);
    }

    /// Enter or exit binding mode.
    pub fn set_bind_mode(&mut self, enable: bool) {
        if enable {
            self.mode = RadioMode::Binding;
            self.bind_phase = 1;
            self.bind_confirm_count = 0;
            self.one_way_bind_count = 0;
            self.bind_done = false;
            if self.one_way {
                self.rx_id = 0xFFFF_FFFF;
            }
            a7105::set_power(a7105::BIND_POWER);
        } else {
            self.mode = RadioMode::Normal;
            self.bind_phase = 0;
            self.bind_confirm_count = 0;
            self.one_way_bind_count = 0;
            self.bind_done = true;
            self.next_packet_type = PacketType::Sticks;
            a7105::set_power(a7105::power_from_index(self.rf_power_idx));

            if self.one_way {
                // 1-way AFHDS 2A receivers (e.g. FS-A3) expect wildcard rx_id = 0xFFFF_FFFF.
                self.rx_id = 0xFFFF_FFFF;
            } else if self.rx_id == 0 || self.rx_id == 0xFFFF_FFFF {
                // Fallback deterministic non-zero ID if 2-way bind exited manually without handshake.
                self.rx_id = 0x0001_0000 | (self.tx_id & 0xFFFF);
            }
            self.rx_id_needs_save = true;
        }
    }

    /// Dynamically update receiver ID (called when switching active model profile).
    pub fn set_rx_id(&mut self, rx_id: u32) {
        if self.one_way {
            self.rx_id = 0xFFFF_FFFF;
            self.bind_done = true;
        } else {
            self.rx_id = if rx_id != 0 { rx_id } else { 0xFFFF_FFFF };
            self.bind_done = rx_id != 0 && rx_id != 0xFFFF_FFFF;
        }
        self.loss_counter = 0;
        self.last_lqi_ms = 0;
        self.last_ext_temp_ms = 0;
        self.baro_base_set = false;
        self.telemetry.connected = false;
    }

    /// Configure receiver servo refresh rate (clamped 50..400 Hz), output mode (0: PWM, 1: PPM),
    /// and serial output protocol (0: i-BUS, 1: S.BUS).
    ///
    /// Immediately enqueues a `PacketType::Settings` frame to transmit new configuration over the air.
    pub fn set_rx_settings(&mut self, rate: u16, out_mode: u8, serial_proto: u8) {
        self.servo_rate_hz = rate.clamp(50, 400);
        self.rx_out_mode = out_mode;
        self.rx_serial_proto = serial_proto;
        self.next_packet_type = PacketType::Settings;
    }

    /// Periodic timer callback (called every 3.85 ms from TIM16 ISR).
    pub fn on_timer_tick(&mut self) {
        // Prevent race conditions with GIO2 during packet generation and SPI setup
        spi::disable_gio2_irq();

        self.telemetry.packets_sent = self.telemetry.packets_sent.wrapping_add(1);

        // Connection loss detection (no RX packets received for > 200 ms ~ 52 packets)
        self.loss_counter = self.loss_counter.saturating_add(1);
        if self.loss_counter > 52 {
            self.telemetry.connected = false;
            self.telemetry.rssi = 0;
        }

        let mut tx_buf = [0u8; TX_PACKET_SIZE];
        let channel: u8;

        match self.mode {
            RadioMode::Binding => {
                // Alternate bind channels between 0x0D (13) and 0x8C (140)
                channel = if (self.telemetry.packets_sent & 1) != 0 {
                    0x0D
                } else {
                    0x8C
                };
                if self.one_way {
                    // 1-way AFHDS 2A bind: broadcast 0xBB packets carrying tx_id + hopping_table
                    // with wildcard rx_id = 0xFFFF_FFFF; no RX acknowledgement is sent by FS-A3.
                    self.bind_phase = 1;
                    self.rx_id = 0xFFFF_FFFF;
                    self.build_bind_packet(&mut tx_buf);
                    self.one_way_bind_count = self.one_way_bind_count.saturating_add(1);
                    if self.one_way_bind_count >= Self::ONE_WAY_BIND_PACKETS {
                        self.mode = RadioMode::Normal;
                        self.bind_phase = 0;
                        self.one_way_bind_count = 0;
                        self.bind_done = true;
                        self.rx_id_needs_save = true;
                        self.hopping_idx = 0;
                        self.next_packet_type = PacketType::Sticks;
                        a7105::set_power(a7105::power_from_index(self.rf_power_idx));
                    }
                } else {
                    self.build_bind_packet(&mut tx_buf);

                    // In BIND4: send 4 confirmation packets before hopping
                    if self.bind_phase == 4 {
                        self.bind_confirm_count = self.bind_confirm_count.saturating_add(1);
                        if self.bind_confirm_count >= 4 {
                            self.mode = RadioMode::Normal;
                            self.bind_phase = 0;
                            self.bind_confirm_count = 0;
                            self.bind_done = true;
                            self.rx_id_needs_save = true;
                            self.hopping_idx = 1;
                            self.next_packet_type = PacketType::Sticks;
                            a7105::set_power(a7105::power_from_index(self.rf_power_idx));
                        }
                    }
                }
            }
            RadioMode::Normal => {
                channel = self.hopping_table[(self.hopping_idx as usize) & 0x0F];
                self.hopping_idx = (self.hopping_idx + 1) & 0x0F;

                // Alternate antenna on each frequency hop for spatial diversity
                if self.hopping_idx != 0 {
                    spi::switch_antenna();
                }

                if self.one_way {
                    // 1-way receivers (FS-A3) expect 0x58 stick packets with rx_id = 0xFFFF_FFFF.
                    self.rx_id = 0xFFFF_FFFF;
                    self.build_stick_packet(&mut tx_buf);
                } else {
                    // Autonomous periodic failsafe broadcast: every 1,569 packets (~6.0s at 260 Hz),
                    // refresh receiver failsafe register memory even if downlink frames were dropped.
                    if self.next_packet_type == PacketType::Sticks
                        && self.telemetry.packets_sent.is_multiple_of(1569)
                    {
                        self.next_packet_type = PacketType::Failsafe;
                    }

                    match self.next_packet_type {
                        PacketType::Settings => {
                            self.build_settings_packet(&mut tx_buf);
                            self.next_packet_type = PacketType::Sticks;
                        }
                        PacketType::Failsafe => {
                            self.build_failsafe_packet(&mut tx_buf);
                            self.next_packet_type = PacketType::Sticks;
                        }
                        PacketType::Sticks => {
                            self.build_stick_packet(&mut tx_buf);
                        }
                    }
                }
            }
        }

        // Transmit packet on selected RF channel
        a7105::write_fifo(&tx_buf, channel);

        // Wait for GIO2 to signal TX completion
        self.sub_state = SubState::WaitingTxDone;
        spi::enable_gio2_irq();
    }

    /// Event handler for A7105 GIO2 pin falling edge (from EXTI2_3 ISR).
    pub fn on_gio2_event(&mut self) {
        spi::disable_gio2_irq();

        match self.sub_state {
            SubState::WaitingTxDone => {
                if self.one_way {
                    // 1-way TX-only mode: return to idle without entering RX window.
                    self.sub_state = SubState::Idle;
                    spi::set_tx_rx_mode(spi::RF_MODE_OFF);
                    return;
                }

                // TX completed! Switch to RX mode to listen for downlink telemetry
                self.sub_state = SubState::ListeningRx;

                if self.mode == RadioMode::Binding {
                    // Turn LNA off during bind RX to prevent front-end swamping at near range (< 20 cm)
                    spi::set_tx_rx_mode(spi::RF_MODE_OFF);
                    // Cycle bind searching phases 1 -> 2 -> 3 -> 1
                    if self.bind_phase < 4 {
                        self.bind_phase = (self.bind_phase % 3) + 1;
                    }
                } else {
                    // Normal mode: enable RX LNA for maximum downlink sensitivity
                    spi::set_tx_rx_mode(spi::RF_MODE_RX_EN);
                }

                a7105::strobe(a7105::STROBE_RX);
                spi::enable_gio2_irq();
            }
            SubState::ListeningRx => {
                // Packet received in RX FIFO!
                self.sub_state = SubState::Idle;

                if a7105::is_crc_ok() {
                    let mut rx_buf = [0u8; RX_PACKET_SIZE];
                    a7105::read_fifo(&mut rx_buf);
                    self.process_rx_packet(&rx_buf);
                }

                // Cleanly return to standby; GIO2 IRQ remains disabled until next on_timer_tick
                a7105::strobe(a7105::STROBE_STANDBY);
            }
            SubState::Idle => {}
        }
    }

    fn build_stick_packet(&self, out: &mut [u8; TX_PACKET_SIZE]) {
        out[0] = PACKET_STICKS;
        out[1..5].copy_from_slice(&self.tx_id.to_le_bytes());
        out[5..9].copy_from_slice(&self.rx_id.to_le_bytes());

        // 1. Pack base 14 channels (lower 12 bits) into 14 slots (bytes 9..36)
        for ch in 0..14 {
            let val = self.channels[ch].clamp(CHANNEL_MIN_US, CHANNEL_MAX_US);
            out[9 + ch * 2] = (val & 0xFF) as u8;
            out[10 + ch * 2] = ((val >> 8) & 0x0F) as u8;
        }

        // 2. Interleave channels 15..18 (indices 14..17) across the upper nibbles of slots 0..11
        // Matches Betaflight / iNav / Cleanflight rx/ibus.c updateChannelData unpacking:
        // for (i = IBUS_MAX_SLOTS, offset = ibusChannelOffset + 1; i < IBUS_MAX_CHANNEL; i++, offset += 6) {
        //     ibusChannelData[i] = ((ibus[offset] & 0xF0) >> 4) | (ibus[offset + 2] & 0xF0) | ((ibus[offset + 4] & 0xF0) << 4);
        // }
        for ext_ch in 0..4 {
            let val = self.channels[14 + ext_ch].clamp(CHANNEL_MIN_US, CHANNEL_MAX_US);
            let base_slot = ext_ch * 3;

            // Bits 0..3 -> High nibble of slot (base_slot + 0)
            out[10 + base_slot * 2] |= ((val & 0x000F) << 4) as u8;
            // Bits 4..7 -> High nibble of slot (base_slot + 1)
            out[10 + (base_slot + 1) * 2] |= (val & 0x00F0) as u8;
            // Bits 8..11 -> High nibble of slot (base_slot + 2)
            out[10 + (base_slot + 2) * 2] |= ((val >> 4) & 0x00F0) as u8;
        }

        out[37] = 0x00;
    }

    fn build_settings_packet(&self, out: &mut [u8; TX_PACKET_SIZE]) {
        out[0] = PACKET_SETTINGS; // 0xAA
        out[1..5].copy_from_slice(&self.tx_id.to_le_bytes());
        out[5..9].copy_from_slice(&self.rx_id.to_le_bytes());
        out[9] = 0xFD;
        out[10] = 0xFF;
        let rate = self.servo_rate_hz.clamp(50, 400);
        out[11..13].copy_from_slice(&rate.to_le_bytes());
        out[13] = if self.rx_out_mode == 1 { 0x01 } else { 0x00 }; // 0x00 = PWM, 0x01 = PPM
        out[14] = 0x00;
        out[15..37].fill(0xFF);
        let center_bytes = CHANNEL_CENTER_US.to_be_bytes();
        out[18] = center_bytes[0];
        out[19] = center_bytes[1]; // 1500 µs center pulse
        out[20] = 0x05;
        out[21] = if self.rx_serial_proto == 1 {
            0xDD
        } else {
            0xDE
        }; // 0xDE = i-BUS, 0xDD = SBUS
        out[37] = 0x00;
    }

    fn build_failsafe_packet(&self, out: &mut [u8; TX_PACKET_SIZE]) {
        out[0] = PACKET_FAILSAFE; // 0x56
        out[1..5].copy_from_slice(&self.tx_id.to_le_bytes());
        out[5..9].copy_from_slice(&self.rx_id.to_le_bytes());

        // AFHDS 2A failsafe packets carry 14 channels (each 16 bits LE filling bytes 9..36).
        // 0xFFFF = Hold / unset; otherwise microsecond failsafe pulse width (850..=2150 µs).
        for ch in 0..14 {
            let val = if self.failsafe_mode == crate::storage::FAILSAFE_MODE_CUSTOM {
                self.failsafe_channels[ch]
            } else {
                crate::storage::FAILSAFE_CH_HOLD
            };
            if val != crate::storage::FAILSAFE_CH_HOLD
                && val != crate::storage::FAILSAFE_CH_NOPULSE
            {
                let fs_us = val.clamp(
                    crate::storage::FAILSAFE_MIN_US,
                    crate::storage::FAILSAFE_MAX_US,
                );
                let fs_bytes = fs_us.to_le_bytes();
                out[9 + ch * 2] = fs_bytes[0];
                out[10 + ch * 2] = fs_bytes[1];
            } else {
                out[9 + ch * 2] = 0xFF;
                out[10 + ch * 2] = 0xFF;
            }
        }

        out[37] = 0x00;
    }

    fn build_bind_packet(&self, out: &mut [u8; TX_PACKET_SIZE]) {
        out[1..5].copy_from_slice(&self.tx_id.to_le_bytes());
        out[10] = 0x00;

        match self.bind_phase {
            1 => {
                out[0] = PACKET_BIND1; // 0xBB
                out[5..9].fill(0xFF);
                out[9] = 0x01;
                out[11..27].copy_from_slice(&self.hopping_table);
                out[27..37].fill(0xFF);
            }
            2 => {
                out[0] = PACKET_BIND2; // 0xBC
                out[5..9].fill(0xFF);
                out[9] = 0x00;
                out[11..27].copy_from_slice(&self.hopping_table);
                out[27] = 0x01;
                out[28] = 0x80;
                out[29..37].fill(0xFF);
            }
            3 => {
                out[0] = PACKET_BIND2; // 0xBC
                out[5..9].fill(0xFF);
                out[9] = 0x01;
                out[11..27].copy_from_slice(&self.hopping_table);
                out[27] = 0x01;
                out[28] = 0x80;
                out[29..37].fill(0xFF);
            }
            _ => {
                // BIND4 confirmation packet
                out[0] = PACKET_BIND2; // 0xBC
                out[5..9].copy_from_slice(&self.rx_id.to_le_bytes());
                out[9] = 0x02;
                out[11..27].fill(0xFF);
                out[27] = 0x01;
                out[28] = 0x80;
                out[29..37].fill(0xFF);
            }
        }

        out[37] = 0x00;
    }

    fn process_rx_packet(&mut self, rx: &[u8; RX_PACKET_SIZE]) {
        if self.mode == RadioMode::Binding {
            // Receiver responding to bind request
            if rx[0] == PACKET_BIND2 && rx[9] == 0x01 {
                let mut rid_bytes = [0u8; 4];
                rid_bytes.copy_from_slice(&rx[5..9]);
                self.rx_id = u32::from_le_bytes(rid_bytes);
                self.bind_phase = 4;
                self.bind_confirm_count = 0;
            }
            return;
        }

        // Standard downlink frames (0xAA or 0xAC)
        if rx[0] == 0xAA || rx[0] == 0xAC {
            // Verify TX ID
            let mut tx_bytes = [0u8; 4];
            tx_bytes.copy_from_slice(&rx[1..5]);
            if u32::from_le_bytes(tx_bytes) != self.tx_id {
                return;
            }

            // Verify or capture RX ID
            let mut rx_bytes = [0u8; 4];
            rx_bytes.copy_from_slice(&rx[5..9]);
            let rid = u32::from_le_bytes(rx_bytes);
            let is_placeholder = self.rx_id == 0xFFFF_FFFF
                || self.rx_id == 0
                || (self.rx_id & 0xFFFF_0000) == 0x0001_0000;
            if is_placeholder && rid != 0xFFFF_FFFF && rid != 0 {
                self.rx_id = rid;
                self.rx_id_needs_save = true;
                self.bind_done = true;
            } else if rid != self.rx_id && !is_placeholder {
                return;
            } else {
                self.bind_done = true;
            }

            // Downlink requests from receiver
            if rx[0] == 0xAA && rx[9] == 0xFC {
                // Receiver is actively requesting configuration settings!
                self.next_packet_type = PacketType::Settings;
                return;
            } else if rx[0] == 0xAA && rx[9] == 0xFD {
                // Receiver is requesting failsafe channel configuration!
                self.next_packet_type = PacketType::Failsafe;
                return;
            }

            self.telemetry.connected = true;
            self.telemetry.packets_received = self.telemetry.packets_received.wrapping_add(1);
            self.loss_counter = 0;

            let now_ms = crate::time::millis();
            // Only fall back to A7105 raw TX-side RSSI if the receiver has not reported 0xFE LQI
            // recently (prevents RSSI oscillating between two scales on cycling iA10B telemetry).
            if self.last_lqi_ms == 0 || now_ms.wrapping_sub(self.last_lqi_ms) > 1500 {
                let raw_rssi = a7105::read_raw_rssi();
                let rssi_val = 256i32 - ((raw_rssi as i32 * 8) / 5);
                self.telemetry.rssi = (rssi_val.clamp(0, 100)) as u8;
            }
            self.telemetry.last_rssi_ms = now_ms;

            // Parse i-BUS sensors:
            // - 0xAA: 7 x 4-byte tuples [id, inst, val_lo, val_hi] starting at byte 9 (9 + 7*4 = 37)
            // - 0xAC: variable-length tuples [id, inst, size, payload[0..size]] starting at byte 9
            if rx[0] == 0xAC {
                let mut offset = 9usize;
                while offset + 3 <= RX_PACKET_SIZE {
                    let sensor_id = rx[offset];
                    if sensor_id == 0xFF {
                        break;
                    }
                    let size = rx[offset + 2] as usize;
                    if size == 0 || offset + 3 + size > RX_PACKET_SIZE {
                        break;
                    }
                    let payload = &rx[offset + 3..offset + 3 + size];
                    let val_u32 = match size {
                        1 => payload[0] as u32,
                        2 => u16::from_le_bytes([payload[0], payload[1]]) as u32,
                        3 => {
                            (payload[0] as u32)
                                | ((payload[1] as u32) << 8)
                                | ((payload[2] as u32) << 16)
                        }
                        _ => u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]),
                    };
                    let val_i32 = if size == 2 {
                        (val_u32 as u16 as i16) as i32
                    } else {
                        val_u32 as i32
                    };
                    match sensor_id {
                        0x00 | 0x03 => {
                            self.telemetry.rx_voltage_mv =
                                (val_u32.saturating_mul(10)).min(u16::MAX as u32) as u16;
                            self.telemetry.last_rx_voltage_ms = now_ms;
                        }
                        0x01 => {
                            // Temperature sensor (FS-ATM01 / FS-CPD01): 0.1 deg C with +40.0 C offset
                            self.telemetry.temp_c_x10 = (val_i32 - 400)
                                .clamp(i16::MIN as i32, i16::MAX as i32)
                                as i16;
                            self.telemetry.last_temp_ms = now_ms;
                            self.last_ext_temp_ms = now_ms;
                        }
                        0x02 => {
                            self.telemetry.rpm = val_u32;
                            self.telemetry.last_rpm_ms = now_ms;
                        }
                        0x05 => {
                            // Current sensor (0.01 A units -> mA)
                            self.telemetry.current_ma =
                                (val_u32.saturating_mul(10)).min(u16::MAX as u32) as u16;
                            self.telemetry.last_current_ms = now_ms;
                        }
                        0x06 => {
                            // Battery capacity / fuel (mAh)
                            self.telemetry.capacity_mah = val_u32;
                        }
                        0x0B => {
                            // GPS status: low byte = fix, second byte = satellite count
                            self.telemetry.gps_satellites = ((val_u32 >> 8) & 0xFF) as u8;
                        }
                        0x13 => {
                            // Ground speed (cm/s -> 0.1 km/h: cm/s * 36 / 100)
                            self.telemetry.gps_speed_kmh_x10 =
                                ((val_u32.saturating_mul(36)) / 100).min(u16::MAX as u32) as u16;
                        }
                        0x09 => {
                            self.telemetry.vspeed_cms = (val_i32.saturating_mul(10))
                                .clamp(i16::MIN as i32, i16::MAX as i32)
                                as i16;
                            self.telemetry.has_vspeed = true;
                            self.telemetry.last_vspd_ms = now_ms;
                        }
                        0x12 => {
                            // Vertical speed (cm/s signed)
                            self.telemetry.vspeed_cms =
                                val_i32.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                            self.telemetry.has_vspeed = true;
                            self.telemetry.last_vspd_ms = now_ms;
                        }
                        0x41 => {
                            // FlySky FS-CAT01 barometric pressure + temperature (4-byte packed):
                            // bits 0..18 = pressure in Pa, bits 19..31 = temp (0.1 C + 400).
                            if size >= 4 && (val_u32 & 0x7_FFFF) > 10_000 {
                                let pressure_pa = val_u32 & 0x7_FFFF;
                                let raw_alt_cm = pressure_pa_to_alt_cm(pressure_pa);
                                if !self.baro_base_set {
                                    self.baro_base_alt_cm = raw_alt_cm;
                                    self.baro_base_set = true;
                                }
                                let rel_alt_cm = raw_alt_cm - self.baro_base_alt_cm;
                                self.telemetry.alt_dm = (rel_alt_cm / 10)
                                    .clamp(i16::MIN as i32, i16::MAX as i32)
                                    as i16;
                                self.telemetry.alt_m = (rel_alt_cm / 100)
                                    .clamp(i16::MIN as i32, i16::MAX as i32)
                                    as i16;
                                self.telemetry.last_alt_ms = now_ms;

                                let raw_temp = (val_u32 >> 19) as i32;
                                if raw_temp > 0
                                    && (self.last_ext_temp_ms == 0
                                        || now_ms.wrapping_sub(self.last_ext_temp_ms) > 3000)
                                {
                                    self.telemetry.temp_c_x10 = (raw_temp - 400)
                                        .clamp(i16::MIN as i32, i16::MAX as i32)
                                        as i16;
                                    self.telemetry.last_temp_ms = now_ms;
                                }
                            } else {
                                let alt = val_i32.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                                self.telemetry.alt_m = alt;
                                self.telemetry.alt_dm = alt.saturating_mul(10);
                                self.telemetry.last_alt_ms = now_ms;
                            }
                        }
                        0x82 => {
                            // 32-bit signed GPS altitude in centimeters (0.01 m) -> meters
                            self.telemetry.gps_alt_m = (val_i32 / 100)
                                .clamp(i16::MIN as i32, i16::MAX as i32)
                                as i16;
                            self.telemetry.last_gps_ms = now_ms;
                        }
                        0xF9 | 0x83 => {
                            // 32-bit signed altitude in centimeters (0.01 m) -> dm and m
                            if size >= 4 {
                                self.telemetry.alt_dm = (val_i32 / 10)
                                    .clamp(i16::MIN as i32, i16::MAX as i32)
                                    as i16;
                                self.telemetry.alt_m = (val_i32 / 100)
                                    .clamp(i16::MIN as i32, i16::MAX as i32)
                                    as i16;
                            } else {
                                let alt = val_i32.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                                self.telemetry.alt_m = alt;
                                self.telemetry.alt_dm = alt.saturating_mul(10);
                            }
                            self.telemetry.last_alt_ms = now_ms;
                        }
                        0xFD => {
                            // GPS_FULL composite: [fix, sats, lat(4), lon(4), alt_cm(4)]
                            if size >= 14 {
                                self.telemetry.gps_satellites = payload[1];
                                let gps_alt_cm = i32::from_le_bytes([
                                    payload[10],
                                    payload[11],
                                    payload[12],
                                    payload[13],
                                ]);
                                self.telemetry.gps_alt_m = (gps_alt_cm / 100)
                                    .clamp(i16::MIN as i32, i16::MAX as i32)
                                    as i16;
                                self.telemetry.last_gps_ms = now_ms;
                            }
                        }
                        0xFE => {
                            let err = val_u32 & 0xFF;
                            if err <= 100 {
                                self.telemetry.rssi = (100 - err) as u8;
                                self.last_lqi_ms = now_ms;
                            }
                        }
                        _ => {}
                    }
                    offset += 3 + size;
                }
            } else {
                // Standard 0xAA frame: 7 x 4-byte tuples [id, inst, val_lo, val_hi] starting at byte 9.
                let mut offset = 9usize;
                while offset + 4 <= RX_PACKET_SIZE {
                    let sensor_id = rx[offset];
                    if sensor_id == 0xFF {
                        break;
                    }
                    let val = (rx[offset + 2] as u16) | ((rx[offset + 3] as u16) << 8);

                    match sensor_id {
                        0x00 => {
                            // Internal receiver voltage in 0.01V units -> convert to mV
                            self.telemetry.rx_voltage_mv = val.saturating_mul(10);
                            self.telemetry.last_rx_voltage_ms = now_ms;
                        }
                        0x01 => {
                            // Temperature sensor (FS-ATM01 / FS-CPD01): (val - 400) in 0.1 deg C
                            self.telemetry.temp_c_x10 = (val as i32 - 400) as i16;
                            self.telemetry.last_temp_ms = now_ms;
                            self.last_ext_temp_ms = now_ms;
                        }
                        0x02 => {
                            // RPM sensor (FS-CPD02): direct RPM as u16
                            self.telemetry.rpm = val as u32;
                            self.telemetry.last_rpm_ms = now_ms;
                        }
                        0x03 => {
                            // External battery voltage
                            self.telemetry.rx_voltage_mv = val.saturating_mul(10);
                            self.telemetry.last_rx_voltage_ms = now_ms;
                        }
                        0x05 => {
                            // Current sensor (0.01 A units -> mA)
                            self.telemetry.current_ma = val.saturating_mul(10);
                            self.telemetry.last_current_ms = now_ms;
                        }
                        0x06 => {
                            // Battery capacity / fuel (mAh)
                            self.telemetry.capacity_mah = val as u32;
                        }
                        0x0B => {
                            // GPS status: high byte = satellite count
                            self.telemetry.gps_satellites = (val >> 8) as u8;
                        }
                        0x13 => {
                            // Ground speed (cm/s -> 0.1 km/h)
                            self.telemetry.gps_speed_kmh_x10 =
                                ((val as u32 * 36) / 100).min(u16::MAX as u32) as u16;
                        }
                        0x09 => {
                            // Climb / Vertical speed (signed 16-bit in 0.1 m/s = 10 cm/s units)
                            self.telemetry.vspeed_cms = (val as i16).saturating_mul(10);
                            self.telemetry.has_vspeed = true;
                            self.telemetry.last_vspd_ms = now_ms;
                        }
                        0x12 => {
                            // Vertical speed (signed 16-bit cm/s)
                            self.telemetry.vspeed_cms = val as i16;
                            self.telemetry.has_vspeed = true;
                            self.telemetry.last_vspd_ms = now_ms;
                        }
                        0x41 | 0x83 | 0xF9 => {
                            // Altitude sensor (signed 16-bit altitude in meters)
                            let alt = val as i16;
                            self.telemetry.alt_m = alt;
                            self.telemetry.alt_dm = alt.saturating_mul(10);
                            self.telemetry.last_alt_ms = now_ms;
                        }
                        0xFE => {
                            // Link Quality indicator (100 - error_rate)
                            let err = val & 0xFF;
                            if err <= 100 {
                                self.telemetry.rssi = (100 - err) as u8;
                                self.last_lqi_ms = now_ms;
                            }
                        }
                        _ => {}
                    }

                    offset += 4;
                }
            }
        }
    }
}

/// Convert FlySky FS-CAT01 barometric pressure (in Pascals, e.g. `101325` = sea level)
/// into ISA altitude in centimeters using integer Q15 fixed-point `log2`.
///
/// `alt_cm = 843_450 * ln(101325 / P) = 584_635 * log2(101325 / P)`.
pub fn pressure_pa_to_alt_cm(pressure_pa: u32) -> i32 {
    if pressure_pa < 10_000 {
        return 0;
    }
    const P0_PA: u64 = 101_325;
    const SCALE_CM_PER_OCTAVE: i64 = 584_635;
    // ratio_q15 = (P0 << 15) / pressure_pa
    let mut x = ((P0_PA << 15) / (pressure_pa as u64)) as u32;
    if x == 0 {
        return 0;
    }
    let mut y: i32 = 0;
    while x < (1 << 15) {
        x <<= 1;
        y -= 1 << 15;
    }
    while x >= (2 << 15) {
        x >>= 1;
        y += 1 << 15;
    }
    let mut b: i32 = 1 << 14;
    let mut z: u64 = x as u64;
    for _ in 0..15 {
        z = (z * z) >> 15;
        if z >= (2 << 15) {
            z >>= 1;
            y += b;
        }
        b >>= 1;
    }
    ((y as i64 * SCALE_CM_PER_OCTAVE) >> 15) as i32
}

/// Generate 16 spread-spectrum hopping channels from unique 32-bit TX ID.
pub fn calculate_hopping_table(tx_id: u32) -> [u8; NUM_FREQ] {
    let mut hopping = [0u8; NUM_FREQ];
    let mut idx = 0;
    let mut rnd = tx_id;
    let tx_byte3 = ((tx_id >> 24) & 0xFF) as u8;
    let mut attempts = 0u32;

    while idx < NUM_FREQ {
        attempts += 1;
        let band_no = (((idx << 1) | ((idx >> 1) & 0x01)) as u8).wrapping_add(tx_byte3) & 0x03;
        rnd = rnd.wrapping_mul(0x0019_660D).wrapping_add(0x3C6E_F35F);

        let next_ch = band_no * 41 + 1 + (((rnd >> idx) % 41) as u8);

        // Relax channel separation if excessive collisions occur on pathological UIDs
        let min_sep = if attempts > 500 {
            1
        } else if attempts > 200 {
            3
        } else {
            5
        };

        let mut valid = true;
        for &h in hopping.iter().take(idx) {
            if next_ch.abs_diff(h) < min_sep {
                valid = false;
                break;
            }
        }

        if valid {
            hopping[idx] = next_ch;
            idx += 1;
        }
    }

    hopping
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_stick_packet_18ch_roundtrip() {
        let mut radio = Afhds2a::new(0x1234_5678);
        radio.rx_id = 0x9ABC_DEF0;

        let test_channels: [u16; 18] = [
            1500, // CH1
            988,  // CH2 (min)
            2012, // CH3 (max)
            1123, // CH4
            1456, // CH5
            1789, // CH6
            1357, // CH7
            1642, // CH8
            1890, // CH9
            1050, // CH10
            1555, // CH11
            1999, // CH12
            1001, // CH13
            1620, // CH14
            1234, // CH15 (ext 0)
            1987, // CH16 (ext 1)
            1432, // CH17 (ext 2)
            1876, // CH18 (ext 3)
        ];
        radio.set_channels(&test_channels);

        let mut packet = [0u8; TX_PACKET_SIZE];
        radio.build_stick_packet(&mut packet);

        assert_eq!(packet[0], PACKET_STICKS);
        assert_eq!(&packet[1..5], &0x1234_5678u32.to_le_bytes());
        assert_eq!(&packet[5..9], &0x9ABC_DEF0u32.to_le_bytes());

        // Decode using exact Betaflight updateChannelData logic from rx/ibus.c:
        // In iBus frame:
        // offset 0: 0x20, offset 1: 0x40.
        // channel slots begin at offset 2 (which corresponds to packet[9..37]).
        let slot_bytes = &packet[9..37]; // 28 bytes
        let mut decoded = [0u16; 18];

        // 1. Standard channels 0..13 (slots 0..13)
        for (i, ch_val) in decoded[..14].iter_mut().enumerate() {
            let offset = i * 2;
            *ch_val = (slot_bytes[offset] as u16) | (((slot_bytes[offset + 1] & 0x0F) as u16) << 8);
        }

        // 2. Extended channels 14..17 (CH15..CH18)
        for i in 0..4 {
            let offset = (i * 3) * 2 + 1;
            let val = ((slot_bytes[offset] & 0xF0) >> 4) as u16
                | ((slot_bytes[offset + 2] & 0xF0) as u16)
                | (((slot_bytes[offset + 4] & 0xF0) as u16) << 4);
            decoded[14 + i] = val;
        }

        for ch in 0..18 {
            assert_eq!(
                decoded[ch],
                test_channels[ch],
                "Channel {} mismatch: decoded {}, expected {}",
                ch + 1,
                decoded[ch],
                test_channels[ch]
            );
        }
    }

    #[test]
    fn test_backward_compatible_14ch_unpack() {
        let mut radio = Afhds2a::new(0x1122_3344);
        radio.rx_id = 0x5566_7788;

        let test_channels: [u16; 18] = [
            1500, 1000, 2000, 1200, 1400, 1600, 1800, 1100, 1300, 1500, 1700, 1900, 1050, 1950,
            2012, 988, 1750, 1250, // Channels 15..18 with diverse bit patterns
        ];
        radio.set_channels(&test_channels);

        let mut packet = [0u8; TX_PACKET_SIZE];
        radio.build_stick_packet(&mut packet);

        // A legacy 14-channel decoder reads 16-bit little-endian and masks 12 bits (& 0x0FFF)
        let slot_bytes = &packet[9..37];
        for (ch, &expected) in test_channels[..14].iter().enumerate() {
            let offset = ch * 2;
            let raw_16 = (slot_bytes[offset] as u16) | ((slot_bytes[offset + 1] as u16) << 8);
            let legacy_12 = raw_16 & 0x0FFF;
            assert_eq!(
                legacy_12,
                expected,
                "Legacy 14-ch decoder on CH{} failed: got {}, expected {}",
                ch + 1,
                legacy_12,
                test_channels[ch]
            );
        }
    }

    #[test]
    fn test_build_failsafe_packet() {
        let radio = Afhds2a::new(0xAABB_CCDD);
        let mut packet = [0u8; TX_PACKET_SIZE];
        radio.build_failsafe_packet(&mut packet);

        assert_eq!(packet[0], PACKET_FAILSAFE); // 0x56
        assert_eq!(&packet[1..5], &0xAABB_CCDDu32.to_le_bytes());

        // CH3 (throttle) failsafe cutoff: FAILSAFE_THROTTLE_US = 988
        let ch3_fs = (packet[9 + 2 * 2] as u16) | ((packet[10 + 2 * 2] as u16) << 8);
        assert_eq!(ch3_fs, FAILSAFE_THROTTLE_US);

        // Other channels 0, 1, 3..13: hold last (0xFFFF)
        for ch in 0..14 {
            if ch != 2 {
                let val = (packet[9 + ch * 2] as u16) | ((packet[10 + ch * 2] as u16) << 8);
                assert_eq!(
                    val,
                    0xFFFF,
                    "Channel {} should be hold-last (0xFFFF)",
                    ch + 1
                );
            }
        }

        assert_eq!(packet[37], 0x00);
    }

    #[test]
    fn test_build_settings_packet_configurable() {
        let mut radio = Afhds2a::new(0x1122_3344);
        radio.rx_id = 0x5566_7788;

        // 1. Safe Factory Default: 50 Hz, PWM (0x00), i-BUS (0xDE)
        let mut packet = [0u8; TX_PACKET_SIZE];
        radio.build_settings_packet(&mut packet);

        assert_eq!(packet[0], PACKET_SETTINGS); // 0xAA
        assert_eq!(&packet[1..5], &0x1122_3344u32.to_le_bytes());
        assert_eq!(&packet[5..9], &0x5566_7788u32.to_le_bytes());
        assert_eq!(packet[9], 0xFD);
        assert_eq!(packet[10], 0xFF);
        // 50 Hz little-endian: 50 = 0x0032 -> [0x32, 0x00]
        assert_eq!(&packet[11..13], &[0x32, 0x00]);
        // PWM output: 0x00
        assert_eq!(packet[13], 0x00);
        // Center pulse: 1500 us (0x05DC big-endian -> [0x05, 0xDC])
        assert_eq!(packet[18], 0x05);
        assert_eq!(packet[19], 0xDC);
        // Serial out: i-BUS (0xDE)
        assert_eq!(packet[21], 0xDE);
        assert_eq!(packet[37], 0x00);

        // 2. High performance digital servos: 400 Hz, PPM (0x01), S.BUS (0xDD)
        radio.set_rx_settings(400, 1, 1);
        assert_eq!(radio.next_packet_type, PacketType::Settings);
        radio.build_settings_packet(&mut packet);

        // 400 Hz little-endian: 400 = 0x0190 -> [0x90, 0x01]
        assert_eq!(&packet[11..13], &[0x90, 0x01]);
        // PPM output: 0x01
        assert_eq!(packet[13], 0x01);
        // Serial out: S.BUS (0xDD)
        assert_eq!(packet[21], 0xDD);

        // 3. Safety Clamping: out-of-range low (30 Hz -> 50 Hz) and high (500 Hz -> 400 Hz)
        radio.set_rx_settings(30, 0, 0);
        assert_eq!(radio.servo_rate_hz, 50);
        radio.build_settings_packet(&mut packet);
        assert_eq!(&packet[11..13], &[0x32, 0x00]);

        radio.set_rx_settings(500, 0, 0);
        assert_eq!(radio.servo_rate_hz, 400);
        radio.build_settings_packet(&mut packet);
        assert_eq!(&packet[11..13], &[0x90, 0x01]);
    }

    #[test]
    fn test_afhds2a_rf_power_levels() {
        let mut radio = Afhds2a::new(0x1234_5678);
        assert_eq!(radio.rf_power_idx, 0);

        radio.set_rf_power(1);
        assert_eq!(radio.rf_power_idx, 1);

        radio.set_rf_power(2);
        assert_eq!(radio.rf_power_idx, 2);

        radio.set_rf_power(3);
        assert_eq!(radio.rf_power_idx, 3);

        radio.set_rf_power(4); // Clamp to 0
        assert_eq!(radio.rf_power_idx, 0);

        // Verify hardware register mappings
        assert_eq!(a7105::power_from_index(0), a7105::HIGH_POWER);
        assert_eq!(a7105::power_from_index(1), a7105::POWER_10MW);
        assert_eq!(a7105::power_from_index(2), a7105::POWER_1MW);
        assert_eq!(a7105::power_from_index(3), a7105::POWER_100UW);
        assert_eq!(a7105::power_from_index(4), a7105::HIGH_POWER);
    }

    #[test]
    fn test_afhds2a_vario_and_altitude_telemetry() {
        let mut radio = Afhds2a::new(0x1234_5678);
        radio.rx_id = 0x9ABC_DEF0;

        let mut rx_buf = [0xFFu8; RX_PACKET_SIZE];
        rx_buf[0] = 0xAA; // Downlink packet
        rx_buf[1..5].copy_from_slice(&radio.tx_id.to_le_bytes());
        rx_buf[5..9].copy_from_slice(&radio.rx_id.to_le_bytes());

        // Sensor 1 at byte 9: 0x09 (vspeed = +25 * 10 = +250 cm/s = +2.5 m/s)
        rx_buf[9] = 0x09;
        rx_buf[10] = 0x01; // instance
        rx_buf[11] = 25; // 25 in 0.1 m/s
        rx_buf[12] = 0;

        // Sensor 2 at byte 13: 0x41 (altitude = 185m)
        rx_buf[13] = 0x41;
        rx_buf[14] = 0x02; // instance
        rx_buf[15] = 185;
        rx_buf[16] = 0;

        radio.process_rx_packet(&rx_buf);
        assert!(radio.telemetry.connected);
        assert_eq!(radio.telemetry.vspeed_cms, 250);
        assert_eq!(radio.telemetry.alt_m, 185);
    }

    #[test]
    fn test_afhds2a_temp_and_rpm_telemetry() {
        crate::time::set_millis(7500);
        let mut radio = Afhds2a::new(0x1234_5678);
        radio.rx_id = 0x9ABC_DEF0;

        let mut rx_buf = [0xFFu8; RX_PACKET_SIZE];
        rx_buf[0] = 0xAA;
        rx_buf[1..5].copy_from_slice(&radio.tx_id.to_le_bytes());
        rx_buf[5..9].copy_from_slice(&radio.rx_id.to_le_bytes());

        // Sensor 1 at byte 9: 0x01 (FS-ATM01 Temperature: 35.0 C -> val = 350 + 400 = 750 = 0x02EE)
        rx_buf[9] = 0x01;
        rx_buf[10] = 0x01;
        rx_buf[11] = 0xEE;
        rx_buf[12] = 0x02;

        // Sensor 2 at byte 13: 0x02 (RPM = 4250 = 0x109A)
        rx_buf[13] = 0x02;
        rx_buf[14] = 0x02;
        rx_buf[15] = 0x9A;
        rx_buf[16] = 0x10;

        radio.process_rx_packet(&rx_buf);
        assert!(radio.telemetry.connected);
        assert_eq!(radio.telemetry.temp_c_x10, 350);
        assert_eq!(radio.telemetry.last_temp_ms, 7500);
        assert_eq!(radio.telemetry.rpm, 4250);
        assert_eq!(radio.telemetry.last_rpm_ms, 7500);
    }

    #[test]
    fn test_afhds2a_extended_0xac_telemetry_and_cat01() {
        crate::time::set_millis(9000);
        let mut radio = Afhds2a::new(0x1234_5678);
        radio.rx_id = 0x9ABC_DEF0;

        let mut rx_buf = [0xFFu8; RX_PACKET_SIZE];
        rx_buf[0] = 0xAC; // Variable-length extended sensor telemetry frame [id, inst, size, payload...]
        rx_buf[1..5].copy_from_slice(&radio.tx_id.to_le_bytes());
        rx_buf[5..9].copy_from_slice(&radio.rx_id.to_le_bytes());

        // Slot 0 (bytes 9..16): 0xF9 4-byte altitude = +12345 cm (123.4 m -> alt_dm=1234, alt_m=123)
        rx_buf[9] = 0xF9;
        rx_buf[10] = 0x01;
        rx_buf[11] = 4;
        rx_buf[12..16].copy_from_slice(&12345i32.to_le_bytes());

        // Slot 1 (bytes 16..21): 0x00 2-byte RX voltage = 512 (5.12 V -> 5120 mV)
        rx_buf[16] = 0x00;
        rx_buf[17] = 0x00;
        rx_buf[18] = 2;
        rx_buf[19..21].copy_from_slice(&512u16.to_le_bytes());

        // Slot 2 (bytes 21..26): 0x02 2-byte RPM = 12000
        rx_buf[21] = 0x02;
        rx_buf[22] = 0x01;
        rx_buf[23] = 2;
        rx_buf[24..26].copy_from_slice(&12000u16.to_le_bytes());

        radio.process_rx_packet(&rx_buf);
        assert!(radio.telemetry.connected);
        assert_eq!(radio.telemetry.alt_dm, 1234);
        assert_eq!(radio.telemetry.alt_m, 123);
        assert_eq!(radio.telemetry.rx_voltage_mv, 5120);
        assert_eq!(radio.telemetry.rpm, 12000);

        // FS-CAT01 0x41 4-byte packed pressure + temp: baseline 101325 Pa @ 22.5 C (625)
        let mut cat_buf = [0xFFu8; RX_PACKET_SIZE];
        cat_buf[0] = 0xAC;
        cat_buf[1..5].copy_from_slice(&radio.tx_id.to_le_bytes());
        cat_buf[5..9].copy_from_slice(&radio.rx_id.to_le_bytes());
        cat_buf[9] = 0x41;
        cat_buf[10] = 0x01;
        cat_buf[11] = 4;
        let packed_ground: u32 = (625u32 << 19) | 101_325u32;
        cat_buf[12..16].copy_from_slice(&packed_ground.to_le_bytes());
        radio.process_rx_packet(&cat_buf);
        assert_eq!(radio.telemetry.alt_m, 0);
        assert_eq!(radio.telemetry.temp_c_x10, 225);

        // Climb to ~100 m ISA pressure (100129 Pa)
        let packed_climb: u32 = (625u32 << 19) | 100_129u32;
        cat_buf[12..16].copy_from_slice(&packed_climb.to_le_bytes());
        radio.process_rx_packet(&cat_buf);
        assert!(
            (99..=101).contains(&radio.telemetry.alt_m),
            "expected ~100m relative alt, got {}",
            radio.telemetry.alt_m
        );
    }

    #[test]
    fn test_afhds2a_ia10b_lqi_does_not_oscillate_between_frames() {
        let mut radio = Afhds2a::new(0x1234_5678);
        radio.rx_id = 0x9ABC_DEF0;

        // Frame 1: contains 0xFE RX_ERR_RATE = 4 -> LQI = 96%
        crate::time::set_millis(5000);
        let mut rx1 = [0xFFu8; RX_PACKET_SIZE];
        rx1[0] = 0xAA;
        rx1[1..5].copy_from_slice(&radio.tx_id.to_le_bytes());
        rx1[5..9].copy_from_slice(&radio.rx_id.to_le_bytes());
        rx1[9] = 0xFE;
        rx1[10] = 0x00;
        rx1[11] = 4;
        rx1[12] = 0;
        radio.process_rx_packet(&rx1);
        assert_eq!(radio.telemetry.rssi, 96);

        // Frame 2 (50 ms later): i-BUS sensor frame WITHOUT 0xFE (like iA10B cycling pages)
        crate::time::set_millis(5050);
        let mut rx2 = [0xFFu8; RX_PACKET_SIZE];
        rx2[0] = 0xAA;
        rx2[1..5].copy_from_slice(&radio.tx_id.to_le_bytes());
        rx2[5..9].copy_from_slice(&radio.rx_id.to_le_bytes());
        rx2[9] = 0x00;
        rx2[10] = 0x00;
        rx2[11..13].copy_from_slice(&505u16.to_le_bytes());
        radio.process_rx_packet(&rx2);
        // Must hold stable LQI 96 instead of bouncing to raw A7105 RSSI
        assert_eq!(radio.telemetry.rssi, 96);
        assert_eq!(radio.telemetry.rx_voltage_mv, 5050);
    }

    #[test]
    fn test_afhds2a_one_way_bind_and_wildcard_rx_id() {
        let mut radio = Afhds2a::new(0x1234_5678);
        radio.set_one_way(true);
        assert_eq!(radio.rx_id, 0xFFFF_FFFF);

        radio.set_bind_mode(true);
        assert_eq!(radio.mode, RadioMode::Binding);
        for _ in 0..Afhds2a::ONE_WAY_BIND_PACKETS {
            radio.on_timer_tick();
            radio.on_gio2_event();
        }
        assert_eq!(radio.mode, RadioMode::Normal);
        assert_eq!(radio.rx_id, 0xFFFF_FFFF);
        assert!(radio.bind_done);

        // Stick packets must carry wildcard rx_id = 0xFFFF_FFFF
        let mut pkt = [0u8; TX_PACKET_SIZE];
        radio.build_stick_packet(&mut pkt);
        assert_eq!(pkt[0], PACKET_STICKS);
        assert_eq!(&pkt[5..9], &[0xFF, 0xFF, 0xFF, 0xFF]);
    }

    #[test]
    fn test_afhds2a_configurable_failsafe_per_channel() {
        use crate::storage::{
            FAILSAFE_CH_HOLD, FAILSAFE_MODE_CUSTOM, FAILSAFE_MODE_HOLD, NUM_FAILSAFE_CHANNELS,
        };

        let mut radio = Afhds2a::new(0x1122_3344);
        let mut packet = [0u8; TX_PACKET_SIZE];
        let mut chs = [FAILSAFE_CH_HOLD; NUM_FAILSAFE_CHANNELS];

        // 1. Hold mode (mode=0): all 14 channels = 0xFFFF
        radio.set_failsafe_config(FAILSAFE_MODE_HOLD, &chs);
        assert_eq!(radio.next_packet_type, PacketType::Failsafe);
        radio.build_failsafe_packet(&mut packet);
        for ch in 0..14 {
            let val = u16::from_le_bytes([packet[9 + ch * 2], packet[10 + ch * 2]]);
            assert_eq!(val, 0xFFFF, "Hold mode must set CH{} to 0xFFFF", ch + 1);
        }

        // 2. Per-channel Custom mode: CH3 = 860 us (INAV invalid pulse trigger),
        //    CH4 = 1500 us neutral, CH6 = 2000 us AUX failsafe switch, CH1 = Hold
        chs[2] = 860;
        chs[3] = CHANNEL_CENTER_US;
        chs[5] = 2000;
        radio.next_packet_type = PacketType::Sticks;
        radio.set_failsafe_config(FAILSAFE_MODE_CUSTOM, &chs);
        assert_eq!(radio.next_packet_type, PacketType::Failsafe);
        radio.build_failsafe_packet(&mut packet);
        assert_eq!(u16::from_le_bytes([packet[9], packet[10]]), 0xFFFF);
        assert_eq!(u16::from_le_bytes([packet[9 + 4], packet[10 + 4]]), 860);
        assert_eq!(
            u16::from_le_bytes([packet[9 + 6], packet[10 + 6]]),
            CHANNEL_CENTER_US
        );
        assert_eq!(u16::from_le_bytes([packet[9 + 10], packet[10 + 10]]), 2000);
        assert_eq!(u16::from_le_bytes([packet[9 + 26], packet[10 + 26]]), 0xFFFF);
    }

    #[test]
    fn test_afhds2a_ibus_current_capacity_and_gps_sensors() {
        crate::time::set_millis(12_000);
        let mut radio = Afhds2a::new(0x1234_5678);
        radio.rx_id = 0x9ABC_DEF0;

        let mut rx_buf = [0xFFu8; RX_PACKET_SIZE];
        rx_buf[0] = 0xAA;
        rx_buf[1..5].copy_from_slice(&radio.tx_id.to_le_bytes());
        rx_buf[5..9].copy_from_slice(&radio.rx_id.to_le_bytes());

        // 0x05 Current at byte 9: 1234 (12.34 A -> 12340 mA)
        rx_buf[9] = 0x05;
        rx_buf[10] = 0x01;
        rx_buf[11..13].copy_from_slice(&1234u16.to_le_bytes());

        // 0x06 Capacity at byte 13: 850 mAh
        rx_buf[13] = 0x06;
        rx_buf[14] = 0x01;
        rx_buf[15..17].copy_from_slice(&850u16.to_le_bytes());

        // 0x0B GPS Status at byte 17: fix=3 (lo), sats=11 (hi) -> 0x0B03
        rx_buf[17] = 0x0B;
        rx_buf[18] = 0x01;
        rx_buf[19..21].copy_from_slice(&0x0B03u16.to_le_bytes());

        // 0x13 Ground speed at byte 21: 1000 cm/s (10 m/s = 36.0 km/h -> 360 in 0.1 km/h)
        rx_buf[21] = 0x13;
        rx_buf[22] = 0x01;
        rx_buf[23..25].copy_from_slice(&1000u16.to_le_bytes());

        radio.process_rx_packet(&rx_buf);
        assert_eq!(radio.telemetry.current_ma, 12340);
        assert_eq!(radio.telemetry.capacity_mah, 850);
        assert_eq!(radio.telemetry.gps_satellites, 11);
        assert_eq!(radio.telemetry.gps_speed_kmh_x10, 360);
    }
}
