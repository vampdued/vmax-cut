# VMAX Cut v3 — Long-Horizon Engineering To-Do List

**Last Updated:** 2026-11-21

**Source Baseline:** `VMAXCut v2.1.1` (PySide6 / `python-mpv` / FFmpeg, 20 unit tests) + `vmax-brand-kit.zip` (VMAX Brand Kit v1.1)

**Target Stack:** Rust 2024 (`eframe`/`egui` + `glow` + `libmpv2` OpenGL FBO + `rfd` + `dirs` + `open` + `ffmpeg`/`ffprobe` + optional `smartcut`)

**Current Status:** Milestones 1–6 + Pro NLE UI/UX Redesign Complete (`cargo test` 20/20 Passing, Isolated Phosphor Icons, Zero-Shift Layout, LOD Keyframes, Perceptual Waveform) — **Next Up: Final End-to-End Runtime, Export & Portable Release Verification**

## Non-Negotiable Architectural Guardrails

* \[x\] **Renderer lock:** Pinned `eframe` to `Renderer::Glow` (`default-features = false`, `features = ["glow", "default_fonts", "accesskit"]`). Zero `wgpu` or raw `wid` embedding.

* \[x\] **Pure `src/core/`:** Zero `egui` or `libmpv2` imports in `src/core/`. Exact `f64` PTS seconds (`MIN_SEGMENT_DURATION = 0.01`); frame indices are display-only via `round(seconds * fps)`.

* \[x\] **Clean user directories:** All thumbnail and waveform caches routed to `dirs::cache_dir()/vmax-cut/` with 256 MB LRU eviction.

* \[x\] **Cancellation & generation safety:** Every background job tagged with `MediaGenerationId(u64)` + `Arc<AtomicBool>` cancel flag; child processes killed on cancel/switch and stale messages dropped.

* \[x\] **Non-blocking UI thread:** `ffprobe`, `ffmpeg`, `cropdetect`, and export run on worker threads over `crossbeam_channel`.

* \[x\] **Centralized theming:** All UI styling routed through `src/theme.rs` using **VMAX Brand Kit v1.1** (`#000000` / `#17181B` / `#1E2025` / `#262930`, `#2F5BFF` Max Blue, `#8FA8FF`, `#9AA1AD`, `#FF453A`) with bundled brand assets in `assets/brand/`.

* \[x\] **Local toolchain verification:** `cargo check` and `cargo test` verified green (15/15 passing in 0.03s).

## Module Porting Matrix (v2.1.1 → v3 Rust)

