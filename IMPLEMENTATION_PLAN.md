# VMAX Cut v3 — Phased Improvement Plan & To-Do List

Structured 3-phase plan addressing the architecture deepening audit, Windows default maximized startup fix, UX copy & AccessKit audit, and performance optimizations—while preserving ADRs 0001–0005 (`Renderer::Glow`, pure `src/core/`, single `cli_tools.rs` subprocess seam, and Zero-Full-Scan loading).

---

## Phase 1 — Windows Maximize Fix, Critical UX Copy/A11y & Quick-Win Optimizations *(Implemented)*

Lowest architectural churn with immediate user-visible stability, accessibility, and frame-rate wins; zero public core/engine API breakage.

### 1A. Windows Default Maximized Startup & Startup Asset Fix
- [x] Remove `.with_maximized(true)` from `ViewportBuilder` in `src/main.rs` (keeping `.with_inner_size([1360.0, 820.0])` as clean normal Restore geometry) to prevent the `eframe 0.31.1` hidden-maximized white flash (`egui#3625`) and Win32 focus desync (`winit#4586`).
- [x] Replace frame-1 `did_initial_maximize` in `src/ui/app.rs` with post-first-frame maximize (`startup_frame_count`, sending `ViewportCommand::Maximized(true)` once on frame 2 after the dark window is visible, avoiding `egui#3655`).
- [x] Switch startup window icon in `src/main.rs` from `vmax-cut-icon-512.png` (1 MiB RGBA decode) to `vmax-cut-icon-48.png` (9 KB RGBA decode, 113× smaller).
- [x] Initialize `MpvGlRenderer` FBO at `16×16` instead of `1280×720` in `VmaxCutApp::new` so frame 1 does not allocate and immediately discard a 3.6 MB VRAM texture during maximize.

### 1B. Critical UX Copy, Shortcuts, Toast & AccessKit Fixes
- [x] Render `status_toast` in `src/ui/app.rs` via an auto-dismissing floating toast pill (skipped in demo screenshot mode) so all 20+ status and error messages reach the user.
- [x] Replace all 6 `clip`/`clips` occurrences in `src/engine/export_runner.rs` and `src/engine/smart_cut.rs` with `segment`/`segments` (`GLOSSARY.md`).
- [x] Fix mismatched/unbound shortcuts: `Shift+K` → `K` (`transport.rs`, `dialogs.rs`), `Shift+P` → `F5` (`transport.rs`, `dialogs.rs`), and bind `Ctrl+O` (`ShortcutAction::OpenFile`) in `shortcuts.rs` + `app.rs` to match the File menu.
- [x] Replace raw `libmpv2` / OpenGL FBO / `{e:?}` debug error strings in `src/player/mpv_engine.rs` and `src/player/gl_renderer.rs` with plain-language user messages (keeping technical details in `eprintln!`).
- [x] Emit AccessKit `WidgetInfo` labels on `icon_glyph_button`, `keyframe_stepper_pill`, and `checkbox` in `crates/vmax-ui/src/core_ui.rs`, and attach accessible labels to segment checkboxes in `src/ui/sidebar.rs`.
- [x] Fix 4 pluralization bugs (`sidebar.rs`, `app.rs`, `top_bar.rs`) and align `"Check all for export"` → `"Check all"` (`top_bar.rs`).

### 1C. High-Impact Quick-Win Performance Optimizations
- [x] Eliminate per-frame `std::fs::metadata()` UI-thread syscalls: pass cached `source_bytes` into `TopBarView` (`top_bar.rs:400`) and gate export size estimation in `app.rs:1259–1291` behind `self.export_modal.open` using cached `source_bytes`.
- [x] Cap playback fallback repaint (`app.rs:897`) and export progress shimmer (`core_ui.rs:1924`) to `request_repaint_after(Duration::from_millis(33))` instead of spinning 60–144Hz unconditionally.
- [x] Cache `PHOSPHOR_FAMILY` in `std::sync::LazyLock` (`core_ui.rs:93`) and early-return `tooltip()` when `!resp.hovered()` to eliminate 70–150+ heap allocations/frame.
- [x] Use `glow::NEAREST` on 1:1 FBO blits (`gl_renderer.rs:166`), drop per-frame `sync_window_title` from `update()` (`app.rs:889`), cache `resolve_ffmpeg`/`resolve_ffprobe`/`resolve_smartcut` via `OnceLock`, and throttle/dedupe FFmpeg `-progress pipe:1` updates (`cli_tools.rs`).

