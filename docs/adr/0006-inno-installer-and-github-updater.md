# ADR-0006: Per-User Inno Setup Installer and GitHub-Backed In-App Updater

* **Status**: Accepted
* **Date**: 2026-12-02

## Decision

VMAX Cut distributes its Windows installer via a **per-user Inno Setup 6 installer** (`%LOCALAPPDATA%\Programs\VMAX Cut`, `PrivilegesRequired=lowest`) and delivers in-app updates from **GitHub Releases** (`vampdued/vmax-cut`) using a static `latest.json` release asset (`releases/latest/download/latest.json`).

Key settled boundaries:

1. **Single Version & Stable Channel**: `Cargo.toml` is the single source of truth for version strings across the Rust binary, `build_portable.ps1`, the Inno Setup script (`.iss`), and `latest.json` (SemVer comparison). Only the Stable release channel (`releases/latest/download/latest.json`) is queried.
2. **Installed vs. Portable Divergence**:
   - **Installed mode** (`StorageMode::Installed`): Background startup check (rate-limited to once every 24h, toggleable in Settings, default ON) plus `Help → Check for updates...`. Shows a non-intrusive update indicator on startup hit, opens the Update modal (`Download & Install`, progress, `"Skip this version"` / `"Later"`), verifies SHA-256 against `latest.json`, prompts for unsaved changes if dirty, launches the downloaded installer via `src/engine/cli_tools.rs` with `/SILENT /CLOSEAPPLICATIONS /RESTARTAPPLICATIONS`, and exits cleanly.
   - **Portable mode** (`StorageMode::Portable`): Checks `latest.json` and notifies, but opens the Portable `.zip` release download in the browser instead of running the Inno Setup installer (preventing accidental creation of a second installed copy).
3. **Unbundled External CLIs**: The Inno installer bundles `vmax-cut.exe`, `libmpv-2.dll`, `assets/brand/*`, and `README.md`, intentionally omitting `ffmpeg.exe`, `ffprobe.exe`, and `smart-media-cutter` (resolved from `PATH` or user-supplied `bin/`), and must **never** create a sibling `data/` directory inside the install folder (which would trigger `StorageMode::PortableFallback` in `src/config.rs`).
4. **Windows Integration & Uninstall Data Choice**: Start Menu shortcut by default, optional unchecked `[Tasks]` for Desktop shortcut and `"Open with VMAX Cut"` video format registration (`.mp4`, `.mkv`, `.mov`, `.webm`, `.avi`, `.ts`; never `.json`), and an interactive uninstall confirmation prompt (defaulting to **Keep**) to optionally delete `%APPDATA%\vmax-cut` and `%LOCALAPPDATA%\vmax-cut` while silent upgrades preserve user settings and sweep cached installers.
5. **Unsigned Releases + CI Pipeline**: Releases ship unsigned with mandatory SHA-256 verification (leaving an optional signing hook for future certificates), built and published automatically on `v*` tags via `.github/workflows/release.yml` alongside local `build_installer.ps1` / `build_portable.ps1` scripts.

## Considered Options

- **System-wide `Program Files` install (`PrivilegesRequired=admin`)**: Rejected because every silent in-app update would trigger a Windows UAC elevation prompt; per-user `%LOCALAPPDATA%\Programs\VMAX Cut` matches `src/config.rs` OS storage and enables frictionless updates.
- **In-place binary self-replacement**: Rejected on Windows because replacing a running `vmax-cut.exe` and locked `libmpv-2.dll` requires fragile rename/batch-script shims and fails to update Add/Remove Programs metadata; delegating replacement and restart to Inno Setup `/CLOSEAPPLICATIONS /RESTARTAPPLICATIONS` is atomic and standard.
- **GitHub REST API polling (`/repos/.../releases/latest`)**: Rejected in favor of fetching the static `latest.json` release asset (`releases/latest/download/latest.json`) to avoid unauthenticated API rate limits and carry explicit installer/portable URLs and SHA-256 checksums.
- **Bundling `ffmpeg.exe` and `ffprobe.exe`**: Rejected to avoid ~50–80 MB installer bloat when users already maintain FFmpeg on `PATH`.

## Consequences

- Download staging (`%LOCALAPPDATA%\vmax-cut\updates\`) and startup sweep of stale installers must live in `src/config.rs` (`storage-boundary` guardrail).
- Spawning the downloaded Inno Setup `.exe` must go through `src/engine/cli_tools.rs` (`subprocess-seam` guardrail).
- A permanent `AppId` GUID must be fixed once in the `.iss` script and never changed across versions so upgrades replace cleanly in-place.
