//! Comprehensive Automated UI Screenshot Capture Dev Tool for VMAX Cut v3.
//!
//! Captures 30 fine-detailed screenshots covering every workspace state, Variant C Top Bar,
//! zoomed keyframe ticks & KF badge, narrow-viewport stress test, all 3 Settings dialog tabs,
//! all Export dialog tiers/tabs/shapes, Progress states (running/done/error), About, and
//! Unsaved Changes — plus generates an interactive-free static `index.html` contact sheet
//! and `manifest.json` inside the output directory.
//!
//! Usage:
//!   cargo run --bin vmax-cut-shots
//!   cargo run --bin vmax-cut-shots -- --out ui_screenshots --quality 92 --width 1360 --height 820
//!   cargo run --bin vmax-cut-shots -- --format png --filter settings
//!   cargo run --bin vmax-cut-shots -- --filter export

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::Arc;

use egui::{ColorImage, Event, TextureOptions, Vec2, ViewportCommand};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};
use serde::Serialize;

use vmax_cut::config::WorkspaceLayoutMode;
use vmax_cut::core::models::{
    ChapterInfo, ConflictPolicy, CutMode, ExportMode, MediaInfo, OutputDirMode, Segment, TrackInfo,
    VideoEncoder,
};
use vmax_cut::engine::probe::{FrameMeta, FrameType};
use vmax_cut::ui::app::VmaxCutApp;
use vmax_cut::ui::dialogs::{ExportTab, PrefsTab};
use vmax_cut::ui::viewport::TrimFocusSide;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ImageFormat {
    Jpeg,
    Png,
}

impl ImageFormat {
    fn ext(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
        }
    }
}

struct ShotArgs {
    out_dir: PathBuf,
    quality: u8,
    width: f32,
    height: f32,
    format: ImageFormat,
    filter: Option<String>,
}

fn parse_args() -> ShotArgs {
    let mut out_dir = PathBuf::from("ui_screenshots");
    let mut quality: u8 = 92;
    let mut width: f32 = 1360.0;
    let mut height: f32 = 820.0;
    let mut format = ImageFormat::Jpeg;
    let mut filter: Option<String> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => {
                if let Some(v) = args.next() {
                    out_dir = PathBuf::from(v);
                }
            }
            "--quality" => {
                if let Some(v) = args.next()
                    && let Ok(q) = v.parse::<u8>()
                {
                    quality = q.clamp(1, 100);
                }
            }
            "--width" => {
                if let Some(v) = args.next()
                    && let Ok(w) = v.parse::<f32>()
                {
                    width = w.max(960.0);
                }
            }
            "--height" => {
                if let Some(v) = args.next()
                    && let Ok(h) = v.parse::<f32>()
                {
                    height = h.max(600.0);
                }
            }
            "--format" => {
                if let Some(v) = args.next() {
                    if v.eq_ignore_ascii_case("png") {
                        format = ImageFormat::Png;
                    } else {
                        format = ImageFormat::Jpeg;
                    }
                }
            }
            "--filter" => {
                if let Some(v) = args.next()
                    && !v.trim().is_empty()
                {
                    filter = Some(v.to_ascii_lowercase());
                }
            }
            _ => {}
        }
    }

    ShotArgs {
        out_dir,
        quality,
        width,
        height,
        format,
        filter,
    }
}

fn build_demo_media() -> (Arc<MediaInfo>, Vec<Segment>, Vec<f32>) {
    // Keyframes every 4.0 seconds (0, 4, 8, ..., 72, ..., 184) so zoomed ticks & KF badge activate cleanly.
    let keyframes: Vec<f64> = (0..=184).step_by(4).map(f64::from).collect();
    let media = Arc::new(MediaInfo {
        path: PathBuf::from("VMAX_Demo_Reel_4K60.mkv"),
        duration: 184.5,
        avg_fps: 59.94,
        r_fps: 60.0,
        is_vfr: false,
        width: 3840,
        height: 2160,
        video_codec: "hevc".to_string(),
        video_profile: "Main 10".to_string(),
        tracks: vec![
            TrackInfo {
                stream_index: 0,
                track_id: 0,
                codec_type: "video".into(),
                codec_name: "hevc".into(),
                language: "und".into(),
                title: "4K Master".into(),
                profile: "Main 10".into(),
                default: true,
            },
            TrackInfo {
                stream_index: 1,
                track_id: 1,
                codec_type: "audio".into(),
                codec_name: "aac".into(),
                language: "eng".into(),
                title: "Stereo Mix".into(),
                profile: "".into(),
                default: true,
            },
            TrackInfo {
                stream_index: 2,
                track_id: 2,
                codec_type: "audio".into(),
                codec_name: "ac3".into(),
                language: "jpn".into(),
                title: "5.1 Surround".into(),
                profile: "".into(),
                default: false,
            },
            TrackInfo {
                stream_index: 3,
                track_id: 3,
                codec_type: "subtitle".into(),
                codec_name: "ass".into(),
                language: "eng".into(),
                title: "English Signs & Dialogue".into(),
                profile: "".into(),
                default: true,
            },
        ],
        chapters: vec![
            ChapterInfo {
                title: "Opening Titles".into(),
                start_sec: 0.0,
                end_sec: 48.0,
            },
            ChapterInfo {
                title: "Hero Sequence".into(),
                start_sec: 48.0,
                end_sec: 122.0,
            },
            ChapterInfo {
                title: "Outro & Credits".into(),
                start_sec: 122.0,
                end_sec: 184.5,
            },
        ],
        keyframes,
        file_size_bytes: Some(2_480_000_000), // 2.5 GB realistic 4K60 master
        avg_fps_num: 60000,
        avg_fps_den: 1001,
        start_time_sec: 0.0,
        video_has_b_frames: false,
    });

    let segments = vec![
        Segment::new(12.000, 48.250, "#2F5BFF", "Cold Open"),
        Segment::new(64.000, 114.800, "#00B4D8", "Hero Sequence"),
        Segment::new(132.000, 171.600, "#22C55E", "End Titles"),
    ];

    let waveform: Vec<f32> = (0..600)
        .map(|i| {
            let f = i as f32;
            ((f * 0.085).sin() * 0.55 + (f * 0.27).sin() * 0.35)
                .abs()
                .min(0.92)
                + 0.08
        })
        .collect();

    (media, segments, waveform)
}

