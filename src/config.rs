//! Application paths, portable-mode detection, OS cache dirs, versioned atomic settings, and UI state.

use std::env;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::core::models::{
    AvoidNegativeTs, ConflictPolicy, ContainerFormat, ExportMode, OutputDirMode, VideoEncoder,
};

pub const APP_NAME: &str = "VMAX Cut";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const APP_SLUG: &str = "vmax-cut";
pub const PROJECT_SCHEMA_VERSION: u32 = 2;
pub const SETTINGS_SCHEMA_VERSION: u32 = 1;

/// Timeline auto-scroll behavior during playback (Paged Follow per GLOSSARY.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TimelineScrollMode {
    /// Advance to the next page when the playhead nears the right edge.
    #[default]
    Page,
    /// Keep the playhead centered while clips scroll smoothly underneath.
    Smooth,
    /// Never auto-scroll during playback.
    Off,
}

/// Workspace layout presets used by automation harnesses and panel toggles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WorkspaceLayoutMode {
    #[default]
    Standard,
    Focus,
    Triage,
}

/// Persistent user preferences saved atomically as schema-versioned JSON in the OS config directory
/// (or beside the executable in portable mode).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub schema_version: u32,
    pub snap_keyframes: bool,
    pub default_export_mode: ExportMode,
    pub output_dir_mode: OutputDirMode,
    pub default_output_dir: String,
    pub quick_snapshot_dir: String,
    pub default_container: ContainerFormat,
    pub default_separate_export: bool,
    pub avoid_negative_ts: AvoidNegativeTs,
    pub mov_faststart: bool,
    pub preserve_metadata: bool,
    pub preserve_chapters: bool,
    pub conflict_policy: ConflictPolicy,
    pub lang_priority: Vec<String>,
    pub default_encoder: VideoEncoder,
    pub default_crf: u8,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            snap_keyframes: true,
            default_export_mode: ExportMode::Copy,
            output_dir_mode: OutputDirMode::SameAsSource,
            default_output_dir: default_output_dir().to_string_lossy().into_owned(),
            quick_snapshot_dir: default_snapshot_dir().to_string_lossy().into_owned(),
            default_container: ContainerFormat::KeepSource,
            default_separate_export: true,
            avoid_negative_ts: AvoidNegativeTs::MakeZero,
            mov_faststart: true,
            preserve_metadata: true,
            preserve_chapters: true,
            conflict_policy: ConflictPolicy::AutoRename,
            lang_priority: vec!["eng".to_string(), "jpn".to_string()],
            default_encoder: VideoEncoder::Libx264,
            default_crf: 18,
        }
    }
}

/// Ephemeral workspace UI state stored separately from `settings.json` so panel toggles
/// never rewrite user preferences.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UiState {
    pub sidebar_open: bool,
}

impl Default for UiState {
    fn default() -> Self {
        Self { sidebar_open: true }
    }
}

/// Outcome of loading `settings.json`, carrying a non-blocking warning when a corrupt file
/// had to be quarantined to `.bak`.
#[derive(Debug, Clone)]
pub struct SettingsLoadResult {
    pub settings: AppSettings,
    pub warning: Option<String>,
}

/// Returns the application root directory (executable folder in release/portable, cwd in dev).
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

pub fn ui_state_path() -> PathBuf {
    if is_portable_mode() {
        return app_root().join("vmax-cut-ui-state.json");
    }
    let base = dirs::config_dir().unwrap_or_else(app_root);
    let dir = base.join(APP_SLUG);
    let _ = fs::create_dir_all(&dir);
    dir.join("ui_state.json")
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

fn migrate_settings_value(val: &mut serde_json::Value) {
    if let Some(obj) = val.as_object_mut() {
        let ver = obj
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        if ver < u64::from(SETTINGS_SCHEMA_VERSION) {
            obj.insert(
                "schema_version".to_string(),
                serde_json::Value::from(SETTINGS_SCHEMA_VERSION),
            );
        }
    }
}

fn clamp_settings(settings: &mut AppSettings) {
    settings.schema_version = SETTINGS_SCHEMA_VERSION;
    settings.default_crf = settings.default_crf.clamp(14, 28);
    if settings.default_output_dir.trim().is_empty() {
        settings.default_output_dir = default_output_dir().to_string_lossy().into_owned();
    }
    if settings.quick_snapshot_dir.trim().is_empty() {
        settings.quick_snapshot_dir = default_snapshot_dir().to_string_lossy().into_owned();
    }
}

fn quarantine_corrupt_file(path: &Path) -> Option<PathBuf> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("settings");
    let backup = path.with_file_name(format!("{stem}.corrupt-{ts}.json.bak"));
    fs::rename(path, &backup).ok()?;
    Some(backup)
}

