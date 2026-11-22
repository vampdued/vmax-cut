//! Thin `VmaxCutApp` coordinator owning `eframe::App` lifecycle and routing typed UI actions
//! to `EditingSession`, `MediaCoordinator`, `MpvEngine`, and `ExportPlan`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use egui::{Align2, Color32, ColorImage, TextureOptions};

use crate::config::{
    AppSettings, SidebarSide, TimelineScrollMode, WorkspaceLayoutMode, load_settings, save_settings,
};
use crate::core::models::{CutMode, ExportMode, MediaInfo, Segment};
use crate::core::session::{EditingSession, QueueStep};
use crate::core::timecode::{clamp_time, format_timecode};
use crate::engine::coordinator::{CoordinatorEvent, MediaCoordinator};
use crate::engine::export_plan::{
    ExportConfigInput, build_export_job_config, estimate_output_bytes,
};
use crate::player::gl_renderer::{MpvGlRenderer, platform_get_proc_address};
use crate::player::mpv_engine::{MpvEngine, PlaybackSnapshot};
use crate::theme;
use crate::ui::dialogs::{
    ExportDialogOutcome, ExportModalState, ExportProgressModal, PreferencesModalState,
    show_about_dialog, show_export_dialog, show_export_progress_dialog, show_preferences_dialog,
};
use crate::ui::shortcuts::{ShortcutAction, poll_shortcuts};
use crate::ui::sidebar::{InspectorDraft, SidebarAction, SidebarViewOptions, show_sidebar};
use crate::ui::timeline::{TimelineAction, TimelineState};
use crate::ui::top_bar::{TopBarAction, TopBarView, show_top_bar};
use crate::ui::transport::{TransportAction, TransportView, show_transport_and_edit_bar};
use crate::ui::viewport::{ViewportAction, show_viewport};

pub struct VmaxCutApp {
    settings: AppSettings,
    mpv: Option<MpvEngine>,
    gl_renderer: Option<Arc<Mutex<MpvGlRenderer>>>,
    playback: PlaybackSnapshot,
    selected_audio_track: Option<i64>,
    selected_sub_track: Option<i64>,

    coordinator: MediaCoordinator,

    media: Option<Arc<MediaInfo>>,
    current_video_path: Option<PathBuf>,
    session: EditingSession,

    thumbnails: Vec<(f64, egui::TextureHandle)>,
    brand_lockup: Option<egui::TextureHandle>,
    demo_frame: Option<egui::TextureHandle>,
    loop_clip: bool,
    sidebar_filter_query: String,
    sidebar_scroll_to_uid: Option<String>,
    waveform_peaks: Vec<f32>,
    timeline: TimelineState,
    inspector: InspectorDraft,

    export_modal: ExportModalState,
    prefs_modal: PreferencesModalState,
    progress_modal: ExportProgressModal,
    about_open: bool,
    confirm_close_open: bool,
    allow_close: bool,
    status_toast: String,
    engine_error: Option<String>,
    initial_path: Option<PathBuf>,
}

impl VmaxCutApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_path: Option<PathBuf>) -> Self {
        theme::apply_theme(&cc.egui_ctx);
        let settings = load_settings();