/// Generate a sleek VMAX-styled synthetic 16:9 RGBA frame (gradient + 45-degree accent bars).
fn make_synthetic_frame(width: usize, height: usize, hue_shift: f32) -> ColorImage {
    let mut pixels = vec![0u8; width * height * 4];
    for y in 0..height {
        let fy = y as f32 / height.max(1) as f32;
        for x in 0..width {
            let fx = x as f32 / width.max(1) as f32;
            let t = (fx * 0.65 + fy * 0.35).clamp(0.0, 1.0);
            let (mut r, mut g, mut b) = if hue_shift > 0.6 {
                // Distinct warm amber/copper grade for opposite 2-Up Trim Focus frames
                (
                    (52.0 + 118.0 * t).clamp(0.0, 255.0),
                    (32.0 + 62.0 * t).clamp(0.0, 255.0),
                    (22.0 + 34.0 * (1.0 - t)).clamp(0.0, 255.0),
                )
            } else {
                (
                    (14.0 + 34.0 * t + 28.0 * hue_shift).clamp(0.0, 255.0),
                    (18.0 + 52.0 * t + 20.0 * (1.0 - hue_shift)).clamp(0.0, 255.0),
                    (36.0 + 135.0 * t).clamp(0.0, 255.0),
                )
            };

            if ((x + y) % 56) < 2 {
                r = (r + 22.0).min(255.0);
                g = (g + 26.0).min(255.0);
                b = (b + 38.0).min(255.0);
            }

            let idx = (y * width + x) * 4;
            pixels[idx] = r as u8;
            pixels[idx + 1] = g as u8;
            pixels[idx + 2] = b as u8;
            pixels[idx + 3] = 255;
        }
    }
    ColorImage::from_rgba_unmultiplied([width, height], &pixels)
}

#[derive(Clone, Copy)]
enum CaptureStep {
    // A. Main Workspace & Layout States (01-09)
    EmptyState,
    EditorKeepMode,
    EditorCutMode,
    EditorZoomedKeyframes,
    SidebarCollapsed,
    BatchSelection,
    SidebarFiltered,
    TransportMuted2x,
    NarrowViewport1024,

    // B. Settings Dialog (10-13)
    SettingsTab1Source,
    SettingsTab1Custom,
    SettingsTab2ExportRemux,
    SettingsTab3EditingStorage,

    // C. Export Dialog (14-21)
    ExportTier1LosslessCopy,
    ExportTier2SmartCut,
    ExportTier3ReencodeNvenc,
    ExportTier4ArchivalFfv1,
    ExportMergedCustomDir,
    ExportAudioOnly,
    ExportTab2Tracks,
    ExportTab3Advanced,

    // D. Progress, About & Unsaved Changes (22-26)
    ProgressRunning,
    ProgressCompleted,
    ProgressError,
    DialogAboutShortcuts,
    DialogUnsavedChanges,

    // E. 2-Up Trim Focus & Pro Timeline Trim-Drag Feedback (27-30)
    TrimFocus2UpOutgoing,
    TrimFocus2UpIncoming,
    TimelineTrimDragActive,
    TimelineTrimDragLimit,
}