/// Atomic temp-file + `sync_all()` + rename write so crashes never leave a truncated JSON file.
fn atomic_write_string(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("settings.json");
    let tmp_path = path.with_file_name(format!("{file_name}.tmp"));
    {
        let mut file = File::create(&tmp_path)
            .map_err(|e| format!("Failed to create temp config file: {e}"))?;
        file.write_all(content.as_bytes())
            .map_err(|e| format!("Failed to write temp config file: {e}"))?;
        file.sync_all()
            .map_err(|e| format!("Failed to flush temp config file: {e}"))?;
    }
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Failed to replace config file atomically: {err}"));
    }
    Ok(())
}

fn load_settings_from_path(path: &Path) -> SettingsLoadResult {
    let Ok(raw) = fs::read_to_string(path) else {
        let defaults = AppSettings::default();
        if is_portable_mode() {
            let _ = fs::create_dir_all(&defaults.default_output_dir);
            let _ = fs::create_dir_all(&defaults.quick_snapshot_dir);
        }
        return SettingsLoadResult {
            settings: defaults,
            warning: None,
        };
    };

    let parsed = serde_json::from_str::<serde_json::Value>(&raw).and_then(|mut val| {
        migrate_settings_value(&mut val);
        serde_json::from_value::<AppSettings>(val)
    });

    match parsed {
        Ok(mut settings) => {
            clamp_settings(&mut settings);
            SettingsLoadResult {
                settings,
                warning: None,
            }
        }
        Err(_) => {
            let warning = match quarantine_corrupt_file(path) {
                Some(bak) => format!(
                    "Settings file was unreadable — backed up to {} and reset to defaults.",
                    bak.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("settings.corrupt.json.bak")
                ),
                None => "Settings file was unreadable — reset to defaults.".to_string(),
            };
            SettingsLoadResult {
                settings: AppSettings::default(),
                warning: Some(warning),
            }
        }
    }
}

pub fn load_settings_with_status() -> SettingsLoadResult {
    load_settings_from_path(&settings_path())
}

pub fn load_settings() -> AppSettings {
    load_settings_with_status().settings
}

pub fn save_settings(settings: &AppSettings) -> Result<(), String> {
    let mut normalized = settings.clone();
    clamp_settings(&mut normalized);
    let json = serde_json::to_string_pretty(&normalized)
        .map_err(|e| format!("Failed to serialize settings: {e}"))?;
    atomic_write_string(&settings_path(), &json)
}

pub fn load_ui_state() -> UiState {
    let path = ui_state_path();
    let Ok(raw) = fs::read_to_string(&path) else {
        return UiState::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_ui_state(state: &UiState) -> Result<(), String> {
    let json = serde_json::to_string_pretty(state)
        .map_err(|e| format!("Failed to serialize UI state: {e}"))?;
    atomic_write_string(&ui_state_path(), &json)
}

/// Cross-platform folder reveal (works on Windows, macOS, and Linux).
pub fn reveal_in_file_manager(path: &Path) -> Result<(), String> {
    let target = if path.is_file() {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    open::that(target).map_err(|e| format!("Failed to open {}: {e}", target.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_legacy_v0_settings_migration_and_clamping() {
        let dir = env::temp_dir().join(format!("vmax_cut_cfg_migrate_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("settings.json");

        // Includes pruned ADR-0004 keys + out-of-range CRF + no schema_version
        let legacy_json = r#"{
            "hover_scrub": true,
            "workspace_mode": "Triage",
            "sidebar_side": "Left",
            "compact_clip_rows": true,
            "snap_keyframes": false,
            "default_crf": 99,
            "default_separate_export": false
        }"#;
        fs::write(&path, legacy_json).unwrap();

        let res = load_settings_from_path(&path);
        assert!(res.warning.is_none());
        assert_eq!(res.settings.schema_version, SETTINGS_SCHEMA_VERSION);
        assert!(!res.settings.snap_keyframes);
        assert!(!res.settings.default_separate_export);
        assert_eq!(res.settings.default_crf, 28);
        assert_eq!(res.settings.default_export_mode, ExportMode::Copy);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_corrupt_settings_quarantined_to_bak() {
        let dir = env::temp_dir().join(format!("vmax_cut_cfg_corrupt_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("settings.json");
        fs::write(&path, "{ invalid json !!!").unwrap();

        let res = load_settings_from_path(&path);
        assert!(res.warning.is_some());
        assert!(!path.exists(), "corrupt file should be moved aside");
        let has_bak = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().ends_with(".json.bak"));
        assert!(has_bak, "backup .json.bak file must be created");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_atomic_write_roundtrip() {
        let dir = env::temp_dir().join(format!("vmax_cut_cfg_atomic_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("settings.json");

        let mut s = AppSettings::default();
        s.default_export_mode = ExportMode::SmartCut;
        s.default_crf = 20;
        let json = serde_json::to_string_pretty(&s).unwrap();
        atomic_write_string(&path, &json).unwrap();

        let res = load_settings_from_path(&path);
        assert!(res.warning.is_none());
        assert_eq!(res.settings.default_export_mode, ExportMode::SmartCut);
        assert_eq!(res.settings.default_crf, 20);
        assert!(!dir.join("settings.json.tmp").exists());

        let _ = fs::remove_dir_all(&dir);
    }
}
