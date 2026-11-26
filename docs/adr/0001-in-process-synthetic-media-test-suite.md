# ADR-0001: Synthetic Media Fixtures & Decode-Integrity Oracle

- **Status:** Accepted (Updated for ADR-0002 Hybrid CLI Engine)
- **Date:** 2026-11-26 (originally 2026-11-22)

## Context

Committing real 4K/HEVC video fixtures to git bloats the repository and slows CI, while mocking FFmpeg hides real container, timestamp, and codec-seam bugs. Following ADR-0002's migration from `rsmpeg` to the Hybrid CLI Media Engine (`ffmpeg`/`ffprobe` + `smart-media-cutter`), synthetic fixtures and decode verification run through the same CLI binaries used in production.

## Decision

1. **Generate Synthetic Media Fixtures on the fly** via `ffmpeg` `lavfi` inputs (`testsrc2` + multi-language `sine`) inside `tests/common/mod.rs` (compact `320×240`–`640×360`, 4–6 s H.264 closed-GOP MP4, HEVC open-GOP CRA/RASL MKV, and letterboxed clip) into RAII `TempTestDir` directories so `cargo test` stays fast with zero committed media files.
2. **Verify every export through a hardened Decode-Integrity Oracle** (`verify_media_output`) asserting:
   - Full decode via `ffmpeg -v error -xerror -i <out> -f null -` with exit code `0` and empty `stderr`.
   - Strictly monotonic video packet DTS with `PTS >= DTS` and non-zero packet count via `ffprobe`.
   - Monotonic decoded frame PTS with bounded maximum inter-frame gap (still-frame guard).
   - Output duration within tolerance and expected stream count, video codec, and dimensions.
3. **Tier hardware and heavy stress tests behind `#[ignore]`:** CPU pipelines (`Copy`, `SmartCut`, `ReEncode`, `Ffv1`, `Autocrop`, `probe`, `proptest` core invariants, and headless UI tests) run as hard pass/fail in default `cargo test --workspace --all-targets`; GPU encoders (`h264_nvenc`, `h264_qsv`), `libmpv2` live playback, and optional real 4K media (`VMAX_TEST_MEDIA_DIR`) run explicitly via `cargo test -- --ignored`. Smart Cut tests fail hard if `CI` is set and the binary is absent.

## Consequences

- Every local `.\scripts\check.ps1` and CI run tests the full workspace (including `crates/vmax-ui`) and real FFmpeg outputs without repository bloat or silent false-greens.