impl CaptureStep {
    const ALL: [Self; 30] = [
        Self::EmptyState,
        Self::EditorKeepMode,
        Self::EditorCutMode,
        Self::EditorZoomedKeyframes,
        Self::SidebarCollapsed,
        Self::BatchSelection,
        Self::SidebarFiltered,
        Self::TransportMuted2x,
        Self::NarrowViewport1024,
        Self::SettingsTab1Source,
        Self::SettingsTab1Custom,
        Self::SettingsTab2ExportRemux,
        Self::SettingsTab3EditingStorage,
        Self::ExportTier1LosslessCopy,
        Self::ExportTier2SmartCut,
        Self::ExportTier3ReencodeNvenc,
        Self::ExportTier4ArchivalFfv1,
        Self::ExportMergedCustomDir,
        Self::ExportAudioOnly,
        Self::ExportTab2Tracks,
        Self::ExportTab3Advanced,
        Self::ProgressRunning,
        Self::ProgressCompleted,
        Self::ProgressError,
        Self::DialogAboutShortcuts,
        Self::DialogUnsavedChanges,
        Self::TrimFocus2UpOutgoing,
        Self::TrimFocus2UpIncoming,
        Self::TimelineTrimDragActive,
        Self::TimelineTrimDragLimit,
    ];

