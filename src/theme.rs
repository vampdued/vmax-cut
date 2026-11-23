//! Centralized VMAX Brand Kit v1.2 dark design system, bundled typography,
//! isolated Phosphor Icons (`FontFamily::Name("phosphor")`), WCAG 2.1 contrast helpers,
//! and unified spacing, sizing, and component primitives.

use std::sync::Arc;

use egui::{
    Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect,
    Response, Sense, Stroke, TextStyle, Ui, Vec2, Visuals,
};
use egui_phosphor::regular as ph;

// ---------------------------------------------------------------------------
// 4-Tier Dark Surface Hierarchy & Borders
// ---------------------------------------------------------------------------
pub const BG_CANVAS: Color32 = Color32::from_rgb(0x00, 0x00, 0x00); // Pure Black — viewport & timeline gutter
pub const BG_PANEL: Color32 = Color32::from_rgb(0x14, 0x15, 0x19); // Deep Graphite — primary panels & dialogs
pub const BG_ELEVATED: Color32 = Color32::from_rgb(0x1C, 0x1E, 0x24); // Elevated cards, context strip, sidebar cards
pub const BG_CONTROL: Color32 = Color32::from_rgb(0x25, 0x28, 0x30); // Interactive controls idle
pub const BG_CONTROL_HOVER: Color32 = Color32::from_rgb(0x2F, 0x33, 0x3E);
pub const BG_CONTROL_ACTIVE: Color32 = Color32::from_rgb(0x39, 0x3E, 0x4B);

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

/// Dedicated font family for Phosphor Icons so Inter / system fonts never hijack PUA codepoints.
pub fn phosphor_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("phosphor".into()))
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
    visuals.menu_corner_radius = CornerRadius::same(8);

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
        .min_size(Vec2::new(0.0, BTN_H_LG));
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
    .min_size(Vec2::new(0.0, height))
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
        .min_size(Vec2::new(0.0, height));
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
    .min_size(Vec2::new(0.0, height));
    ui.add(btn)
}

/// Unified VMAX dropdown menu item: tonal `accent_soft` active row + Phosphor Check icon,
/// replacing raw solid-blue `selectable_value` blocks across all ComboBoxes.
pub fn dropdown_option(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let w = ui.available_width().max(120.0);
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
    } else if active && tone == IconTone::Tonal && enabled {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_MD),
            Stroke::new(1.0_f32, BORDER_STRONG),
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
    } else if tone == IconTone::DangerGhost {
        TEXT_DISABLED
    } else {
        TEXT_SECONDARY
    };
    let glyph_size = (size.y * 0.56).clamp(13.5, 18.0);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon.glyph(),
        phosphor_font(glyph_size),
        fg,
    );

    if !tooltip.is_empty() {
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, tooltip));
        resp.on_hover_text(tooltip)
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
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, BTN_H_MD), sense);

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
    } else if active {
        BG_CONTROL_ACTIVE
    } else if enabled && resp.is_pointer_button_down_on() {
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
