//! Pure-Rust domain models using exact `f64` PTS seconds (VFR-safe, never truncated integer frames).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Monotonic generation tag used to discard stale background probe/thumbnail/waveform messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct MediaGenerationId(pub u64);

impl MediaGenerationId {
    pub fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ExportMode {
    #[default]
    Copy,
    SmartCut,
    ReEncode,
    Ffv1,
}

impl ExportMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Copy => "Lossless Copy (Stream Copy)",
            Self::SmartCut => "Smart Cut (Frame-Accurate)",
            Self::ReEncode => "Re-encode / Intermediate",
            Self::Ffv1 => "Archival intermediate (FFV1 MKV)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CutMode {
    #[default]
    Keep,
    Cut,
}

/// Hardware or software H.264 encoder for Re-encode mode (Audit Fix #9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum VideoEncoder {
    #[default]
    Libx264,
    H264Nvenc,
    H264Qsv,
    H264Vaapi,
    H264VideoToolbox,
    ProRes422Hq,
}

impl VideoEncoder {
    pub const ALL: [Self; 6] = [
        Self::Libx264,
        Self::H264Nvenc,
        Self::H264Qsv,
        Self::H264Vaapi,
        Self::H264VideoToolbox,
        Self::ProRes422Hq,
    ];

    pub fn ffmpeg_name(self) -> &'static str {
        match self {
            Self::Libx264 => "libx264",
            Self::H264Nvenc => "h264_nvenc",
            Self::H264Qsv => "h264_qsv",
            Self::H264Vaapi => "h264_vaapi",
            Self::H264VideoToolbox => "h264_videotoolbox",
            Self::ProRes422Hq => "prores_ks",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Libx264 => "H.264 (CPU)",
            Self::H264Nvenc => "H.264 (NVIDIA NVENC)",
            Self::H264Qsv => "H.264 (Intel QuickSync)",
            Self::H264Vaapi => "H.264 (Linux VA-API)",
            Self::H264VideoToolbox => "H.264 (Apple VideoToolbox)",
            Self::ProRes422Hq => "Apple ProRes 422 HQ",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ContainerFormat {
    #[default]
    KeepSource,
    Mkv,
    Mp4,
    Mov,
}

impl ContainerFormat {
    pub const ALL: [Self; 4] = [Self::KeepSource, Self::Mkv, Self::Mp4, Self::Mov];

    pub const fn label(self) -> &'static str {
        match self {
            Self::KeepSource => "Keep source",
            Self::Mkv => "Matroska (.mkv)",
            Self::Mp4 => "MP4 (.mp4)",
            Self::Mov => "QuickTime (.mov)",
        }
    }

    pub const fn extension(self) -> Option<&'static str> {
        match self {
            Self::KeepSource => None,
            Self::Mkv => Some(".mkv"),
            Self::Mp4 => Some(".mp4"),
            Self::Mov => Some(".mov"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AvoidNegativeTs {
    #[default]
    MakeZero,
    Auto,
    Disabled,
}

impl AvoidNegativeTs {
    pub const fn ffmpeg_arg(self) -> &'static str {
        match self {
            Self::MakeZero => "make_zero",
            Self::Auto => "auto",
            Self::Disabled => "disabled",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::MakeZero => "Start at zero",
            Self::Auto => "Automatic",
            Self::Disabled => "Off",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ConflictPolicy {
    #[default]
    AutoRename,
    Overwrite,
}

impl ConflictPolicy {
    pub const ALL: [Self; 2] = [Self::AutoRename, Self::Overwrite];

    pub const fn label(self) -> &'static str {
        match self {
            Self::AutoRename => "Auto-rename (_1, _2)",
            Self::Overwrite => "Overwrite existing file",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum OutputDirMode {
    #[default]
    SameAsSource,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChapterInfo {
    pub title: String,
    pub start_sec: f64,
    pub end_sec: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackInfo {
    pub stream_index: usize,
    pub track_id: usize,
    pub codec_type: String, // "video" | "audio" | "subtitle"
    pub codec_name: String,
    pub language: String,
    pub title: String,
    pub profile: String,
    pub default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaInfo {
    pub path: PathBuf,
    pub duration: f64,
    pub avg_fps: f64,
    pub r_fps: f64,
    pub is_vfr: bool,
    pub width: u32,
    pub height: u32,
    pub video_codec: String,
    pub video_profile: String,
    pub tracks: Vec<TrackInfo>,
    /// Embedded container chapters (MKV/MP4) parsed from headers on open.
    #[serde(default)]
    pub chapters: Vec<ChapterInfo>,
    /// Optional cached keyframe PTS timestamps (empty on Zero-Full-Scan open; queried on demand).
    #[serde(default)]
    pub keyframes: Vec<f64>,
    /// Cached source file size in bytes (populated once during header probe).
    #[serde(default)]
    pub file_size_bytes: Option<u64>,
    /// Exact rational frame rate numerator from `avg_frame_rate` (e.g. `24000` for 23.976).
    #[serde(default)]
    pub avg_fps_num: i64,
    /// Exact rational frame rate denominator from `avg_frame_rate` (e.g. `1001` for 23.976).
    #[serde(default)]
    pub avg_fps_den: i64,
    /// Container initial `start_time` in seconds (may be non-zero on TS/MKV streams).
    #[serde(default)]
    pub start_time_sec: f64,
    /// True when the primary video stream reports B-frame reordering (`has_b_frames > 0`).
    #[serde(default)]
    pub video_has_b_frames: bool,
}

impl MediaInfo {
    pub fn resolution(&self) -> String {
        format!("{}x{}", self.width, self.height)
    }

    pub fn smart_cut_supported(&self) -> bool {
        !(self.video_codec.eq_ignore_ascii_case("vp9")
            && matches!(self.video_profile.as_str(), "Profile 2" | "Profile 3"))
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub uid: String,
    pub start_sec: f64,
    pub end_sec: f64,
    pub color: String,
    pub name: String,
    /// Whether this clip is checked/included for export (Keep Mode) or removal (Cut Mode).
    pub enabled: bool,
    /// True when created by an automatic content detector (protects manual segments on Replace).
    pub auto_detected: bool,
}

impl Segment {
    pub fn new(
        start_sec: f64,
        end_sec: f64,
        color: impl Into<String>,
        name: impl Into<String>,
    ) -> Self {
        let start = start_sec.max(0.0);
        let end = end_sec.max(start);
        let raw_name = name.into();
        let final_name = if raw_name.trim().is_empty() {
            format!("Segment {start:.2}s\u{2013}{end:.2}s")
        } else {
            raw_name
        };
        let uid = Uuid::new_v4().simple().to_string()[..10].to_string();
        Self {
            uid,
            start_sec: start,
            end_sec: end,
            color: color.into(),
            name: final_name,
            enabled: true,
            auto_detected: false,
        }
    }

    pub fn duration(&self) -> f64 {
        (self.end_sec - self.start_sec).max(0.0)
    }

    pub fn to_record(&self) -> SegmentRecord {
        SegmentRecord {
            uid: Some(self.uid.clone()),
            start_sec: Some((self.start_sec * 1_000_000.0).round() / 1_000_000.0),
            end_sec: Some((self.end_sec * 1_000_000.0).round() / 1_000_000.0),
            start_frame: None,
            end_frame: None,
            color: Some(self.color.clone()),
            name: Some(self.name.clone()),
            enabled: self.enabled,
            auto_detected: self.auto_detected,
        }
    }

    /// Load v2 PTS segments or transparently migrate legacy v1 frame-based records.
    pub fn from_record(rec: &SegmentRecord, fallback_fps: f64) -> Result<Self, String> {
        let (start_sec, end_sec) = if let (Some(s), Some(e)) = (rec.start_sec, rec.end_sec) {
            (s, e)
        } else if let (Some(sf), Some(ef)) = (rec.start_frame, rec.end_frame) {
            if fallback_fps <= 0.0 {
                return Err("Legacy v1 frame segment requires a positive fallback_fps.".to_string());
            }
            (sf as f64 / fallback_fps, ef as f64 / fallback_fps)
        } else {
            return Err(
                "Segment record must contain start_sec/end_sec (or start_frame/end_frame with valid FPS)."
                    .to_string(),
            );
        };

        let mut seg = Self::new(
            start_sec,
            end_sec,
            rec.color.clone().unwrap_or_else(|| "#2F5BFF".to_string()),
            rec.name.clone().unwrap_or_default(),
        );
        if let Some(uid) = &rec.uid
            && !uid.trim().is_empty()
        {
            seg.uid = uid.clone();
        }
        seg.enabled = rec.enabled;
        seg.auto_detected = rec.auto_detected;
        Ok(seg)
    }
}

/// JSON-serializable representation compatible with VMAX Cut v2.1.x & legacy v1.x project files.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SegmentRecord {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_sec: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_sec: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_frame: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_frame: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub auto_detected: bool,
}

fn is_false(v: &bool) -> bool {
    !*v
}

pub const PROJECT_EXTENSION: &str = "vmaxcut";

/// Return `true` when `path` has a VMAX Cut project extension (`.vmaxcut` or legacy `.json`).
pub fn is_project_file_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case(PROJECT_EXTENSION) || ext.eq_ignore_ascii_case("json")
        })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProjectEditorState {
    pub playhead_sec: f64,
    pub snap_to_keyframes: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected_audio_track: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected_sub_track: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectExportState {
    pub video_mode: ExportMode,
    pub video_encoder: VideoEncoder,
    pub crf: u8,
    pub export_checked_only: bool,
    pub merge: bool,
    pub autocrop: bool,
    pub snap_to_keyframes: bool,
    pub output_template: String,
    pub lang_priority: Vec<String>,
    pub selected_track_ids: Vec<usize>,
    pub container_format: ContainerFormat,
    pub avoid_negative_ts: AvoidNegativeTs,
    pub mov_faststart: bool,
    pub preserve_metadata: bool,
    pub preserve_chapters: bool,
    pub segments_to_chapters: bool,
    pub conflict_policy: ConflictPolicy,
    pub audio_only: bool,
}

impl Default for ProjectExportState {
    fn default() -> Self {
        Self {
            video_mode: ExportMode::Copy,
            video_encoder: VideoEncoder::Libx264,
            crf: 18,
            export_checked_only: true,
            merge: true,
            autocrop: false,
            snap_to_keyframes: true,
            output_template: "{filename}_cut".to_string(),
            lang_priority: Vec::new(),
            selected_track_ids: Vec::new(),
            container_format: ContainerFormat::KeepSource,
            avoid_negative_ts: AvoidNegativeTs::MakeZero,
            mov_faststart: true,
            preserve_metadata: true,
            preserve_chapters: true,
            segments_to_chapters: false,
            conflict_policy: ConflictPolicy::AutoRename,
            audio_only: false,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProjectExtras {
    pub media_duration_sec: Option<f64>,
    pub editor_state: Option<ProjectEditorState>,
    pub export_settings: Option<ProjectExportState>,
    pub recovery_source_project: Option<PathBuf>,
}

/// Fully validated export job passed to `export_runner` (holds `Arc<MediaInfo>` to prevent double-probing).
#[derive(Debug, Clone)]
pub struct ExportJobConfig {
    pub media: Arc<MediaInfo>,
    pub segments: Vec<(f64, f64)>,
    pub segment_names: Vec<String>,
    pub video_mode: ExportMode,
    pub video_encoder: VideoEncoder,
    pub crf: u8,
    pub merge: bool,
    pub autocrop: bool,
    pub output_template: String,
    pub output_file: Option<PathBuf>,
    pub output_dir: Option<PathBuf>,
    pub selected_track_ids: Vec<usize>,
    pub lang_priority: Vec<String>,
    pub snap_to_keyframes: bool,
    pub container_format: ContainerFormat,
    pub avoid_negative_ts: AvoidNegativeTs,
    pub mov_faststart: bool,
    pub preserve_metadata: bool,
    pub preserve_chapters: bool,
    pub segments_to_chapters: bool,
    pub conflict_policy: ConflictPolicy,
    pub audio_only: bool,
}
