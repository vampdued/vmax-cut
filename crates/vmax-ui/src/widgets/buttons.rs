use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};

use crate::fonts::phosphor_font;
use crate::icons::Icon;
use crate::tokens::*;

use super::popups::tooltip;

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
    .fill(if active { accent_soft() } else { BG_CONTROL })
    .stroke(Stroke::new(
        1.0_f32,
        if active { ACCENT } else { BORDER_SUBTLE },
    ))
    .corner_radius(CornerRadius::same(RADIUS_MD))
    .min_size(Vec2::new((height * 1.45).round(), height));
    let resp = ui.add(btn);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, label));
    resp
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
    tooltip_text: &str,
    shortcut: Option<&str>,
) -> Response {
    icon_button_internal(
        ui,
        icon,
        size,
        active,
        IconTone::PrimaryActive,
        enabled,
        tooltip_text,
        shortcut,
    )
}

/// Subtle tonal toggle icon button (for Sidebar / Loop / Mute / Card Play so they never compete with Max Blue CTAs).
pub fn toggle_icon_button(
    ui: &mut Ui,
    icon: Icon,
    size: Vec2,
    active: bool,
    enabled: bool,
    tooltip_text: &str,
    shortcut: Option<&str>,
) -> Response {
    icon_button_internal(
        ui,
        icon,
        size,
        active,
        IconTone::Tonal,
        enabled,
        tooltip_text,
        shortcut,
    )
}

/// Ghost danger icon button (Delete / Remove) that highlights subtly in danger red on hover.
pub fn danger_icon_button(
    ui: &mut Ui,
    icon: Icon,
    size: Vec2,
    enabled: bool,
    tooltip_text: &str,
    shortcut: Option<&str>,
) -> Response {
    icon_button_internal(
        ui,
        icon,
        size,
        false,
        IconTone::DangerGhost,
        enabled,
        tooltip_text,
        shortcut,
    )
}

#[allow(clippy::too_many_arguments)]
fn icon_button_internal(
    ui: &mut Ui,
    icon: Icon,
    size: Vec2,
    active: bool,
    tone: IconTone,
    enabled: bool,
    tooltip_text: &str,
    shortcut: Option<&str>,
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

    if !tooltip_text.is_empty() {
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, tooltip_text)
        });
        tooltip(resp, tooltip_text, shortcut)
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
            Stroke::new(2.0_f32, FOCUS_RING),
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

    let key_activate = |r: &Response| {
        r.has_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space))
    };
    if enabled && (keep_resp.clicked() || key_activate(&keep_resp)) && is_cut {
        switched = Some(false);
    }
    if enabled && (cut_resp.clicked() || key_activate(&cut_resp)) && !is_cut {
        switched = Some(true);
    }

    let paint_half = |rect: Rect,
                      resp: &Response,
                      active: bool,
                      active_fill: Color32,
                      active_border: Color32,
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
        if active && enabled {
            ui.painter().rect_stroke(
                rect.shrink(1.0),
                CornerRadius::same(RADIUS_SM),
                Stroke::new(1.0_f32, active_border),
                egui::StrokeKind::Inside,
            );
        }
        if enabled && resp.has_focus() {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(RADIUS_SM),
                Stroke::new(2.0_f32, FOCUS_RING),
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

    keep_resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, !is_cut, "Keep Mode")
    });
    cut_resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, is_cut, "Cut Mode")
    });
    paint_half(
        keep_rect,
        &keep_resp,
        !is_cut,
        accent_soft(),
        ACCENT,
        Icon::Check,
        "Keep",
    );
    paint_half(
        cut_rect,
        &cut_resp,
        is_cut,
        cut_danger_soft(),
        CUT_DANGER,
        Icon::Prohibit,
        "Cut",
    );

    tooltip(
        keep_resp,
        "Keep Mode: checked segments are included in the export",
        Some("C"),
    );
    tooltip(
        cut_resp,
        "Cut Mode: checked segments are removed from the export",
        Some("C"),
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
                Stroke::new(2.0_f32, FOCUS_RING),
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
    let prev_clicked = enabled
        && (prev_resp.clicked()
            || (prev_resp.has_focus()
                && ui.input(|i| {
                    i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space)
                })));
    let next_clicked = enabled
        && (next_resp.clicked()
            || (next_resp.has_focus()
                && ui.input(|i| {
                    i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space)
                })));
    tooltip(prev_resp, "Previous keyframe", Some("Alt+Left"));
    tooltip(mid_resp, "Keyframe navigation (Alt+Left / Alt+Right)", None);
    tooltip(next_resp, "Next keyframe", Some("Alt+Right"));

    (prev_clicked, next_clicked)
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
        Stroke::new(2.0_f32, FOCUS_RING)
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
