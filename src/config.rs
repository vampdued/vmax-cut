//! Application paths, unified `data/` portable-mode detection with writability guard,
//! OS cache/temp isolation, crash-safe atomic writes, versioned settings, and UI state.

use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::core::models::{
    AvoidNegativeTs, ConflictPolicy, ContainerFormat, ExportMode, OutputDirMode, VideoEncoder,
};

pub const APP_NAME: &str = "VMAX Cut";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const APP_SLUG: &str = "vmax-cut";
pub const PROJECT_SCHEMA_VERSION: u32 = 3;
pub const SETTINGS_SCHEMA_VERSION: u32 = 1;

/// Prefixes of all intermediate export temp artifacts owned by VMAX Cut.
const EXPORT_TEMP_PREFIXES: [&str; 3] = ["vmax_concat_", "vmax_ch_", "vmax_sc_tmp_"];

static CLI_PORTABLE_FLAG: AtomicBool = AtomicBool::new(false);
static STORAGE_MODE: OnceLock<StorageMode> = OnceLock::new();

/// Resolved storage mode determined once at startup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageMode {
    /// Standard OS locations (`%APPDATA%` / XDG config, `%LOCALAPPDATA%` / XDG cache, `%TEMP%`).
    Installed,
    /// Self-contained portable layout inside `<app_root>/data/`.
    Portable { data_dir: PathBuf },
    /// Portable mode was requested, but `<app_root>/data/` was not writable (e.g. `Program Files`);
    /// safely fell back to standard OS locations.
    PortableFallback {
        requested_dir: PathBuf,
        reason: String,
    },
}

/// Enable portable mode from the `--portable` CLI argument (must be called before first config access).
pub fn enable_portable_cli_flag() {
    CLI_PORTABLE_FLAG.store(true, Ordering::Release);
}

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
/// (or `<app_root>/data/settings.json` in portable mode).
///
/// `default_output_dir` and `quick_snapshot_dir` stay empty (`""`) when using the mode default so
/// portable builds never bake USB drive letters (e.g. `E:\...`) into `settings.json`.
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
    #[serde(default)]
    pub show_waveform: bool,
    pub auto_check_updates: bool,
    #[serde(default)]
    pub auto_save_project: bool,
    #[serde(default)]
    pub scene_detect: SceneDetectSettings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SceneDetectPreset {
    #[default]
    Balanced,
    Sensitive,
    Strict,
    Custom,
}

impl SceneDetectPreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::Balanced => "Balanced",
            Self::Sensitive => "Sensitive (dark / talking-head)",
            Self::Strict => "Strict (hard cuts only)",
            Self::Custom => "Custom",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneDetectSettings {
    pub preset: SceneDetectPreset,
    pub sensitivity: u8,
    pub min_shot_sec: f64,
    pub suppress_flashes: bool,
    pub detect_fades: bool,
    pub snap_to_keyframes: bool,
    pub replace_previous: bool,
}

impl Default for SceneDetectSettings {
    fn default() -> Self {
        Self {
            preset: SceneDetectPreset::Balanced,
            sensitivity: 50,
            min_shot_sec: 0.75,
            suppress_flashes: true,
            detect_fades: true,
            snap_to_keyframes: true,
            replace_previous: true,
        }
    }
}

impl SceneDetectSettings {
    pub fn apply_preset(&mut self, preset: SceneDetectPreset) {
        self.preset = preset;
        match preset {
            SceneDetectPreset::Balanced => {
                self.sensitivity = 50;
                self.min_shot_sec = 0.75;
                self.suppress_flashes = true;
                self.detect_fades = true;
            }
            SceneDetectPreset::Sensitive => {
                self.sensitivity = 76;
                self.min_shot_sec = 0.50;
                self.suppress_flashes = true;
                self.detect_fades = true;
            }
            SceneDetectPreset::Strict => {
                self.sensitivity = 28;
                self.min_shot_sec = 1.00;
                self.suppress_flashes = true;
                self.detect_fades = false;
            }
            SceneDetectPreset::Custom => {}
        }
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            snap_keyframes: true,
            default_export_mode: ExportMode::Copy,
            output_dir_mode: OutputDirMode::SameAsSource,
            default_output_dir: String::new(),
            quick_snapshot_dir: String::new(),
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
            show_waveform: false,
            auto_check_updates: true,
            auto_save_project: false,
            scene_detect: SceneDetectSettings::default(),
        }
    }
}

