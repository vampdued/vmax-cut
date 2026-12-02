# ADR-0007: `.vmaxcut` Project Format, Save UX, and Crash Recovery

* **Status**: Accepted
* **Date**: 2026-12-02

## Decision

VMAX Cut v3 uses **`.vmaxcut`** as its native project file extension (UTF-8 JSON internally, `PROJECT_SCHEMA_VERSION = 3`) while retaining full backward-compatible loading for legacy `.json` project files (v1 frame-based and v2 PTS-based).

Key settled boundaries:

1. **Dedicated `.vmaxcut` Extension & Validation**:
   - Saving defaults to `<source_video_stem>.vmaxcut` in the source video's parent directory (or the current project's directory for **Save project as...**), avoiding generic `"project.json"` collisions.
   - `load_project_json` accepts both `.vmaxcut` and `.json`, validates `app == "VMAX Cut"` (when present; optional only on legacy v1 files), enforces non-empty `video_path`, and rejects unknown future `schema_version > PROJECT_SCHEMA_VERSION` with an explicit update message rather than silently dropping fields.
2. **Schema v3 Rich State Preservation**:
   - Alongside `video_path`, `video_rel_path`, `cut_mode`, and `segments`, schema v3 records optional `app_version`, `saved_at_unix`, `media_duration_sec`, `editor_state` (playhead position, `snap_to_keyframes`, active audio/subtitle track IDs), and `export_settings` (export mode, encoder, CRF, merge/split, autocrop, container, track selection `stream_index` list, language priority, template, remux toggles).
   - Portable relative paths (`video_rel_path`) continue to take precedence over `video_path` so project + video folders remain relocatable across drives.
3. **Desktop Save / Save As / Chrome Integration**:
   - **Save project** (`Ctrl+S`) and **Save project as...** (`Ctrl+Shift+S`) run native OS file dialogs asynchronously via `spawn_file_dialog` (chaining `PendingPostSaveAction` for `Save & close` / `Save & open` / `Save & update`).
   - Both **Save** and **Open** record the project path in `Open recent`, and the window title displays a dirty prefix (`• `) alongside the active project filename (or video filename when unsaved).
   - **Open** (`Ctrl+O`) provides extension filters for Videos & VMAX Projects, VMAX Projects (`*.vmaxcut; *.json`), Video Files, and All Files.
   - The Inno Setup installer (`installer/vmax-cut.iss`) optionally registers `.vmaxcut` (`VMAXCut.Project`) under `HKCU\Software\Classes` (never `.json`).
4. **Crash-Recovery Autosave (`src/config.rs` boundary)**:
   - Unsaved dirty sessions write a debounced atomic recovery snapshot to `config::recovery_dir()` (`<app_root>/data/recovery/` in Portable Mode, `%LOCALAPPDATA%/vmax-cut/recovery/` in Installed Mode).
   - Clean exit (`on_exit`), explicit Save, Discard, or loading new media removes the recovery snapshot. On startup, if an uncleaned snapshot exists, VMAX Cut prompts the user to **Restore** or **Discard** it before clearing it.
5. **Opt-In Sidecar Auto-Save & Automatic Sibling Load**:
   - `AppSettings::auto_save_project` (default `false`; toggleable in **Settings → Editing & storage**) automatically debounces (~2s) saving dirty edits directly to the active project path or `<video_folder>/<video_stem>.vmaxcut` without opening a Save As dialog, marking the session clean and updating recent files.
   - Opening a video file that has an adjacent `<video_stem>.vmaxcut` sidecar automatically loads that project (while keeping legacy `<video_stem>.json` ignored on automatic sidecar discovery to avoid colliding with unrelated JSON metadata files).