    fn stem(self) -> &'static str {
        match self {
            Self::EmptyState => "01_main_empty_state",
            Self::EditorKeepMode => "02_main_editor_keep_mode",
            Self::EditorCutMode => "03_main_editor_cut_mode",
            Self::EditorZoomedKeyframes => "04_main_editor_zoomed_keyframes",
            Self::SidebarCollapsed => "05_main_sidebar_collapsed",
            Self::BatchSelection => "06_main_batch_selection",
            Self::SidebarFiltered => "07_main_sidebar_filtered",
            Self::TransportMuted2x => "08_main_transport_muted_2x",
            Self::NarrowViewport1024 => "09_main_narrow_1024x700",
            Self::SettingsTab1Source => "10_settings_tab1_defaults_source",
            Self::SettingsTab1Custom => "11_settings_tab1_defaults_custom",
            Self::SettingsTab2ExportRemux => "12_settings_tab2_export_remux",
            Self::SettingsTab3EditingStorage => "13_settings_tab3_editing_storage",
            Self::ExportTier1LosslessCopy => "14_export_tier1_lossless_copy",
            Self::ExportTier2SmartCut => "15_export_tier2_smart_cut",
            Self::ExportTier3ReencodeNvenc => "16_export_tier3_reencode_nvenc",
            Self::ExportTier4ArchivalFfv1 => "17_export_tier4_archival_ffv1",
            Self::ExportMergedCustomDir => "18_export_merged_custom_dir",
            Self::ExportAudioOnly => "19_export_audio_only",
            Self::ExportTab2Tracks => "20_export_tab2_tracks",
            Self::ExportTab3Advanced => "21_export_tab3_advanced",
            Self::ProgressRunning => "22_dialog_export_progress_running",
            Self::ProgressCompleted => "23_dialog_export_progress_done",
            Self::ProgressError => "24_dialog_export_progress_error",
            Self::DialogAboutShortcuts => "25_dialog_about_shortcuts",
            Self::DialogUnsavedChanges => "26_dialog_unsaved_changes",
            Self::TrimFocus2UpOutgoing => "27_trim_2up_focus_outgoing",
            Self::TrimFocus2UpIncoming => "28_trim_2up_focus_incoming",
            Self::TimelineTrimDragActive => "29_timeline_trim_drag_active",
            Self::TimelineTrimDragLimit => "30_timeline_trim_drag_limit",
        }
    }

    fn category(self) -> &'static str {
        match self {
            Self::EmptyState
            | Self::EditorKeepMode
            | Self::EditorCutMode
            | Self::EditorZoomedKeyframes
            | Self::SidebarCollapsed
            | Self::BatchSelection
            | Self::SidebarFiltered
            | Self::TransportMuted2x
            | Self::NarrowViewport1024 => "Workspace & Top Bar",
            Self::SettingsTab1Source
            | Self::SettingsTab1Custom
            | Self::SettingsTab2ExportRemux
            | Self::SettingsTab3EditingStorage => "Settings Dialog (640×460)",
            Self::ExportTier1LosslessCopy
            | Self::ExportTier2SmartCut
            | Self::ExportTier3ReencodeNvenc
            | Self::ExportTier4ArchivalFfv1
            | Self::ExportMergedCustomDir
            | Self::ExportAudioOnly
            | Self::ExportTab2Tracks
            | Self::ExportTab3Advanced => "Export Dialog (3-Column Inspector)",
            Self::ProgressRunning
            | Self::ProgressCompleted
            | Self::ProgressError
            | Self::DialogAboutShortcuts
            | Self::DialogUnsavedChanges => "Progress, About & Confirmations",
            Self::TrimFocus2UpOutgoing
            | Self::TrimFocus2UpIncoming
            | Self::TimelineTrimDragActive
            | Self::TimelineTrimDragLimit => "2-Up Trim Focus & Trim-Drag UX",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::EmptyState => {
                "Landing dropzone, Variant C Top Bar disabled states, empty Segments Panel"
            }
            Self::EditorKeepMode => {
                "Loaded 4K60 HEVC (2.5 GB), Variant C Top Bar, Keep Mode, single segment selected"
            }
            Self::EditorCutMode => {
                "Cut Mode active with inverted segment shading and Cut-mode export summary"
            }
            Self::EditorZoomedKeyframes => {
                "4.5x zoom with keyframe ruler ticks, playhead on keyframe (KF badge active), Mark In pending"
            }
            Self::SidebarCollapsed => {
                "Segments Panel collapsed (Ctrl+B), full-width viewport & timeline, Top Bar Export CTA visible"
            }
            Self::BatchSelection => {
                "All segments selected (Split disabled, Merge enabled, batch selection count active)"
            }
            Self::SidebarFiltered => {
                "Segments Panel search filter active ('Hero') showing narrowed match count"
            }
            Self::TransportMuted2x => {
                "Transport playing at 2.0x speed, audio muted, Keyframe Snap toggled OFF"
            }
            Self::NarrowViewport1024 => {
                "Narrow 1024×700 viewport stress test verifying zero clipping on Variant C Top Bar & Sidebar"
            }
            Self::SettingsTab1Source => {
                "Settings Tab 1 (Defaults & output): Same folder as source, Custom path disabled (zero shift)"
            }
            Self::SettingsTab1Custom => {
                "Settings Tab 1 (Defaults & output): Custom folder, Smart Cut tier, Overwrite policy"
            }
            Self::SettingsTab2ExportRemux => {
                "Settings Tab 2 (Export & remux): Encoder (libx264), CRF, ISO 639-2, -avoid_negative_ts, +faststart"
            }
            Self::SettingsTab3EditingStorage => {
                "Settings Tab 3 (Editing & storage): Keyframe Snap, Schema v1 Atomic JSON, settings.json + Open folder"
            }
            Self::ExportTier1LosslessCopy => {
                "Export Dialog: Tier 1 Lossless Copy, Separate files (3), live manifest & FFmpeg command"
            }
            Self::ExportTier2SmartCut => {
                "Export Dialog: Tier 2 Smart Cut (frame-accurate boundary re-encode)"
            }
            Self::ExportTier3ReencodeNvenc => {
                "Export Dialog: Tier 3 Re-encode with NVIDIA NVENC (h264_nvenc) & CRF 20"
            }
            Self::ExportTier4ArchivalFfv1 => {
                "Export Dialog: Archival intermediate (FFV1) lossless mastering tier"
            }
            Self::ExportMergedCustomDir => {
                "Export Dialog: Merged file (1) layout with Custom output folder active"
            }
            Self::ExportAudioOnly => {
                "Export Dialog: Audio-only extraction mode (stream-copy audio without video)"
            }
            Self::ExportTab2Tracks => {
                "Export Dialog Tab 2 (Tracks): Included streams checklist (HEVC, AAC eng, AC3 jpn, ASS eng)"
            }
            Self::ExportTab3Advanced => {
                "Export Dialog Tab 3 (Advanced): Unified -avoid_negative_ts, +faststart, -map_metadata 0, -map_chapters 0"
            }
            Self::ProgressRunning => {
                "Export Progress modal mid-run at 64% with active segment status"
            }
            Self::ProgressCompleted => {
                "Export Progress modal completed at 100% with finished output paths"
            }
            Self::ProgressError => {
                "Export Progress modal error state with plain-language diagnostic"
            }
            Self::DialogAboutShortcuts => {
                "About VMAX Cut & DaVinci Resolve-aligned keyboard shortcuts modal"
            }
            Self::DialogUnsavedChanges => {
                "Unsaved Changes close-confirmation modal (Save & close / Discard / Cancel)"
            }
            Self::TrimFocus2UpOutgoing => {
                "Layout A 2-Up Trim & Split Viewer (Outgoing LIVE, I-FRM/P-FRM badges, CUT seam, nudge bar)"
            }
            Self::TrimFocus2UpIncoming => {
                "Layout A 2-Up Trim Focus flipped to Incoming side (U) with Play-Around loop active"
            }
            Self::TimelineTrimDragActive => {
                "Active endpoint trim drag: 6 px amber bracket, origin ghost delta band, IN/OUT frame HUD"
            }
            Self::TimelineTrimDragLimit => {
                "Boundary clamp-limit cue: red trim bracket, red guide line, and LIMIT HUD badge"
            }
        }
    }

    fn requires_demo_media(self) -> bool {
        !matches!(self, Self::EmptyState)
    }

    fn custom_viewport_size(self) -> Option<Vec2> {
        match self {
            Self::NarrowViewport1024 => Some(Vec2::new(1024.0, 700.0)),
            _ => None,
        }
    }
}

