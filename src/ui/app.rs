//! Thin `VmaxCutApp` coordinator owning `eframe::App` lifecycle and routing typed UI actions
//! to `EditingSession`, `MediaCoordinator`, `MpvEngine`, and `ExportPlan`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{ColorImage, TextureOptions};

use crate::config::{
    AppSettings, TimelineScrollMode, UiState, WorkspaceLayoutMode, load_settings_with_status,
    load_ui_state, save_settings, save_ui_state,
};
use crate::core::models::{
    ConflictPolicy, CutMode, ExportMode, MediaInfo, OutputDirMode, Segment, VideoEncoder,
};
use crate::core::session::{EditingSession, QueueStep};
use crate::core::timecode::{clamp_time, format_timecode};
use crate::engine::coordinator::{CoordinatorEvent, MediaCoordinator};
use crate::engine::export_plan::{
    DEFAULT_MERGED_TEMPLATE, DEFAULT_SEPARATE_TEMPLATE, ExportConfigInput, build_export_job_config,
};
use crate::player::gl_renderer::{MpvGlRenderer, platform_get_proc_address};
use crate::player::mpv_engine::{MpvEngine, PlaybackSnapshot};
use crate::theme;
use crate::ui::dialogs::{
    ExportDialogOutcome, ExportModalState, ExportProgressModal, ExportTab, PreferencesModalState,
    PrefsTab, UnsavedChangesOutcome, show_about_dialog, show_export_dialog,
    show_export_progress_dialog, show_modal_backdrop, show_preferences_dialog,
    show_unsaved_changes_dialog,
};
use crate::ui::shortcuts::{ShortcutAction, poll_shortcuts};
use crate::ui::sidebar::{SegmentInlineEditor, SidebarAction, SidebarView, show_sidebar};
use crate::ui::timeline::{TimelineAction, TimelineState};
use crate::ui::top_bar::{TopBarAction, TopBarView, show_top_bar};
use crate::ui::transport::{
    TransportAction, TransportView, show_lean_edit_dock, show_viewport_player_strip,
};
use crate::ui::viewport::{ViewportAction, show_viewport};

pub struct VmaxCutApp {
    settings: AppSettings,
    mpv: Option<MpvEngine>,
    gl_renderer: Option<Arc<Mutex<MpvGlRenderer>>>,
    playback: PlaybackSnapshot,
    selected_audio_track: Option<i64>,
    selected_sub_track: Option<i64>,

    coordinator: MediaCoordinator,
    cached_keyframes: Vec<f64>,
    last_kf_window_req: Option<(f64, f64, Instant)>,

    media: Option<Arc<MediaInfo>>,
    current_video_path: Option<PathBuf>,
    source_bytes: Option<u64>,
    last_window_title: String,
    session: EditingSession,

    brand_lockup: Option<egui::TextureHandle>,
    demo_frame: Option<egui::TextureHandle>,
    sidebar_open: bool,
    sidebar_filter_query: String,
    timeline: TimelineState,
    segment_editor: SegmentInlineEditor,

    export_modal: ExportModalState,
    prefs_modal: PreferencesModalState,
    progress_modal: ExportProgressModal,
    about_open: bool,
    confirm_close_open: bool,
    allow_close: bool,
    startup_frame_count: u8,
    did_initial_maximize: bool,
    status_toast: String,
    status_toast_at: Option<Instant>,
    engine_error: Option<String>,
    initial_path: Option<PathBuf>,
}

impl VmaxCutApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_path: Option<PathBuf>) -> Self {
        theme::apply_theme(&cc.egui_ctx);
        let loaded_settings = load_settings_with_status();
        let settings = loaded_settings.settings;
        let ui_state = load_ui_state();

        let (status_toast, initial_toast_at) = match loaded_settings.warning {
            Some(warn) => (warn, Some(Instant::now())),
            None => ("Ready".to_string(), None),
        };
        let mut engine_error: Option<String> = None;
        let mut mpv = match MpvEngine::new() {
            Ok(engine) => Some(engine),
            Err(e) => {
                eprintln!("[VMAX Cut] {e}");
                engine_error = Some(e);
                None
            }
        };

        let gl_renderer = if let (Some(engine), Some(gl)) = (mpv.as_mut(), cc.gl.as_ref()) {
            match MpvGlRenderer::new(
                engine.mpv_mut(),
                gl,
                platform_get_proc_address,
                cc.egui_ctx.clone(),
                16,
                16,
            ) {
                Ok(renderer) => Some(Arc::new(Mutex::new(renderer))),
                Err(e) => {
                    eprintln!("[VMAX Cut] {e}");
                    engine_error = Some(e);
                    None
                }
            }
        } else {
            None
        };

        let brand_lockup = Self::load_brand_lockup(&cc.egui_ctx);
        let export_modal = ExportModalState::from_defaults(&settings, None);
        let prefs_modal = PreferencesModalState::new(&settings);

