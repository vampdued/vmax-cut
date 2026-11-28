//! VMAX Brand Kit v1.2 dark design tokens, geometry constants, and WCAG 2.1 contrast helpers.

use egui::Color32;

// ---------------------------------------------------------------------------
// 4-Tier Dark Surface Hierarchy & Borders
// ---------------------------------------------------------------------------
pub const BG_CANVAS: Color32 = Color32::from_rgb(0x00, 0x00, 0x00); // Pure Black — viewport & timeline gutter
pub const BG_PANEL: Color32 = Color32::from_rgb(0x17, 0x18, 0x1B); // Official VMAX Graphite — primary panels & dialogs
pub const BG_ELEVATED: Color32 = Color32::from_rgb(0x1E, 0x20, 0x26); // Elevated cards, context strip, modal containers
pub const BG_CONTROL: Color32 = Color32::from_rgb(0x26, 0x29, 0x30); // Interactive controls idle
pub const BG_CONTROL_HOVER: Color32 = Color32::from_rgb(0x30, 0x34, 0x3E);
pub const BG_CONTROL_ACTIVE: Color32 = Color32::from_rgb(0x3B, 0x40, 0x4D);
pub const BG_RECESSED: Color32 = Color32::from_rgb(0x0E, 0x10, 0x14); // Search bar, tab strip
pub const BG_ROW_ALT: Color32 = Color32::from_rgb(0x18, 0x1A, 0x20); // Alternating segment strip
pub const BG_TIMELINE_OV: Color32 = Color32::from_rgb(0x0A, 0x0B, 0x0F); // Overview Ribbon
pub const BG_TIMELINE_RULER: Color32 = Color32::from_rgb(0x13, 0x15, 0x1A); // Detail ruler
pub const BG_TIMELINE_LANE: Color32 = Color32::from_rgb(0x0D, 0x0E, 0x12); // Detail segment lane
pub const BG_ERROR_BANNER: Color32 = Color32::from_rgb(0x6E, 0x1A, 0x1A); // Engine error strip
pub const CHAPTER_AMBER: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B); // Chapter marker ticks

pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x2A, 0x2E, 0x38);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(0x62, 0x6B, 0x80);
pub const FOCUS_RING: Color32 = Color32::from_rgb(0x8F, 0xA8, 0xFF);

// ---------------------------------------------------------------------------
// Typography Colors (all WCAG >= 4.5:1 on target surfaces)
// ---------------------------------------------------------------------------
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0xC3, 0xC9, 0xD1);
pub const TEXT_MUTED_ON_ACCENT: Color32 = Color32::from_rgb(0xF5, 0xF7, 0xFF);
pub const TEXT_DISABLED: Color32 = Color32::from_rgb(0x8C, 0x94, 0xA3);

// ---------------------------------------------------------------------------
// Semantic, Brand & Timeline Indicators
// ---------------------------------------------------------------------------
pub const ACCENT: Color32 = Color32::from_rgb(0x2F, 0x5B, 0xFF); // Max Blue
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0x44, 0x6D, 0xFF);
#[allow(dead_code)]
pub const ACCENT_PRESSED: Color32 = Color32::from_rgb(0x1E, 0x46, 0xDB);
pub fn accent_soft() -> Color32 {
    Color32::from_rgba_unmultiplied(47, 91, 255, 36)
}

pub const PLAYHEAD: Color32 = Color32::from_rgb(0xFF, 0x45, 0x3A);
pub const KEYFRAME: Color32 = Color32::from_rgb(0x8F, 0xA8, 0xFF);
pub const WAVEFORM_IDLE: Color32 = Color32::from_rgb(0x4A, 0x52, 0x63);
pub const WAVEFORM_ACTIVE: Color32 = Color32::from_rgb(0x8F, 0xA8, 0xFF);

pub const CUT_DANGER: Color32 = Color32::from_rgb(0xFF, 0x45, 0x3A);
/// Darker WCAG AA danger fill (5.84:1 with white text) for filled Cut Mode button.
pub const CUT_DANGER_FILL: Color32 = Color32::from_rgb(0xC8, 0x1E, 0x1E);
pub fn cut_danger_soft() -> Color32 {
    Color32::from_rgba_unmultiplied(255, 69, 58, 34)
}

pub const STATUS_TEAL_BG: Color32 = Color32::from_rgb(0x16, 0x24, 0x28);
pub const STATUS_TEAL_BORDER: Color32 = Color32::from_rgb(0x2A, 0x4A, 0x50);
pub const STATUS_TEAL_TEXT: Color32 = Color32::from_rgb(0x7D, 0xD3, 0xC0);

