//! Thin `VmaxCutApp` coordinator owning `eframe::App` lifecycle and routing typed UI actions
//! to `EditingSession`, `MediaCoordinator`, `MpvEngine`, and `ExportPlan`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use egui::{ColorImage, TextureOptions};

use crate::config::{
    AppSettings, UiState, WorkspaceLayoutMode, clear_recovery_file, load_settings_with_status,
    load_ui_state, probe_dir_writable, recovery_file_path, save_settings, save_ui_state,
};
use crate::core::models::{
    ConflictPolicy, CutMode, ExportMode, MediaInfo, OutputDirMode, PROJECT_EXTENSION,
    ProjectEditorState, ProjectExtras, Segment, VideoEncoder, is_project_file_path,
};
use crate::core::segment_store::{
    LoadedProject, SegmentStore, default_project_save_target, sibling_project_path_for_video,
};
use crate::core::session::{EditingSession, QueueStep};
use crate::core::timecode::{
    KeyframeIndex, clamp_time, format_timecode, quantize_to_frame, shuttle_faster_speed,
    shuttle_slower_speed,
};
use crate::engine::cli_tools::launch_detached_installer;
use crate::engine::content_detect::{DetectionKind, SceneDetectParams};
use crate::engine::coordinator::{CoordinatorEvent, MediaCoordinator};
use crate::engine::export_plan::{
    DEFAULT_MERGED_TEMPLATE, DEFAULT_SEPARATE_TEMPLATE, ExportConfigInput, build_export_job_config,
};
use crate::engine::probe::{FrameMeta, FrameType};
use crate::engine::updater::{
    UpdateCheckOutcome, UpdateEvent, UpdateManifest, now_unix_secs, should_auto_check,
    spawn_installer_download, spawn_update_check, validate_github_release_url,
};
use crate::engine::waveform::{WAVEFORM_MAX_WINDOW_SEC, WaveformWindow};
use crate::player::gl_renderer::{MpvGlRenderer, platform_get_proc_address};
use crate::player::mpv_engine::{MpvEngine, PlaybackSnapshot};
use crate::theme;
use crate::ui::context_menu::SegmentContextAction;
use crate::ui::dialogs::{
    ExportDialogOutcome, ExportModalState, ExportProgressModal, ExportTab,
    PreferencesDialogOutcome, PreferencesModalState, PrefsTab, RecoveryOutcome,
    SceneDetectDialogOutcome, SceneDetectModalState, UnsavedChangesOutcome, UpdateDialogOutcome,
    UpdateModalState, UpdatePhase, show_about_dialog, show_export_dialog,
    show_export_progress_dialog, show_modal_backdrop, show_preferences_dialog,
    show_recovery_dialog, show_scene_detect_dialog, show_unsaved_changes_dialog,
    show_update_dialog,
};
use crate::ui::shortcuts::{ShortcutAction, poll_shortcuts};
use crate::ui::sidebar::{SegmentInlineEditor, SidebarAction, SidebarView, show_sidebar};
use crate::ui::timeline::{TimelineAction, TimelineState};
use crate::ui::top_bar::{TopBarAction, TopBarView, show_top_bar};
use crate::ui::transport::{
    TransportAction, TransportView, show_lean_edit_dock, show_viewport_player_strip,
};
use crate::ui::viewport::{TrimFocusSide, TrimFocusView, ViewportAction, show_viewport};

/// Avid/Premiere-style Play-Around loop: plays `[cut - pre .. cut + post]` with a brief
/// intermission pause between loops so the eye and ear reset across the splice.
struct PlayAroundLoop {
    cut_sec: f64,
    pre_sec: f64,
    post_sec: f64,
    intermission_until: Option<Instant>,
}

enum FileDialogResult {
    OpenFile(Option<PathBuf>),
    SaveProject(Option<PathBuf>),
    ExportOutputDir(Option<PathBuf>),
    PrefsOutputDir(Option<PathBuf>),
    PrefsSnapshotDir(Option<PathBuf>),
}

#[derive(Debug, Clone)]
enum PendingPostSave {
    OpenPath(PathBuf),
    InstallUpdate(PathBuf),
    CloseWindow,
}

/// Format the window title bar with dirty indicator (`• `) and active project or video name.
pub fn format_window_title(
    project_path: Option<&Path>,
    video_path: Option<&Path>,
    is_dirty: bool,
) -> String {
    let label = project_path
        .and_then(|p| p.file_name())
        .or_else(|| video_path.and_then(|p| p.file_name()))
        .and_then(|s| s.to_str());
    match label {
        Some(name) => {
            let dirty_prefix = if is_dirty { "\u{2022} " } else { "" };
            format!(
                "{dirty_prefix}{name} \u{2014} VMAX Cut {}",
                crate::config::APP_VERSION
            )
        }
        None => format!("VMAX Cut {}", crate::config::APP_VERSION),
    }
}

pub struct VmaxCutApp {
    settings: AppSettings,
    // Renderers are declared before their MpvEngine owners so Rust drops
    // RenderContext before mpv_terminate_destroy on shutdown.
    gl_renderer: Option<Arc<Mutex<MpvGlRenderer>>>,
    mpv: Option<MpvEngine>,
    anchor_gl_renderer: Option<Arc<Mutex<MpvGlRenderer>>>,
    anchor_mpv: Option<MpvEngine>,
    anchor_init_attempted: bool,
    anchor_loaded_path: Option<PathBuf>,
    gl_ctx: Option<Arc<glow::Context>>,
    egui_ctx: egui::Context,
    file_dialog_tx: Sender<FileDialogResult>,
    file_dialog_rx: Receiver<FileDialogResult>,
    file_dialog_in_flight: bool,
    active_detection: Option<(DetectionKind, f32)>,
    last_detect_replace: bool,
    last_anchor_sync_sec: Option<f64>,
    last_drag_activity: Option<Instant>,
    playback: PlaybackSnapshot,
    selected_audio_track: Option<i64>,
    selected_sub_track: Option<i64>,

    coordinator: MediaCoordinator,
    keyframe_index: KeyframeIndex,
    last_kf_window_req: Option<(f64, f64, Instant)>,
    waveforms: Vec<WaveformWindow>,
    last_waveform_req: Option<(f64, f64, Instant)>,

    media: Option<Arc<MediaInfo>>,
    current_video_path: Option<PathBuf>,
    source_bytes: Option<u64>,
    last_window_title: String,
    session: EditingSession,

    brand_lockup: Option<egui::TextureHandle>,
    demo_frame: Option<egui::TextureHandle>,
    ui_state: UiState,
    resolved_recent_files: Vec<PathBuf>,
    sidebar_open: bool,
    sidebar_filter_query: String,
    timeline: TimelineState,
    segment_editor: SegmentInlineEditor,

    export_modal: ExportModalState,
    prefs_modal: PreferencesModalState,
    scene_detect_modal: SceneDetectModalState,
    progress_modal: ExportProgressModal,
    update_modal: UpdateModalState,
    update_tx: Sender<UpdateEvent>,
    update_rx: Receiver<UpdateEvent>,
    update_cancel: Option<Arc<AtomicBool>>,
    available_update: Option<UpdateManifest>,
    about_open: bool,
    confirm_close_open: bool,
    pending_open_path: Option<PathBuf>,
    pending_update_installer: Option<PathBuf>,
    pending_post_save: Option<PendingPostSave>,
    pending_project_extras: Option<ProjectExtras>,
    recovery_modal_open: bool,
    recovery_candidate: Option<(PathBuf, LoadedProject)>,
    last_persisted_revision: u64,
    last_edit_seen_revision: u64,
    last_edit_seen_at: Option<Instant>,
    allow_close: bool,
    startup_frame_count: u8,
    did_initial_maximize: bool,
    status_toast: String,
    status_toast_at: Option<Instant>,
    engine_error: Option<String>,
    initial_path: Option<PathBuf>,
    trim_focus_pinned: bool,
    trim_focus_auto: bool,
    trim_focus_side: TrimFocusSide,
    trim_focus_origin_sec: f64,
    active_trim_target: Option<(String, bool)>,
    local_frames: Vec<FrameMeta>,
    last_frame_window_sec: Option<f64>,
    anchor_texture: Option<egui::TextureHandle>,
    last_anchor_req_sec: Option<f64>,
    play_around: Option<PlayAroundLoop>,
}

impl VmaxCutApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_path: Option<PathBuf>) -> Self {
        theme::apply_theme(&cc.egui_ctx);
        let loaded_settings = load_settings_with_status();
        let settings = loaded_settings.settings;
        let ui_state = load_ui_state();
        let resolved_recent_files = ui_state.resolve_recent_files();

        let (status_toast, initial_toast_at) = match loaded_settings.warning {
            Some(warn) => (warn, Some(Instant::now())),
            None => ("Ready".to_string(), None),
        };
        let mut engine_error: Option<String> = None;
        let mut mpv = match MpvEngine::new() {
            Ok(mut engine) => {
                engine.set_wakeup_ctx(cc.egui_ctx.clone());
                Some(engine)
            }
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

        let (file_dialog_tx, file_dialog_rx) = crossbeam_channel::bounded(4);
        let (update_tx, update_rx) = crossbeam_channel::unbounded();
        if should_auto_check(
            settings.auto_check_updates,
            ui_state.last_update_check_unix,
            now_unix_secs(),
        ) {
            spawn_update_check(false, update_tx.clone(), cc.egui_ctx.clone());
        }
        let brand_lockup = Self::load_brand_lockup(&cc.egui_ctx);
        let export_modal = ExportModalState::from_defaults(&settings, None);
        let prefs_modal = PreferencesModalState::new(&settings);
        let scene_detect_modal =
            SceneDetectModalState::from_defaults(&settings.scene_detect, settings.snap_keyframes);

        let mut recovery_modal_open = false;
        let mut recovery_candidate = None;
        if initial_path.is_none() {
            let rec_path = recovery_file_path();
            if rec_path.is_file() {
                match SegmentStore::load_project_json(&rec_path, 30.0) {
                    Ok(loaded)
                        if !loaded.segments.is_empty() || loaded.cut_mode != CutMode::Keep =>
                    {
                        recovery_candidate = Some((rec_path, loaded));
                        recovery_modal_open = true;
                    }
                    _ => clear_recovery_file(),
                }
            }
        }

        Self {
            settings,
            gl_renderer,
            mpv,
            anchor_gl_renderer: None,
            anchor_mpv: None,
            anchor_init_attempted: false,
            anchor_loaded_path: None,
            gl_ctx: cc.gl.clone(),
            egui_ctx: cc.egui_ctx.clone(),
            file_dialog_tx,
            file_dialog_rx,
            file_dialog_in_flight: false,
            active_detection: None,
            last_detect_replace: false,
            last_anchor_sync_sec: None,
            last_drag_activity: None,
            playback: PlaybackSnapshot::default(),
            selected_audio_track: None,
            selected_sub_track: None,
            coordinator: MediaCoordinator::new(),
            keyframe_index: KeyframeIndex::new(),
            last_kf_window_req: None,
            waveforms: Vec::new(),
            last_waveform_req: None,
            media: None,
            current_video_path: None,
            source_bytes: None,
            last_window_title: format!("VMAX Cut {}", crate::config::APP_VERSION),
            session: EditingSession::new(),
            brand_lockup,
            demo_frame: None,
            sidebar_open: ui_state.sidebar_open,
            ui_state,
            resolved_recent_files,
            sidebar_filter_query: String::new(),
            timeline: TimelineState::default(),
            segment_editor: SegmentInlineEditor::default(),
            export_modal,
            prefs_modal,
            scene_detect_modal,
            progress_modal: ExportProgressModal::default(),
            update_modal: UpdateModalState::default(),
            update_tx,
            update_rx,
            update_cancel: None,
            available_update: None,
            about_open: false,
            confirm_close_open: false,
            pending_open_path: None,
            pending_update_installer: None,
            pending_post_save: None,
            pending_project_extras: None,
            recovery_modal_open,
            recovery_candidate,
            last_persisted_revision: 0,
            last_edit_seen_revision: 0,
            last_edit_seen_at: None,
            allow_close: false,
            startup_frame_count: 0,
            did_initial_maximize: false,
            status_toast,
            status_toast_at: initial_toast_at,
            engine_error,
            initial_path,
            trim_focus_pinned: false,
            trim_focus_auto: false,
            trim_focus_side: TrimFocusSide::Outgoing,
            trim_focus_origin_sec: 0.0,
            active_trim_target: None,
            local_frames: Vec::new(),
            last_frame_window_sec: None,
            anchor_texture: None,
            last_anchor_req_sec: None,
            play_around: None,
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
            self.timeline.ensure_time_visible(t, self.duration());
        }
    }

