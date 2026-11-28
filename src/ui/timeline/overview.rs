use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};

use crate::core::models::{ChapterInfo, CutMode, Segment};
use crate::core::timecode::format_timecode;
use crate::theme;

use super::{DragMode, TimelineAction, TimelineState};

impl TimelineState {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn show_overview(
        &mut self,
        ui: &mut egui::Ui,
        avail_w: f32,
        duration: f64,
        playhead_sec: f64,
        cut_mode: CutMode,
        segments: &[Segment],
        chapters: &[ChapterInfo],
        actions: &mut Vec<TimelineAction>,
    ) {
        let content_w = avail_w * self.zoom;
        let max_scroll = (content_w - avail_w).max(0.0);
        // Minimum meaningful scrub delta (1 pixel of overview width, clamped to [0.015s, 0.06s])
        let ov_min_dt = (duration.max(0.0) / f64::from(avail_w)).clamp(0.015, 0.06);

        // 1. UPPER 22px FULL-MOVIE OVERVIEW RIBBON (process input FIRST, then paint)
        let (ov_rect, ov_resp) =
            ui.allocate_exact_size(Vec2::new(avail_w, 22.0), Sense::click_and_drag());

        if duration > 0.0 {
            if (ov_resp.drag_started() || ov_resp.dragged())
                && let Some(pos) = ov_resp.interact_pointer_pos()
            {
                let frac = f64::from((pos.x - ov_rect.left()) / avail_w).clamp(0.0, 1.0);
                let t = frac * duration;
                self.manual_pan_hold = false;
                self.drag_mode = DragMode::OverviewTeleport;
                self.scroll_x = ((frac as f32) * content_w - avail_w * 0.5)
                    .clamp(0.0, max_scroll)
                    .round();
                self.scrub_preview_sec = Some(t);
                self.settle_target = None;
                self.emit_scrub_if_changed(t, ov_min_dt, false, actions);
                ui.ctx().request_repaint();
            } else if ov_resp.drag_stopped() && self.drag_mode == DragMode::OverviewTeleport {
                if let Some(t) = self.scrub_preview_sec.take() {
                    self.commit_exact_seek(t, actions);
                }
                self.drag_mode = DragMode::None;
                ui.ctx().request_repaint();
            } else if ov_resp.clicked()
                && let Some(pos) = ov_resp.interact_pointer_pos()
            {
                let frac = f64::from((pos.x - ov_rect.left()) / avail_w).clamp(0.0, 1.0);
                let t = frac * duration;
                self.manual_pan_hold = false;
                self.scroll_x = ((frac as f32) * content_w - avail_w * 0.5)
                    .clamp(0.0, max_scroll)
                    .round();
                self.commit_exact_seek(t, actions);
                ui.ctx().request_repaint();
            }
        }

        // Paint Overview Ribbon using the freshly updated `eff_time` & `self.scroll_x` (zero lag)
        let ov_eff_time = self.effective_time(playhead_sec);
        let ov_painter = ui.painter_at(ov_rect);
        ov_painter.rect_filled(ov_rect, 0.0, theme::BG_TIMELINE_OV);
        ov_painter.line_segment(
            [ov_rect.left_top(), ov_rect.right_top()],
            Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
        );

        if duration > 0.0 {
            for seg in segments {
                let x1 =
                    ov_rect.left() + ((seg.start_sec / duration).clamp(0.0, 1.0) as f32) * avail_w;
                let x2 =
                    ov_rect.left() + ((seg.end_sec / duration).clamp(0.0, 1.0) as f32) * avail_w;
                let col = if cut_mode == CutMode::Cut {
                    theme::CUT_DANGER
                } else {
                    theme::parse_hex_color(&seg.color)
                };
                let alpha = if seg.enabled { 230 } else { 75 };
                let bar = Rect::from_min_max(
                    Pos2::new(x1, ov_rect.top() + 4.0),
                    Pos2::new(x2.max(x1 + 2.0), ov_rect.bottom() - 4.0),
                );
                ov_painter.rect_filled(
                    bar,
                    2.0,
                    Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), alpha),
                );
            }