#[derive(Serialize)]
struct ShotRecord {
    filename: String,
    category: String,
    description: String,
    width: usize,
    height: usize,
    bytes: u64,
}

struct ShotHarnessApp {
    inner: VmaxCutApp,
    args: ShotArgs,
    steps: Vec<CaptureStep>,
    step_idx: usize,
    settle_frames: u8,
    awaiting_screenshot: bool,
    demo_loaded: bool,
    viewport_resized: bool,
    captured: Vec<ShotRecord>,
}

impl ShotHarnessApp {
    fn new(cc: &eframe::CreationContext<'_>, args: ShotArgs) -> Self {
        let _ = fs::create_dir_all(&args.out_dir);
        let steps: Vec<CaptureStep> = CaptureStep::ALL
            .into_iter()
            .filter(|step| {
                args.filter.as_ref().is_none_or(|f| {
                    step.stem().contains(f.as_str())
                        || step.category().to_ascii_lowercase().contains(f.as_str())
                })
            })
            .collect();

        let mut app = Self {
            inner: VmaxCutApp::new(cc, None),
            args,
            steps,
            step_idx: 0,
            settle_frames: 5,
            awaiting_screenshot: false,
            demo_loaded: false,
            viewport_resized: false,
            captured: Vec::new(),
        };
        if let Some(&first) = app.steps.first() {
            app.apply_step(&cc.egui_ctx, first);
        }
        app
    }

    fn ensure_demo_loaded(&mut self, ctx: &egui::Context) {
        if self.demo_loaded {
            return;
        }
        let (media, segments, waveform) = build_demo_media();
        let dur = media.duration;
        let thumbs: Vec<(f64, egui::TextureHandle)> = (0..18)
            .map(|i| {
                let img = make_synthetic_frame(104, 58, i as f32 / 18.0);
                let tex = ctx.load_texture(format!("demo_thumb_{i}"), img, TextureOptions::LINEAR);
                ((i as f64 + 0.5) * (dur / 18.0), tex)
            })
            .collect();
        let preview_tex = ctx.load_texture(
            "demo_viewport_frame",
            make_synthetic_frame(960, 540, 0.28),
            TextureOptions::LINEAR,
        );
        self.inner.load_demo_state(
            media,
            segments,
            waveform,
            thumbs,
            Some(preview_tex),
            78.420,
            "Ready · Instant open",
        );
        self.demo_loaded = true;
    }

