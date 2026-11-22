# VMAX Cut v3 — Architecture

Native, PTS-accurate video trimmer built in Rust 2024 with `eframe`/`egui` (`Renderer::Glow`), native `libmpv2` OpenGL FBO playback, and a Hybrid CLI Media Engine (`ffmpeg`/`ffprobe` + `smart-media-cutter`/`smartcut` via `src/engine/cli_tools.rs`). See `Cargo.toml` for exact crate versions and `docs/adr/0002-hybrid-cli-media-engine.md` for ADR-0002.

## Non-Negotiable Architectural Rules

1. **Renderer lock:** Pin `eframe` to `Renderer::Glow` (`egui_glow`) so `libmpv` renders zero-copy into a shared OpenGL FBO. Avoid `wgpu` and raw `wid` child windows.
2. **Pure, sealed `src/core/`:** Keep `src/core/` free of `egui`, `libmpv2`, and `rsmpeg` (enforced by `scripts/check.ps1`). `EditingSession` encapsulates `SegmentStore`, `UndoStack`, selection, and `pending_in` behind private fields and a narrow command/query interface.
3. **Single subprocess seam (`src/engine/cli_tools.rs`):** Route every external process spawn (`ffmpeg`, `ffprobe`, `smart-media-cutter`/`smartcut`, external `mpv`) through `cli_tools.rs` (enforced repo-wide by `scripts/check.ps1`). Keep `src/engine/` 100% safe Rust (zero `unsafe`).
4. **Generation-tagged worker coordination (`src/engine/coordinator.rs`):** `MediaCoordinator` owns `MediaGenerationId(u64)`, `Arc<AtomicBool>` cancellation tokens, worker channels, and probe-to-thumbnail/waveform fan-out so stale worker results are fenced in one place.
5. **Clean user directories:** Write thumbnail and waveform caches only under `dirs::cache_dir()/vmax-cut/` with a 256 MB LRU cap.
6. **Centralized theming:** Route all colors, typography, spacing, and isolated Phosphor icons (`FontFamily::Name("phosphor")`) through `src/theme.rs` (VMAX Brand Kit v1.1).

## Module Layout

```text
src/
├── main.rs                  # CLI arg parsing + eframe::run_native (Glow)
├── config.rs                # Portable mode, OS cache/config dirs, AppSettings, layout & scroll enums
├── theme.rs                 # VMAX Brand Kit v1.1 visuals, Inter + RobotoMono + isolated Phosphor fonts
├── bin/
│   └── vmax-cut-shots.rs    # Automated JPEG visual audit harness
├── core/                    # Pure Rust (zero UI/media deps, headless unit-tested)
│   ├── models.rs            # TrackInfo, MediaInfo (cached keyframes), Segment, CutMode, ExportMode, ExportJobConfig
│   ├── timecode.rs          # format_timecode, parse_timecode, clamp_time, seconds_to_frame, keyframe snapping
│   ├── segment_store.rs     # Add/delete/update/split/merge, Keep/Cut inversion, v1/v2 JSON & CSV I/O
│   ├── undo.rs              # UndoStack with atomic UndoCommand::Batch
│   └── session.rs           # Sealed EditingSession (private store, undo, selection, pending_in, playback_queue)
├── player/
│   ├── mpv_engine.rs        # Async libmpv2 engine, 128 MiB back-buffer, single-flight backward step/seek coalescing
│   └── gl_renderer.rs       # Shared OpenGL FBO + egui_glow native texture blit
├── engine/                  # 100% safe Rust Hybrid CLI workers (zero unsafe)
│   ├── cli_tools.rs         # Sole repo-wide subprocess seam (tool resolution, hidden/detached spawn, cancel, progress)
│   ├── coordinator.rs       # Deep MediaCoordinator (MediaGenerationId fencing, cancel tokens, probe fan-out)
│   ├── export_plan.rs       # Pure-Rust export planning (config assembly, MB estimate, lang priority, track/job planning)
│   ├── export_runner.rs     # ffmpeg CLI Copy, Re-encode (CPU/HW + filter_complex concat), and Archival FFV1+FLAC
│   ├── smart_cut.rs         # smart-media-cutter / smartcut CLI adapter + lossless ffmpeg track-selection post-pass
│   ├── probe.rs             # ffprobe metadata/keyframe indexer + ffmpeg cropdetect black-bar detector
│   ├── thumbnails.rs        # 4-thread progressive ffmpeg JPEG filmstrip worker + LRU disk cache
│   └── waveform.rs          # Streaming ffmpeg 4 kHz mono S16 peak reducer + 900-bucket disk cache
└── ui/
    ├── app.rs               # Thin VmaxCutApp coordinator routing typed actions to core, engine & player
    ├── top_bar.rs           # Unified Top Workspace Bar & app menu -> TopBarAction
    ├── transport.rs         # Zero-shift 3-column Transport Deck & Edit/Zoom Bar -> TransportAction
    ├── shortcuts.rs         # Focus-safe shortcut dispatcher (yields when ctx.wants_keyboard_input())
    ├── viewport.rs          # Dropzone & zero-copy GL FBO video viewport -> ViewportAction
    ├── timeline.rs          # 60 fps LOD-culled painter: filmstrip, waveform, segments -> TimelineAction
    ├── sidebar.rs           # Customizable Clip Bin, batch actions & Inspector -> SidebarAction
    └── dialogs.rs           # Fixed-height 2-column Export Media, 3-tab Preferences, Progress, About
```