            // Chapter ticks on overview ribbon (always full-movie 0..duration)
            let ch_col = Color32::from_rgba_unmultiplied(0xF5, 0x9E, 0x0B, 165);
            for ch in chapters {
                let cx =
                    ov_rect.left() + ((ch.start_sec / duration).clamp(0.0, 1.0) as f32) * avail_w;
                ov_painter.line_segment(
                    [
                        Pos2::new(cx, ov_rect.top() + 2.0),
                        Pos2::new(cx, ov_rect.bottom() - 2.0),
                    ],
                    Stroke::new(1.0_f32, ch_col),
                );
            }

            // Active zoom viewport bracket + dimmed outside-viewport scrim
            let vp_l = ov_rect.left() + (self.scroll_x / content_w) * avail_w;
            let vp_w = (avail_w / content_w).clamp(0.018, 1.0) * avail_w;
            let vp_r = (vp_l + vp_w).min(ov_rect.right());
            let vp_rect = Rect::from_min_max(
                Pos2::new(vp_l, ov_rect.top() + 2.0),
                Pos2::new(vp_r, ov_rect.bottom() - 2.0),
            );
            if self.zoom > 1.01 {
                let scrim = Color32::from_rgba_unmultiplied(5, 6, 9, 168);
                if vp_l > ov_rect.left() {
                    ov_painter.rect_filled(
                        Rect::from_min_max(ov_rect.min, Pos2::new(vp_l, ov_rect.bottom())),
                        0.0,
                        scrim,
                    );
                }
                if vp_r < ov_rect.right() {
                    ov_painter.rect_filled(
                        Rect::from_min_max(Pos2::new(vp_r, ov_rect.top()), ov_rect.max),
                        0.0,
                        scrim,
                    );
                }
                ov_painter.rect_filled(
                    vp_rect,
                    2.0,
                    Color32::from_rgba_unmultiplied(255, 255, 255, 24),
                );
                ov_painter.rect_stroke(
                    vp_rect,
                    2.0,
                    Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 225)),
                    egui::StrokeKind::Inside,
                );
            } else {
                ov_painter.rect_stroke(
                    vp_rect,
                    1.0,
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 65)),
                    egui::StrokeKind::Inside,
                );
            }

            // Overview playhead (always synced with lower detail timeline)
            let ph_x = ov_rect.left() + ((ov_eff_time / duration).clamp(0.0, 1.0) as f32) * avail_w;
            ov_painter.line_segment(
                [
                    Pos2::new(ph_x, ov_rect.top() + 2.0),
                    Pos2::new(ph_x, ov_rect.bottom()),
                ],
                Stroke::new(1.8_f32, theme::PLAYHEAD),
            );
            ov_painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(ph_x - 3.5, ov_rect.top() + 1.0),
                    Pos2::new(ph_x + 3.5, ov_rect.top() + 1.0),
                    Pos2::new(ph_x, ov_rect.top() + 5.0),
                ],
                theme::PLAYHEAD,
                Stroke::NONE,
            ));
        }
        ov_painter.line_segment(
            [ov_rect.left_bottom(), ov_rect.right_bottom()],
            Stroke::new(1.0_f32, theme::BORDER_STRONG),
        );
        if ov_resp.has_focus() {
            ov_painter.rect_stroke(
                ov_rect,
                0.0,
                Stroke::new(1.5_f32, theme::FOCUS_RING),
                egui::StrokeKind::Inside,
            );
        }
        ov_resp.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Slider,
                duration > 0.0,
                format!("Overview timeline, {}", format_timecode(ov_eff_time, false)),
            )
        });
        theme::tooltip(
            ov_resp,
            "Overview Ribbon (100% fit): click or drag anywhere to jump across the full video",
            None,
        );
    }
}
