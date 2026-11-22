# VMAX Cut v3 — Architecture

Native, PTS-accurate video trimmer built in Rust 2024 with `eframe`/`egui` (`Renderer::Glow`), `libmpv2` OpenGL FBO playback, and in-process FFmpeg C libraries (`rsmpeg 0.18`). See `Cargo.toml` for exact crate versions.

## Non-Negotiable Architectural Rules

1. **Renderer lock:** Pin `eframe` to `Renderer::Glow` (`egui_glow`) so `libmpv` renders zero-copy into a shared OpenGL FBO. Avoid `wgpu` and raw `wid` child windows.
2. **Pure `src/core/`:** Keep `src/core/` free of `egui`, `libmpv2`, and `rsmpeg` (enforced by `scripts/check.ps1`). Store segment bounds in exact `f64` PTS seconds (`MIN_SEGMENT_DURATION = 0.01`); compute frame numbers for display only via `round(seconds * fps)`.
3. **In-process FFmpeg only:** Route all probing, thumbnails, waveforms, Smart Cut, Copy, Re-encode, FFV1, and `cropdetect` through `rsmpeg::ffi` and `src/engine/av_util.rs`. Zero `ffmpeg.exe`, `ffprobe.exe`, or `smartcut.exe` subprocesses.
4. **Centralized FFmpeg FFI:** Keep RAII FFmpeg structs (`InputCtx`, `OutputCtx`, `CodecCtx`, `BsfCtx`, `AvPkt`, `AvFrm`), `is_eagain()`, and EAGAIN-resilient pump loops inside `src/engine/av_util.rs`.
5. **Clean user directories:** Write thumbnail and waveform caches only under `dirs::cache_dir()/vmax-cut/` with a 256 MB LRU cap.
6. **Generation-tagged cancellation:** Tag every background media worker with `MediaGenerationId(u64)` + `Arc<AtomicBool>` over `crossbeam_channel` so rapid file switches cancel stale workers immediately.
7. **Centralized theming:** Route all colors, typography, spacing, and isolated Phosphor icons (`FontFamily::Name("phosphor")`) through `src/theme.rs` (VMAX Brand Kit v1.1).

## Module Layout

```text
src/
├── main.rs                  # CLI arg parsing + eframe::run_native (Glow)
├── config.rs                # Portable mode, OS cache/config dirs, AppSettings, TimelineScrollMode
├── theme.rs                 # VMAX Brand Kit v1.1 visuals, Inter + RobotoMono + isolated Phosphor fonts
├── bin/
│   └── vmax-cut-shots.rs    # 9-state automated JPEG visual audit harness
├── core/                    # Pure Rust (zero UI/media deps, headless unit-tested)
│   ├── models.rs            # TrackInfo, MediaInfo (cached keyframes), Segment, CutMode, ExportMode, ExportJobConfig
│   ├── timecode.rs          # format_timecode, parse_timecode, clamp_time, seconds_to_frame, keyframe snapping
│   ├── segment_store.rs     # Add/delete/update/split/merge, Keep/Cut inversion, v1/v2 JSON & CSV I/O
│   ├── undo.rs              # UndoStack with atomic UndoCommand::Batch
│   └── session.rs           # Deep EditingSession (store, undo, selection, pending_in, playback_queue, project I/O)
├── player/
│   ├── mpv_engine.rs        # Async libmpv2 engine, 128 MiB back-buffer, single-flight backward step/seek coalescing
│   └── gl_renderer.rs       # Shared OpenGL FBO + egui_glow native texture blit
├── engine/                  # 100% in-process FFmpeg C library workers (rsmpeg::ffi)
│   ├── av_util.rs           # Deep FFmpeg Media I/O module (RAII structs, BsfCtx, is_eagain, safe pump loops)
│   ├── export_plan.rs       # Pure-Rust export planning (track lang priority, keyframe snap, filename templates, jobs)
│   ├── nal_tools.rs         # Pure-Rust AVCC/HVCC/Annex-B H.264/HEVC NAL parser & x265 extradata extractor
│   ├── smart_cut_plan.rs    # Pure-Rust Ratio<i64> GOP cut planner, PacketTimestampFixer, subtitle duration clamper
│   ├── smart_cut.rs         # Native Smart Cut engine (all 7 frame-precision invariants + O(1)-RAM streamed audio)
│   ├── export_runner.rs     # Native single-pass Copy, Re-encode (CPU/HW + AAC), FFV1 (FLAC), and luma cropdetect
│   ├── probe.rs             # Single-pass libavformat metadata & keyframe indexer
│   ├── thumbnails.rs        # 4-thread persistent in-process RGBA thumbnail decoders + JPEG LRU cache
│   └── waveform.rs          # Streaming libswresample 4 kHz mono S16 peak reducer + 900-bucket disk cache
└── ui/
    ├── app.rs               # Thin VmaxCutApp egui + mpv shell delegating editing state to core::EditingSession
    ├── shortcuts.rs         # Focus-safe shortcut dispatcher (yields when ctx.wants_keyboard_input())
    ├── viewport.rs          # Dropzone & zero-copy GL FBO video viewport
    ├── timeline.rs          # 60 fps LOD-culled painter: aspect-locked filmstrip, waveform, segments, Paged/Smooth/Off follow
    ├── sidebar.rs           # Multi-select clip cards, context menu, clip Inspector
    └── dialogs.rs           # Fixed-height 2-column Export Media, 3-tab Preferences, Progress, About
```

## Hybrid CLI Media Engine (ADR-0002)
- `src/engine/cli_tools.rs` is the sole subprocess seam (`ffmpeg`/`ffprobe` in `PATH` + `smart-media-cutter`/`smartcut` CLI).
- Zero `rsmpeg` and zero `unsafe` blocks in `src/engine/`; native `libmpv2` OpenGL FBO remains in `src/player/`.
