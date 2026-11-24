# VMAX Cut v3 — Architecture

Native, PTS-accurate lossless and smart video trimmer built in Rust 2024 with `eframe`/`egui` (`Renderer::Glow`), native `libmpv2` OpenGL FBO playback, and a Zero-Full-Scan Hybrid CLI Media Engine (`ffmpeg`/`ffprobe` + `smart-media-cutter` via `src/engine/cli_tools.rs`). See ADRs `0002`, `0003`, and `0004` in `docs/adr/`.

## Non-Negotiable Architectural Rules

1. **Renderer lock:** Pin `eframe` to `Renderer::Glow` (`egui_glow`) so `libmpv` renders zero-copy into a shared OpenGL FBO.
2. **Pure, sealed `src/core/`:** Zero `egui`, `libmpv2`, or `rsmpeg` (enforced by `scripts/check.ps1`). `EditingSession` encapsulates `SegmentStore`, `UndoStack`, selection, and `pending_in` behind private fields.
3. **Single subprocess seam (`src/engine/cli_tools.rs`):** Every external process spawn goes through `cli_tools.rs` (enforced repo-wide by `scripts/check.ps1`). Zero `unsafe` in `src/engine/`.
4. **Zero-Full-Scan loading (ADR-0004):** Opening a Source Video reads only container headers, streams, and chapters (`ffprobe -show_format -show_streams -show_chapters`). Keyframes are queried on demand in a narrow local window; windowed waveforms and thumbnails are deferred to a future phase.
5. **Best-of-all-worlds minimal 2-pane UX (ADR-0004):** Native window title bar holds the full filename; standard Desktop Menu Bar + slim Context Strip with non-blocking `Tracks (N/M)` popover; Dual-Scale Timeline (12 px Overview Ribbon + slim Detail track with Paged Follow) directly below the video player; single-row Transport & `Export (N)` bar below the timeline; focused Segments Panel with `Segment` nomenclature.
