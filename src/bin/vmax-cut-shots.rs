//! Automated UI screenshot capture dev tool for VMAX Cut v3 (`cargo run --bin vmax-cut-shots`).
//!
//! Captures 9 quality-90 JPEG screenshots covering all main editor states and dialogs using
//! realistic synthetic 4K60 demo media — no real video file required.
//!
//! Usage:
//!   cargo run --bin vmax-cut-shots
//!   cargo run --bin vmax-cut-shots -- --out ui_screenshots --quality 90 --width 1360 --height 820

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::Arc;

use egui::{ColorImage, Event, TextureOptions, ViewportCommand};
use image::codecs::jpeg::JpegEncoder;

use vmax_cut::config::WorkspaceLayoutMode;
use vmax_cut::core::models::{ChapterInfo, CutMode, ExportMode, MediaInfo, Segment, TrackInfo};
use vmax_cut::ui::app::VmaxCutApp;

struct ShotArgs {
    out_dir: PathBuf,
    quality: u8,
    width: f32,
    height: f32,
}

fn parse_args() -> ShotArgs {
    let mut out_dir = PathBuf::from("ui_screenshots");
    let mut quality: u8 = 90;
    let mut width: f32 = 1360.0;
    let mut height: f32 = 820.0;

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
            _ => {}
        }
    }

    ShotArgs {
        out_dir,
        quality,
        width,
        height,
    }
}

fn build_demo_media() -> (Arc<MediaInfo>, Vec<Segment>, Vec<f32>) {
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
        file_size_bytes: None,
    });

    let segments = vec![
        Segment::new(12.400, 48.250, "#2F5BFF", "Cold Open"),
        Segment::new(63.100, 114.800, "#00B4D8", "Hero Sequence"),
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
            let mut r = (14.0 + 34.0 * t + 28.0 * hue_shift).clamp(0.0, 255.0);
            let mut g = (18.0 + 52.0 * t + 20.0 * (1.0 - hue_shift)).clamp(0.0, 255.0);
            let mut b = (36.0 + 135.0 * t).clamp(0.0, 255.0);

            // Subtle 45-degree VMAX diagonal grid accents
            if ((x + y) % 56) < 2 {
                r = (r + 22.0).min(255.0);
                g = (g + 26.0).min(255.0);
                b = (b + 38.0).min(255.0);
            }
            // Subtle 16:9 cinema vignette toward frame edges
            let _ = (fx, fy);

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
    EmptyState,
    EditorKeepMode,
    EditorCutMode,
    EditorZoomedMark,
    DialogPreferences,
    DialogExportCopy,
    DialogExportReencode,
    DialogExportProgress,
    DialogAbout,
    WorkspaceTriageMode,
    BatchSelectionBar,
}

impl CaptureStep {
    const ALL: [Self; 11] = [
        Self::EmptyState,
        Self::EditorKeepMode,
        Self::EditorCutMode,
        Self::EditorZoomedMark,
        Self::DialogPreferences,
        Self::DialogExportCopy,
        Self::DialogExportReencode,
        Self::DialogExportProgress,
        Self::DialogAbout,
        Self::WorkspaceTriageMode,
        Self::BatchSelectionBar,
    ];

    fn filename(self) -> &'static str {
        match self {
            Self::EmptyState => "01_main_empty_state.jpg",
            Self::EditorKeepMode => "02_main_editor_keep_mode.jpg",
            Self::EditorCutMode => "03_main_editor_cut_mode.jpg",
            Self::EditorZoomedMark => "04_main_editor_zoomed_mark.jpg",
            Self::DialogPreferences => "05_dialog_preferences.jpg",
            Self::DialogExportCopy => "06_dialog_export_copy.jpg",
            Self::DialogExportReencode => "07_dialog_export_reencode.jpg",
            Self::DialogExportProgress => "08_dialog_export_progress.jpg",
            Self::DialogAbout => "09_dialog_about.jpg",
            Self::WorkspaceTriageMode => "10_workspace_triage_mode.jpg",
            Self::BatchSelectionBar => "11_batch_selection_bar.jpg",
        }
    }
}

struct ShotHarnessApp {
    inner: VmaxCutApp,
    args: ShotArgs,
    step_idx: usize,
    settle_frames: u8,
    awaiting_screenshot: bool,
    demo_loaded: bool,
    captured: Vec<(String, usize, usize, u64)>,
}

impl ShotHarnessApp {
    fn new(cc: &eframe::CreationContext<'_>, args: ShotArgs) -> Self {
        let _ = fs::create_dir_all(&args.out_dir);
        Self {
            inner: VmaxCutApp::new(cc, None),
            args,
            step_idx: 0,
            settle_frames: 4,
            awaiting_screenshot: false,
            demo_loaded: false,
            captured: Vec::new(),
        }
    }

