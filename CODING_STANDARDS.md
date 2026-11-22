# VMAX Cut v3 — Coding Standards (Review Guide)

Mechanical rules (`cargo fmt`, `cargo clippy -D warnings`, `src/core/` purity, FFmpeg FFI locality, zero subprocess spawns) are enforced by `.\scripts\check.ps1`. Use this file during review for judgement calls no linter can catch.

## 1. Zero-Shift UI Layout (`src/ui/`)

- Keep modal heights fixed across tabs and radio-mode switches (`Export Media`: `710×505px`, `Preferences`: `540×320px`). Disable inactive controls instead of conditionally unmounting them.
- Keep transport readouts fixed-width with tabular monospace (`Timecode`, `Duration`, `F | N` badge) so playback digits never jitter neighboring buttons.
- Reserve permanent space for dynamic chrome (timeline scrollbar rail, Inspector validation error row) so showing/hiding them never shifts siblings.
- Isolate Phosphor icons in `FontFamily::Name("phosphor")` so `Inter-Regular.otf` never hijacks Private Use Area glyphs.

## 2. Pro NLE Timeline & Seeking Semantics (`src/ui/timeline.rs`, `src/player/mpv_engine.rs`)

- Anchor timeline zoom on the effective playhead/cursor position and honor `TimelineScrollMode` (`Paged`, `Smooth`, `Off`) across playback, keyboard steps, and sidebar jumps.
- Fire `seek_exact` immediately on timeline click press; switch to throttled `seek_scrub_throttled` only after dragging `>= 3 px`, settling with `seek_exact` on release (prevents single-click keyframe flash).
- Render filmstrip `V1` tiles aspect-locked and un-stretched (`O(visible_tiles * log N)`), and cull keyframe diamonds by pixel density (`>= 7 px` spacing).
- Coalesce backward frame steps and relative seeks as single-flight requests so 4K HEVC GOP decoding never piles up.

## 3. SmartCut Frame-Precision Invariants (`src/engine/smart_cut.rs`, `nal_tools.rs`, `smart_cut_plan.rs`)

Preserve all 7 invariants on any SmartCut change:
1. Parse both 4-byte length-prefixed (AVCC/HVCC) and Annex-B start codes for H.264/HEVC NAL filtering.
2. Hybrid-recode HEVC CRA GOPs with RASL frames when a cut discontinuity precedes them (prime from `gop_index - 1`, re-encode only `PTS < CRA_PTS`, remux CRA + trailing untouched).
3. Apply remux bitstream filters (`h264_mp4toannexb`, `hevc_mp4toannexb`, `dump_extra`) when input extradata is not Annex-B.
4. Prevent parameter-set collisions (`sps-id=3` for H.264; x265 extradata options + `repeat-headers=1:info=0` + `hev1` tag for HEVC in MP4/MOV; MPEG-TS tag normalization).
5. Buffer decoded frames in a 15-frame min-heap by PTS and release only when `frame_pts <= current_dts`.
6. Normalize output packets through `PacketTimestampFixer` (drop bogus flush DTS, enforce `dts > last_dts` and `pts >= dts`, backfill duration, strip `AV_PKT_FLAG_DISCARD`).
7. Keep timestamp arithmetic in exact `Ratio<i64>` (`num-rational`), stream audio in O(1) RAM, and clamp subtitle cue durations to `segment_end_pts - orig_pts`.

## 4. Track Selection & UX Copy

- Key export track selection (`selected_track_ids`) on globally unique `TrackInfo::stream_index`, never per-type `track_id`.
- Use concise American English (`Canceling export...`), consistent mode labels (`Paged` / `Smooth` / `Off`), and accurate singular/plural counts (`1 clip` vs `2 clips`).