---

## Phase 2 — Export Engine Deepening, Single Source of Truth & Media I/O Optimizations *(Implemented)*

- [x] **Candidate 1 (Unified Export Compiler & Single-Loop Runner):** Share `ExportSettings`, delete `ExportConfigInput`, compile `ExportExecutionPlan` in `export_plan.rs`, wire all 6 dropped flags (`avoid_negative_ts`, `mov_faststart`, `preserve_metadata`, `preserve_chapters`, `segments_to_chapters`, `audio_only`), unify `export_runner.rs` & `smart_cut.rs` loops, and fix `dialogs.rs` extension preview drift.
- [x] **Candidate 3 (Single Source of Truth):** Populate `file_size_bytes` on `MediaInfo` in `probe.rs`, add pure `ExportSummary` on `EditingSession` (fixing overlapping Cut Mode duration math), and extract shared `ui::track_selector` module.
- [ ] **Candidate 5 (Prune Scrapped NLE Config):** Remove dead `TimelineScrollMode`/`WorkspaceLayoutMode`/`SidebarSide`/`_mode` parameters and unify Settings-to-Export synchronization.
- [x] **Media/I/O Optimizations:** Add fast `-ss`/`-to` input seeking to Re-encode/FFV1 (`export_runner.rs`), add per-generation local keyframe window cache + cancel stale steps (`coordinator.rs`), move `.vmax_concat_*` to `std::env::temp_dir()`, bounded parallel separate-file Copy/SmartCut, and tune `mpv` cache (`5s`/`48MiB`) + `mpv_set_wakeup_callback`.
- [x] **Moderate UX Copy Pass:** Replace raw FFmpeg flags (`make_zero`) & codec IDs (`prores_ks`, `h264_vaapi`) in `models.rs`, and align remaining sentence-case & terminology strings.

---

## Phase 3 — Workspace Controller, Sealed Editing Core, UI Virtualization & Polish *(Implemented)*

- [ ] **Candidate 2 (Unified `AppCommand` & `PlaybackPort` Seam):** Collapse 5 action enums into `AppCommand`, extract `WorkspaceController` behind `PlaybackPort` (`MpvEngine` + `FakePlayback`), eliminate `demo_frame.is_none()` hack and duplicate `TransportView` construction.
- [ ] **Candidate 4 (Sealed Deep Editing Core):** Seal `segment_store` and `undo` as `pub(super)` behind `EditingSession`, separate JSON serialization from file I/O, remove dead `color_cursor`/`active_intervals`, and consolidate tests onto `EditingSession`'s interface.
- [x] **UI & Memory Optimizations:** Virtualize Segments Panel with `ScrollArea::show_rows` + lazy `on_hover_ui` tooltips (`sidebar.rs`), paint precomputed `Galley` once (`core_ui.rs`), pre-parse `Segment` RGB colors, fix O(N²) `apply_enabled_states`, cap `UndoStack` at 200 commands, and clean up `Cargo.toml` (`default_fonts`, Clippy lints).
- [x] **Polish UX Copy Pass:** Standardize ellipses (`...`), uniform shortcut keycap pills on icon buttons, disabled Smart Cut tooltip, and trailing-period consistency.
- [ ] *(Optional)* Evaluate upgrading `eframe`/`egui` to `0.37+` for native `DWMWA_CLOAK` maximized startup + `last_normal_geometry` window persistence.