    fn apply_step(&mut self, ctx: &egui::Context, step: CaptureStep) {
        self.inner.close_all_modals();

        // Handle narrow viewport resize & restore cleanly
        if let Some(sz) = step.custom_viewport_size() {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(sz));
            self.viewport_resized = true;
            self.settle_frames = 8;
        } else if self.viewport_resized {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(
                self.args.width,
                self.args.height,
            )));
            self.viewport_resized = false;
            self.settle_frames = 8;
        }

        if step.requires_demo_media() {
            self.ensure_demo_loaded(ctx);
            self.inner.set_workspace_mode(WorkspaceLayoutMode::Standard);
            self.inner.set_sidebar_filter("");
            self.inner.set_cut_mode(CutMode::Keep);
            self.inner
                .set_playhead_and_playback(78.420, true, false, 1.0, true);
            self.inner.set_zoom_and_mark(1.0, None);
            self.inner.select_first_demo_clip();
        }

        match step {
            CaptureStep::EmptyState => {}
            CaptureStep::EditorKeepMode => {}
            CaptureStep::EditorCutMode => {
                self.inner.set_cut_mode(CutMode::Cut);
            }
            CaptureStep::EditorZoomedKeyframes => {
                // Playhead at exact 72.0s keyframe + 4.5x zoom (visible span ~41s <= 90s -> keyframe ticks visible!)
                self.inner
                    .set_playhead_and_playback(72.000, true, false, 1.0, true);
                self.inner.set_zoom_and_mark(4.5, Some(68.0));
            }
            CaptureStep::SidebarCollapsed => {
                self.inner.set_workspace_mode(WorkspaceLayoutMode::Focus);
            }
            CaptureStep::BatchSelection => {
                self.inner.select_all_demo_clips();
            }
            CaptureStep::SidebarFiltered => {
                self.inner.set_sidebar_filter("Hero");
            }
            CaptureStep::TransportMuted2x => {
                self.inner
                    .set_playhead_and_playback(84.250, false, true, 2.0, false);
            }
            CaptureStep::NarrowViewport1024 => {
                self.inner.set_cut_mode(CutMode::Keep);
            }
            CaptureStep::SettingsTab1Source => {
                self.inner.open_preferences_tab(
                    PrefsTab::DefaultsOutput,
                    OutputDirMode::SameAsSource,
                    ExportMode::Copy,
                    ConflictPolicy::AutoRename,
                );
            }
            CaptureStep::SettingsTab1Custom => {
                self.inner.open_preferences_tab(
                    PrefsTab::DefaultsOutput,
                    OutputDirMode::Custom,
                    ExportMode::SmartCut,
                    ConflictPolicy::Overwrite,
                );
            }
            CaptureStep::SettingsTab2ExportRemux => {
                self.inner.open_preferences_tab(
                    PrefsTab::ExportRemux,
                    OutputDirMode::SameAsSource,
                    ExportMode::Copy,
                    ConflictPolicy::AutoRename,
                );
            }
            CaptureStep::SettingsTab3EditingStorage => {
                self.inner.open_preferences_tab(
                    PrefsTab::EditingStorage,
                    OutputDirMode::SameAsSource,
                    ExportMode::Copy,
                    ConflictPolicy::AutoRename,
                );
            }
            CaptureStep::ExportTier1LosslessCopy => {
                self.inner.open_export_config(
                    ExportMode::Copy,
                    ExportTab::OutputFormat,
                    VideoEncoder::Libx264,
                    18,
                    false,
                    false,
                    None,
                );
            }
            CaptureStep::ExportTier2SmartCut => {
                self.inner.open_export_config(
                    ExportMode::SmartCut,
                    ExportTab::OutputFormat,
                    VideoEncoder::Libx264,
                    18,
                    false,
                    false,
                    None,
                );
            }
            CaptureStep::ExportTier3ReencodeNvenc => {
                self.inner.open_export_config(
                    ExportMode::ReEncode,
                    ExportTab::OutputFormat,
                    VideoEncoder::H264Nvenc,
                    20,
                    false,
                    false,
                    None,
                );
            }
            CaptureStep::ExportTier4ArchivalFfv1 => {
                self.inner.open_export_config(
                    ExportMode::Ffv1,
                    ExportTab::OutputFormat,
                    VideoEncoder::ProRes422Hq,
                    18,
                    false,
                    false,
                    None,
                );
            }
            CaptureStep::ExportMergedCustomDir => {
                self.inner.open_export_config(
                    ExportMode::Copy,
                    ExportTab::OutputFormat,
                    VideoEncoder::Libx264,
                    18,
                    true,
                    false,
                    Some("D:\\Exports\\VMAX Cut\\Reel"),
                );
            }
            CaptureStep::ExportAudioOnly => {
                self.inner.open_export_config(
                    ExportMode::Copy,
                    ExportTab::OutputFormat,
                    VideoEncoder::Libx264,
                    18,
                    false,
                    true,
                    None,
                );
            }
            CaptureStep::ExportTab2Tracks => {
                self.inner.open_export_config(
                    ExportMode::Copy,
                    ExportTab::Tracks,
                    VideoEncoder::Libx264,
                    18,
                    false,
                    false,
                    None,
                );
            }
            CaptureStep::ExportTab3Advanced => {
                self.inner.open_export_config(
                    ExportMode::Copy,
                    ExportTab::Advanced,
                    VideoEncoder::Libx264,
                    18,
                    true,
                    false,
                    None,
                );
            }
            CaptureStep::ProgressRunning => {
                self.inner.open_progress_state(
                    true,
                    0.64,
                    "Processing segment 2 of 3: Hero Sequence...",
                    Vec::new(),
                    None,
                );
            }
            CaptureStep::ProgressCompleted => {
                self.inner.open_progress_state(
                    false,
                    1.0,
                    "Exported 3 files successfully.",
                    vec![
                        PathBuf::from("VMAX_Demo_Reel_4K60_01_Cold_Open.mkv"),
                        PathBuf::from("VMAX_Demo_Reel_4K60_02_Hero_Sequence.mkv"),
                        PathBuf::from("VMAX_Demo_Reel_4K60_03_End_Titles.mkv"),
                    ],
                    None,
                );
            }
            CaptureStep::ProgressError => {
                self.inner.open_progress_state(
                    false,
                    0.35,
                    "Export failed.",
                    Vec::new(),
                    Some(
                        "Output folder is read-only or out of disk space. Choose another folder in Settings or Export."
                            .to_string(),
                    ),
                );
            }
            CaptureStep::DialogAboutShortcuts => {
                self.inner.open_about_modal();
            }
            CaptureStep::DialogUnsavedChanges => {
                self.inner.open_unsaved_changes_modal();
            }
            CaptureStep::TrimFocus2UpOutgoing => {
                self.inner
                    .set_playhead_and_playback(48.000, true, false, 1.0, true);
                self.inner.set_zoom_and_mark(4.0, None);
                let opp_tex = ctx.load_texture(
                    "demo_trim_opp_outgoing",
                    make_synthetic_frame(640, 360, 0.72),
                    TextureOptions::LINEAR,
                );
                let frames = vec![
                    FrameMeta {
                        pts_sec: 48.000,
                        is_keyframe: true,
                        pict_type: FrameType::I,
                    },
                    FrameMeta {
                        pts_sec: 48.0167,
                        is_keyframe: false,
                        pict_type: FrameType::P,
                    },
                ];
                self.inner.set_demo_trim_focus(
                    true,
                    TrimFocusSide::Outgoing,
                    48.250,
                    false,
                    frames,
                    Some(opp_tex),
                );
            }
            CaptureStep::TrimFocus2UpIncoming => {
                self.inner
                    .set_playhead_and_playback(12.0167, true, false, 1.0, false);
                self.inner.set_zoom_and_mark(4.5, None);
                let opp_tex = ctx.load_texture(
                    "demo_trim_opp_incoming",
                    make_synthetic_frame(640, 360, 0.85),
                    TextureOptions::LINEAR,
                );
                let frames = vec![
                    FrameMeta {
                        pts_sec: 12.000,
                        is_keyframe: true,
                        pict_type: FrameType::I,
                    },
                    FrameMeta {
                        pts_sec: 12.0167,
                        is_keyframe: false,
                        pict_type: FrameType::B,
                    },
                ];
                self.inner.set_demo_trim_focus(
                    true,
                    TrimFocusSide::Incoming,
                    12.000,
                    true,
                    frames,
                    Some(opp_tex),
                );
            }
            CaptureStep::TimelineTrimDragActive => {
                self.inner
                    .set_playhead_and_playback(42.500, true, false, 1.0, true);
                self.inner.set_zoom_and_mark(2.8, None);
                let opp_tex = ctx.load_texture(
                    "demo_trim_opp_drag",
                    make_synthetic_frame(640, 360, 0.68),
                    TextureOptions::LINEAR,
                );
                self.inner.set_demo_trim_focus(
                    false,
                    TrimFocusSide::Outgoing,
                    48.250,
                    false,
                    vec![
                        FrameMeta {
                            pts_sec: 42.500,
                            is_keyframe: false,
                            pict_type: FrameType::P,
                        },
                        FrameMeta {
                            pts_sec: 42.5167,
                            is_keyframe: false,
                            pict_type: FrameType::B,
                        },
                    ],
                    Some(opp_tex),
                );
                self.inner.set_demo_trim_drag(false, 48.250, 42.500, false);
            }
            CaptureStep::TimelineTrimDragLimit => {
                self.inner
                    .set_playhead_and_playback(12.050, true, false, 1.0, false);
                self.inner.set_zoom_and_mark(3.2, None);
                let opp_tex = ctx.load_texture(
                    "demo_trim_opp_limit",
                    make_synthetic_frame(640, 360, 0.90),
                    TextureOptions::LINEAR,
                );
                self.inner.set_demo_trim_focus(
                    false,
                    TrimFocusSide::Outgoing,
                    48.250,
                    false,
                    vec![FrameMeta {
                        pts_sec: 12.050,
                        is_keyframe: false,
                        pict_type: FrameType::P,
                    }],
                    Some(opp_tex),
                );
                self.inner.set_demo_trim_drag(false, 48.250, 12.050, true);
            }
        }
    }

    fn save_shot(&mut self, img: &ColorImage, step: CaptureStep) {
        let [w, h] = img.size;
        let filename = format!("{}.{}", step.stem(), self.args.format.ext());
        let dest = self.args.out_dir.join(&filename);
        let ok = match self.args.format {
            ImageFormat::Jpeg => {
                let mut rgb = Vec::with_capacity(w * h * 3);
                for px in &img.pixels {
                    rgb.push(px.r());
                    rgb.push(px.g());
                    rgb.push(px.b());
                }
                File::create(&dest).ok().is_some_and(|file| {
                    let mut writer = BufWriter::new(file);
                    let mut enc = JpegEncoder::new_with_quality(&mut writer, self.args.quality);
                    enc.encode(&rgb, w as u32, h as u32, ExtendedColorType::Rgb8)
                        .is_ok()
                })
            }
            ImageFormat::Png => {
                let mut rgba = Vec::with_capacity(w * h * 4);
                for px in &img.pixels {
                    rgba.push(px.r());
                    rgba.push(px.g());
                    rgba.push(px.b());
                    rgba.push(px.a());
                }
                File::create(&dest).ok().is_some_and(|file| {
                    let writer = BufWriter::new(file);
                    let enc = PngEncoder::new(writer);
                    enc.write_image(&rgba, w as u32, h as u32, ExtendedColorType::Rgba8)
                        .is_ok()
                })
            }
        };

        if ok {
            let bytes = fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
            self.captured.push(ShotRecord {
                filename,
                category: step.category().to_string(),
                description: step.description().to_string(),
                width: w,
                height: h,
                bytes,
            });
        }
    }

    fn write_gallery_and_manifest(&self) {
        if let Ok(json) = serde_json::to_string_pretty(&self.captured) {
            let _ = fs::write(self.args.out_dir.join("manifest.json"), json);
        }

        let mut html = String::from(
            "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\">\
             <title>VMAX Cut — UI Screenshot Contact Sheet</title>\
             <style>\
             body{margin:0;padding:32px 40px;background:#0D0F14;color:#F1F5F9;font-family:-apple-system,BlinkMacSystemFont,Segoe UI,sans-serif;}\
             h1{margin:0 0 6px;font-size:24px;}\
             .sub{color:#94A3B8;margin:0 0 28px;font-size:14px;}\
             h2{margin:32px 0 14px;padding-top:16px;border-top:1px solid #232836;font-size:17px;color:#60A5FA;}\
             .grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(460px,1fr));gap:20px;}\
             figure{margin:0;background:#141822;border:1px solid #262D3F;border-radius:8px;overflow:hidden;}\
             img{display:block;width:100%;height:auto;background:#090B0F;}\
             figcaption{padding:10px 14px;font-size:13px;line-height:1.45;}\
             .name{font-family:Consolas,monospace;font-weight:600;color:#F8FAFC;}\
             .meta{color:#94A3B8;font-size:12px;margin-top:2px;}\
             .desc{color:#CBD5E1;margin-top:4px;}\
             </style></head><body>",
        );
        html.push_str(&format!(
            "<h1>VMAX Cut v3 — UI Screenshot Contact Sheet</h1>\
             <p class=\"sub\">{} screenshots captured · format: {}</p>",
            self.captured.len(),
            self.args.format.ext().to_ascii_uppercase()
        ));

        let mut last_cat = String::new();
        for rec in &self.captured {
            if rec.category != last_cat {
                if !last_cat.is_empty() {
                    html.push_str("</div>");
                }
                html.push_str(&format!("<h2>{}</h2><div class=\"grid\">", rec.category));
                last_cat = rec.category.clone();
            }
            html.push_str(&format!(
                "<figure><a href=\"{0}\" target=\"_blank\"><img src=\"{0}\" alt=\"{0}\" loading=\"lazy\"></a>\
                 <figcaption><div class=\"name\">{0}</div>\
                 <div class=\"meta\">{1}×{2} · {3:.1} KB</div>\
                 <div class=\"desc\">{4}</div></figcaption></figure>",
                rec.filename,
                rec.width,
                rec.height,
                rec.bytes as f64 / 1024.0,
                rec.description
            ));
        }
        if !last_cat.is_empty() {
            html.push_str("</div>");
        }
        html.push_str("</body></html>");

        let _ = fs::write(self.args.out_dir.join("index.html"), html);
    }
}

