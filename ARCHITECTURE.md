# VMAX Cut v3 — Rust (`egui` + `glow` + `libmpv2`) Vibe-Coding Blueprint

Drop this file into your new repository as `ARCHITECTURE.md` (or paste it as your initial system/project prompt in your coding agent). It carries forward everything that worked in VMAX Cut v2.1.0 while baking in every architectural fix from the audit.

## 1. Starter Prompt (Paste Into Your Coding Agent)

> You are building **VMAX Cut v3**, a native, high-performance, PTS-accurate segment video trimmer written in **Rust** using **`eframe` / `egui` (pinned to the `glow` OpenGL backend)**, **`libmpv2`** (via `mpv_render_context` OpenGL FBO compositing), **`rfd`** (native file dialogs), and bundled **`ffmpeg` / `ffprobe`** (plus optional `smartcut`).
>
> **Non-negotiable architectural rules:**
> 1. **Always use `Renderer::Glow` (`egui_glow`)**, never `wgpu`, so `libmpv`'s OpenGL render context shares the same GL context for zero-copy 4K/60 fps video playback across Windows, macOS, and Linux (X11 + Wayland). Never use raw `wid` child-window embedding.
> 2. **Keep `src/core/` 100% UI-agnostic** (zero `egui` or `mpv` imports) with full unit tests (`cargo test`). Store all segment boundaries in exact `f64` PTS seconds—never truncated integer frames.
> 3. **Never write cache files inside the user's video directory.** All thumbnail and waveform caches go under the OS cache directory (`dirs::cache_dir()`) with bounded LRU eviction.
> 4. **Tag every background job (probe, thumbnails, waveform) with a monotonic `u64` `MediaGenerationId`** and an `AtomicBool` cancel flag so rapidly switching files immediately cancels old workers and discards stale messages.
> 5. **Never block the UI thread.** All `ffprobe`, `ffmpeg`, `cropdetect`, and export jobs run on background worker threads communicating over bounded channels (`crossbeam_channel` or `std::sync::mpsc`) and call `ctx.request_repaint()` only when state changes.
> 6. **Route all UI styling through `src/theme.rs`.** Never leave raw default `egui` grey chrome; follow the spacing, typography, and dark-surface hierarchy defined in Section 6.
> 7. **Build one milestone at a time** (Section 7), keeping `cargo check` and `cargo test` green at the end of every step.

---

## 2. Verified Crate Stack & `Cargo.toml` Skeleton