pub const INFO_BANNER_BG: Color32 = Color32::from_rgb(0x18, 0x20, 0x33);
pub const INFO_BANNER_BORDER: Color32 = Color32::from_rgb(0x33, 0x47, 0x73);
pub const INFO_BANNER_TEXT: Color32 = Color32::from_rgb(0xD8, 0xE2, 0xFF);

pub const WARNING_AMBER: Color32 = Color32::from_rgb(0xF5, 0xB0, 0x41);
pub const TRIM_AMBER: Color32 = Color32::from_rgb(0xFB, 0xBF, 0x24);
pub const TRIM_HUD_BG: Color32 = Color32::from_rgb(0x0F, 0x17, 0x2A);
pub const ERROR_TEXT_SOFT: Color32 = Color32::from_rgb(0xFF, 0x6B, 0x6B);
pub const DANGER_TEXT_SOFT: Color32 = Color32::from_rgb(0xFF, 0x8A, 0x80);
pub const SHORTCUT_KEY_BLUE: Color32 = Color32::from_rgb(0x7A, 0xA2, 0xFF);

// ---------------------------------------------------------------------------
// Unified Geometry & Fixed Layout Widths (Zero-Shift)
// ---------------------------------------------------------------------------
pub const RADIUS_SM: u8 = 4;
pub const RADIUS_MD: u8 = 6;
pub const RADIUS_LG: u8 = 10;

pub const BTN_H_SM: f32 = 24.0;
pub const BTN_H_MD: f32 = 26.0;
pub const BTN_H_LG: f32 = 28.0;

pub const TIMECODE_BOX_W: f32 = 100.0;
pub const DURATION_TEXT_W: f32 = 108.0;
pub const FRAME_BADGE_W: f32 = 82.0;
pub const MODE_TOGGLE_W: f32 = 98.0;
pub const SCROLL_MODE_W: f32 = 82.0;
pub const TRACK_COMBO_W: f32 = 82.0;
pub const SPEED_COMBO_W: f32 = 58.0;

/// Parse `#RRGGBB` into `Color32`, falling back to Max Blue.
pub fn parse_hex_color(hex: &str) -> Color32 {
    let h = hex.trim().trim_start_matches('#');
    if h.len() == 6
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&h[0..2], 16),
            u8::from_str_radix(&h[2..4], 16),
            u8::from_str_radix(&h[4..6], 16),
        )
    {
        return Color32::from_rgb(r, g, b);
    }
    ACCENT
}

fn channel_to_linear(c: u8) -> f64 {
    let s = f64::from(c) / 255.0;
    if s <= 0.03928 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

pub fn relative_luminance(c: Color32) -> f64 {
    0.2126 * channel_to_linear(c.r())
        + 0.7152 * channel_to_linear(c.g())
        + 0.0722 * channel_to_linear(c.b())
}

pub fn contrast_ratio(fg: Color32, bg: Color32) -> f64 {
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (lighter, darker) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (lighter + 0.05) / (darker + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wcag_aa_and_aaa_contrast() {
        assert!(contrast_ratio(TEXT_PRIMARY, BG_PANEL) >= 7.0);
        assert!(contrast_ratio(TEXT_PRIMARY, BG_ELEVATED) >= 7.0);
        assert!(contrast_ratio(TEXT_SECONDARY, BG_PANEL) >= 6.5);
        assert!(contrast_ratio(TEXT_SECONDARY, BG_CANVAS) >= 7.0);
        assert!(contrast_ratio(FOCUS_RING, BG_PANEL) >= 7.0);
        assert!(contrast_ratio(TEXT_PRIMARY, ACCENT) >= 4.5);
        assert!(contrast_ratio(TEXT_MUTED_ON_ACCENT, ACCENT) >= 4.5);
        assert!(contrast_ratio(TEXT_DISABLED, BG_PANEL) >= 4.5);
        assert!(contrast_ratio(TEXT_PRIMARY, CUT_DANGER_FILL) >= 4.5);
        assert!(contrast_ratio(BORDER_STRONG, BG_PANEL) >= 3.0);
        assert!(contrast_ratio(BORDER_STRONG, BG_RECESSED) >= 3.0);
        assert!(contrast_ratio(BORDER_STRONG, BG_ELEVATED) >= 3.0);
        assert!(contrast_ratio(TEXT_DISABLED, BG_RECESSED) >= 4.5);
        assert!(contrast_ratio(TEXT_PRIMARY, BG_RECESSED) >= 7.0);
        assert!(contrast_ratio(TEXT_SECONDARY, BG_CONTROL) >= 4.5);
    }
}