impl eframe::App for ShotHarnessApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.steps.is_empty() {
            println!("No screenshot steps matched --filter.");
            let _ = std::io::stdout().flush();
            std::process::exit(0);
        }

        let shot: Option<Arc<ColorImage>> = ctx.input(|i| {
            i.events.iter().find_map(|ev| match ev {
                Event::Screenshot { image, .. } => Some(Arc::clone(image)),
                _ => None,
            })
        });

        if let Some(img) = shot
            && self.awaiting_screenshot
        {
            let step = self.steps[self.step_idx];
            self.save_shot(&img, step);
            self.awaiting_screenshot = false;
            self.step_idx += 1;
            self.settle_frames = 5;

            if self.step_idx >= self.steps.len() {
                self.write_gallery_and_manifest();
                let total_kb: f64 =
                    self.captured.iter().map(|r| r.bytes as f64).sum::<f64>() / 1024.0;
                println!(
                    "\nCaptured {} {} screenshots (total={total_kb:.1} KB):",
                    self.captured.len(),
                    self.args.format.ext().to_ascii_uppercase(),
                );
                for r in &self.captured {
                    println!(
                        "  - {:<38} {}x{}  ({:6.1} KB)",
                        r.filename,
                        r.width,
                        r.height,
                        r.bytes as f64 / 1024.0
                    );
                }
                println!(
                    "\nSaved to: {}\nContact sheet: {}",
                    self.args.out_dir.display(),
                    self.args.out_dir.join("index.html").display()
                );
                let _ = std::io::stdout().flush();
                // Exit directly to avoid Windows Glow/winit OpenGL context teardown crash (0xc0000409).
                std::process::exit(0);
            }
            self.apply_step(ctx, self.steps[self.step_idx]);
        }

        self.inner.update(ctx, frame);

        if !self.awaiting_screenshot && self.step_idx < self.steps.len() {
            if self.settle_frames > 0 {
                self.settle_frames -= 1;
                ctx.request_repaint();
            } else {
                self.awaiting_screenshot = true;
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
            }
        }
    }
}

fn main() -> eframe::Result<()> {
    let args = parse_args();
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_title("VMAX Cut v3 — UI Screenshot Capture")
            .with_inner_size([args.width, args.height])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };

    eframe::run_native(
        "VMAX Cut v3 — UI Screenshot Capture",
        options,
        Box::new(move |cc| Ok(Box::new(ShotHarnessApp::new(cc, args)))),
    )
}
