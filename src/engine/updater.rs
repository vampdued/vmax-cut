//! GitHub Releases updater (`latest.json` manifest check, SemVer comparison, streaming download
//! with SHA-256 verification, and atomic `.part` staging inside `config::update_cache_dir()`).

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crossbeam_channel::Sender;
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::{self, APP_VERSION};

pub const UPDATE_MANIFEST_URL: &str =
    "https://github.com/vampdued/vmax-cut/releases/latest/download/latest.json";
pub const RELEASES_PAGE_URL: &str = "https://github.com/vampdued/vmax-cut/releases";
pub const AUTO_CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;
const MAX_MANIFEST_BYTES: usize = 256 * 1024;
const MAX_INSTALLER_BYTES: u64 = 512 * 1024 * 1024;
const ALLOWED_GITHUB_PREFIX: &str = "https://github.com/vampdued/vmax-cut/";

/// Single downloadable release asset entry inside `latest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateAsset {
    pub url: String,
    pub sha256: String,
    #[serde(default)]
    pub size_bytes: u64,
}

/// Static release manifest attached to each GitHub Release as `latest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateManifest {
    pub version: String,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub release_url: String,
    #[serde(default)]
    pub notes: String,
    pub windows_x64_installer: Option<UpdateAsset>,
    pub windows_x64_portable: Option<UpdateAsset>,
}

/// Outcome emitted by background update checks and installer downloads.
#[derive(Debug, Clone)]
pub enum UpdateEvent {
    CheckFinished {
        manual: bool,
        checked_at_unix: u64,
        result: Result<UpdateCheckOutcome, String>,
    },
    DownloadProgress {
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
    },
    DownloadFinished {
        version: String,
        result: Result<PathBuf, String>,
    },
}

#[derive(Debug, Clone)]
pub enum UpdateCheckOutcome {
    UpToDate { current: String },
    Available(UpdateManifest),
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Return `true` when automatic startup checking is enabled and at least 24 hours have elapsed
/// since `last_check_unix`.
pub fn should_auto_check(auto_check_enabled: bool, last_check_unix: u64, now_unix: u64) -> bool {
    if !auto_check_enabled {
        return false;
    }
    if last_check_unix == 0 {
        return true;
    }
    now_unix.saturating_sub(last_check_unix) >= AUTO_CHECK_INTERVAL_SECS
}

/// Normalize optional leading `v` and parse a SemVer string.
pub fn parse_semver(raw: &str) -> Result<Version, String> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    Version::parse(trimmed).map_err(|e| format!("Invalid version '{raw}': {e}"))
}

/// Return `true` when `candidate` is strictly newer than `current` per SemVer 2.0.0.
pub fn is_newer_version(current: &str, candidate: &str) -> Result<bool, String> {
    let cur = parse_semver(current)?;
    let cand = parse_semver(candidate)?;
    Ok(cand > cur)
}

/// Validate that an update URL uses HTTPS and points to the `vampdued/vmax-cut` GitHub repo.
pub fn validate_github_release_url(raw: &str) -> Result<&str, String> {
    let trimmed = raw.trim();
    if !trimmed.starts_with(ALLOWED_GITHUB_PREFIX) {
        return Err(format!(
            "Rejected untrusted update URL (expected {ALLOWED_GITHUB_PREFIX}...): {trimmed}"
        ));
    }
    Ok(trimmed)
}

/// Validate that a SHA-256 hex digest is exactly 64 ASCII hex characters.
pub fn normalize_sha256_hex(raw: &str) -> Result<String, String> {
    let hex = raw.trim().to_ascii_lowercase();
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Update manifest contains an invalid SHA-256 checksum.".to_string());
    }
    Ok(hex)
}

/// Parse and validate a `latest.json` manifest payload.
pub fn parse_manifest_json(raw: &str) -> Result<UpdateManifest, String> {
    let trimmed = raw.trim_start_matches('\u{feff}');
    let mut manifest: UpdateManifest = serde_json::from_str(trimmed)
        .map_err(|e| format!("Could not parse update manifest: {e}"))?;
    let parsed_ver = parse_semver(&manifest.version)?;
    manifest.version = parsed_ver.to_string();

    if manifest.release_url.trim().is_empty() {
        manifest.release_url = RELEASES_PAGE_URL.to_string();
    } else {
        validate_github_release_url(&manifest.release_url)?;
    }
    if let Some(inst) = &mut manifest.windows_x64_installer {
        validate_github_release_url(&inst.url)?;
        inst.sha256 = normalize_sha256_hex(&inst.sha256)?;
    }
    if let Some(port) = &mut manifest.windows_x64_portable {
        validate_github_release_url(&port.url)?;
        port.sha256 = normalize_sha256_hex(&port.sha256)?;
    }
    Ok(manifest)
}

