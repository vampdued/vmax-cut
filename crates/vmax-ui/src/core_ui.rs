//! Centralized VMAX Brand Kit v1.2 dark design system, bundled typography,
//! isolated Phosphor Icons (`FontFamily::Name("phosphor")`), WCAG 2.1 contrast helpers,
//! and unified spacing, sizing, and component primitives.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use egui::{
    Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect,
    Response, Sense, Stroke, TextStyle, Ui, Vec2, Visuals,
};
use egui_phosphor::regular as ph;

// ---------------------------------------------------------------------------
// 4-Tier Dark Surface Hierarchy & Borders
// ---------------------------------------------------------------------------
pub const BG_CANVAS: Color32 = Color32::from_rgb(0x00, 0x00, 0x00); // Pure Black — viewport & timeline gutter
pub const BG_PANEL: Color32 = Color32::from_rgb(0x17, 0x18, 0x1B); // Official VMAX Graphite — primary panels & dialogs
pub const BG_ELEVATED: Color32 = Color32::from_rgb(0x1E, 0x20, 0x26); // Elevated cards, context strip, modal containers
pub const BG_CONTROL: Color32 = Color32::from_rgb(0x25, 0x28, 0x30); // Interactive controls idle
pub const BG_CONTROL_HOVER: Color32 = Color32::from_rgb(0x2F, 0x33, 0x3E);
pub const BG_CONTROL_ACTIVE: Color32 = Color32::from_rgb(0x39, 0x3E, 0x4B);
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

static PHOSPHOR_FAMILY: LazyLock<FontFamily> =
    LazyLock::new(|| FontFamily::Name(Arc::from("phosphor")));

/// Dedicated font family for Phosphor Icons so Inter / system fonts never hijack PUA codepoints.
pub fn phosphor_font(size: f32) -> FontId {
    FontId::new(size, PHOSPHOR_FAMILY.clone())
}

/// Build VMAX font definitions with Inter + Roboto Mono and an isolated `phosphor` icon family.
pub fn build_font_definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "vmax_sans".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Inter-Regular.otf"
        ))),
    );
    fonts.font_data.insert(
        "vmax_mono".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/RobotoMono-Regular.ttf"
        ))),
    );
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "vmax_sans".to_owned());
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .insert(0, "vmax_mono".to_owned());

    // Extract ONLY the Phosphor font data into its own dedicated FontFamily::Name("phosphor").
    // Seed Proportional with one placeholder entry because egui-phosphor 0.9 calls `.insert(1, ...)`.
    let mut ph_only = FontDefinitions::empty();
    ph_only
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .push(String::new());
    egui_phosphor::add_to_fonts(&mut ph_only, egui_phosphor::Variant::Regular);
    let ph_keys: Vec<String> = ph_only.font_data.keys().cloned().collect();
    for (k, v) in ph_only.font_data {
        fonts.font_data.insert(k, v);
    }
    fonts
        .families
        .insert(FontFamily::Name("phosphor".into()), ph_keys);
    fonts
}

/// Apply VMAX Brand Kit v1.2 dark theme, bundled Inter + Roboto Mono fonts, and isolated Phosphor Icons.
pub fn apply_theme(ctx: &egui::Context) {
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.set_fonts(build_font_definitions());

    let mut visuals = Visuals::dark();
    visuals.dark_mode = true;
    visuals.panel_fill = BG_PANEL;
    visuals.window_fill = BG_PANEL;
    visuals.faint_bg_color = BG_ELEVATED;
    visuals.extreme_bg_color = BG_CANVAS;
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = Stroke::new(1.5_f32, FOCUS_RING);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_LG);
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.menu_corner_radius = CornerRadius::same(RADIUS_MD);

    visuals.widgets.noninteractive.bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.weak_bg_fill = BG_ELEVATED;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_SECONDARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(RADIUS_MD);

    visuals.widgets.inactive.bg_fill = BG_CONTROL;
    visuals.widgets.inactive.weak_bg_fill = BG_CONTROL;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS_MD);

    visuals.widgets.hovered.bg_fill = BG_CONTROL_HOVER;
    visuals.widgets.hovered.weak_bg_fill = BG_CONTROL_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS_MD);

    visuals.widgets.active.bg_fill = BG_CONTROL_ACTIVE;
    visuals.widgets.active.weak_bg_fill = BG_CONTROL_ACTIVE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, FOCUS_RING);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS_MD);

    visuals.widgets.open.bg_fill = BG_CONTROL_HOVER;
    visuals.widgets.open.weak_bg_fill = BG_CONTROL_HOVER;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, FOCUS_RING);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.open.corner_radius = CornerRadius::same(RADIUS_MD);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(6.0, 6.0);
    style.spacing.button_padding = Vec2::new(10.0, 4.0);
    style.spacing.window_margin = egui::Margin::same(14);
    style.spacing.menu_margin = egui::Margin::same(6);
    style.spacing.menu_spacing = 4.0;
    style.spacing.interact_size.y = BTN_H_MD;
    style.spacing.scroll = egui::style::ScrollStyle::floating();
    style.spacing.scroll.bar_width = 6.0;
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::proportional(16.0));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(13.0));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(12.5));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(11.5));
    style
        .text_styles
        .insert(TextStyle::Monospace, FontId::monospace(12.5));
    ctx.set_style(style);
}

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

/// Middle-truncate long filenames so both title prefix and segment/extension suffix stay readable.
pub fn truncate_middle(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars || max_chars < 7 {
        return text.to_string();
    }
    let keep = max_chars - 3;
    let head = (keep * 3) / 5;
    let tail = keep - head;
    let prefix: String = chars[..head].iter().collect();
    let suffix: String = chars[chars.len() - tail..].iter().collect();
    format!("{prefix}...{suffix}")
}

/// Styled primary Max Blue CTA button.
pub fn primary_button(ui: &mut Ui, label: &str) -> Response {
    let btn = egui::Button::new(egui::RichText::new(label).color(TEXT_PRIMARY).strong())
        .fill(ACCENT)
        .stroke(Stroke::new(1.0_f32, ACCENT_HOVER))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .min_size(Vec2::new(64.0, BTN_H_LG));
    ui.add(btn)
}

/// Styled secondary tonal button with consistent subtle border and height.
pub fn tonal_button(ui: &mut Ui, label: &str, height: f32) -> Response {
    tonal_button_enabled(ui, label, height, true)
}

/// Styled secondary tonal button with explicit enabled state (avoids double-dimming disabled text).
pub fn tonal_button_enabled(ui: &mut Ui, label: &str, height: f32, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let btn = egui::Button::new(egui::RichText::new(label).small().color(if enabled {
        TEXT_PRIMARY
    } else {
        TEXT_DISABLED
    }))
    .fill(if enabled { BG_CONTROL } else { BG_ELEVATED })
    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
    .corner_radius(CornerRadius::same(RADIUS_MD))
    .min_size(Vec2::new((height * 1.45).round(), height))
    .sense(sense);
    let resp = ui.add(btn);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    resp
}

/// Fixed-width secondary tonal button for symmetrical sibling pairs (e.g. Check all / Uncheck all).
pub fn tonal_button_fixed(
    ui: &mut Ui,
    label: &str,
    width: f32,
    height: f32,
    enabled: bool,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let btn = egui::Button::new(egui::RichText::new(label).small().color(if enabled {
        TEXT_PRIMARY
    } else {
        TEXT_DISABLED
    }))
    .fill(if enabled { BG_CONTROL } else { BG_ELEVATED })
    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
    .corner_radius(CornerRadius::same(RADIUS_MD))
    .min_size(Vec2::new(width.max((height * 1.45).round()), height))
    .sense(sense);
    let resp = ui.add(btn);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    resp
}

/// Styled danger tonal button (e.g. Discard & close).
pub fn danger_tonal_button(ui: &mut Ui, label: &str, height: f32) -> Response {
    let btn = egui::Button::new(egui::RichText::new(label).small().color(TEXT_PRIMARY))
        .fill(cut_danger_soft())
        .stroke(Stroke::new(1.0_f32, CUT_DANGER))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .min_size(Vec2::new((height * 1.45).round(), height));
    ui.add(btn)
}

/// Styled segmented tab / scope pill button.
pub fn segmented_pill_button(ui: &mut Ui, label: &str, active: bool, height: f32) -> Response {
    let btn = egui::Button::new(egui::RichText::new(label).small().color(if active {
        TEXT_PRIMARY
    } else {
        TEXT_SECONDARY
    }))
    .fill(if active { ACCENT } else { BG_CONTROL })
    .stroke(Stroke::new(
        1.0_f32,
        if active { ACCENT_HOVER } else { BORDER_SUBTLE },
    ))
    .corner_radius(CornerRadius::same(RADIUS_MD))
    .min_size(Vec2::new((height * 1.45).round(), height));
    ui.add(btn)
}

