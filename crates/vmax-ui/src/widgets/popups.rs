use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};

use crate::fonts::phosphor_font;
use crate::icons::Icon;
use crate::tokens::*;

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
            Stroke::new(2.0_f32, FOCUS_RING),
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
            Stroke::new(2.0_f32, FOCUS_RING),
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
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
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

/// Checkable VMAX menu item using a Phosphor `Icon::Check` glyph instead of raw Unicode.
pub fn menu_item_checked(
    ui: &mut Ui,
    label: &str,
    shortcut: &str,
    checked: bool,
    enabled: bool,
) -> bool {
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
            Stroke::new(2.0_f32, FOCUS_RING),
            egui::StrokeKind::Inside,
        );
    }
    let fg = if enabled { TEXT_PRIMARY } else { TEXT_DISABLED };
    if checked {
        ui.painter().text(
            Pos2::new(rect.left() + 14.0, rect.center().y),
            Align2::CENTER_CENTER,
            Icon::Check.glyph(),
            phosphor_font(12.5),
            if enabled { FOCUS_RING } else { TEXT_DISABLED },
        );
    }
    ui.painter().text(
        Pos2::new(rect.left() + 26.0, rect.center().y),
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
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, checked, label)
    });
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
        Stroke::new(2.0_f32, FOCUS_RING)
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
        Stroke::new(2.0_f32, FOCUS_RING)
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

fn paint_tooltip_contents(ui: &mut Ui, text: &str, shortcut: Option<&str>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(egui::RichText::new(text).size(12.0).color(TEXT_PRIMARY));
        if let Some(sc) = shortcut {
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
}

/// Standardized VMAX hover & keyboard-focus tooltip with optional right-aligned shortcut keycap.
pub fn tooltip(resp: Response, text: &str, shortcut: Option<&str>) -> Response {
    if !resp.hovered() && !resp.has_focus() {
        return resp;
    }
    if resp.hovered() {
        let text = text.to_string();
        let shortcut = shortcut.map(str::to_string);
        return resp.on_hover_ui(move |ui| {
            paint_tooltip_contents(ui, &text, shortcut.as_deref());
        });
    }
    let pos = Pos2::new(resp.rect.left(), resp.rect.bottom() + 4.0);
    egui::Area::new(resp.id.with("vmax_focus_tip"))
        .order(egui::Order::Tooltip)
        .fixed_pos(pos)
        .interactable(false)
        .constrain(true)
        .show(&resp.ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                paint_tooltip_contents(ui, text, shortcut);
            });
        });
    resp
}

/// Compact muted monospace header for right-click context menus (`Shot 60 · 0:06` / `3 segments selected`).
pub fn menu_header(ui: &mut Ui, text: &str) {
    let w = ui.max_rect().width().clamp(180.0, 280.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::hover());
    ui.painter().text(
        Pos2::new(rect.left() + 8.0, rect.center().y - 1.0),
        Align2::LEFT_CENTER,
        text,
        FontId::monospace(11.0),
        TEXT_DISABLED,
    );
    let y = rect.bottom().round();
    ui.painter().line_segment(
        [
            Pos2::new(rect.left() + 2.0, y),
            Pos2::new(rect.right() - 2.0, y),
        ],
        Stroke::new(1.0_f32, BORDER_SUBTLE),
    );
    ui.add_space(3.0);
}

/// Destructive two-column menu item (danger red text + soft red hover).
pub fn menu_item_danger(ui: &mut Ui, label: &str, shortcut: &str, enabled: bool) -> bool {
    let w = ui.max_rect().width().clamp(180.0, 280.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, BTN_H_MD), sense);

    let hovered = enabled && resp.hovered();
    if hovered {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), cut_danger_soft());
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_SM),
            Stroke::new(2.0_f32, FOCUS_RING),
            egui::StrokeKind::Inside,
        );
    }
    let fg = if !enabled {
        TEXT_DISABLED
    } else if hovered {
        TEXT_PRIMARY
    } else {
        DANGER_TEXT_SOFT
    };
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
            if hovered { TEXT_PRIMARY } else { TEXT_DISABLED },
        );
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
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

