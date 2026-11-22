# VMAX Cut v3 — Domain Glossary

Use these terms consistently across code, tests, docs, and reviews.

- **Segment (Clip):** A time interval `[start_sec, end_sec]` stored in exact `f64` PTS seconds (`MIN_SEGMENT_DURATION = 0.01`), identified by a 10-char hex `uid`. Displayed as "Clip" in the UI.
- **CutMode (`Keep` | `Cut`):** Determines whether marked segments are kept (`Keep`) or removed (`Cut`, inverted via `SegmentStore::export_ranges`).
- **EditingSession (`core::session::EditingSession`):** Pure-Rust owner of `SegmentStore`, `UndoStack`, `selected_uids`, `pending_in`, `playback_queue`, and `current_project_path`. Headless-testable seam between `VmaxCutApp` and domain state.
- **ExportPlan (`engine::export_plan`):** Pure-Rust planner converting `ExportJobConfig` into concrete `(PathBuf, Vec<(f64, f64)>)` output jobs and language-prioritized `SelectedTracks` keyed by globally unique `stream_index`.
- **SmartCut (`engine::smart_cut`):** Native in-process GOP-aware cutting mode that stream-copies interior GOPs untouched and re-encodes only partial boundary GOPs (plus HEVC CRA leading pictures).
- **GOP (Group of Pictures):** Packet sequence starting at a safe random-access keyframe (`H.264` IDR/SEI/SPS/PPS; `HEVC` BLA/IDR/CRA/VPS/SPS/PPS) and ending before the next keyframe.
- **CRA / RASL / RADL:** HEVC open-GOP concepts. A **CRA** (Clean Random Access, NAL 21) keyframe may be followed in decode order by **RASL** (NAL 8–9, references prior GOP) and **RADL** (NAL 6–7) leading pictures displayed before the CRA.
- **MediaGenerationId (`u64`):** Monotonic counter incremented on every media load so stale background probe, thumbnail, and waveform messages are discarded.
- **TimelineScrollMode (`Page` | `Smooth` | `Off`):** Timeline follow behavior during playback and keyboard navigation (labeled `Paged`, `Smooth`, `Off` in UI).
- **Render FBO (`player::gl_renderer::MpvGlRenderer`):** Shared OpenGL framebuffer texture rendered by `libmpv` and blitted directly by `egui_glow`.
- **Synthetic Media Fixture:** A deterministic short video generated in-process for automated tests, encoded with known GOP structure, per-second color bands, optional letterbox bars, and multi-language audio tracks.
- **Decode-Integrity Oracle:** Automated post-export verifier that re-opens an exported media file, decodes all frames and audio packets, and asserts timestamp monotonicity, duration accuracy, stream layout, and frame-exact In/Out pixel luma.
