# ADR-0001: In-Process Synthetic Media Fixtures & Decode-Integrity Oracle

- **Status:** Accepted
- **Date:** 2026-11-22

## Context

After migrating all media workers (`probe`, `thumbnails`, `waveform`, `export_runner`, `smart_cut`) to in-process FFmpeg C libraries (`rsmpeg 0.18`), Windows MSVC builds surfaced platform-specific FFI bugs (`AVERROR(EAGAIN) == -11` vs. bindgen `-35`, encoder send-frame buffer saturation) that pure unit tests could not catch. Committing real 4K/HEVC video fixtures to git would bloat the repository and slow CI, while mocking FFmpeg FFI would hide the exact C-library behavior we need to verify.

## Decision

1. **Generate Synthetic Media Fixtures in-process** via `rsmpeg::ffi` inside `tests/common/mod.rs` (compact `320×240`–`640×360`, 4–6 s H.264 closed-GOP MP4, HEVC open-GOP CRA/RASL MKV, letterboxed clip, and dual-language audio) into temporary directories so `cargo test` stays under ~25 seconds with zero committed media files.
2. **Verify every export through a 5-point Decode-Integrity Oracle** asserting: zero decode errors, strictly monotonic DTS with `PTS >= DTS`, output duration within tolerance, expected stream count/codecs/dimensions/dispositions, and color-coded per-second luma at In/Out boundaries.
3. **Tier hardware and heavy stress tests behind `#[ignore]`:** CPU encoding pipelines (`Copy`, `SmartCut` H.264/HEVC, `ReEncode` `libx264`+`aac`, `Ffv1`+`flac`, `Autocrop`, `probe`, `thumbnails`, `waveform`) run as hard pass/fail in default `cargo test` and CI; GPU encoders (`h264_nvenc`, `h264_qsv`), `libmpv2` live playback, and optional real 4K media (`VMAX_TEST_MEDIA_DIR`) run explicitly via `cargo test -- --ignored`.

## Consequences

- Every PR and local `.\scripts\check.ps1` run exercises the real FFmpeg C libraries end-to-end without repository bloat or external binaries.
- Hardware GPU encoders are not exercised on GPU-less CI runners and must be run explicitly on developer hardware via `cargo test -- --ignored`.