        Self {
            settings,
            mpv,
            gl_renderer,
            playback: PlaybackSnapshot::default(),
            selected_audio_track: None,
            selected_sub_track: None,
            coordinator: MediaCoordinator::new(),
            cached_keyframes: Vec::new(),
            last_kf_window_req: None,
            media: None,
            current_video_path: None,
            source_bytes: None,
            last_window_title: format!("VMAX Cut {}", crate::config::APP_VERSION),
            session: EditingSession::new(),
            brand_lockup,
            demo_frame: None,
            sidebar_open: ui_state.sidebar_open,
            sidebar_filter_query: String::new(),
            timeline: TimelineState::default(),
            segment_editor: SegmentInlineEditor::default(),
            export_modal,
            prefs_modal,
            progress_modal: ExportProgressModal::default(),
            about_open: false,
            confirm_close_open: false,
            allow_close: false,
            startup_frame_count: 0,
            did_initial_maximize: false,
            status_toast,
            status_toast_at: initial_toast_at,
            engine_error,
            initial_path,
        }
    }

    fn load_brand_lockup(ctx: &egui::Context) -> Option<egui::TextureHandle> {
        let bytes = include_bytes!("../../assets/brand/vmax-cut-icon-192.png");
        let img = image::load_from_memory(bytes).ok()?.to_rgba8();
        let (w, h) = img.dimensions();
        let ci = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
        Some(ctx.load_texture("vmax_brand_lockup", ci, TextureOptions::LINEAR))
    }

    fn set_status_toast(&mut self, msg: impl Into<String>) {
        self.status_toast = msg.into();
        self.status_toast_at = Some(Instant::now());
    }

    /// Central manual-seek seam: clears any active playback queue, seeks `mpv`, and keeps
    /// the timeline viewport aligned.
    fn seek_manual_exact(&mut self, t: f64, ensure_visible: bool) {
        self.session.clear_playback_queue();
        if let Some(mpv) = self.mpv.as_mut() {
            mpv.seek_exact(t);
        }
        if ensure_visible {
            self.timeline
                .ensure_time_visible(t, self.duration(), TimelineScrollMode::Page);
        }
    }

    fn effective_keyframes(&self) -> &[f64] {
        if !self.cached_keyframes.is_empty() {
            &self.cached_keyframes
        } else {
            self.media
                .as_ref()
                .map(|m| m.keyframes.as_slice())
                .unwrap_or(&[])
        }
    }

    fn maybe_request_viewport_keyframes(&mut self, ctx: &egui::Context) {
        let Some(path) = self.current_video_path.clone() else {
            return;
        };
        let dur = self.duration();
        let Some((vis_start, vis_end)) = self.timeline.visible_time_range(dur) else {
            return;
        };
        if (vis_end - vis_start) > 90.0 {
            return;
        }
        if self.coordinator.covers_keyframe_window(vis_start, vis_end) {
            return;
        }
        let now = Instant::now();
        if let Some((_, _, last_at)) = self.last_kf_window_req
            && now.duration_since(last_at) < Duration::from_millis(120)
        {
            ctx.request_repaint_after(Duration::from_millis(130));
            return;
        }
        let req_start = (vis_start - 10.0).max(0.0);
        let req_end = (vis_end + 10.0).min(dur.max(vis_end));
        self.last_kf_window_req = Some((req_start, req_end, now));
        self.coordinator
            .request_keyframe_window(path, req_start, req_end, ctx.clone());
    }

    fn build_transport_view(
        &self,
        has_media: bool,
        effective_t: f64,
        duration: f64,
        fps: f64,
    ) -> TransportView<'_> {
        let is_lossless_copy =
            self.export_modal.video_mode == crate::core::models::ExportMode::Copy;
        let on_keyframe = has_media
            && self
                .effective_keyframes()
                .iter()
                .any(|&kf| (kf - effective_t).abs() <= 0.025);
        TransportView {
            has_media,
            effective_t,
            duration,
            fps,
            playback: &self.playback,
            media: self.media.as_deref(),
            selected_audio_track: self.selected_audio_track,
            selected_sub_track: self.selected_sub_track,
            has_pending_in: self.session.pending_in().is_some(),
            cut_mode: self.session.cut_mode(),
            zoom: self.timeline.zoom,
            snap_enabled: self.settings.snap_keyframes,
            is_lossless_copy,
            on_keyframe,
            preview_active: self.session.is_preview_active(),
            has_selection: self.session.selected_count() > 0,
            can_split: has_media && self.session.can_split_at(effective_t, duration),
            can_merge: self.session.selected_count() >= 2,
            join_has_gap: self.session.selected_join_has_gap(),
        }
    }

    fn sync_window_title(&mut self, ctx: &egui::Context) {
        let desired = if let Some(p) = &self.current_video_path {
            let name = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Source Video");
            format!("{name} — VMAX Cut {}", crate::config::APP_VERSION)
        } else {
            format!("VMAX Cut {}", crate::config::APP_VERSION)
        };
        if desired != self.last_window_title {
            self.last_window_title = desired.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(desired));
        }
    }

    fn open_path(&mut self, ctx: &egui::Context, path: PathBuf) {
        if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.eq_ignore_ascii_case("json"))
            == Some(true)
        {
            self.load_project(ctx, &path);
            return;
        }
        self.load_video(ctx, path, true);
    }

    fn load_video(&mut self, ctx: &egui::Context, path: PathBuf, reset_segments: bool) {
        self.source_bytes = std::fs::metadata(&path).ok().map(|m| m.len());
        self.current_video_path = Some(path.clone());
        self.media = None;
        self.cached_keyframes.clear();
        self.last_kf_window_req = None;
        self.playback = PlaybackSnapshot::default();
        self.selected_audio_track = None;
        self.selected_sub_track = None;
        self.demo_frame = None;
        self.timeline.reset_zoom();
        self.session.reset_for_new_media(reset_segments);
        if let Some(renderer) = &self.gl_renderer
            && let Ok(guard) = renderer.lock()
        {
            guard.invalidate();
        }
        self.set_status_toast(format!("Loading {}...", path.display()));
        self.sync_window_title(ctx);

        if let Some(mpv) = self.mpv.as_mut()
            && let Err(e) = mpv.load_file(&path)
        {
            self.set_status_toast(e);
        }

        self.coordinator.begin_media_load(path, ctx.clone());
    }

    fn load_project(&mut self, ctx: &egui::Context, path: &Path) {
        let fps = self.media.as_ref().map(|m| m.avg_fps).unwrap_or(30.0);
        match self.session.load_project_from_file(path, fps) {
            Ok(video_path) => {
                self.load_video(ctx, video_path, false);
                self.set_status_toast(format!("Loaded project {}", path.display()));
            }
            Err(e) => self.set_status_toast(e),
        }
    }

    fn save_project(&mut self) {
        let Some(video_path) = self.current_video_path.clone() else {
            return;
        };
        let target = self
            .session
            .current_project_path()
            .map(Path::to_path_buf)
            .or_else(|| {
                rfd::FileDialog::new()
                    .add_filter("VMAX Project", &["json"])
                    .set_file_name("project.json")
                    .save_file()
            });
        if let Some(path) = target {
            match self.session.save_project_to_file(&path, &video_path) {
                Ok(()) => self.set_status_toast(format!("Saved {}", path.display())),
                Err(e) => self.set_status_toast(e),
            }
        }
    }

    fn drain_coordinator_events(&mut self) {
        for event in self.coordinator.poll() {
            match event {
                CoordinatorEvent::ProbeLoaded(info) => {
                    let ch_count = info.chapters.len();
                    self.selected_audio_track = info
                        .tracks
                        .iter()
                        .find(|t| t.codec_type == "audio")
                        .map(|t| t.track_id as i64);
                    self.selected_sub_track = info
                        .tracks
                        .iter()
                        .find(|t| t.codec_type == "subtitle" && t.default)
                        .map(|t| t.track_id as i64);
                    self.export_modal =
                        ExportModalState::from_defaults(&self.settings, Some(&info));
                    self.timeline.init_detail_zoom(info.duration);
                    self.media = Some(info);
                    let ch_noun = if ch_count == 1 { "chapter" } else { "chapters" };
                    self.set_status_toast(if ch_count > 0 {
                        format!("Opened instantly ({ch_count} {ch_noun})")
                    } else {
                        "Opened instantly".to_string()
                    });
                }
                CoordinatorEvent::ProbeFailed(e) => {
                    self.set_status_toast(format!("Could not read video header: {e}"));
                }
                CoordinatorEvent::KeyframeStepped(t) => {
                    self.cached_keyframes = self.coordinator.cached_keyframes_snapshot();
                    if let Some(mpv) = self.mpv.as_mut() {
                        mpv.seek_exact(t);
                    }
                    self.timeline
                        .ensure_time_visible(t, self.duration(), TimelineScrollMode::Page);
                }
                CoordinatorEvent::KeyframeWindowLoaded => {
                    self.cached_keyframes = self.coordinator.cached_keyframes_snapshot();
                }
                CoordinatorEvent::ExportProgress { fraction, status } => {
                    self.progress_modal.fraction = fraction;
                    self.progress_modal.status = status;
                }
                CoordinatorEvent::ExportFinished(result) => {
                    self.progress_modal.running = false;
                    match result {
                        Ok(paths) => {
                            self.progress_modal.fraction = 1.0;
                            let n = paths.len();
                            self.progress_modal.status =
                                format!("Exported {n} {}.", if n == 1 { "file" } else { "files" });
                            self.progress_modal.outputs = paths;
                            self.progress_modal.error = None;
                        }
                        Err(e) => {
                            self.progress_modal.status = "Export stopped.".to_string();
                            self.progress_modal.error = Some(e);
                        }
                    }
                }
            }
        }
    }

    fn duration(&self) -> f64 {
        self.media
            .as_ref()
            .map(|m| m.duration)
            .filter(|&d| d > 0.0)
            .unwrap_or(self.playback.duration)
    }

    fn tick_playback_queue(&mut self) {
        match self
            .session
            .tick_playback_queue(self.playback.time_pos, false)
        {
            QueueStep::None => {}
            QueueStep::SeekAndPlay(t) => {
                self.timeline
                    .ensure_time_visible(t, self.duration(), TimelineScrollMode::Page);
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.seek_exact(t);
                    mpv.set_paused(false);
                }
            }
            QueueStep::Pause => {
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.set_paused(true);
                }
            }
        }
    }

    fn toggle_snap(&mut self) {
        if self.export_modal.video_mode != crate::core::models::ExportMode::Copy {
            self.set_status_toast("Keyframe snap applies to Lossless Copy only");
            return;
        }
        self.settings.snap_keyframes = !self.settings.snap_keyframes;
        self.export_modal.snap_to_keyframes = self.settings.snap_keyframes;
        let _ = save_settings(&self.settings);
        self.set_status_toast(if self.settings.snap_keyframes {
            "Keyframe snap: on (Lossless Copy)"
        } else {
            "Keyframe snap: off"
        });
    }

    fn import_chapters(&mut self) {
        let Some(media) = self.media.as_ref() else {
            return;
        };
        let dur = self.duration();
        match self.session.import_chapters(&media.chapters, dur) {
            Ok(0) => self.set_status_toast("All chapters are already in the Segments Panel."),
            Ok(n) => {
                self.set_status_toast(format!(
                    "Imported {n} {} as segments.",
                    if n == 1 { "chapter" } else { "chapters" }
                ));
            }
            Err(e) => self.set_status_toast(e),
        }
    }

    fn handle_shortcut(&mut self, ctx: &egui::Context, action: ShortcutAction) {
        let dur = self.duration();
        match action {
            ShortcutAction::TogglePlay => {
                self.session.clear_playback_queue();
                if let Some(mpv) = self.mpv.as_mut() {
                    let was_paused = self.playback.paused;
                    mpv.toggle_pause();
                    if was_paused {
                        self.timeline.ensure_time_visible(
                            self.playback.time_pos,
                            dur,
                            TimelineScrollMode::Page,
                        );
                    }
                }
            }
            ShortcutAction::StepBackward => {
                let prev = self.playback.time_pos;
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.frame_step(false);
                    let est = (prev - (1.0 / self.playback.fps.max(24.0))).max(0.0);
                    self.timeline
                        .follow_time(est, prev, dur, TimelineScrollMode::Page);
                }
            }
            ShortcutAction::StepForward => {
                let prev = self.playback.time_pos;
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.frame_step(true);
                    let est = clamp_time(prev + (1.0 / self.playback.fps.max(24.0)), dur);
                    self.timeline
                        .follow_time(est, prev, dur, TimelineScrollMode::Page);
                }
            }
            ShortcutAction::SeekRelative(delta) => {
                let prev = self.playback.time_pos;
                if let Some(mpv) = self.mpv.as_mut() {
                    let target = mpv.seek_relative(f64::from(delta));
                    self.timeline
                        .follow_time(target, prev, dur, TimelineScrollMode::Page);
                }
            }
            ShortcutAction::JumpStart => {
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.seek_exact(0.0);
                }
                self.timeline
                    .ensure_time_visible(0.0, dur, TimelineScrollMode::Page);
            }
            ShortcutAction::JumpEnd => {
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.seek_exact(dur);
                }
                self.timeline
                    .ensure_time_visible(dur, dur, TimelineScrollMode::Page);
            }
            ShortcutAction::PrevKeyframe => {
                if let Some(path) = self.current_video_path.clone() {
                    self.coordinator.request_keyframe_step(
                        path,
                        self.playback.time_pos,
                        false,
                        ctx.clone(),
                    );
                }
            }
            ShortcutAction::NextKeyframe => {
                if let Some(path) = self.current_video_path.clone() {
                    self.coordinator.request_keyframe_step(
                        path,
                        self.playback.time_pos,
                        true,
                        ctx.clone(),
                    );
                }
            }
            ShortcutAction::PrevBoundary => {
                let prev_pos = self.playback.time_pos;
                if let Some(prev) = self.session.prev_boundary(prev_pos) {
                    if let Some(mpv) = self.mpv.as_mut() {
                        mpv.seek_exact(prev);
                    }
                    self.timeline
                        .follow_time(prev, prev_pos, dur, TimelineScrollMode::Page);
                }
            }
            ShortcutAction::NextBoundary => {
                let prev_pos = self.playback.time_pos;
                if let Some(next) = self.session.next_boundary(prev_pos) {
                    if let Some(mpv) = self.mpv.as_mut() {
                        mpv.seek_exact(next);
                    }
                    self.timeline
                        .follow_time(next, prev_pos, dur, TimelineScrollMode::Page);
                }
            }
            ShortcutAction::MarkIn => {
                let snap_active = self.settings.snap_keyframes
                    && self.export_modal.video_mode == crate::core::models::ExportMode::Copy;
                let kfs: &[f64] = if !self.cached_keyframes.is_empty() {
                    &self.cached_keyframes
                } else {
                    self.media
                        .as_ref()
                        .map(|m| m.keyframes.as_slice())
                        .unwrap_or(&[])
                };
                self.session
                    .mark_in(self.playback.time_pos, dur, snap_active, kfs);
            }
            ShortcutAction::MarkOut => {
                if let Err(err) = self.session.mark_out(self.playback.time_pos, dur) {
                    self.set_status_toast(err);
                }
            }
            ShortcutAction::CancelIn => self.session.cancel_pending_in(),
            ShortcutAction::SplitAtPlayhead => self.split_selected(),
            ShortcutAction::MergeSelected => self.merge_selected(),
            ShortcutAction::DeleteSelected => self.delete_selected(),
            ShortcutAction::PlaySelectedSegment => {
                if let Some(uid) = self.session.first_selected_uid().map(str::to_string) {
                    self.play_segment(&uid);
                }
            }
            ShortcutAction::PreviewAll => self.preview_all(),
            ShortcutAction::ZoomIn => {
                let anchor = self.timeline.effective_time(self.playback.time_pos);
                self.timeline.zoom_by_anchored(1.35, dur, anchor);
            }
            ShortcutAction::ZoomOut => {
                let anchor = self.timeline.effective_time(self.playback.time_pos);
                self.timeline.zoom_by_anchored(0.75, dur, anchor);
            }
            ShortcutAction::ZoomReset => self.timeline.reset_zoom(),
            ShortcutAction::ZoomToggleFit => {
                let anchor = self.timeline.effective_time(self.playback.time_pos);
                self.timeline.toggle_fit_zoom(dur, anchor);
            }
            ShortcutAction::ShuttleSlower => {
                if let Some(mpv) = self.mpv.as_mut() {
                    if self.playback.paused {
                        let prev = self.playback.time_pos;
                        let target = mpv.seek_relative(-2.0);
                        self.timeline
                            .follow_time(target, prev, dur, TimelineScrollMode::Page);
                    } else {
                        let next_speed = match self.playback.speed {
                            s if s > 2.5 => 2.0,
                            s if s > 1.75 => 1.5,
                            s if s > 1.25 => 1.0,
                            s if s > 0.75 => 0.5,
                            _ => 0.25,
                        };
                        mpv.set_speed(next_speed);
                        self.set_status_toast(format!("Speed: {next_speed:.2}x"));
                    }
                }
            }
            ShortcutAction::ShuttlePause => {
                self.session.clear_playback_queue();
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.set_paused(true);
                }
            }
            ShortcutAction::ShuttleFaster => {
                self.session.clear_playback_queue();
                if let Some(mpv) = self.mpv.as_mut() {
                    if self.playback.paused {
                        mpv.set_speed(1.0);
                        mpv.set_paused(false);
                        self.timeline.ensure_time_visible(
                            self.playback.time_pos,
                            dur,
                            TimelineScrollMode::Page,
                        );
                    } else {
                        let next_speed = match self.playback.speed {
                            s if s < 0.4 => 0.5,
                            s if s < 0.8 => 1.0,
                            s if s < 1.3 => 1.5,
                            s if s < 1.8 => 2.0,
                            _ => 4.0,
                        };
                        mpv.set_speed(next_speed);
                        self.set_status_toast(format!("Speed: {next_speed:.2}x"));
                    }
                }
            }
            ShortcutAction::SpeedDown => {
                if let Some(mpv) = self.mpv.as_mut() {
                    let steps = [0.25_f64, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 4.0];
                    let next = steps
                        .iter()
                        .rev()
                        .copied()
                        .find(|&s| s < self.playback.speed - 0.02)
                        .unwrap_or(0.25);
                    mpv.set_speed(next);
                    self.set_status_toast(format!("Speed: {next:.2}x"));
                }
            }
            ShortcutAction::SpeedUp => {
                if let Some(mpv) = self.mpv.as_mut() {
                    let steps = [0.25_f64, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 4.0];
                    let next = steps
                        .iter()
                        .copied()
                        .find(|&s| s > self.playback.speed + 0.02)
                        .unwrap_or(4.0);
                    mpv.set_speed(next);
                    self.set_status_toast(format!("Speed: {next:.2}x"));
                }
            }
            ShortcutAction::SpeedReset => {
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.set_speed(1.0);
                    self.set_status_toast("Speed: 1.0x");
                }
            }
            ShortcutAction::ToggleMute => {
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.toggle_mute();
                }
            }
            ShortcutAction::PinInToPlayhead => {
                if let Some(uid) = self.session.first_selected_uid().map(str::to_string) {
                    let mut t = self.playback.time_pos;
                    if self.settings.snap_keyframes
                        && self.export_modal.video_mode == crate::core::models::ExportMode::Copy
                    {
                        let kfs = self.effective_keyframes();
                        if !kfs.is_empty() {
                            t = crate::core::timecode::snap_to_nearest_keyframe(
                                t,
                                kfs,
                                None,
                                crate::core::timecode::SnapDirection::Before,
                            );
                        }
                    }
                    let _ = self.session.pin_start_to_playhead(&uid, t);
                }
            }
            ShortcutAction::PinOutToPlayhead => {
                if let Some(uid) = self.session.first_selected_uid().map(str::to_string) {
                    let _ = self
                        .session
                        .pin_end_to_playhead(&uid, self.playback.time_pos, dur);
                }
            }
            ShortcutAction::RenameSelected => {
                if let Some(uid) = self.session.first_selected_uid().map(str::to_string)
                    && let Some(seg) = self.session.segments().iter().find(|s| s.uid == uid)
                {
                    self.sidebar_open = true;
                    self.segment_editor.begin_rename(&seg.uid, &seg.name);
                }
            }
            ShortcutAction::SelectPrevSegment | ShortcutAction::SelectNextSegment => {
                let segs = self.session.segments();
                if !segs.is_empty() {
                    let cur_idx = self
                        .session
                        .first_selected_uid()
                        .and_then(|uid| segs.iter().position(|s| s.uid == uid));
                    let next_idx = match (action, cur_idx) {
                        (ShortcutAction::SelectPrevSegment, Some(i)) => i.saturating_sub(1),
                        (ShortcutAction::SelectPrevSegment, None) => segs.len() - 1,
                        (ShortcutAction::SelectNextSegment, Some(i)) => (i + 1).min(segs.len() - 1),
                        _ => 0,
                    };
                    let uid = segs[next_idx].uid.clone();
                    let start = segs[next_idx].start_sec;
                    self.session.select_segment(&uid, false, false);
                    self.seek_manual_exact(start, true);
                }
            }
            ShortcutAction::ToggleCutMode => {
                let next = match self.session.cut_mode() {
                    CutMode::Keep => CutMode::Cut,
                    CutMode::Cut => CutMode::Keep,
                };
                self.session.set_cut_mode(next);
                self.set_status_toast(match next {
                    CutMode::Keep => "Mode: Keep checked segments",
                    CutMode::Cut => "Mode: Cut checked segments",
                });
            }
            ShortcutAction::OpenPreferences => {
                self.prefs_modal = PreferencesModalState::new(&self.settings);
                self.prefs_modal.open = true;
            }
            ShortcutAction::OpenShortcuts => {
                self.about_open = true;
            }
            ShortcutAction::QuitApp => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ShortcutAction::Undo => {
                if let Ok(Some(lbl)) = self.session.undo() {
                    self.set_status_toast(format!("Undid: {lbl}"));
                }
            }
            ShortcutAction::Redo => {
                if let Ok(Some(lbl)) = self.session.redo() {
                    self.set_status_toast(format!("Redid: {lbl}"));
                }
            }
            ShortcutAction::OpenFile => {
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    self.open_path(ctx, path);
                }
            }
            ShortcutAction::SaveProject => self.save_project(),
            ShortcutAction::OpenExport => {
                if self.media.is_some() {
                    self.export_modal.audio_only = false;
                    self.export_modal.open = true;
                }
            }
            ShortcutAction::QuickSnapshot => self.take_quick_snapshot(),
            ShortcutAction::ToggleSidebar => {
                self.sidebar_open = !self.sidebar_open;
                let _ = save_ui_state(&UiState {
                    sidebar_open: self.sidebar_open,
                });
            }
            ShortcutAction::ToggleSnap => self.toggle_snap(),
            ShortcutAction::SelectAll => {
                self.session.select_all();
                let sel_n = self.session.selected_count();
                self.set_status_toast(format!(
                    "Selected {sel_n} {}",
                    if sel_n == 1 { "segment" } else { "segments" }
                ));
            }
            ShortcutAction::ToggleSelectedExport => {
                if let Ok(n) = self.session.toggle_selected_enabled()
                    && n > 0
                {
                    let en = self.session.enabled_count();
                    let tot = self.session.segment_count();
                    let seg_noun = if tot == 1 { "segment" } else { "segments" };
                    self.set_status_toast(format!(
                        "Export selection: {en}/{tot} {seg_noun} checked"
                    ));
                }
            }
        }
    }

    fn handle_top_bar_action(&mut self, ctx: &egui::Context, action: TopBarAction) {
        match action {
            TopBarAction::OpenFileDialog => {
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    self.open_path(ctx, path);
                }
            }
            TopBarAction::SaveProject => self.save_project(),
            TopBarAction::OpenExportModal => {
                self.export_modal.audio_only = false;
                self.export_modal.open = true;
            }
            TopBarAction::OpenAudioOnlyExport => {
                self.export_modal.audio_only = true;
                self.export_modal.open = true;
            }
            TopBarAction::OpenPreferences => self.prefs_modal.open_with(&self.settings),
            TopBarAction::OpenAbout => self.about_open = true,
            TopBarAction::QuickSnapshot => self.take_quick_snapshot(),
            TopBarAction::SplitSelected => self.split_selected(),
            TopBarAction::MergeSelected => self.merge_selected(),
            TopBarAction::DeleteSelected => self.delete_selected(),
            TopBarAction::ImportChapters => self.import_chapters(),
            TopBarAction::CheckAll => {
                let _ = self.session.set_all_enabled(true);
            }
            TopBarAction::CheckNone => {
                let _ = self.session.set_all_enabled(false);
            }
            TopBarAction::CheckInvert => {
                let _ = self.session.invert_enabled();
            }
            TopBarAction::ToggleSidebar => {
                self.sidebar_open = !self.sidebar_open;
                let _ = save_ui_state(&UiState {
                    sidebar_open: self.sidebar_open,
                });
            }
            TopBarAction::Shortcut(sa) => self.handle_shortcut(ctx, sa),
        }
    }

    fn handle_transport_action(
        &mut self,
        ctx: &egui::Context,
        action: TransportAction,
        effective_t: f64,
    ) {
        let dur = self.duration();
        match action {
            TransportAction::Shortcut(sa) => self.handle_shortcut(ctx, sa),
            TransportAction::SetAudioTrack(id) => {
                self.selected_audio_track = id;
                if let Some(mpv) = &self.mpv {
                    mpv.set_track("aid", id);
                }
            }
            TransportAction::SetSubTrack(id) => {
                self.selected_sub_track = id;
                if let Some(mpv) = &self.mpv {
                    mpv.set_track("sid", id);
                }
            }
            TransportAction::SetCutMode(mode) => self.session.set_cut_mode(mode),
            TransportAction::ToggleMute => {
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.toggle_mute();
                }
            }
            TransportAction::SetVolume(vol) => {
                let clamped = vol.clamp(0.0, 100.0);
                self.playback.volume = clamped;
                if clamped > 0.1 {
                    self.playback.muted = false;
                }
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.set_volume(clamped);
                }
            }
            TransportAction::SetSpeed(speed) => {
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.set_speed(speed);
                }
            }
            TransportAction::ZoomReset => self.timeline.reset_zoom(),
            TransportAction::ZoomBy(factor) => {
                self.timeline.zoom_by_anchored(factor, dur, effective_t);
            }
            TransportAction::QuickSnapshot => self.take_quick_snapshot(),
        }
    }

    fn split_selected(&mut self) {
        let dur = self.duration();
        let effective_t = self.timeline.effective_time(self.playback.time_pos);
        let snap_active = self.settings.snap_keyframes
            && self.export_modal.video_mode == crate::core::models::ExportMode::Copy;
        let kfs: &[f64] = if !self.cached_keyframes.is_empty() {
            &self.cached_keyframes
        } else {
            self.media
                .as_ref()
                .map(|m| m.keyframes.as_slice())
                .unwrap_or(&[])
        };
        if let Err(e) = self
            .session
            .split_at_playhead(effective_t, dur, snap_active, kfs)
        {
            self.set_status_toast(e);
        }
    }

    fn merge_selected(&mut self) {
        if let Err(e) = self.session.merge_selected() {
            self.set_status_toast(e);
        }
    }

    fn delete_selected(&mut self) {
        if let Err(e) = self.session.delete_selected() {
            self.set_status_toast(e);
        }
    }

    fn play_segment(&mut self, uid: &str) {
        let dur = self.duration();
        if let Some(s) = self.session.queue_clip(uid) {
            self.timeline
                .ensure_time_visible(s, dur, TimelineScrollMode::Page);
            if let Some(mpv) = self.mpv.as_mut() {
                mpv.seek_exact(s);
                mpv.set_paused(false);
            }
        }
    }

    fn preview_all(&mut self) {
        let dur = self.duration();
        if let Some(first_start) = self.session.queue_preview_all(dur) {
            self.timeline
                .ensure_time_visible(first_start, dur, TimelineScrollMode::Page);
            if let Some(mpv) = self.mpv.as_mut() {
                mpv.seek_exact(first_start);
                mpv.set_paused(false);
            }
        }
    }

    fn take_quick_snapshot(&mut self) {
        let Some(mpv) = &self.mpv else {
            return;
        };
        let dir = PathBuf::from(&self.settings.quick_snapshot_dir);
        let _ = std::fs::create_dir_all(&dir);
        let stem = self
            .current_video_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .unwrap_or("vmax");
        let tc = format_timecode(self.playback.time_pos, true).replace([':', '.'], "-");
        let out = dir.join(format!("{stem}_{tc}.png"));
        match mpv.save_snapshot(&out) {
            Ok(()) => self.set_status_toast(format!("Snapshot saved: {}", out.display())),
            Err(e) => self.set_status_toast(e),
        }
    }

    fn start_export(&mut self, ctx: &egui::Context) {
        let Some(media) = self.media.clone() else {
            return;
        };
        let ranges = self
            .session
            .export_ranges_with_scope(media.duration, self.export_modal.export_checked_only);
        let segment_names: Vec<String> = self
            .session
            .segments()
            .iter()
            .filter(|s| !self.export_modal.export_checked_only || s.enabled)
            .map(|s| s.name.clone())
            .collect();
        let effective_out_dir = match self.settings.output_dir_mode {
            OutputDirMode::SameAsSource => "",
            OutputDirMode::Custom => &self.export_modal.output_dir,
        };
        let cfg = match build_export_job_config(ExportConfigInput {
            media,
            ranges,
            segment_names,
            video_mode: self.export_modal.video_mode,
            video_encoder: self.export_modal.video_encoder,
            crf: self.export_modal.crf,
            merge: self.export_modal.merge,
            autocrop: self.export_modal.autocrop,
            snap_to_keyframes: self.export_modal.snap_to_keyframes,
            output_template: &self.export_modal.output_template,
            output_dir: effective_out_dir,
            lang_order_csv: &self.export_modal.lang_order_csv,
            selected_track_ids: self
                .export_modal
                .selected_track_ids
                .iter()
                .copied()
                .collect(),
            container_format: self.export_modal.container_format,
            avoid_negative_ts: self.export_modal.avoid_negative_ts,
            mov_faststart: self.export_modal.mov_faststart,
            preserve_metadata: self.export_modal.preserve_metadata,
            preserve_chapters: self.export_modal.preserve_chapters,
            segments_to_chapters: self.export_modal.segments_to_chapters,
            conflict_policy: self.export_modal.conflict_policy,
            audio_only: self.export_modal.audio_only,
        }) {
            Ok(cfg) => cfg,
            Err(e) => {
                self.set_status_toast(e);
                return;
            }
        };

        self.progress_modal = ExportProgressModal {
            open: true,
            running: true,
            fraction: 0.0,
            status: "Starting export...".to_string(),
            outputs: Vec::new(),
            error: None,
        };
        self.coordinator.start_export(cfg, ctx.clone());
    }

    // --- Dev Screenshot Harness Hooks (`vmax-cut-shots`) ---

    #[allow(clippy::too_many_arguments)]
    pub fn load_demo_state(
        &mut self,
        media: Arc<MediaInfo>,
        segments: Vec<Segment>,
        _waveform_peaks: Vec<f32>,
        _thumbnails: Vec<(f64, egui::TextureHandle)>,
        demo_frame: Option<egui::TextureHandle>,
        playhead_sec: f64,
        status_toast: impl Into<String>,
    ) {
        self.engine_error = None;
        self.current_video_path = Some(media.path.clone());
        self.playback = PlaybackSnapshot {
            time_pos: playhead_sec,
            duration: media.duration,
            paused: true,
            volume: 100.0,
            muted: false,
            video_width: media.width,
            video_height: media.height,
            fps: media.avg_fps,
            speed: 1.0,
            last_error: None,
        };
        self.selected_audio_track = media
            .tracks
            .iter()
            .find(|t| t.codec_type == "audio")
            .map(|t| t.track_id as i64);
        self.selected_sub_track = None;
        self.source_bytes = media.file_size_bytes;
        self.cached_keyframes = media.keyframes.clone();
        self.export_modal = ExportModalState::from_defaults(&self.settings, Some(&media));
        self.media = Some(media);
        self.session.load_demo_segments(segments);
        self.demo_frame = demo_frame;
        self.did_initial_maximize = true;
        self.sidebar_open = true;
        self.status_toast = status_toast.into();
    }

    pub fn set_cut_mode(&mut self, mode: CutMode) {
        self.session.set_cut_mode(mode);
    }

    pub fn set_workspace_mode(&mut self, mode: WorkspaceLayoutMode) {
        self.sidebar_open = mode != WorkspaceLayoutMode::Focus;
    }

    pub fn select_all_demo_clips(&mut self) {
        self.session.select_all();
    }

    pub fn select_first_demo_clip(&mut self) {
        if let Some(uid) = self.session.segments().first().map(|s| s.uid.clone()) {
            self.session.select_segment(&uid, false, false);
        }
    }

    pub fn set_sidebar_filter(&mut self, query: &str) {
        self.sidebar_filter_query = query.to_string();
    }

    pub fn set_playhead_and_playback(
        &mut self,
        pos_sec: f64,
        paused: bool,
        muted: bool,
        speed: f64,
        snap_keyframes: bool,
    ) {
        self.playback.time_pos = pos_sec;
        self.playback.paused = paused;
        self.playback.muted = muted;
        self.playback.speed = speed;
        self.settings.snap_keyframes = snap_keyframes;
        self.export_modal.snap_to_keyframes = snap_keyframes;
    }

    pub fn set_zoom_and_mark(&mut self, zoom: f32, pending_in: Option<f64>) {
        let dur = self.duration();
        self.timeline
            .set_zoom_anchored(zoom, dur, self.playback.time_pos);
        self.session.set_pending_in(pending_in);
    }

    pub fn close_all_modals(&mut self) {
        self.export_modal.open = false;
        self.prefs_modal.open = false;
        self.progress_modal.open = false;
        self.about_open = false;
        self.confirm_close_open = false;
    }

    pub fn open_preferences_modal(&mut self) {
        self.prefs_modal.open_with(&self.settings);
    }

    pub fn open_preferences_tab(
        &mut self,
        tab: PrefsTab,
        output_dir_mode: OutputDirMode,
        default_tier: ExportMode,
        conflict_policy: ConflictPolicy,
    ) {
        self.prefs_modal.open_with(&self.settings);
        self.prefs_modal.tab = tab;
        self.prefs_modal.draft.output_dir_mode = output_dir_mode;
        self.prefs_modal.draft.default_export_mode = default_tier;
        self.prefs_modal.draft.conflict_policy = conflict_policy;
    }

    pub fn open_export_modal(&mut self, mode: ExportMode) {
        self.export_modal.video_mode = mode;
        self.export_modal.open = true;
    }

    pub fn open_export_config(
        &mut self,
        mode: ExportMode,
        tab: ExportTab,
        encoder: VideoEncoder,
        crf: u8,
        merge: bool,
        audio_only: bool,
        custom_dir: Option<&str>,
    ) {
        if let Some(media) = self.media.as_deref() {
            self.export_modal = ExportModalState::from_defaults(&self.settings, Some(media));
        }
        self.export_modal.video_mode = mode;
        self.export_modal.active_tab = tab;
        self.export_modal.video_encoder = encoder;
        self.export_modal.crf = crf;
        self.export_modal.merge = merge;
        self.export_modal.audio_only = audio_only;
        self.export_modal.output_template = if merge {
            DEFAULT_MERGED_TEMPLATE.to_string()
        } else {
            DEFAULT_SEPARATE_TEMPLATE.to_string()
        };
        if let Some(dir) = custom_dir {
            self.settings.output_dir_mode = OutputDirMode::Custom;
            self.export_modal.output_dir = dir.to_string();
        } else {
            self.settings.output_dir_mode = OutputDirMode::SameAsSource;
            self.export_modal.output_dir.clear();
        }
        self.export_modal.open = true;
    }

    pub fn open_progress_modal(&mut self, fraction: f32, status: &str) {
        self.open_progress_state(true, fraction, status, Vec::new(), None);
    }

    pub fn open_progress_state(
        &mut self,
        running: bool,
        fraction: f32,
        status: &str,
        outputs: Vec<PathBuf>,
        error: Option<String>,
    ) {
        self.progress_modal.open = true;
        self.progress_modal.running = running;
        self.progress_modal.fraction = fraction;
        self.progress_modal.status = status.to_string();
        self.progress_modal.outputs = outputs;
        self.progress_modal.error = error;
    }

    pub fn open_about_modal(&mut self) {
        self.about_open = true;
    }

    pub fn open_unsaved_changes_modal(&mut self) {
        self.confirm_close_open = true;
    }

    fn any_modal_open(&self) -> bool {
        self.export_modal.open
            || self.prefs_modal.open
            || self.progress_modal.open
            || self.about_open
            || self.confirm_close_open
    }
}