/// Derive a safe local filename inside `update_cache_dir()` from a validated asset URL.
fn installer_filename_for(version: &str, url: &str) -> String {
    let candidate = url
        .rsplit('/')
        .next()
        .unwrap_or("")
        .split('?')
        .next()
        .unwrap_or("");
    let sanitized: String = candidate
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if sanitized.to_ascii_lowercase().ends_with(".exe") && sanitized.len() > 4 {
        sanitized
    } else {
        format!("VMAXCut-v{version}-win64-setup.exe")
    }
}

fn build_http_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(30))
        .user_agent(&format!("VMAX-Cut/{APP_VERSION}"))
        .build()
}

/// Fetch `latest.json` synchronously and compare against `APP_VERSION`.
pub fn check_latest_blocking() -> Result<UpdateCheckOutcome, String> {
    let agent = build_http_agent();
    let resp = agent
        .get(UPDATE_MANIFEST_URL)
        .call()
        .map_err(|e| format!("Could not check for updates: {e}"))?;

    let mut body = String::new();
    resp.into_reader()
        .take(MAX_MANIFEST_BYTES as u64)
        .read_to_string(&mut body)
        .map_err(|e| format!("Failed reading update manifest: {e}"))?;

    let manifest = parse_manifest_json(&body)?;
    if is_newer_version(APP_VERSION, &manifest.version)? {
        Ok(UpdateCheckOutcome::Available(manifest))
    } else {
        Ok(UpdateCheckOutcome::UpToDate {
            current: APP_VERSION.to_string(),
        })
    }
}

/// Spawn a non-blocking background update check thread.
pub fn spawn_update_check(manual: bool, tx: Sender<UpdateEvent>, egui_ctx: egui::Context) {
    thread::spawn(move || {
        let result = check_latest_blocking();
        let checked_at_unix = now_unix_secs();
        let _ = tx.send(UpdateEvent::CheckFinished {
            manual,
            checked_at_unix,
            result,
        });
        egui_ctx.request_repaint();
    });
}

/// Stream `asset.url` to a `.part` file inside `config::update_cache_dir()`, verify SHA-256,
/// and atomically rename to the final `.exe`.
pub fn download_installer_blocking(
    version: &str,
    asset: &UpdateAsset,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<PathBuf, String> {
    let url = validate_github_release_url(&asset.url)?;
    let expected_sha = normalize_sha256_hex(&asset.sha256)?;

    let dir = config::update_cache_dir();
    let file_name = installer_filename_for(version, url);
    let final_path = dir.join(&file_name);
    let part_path = dir.join(format!("{file_name}.part"));

    // Reuse an already-downloaded file only if its SHA-256 matches exactly.
    if final_path.is_file() && verify_file_sha256(&final_path, &expected_sha).unwrap_or(false) {
        let len = fs::metadata(&final_path).map(|m| m.len()).ok();
        on_progress(
            len.unwrap_or(asset.size_bytes),
            len.or(Some(asset.size_bytes)),
        );
        return Ok(final_path);
    }

    let agent = build_http_agent();
    let resp = agent
        .get(url)
        .call()
        .map_err(|e| format!("Failed downloading update: {e}"))?;

    let content_len = resp
        .header("Content-Length")
        .and_then(|v| v.parse::<u64>().ok())
        .or((asset.size_bytes > 0).then_some(asset.size_bytes));

    if let Some(len) = content_len
        && len > MAX_INSTALLER_BYTES
    {
        return Err("Update installer exceeds maximum allowed download size.".to_string());
    }

    let mut out = File::create(&part_path)
        .map_err(|e| format!("Could not create staging file {}: {e}", part_path.display()))?;
    let mut reader = resp.into_reader();
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut downloaded = 0u64;

    loop {
        if cancel.load(Ordering::Acquire) {
            drop(out);
            let _ = fs::remove_file(&part_path);
            return Err("Update download canceled.".to_string());
        }
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) => {
                drop(out);
                let _ = fs::remove_file(&part_path);
                return Err(format!("Network error while downloading update: {e}"));
            }
        };
        downloaded = downloaded.saturating_add(n as u64);
        if downloaded > MAX_INSTALLER_BYTES {
            drop(out);
            let _ = fs::remove_file(&part_path);
            return Err("Update download exceeded maximum allowed size.".to_string());
        }
        if let Err(e) = out.write_all(&buf[..n]) {
            drop(out);
            let _ = fs::remove_file(&part_path);
            return Err(format!("Failed writing update installer: {e}"));
        }
        hasher.update(&buf[..n]);
        on_progress(downloaded, content_len);
    }

    out.sync_all()
        .map_err(|e| format!("Failed flushing update installer: {e}"))?;
    drop(out);

    let actual_sha = encode_hex(&hasher.finalize());
    if actual_sha != expected_sha {
        let _ = fs::remove_file(&part_path);
        return Err(
            "Downloaded installer failed SHA-256 verification and was removed.".to_string(),
        );
    }

    if final_path.exists() {
        let _ = fs::remove_file(&final_path);
    }
    fs::rename(&part_path, &final_path)
        .map_err(|e| format!("Could not finalize downloaded installer: {e}"))?;
    Ok(final_path)
}

