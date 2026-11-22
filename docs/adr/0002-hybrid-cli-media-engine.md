# ADR-0002: Hybrid CLI Media Engine (`ffmpeg`/`ffprobe` + SmartCut Binary + Native `libmpv2`)

- **Status**: Accepted & Implemented
- **Date**: 2026-11-22

## Problem Statement

VMAX Cut v3's Phase 2 in-process FFmpeg migration (`rsmpeg 0.18`) grew `src/engine/` to **5,524 lines** and **286 `unsafe` blocks**, requiring matching FFmpeg 8.0 shared SDK headers (`D:/libs/ffmpeg`) and `libclang`/`bindgen` at build time. Despite that complexity, real-world exports still hit frozen/still frames between merged cuts (missing H.265 CRA-to-BLA NAL rewriting, AVCC/HVCC vs. Annex-B muxing mismatches, and raw packetized audio seam steps) and suffered poor throughput compared to the `ffmpeg.exe` already installed in the user's `PATH` (single-threaded CPU decode/scale/encode loop instead of FFmpeg 8's multi-threaded stage queues and zero-copy GPU pipelines).

## Deep-Module Architecture & Seam Placement

Using deep-module design principles (**Module**, **Interface**, **Depth**, **Seam**, **Locality**):

1. **Preserve the Existing Engine Seam**: `src/ui/` and `src/core/` continue crossing the exact same narrow interface (`WorkerMessage`, `spawn_*_worker`, `probe_media_cancellable`, `run_export_job_headless`, `detect_black_bars_cancellable`, `export_plan`). Zero UI or Core files require signature changes.
2. **Single Subprocess Seam (`src/engine/cli_tools.rs`)**: All external binary discovery (`ffmpeg`, `ffprobe`, `smart-media-cutter` / `smartcut`), Windows `CREATE_NO_WINDOW` console hiding, `AtomicBool` cancellation (`child.kill()`), `-progress pipe:1` parsing, and `stderr` tail capture live inside one deep module. No other engine module calls `Command::new`.
3. **Keep Native `libmpv2` OpenGL FBO (`src/player/`)**: Live viewport playback, scrubbing, and single-frame stepping genuinely require zero-copy in-process OpenGL rendering and remain untouched.
4. **Zero `rsmpeg` & Zero `unsafe` in `src/engine/`**: Removing `rsmpeg` and `num-rational` from `Cargo.toml` eliminates `D:/libs/ffmpeg` and `libclang` build dependencies.

## Module Responsibilities

- `src/engine/cli_tools.rs`: Tool resolution (`bin/` then `PATH`), hidden Windows process spawning, cancellable command runner, and `-progress pipe:1` parser.
- `src/engine/probe.rs`: `ffprobe -print_format json` metadata probe + `-skip_frame nokey` keyframe PTS extraction.
- `src/engine/waveform.rs`: Streaming `ffmpeg -vn -ac 1 -ar 4000 -f s16le pipe:1` folded into 900 peak buckets with `.peaks` disk cache.
- `src/engine/thumbnails.rs`: 4-thread progressive `ffmpeg -ss <t> -frames:v 1 -vf scale=-2:56 -f image2pipe -vcodec mjpeg` with JPEG disk cache & LRU eviction.
- `src/engine/export_runner.rs`: `ffmpeg` CLI for Lossless Copy (single-pass & `concat` demuxer merge), Re-Encode (CPU/NVENC/QSV/VAAPI/VideoToolbox + `filter_complex` `trim`/`atrim`/`aresample=async=1`/`concat`), Archival FFV1+FLAC, and `cropdetect=24:16:0`.
- `src/engine/smart_cut.rs`: `smart-media-cutter.exe` (or `smartcut.exe`) `--keep` CLI + automatic lossless `ffmpeg -c copy -map` post-pass when track filtering or language reordering is requested.

## Guardrails (`scripts/check.ps1`)

- `src/core/` purity: zero `egui`, `libmpv2`, or `rsmpeg`.
- Engine safety & locality: zero `rsmpeg` anywhere in the repo, zero `unsafe` in `src/engine/`, and `Command::new` localized strictly to `src/engine/cli_tools.rs`.