impl eframe::App for VmaxCutApp {
    fn on_exit(&mut self, gl: Option<&glow::Context>) {
        self.coordinator.cancel_all();
        if let (Some(renderer), Some(gl)) = (&self.gl_renderer, gl)
            && let Ok(mut guard) = renderer.lock()
        {
            guard.destroy(gl);
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.did_initial_maximize {
            self.startup_frame_count = self.startup_frame_count.saturating_add(1);
            if self.startup_frame_count >= 2 {
                self.did_initial_maximize = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            } else {
                ctx.request_repaint();
            }
        }
        if let Some(p) = self.initial_path.take() {
            self.open_path(ctx, p);
        }

        self.drain_coordinator_events();

        if self.demo_frame.is_none()
            && let Some(mpv) = self.mpv.as_mut()
        {
            mpv.flush_pending_scrub();
            self.playback = mpv.poll_snapshot();
            if !self.playback.paused {
                ctx.request_repaint_after(Duration::from_millis(33));
            }
        }
        self.tick_playback_queue();

        // Drag-and-drop source video or project JSON
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(path) = dropped.into_iter().find_map(|f| f.path) {
            self.open_path(ctx, path);
        }

        // Gate editor shortcuts behind modal state; first Esc blurs any focused input,
        // second Esc dismisses any non-running modal.
        if self.any_modal_open() {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                if ctx.wants_keyboard_input() {
                    if let Some(focused_id) = ctx.memory(|m| m.focused()) {
                        ctx.memory_mut(|m| m.surrender_focus(focused_id));
                    }
                } else {
                    self.export_modal.open = false;
                    self.prefs_modal.open = false;
                    self.about_open = false;
                    self.confirm_close_open = false;
                    if !self.progress_modal.running {
                        self.progress_modal.open = false;
                    }
                }
            }
        } else if let Some(action) = poll_shortcuts(ctx) {
            self.handle_shortcut(ctx, action);
        }

        // Unsaved-changes close guard
        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_close
            && self.session.is_dirty()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm_close_open = true;
        }