    fn seek_manual_relative(&mut self, delta: f64) {
        self.session.clear_playback_queue();
        let prev = self.playback.time_pos;
        let dur = self.duration();
        if let Some(mpv) = self.mpv.as_mut() {
            let target = mpv.seek_relative(delta);
            self.timeline.follow_time(target, prev, dur);
        }
    }

    fn step_manual_frame(&mut self, forward: bool) {
        self.session.clear_playback_queue();
        let prev = self.playback.time_pos;
        let dur = self.duration();
        if let Some(mpv) = self.mpv.as_mut() {
            mpv.frame_step(forward);
            let step = 1.0 / self.playback.fps.max(24.0);
            let est = if forward {
                clamp_time(prev + step, dur)
            } else {
                (prev - step).max(0.0)
            };
            self.timeline.follow_time(est, prev, dur);
        }
    }

    fn media_keyframes_fallback(&self) -> &[f64] {
        self.media
            .as_ref()
            .map(|m| m.keyframes.as_slice())
            .unwrap_or(&[])
    }

    fn is_lossless_snap_active(&self) -> bool {
        KeyframeIndex::is_snap_active(self.settings.snap_keyframes, self.export_modal.video_mode)
    }

    fn snap_cut_start(&self, time_sec: f64) -> f64 {
        self.keyframe_index.snap_cut_start(
            time_sec,
            self.duration(),
            self.settings.snap_keyframes,
            self.export_modal.video_mode,
            self.media_keyframes_fallback(),
        )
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

    fn maybe_request_viewport_waveform(&mut self, ctx: &egui::Context) {
        if !self.settings.show_waveform || self.timeline.is_dragging() {
            return;
        }
        let Some(path) = self.current_video_path.clone() else {
            return;
        };
        let dur = self.duration();
        let Some((vis_start, vis_end)) = self.timeline.visible_time_range(dur) else {
            return;
        };
        if (vis_end - vis_start) > WAVEFORM_MAX_WINDOW_SEC {
            return;
        }
        let has_audio = self
            .media
            .as_ref()
            .is_some_and(|m| m.tracks.iter().any(|t| t.codec_type == "audio"));
        if !has_audio {
            return;
        }
        let Some(track_id_val) = self
            .selected_audio_track
            .and_then(|id| usize::try_from(id).ok())
        else {
            return;
        };
        let track_id = Some(track_id_val);
        if self
            .coordinator
            .covers_waveform_window(vis_start, vis_end, track_id)
        {
            return;
        }
        let now = Instant::now();
        if let Some((last_start, last_end, last_at)) = self.last_waveform_req {
            if now.duration_since(last_at) < Duration::from_millis(150) {
                ctx.request_repaint_after(Duration::from_millis(160));
                return;
            }
            if vis_start >= last_start && vis_end <= last_end {
                return;
            }
        }
        let req_start = (vis_start - 10.0).max(0.0);
        let req_end = (vis_end + 10.0).min(dur.max(vis_end));
        self.last_waveform_req = Some((req_start, req_end, now));
        self.coordinator
            .request_waveform_window(path, req_start, req_end, track_id, ctx.clone());
    }

    fn active_fps(&self) -> f64 {
        self.media
            .as_ref()
            .map(|m| m.avg_fps)
            .filter(|&f| f.is_finite() && f > 0.0)
            .unwrap_or_else(|| self.playback.fps.max(24.0))
    }

    fn lookup_frame_type(&self, sec: f64, fps: f64) -> FrameType {
        let tol = (0.65 / fps.max(1.0)).max(0.025);
        if let Some(meta) = self
            .local_frames
            .iter()
            .min_by(|a, b| (a.pts_sec - sec).abs().total_cmp(&(b.pts_sec - sec).abs()))
            && (meta.pts_sec - sec).abs() <= tol
        {
            return meta.pict_type;
        }
        if self
            .keyframe_index
            .is_on_keyframe(sec, self.media_keyframes_fallback())
        {
            return FrameType::I;
        }
        FrameType::Unknown
    }

    fn is_trim_focus_active(&self) -> bool {
        self.trim_focus_pinned || self.trim_focus_auto
    }

    fn inferred_trim_side_for_time(&self, t: f64) -> TrimFocusSide {
        if let Some(uid) = self.session.first_selected_uid()
            && let Some(seg) = self.session.get_segment(uid)
            && (t - seg.start_sec).abs() <= (seg.end_sec - t).abs()
        {
            return TrimFocusSide::Incoming;
        }
        TrimFocusSide::Outgoing
    }

    fn jump_to_segment_boundary(&mut self, t: f64) {
        self.seek_manual_exact(t, true);
        if self.is_trim_focus_active() {
            self.trim_focus_origin_sec = t;
            self.trim_focus_side = self.inferred_trim_side_for_time(t);
            self.last_anchor_req_sec = None;
            let fps = self.active_fps();
            self.sync_anchor_exact(t, fps);
        }
    }

    fn anchor_time_for(&self, effective_t: f64, fps: f64) -> f64 {
        let frame_step = 1.0 / fps.max(1.0);
        let dur = self.duration();
        match self.trim_focus_side {
            TrimFocusSide::Outgoing => (effective_t + frame_step).min(dur.max(effective_t)),
            TrimFocusSide::Incoming => (effective_t - frame_step).max(0.0),
        }
    }

    fn spawn_file_dialog(
        &mut self,
        ctx: &egui::Context,
        task: impl FnOnce() -> FileDialogResult + Send + 'static,
    ) {
        if self.file_dialog_in_flight {
            return;
        }
        self.file_dialog_in_flight = true;
        let tx = self.file_dialog_tx.clone();
        let repaint_ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = task();
            let _ = tx.send(result);
            repaint_ctx.request_repaint();
        });
    }

    fn drain_file_dialogs(&mut self, ctx: &egui::Context) {
        while let Ok(res) = self.file_dialog_rx.try_recv() {
            self.file_dialog_in_flight = false;
            match res {
                FileDialogResult::OpenFile(Some(path)) => {
                    self.request_open_path(ctx, path);
                }
                FileDialogResult::OpenFile(None) => {}
                FileDialogResult::SaveProject(Some(mut path)) => {
                    if path.extension().is_none() {
                        path.set_extension(PROJECT_EXTENSION);
                    }
                    let saved = self.write_project_to_path(ctx, &path);
                    let post = self.pending_post_save.take();
                    if saved && let Some(action) = post {
                        self.execute_post_save(ctx, action);
                    }
                }
                FileDialogResult::SaveProject(None) => {
                    self.pending_post_save = None;
                }
                FileDialogResult::ExportOutputDir(Some(dir)) => {
                    self.apply_export_output_dir(dir);
                }
                FileDialogResult::ExportOutputDir(None) => {}
                FileDialogResult::PrefsOutputDir(Some(dir)) => {
                    self.prefs_modal.draft.default_output_dir = dir.to_string_lossy().into_owned();
                }
                FileDialogResult::PrefsOutputDir(None) => {}
                FileDialogResult::PrefsSnapshotDir(Some(dir)) => {
                    self.prefs_modal.draft.quick_snapshot_dir = dir.to_string_lossy().into_owned();
                }
                FileDialogResult::PrefsSnapshotDir(None) => {}
            }
        }
    }

    fn drain_update_events(&mut self) {
        while let Ok(evt) = self.update_rx.try_recv() {
            match evt {
                UpdateEvent::CheckFinished {
                    manual,
                    checked_at_unix,
                    result,
                } => {
                    self.ui_state.last_update_check_unix = checked_at_unix;
                    let _ = save_ui_state(&self.ui_state);
                    match result {
                        Ok(UpdateCheckOutcome::UpToDate { current }) => {
                            self.available_update = None;
                            if manual || self.update_modal.open {
                                self.update_modal.phase = UpdatePhase::UpToDate { current };
                            }
                        }
                        Ok(UpdateCheckOutcome::Available(manifest)) => {
                            let skipped =
                                !manual && manifest.version == self.ui_state.skipped_update_version;
                            if !skipped {
                                self.available_update = Some(manifest.clone());
                            }
                            if manual || self.update_modal.open {
                                self.update_modal.phase = UpdatePhase::Available(manifest);
                            }
                        }
                        Err(err) => {
                            if manual || self.update_modal.open {
                                self.update_modal.phase = UpdatePhase::Error {
                                    message: err,
                                    manifest: self.available_update.clone(),
                                };
                            }
                        }
                    }
                }
                UpdateEvent::DownloadProgress {
                    downloaded_bytes,
                    total_bytes,
                } => {
                    if let UpdatePhase::Downloading { manifest, .. } = &self.update_modal.phase {
                        self.update_modal.phase = UpdatePhase::Downloading {
                            manifest: manifest.clone(),
                            downloaded_bytes,
                            total_bytes,
                        };
                    }
                }
                UpdateEvent::DownloadFinished { version, result } => {
                    self.update_cancel = None;
                    let manifest_opt = match &self.update_modal.phase {
                        UpdatePhase::Downloading { manifest, .. } => Some(manifest.clone()),
                        _ => self.available_update.clone(),
                    };
                    match result {
                        Ok(installer_path) => {
                            let manifest = manifest_opt.unwrap_or_else(|| UpdateManifest {
                                version,
                                published_at: String::new(),
                                release_url: crate::engine::updater::RELEASES_PAGE_URL.to_string(),
                                notes: String::new(),
                                windows_x64_installer: None,
                                windows_x64_portable: None,
                            });
                            self.update_modal.phase = UpdatePhase::ReadyToInstall {
                                manifest,
                                installer_path,
                            };
                        }
                        Err(err) => {
                            if err == "Update download canceled." {
                                if let Some(m) = manifest_opt {
                                    self.update_modal.phase = UpdatePhase::Available(m);
                                } else {
                                    self.update_modal.phase = UpdatePhase::Idle;
                                }
                            } else {
                                self.update_modal.phase = UpdatePhase::Error {
                                    message: err,
                                    manifest: manifest_opt,
                                };
                            }
                        }
                    }
                }
            }
        }
    }

    fn trigger_manual_update_check(&mut self, ctx: &egui::Context) {
        self.update_modal.open = true;
        if matches!(
            self.update_modal.phase,
            UpdatePhase::Checking
                | UpdatePhase::Downloading { .. }
                | UpdatePhase::ReadyToInstall { .. }
        ) {
            return;
        }
        self.update_modal.phase = UpdatePhase::Checking;
        spawn_update_check(true, self.update_tx.clone(), ctx.clone());
    }

    fn launch_update_installer_and_exit(&mut self, ctx: &egui::Context, installer_path: &Path) {
        match launch_detached_installer(installer_path) {
            Ok(()) => {
                self.update_modal.open = false;
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(err) => {
                self.update_modal.open = true;
                self.update_modal.phase = UpdatePhase::Error {
                    message: err,
                    manifest: self.available_update.clone(),
                };
            }
        }
    }

    fn apply_export_output_dir(&mut self, dir: PathBuf) {
        let s = dir.to_string_lossy().into_owned();
        self.settings.output_dir_mode = OutputDirMode::Custom;
        self.settings.default_output_dir = s.clone();
        self.export_modal.output_dir = s;
        if let Err(e) = save_settings(&self.settings) {
            self.set_status_toast(format!("Could not save settings: {e}"));
        }
    }

    fn ensure_anchor_initialized(&mut self) {
        if self.anchor_init_attempted || self.anchor_mpv.is_some() {
            return;
        }
        self.anchor_init_attempted = true;
        let mut anchor_mpv = match MpvEngine::new_preview_only() {
            Ok(mut engine) => {
                engine.set_wakeup_ctx(self.egui_ctx.clone());
                Some(engine)
            }
            Err(_) => None,
        };
        let anchor_gl_renderer =
            if let (Some(engine), Some(gl)) = (anchor_mpv.as_mut(), self.gl_ctx.as_ref()) {
                MpvGlRenderer::new(
                    engine.mpv_mut(),
                    gl,
                    platform_get_proc_address,
                    self.egui_ctx.clone(),
                    16,
                    16,
                )
                .ok()
                .map(|r| Arc::new(Mutex::new(r)))
            } else {
                None
            };
        self.anchor_gl_renderer = anchor_gl_renderer;
        self.anchor_mpv = anchor_mpv;
    }

    fn ensure_anchor_loaded(&mut self, path: &Path) {
        self.ensure_anchor_initialized();
        if self.anchor_loaded_path.as_deref() == Some(path) {
            return;
        }
        if let Some(ampv) = self.anchor_mpv.as_mut()
            && ampv.load_file(path).is_ok()
        {
            self.anchor_loaded_path = Some(path.to_path_buf());
            self.last_anchor_sync_sec = None;
            if let Some(renderer) = &self.anchor_gl_renderer
                && let Ok(guard) = renderer.lock()
            {
                guard.invalidate();
            }
        }
    }

    fn sync_anchor_scrub(&mut self, live_sec: f64, fps: f64, exact_intra_gop: bool) {
        if !self.is_trim_focus_active() {
            return;
        }
        let Some(path) = self.current_video_path.clone() else {
            return;
        };
        self.ensure_anchor_loaded(&path);
        let anchor_pts = self.anchor_time_for(live_sec, fps);
        if let Some(ampv) = self.anchor_mpv.as_mut() {
            ampv.seek_scrub_throttled(anchor_pts, exact_intra_gop);
            self.last_anchor_sync_sec = Some(anchor_pts);
        }
    }

    fn sync_anchor_exact(&mut self, live_sec: f64, fps: f64) {
        if !self.is_trim_focus_active() {
            return;
        }
        let Some(path) = self.current_video_path.clone() else {
            return;
        };
        self.ensure_anchor_loaded(&path);
        let anchor_pts = self.anchor_time_for(live_sec, fps);
        if let Some(ampv) = self.anchor_mpv.as_mut() {
            ampv.seek_exact(anchor_pts);
            self.last_anchor_sync_sec = Some(anchor_pts);
        }
    }

    fn maybe_refresh_precision_data(&mut self, ctx: &egui::Context, effective_t: f64, fps: f64) {
        let Some(path) = self.current_video_path.clone() else {
            return;
        };
        let trim_active = self.is_trim_focus_active();
        if !trim_active && !self.playback.paused {
            return;
        }

        // Debounce `ffprobe` I/P/B metadata queries during active drags (150 ms settle window)
        // so zero external processes spawn while scrubbing fast.
        let dragging = self.timeline.is_dragging();
        let settled_after_drag = !dragging
            && self
                .last_drag_activity
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(150));
        if settled_after_drag {
            let need_window = self
                .last_frame_window_sec
                .is_none_or(|prev| (prev - effective_t).abs() > 0.35);
            if need_window {
                self.last_frame_window_sec = Some(effective_t);
                self.coordinator
                    .request_local_frame_window(path.clone(), effective_t, ctx.clone());
            }
        } else if !dragging {
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        if trim_active {
            self.ensure_anchor_loaded(&path);
            let anchor_pts = self.anchor_time_for(effective_t, fps);
            if self.anchor_mpv.is_some() && self.anchor_gl_renderer.is_some() {
                let need_sync = self
                    .last_anchor_sync_sec
                    .is_none_or(|prev| (prev - anchor_pts).abs() > 0.002);
                if need_sync
                    && !dragging
                    && let Some(ampv) = self.anchor_mpv.as_mut()
                {
                    ampv.seek_exact(anchor_pts);
                    self.last_anchor_sync_sec = Some(anchor_pts);
                }
            } else if settled_after_drag {
                // Headless/no-GL fallback only
                let need_anchor = self
                    .last_anchor_req_sec
                    .is_none_or(|prev| (prev - anchor_pts).abs() > 0.004);
                if need_anchor {
                    self.last_anchor_req_sec = Some(anchor_pts);
                    self.coordinator
                        .request_anchor_frame(path, anchor_pts, 640, ctx.clone());
                }
            }
        }
    }

    fn toggle_play_around(&mut self, cut_sec: f64) {
        if self.play_around.is_some() {
            self.play_around = None;
            if let Some(mpv) = self.mpv.as_mut() {
                mpv.set_paused(true);
            }
            self.set_status_toast("Play Around stopped");
            return;
        }
        self.session.clear_playback_queue();
        let pre = 2.0;
        let start = (cut_sec - pre).max(0.0);
        self.play_around = Some(PlayAroundLoop {
            cut_sec,
            pre_sec: pre,
            post_sec: 2.0,
            intermission_until: None,
        });
        if let Some(mpv) = self.mpv.as_mut() {
            mpv.seek_exact(start);
            mpv.set_paused(false);
        }
        self.set_status_toast("Play Around loop (2s pre/post · 0.4s pause)");
    }

    fn tick_play_around(&mut self, ctx: &egui::Context) {
        if self.mpv.as_ref().is_some_and(MpvEngine::is_seek_pending) {
            ctx.request_repaint_after(Duration::from_millis(16));
            return;
        }
        let dur = self.duration();
        let Some(loop_state) = self.play_around.as_mut() else {
            return;
        };
        if let Some(until) = loop_state.intermission_until {
            if Instant::now() >= until {
                let start = (loop_state.cut_sec - loop_state.pre_sec).max(0.0);
                loop_state.intermission_until = None;
                if let Some(mpv) = self.mpv.as_mut() {
                    mpv.seek_exact(start);
                    mpv.set_paused(false);
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(40));
            }
            return;
        }
        let end = (loop_state.cut_sec + loop_state.post_sec).min(dur.max(loop_state.cut_sec));
        if self.playback.time_pos >= end - 0.02
            || (dur > 0.0 && self.playback.time_pos >= dur - 0.05)
        {
            loop_state.intermission_until = Some(Instant::now() + Duration::from_millis(400));
            if let Some(mpv) = self.mpv.as_mut() {
                mpv.set_paused(true);
            }
            ctx.request_repaint_after(Duration::from_millis(40));
        }
    }

    fn nudge_frames(&mut self, delta_frames: i32) {
        self.play_around = None;
        let fps = self.active_fps();
        let dur = self.duration();
        let effective_t = self.timeline.effective_time(self.playback.time_pos);
        let target = quantize_to_frame(effective_t + f64::from(delta_frames) / fps, dur, fps);
        if self.is_trim_focus_active()
            && let Some((uid, is_start)) = self.active_trim_target.clone().or_else(|| {
                self.session.first_selected_uid().map(|u| {
                    let is_s = self.trim_focus_side == TrimFocusSide::Incoming;
                    (u.to_string(), is_s)
                })
            })
            && let Some(seg) = self.session.get_segment(&uid).cloned()
        {
            let min_dur = self.session.min_segment_duration();
            let (new_s, new_e) = if is_start {
                (target.min(seg.end_sec - min_dur).max(0.0), seg.end_sec)
            } else {
                (seg.start_sec, target.max(seg.start_sec + min_dur).min(dur))
            };
            let _ = self.session.trim_segment(&uid, new_s, new_e);
            self.seek_manual_exact(if is_start { new_s } else { new_e }, true);
            return;
        }
        self.seek_manual_exact(target, true);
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
                .keyframe_index
                .is_on_keyframe(effective_t, self.media_keyframes_fallback());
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
            trim_focus_active: self.is_trim_focus_active(),
            current_frame_type: self.lookup_frame_type(effective_t, fps),
        }
    }

    fn sync_window_title(&mut self, ctx: &egui::Context) {
        let desired = format_window_title(
            self.session.current_project_path(),
            self.current_video_path.as_deref(),
            self.session.is_dirty(),
        );
        if desired != self.last_window_title {
            self.last_window_title = desired.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(desired));
        }
    }

    fn refresh_recent_files(&mut self) {
        self.resolved_recent_files = self.ui_state.resolve_recent_files();
    }

    fn record_recent_file(&mut self, path: &Path) {
        self.ui_state.record_recent_file(path);
        self.refresh_recent_files();
        let _ = save_ui_state(&self.ui_state);
    }

    fn open_recent_entry(&mut self, ctx: &egui::Context, path: PathBuf) {
        if !path.exists() {
            self.ui_state.remove_recent_file(&path);
            self.refresh_recent_files();
            let _ = save_ui_state(&self.ui_state);
            self.set_status_toast("File not found — removed from recent files");
            return;
        }
        self.request_open_path(ctx, path);
    }

    fn clear_recent_files(&mut self) {
        self.ui_state.clear_recent_files();
        self.refresh_recent_files();
        let _ = save_ui_state(&self.ui_state);
        self.set_status_toast("Cleared recent files");
    }

    /// Guard interactive file open and drag-and-drop behind the unsaved-changes confirmation modal
    /// when the current project has unsaved edits.
    fn request_open_path(&mut self, ctx: &egui::Context, path: PathBuf) {
        if self.session.is_dirty() {
            self.pending_open_path = Some(path);
            self.confirm_close_open = true;
            return;
        }
        self.open_path(ctx, path);
    }

    fn open_path(&mut self, ctx: &egui::Context, path: PathBuf) {
        if is_project_file_path(&path) {
            self.load_project(ctx, &path);
            return;
        }
        self.load_video(ctx, path, true);
    }

    fn load_video(&mut self, ctx: &egui::Context, path: PathBuf, mut reset_segments: bool) {
        let mut auto_loaded_sibling: Option<PathBuf> = None;
        if reset_segments
            && let Some(sibling) = sibling_project_path_for_video(&path)
            && sibling.is_file()
            && let Ok(loaded) = self
                .session
                .load_project_from_file_with_extras(&sibling, 30.0)
        {
            self.pending_project_extras = Some(loaded.extras);
            reset_segments = false;
            auto_loaded_sibling = Some(sibling);
        } else if reset_segments {
            self.pending_project_extras = None;
        }

        self.source_bytes = std::fs::metadata(&path).ok().map(|m| m.len());
        self.current_video_path = Some(path.clone());
        self.media = None;
        self.keyframe_index.clear();
        self.last_kf_window_req = None;
        self.waveforms.clear();
        self.last_waveform_req = None;
        self.trim_focus_pinned = false;
        self.trim_focus_auto = false;
        self.active_trim_target = None;
        self.local_frames.clear();
        self.last_frame_window_sec = None;
        self.anchor_loaded_path = None;
        self.active_detection = None;
        self.last_anchor_sync_sec = None;
        self.last_drag_activity = None;
        self.anchor_texture = None;
        self.last_anchor_req_sec = None;
        if let Some(renderer) = &self.anchor_gl_renderer
            && let Ok(guard) = renderer.lock()
        {
            guard.invalidate();
        }
        self.play_around = None;
        self.playback = PlaybackSnapshot::default();
        self.selected_audio_track = None;
        self.selected_sub_track = None;
        self.demo_frame = None;
        self.timeline.reset_zoom();
        self.session.reset_for_new_media(reset_segments);
        self.last_persisted_revision = self.session.edit_revision();
        self.last_edit_seen_revision = self.last_persisted_revision;
        self.last_edit_seen_at = None;
        if let Some(renderer) = &self.gl_renderer
            && let Ok(guard) = renderer.lock()
        {
            guard.invalidate();
        }
        if let Some(sibling) = &auto_loaded_sibling {
            let name = sibling
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("project");
            self.set_status_toast(format!("Loaded project {name}"));
        } else {
            self.set_status_toast(format!("Loading {}...", path.display()));
        }
        self.sync_window_title(ctx);

        let load_err = self.mpv.as_mut().and_then(|mpv| mpv.load_file(&path).err());
        if let Some(e) = load_err {
            self.set_status_toast(e);
        } else if let Some(sibling) = &auto_loaded_sibling {
            self.record_recent_file(sibling);
        } else if reset_segments {
            self.record_recent_file(&path);
        }

        self.coordinator.begin_media_load(path, ctx.clone());
    }

    fn load_project(&mut self, ctx: &egui::Context, path: &Path) {
        let fps = self.media.as_ref().map(|m| m.avg_fps).unwrap_or(30.0);
        match self.session.load_project_from_file_with_extras(path, fps) {
            Ok(loaded) => {
                self.pending_project_extras = Some(loaded.extras);
                let resolved = if loaded.video_exists {
                    loaded.video_path
                } else {
                    let missing_name = loaded
                        .video_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("source video");
                    match rfd::FileDialog::new()
                        .set_title(format!("Locate missing video: {missing_name}"))
                        .pick_file()
                    {
                        Some(relinked) => relinked,
                        None => {
                            self.set_status_toast(format!(
                                "Loaded segments, but source video was not found: {}",
                                loaded.video_path.display()
                            ));
                            return;
                        }
                    }
                };
                clear_recovery_file();
                self.load_video(ctx, resolved, false);
                self.record_recent_file(path);
                self.set_status_toast(format!("Loaded project {}", path.display()));
            }
            Err(e) => self.set_status_toast(e),
        }
    }

    fn build_project_extras(&self) -> ProjectExtras {
        ProjectExtras {
            media_duration_sec: self.media.as_ref().map(|m| m.duration),
            editor_state: Some(ProjectEditorState {
                playhead_sec: self.playback.time_pos,
                snap_to_keyframes: self.export_modal.snap_to_keyframes,
                selected_audio_track: self.selected_audio_track,
                selected_sub_track: self.selected_sub_track,
            }),
            export_settings: Some(self.export_modal.to_project_export_state()),
            recovery_source_project: None,
        }
    }

    fn write_project_to_path(&mut self, ctx: &egui::Context, path: &Path) -> bool {
        let Some(video_path) = self.current_video_path.clone() else {
            return false;
        };
        let extras = self.build_project_extras();
        match self
            .session
            .save_project_to_file_with_extras(path, &video_path, &extras)
        {
            Ok(()) => {
                clear_recovery_file();
                let rev = self.session.edit_revision();
                self.last_persisted_revision = rev;
                self.last_edit_seen_revision = rev;
                self.last_edit_seen_at = None;
                self.record_recent_file(path);
                self.sync_window_title(ctx);
                self.set_status_toast(format!("Saved {}", path.display()));
                true
            }
            Err(e) => {
                self.set_status_toast(e);
                false
            }
        }
    }

    fn execute_post_save(&mut self, ctx: &egui::Context, action: PendingPostSave) {
        match action {
            PendingPostSave::OpenPath(next_path) => self.open_path(ctx, next_path),
            PendingPostSave::InstallUpdate(installer_path) => {
                self.launch_update_installer_and_exit(ctx, &installer_path);
            }
            PendingPostSave::CloseWindow => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// Save the active project (or open the non-blocking Save / Save As dialog).
    /// When `post_save` is provided, chains the pending action only after the write succeeds.
    fn request_save_project(
        &mut self,
        ctx: &egui::Context,
        force_save_as: bool,
        post_save: Option<PendingPostSave>,
    ) {
        let Some(video_path) = self.current_video_path.clone() else {
            return;
        };
        if !force_save_as {
            let direct_target = self
                .session
                .current_project_path()
                .map(Path::to_path_buf)
                .or_else(|| {
                    self.settings
                        .auto_save_project
                        .then(|| sibling_project_path_for_video(&video_path))
                        .flatten()
                });
            if let Some(path) = direct_target {
                if self.write_project_to_path(ctx, &path)
                    && let Some(action) = post_save
                {
                    self.execute_post_save(ctx, action);
                }
                return;
            }
        }

        let (default_dir, default_name) = default_project_save_target(
            &video_path,
            self.session.current_project_path(),
            force_save_as,
        );
        self.pending_post_save = post_save;
        self.spawn_file_dialog(ctx, move || {
            let mut dlg = rfd::FileDialog::new()
                .set_title(if force_save_as {
                    "Save project as"
                } else {
                    "Save project"
                })
                .add_filter("VMAX Cut Project", &[PROJECT_EXTENSION])
                .add_filter("Legacy JSON Project", &["json"])
                .set_file_name(&default_name);
            if let Some(dir) = default_dir.filter(|d| d.is_dir()) {
                dlg = dlg.set_directory(dir);
            }
            FileDialogResult::SaveProject(dlg.save_file())
        });
    }

    fn tick_autosave_and_recovery(&mut self, ctx: &egui::Context) {
        if self.demo_frame.is_some() || self.recovery_modal_open {
            return;
        }
        let Some(video_path) = self.current_video_path.clone() else {
            return;
        };
        let rev = self.session.edit_revision();
        if !self.session.is_dirty() {
            self.last_edit_seen_revision = rev;
            self.last_edit_seen_at = None;
            return;
        }
        if rev != self.last_edit_seen_revision {
            self.last_edit_seen_revision = rev;
            self.last_edit_seen_at = Some(Instant::now());
            ctx.request_repaint_after(Duration::from_secs(2));
            return;
        }
        if self.timeline.is_dragging() || self.last_persisted_revision == rev {
            return;
        }
        let Some(edited_at) = self.last_edit_seen_at else {
            return;
        };
        let elapsed = edited_at.elapsed();
        if elapsed < Duration::from_secs(2) {
            ctx.request_repaint_after(Duration::from_secs(2).saturating_sub(elapsed));
            return;
        }

        if self.settings.auto_save_project {
            let target = self
                .session
                .current_project_path()
                .map(Path::to_path_buf)
                .or_else(|| sibling_project_path_for_video(&video_path));
            if let Some(path) = target
                && self.write_project_to_path(ctx, &path)
            {
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("project");
                self.set_status_toast(format!("Auto-saved {name}"));
            }
        } else {
            let extras = self.build_project_extras();
            if self
                .session
                .save_recovery_snapshot(&recovery_file_path(), &video_path, &extras)
                .is_ok()
            {
                self.last_persisted_revision = rev;
            }
        }
    }

    fn drain_coordinator_events(&mut self, ctx: &egui::Context) {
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
                    let restored_extras = self.pending_project_extras.take();
                    if let Some(extras) = &restored_extras {
                        if let Some(exp) = &extras.export_settings {
                            self.export_modal
                                .apply_project_export_state(exp, Some(&info));
                        }
                        if let Some(ed) = &extras.editor_state {
                            if let Some(aid) = ed.selected_audio_track
                                && info
                                    .tracks
                                    .iter()
                                    .any(|t| t.codec_type == "audio" && t.track_id as i64 == aid)
                            {
                                self.selected_audio_track = Some(aid);
                                if let Some(mpv) = &self.mpv {
                                    mpv.set_track("aid", Some(aid));
                                }
                            }
                            if let Some(sid) = ed.selected_sub_track
                                && info
                                    .tracks
                                    .iter()
                                    .any(|t| t.codec_type == "subtitle" && t.track_id as i64 == sid)
                            {
                                self.selected_sub_track = Some(sid);
                                if let Some(mpv) = &self.mpv {
                                    mpv.set_track("sid", Some(sid));
                                }
                            }
                            self.export_modal.snap_to_keyframes = ed.snap_to_keyframes;
                            if self.export_modal.video_mode == ExportMode::Copy {
                                self.settings.snap_keyframes = ed.snap_to_keyframes;
                            }
                            if ed.playhead_sec.is_finite() && ed.playhead_sec > 0.0 {
                                let target_t = clamp_time(ed.playhead_sec, info.duration);
                                if let Some(mpv) = self.mpv.as_mut() {
                                    mpv.seek_exact(target_t);
                                }
                                self.timeline.ensure_time_visible(target_t, info.duration);
                            }
                        }
                    }
                    self.session.resolve_pending_v1_fps(info.avg_fps);
                    self.session.set_media_fps(info.avg_fps);
                    if !info.keyframes.is_empty() {
                        self.keyframe_index.replace(info.keyframes.clone());
                    }
                    self.timeline.init_detail_zoom(info.duration);
                    let duration_mismatch = restored_extras
                        .as_ref()
                        .and_then(|e| e.media_duration_sec)
                        .filter(|d| *d > 0.0 && (*d - info.duration).abs() > 2.0);
                    self.media = Some(info);
                    let ch_noun = if ch_count == 1 { "chapter" } else { "chapters" };
                    if let Some(expected_dur) = duration_mismatch {
                        let actual_dur = self.duration();
                        self.set_status_toast(format!(
                            "Opened with duration mismatch ({expected_dur:.1}s saved vs {actual_dur:.1}s)"
                        ));
                    } else {
                        self.set_status_toast(if ch_count > 0 {
                            format!("Opened instantly ({ch_count} {ch_noun})")
                        } else {
                            "Opened instantly".to_string()
                        });
                    }
                }
                CoordinatorEvent::ProbeFailed(e) => {
                    self.set_status_toast(format!("Could not read video header: {e}"));
                }
                CoordinatorEvent::KeyframeStepped(t) => {
                    let local = self.coordinator.cached_keyframes_snapshot();
                    let base = self
                        .media
                        .as_ref()
                        .map(|m| m.keyframes.as_slice())
                        .unwrap_or(&[]);
                    self.keyframe_index.replace_merged(base, &local);
                    if let Some(mpv) = self.mpv.as_mut() {
                        mpv.seek_exact(t);
                    }
                    self.timeline.ensure_time_visible(t, self.duration());
                }
                CoordinatorEvent::KeyframeWindowLoaded => {
                    let local = self.coordinator.cached_keyframes_snapshot();
                    let base = self
                        .media
                        .as_ref()
                        .map(|m| m.keyframes.as_slice())
                        .unwrap_or(&[]);
                    self.keyframe_index.replace_merged(base, &local);
                }
                CoordinatorEvent::FrameWindowLoaded(frames) => {
                    self.local_frames = frames;
                }
                CoordinatorEvent::AnchorFrameLoaded {
                    pts_sec: _,
                    width,
                    height,
                    rgba,
                } => {
                    if width > 0
                        && height > 0
                        && rgba.len() == (width as usize) * (height as usize) * 4
                    {
                        let ci = ColorImage::from_rgba_unmultiplied(
                            [width as usize, height as usize],
                            &rgba,
                        );
                        self.anchor_texture =
                            Some(ctx.load_texture("vmax_trim_anchor", ci, TextureOptions::LINEAR));
                    }
                }
                CoordinatorEvent::GopBatchLoaded(_) => {}
                CoordinatorEvent::WaveformWindowLoaded(_) => {
                    self.waveforms = self.coordinator.cached_waveforms_snapshot();
                    ctx.request_repaint();
                }
                CoordinatorEvent::ContentDetectionProgress { kind, fraction } => {
                    if self.active_detection.is_some() {
                        self.active_detection = Some((kind, fraction));
                    }
                }
                CoordinatorEvent::ContentDetected { kind, result } => {
                    self.active_detection = None;
                    match result {
                        Ok(detected) => {
                            let dur = self.duration();
                            let items: Vec<(f64, f64, String)> = detected
                                .into_iter()
                                .map(|d| (d.start_sec, d.end_sec, d.label))
                                .collect();
                            let batch_label = format!("Detect {}", kind.label());
                            let replace = matches!(kind, DetectionKind::SceneCuts)
                                && self.last_detect_replace;
                            match self.session.import_detected_segments_ex(
                                &items,
                                dur,
                                &batch_label,
                                replace,
                            ) {
                                Ok(0) => {
                                    self.set_status_toast(format!(
                                        "No new segments found ({})",
                                        kind.label()
                                    ));
                                }
                                Ok(n) => {
                                    let noun = if n == 1 { "segment" } else { "segments" };
                                    self.set_status_toast(format!(
                                        "Added {n} {noun} from {}",
                                        kind.label()
                                    ));
                                }
                                Err(e) => {
                                    self.set_status_toast(format!("Detection import failed: {e}"));
                                }
                            }
                        }
                        Err(e) => {
                            self.set_status_toast(e);
                        }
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
        if self.mpv.as_ref().is_some_and(MpvEngine::is_seek_pending) {
            return;
        }
        match self
            .session
            .tick_playback_queue(self.playback.time_pos, false)
        {
            QueueStep::None => {}
            QueueStep::SeekAndPlay(t) => {
                self.timeline.ensure_time_visible(t, self.duration());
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
        if let Err(e) = save_settings(&self.settings) {
            self.set_status_toast(format!("Could not save settings: {e}"));
            return;
        }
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
                if self.is_trim_focus_active() {
                    let effective_t = self.timeline.effective_time(self.playback.time_pos);
                    self.toggle_play_around(effective_t);
                    return;
                }
                self.play_around = None;
                self.session.clear_playback_queue();
                if let Some(mpv) = self.mpv.as_mut() {
                    let was_paused = self.playback.paused;
                    mpv.toggle_pause();
                    if was_paused {
                        self.timeline
                            .ensure_time_visible(self.playback.time_pos, dur);
                    }
                }
            }
            ShortcutAction::StepBackward => {
                if self.is_trim_focus_active() {
                    self.nudge_frames(-1);
                } else {
                    self.step_manual_frame(false);
                }
            }
            ShortcutAction::StepForward => {
                self.play_around = None;
                if self.is_trim_focus_active() {
                    self.nudge_frames(1);
                } else {
                    self.step_manual_frame(true);
                }
            }
            ShortcutAction::StepBackward5 => self.nudge_frames(-5),
            ShortcutAction::StepForward5 => self.nudge_frames(5),
            ShortcutAction::ToggleTrimFocus => {
                if self.media.is_some() {
                    self.trim_focus_pinned = !self.trim_focus_pinned;
                    self.trim_focus_auto = false;
                    self.play_around = None;
                    if self.trim_focus_pinned {
                        let effective_t = self.timeline.effective_time(self.playback.time_pos);
                        self.trim_focus_origin_sec = effective_t;
                        self.trim_focus_side = self.inferred_trim_side_for_time(effective_t);
                        self.last_anchor_req_sec = None;
                        if let Some(mpv) = self.mpv.as_mut() {
                            mpv.set_paused(true);
                        }
                        let fps = self.active_fps();
                        self.sync_anchor_exact(effective_t, fps);
                        self.set_status_toast(
                            "2-Up Trim Focus pinned (U flip, Shift+K / Space Play Around, Esc exit)",
                        );
                    } else {
                        self.active_trim_target = None;
                        self.set_status_toast("Exited Trim Focus");
                    }
                }
            }
            ShortcutAction::FlipTrimSide => {
                if self.is_trim_focus_active() {
                    let fps = self.active_fps().max(1.0);
                    let dur = self.duration();
                    let cur = self.timeline.effective_time(self.playback.time_pos);
                    let step = 1.0 / fps;
                    let target = match self.trim_focus_side {
                        TrimFocusSide::Outgoing => {
                            self.trim_focus_side = TrimFocusSide::Incoming;
                            quantize_to_frame(cur + step, dur, fps)
                        }
                        TrimFocusSide::Incoming => {
                            self.trim_focus_side = TrimFocusSide::Outgoing;
                            quantize_to_frame((cur - step).max(0.0), dur, fps)
                        }
                    };
                    self.last_anchor_req_sec = None;
                    self.seek_manual_exact(target, true);
                }
            }
            ShortcutAction::PlayAroundCut => {
                if self.media.is_some() {
                    let effective_t = self.timeline.effective_time(self.playback.time_pos);
                    self.toggle_play_around(effective_t);
                }
            }
            ShortcutAction::SeekRelative(delta) => self.seek_manual_relative(f64::from(delta)),
            ShortcutAction::JumpStart => self.seek_manual_exact(0.0, true),
            ShortcutAction::JumpEnd => self.seek_manual_exact(dur, true),
            ShortcutAction::PrevKeyframe => {
                if let Some(path) = self.current_video_path.clone() {
                    let effective_t = self.timeline.effective_time(self.playback.time_pos);
                    self.coordinator
                        .request_keyframe_step(path, effective_t, false, ctx.clone());
                }
            }
            ShortcutAction::NextKeyframe => {
                if let Some(path) = self.current_video_path.clone() {
                    let effective_t = self.timeline.effective_time(self.playback.time_pos);
                    self.coordinator
                        .request_keyframe_step(path, effective_t, true, ctx.clone());
                }
            }
            ShortcutAction::PrevBoundary => {
                if let Some(prev) = self.session.prev_boundary(self.playback.time_pos) {
                    self.seek_manual_exact(prev, true);
                }
            }
            ShortcutAction::NextBoundary => {
                if let Some(next) = self.session.next_boundary(self.playback.time_pos) {
                    self.seek_manual_exact(next, true);
                }
            }
            ShortcutAction::MarkIn => {
                let effective_t = self.timeline.effective_time(self.playback.time_pos);
                let snapped = self.snap_cut_start(effective_t);
                self.session.mark_in(snapped, dur, false, &[]);
            }
            ShortcutAction::MarkOut => {
                let effective_t = self.timeline.effective_time(self.playback.time_pos);
                if let Err(err) = self.session.mark_out(effective_t, dur) {
                    self.set_status_toast(err);
                }
            }
            ShortcutAction::CancelIn => {
                if self.session.pending_in().is_some() {
                    self.session.cancel_pending_in();
                } else if self.is_trim_focus_active() {
                    self.trim_focus_pinned = false;
                    self.trim_focus_auto = false;
                    self.active_trim_target = None;
                    self.play_around = None;
                    self.set_status_toast("Exited Trim Focus");
                }
            }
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
                if self.playback.paused {
                    self.seek_manual_relative(-2.0);
                } else if let Some(mpv) = self.mpv.as_mut() {
                    let next_speed = shuttle_slower_speed(self.playback.speed);
                    mpv.set_speed(next_speed);
                    self.set_status_toast(format!("Speed: {next_speed:.2}x"));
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
                        self.timeline
                            .ensure_time_visible(self.playback.time_pos, dur);
                    } else {
                        let next_speed = shuttle_faster_speed(self.playback.speed);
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
                    let effective_t = self.timeline.effective_time(self.playback.time_pos);
                    let t = self.snap_cut_start(effective_t);
                    let _ = self.session.pin_start_to_playhead(&uid, t);
                }
            }
            ShortcutAction::PinOutToPlayhead => {
                if let Some(uid) = self.session.first_selected_uid().map(str::to_string) {
                    let effective_t = self.timeline.effective_time(self.playback.time_pos);
                    let _ = self.session.pin_end_to_playhead(&uid, effective_t, dur);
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
            ShortcutAction::OpenPreferences => self.prefs_modal.open_with(&self.settings),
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
                let start_dir = self
                    .session
                    .current_project_path()
                    .and_then(|p| p.parent())
                    .or_else(|| self.current_video_path.as_deref().and_then(|p| p.parent()))
                    .filter(|d| d.is_dir())
                    .map(Path::to_path_buf);
                self.spawn_file_dialog(ctx, move || {
                    let mut dlg = rfd::FileDialog::new()
                        .set_title("Open video or project")
                        .add_filter(
                            "Videos & VMAX Projects",
                            &[
                                "mp4",
                                "mkv",
                                "mov",
                                "webm",
                                "avi",
                                "ts",
                                "m2ts",
                                "mts",
                                "m4v",
                                "flv",
                                "wmv",
                                PROJECT_EXTENSION,
                                "json",
                            ],
                        )
                        .add_filter("VMAX Cut Projects", &[PROJECT_EXTENSION, "json"])
                        .add_filter(
                            "Video Files",
                            &[
                                "mp4", "mkv", "mov", "webm", "avi", "ts", "m2ts", "mts", "m4v",
                                "flv", "wmv",
                            ],
                        )
                        .add_filter("All Files", &["*"]);
                    if let Some(dir) = start_dir {
                        dlg = dlg.set_directory(dir);
                    }
                    FileDialogResult::OpenFile(dlg.pick_file())
                });
            }
            ShortcutAction::SaveProject => {
                self.request_save_project(ctx, false, None);
            }
            ShortcutAction::SaveProjectAs => {
                self.request_save_project(ctx, true, None);
            }
            ShortcutAction::OpenExport => {
                if self.media.is_some() {
                    self.export_modal.audio_only = false;
                    self.export_modal.open = true;
                }
            }
            ShortcutAction::QuickSnapshot => self.take_quick_snapshot(),
            ShortcutAction::ToggleSidebar => {
                self.sidebar_open = !self.sidebar_open;
                self.ui_state.sidebar_open = self.sidebar_open;
                if let Err(e) = save_ui_state(&self.ui_state) {
                    self.set_status_toast(format!("Could not save layout state: {e}"));
                }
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
                    let mode_verb = if self.session.cut_mode() == CutMode::Cut {
                        "marked to cut"
                    } else {
                        "checked to keep"
                    };
                    self.set_status_toast(format!(
                        "Export selection: {en}/{tot} {seg_noun} {mode_verb}"
                    ));
                }
            }
        }
    }

    fn handle_segment_context_action(&mut self, ctx: &egui::Context, action: SegmentContextAction) {
        match action {
            SegmentContextAction::PlaySegment(uid) => self.play_segment(&uid),
            SegmentContextAction::JumpTo(t) => self.jump_to_segment_boundary(t),
            SegmentContextAction::RenameSegment(uid) => {
                if let Some(seg) = self.session.get_segment(&uid).cloned() {
                    self.sidebar_open = true;
                    self.segment_editor.begin_rename(&uid, &seg.name);
                }
            }
            SegmentContextAction::PinStartToPlayhead(uid) => {
                let effective_t = self.timeline.effective_time(self.playback.time_pos);
                let t = self.snap_cut_start(effective_t);
                let _ = self.session.pin_start_to_playhead(&uid, t);
            }
            SegmentContextAction::PinEndToPlayhead(uid) => {
                let effective_t = self.timeline.effective_time(self.playback.time_pos);
                let _ = self
                    .session
                    .pin_end_to_playhead(&uid, effective_t, self.duration());
            }
            SegmentContextAction::SplitAtPlayhead => {
                self.handle_shortcut(ctx, ShortcutAction::SplitAtPlayhead);
            }
            SegmentContextAction::DuplicateSegment(uid) => {
                if let Err(e) = self.session.duplicate_segment(&uid) {
                    self.set_status_toast(e);
                }
            }
            SegmentContextAction::ToggleEnabled(uid) => {
                let _ = self.session.toggle_segment_enabled(&uid);
            }
            SegmentContextAction::EnableOnlySegment(uid) => {
                let _ = self.session.enable_only_segment(&uid);
            }
            SegmentContextAction::RecolorSelected(hex) => {
                let _ = self.session.recolor_selected(&hex);
            }
            SegmentContextAction::DeleteSegment(uid) => {
                let _ = self.session.delete_segment_by_uid(&uid);
            }
            SegmentContextAction::MergeSelected => {
                self.handle_shortcut(ctx, ShortcutAction::MergeSelected);
            }
            SegmentContextAction::ToggleSelectedEnabled => {
                let _ = self.session.toggle_selected_enabled();
            }
            SegmentContextAction::DeleteSelected => {
                self.handle_shortcut(ctx, ShortcutAction::DeleteSelected);
            }
        }
    }

    fn handle_top_bar_action(&mut self, ctx: &egui::Context, action: TopBarAction) {
        match action {
            TopBarAction::OpenAudioOnlyExport => {
                if self.media.is_some() {
                    self.export_modal.audio_only = true;
                    self.export_modal.open = true;
                }
            }
            TopBarAction::DetectContent(kind) => {
                if let Some(path) = self.current_video_path.clone() {
                    let dur = self.duration();
                    self.last_detect_replace = false;
                    self.active_detection = Some((kind, 0.0));
                    self.coordinator
                        .request_content_detection(path, kind, dur, ctx.clone());
                }
            }
            TopBarAction::OpenSceneDetectDialog => {
                if self.media.is_some() {
                    self.scene_detect_modal = SceneDetectModalState::from_defaults(
                        &self.settings.scene_detect,
                        self.settings.snap_keyframes,
                    );
                    self.scene_detect_modal.open = true;
                }
            }
            TopBarAction::ToggleWaveform => {
                self.settings.show_waveform = !self.settings.show_waveform;
                if let Err(e) = save_settings(&self.settings) {
                    self.set_status_toast(format!("Could not save settings: {e}"));
                } else {
                    self.set_status_toast(if self.settings.show_waveform {
                        "Audio waveform: on"
                    } else {
                        "Audio waveform: off"
                    });
                }
            }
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
            TopBarAction::OpenRecent(path) => self.open_recent_entry(ctx, path),
            TopBarAction::ClearRecentFiles => self.clear_recent_files(),
            TopBarAction::CheckForUpdates => self.trigger_manual_update_check(ctx),
            TopBarAction::OpenAvailableUpdate => {
                if let Some(m) = self.available_update.clone() {
                    self.update_modal.open = true;
                    if !matches!(
                        self.update_modal.phase,
                        UpdatePhase::Downloading { .. } | UpdatePhase::ReadyToInstall { .. }
                    ) {
                        self.update_modal.phase = UpdatePhase::Available(m);
                    }
                } else {
                    self.trigger_manual_update_check(ctx);
                }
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
                self.waveforms.clear();
                self.last_waveform_req = None;
                self.coordinator.clear_waveform_cache();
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
            TransportAction::ZoomBy(factor) => {
                self.timeline.zoom_by_anchored(factor, dur, effective_t);
            }
        }
    }

    fn split_selected(&mut self) {
        let dur = self.duration();
        let effective_t = self.timeline.effective_time(self.playback.time_pos);
        let snapped = self.snap_cut_start(effective_t);
        if let Err(e) = self.session.split_at_playhead(snapped, dur, false, &[]) {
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
            self.timeline.ensure_time_visible(s, dur);
            if let Some(mpv) = self.mpv.as_mut() {
                mpv.seek_exact(s);
                mpv.set_paused(false);
            }
        }
    }

    fn preview_all(&mut self) {
        let dur = self.duration();
        if let Some(first_start) = self.session.queue_preview_all(dur) {
            self.timeline.ensure_time_visible(first_start, dur);
            if let Some(mpv) = self.mpv.as_mut() {
                mpv.seek_exact(first_start);
                mpv.set_paused(false);
            }
        }
    }

    fn take_quick_snapshot(&mut self) {
        let dir = self.settings.resolved_snapshot_dir();
        if let Err(e) = probe_dir_writable(&dir) {
            self.set_status_toast(format!("Snapshot folder is not writable: {e}"));
            return;
        }
        let Some(mpv) = &self.mpv else {
            return;
        };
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
        let paired = self
            .session
            .export_ranges_with_names(media.duration, self.export_modal.export_checked_only);
        let (ranges, segment_names): (Vec<(f64, f64)>, Vec<String>) = paired
            .into_iter()
            .map(|(s, e, name)| ((s, e), name))
            .unzip();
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
        self.keyframe_index.replace(media.keyframes.clone());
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
        self.recovery_modal_open = false;
        self.recovery_candidate = None;
        self.trim_focus_pinned = false;
        self.trim_focus_auto = false;
        self.active_trim_target = None;
        self.play_around = None;
        self.timeline.set_demo_trim_drag(None);
    }

    pub fn set_demo_trim_focus(
        &mut self,
        pinned: bool,
        side: TrimFocusSide,
        origin_sec: f64,
        play_around: bool,
        local_frames: Vec<FrameMeta>,
        anchor_tex: Option<egui::TextureHandle>,
    ) {
        self.trim_focus_pinned = pinned;
        self.trim_focus_auto = false;
        self.trim_focus_side = side;
        self.trim_focus_origin_sec = origin_sec;
        self.local_frames = local_frames;
        self.anchor_texture = anchor_tex;
        self.play_around = if play_around {
            Some(PlayAroundLoop {
                cut_sec: self.playback.time_pos,
                pre_sec: 2.0,
                post_sec: 2.0,
                intermission_until: None,
            })
        } else {
            None
        };
    }

    pub fn set_demo_trim_drag(
        &mut self,
        is_start: bool,
        origin_sec: f64,
        live_sec: f64,
        hit_limit: bool,
    ) {
        let Some(seg) = self.session.segments().first().cloned() else {
            return;
        };
        let (s, e) = if is_start {
            (live_sec, seg.end_sec)
        } else {
            (seg.start_sec, live_sec)
        };
        self.trim_focus_auto = true;
        self.trim_focus_origin_sec = origin_sec;
        self.trim_focus_side = if is_start {
            TrimFocusSide::Incoming
        } else {
            TrimFocusSide::Outgoing
        };
        self.active_trim_target = Some((seg.uid.clone(), is_start));
        self.timeline
            .set_demo_trim_drag(Some((seg.uid, is_start, s, e, origin_sec, hit_limit)));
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
            || self.scene_detect_modal.open
            || self.progress_modal.open
            || self.update_modal.open
            || self.about_open
            || self.confirm_close_open
            || self.recovery_modal_open
    }
}

impl eframe::App for VmaxCutApp {
    fn on_exit(&mut self, gl: Option<&glow::Context>) {
        if !self.session.is_dirty() || self.allow_close {
            clear_recovery_file();
        }
        self.coordinator.cancel_all();
        if let (Some(renderer), Some(gl)) = (&self.gl_renderer, gl)
            && let Ok(mut guard) = renderer.lock()
        {
            guard.destroy(gl);
        }
        if let (Some(renderer), Some(gl)) = (&self.anchor_gl_renderer, gl)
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

        self.drain_coordinator_events(ctx);

        if self.demo_frame.is_none() {
            if let Some(mpv) = self.mpv.as_mut() {
                mpv.flush_pending_scrub();
                self.playback = mpv.poll_snapshot();
                if !self.playback.paused {
                    ctx.request_repaint_after(Duration::from_millis(16));
                }
            }
            if let Some(ampv) = self.anchor_mpv.as_mut() {
                ampv.flush_pending_scrub();
                let _ = ampv.poll_snapshot();
            }
        }
        if self.timeline.is_dragging() {
            self.last_drag_activity = Some(Instant::now());
        }
        self.tick_playback_queue();
        self.tick_play_around(ctx);
        let cur_fps = self.active_fps();
        let cur_eff = self.timeline.effective_time(self.playback.time_pos);
        self.maybe_refresh_precision_data(ctx, cur_eff, cur_fps);

        self.drain_file_dialogs(ctx);
        self.drain_update_events();
        self.tick_autosave_and_recovery(ctx);
        self.sync_window_title(ctx);

        // Drag-and-drop source video or project JSON
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(path) = dropped.into_iter().find_map(|f| f.path) {
            self.request_open_path(ctx, path);
        }

        // Gate editor shortcuts behind popup & modal layers so Escape only closes the
        // innermost open layer: dropdown/popover -> focused input -> modal -> editor.
        let popup_open = ctx.memory(|m| m.any_popup_open());
        if self.any_modal_open() {
            if !popup_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                if ctx.wants_keyboard_input() {
                    if let Some(focused_id) = ctx.memory(|m| m.focused()) {
                        ctx.memory_mut(|m| m.surrender_focus(focused_id));
                    }
                } else {
                    self.export_modal.open = false;
                    self.prefs_modal.open = false;
                    self.scene_detect_modal.open = false;
                    self.about_open = false;
                    self.confirm_close_open = false;
                    if self.recovery_modal_open {
                        self.recovery_modal_open = false;
                        self.recovery_candidate = None;
                        clear_recovery_file();
                    }
                    self.pending_open_path = None;
                    self.pending_update_installer = None;
                    if !self.progress_modal.running {
                        self.progress_modal.open = false;
                    }
                    if !matches!(
                        self.update_modal.phase,
                        UpdatePhase::Checking | UpdatePhase::Downloading { .. }
                    ) {
                        self.update_modal.open = false;
                    }
                }
            }
        } else if !popup_open && let Some(action) = poll_shortcuts(ctx) {
            self.handle_shortcut(ctx, action);
        }

        // Unsaved-changes close guard
        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_close
            && self.session.is_dirty()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending_open_path = None;
            self.pending_update_installer = None;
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

        let modal_open = self.any_modal_open();
        let checked_export_count = if self.session.cut_mode() == CutMode::Cut {
            self.session
                .export_ranges_with_scope(self.duration(), true)
                .len()
        } else {
            self.session.enabled_count()
        };
        let mut viewport_overlay_rect = ctx.screen_rect();

        // 1. Desktop Menu Bar + Slim Context Strip (with non-blocking Tracks popover)
        let top_actions = show_top_bar(
            ctx,
            &TopBarView {
                has_media,
                is_dirty: self.session.is_dirty(),
                project_name: self
                    .session
                    .current_project_path()
                    .and_then(|p| p.file_name())
                    .and_then(|s| s.to_str()),
                can_export,
                cut_mode: self.session.cut_mode(),
                checked_export_count,
                modal_open,
                can_undo: self.session.can_undo(),
                can_redo: self.session.can_redo(),
                selected_count: self.session.selected_count(),
                can_split: has_media
                    && self.session.can_split_at(
                        self.timeline.effective_time(self.playback.time_pos),
                        self.duration(),
                    ),
                sidebar_open: self.sidebar_open,
                show_waveform: self.settings.show_waveform,
                media: self.media.as_deref(),
                source_bytes: self.source_bytes,
                playback_video_width: self.playback.video_width,
                playback_video_height: self.playback.video_height,
                recent_files: &self.resolved_recent_files,
                available_update_version: self
                    .available_update
                    .as_ref()
                    .map(|m| m.version.as_str()),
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
                if modal_open {
                    ui.disable();
                }
                let dur = self.duration();
                let is_playing = has_media && !self.playback.paused;
                let chapters = self
                    .media
                    .as_ref()
                    .map(|m| m.chapters.as_slice())
                    .unwrap_or(&[]);

                let snap_active = self.is_lossless_snap_active();
                let media_kfs = self
                    .media
                    .as_ref()
                    .map(|m| m.keyframes.as_slice())
                    .unwrap_or(&[]);
                let kfs = self.keyframe_index.effective(media_kfs);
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
                    fps,
                    self.settings.show_waveform,
                    &self.waveforms,
                );
                self.maybe_request_viewport_keyframes(ctx);
                self.maybe_request_viewport_waveform(ctx);
                for act in tl_actions {
                    match act {
                        TimelineAction::PausePlayback => {
                            if let Some(mpv) = self.mpv.as_mut() {
                                mpv.set_paused(true);
                            }
                        }
                        TimelineAction::SeekScrub {
                            time_sec,
                            exact_intra_gop,
                        } => {
                            self.last_drag_activity = Some(Instant::now());
                            if let Some(mpv) = self.mpv.as_mut() {
                                mpv.seek_scrub_throttled(time_sec, exact_intra_gop);
                            }
                            self.sync_anchor_scrub(time_sec, fps, exact_intra_gop);
                        }
                        TimelineAction::SeekExact(t) => {
                            self.seek_manual_exact(t, false);
                            self.sync_anchor_exact(t, fps);
                        }
                        TimelineAction::SelectSegment {
                            uid,
                            additive,
                            range,
                        } => {
                            self.session.select_segment(&uid, additive, range);
                        }
                        TimelineAction::TrimDragStarted {
                            uid,
                            is_start,
                            time_sec,
                        } => {
                            self.trim_focus_auto = true;
                            self.trim_focus_origin_sec = time_sec;
                            self.trim_focus_side = if is_start {
                                TrimFocusSide::Incoming
                            } else {
                                TrimFocusSide::Outgoing
                            };
                            self.active_trim_target = Some((uid, is_start));
                            self.last_anchor_req_sec = None;
                            self.last_drag_activity = Some(Instant::now());
                            self.sync_anchor_exact(time_sec, fps);
                        }
                        TimelineAction::TrimDragEnded => {
                            self.trim_focus_auto = false;
                            if !self.trim_focus_pinned {
                                self.active_trim_target = None;
                            }
                        }
                        TimelineAction::TrimSegment {
                            uid,
                            start_sec,
                            end_sec,
                        } => {
                            let _ = self.session.trim_segment(&uid, start_sec, end_sec);
                        }
                        TimelineAction::ContextMenu(act) => {
                            self.handle_segment_context_action(ctx, act);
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
                    if modal_open {
                        ui.disable();
                    }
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
                        playhead_sec: self.timeline.effective_time(self.playback.time_pos),
                        fps,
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
                            SidebarAction::UncheckVisible(uids) => {
                                let _ = self.session.disable_segments(&uids);
                            }
                            SidebarAction::ImportChapters => self.import_chapters(),
                            SidebarAction::JumpTo(t) => {
                                self.jump_to_segment_boundary(t);
                            }
                            SidebarAction::PlaySegment(uid) => self.play_segment(&uid),
                            SidebarAction::ToggleSelectedEnabled => {
                                let _ = self.session.toggle_selected_enabled();
                            }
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
                                let effective_t =
                                    self.timeline.effective_time(self.playback.time_pos);
                                let t = self.snap_cut_start(effective_t);
                                let _ = self.session.pin_start_to_playhead(&uid, t);
                            }
                            SidebarAction::PinEndToPlayhead(uid) => {
                                let effective_t =
                                    self.timeline.effective_time(self.playback.time_pos);
                                let _ = self.session.pin_end_to_playhead(
                                    &uid,
                                    effective_t,
                                    self.duration(),
                                );
                            }
                            SidebarAction::ContextMenu(act) => {
                                self.handle_segment_context_action(ctx, act);
                            }
                        }
                    }
                });
        }

        // 4. Central Video Viewport + Integrated 36 px Player Strip
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG_CANVAS))
            .show(ctx, |ui| {
                if modal_open {
                    ui.disable();
                }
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
                let frame_step = 1.0 / fps.max(1.0);
                let (outgoing_sec, incoming_sec) = match self.trim_focus_side {
                    TrimFocusSide::Outgoing => (
                        effective_t,
                        (effective_t + frame_step).min(dur.max(effective_t)),
                    ),
                    TrimFocusSide::Incoming => ((effective_t - frame_step).max(0.0), effective_t),
                };
                let delta_frames =
                    ((effective_t - self.trim_focus_origin_sec) * fps).round() as i64;
                viewport_overlay_rect = ui.available_rect_before_wrap();
                let trim_context_label = if let Some(uid) = self.session.first_selected_uid()
                    && let Some(seg) = self.session.get_segment(uid)
                {
                    let name = if seg.name.trim().is_empty() {
                        "Untitled segment"
                    } else {
                        seg.name.as_str()
                    };
                    format!("2-UP TRIM FOCUS · {name}")
                } else {
                    "2-UP TRIM FOCUS · PLAYHEAD CUT".to_string()
                };
                let next_kf_sec = self
                    .local_frames
                    .iter()
                    .find(|f| f.is_keyframe && f.pts_sec > outgoing_sec + 0.005)
                    .map(|f| f.pts_sec);
                let trim_view = if self.is_trim_focus_active() && has_media {
                    Some(TrimFocusView {
                        active_side: self.trim_focus_side,
                        context_label: &trim_context_label,
                        outgoing_sec,
                        incoming_sec,
                        fps,
                        delta_frames,
                        outgoing_type: self.lookup_frame_type(outgoing_sec, fps),
                        incoming_type: self.lookup_frame_type(incoming_sec, fps),
                        is_lossless_copy: self.export_modal.video_mode
                            == crate::core::models::ExportMode::Copy,
                        snap_enabled: self.settings.snap_keyframes,
                        play_around_active: self.play_around.is_some(),
                        live_texture: None,
                        anchor_texture: self.anchor_texture.as_ref(),
                        anchor_gl_renderer: self.anchor_gl_renderer.as_ref(),
                        next_keyframe_sec: next_kf_sec,
                    })
                } else {
                    None
                };
                match show_viewport(
                    ui,
                    has_media,
                    self.gl_renderer.as_ref(),
                    self.brand_lockup.as_ref(),
                    self.demo_frame.as_ref(),
                    self.session.pending_in(),
                    is_hovering_files,
                    trim_view.as_ref(),
                    &self.resolved_recent_files,
                ) {
                    ViewportAction::OpenVideoDialog => {
                        self.spawn_file_dialog(ctx, || {
                            FileDialogResult::OpenFile(rfd::FileDialog::new().pick_file())
                        });
                    }
                    ViewportAction::OpenRecent(path) => self.open_recent_entry(ctx, path),
                    ViewportAction::TogglePlay => {
                        self.handle_shortcut(ctx, ShortcutAction::TogglePlay);
                    }
                    ViewportAction::TrimNudge(n) => self.nudge_frames(n),
                    ViewportAction::PlayAroundCut => {
                        self.handle_shortcut(ctx, ShortcutAction::PlayAroundCut);
                    }
                    ViewportAction::SnapToKeyframe => {
                        self.handle_shortcut(ctx, ShortcutAction::PrevKeyframe);
                    }
                    ViewportAction::FlipTrimSide => {
                        self.handle_shortcut(ctx, ShortcutAction::FlipTrimSide);
                    }
                    ViewportAction::ExitTrimFocus => {
                        self.trim_focus_pinned = false;
                        self.trim_focus_auto = false;
                        self.active_trim_target = None;
                        self.play_around = None;
                    }
                    ViewportAction::None => {}
                }
            });

        // 4b. Non-blocking floating overlays anchored inside the video viewport on Order::Middle
        // (rendered before modals/backdrop so they never paint over open dialogs or top chrome)
        let mut overlay_y = viewport_overlay_rect.top()
            + if self.is_trim_focus_active() && has_media {
                42.0
            } else {
                10.0
            };
        let overlay_cx = viewport_overlay_rect.center().x;
        if self.demo_frame.is_none()
            && let Some(set_at) = self.status_toast_at
        {
            let ttl = Duration::from_secs(4);
            let elapsed = set_at.elapsed();
            if elapsed < ttl && !self.status_toast.is_empty() {
                let mut dismiss = false;
                let toast_resp = egui::Area::new(egui::Id::new("vmax_status_toast"))
                    .pivot(egui::Align2::CENTER_TOP)
                    .fixed_pos(egui::pos2(overlay_cx, overlay_y))
                    .order(egui::Order::Middle)
                    .interactable(!modal_open)
                    .constrain_to(viewport_overlay_rect)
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
                                        egui::Vec2::splat(theme::BTN_H_SM),
                                        true,
                                        "Dismiss notification",
                                        None,
                                    )
                                    .clicked()
                                    {
                                        dismiss = true;
                                    }
                                });
                            });
                    });
                overlay_y += toast_resp.response.rect.height() + 8.0;
                if dismiss {
                    self.status_toast_at = None;
                } else {
                    ctx.request_repaint_after(ttl.saturating_sub(elapsed));
                }
            } else {
                self.status_toast_at = None;
            }
        }
        if let Some((kind, frac)) = self.active_detection
            && self.demo_frame.is_none()
        {
            let mut cancel_det = false;
            let pct = (frac.clamp(0.0, 1.0) * 100.0).round() as u8;
            let status_txt = if pct > 0 {
                format!("Detecting {}... {}%", kind.label_lower(), pct)
            } else {
                format!("Detecting {}...", kind.label_lower())
            };
            egui::Area::new(egui::Id::new("vmax_detection_pill"))
                .pivot(egui::Align2::CENTER_TOP)
                .fixed_pos(egui::pos2(overlay_cx, overlay_y))
                .order(egui::Order::Middle)
                .interactable(!modal_open)
                .constrain_to(viewport_overlay_rect)
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(theme::BG_ELEVATED)
                        .stroke(egui::Stroke::new(1.0_f32, theme::ACCENT))
                        .corner_radius(egui::CornerRadius::same(theme::RADIUS_MD))
                        .inner_margin(egui::Margin::symmetric(12, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(&status_txt)
                                        .size(12.5)
                                        .color(theme::TEXT_PRIMARY),
                                );
                                if theme::tonal_button(ui, "Cancel", theme::BTN_H_SM).clicked() {
                                    cancel_det = true;
                                }
                            });
                        });
                });
            if cancel_det {
                self.coordinator.cancel_content_detection();
                self.active_detection = None;
                self.set_status_toast(format!("Canceled {} detection", kind.label_lower()));
            }
        }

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
                ExportDialogOutcome::BrowseOutputDir => {
                    self.spawn_file_dialog(ctx, || {
                        FileDialogResult::ExportOutputDir(rfd::FileDialog::new().pick_folder())
                    });
                }
                ExportDialogOutcome::SetOutputDir(dir) => {
                    self.apply_export_output_dir(dir);
                }
                ExportDialogOutcome::UseSourceDir => {
                    self.settings.output_dir_mode = OutputDirMode::SameAsSource;
                    self.export_modal.output_dir.clear();
                    if let Err(e) = save_settings(&self.settings) {
                        self.set_status_toast(format!("Could not save settings: {e}"));
                    }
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

        match show_scene_detect_dialog(ctx, &mut self.scene_detect_modal) {
            SceneDetectDialogOutcome::None => {}
            SceneDetectDialogOutcome::Run {
                settings,
                remember_defaults,
            } => {
                if remember_defaults {
                    self.settings.scene_detect = settings.clone();
                    if let Err(e) = save_settings(&self.settings) {
                        self.set_status_toast(format!("Could not save settings: {e}"));
                    }
                }
                if let Some(path) = self.current_video_path.clone() {
                    let dur = self.duration();
                    let (src_width, src_height, fps, keyframes) = match self.media.as_deref() {
                        Some(m) => (m.width, m.height, m.avg_fps, m.keyframes.clone()),
                        None => (
                            self.playback.video_width,
                            self.playback.video_height,
                            self.active_fps(),
                            Vec::new(),
                        ),
                    };
                    self.last_detect_replace = settings.replace_previous;
                    self.active_detection = Some((DetectionKind::SceneCuts, 0.0));
                    self.coordinator.request_scene_detection(
                        path,
                        dur,
                        SceneDetectParams {
                            settings,
                            src_width,
                            src_height,
                            fps,
                            keyframes,
                        },
                        ctx.clone(),
                    );
                }
            }
        }

        match show_preferences_dialog(ctx, &mut self.prefs_modal) {
            PreferencesDialogOutcome::None => {}
            PreferencesDialogOutcome::Save(updated_settings) => {
                self.settings = updated_settings;
                self.export_modal.apply_settings(&self.settings);
                match save_settings(&self.settings) {
                    Ok(()) => self.set_status_toast("Settings saved."),
                    Err(e) => self.set_status_toast(format!("Could not save settings: {e}")),
                }
            }
            PreferencesDialogOutcome::BrowseDefaultOutputDir => {
                self.spawn_file_dialog(ctx, || {
                    FileDialogResult::PrefsOutputDir(rfd::FileDialog::new().pick_folder())
                });
            }
            PreferencesDialogOutcome::BrowseSnapshotDir => {
                self.spawn_file_dialog(ctx, || {
                    FileDialogResult::PrefsSnapshotDir(rfd::FileDialog::new().pick_folder())
                });
            }
        }

        if show_export_progress_dialog(ctx, &mut self.progress_modal) {
            self.coordinator.cancel_export();
            self.progress_modal.status = "Canceling export...".to_string();
        }

        show_about_dialog(ctx, &mut self.about_open, self.brand_lockup.as_ref());

        match show_update_dialog(ctx, &mut self.update_modal) {
            UpdateDialogOutcome::None => {}
            UpdateDialogOutcome::CheckNow => self.trigger_manual_update_check(ctx),
            UpdateDialogOutcome::StartDownload(manifest) => {
                if let Some(asset) = manifest.windows_x64_installer.clone() {
                    let cancel = Arc::new(AtomicBool::new(false));
                    self.update_cancel = Some(cancel.clone());
                    self.update_modal.phase = UpdatePhase::Downloading {
                        manifest: manifest.clone(),
                        downloaded_bytes: 0,
                        total_bytes: (asset.size_bytes > 0).then_some(asset.size_bytes),
                    };
                    spawn_installer_download(
                        manifest.version,
                        asset,
                        cancel,
                        self.update_tx.clone(),
                        ctx.clone(),
                    );
                }
            }
            UpdateDialogOutcome::CancelDownload => {
                if let Some(cancel) = &self.update_cancel {
                    cancel.store(true, Ordering::Release);
                }
            }
            UpdateDialogOutcome::InstallNow(installer_path) => {
                if self.session.is_dirty() {
                    self.pending_open_path = None;
                    self.pending_update_installer = Some(installer_path);
                    self.update_modal.open = false;
                    self.confirm_close_open = true;
                } else {
                    self.launch_update_installer_and_exit(ctx, &installer_path);
                }
            }
            UpdateDialogOutcome::SkipVersion(ver) => {
                self.ui_state.skipped_update_version = ver.clone();
                self.available_update = None;
                let _ = save_ui_state(&self.ui_state);
                self.set_status_toast(format!("Skipped update notification for v{ver}."));
            }
            UpdateDialogOutcome::OpenUrl(url) => match validate_github_release_url(&url) {
                Ok(safe_url) => {
                    if let Err(e) = open::that(safe_url) {
                        self.set_status_toast(format!("Could not open browser: {e}"));
                    }
                }
                Err(err) => self.set_status_toast(err),
            },
        }

        let pending_label = if self.pending_open_path.is_some() {
            "opening another file"
        } else if self.pending_update_installer.is_some() {
            "installing the update"
        } else {
            "closing VMAX Cut"
        };
        match show_unsaved_changes_dialog(ctx, &mut self.confirm_close_open, pending_label) {
            UnsavedChangesOutcome::SaveAndClose => {
                let post = if let Some(next_path) = self.pending_open_path.take() {
                    PendingPostSave::OpenPath(next_path)
                } else if let Some(installer_path) = self.pending_update_installer.take() {
                    PendingPostSave::InstallUpdate(installer_path)
                } else {
                    PendingPostSave::CloseWindow
                };
                self.request_save_project(ctx, false, Some(post));
            }
            UnsavedChangesOutcome::DiscardAndClose => {
                clear_recovery_file();
                if let Some(next_path) = self.pending_open_path.take() {
                    self.open_path(ctx, next_path);
                } else if let Some(installer_path) = self.pending_update_installer.take() {
                    self.launch_update_installer_and_exit(ctx, &installer_path);
                } else {
                    self.allow_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            UnsavedChangesOutcome::Cancel => {
                self.pending_open_path = None;
                self.pending_update_installer = None;
            }
            UnsavedChangesOutcome::None => {}
        }

        let (rec_video_name, rec_seg_count) = self
            .recovery_candidate
            .as_ref()
            .map(|(_, loaded)| {
                let name = loaded
                    .video_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("source video")
                    .to_string();
                (name, loaded.segments.len())
            })
            .unwrap_or_else(|| ("source video".to_string(), 0));
        match show_recovery_dialog(
            ctx,
            &mut self.recovery_modal_open,
            &rec_video_name,
            rec_seg_count,
        ) {
            RecoveryOutcome::Restore => {
                if let Some((rec_path, _)) = self.recovery_candidate.take() {
                    match self.session.load_recovery_snapshot(&rec_path, 30.0) {
                        Ok(loaded) => {
                            self.pending_project_extras = Some(loaded.extras);
                            let resolved = if loaded.video_exists {
                                Some(loaded.video_path)
                            } else {
                                let missing_name = loaded
                                    .video_path
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("source video");
                                rfd::FileDialog::new()
                                    .set_title(format!("Locate missing video: {missing_name}"))
                                    .pick_file()
                            };
                            if let Some(video_path) = resolved {
                                self.load_video(ctx, video_path, false);
                                self.set_status_toast("Restored unsaved editing session");
                            } else {
                                self.set_status_toast(
                                    "Restored segments, but source video was not found",
                                );
                            }
                        }
                        Err(e) => {
                            clear_recovery_file();
                            self.set_status_toast(e);
                        }
                    }
                }
            }
            RecoveryOutcome::Discard => {
                self.recovery_candidate = None;
                clear_recovery_file();
            }
            RecoveryOutcome::None => {}
        }
    }
}