/// Unified VMAX dropdown menu item: tonal `accent_soft` active row + Phosphor Check icon,
/// replacing raw solid-blue `selectable_value` blocks across all ComboBoxes.
pub fn dropdown_option(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let w = ui.max_rect().width().clamp(72.0, 280.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::click());
    let fill = if selected {
        if resp.hovered() {
            Color32::from_rgba_unmultiplied(47, 91, 255, 56)
        } else {
            accent_soft()
        }
    } else if resp.hovered() {
        BG_CONTROL_HOVER
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), fill);
    }
    if selected {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_SM),
            Stroke::new(1.0_f32, ACCENT),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            Pos2::new(rect.left() + 13.0, rect.center().y),
            Align2::CENTER_CENTER,
            Icon::Check.glyph(),
            phosphor_font(12.5),
            FOCUS_RING,
        );
    }
    let fg = if selected || resp.hovered() {
        TEXT_PRIMARY
    } else {
        TEXT_SECONDARY
    };
    ui.painter().text(
        Pos2::new(rect.left() + 26.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        fg,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() {
        ui.memory_mut(|m| m.close_popup());
        true
    } else {
        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Menu,
    Open,
    Folder,
    Save,
    Undo,
    Redo,
    Sidebar,
    Camera,
    Settings,
    Help,
    Close,
    Check,
    CheckCircle,
    Prohibit,
    Sliders,
    Export,
    PrevCut,
    SkipBack,
    StepBack,
    Play,
    Pause,
    StepFwd,
    SkipFwd,
    NextCut,
    Loop,
    Speaker,
    Mute,
    MarkIn,
    MarkOut,
    Split,
    Merge,
    Trash,
    Snap,
    Pin,
    Jump,
    ZoomOut,
    ZoomIn,
    Search,
    PreviewAll,
    AutoScroll,
    CaretDown,
    CaretRight,
}

impl Icon {
    /// Return the Phosphor Regular UTF-8 glyph for this icon.
    pub const fn glyph(self) -> &'static str {
        match self {
            Icon::Menu => ph::LIST,
            Icon::Open => ph::FOLDER_OPEN,
            Icon::Folder => ph::FOLDER,
            Icon::Save => ph::FLOPPY_DISK,
            Icon::Undo => ph::ARROW_COUNTER_CLOCKWISE,
            Icon::Redo => ph::ARROW_CLOCKWISE,
            Icon::Sidebar => ph::SIDEBAR_SIMPLE,
            Icon::Camera => ph::CAMERA,
            Icon::Settings => ph::GEAR,
            Icon::Help => ph::QUESTION,
            Icon::Close => ph::X,
            Icon::Check => ph::CHECK,
            Icon::CheckCircle => ph::CHECK_CIRCLE,
            Icon::Prohibit => ph::PROHIBIT,
            Icon::Sliders => ph::SLIDERS_HORIZONTAL,
            Icon::Export => ph::EXPORT,
            Icon::PrevCut => ph::SKIP_BACK,
            Icon::SkipBack => ph::REWIND,
            Icon::StepBack => ph::CARET_LEFT,
            Icon::Play => ph::PLAY,
            Icon::Pause => ph::PAUSE,
            Icon::StepFwd => ph::CARET_RIGHT,
            Icon::SkipFwd => ph::FAST_FORWARD,
            Icon::NextCut => ph::SKIP_FORWARD,
            Icon::Loop => ph::REPEAT,
            Icon::Speaker => ph::SPEAKER_HIGH,
            Icon::Mute => ph::SPEAKER_SLASH,
            Icon::MarkIn => ph::ARROW_LINE_RIGHT,
            Icon::MarkOut => ph::ARROW_LINE_LEFT,
            Icon::Split => ph::SCISSORS,
            Icon::Merge => ph::GIT_MERGE,
            Icon::Trash => ph::TRASH,
            Icon::Snap => ph::MAGNET,
            Icon::Pin => ph::PUSH_PIN,
            Icon::Jump => ph::ARROW_CIRCLE_RIGHT,
            Icon::ZoomOut => ph::MAGNIFYING_GLASS_MINUS,
            Icon::ZoomIn => ph::MAGNIFYING_GLASS_PLUS,
            Icon::Search => ph::MAGNIFYING_GLASS,
            Icon::PreviewAll => ph::QUEUE,
            Icon::AutoScroll => ph::CROSSHAIR,
            Icon::CaretDown => ph::CARET_DOWN,
            Icon::CaretRight => ph::CARET_RIGHT,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IconTone {
    PrimaryActive,
    Tonal,
    DangerGhost,
}

/// Calm, flat NLE Phosphor icon button (`>= 26x26 px` recommended) with hover fill,
/// optional Max Blue primary active state, and `2 px #8FA8FF` keyboard focus ring.
pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    size: Vec2,
    active: bool,
    enabled: bool,
    tooltip: &str,
) -> Response {
    icon_button_internal(
        ui,
        icon,
        size,
        active,
        IconTone::PrimaryActive,
        enabled,
        tooltip,
    )
}

/// Subtle tonal toggle icon button (for Sidebar / Loop / Mute / Card Play so they never compete with Max Blue CTAs).
pub fn toggle_icon_button(
    ui: &mut Ui,
    icon: Icon,
    size: Vec2,
    active: bool,
    enabled: bool,
    tooltip: &str,
) -> Response {
    icon_button_internal(ui, icon, size, active, IconTone::Tonal, enabled, tooltip)
}

/// Ghost danger icon button (Delete / Remove) that highlights subtly in danger red on hover.
pub fn danger_icon_button(
    ui: &mut Ui,
    icon: Icon,
    size: Vec2,
    enabled: bool,
    tooltip: &str,
) -> Response {
    icon_button_internal(
        ui,
        icon,
        size,
        false,
        IconTone::DangerGhost,
        enabled,
        tooltip,
    )
}

fn icon_button_internal(
    ui: &mut Ui,
    icon: Icon,
    size: Vec2,
    active: bool,
    tone: IconTone,
    enabled: bool,
    tooltip: &str,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let fill = if active && enabled {
        match tone {
            IconTone::PrimaryActive => {
                if resp.hovered() {
                    ACCENT_HOVER
                } else {
                    ACCENT
                }
            }
            IconTone::Tonal => {
                if resp.hovered() {
                    BG_CONTROL_ACTIVE
                } else {
                    BG_CONTROL
                }
            }
            IconTone::DangerGhost => cut_danger_soft(),
        }
    } else if active {
        BG_CONTROL_ACTIVE
    } else if enabled && resp.is_pointer_button_down_on() {
        if tone == IconTone::DangerGhost {
            cut_danger_soft()
        } else {
            BG_CONTROL_ACTIVE
        }
    } else if enabled && resp.hovered() {
        if tone == IconTone::DangerGhost {
            cut_danger_soft()
        } else {
            BG_CONTROL_HOVER
        }
    } else if enabled {
        BG_CONTROL
    } else {
        BG_ELEVATED
    };

    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_MD), fill);

    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_MD),
            Stroke::new(2.0_f32, FOCUS_RING),
            egui::StrokeKind::Inside,
        );
    } else if active && tone == IconTone::Tonal && enabled {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_MD),
            Stroke::new(1.0_f32, BORDER_STRONG),
            egui::StrokeKind::Inside,
        );
    } else if !(active && tone == IconTone::PrimaryActive && enabled) {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_MD),
            Stroke::new(1.0_f32, BORDER_SUBTLE),
            egui::StrokeKind::Inside,
        );
    }

    let fg = if !enabled {
        TEXT_DISABLED
    } else if tone == IconTone::DangerGhost && resp.hovered() {
        CUT_DANGER
    } else if active && tone == IconTone::Tonal {
        FOCUS_RING
    } else if active || resp.hovered() {
        TEXT_PRIMARY
    } else {
        TEXT_SECONDARY
    };
    let glyph_size = (size.y * 0.66).clamp(15.5, 20.0);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon.glyph(),
        phosphor_font(glyph_size),
        fg,
    );

    if !tooltip.is_empty() {
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, tooltip));
        self::tooltip(resp, tooltip, None)
    } else {
        resp
    }
}

/// Crisp flat NLE Phosphor icon + label button with keyboard focus ring.
pub fn icon_label_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    active: bool,
    primary: bool,
    enabled: bool,
) -> Response {
    icon_label_button_h(ui, icon, label, BTN_H_LG, active, primary, enabled)
}

/// Crisp flat NLE Phosphor icon + label button with explicit height.
pub fn icon_label_button_h(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    height: f32,
    active: bool,
    primary: bool,
    enabled: bool,
) -> Response {
    let font = FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, TEXT_PRIMARY);
    let w = 28.0 + galley.size().x + 12.0;
    icon_label_button_sized(
        ui,
        icon,
        label,
        Vec2::new(w, height),
        active,
        primary,
        !primary,
        enabled,
    )
}

/// Fixed-width centered tonal NLE Phosphor icon + label button (zero shift when cycling short labels).
pub fn icon_label_button_fixed(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    width: f32,
    active: bool,
    enabled: bool,
) -> Response {
    icon_label_button_fixed_h(ui, icon, label, width, BTN_H_MD, active, enabled)
}