        let status_toast = "Ready".to_string();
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
                1280,
                720,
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
            media: None,
            current_video_path: None,
            session: EditingSession::new(),
            thumbnails: Vec::new(),
            brand_lockup,
            demo_frame: None,
            loop_clip: false,
            sidebar_filter_query: String::new(),
            sidebar_scroll_to_uid: None,
            waveform_peaks: Vec::new(),
            timeline: TimelineState::default(),
            inspector: InspectorDraft::default(),
            export_modal,
            prefs_modal,
            progress_modal: ExportProgressModal::default(),
            about_open: false,
            confirm_close_open: false,
            allow_close: false,
            status_toast,
            engine_error,
            initial_path,
        }
    }

    fn load_brand_lockup(ctx: &egui::Context) -> Option<egui::TextureHandle> {
        let bytes = include_bytes!("../../assets/brand/vmax-lockup-white-2000.png");
        let img = image::load_from_memory(bytes).ok()?.to_rgba8();
        let (w, h) = img.dimensions();
        let ci = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
        Some(ctx.load_texture("vmax_brand_lockup", ci, TextureOptions::LINEAR))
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
        self.current_video_path = Some(path.clone());
        self.media = None;
        self.playback = PlaybackSnapshot::default();
        self.selected_audio_track = None;
        self.selected_sub_track = None;
        self.thumbnails.clear();
        self.demo_frame = None;
        self.waveform_peaks.clear();
        self.timeline.reset_zoom();
        self.session.reset_for_new_media(reset_segments);
        if let Some(renderer) = &self.gl_renderer
            && let Ok(guard) = renderer.lock()
        {
            guard.invalidate();
        }
        self.status_toast = format!("Loading {}...", path.display());

        if let Some(mpv) = self.mpv.as_mut()
            && let Err(e) = mpv.load_file(&path)
        {
            self.status_toast = e;
        }

        self.coordinator.begin_media_load(path, ctx.clone());
    }

    fn load_project(&mut self, ctx: &egui::Context, path: &Path) {
        let fps = self.media.as_ref().map(|m| m.avg_fps).unwrap_or(30.0);
        match self.session.load_project_from_file(path, fps) {
            Ok(video_path) => {
                self.load_video(ctx, video_path, false);
                self.status_toast = format!("Loaded project {}", path.display());
            }
            Err(e) => self.status_toast = e,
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
                Ok(()) => self.status_toast = format!("Saved {}", path.display()),
                Err(e) => self.status_toast = e,
            }
        }
    }

    fn import_csv(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("CSV", &["csv"])
            .pick_file()
        else {
            return;
        };
        let fps = self
            .media
            .as_ref()
            .map(|m| m.avg_fps)
            .filter(|&f| f > 0.0)
            .unwrap_or(self.playback.fps);
        match self.session.import_csv_from_file(&path, fps) {
            Ok(n) => {
                self.status_toast = format!(
                    "Imported {n} {} from CSV.",
                    if n == 1 { "clip" } else { "clips" }
                );
            }
            Err(e) => self.status_toast = e,
        }
    }

    fn export_csv(&mut self) {
        if self.session.is_empty() {
            return;
        }
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("CSV", &["csv"])
            .set_file_name("clips.csv")
            .save_file()
        {
            match self.session.export_csv_to_file(&path) {
                Ok(n) => {
                    self.status_toast = format!("Exported {n} clips to {}", path.display());
                }
                Err(e) => self.status_toast = e,
            }
        }
    }

    fn drain_coordinator_events(&mut self, ctx: &egui::Context) {
        for event in self.coordinator.poll(self.settings.cache_max_bytes, ctx) {
            match event {
                CoordinatorEvent::ProbeLoaded(info) => {
                    let kf_count = info.keyframes.len();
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
                    self.media = Some(info);
                    self.status_toast = format!("{kf_count} keyframes indexed");
                }
                CoordinatorEvent::ProbeFailed(e) => {
                    self.status_toast = format!("Probe failed: {e}");
                }
                CoordinatorEvent::ThumbnailsReady { generation, frames } => {
                    self.thumbnails = frames
                        .into_iter()
                        .enumerate()
                        .map(|(i, (ts, rgba, w, h))| {
                            let img =
                                ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                            let tex = ctx.load_texture(
                                format!("vmax_thumb_{}_{i}", generation.0),
                                img,
                                TextureOptions::LINEAR,
                            );
                            (ts, tex)
                        })
                        .collect();
                }
                CoordinatorEvent::WaveformProgress { peaks, finished } => {
                    self.waveform_peaks = peaks;
                    if finished && let Some(m) = &self.media {
                        self.status_toast = format!("{} keyframes indexed", m.keyframes.len());
                    }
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
            .tick_playback_queue(self.playback.time_pos, self.loop_clip)
        {
            QueueStep::None => {}
            QueueStep::SeekAndPlay(t) => {
                self.timeline.ensure_time_visible(
                    t,
                    self.duration(),
                    self.settings.timeline_scroll_mode,
                );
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
        self.settings.snap_keyframes = !self.settings.snap_keyframes;
        self.export_modal.snap_to_keyframes = self.settings.snap_keyframes;
        let _ = save_settings(&self.settings);
        self.status_toast = if self.settings.snap_keyframes {
            "Keyframe snap: On".to_string()
        } else {
            "Keyframe snap: Off".to_string()
        };
    }

    fn handle_shortcut(&mut self, action: ShortcutAction) {
        let dur = self.duration();
        match action {
            ShortcutAction::TogglePlay => {
                self.session.clear_playback_queue();
                let mode = self.settings.timeline_scroll_mode;
                if let Some(mpv) = self.mpv.as_mut() {
                    let was_paused = self.playback.paused;
                    mpv.toggle_pause();
                    if was_paused && mode != TimelineScrollMode::Off {
                        self.timeline
                            .ensure_time_visible(self.playback.time_pos, dur, mode);
                    }
                }
            }
            ShortcutAction::StepBackward => {
                let prev = self.playback.time_pos;
                let mode = self.settings.timeline_scroll_mode;
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.frame_step(false);
                    let est = (prev - (1.0 / self.playback.fps.max(24.0))).max(0.0);
                    self.timeline.follow_time(est, prev, dur, mode);
                }
            }
            ShortcutAction::StepForward => {
                let prev = self.playback.time_pos;
                let mode = self.settings.timeline_scroll_mode;
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.frame_step(true);
                    let est = clamp_time(prev + (1.0 / self.playback.fps.max(24.0)), dur);
                    self.timeline.follow_time(est, prev, dur, mode);
                }
            }
            ShortcutAction::SeekRelative(delta) => {
                let prev = self.playback.time_pos;
                let mode = self.settings.timeline_scroll_mode;
                if let Some(mpv) = self.mpv.as_mut() {
                    let target = mpv.seek_relative(f64::from(delta));
                    self.timeline.follow_time(target, prev, dur, mode);
                }
            }
            ShortcutAction::JumpStart => {
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.seek_exact(0.0);
                }
                self.timeline
                    .ensure_time_visible(0.0, dur, self.settings.timeline_scroll_mode);
            }
            ShortcutAction::JumpEnd => {
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.seek_exact(dur);
                }
                self.timeline
                    .ensure_time_visible(dur, dur, self.settings.timeline_scroll_mode);
            }
            ShortcutAction::PrevBoundary => {
                let prev_pos = self.playback.time_pos;
                if let Some(prev) = self.session.prev_boundary(prev_pos) {
                    if let Some(mpv) = self.mpv.as_mut() {
                        mpv.seek_exact(prev);
                    }
                    self.timeline.follow_time(
                        prev,
                        prev_pos,
                        dur,
                        self.settings.timeline_scroll_mode,
                    );
                }
            }
            ShortcutAction::NextBoundary => {
                let prev_pos = self.playback.time_pos;
                if let Some(next) = self.session.next_boundary(prev_pos) {
                    if let Some(mpv) = self.mpv.as_mut() {
                        mpv.seek_exact(next);
                    }
                    self.timeline.follow_time(
                        next,
                        prev_pos,
                        dur,
                        self.settings.timeline_scroll_mode,
                    );
                }
            }
            ShortcutAction::MarkIn => {
                let kfs = self
                    .media
                    .as_ref()
                    .map(|m| m.keyframes.as_slice())
                    .unwrap_or(&[]);
                self.session.mark_in(
                    self.playback.time_pos,
                    dur,
                    self.settings.snap_keyframes,
                    kfs,
                );
            }
            ShortcutAction::MarkOut => {
                if let Err(err) = self.session.mark_out(self.playback.time_pos, dur) {
                    self.status_toast = err;
                }
            }
            ShortcutAction::CancelIn => self.session.cancel_pending_in(),
            ShortcutAction::SplitAtPlayhead => self.split_selected(),
            ShortcutAction::MergeSelected => self.merge_selected(),
            ShortcutAction::DeleteSelected => self.delete_selected(),
            ShortcutAction::PlaySelectedClip => {
                if let Some(uid) = self.session.first_selected_uid().map(str::to_string) {
                    self.play_clip(&uid);
                }
            }
            ShortcutAction::PreviewAll => self.preview_all(),
            ShortcutAction::ZoomIn => {
                let anchor = self.timeline.effective_time(self.playback.time_pos);
                self.timeline.zoom_by_anchored(1.25, dur, anchor);
            }
            ShortcutAction::ZoomOut => {
                let anchor = self.timeline.effective_time(self.playback.time_pos);
                self.timeline.zoom_by_anchored(0.8, dur, anchor);
            }
            ShortcutAction::ZoomReset => self.timeline.reset_zoom(),
            ShortcutAction::Undo => {
                if let Ok(Some(lbl)) = self.session.undo() {
                    self.status_toast = format!("Undid: {lbl}");
                }
            }
            ShortcutAction::Redo => {
                if let Ok(Some(lbl)) = self.session.redo() {
                    self.status_toast = format!("Redid: {lbl}");
                }
            }
            ShortcutAction::SaveProject => self.save_project(),
            ShortcutAction::OpenExport => {
                if self.media.is_some() {
                    self.export_modal.open = true;
                }
            }
            ShortcutAction::QuickSnapshot => self.take_quick_snapshot(),
            ShortcutAction::ToggleSidebar => {
                self.settings.workspace_mode =
                    if self.settings.workspace_mode == WorkspaceLayoutMode::Focus {
                        WorkspaceLayoutMode::Standard
                    } else {
                        WorkspaceLayoutMode::Focus
                    };
                let _ = save_settings(&self.settings);
                self.status_toast = format!("Workspace: {}", self.settings.workspace_mode.label());
            }
            ShortcutAction::CycleWorkspaceLayout => {
                self.settings.workspace_mode = self.settings.workspace_mode.next();
                let _ = save_settings(&self.settings);
                self.status_toast = format!("Workspace: {}", self.settings.workspace_mode.label());
            }
            ShortcutAction::ToggleSnap => self.toggle_snap(),
            ShortcutAction::SelectAll => {
                self.session.select_all();
                self.status_toast = format!("Selected {} clips", self.session.selected_count());
            }
            ShortcutAction::ToggleSelectedExport => {
                if let Ok(n) = self.session.toggle_selected_enabled()
                    && n > 0
                {
                    let en = self.session.enabled_count();
                    let tot = self.session.segment_count();
                    self.status_toast = format!("Export selection: {en}/{tot} clips checked");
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
            TopBarAction::ImportCsv => self.import_csv(),
            TopBarAction::ExportCsv => self.export_csv(),
            TopBarAction::OpenExportModal => self.export_modal.open = true,
            TopBarAction::OpenPreferences => self.prefs_modal.open_with(&self.settings),
            TopBarAction::OpenAbout => self.about_open = true,
            TopBarAction::QuickSnapshot => self.take_quick_snapshot(),
            TopBarAction::PreviewExternalEdl => {
                if let Some(vp) = &self.current_video_path {
                    let ranges = self.session.export_ranges(self.duration());
                    if let Err(e) = MpvEngine::launch_external_edl(vp, &ranges) {
                        self.status_toast = e;
                    }
                }
            }
            TopBarAction::SplitSelected => self.split_selected(),
            TopBarAction::MergeSelected => self.merge_selected(),
            TopBarAction::DeleteSelected => self.delete_selected(),
            TopBarAction::SetWorkspaceMode(mode) => {
                self.settings.workspace_mode = mode;
                let _ = save_settings(&self.settings);
                self.status_toast = format!("Workspace: {}", mode.label());
            }
            TopBarAction::Shortcut(sa) => self.handle_shortcut(sa),
        }
    }

    fn handle_transport_action(&mut self, action: TransportAction, effective_t: f64) {
        let dur = self.duration();
        match action {
            TransportAction::Shortcut(sa) => self.handle_shortcut(sa),
            TransportAction::ToggleLoop => self.loop_clip = !self.loop_clip,
            TransportAction::SetSpeed(spd) => {
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.set_speed(spd);
                }
            }
            TransportAction::SetVolume(vol) => {
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.set_volume(vol);
                }
            }
            TransportAction::ToggleMute => {
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.toggle_mute();
                }
            }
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
            TransportAction::SplitSelected => self.split_selected(),
            TransportAction::MergeSelected => self.merge_selected(),
            TransportAction::DeleteSelected => self.delete_selected(),
            TransportAction::ToggleSnap => self.toggle_snap(),
            TransportAction::SetCutMode(mode) => self.session.set_cut_mode(mode),
            TransportAction::CycleScrollMode => {
                self.settings.timeline_scroll_mode = self.settings.timeline_scroll_mode.next();
                self.timeline.resume_auto_scroll();
                let _ = save_settings(&self.settings);
            }
            TransportAction::ZoomReset => self.timeline.reset_zoom(),
            TransportAction::ZoomBy(factor) => {
                self.timeline.zoom_by_anchored(factor, dur, effective_t);
            }
            TransportAction::SetZoom(val) => {
                self.timeline.set_zoom_anchored(val, dur, effective_t);
            }
        }
    }

    fn split_selected(&mut self) {
        if let Err(e) = self.session.split_selected(self.playback.time_pos) {
            self.status_toast = e;
        }
    }

    fn merge_selected(&mut self) {
        if let Err(e) = self.session.merge_selected() {
            self.status_toast = e;
        }
    }

    fn delete_selected(&mut self) {
        if let Err(e) = self.session.delete_selected() {
            self.status_toast = e;
        }
    }

    fn recolor_selected(&mut self, color: String) {
        if let Err(e) = self.session.recolor_selected(&color) {
            self.status_toast = e;
        }
    }

    fn play_clip(&mut self, uid: &str) {
        let dur = self.duration();
        if let Some(s) = self.session.queue_clip(uid) {
            self.timeline
                .ensure_time_visible(s, dur, self.settings.timeline_scroll_mode);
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
                .ensure_time_visible(first_start, dur, self.settings.timeline_scroll_mode);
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
            Ok(()) => self.status_toast = format!("Snapshot saved: {}", out.display()),
            Err(e) => self.status_toast = e,
        }
    }

    fn start_export(&mut self, ctx: &egui::Context) {
        let Some(media) = self.media.clone() else {
            return;
        };
        let ranges = self
            .session
            .export_ranges_with_scope(media.duration, self.export_modal.export_checked_only);
        let cfg = match build_export_job_config(ExportConfigInput {
            media,
            ranges,
            video_mode: self.export_modal.video_mode,
            video_encoder: self.export_modal.video_encoder,
            crf: self.export_modal.crf,
            merge: self.export_modal.merge,
            autocrop: self.export_modal.autocrop,
            snap_to_keyframes: self.export_modal.snap_to_keyframes,
            output_template: &self.export_modal.output_template,
            output_dir: &self.export_modal.output_dir,
            lang_order_csv: &self.export_modal.lang_order_csv,
            selected_track_ids: self
                .export_modal
                .selected_track_ids
                .iter()
                .copied()
                .collect(),
        }) {
            Ok(cfg) => cfg,
            Err(e) => {
                self.status_toast = e;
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
        waveform_peaks: Vec<f32>,
        thumbnails: Vec<(f64, egui::TextureHandle)>,
        demo_frame: impl Into<Option<egui::TextureHandle>>,
        playhead_sec: f64,
        selected_uid: Option<String>,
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
        self.export_modal = ExportModalState::from_defaults(&self.settings, Some(&media));
        self.status_toast = format!("{} keyframes indexed", media.keyframes.len());
        self.media = Some(media);
        self.session.load_demo_segments(segments);
        if let Some(uid) = selected_uid {
            self.session.select_segment(&uid, false, false);
        }
        self.waveform_peaks = waveform_peaks;
        self.thumbnails = thumbnails;
        self.demo_frame = demo_frame.into();
    }

    pub fn set_cut_mode(&mut self, mode: CutMode) {
        self.session.set_cut_mode(mode);
    }

    pub fn set_workspace_mode(&mut self, mode: WorkspaceLayoutMode) {
        self.settings.workspace_mode = mode;
    }

    pub fn select_all_demo_clips(&mut self) {
        self.session.select_all();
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

    pub fn open_export_modal(&mut self, mode: ExportMode) {
        self.export_modal.video_mode = mode;
        self.export_modal.open = true;
    }

    pub fn open_progress_modal(&mut self, fraction: f32, status: &str) {
        self.progress_modal.open = true;
        self.progress_modal.running = true;
        self.progress_modal.fraction = fraction;
        self.progress_modal.status = status.to_string();
        self.progress_modal.error = None;
    }

    pub fn open_about_modal(&mut self) {
        self.about_open = true;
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
        if let Some(p) = self.initial_path.take() {
            self.open_path(ctx, p);
        }

        self.drain_coordinator_events(ctx);

        if let Some(mpv) = self.mpv.as_mut() {
            mpv.flush_pending_scrub();
            self.playback = mpv.poll_snapshot();
            if !self.playback.paused {
                ctx.request_repaint();
            }
        }
        self.tick_playback_queue();

        // Handle OS drag-and-drop files
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(path) = dropped.into_iter().find_map(|f| f.path) {
            self.open_path(ctx, path);
        }

        // Focus-safe shortcuts
        if let Some(action) = poll_shortcuts(ctx) {
            self.handle_shortcut(action);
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

        // 1. Unified Single Top Workspace Bar
        let top_actions = show_top_bar(
            ctx,
            &TopBarView {
                has_media,
                can_export,
                has_segments: !self.session.is_empty(),
                can_undo: self.session.can_undo(),
                can_redo: self.session.can_redo(),
                selected_count: self.session.selected_count(),
                workspace_mode: self.settings.workspace_mode,
                media: self.media.as_deref(),
                current_video_path: self.current_video_path.as_deref(),
                playback_video_width: self.playback.video_width,
                playback_video_height: self.playback.video_height,
            },
        );
        for act in top_actions {
            self.handle_top_bar_action(ctx, act);
        }

        if let Some(err) = self.engine_error.clone() {
            egui::TopBottomPanel::top("vmax_engine_error")
                .frame(
                    egui::Frame::new()
                        .fill(Color32::from_rgb(0x6E, 0x1A, 0x1A))
                        .inner_margin(egui::Margin::symmetric(12, 6)),
                )
                .show(ctx, |ui| {
                    ui.label(
                        egui::RichText::new(format!("Playback Engine Error: {err}"))
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                });
        }

        // 2. Slim Bottom Status Bar
        egui::TopBottomPanel::bottom("vmax_status_bar")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_PANEL)
                    .inner_margin(egui::Margin::symmetric(10, 4)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let mode_hint = if self.session.cut_mode() == CutMode::Cut {
                        "Cut Mode: marked clips will be removed on export."
                    } else {
                        "Keep Mode: marked clips will be kept on export."
                    };
                    ui.label(
                        egui::RichText::new(mode_hint)
                            .small()
                            .color(theme::TEXT_SECONDARY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(&self.status_toast)
                                .small()
                                .color(theme::TEXT_SECONDARY),
                        );
                    });
                });
            });

        // 3. Bottom Dock: Transport + Editing/Zoom + Timeline
        egui::TopBottomPanel::bottom("vmax_bottom_dock")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_PANEL)
                    .inner_margin(egui::Margin::symmetric(10, 6)),
            )
            .show(ctx, |ui| {
                let effective_t = self.timeline.effective_time(self.playback.time_pos);
                let dur = self.duration();

                let transport_actions = show_transport_and_edit_bar(
                    ui,
                    &TransportView {
                        has_media,
                        effective_t,
                        duration: dur,
                        fps,
                        playback: &self.playback,
                        media: self.media.as_deref(),
                        loop_clip: self.loop_clip,
                        selected_audio_track: self.selected_audio_track,
                        selected_sub_track: self.selected_sub_track,
                        has_pending_in: self.session.pending_in().is_some(),
                        selected_count: self.session.selected_count(),
                        snap_keyframes: self.settings.snap_keyframes,
                        cut_mode: self.session.cut_mode(),
                        scroll_mode: self.settings.timeline_scroll_mode,
                        zoom: self.timeline.zoom,
                    },
                );
                for act in transport_actions {
                    self.handle_transport_action(act, effective_t);
                }

                ui.add_space(4.0);

                // Custom 60 fps LOD-culled timeline
                let active_intervals = self.session.active_intervals(dur);
                let keyframes = self
                    .media
                    .as_ref()
                    .map(|m| m.keyframes.as_slice())
                    .unwrap_or(&[]);
                let is_playing = has_media && !self.playback.paused;
                let tl_actions = self.timeline.show(
                    ui,
                    dur,
                    self.playback.time_pos,
                    is_playing,
                    self.settings.timeline_scroll_mode,
                    self.session.pending_in(),
                    self.session.cut_mode(),
                    self.session.segments(),
                    &active_intervals,
                    self.session.selected_uids(),
                    keyframes,
                    &self.thumbnails,
                    &self.waveform_peaks,
                    self.settings.hover_scrub,
                );
                for act in tl_actions {
                    match act {
                        TimelineAction::SeekScrub(t) => {
                            if let Some(mpv) = self.mpv.as_mut() {
                                mpv.seek_scrub_throttled(t);
                            }
                        }
                        TimelineAction::SeekExact(t) => {
                            if let Some(mpv) = self.mpv.as_mut() {
                                mpv.seek_exact(t);
                            }
                        }
                        TimelineAction::SelectSegment {
                            uid,
                            additive,
                            range,
                        } => {
                            self.sidebar_scroll_to_uid = Some(uid.clone());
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
            });

        // 4. Customizable Clip Bin Sidebar (`Standard` / `Triage`, hidden in `Focus`)
        if self.settings.workspace_mode != WorkspaceLayoutMode::Focus {
            let triage_mode = self.settings.workspace_mode == WorkspaceLayoutMode::Triage;
            let screen_w = ctx.screen_rect().width().max(900.0);
            let default_w = if triage_mode {
                (screen_w * 0.58).clamp(500.0, 920.0)
            } else {
                310.0
            };
            let min_w = if triage_mode { 460.0 } else { 270.0 };
            let panel_id = if triage_mode {
                "vmax_sidebar_triage"
            } else {
                "vmax_sidebar"
            };
            let panel = match self.settings.sidebar_side {
                SidebarSide::Right => egui::SidePanel::right(panel_id),
                SidebarSide::Left => egui::SidePanel::left(panel_id),
            };
            panel
                .resizable(true)
                .default_width(default_w)
                .min_width(min_w)
                .frame(
                    egui::Frame::new()
                        .fill(theme::BG_PANEL)
                        .inner_margin(egui::Margin::same(10)),
                )
                .show(ctx, |ui| {
                    let scroll_uid = self.sidebar_scroll_to_uid.take();
                    let mut view_opts = SidebarViewOptions {
                        compact_rows: &mut self.settings.compact_clip_rows,
                        inspector_expanded: &mut self.settings.inspector_expanded,
                        filter_query: &mut self.sidebar_filter_query,
                        triage_mode,
                        sidebar_side: self.settings.sidebar_side,
                    };
                    let sb_actions = show_sidebar(
                        ui,
                        self.session.segments(),
                        self.session.selected_uids(),
                        &mut self.inspector,
                        &mut view_opts,
                        fps,
                        has_media,
                        scroll_uid.as_deref(),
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
                            SidebarAction::EnableOnly(uid) => {
                                let _ = self.session.enable_only_segment(&uid);
                            }
                            SidebarAction::ToggleSelectedEnabled => {
                                let _ = self.session.toggle_selected_enabled();
                            }
                            SidebarAction::MergeSelected => self.merge_selected(),
                            SidebarAction::ToggleSidebarSide => {
                                self.settings.sidebar_side = self.settings.sidebar_side.toggle();
                                let _ = save_settings(&self.settings);
                            }
                            SidebarAction::LayoutOptionChanged => {
                                let _ = save_settings(&self.settings);
                            }
                            SidebarAction::JumpTo(t) => {
                                if let Some(mpv) = self.mpv.as_mut() {
                                    mpv.seek_exact(t);
                                }
                                self.timeline.ensure_time_visible(
                                    t,
                                    self.duration(),
                                    self.settings.timeline_scroll_mode,
                                );
                            }
                            SidebarAction::PlayClip(uid) => self.play_clip(&uid),
                            SidebarAction::PreviewAll => self.preview_all(),
                            SidebarAction::SplitSelected => self.split_selected(),
                            SidebarAction::DeleteSelected => self.delete_selected(),
                            SidebarAction::RecolorSelected(hex) => self.recolor_selected(hex),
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
                                let _ = self
                                    .session
                                    .pin_start_to_playhead(&uid, self.playback.time_pos);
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

        // 5. Central Video Viewport
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG_CANVAS))
            .show(ctx, |ui| {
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
                        self.handle_shortcut(ShortcutAction::TogglePlay);
                    }
                    ViewportAction::None => {}
                }
            });

        // 6. Centered Modals
        if let Some(media) = self.media.as_deref() {
            let checked_count = self.session.enabled_count();
            let total_clips = self.session.segment_count();
            let ranges = self
                .session
                .export_ranges_with_scope(media.duration, self.export_modal.export_checked_only);
            let range_count = ranges.len();
            let total_duration_sec: f64 = ranges.iter().map(|(s, e)| (e - s).max(0.0)).sum();
            let estimated_bytes =
                estimate_output_bytes(&media.path, media.duration, total_duration_sec);
            if matches!(
                show_export_dialog(
                    ctx,
                    &mut self.export_modal,
                    media,
                    self.session.cut_mode(),
                    checked_count,
                    total_clips,
                    range_count,
                    total_duration_sec,
                    estimated_bytes,
                ),
                ExportDialogOutcome::StartExport
            ) {
                self.start_export(ctx);
            }
        }

        if let Some(updated_settings) = show_preferences_dialog(ctx, &mut self.prefs_modal) {
            self.settings = updated_settings;
            self.export_modal.snap_to_keyframes = self.settings.snap_keyframes;
            self.export_modal.video_encoder = self.settings.default_encoder;
            self.export_modal.crf = self.settings.default_crf;
            self.export_modal.output_dir = self.settings.default_output_dir.clone();
            self.export_modal.lang_order_csv = self.settings.lang_priority.join(",");
            let _ = save_settings(&self.settings);
            self.status_toast = "Preferences saved.".to_string();
        }

        if show_export_progress_dialog(ctx, &mut self.progress_modal) {
            self.coordinator.cancel_export();
            self.progress_modal.status = "Canceling export...".to_string();
        }

        show_about_dialog(ctx, &mut self.about_open, self.brand_lockup.as_ref());

        if self.confirm_close_open {
            egui::Window::new("Unsaved Changes")
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label("You have unsaved clip edits. Save before closing?");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if theme::primary_button(ui, "Save & Close").clicked() {
                            self.save_project();
                            self.allow_close = true;
                            self.confirm_close_open = false;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if ui.button("Discard & Close").clicked() {
                            self.allow_close = true;
                            self.confirm_close_open = false;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if ui.button("Cancel").clicked() {
                            self.confirm_close_open = false;
                        }
                    });
                });
        }
    }
}