        let has_media = self.current_video_path.is_some();
        let can_export = self.media.is_some() && !self.session.is_empty();
        let fps = self
            .media
            .as_ref()
            .map(|m| m.avg_fps)
            .filter(|&f| f > 0.0)
            .unwrap_or(self.playback.fps);

        // 1. Desktop Menu Bar + Slim Context Strip (with non-blocking Tracks popover)
        let top_actions = show_top_bar(
            ctx,
            &TopBarView {
                has_media,
                can_export,
                checked_export_count: self.session.enabled_count(),
                can_undo: self.session.can_undo(),
                can_redo: self.session.can_redo(),
                selected_count: self.session.selected_count(),
                can_split: has_media
                    && self.session.can_split_at(
                        self.timeline.effective_time(self.playback.time_pos),
                        self.duration(),
                    ),
                sidebar_open: self.sidebar_open,
                media: self.media.as_deref(),
                source_bytes: self.source_bytes,
                playback_video_width: self.playback.video_width,
                playback_video_height: self.playback.video_height,
            },
            &mut self.export_modal.selected_track_ids,
            &mut self.export_modal.lang_order_csv,
        );
        for act in top_actions {
            self.handle_top_bar_action(ctx, act);
        }

        if let Some(err) = self.engine_error.clone() {
            egui::TopBottomPanel::top("vmax_engine_error")
                .frame(
                    egui::Frame::new()
                        .fill(theme::BG_ERROR_BANNER)
                        .inner_margin(egui::Margin::symmetric(12, 6)),
                )
                .show(ctx, |ui| {
                    ui.label(
                        egui::RichText::new(format!("Playback engine error: {err}"))
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                });
        }

        // 2. Bottom Dock: Full-Width Dual-Scale Timeline ABOVE Single-Row Transport & Export Bar
        egui::TopBottomPanel::bottom("vmax_bottom_dock")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_PANEL)
                    .inner_margin(egui::Margin::same(0)),
            )
            .show(ctx, |ui| {
                let dur = self.duration();
                let is_playing = has_media && !self.playback.paused;
                let chapters = self
                    .media
                    .as_ref()
                    .map(|m| m.chapters.as_slice())
                    .unwrap_or(&[]);

                let snap_active = self.settings.snap_keyframes
                    && self.export_modal.video_mode == crate::core::models::ExportMode::Copy;
                let kfs: &[f64] = if !self.cached_keyframes.is_empty() {
                    &self.cached_keyframes
                } else {
                    self.media
                        .as_ref()
                        .map(|m| m.keyframes.as_slice())
                        .unwrap_or(&[])
                };
                let tl_actions = self.timeline.show(
                    ui,
                    dur,
                    self.playback.time_pos,
                    is_playing,
                    self.session.cut_mode(),
                    self.session.segments(),
                    self.session.selected_uids(),
                    self.session.pending_in(),
                    chapters,
                    kfs,
                    snap_active,
                );
                self.maybe_request_viewport_keyframes(ctx);
                for act in tl_actions {
                    match act {
                        TimelineAction::PausePlayback => {
                            if let Some(mpv) = self.mpv.as_mut() {
                                mpv.set_paused(true);
                            }
                        }
                        TimelineAction::SeekScrub(t) => {
                            if let Some(mpv) = self.mpv.as_mut() {
                                mpv.seek_scrub_throttled(t);
                            }
                        }
                        TimelineAction::SeekExact(t) => {
                            self.seek_manual_exact(t, false);
                        }
                        TimelineAction::SelectSegment {
                            uid,
                            additive,
                            range,
                        } => {
                            self.session.select_segment(&uid, additive, range);
                        }
                        TimelineAction::TrimSegment {
                            uid,
                            start_sec,
                            end_sec,
                        } => {
                            let _ = self.session.trim_segment(&uid, start_sec, end_sec);
                        }
                    }
                }

                // Lean Timeline Edit Dock (40 px bar / 28 px flush controls) below timeline
                egui::Frame::new()
                    .fill(theme::BG_PANEL)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        let effective_t = self.timeline.effective_time(self.playback.time_pos);
                        let transport_view =
                            self.build_transport_view(has_media, effective_t, dur, fps);
                        let transport_actions = show_lean_edit_dock(ui, &transport_view);
                        for act in transport_actions {
                            self.handle_transport_action(ctx, act, effective_t);
                        }
                    });
            });

        // 3. Resizable Right-Hand Segments Panel (single Ctrl+B toggle)
        if self.sidebar_open {
            let max_sidebar_w = (ctx.screen_rect().width() * 0.45).clamp(380.0, 600.0);
            egui::SidePanel::right("vmax_segments_panel")
                .resizable(true)
                .default_width(392.0)
                .min_width(356.0)
                .max_width(max_sidebar_w)
                .frame(
                    egui::Frame::new()
                        .fill(theme::BG_PANEL)
                        .inner_margin(egui::Margin::same(10))
                        .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE)),
                )
                .show(ctx, |ui| {
                    let chapter_count = self.media.as_ref().map(|m| m.chapters.len()).unwrap_or(0);
                    let media_duration = self.duration();
                    let effective_export_duration: f64 = self
                        .session
                        .export_ranges_with_scope(media_duration, true)
                        .iter()
                        .map(|(s, e)| (e - s).max(0.0))
                        .sum();
                    let mut sb_view = SidebarView {
                        filter_query: &mut self.sidebar_filter_query,
                        chapter_count,
                        source_bytes: self.source_bytes,
                        media_duration,
                        effective_export_duration,
                        cut_mode: self.session.cut_mode(),
                        can_split: has_media
                            && self.session.can_split_at(
                                self.timeline.effective_time(self.playback.time_pos),
                                media_duration,
                            ),
                        join_has_gap: self.session.selected_join_has_gap(),
                    };
                    let sb_actions = show_sidebar(
                        ui,
                        self.session.segments(),
                        self.session.selected_uids(),
                        &mut self.segment_editor,
                        &mut sb_view,
                        has_media,
                    );
                    for act in sb_actions {
                        match act {
                            SidebarAction::SelectSegment {
                                uid,
                                additive,
                                range,
                            } => {
                                self.session.select_segment(&uid, additive, range);
                                if self.session.is_selected(&uid)
                                    && let Some(seg) = self.session.get_segment(&uid)
                                {
                                    self.timeline.ensure_range_visible(
                                        seg.start_sec,
                                        seg.end_sec,
                                        self.duration(),
                                    );
                                }
                            }
                            SidebarAction::ToggleEnabled(uid) => {
                                let _ = self.session.toggle_segment_enabled(&uid);
                            }
                            SidebarAction::EnableAll => {
                                let _ = self.session.set_all_enabled(true);
                            }
                            SidebarAction::DisableAll => {
                                let _ = self.session.set_all_enabled(false);
                            }
                            SidebarAction::InvertEnabled => {
                                let _ = self.session.invert_enabled();
                            }
                            SidebarAction::CheckVisible(uids) => {
                                let _ = self.session.enable_segments(&uids);
                            }
                            SidebarAction::ImportChapters => self.import_chapters(),
                            SidebarAction::JumpTo(t) => {
                                self.seek_manual_exact(t, true);
                            }
                            SidebarAction::PlaySegment(uid) => self.play_segment(&uid),
                            SidebarAction::SplitSelected => self.split_selected(),
                            SidebarAction::MergeSelected => self.merge_selected(),
                            SidebarAction::ToggleSelectedEnabled => {
                                let _ = self.session.toggle_selected_enabled();
                            }
                            SidebarAction::DeleteSelected => self.delete_selected(),
                            SidebarAction::DeleteSegment(uid) => {
                                let _ = self.session.delete_segment_by_uid(&uid);
                            }
                            SidebarAction::UpdateSegment {
                                uid,
                                name,
                                start_sec,
                                end_sec,
                            } => {
                                if let Ok((s, e)) =
                                    self.session.update_segment(&uid, name, start_sec, end_sec)
                                {
                                    self.timeline.ensure_range_visible(s, e, self.duration());
                                }
                            }
                            SidebarAction::PinStartToPlayhead(uid) => {
                                let mut t = self.playback.time_pos;
                                if self.settings.snap_keyframes
                                    && self.export_modal.video_mode
                                        == crate::core::models::ExportMode::Copy
                                {
                                    let kfs: &[f64] = if !self.cached_keyframes.is_empty() {
                                        &self.cached_keyframes
                                    } else {
                                        self.media
                                            .as_ref()
                                            .map(|m| m.keyframes.as_slice())
                                            .unwrap_or(&[])
                                    };
                                    if !kfs.is_empty() {
                                        t = crate::core::timecode::snap_to_nearest_keyframe(
                                            t,
                                            kfs,
                                            None,
                                            crate::core::timecode::SnapDirection::Before,
                                        );
                                    }
                                }
                                let _ = self.session.pin_start_to_playhead(&uid, t);
                            }
                            SidebarAction::PinEndToPlayhead(uid) => {
                                let _ = self.session.pin_end_to_playhead(
                                    &uid,
                                    self.playback.time_pos,
                                    self.duration(),
                                );
                            }
                        }
                    }
                });
        }

        // 4. Central Video Viewport + Integrated 36 px Player Strip
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG_CANVAS))
            .show(ctx, |ui| {
                let dur = self.duration();
                let effective_t = self.timeline.effective_time(self.playback.time_pos);
                let mut player_actions = Vec::new();
                egui::TopBottomPanel::bottom("vmax_viewport_player_strip")
                    .resizable(false)
                    .frame(
                        egui::Frame::new()
                            .fill(theme::BG_PANEL)
                            .inner_margin(egui::Margin::symmetric(10, 5))
                            .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_SUBTLE)),
                    )
                    .show_inside(ui, |ui| {
                        let transport_view =
                            self.build_transport_view(has_media, effective_t, dur, fps);
                        player_actions = show_viewport_player_strip(ui, &transport_view);
                    });
                for act in player_actions {
                    self.handle_transport_action(ctx, act, effective_t);
                }

                let is_hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
                match show_viewport(
                    ui,
                    has_media,
                    self.gl_renderer.as_ref(),
                    self.brand_lockup.as_ref(),
                    self.demo_frame.as_ref(),
                    self.session.pending_in(),
                    is_hovering_files,
                ) {
                    ViewportAction::OpenVideoDialog => {
                        if let Some(path) = rfd::FileDialog::new().pick_file() {
                            self.open_path(ctx, path);
                        }
                    }
                    ViewportAction::TogglePlay => {
                        self.handle_shortcut(ctx, ShortcutAction::TogglePlay);
                    }
                    ViewportAction::None => {}
                }
            });

        // 5. Centered Modals (with unified backdrop scrim)
        if self.any_modal_open() {
            show_modal_backdrop(ctx);
        }
        if self.export_modal.open
            && let Some(media) = self.media.as_deref()
        {
            let checked_count = self.session.enabled_count();
            let total_clips = self.session.segment_count();
            let ranges = self
                .session
                .export_ranges_with_scope(media.duration, self.export_modal.export_checked_only);
            let total_duration_sec: f64 = ranges.iter().map(|(s, e)| (e - s).max(0.0)).sum();
            let estimated_bytes = self.source_bytes.and_then(|src_bytes| {
                if media.duration <= 0.0 || total_duration_sec <= 0.0 {
                    None
                } else {
                    let ratio = (total_duration_sec / media.duration).clamp(0.0, 1.0);
                    Some((src_bytes as f64 * ratio).round() as u64)
                }
            });
            match show_export_dialog(
                ctx,
                &mut self.export_modal,
                media,
                self.session.cut_mode(),
                self.settings.output_dir_mode,
                checked_count,
                total_clips,
                &ranges,
                self.session.segments(),
                total_duration_sec,
                estimated_bytes,
            ) {
                ExportDialogOutcome::None => {}
                ExportDialogOutcome::StartExport => self.start_export(ctx),
                ExportDialogOutcome::SetOutputDir(dir) => {
                    let s = dir.to_string_lossy().into_owned();
                    self.settings.output_dir_mode = OutputDirMode::Custom;
                    self.settings.default_output_dir = s.clone();
                    self.export_modal.output_dir = s;
                    let _ = save_settings(&self.settings);
                }
                ExportDialogOutcome::UseSourceDir => {
                    self.settings.output_dir_mode = OutputDirMode::SameAsSource;
                    self.export_modal.output_dir.clear();
                    let _ = save_settings(&self.settings);
                }
                ExportDialogOutcome::ResetDefaults => {
                    let mut reset = ExportModalState::from_defaults(&self.settings, Some(media));
                    reset.open = true;
                    reset.active_tab = self.export_modal.active_tab;
                    self.export_modal = reset;
                    self.set_status_toast("Export options reset to Settings.");
                }
            }
        }

        if let Some(updated_settings) = show_preferences_dialog(ctx, &mut self.prefs_modal) {
            self.settings = updated_settings;
            self.export_modal.video_mode = self.settings.default_export_mode;
            self.export_modal.merge = !self.settings.default_separate_export;
            self.export_modal.snap_to_keyframes = self.settings.snap_keyframes;
            self.export_modal.video_encoder = self.settings.default_encoder;
            self.export_modal.crf = self.settings.default_crf;
            self.export_modal.output_dir = match self.settings.output_dir_mode {
                OutputDirMode::SameAsSource => String::new(),
                OutputDirMode::Custom => self.settings.default_output_dir.clone(),
            };
            self.export_modal.lang_order_csv = self.settings.lang_priority.join(",");
            self.export_modal.container_format = self.settings.default_container;
            self.export_modal.avoid_negative_ts = self.settings.avoid_negative_ts;
            self.export_modal.mov_faststart = self.settings.mov_faststart;
            self.export_modal.preserve_metadata = self.settings.preserve_metadata;
            self.export_modal.preserve_chapters = self.settings.preserve_chapters;
            self.export_modal.conflict_policy = self.settings.conflict_policy;
            match save_settings(&self.settings) {
                Ok(()) => self.set_status_toast("Settings saved."),
                Err(e) => self.set_status_toast(format!("Could not save settings: {e}")),
            }
        }

        if show_export_progress_dialog(ctx, &mut self.progress_modal) {
            self.coordinator.cancel_export();
            self.progress_modal.status = "Canceling export...".to_string();
        }

        show_about_dialog(ctx, &mut self.about_open, self.brand_lockup.as_ref());

        match show_unsaved_changes_dialog(ctx, &mut self.confirm_close_open) {
            UnsavedChangesOutcome::SaveAndClose => {
                self.save_project();
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            UnsavedChangesOutcome::DiscardAndClose => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            UnsavedChangesOutcome::Cancel | UnsavedChangesOutcome::None => {}
        }

        // Non-blocking floating status toast (skipped in demo screenshot mode)
        if self.demo_frame.is_none()
            && let Some(set_at) = self.status_toast_at
        {
            let ttl = Duration::from_secs(4);
            let elapsed = set_at.elapsed();
            if elapsed < ttl && !self.status_toast.is_empty() {
                let mut dismiss = false;
                egui::Area::new(egui::Id::new("vmax_status_toast"))
                    .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 62.0))
                    .order(egui::Order::Foreground)
                    .interactable(true)
                    .show(ctx, |ui| {
                        egui::Frame::new()
                            .fill(theme::BG_ELEVATED)
                            .stroke(egui::Stroke::new(1.0_f32, theme::BORDER_STRONG))
                            .corner_radius(egui::CornerRadius::same(theme::RADIUS_MD))
                            .inner_margin(egui::Margin::symmetric(12, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(&self.status_toast)
                                            .size(12.5)
                                            .color(theme::TEXT_PRIMARY),
                                    );
                                    if theme::danger_icon_button(
                                        ui,
                                        theme::Icon::Close,
                                        egui::Vec2::splat(20.0),
                                        true,
                                        "Dismiss notification",
                                    )
                                    .clicked()
                                    {
                                        dismiss = true;
                                    }
                                });
                            });
                    });
                if dismiss {
                    self.status_toast_at = None;
                } else {
                    ctx.request_repaint_after(ttl.saturating_sub(elapsed));
                }
            } else {
                self.status_toast_at = None;
            }
        }
    }
}
