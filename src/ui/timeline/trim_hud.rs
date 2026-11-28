use egui::{Color32, CornerRadius, FontId, Painter, Pos2, Rect, Stroke, Vec2};

use crate::core::timecode::{format_timecode, seconds_to_frame};
use crate::theme;

/// Reserve horizontal clearance around active trim HUD pill so ruler labels never clip.
pub(super) fn trim_hud_avoid_range(
    is_trim_drag: bool,
    playhead_x: f32,
    rect: Rect,
) -> Option<(f32, f32)> {
    if !is_trim_drag {
        return None;
    }
    let est_w = 240.0_f32;
    let lx = (playhead_x - est_w * 0.5).clamp(
        rect.left() + 4.0,
        (rect.right() - est_w - 4.0).max(rect.left() + 4.0),
    );
    Some((lx - 6.0, lx + est_w + 6.0))
}

/// Paint the full-height amber/red trim guide and floating HUD pill during endpoint drag.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_trim_hud(
    painter: &Painter,
    rect: Rect,
    ruler_rect: Rect,
    px: f32,
    eff_time: f64,
    origin_edge_sec: f64,
    is_start: bool,
    seg_dur: f64,
    snapped_kf: bool,
    hit_limit: bool,
    fps: f64,
) {
    let guide_col = if hit_limit {
        theme::CUT_DANGER
    } else {
        Color32::from_rgb(0xFB, 0xBF, 0x24)
    };
    painter.line_segment(
        [
            Pos2::new(px, ruler_rect.bottom() - 1.0),
            Pos2::new(px, rect.bottom()),
        ],
        Stroke::new(2.0_f32, guide_col),
    );
    painter.add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(px, ruler_rect.bottom() - 6.0),
            Pos2::new(px + 4.5, ruler_rect.bottom() - 1.5),
            Pos2::new(px, ruler_rect.bottom() + 3.0),
            Pos2::new(px - 4.5, ruler_rect.bottom() - 1.5),
        ],
        guide_col,
        Stroke::NONE,
    ));

    // Live trim HUD badge (IN/OUT tag + timecode + signed frame delta + clip duration)
    let edge_tag = if is_start { "IN" } else { "OUT" };
    let origin_f = seconds_to_frame(origin_edge_sec, fps) as i64;
    let cur_f = seconds_to_frame(eff_time, fps) as i64;
    let delta_f = cur_f - origin_f;
    let sign = if delta_f >= 0 { "+" } else { "-" };
    let kf_suffix = if snapped_kf { " · KF" } else { "" };
    let limit_suffix = if hit_limit { " · LIMIT" } else { "" };
    let hud_txt = format!(
        "{edge_tag} {} ({sign}{}f · {:.2}s){kf_suffix}{limit_suffix}",
        format_timecode(eff_time, true),
        delta_f.unsigned_abs(),
        seg_dur,
    );
    let galley = painter.layout_no_wrap(hud_txt, FontId::monospace(10.5), theme::TEXT_PRIMARY);
    let pill_w = galley.size().x + 14.0;
    let pill_h = 19.0_f32;
    let pill_x = (px - pill_w * 0.5).clamp(
        rect.left() + 4.0,
        (rect.right() - pill_w - 4.0).max(rect.left() + 4.0),
    );
    let pill_rect = Rect::from_min_size(
        Pos2::new(pill_x, ruler_rect.top() + 2.0),
        Vec2::new(pill_w, pill_h),
    );
    painter.rect_filled(
        pill_rect,
        CornerRadius::same(theme::RADIUS_SM),
        Color32::from_rgb(0x0F, 0x17, 0x2A),
    );
    painter.rect_stroke(
        pill_rect,
        CornerRadius::same(theme::RADIUS_SM),
        Stroke::new(1.5_f32, guide_col),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        Pos2::new(
            pill_rect.left() + 7.0,
            pill_rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        theme::TEXT_PRIMARY,
    );
}