| v2.1.1 Python Source | Target v3 Rust Module | Status | Key v3 Upgrade / Audit Fix | 
| ----- | ----- | ----- | ----- | 
| `vmax_cut/cli.py`, `__main__.py` | `src/main.rs` | `[x]` | `eframe::run_native` locked to `Renderer::Glow`, embedded VMAX icon, CLI arg | 
| `vmax_cut/config.py` | `src/config.rs` | `[x]` | Portable mode, `bin/` tool resolution, `dirs::cache_dir()`, `open::that` reveal (Audit #7) | 
| `vmax_cut/design/*` + Brand Kit v1.1 | `src/theme.rs`, `assets/brand/` | `[x]` | `egui::Visuals`, WCAG ≥4.5:1 test, geometric vector icons, official Brand Kit v1.1 assets | 
| `vmax_cut/core/models.py` | `src/core/models.rs` | `[x]` | Exact `f64` PTS `Segment`, `TrackInfo`, `MediaInfo` (cached `keyframes`), `VideoEncoder`, `ExportJobConfig` | 
| `vmax_cut/core/timecode.py` | `src/core/timecode.rs` | `[x]` | `format_timecode`, `parse_timecode`, `clamp_time`, `seconds_to_frame`, `snap_to_nearest_keyframe` (4 tests) | 
| `vmax_cut/core/segment_store.py` | `src/core/segment_store.rs` | `[x]` | Keep/Cut inversion, split/merge, v2 JSON + legacy v1 migration, CSV I/O (4 tests) | 
| `vmax_cut/core/commands.py` | `src/core/undo.rs` | `[x]` | Pure-Rust `UndoStack` with atomic `UndoCommand::Batch` (Audit #10 + unit test) | 
| `vmax_cut/ui/player_bridge.py` | `src/player/mpv_engine.rs`, `gl_renderer.rs` | `[x]` | `libmpv2` OpenGL FBO renderer (Audit #1) + 30 Hz throttled keyframe scrub + exact seek | 
| `vmax_cut/engine/probe.py` | `src/engine/probe.rs` | `[x]` | Generation-tagged cancellable `ffprobe` streams + keyframes cached on `Arc<MediaInfo>` (Audit #4, #5) | 
| `vmax_cut/engine/thumbnails.py` | `src/engine/thumbnails.rs` | `[x]` | Single-pass `ffmpeg` → OS cache dir + 256 MB LRU eviction (Audit #2) | 
| `vmax_cut/engine/waveform.py` | `src/engine/waveform.rs` | `[x]` | Streaming 64 KB chunk PCM peak reducer + 900-peak disk cache (Audit #3) | 
| `vmax_cut/engine/ffmpeg_builder.py` | `src/engine/ffmpeg_builder.rs` | `[x]` | Unit-tested builders (5 tests) + HW encoders + CRF/CQ + concat quote escaping (Audit #8, #9) | 
| `vmax_cut/engine/export_runner.py` | `src/engine/export_runner.rs` | `[x]` | Cancellable `cropdetect`, escaped concat manifest, progress channel (Audit #4, #8) | 
| `vmax_cut/ui/shortcuts.py` | `src/ui/shortcuts.rs` | `[x]` | Focus-safe dispatcher yielding to `ctx.wants_keyboard_input()`; `Esc` clears input focus | 
| `vmax_cut/ui/timeline_widget.py` | `src/ui/timeline.rs` | `[x]` | GPU `ui.painter()` 60 fps canvas, 1x–20x zoom, Cut hatching, two-pointer waveform highlight (Audit #6) | 
| `vmax_cut/ui/segment_delegate.py`, `main_window.py` | `src/ui/app.rs`, `viewport.rs`, `sidebar.rs` | `[x]` | Channel drain, `VecDeque` playback queue, drag-and-drop, multi-select sidebar, close guard | 
| `vmax_cut/ui/dialogs.py` | `src/ui/dialogs.rs` | `[x]` | Export modal (HW encoders + preview), immediate Preferences sync (Audit #9), Progress, About | 

## Remaining Local Verification & Polish Checklist

### Local Build & Unit Tests

* \[x\] Extract `vmax-cut-v3.zip` locally and run `cargo test` (15/15 Rust unit tests passing).

* \[x\] Run `cargo check` and align any minor `eframe`/`egui`/`libmpv2` patch API differences on your installed crate versions.

### Milestone 1–6 Runtime Gates

* \[x\] **Platform GL proc-address hook (`src/ui/app.rs`):** Wired cross-platform `platform_get_proc_address` (`wglGetProcAddress` + `opengl32.dll` fallback on Windows; `dlsym` on Unix) and `egui_glow::CallbackFn` FBO blit in `viewport.rs`.

* \[x\] **Bundled fonts (`src/theme.rs`):** Bundled `Inter-Regular.otf` (VMAX Brand Kit v1.1 approved sans) and `RobotoMono-Regular.ttf` (tabular monospace) into `assets/fonts/` and registered via `ctx.set_fonts(...)`.

* \[x\] **Smooth playback & zero-latency scrubbing:** Fixed `vo_libmpv` update acknowledgment (`render_ctx.update()`), `BlockForTargetTime(false)`, `video-timing-offset=0`, single-flight seek throttle, and anti-rubber-banding settle logic.

* \[ \] **Rapid media switching check:** Switch rapidly between 3+ videos and confirm zero stale thumbnails/waveforms and zero files written inside source video folders.

* \[ \] **End-to-end export check:** Verify Copy, SmartCut, Re-encode (CPU + HW encoder), FFV1, Cut mode, autocrop, and filenames containing single quotes (`'`).

* \[x\] **Dev screenshot harness & portable bundler:** Added `src/bin/vmax-cut-shots.rs` (`cargo run --bin vmax-cut-shots`, 9 quality-90 JPEG states) and `build_portable.ps1`.

## UI/UX Visual Audit Backlog (Rust v3 vs. Python v3.2.0 Reference)

### P0 — Functional & Layout Bugs (Must Fix First)

* \[x\] **Transport bar widget collision (`app.rs`):** `- / 1.0x / +` zoom buttons collide with right-aligned `Mute` / `Vol` controls at 1360 px width. Fix by splitting into Python v3.2.0's clean 2-row dock (Row 1: Transport; Row 2: Timeline Editing + Zoom slider).

* \[x\] **Demo playhead reset in `vmax-cut-shots` (`app.rs`):** `mpv.poll_snapshot()` overwrites the demo `playhead_sec` (`78.420s`) back to `00:00:00.000 [F 0]`. Skip `poll_snapshot()` when `demo_frame.is_some()`.

* \[x\] **Uncentered modals (`dialogs.rs`):** Center Preferences, Export, Progress, and About dialogs via `.anchor(Align2::CENTER_CENTER, [0.0, 0.0])`.

### P1 — Layout, Iconography & Information Architecture Parity

* \[x\] **3-zone top header bar + compact menu bar (`app.rs`):** Replace the 9 heavy bordered text buttons with a slim menu bar (`File`, `Edit`, `Clips`, `View`, `Tools`, `Help`) + clean icon-first toolbar (Left: `Open`, `Save`, `Undo`, `Redo`; Center: dark media metadata pill `filename · res · codec · fps`; Right: Camera, Gear, and Max Blue `Export` CTA).

* \[x\] **Full geometric vector icon set (`theme.rs`):** Add crisp 1.5 px geometric icons for Open, Save, Undo, Redo, Camera, Gear, Export, Prev/Next Cut, Step ±1f, Skip ±5s, Loop, Speaker/Mute, In/Out, Split, Merge, Trash, Snap, Pin, and Jump.

* \[x\] **Timeline track gutter & in-clip labels (`timeline.rs`):** Add dedicated left track-header column (`TC`, `V1`, `A1`), dark pill clip labels inside timeline segments (`Hero Sequence · 51.7s`), right-edge ruler padding, and a slim bottom status bar (`Keep Mode: ...` | `47 keyframes indexed`).

* \[x\] **Sidebar clip card & inspector cleanup (`sidebar.rs`):** Switch to clean 2-line clip cards (Title left + right-aligned duration on row 1; single-line `start – end` on row 2), move color swatches into a cleaner context menu / popover, place full-width `Play Clip` + `Preview All` buttons below the list, and add live `Length: 51.700s (3099 f)` readout + icon Pin/Jump buttons in Inspector.

### P2 — Dialog & Brand Polish

* \[x\] **2-column Export Media dialog (`dialogs.rs`):** Match Python v3.2.0's 2-column card layout (`FORMAT` + `OPTIONS` radio cards with descriptions on left; `OUTPUT FILE` + grouped `Audio` / `Subtitles` checklists + `Lang order` on right; metadata pills in header; HW encoder + CRF inside Re-encode).

* \[x\] **3-tab Preferences dialog (`dialogs.rs`):** Organize into `Export`, `Snapshots`, and `Timeline & Playback` tabs with Max Blue active tab indicator.

* \[x\] **About dialog (`dialogs.rs`):** Add centered VMAX white lockup, tagline (`VMAX Cut v3 — Precision at Speed`), and 2-column Keyboard Shortcuts cheat sheet (`Playback`, `Seeking`, `Trimming`, `Timeline`, `Project`).

## Session Log & Continuation Handoff

| Date | Milestone | Completed | Blockers / Next Step | 
| ----- | ----- | ----- | ----- | 
| 2026-11-21 | Setup & Audit | Audited `VMAXCut-v2.1.1.zip` (4,700 LOC, 20 tests) against `vmaxcut_v3_rust_blueprint.md`; created `VMAXCut_v3_TODO.md`. | Local Rust toolchain not installed in sandbox VM. | 
| 2026-11-21 | Full Rust v3 Port | Implemented complete `vmax-cut-v3` Rust codebase (`Cargo.toml`, `assets/brand/` from Brand Kit v1.1, `src/core/`, `src/player/`, `src/engine/`, `src/ui/`, `src/theme.rs`, `src/config.rs`, `src/main.rs`) and packaged `vmax-cut-v3.zip`. | Run `cargo test` & `cargo check` locally and wire platform GL `get_proc_address` in `src/ui/app.rs`. | 
| 2026-11-21 | Check & GL Wiring | Cleared all 3 `E0499` errors and 16 `dead_code` warnings; wired live `MpvGlRenderer` OpenGL FBO blit, Audio/Sub track selectors, and CSV Import/Export. | Run `cargo check`, `cargo test`, and `cargo run` locally with `libmpv-2.dll` + a test video. | 
| 2026-11-21 | Runtime Playback & Zoom Fixes | Switched `MpvEngine` to direct argv `mpv_command` (fixes Windows backslash/space `loadfile`), added non-blocking `mpv_wait_event` draining, decoupled viewport rendering from `ffprobe`, fixed `egui` `Ctrl+Wheel` `zoom_delta()` anchoring, and added `- / 1.0x / +` zoom buttons. | Re-extract and run `cargo run` to verify live playback, seeking, and timeline zoom. | 
| 2026-11-21 | Deep Playback & Switch Fix | Fixed upside-down video (`flip_y = true`), switched to full-viewport native `libmpv` `keepaspect=yes` + `video-rotate=auto` (prevents stale vertical boxes on video switch), switched `MpvEngine` to non-blocking `mpv_command_async`, added EOF-safe play/pause, FBO clear + state reset on video switch, and hardened timeline release seeking. | Extract cleanly over `D:\vmax-cut-v3`, run `cargo run`, and verify vertical <-> horizontal switching, play/pause, seek, and zoom. | 
| 2026-11-21 | Fix libmpv Init Regression | Removed invalid `video-rotate=auto` and `background=#000000` options from `MpvEngine::new()` (which returned `MPV_ERROR_OPTION_FORMAT`, leaving `self.mpv = None`), made non-essential mpv options best-effort, and added a persistent red engine-error banner in `app.rs`. | Extract over `D:\vmax-cut-v3` and run `cargo run` to verify playback, seek, zoom, and vertical/horizontal switching. | 
| 2026-11-21 | Playback & Scrubbing Verified | Fixed `vo_libmpv` stall, non-blocking FBO render, single-flight seek throttle, zero-latency mouse-down scrub, and 15/15 unit tests (`vmax-cut-v3-fixed.zip`). | Advance to Milestone 6 polish & portable release packaging. | 
| 2026-11-21 | Milestone 6 Polish & Packaging | Bundled `Inter-Regular.otf` + `RobotoMono-Regular.ttf` in `theme.rs`, added zoomed timeline pan scrollbar, added right-click segment context menu, added Export total-duration & mode summary, upgraded `build.rs`, and added `build_portable.ps1`. | Run `cargo test`, test end-to-end exports (Copy/SmartCut/Re-encode/FFV1/Cut mode), and run `.\build_portable.ps1 -Clean`. | 
| 2026-11-21 | Seek & Playback Performance Optimization | Removed blocking UI-thread verbose `mpv_debug.log` disk I/O (`c"v"` -> `c"warn"`), removed per-frame `glGetError()` GPU stalls, switched `MpvEngine` to 100% zero-blocking `mpv_observe_property` + `mpv_set_property_async`, matched Python v3.2.0 demuxer/decoder cache (`hr-seek-framedrop=yes`, `vd-lavc-threads=0`, `demuxer-max-back-bytes=32MiB`, `audio-buffer=0.05`, `video-latency-hacks=yes`), and added `[profile.dev]` optimization in `Cargo.toml`. | Extract over `D:\vmax-cut-v3`, run `cargo test` & `cargo run` (or `cargo run --release`), and compare timeline scrubbing smoothness against Python v3.2.0. | 
| 2026-11-21 | UI/UX Polish, Screenshot Tool & v3.2.0 FFmpeg Parity | Ported v3.2.0 FFmpeg PTS normalization (`setpts=PTS-STARTPTS`, `aresample=async=1:first_pts=0`, `yuv420p`, `mov_text`, FFV1 `flac`, concat `duration` + `-map 0`, 18 total unit tests); added VMAX Brand Kit lockup dropzone, richer HUD pill, shuttle speed selector, Loop toggle, and dedicated `vmax-cut-shots` Rust screenshot dev tool. | Run `cargo test` (18 tests) and `cargo run --bin vmax-cut-shots` to inspect all 9 UI screenshots. | 
| 2026-11-21 | UI/UX Visual Audit | Compared all 9 Rust v3 screenshots against Python v3.2.0 reference; logged P0–P2 visual & layout overhaul backlog in `VMAXCut_v3_TODO.md`. | Apply P0–P2 UI/UX overhaul to `theme.rs`, `app.rs`, `timeline.rs`, `sidebar.rs`, and `dialogs.rs`, then re-run `vmax-cut-shots`. | 
| 2026-11-21 | P0–P2 UI/UX Overhaul Complete | Implemented 3-zone icon header + menu bar, 2-row transport & editing dock (zero overlap), full 1.5 px geometric vector icon set, TC/V1/A1 timeline gutter + in-clip title pills, 2-line clip cards + live Length inspector, centered 2-column Export Media / 3-tab Preferences / Shortcuts About modals, and fixed `vmax-cut-shots` demo playhead. | Extract over `D:\vmax-cut-v3`, run `cargo test` (18 tests) and `cargo run --bin vmax-cut-shots` to verify the redesigned UI. | 
| 2026-11-21 | Micro-Polish Pass | Reserved permanent timeline pan-scrollbar rail (zero layout shift on zoom, aligned to V1/A1 tracks), fixed empty-state Play icon, made StepBack/StepFwd icons symmetric, aligned Export Media Re-encode card heights, and widened About dialog to 600 px. | Extract over `D:\vmax-cut-v3`, run `cargo test` & `cargo run --bin vmax-cut-shots`, and test end-to-end exports + `build_portable.ps1`. | 
| 2026-11-21 | Pro NLE Redesign & Phosphor Icons | Replaced custom vector icons with `egui-phosphor` (0.9), unified single top workspace bar (`☰` menu + middle-truncated media pill + `Ctrl+B` collapsible sidebar), built true 3-column zero-shift centered Transport Deck (fixed-width Timecode/Duration/Frame badge, always-present Aud/Sub selectors, fixed-width Keep/Cut toggle, fixed 505 px Export modal), added 7,550-keyframe LOD culling + perceptual waveform scaling (`peak.powf(0.65)`) + `2 px #8FA8FF` keyboard focus rings, and added `truncate_middle` unit test (19 tests total). | Extract over `D:\vmax-cut-v3`, run `cargo test` (19 tests), `cargo run --bin vmax-cut-shots`, and verify zero layout shift during 4K playback. |
| 2026-11-21 | Zero-Shift Modals & Fast NLE Filmstrip | Fixed Preferences tab width shift (locked 540x320 with fixed 484px card & aligned labels), wrapped Export Progress/Media text, reserved fixed Inspector error row, rewrote `thumbnails.rs` to 4-thread progressive fast `-ss -noaccurate_seek` extraction (populates 3-hour 4K movies in seconds), and upgraded `timeline.rs` to aspect-locked un-stretched NLE filmstrip tiling (21 tests total). | Extract over `D:\vmax-cut-v3`, run `cargo test` (21 tests), test a full-length movie + timeline zoom + Preferences tabs. |
| 2026-11-21 | Pro NLE Timeline Tracking & Exact Click Seek | Added 3-mode playback auto-scroll (`Page` default / `Smooth` centered / `Off`) in Preferences + toolbar, playhead-anchored zoom + dynamic max zoom (up to 250x for long movies), auto-reveal on all seeks/jumps/sidebar clicks/Inspector edits, edge auto-pan on drag/trim, reverse timeline->sidebar scroll sync, and exact-seek-on-press (eliminating keyframe flash on single click; 22 tests total). | Extract over `D:\vmax-cut-v3`, run `cargo test` (22 tests) and verify zoomed playback, sidebar jumps, and single-click seeks. |
| 2026-11-21 | Export Track Key Fix & Row 2 / Waveform / Color Polish | Fixed linked Audio/Subtitle export checkboxes by keying `selected_track_ids` on globally unique `stream_index` instead of per-type `track_id` (updated `ffmpeg_builder.rs` regression test), centered & styled the fixed-width `Page` auto-scroll button with a separator next to `Keep Mode`, replaced zoomed-in sparse waveform sticks with filled proportional bars, and switched default clip color to uniform VMAX Max Blue (`#2F5BFF`) with manual 8-color tagging via right-click. | Extract over `D:\vmax-cut-v3`, run `cargo test` (22 tests) and verify independent Audio/Sub toggles in Export Media. |
| 2026-11-21 | Backward Seek Optimization, Follow Modes & UX Copy Audit | Increased mpv backward/forward RAM cache to 128 MiB and added single-flight coalescing for backward frame-stepping (`frame-back-step`) and relative seeks (`Left`/`Right`/`Up`/`Down`) to eliminate 4K HEVC backward GOP pileup; fine-tuned `Paged` / `Smooth` / `Off` timeline follow modes across playback, keyboard navigation, and explicit sidebar jumps; completed full UX copy audit across modals, HUD, status bar, and tooltips. | Extract over `D:\vmax-cut-v3`, run `cargo test` (22 tests) and test backward stepping/seeking + `Paged`/`Smooth`/`Off` follow modes. |
| 2026-11-22 | Phase 1: Native Rust SmartCut (`rsmpeg`) | Implemented native in-process SmartCut engine (`src/engine/nal_tools.rs`, `src/engine/smart_cut_plan.rs`, `src/engine/smart_cut.rs`) via `rsmpeg 0.18` + `num-rational 0.4`, porting all 7 frame-precision invariants (AVCC/HVCC/Annex-B NAL filtering, hybrid HEVC CRA/RASL recoding, remux BSFs, `sps-id=3`/x265 extradata/`hev1` tag, 15-frame min-heap reorder, monotonic timestamp fixer, exact rational math) plus O(1)-RAM streamed audio and cut-clamped subtitles; wired `ExportMode::SmartCut` natively in `export_runner.rs` (eliminating external `smartcut.exe`), updated `build.rs` & `build_portable.ps1` for FFmpeg shared DLLs (28 unit tests total). | Follow Windows setup guide (LLVM + BtbN FFmpeg 8.0 shared to `D:\libs\ffmpeg`), extract over `D:\vmax-cut-v3`, run `cargo test` (28 tests) and test SmartCut on H.264/HEVC clips. |
| 2026-11-22 | Phase 2: Full Native FFmpeg (`rsmpeg`) Migration | Created shared RAII FFI layer (`src/engine/av_util.rs`) and migrated `probe.rs` (single-pass stream + keyframe index), `thumbnails.rs` (4-thread persistent in-process RGBA decoders), `waveform.rs` (`libswresample` `swr_alloc_set_opts2` streaming peaks), and `export_runner.rs` (native single-pass Copy, Re-encode H.264/AAC with HW encoders & `AVAudioFifo`, archival FFV1/FLAC, and in-process luma `cropdetect`). Updated `build_portable.ps1` to ship zero external `ffmpeg.exe`/`ffprobe.exe`/`smartcut.exe` binaries. | Extract `vmax-cut-v3-native-ffmpeg.zip` over `D:\vmax-cut-v3`, run `cargo test` (28 tests), `cargo run --bin vmax-cut`, and `.uild_portable.ps1 -Clean`. |
| 2026-11-22 | Architecture Deepening (3 Strong Recommendations) | Deepened `src/engine/av_util.rs` (`BsfCtx` + EAGAIN-resilient `CodecCtx` pump methods) and removed ~525 LOC of duplicate FFI structs from `smart_cut.rs`; deleted dead CLI `ffmpeg_builder.rs` and created pure-Rust `src/engine/export_plan.rs` (`plan_export_jobs`, `resolve_selected_tracks`, filename/extension helpers) shared by `export_runner`, `smart_cut`, and `dialogs`; extracted deep pure-Rust `src/core/session.rs` (`EditingSession`) from `VmaxCutApp` with 4 headless workflow unit tests. | Extract `vmax-cut-v3-deep-arch.zip` over `D:\vmax-cut-v3` and run `cargo test` + `cargo check`. |
| 2026-11-22 | Native FFmpeg Integration Test Suite & ADR-0001 | Built in-process Synthetic Media Fixture generator & 5-point Decode-Integrity Oracle (`tests/common/mod.rs`), added 20 integration tests (`tests/engine_media_workers.rs`, `tests/engine_export_matrix.rs`, `tests/engine_smart_cut_matrix.rs`, `tests/config_and_ui_headless.rs` — 16 default CPU + 4 `#[ignore]` GPU/mpv/real-media), exposed `run_export_job_headless`, updated `GLOSSARY.md`, and recorded `docs/adr/0001-in-process-synthetic-media-test-suite.md` (47 total tests). | Extract `vmax-cut-v3-test-suite.zip` over `D:\vmax-cut-v3`, run `.\scripts\check.ps1` (default 43 tests), and optionally `cargo test -- --ignored` for NVENC/QSV/mpv. |

## UI Design, Accessibility & Copy Polish (Completed)
- [x] Applied all 11 P0–P2 audit fixes (AccessKit labels, WCAG 2.1 AA `CUT_DANGER_FILL` & `BORDER_STRONG`, empty-state welcome copy, truncated path tooltips, Preferences Export alignment, consistent US English & `clip` terminology, subtitle helper text, `HH:MM:SS.mmm` Mark-In pill, Export footer summary, and humanized engine/About copy).

## Cut Seam Still-Frame & Performance Fixes (Completed)
- [x] Fixed frozen/still frames between cuts & merged clips across Smart Cut (encoder flush + IDR on cut jumps, same-GOP backward seek & clean re-decode, clip-boundary subtitle clamping, overhanging audio frame drop), Stream Copy (trailing B-frame drain + actual video end offset), and Re-Encode/FFV1 (per-clip decoder flush + audio FIFO/PTS resync).
- [x] Fixed performance bottlenecks: `AVDISCARD_ALL` on unused streams in `probe`, `waveform`, `scan_container`, `VideoCutter`, `AudioSubStreamer`, and `cropdetect`; `preset=fast` on Smart Cut x264/x265 edges; 5s direct seek threshold in `fetch_packets`/`AudioSubStreamer`; cached RAII `SwsScaler`.

## Phase 1: Export Checkboxes & True Range Multi-Select (Completed)
- [x] Added `Segment::enabled` (default `true`, backward-compatible JSON) and `UndoCommand::SetEnabled`.
- [x] Filtered `SegmentStore::export_ranges` by `enabled` in both Keep Mode and Cut Mode.
- [x] Added true `Shift+Click` contiguous range selection (`selection_anchor_uid`), `Ctrl+A` Select All, `X` toggle export selection, per-clip export checkboxes, **All / None / Invert** header controls, **Export Only This Clip** context menu, and muted timeline rendering for unchecked clips.

## Phases 2–3: Customizable Workspace Layouts, Compact Rows & Batch Bar (Completed)
- [x] Added persisted `WorkspaceLayoutMode` (`Standard` / `Focus` / `Triage`), `SidebarSide` (`Left` / `Right`), `compact_clip_rows`, and `inspector_expanded` to `AppSettings`.
- [x] Added single-press `Tab` layout cycling and a top-bar 3-mode switcher (`Std` | `Focus` | `Triage`).
- [x] Added 1-Line / 2-Line density toggle, inline clip name filter, 2-column Clip Triage grid, collapsible Inspector accordion, and contextual Batch Actions bar when 2+ clips are selected.

## Phase 4: Export Scope Pill, Estimated Size & Shot Captures (Completed)
- [x] Added `SegmentStore::export_ranges_with_scope` and Export Media header scope toggle (`Checked (N)` vs `All (M)`).
- [x] Added estimated output size pill (`~MB`/`~GB`) and zero-clip Start Export guard in `src/ui/dialogs.rs`.
- [x] Updated About shortcuts grid and added `10_workspace_triage_mode.jpg` & `11_batch_selection_bar.jpg` to `vmax-cut-shots`.

## Hybrid CLI Engine Rearchitecture (ADR-0002 — Completed)
- [x] Replaced in-process `rsmpeg` C FFI (`av_util.rs`, `nal_tools.rs`, `smart_cut_plan.rs`, 5,524 LOC / 286 `unsafe`) with deep `src/engine/cli_tools.rs` subprocess seam + safe `ffmpeg`/`ffprobe`/`smart-media-cutter` adapters (1,890 LOC / 0 `unsafe`).
- [x] Removed `rsmpeg` & `num-rational` from `Cargo.toml` and FFmpeg SDK link paths from `build.rs`; preserved native `libmpv2` OpenGL FBO playback and updated `scripts/check.ps1` + CLI test oracle.