/// Fixed-width centered tonal NLE Phosphor icon + label button with explicit height (symmetrical pairs like In / Out).
pub fn icon_label_button_fixed_h(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    width: f32,
    height: f32,
    active: bool,
    enabled: bool,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), sense);

    let fill = if active && enabled {
        if resp.hovered() {
            BG_CONTROL_ACTIVE
        } else {
            BG_CONTROL_HOVER
        }
    } else if enabled && resp.is_pointer_button_down_on() {
        BG_CONTROL_ACTIVE
    } else if enabled && resp.hovered() {
        BG_CONTROL_HOVER
    } else if enabled {
        BG_CONTROL
    } else {
        BG_ELEVATED
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_MD), fill);
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_MD),
            Stroke::new(2.0_f32, FOCUS_RING),
            egui::StrokeKind::Inside,
        );
    } else if active && enabled {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_MD),
            Stroke::new(1.0_f32, FOCUS_RING),
            egui::StrokeKind::Inside,
        );
    } else {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_MD),
            Stroke::new(
                1.0_f32,
                if enabled && resp.hovered() {
                    BORDER_STRONG
                } else {
                    BORDER_SUBTLE
                },
            ),
            egui::StrokeKind::Inside,
        );
    }

    let icon_fg = if !enabled {
        TEXT_DISABLED
    } else if active {
        FOCUS_RING
    } else {
        TEXT_PRIMARY
    };
    let text_fg = if !enabled {
        TEXT_DISABLED
    } else {
        TEXT_PRIMARY
    };

    let font = FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, text_fg);
    let icon_w = 15.0_f32;
    let gap = 5.0_f32;
    let total_w = icon_w + gap + galley.size().x;
    let start_x = rect.center().x - total_w * 0.5;

    ui.painter().text(
        Pos2::new(start_x + icon_w * 0.5, rect.center().y),
        Align2::CENTER_CENTER,
        icon.glyph(),
        phosphor_font(15.0),
        icon_fg,
    );
    ui.painter().galley(
        Pos2::new(
            start_x + icon_w + gap,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        text_fg,
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    resp
}

/// Secondary tonal filled icon + label button (e.g. Sidebar Play Segment / Preview All).
pub fn secondary_icon_label_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    width: f32,
    enabled: bool,
) -> Response {
    icon_label_button_sized(
        ui,
        icon,
        label,
        Vec2::new(width, BTN_H_LG),
        false,
        false,
        true,
        enabled,
    )
}

#[allow(clippy::too_many_arguments)]
fn icon_label_button_sized(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    size: Vec2,
    active: bool,
    primary: bool,
    secondary_filled: bool,
    enabled: bool,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);

    let fill = if primary && enabled {
        if resp.hovered() { ACCENT_HOVER } else { ACCENT }
    } else if active || (enabled && resp.is_pointer_button_down_on()) {
        BG_CONTROL_ACTIVE
    } else if enabled && resp.hovered() {
        BG_CONTROL_HOVER
    } else if primary || (secondary_filled && enabled) {
        BG_CONTROL
    } else if secondary_filled {
        BG_ELEVATED
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_MD), fill);
    }

    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_MD),
            Stroke::new(2.0_f32, FOCUS_RING),
            egui::StrokeKind::Inside,
        );
    } else if active && enabled {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_MD),
            Stroke::new(1.0_f32, FOCUS_RING),
            egui::StrokeKind::Inside,
        );
    } else if secondary_filled {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_MD),
            Stroke::new(1.0_f32, BORDER_SUBTLE),
            egui::StrokeKind::Inside,
        );
    }

    let fg = if !enabled {
        TEXT_DISABLED
    } else if primary || active || resp.hovered() || secondary_filled {
        TEXT_PRIMARY
    } else {
        TEXT_SECONDARY
    };

    let glyph_pos = Pos2::new(rect.left() + 14.0, rect.center().y);
    ui.painter().text(
        glyph_pos,
        Align2::CENTER_CENTER,
        icon.glyph(),
        phosphor_font(14.5),
        fg,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 26.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        fg,
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    resp
}

/// Draw a fixed-width pill box with centered tabular monospace text (zero layout shift).
pub fn fixed_mono_badge(
    ui: &mut Ui,
    text: &str,
    width: f32,
    height: f32,
    fill: Color32,
    text_color: Color32,
    bold: bool,
) -> Rect {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(RADIUS_MD), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(RADIUS_MD),
        Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );
    let font = if bold {
        FontId::monospace(12.5)
    } else {
        FontId::monospace(11.5)
    };
    painter.text(rect.center(), Align2::CENTER_CENTER, text, font, text_color);
    rect
}

/// Draw a pro NLE Frame badge (`Frame N`) with fixed width.
pub fn fixed_frame_badge(ui: &mut Ui, frame_num: u64, width: f32, height: f32) -> Rect {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(RADIUS_MD), BG_ELEVATED);
    painter.rect_stroke(
        rect,
        CornerRadius::same(RADIUS_MD),
        Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        format!("Frame {frame_num}"),
        FontId::monospace(11.5),
        TEXT_SECONDARY,
    );
    rect
}

// --- WCAG 2.1 contrast math ---

// ---------------------------------------------------------------------------
// Custom VMAX Form Inputs, Menus, Dropdowns, Modal Chrome & Micro-Primitives
// ---------------------------------------------------------------------------

/// Custom VMAX checkbox (`16x16` box inside a `>= 24 px` hit row) with Max Blue
/// active fill, Phosphor `Icon::Check`, WCAG 1.4.11 `BORDER_STRONG` outline,
/// and `FOCUS_RING` keyboard focus state.
pub fn checkbox(ui: &mut Ui, checked: &mut bool, label: &str, enabled: bool) -> Response {
    let box_sz = 16.0_f32;
    let font = FontId::proportional(13.0);
    let galley = if label.is_empty() {
        None
    } else {
        Some(ui.painter().layout_no_wrap(
            label.to_string(),
            font,
            if enabled { TEXT_PRIMARY } else { TEXT_DISABLED },
        ))
    };
    let text_w = galley.as_ref().map_or(0.0, |g| g.size().x + 8.0);
    let total_w = (box_sz + text_w).max(20.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(total_w, BTN_H_SM), sense);

    let key_toggle = enabled
        && resp.has_focus()
        && ui.input(|i| i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::Enter));
    if (enabled && resp.clicked()) || key_toggle {
        *checked = !*checked;
        resp.mark_changed();
    }

    let box_rect = Rect::from_center_size(
        Pos2::new(rect.left() + box_sz * 0.5, rect.center().y),
        Vec2::splat(box_sz),
    );
    let (fill, stroke) = if *checked {
        let f = if !enabled {
            BG_CONTROL
        } else if resp.hovered() {
            ACCENT_HOVER
        } else {
            ACCENT
        };
        let s = if resp.has_focus() {
            Stroke::new(1.5_f32, FOCUS_RING)
        } else if !enabled {
            Stroke::new(1.0_f32, BORDER_SUBTLE)
        } else {
            Stroke::NONE
        };
        (f, s)
    } else {
        let f = if !enabled {
            BG_ELEVATED
        } else if resp.hovered() {
            BG_CONTROL
        } else {
            BG_RECESSED
        };
        let s = if resp.has_focus() {
            Stroke::new(1.5_f32, FOCUS_RING)
        } else if !enabled {
            Stroke::new(1.0_f32, BORDER_SUBTLE)
        } else if resp.hovered() {
            Stroke::new(1.0_f32, FOCUS_RING)
        } else {
            Stroke::new(1.0_f32, BORDER_STRONG)
        };
        (f, s)
    };

    ui.painter()
        .rect_filled(box_rect, CornerRadius::same(RADIUS_SM), fill);
    if stroke != Stroke::NONE {
        ui.painter().rect_stroke(
            box_rect,
            CornerRadius::same(RADIUS_SM),
            stroke,
            egui::StrokeKind::Inside,
        );
    }
    if *checked {
        ui.painter().text(
            box_rect.center(),
            Align2::CENTER_CENTER,
            Icon::Check.glyph(),
            phosphor_font(11.5),
            if enabled { TEXT_PRIMARY } else { TEXT_DISABLED },
        );
    }
    if let Some(g) = galley {
        let pos = Pos2::new(box_rect.right() + 8.0, rect.center().y - g.size().y * 0.5);
        ui.painter().galley(pos, g, Color32::TRANSPARENT);
    }
    if !label.is_empty() {
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, *checked, label)
        });
    }
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Custom VMAX radio button (`16x16` circle inside a `>= 24 px` hit row) with
/// Max Blue active fill + crisp white inner dot and non-color state redundancy.
pub fn radio_button(ui: &mut Ui, selected: bool, label: &str) -> Response {
    let circle_d = 16.0_f32;
    let font = FontId::proportional(13.0);
    let galley = if label.is_empty() {
        None
    } else {
        Some(
            ui.painter()
                .layout_no_wrap(label.to_string(), font, TEXT_PRIMARY),
        )
    };
    let text_w = galley.as_ref().map_or(0.0, |g| g.size().x + 8.0);
    let total_w = (circle_d + text_w).max(20.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, BTN_H_SM), Sense::click());

    let center = Pos2::new(rect.left() + circle_d * 0.5, rect.center().y);
    let radius = circle_d * 0.5;
    if selected {
        let fill = if resp.hovered() { ACCENT_HOVER } else { ACCENT };
        ui.painter().circle_filled(center, radius, fill);
        if resp.has_focus() {
            ui.painter()
                .circle_stroke(center, radius + 1.0, Stroke::new(1.5_f32, FOCUS_RING));
        }
        ui.painter().circle_filled(center, 3.0, TEXT_PRIMARY);
    } else {
        let fill = if resp.hovered() {
            BG_CONTROL
        } else {
            BG_RECESSED
        };
        let stroke_col = if resp.has_focus() || resp.hovered() {
            FOCUS_RING
        } else {
            BORDER_STRONG
        };
        ui.painter().circle_filled(center, radius, fill);
        ui.painter().circle_stroke(
            center,
            radius - 0.5,
            Stroke::new(if resp.has_focus() { 1.5_f32 } else { 1.0_f32 }, stroke_col),
        );
    }
    if let Some(g) = galley {
        let pos = Pos2::new(
            rect.left() + circle_d + 8.0,
            rect.center().y - g.size().y * 0.5,
        );
        ui.painter().galley(pos, g, Color32::TRANSPARENT);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Configuration for [`text_input`].
pub struct TextInputOpts<'a> {
    pub width: f32,
    pub height: f32,
    pub hint: &'a str,
    pub monospace: bool,
    pub invalid: bool,
    pub enabled: bool,
    pub leading_icon: Option<Icon>,
}

