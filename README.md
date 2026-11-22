# VMAX Cut

Native, PTS-accurate lossless and smart video trimmer written in Rust.

## Features

- **Hybrid CLI Media Engine**: Native zero-copy `libmpv2` OpenGL FBO playback paired with `ffmpeg` / `ffprobe` in `PATH` and optional `smart-media-cutter` / `smartcut` CLI for frame-accurate Smart Cut exports.
- **Hardware Acceleration**: GPU and CPU encoding support (NVENC, QSV, AMF, VAAPI, VideoToolbox, and libx264/libx265).
- **Pro NLE UI**: GPU-composited viewport via `egui` (glow), playhead-anchored timeline zoom, customizable `Std | Focus | Triage` layouts, and multithreaded progressive filmstrip thumbnails.
- **Streaming Waveform**: Background 4 kHz mono peak aggregation via `ffmpeg` with disk caching.
- **Lossless Stream Copy**: Direct packet remuxing without generation loss.

## Building

### Requirements

- Rust 1.85+ (Edition 2024)
- `libmpv` development libraries (`D:/libs/mpv` on Windows)
- `ffmpeg` and `ffprobe` in `PATH` (or bundled under `bin/`)
- Optional: `smart-media-cutter` (or `smartcut`) in `PATH` or `bin/` for Smart Cut mode

### Quick Start

```powershell
# Run full guardrail (fmt, clippy, tests, purity & seam checks)
.\scripts\check.ps1

# Launch the application
cargo run --bin vmax-cut
```

## License

MIT