    fn apply_step(&mut self, ctx: &egui::Context, step: CaptureStep) {
        self.inner.close_all_modals();
        match step {
            CaptureStep::EmptyState => {}
            CaptureStep::EditorKeepMode => {
                if !self.demo_loaded {
                    let (media, segments, waveform) = build_demo_media();
                    let dur = media.duration;
                    let thumbs: Vec<(f64, egui::TextureHandle)> = (0..18)
                        .map(|i| {
                            let img = make_synthetic_frame(104, 58, i as f32 / 18.0);
                            let tex = ctx.load_texture(
                                format!("demo_thumb_{i}"),
                                img,
                                TextureOptions::LINEAR,
                            );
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
                        "Ready · Header only",
                    );
                    self.demo_loaded = true;
                }
                self.inner.set_cut_mode(CutMode::Keep);
                self.inner.set_zoom_and_mark(1.0, None);
            }
            CaptureStep::EditorCutMode => {
                self.inner.set_cut_mode(CutMode::Cut);
                self.inner.set_zoom_and_mark(1.0, None);
            }
            CaptureStep::EditorZoomedMark => {
                self.inner.set_cut_mode(CutMode::Keep);
                self.inner.set_zoom_and_mark(3.5, Some(72.0));
            }
            CaptureStep::DialogPreferences => {
                self.inner.set_zoom_and_mark(1.0, None);
                self.inner.open_preferences_modal();
            }
            CaptureStep::DialogExportCopy => {
                self.inner.open_export_modal(ExportMode::Copy);
            }
            CaptureStep::DialogExportReencode => {
                self.inner.open_export_modal(ExportMode::ReEncode);
            }
            CaptureStep::DialogExportProgress => {
                self.inner
                    .open_progress_modal(0.64, "Processing segment 2 of 3: Hero Sequence...");
            }
            CaptureStep::DialogAbout => {
                self.inner.open_about_modal();
            }
            CaptureStep::WorkspaceTriageMode => {
                self.inner.set_cut_mode(CutMode::Keep);
                self.inner.set_workspace_mode(WorkspaceLayoutMode::Triage);
            }
            CaptureStep::BatchSelectionBar => {
                self.inner.set_workspace_mode(WorkspaceLayoutMode::Standard);
                self.inner.select_all_demo_clips();
            }
        }
    }

    fn save_jpeg(&mut self, img: &ColorImage, filename: &str) {
        let [w, h] = img.size;
        let mut rgb = Vec::with_capacity(w * h * 3);
        for px in &img.pixels {
            rgb.push(px.r());
            rgb.push(px.g());
            rgb.push(px.b());
        }
        let dest = self.args.out_dir.join(filename);
        if let Ok(file) = File::create(&dest) {
            let mut writer = BufWriter::new(file);
            let mut enc = JpegEncoder::new_with_quality(&mut writer, self.args.quality);
            if enc
                .encode(&rgb, w as u32, h as u32, image::ExtendedColorType::Rgb8)
                .is_ok()
            {
                let bytes = fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
                self.captured.push((filename.to_string(), w, h, bytes));
            }
        }
    }
}

impl eframe::App for ShotHarnessApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // Check if our requested screenshot arrived this frame
        let shot: Option<Arc<ColorImage>> = ctx.input(|i| {
            i.events.iter().find_map(|ev| match ev {
                Event::Screenshot { image, .. } => Some(Arc::clone(image)),
                _ => None,
            })
        });

        if let Some(img) = shot
            && self.awaiting_screenshot
        {
            let step = CaptureStep::ALL[self.step_idx];
            self.save_jpeg(&img, step.filename());
            self.awaiting_screenshot = false;
            self.step_idx += 1;
            self.settle_frames = 4;

            if self.step_idx >= CaptureStep::ALL.len() {
                let total_kb: f64 = self
                    .captured
                    .iter()
                    .map(|(_, _, _, b)| *b as f64)
                    .sum::<f64>()
                    / 1024.0;
                println!(
                    "\nCaptured {} JPEG screenshots (quality={}, total={total_kb:.1} KB):",
                    self.captured.len(),
                    self.args.quality
                );
                for (name, w, h, bytes) in &self.captured {
                    println!(
                        "  - {name:<32} {w}x{h}  ({:6.1} KB)",
                        *bytes as f64 / 1024.0
                    );
                }
                println!("\nSaved to: {}", self.args.out_dir.display());
                let _ = std::io::stdout().flush();
                // Exit directly after flushing all JPEGs to avoid the Windows Glow/winit
                // OpenGL context teardown crash (0xc0000409 STATUS_STACK_BUFFER_OVERRUN).
                std::process::exit(0);
            }
            self.apply_step(ctx, CaptureStep::ALL[self.step_idx]);
        }

        // Render the real VmaxCutApp UI
        self.inner.update(ctx, frame);

        // Wait a few frames for layout/textures to settle, then trigger ViewportCommand::Screenshot
        if !self.awaiting_screenshot && self.step_idx < CaptureStep::ALL.len() {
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