impl AppSettings {
    /// Resolve the active custom output directory dynamically, falling back to `default_output_dir()`
    /// when blank and anchoring relative paths against `app_root()`.
    pub fn resolved_output_dir(&self) -> PathBuf {
        resolve_configured_dir(&self.default_output_dir, default_output_dir)
    }

    /// Resolve the active quick snapshot directory dynamically, falling back to `default_snapshot_dir()`
    /// when blank and anchoring relative paths against `app_root()`.
    pub fn resolved_snapshot_dir(&self) -> PathBuf {
        resolve_configured_dir(&self.quick_snapshot_dir, default_snapshot_dir)
    }
}

fn resolve_configured_dir(raw: &str, default_fn: impl FnOnce() -> PathBuf) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return default_fn();
    }
    let path = PathBuf::from(trimmed);
    if path.is_relative() {
        app_root().join(path)
    } else {
        path
    }
}

pub const MAX_RECENT_FILES: usize = 8;

/// Ephemeral workspace UI state stored separately from `settings.json` so panel toggles
/// never rewrite user preferences.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UiState {
    pub sidebar_open: bool,
    pub recent_files: Vec<String>,
    pub last_update_check_unix: u64,
    pub skipped_update_version: String,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            sidebar_open: true,
            recent_files: Vec::new(),
            last_update_check_unix: 0,
            skipped_update_version: String::new(),
        }
    }
}

impl UiState {
    /// Record an opened video or project in MRU order (index 0 = most recent, capped at `MAX_RECENT_FILES`),
    /// normalizing paths inside `app_root()` to relative entries in Portable Mode.
    pub fn record_recent_file(&mut self, path: &Path) {
        self.record_recent_file_with_root(path, &app_root(), is_portable_mode());
    }

    pub fn record_recent_file_with_root(&mut self, path: &Path, root: &Path, portable: bool) {
        let entry = normalize_recent_entry(path, root, portable);
        if entry.is_empty() {
            return;
        }
        let target_raw_key = recent_cmp_key(&entry);
        let target_resolved_key =
            recent_cmp_key(&resolve_recent_entry(&entry, root).to_string_lossy());
        self.recent_files.retain(|existing| {
            let k = recent_cmp_key(existing);
            let rk = recent_cmp_key(&resolve_recent_entry(existing, root).to_string_lossy());
            k != target_raw_key && rk != target_resolved_key
        });
        self.recent_files.insert(0, entry);
        self.recent_files.truncate(MAX_RECENT_FILES);
    }

    /// Resolve stored recent entries into paths in MRU order, anchoring relative entries against `app_root()`.
    pub fn resolve_recent_files(&self) -> Vec<PathBuf> {
        self.resolve_recent_files_with_root(&app_root())
    }

    pub fn resolve_recent_files_with_root(&self, root: &Path) -> Vec<PathBuf> {
        self.recent_files
            .iter()
            .filter_map(|raw| {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(resolve_recent_entry(trimmed, root))
                }
            })
            .collect()
    }

    /// Remove any recent entry matching `path` (case-insensitively across portable/absolute forms).
    pub fn remove_recent_file(&mut self, path: &Path) {
        self.remove_recent_file_with_root(path, &app_root(), is_portable_mode());
    }

    pub fn remove_recent_file_with_root(&mut self, path: &Path, root: &Path, portable: bool) {
        let entry = normalize_recent_entry(path, root, portable);
        let target_raw_key = recent_cmp_key(&entry);
        let target_resolved_key =
            recent_cmp_key(&resolve_recent_entry(&entry, root).to_string_lossy());
        let direct_key = recent_cmp_key(&path.to_string_lossy());
        self.recent_files.retain(|existing| {
            let k = recent_cmp_key(existing);
            let rk = recent_cmp_key(&resolve_recent_entry(existing, root).to_string_lossy());
            k != target_raw_key && k != direct_key && rk != target_resolved_key && rk != direct_key
        });
    }

    /// Clear all persisted recent file entries.
    pub fn clear_recent_files(&mut self) {
        self.recent_files.clear();
    }
}