impl<'a> TextInputOpts<'a> {
    pub fn new(width: f32) -> Self {
        Self {
            width,
            height: BTN_H_MD,
            hint: "",
            monospace: false,
            invalid: false,
            enabled: true,
            leading_icon: None,
        }
    }

    pub fn height(mut self, h: f32) -> Self {
        self.height = h;
        self
    }

    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = hint;
        self
    }

    pub fn monospace(mut self) -> Self {
        self.monospace = true;
        self
    }

    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn leading_icon(mut self, icon: Icon) -> Self {
        self.leading_icon = Some(icon);
        self
    }
}

/// Standardized VMAX recessed single-line text input wrapping a frameless
/// `egui::TextEdit::singleline` inside a `BG_RECESSED` container with
/// `BORDER_STRONG`, `FOCUS_RING`, and `CUT_DANGER` validation states.
pub fn text_input(ui: &mut Ui, buf: &mut String, opts: TextInputOpts<'_>) -> Response {
    let radius = if opts.height <= BTN_H_SM {
        RADIUS_SM
    } else {
        RADIUS_MD
    };
    let fill = if opts.enabled {
        BG_RECESSED
    } else {
        BG_ELEVATED
    };
    let pad_x = 7.0_f32;
    let icon_space = if opts.leading_icon.is_some() {
        18.0_f32
    } else {
        0.0_f32
    };
    let inner_w = (opts.width - pad_x * 2.0 - icon_space).max(32.0);
    let (outer_rect, box_resp) =
        ui.allocate_exact_size(Vec2::new(opts.width, opts.height), Sense::hover());

    ui.painter()
        .rect_filled(outer_rect, CornerRadius::same(radius), fill);

    let content_rect = outer_rect.shrink2(Vec2::new(pad_x, 1.0));
    let mut child_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(content_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child_ui.spacing_mut().item_spacing.x = 5.0;
    child_ui.spacing_mut().interact_size.y = (opts.height - 2.0).max(16.0);
    if let Some(ic) = opts.leading_icon {
        child_ui.label(
            egui::RichText::new(ic.glyph())
                .font(phosphor_font(12.5))
                .color(TEXT_DISABLED),
        );
    }
    let mut te = egui::TextEdit::singleline(buf)
        .frame(false)
        .desired_width(inner_w)
        .interactive(opts.enabled);
    if opts.monospace {
        te = te.font(TextStyle::Monospace);
    }
    if !opts.hint.is_empty() {
        te = te.hint_text(egui::RichText::new(opts.hint).color(TEXT_DISABLED));
    }
    if !opts.enabled {
        te = te.text_color(TEXT_DISABLED);
    }
    let te_resp = child_ui.add(te);
    let border = if opts.invalid {
        Stroke::new(1.5_f32, CUT_DANGER)
    } else if te_resp.has_focus() {
        Stroke::new(1.5_f32, FOCUS_RING)
    } else if !opts.enabled {
        Stroke::new(1.0_f32, BORDER_SUBTLE)
    } else if box_resp.hovered() || te_resp.hovered() {
        Stroke::new(1.0_f32, FOCUS_RING)
    } else {
        Stroke::new(1.0_f32, BORDER_STRONG)
    };
    ui.painter().rect_stroke(
        outer_rect,
        CornerRadius::same(radius),
        border,
        egui::StrokeKind::Inside,
    );
    te_resp
}

/// Standardized segmented tab button (`width x BTN_H_SM`) used inside recessed
/// modal tab strips (e.g. Settings).
pub fn tab_button(ui: &mut Ui, label: &str, active: bool, width: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, BTN_H_SM), Sense::click());
    let fill = if active {
        if resp.hovered() { ACCENT_HOVER } else { ACCENT }
    } else if resp.hovered() {
        BG_CONTROL_HOVER
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), fill);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_SM),
            Stroke::new(1.5_f32, FOCUS_RING),
            egui::StrokeKind::Inside,
        );
    }
    let fg = if active || resp.hovered() {
        TEXT_PRIMARY
    } else {
        TEXT_SECONDARY
    };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.0),
        fg,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Custom VMAX menu bar trigger (`File`, `Edit`, `Segments`, `View`, `Tools`, `Help`)
/// opening a flat `BG_ELEVATED` popup aligned beneath the trigger.
pub fn menu_bar_trigger(
    ui: &mut Ui,
    id_salt: &str,
    label: &str,
    add_contents: impl FnOnce(&mut Ui),
) {
    let popup_id = ui.make_persistent_id(id_salt);
    let is_open = ui.memory(|m| m.is_popup_open(popup_id));
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        FontId::proportional(13.0),
        if is_open {
            TEXT_PRIMARY
        } else {
            TEXT_SECONDARY
        },
    );
    let w = (galley.size().x + 16.0).max(38.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, BTN_H_SM), Sense::click());

    if resp.clicked()
        || (resp.has_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space)))
    {
        ui.memory_mut(|m| m.toggle_popup(popup_id));
    }

    let fill = if is_open || resp.hovered() {
        BG_CONTROL_HOVER
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), fill);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_SM),
            Stroke::new(1.5_f32, FOCUS_RING),
            egui::StrokeKind::Inside,
        );
    }
    if !is_open && resp.hovered() {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(13.0),
            TEXT_PRIMARY,
        );
    } else {
        let pos = Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(pos, galley, Color32::TRANSPARENT);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    if ui.memory(|m| m.is_popup_open(popup_id)) {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            ui.memory_mut(|m| m.close_popup());
            return;
        }
        let area_resp = egui::Area::new(popup_id.with("area"))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::new(rect.left(), rect.bottom() + 4.0))
            .default_width(256.0)
            .constrain(true)
            .show(ui.ctx(), |ui| {
                ui.set_max_width(256.0);
                egui::Frame::new()
                    .fill(BG_ELEVATED)
                    .corner_radius(CornerRadius::same(RADIUS_MD))
                    .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_min_width(244.0);
                        ui.set_max_width(244.0);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        add_contents(ui);
                    });
            });
        if area_resp.response.clicked_elsewhere() && !resp.clicked() {
            ui.memory_mut(|m| m.close_popup());
        }
    }
}

/// Custom VMAX two-column NLE menu item: left-aligned label + right-aligned
/// monospace shortcut hint, flat tonal hover, and WCAG-compliant disabled text.
pub fn menu_item(ui: &mut Ui, label: &str, shortcut: &str, enabled: bool) -> bool {
    let w = ui.max_rect().width().clamp(180.0, 260.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, BTN_H_MD), sense);

    if enabled && resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), BG_CONTROL_HOVER);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_SM),
            Stroke::new(1.5_f32, FOCUS_RING),
            egui::StrokeKind::Inside,
        );
    }
    let fg = if enabled { TEXT_PRIMARY } else { TEXT_DISABLED };
    ui.painter().text(
        Pos2::new(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.5),
        fg,
    );
    if !shortcut.is_empty() {
        ui.painter().text(
            Pos2::new(rect.right() - 8.0, rect.center().y),
            Align2::RIGHT_CENTER,
            shortcut,
            FontId::monospace(11.5),
            TEXT_DISABLED,
        );
    }
    let triggered = enabled
        && (resp.clicked()
            || (resp.has_focus()
                && ui.input(|i| {
                    i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space)
                })));
    if triggered {
        ui.memory_mut(|m| m.close_popup());
        true
    } else {
        false
    }
}

/// Custom VMAX tonal button that opens a flat `BG_ELEVATED` popover beneath it
/// (e.g. `Tracks & Streams` selector). Stays open for interactive clicks inside
/// and closes on `Esc` or outside click.
pub fn popover_button(
    ui: &mut Ui,
    id_salt: &str,
    label: &str,
    enabled: bool,
    popup_min_w: f32,
    add_contents: impl FnOnce(&mut Ui),
) -> Response {
    popover_button_impl(
        ui,
        id_salt,
        label,
        enabled,
        popup_min_w,
        false,
        add_contents,
    )
}

