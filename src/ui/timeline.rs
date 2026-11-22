//! 60 fps GPU-painted custom timeline (`ui.painter()`): ruler, LOD-culled keyframes, aspect-locked
//! NLE filmstrip tiling, perceptual two-pointer waveform, playback auto-scroll (Page / Smooth / Off),
//! playhead-anchored zoom, click-without-keyframe-flash seeking, edge auto-pan, and zero-shift pan rail.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Vec2};

use crate::config::TimelineScrollMode;
use crate::core::models::{CutMode, Segment};
use crate::core::timecode::{clamp_time, format_timecode};
use crate::theme;

#[derive(Debug, Clone)]
pub enum TimelineAction {
    SeekScrub(f64),
    SeekExact(f64),
    SelectSegment {
        uid: String,
        additive: bool,
        range: bool,
    },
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
    did_drag: bool,
    draft_trim: Option<(String, f64, f64)>,
    last_scrub_sec: Option<f64>,
    scrub_settle_time: Option<Instant>,
}

impl Default for TimelineState {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            scroll_x: 0.0,
            last_view_w: 1000.0,
            manual_pan_hold: false,
            drag_mode: DragMode::None,
            drag_start_x: 0.0,
            did_drag: false,
            draft_trim: None,
            last_scrub_sec: None,
            scrub_settle_time: None,
        }
    }
}

impl TimelineState {
    /// Duration-aware max zoom so even 2–3 hour movies can zoom down to a crisp ~15–35s window.
    pub fn max_zoom_for(duration: f64) -> f32 {
        if duration <= 0.0 {
            20.0
        } else {
            (duration as f32 / 15.0).clamp(20.0, 250.0)
        }
    }

    /// Zoom by a multiplicative factor while anchoring `anchor_time` (e.g. playhead) in view.
    pub fn zoom_by_anchored(&mut self, factor: f32, duration: f64, anchor_time: f64) {
        let max_z = Self::max_zoom_for(duration);
        let new_zoom = (self.zoom * factor).clamp(1.0, max_z);
        self.set_zoom_anchored(new_zoom, duration, anchor_time);
    }

    /// Set zoom to an explicit value while keeping `anchor_time` (playhead) pinned in place.
    pub fn set_zoom_anchored(&mut self, new_zoom: f32, duration: f64, anchor_time: f64) {
        let max_z = Self::max_zoom_for(duration);
        let prev_zoom = self.zoom.max(1.0);
        let clamped_zoom = new_zoom.clamp(1.0, max_z);
        if (clamped_zoom - prev_zoom).abs() < 1e-4 {
            return;
        }
        let view_w = self.last_view_w.max(200.0);
        if duration > 0.0 {
            let frac = (clamp_time(anchor_time, duration) / duration) as f32;
            let old_content_w = view_w * prev_zoom;
            let new_content_w = view_w * clamped_zoom;
            let old_screen_x = frac * old_content_w - self.scroll_x;
            // If anchor was already visible, keep its exact screen X; otherwise center it.
            let target_screen_x = if old_screen_x >= 0.0 && old_screen_x <= view_w {
                old_screen_x
            } else {
                view_w * 0.5
            };
            let max_scroll = (new_content_w - view_w).max(0.0);
            self.scroll_x = (frac * new_content_w - target_screen_x).clamp(0.0, max_scroll);
        } else {
            self.scroll_x = 0.0;
        }
        self.zoom = clamped_zoom;
    }

    pub fn reset_zoom(&mut self) {
        self.zoom = 1.0;
        self.scroll_x = 0.0;
        self.manual_pan_hold = false;
    }

    /// Resume playback auto-scroll (clears any temporary manual-pan hold).
    pub fn resume_auto_scroll(&mut self) {
        self.manual_pan_hold = false;
    }

    /// Mode-aware follow for keyboard seeks, frame steps, and boundary jumps (`Smooth` / `Paged` / `Off`).
    pub fn follow_time(
        &mut self,
        target_sec: f64,
        prev_sec: f64,
        duration: f64,
        mode: TimelineScrollMode,
    ) {
        if self.zoom <= 1.01 || duration <= 0.0 {
            return;
        }
        match mode {
            TimelineScrollMode::Off => {
                // Respect Off: never fight the user's manual scroll during keyboard stepping/seeking.
            }
            TimelineScrollMode::Smooth => {
                self.manual_pan_hold = false;
                let view_w = self.last_view_w.max(200.0);
                let content_w = view_w * self.zoom;
                let max_scroll = (content_w - view_w).max(0.0);
                let target_x = (clamp_time(target_sec, duration) / duration) as f32 * content_w;
                self.scroll_x = (target_x - view_w * 0.5).clamp(0.0, max_scroll);
            }
            TimelineScrollMode::Page => {
                self.manual_pan_hold = false;
                let view_w = self.last_view_w.max(200.0);
                let content_w = view_w * self.zoom;
                let max_scroll = (content_w - view_w).max(0.0);
                let target_x = (clamp_time(target_sec, duration) / duration) as f32 * content_w;
                let margin = (view_w * 0.06).clamp(16.0, 48.0);
                if target_x > self.scroll_x + view_w - margin {
                    // Moving forward off right edge -> flip page so playhead lands at 15% from left
                    self.scroll_x = (target_x - view_w * 0.15).clamp(0.0, max_scroll);
                } else if target_x < self.scroll_x + margin {
                    // Moving backward off left edge -> flip page so playhead lands at 85% from left (or center on big jumps)
                    let anchor = if target_sec < prev_sec { 0.85 } else { 0.5 };
                    self.scroll_x = (target_x - view_w * anchor).clamp(0.0, max_scroll);
                }
            }
        }
    }