fn normalize_recent_entry(path: &Path, root: &Path, portable: bool) -> String {
    if portable && path.is_absolute() {
        if let Ok(rel) = path.strip_prefix(root)
            && !rel.as_os_str().is_empty()
        {
            return rel.to_string_lossy().into_owned();
        }
        let path_str = path.to_string_lossy();
        let root_str = root.to_string_lossy();
        let root_norm = root_str.trim_end_matches(['/', '\\']);
        if path_str.len() > root_norm.len() && path_str.is_char_boundary(root_norm.len()) {
            let (prefix, rest) = path_str.split_at(root_norm.len());
            if prefix.eq_ignore_ascii_case(root_norm)
                && (rest.starts_with('/') || rest.starts_with('\\'))
            {
                let rel = rest.trim_start_matches(['/', '\\']);
                if !rel.is_empty() {
                    return rel.to_string();
                }
            }
        }
    }
    path.to_string_lossy().trim().to_string()
}

fn resolve_recent_entry(entry: &str, root: &Path) -> PathBuf {
    let p = PathBuf::from(entry.trim());
    if p.is_relative() { root.join(p) } else { p }
}

fn recent_cmp_key(raw: &str) -> String {
    raw.trim().replace('\\', "/").to_ascii_lowercase()
}

/// Outcome of loading `settings.json`, carrying a non-blocking warning when a file was unreadable
/// or quarantined to `.bak`, or when portable mode had to fall back to OS storage.
#[derive(Debug, Clone)]
pub struct SettingsLoadResult {
    pub settings: AppSettings,
    pub warning: Option<String>,
}

fn portable_env_or_cli_requested() -> bool {
    CLI_PORTABLE_FLAG.load(Ordering::Acquire)
        || env::var("VMAX_CUT_PORTABLE").ok().as_deref() == Some("1")
}

/// Returns the application root directory.
/// Anchors to the executable directory whenever portable mode is requested or release assets
/// (`data/`, `bin/`, `assets/`) sit beside the executable; falls back to `current_dir()` only
/// for `cargo run` development invocations.
pub fn app_root() -> PathBuf {
    if let Ok(exe) = env::current_exe()
        && let Some(parent) = exe.parent()
    {
        if portable_env_or_cli_requested()
            || parent.join("data").is_dir()
            || parent.join("bin").exists()
            || parent.join("assets").exists()
        {
            return parent.to_path_buf();
        }
    }
    env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// Probe whether `dir` can be created and written to by creating and immediately dropping
/// a unique temporary file inside it.
pub fn probe_dir_writable(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let probe = NamedTempFile::new_in(dir)
        .map_err(|e| format!("directory {} is not writable: {e}", dir.display()))?;
    drop(probe);
    Ok(())
}

/// Pure, testable storage mode resolver for a given `root` and explicit portable request flag.
pub fn resolve_storage_mode_for(root: &Path, explicit_portable: bool) -> StorageMode {
    let data_dir = root.join("data");
    let portable_requested = explicit_portable || data_dir.is_dir();
    if !portable_requested {
        return StorageMode::Installed;
    }
    match probe_dir_writable(&data_dir) {
        Ok(()) => StorageMode::Portable { data_dir },
        Err(reason) => StorageMode::PortableFallback {
            requested_dir: data_dir,
            reason,
        },
    }
}

/// Returns the active process storage mode (probed once at startup).
pub fn storage_mode() -> &'static StorageMode {
    STORAGE_MODE.get_or_init(|| {
        let root = app_root();
        resolve_storage_mode_for(&root, portable_env_or_cli_requested())
    })
}

/// Returns true when the app is actively running in writable portable mode (`<app_root>/data/`).
pub fn is_portable_mode() -> bool {
    matches!(storage_mode(), StorageMode::Portable { .. })
}

/// Returns a user-facing startup warning if portable mode was requested in a read-only location
/// (such as `C:\Program Files`) and safely fell back to standard OS storage.
pub fn portable_fallback_warning() -> Option<String> {
    match storage_mode() {
        StorageMode::PortableFallback { requested_dir, .. } => Some(format!(
            "Portable folder {} is read-only — switched to standard OS settings folder.",
            requested_dir.display()
        )),
        _ => None,
    }
}

fn config_root() -> PathBuf {
    match storage_mode() {
        StorageMode::Portable { data_dir } => data_dir.clone(),
        StorageMode::Installed | StorageMode::PortableFallback { .. } => {
            let base = dirs::config_dir().unwrap_or_else(app_root);
            let dir = base.join(APP_SLUG);
            let _ = fs::create_dir_all(&dir);
            dir
        }
    }
}

