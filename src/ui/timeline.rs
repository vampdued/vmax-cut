//! DaVinci Resolve Cut Page-Style Dual-Scale Timeline:
//! - Upper 22 px Full-Movie Overview Ribbon (permanently 100%-fit, never zooms; dimmed outside-viewport
//!   scrim + bright draggable viewport bracket + free playhead)
//! - Lower 68 px Detail & Trim Track (24 px ruler + 44 px segment/chapter lane; zero-frame-lag input
//!   handling before paint, deduplicated scrub transactions, post-release settle hold, pixel-snapped
//!   panning so scrubbing never jitters the bottom timeline)

use std::collections::HashSet;
use std::time::{Duration, Instant};

use egui::{Align2, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, Sense, Stroke, Vec2};

use crate::core::models::{ChapterInfo, CutMode, Segment};

use crate::core::timecode::{
    SnapDirection, clamp_time, format_timecode, min_frame_duration, quantize_to_frame,
    seconds_to_frame, snap_to_nearest_keyframe,
};
use crate::theme;

const SETTLE_HOLD_MS: u64 = 220;

#[derive(Debug, Clone)]
pub enum TimelineAction {
    PausePlayback,
    SeekScrub {
        time_sec: f64,
        exact_intra_gop: bool,
    },
    SeekExact(f64),
    SelectSegment {
        uid: String,
        additive: bool,
        range: bool,
    },
    TrimDragStarted {
        uid: String,
        is_start: bool,
        time_sec: f64,
    },
    TrimDragEnded,
    TrimSegment {
        uid: String,
        start_sec: f64,
        end_sec: f64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DragMode {
    None,
    Scrub,
    RulerPan,
    OverviewTeleport,
    TrimStart(String),
    TrimEnd(String),
}

pub struct TimelineState {
    pub zoom: f32,
    pub scroll_x: f32,
    last_view_w: f32,
    manual_pan_hold: bool,
    drag_mode: DragMode,
    drag_start_x: f32,
    drag_start_scroll_x: f32,
    scrub_dragged: bool,
    scrub_preview_sec: Option<f64>,
    settle_target: Option<(f64, Instant)>,
    last_scrub_dispatched: Option<f64>,
    trim_preview: Option<(String, f64, f64)>,
    trim_origin_edge_sec: f64,
    trim_snapped_kf: Option<f64>,
    trim_hit_limit: bool,
    last_drag_sample: Option<(f32, Instant)>,
    drag_speed_fps: f64,
    saved_toggle_zoom: Option<f32>,
}

impl Default for TimelineState {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            scroll_x: 0.0,
            last_view_w: 800.0,
            manual_pan_hold: false,
            drag_mode: DragMode::None,
            drag_start_x: 0.0,
            drag_start_scroll_x: 0.0,
            scrub_dragged: false,
            scrub_preview_sec: None,
            settle_target: None,
            last_scrub_dispatched: None,
            trim_preview: None,
            trim_origin_edge_sec: 0.0,
            trim_snapped_kf: None,
            trim_hit_limit: false,
            last_drag_sample: None,
            drag_speed_fps: 0.0,
            saved_toggle_zoom: None,
        }
    }
}

impl TimelineState {
    pub fn max_zoom_for(duration: f64) -> f32 {
        if duration <= 0.0 {
            1.0
        } else {
            ((duration / 6.0) as f32).clamp(8.0, 240.0)
        }
    }

    /// Initializes the Lower Detail Timeline to a useful magnified working window on media open
    /// so the Upper Overview and Lower Detail timelines immediately serve distinct scales.
    pub fn init_detail_zoom(&mut self, duration: f64) {
        if duration <= 25.0 {
            self.zoom = 1.0;
        } else {
            let target_window_sec = if duration <= 120.0 { 24.0 } else { 30.0 };
            let max_z = Self::max_zoom_for(duration);
            self.zoom = ((duration / target_window_sec) as f32).clamp(2.0, max_z);
        }
        self.scroll_x = 0.0;
        self.manual_pan_hold = false;
        self.settle_target = None;
        self.last_scrub_dispatched = None;
    }

    pub fn zoom_by_anchored(&mut self, factor: f32, duration: f64, anchor_time: f64) {
        let max_z = Self::max_zoom_for(duration);
        self.set_zoom_anchored(
            (self.zoom * factor).clamp(1.0, max_z),
            duration,
            anchor_time,
        );
    }

    pub fn set_zoom_anchored(&mut self, new_zoom: f32, duration: f64, anchor_time: f64) {
        let max_z = Self::max_zoom_for(duration);
        let clamped_z = new_zoom.clamp(1.0, max_z);
        if duration <= 0.0 || self.last_view_w <= 1.0 {
            self.zoom = clamped_z;
            self.scroll_x = 0.0;
            return;
        }
        let old_content_w = self.last_view_w * self.zoom;
        let anchor_frac = (anchor_time / duration).clamp(0.0, 1.0) as f32;
        let anchor_screen_offset = (anchor_frac * old_content_w - self.scroll_x)
            .clamp(self.last_view_w * 0.08, self.last_view_w * 0.92);

        self.zoom = clamped_z;
        let new_content_w = self.last_view_w * self.zoom;
        let max_scroll = (new_content_w - self.last_view_w).max(0.0);
        self.scroll_x = (anchor_frac * new_content_w - anchor_screen_offset)
            .clamp(0.0, max_scroll)
            .round();
        self.manual_pan_hold = false;
    }

    pub fn is_dragging(&self) -> bool {
        !matches!(self.drag_mode, DragMode::None)
    }

    /// Configure a deterministic active endpoint trim drag for `vmax-cut-shots` captures.
    pub fn set_demo_trim_drag(
        &mut self,
        active: Option<(String, bool, f64, f64, f64, bool)>,
    ) {
        match active {
            Some((uid, is_start, seg_start, seg_end, origin_sec, hit_limit)) => {
                let live_sec = if is_start { seg_start } else { seg_end };
                self.drag_mode = if is_start {
                    DragMode::TrimStart(uid.clone())
                } else {
                    DragMode::TrimEnd(uid.clone())
                };
                self.trim_preview = Some((uid, seg_start, seg_end));
                self.trim_origin_edge_sec = origin_sec;
                self.scrub_preview_sec = Some(live_sec);
                self.trim_hit_limit = hit_limit;
                self.trim_snapped_kf = None;
            }
            None => {
                self.drag_mode = DragMode::None;
                self.trim_preview = None;
                self.scrub_preview_sec = None;
                self.trim_hit_limit = false;
                self.trim_snapped_kf = None;
            }
        }
    }