/// Inline horizontal swatch row for recoloring segments without nested submenus.
/// Returns `Some(hex)` and closes the popup when a swatch is clicked.
pub fn menu_color_swatches(
    ui: &mut Ui,
    label: &str,
    active_hex: Option<&str>,
    palette: &[&str],
) -> Option<String> {
    let w = ui.max_rect().width().clamp(180.0, 280.0);
    let mut picked: Option<String> = None;
    ui.allocate_ui_with_layout(
        Vec2::new(w, BTN_H_MD),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(label).size(12.0).color(TEXT_SECONDARY));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                ui.spacing_mut().item_spacing.x = 0.0;
                for &hex in palette.iter().rev() {
                    let col = parse_hex_color(hex);
                    let is_active = active_hex.is_some_and(|a| a.eq_ignore_ascii_case(hex));
                    let (hit_rect, sw_resp) =
                        ui.allocate_exact_size(Vec2::splat(BTN_H_SM), Sense::click());
                    let sw_rect = Rect::from_center_size(hit_rect.center(), Vec2::splat(14.0));
                    ui.painter()
                        .rect_filled(sw_rect, CornerRadius::same(3), col);
                    let stroke = if sw_resp.has_focus() {
                        Stroke::new(2.0_f32, FOCUS_RING)
                    } else if is_active || sw_resp.hovered() {
                        Stroke::new(1.5_f32, TEXT_PRIMARY)
                    } else {
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 64))
                    };
                    ui.painter().rect_stroke(
                        if sw_resp.has_focus() {
                            hit_rect.shrink(2.0)
                        } else {
                            sw_rect
                        },
                        CornerRadius::same(3),
                        stroke,
                        egui::StrokeKind::Inside,
                    );
                    sw_resp.widget_info(|| {
                        egui::WidgetInfo::selected(egui::WidgetType::Button, true, is_active, hex)
                    });
                    if sw_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let triggered = sw_resp.clicked()
                        || (sw_resp.has_focus()
                            && ui.input(|i| {
                                i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space)
                            }));
                    if triggered {
                        picked = Some(hex.to_string());
                        ui.memory_mut(|m| m.close_popup());
                    }
                }
            });
        },
    );
    picked
}

/// Render a VMAX-styled floating context menu popup at `anchor`, clamped inside the viewport.
/// Automatically integrates with `egui::Memory::any_popup_open()` for `Esc` and shortcut gating.
pub fn show_context_menu_popup(
    ctx: &egui::Context,
    popup_id: egui::Id,
    width: f32,
    anchor: Pos2,
    add_contents: impl FnOnce(&mut Ui),
) {
    if !ctx.memory(|m| m.is_popup_open(popup_id)) {
        return;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        ctx.memory_mut(|m| m.close_popup());
        return;
    }
    let area_resp = egui::Area::new(popup_id.with("ctx_area"))
        .order(egui::Order::Foreground)
        .fixed_pos(anchor)
        .default_width(width)
        .constrain(true)
        .show(ctx, |ui| {
            ui.set_min_width(width);
            ui.set_max_width(width);
            egui::Frame::new()
                .fill(BG_ELEVATED)
                .corner_radius(CornerRadius::same(RADIUS_MD))
                .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
                .inner_margin(egui::Margin::same(6))
                .shadow(egui::Shadow {
                    offset: [0, 8],
                    blur: 20,
                    spread: 0,
                    color: Color32::from_rgba_unmultiplied(0, 0, 0, 155),
                })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    add_contents(ui);
                });
        });

    let opened_just_now = ctx
        .data_mut(|d| d.remove_temp::<bool>(popup_id.with("just_opened")))
        .unwrap_or(false);
    if !opened_just_now && area_resp.response.clicked_elsewhere() {
        ctx.memory_mut(|m| m.close_popup());
    }
}
