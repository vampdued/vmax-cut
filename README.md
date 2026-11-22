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
- libmpv development libraries plus an MSVC `mpv.lib` import library
- FFmpeg 8.x shared libraries (headers, import libraries, and runtime DLLs)
- LLVM / Clang for bindgen

### Native Library Configuration

Native paths are read from `FFMPEG_INCLUDE_DIR`, `FFMPEG_LIBS_DIR`, and
`MPV_LIB_DIR`. Keep them in an untracked `.cargo/config.toml`
(see [`.cargo/config.toml.example`](.cargo/config.toml.example)) or export them
in your shell; a committed `[env]` block would point CI at paths that only
exist on a developer machine.

### Quick Start

```powershell
# Run the test suite
cargo test

# Launch the application
cargo run --bin vmax-cut
```

## License

MIT