    /// Explicit jump reveal (sidebar Jump to In/Out, Play Clip, Home/End): always brings target into view.
    pub fn ensure_time_visible(
        &mut self,
        target_sec: f64,
        duration: f64,
        mode: TimelineScrollMode,
    ) {
        self.manual_pan_hold = false;
        if self.zoom <= 1.01 || duration <= 0.0 {
            return;
        }
        let view_w = self.last_view_w.max(200.0);
        let content_w = view_w * self.zoom;
        let max_scroll = (content_w - view_w).max(0.0);
        let target_x = (clamp_time(target_sec, duration) / duration) as f32 * content_w;
        if mode == TimelineScrollMode::Smooth {
            self.scroll_x = (target_x - view_w * 0.5).clamp(0.0, max_scroll);
            return;
        }
        let margin = (view_w * 0.12).min(80.0);
        if target_x < self.scroll_x + margin || target_x > self.scroll_x + view_w - margin {
            self.scroll_x = (target_x - view_w * 0.5).clamp(0.0, max_scroll);
        }
    }

    /// Ensure a clip's `[start_sec, end_sec]` range is visible when selected from the sidebar/Inspector.
    pub fn ensure_range_visible(&mut self, start_sec: f64, end_sec: f64, duration: f64) {
        self.manual_pan_hold = false;
        if self.zoom <= 1.01 || duration <= 0.0 {
            return;
        }
        let view_w = self.last_view_w.max(200.0);
        let content_w = view_w * self.zoom;
        let max_scroll = (content_w - view_w).max(0.0);
        let x0 = (clamp_time(start_sec, duration) / duration) as f32 * content_w;
        let x1 = (clamp_time(end_sec, duration) / duration) as f32 * content_w;
        let visible_start = self.scroll_x;
        let visible_end = self.scroll_x + view_w;
        if x1 < visible_start + 24.0 || x0 > visible_end - 24.0 {
            let mid = (x0 + x1) * 0.5;
            if x1 - x0 <= view_w * 0.85 {
                self.scroll_x = (mid - view_w * 0.5).clamp(0.0, max_scroll);
            } else {
                self.scroll_x = (x0 - view_w * 0.12).clamp(0.0, max_scroll);
            }
        }
    }

    pub fn effective_time(&self, playhead_sec: f64) -> f64 {
        self.last_scrub_sec.unwrap_or(playhead_sec)
    }

