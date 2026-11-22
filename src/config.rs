//! Application paths, portable-mode detection, `bin/` tool resolution, OS cache dirs, and settings.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::core::models::VideoEncoder;

pub const APP_NAME: &str = "VMAX Cut";
pub const APP_SLUG: &str = "vmax-cut";
pub const PROJECT_SCHEMA_VERSION: u32 = 2;

/// Timeline auto-scroll behavior during playback (matches Premiere Pro / DaVinci Resolve / FCP).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TimelineScrollMode {
    /// Advance to the next page when the playhead nears the right edge (Premiere / Resolve Edit default).
    #[default]
    Page,
    /// Keep the playhead centered while clips scroll smoothly underneath (FCP / Resolve Cut style).
    Smooth,
    /// Never auto-scroll during playback.
    Off,
}

impl TimelineScrollMode {
    pub const ALL: [Self; 3] = [Self::Page, Self::Smooth, Self::Off];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Page => "Paged",
            Self::Smooth => "Smooth",
            Self::Off => "Off",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Page => "Paged",
            Self::Smooth => "Smooth",
            Self::Off => "Off",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Page => Self::Smooth,
            Self::Smooth => Self::Off,
            Self::Off => Self::Page,
        }
    }
}

/// Persistent user preferences saved as JSON in the OS config directory (or next to exe in portable mode).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub hover_scrub: bool,
    pub snap_keyframes: bool,
    pub timeline_scroll_mode: TimelineScrollMode,
    pub default_output_dir: String,
    pub quick_snapshot_dir: String,
    pub lang_priority: Vec<String>,
    pub default_encoder: VideoEncoder,
    pub default_crf: u8,
    pub cache_max_bytes: u64,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            hover_scrub: false,
            snap_keyframes: false,
            timeline_scroll_mode: TimelineScrollMode::Page,
            default_output_dir: default_output_dir().to_string_lossy().into_owned(),
            quick_snapshot_dir: default_snapshot_dir().to_string_lossy().into_owned(),
            lang_priority: vec!["eng".to_string(), "jpn".to_string()],
            default_encoder: VideoEncoder::Libx264,
            default_crf: 18,
            cache_max_bytes: 256 * 1024 * 1024, // 256 MB LRU cap
        }
    }
}

/// Returns the application root directory (executable folder in release/portable, manifest dir in dev).
pub fn app_root() -> PathBuf {
    if let Ok(exe) = env::current_exe()
        && let Some(parent) = exe.parent()
    {
        if parent.join("bin").exists()
            || parent.join("assets").exists()
            || parent.join("portable_mode").exists()
        {
            return parent.to_path_buf();
        }
    }
    env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// Returns true when portable mode is enabled via `VMAX_CUT_PORTABLE=1` or a `portable_mode` sentinel file.
pub fn is_portable_mode() -> bool {
    if env::var("VMAX_CUT_PORTABLE").ok().as_deref() == Some("1") {
        return true;
    }
    app_root().join("portable_mode").exists()
}

/// Returns the OS cache root for thumbnails and waveform peaks (never inside the user's video folder).
pub fn cache_root() -> PathBuf {
    let base = dirs::cache_dir().unwrap_or_else(env::temp_dir);
    let dir = base.join(APP_SLUG);
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn thumbnail_cache_dir() -> PathBuf {
    let dir = cache_root().join("thumbs");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn waveform_cache_dir() -> PathBuf {
    let dir = cache_root().join("waveforms");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn settings_path() -> PathBuf {
    if is_portable_mode() {
        return app_root().join("vmax-cut-settings.json");
    }
    let base = dirs::config_dir().unwrap_or_else(app_root);
    let dir = base.join(APP_SLUG);
    let _ = fs::create_dir_all(&dir);
    dir.join("settings.json")
}

pub fn default_output_dir() -> PathBuf {
    if is_portable_mode() {
        return app_root().join("output");
    }
    dirs::video_dir()
        .unwrap_or_else(|| app_root().join("output"))
        .join("VMAX Cut")
}

pub fn default_snapshot_dir() -> PathBuf {
    if is_portable_mode() {
        return app_root().join("snapshots");
    }
    dirs::picture_dir()
        .unwrap_or_else(|| app_root().join("snapshots"))
        .join("VMAX Cut")
}

pub fn load_settings() -> AppSettings {
    let path = settings_path();
    let Ok(raw) = fs::read_to_string(&path) else {
        let defaults = AppSettings::default();
        if is_portable_mode() {
            let _ = fs::create_dir_all(&defaults.default_output_dir);
            let _ = fs::create_dir_all(&defaults.quick_snapshot_dir);
        }
        return defaults;
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_settings(settings: &AppSettings) -> Result<(), String> {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
    }
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Failed to serialize settings: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("Failed to write settings: {e}"))
}

/// Resolve an external tool binary (`ffmpeg`, `ffprobe`, `mpv`, `smartcut`), preferring bundled `bin/`.
pub fn resolve_tool(tool_name: &str) -> PathBuf {
    let bin_dir = app_root().join("bin");
    #[cfg(windows)]
    {
        if !tool_name.to_ascii_lowercase().ends_with(".exe") {
            let exe = bin_dir.join(format!("{tool_name}.exe"));
            if exe.is_file() {
                return exe;
            }
        }
    }
    let direct = bin_dir.join(tool_name);
    if direct.is_file() {
        return direct;
    }
    PathBuf::from(tool_name)
}

/// Cross-platform folder reveal (Audit Fix #7: works on Windows, macOS, and Linux).
pub fn reveal_in_file_manager(path: &Path) -> Result<(), String> {
    let target = if path.is_file() {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    open::that(target).map_err(|e| format!("Failed to open {}: {e}", target.display()))
}
