//! Bundled Inter + Roboto Mono typography, isolated Phosphor icon font family, and `apply_theme`.

use std::sync::{Arc, LazyLock};

use egui::{
    CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Vec2, Visuals,
};

use crate::tokens::*;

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

#[cfg(test)]
mod tests {
    use super::*;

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