/// Custom VMAX popover trigger that opens its floating panel *above* the trigger button
/// (used in the Viewport Player Strip so popovers never clip over the bottom timeline).
pub fn popover_button_above(
    ui: &mut Ui,
    id_salt: &str,
    label: &str,
    enabled: bool,
    popup_min_w: f32,
    add_contents: impl FnOnce(&mut Ui),
) -> Response {
    popover_button_impl(ui, id_salt, label, enabled, popup_min_w, true, add_contents)
}

fn popover_button_impl(
    ui: &mut Ui,
    id_salt: &str,
    label: &str,
    enabled: bool,
    popup_min_w: f32,
    open_above: bool,
    add_contents: impl FnOnce(&mut Ui),
) -> Response {
    let popup_id = ui.make_persistent_id(id_salt);
    let is_open = ui.memory(|m| m.is_popup_open(popup_id));
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        FontId::proportional(12.0),
        if enabled { TEXT_PRIMARY } else { TEXT_DISABLED },
    );
    let w = (galley.size().x + 30.0).max(86.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, BTN_H_MD), sense);

    if enabled && resp.clicked() {
        ui.memory_mut(|m| m.toggle_popup(popup_id));
    }

    let fill = if !enabled {
        BG_ELEVATED
    } else if is_open || resp.hovered() {
        BG_CONTROL_HOVER
    } else {
        BG_CONTROL
    };
    let stroke = if !enabled {
        Stroke::new(1.0_f32, BORDER_SUBTLE)
    } else if is_open || resp.has_focus() {
        Stroke::new(1.5_f32, FOCUS_RING)
    } else {
        Stroke::new(1.0_f32, BORDER_STRONG)
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_MD), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(RADIUS_MD),
        stroke,
        egui::StrokeKind::Inside,
    );

    ui.painter().text(
        Pos2::new(rect.left() + 9.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        if enabled { TEXT_PRIMARY } else { TEXT_DISABLED },
    );
    ui.painter().text(
        Pos2::new(rect.right() - 10.0, rect.center().y),
        Align2::CENTER_CENTER,
        Icon::CaretDown.glyph(),
        phosphor_font(11.0),
        if enabled {
            TEXT_SECONDARY
        } else {
            TEXT_DISABLED
        },
    );
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    if enabled && ui.memory(|m| m.is_popup_open(popup_id)) {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            ui.memory_mut(|m| m.close_popup());
        } else {
            let area_resp = egui::Area::new(popup_id.with("area"))
                .order(egui::Order::Foreground)
                .pivot(if open_above {
                    Align2::LEFT_BOTTOM
                } else {
                    Align2::LEFT_TOP
                })
                .fixed_pos(if open_above {
                    Pos2::new(rect.left(), rect.top() - 4.0)
                } else {
                    Pos2::new(rect.left(), rect.bottom() + 4.0)
                })
                .default_width(popup_min_w + 16.0)
                .constrain(true)
                .show(ui.ctx(), |ui| {
                    ui.set_max_width(popup_min_w + 16.0);
                    egui::Frame::new()
                        .fill(BG_ELEVATED)
                        .corner_radius(CornerRadius::same(RADIUS_MD))
                        .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| {
                            ui.set_min_width(popup_min_w);
                            ui.set_max_width(popup_min_w);
                            add_contents(ui);
                        });
                });
            if area_resp.response.clicked_elsewhere() && !resp.clicked() {
                ui.memory_mut(|m| m.close_popup());
            }
        }
    }
    resp
}

/// Configuration for [`select_dropdown`].
pub struct DropdownOpts<'a> {
    pub id_salt: &'a str,
    pub width: f32,
    pub height: f32,
    pub selected_text: &'a str,
    pub popup_min_w: f32,
    pub enabled: bool,
    pub open_above: bool,
}

impl<'a> DropdownOpts<'a> {
    pub fn new(id_salt: &'a str, width: f32, selected_text: &'a str) -> Self {
        Self {
            id_salt,
            width,
            height: BTN_H_MD,
            selected_text,
            popup_min_w: width.max(140.0),
            enabled: true,
            open_above: false,
        }
    }

    pub fn height(mut self, h: f32) -> Self {
        self.height = h;
        self
    }

    pub fn popup_min_w(mut self, w: f32) -> Self {
        self.popup_min_w = w;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn open_above(mut self, above: bool) -> Self {
        self.open_above = above;
        self
    }
}

/// Fully custom VMAX dropdown selector replacing `egui::ComboBox`: exact height
/// and width, Phosphor `Icon::CaretDown`, `BORDER_STRONG` + `FOCUS_RING`, and
/// flat `BG_ELEVATED` popup reusing [`dropdown_option`].
pub fn select_dropdown(
    ui: &mut Ui,
    opts: DropdownOpts<'_>,
    add_options: impl FnOnce(&mut Ui),
) -> Response {
    let popup_id = ui.make_persistent_id(opts.id_salt);
    let is_open = opts.enabled && ui.memory(|m| m.is_popup_open(popup_id));
    let sense = if opts.enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(opts.width, opts.height), sense);

    let key_toggle = opts.enabled
        && resp.has_focus()
        && ui.input(|i| i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::Enter));
    if (opts.enabled && resp.clicked()) || key_toggle {
        ui.memory_mut(|m| m.toggle_popup(popup_id));
    }

    let fill = if !opts.enabled {
        BG_ELEVATED
    } else if is_open || resp.hovered() {
        BG_CONTROL_HOVER
    } else {
        BG_CONTROL
    };
    let stroke = if !opts.enabled {
        Stroke::new(1.0_f32, BORDER_SUBTLE)
    } else if is_open || resp.has_focus() {
        Stroke::new(1.5_f32, FOCUS_RING)
    } else {
        Stroke::new(1.0_f32, BORDER_STRONG)
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_MD), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(RADIUS_MD),
        stroke,
        egui::StrokeKind::Inside,
    );

    let text_clip = Rect::from_min_max(
        Pos2::new(rect.left() + 8.0, rect.top()),
        Pos2::new((rect.right() - 20.0).max(rect.left() + 12.0), rect.bottom()),
    );
    let fg = if opts.enabled {
        TEXT_PRIMARY
    } else {
        TEXT_DISABLED
    };
    ui.painter().with_clip_rect(text_clip).text(
        Pos2::new(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        opts.selected_text,
        FontId::proportional(12.0),
        fg,
    );
    ui.painter().text(
        Pos2::new(rect.right() - 10.0, rect.center().y),
        Align2::CENTER_CENTER,
        Icon::CaretDown.glyph(),
        phosphor_font(11.0),
        if opts.enabled {
            TEXT_SECONDARY
        } else {
            TEXT_DISABLED
        },
    );
    if opts.enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    if opts.enabled && ui.memory(|m| m.is_popup_open(popup_id)) {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            ui.memory_mut(|m| m.close_popup());
        } else {
            let mut area = egui::Area::new(popup_id.with("area"))
                .order(egui::Order::Foreground)
                .default_width(opts.popup_min_w + 12.0)
                .constrain(true);
            if opts.open_above {
                area = area
                    .pivot(Align2::LEFT_BOTTOM)
                    .fixed_pos(Pos2::new(rect.left(), rect.top() - 4.0));
            } else {
                area = area.fixed_pos(Pos2::new(rect.left(), rect.bottom() + 4.0));
            }
            let area_resp = area.show(ui.ctx(), |ui| {
                ui.set_max_width(opts.popup_min_w + 12.0);
                egui::Frame::new()
                    .fill(BG_ELEVATED)
                    .corner_radius(CornerRadius::same(RADIUS_MD))
                    .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_min_width(opts.popup_min_w);
                        ui.set_max_width(opts.popup_min_w);
                        ui.spacing_mut().item_spacing.y = 3.0;
                        add_options(ui);
                    });
            });
            if area_resp.response.clicked_elsewhere() && !resp.clicked() {
                ui.memory_mut(|m| m.close_popup());
            }
        }
    }
    resp
}

/// Custom VMAX modal window shell replacing raw `egui::Window` title bar chrome.
/// Renders a frameless `BG_PANEL` container (`RADIUS_LG`, `BORDER_STRONG`) with
/// a custom `32 px` header, left-aligned title, and Phosphor `Icon::Close` button.
/// Paint a mathematically locked elevated panel directly on `rect` and spawn a clipped child `Ui`
/// inside `rect.shrink(pad)` so inner widgets can never widen or heighten the parent container.
pub fn locked_panel(ui: &mut Ui, rect: Rect, pad: f32, add_contents: impl FnOnce(&mut Ui)) {
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_MD), BG_ELEVATED);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(RADIUS_MD),
        Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink(pad);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    child.set_clip_rect(inner);
    add_contents(&mut child);
}

/// Split `rect` horizontally into `N` exact sub-rects with `gap` between columns.
/// Pass a negative width (e.g. `-1.0`) for flex columns that share remaining width.
pub fn split_h<const N: usize>(rect: Rect, widths: [f32; N], gap: f32) -> [Rect; N] {
    let total_gap = gap * (N.saturating_sub(1) as f32);
    let fixed_sum: f32 = widths.iter().copied().filter(|&w| w >= 0.0).sum();
    let flex_count = widths.iter().filter(|&&w| w < 0.0).count();
    let flex_w = if flex_count > 0 {
        ((rect.width() - total_gap - fixed_sum) / (flex_count as f32)).max(0.0)
    } else {
        0.0
    };
    let mut x = rect.left();
    core::array::from_fn(|i| {
        let w = if widths[i] < 0.0 {
            flex_w
        } else {
            widths[i].max(0.0)
        };
        let r = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(w, rect.height()));
        x += w + gap;
        r
    })
}