    pub fn reset_zoom(&mut self) {
        self.zoom = 1.0;
        self.scroll_x = 0.0;
        self.manual_pan_hold = false;
        self.settle_target = None;
        self.last_scrub_dispatched = None;
    }

    /// DaVinci Resolve `Shift+Z` zoom toggle: switches between 100% Fit and the prior detail zoom.
    pub fn toggle_fit_zoom(&mut self, duration: f64, anchor_time: f64) {
        if self.zoom > 1.01 {
            self.saved_toggle_zoom = Some(self.zoom);
            self.reset_zoom();
        } else {
            let max_z = Self::max_zoom_for(duration);
            let default_detail = if duration <= 25.0 {
                2.0
            } else {
                ((duration / 30.0) as f32).clamp(2.0, max_z)
            };
            let target_z = self
                .saved_toggle_zoom
                .unwrap_or(default_detail)
                .clamp(1.5, max_z);
            self.set_zoom_anchored(target_z, duration, anchor_time);
        }
    }

    pub fn resume_auto_scroll(&mut self) {
        self.manual_pan_hold = false;
    }

    /// Paged Follow: keeps the timeline rock-steady while playing and flips
    /// forward one page when the playhead nears ~92% of the right edge.
    pub fn follow_time(&mut self, time_sec: f64, _prev_sec: f64, duration: f64) {
        if self.manual_pan_hold || self.zoom <= 1.01 || duration <= 0.0 {
            return;
        }
        let content_w = self.last_view_w * self.zoom;
        let max_scroll = (content_w - self.last_view_w).max(0.0);
        let x = ((time_sec / duration).clamp(0.0, 1.0) as f32) * content_w;
        if x < self.scroll_x || x > self.scroll_x + self.last_view_w * 0.92 {
            self.scroll_x = (x - self.last_view_w * 0.08).clamp(0.0, max_scroll).round();
        }
    }

    pub fn ensure_time_visible(&mut self, time_sec: f64, duration: f64) {
        self.manual_pan_hold = false;
        if self.zoom <= 1.01 || duration <= 0.0 {
            self.scroll_x = 0.0;
            return;
        }
        let content_w = self.last_view_w * self.zoom;
        let max_scroll = (content_w - self.last_view_w).max(0.0);
        let x = ((time_sec / duration).clamp(0.0, 1.0) as f32) * content_w;
        if x < self.scroll_x || x > self.scroll_x + self.last_view_w * 0.92 {
            self.scroll_x = (x - self.last_view_w * 0.2).clamp(0.0, max_scroll).round();
        }
    }

    pub fn ensure_range_visible(&mut self, start_sec: f64, end_sec: f64, duration: f64) {
        self.manual_pan_hold = false;
        if self.zoom <= 1.01 || duration <= 0.0 {
            self.scroll_x = 0.0;
            return;
        }
        let content_w = self.last_view_w * self.zoom;
        let max_scroll = (content_w - self.last_view_w).max(0.0);
        let mid_x = (((start_sec + end_sec) * 0.5 / duration).clamp(0.0, 1.0) as f32) * content_w;
        self.scroll_x = (mid_x - self.last_view_w * 0.5)
            .clamp(0.0, max_scroll)
            .round();
    }

    pub fn effective_time(&self, playhead_sec: f64) -> f64 {
        if let Some(t) = self.scrub_preview_sec {
            return t;
        }
        if let Some((t, started)) = self.settle_target
            && started.elapsed() < Duration::from_millis(SETTLE_HOLD_MS)
            && (playhead_sec - t).abs() > 0.05
        {
            return t;
        }
        playhead_sec
    }

    /// Returns the currently visible `[start_sec, end_sec]` window on the lower detail timeline.
    pub fn visible_time_range(&self, duration: f64) -> Option<(f64, f64)> {
        if duration <= 0.0 || self.last_view_w <= 1.0 {
            return None;
        }
        let content_w = self.last_view_w * self.zoom;
        if content_w <= 0.0 {
            return None;
        }
        let start = f64::from((self.scroll_x / content_w).clamp(0.0, 1.0)) * duration;
        let end =
            f64::from(((self.scroll_x + self.last_view_w) / content_w).clamp(0.0, 1.0)) * duration;
        Some((start, end))
    }

    pub fn is_scrubbing(&self) -> bool {
        matches!(
            self.drag_mode,
            DragMode::Scrub
                | DragMode::OverviewTeleport
                | DragMode::TrimStart(_)
                | DragMode::TrimEnd(_)
        )
    }

    fn emit_scrub_if_changed(
        &mut self,
        t: f64,
        min_dt: f64,
        exact_intra_gop: bool,
        actions: &mut Vec<TimelineAction>,
    ) {
        let should_send = match self.last_scrub_dispatched {
            Some(prev) => (t - prev).abs() >= min_dt,
            None => true,
        };
        if should_send {
            self.last_scrub_dispatched = Some(t);
            actions.push(TimelineAction::SeekScrub {
                time_sec: t,
                exact_intra_gop,
            });
        }
    }

