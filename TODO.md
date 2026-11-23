# VMAX Cut v3 — Engineering To-Do & Stabilization Tracker

**Last Updated:** 2026-11-23

**Architecture:** Rust 2024 (`eframe`/`egui` + `glow` + `libmpv2` OpenGL FBO + `rfd` + `dirs` + `open` + Hybrid CLI `ffmpeg`/`ffprobe` + optional `smart-media-cutter`)

**Current Status:** v3 Hybrid CLI Rearchitecture, Zero-Full-Scan Instant Open, Pro NLE Shell, DaVinci-Style Dual-Scale Timeline, and Build/UI Stabilization Complete — **Next Up: Local `check.ps1` + `vmax-cut-shots` Visual Sign-Off & Portable Release**

---

## UI Overhaul Tracker (1-Component-at-a-Time Pass)

- [x] **Component 1 — Right Segments Panel (`src/ui/sidebar.rs`, `src/ui/app.rs`)**
  - Replaced all 5 unconstrained `ui.horizontal_centered` calls with bounded `fixed_row(ui, height, ...)` so the header anchors flush to the top of the panel (eliminating the blank top half).
  - Locked Segment cards to compact `50 px` height (`36 px` inner row + `6 px` top/bottom padding) with `3 px` left color stripe, `.truncate()` titles/timecodes, and aligned `24×24` Play & Delete buttons.
  - Reserved exact footer height (`138 px` / `102 px`) so `In/Out` pins, `Split · Merge · Toggle | Trash`, `Lossless Copy` honesty bar, and `Export total` stay permanently visible.
  - Added a `1 px` `BORDER_SUBTLE` divider stroke on `vmax_segments_panel`.
- [x] **Component 2 — DaVinci Resolve-Style Dual-Scale Timeline (`src/ui/timeline.rs`)**
  - Permanently 100%-fit Upper Overview Timeline (`22 px`) with dimmed outside-viewport scrim, bright draggable viewport window, and free playhead.
  - Lower Detail Timeline (`64 px`) opening at a smart magnified detail zoom (not duplicate `1.0x`), hard-clipped segment labels inside `seg_rect`, downward pentagon playhead handle on top ruler, ruler-drag panning, and removal of redundant `5 px` bottom scrollbar.
- [x] **Component 3 — Bottom Transport Bar (`src/ui/transport.rs`, `src/theme.rs`)**
  - True 3-column layout so Play/Step/Skip stays dead-center horizontally.
  - Fix `[F   710]` badge gap to centered `"F 710"`; unify `In`, `Out`, `Keep Mode`, and `Camera` button borders/heights; add compact Mute/Volume and playback speed (`1.0x`) controls.
- [x] **Component 4 — Top Menu Bar & Context Strip (`src/ui/top_bar.rs`)**
  - Lock all Context Strip controls to exact `24 px` height on one horizontal baseline.
  - Tone down `Header only` pill, align `Same as Source` button style with adjacent ComboBoxes, and unify Sidebar toggle + Settings gear icon frames.

---

## Architectural Guardrails

- [x] **Renderer lock:** `eframe` pinned to `Renderer::Glow` (`default-features = false`, `features = ["glow", "default_fonts", "accesskit"]`). Zero `wgpu` or raw `wid` embedding.
- [x] **Pure `src/core/`:** Zero `egui`, `eframe`, `libmpv2`, `std::process`, or `engine` imports in `src/core/`. Exact `f64` PTS seconds with `MIN_SEGMENT_DURATION = 0.01` and `DURATION_EPSILON = 1e-6` IEEE 754 guard.
- [x] **Sole subprocess seam:** All `Command::new` invocations routed exclusively through `src/engine/cli_tools.rs`; zero `rsmpeg` and zero `unsafe` in `src/engine/`.
- [x] **Zero-Full-Scan on open:** Header + stream + chapter probing only on open; on-demand local keyframe lookup (`Prev/Next Keyframe`, Smart Cut). Waveforms and filmstrip thumbnails intentionally deferred out of v1.
- [x] **Cancellation & generation safety:** Every background job tagged with `MediaGenerationId(u64)` + `Arc<AtomicBool>` cancel flag; child processes killed on cancel/switch and stale messages dropped.
- [x] **Centralized theming & terminology:** All styling in `src/theme.rs` (VMAX Brand Kit v1.1 + Inter + Roboto Mono + isolated Phosphor icons); canonical `Segment` nomenclature enforced across core, UI, and tests per `GLOSSARY.md`.

---

## Module Status Matrix (v3)

