//! Dedicated blind-tappable Touch Trim screen for touchscreen transmitters (i6S / Evolution).
//!
//! Layout below the 12 px status bar (`y = 12..63`, 3x2 full-screen grid):
//! - Upper-Left  (`x < 43`,  `12..=37`): Aileron Left  (`AIL -`)
//! - Center-Top  (`43..85`,  `12..=37`): Elevator Up   (`ELE +`)
//! - Upper-Right (`x >= 85`, `12..=37`): Aileron Right (`AIL +`)
//! - Lower-Left  (`x < 43`,  `38..=63`): Rudder Left   (`RUD -`)
//! - Center-Bot  (`43..85`,  `38..=63`): Elevator Down (`ELE -`)
//! - Lower-Right (`x >= 85`, `38..=63`): Rudder Right  (`RUD +`)
//!
//! Tapping the top status bar (`y < 12`) exits the Touch Trim screen back to P1.

use crate::display::St7567;
use crate::trim::TrimController;
use crate::ui::format::{self, SignMode};

/// Pixel column boundaries for the 3-column Touch Trim grid.
pub const COL1_X: u8 = 43;
pub const COL2_X: u8 = 85;
/// Pixel row boundaries for the 2-row Touch Trim grid (below 12 px status bar).
pub const GRID_TOP_Y: u8 = 12;
pub const ROW1_Y: u8 = 38;

const TILES: [(&str, i32, i32, u32, u32, usize); 6] = [
    ("< AIL", 0, 12, 43, 26, 0),
    ("^ ELE", 43, 12, 42, 26, 1),
    ("AIL >", 85, 12, 43, 26, 0),
    ("< RUD", 0, 38, 43, 26, 2),
    ("v ELE", 43, 38, 42, 26, 1),
    ("RUD >", 85, 38, 43, 26, 2),
];

/// Render the full-screen 3x2 blind-tappable Touch Trim page.
pub fn render(lcd: &mut St7567, trims: &TrimController) {
    let vals = [trims.values.roll, trims.values.pitch, trims.values.yaw];
    let active_pt = crate::touch::nav::active_touch_point();

    for &(label, x, y, w, h, axis_idx) in &TILES {
        let pressed = if let Some((px, py)) = active_pt {
            let px = px as i32;
            let py = py as i32;
            px >= x && px < x + w as i32 && py >= y && py < y + h as i32
        } else {
            false
        };

        lcd.fill_rect(x, y, w, h, pressed);
        lcd.draw_rect(x, y, w, h, true);

        let lbl_x = x + (w as i32 - label.len() as i32 * 4) / 2;
        lcd.draw_str_4x6(lbl_x, y + 5, label, pressed);

        let mut val_buf = [0u8; 6];
        let val_str = format::format_fixed(
            vals[axis_idx] as i32,
            0,
            0,
            false,
            SignMode::Force,
            "",
            &mut val_buf,
        );
        let val_x = x + (w as i32 - val_str.len() as i32 * 4) / 2;
        lcd.draw_str_4x6(val_x, y + 15, val_str, pressed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_touch_trim_page_renders_without_panic() {
        let mut lcd = St7567::new();
        let mut trims = TrimController::new();
        trims.values.roll = -7;
        trims.values.pitch = 12;
        trims.values.yaw = 0;

        render(&mut lcd, &trims);

        // Verify grid border pixels were drawn in framebuffer (page = y / 8, bit = y % 8)
        assert_ne!(lcd.framebuffer()[128] & (1 << 4), 0); // (0, 12)
        assert_ne!(lcd.framebuffer()[128 + 43] & (1 << 4), 0); // (43, 12)
        assert_ne!(lcd.framebuffer()[4 * 128 + 85] & (1 << 6), 0); // (85, 38)
    }
}