    pub fn is_scrubbing(&self) -> bool {
        self.drag_mode == DragMode::Scrub
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        duration: f64,
        playhead_sec: f64,
        is_playing: bool,
        scroll_mode: TimelineScrollMode,
        pending_in: Option<f64>,
        cut_mode: CutMode,
        segments: &[Segment],
        active_intervals: &[(f64, f64)],
        selected_uids: &HashSet<String>,
        keyframes: &[f64],
        thumbnails: &[(f64, egui::TextureHandle)],
        waveform_peaks: &[f32],
        hover_scrub: bool,
    ) -> Vec<TimelineAction> {
        let mut actions = Vec::new();
        let desired_height = 148.0;
        let (outer_rect, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width().max(200.0), desired_height),
            Sense::click_and_drag(),
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Slider,
                duration > 0.0,
                format!(
                    "Timeline playhead at {}",
                    format_timecode(playhead_sec, true)
                ),
            )
        });

        // Keep last_scrub_sec after release until mpv's playback catches up within 0.05s or 400ms expires
        if let Some(scrub_t) = self.last_scrub_sec {
            if self.drag_mode == DragMode::None {
                let close = (playhead_sec - scrub_t).abs() < 0.05;
                let expired = self
                    .scrub_settle_time
                    .map_or(true, |t| t.elapsed() > Duration::from_millis(400));
                if close || expired {
                    self.last_scrub_sec = None;
                    self.scrub_settle_time = None;
                }
            }
        }

        let painter = ui.painter_at(outer_rect);
        painter.rect_filled(outer_rect, CornerRadius::same(6), theme::BG_CANVAS);
        painter.rect_stroke(
            outer_rect,
            CornerRadius::same(6),
            Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
            egui::StrokeKind::Inside,
        );

        if duration <= 0.0 {
            painter.text(
                outer_rect.center(),
                Align2::CENTER_CENTER,
                "Open a video to view timeline, filmstrip, and waveform",
                FontId::proportional(13.0),
                theme::TEXT_SECONDARY,
            );
            // Reserve matching scrollbar rail height so loading or zooming never shifts the UI.
            ui.add_space(3.0);
            let (bar_rect, _) =
                ui.allocate_exact_size(Vec2::new(outer_rect.width(), 10.0), Sense::hover());
            let rail = Rect::from_min_max(
                Pos2::new(bar_rect.left() + 36.0, bar_rect.top()),
                bar_rect.max,
            );
            ui.painter_at(bar_rect)
                .rect_filled(rail, CornerRadius::same(4), theme::BG_ELEVATED);
            return actions;
        }

        let gutter_w = 36.0_f32;
        let track_left = outer_rect.left() + gutter_w;
        let track_right = (outer_rect.right() - 8.0).max(track_left + 40.0);
        let view_w = (track_right - track_left).max(1.0);
        self.last_view_w = view_w;

        // Handle Ctrl+Wheel / pinch zoom (cursor-anchored) and horizontal wheel panning.
        if response.hovered() {
            let (zoom_delta, scroll_delta, ctrl) = ui.input(|i| {
                (
                    i.zoom_delta(),
                    i.smooth_scroll_delta,
                    i.modifiers.ctrl || i.modifiers.command,
                )
            });
            let prev_zoom = self.zoom;
            let max_z = Self::max_zoom_for(duration);
            if (zoom_delta - 1.0).abs() > 0.001 {
                self.zoom = (self.zoom * zoom_delta).clamp(1.0, max_z);
            } else if ctrl && scroll_delta.y.abs() > 0.1 {
                let factor = if scroll_delta.y > 0.0 {
                    1.18
                } else {
                    1.0 / 1.18
                };
                self.zoom = (self.zoom * factor).clamp(1.0, max_z);
            } else if scroll_delta.x.abs() > 0.1 || scroll_delta.y.abs() > 0.1 {
                let dx = if scroll_delta.x.abs() > 0.1 {
                    scroll_delta.x
                } else {
                    scroll_delta.y
                };
                self.scroll_x -= dx;
                if is_playing && self.zoom > 1.01 {
                    self.manual_pan_hold = true;
                }
            }
            // Anchor scroll around pointer X when zooming via wheel/pinch
            if (self.zoom - prev_zoom).abs() > 0.0001
                && let Some(pos) = response.hover_pos()
            {
                let cursor_rel = (pos.x - track_left).max(0.0);
                let ratio = self.zoom / prev_zoom.max(0.01);
                self.scroll_x = (self.scroll_x + cursor_rel) * ratio - cursor_rel;
            }
        }

        let content_w = view_w * self.zoom;
        let max_scroll = (content_w - view_w).max(0.0);
        self.scroll_x = self.scroll_x.clamp(0.0, max_scroll);

        // Automatic playback scroll (Page Scroll / Smooth Centered Playhead), yielding to manual pan or drag
        let effective_playhead = self.last_scrub_sec.unwrap_or(playhead_sec);
        if is_playing
            && self.zoom > 1.01
            && !self.manual_pan_hold
            && self.drag_mode == DragMode::None
        {
            let ph_abs_x = (clamp_time(effective_playhead, duration) / duration) as f32 * content_w;
            match scroll_mode {
                TimelineScrollMode::Page => {
                    let ph_screen_x = ph_abs_x - self.scroll_x;
                    if ph_screen_x > view_w * 0.90 || ph_screen_x < 0.0 {
                        self.scroll_x = (ph_abs_x - view_w * 0.15).clamp(0.0, max_scroll);
                    }
                }
                TimelineScrollMode::Smooth => {
                    let target_scroll = (ph_abs_x - view_w * 0.5).clamp(0.0, max_scroll);
                    self.scroll_x = target_scroll;
                }
                TimelineScrollMode::Off => {}
            }
        }

        // Edge auto-pan when actively dragging a scrub or trim handle near the left/right viewport edges
        if self.zoom > 1.01
            && self.drag_mode != DragMode::None
            && (self.drag_mode != DragMode::Scrub || self.did_drag)
            && let Some(pos) = response.interact_pointer_pos()
        {
            const EDGE_ZONE: f32 = 28.0;
            if pos.x > outer_rect.right() - EDGE_ZONE {
                let ratio =
                    ((pos.x - (outer_rect.right() - EDGE_ZONE)) / EDGE_ZONE).clamp(0.25, 2.5);
                self.scroll_x = (self.scroll_x + ratio * 14.0).clamp(0.0, max_scroll);
                ui.ctx().request_repaint();
            } else if pos.x < track_left + EDGE_ZONE {
                let ratio = ((track_left + EDGE_ZONE - pos.x) / EDGE_ZONE).clamp(0.25, 2.5);
                self.scroll_x = (self.scroll_x - ratio * 14.0).clamp(0.0, max_scroll);
                ui.ctx().request_repaint();
            }
        }

        let time_to_x = |t: f64| -> f32 {
            let frac = (clamp_time(t, duration) / duration) as f32;
            track_left + frac * content_w - self.scroll_x
        };
        let x_to_time = |x: f32| -> f64 {
            let rel = (x - track_left + self.scroll_x) / content_w;
            clamp_time(f64::from(rel) * duration, duration)
        };

        let ruler_rect = Rect::from_min_max(
            Pos2::new(track_left, outer_rect.top()),
            Pos2::new(outer_rect.right(), outer_rect.top() + 26.0),
        );
        let strip_rect = Rect::from_min_max(
            Pos2::new(track_left, ruler_rect.bottom()),
            Pos2::new(outer_rect.right(), ruler_rect.bottom() + 56.0),
        );
        let wave_rect = Rect::from_min_max(
            Pos2::new(track_left, strip_rect.bottom()),
            Pos2::new(outer_rect.right(), outer_rect.bottom() - 2.0),
        );

        // 1. Ruler ticks
        painter.rect_filled(ruler_rect, 0.0, theme::BG_ELEVATED);
        let target_ticks = ((content_w / 95.0).max(4.0)) as usize;
        let step = nice_tick_step(duration / target_ticks as f64);
        let first_tick = ((x_to_time(track_left) / step).floor().max(0.0)) * step;
        let vis_end_t = x_to_time(outer_rect.right());
        let mut t = first_tick;
        while t <= (vis_end_t + step).min(duration + 1e-6) {
            let x = time_to_x(t);
            if x >= track_left && x <= outer_rect.right() - 42.0 {
                painter.line_segment(
                    [
                        Pos2::new(x, ruler_rect.bottom() - 8.0),
                        Pos2::new(x, ruler_rect.bottom()),
                    ],
                    Stroke::new(1.0_f32, theme::BORDER_STRONG),
                );
                painter.text(
                    Pos2::new(x + 4.0, ruler_rect.top() + 10.0),
                    Align2::LEFT_CENTER,
                    format_timecode(t, false),
                    FontId::monospace(10.5),
                    theme::TEXT_SECONDARY,
                );
            }
            t += step;
        }

        // 2. LOD-culled keyframe markers along ruler bottom (binary search visible window + >= 7 px spacing)
        if !keyframes.is_empty() {
            let vis_start = x_to_time(track_left);
            let vis_end = x_to_time(outer_rect.right());
            let start_idx = keyframes.partition_point(|&kf| kf < vis_start);
            let end_idx = keyframes.partition_point(|&kf| kf <= vis_end);
            let visible_count = end_idx.saturating_sub(start_idx);
            let avg_px_gap = view_w / (visible_count.max(1) as f32);

            if avg_px_gap >= 7.0 {
                let mut last_kf_x = f32::NEG_INFINITY;
                let y = ruler_rect.bottom() - 3.0;
                let r = 2.6_f32;
                for &kf in &keyframes[start_idx..end_idx] {
                    let x = time_to_x(kf);
                    if x < track_left || x > outer_rect.right() || x - last_kf_x < 7.0 {
                        continue;
                    }
                    last_kf_x = x;
                    painter.add(egui::Shape::convex_polygon(
                        vec![
                            Pos2::new(x, y - r),
                            Pos2::new(x + r, y),
                            Pos2::new(x, y + r),
                            Pos2::new(x - r, y),
                        ],
                        theme::KEYFRAME,
                        Stroke::NONE,
                    ));
                }
            } else {
                painter.line_segment(
                    [
                        Pos2::new(track_left, ruler_rect.bottom() - 1.0),
                        Pos2::new(outer_rect.right(), ruler_rect.bottom() - 1.0),
                    ],
                    Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(143, 168, 255, 110)),
                );
            }
        }

        // 3. Pro NLE aspect-locked filmstrip tiling (never stretches thumbnails on zoom; O(visible_tiles * log N))
        if !thumbnails.is_empty() {
            let first_sz = thumbnails[0].1.size_vec2();
            let aspect = if first_sz.y > 0.0 {
                (first_sz.x / first_sz.y).clamp(0.5, 3.0)
            } else {
                16.0 / 9.0
            };
            let tile_w = (strip_rect.height() * aspect).max(36.0);
            let first_tile = (self.scroll_x / tile_w).floor().max(0.0) as i32;
            let last_tile = ((self.scroll_x + view_w) / tile_w).ceil().max(0.0) as i32;
            let strip_painter = painter.with_clip_rect(strip_rect);

            for tile_idx in first_tile..=last_tile {
                let x0 = track_left + tile_idx as f32 * tile_w - self.scroll_x;
                let x1 = x0 + tile_w;
                if x1 <= track_left || x0 >= outer_rect.right() {
                    continue;
                }
                let tile_t = x_to_time((x0 + x1) * 0.5);
                let pos = thumbnails.partition_point(|(ts, _)| *ts < tile_t);
                let best_idx = if pos == 0 {
                    0
                } else if pos >= thumbnails.len() {
                    thumbnails.len() - 1
                } else {
                    let prev_d = (tile_t - thumbnails[pos - 1].0).abs();
                    let next_d = (thumbnails[pos].0 - tile_t).abs();
                    if prev_d <= next_d { pos - 1 } else { pos }
                };
                let tex = &thumbnails[best_idx].1;
                let r = Rect::from_min_max(
                    Pos2::new(x0, strip_rect.top()),
                    Pos2::new(x1, strip_rect.bottom()),
                );
                strip_painter.image(
                    tex.id(),
                    r,
                    Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
                    Color32::from_white_alpha(210),
                );
                strip_painter.line_segment(
                    [
                        Pos2::new(x0, strip_rect.top()),
                        Pos2::new(x0, strip_rect.bottom()),
                    ],
                    Stroke::new(1.0_f32, Color32::from_black_alpha(110)),
                );
            }
        }

        // 4. Perceptually scaled waveform bars with O(N + M) two-pointer active interval cursor
        if !waveform_peaks.is_empty() {
            let n = waveform_peaks.len();
            let bar_w = (content_w / n as f32).max(1.0);
            let mid_y = wave_rect.center().y;
            let half_h = (wave_rect.height() * 0.44).max(4.0);
            let mut iv_cursor = 0usize;

            for (i, &peak) in waveform_peaks.iter().enumerate() {
                let x = track_left + (i as f32 + 0.5) * (content_w / n as f32) - self.scroll_x;
                if x < track_left - bar_w || x > outer_rect.right() + bar_w {
                    continue;
                }
                let bar_t = ((i as f64 + 0.5) / n as f64) * duration;
                while iv_cursor < active_intervals.len() && active_intervals[iv_cursor].1 < bar_t {
                    iv_cursor += 1;
                }
                let is_active = iv_cursor < active_intervals.len()
                    && bar_t >= active_intervals[iv_cursor].0
                    && bar_t <= active_intervals[iv_cursor].1;

                let visual_peak = peak.clamp(0.0, 1.0).powf(0.65).clamp(0.03, 1.0);
                let h = (visual_peak * half_h).max(1.5);
                let col = if is_active {
                    theme::WAVEFORM_ACTIVE
                } else {
                    theme::WAVEFORM_IDLE
                };
                if bar_w <= 2.6 {
                    painter.line_segment(
                        [Pos2::new(x, mid_y - h), Pos2::new(x, mid_y + h)],
                        Stroke::new(bar_w.max(1.2), col),
                    );
                } else {
                    let w = (bar_w - 1.0).max(2.0);
                    let bar_rect =
                        Rect::from_center_size(Pos2::new(x, mid_y), Vec2::new(w, h * 2.0));
                    painter.rect_filled(bar_rect, CornerRadius::same(1), col);
                }
            }
        }

        // 5. Segment overlays + Cut-mode diagonal hatching + trim handles
        let overlay_top = strip_rect.top();
        let overlay_bottom = wave_rect.bottom();
        let mut handle_hit: Option<(String, bool)> = None;
        let pointer_pos = response
            .hover_pos()
            .or_else(|| response.interact_pointer_pos());

        for seg in segments {
            let (s_sec, e_sec) = match &self.draft_trim {
                Some((uid, ds, de)) if uid == &seg.uid => (*ds, *de),
                _ => (seg.start_sec, seg.end_sec),
            };
            let x0 = time_to_x(s_sec);
            let x1 = time_to_x(e_sec);
            if x1 < track_left || x0 > outer_rect.right() {
                continue;
            }
            let rect = Rect::from_min_max(
                Pos2::new(x0.max(track_left), overlay_top),
                Pos2::new(x1.min(outer_rect.right()), overlay_bottom),
            );
            let base = if !seg.enabled {
                theme::BORDER_STRONG
            } else if cut_mode == CutMode::Cut {
                theme::CUT_DANGER
            } else {
                theme::parse_hex_color(&seg.color)
            };
            let selected = selected_uids.contains(&seg.uid);
            let fill_alpha = if !seg.enabled {
                if selected { 40 } else { 18 }
            } else if selected {
                95
            } else {
                55
            };
            painter.rect_filled(
                rect,
                CornerRadius::same(3),
                Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), fill_alpha),
            );

            if seg.enabled && cut_mode == CutMode::Cut {
                paint_diagonal_hatching(
                    &painter,
                    rect,
                    Color32::from_rgba_unmultiplied(255, 69, 58, 120),
                );
            }

            let border_w: f32 = if selected { 2.0_f32 } else { 1.0_f32 };
            painter.rect_stroke(
                rect,
                CornerRadius::same(3),
                Stroke::new(border_w, base),
                egui::StrokeKind::Inside,
            );

            if rect.width() > 64.0 {
                let clip_label = format!("{}  ·  {:.1}s", seg.name, seg.duration());
                let galley = painter.layout_no_wrap(
                    clip_label,
                    FontId::proportional(11.0),
                    theme::TEXT_PRIMARY,
                );
                let pill_w = (galley.size().x + 10.0).min(rect.width() - 14.0);
                if pill_w > 24.0 {
                    let pill_rect = Rect::from_min_size(
                        Pos2::new(rect.left() + 7.0, rect.top() + 5.0),
                        Vec2::new(pill_w, galley.size().y + 4.0),
                    );
                    painter.rect_filled(
                        pill_rect,
                        CornerRadius::same(4),
                        Color32::from_black_alpha(195),
                    );
                    painter
                        .with_clip_rect(pill_rect.shrink2(Vec2::new(4.0, 0.0)))
                        .galley(
                            pill_rect.min + Vec2::new(5.0, 2.0),
                            galley,
                            theme::TEXT_PRIMARY,
                        );
                }
            }

            let left_handle = Rect::from_min_max(
                Pos2::new(x0 - 4.0, overlay_top),
                Pos2::new(x0 + 4.0, overlay_bottom),
            );
            let right_handle = Rect::from_min_max(
                Pos2::new(x1 - 4.0, overlay_top),
                Pos2::new(x1 + 4.0, overlay_bottom),
            );
            painter.rect_filled(left_handle.shrink2(Vec2::new(2.0, 12.0)), 1.5, base);
            painter.rect_filled(right_handle.shrink2(Vec2::new(2.0, 12.0)), 1.5, base);

            if let Some(pos) = pointer_pos {
                if left_handle.contains(pos) {
                    handle_hit = Some((seg.uid.clone(), true));
                } else if right_handle.contains(pos) {
                    handle_hit = Some((seg.uid.clone(), false));
                }
            }
        }

        // 6. Pending In-point marker
        if let Some(in_sec) = pending_in {
            let ix = time_to_x(in_sec);
            if ix >= track_left && ix <= outer_rect.right() {
                painter.line_segment(
                    [
                        Pos2::new(ix, ruler_rect.top()),
                        Pos2::new(ix, outer_rect.bottom()),
                    ],
                    Stroke::new(1.5_f32, theme::FOCUS_RING),
                );
            }
        }

        // 7. Pointer interaction:
        //    - Single click dispatches `SeekExact` directly on mouse-down (ZERO keyframe flash!).
        //    - Moving >= 3 px enters fast throttled `SeekScrub` (60 fps keyframe drag) and settles with `SeekExact` on release.
        if handle_hit.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }

        let is_down = response.is_pointer_button_down_on();
        let interact_pos = response.interact_pointer_pos();

        if is_down && let Some(pos) = interact_pos {
            let t = x_to_time(pos.x);
            match &self.drag_mode {
                DragMode::None => {
                    if let Some((uid, is_start)) = handle_hit {
                        if let Some(seg) = segments.iter().find(|s| s.uid == uid) {
                            self.draft_trim = Some((uid.clone(), seg.start_sec, seg.end_sec));
                            self.drag_mode = if is_start {
                                DragMode::TrimStart(uid)
                            } else {
                                DragMode::TrimEnd(uid)
                            };
                        }
                    } else {
                        self.drag_mode = DragMode::Scrub;
                        self.drag_start_x = pos.x;
                        self.did_drag = false;
                        self.manual_pan_hold = false;
                        self.last_scrub_sec = Some(t);
                        self.scrub_settle_time = None;
                        // Direct exact seek on press -> eliminates wrong-keyframe flash on single click!
                        actions.push(TimelineAction::SeekExact(t));
                        ui.ctx().request_repaint();
                    }
                }
                DragMode::Scrub => {
                    if !self.did_drag && (pos.x - self.drag_start_x).abs() >= 3.0 {
                        self.did_drag = true;
                    }
                    if self.did_drag {
                        self.last_scrub_sec = Some(t);
                        actions.push(TimelineAction::SeekScrub(t));
                        ui.ctx().request_repaint();
                    }
                }
                DragMode::TrimStart(uid) => {
                    if let Some((_, s, e)) = &mut self.draft_trim {
                        *s = t.min(*e - 0.01).max(0.0);
                        let _ = uid;
                    }
                    ui.ctx().request_repaint();
                }
                DragMode::TrimEnd(uid) => {
                    if let Some((_, s, e)) = &mut self.draft_trim {
                        *e = t.max(*s + 0.01).min(duration);
                        let _ = uid;
                    }
                    ui.ctx().request_repaint();
                }
            }
        } else if !is_down && self.drag_mode != DragMode::None {
            match std::mem::replace(&mut self.drag_mode, DragMode::None) {
                DragMode::Scrub => {
                    let target = self.last_scrub_sec.unwrap_or(playhead_sec);
                    self.scrub_settle_time = Some(Instant::now());
                    if self.did_drag {
                        // Settle final dragged position with an exact seek
                        actions.push(TimelineAction::SeekExact(target));
                    } else if let Some(pos) = response
                        .interact_pointer_pos()
                        .or_else(|| ui.input(|i| i.pointer.latest_pos()))
                    {
                        // Single click inside a clip selects it
                        let click_t = x_to_time(pos.x);
                        let additive = ui.input(|i| i.modifiers.ctrl || i.modifiers.command);
                        let range = ui.input(|i| i.modifiers.shift);
                        if pos.y >= strip_rect.top()
                            && let Some(hit_seg) = segments
                                .iter()
                                .find(|s| click_t >= s.start_sec && click_t <= s.end_sec)
                        {
                            actions.push(TimelineAction::SelectSegment {
                                uid: hit_seg.uid.clone(),
                                additive,
                                range,
                            });
                        }
                    }
                    self.did_drag = false;
                    ui.ctx().request_repaint();
                }
                DragMode::TrimStart(_) | DragMode::TrimEnd(_) => {
                    if let Some((uid, start_sec, end_sec)) = self.draft_trim.take() {
                        actions.push(TimelineAction::TrimSegment {
                            uid,
                            start_sec,
                            end_sec,
                        });
                    }
                    ui.ctx().request_repaint();
                }
                DragMode::None => {}
            }
        }

        // 8. Non-intrusive ghost hover hairline + crisp opaque floating timecode pill
        if let Some(pos) = response.hover_pos()
            && outer_rect.contains(pos)
            && pos.x >= track_left
            && self.drag_mode == DragMode::None
        {
            let ht = x_to_time(pos.x);
            painter.line_segment(
                [
                    Pos2::new(pos.x, ruler_rect.top()),
                    Pos2::new(pos.x, outer_rect.bottom()),
                ],
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(143, 168, 255, 160)),
            );
            let label = format_timecode(ht, true);
            let galley =
                painter.layout_no_wrap(label, FontId::monospace(10.5), theme::TEXT_PRIMARY);
            let pill_w = galley.size().x + 10.0;
            let pill_x =
                (pos.x - pill_w * 0.5).clamp(track_left + 4.0, outer_rect.right() - pill_w - 4.0);
            let pill_rect = Rect::from_min_size(
                Pos2::new(pill_x, ruler_rect.top() + 3.0),
                Vec2::new(pill_w, galley.size().y + 5.0),
            );
            painter.rect_filled(pill_rect, CornerRadius::same(4), theme::BG_PANEL);
            painter.rect_stroke(
                pill_rect,
                CornerRadius::same(4),
                Stroke::new(1.0_f32, theme::FOCUS_RING),
                egui::StrokeKind::Inside,
            );
            painter.galley(
                pill_rect.min + Vec2::new(5.0, 2.5),
                galley,
                theme::TEXT_PRIMARY,
            );

            if hover_scrub {
                actions.push(TimelineAction::SeekScrub(ht));
            }
        }

        // 9. Playhead needle (#FF453A with black halo)
        let effective_playhead = self.last_scrub_sec.unwrap_or(playhead_sec);
        let px = time_to_x(effective_playhead);
        if px >= track_left && px <= outer_rect.right() {
            painter.line_segment(
                [
                    Pos2::new(px, ruler_rect.top()),
                    Pos2::new(px, outer_rect.bottom()),
                ],
                Stroke::new(4.0_f32, Color32::from_black_alpha(180)),
            );
            painter.line_segment(
                [
                    Pos2::new(px, ruler_rect.top()),
                    Pos2::new(px, outer_rect.bottom()),
                ],
                Stroke::new(2.0_f32, theme::PLAYHEAD),
            );
            painter.add(egui::Shape::convex_polygon(
                vec![
                    Pos2::new(px - 6.0, ruler_rect.top()),
                    Pos2::new(px + 6.0, ruler_rect.top()),
                    Pos2::new(px, ruler_rect.top() + 9.0),
                ],
                theme::PLAYHEAD,
                Stroke::NONE,
            ));
        }

        // Left track-header gutter (`TC`, `V1`, `A1`)
        let gutter_rect =
            Rect::from_min_max(outer_rect.min, Pos2::new(track_left, outer_rect.bottom()));
        painter.rect_filled(gutter_rect, 0.0, theme::BG_ELEVATED);
        painter.line_segment(
            [
                Pos2::new(track_left, outer_rect.top()),
                Pos2::new(track_left, outer_rect.bottom()),
            ],
            Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
        );
        painter.text(
            Pos2::new(gutter_rect.center().x, ruler_rect.center().y),
            Align2::CENTER_CENTER,
            "TC",
            FontId::monospace(10.5),
            theme::TEXT_SECONDARY,
        );
        painter.text(
            Pos2::new(gutter_rect.center().x, strip_rect.center().y),
            Align2::CENTER_CENTER,
            "V1",
            FontId::monospace(11.0),
            theme::FOCUS_RING,
        );
        painter.text(
            Pos2::new(gutter_rect.center().x, wave_rect.center().y),
            Align2::CENTER_CENTER,
            "A1",
            FontId::monospace(11.0),
            theme::TEXT_SECONDARY,
        );

        // 10. Always-reserved horizontal pan scrollbar rail (zero layout shift on zoom)
        ui.add_space(3.0);
        let zoomed = self.zoom > 1.01 && max_scroll > 1.0;
        let (full_bar_rect, bar_resp) = ui.allocate_exact_size(
            Vec2::new(outer_rect.width(), 10.0),
            if zoomed {
                Sense::click_and_drag()
            } else {
                Sense::hover()
            },
        );
        let rail_rect = Rect::from_min_max(
            Pos2::new(full_bar_rect.left() + gutter_w, full_bar_rect.top()),
            full_bar_rect.max,
        );
        let bar_painter = ui.painter_at(full_bar_rect);
        bar_painter.rect_filled(rail_rect, CornerRadius::same(4), theme::BG_ELEVATED);

        if zoomed {
            let thumb_frac = (view_w / content_w).clamp(0.06, 1.0);
            let thumb_w = (rail_rect.width() * thumb_frac).max(28.0);
            let track_span = (rail_rect.width() - thumb_w).max(1.0);
            let scroll_frac = (self.scroll_x / max_scroll).clamp(0.0, 1.0);
            let thumb_x = rail_rect.left() + scroll_frac * track_span;
            let thumb_rect = Rect::from_min_size(
                Pos2::new(thumb_x, rail_rect.top() + 1.0),
                Vec2::new(thumb_w, rail_rect.height() - 2.0),
            );
            let thumb_col = if bar_resp.dragged() || bar_resp.hovered() {
                theme::FOCUS_RING
            } else {
                theme::BORDER_STRONG
            };
            bar_painter.rect_filled(thumb_rect, CornerRadius::same(4), thumb_col);

            if (bar_resp.dragged() || bar_resp.clicked())
                && let Some(pos) = bar_resp.interact_pointer_pos()
            {
                let target_frac =
                    ((pos.x - rail_rect.left() - thumb_w * 0.5) / track_span).clamp(0.0, 1.0);
                self.scroll_x = target_frac * max_scroll;
                if is_playing {
                    self.manual_pan_hold = true;
                }
            }
        } else {
            bar_painter.rect_filled(
                rail_rect.shrink(1.5),
                CornerRadius::same(3),
                theme::BORDER_SUBTLE,
            );
        }

        actions
    }
}

