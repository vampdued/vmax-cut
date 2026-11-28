//! DaVinci Resolve Cut Page-Style Dual-Scale Timeline:
//! - Upper 22 px Full-Movie Overview Ribbon (permanently 100%-fit, never zooms; dimmed outside-viewport
//!   scrim + bright draggable viewport bracket + free playhead)
//! - Lower Detail & Trim Track (24 px ruler + 44 px segment/chapter lane + optional waveform lane;
//!   zero-frame-lag input handling before paint, deduplicated scrub transactions, post-release settle
//!   hold, pixel-snapped panning so scrubbing never jitters the bottom timeline)

mod detail;
mod overview;
mod trim_hud;

use std::collections::HashSet;
use std::time::{Duration, Instant};

use egui::{Pos2, Rect, Vec2};

use crate::core::models::{ChapterInfo, CutMode, Segment};
use crate::engine::waveform::WaveformWindow;
use crate::ui::context_menu::SegmentContextAction;

const SETTLE_HOLD_MS: u64 = 220;

/// Explicit vertical track-stack geometry for the lower detail timeline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimelineTrackLayout {
    pub ruler_h: f32,
    pub segment_lane_h: f32,
    pub waveform_lane_h: f32,
}

impl Default for TimelineTrackLayout {
    fn default() -> Self {
        Self {
            ruler_h: 24.0,
            segment_lane_h: 44.0,
            waveform_lane_h: 0.0,
        }
    }
}

impl TimelineTrackLayout {
    pub fn detail_total_h(self) -> f32 {
        self.ruler_h + self.segment_lane_h + self.waveform_lane_h
    }

    pub fn partition_detail(self, rect: Rect) -> (Rect, Rect, Rect) {
        let ruler_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), self.ruler_h));
        let lane_rect = Rect::from_min_size(
            Pos2::new(rect.left(), ruler_rect.bottom()),
            Vec2::new(rect.width(), self.segment_lane_h),
        );
        let waveform_rect =
            Rect::from_min_max(Pos2::new(rect.left(), lane_rect.bottom()), rect.max);
        (ruler_rect, lane_rect, waveform_rect)
    }
}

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
    ContextMenu(SegmentContextAction),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum DragMode {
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
    pub track_layout: TimelineTrackLayout,
    pub(super) last_view_w: f32,
    pub(super) manual_pan_hold: bool,
    pub(super) drag_mode: DragMode,
    pub(super) drag_start_x: f32,
    pub(super) drag_start_scroll_x: f32,
    pub(super) scrub_dragged: bool,
    pub(super) scrub_preview_sec: Option<f64>,
    pub(super) settle_target: Option<(f64, Instant)>,
    pub(super) last_scrub_dispatched: Option<f64>,
    pub(super) trim_preview: Option<(String, f64, f64)>,
    pub(super) trim_origin_edge_sec: f64,
    pub(super) trim_snapped_kf: Option<f64>,
    pub(super) trim_hit_limit: bool,
    pub(super) last_drag_sample: Option<(f32, Instant)>,
    pub(super) drag_speed_fps: f64,
    saved_toggle_zoom: Option<f32>,
}

impl Default for TimelineState {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            scroll_x: 0.0,
            track_layout: TimelineTrackLayout::default(),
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
    pub fn set_demo_trim_drag(&mut self, active: Option<(String, bool, f64, f64, f64, bool)>) {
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

    pub(super) fn emit_scrub_if_changed(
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

    pub(super) fn commit_exact_seek(&mut self, t: f64, actions: &mut Vec<TimelineAction>) {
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
        show_waveform: bool,
        waveforms: &[WaveformWindow],
    ) -> Vec<TimelineAction> {
        let mut actions = Vec::new();
        ui.spacing_mut().item_spacing.y = 0.0;
        self.track_layout.waveform_lane_h = if show_waveform { 34.0 } else { 0.0 };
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

        self.show_overview(
            ui,
            avail_w,
            duration,
            playhead_sec,
            cut_mode,
            segments,
            chapters,
            &mut actions,
        );

        self.show_detail(
            ui,
            avail_w,
            duration,
            playhead_sec,
            is_playing,
            cut_mode,
            segments,
            selected_uids,
            pending_in,
            chapters,
            keyframes,
            snap_keyframes_active,
            fps,
            waveforms,
            &mut actions,
        );

        actions
    }
}