/// Split `rect` vertically into `N` exact sub-rects with `gap` between rows.
/// Pass a negative height (e.g. `-1.0`) for flex rows that share remaining height.
pub fn split_v<const N: usize>(rect: Rect, heights: [f32; N], gap: f32) -> [Rect; N] {
    let total_gap = gap * (N.saturating_sub(1) as f32);
    let fixed_sum: f32 = heights.iter().copied().filter(|&h| h >= 0.0).sum();
    let flex_count = heights.iter().filter(|&&h| h < 0.0).count();
    let flex_h = if flex_count > 0 {
        ((rect.height() - total_gap - fixed_sum) / (flex_count as f32)).max(0.0)
    } else {
        0.0
    };
    let mut y = rect.top();
    core::array::from_fn(|i| {
        let h = if heights[i] < 0.0 {
            flex_h
        } else {
            heights[i].max(0.0)
        };
        let r = Rect::from_min_size(Pos2::new(rect.left(), y), Vec2::new(rect.width(), h));
        y += h + gap;
        r
    })
}

pub fn modal_window(
    ctx: &egui::Context,
    id_salt: &str,
    title: &str,
    size: Vec2,
    closable: bool,
    open: &mut bool,
    add_contents: impl FnOnce(&mut Ui),
) {
    let mut close_clicked = false;
    egui::Window::new(title)
        .id(egui::Id::new(id_salt))
        .title_bar(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .collapsible(false)
        .resizable(false)
        .fixed_size(size)
        .frame(
            egui::Frame::new()
                .fill(BG_PANEL)
                .corner_radius(CornerRadius::same(RADIUS_LG))
                .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
                .inner_margin(egui::Margin::same(14)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(title)
                        .size(15.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                if closable {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if danger_icon_button(
                            ui,
                            Icon::Close,
                            Vec2::splat(BTN_H_SM),
                            true,
                            "Close (Esc)",
                        )
                        .clicked()
                        {
                            close_clicked = true;
                        }
                    });
                }
            });
            divider_h(ui);
            add_contents(ui);
        });
    if close_clicked {
        *open = false;
    }
}

/// Custom VMAX horizontal `u8` slider (`4 px` recessed rail, Max Blue active fill,
/// `14 px` thumb with `FOCUS_RING`, keyboard `Left`/`Right` stepping, and tabular
/// monospace readout).
pub fn slider_u8(ui: &mut Ui, value: &mut u8, range: std::ops::RangeInclusive<u8>) -> Response {
    let min_v = *range.start();
    let max_v = (*range.end()).max(min_v.saturating_add(1));
    let track_w = 148.0_f32;
    let readout_w = 34.0_f32;
    let total_w = track_w + 10.0 + readout_w;
    let (rect, mut resp) =
        ui.allocate_exact_size(Vec2::new(total_w, BTN_H_MD), Sense::click_and_drag());

    let rail_left = rect.left() + 7.0;
    let rail_right = rect.left() + track_w - 7.0;
    let rail_len = (rail_right - rail_left).max(1.0);
    let cy = rect.center().y;

    if (resp.dragged() || resp.clicked())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let t = ((pos.x - rail_left) / rail_len).clamp(0.0, 1.0);
        let next = (min_v as f32 + t * (max_v - min_v) as f32).round() as u8;
        if next != *value {
            *value = next.clamp(min_v, max_v);
            resp.mark_changed();
        }
    }
    if resp.has_focus() {
        if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft)) && *value > min_v {
            *value -= 1;
            resp.mark_changed();
        }
        if ui.input(|i| i.key_pressed(egui::Key::ArrowRight)) && *value < max_v {
            *value += 1;
            resp.mark_changed();
        }
    }

    let t = ((*value).clamp(min_v, max_v) - min_v) as f32 / (max_v - min_v) as f32;
    let thumb_x = rail_left + t * rail_len;

    let rail_rect = Rect::from_min_max(
        Pos2::new(rail_left, cy - 2.0),
        Pos2::new(rail_right, cy + 2.0),
    );
    ui.painter()
        .rect_filled(rail_rect, CornerRadius::same(2), BG_RECESSED);
    ui.painter().rect_stroke(
        rail_rect,
        CornerRadius::same(2),
        Stroke::new(1.0_f32, BORDER_STRONG),
        egui::StrokeKind::Inside,
    );
    let fill_rect =
        Rect::from_min_max(Pos2::new(rail_left, cy - 2.0), Pos2::new(thumb_x, cy + 2.0));
    ui.painter()
        .rect_filled(fill_rect, CornerRadius::same(2), ACCENT);

    let thumb_center = Pos2::new(thumb_x, cy);
    if resp.has_focus() || resp.dragged() {
        ui.painter()
            .circle_stroke(thumb_center, 9.0, Stroke::new(1.5_f32, FOCUS_RING));
    }
    ui.painter().circle_filled(thumb_center, 6.5, TEXT_PRIMARY);
    ui.painter()
        .circle_stroke(thumb_center, 6.5, Stroke::new(2.0_f32, ACCENT));

    let badge_rect = Rect::from_min_max(
        Pos2::new(rect.right() - readout_w, rect.top() + 2.0),
        Pos2::new(rect.right(), rect.bottom() - 2.0),
    );
    ui.painter()
        .rect_filled(badge_rect, CornerRadius::same(RADIUS_SM), BG_RECESSED);
    ui.painter().rect_stroke(
        badge_rect,
        CornerRadius::same(RADIUS_SM),
        Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        badge_rect.center(),
        Align2::CENTER_CENTER,
        value.to_string(),
        FontId::monospace(12.0),
        TEXT_PRIMARY,
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Custom VMAX `8 px` progress bar replacing `egui::ProgressBar`'s diagonal stripes.
pub fn progress_bar(ui: &mut Ui, fraction: f32, running: bool) {
    let frac = fraction.clamp(0.0, 1.0);
    let w = ui.available_width().max(80.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 8.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(4), BG_RECESSED);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );
    if frac > 0.0 {
        let fill_w = (rect.width() * frac).max(8.0).min(rect.width());
        let fill_rect = Rect::from_min_size(rect.min, Vec2::new(fill_w, rect.height()));
        ui.painter()
            .rect_filled(fill_rect, CornerRadius::same(4), ACCENT);
        if running && frac < 1.0 {
            let t = (ui.input(|i| i.time) as f32 * 0.9) % 1.0;
            let pulse_w = (fill_w * 0.35).clamp(16.0, 56.0);
            let px = fill_rect.left() + (fill_w + pulse_w) * t - pulse_w;
            let pulse_rect =
                Rect::from_min_size(Pos2::new(px, rect.top()), Vec2::new(pulse_w, rect.height()));
            ui.painter().with_clip_rect(fill_rect).rect_filled(
                pulse_rect,
                CornerRadius::same(4),
                Color32::from_rgba_unmultiplied(143, 168, 255, 85),
            );
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
    }
}

/// Custom VMAX disclosure header replacing `egui::CollapsingHeader` with a
/// full-width hover row and Phosphor `Icon::CaretRight` / `Icon::CaretDown`.
pub fn disclosure_section(
    ui: &mut Ui,
    id_salt: &str,
    title: &str,
    default_open: bool,
    add_body: impl FnOnce(&mut Ui),
) {
    let id = ui.make_persistent_id(id_salt);
    let mut is_open = ui
        .ctx()
        .data_mut(|d| d.get_temp::<bool>(id).unwrap_or(default_open));
    let w = ui.available_width().max(120.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, BTN_H_MD), Sense::click());

    let key_toggle = resp.has_focus()
        && ui.input(|i| i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::Enter));
    if resp.clicked() || key_toggle {
        is_open = !is_open;
        ui.ctx().data_mut(|d| d.insert_temp(id, is_open));
    }

    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), BG_CONTROL_HOVER);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_SM),
            Stroke::new(1.5_f32, FOCUS_RING),
            egui::StrokeKind::Inside,
        );
    }
    let caret = if is_open {
        Icon::CaretDown
    } else {
        Icon::CaretRight
    };
    ui.painter().text(
        Pos2::new(rect.left() + 10.0, rect.center().y),
        Align2::CENTER_CENTER,
        caret.glyph(),
        phosphor_font(12.0),
        TEXT_SECONDARY,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 24.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(12.5),
        if resp.hovered() || is_open {
            TEXT_PRIMARY
        } else {
            TEXT_SECONDARY
        },
    );

    if is_open {
        ui.indent(id.with("body"), |ui| {
            ui.add_space(4.0);
            add_body(ui);
        });
    }
}