    fn commit_exact_seek(&mut self, t: f64, actions: &mut Vec<TimelineAction>) {
        self.scrub_preview_sec = None;
        self.last_scrub_dispatched = None;
        self.settle_target = Some((t, Instant::now()));
        actions.push(TimelineAction::SeekExact(t));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        duration: f64,
        playhead_sec: f64,
        is_playing: bool,
        cut_mode: CutMode,
        segments: &[Segment],
        selected_uids: &HashSet<String>,
        pending_in: Option<f64>,
        chapters: &[ChapterInfo],
        keyframes: &[f64],
        snap_keyframes_active: bool,
        fps: f64,
    ) -> Vec<TimelineAction> {
        let mut actions = Vec::new();
        ui.spacing_mut().item_spacing.y = 0.0;
        let avail_w = ui.available_width().max(200.0);
        self.last_view_w = avail_w;

        // Clear settle hold once mpv actually reaches the target frame (not 50 ms!) or timeout elapses
        let frame_tol = if fps > 0.0 {
            (0.25 / fps).min(0.01)
        } else {
            0.008
        };
        if let Some((t, started)) = self.settle_target
            && (started.elapsed() >= Duration::from_millis(SETTLE_HOLD_MS)
                || (playhead_sec - t).abs() <= frame_tol)
        {
            self.settle_target = None;
        }

        let content_w = avail_w * self.zoom;
        let max_scroll = (content_w - avail_w).max(0.0);
        self.scroll_x = self.scroll_x.clamp(0.0, max_scroll);

        if is_playing && !self.is_scrubbing() && self.settle_target.is_none() {
            self.follow_time(playhead_sec, playhead_sec, duration);
        }

        // Minimum meaningful scrub delta (1 pixel of overview width, clamped to [0.015s, 0.06s])
        let ov_min_dt = (duration.max(0.0) / f64::from(avail_w)).clamp(0.015, 0.06);

        // ------------------------------------------------------------
        // 1. UPPER 22px FULL-MOVIE OVERVIEW RIBBON (process input FIRST, then paint)
        // ------------------------------------------------------------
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
                self.emit_scrub_if_changed(t, ov_min_dt, false, &mut actions);
                ui.ctx().request_repaint();
            } else if ov_resp.drag_stopped() && self.drag_mode == DragMode::OverviewTeleport {
                if let Some(t) = self.scrub_preview_sec.take() {
                    self.commit_exact_seek(t, &mut actions);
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
                self.commit_exact_seek(t, &mut actions);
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

        // ------------------------------------------------------------
        // 2. LOWER 68px DETAIL & TRIM TIMELINE (process input FIRST, then paint)
        // ------------------------------------------------------------
        let detail_h = 68.0_f32;
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(avail_w, detail_h), Sense::click_and_drag());
        let ruler_rect = Rect::from_min_size(rect.min, Vec2::new(avail_w, 24.0));
        let lane_rect = Rect::from_min_max(Pos2::new(rect.left(), ruler_rect.bottom()), rect.max);

        // Wheel zoom (Ctrl+Wheel, Alt+Wheel, or trackpad pinch — cursor-anchored) & horizontal pan
        if resp.hovered() && duration > 0.0 {
            let (scroll_delta, zoom_delta, ctrl_held, alt_held, shift_held) = ui.input(|i| {
                (
                    i.smooth_scroll_delta,
                    i.zoom_delta(),
                    i.modifiers.ctrl || i.modifiers.command,
                    i.modifiers.alt,
                    i.modifiers.shift,
                )
            });
            let cur_content_w = avail_w * self.zoom;
            let cursor_anchor = resp
                .hover_pos()
                .filter(|_| cur_content_w > 0.0)
                .map(|p| {
                    let frac = f64::from((p.x - rect.left() + self.scroll_x) / cur_content_w)
                        .clamp(0.0, 1.0);
                    frac * duration
                })
                .unwrap_or_else(|| self.effective_time(playhead_sec));

            if (zoom_delta - 1.0).abs() > 0.01 {
                self.zoom_by_anchored(zoom_delta, duration, cursor_anchor);
            } else if (ctrl_held || alt_held) && scroll_delta.y.abs() > 0.1 {
                let factor = if scroll_delta.y > 0.0 { 1.25 } else { 0.8 };
                self.zoom_by_anchored(factor, duration, cursor_anchor);
            } else if self.zoom > 1.01 {
                let base_pan = if scroll_delta.x.abs() > 0.1 {
                    -scroll_delta.x
                } else {
                    -scroll_delta.y
                };
                let pan = if shift_held { base_pan * 2.5 } else { base_pan };
                if pan.abs() > 0.1 {
                    let cur_max_scroll = (avail_w * self.zoom - avail_w).max(0.0);
                    self.scroll_x = (self.scroll_x + pan).clamp(0.0, cur_max_scroll).round();
                    self.manual_pan_hold = true;
                }
            }
        }

        // Pointer interactions on Lower Detail Timeline BEFORE painting (zero 1-frame lag)
        if duration > 0.0 {
            let pre_content_w = avail_w * self.zoom;
            let pre_max_scroll = (pre_content_w - avail_w).max(0.0);
            self.scroll_x = self.scroll_x.clamp(0.0, pre_max_scroll);
            let pre_scroll = self.scroll_x;
            let sec_per_px = if pre_content_w > 0.0 {
                duration / f64::from(pre_content_w)
            } else {
                0.05
            };
            let frames_per_px = if fps > 0.0 { sec_per_px * fps } else { 1.0 };
            let zoomed_tight = frames_per_px <= 0.5;
            let frame_min_dt = if fps > 0.0 { 0.45 / fps } else { 0.01 };
            let detail_min_dt = if zoomed_tight {
                frame_min_dt
            } else {
                sec_per_px.clamp(0.01, 0.05)
            };
            let min_seg_dur = min_frame_duration(fps);

            let pre_time_to_x = |t: f64| -> f32 {
                let frac = (t / duration).clamp(0.0, 1.0) as f32;
                rect.left() + frac * pre_content_w - pre_scroll
            };
            let pre_x_to_time = |x: f32| -> f64 {
                if pre_content_w <= 0.0 {
                    return 0.0;
                }
                let frac =
                    f64::from((x - rect.left() + pre_scroll) / pre_content_w).clamp(0.0, 1.0);
                frac * duration
            };

            if resp.drag_started()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                self.drag_start_x = pos.x;
                self.drag_start_scroll_x = self.scroll_x;
                self.scrub_dragged = false;
                self.trim_snapped_kf = None;
                self.trim_hit_limit = false;
                self.last_drag_sample = Some((pos.x, Instant::now()));
                self.drag_speed_fps = 0.0;
                let hit_edge = match find_nearest_segment_edge(
                    pos,
                    lane_rect,
                    segments,
                    pre_time_to_x,
                ) {
                    Some((uid, true)) => DragMode::TrimStart(uid),
                    Some((uid, false)) => DragMode::TrimEnd(uid),
                    None => DragMode::None,
                };
                if hit_edge != DragMode::None {
                    if is_playing {
                        actions.push(TimelineAction::PausePlayback);
                    }
                    match &hit_edge {
                        DragMode::TrimStart(uid) => {
                            if let Some(seg) = segments.iter().find(|s| &s.uid == uid) {
                                self.trim_origin_edge_sec = seg.start_sec;
                                self.trim_preview = Some((uid.clone(), seg.start_sec, seg.end_sec));
                                self.scrub_preview_sec = Some(seg.start_sec);
                                self.settle_target = None;
                                self.last_scrub_dispatched = Some(seg.start_sec);
                                actions.push(TimelineAction::TrimDragStarted {
                                    uid: uid.clone(),
                                    is_start: true,
                                    time_sec: seg.start_sec,
                                });
                                actions.push(TimelineAction::SeekExact(seg.start_sec));
                            }
                        }
                        DragMode::TrimEnd(uid) => {
                            if let Some(seg) = segments.iter().find(|s| &s.uid == uid) {
                                self.trim_origin_edge_sec = seg.end_sec;
                                self.trim_preview = Some((uid.clone(), seg.start_sec, seg.end_sec));
                                self.scrub_preview_sec = Some(seg.end_sec);
                                self.settle_target = None;
                                self.last_scrub_dispatched = Some(seg.end_sec);
                                actions.push(TimelineAction::TrimDragStarted {
                                    uid: uid.clone(),
                                    is_start: false,
                                    time_sec: seg.end_sec,
                                });
                                actions.push(TimelineAction::SeekExact(seg.end_sec));
                            }
                        }
                        _ => {}
                    }
                    self.drag_mode = hit_edge;
                } else if ruler_rect.contains(pos) && self.zoom > 1.01 {
                    self.drag_mode = DragMode::RulerPan;
                    self.manual_pan_hold = true;
                } else {
                    self.drag_mode = DragMode::Scrub;
                    let t = pre_x_to_time(pos.x);
                    self.scrub_preview_sec = Some(t);
                    self.settle_target = None;
                    self.last_scrub_dispatched = Some(t);
                    actions.push(TimelineAction::SeekExact(t));
                }
            } else if resp.dragged()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                let now = Instant::now();
                if let Some((prev_x, prev_t)) = self.last_drag_sample {
                    let dt = now.duration_since(prev_t).as_secs_f64().max(0.004);
                    let dx = (pos.x - prev_x).abs();
                    let inst_fps = (f64::from(dx) * sec_per_px * fps.max(1.0)) / dt;
                    self.drag_speed_fps = self.drag_speed_fps * 0.6 + inst_fps * 0.4;
                }
                self.last_drag_sample = Some((pos.x, now));
                // Velocity-adaptive seeking: fast drags use keyframe seeks (30-60 fps GPU);
                // slow precision drags when zoomed tight (>= 2 px/frame) use exact seeks.
                let exact_scrub = zoomed_tight && self.drag_speed_fps <= 35.0;
                let t = clamp_time(pre_x_to_time(pos.x), duration);
                match self.drag_mode.clone() {
                    DragMode::RulerPan => {
                        let dx = pos.x - self.drag_start_x;
                        self.scroll_x = (self.drag_start_scroll_x - dx)
                            .clamp(0.0, pre_max_scroll)
                            .round();
                        self.manual_pan_hold = true;
                    }
                    DragMode::Scrub => {
                        if (pos.x - self.drag_start_x).abs() >= 3.0 {
                            self.scrub_dragged = true;
                        }
                        let qt = if exact_scrub {
                            quantize_to_frame(t, duration, fps)
                        } else {
                            t
                        };
                        self.scrub_preview_sec = Some(qt);
                        self.settle_target = None;
                        if self.scrub_dragged {
                            self.emit_scrub_if_changed(
                                qt,
                                detail_min_dt,
                                exact_scrub,
                                &mut actions,
                            );
                        }
                        ui.ctx().request_repaint();
                    }
                    DragMode::TrimStart(uid) => {
                        if self.zoom > 1.01 {
                            if pos.x < rect.left() + 18.0 {
                                self.scroll_x =
                                    (self.scroll_x - 8.0).clamp(0.0, pre_max_scroll).round();
                                self.manual_pan_hold = true;
                            } else if pos.x > rect.right() - 18.0 {
                                self.scroll_x =
                                    (self.scroll_x + 8.0).clamp(0.0, pre_max_scroll).round();
                                self.manual_pan_hold = true;
                            }
                        }
                        let raw_trim_t = if pre_content_w > 0.0 {
                            let frac =
                                f64::from((pos.x - rect.left() + self.scroll_x) / pre_content_w)
                                    .clamp(0.0, 1.0);
                            clamp_time(frac * duration, duration)
                        } else {
                            t
                        };
                        let mut trim_t = quantize_to_frame(raw_trim_t, duration, fps);
                        self.trim_snapped_kf = None;
                        if snap_keyframes_active && !keyframes.is_empty() && pre_content_w > 0.0 {
                            let snap_tol_sec = (8.0 / f64::from(pre_content_w)) * duration;
                            let snapped = snap_to_nearest_keyframe(
                                raw_trim_t,
                                keyframes,
                                Some(snap_tol_sec),
                                SnapDirection::Nearest,
                            );
                            if keyframes
                                .binary_search_by(|kf| kf.total_cmp(&snapped))
                                .is_ok()
                                && (snapped - raw_trim_t).abs() <= snap_tol_sec + 1e-6
                            {
                                trim_t = snapped;
                                self.trim_snapped_kf = Some(snapped);
                            }
                        }
                        if let Some(seg) = segments.iter().find(|s| s.uid == uid) {
                            let max_s = (seg.end_sec - min_seg_dur).max(0.0);
                            let s_clamped = trim_t.clamp(0.0, max_s);
                            self.trim_hit_limit = (s_clamped - trim_t).abs() > 1e-4;
                            self.trim_preview = Some((uid, s_clamped, seg.end_sec));
                            self.scrub_preview_sec = Some(s_clamped);
                            self.settle_target = None;
                            self.emit_scrub_if_changed(
                                s_clamped,
                                detail_min_dt,
                                exact_scrub,
                                &mut actions,
                            );
                            ui.ctx().request_repaint();
                        }
                    }
                    DragMode::TrimEnd(uid) => {
                        if self.zoom > 1.01 {
                            if pos.x < rect.left() + 18.0 {
                                self.scroll_x =
                                    (self.scroll_x - 8.0).clamp(0.0, pre_max_scroll).round();
                                self.manual_pan_hold = true;
                            } else if pos.x > rect.right() - 18.0 {
                                self.scroll_x =
                                    (self.scroll_x + 8.0).clamp(0.0, pre_max_scroll).round();
                                self.manual_pan_hold = true;
                            }
                        }
                        let raw_trim_t = if pre_content_w > 0.0 {
                            let frac =
                                f64::from((pos.x - rect.left() + self.scroll_x) / pre_content_w)
                                    .clamp(0.0, 1.0);
                            clamp_time(frac * duration, duration)
                        } else {
                            t
                        };
                        let trim_t = quantize_to_frame(raw_trim_t, duration, fps);
                        if let Some(seg) = segments.iter().find(|s| s.uid == uid) {
                            let min_e = (seg.start_sec + min_seg_dur).min(duration);
                            let e_clamped = trim_t.clamp(min_e, duration);
                            self.trim_hit_limit = (e_clamped - trim_t).abs() > 1e-4;
                            self.trim_preview = Some((uid, seg.start_sec, e_clamped));
                            self.scrub_preview_sec = Some(e_clamped);
                            self.settle_target = None;
                            self.emit_scrub_if_changed(
                                e_clamped,
                                detail_min_dt,
                                exact_scrub,
                                &mut actions,
                            );
                            ui.ctx().request_repaint();
                        }
                    }
                    DragMode::None | DragMode::OverviewTeleport => {}
                }
            } else if resp.drag_stopped() {
                match self.drag_mode.clone() {
                    DragMode::Scrub => {
                        if let Some(t) = self.scrub_preview_sec.take() {
                            self.commit_exact_seek(t, &mut actions);
                        }
                        ui.ctx().request_repaint();
                    }
                    DragMode::TrimStart(_) => {
                        if let Some((uid, s, e)) = self.trim_preview.take() {
                            actions.push(TimelineAction::TrimSegment {
                                uid,
                                start_sec: s,
                                end_sec: e,
                            });
                            self.commit_exact_seek(s, &mut actions);
                        }
                        actions.push(TimelineAction::TrimDragEnded);
                        ui.ctx().request_repaint();
                    }
                    DragMode::TrimEnd(_) => {
                        if let Some((uid, s, e)) = self.trim_preview.take() {
                            actions.push(TimelineAction::TrimSegment {
                                uid,
                                start_sec: s,
                                end_sec: e,
                            });
                            self.commit_exact_seek(e, &mut actions);
                        }
                        actions.push(TimelineAction::TrimDragEnded);
                        ui.ctx().request_repaint();
                    }
                    DragMode::None | DragMode::RulerPan | DragMode::OverviewTeleport => {}
                }
                self.drag_mode = DragMode::None;
                self.trim_snapped_kf = None;
                self.trim_hit_limit = false;
                self.last_drag_sample = None;
                self.drag_speed_fps = 0.0;
            } else if resp.clicked()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                let mut handled = false;
                if lane_rect.contains(pos) {
                    for ch in chapters {
                        let cx = pre_time_to_x(ch.start_sec);
                        if (pos.x - cx).abs() <= 6.0 && (pos.y - lane_rect.top()) <= 14.0 {
                            self.commit_exact_seek(ch.start_sec, &mut actions);
                            handled = true;
                            break;
                        }
                    }
                }
                if !handled {
                    let t = pre_x_to_time(pos.x);
                    let (ctrl, shift) =
                        ui.input(|i| (i.modifiers.ctrl || i.modifiers.command, i.modifiers.shift));
                    if lane_rect.contains(pos)
                        && let Some(seg) =
                            segments.iter().find(|s| t >= s.start_sec && t <= s.end_sec)
                    {
                        actions.push(TimelineAction::SelectSegment {
                            uid: seg.uid.clone(),
                            additive: ctrl,
                            range: shift,
                        });
                    }
                    self.commit_exact_seek(t, &mut actions);
                }
            }
        }

        // Snapshot final scroll/content/time metrics AFTER all input handling for jitter-free paint
        let content_w = avail_w * self.zoom;
        let max_scroll = (content_w - avail_w).max(0.0);
        self.scroll_x = self.scroll_x.clamp(0.0, max_scroll);
        let scroll_x = self.scroll_x;
        let eff_time = self.effective_time(playhead_sec);

        let painter = ui.painter_at(rect);
        painter.rect_filled(ruler_rect, 0.0, theme::BG_TIMELINE_RULER);
        painter.rect_filled(lane_rect, 0.0, theme::BG_TIMELINE_LANE);
        painter.line_segment(
            [ruler_rect.left_bottom(), ruler_rect.right_bottom()],
            Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
        );
        painter.line_segment(
            [rect.left_bottom(), rect.right_bottom()],
            Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
        );

        let time_to_x = |t: f64, r: Rect| -> f32 {
            if duration <= 0.0 {
                return r.left();
            }
            let frac = (t / duration).clamp(0.0, 1.0) as f32;
            r.left() + frac * content_w - scroll_x
        };
        let x_to_time = |x: f32, r: Rect| -> f64 {
            if duration <= 0.0 || content_w <= 0.0 {
                return 0.0;
            }
            let frac = f64::from((x - r.left() + scroll_x) / content_w).clamp(0.0, 1.0);
            frac * duration
        };

        if duration > 0.0 {
            // Hover, mouse-down lock, and cursor feedback for edge trimming and ruler panning
            let hovered_edge = if self.drag_mode == DragMode::None {
                resp.hover_pos().and_then(|pos| {
                    find_nearest_segment_edge(pos, lane_rect, segments, |t| time_to_x(t, rect))
                })
            } else {
                None
            };
            let pressed_edge = if self.drag_mode == DragMode::None && resp.is_pointer_button_down_on()
            {
                ui.input(|i| i.pointer.interact_pos()).and_then(|pos| {
                    find_nearest_segment_edge(pos, lane_rect, segments, |t| time_to_x(t, rect))
                })
            } else {
                None
            };
            let active_trim_edge: Option<(&str, bool)> = match &self.drag_mode {
                DragMode::TrimStart(uid) => Some((uid.as_str(), true)),
                DragMode::TrimEnd(uid) => Some((uid.as_str(), false)),
                _ => pressed_edge
                    .as_ref()
                    .map(|(uid, is_start)| (uid.as_str(), *is_start)),
            };

            if active_trim_edge.is_some() {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
            } else if self.drag_mode == DragMode::RulerPan {
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            } else if hovered_edge.is_some() {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
            } else if let Some(hover_pos) = resp.hover_pos()
                && ruler_rect.contains(hover_pos)
                && self.zoom > 1.01
            {
                ui.ctx().set_cursor_icon(CursorIcon::Grab);
            }

            // Reserve horizontal clearance around active trim HUD pill so ruler labels never clip
            let trim_hud_avoid_x = if matches!(
                self.drag_mode,
                DragMode::TrimStart(_) | DragMode::TrimEnd(_)
            ) {
                let px = time_to_x(eff_time, rect);
                let est_w = 240.0_f32;
                let lx = (px - est_w * 0.5).clamp(
                    rect.left() + 4.0,
                    (rect.right() - est_w - 4.0).max(rect.left() + 4.0),
                );
                Some((lx - 6.0, lx + est_w + 6.0))
            } else {
                None
            };

            // Timecode ruler ticks (upper half of 24 px ruler so playhead triangle never overlaps)
            let vis_start = x_to_time(rect.left(), rect);
            let vis_end = x_to_time(rect.right(), rect);
            let vis_dur = (vis_end - vis_start).max(0.01);
            let step = pick_ruler_step(vis_dur, avail_w);
            let first_tick = (vis_start / step).floor() * step;
            let mut t = first_tick;
            while t <= vis_end + step {
                let x = time_to_x(t, rect);
                if x >= rect.left() - 2.0 && x <= rect.right() + 2.0 {
                    painter.line_segment(
                        [
                            Pos2::new(x, ruler_rect.bottom() - 5.0),
                            Pos2::new(x, ruler_rect.bottom()),
                        ],
                        Stroke::new(1.0_f32, theme::BORDER_STRONG),
                    );
                    if x <= rect.right() - 56.0 {
                        let lbl_x = (x + 4.0).max(rect.left() + 6.0);
                        let occluded = trim_hud_avoid_x
                            .is_some_and(|(ax1, ax2)| lbl_x + 54.0 >= ax1 && lbl_x <= ax2);
                        if !occluded {
                            painter.text(
                                Pos2::new(lbl_x, ruler_rect.top() + 7.5),
                                Align2::LEFT_CENTER,
                                format_timecode(t.max(0.0), false),
                                FontId::monospace(10.0),
                                theme::TEXT_SECONDARY,
                            );
                        }
                    }
                }
                t += step;
            }

            // Zoomed Keyframe (I-frame) ticks along bottom edge of ruler (visible when window <= 90s)
            if vis_dur <= 90.0 && !keyframes.is_empty() {
                let kf_start_idx = keyframes.partition_point(|&kf| kf < vis_start);
                let kf_tick_col = Color32::from_rgba_unmultiplied(
                    theme::KEYFRAME.r(),
                    theme::KEYFRAME.g(),
                    theme::KEYFRAME.b(),
                    if snap_keyframes_active { 215 } else { 135 },
                );
                for &kf in &keyframes[kf_start_idx..] {
                    if kf > vis_end {
                        break;
                    }
                    let kx = time_to_x(kf, rect);
                    if kx < rect.left() || kx > rect.right() {
                        continue;
                    }
                    let is_snapped = self
                        .trim_snapped_kf
                        .is_some_and(|sk| (sk - kf).abs() < 1e-4);
                    if is_snapped {
                        painter.line_segment(
                            [
                                Pos2::new(kx, ruler_rect.bottom() - 7.0),
                                Pos2::new(kx, lane_rect.bottom()),
                            ],
                            Stroke::new(1.5_f32, theme::KEYFRAME),
                        );
                        painter.circle_filled(
                            Pos2::new(kx, ruler_rect.bottom()),
                            3.0_f32,
                            theme::KEYFRAME,
                        );
                    } else {
                        painter.line_segment(
                            [
                                Pos2::new(kx, ruler_rect.bottom() - 6.0),
                                Pos2::new(kx, ruler_rect.bottom()),
                            ],
                            Stroke::new(1.2_f32, kf_tick_col),
                        );
                    }
                }
            }

            // Segments (strictly clipped text inside seg_rect + crisp edge trim handles)
            for seg in segments {
                let (s_sec, e_sec) = match &self.trim_preview {
                    Some((uid, ps, pe)) if uid == &seg.uid => (*ps, *pe),
                    _ => (seg.start_sec, seg.end_sec),
                };
                let x1 = time_to_x(s_sec, rect);
                let x2 = time_to_x(e_sec, rect);
                if x2 < rect.left() || x1 > rect.right() {
                    continue;
                }
                let cl = x1.max(rect.left());
                let cr = x2.min(rect.right()).max(cl + 3.0);
                let seg_rect = Rect::from_min_max(
                    Pos2::new(cl, lane_rect.top() + 5.0),
                    Pos2::new(cr, lane_rect.bottom() - 5.0),
                );
                let base_col = theme::parse_hex_color(&seg.color);
                let is_sel = selected_uids.contains(&seg.uid);
                let is_cut = cut_mode == CutMode::Cut;
                let fill_alpha: u8 = if !seg.enabled {
                    28
                } else if is_cut {
                    62
                } else {
                    112
                };
                let active_edge_side = active_trim_edge
                    .filter(|(uid, _)| *uid == seg.uid.as_str())
                    .map(|(_, is_start)| is_start);
                let hover_edge_side = hovered_edge
                    .as_ref()
                    .filter(|(uid, _)| uid == &seg.uid)
                    .map(|(_, is_start)| *is_start);
                let trim_accent = if self.trim_hit_limit {
                    theme::CUT_DANGER
                } else {
                    Color32::from_rgb(0xFB, 0xBF, 0x24)
                };

                // Origin ghost band & dashed anchor while actively dragging an endpoint
                if let Some(is_start) = active_edge_side
                    && matches!(
                        self.drag_mode,
                        DragMode::TrimStart(_) | DragMode::TrimEnd(_)
                    )
                {
                    let origin_x = time_to_x(self.trim_origin_edge_sec, rect);
                    let live_x = if is_start { x1 } else { x2 };
                    if (live_x - origin_x).abs() >= 1.0 {
                        let gx1 = origin_x.min(live_x).max(rect.left());
                        let gx2 = origin_x.max(live_x).min(rect.right());
                        if gx2 > gx1 {
                            let shortening = if is_start {
                                live_x > origin_x
                            } else {
                                live_x < origin_x
                            };
                            let (ghost_fill, ghost_stroke) = if shortening {
                                (
                                    Color32::from_rgba_unmultiplied(0xF5, 0x9E, 0x0B, 46),
                                    Color32::from_rgba_unmultiplied(0xF5, 0x9E, 0x0B, 165),
                                )
                            } else {
                                (
                                    Color32::from_rgba_unmultiplied(0x14, 0xB8, 0xA6, 46),
                                    Color32::from_rgba_unmultiplied(0x14, 0xB8, 0xA6, 165),
                                )
                            };
                            let ghost_rect = Rect::from_min_max(
                                Pos2::new(gx1, seg_rect.top()),
                                Pos2::new(gx2, seg_rect.bottom()),
                            );
                            painter.rect_filled(ghost_rect, 0.0, ghost_fill);
                            painter.rect_stroke(
                                ghost_rect,
                                0.0,
                                Stroke::new(1.0_f32, ghost_stroke),
                                egui::StrokeKind::Inside,
                            );
                        }
                    }
                    if origin_x >= rect.left() && origin_x <= rect.right() {
                        let dash_col = Color32::from_rgba_unmultiplied(0xCB, 0xD5, 0xE1, 185);
                        let mut dy = lane_rect.top() + 2.0;
                        while dy < lane_rect.bottom() - 2.0 {
                            let seg_end = (dy + 4.0).min(lane_rect.bottom() - 2.0);
                            painter.line_segment(
                                [Pos2::new(origin_x, dy), Pos2::new(origin_x, seg_end)],
                                Stroke::new(1.2_f32, dash_col),
                            );
                            dy += 7.0;
                        }
                    }
                }

                let border_col = if active_edge_side.is_some() {
                    trim_accent
                } else if is_sel {
                    theme::TEXT_PRIMARY
                } else if is_cut && seg.enabled {
                    theme::CUT_DANGER
                } else {
                    Color32::from_rgba_unmultiplied(
                        base_col.r(),
                        base_col.g(),
                        base_col.b(),
                        if seg.enabled { 235 } else { 90 },
                    )
                };
                painter.rect_filled(
                    seg_rect,
                    CornerRadius::same(theme::RADIUS_SM),
                    Color32::from_rgba_unmultiplied(
                        base_col.r(),
                        base_col.g(),
                        base_col.b(),
                        if active_edge_side.is_some() {
                            fill_alpha.saturating_add(36)
                        } else {
                            fill_alpha
                        },
                    ),
                );
                // Cut Mode non-color cue: diagonal danger hatch pattern clipped inside segment
                if is_cut && seg.enabled && seg_rect.width() > 8.0 {
                    let hatch_painter = ui.painter_at(seg_rect.shrink(1.0));
                    let hatch_col = Color32::from_rgba_unmultiplied(0xFF, 0x45, 0x3A, 115);
                    let h = seg_rect.height();
                    let mut hx = seg_rect.left() - h;
                    while hx < seg_rect.right() + h {
                        hatch_painter.line_segment(
                            [
                                Pos2::new(hx, seg_rect.bottom()),
                                Pos2::new(hx + h, seg_rect.top()),
                            ],
                            Stroke::new(1.2_f32, hatch_col),
                        );
                        hx += 16.0;
                    }
                }
                painter.rect_stroke(
                    seg_rect,
                    CornerRadius::same(theme::RADIUS_SM),
                    Stroke::new(
                        if is_sel || active_edge_side.is_some() {
                            2.0_f32
                        } else {
                            1.0_f32
                        },
                        border_col,
                    ),
                    egui::StrokeKind::Inside,
                );

                // Edge trim handles: idle (2 px), hover (4 px bright), active press/drag (6 px bracket)
                for is_left in [true, false] {
                    let is_active = active_edge_side == Some(is_left);
                    let is_hovered = hover_edge_side == Some(is_left);
                    let edge_x = if is_left {
                        seg_rect.left()
                    } else {
                        seg_rect.right()
                    };
                    if is_active {
                        let bar_rect = if is_left {
                            Rect::from_min_max(
                                Pos2::new(edge_x, seg_rect.top()),
                                Pos2::new(edge_x + 6.0, seg_rect.bottom()),
                            )
                        } else {
                            Rect::from_min_max(
                                Pos2::new(edge_x - 6.0, seg_rect.top()),
                                Pos2::new(edge_x, seg_rect.bottom()),
                            )
                        };
                        painter.rect_filled(bar_rect, 1.5, trim_accent);
                        // Inward top & bottom NLE trim bracket hooks
                        let hook_dx = if is_left { 10.0 } else { -10.0 };
                        painter.line_segment(
                            [
                                Pos2::new(edge_x, seg_rect.top() + 1.0),
                                Pos2::new(edge_x + hook_dx, seg_rect.top() + 1.0),
                            ],
                            Stroke::new(2.5_f32, trim_accent),
                        );
                        painter.line_segment(
                            [
                                Pos2::new(edge_x, seg_rect.bottom() - 1.0),
                                Pos2::new(edge_x + hook_dx, seg_rect.bottom() - 1.0),
                            ],
                            Stroke::new(2.5_f32, trim_accent),
                        );
                        // Tactile dark grip line inside the solid bracket
                        let gx = bar_rect.center().x;
                        painter.line_segment(
                            [
                                Pos2::new(gx, seg_rect.center().y - 6.0),
                                Pos2::new(gx, seg_rect.center().y + 6.0),
                            ],
                            Stroke::new(1.5_f32, Color32::from_rgb(0x0F, 0x17, 0x2A)),
                        );
                    } else if is_hovered {
                        let bar_rect = if is_left {
                            Rect::from_min_max(
                                Pos2::new(edge_x, seg_rect.top() + 2.0),
                                Pos2::new(edge_x + 4.0, seg_rect.bottom() - 2.0),
                            )
                        } else {
                            Rect::from_min_max(
                                Pos2::new(edge_x - 4.0, seg_rect.top() + 2.0),
                                Pos2::new(edge_x, seg_rect.bottom() - 2.0),
                            )
                        };
                        painter.rect_filled(bar_rect, 1.5, Color32::from_rgb(0xFB, 0xBF, 0x24));
                    } else if seg_rect.width() > 14.0 {
                        let handle_col = Color32::from_rgba_unmultiplied(255, 255, 255, 130);
                        let bar_rect = if is_left {
                            Rect::from_min_max(
                                Pos2::new(edge_x + 2.0, seg_rect.top() + 7.0),
                                Pos2::new(edge_x + 4.0, seg_rect.bottom() - 7.0),
                            )
                        } else {
                            Rect::from_min_max(
                                Pos2::new(edge_x - 4.0, seg_rect.top() + 7.0),
                                Pos2::new(edge_x - 2.0, seg_rect.bottom() - 7.0),
                            )
                        };
                        painter.rect_filled(bar_rect, 1.0, handle_col);
                    }
                }

                // Hard-clip mode prefix (+ / × / -) + segment label inside seg_rect
                if seg_rect.width() > 26.0 && !seg.name.is_empty() {
                    let clip_rect = seg_rect.shrink2(Vec2::new(7.0, 0.0));
                    if clip_rect.width() > 12.0 {
                        let seg_painter = ui.painter_at(clip_rect);
                        let label_txt = if !seg.enabled {
                            format!("- {}", seg.name)
                        } else if cut_mode == CutMode::Cut {
                            format!("× {}", seg.name)
                        } else {
                            seg.name.clone()
                        };
                        seg_painter.text(
                            Pos2::new(clip_rect.left(), clip_rect.center().y),
                            Align2::LEFT_CENTER,
                            label_txt,
                            FontId::proportional(11.5),
                            if seg.enabled {
                                theme::TEXT_PRIMARY
                            } else {
                                theme::TEXT_SECONDARY
                            },
                        );
                    }
                }
            }

            // Passive amber Chapter Marker ticks
            let ch_color = theme::CHAPTER_AMBER;
            for ch in chapters {
                let cx = time_to_x(ch.start_sec, rect);
                if cx < rect.left() || cx > rect.right() {
                    continue;
                }
                painter.line_segment(
                    [
                        Pos2::new(cx, lane_rect.top()),
                        Pos2::new(cx, lane_rect.bottom()),
                    ],
                    Stroke::new(
                        1.0_f32,
                        Color32::from_rgba_unmultiplied(0xF5, 0x9E, 0x0B, 155),
                    ),
                );
                painter.circle_filled(Pos2::new(cx, lane_rect.top() + 3.0), 3.0, ch_color);
            }

            // Pending In marker
            if let Some(in_sec) = pending_in {
                let ix = time_to_x(in_sec, rect);
                if ix >= rect.left() && ix <= rect.right() {
                    painter.line_segment(
                        [
                            Pos2::new(ix, lane_rect.top()),
                            Pos2::new(ix, lane_rect.bottom()),
                        ],
                        Stroke::new(2.0_f32, theme::ACCENT),
                    );
                }
            }

            // Playhead (or distinct full-height amber/red trim guide during endpoint drag)
            let is_trim_drag = matches!(
                self.drag_mode,
                DragMode::TrimStart(_) | DragMode::TrimEnd(_)
            );
            let px = time_to_x(eff_time, rect);
            if px >= rect.left() && px <= rect.right() {
                if is_trim_drag {
                    let guide_col = if self.trim_hit_limit {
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
                    let edge_tag = if matches!(self.drag_mode, DragMode::TrimStart(_)) {
                        "IN"
                    } else {
                        "OUT"
                    };
                    let origin_f = seconds_to_frame(self.trim_origin_edge_sec, fps) as i64;
                    let cur_f = seconds_to_frame(eff_time, fps) as i64;
                    let delta_f = cur_f - origin_f;
                    let sign = if delta_f >= 0 { "+" } else { "-" };
                    let seg_dur = self
                        .trim_preview
                        .as_ref()
                        .map_or(0.0, |(_, s, e)| (e - s).max(0.0));
                    let kf_suffix = if self.trim_snapped_kf.is_some() {
                        " · KF"
                    } else {
                        ""
                    };
                    let limit_suffix = if self.trim_hit_limit { " · LIMIT" } else { "" };
                    let hud_txt = format!(
                        "{edge_tag} {} ({sign}{}f · {:.2}s){kf_suffix}{limit_suffix}",
                        format_timecode(eff_time, true),
                        delta_f.unsigned_abs(),
                        seg_dur,
                    );
                    let galley = painter.layout_no_wrap(
                        hud_txt,
                        FontId::monospace(10.5),
                        theme::TEXT_PRIMARY,
                    );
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
                } else {
                    painter.line_segment(
                        [
                            Pos2::new(px, ruler_rect.bottom() - 2.0),
                            Pos2::new(px, rect.bottom()),
                        ],
                        Stroke::new(2.0_f32, theme::PLAYHEAD),
                    );
                    painter.add(egui::Shape::convex_polygon(
                        vec![
                            Pos2::new(px - 5.0, ruler_rect.bottom() - 5.0),
                            Pos2::new(px + 5.0, ruler_rect.bottom() - 5.0),
                            Pos2::new(px, ruler_rect.bottom() + 1.0),
                        ],
                        theme::PLAYHEAD,
                        Stroke::NONE,
                    ));
                }
            }
        } else {
            // Empty-state Dual-Scale Timeline skeleton (exact 22 + 24 + 44 = 90 px height -> zero UI shift on import)
            let tick_spacing = 120.0_f32;
            let mut x = ruler_rect.left() + 8.0;
            let mut idx = 0_usize;
            while x <= ruler_rect.right() - 8.0 {
                painter.line_segment(
                    [
                        Pos2::new(x, ruler_rect.bottom() - 5.0),
                        Pos2::new(x, ruler_rect.bottom()),
                    ],
                    Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
                );
                if idx == 0 {
                    painter.text(
                        Pos2::new(x + 4.0, ruler_rect.top() + 7.5),
                        Align2::LEFT_CENTER,
                        "00:00:00",
                        FontId::monospace(10.5),
                        theme::TEXT_DISABLED,
                    );
                }
                x += tick_spacing;
                idx += 1;
            }
            painter.text(
                lane_rect.center(),
                Align2::CENTER_CENTER,
                "No video loaded — open a video to populate the timeline",
                FontId::proportional(12.0),
                theme::TEXT_DISABLED,
            );
        }

        if resp.has_focus() {
            painter.rect_stroke(
                rect,
                0.0,
                Stroke::new(1.5_f32, theme::FOCUS_RING),
                egui::StrokeKind::Inside,
            );
        }
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Slider,
                duration > 0.0,
                format!("Detail timeline, {}", format_timecode(eff_time, true)),
            )
        });

        actions
    }
}