| Module | Status | Notes |
| --- | --- | --- |
| `src/main.rs` | `[x]` | `eframe::run_native` locked to `Renderer::Glow`, embedded VMAX icon, OS title bar filename |
| `src/config.rs` | `[x]` | Portable mode, `AppSettings` with full ADR-0003 defaults (`default_separate_export: true`, `SameAsSource`, `KeepSource`, `AutoRename`) |
| `src/theme.rs` | `[x]` | VMAX Brand Kit v1.1 dark theme, crisp `BORDER_STRONG` control borders, uniform `26 px` button heights, isolated Phosphor icons |
| `src/core/models.rs` | `[x]` | `Segment`, `TrackInfo`, `ChapterInfo`, `MediaInfo`, `ExportJobConfig`, `ContainerFormat`, `OutputDirMode`, `ConflictPolicy` |
| `src/core/segment_store.rs` | `[x]` | Keep/Cut inversion, split/merge, epsilon-safe `MIN_SEGMENT_DURATION`, v2 JSON + legacy v1 migration, CSV I/O |
| `src/core/session.rs` | `[x]` | Deep-module `EditorSession` owning `SegmentStore` + `UndoStack` + selection + chapter import |
| `src/core/timecode.rs` | `[x]` | `format_timecode`, `parse_timecode`, `clamp_time`, `seconds_to_frame`, `snap_to_nearest_keyframe` |
| `src/core/undo.rs` | `[x]` | Pure-Rust `UndoStack` with atomic `UndoCommand::Batch` |
| `src/player/mpv_engine.rs`, `gl_renderer.rs` | `[x]` | Zero-copy `libmpv2` OpenGL FBO renderer, async property observation, single-flight scrub/seek |
| `src/engine/cli_tools.rs` | `[x]` | Sole subprocess seam (`ffmpeg`, `ffprobe`, `smart-media-cutter`), cancellable runner, progress parser |
| `src/engine/probe.rs` | `[x]` | Zero-Full-Scan header/stream/chapter probe, on-demand local keyframe queries, `cropdetect` |
| `src/engine/export_plan.rs`, `export_runner.rs`, `smart_cut.rs` | `[x]` | Pure export planning, filesystem sanitization, 3-tier execution (Copy / Smart Cut / Re-encode / FFV1 / Audio-Only) |
| `src/ui/top_bar.rs` | `[x]` | Standard desktop Menu Bar + vertically centered Context Strip with non-blocking `Tracks (N/M)` popover |
| `src/ui/timeline.rs` | `[x]` | DaVinci Resolve Cut Page Dual-Scale Timeline (18 px permanently-fit Overview Ribbon with dimmed outside-viewport mask + zoomable Detail Timeline) |
| `src/ui/transport.rs` | `[x]` | Single balanced, vertically centered Bottom Transport, Marking, Preview Track, and `Export (N)` bar |
| `src/ui/sidebar.rs` | `[x]` | Focused Segments Panel (`376 px` default), `All/None`, chapter import, search filter, 3 px color stripe cards, unclipped `In`/`Out` timecode inputs |
| `src/ui/dialogs.rs` | `[x]` | Centered Export Media (`760x560`), Settings (`560x360`), Progress, and About/Shortcuts modals |
| `src/bin/vmax-cut-shots.rs` | `[x]` | Automated 11-state JPEG screenshot harness with demo chapters and clean `std::process::exit(0)` on Windows |

---

## Stabilization & UI Polish Completed (2026-11-23)

- [x] Fixed unescaped backslash character literal in `src/engine/export_plan.rs`.
- [x] Added `DURATION_EPSILON = 1e-6` in `src/core/segment_store.rs` to eliminate IEEE 754 underflow in `test_sealed_trim_pin_and_boundary_navigation`.
- [x] Completed ADR-0003 `AppSettings` fields and defaults (`default_separate_export: true`, `snap_keyframes: true`) in `src/config.rs`.
- [x] Aligned `tests/engine_media_workers.rs`, `tests/engine_export_matrix.rs`, and `tests/engine_smart_cut_matrix.rs` with current `FixtureSpec`, `ExportJobConfig`, and `rustfmt` rules.
- [x] Fixed `show_viewport` call signature and `media_duration` borrow in `src/ui/app.rs`, `scroll_x` borrow in `src/ui/timeline.rs`, unused imports in `src/engine/export_runner.rs`, and `MediaInfo.chapters` + `load_demo_state` signature in `src/bin/vmax-cut-shots.rs`.
- [x] Replaced Windows `ViewportCommand::Close` teardown crash (`0xc0000409`) in `vmax-cut-shots` with `stdout().flush()` + `std::process::exit(0)`.
- [x] Replaced all remaining user-facing `"Clip"` strings with `"Segment"` per `GLOSSARY.md`.
- [x] Upgraded Dual-Scale Timeline Overview Ribbon to 18 px permanently-fit with dimmed outside-viewport mask and crisp `FOCUS_RING` viewport bracket.
- [x] Removed `"All/None ▾"` tofu glyph, widened `In`/`Out` timecode inputs (`96 px` in `376 px` panel), added 3 px Segment color stripes, standardized Context Strip & Transport vertical centering (`horizontal_centered`), and strengthened dark-theme checkbox borders (`BORDER_STRONG`).

---

## Local Verification & Future Roadmap

### Immediate Verification (Windows)
- [ ] Run `.\scripts\check.ps1` and verify `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --all-targets`, core purity, and subprocess seam checks all pass green.
- [ ] Run `cargo run --bin vmax-cut-shots` and visually inspect updated `ui_screenshots/*.jpg`.
- [ ] Run end-to-end manual smoke test on a real 4K MKV/MP4 (Zero-Full-Scan instant open, Dual-Scale Timeline zoom/pan, Separate files Copy export, Smart Cut, and Audio-Only extraction).
- [ ] Build portable Windows bundle via `.\build_portable.ps1 -Clean`.

### Deferred Future Features (Post-v1)
- [ ] Opt-in background audio waveform strip (toggleable, disk-cached, non-blocking).
- [ ] Opt-in progressive timeline filmstrip thumbnails (toggleable, disk-cached, non-blocking).
- [ ] Batch file queue / multi-file project workspace.
