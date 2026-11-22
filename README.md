# VMAX Cut

Native, PTS-accurate lossless and smart video trimmer written in Rust.

## Features

- **Native Smart Cut Engine**: In-process GOP-aware boundary re-encoding for H.264 and HEVC/H.265 with exact rational timestamp alignment.
- **Hardware Acceleration**: GPU and CPU encoding support (NVENC, QSV, AMF, VAAPI, VideoToolbox, and libx264/libx265).
- **Pro NLE UI**: GPU-composited viewport via `egui` (glow) and `libmpv2`, playhead-anchored timeline zoom, and multithreaded progressive filmstrip thumbnails.
- **Native Waveform**: In-process audio resampling via `libswresample` with continuous background peak aggregation.
- **Lossless Stream Copy**: Direct packet remuxing without generation loss.

## Building

### Requirements

- Rust 1.85+ (Edition 2024)
- libmpv development libraries (`D:/libs/mpv` on Windows)
- FFmpeg 8.0 shared libraries (`D:/libs/ffmpeg`)
- LLVM / Clang for bindgen

### Quick Start

```powershell
# Run the test suite
cargo test

# Launch the application
cargo run --bin vmax-cut
```

## License

MIT
