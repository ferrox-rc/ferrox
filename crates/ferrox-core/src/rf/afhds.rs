//! FlySky AFHDS v1 (1st Generation Legacy 1-Way) RF Protocol on internal A7105.
//!
//! Supports legacy FlySky 1-way receivers (`FS-R6B`, `FS-R9B`, `FS-GR3E`, `FS-GR3C`,
//! `HK-TR6A V2`) using the standard 21-byte unwhitened A7105 packet format verified
//! against DeviationTX (`flysky_a7105.c`):
//! - Sync ID: `0x5475_C52A`
//! - Frame period: `1510 us` (`~662 Hz` across 16 hop channels)
//! - Bind: `0xAA` packets on RF channel `0x01` at `BIND_POWER` for `2500` frames (~3.77 s)
//! - Data: `0x55` + 4-byte LE TX ID + 8 channels (16-bit LE microseconds `988..=2012`)

#![allow(dead_code)]

use super::{a7105, spi};
use crate::mixer::{CHANNEL_CENTER_US, CHANNEL_MAX_US, CHANNEL_MIN_US};

pub const PACKET_SIZE: usize = 21;
pub const NUM_CHANNELS: usize = 8;
pub const NUM_FREQ: usize = 16;
pub const PACKET_PERIOD_US: u16 = 1510;
pub const BIND_CHANNEL: u8 = 0x01;
pub const BIND_PACKETS: u16 = 2500;

const PACKET_BIND: u8 = 0xAA;
const PACKET_DATA: u8 = 0x55;

/// Standard FlySky AFHDS v1 16-channel frequency hop base nibble table.
const TX_CHANNELS: [[u8; 4]; 8] = [
    [0x12, 0x34, 0x56, 0x78],
    [0x18, 0x27, 0x36, 0x45],
    [0x41, 0x82, 0x36, 0x57],
    [0x84, 0x13, 0x65, 0x72],
    [0x87, 0x64, 0x15, 0x32],
    [0x76, 0x84, 0x13, 0x52],
    [0x71, 0x62, 0x84, 0x35],
    [0x71, 0x86, 0x43, 0x52],
];

/// Normalize TX ID for AFHDS v1 so the channel offset `(id & 0xFF) / 16` never exceeds 9,
/// keeping all hop channels inside the legal 2.4 GHz band for legacy FlySky receivers.
#[inline]
pub const fn normalize_tx_id(raw_id: u32) -> u32 {
    if (raw_id & 0xF0) > 0x90 {
        raw_id.wrapping_sub(0x70)
    } else {
        raw_id
    }
}

/// Derive the deterministic 16-channel AFHDS v1 hopping sequence from a normalized TX ID.
pub fn compute_hop_table(tx_id: u32) -> [u8; NUM_FREQ] {
    let mut table = [0u8; NUM_FREQ];
    let chanrow = (tx_id % 16) as usize;
    let chanoffset = ((tx_id & 0xFF) / 16) as u8;

    let mut i = 0usize;
    while i < NUM_FREQ {
        let mut temp = TX_CHANNELS[chanrow >> 1][i >> 2];
        if (i & 0x02) != 0 {
            temp &= 0x0F;
        } else {
            temp >>= 4;
        }
        temp = temp.wrapping_mul(0x0A);
        if (i & 0x01) != 0 {
            temp = temp.wrapping_add(0x50);
        }
        let dst = if (chanrow & 1) != 0 { 15 - i } else { i };
        table[dst] = temp.wrapping_sub(chanoffset);
        i += 1;
    }
    table
}

/// State machine for legacy FlySky AFHDS v1 1-way transmission.
pub struct Afhds {
    pub tx_id: u32,
    pub hop_table: [u8; NUM_FREQ],
    hop_idx: usize,
    bind_countdown: u16,
    rf_power: u8,
    channels: [u16; NUM_CHANNELS],
    pub packets_sent: u32,
}

impl Afhds {
    pub fn new(raw_tx_id: u32) -> Self {
        let tx_id = normalize_tx_id(raw_tx_id);
        let hop_table = compute_hop_table(tx_id);
        Self {
            tx_id,
            hop_table,
            hop_idx: 0,
            bind_countdown: 0,
            rf_power: a7105::HIGH_POWER,
            channels: [CHANNEL_CENTER_US; NUM_CHANNELS],
            packets_sent: 0,
        }
    }

    pub fn set_rf_power(&mut self, power_idx: u8) {
        self.rf_power = a7105::power_from_index(power_idx);
    }

    pub fn set_bind_mode(&mut self, enable: bool) {
        self.bind_countdown = if enable { BIND_PACKETS } else { 0 };
        self.hop_idx = 0;
    }

    #[inline]
    pub fn is_binding(&self) -> bool {
        self.bind_countdown > 0
    }

