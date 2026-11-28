use std::time::Duration;

use egui::{Align2, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};

use crate::tokens::*;

/// Custom VMAX horizontal `u8` slider (`4 px` recessed rail, Max Blue active fill,
/// `14 px` thumb with `FOCUS_RING`, keyboard `Left`/`Right` stepping, and tabular
/// monospace readout).
pub fn slider_u8(ui: &mut Ui, value: &mut u8, range: std::ops::RangeInclusive<u8>) -> Response {
    slider_u8_enabled(ui, value, range, true)
}

/// Custom VMAX horizontal `u8` slider with explicit enabled state (no double-dimming).
pub fn slider_u8_enabled(
    ui: &mut Ui,
    value: &mut u8,
    range: std::ops::RangeInclusive<u8>,
    enabled: bool,
) -> Response {
    let min_v = *range.start();
    let max_v = (*range.end()).max(min_v.saturating_add(1));
    let track_w = 148.0_f32;
    let readout_w = 34.0_f32;
    let total_w = track_w + 10.0 + readout_w;
    let sense = if enabled {
        Sense::click_and_drag()
    } else {
        Sense::hover()
    };
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(total_w, BTN_H_MD), sense);

    let rail_left = rect.left() + 7.0;
    let rail_right = rect.left() + track_w - 7.0;
    let rail_len = (rail_right - rail_left).max(1.0);
    let cy = rect.center().y;

    if enabled
        && (resp.dragged() || resp.clicked())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let t = ((pos.x - rail_left) / rail_len).clamp(0.0, 1.0);
        let next = (min_v as f32 + t * (max_v - min_v) as f32).round() as u8;
        if next != *value {
            *value = next.clamp(min_v, max_v);
            resp.mark_changed();
        }
    }
    if enabled && resp.has_focus() {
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
            .circle_stroke(thumb_center, 9.0, Stroke::new(2.0_f32, FOCUS_RING));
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
                egui::Color32::from_rgba_unmultiplied(143, 168, 255, 85),
            );
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
    }
}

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
            Stroke::new(2.0_f32, FOCUS_RING),
            egui::StrokeKind::Inside,
        );
    }
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}