fn nice_tick_step(raw_sec: f64) -> f64 {
    const STEPS: [f64; 13] = [
        0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0,
    ];
    STEPS
        .iter()
        .copied()
        .find(|&s| s >= raw_sec)
        .unwrap_or(3600.0)
}

fn paint_diagonal_hatching(painter: &egui::Painter, rect: Rect, color: Color32) {
    let spacing = 10.0;
    let h = rect.height();
    let mut x = rect.left() - h;
    while x < rect.right() {
        let p0 = Pos2::new(
            x.max(rect.left()),
            rect.bottom() - (rect.left() - x).max(0.0),
        );
        let p1 = Pos2::new(
            (x + h).min(rect.right()),
            rect.top() + (x + h - rect.right()).max(0.0),
        );
        if p0.x <= rect.right() && p1.x >= rect.left() {
            painter.line_segment([p0, p1], Stroke::new(1.0_f32, color));
        }
        x += spacing;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_playhead_anchored_zoom_and_reveal() {
        let mut tl = TimelineState::default();
        tl.last_view_w = 1000.0;
        let dur = 3600.0; // 1-hour movie
        assert!(TimelineState::max_zoom_for(dur) >= 200.0);

        // Zoom in 10x anchored to playhead at 1800s (midpoint)
        tl.zoom_by_anchored(10.0, dur, 1800.0);
        assert!((tl.zoom - 10.0).abs() < 1e-3);
        let content_w = 1000.0 * tl.zoom;
        let ph_screen_x = (1800.0 / dur) as f32 * content_w - tl.scroll_x;
        assert!(ph_screen_x >= 0.0 && ph_screen_x <= 1000.0);

        // Jump to 300s (off-screen left) -> ensure_time_visible brings it back in view
        tl.ensure_time_visible(300.0, dur, TimelineScrollMode::Page);
        let new_x = (300.0 / dur) as f32 * content_w - tl.scroll_x;
        assert!(new_x >= 100.0 && new_x <= 900.0);

        // Smooth follow centers playhead; Off leaves scroll_x untouched
        tl.follow_time(600.0, 300.0, dur, TimelineScrollMode::Smooth);
        let smooth_x = (600.0 / dur) as f32 * content_w - tl.scroll_x;
        assert!((smooth_x - 500.0).abs() < 1.0);
        let prev_scroll = tl.scroll_x;
        tl.follow_time(900.0, 600.0, dur, TimelineScrollMode::Off);
        assert!((tl.scroll_x - prev_scroll).abs() < 1e-4);
    }
}