    #[inline]
    pub fn set_channels(&mut self, chs: &[u16]) {
        let n = chs.len().min(NUM_CHANNELS);
        self.channels[..n].copy_from_slice(&chs[..n]);
    }

    /// Build a 21-byte AFHDS v1 control (`0x55`) or bind (`0xAA`) packet.
    pub fn build_packet(&self, is_bind: bool) -> [u8; PACKET_SIZE] {
        let mut pkt = [0u8; PACKET_SIZE];
        pkt[0] = if is_bind { PACKET_BIND } else { PACKET_DATA };
        pkt[1..5].copy_from_slice(&self.tx_id.to_le_bytes());

        for (i, &ch) in self.channels.iter().enumerate() {
            let val = ch.clamp(CHANNEL_MIN_US, CHANNEL_MAX_US);
            let bytes = val.to_le_bytes();
            pkt[5 + i * 2] = bytes[0];
            pkt[6 + i * 2] = bytes[1];
        }
        pkt
    }

    /// Transmit one AFHDS v1 packet on TIM16 tick (`1510 us`).
    #[inline(never)]
    pub fn on_timer_tick(&mut self) {
        spi::disable_gio2_irq();
        if self.bind_countdown > 0 {
            let pkt = self.build_packet(true);
            a7105::set_power(a7105::BIND_POWER);
            a7105::write_fifo(&pkt, BIND_CHANNEL);
            self.bind_countdown -= 1;
        } else {
            let pkt = self.build_packet(false);
            let rf_ch = self.hop_table[self.hop_idx & 0x0F];
            a7105::set_power(self.rf_power);
            a7105::write_fifo(&pkt, rf_ch);
        }
        self.hop_idx = (self.hop_idx + 1) & 0x0F;
        self.packets_sent = self.packets_sent.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_afhds_v1_tx_id_normalization() {
        // Low-byte high nibble <= 9 stays unchanged
        assert_eq!(normalize_tx_id(0x1234_5695), 0x1234_5695);
        // Low-byte high nibble > 9 subtracts 0x70 so chanoffset <= 9
        assert_eq!(normalize_tx_id(0x1234_56A5), 0x1234_5635);
        assert_eq!(normalize_tx_id(0x1234_56F0), 0x1234_5680);
    }

    #[test]
    fn test_afhds_v1_hop_table_even_and_odd_rows() {
        // Even chanrow (0), chanoffset = 0 -> row 0 forward
        let t_even = compute_hop_table(0x1234_5600);
        // i=0: nibble 1 -> 0x0A; i=1: nibble 1 + 0x50 -> 0x5A; i=2: nibble 2 -> 0x14; i=3: nibble 2 + 0x50 -> 0x64
        assert_eq!(t_even[0], 0x0A);
        assert_eq!(t_even[1], 0x5A);
        assert_eq!(t_even[2], 0x14);
        assert_eq!(t_even[3], 0x64);

        // Odd chanrow (1), chanoffset = 0 -> row 0 reversed
        let t_odd = compute_hop_table(0x1234_5601);
        assert_eq!(t_odd[15], t_even[0]);
        assert_eq!(t_odd[14], t_even[1]);
        assert_eq!(t_odd[0], t_even[15]);

        // With chanoffset = 5 (low byte 0x50), every channel shifts down by 5
        let t_off = compute_hop_table(0x1234_5650);
        for i in 0..NUM_FREQ {
            assert_eq!(t_off[i], t_even[i] - 5);
        }
    }

    #[test]
    fn test_afhds_v1_packet_layout_and_bind_countdown() {
        let mut radio = Afhds::new(0x1122_3344);
        radio.set_channels(&[988, 1500, 2012, 1250, 1750, 1000, 2000, 1500]);

        let data_pkt = radio.build_packet(false);
        assert_eq!(data_pkt[0], 0x55);
        assert_eq!(&data_pkt[1..5], &0x1122_3344u32.to_le_bytes());
        assert_eq!(u16::from_le_bytes([data_pkt[5], data_pkt[6]]), 988);
        assert_eq!(u16::from_le_bytes([data_pkt[7], data_pkt[8]]), 1500);
        assert_eq!(u16::from_le_bytes([data_pkt[9], data_pkt[10]]), 2012);
        assert_eq!(u16::from_le_bytes([data_pkt[19], data_pkt[20]]), 1500);

        let bind_pkt = radio.build_packet(true);
        assert_eq!(bind_pkt[0], 0xAA);
        assert_eq!(&bind_pkt[1..5], &0x1122_3344u32.to_le_bytes());

        // Bind countdown ticks down and returns to normal flight automatically
        radio.set_bind_mode(true);
        assert!(radio.is_binding());
        for _ in 0..BIND_PACKETS {
            radio.on_timer_tick();
        }
        assert!(!radio.is_binding());
        assert_eq!(radio.packets_sent, BIND_PACKETS as u32);
    }
}