/// Spawn a cancellable background thread to download and SHA-256 verify the installer.
pub fn spawn_installer_download(
    version: String,
    asset: UpdateAsset,
    cancel: Arc<AtomicBool>,
    tx: Sender<UpdateEvent>,
    egui_ctx: egui::Context,
) {
    thread::spawn(move || {
        let mut last_reported = 0u64;
        let result = download_installer_blocking(&version, &asset, &cancel, |done, total| {
            let step = done.saturating_sub(last_reported);
            if step >= 128 * 1024 || total.is_some_and(|t| done >= t) {
                last_reported = done;
                let _ = tx.send(UpdateEvent::DownloadProgress {
                    downloaded_bytes: done,
                    total_bytes: total,
                });
                egui_ctx.request_repaint();
            }
        });
        let _ = tx.send(UpdateEvent::DownloadFinished { version, result });
        egui_ctx.request_repaint();
    });
}

fn verify_file_sha256(path: &Path, expected_hex: &str) -> Result<bool, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(encode_hex(&hasher.finalize()) == expected_hex.to_ascii_lowercase())
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(out, "{b:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver_upgrade_from_alpha_to_stable() {
        assert!(is_newer_version("3.0.0-alpha.0.0.13", "3.0.0").unwrap());
        assert!(is_newer_version("3.0.0", "v3.0.1").unwrap());
        assert!(!is_newer_version("3.0.1", "3.0.1").unwrap());
        assert!(!is_newer_version("3.1.0", "3.0.9").unwrap());
    }

    #[test]
    fn test_should_auto_check_24h_throttle() {
        assert!(!should_auto_check(false, 0, 1_000_000));
        assert!(should_auto_check(true, 0, 1_000_000));
        assert!(!should_auto_check(true, 1_000_000, 1_000_000 + 3600));
        assert!(should_auto_check(
            true,
            1_000_000,
            1_000_000 + AUTO_CHECK_INTERVAL_SECS
        ));
    }

    #[test]
    fn test_parse_manifest_validates_urls_and_sha() {
        let json = r#"{
            "version": "v3.0.1",
            "published_at": "2026-12-02T12:00:00Z",
            "release_url": "https://github.com/vampdued/vmax-cut/releases/tag/v3.0.1",
            "notes": "Bug fixes",
            "windows_x64_installer": {
                "url": "https://github.com/vampdued/vmax-cut/releases/download/v3.0.1/VMAXCut-v3.0.1-win64-setup.exe",
                "sha256": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                "size_bytes": 123456
            }
        }"#;
        let m = parse_manifest_json(json).unwrap();
        assert_eq!(m.version, "3.0.1");
        assert_eq!(m.windows_x64_installer.unwrap().sha256, "a".repeat(64));
    }

    #[test]
    fn test_parse_manifest_rejects_untrusted_url_and_bad_sha() {
        let bad_url = r#"{
            "version": "3.0.1",
            "windows_x64_installer": {
                "url": "https://evil.example.com/setup.exe",
                "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            }
        }"#;
        assert!(parse_manifest_json(bad_url).is_err());

        let bad_sha = r#"{
            "version": "3.0.1",
            "windows_x64_installer": {
                "url": "https://github.com/vampdued/vmax-cut/releases/download/v3.0.1/setup.exe",
                "sha256": "not-a-sha"
            }
        }"#;
        assert!(parse_manifest_json(bad_sha).is_err());
    }

    #[test]
    fn test_verify_file_sha256_roundtrip() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut tmp.as_file(), b"vmax-cut").unwrap();
        let expected = encode_hex(&Sha256::digest(b"vmax-cut"));
        assert!(verify_file_sha256(tmp.path(), &expected).unwrap());
        assert!(!verify_file_sha256(tmp.path(), &"0".repeat(64)).unwrap());
    }
}