fn pick_ruler_step(vis_dur: f64, width_px: f32) -> f64 {
    let target_ticks = (width_px / 95.0).max(2.0) as f64;
    let raw = vis_dur / target_ticks;
    for &step in &[
        1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 900.0, 1800.0, 3600.0,
    ] {
        if step >= raw {
            return step;
        }
    }
    3600.0
}

fn find_nearest_segment_edge(
    pos: Pos2,
    lane_rect: Rect,
    segments: &[Segment],
    time_to_x: impl Fn(f64) -> f32,
) -> Option<(String, bool)> {
    if !lane_rect.contains(pos) {
        return None;
    }
    const EDGE_GRAB_RADIUS_PX: f32 = 9.0;
    let mut best: Option<(f32, String, bool)> = None;
    for seg in segments {
        let x1 = time_to_x(seg.start_sec);
        let x2 = time_to_x(seg.end_sec);
        let half_w = ((x2 - x1).abs() * 0.5).max(1.0);
        let radius = EDGE_GRAB_RADIUS_PX.min(half_w + 4.0);
        let d1 = (pos.x - x1).abs();
        let d2 = (pos.x - x2).abs();
        if d1 <= radius && d1 <= d2 && best.as_ref().is_none_or(|(bd, _, _)| d1 < *bd) {
            best = Some((d1, seg.uid.clone(), true));
        } else if d2 <= radius && best.as_ref().is_none_or(|(bd, _, _)| d2 < *bd) {
            best = Some((d2, seg.uid.clone(), false));
        }
    }
    best.map(|(_, uid, is_start)| (uid, is_start))
}
