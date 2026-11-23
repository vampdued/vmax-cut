# VMAX Cut v3

Native, PTS-accurate lossless and smart video trimmer written in Rust, built for instant opening of multi-hour 4K movies and fast segment extraction.

## Features

- **Zero-Full-Scan Instant Open**: Reads only container headers, stream metadata, and embedded chapters on open; keyframes are queried locally on demand.
- **Hybrid CLI Media Engine**: Native zero-copy `libmpv2` OpenGL FBO playback paired with `ffmpeg` / `ffprobe` via a single subprocess boundary (`src/engine/cli_tools.rs`), plus optional `smart-media-cutter` / `smartcut` CLI for frame-accurate Smart Cut exports.
- **DaVinci-Style Dual-Scale Timeline**: Permanently 100%-fit Full-Movie Overview Ribbon with dimmed outside-viewport mask and bright viewport bracket above a zoomable Detail Timeline (`Ctrl+Wheel` playhead-anchored zoom, `Wheel` pan, Paged Follow).
- **Focused Segments Panel**: Multi-select, export checkboxes, instant filter + `Check shown`, embedded chapter import, inline rename, `In`/`Out` timecode pinning, Keyframe-Snap honesty indicator, and live estimated export size.
- **3-Tier Export Pipeline**: Lossless Stream Copy (default, Separate files, Keep Source container, Same as Source folder), Smart Cut (frame-accurate boundary re-encode), and Re-encode / FFV1 Archival (NVENC, QSV, AMF, VAAPI, VideoToolbox, libx264/libx265), plus Audio-Only extraction and non-blocking `Tracks (N/M)` popover.

## Building

### Requirements

- Rust 1.85+ (Edition 2024)
- `libmpv` development libraries (`D:/libs/mpv` on Windows)
- `ffmpeg` and `ffprobe` in `PATH` (or bundled under `bin/`)
- Optional: `smart-media-cutter` (or `smartcut`) in `PATH` or `bin/` for Smart Cut mode

### Quick Start

```powershell
# Run full guardrail (fmt, clippy, all tests, core purity & subprocess seam checks)
.\scripts\check.ps1

# Launch the application
cargo run --bin vmax-cut

# Capture automated UI screenshots (no real video file required)
cargo run --bin vmax-cut-shots
```

## Architecture & Docs

- `ARCHITECTURE.md` — Module layout, threading model, and boundaries
- `GLOSSARY.md` — Canonical domain terminology (`Segment`, `Keep Mode`, `Cut Mode`, etc.)
- `CODING_STANDARDS.md` — Engineering guardrails and formatting rules
- `TODO.md` — Completed milestones, stabilization log, and deferred future roadmap

## License

MIT
