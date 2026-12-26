//! Unified FrSky S.Port bidirectional configuration bus (`0x30` read / `0x31` write / `0x32` reply).
//!
//! Abstracts S.Port request/response framing across Multi-Protocol (`rf/mpm.rs` 8-byte trailer + `0x02` RX)
//! and internal ISRM `PXX2` (ready for `0xFE` hookup on merge), so `FrskyGyroTool` is written once.

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SportConfigFrame {
    pub phys_id: u8,
    pub prim: u8,
    pub app_id: u16,
    pub value: u32,
}

static mut RX_REPLY: Option<SportConfigFrame> = None;

#[cfg(test)]
static mut MOCK_TX_FRAMES: [SportConfigFrame; 16] = [SportConfigFrame {
    phys_id: 0,
    prim: 0,
    app_id: 0,
    value: 0,
}; 16];
#[cfg(test)]
static mut MOCK_TX_LEN: usize = 0;

/// Record an inbound `prim == 0x32` S.Port configuration response from MPM or PXX2.
pub fn record_rx_reply(phys_id: u8, prim: u8, app_id: u16, value: u32) {
    unsafe {
        RX_REPLY = Some(SportConfigFrame {
            phys_id,
            prim,
            app_id,
            value,
        });
    }
}

/// Clear any stale pending S.Port reply.
pub fn clear() {
    unsafe {
        RX_REPLY = None;
        #[cfg(test)]
        {
            MOCK_TX_LEN = 0;
        }
    }
}

/// Pop the latest S.Port `0x32` reply if one has arrived.
pub fn pop_reply() -> Option<SportConfigFrame> {
    unsafe { RX_REPLY.take() }
}

/// Push an 8-byte S.Port configuration request (`0x30` read or `0x31` write) over the active RF link.
pub fn push_frame(phys_id: u8, prim: u8, app_id: u16, value: u32) -> bool {
    #[cfg(test)]
    unsafe {
        if MOCK_TX_LEN < MOCK_TX_FRAMES.len() {
            MOCK_TX_FRAMES[MOCK_TX_LEN] = SportConfigFrame {
                phys_id,
                prim,
                app_id,
                value,
            };
            MOCK_TX_LEN += 1;
        }
    }

    let app_b = app_id.to_le_bytes();
    let val_b = value.to_le_bytes();
    let raw = [
        phys_id, prim, app_b[0], app_b[1], val_b[0], val_b[1], val_b[2], val_b[3],
    ];
    crate::rf::mpm::queue_ext_oneshot(&raw)
}

#[cfg(test)]
pub fn take_mock_tx() -> ([SportConfigFrame; 16], usize) {
    unsafe {
        let len = MOCK_TX_LEN;
        MOCK_TX_LEN = 0;
        (MOCK_TX_FRAMES, len)
    }
}