/// Returns the cache root for thumbnails, waveform peaks, and GPU shader caches.
/// Isolated inside `<app_root>/data/cache` in portable mode, and `%LOCALAPPDATA%/vmax-cut`
/// (or XDG cache dir) in installed mode.
pub fn cache_root() -> PathBuf {
    let dir = match storage_mode() {
        StorageMode::Portable { data_dir } => data_dir.join("cache"),
        StorageMode::Installed | StorageMode::PortableFallback { .. } => dirs::cache_dir()
            .unwrap_or_else(env::temp_dir)
            .join(APP_SLUG),
    };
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

pub fn mpv_shader_cache_dir() -> PathBuf {
    let dir = cache_root().join("mpv-shaders");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Returns the isolated cache directory for downloaded update installers and partial `.part` staging.
pub fn update_cache_dir() -> PathBuf {
    let dir = cache_root().join("updates");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Returns the isolated directory for debounced crash-recovery project snapshots.
pub fn recovery_dir() -> PathBuf {
    let dir = match storage_mode() {
        StorageMode::Portable { data_dir } => data_dir.join("recovery"),
        StorageMode::Installed | StorageMode::PortableFallback { .. } => {
            cache_root().join("recovery")
        }
    };
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Path to the active session's crash-recovery `.vmaxcut` snapshot.
pub fn recovery_file_path() -> PathBuf {
    recovery_dir().join("autosave.vmaxcut")
}

/// Best-effort removal of any pending crash-recovery snapshot.
pub fn clear_recovery_file() {
    let path = recovery_file_path();
    if path.exists() {
        let _ = fs::remove_file(path);
    }
}

/// Returns the isolated temp directory for intermediate export artifacts (concat segments,
/// FFMETADATA chapter manifests, and Smart Cut remux intermediates).
pub fn export_temp_dir() -> PathBuf {
    let dir = match storage_mode() {
        StorageMode::Portable { data_dir } => data_dir.join("temp"),
        StorageMode::Installed | StorageMode::PortableFallback { .. } => {
            env::temp_dir().join(APP_SLUG)
        }
    };
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Remove orphaned `vmax_concat_*`, `vmax_ch_*`, and `vmax_sc_tmp_*` entries left behind in `dir`
/// after a hard crash or power loss. Returns the number of removed entries.
pub fn sweep_stale_export_temps_in(dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !EXPORT_TEMP_PREFIXES
            .iter()
            .any(|prefix| name_str.starts_with(prefix))
        {
            continue;
        }
        let path = entry.path();
        let ok = if path.is_dir() {
            fs::remove_dir_all(&path).is_ok()
        } else {
            fs::remove_file(&path).is_ok()
        };
        if ok {
            removed += 1;
        }
    }
    removed
}

/// Best-effort startup cleanup of orphaned export temp artifacts in the active temp directory.
pub fn sweep_stale_export_temps() -> usize {
    sweep_stale_export_temps_in(&export_temp_dir())
}

/// Remove completed or aborted update installer artifacts inside `dir` on startup.
pub fn sweep_stale_updates_in(dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name();
        let lower = name.to_string_lossy().to_ascii_lowercase();
        if (lower.ends_with(".exe") || lower.ends_with(".part")) && fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Best-effort startup cleanup of downloaded update installers in `update_cache_dir()`.
pub fn sweep_stale_updates() -> usize {
    sweep_stale_updates_in(&update_cache_dir())
}

pub fn settings_path() -> PathBuf {
    config_root().join("settings.json")
}

pub fn ui_state_path() -> PathBuf {
    config_root().join("ui_state.json")
}

pub fn default_output_dir() -> PathBuf {
    if is_portable_mode() {
        return app_root().join("output");
    }
    dirs::video_dir()
        .unwrap_or_else(|| app_root().join("output"))
        .join(APP_NAME)
}

pub fn default_snapshot_dir() -> PathBuf {
    if is_portable_mode() {
        return app_root().join("snapshots");
    }
    dirs::picture_dir()
        .unwrap_or_else(|| app_root().join("snapshots"))
        .join(APP_NAME)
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
    settings.default_output_dir = settings.default_output_dir.trim().to_string();
    settings.quick_snapshot_dir = settings.quick_snapshot_dir.trim().to_string();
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

/// Crash-safe atomic write using a unique `NamedTempFile` in the target's parent directory,
/// `sync_all()`, bounded retry on transient Windows Defender / indexer locks during rename,
/// and parent-directory fsync on Unix.
pub fn atomic_write_string(path: &Path, content: &str) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|e| format!("Failed to create directory: {e}"))?;

    let mut tmp =
        NamedTempFile::new_in(parent).map_err(|e| format!("Failed to create temp file: {e}"))?;
    tmp.write_all(content.as_bytes())
        .map_err(|e| format!("Failed to write temp file: {e}"))?;
    tmp.as_file()
        .sync_all()
        .map_err(|e| format!("Failed to flush temp file: {e}"))?;

    // Bounded exponential backoff for transient Windows AV / search-indexer locks on MoveFileExW.
    let mut pending = tmp;
    let mut delay_ms = 15u64;
    for attempt in 0..6 {
        match pending.persist(path) {
            Ok(_) => {
                #[cfg(unix)]
                if let Ok(dir) = fs::File::open(parent) {
                    let _ = dir.sync_all();
                }
                return Ok(());
            }
            Err(err) => {
                let kind = err.error.kind();
                let retryable = kind == io::ErrorKind::PermissionDenied
                    || err.error.raw_os_error() == Some(32) // ERROR_SHARING_VIOLATION
                    || err.error.raw_os_error() == Some(5); // ERROR_ACCESS_DENIED
                if retryable && attempt < 5 {
                    pending = err.file;
                    thread::sleep(Duration::from_millis(delay_ms));
                    delay_ms *= 2;
                    continue;
                }
                return Err(format!(
                    "Failed to replace {} atomically: {}",
                    path.display(),
                    err.error
                ));
            }
        }
    }
    Err(format!("Failed to replace {} atomically.", path.display()))
}

/// Attempt resilient field-by-field recovery when a valid JSON object contains an unknown future
/// enum variant or mismatched field type, preserving every other valid user preference.
fn recover_partial_settings_object(
    obj: &serde_json::Map<String, serde_json::Value>,
) -> (AppSettings, Vec<String>) {
    let mut defaults_val = serde_json::to_value(AppSettings::default())
        .unwrap_or(serde_json::Value::Object(Default::default()));
    let mut dropped = Vec::new();
    if let Some(def_map) = defaults_val.as_object_mut() {
        for (key, val) in obj {
            if !def_map.contains_key(key) {
                continue;
            }
            let prev = def_map.insert(key.clone(), val.clone());
            if serde_json::from_value::<AppSettings>(serde_json::Value::Object(def_map.clone()))
                .is_err()
            {
                if let Some(old) = prev {
                    def_map.insert(key.clone(), old);
                }
                dropped.push(key.clone());
            }
        }
    }
    let mut recovered = serde_json::from_value::<AppSettings>(defaults_val).unwrap_or_default();
    clamp_settings(&mut recovered);
    (recovered, dropped)
}

fn load_settings_from_path(path: &Path) -> SettingsLoadResult {
    let raw = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return SettingsLoadResult {
                settings: AppSettings::default(),
                warning: None,
            };
        }
        Err(err) => {
            return SettingsLoadResult {
                settings: AppSettings::default(),
                warning: Some(format!(
                    "Could not read settings ({err}) — using defaults without overwriting your file."
                )),
            };
        }
    };

    let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        let warning = match quarantine_corrupt_file(path) {
            Some(bak) => format!(
                "Settings file was unreadable — backed up to {} and reset to defaults.",
                bak.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("settings.corrupt.json.bak")
            ),
            None => "Settings file was unreadable — reset to defaults.".to_string(),
        };
        return SettingsLoadResult {
            settings: AppSettings::default(),
            warning: Some(warning),
        };
    };

    migrate_settings_value(&mut val);
    match serde_json::from_value::<AppSettings>(val.clone()) {
        Ok(mut settings) => {
            clamp_settings(&mut settings);
            SettingsLoadResult {
                settings,
                warning: None,
            }
        }
        Err(_) => {
            if let Some(obj) = val.as_object() {
                let (recovered, dropped) = recover_partial_settings_object(obj);
                let warning = if dropped.is_empty() {
                    None
                } else {
                    Some(format!(
                        "Some unrecognized settings ({}) were reset to defaults; all other preferences were kept.",
                        dropped.join(", ")
                    ))
                };
                return SettingsLoadResult {
                    settings: recovered,
                    warning,
                };
            }
            let warning = match quarantine_corrupt_file(path) {
                Some(bak) => format!(
                    "Settings file had an invalid structure — backed up to {} and reset to defaults.",
                    bak.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("settings.corrupt.json.bak")
                ),
                None => "Settings file had an invalid structure — reset to defaults.".to_string(),
            };
            SettingsLoadResult {
                settings: AppSettings::default(),
                warning: Some(warning),
            }
        }
    }
}

pub fn load_settings_with_status() -> SettingsLoadResult {
    let mut res = load_settings_from_path(&settings_path());
    if let Some(fallback_warn) = portable_fallback_warning() {
        res.warning = match res.warning {
            Some(existing) => Some(format!("{fallback_warn} {existing}")),
            None => Some(fallback_warn),
        };
    }
    res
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
    use tempfile::TempDir;

    #[test]
    fn test_legacy_v0_settings_migration_and_clamping() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("settings.json");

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
        assert!(
            res.settings.default_output_dir.is_empty(),
            "default output dir must stay empty so drive letters are never baked"
        );
    }

    #[test]
    fn test_corrupt_settings_quarantined_to_bak() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{ invalid json !!!").unwrap();

        let res = load_settings_from_path(&path);
        assert!(res.warning.is_some());
        assert!(!path.exists(), "corrupt file should be moved aside");
        let has_bak = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().ends_with(".json.bak"));
        assert!(has_bak, "backup .json.bak file must be created");
    }

    #[test]
    fn test_unknown_future_enum_variant_preserves_other_settings() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("settings.json");
        let future_json = r#"{
            "schema_version": 1,
            "default_export_mode": "future-quantum-cut",
            "default_crf": 16,
            "snap_keyframes": false
        }"#;
        fs::write(&path, future_json).unwrap();

        let res = load_settings_from_path(&path);
        assert!(res.warning.is_some(), "should report unrecognized field");
        assert!(
            path.exists(),
            "must not quarantine valid JSON on unknown enum"
        );
        assert_eq!(res.settings.default_export_mode, ExportMode::Copy);
        assert_eq!(res.settings.default_crf, 16);
        assert!(!res.settings.snap_keyframes);
    }

    #[test]
    fn test_atomic_write_roundtrip_and_no_leftover_temps() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("settings.json");

        let mut s = AppSettings::default();
        s.default_export_mode = ExportMode::SmartCut;
        s.default_crf = 20;
        let json = serde_json::to_string_pretty(&s).unwrap();
        atomic_write_string(&path, &json).unwrap();

        let res = load_settings_from_path(&path);
        assert!(res.warning.is_none());
        assert_eq!(res.settings.default_export_mode, ExportMode::SmartCut);
        assert_eq!(res.settings.default_crf, 20);
        let file_count = fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(file_count, 1, "no leftover temp files should remain");
    }

    #[test]
    fn test_resolve_storage_mode_unified_data_dir() {
        let dir = TempDir::new().unwrap();
        assert_eq!(
            resolve_storage_mode_for(dir.path(), false),
            StorageMode::Installed
        );

        let data_dir = dir.path().join("data");
        fs::create_dir_all(&data_dir).unwrap();
        assert_eq!(
            resolve_storage_mode_for(dir.path(), false),
            StorageMode::Portable {
                data_dir: data_dir.clone()
            }
        );
    }

    #[test]
    fn test_sweep_stale_export_temps_removes_only_owned_prefixes() {
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(dir.path().join("vmax_concat_abc123")).unwrap();
        fs::write(dir.path().join("vmax_ch_def456.ffmeta"), "meta").unwrap();
        fs::write(dir.path().join("vmax_sc_tmp_789.mkv"), "vid").unwrap();
        fs::write(dir.path().join("user_keep.txt"), "keep").unwrap();

        let removed = sweep_stale_export_temps_in(dir.path());
        assert_eq!(removed, 3);
        assert!(dir.path().join("user_keep.txt").exists());
        assert!(!dir.path().join("vmax_concat_abc123").exists());
        assert!(!dir.path().join("vmax_ch_def456.ffmeta").exists());
        assert!(!dir.path().join("vmax_sc_tmp_789.mkv").exists());
    }

    #[test]
    fn test_sweep_stale_updates_removes_exe_and_part_only() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("VMAXCut-Setup-3.0.1.exe"), "bin").unwrap();
        fs::write(dir.path().join("VMAXCut-Setup-3.0.1.exe.part"), "part").unwrap();
        fs::write(dir.path().join("notes.txt"), "keep").unwrap();

        let removed = sweep_stale_updates_in(dir.path());
        assert_eq!(removed, 2);
        assert!(dir.path().join("notes.txt").exists());
        assert!(!dir.path().join("VMAXCut-Setup-3.0.1.exe").exists());
        assert!(!dir.path().join("VMAXCut-Setup-3.0.1.exe.part").exists());
    }
}
