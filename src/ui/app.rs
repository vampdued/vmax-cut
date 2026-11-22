//! Top-level `VmaxCutApp`: DaVinci Resolve Cut-Page inspired NLE layout with a unified single
//! top workspace bar, true 3-column zero-shift centered transport deck, collapsible right sidebar
//! (`Ctrl+B`), Phosphor Icons, 60 fps LOD-culled timeline, and zero-copy `libmpv2` OpenGL FBO.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crossbeam_channel::{Receiver, Sender, bounded};
use egui::{
    Align2, Color32, ColorImage, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, TextureOptions,
    Vec2,
};

use crate::config::{AppSettings, SidebarSide, WorkspaceLayoutMode, load_settings, save_settings};
use crate::core::models::{
    CutMode, ExportJobConfig, ExportMode, MediaGenerationId, MediaInfo, Segment,
};
use crate::core::session::{EditingSession, QueueStep};
use crate::core::timecode::{clamp_time, format_timecode, seconds_to_frame};
use crate::core::undo::UndoCommand;
use crate::engine::WorkerMessage;
use crate::engine::export_runner::spawn_export_worker;
use crate::engine::probe::spawn_probe_worker;
use crate::engine::thumbnails::spawn_thumbnail_worker;
use crate::engine::waveform::spawn_waveform_worker;
use crate::player::gl_renderer::{MpvGlRenderer, platform_get_proc_address};
use crate::player::mpv_engine::{MpvEngine, PlaybackSnapshot};
use crate::theme::{self, Icon};
use crate::ui::dialogs::{
    ExportDialogOutcome, ExportModalState, ExportProgressModal, PreferencesModalState,
    show_about_dialog, show_export_dialog, show_export_progress_dialog, show_preferences_dialog,
};
use crate::ui::shortcuts::{ShortcutAction, poll_shortcuts};
use crate::ui::sidebar::{InspectorDraft, SidebarAction, SidebarViewOptions, show_sidebar};
use crate::ui::timeline::{TimelineAction, TimelineState};
use crate::ui::viewport::{ViewportAction, show_viewport};

pub struct VmaxCutApp {
    settings: AppSettings,
    mpv: Option<MpvEngine>,
    gl_renderer: Option<Arc<Mutex<MpvGlRenderer>>>,
    playback: PlaybackSnapshot,
    selected_audio_track: Option<i64>,
    selected_sub_track: Option<i64>,

    generation: MediaGenerationId,
    media_cancel: Arc<AtomicBool>,
    export_cancel: Arc<AtomicBool>,
    worker_tx: Sender<WorkerMessage>,
    worker_rx: Receiver<WorkerMessage>,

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
        let (worker_tx, worker_rx) = bounded(64);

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