/// Crisp `1 px` VMAX horizontal hairline divider (`BORDER_SUBTLE`).
/// Custom VMAX slim horizontal `f64` slider (used for Viewport Player Strip volume).
/// Renders a 3 px recessed track, `ACCENT` fill, 10 px thumb, focus ring, and keyboard arrows.
pub fn slider_f64(
    ui: &mut Ui,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    width: f32,
    height: f32,
    enabled: bool,
) -> Response {
    let min_v = *range.start();
    let max_v = *range.end();
    let span = (max_v - min_v).max(f64::EPSILON);
    let sense = if enabled {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(width.max(40.0), height), sense);
    let track_pad = 5.0_f32;
    let track_left = rect.left() + track_pad;
    let track_right = (rect.right() - track_pad).max(track_left + 1.0);
    let track_w = track_right - track_left;

    if enabled
        && (resp.clicked() || resp.dragged())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let t = ((pos.x - track_left) / track_w).clamp(0.0, 1.0) as f64;
        let new_v = (min_v + t * span).clamp(min_v, max_v);
        if (new_v - *value).abs() > 0.05 {
            *value = new_v;
            resp.mark_changed();
        }
    }
    if enabled && resp.has_focus() {
        let step = span * 0.05;
        if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
            let new_v = (*value - step).clamp(min_v, max_v);
            if (new_v - *value).abs() > 1e-6 {
                *value = new_v;
                resp.mark_changed();
            }
        } else if ui.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
            let new_v = (*value + step).clamp(min_v, max_v);
            if (new_v - *value).abs() > 1e-6 {
                *value = new_v;
                resp.mark_changed();
            }
        }
    }

    let frac = ((*value - min_v) / span).clamp(0.0, 1.0) as f32;
    let track_rect = Rect::from_min_max(
        Pos2::new(track_left, rect.center().y - 1.5),
        Pos2::new(track_right, rect.center().y + 1.5),
    );
    ui.painter()
        .rect_filled(track_rect, CornerRadius::same(2), BG_RECESSED);
    ui.painter().rect_stroke(
        track_rect,
        CornerRadius::same(2),
        Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );

    let fill_color = if enabled { ACCENT } else { TEXT_DISABLED };
    let thumb_x = track_left + track_w * frac;
    if frac > 0.0 {
        let fill_rect = Rect::from_min_max(
            track_rect.min,
            Pos2::new(thumb_x.max(track_left + 2.0), track_rect.max.y),
        );
        ui.painter()
            .rect_filled(fill_rect, CornerRadius::same(2), fill_color);
    }

    let thumb_r = if enabled && (resp.hovered() || resp.dragged()) {
        5.5_f32
    } else {
        4.5_f32
    };
    ui.painter().circle_filled(
        Pos2::new(thumb_x, rect.center().y),
        thumb_r,
        if enabled { TEXT_PRIMARY } else { TEXT_DISABLED },
    );
    ui.painter().circle_stroke(
        Pos2::new(thumb_x, rect.center().y),
        thumb_r,
        Stroke::new(1.25_f32, fill_color),
    );
    if enabled && resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_SM),
            Stroke::new(1.5_f32, FOCUS_RING),
            egui::StrokeKind::Inside,
        );
    }
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Recessed two-part `Keep | Cut` segmented mode toggle with icon + color redundancy
/// (`ACCENT` + Check for Keep, `CUT_DANGER_FILL` + Prohibit for Cut).
/// Returns `Some(new_is_cut)` when the user switches modes.
pub fn segmented_mode_toggle(
    ui: &mut Ui,
    is_cut: bool,
    height: f32,
    enabled: bool,
) -> Option<bool> {
    let mut switched: Option<bool> = None;
    let total_w = 122.0_f32;
    let (outer_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, height), Sense::hover());
    ui.painter()
        .rect_filled(outer_rect, CornerRadius::same(RADIUS_MD), BG_RECESSED);
    ui.painter().rect_stroke(
        outer_rect,
        CornerRadius::same(RADIUS_MD),
        Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );

    let inner = outer_rect.shrink(2.0);
    let half_w = (inner.width() - 2.0) * 0.5;
    let keep_rect = Rect::from_min_size(inner.min, Vec2::new(half_w, inner.height()));
    let cut_rect = Rect::from_min_size(
        Pos2::new(keep_rect.right() + 2.0, inner.top()),
        Vec2::new(half_w, inner.height()),
    );

    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let keep_resp = ui.interact(keep_rect, ui.id().with("vmax_mode_keep"), sense);
    let cut_resp = ui.interact(cut_rect, ui.id().with("vmax_mode_cut"), sense);

    if enabled && keep_resp.clicked() && is_cut {
        switched = Some(false);
    }
    if enabled && cut_resp.clicked() && !is_cut {
        switched = Some(true);
    }

    let paint_half = |rect: Rect,
                      resp: &Response,
                      active: bool,
                      active_fill: Color32,
                      icon: Icon,
                      label: &str| {
        let fill = if !enabled {
            if active {
                BG_CONTROL
            } else {
                Color32::TRANSPARENT
            }
        } else if active {
            active_fill
        } else if resp.hovered() {
            BG_CONTROL_HOVER
        } else {
            Color32::TRANSPARENT
        };
        if fill != Color32::TRANSPARENT {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(RADIUS_SM), fill);
        }
        if enabled && resp.has_focus() {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(RADIUS_SM),
                Stroke::new(1.5_f32, FOCUS_RING),
                egui::StrokeKind::Inside,
            );
        }
        let fg = if !enabled {
            TEXT_DISABLED
        } else if active || resp.hovered() {
            TEXT_PRIMARY
        } else {
            TEXT_SECONDARY
        };
        ui.painter().text(
            Pos2::new(rect.left() + 12.0, rect.center().y),
            Align2::CENTER_CENTER,
            icon.glyph(),
            phosphor_font(12.5),
            fg,
        );
        ui.painter().text(
            Pos2::new(rect.left() + 22.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(12.0),
            fg,
        );
        if enabled && resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    };

    paint_half(keep_rect, &keep_resp, !is_cut, ACCENT, Icon::Check, "Keep");
    paint_half(
        cut_rect,
        &cut_resp,
        is_cut,
        CUT_DANGER_FILL,
        Icon::Prohibit,
        "Cut",
    );

    tooltip(
        keep_resp,
        "Keep: marked segments are included in the export",
        None,
    );
    tooltip(
        cut_resp,
        "Cut Mode: marked segments are removed from the export",
        None,
    );

    switched
}

/// Composite `< KF >` keyframe stepper pill (`PrevKeyframe` / `KF` label / `NextKeyframe`).
/// Returns `(prev_clicked, next_clicked)`.
pub fn keyframe_stepper_pill(ui: &mut Ui, height: f32, enabled: bool) -> (bool, bool) {
    let btn_w = 24.0_f32;
    let mid_w = 26.0_f32;
    let total_w = btn_w + mid_w + btn_w;
    let (outer_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, height), Sense::hover());

    ui.painter().rect_filled(
        outer_rect,
        CornerRadius::same(RADIUS_MD),
        if enabled { BG_CONTROL } else { BG_ELEVATED },
    );
    ui.painter().rect_stroke(
        outer_rect,
        CornerRadius::same(RADIUS_MD),
        Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );

    let prev_rect = Rect::from_min_size(outer_rect.min, Vec2::new(btn_w, height));
    let mid_rect = Rect::from_min_size(
        Pos2::new(prev_rect.right(), outer_rect.top()),
        Vec2::new(mid_w, height),
    );
    let next_rect = Rect::from_min_size(
        Pos2::new(mid_rect.right(), outer_rect.top()),
        Vec2::new(btn_w, height),
    );

    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let prev_resp = ui.interact(prev_rect, ui.id().with("vmax_kf_prev"), sense);
    let mid_resp = ui.interact(mid_rect, ui.id().with("vmax_kf_mid"), Sense::hover());
    let next_resp = ui.interact(next_rect, ui.id().with("vmax_kf_next"), sense);

    let paint_step = |rect: Rect, resp: &Response, icon: Icon| {
        if enabled && resp.hovered() {
            ui.painter().rect_filled(
                rect.shrink(1.0),
                CornerRadius::same(RADIUS_SM),
                BG_CONTROL_HOVER,
            );
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if enabled && resp.has_focus() {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(RADIUS_SM),
                Stroke::new(1.5_f32, FOCUS_RING),
                egui::StrokeKind::Inside,
            );
        }
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            icon.glyph(),
            phosphor_font(14.5),
            if enabled { TEXT_PRIMARY } else { TEXT_DISABLED },
        );
    };

    paint_step(prev_rect, &prev_resp, Icon::StepBack);
    paint_step(next_rect, &next_resp, Icon::StepFwd);

    for x in [prev_rect.right(), mid_rect.right()] {
        ui.painter().line_segment(
            [
                Pos2::new(x, outer_rect.top() + 4.0),
                Pos2::new(x, outer_rect.bottom() - 4.0),
            ],
            Stroke::new(1.0_f32, BORDER_SUBTLE),
        );
    }
    ui.painter().text(
        mid_rect.center(),
        Align2::CENTER_CENTER,
        "KF",
        FontId::monospace(11.5),
        if enabled {
            TEXT_SECONDARY
        } else {
            TEXT_DISABLED
        },
    );

    prev_resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, "Previous keyframe")
    });
    next_resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, "Next keyframe")
    });
    let prev_clicked = enabled && prev_resp.clicked();
    let next_clicked = enabled && next_resp.clicked();
    tooltip(prev_resp, "Previous keyframe", Some("Alt+Left"));
    tooltip(mid_resp, "Keyframe navigation (Alt+Left / Alt+Right)", None);
    tooltip(next_resp, "Next keyframe", Some("Alt+Right"));

    (prev_clicked, next_clicked)
}

