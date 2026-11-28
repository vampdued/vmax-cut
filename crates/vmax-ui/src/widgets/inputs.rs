use egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, TextStyle, Ui, Vec2,
};

use crate::fonts::phosphor_font;
use crate::icons::Icon;
use crate::tokens::*;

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
            Stroke::new(2.0_f32, FOCUS_RING)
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
            Stroke::new(2.0_f32, FOCUS_RING)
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
                .circle_stroke(center, radius + 1.0, Stroke::new(2.0_f32, FOCUS_RING));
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
            Stroke::new(if resp.has_focus() { 2.0_f32 } else { 1.0_f32 }, stroke_col),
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
    if !label.is_empty() {
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, selected, label)
        });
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
        Stroke::new(2.0_f32, FOCUS_RING)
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
        Stroke::new(2.0_f32, FOCUS_RING)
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