        let brand_lockup = image::load_from_memory(include_bytes!(
            "../../assets/brand/vmax-lockup-white-2000.png"
        ))
        .ok()
        .map(|img| {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            cc.egui_ctx.load_texture(
                "vmax_brand_lockup",
                ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba),
                TextureOptions::LINEAR,
            )
        });

        let export_modal = ExportModalState::from_defaults(&settings, None);
        let prefs_modal = PreferencesModalState::new(&settings);

        Self {
            settings,
            mpv,
            gl_renderer,
            playback: PlaybackSnapshot::default(),
            selected_audio_track: None,
            selected_sub_track: None,
            generation: MediaGenerationId(0),
            media_cancel: Arc::new(AtomicBool::new(false)),
            export_cancel: Arc::new(AtomicBool::new(false)),
            worker_tx,
            worker_rx,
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
        self.media_cancel.store(true, Ordering::Release);
        self.generation = self.generation.next();
        self.media_cancel = Arc::new(AtomicBool::new(false));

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

        spawn_probe_worker(
            path,
            self.generation,
            Arc::clone(&self.media_cancel),
            self.worker_tx.clone(),
            ctx.clone(),
        );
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
        let target = self.session.current_project_path.clone().or_else(|| {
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
        if self.session.store.is_empty() {
            return;
        }
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("CSV", &["csv"])
            .set_file_name("clips.csv")
            .save_file()
        {
            match self.session.store.export_csv(&path) {
                Ok(()) => {
                    self.status_toast = format!(
                        "Exported {} clips to {}",
                        self.session.store.len(),
                        path.display()
                    )
                }
                Err(e) => self.status_toast = e,
            }
        }
    }

    fn drain_worker_messages(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.worker_rx.try_recv() {
            match msg {
                WorkerMessage::ProbeComplete { generation, result } => {
                    if generation != self.generation {
                        continue;
                    }
                    match result {
                        Ok(info) => {
                            let path = info.path.clone();
                            let dur = info.duration;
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

                            spawn_thumbnail_worker(
                                path.clone(),
                                dur,
                                self.settings.cache_max_bytes,
                                generation,
                                Arc::clone(&self.media_cancel),
                                self.worker_tx.clone(),
                                ctx.clone(),
                            );
                            spawn_waveform_worker(
                                path,
                                dur,
                                generation,
                                Arc::clone(&self.media_cancel),
                                self.worker_tx.clone(),
                                ctx.clone(),
                            );
                        }
                        Err(e) => self.status_toast = format!("Probe failed: {e}"),
                    }
                }
                WorkerMessage::ThumbnailsReady { generation, frames } => {
                    if generation != self.generation {
                        continue;
                    }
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
                WorkerMessage::WaveformProgress {
                    generation,
                    peaks,
                    finished,
                } => {
                    if generation != self.generation {
                        continue;
                    }
                    self.waveform_peaks = peaks;
                    if finished && let Some(m) = &self.media {
                        self.status_toast = format!("{} keyframes indexed", m.keyframes.len());
                    }
                }
                WorkerMessage::ExportProgress { fraction, status } => {
                    self.progress_modal.fraction = fraction;
                    self.progress_modal.status = status;
                }
                WorkerMessage::ExportFinished { result } => {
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
                self.session.playback_queue.clear();
                let mode = self.settings.timeline_scroll_mode;
                if let Some(mpv) = self.mpv.as_mut() {
                    let was_paused = self.playback.paused;
                    mpv.toggle_pause();
                    if was_paused && mode != crate::config::TimelineScrollMode::Off {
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
                let bounds = self.session.store.sorted_boundaries();
                if let Some(&prev) = bounds.iter().rev().find(|&&b| b < prev_pos - 0.05) {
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
                let bounds = self.session.store.sorted_boundaries();
                if let Some(&next) = bounds.iter().find(|&&b| b > prev_pos + 0.05) {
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
            ShortcutAction::CancelIn => self.session.pending_in = None,
            ShortcutAction::SplitAtPlayhead => self.split_selected(),
            ShortcutAction::MergeSelected => self.merge_selected(),
            ShortcutAction::DeleteSelected => self.delete_selected(),
            ShortcutAction::PlaySelectedClip => {
                if let Some(uid) = self.session.selected_uids.iter().next().cloned() {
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
                self.status_toast = format!("Selected {} clips", self.session.selected_uids.len());
            }
            ShortcutAction::ToggleSelectedExport => {
                if let Ok(n) = self.session.toggle_selected_enabled()
                    && n > 0
                {
                    let en = self.session.store.enabled_count();
                    let tot = self.session.store.len();
                    self.status_toast = format!("Export selection: {en}/{tot} clips checked");
                }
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
            .store
            .export_ranges_with_scope(media.duration, self.export_modal.export_checked_only);
        if ranges.is_empty() {
            self.status_toast = "No clips to export.".to_string();
            return;
        }
        let lang_priority: Vec<String> = self
            .export_modal
            .lang_order_csv
            .split(',')
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        let cfg = ExportJobConfig {
            media,
            segments: ranges,
            video_mode: self.export_modal.video_mode,
            video_encoder: self.export_modal.video_encoder,
            crf: self.export_modal.crf,
            merge: self.export_modal.merge,
            autocrop: self.export_modal.autocrop,
            output_template: self.export_modal.output_template.clone(),
            output_file: None,
            output_dir: Some(PathBuf::from(&self.export_modal.output_dir)),
            selected_track_ids: self
                .export_modal
                .selected_track_ids
                .iter()
                .copied()
                .collect(),
            lang_priority,
            snap_to_keyframes: self.export_modal.snap_to_keyframes,
        };

        self.export_cancel = Arc::new(AtomicBool::new(false));
        self.progress_modal = ExportProgressModal {
            open: true,
            running: true,
            fraction: 0.0,
            status: "Starting export...".to_string(),
            outputs: Vec::new(),
            error: None,
        };
        spawn_export_worker(
            cfg,
            Arc::clone(&self.export_cancel),
            self.worker_tx.clone(),
            ctx.clone(),
        );
    }

    // --- Dev Screenshot Harness Hooks (`vmax-cut-shots`) ---

    #[allow(clippy::too_many_arguments)]
    pub fn load_demo_state(
        &mut self,
        media: Arc<MediaInfo>,
        segments: Vec<Segment>,
        waveform_peaks: Vec<f32>,
        thumbnails: Vec<(f64, egui::TextureHandle)>,
        demo_frame: egui::TextureHandle,
        playhead_sec: f64,
        selected_uid: Option<String>,
    ) {
        self.current_video_path = Some(media.path.clone());
        self.playback.duration = media.duration;
        self.playback.time_pos = playhead_sec;
        self.playback.fps = media.avg_fps;
        self.playback.video_width = media.width;
        self.playback.video_height = media.height;
        self.playback.paused = true;
        self.playback.volume = 100.0;
        self.selected_audio_track = media
            .tracks
            .iter()
            .find(|t| t.codec_type == "audio")
            .map(|t| t.track_id as i64);
        self.selected_sub_track = media
            .tracks
            .iter()
            .find(|t| t.codec_type == "subtitle" && t.default)
            .map(|t| t.track_id as i64);
        self.export_modal = ExportModalState::from_defaults(&self.settings, Some(&media));
        self.status_toast = format!("{} keyframes indexed", media.keyframes.len());
        self.media = Some(media);
        self.session.store.replace_all(segments);
        self.waveform_peaks = waveform_peaks;
        self.thumbnails = thumbnails;
        self.demo_frame = Some(demo_frame);
        self.session.selected_uids.clear();
        if let Some(uid) = selected_uid {
            self.session.selected_uids.insert(uid);
        }
    }

    pub fn set_cut_mode(&mut self, mode: CutMode) {
        self.session.store.cut_mode = mode;
    }

    pub fn set_workspace_mode(&mut self, mode: WorkspaceLayoutMode) {
        self.settings.workspace_mode = mode;
    }

    pub fn select_all_demo_clips(&mut self) {
        self.session.select_all();
    }

    pub fn set_zoom_and_mark(&mut self, zoom: f32, pending_in: Option<f64>) {
        self.timeline.zoom = zoom.clamp(1.0, 20.0);
        if zoom > 1.01 && self.duration() > 0.0 {
            let frac = (self.playback.time_pos / self.duration()) as f32;
            self.timeline.scroll_x = ((frac * 1300.0 * zoom) - 420.0).max(0.0);
        } else {
            self.timeline.scroll_x = 0.0;
        }
        self.session.pending_in = pending_in;
    }

    pub fn close_all_modals(&mut self) {
        self.export_modal.open = false;
        self.prefs_modal.open = false;
        self.progress_modal.open = false;
        self.progress_modal.running = false;
        self.about_open = false;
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
        self.media_cancel.store(true, Ordering::Release);
        self.export_cancel.store(true, Ordering::Release);
        if let (Some(gl), Some(renderer)) = (gl, self.gl_renderer.take())
            && let Ok(mut guard) = renderer.lock()
        {
            guard.destroy(gl);
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(path) = self.initial_path.take() {
            self.open_path(ctx, path);
        }

        self.drain_worker_messages(ctx);

        // Skip live mpv polling when running in synthetic demo mode (`vmax-cut-shots`) so demo playhead stays intact.
        if self.demo_frame.is_none()
            && let Some(mpv) = self.mpv.as_mut()
        {
            mpv.flush_pending_scrub();
            self.playback = mpv.poll_snapshot();
            if let Some(err) = self.playback.last_error.clone() {
                self.engine_error = Some(err);
            }
            if !self.playback.paused || self.timeline.is_scrubbing() {
                ctx.request_repaint();
            }
        }
        self.tick_playback_queue();

        // Handle OS drag-and-drop files
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(first) = dropped.first().and_then(|f| f.path.clone()) {
            self.open_path(ctx, first);
        }
        let is_dragging_file = ctx.input(|i| !i.raw.hovered_files.is_empty());

        // Focus-safe shortcuts
        if let Some(action) = poll_shortcuts(ctx) {
            self.handle_shortcut(action);
        }

        // Unsaved-changes close guard
        if ctx.input(|i| i.viewport().close_requested())
            && self.session.undo.is_dirty()
            && !self.allow_close
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm_close_open = true;
        }

        let has_media = self.current_video_path.is_some();
        let can_export = self.media.is_some() && !self.session.store.is_empty();
        let fps = self
            .media
            .as_ref()
            .map(|m| m.avg_fps)
            .filter(|&f| f > 0.0)
            .unwrap_or(self.playback.fps);

        // 1. Unified Single Top Workspace Bar (DaVinci Resolve Cut-Page style — reclaims ~28 px for 4K Viewer)
        egui::TopBottomPanel::top("vmax_workspace_bar")
            .frame(egui::Frame::new().fill(theme::BG_ELEVATED).inner_margin(egui::Margin::symmetric(10, 6)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    // Compact app menu (`☰` Phosphor List icon) replacing full top menu bar
                    ui.menu_button(
                        egui::RichText::new(Icon::Menu.glyph()).font(theme::phosphor_font(17.0)).color(theme::TEXT_SECONDARY),
                        |ui| {
                            ui.menu_button("File", |ui| {
                                if ui.button("Open Video / Project...").clicked() {
                                    ui.close_menu();
                                    if let Some(path) = rfd::FileDialog::new().pick_file() {
                                        self.open_path(ctx, path);
                                    }
                                }
                                if ui.add_enabled(has_media, egui::Button::new("Save Project (Ctrl+S)")).clicked() {
                                    ui.close_menu();
                                    self.save_project();
                                }
                                ui.separator();
                                if ui.button("Import CSV...").clicked() {
                                    ui.close_menu();
                                    self.import_csv();
                                }
                                if ui.add_enabled(!self.session.store.is_empty(), egui::Button::new("Export CSV...")).clicked() {
                                    ui.close_menu();
                                    self.export_csv();
                                }
                                ui.separator();
                                if ui.add_enabled(can_export, egui::Button::new("Export Media... (Ctrl+E)")).clicked() {
                                    ui.close_menu();
                                    self.export_modal.open = true;
                                }
                            });
                            ui.menu_button("Edit", |ui| {
                                if ui.add_enabled(self.session.undo.can_undo(), egui::Button::new("Undo (Ctrl+Z)")).clicked() {
                                    ui.close_menu();
                                    self.handle_shortcut(ShortcutAction::Undo);
                                }
                                if ui.add_enabled(self.session.undo.can_redo(), egui::Button::new("Redo (Ctrl+Y)")).clicked() {
                                    ui.close_menu();
                                    self.handle_shortcut(ShortcutAction::Redo);
                                }
                                ui.separator();
                                if ui.button("Preferences...").clicked() {
                                    ui.close_menu();
                                    self.prefs_modal.open_with(&self.settings);
                                }
                            });
                            ui.menu_button("Clips", |ui| {
                                if ui.add_enabled(has_media, egui::Button::new("Mark In (I)")).clicked() {
                                    ui.close_menu();
                                    self.handle_shortcut(ShortcutAction::MarkIn);
                                }
                                if ui.add_enabled(has_media, egui::Button::new("Mark Out (O)")).clicked() {
                                    ui.close_menu();
                                    self.handle_shortcut(ShortcutAction::MarkOut);
                                }
                                ui.separator();
                                if ui.add_enabled(self.session.selected_uids.len() == 1, egui::Button::new("Split at Playhead (S)")).clicked() {
                                    ui.close_menu();
                                    self.split_selected();
                                }
                                if ui.add_enabled(self.session.selected_uids.len() >= 2, egui::Button::new("Merge Selected (M)")).clicked() {
                                    ui.close_menu();
                                    self.merge_selected();
                                }
                                if ui.add_enabled(!self.session.selected_uids.is_empty(), egui::Button::new("Delete Selected (Del)")).clicked() {
                                    ui.close_menu();
                                    self.delete_selected();
                                }
                            });
                            ui.menu_button("Tools", |ui| {
                                if ui.add_enabled(has_media, egui::Button::new("Quick Snapshot (F12)")).clicked() {
                                    ui.close_menu();
                                    self.take_quick_snapshot();
                                }
                                if ui.add_enabled(can_export, egui::Button::new("Preview in External mpv (EDL)")).clicked() {
                                    ui.close_menu();
                                    if let Some(vp) = &self.current_video_path {
                                        let ranges = self.session.store.export_ranges(self.duration());
                                        if let Err(e) = MpvEngine::launch_external_edl(vp, &ranges) {
                                            self.status_toast = e;
                                        }
                                    }
                                }
                                ui.separator();
                                let sb_lbl = if self.settings.workspace_mode != WorkspaceLayoutMode::Focus {
                                    "Hide Clips & Inspector (Ctrl+B)"
                                } else {
                                    "Show Clips & Inspector (Ctrl+B)"
                                };
                                if ui.button(sb_lbl).clicked() {
                                    ui.close_menu();
                                    self.handle_shortcut(ShortcutAction::ToggleSidebar);
                                }
                                if ui.button("Cycle Workspace Layout (Tab)").clicked() {
                                    ui.close_menu();
                                    self.handle_shortcut(ShortcutAction::CycleWorkspaceLayout);
                                }
                            });
                            ui.separator();
                            if ui.button("About VMAX Cut & Shortcuts...").clicked() {
                                ui.close_menu();
                                self.about_open = true;
                            }
                        },
                    );

                    if theme::icon_label_button(ui, Icon::Open, "Open", false, false, true).clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_file()
                    {
                        self.open_path(ctx, path);
                    }
                    if theme::icon_label_button(ui, Icon::Save, "Save", false, false, has_media).clicked() {
                        self.save_project();
                    }
                    ui.separator();
                    if theme::icon_button(ui, Icon::Undo, Vec2::splat(30.0), false, self.session.undo.can_undo(), "Undo (Ctrl+Z)").clicked() {
                        self.handle_shortcut(ShortcutAction::Undo);
                    }
                    if theme::icon_button(ui, Icon::Redo, Vec2::splat(30.0), false, self.session.undo.can_redo(), "Redo (Ctrl+Y)").clicked() {
                        self.handle_shortcut(ShortcutAction::Redo);
                    }

                    // Centered middle-truncated media metadata pill (never pushes right cluster)
                    let (media_pill_text, media_tooltip) = if let Some(info) = &self.media {
                        let raw_name = info.path.file_name().and_then(|s| s.to_str()).unwrap_or("Media");
                        let short_name = theme::truncate_middle(raw_name, 38);
                        let (w, h) = if self.playback.video_width > 0 && self.playback.video_height > 0 {
                            (self.playback.video_width, self.playback.video_height)
                        } else {
                            (info.width, info.height)
                        };
                        let pill = format!(
                            "{short_name}   {w}x{h}  ·  {}  ·  {:.2} fps{}",
                            info.video_codec.to_ascii_uppercase(),
                            info.avg_fps,
                            if info.is_vfr { " (VFR)" } else { "" }
                        );
                        (pill, info.path.display().to_string())
                    } else if let Some(p) = &self.current_video_path {
                        let raw = p.file_name().and_then(|s| s.to_str()).unwrap_or("Loading...");
                        (theme::truncate_middle(raw, 42), p.display().to_string())
                    } else {
                        ("No Media  ·  Drop a video or click Open".to_string(), String::new())
                    };

                    let right_cluster_w = 354.0_f32;
                    let avail = (ui.available_width() - right_cluster_w).max(60.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(avail, 30.0),
                        egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                        |ui| {
                            let pill_resp = egui::Frame::new()
                                .fill(theme::BG_CANVAS)
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(egui::Margin::symmetric(12, 4))
                                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(media_pill_text)
                                            .monospace()
                                            .small()
                                            .color(if has_media { theme::TEXT_PRIMARY } else { theme::TEXT_SECONDARY }),
                                    );
                                })
                                .response;
                            if !media_tooltip.is_empty() {
                                pill_resp.on_hover_text(media_tooltip);
                            }
                        },
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::icon_label_button(ui, Icon::Export, "Export", false, true, can_export)
                            .on_hover_text("Export Media (Ctrl+E)")
                            .clicked()
                        {
                            self.export_modal.open = true;
                        }
                        if theme::icon_button(ui, Icon::Settings, Vec2::splat(30.0), false, true, "Preferences").clicked() {
                            self.prefs_modal.open_with(&self.settings);
                        }
                        if theme::icon_button(ui, Icon::Camera, Vec2::splat(30.0), false, has_media, "Quick Snapshot (F12)").clicked() {
                            self.take_quick_snapshot();
                        }
                        // Recessed segmented Workspace Switcher (Std | Focus | Triage, shortcut: Tab)
                        egui::Frame::new()
                            .fill(theme::BG_CANVAS)
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::same(2))
                            .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                for mode in WorkspaceLayoutMode::ALL.into_iter().rev() {
                                    let active = self.settings.workspace_mode == mode;
                                    let btn = egui::Button::new(
                                        egui::RichText::new(mode.short_label())
                                            .small()
                                            .color(if active { theme::TEXT_PRIMARY } else { theme::TEXT_SECONDARY }),
                                    )
                                    .fill(if active { theme::ACCENT } else { Color32::TRANSPARENT })
                                    .stroke(Stroke::NONE)
                                    .corner_radius(CornerRadius::same(4));
                                    let tip = match mode {
                                        WorkspaceLayoutMode::Standard => "Standard Edit: Viewer + Clip Bin (Tab)",
                                        WorkspaceLayoutMode::Focus => "Cinema Focus: 100% Viewer & Timeline (Tab / Ctrl+B)",
                                        WorkspaceLayoutMode::Triage => "Clip Triage: Wide 2-Column Clip Bin + Mini Viewer (Tab)",
                                    };
                                    if ui
                                        .add_sized(Vec2::new(44.0, 24.0), btn)
                                        .on_hover_text(tip)
                                        .clicked()
                                    {
                                        self.settings.workspace_mode = mode;
                                        let _ = save_settings(&self.settings);
                                        self.status_toast = format!("Workspace: {}", mode.label());
                                    }
                                }
                            });
                    });
                });
            });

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
                    let mode_hint = if self.session.store.cut_mode == CutMode::Cut {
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

        // 3. Bottom Dock: Row 1 (True 3-Column Centered Zero-Shift Transport) + Row 2 (Editing & Zoom) + Timeline
        egui::TopBottomPanel::bottom("vmax_bottom_dock")
            .frame(
                egui::Frame::new()
                    .fill(theme::BG_PANEL)
                    .inner_margin(egui::Margin::symmetric(10, 6)),
            )
            .show(ctx, |ui| {
                let effective_t = self.timeline.effective_time(self.playback.time_pos);

                // ROW 1: True 3-Column Centered Transport Deck (Zero Layout Shift)
                let (row_rect, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width().max(200.0), 32.0),
                    Sense::hover(),
                );
                let left_w = 308.0_f32.min(row_rect.width() * 0.35);
                let right_w = 296.0_f32.min(row_rect.width() * 0.34);
                let center_w = 344.0_f32;

                let left_rect =
                    Rect::from_min_size(row_rect.min, Vec2::new(left_w, row_rect.height()));
                let right_rect = Rect::from_min_size(
                    Pos2::new(row_rect.right() - right_w, row_rect.top()),
                    Vec2::new(right_w, row_rect.height()),
                );
                let center_x_min =
                    (row_rect.center().x - center_w * 0.5).max(left_rect.right() + 4.0);
                let center_x_max = (center_x_min + center_w).min(right_rect.left() - 4.0);
                let center_rect = Rect::from_min_max(
                    Pos2::new(center_x_min, row_rect.top()),
                    Pos2::new(center_x_max.max(center_x_min + 40.0), row_rect.bottom()),
                );

                // Left Zone: Fixed-width Timecode + Fixed-width Duration + Fixed-width Frame badge
                ui.allocate_new_ui(
                    egui::UiBuilder::new()
                        .max_rect(left_rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    |ui| {
                        theme::fixed_mono_badge(
                            ui,
                            &format_timecode(effective_t, true),
                            theme::TIMECODE_BOX_W,
                            28.0,
                            theme::BG_CANVAS,
                            theme::TEXT_PRIMARY,
                            true,
                        );
                        let (dur_rect, _) = ui.allocate_exact_size(
                            Vec2::new(theme::DURATION_TEXT_W, 28.0),
                            Sense::hover(),
                        );
                        ui.painter().text(
                            Pos2::new(dur_rect.left() + 2.0, dur_rect.center().y),
                            Align2::LEFT_CENTER,
                            format!("/ {}", format_timecode(self.duration(), true)),
                            FontId::monospace(11.5),
                            theme::TEXT_SECONDARY,
                        );
                        theme::fixed_frame_badge(
                            ui,
                            seconds_to_frame(effective_t, fps),
                            theme::FRAME_BADGE_W,
                            28.0,
                        );
                    },
                );

                // Center Zone: Pinned Play/Transport cluster (never shifts regardless of timecode/frame width)
                ui.allocate_new_ui(
                    egui::UiBuilder::new()
                        .max_rect(center_rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        if theme::icon_button(
                            ui,
                            Icon::PrevCut,
                            Vec2::splat(30.0),
                            false,
                            has_media,
                            "Prev Boundary (Ctrl+Left)",
                        )
                        .clicked()
                        {
                            self.handle_shortcut(ShortcutAction::PrevBoundary);
                        }
                        if theme::icon_button(
                            ui,
                            Icon::SkipBack,
                            Vec2::splat(30.0),
                            false,
                            has_media,
                            "Seek -5s (Left)",
                        )
                        .clicked()
                        {
                            self.handle_shortcut(ShortcutAction::SeekRelative(-5));
                        }
                        if theme::icon_button(
                            ui,
                            Icon::StepBack,
                            Vec2::splat(30.0),
                            false,
                            has_media,
                            "Step Back 1 Frame (,)",
                        )
                        .clicked()
                        {
                            self.handle_shortcut(ShortcutAction::StepBackward);
                        }
                        let play_icon = if !has_media || self.playback.paused {
                            Icon::Play
                        } else {
                            Icon::Pause
                        };
                        if theme::icon_button(
                            ui,
                            play_icon,
                            Vec2::new(42.0, 30.0),
                            has_media,
                            has_media,
                            "Play / Pause (Space)",
                        )
                        .clicked()
                        {
                            self.handle_shortcut(ShortcutAction::TogglePlay);
                        }
                        if theme::icon_button(
                            ui,
                            Icon::StepFwd,
                            Vec2::splat(30.0),
                            false,
                            has_media,
                            "Step Forward 1 Frame (.)",
                        )
                        .clicked()
                        {
                            self.handle_shortcut(ShortcutAction::StepForward);
                        }
                        if theme::icon_button(
                            ui,
                            Icon::SkipFwd,
                            Vec2::splat(30.0),
                            false,
                            has_media,
                            "Seek +5s (Right)",
                        )
                        .clicked()
                        {
                            self.handle_shortcut(ShortcutAction::SeekRelative(5));
                        }
                        if theme::icon_button(
                            ui,
                            Icon::NextCut,
                            Vec2::splat(30.0),
                            false,
                            has_media,
                            "Next Boundary (Ctrl+Right)",
                        )
                        .clicked()
                        {
                            self.handle_shortcut(ShortcutAction::NextBoundary);
                        }

                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(2.0);

                        let loop_tip = if self.loop_clip {
                            "Loop Selected Clip: On"
                        } else {
                            "Loop Selected Clip: Off"
                        };
                        if theme::toggle_icon_button(
                            ui,
                            Icon::Loop,
                            Vec2::splat(30.0),
                            self.loop_clip,
                            has_media,
                            loop_tip,
                        )
                        .clicked()
                        {
                            self.loop_clip = !self.loop_clip;
                        }
                        let speed_label = format!("{:.1}x", self.playback.speed);
                        ui.add_enabled_ui(has_media, |ui| {
                            egui::ComboBox::from_id_salt("vmax_shuttle_speed")
                                .width(theme::SPEED_COMBO_W)
                                .selected_text(speed_label)
                                .show_ui(ui, |ui| {
                                    for spd in [0.5_f64, 1.0, 1.5, 2.0, 4.0] {
                                        let selected = (self.playback.speed - spd).abs() < 0.05;
                                        if ui
                                            .selectable_label(selected, format!("{spd:.1}x"))
                                            .clicked()
                                            && let Some(mpv) = self.mpv.as_mut()
                                        {
                                            mpv.set_speed(spd);
                                        }
                                    }
                                });
                        });
                    },
                );

                // Right Zone: Always-present Audio/Sub track selectors + Speaker + Volume slider
                ui.allocate_new_ui(
                    egui::UiBuilder::new()
                        .max_rect(right_rect)
                        .layout(egui::Layout::right_to_left(egui::Align::Center)),
                    |ui| {
                        ui.spacing_mut().slider_width = 72.0;
                        let mut vol = self.playback.volume as f32;
                        if ui
                            .add_enabled(
                                has_media,
                                egui::Slider::new(&mut vol, 0.0..=150.0).show_value(false),
                            )
                            .changed()
                            && let Some(mpv) = self.mpv.as_mut()
                        {
                            mpv.set_volume(f64::from(vol));
                        }
                        let spk = if self.playback.muted || self.playback.volume <= 0.1 {
                            Icon::Mute
                        } else {
                            Icon::Speaker
                        };
                        let mute_tip = if self.playback.muted {
                            "Unmute"
                        } else {
                            "Mute"
                        };
                        if theme::toggle_icon_button(
                            ui,
                            spk,
                            Vec2::splat(30.0),
                            self.playback.muted,
                            has_media,
                            mute_tip,
                        )
                        .clicked()
                            && let Some(mpv) = self.mpv.as_mut()
                        {
                            mpv.toggle_mute();
                        }

                        // Always-present Sub & Aud selectors (disabled with "--" when no media -> zero pop-in shift)
                        let media_opt = self.media.clone();
                        let sub_label = if media_opt.is_none() {
                            "Sub: --".to_string()
                        } else {
                            self.selected_sub_track
                                .map(|id| format!("Sub #{id}"))
                                .unwrap_or_else(|| "Sub: Off".to_string())
                        };
                        ui.add_enabled_ui(media_opt.is_some(), |ui| {
                            egui::ComboBox::from_id_salt("vmax_sub_track")
                                .width(theme::TRACK_COMBO_W)
                                .selected_text(sub_label)
                                .show_ui(ui, |ui| {
                                    if ui
                                        .selectable_value(&mut self.selected_sub_track, None, "Off")
                                        .changed()
                                        && let Some(mpv) = &self.mpv
                                    {
                                        mpv.set_track("sid", None);
                                    }
                                    if let Some(media) = &media_opt {
                                        for t in media
                                            .tracks
                                            .iter()
                                            .filter(|t| t.codec_type == "subtitle")
                                        {
                                            let id = Some(t.track_id as i64);
                                            let lbl = format!(
                                                "#{} {} ({})",
                                                t.track_id, t.language, t.codec_name
                                            );
                                            if ui
                                                .selectable_value(
                                                    &mut self.selected_sub_track,
                                                    id,
                                                    lbl,
                                                )
                                                .changed()
                                                && let Some(mpv) = &self.mpv
                                            {
                                                mpv.set_track("sid", id);
                                            }
                                        }
                                    }
                                });
                        });

                        let audio_label = if media_opt.is_none() {
                            "Aud: --".to_string()
                        } else {
                            self.selected_audio_track
                                .map(|id| format!("Aud #{id}"))
                                .unwrap_or_else(|| "Aud: Off".to_string())
                        };
                        ui.add_enabled_ui(media_opt.is_some(), |ui| {
                            egui::ComboBox::from_id_salt("vmax_audio_track")
                                .width(theme::TRACK_COMBO_W)
                                .selected_text(audio_label)
                                .show_ui(ui, |ui| {
                                    if ui
                                        .selectable_value(
                                            &mut self.selected_audio_track,
                                            None,
                                            "Off",
                                        )
                                        .changed()
                                        && let Some(mpv) = &self.mpv
                                    {
                                        mpv.set_track("aid", None);
                                    }
                                    if let Some(media) = &media_opt {
                                        for t in
                                            media.tracks.iter().filter(|t| t.codec_type == "audio")
                                        {
                                            let id = Some(t.track_id as i64);
                                            let lbl = format!(
                                                "#{} {} ({})",
                                                t.track_id, t.language, t.codec_name
                                            );
                                            if ui
                                                .selectable_value(
                                                    &mut self.selected_audio_track,
                                                    id,
                                                    lbl,
                                                )
                                                .changed()
                                                && let Some(mpv) = &self.mpv
                                            {
                                                mpv.set_track("aid", id);
                                            }
                                        }
                                    }
                                });
                        });
                    },
                );

                ui.add_space(4.0);

                // ROW 2: Dedicated Timeline Editing & Zoom Bar (fixed-width Keep/Cut toggle -> zero shift)
                ui.horizontal(|ui| {
                    if theme::icon_label_button(
                        ui,
                        Icon::MarkIn,
                        "In",
                        self.session.pending_in.is_some(),
                        false,
                        has_media,
                    )
                    .on_hover_text("Mark In (I)")
                    .clicked()
                    {
                        self.handle_shortcut(ShortcutAction::MarkIn);
                    }
                    if theme::icon_label_button(
                        ui,
                        Icon::MarkOut,
                        "Out",
                        false,
                        false,
                        has_media && self.session.pending_in.is_some(),
                    )
                    .on_hover_text("Mark Out (O)")
                    .clicked()
                    {
                        self.handle_shortcut(ShortcutAction::MarkOut);
                    }
                    if theme::icon_label_button(
                        ui,
                        Icon::Split,
                        "Split",
                        false,
                        false,
                        self.session.selected_uids.len() == 1,
                    )
                    .on_hover_text("Split Clip at Playhead (S)")
                    .clicked()
                    {
                        self.split_selected();
                    }
                    if theme::icon_label_button(
                        ui,
                        Icon::Merge,
                        "Merge",
                        false,
                        false,
                        self.session.selected_uids.len() >= 2,
                    )
                    .on_hover_text("Merge Selected Clips (M)")
                    .clicked()
                    {
                        self.merge_selected();
                    }
                    if theme::icon_button(
                        ui,
                        Icon::Trash,
                        Vec2::splat(30.0),
                        false,
                        !self.session.selected_uids.is_empty(),
                        "Delete Selected Clip (Del)",
                    )
                    .clicked()
                    {
                        self.delete_selected();
                    }

                    ui.separator();

                    let snap_tip = if self.settings.snap_keyframes {
                        "Snap In to Keyframes: On (K)"
                    } else {
                        "Snap In to Keyframes: Off (K)"
                    };
                    if theme::icon_label_button(
                        ui,
                        Icon::Snap,
                        "Snap",
                        self.settings.snap_keyframes,
                        false,
                        has_media,
                    )
                    .on_hover_text(snap_tip)
                    .clicked()
                    {
                        self.toggle_snap();
                    }

                    // Fixed 98 px width so Keep Mode <-> Cut Mode never shifts neighboring controls
                    let is_cut = self.session.store.cut_mode == CutMode::Cut;
                    let mode_btn = egui::Button::new(
                        egui::RichText::new(if is_cut { "Cut Mode" } else { "Keep Mode" })
                            .color(theme::TEXT_PRIMARY),
                    )
                    .fill(if is_cut {
                        theme::CUT_DANGER_FILL
                    } else {
                        theme::BG_CONTROL
                    })
                    .corner_radius(CornerRadius::same(6));
                    if ui
                        .add_sized(Vec2::new(theme::MODE_TOGGLE_W, 30.0), mode_btn)
                        .on_hover_text("Toggle Keep Mode vs. Cut Mode")
                        .clicked()
                    {
                        self.session.store.cut_mode =
                            if is_cut { CutMode::Keep } else { CutMode::Cut };
                    }

                    ui.separator();

                    // Fixed-width Playback Auto-Scroll cycle button (Page / Smooth / Off)
                    let sm = self.settings.timeline_scroll_mode;
                    let scroll_tip = format!(
                        "Timeline Follow: {} (click to cycle Paged / Smooth / Off)",
                        sm.label()
                    );
                    if theme::icon_label_button_fixed(
                        ui,
                        Icon::AutoScroll,
                        sm.short_label(),
                        theme::SCROLL_MODE_W,
                        sm != crate::config::TimelineScrollMode::Off,
                        has_media,
                    )
                    .on_hover_text(scroll_tip)
                    .clicked()
                    {
                        self.settings.timeline_scroll_mode = sm.next();
                        self.timeline.resume_auto_scroll();
                        let _ = save_settings(&self.settings);
                    }

                    // Right-aligned Playhead-anchored Zoom slider + Fit button
                    let dur_for_zoom = self.duration();
                    let max_zoom = TimelineState::max_zoom_for(dur_for_zoom);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_sized(Vec2::new(38.0, 30.0), egui::Button::new("Fit"))
                            .on_hover_text("Reset Zoom (Ctrl+0)")
                            .clicked()
                        {
                            self.timeline.reset_zoom();
                        }
                        if theme::icon_button(
                            ui,
                            Icon::ZoomIn,
                            Vec2::splat(30.0),
                            false,
                            has_media,
                            "Zoom In on Playhead (Ctrl++)",
                        )
                        .clicked()
                        {
                            self.timeline
                                .zoom_by_anchored(1.25, dur_for_zoom, effective_t);
                        }
                        let mut zoom_val = self.timeline.zoom.clamp(1.0, max_zoom);
                        if ui
                            .add_enabled(
                                has_media,
                                egui::Slider::new(&mut zoom_val, 1.0..=max_zoom)
                                    .logarithmic(true)
                                    .show_value(false),
                            )
                            .changed()
                        {
                            self.timeline
                                .set_zoom_anchored(zoom_val, dur_for_zoom, effective_t);
                        }
                        if theme::icon_button(
                            ui,
                            Icon::ZoomOut,
                            Vec2::splat(30.0),
                            false,
                            has_media,
                            "Zoom Out on Playhead (Ctrl+-)",
                        )
                        .clicked()
                        {
                            self.timeline
                                .zoom_by_anchored(0.8, dur_for_zoom, effective_t);
                        }
                    });
                });

                ui.add_space(4.0);

                // Custom 60 fps LOD-culled timeline with TC/V1/A1 gutter & zero-shift pan rail
                let dur = self.duration();
                let active_intervals = self.session.store.active_intervals(dur);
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
                    self.session.pending_in,
                    self.session.store.cut_mode,
                    self.session.store.segments(),
                    &active_intervals,
                    &self.session.selected_uids,
                    keyframes,
                    &self.thumbnails,
                    &self.waveform_peaks,
                    self.settings.hover_scrub,
                );
                for act in tl_actions {
                    match act {
                        TimelineAction::SeekScrub(t) => {
                            if let Some(mpv) = self.mpv.as_mut() {
                                if !self.playback.paused {
                                    mpv.set_paused(true);
                                }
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
                            if let Some((_, existing)) = self.session.store.get_by_uid(&uid) {
                                let mut updated = existing.clone();
                                updated.start_sec = start_sec;
                                updated.end_sec = end_sec;
                                let _ = self.session.undo.push(
                                    UndoCommand::Update {
                                        uid,
                                        new_segment: updated,
                                        old_segment: None,
                                    },
                                    &mut self.session.store,
                                );
                            }
                        }
                    }
                }
            });

        // 4. Customizable Clip Bin Sidebar (`Standard` / `Triage`, hidden in `Focus`, cycle with `Tab`)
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
                        self.session.store.segments(),
                        &self.session.selected_uids,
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
                                if self.session.selected_uids.contains(&uid)
                                    && let Some((_, seg)) = self.session.store.get_by_uid(&uid)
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
                                if let Some((_, existing)) = self.session.store.get_by_uid(&uid) {
                                    let mut updated = existing.clone();
                                    updated.name = name;
                                    updated.start_sec = start_sec;
                                    updated.end_sec = end_sec;
                                    let _ = self.session.undo.push(
                                        UndoCommand::Update {
                                            uid,
                                            new_segment: updated,
                                            old_segment: None,
                                        },
                                        &mut self.session.store,
                                    );
                                    self.timeline.ensure_range_visible(
                                        start_sec,
                                        end_sec,
                                        self.duration(),
                                    );
                                }
                            }
                            SidebarAction::PinStartToPlayhead(uid) => {
                                if let Some((_, existing)) = self.session.store.get_by_uid(&uid) {
                                    let mut updated = existing.clone();
                                    updated.start_sec =
                                        self.playback.time_pos.min(updated.end_sec - 0.01).max(0.0);
                                    let _ = self.session.undo.push(
                                        UndoCommand::Update {
                                            uid,
                                            new_segment: updated,
                                            old_segment: None,
                                        },
                                        &mut self.session.store,
                                    );
                                }
                            }
                            SidebarAction::PinEndToPlayhead(uid) => {
                                if let Some((_, existing)) = self.session.store.get_by_uid(&uid) {
                                    let mut updated = existing.clone();
                                    updated.end_sec = self
                                        .playback
                                        .time_pos
                                        .max(updated.start_sec + 0.01)
                                        .min(self.duration());
                                    let _ = self.session.undo.push(
                                        UndoCommand::Update {
                                            uid,
                                            new_segment: updated,
                                            old_segment: None,
                                        },
                                        &mut self.session.store,
                                    );
                                }
                            }
                        }
                    }
                });
        }

        // 5. Central Video Viewport
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG_CANVAS))
            .show(ctx, |ui| {
                let vp_action = show_viewport(
                    ui,
                    has_media,
                    self.gl_renderer.as_ref(),
                    self.brand_lockup.as_ref(),
                    self.demo_frame.as_ref(),
                    self.session.pending_in,
                    is_dragging_file,
                );
                match vp_action {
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
            let checked_count = self.session.store.enabled_count();
            let total_clips = self.session.store.len();
            let ranges = self
                .session
                .store
                .export_ranges_with_scope(media.duration, self.export_modal.export_checked_only);
            let range_count = ranges.len();
            let total_duration_sec: f64 = ranges.iter().map(|(s, e)| (e - s).max(0.0)).sum();
            let estimated_bytes = std::fs::metadata(&media.path).ok().and_then(|m| {
                let src_bytes = m.len();
                if src_bytes > 0 && media.duration > 0.01 {
                    let ratio = (total_duration_sec / media.duration).clamp(0.0, 1.0);
                    Some((src_bytes as f64 * ratio).round() as u64)
                } else {
                    None
                }
            });
            if matches!(
                show_export_dialog(
                    ctx,
                    &mut self.export_modal,
                    media,
                    self.session.store.cut_mode,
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
            self.export_cancel.store(true, Ordering::Release);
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