pub fn divider_h(ui: &mut Ui) {
    let w = ui.available_width().max(16.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 7.0), Sense::hover());
    let y = rect.center().y.round();
    ui.painter().line_segment(
        [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
        Stroke::new(1.0_f32, BORDER_SUBTLE),
    );
}

/// Centered `1 px` VMAX vertical toolbar tick divider (`BORDER_SUBTLE`).
pub fn divider_v(ui: &mut Ui, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(7.0, height), Sense::hover());
    let x = rect.center().x.round();
    let tick_h = (height - 8.0).clamp(10.0, 18.0);
    let half = tick_h * 0.5;
    ui.painter().line_segment(
        [
            Pos2::new(x, rect.center().y - half),
            Pos2::new(x, rect.center().y + half),
        ],
        Stroke::new(1.0_f32, BORDER_SUBTLE),
    );
}

/// Standardized VMAX hover tooltip with optional right-aligned monospace shortcut keycap.
pub fn tooltip(resp: Response, text: &str, shortcut: Option<&str>) -> Response {
    if !text.is_empty() {
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, resp.enabled(), text)
        });
    }
    if !resp.hovered() {
        return resp;
    }
    let text = text.to_string();
    let shortcut = shortcut.map(str::to_string);
    resp.on_hover_ui(move |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(egui::RichText::new(&text).size(12.0).color(TEXT_PRIMARY));
            if let Some(sc) = &shortcut {
                egui::Frame::new()
                    .fill(BG_CONTROL)
                    .corner_radius(CornerRadius::same(RADIUS_SM))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(5, 1))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(sc)
                                .monospace()
                                .size(11.0)
                                .color(TEXT_SECONDARY),
                        );
                    });
            }
        });
    })
}

#[allow(dead_code)]
fn channel_to_linear(c: u8) -> f64 {
    let s = f64::from(c) / 255.0;
    if s <= 0.03928 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

#[allow(dead_code)]
pub fn relative_luminance(c: Color32) -> f64 {
    0.2126 * channel_to_linear(c.r())
        + 0.7152 * channel_to_linear(c.g())
        + 0.0722 * channel_to_linear(c.b())
}

#[allow(dead_code)]
pub fn contrast_ratio(fg: Color32, bg: Color32) -> f64 {
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (lighter, darker) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (lighter + 0.05) / (darker + 0.05)
}

/// Semantic tone for [`status_badge`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeTone {
    Neutral,
    Info,
    Success,
    Danger,
}

/// Compact pill status badge with WCAG-compliant contrast (`Neutral`, `Info`, `Success`, `Danger`).
pub fn status_badge(ui: &mut Ui, label: &str, tone: BadgeTone) -> Response {
    let (bg, border, fg) = match tone {
        BadgeTone::Neutral => (BG_RECESSED, BORDER_SUBTLE, TEXT_SECONDARY),
        BadgeTone::Info => (INFO_BANNER_BG, INFO_BANNER_BORDER, INFO_BANNER_TEXT),
        BadgeTone::Success => (STATUS_TEAL_BG, STATUS_TEAL_BORDER, STATUS_TEAL_TEXT),
        BadgeTone::Danger => (BG_ERROR_BANNER, CUT_DANGER, TEXT_PRIMARY),
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::proportional(11.5), fg);
    let w = (galley.size().x + 16.0).max(48.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, BTN_H_SM), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_SM), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(RADIUS_SM),
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
    let pos = Pos2::new(
        rect.center().x - galley.size().x * 0.5,
        rect.center().y - galley.size().y * 0.5,
    );
    ui.painter().galley(pos, galley, Color32::TRANSPARENT);
    resp
}

/// Custom VMAX pill toggle switch (`34×18 px` track + `12 px` thumb) with keyboard & focus ring.
pub fn toggle_switch(ui: &mut Ui, on: &mut bool, label: &str, enabled: bool) -> Response {
    let track_w = 34.0_f32;
    let track_h = 18.0_f32;
    let galley = if label.is_empty() {
        None
    } else {
        Some(ui.painter().layout_no_wrap(
            label.to_string(),
            FontId::proportional(12.5),
            if enabled { TEXT_PRIMARY } else { TEXT_DISABLED },
        ))
    };
    let text_w = galley.as_ref().map_or(0.0, |g| g.size().x + 8.0);
    let total_w = track_w + text_w;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(total_w, BTN_H_SM), sense);

    let key_toggle = enabled
        && resp.has_focus()
        && ui.input(|i| i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::Enter));
    if (enabled && resp.clicked()) || key_toggle {
        *on = !*on;
        resp.mark_changed();
    }

    let track_rect = Rect::from_min_size(
        Pos2::new(rect.left(), rect.center().y - track_h * 0.5),
        Vec2::new(track_w, track_h),
    );
    let track_fill = if !enabled {
        BG_ELEVATED
    } else if *on {
        if resp.hovered() { ACCENT_HOVER } else { ACCENT }
    } else if resp.hovered() {
        BG_CONTROL_HOVER
    } else {
        BG_RECESSED
    };
    let track_stroke = if !enabled {
        Stroke::new(1.0_f32, BORDER_SUBTLE)
    } else if resp.has_focus() {
        Stroke::new(1.5_f32, FOCUS_RING)
    } else if *on {
        Stroke::new(1.0_f32, ACCENT)
    } else {
        Stroke::new(1.0_f32, BORDER_STRONG)
    };
    ui.painter()
        .rect_filled(track_rect, CornerRadius::same(9), track_fill);
    ui.painter().rect_stroke(
        track_rect,
        CornerRadius::same(9),
        track_stroke,
        egui::StrokeKind::Inside,
    );

    let knob_r = 6.0_f32;
    let knob_x = if *on {
        track_rect.right() - 9.0
    } else {
        track_rect.left() + 9.0
    };
    ui.painter().circle_filled(
        Pos2::new(knob_x, track_rect.center().y),
        knob_r,
        if enabled { TEXT_PRIMARY } else { TEXT_DISABLED },
    );

    if !label.is_empty() {
        ui.painter().text(
            Pos2::new(track_rect.right() + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(12.5),
            if enabled { TEXT_PRIMARY } else { TEXT_DISABLED },
        );
    }
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Caller-populated elevated section frame with an optional heading (inspired by `craft-ui::layout::Section`).
pub fn section_frame(ui: &mut Ui, title: Option<&str>, add_contents: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(BG_ELEVATED)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(RADIUS_MD))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if let Some(heading) = title
                && !heading.is_empty()
            {
                ui.label(
                    egui::RichText::new(heading)
                        .size(13.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(6.0);
            }
            add_contents(ui);
        });
}

/// Open Phosphor icon button escape hatch accepting any raw `egui_phosphor::regular::*` glyph
/// so downstream apps do not have to modify the closed [`Icon`] enum.
pub fn icon_glyph_button(
    ui: &mut Ui,
    glyph: &str,
    size: Vec2,
    active: bool,
    enabled: bool,
    tooltip_text: &str,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let fill = if !enabled {
        BG_ELEVATED
    } else if active {
        accent_soft()
    } else if resp.hovered() {
        BG_CONTROL_HOVER
    } else {
        BG_CONTROL
    };
    let stroke = if !enabled {
        Stroke::new(1.0_f32, BORDER_SUBTLE)
    } else if resp.has_focus() {
        Stroke::new(1.5_f32, FOCUS_RING)
    } else if active {
        Stroke::new(1.0_f32, ACCENT)
    } else if resp.hovered() {
        Stroke::new(1.0_f32, BORDER_STRONG)
    } else {
        Stroke::new(1.0_f32, BORDER_SUBTLE)
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS_MD), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(RADIUS_MD),
        stroke,
        egui::StrokeKind::Inside,
    );
    let glyph_px = (size.y * 0.66).clamp(14.0, 22.0);
    let fg = if !enabled {
        TEXT_DISABLED
    } else if active || resp.hovered() {
        TEXT_PRIMARY
    } else {
        TEXT_SECONDARY
    };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph,
        phosphor_font(glyph_px),
        fg,
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, tooltip_text));
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    tooltip(resp, tooltip_text, None)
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

    #[test]
    fn test_truncate_middle_preserves_prefix_and_suffix() {
        let short = "clip.mkv";
        assert_eq!(truncate_middle(short, 32), "clip.mkv");

        let long = "Saaho.(Tamil).2019.2160p.AMZN.WEB-DL.DD+5.1.H.265-JeRil-01.43.24.625-01.48.36.667-seg4.mkv";
        let out = truncate_middle(long, 36);
        assert_eq!(out.chars().count(), 36);
        assert!(out.starts_with("Saaho."));
        assert!(out.contains("..."));
        assert!(out.ends_with("-seg4.mkv"));
    }

    #[test]
    fn test_phosphor_font_family_registration() {
        let fonts = build_font_definitions();
        let ph_family = fonts
            .families
            .get(&FontFamily::Name("phosphor".into()))
            .expect("phosphor font family must be registered");
        assert!(!ph_family.is_empty());
        assert!(fonts.font_data.contains_key(&ph_family[0]));
    }
}