| Crate | Role | Key Configuration Note |
| :--- | :--- | :--- |
| [`eframe`](https://crates.io/crates/eframe) | Native windowing + `egui` host | Disable `wgpu`, enable `glow`, and set `NativeOptions::renderer = eframe::Renderer::Glow` |
| [`egui`](https://github.com/emilk/egui) | Immediate-mode GPU UI & 60 fps timeline painter | Use `ui.painter()` for ruler, filmstrip, waveform, segments, trim handles, and playhead |
| [`libmpv2`](https://crates.io/crates/libmpv2) | Safe Rust bindings for `libmpv` 2.0+ (`mpv >= 0.35`) | Use `mpv_render_context` OpenGL FBO rendering; set `input-default-bindings=no`, `osc=no`, `keep-open=yes`, `hr-seek=yes` |
| [`rfd`](https://crates.io/crates/rfd) | Native OS open/save/folder dialogs | Cross-platform (Windows, macOS, Linux GTK3 / XDG Portal) |
| [`dirs`](https://crates.io/crates/dirs/versions) | Standard OS cache & config directories | Replaces `.vmax_cut_cache/` inside source video folders |
| `serde` + `serde_json` + `csv` | Project `.json` (v2 + legacy v1 migration) & `.csv` I/O | Preserve exact v2.1.0 JSON/CSV schema compatibility |
| `image` | Decode extracted thumbnail JPEGs into RGBA for `egui::TextureHandle` | Upload thumbnails once to GPU textures; never re-decode per frame |
| `crossbeam-channel` | Lock-free worker ↔ UI message passing | Clean non-blocking `try_recv()` drain at the top of `App::update` |
| `uuid` | Unique segment IDs | 10-char hex UIDs matching v2.1.0 project files |

```toml
[package]
name = "vmax-cut"
version = "3.0.0"
edition = "2024"

[dependencies]
eframe = { version = "0.34", default-features = false, features = ["glow", "default_fonts", "accesskit"] }
egui = "0.34"
egui_glow = "0.34"
glow = "0.16"
libmpv2 = { version = "4", features = ["render"] }
rfd = "0.17"
dirs = "6"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
csv = "1"
image = { version = "0.25", default-features = false, features = ["jpeg", "png"] }
crossbeam-channel = "0.5"
uuid = { version = "1", features = ["v4"] }
```

*(Note: Verify exact latest compatible minor versions with `cargo add` when initializing the project; the critical invariant is `eframe` with `default-features = false, features = ["glow", ...]` and `NativeOptions { renderer: eframe::Renderer::Glow, .. }`.)*

---

## 3. Target Module Architecture

```text
src/
├── main.rs                  # CLI arg parsing (optional video/project path) + eframe::run_native (Glow)
├── config.rs                # Portable mode detection, bin/ tool resolution, OS cache/config paths, settings.toml/json
├── theme.rs                 # Strict modern dark egui::Visuals, typography, spacing tokens, styled widget helpers
├── core/
│   ├── mod.rs
│   ├── models.rs            # TrackInfo, MediaInfo, Segment (f64 PTS), CutMode, ExportMode, ExportJobConfig
│   ├── timecode.rs          # format_timecode, parse_timecode, clamp_time, seconds_to_frame, snap_to_nearest_keyframe
│   ├── segment_store.rs     # Add/delete/update/split/merge, Keep vs. Cut inversion, v1/v2 JSON & CSV I/O
│   └── undo.rs              # Pure-Rust UndoStack with atomic Transaction support (fixes N-entry multi-color undo)
├── player/
│   ├── mod.rs
│   ├── mpv_engine.rs        # libmpv2 instance, property observers, 30 Hz throttled keyframe seek + exact seek
│   └── gl_renderer.rs       # OpenGL FBO + texture owned by egui_glow; mpv_render_context render callback
├── engine/
│   ├── mod.rs
│   ├── probe.rs             # ffprobe streams + keyframe index (cached on MediaInfo; never re-probed on export)
│   ├── thumbnails.rs        # Single-pass ffmpeg fps filter (or bounded 4-worker pool) -> OS cache dir + LRU
│   ├── waveform.rs          # Streaming 64 KB chunk peak reducer (no full-PCM RAM buffer) + disk peak cache
│   ├── ffmpeg_builder.rs    # Pure, unit-tested command builders (Copy, SmartCut, HW/SW Re-encode, FFV1, Concat)
│   └── export_runner.rs     # Cancellable export + cancellable cropdetect + escaped concat manifest + progress
└── ui/
    ├── mod.rs
    ├── app.rs               # VmaxCutApp state, worker channel drain, playback queue, drag-and-drop, close guard
    ├── shortcuts.rs         # Focus-safe shortcut dispatcher (yields whenever ctx.wants_keyboard_input() is true)
    ├── viewport.rs          # Empty dropzone vs. egui::PaintCallback / registered GL texture for live mpv video
    ├── timeline.rs          # Single-canvas 60 fps painter: ruler, keyframes, filmstrip, waveform, segments, handles
    ├── sidebar.rs           # Multi-select segment list, context menu, clip inspector (In/Out pin & jump)
    └── dialogs.rs           # Export modal (mode/tracks/HW encoder/template preview), Preferences, Progress, About
```

---

## 4. Core Behaviors to Preserve from v2.1.0

1. **PTS-first model (`core/models.rs`):** Segments use exact `f64` `start_sec`/`end_sec` with a 10 ms minimum floor (`MIN_SEGMENT_DURATION = 0.01`). Frame indices are display-only via `round(seconds * fps)` (never floor truncation).
2. **Legacy v1 migration:** Loading a project `.json` or `.csv` with `start_frame`/`end_frame` automatically converts to PTS seconds using `fallback_fps`.
3. **Keep vs. Cut mode:** `export_ranges(media_duration)` returns ordered segments in `Keep` mode, or merges overlapping cut regions and returns their complement in `Cut` mode (rendered with diagonal red hatching on the timeline).
4. **Focus-safe shortcuts (`ui/shortcuts.rs`):** Check `ctx.wants_keyboard_input()` before dispatching single-key editing shortcuts (`Space`, `,`, `.`, `Left`/`Right` ±5 s, `Up`/`Down` ±60 s, `Home`/`End`, `Ctrl+Left`/`Ctrl+Right` cut boundaries, `I`, `O`, `Esc`, `S`, `M`, `Del`, `Enter`, `Ctrl+Enter`, `Ctrl+±/0`, `F5`, `F12`). Pressing `Esc` inside a text input clears focus instead of canceling the In point.
5. **Throttled scrubbing (`player/mpv_engine.rs`):** Coalesce drag/hover seeks to ~30 Hz (33 ms) using `absolute+keyframes`, then fire a single `absolute+exact` seek on mouse release. Keep passive hover scrubbing **off by default** (show a non-intrusive ghost hairline + floating timecode pill instead).
6. **Non-blocking in-app preview & external EDL:** Maintain a `VecDeque<(f64, f64)>` playback queue for "Play Clip" and "Preview All", plus optional external `mpv edl://...` launch.

---

## 5. Mandatory v3 Fixes (Addressing All 10 Audit Findings)

| # | v2.1.0 Audit Issue | Required v3 Rust Implementation |
| :--- | :--- | :--- |
| 1 | Raw `wid` breaks Wayland & overlays | Render `libmpv` into an OpenGL FBO via `mpv_render_context` and register the texture with `egui_glow` (`painter.register_native_texture`), drawing it as a normal `egui::Image` so overlays and Wayland work cleanly ([libmpv embedding docs](https://github.com/mpv-player/mpv-examples/blob/master/libmpv/README.md), [Cinebox egui+mpv pattern](https://dev.to/serbyte/integrating-mpv-video-player-into-rust-based-cinebox-gui-for-cross-platform-4k-hdr-support-ic6)). |
| 2 | 44 sequential FFmpeg spawns + folder pollution | Extract thumbnails in **one** `ffmpeg` invocation (`-vf "fps=<count/duration>,scale=-2:56"` or a 4-thread seek pool for long files) into `dirs::cache_dir()/vmax-cut/thumbs/<hash>/` with LRU size cap (e.g., 256 MB). |
| 3 | Waveform buffers full PCM in RAM | Stream `ffmpeg -vn -ac 1 -ar 4000 -f s16le pipe:1` in 64 KB chunks, computing running min/max per bucket incrementally, emitting progressive updates to the UI, and caching the 900 `f32` peaks on disk. |
| 4 | Double-probing on every export | Pass the already-probed `Arc<MediaInfo>` (including `keyframes: Vec<f64>`) directly into `ExportJobConfig`. |
| 5 | Uncancelled probe thread & stale signals | Give every media load a monotonic `generation: u64` + `Arc<AtomicBool>` cancel handle; kill active child processes (`child.kill()`) on load/cancel and drop any channel message whose `generation != current_gen`. |
| 6 | Full CPU timeline redraw on mouse move | `egui` renders via GPU; additionally pre-upload thumbnail textures once and avoid O(N) segment scans per waveform bar by precomputing sorted active-segment intervals or checking against a two-pointer cursor. |
| 7 | `xdg-open` fails on macOS | Use platform-conditional reveal (`explorer` on Windows, `open` on macOS, `xdg-open` on Linux) or the `open` crate. |
| 8 | Blocking `cropdetect` & unescaped concat list | Run `cropdetect` with a cancellable `Child` handle polling the cancel flag; escape single quotes in FFmpeg concat manifest paths (`'` -> `'\''`). |
| 9 | Hardcoded `libx264` & stale Settings sync | Expose encoder selector in Export Dialog (`x264` CPU, `h264_nvenc`, `h264_qsv`, `h264_vaapi`, `h264_videotoolbox`, plus CRF/CQ slider), and apply **all** Preferences changes (both `hover_scrub` and `snap_keyframes`) immediately on save. |
| 10 | Multi-color pushes N undo commands | Implement `UndoCommand::Batch(String, Vec<UndoCommand>)` so multi-segment color edits undo/redo in one step. |

---

## 6. Modern Dark UI Guardrails (`src/theme.rs`)

To prevent `egui` from looking like a default developer inspector, enforce these rules in `src/theme.rs` and apply them once at startup (`apply_theme(&cc.egui_ctx)`):

* **4-tier dark surface hierarchy:** Canvas `#0A0B0E` (viewport & timeline track), Primary panel `#14161B`, Elevated cards/toolbar `#1C1F26`, Interactive controls `#252932` (hover `#2F3542`, active `#394050`).
* **Restrained single accent:** Primary CTA / active selection `#2F5BFF` (hover `#446DFF`), high-contrast secondary accent `#8FA8FF` for focus rings, keyframes, and active waveform peaks, `#FF453A` strictly for playhead and Cut-mode danger/hatching.
* **Generous spacing & crisp geometry:** `item_spacing = vec2(8.0, 8.0)`, `button_padding = vec2(12.0, 6.0)`, `window_rounding = 8.0`, widget rounding `6.0`, subtle `1.0 px` strokes (`#2A2E37` idle, `#404654` hover, `2.0 px` `#8FA8FF` keyboard focus).
* **Bundled fonts:** Embed a clean sans-serif (e.g., Inter or IBM Plex Sans) for UI and a tabular monospace (e.g., JetBrains Mono) for timecodes, frame counters, and inspector inputs so numbers never jitter during playback.
* **Custom icon buttons:** Render crisp minimalist geometric icons (SVG rasterized once at 2x via `resvg`/PNGs or simple `egui::Painter` vector paths) instead of text-only transport buttons.

---

## 7. Phased Vibe-Coding Roadmap

Build and verify in this exact order—do not ask the AI to generate the entire app in one shot:

1. **Milestone 1 — Shell, Theme & Zero-Copy `libmpv2` Viewport:** Set up `Cargo.toml` (`eframe` `glow`), `src/theme.rs`, empty drag-and-drop viewport, and `gl_renderer.rs` rendering a loaded video into an OpenGL FBO texture inside `egui`. *Verify: 4K video plays smoothly at 60 fps, resizes cleanly, and resizes/overlays work with zero flicker.*
2. **Milestone 2 — Transport Bar & Focus-Safe Shortcuts:** Wire play/pause, frame step (`,`/`.`), ±5 s / ±60 s jumps, volume/mute, track selector popups (video/audio/sub), tabular timecode + frame badge, and `shortcuts.rs` yielding to text inputs.
3. **Milestone 3 — Pure-Rust Core + Unit Tests:** Port `models.rs`, `timecode.rs`, `segment_store.rs` (Keep/Cut inversion, split, merge, v1/v2 JSON & CSV), and atomic `undo.rs`. *Verify: port all 17 unit tests from v2.1.0 and pass `cargo test`.*
4. **Milestone 4 — 60 fps Custom Timeline (`ui/timeline.rs`):** Build the unified `ui.painter()` timeline with horizontal scroll + `Ctrl+Wheel` zoom (1x–20x), segment overlays, Cut-mode diagonal hatching, draggable left/right trim handles, keyframe diamonds, non-intrusive ghost hover hairline + timecode pill, and 30 Hz throttled scrubbing.
5. **Milestone 5 — Async Media Workers:** Add generation-tagged, cancellable `probe.rs` (ffprobe streams + keyframes), `thumbnails.rs` (single-pass/pooled extraction to OS cache dir + GPU texture upload), and `waveform.rs` (streaming 64 KB chunk peak reducer + disk cache).
6. **Milestone 6 — Export Pipeline, Preferences & Polish:** Implement `ffmpeg_builder.rs` (unit-tested), cancellable `export_runner.rs` (Copy, SmartCut, Re-encode with HW presets, FFV1, cancellable `cropdetect`, escaped concat), `dialogs.rs`, Quick Snapshot (`F12`), unsaved-changes close guard, and portable release packaging.
