# ADR-0003: Product Scope, Export Tiers, and Explicit Non-Goals

* **Status**: Accepted

* **Date**: 2026-11-23

## Decision

VMAX Cut is a focused, single-source video trimmer optimized for extracting songs and scenes from movies and long videos. We lock the export model to three ordered tiers — **1. Lossless Copy** (default, automatic Keyframe Snap with indicator and raw toggle), **2. Smart Cut** (frame-exact boundary re-encoding via `smart-media-cutter`), and **3. Re-encode / Intermediates** (opt-in H.264/HEVC compatibility plus secondary ProRes and FFV1 presets) — with **Separate Export** (`{filename} - {segment_name} [{start}-{end}]`) and **Keep** mode as defaults, **Merged Export** (`{filename}_merged`) and **Cut** mode as secondary toggles, and **Keep Source container** + **Same folder as Source Video** + **all tracks checked** (with manual per-track checkboxes, All/None toggles, Language Priority, and a collapsible Advanced remux drawer for `avoid_negative_ts`, `+faststart`, metadata/chapter preservation, merged segment chapters, and overwrite policy) as configurable defaults.

## Core Utilities & Explicit Non-Goals

* **Core v1 Utilities**: Project JSON save/load, Quick Snapshot, passive Chapter Markers on the timeline with one-click import into Segments, and low-priority Audio-Only Extraction; Auto-crop is scoped strictly inside Tier 3 (Re-encode).

* **Removed from Codebase**: CSV import/export and External `mpv` EDL preview.

* **Explicitly Out of Scope / Deferred**: General-purpose transcoding and filtering (scaling, deinterlacing, color grading, LUTs, bitrate calculators), per-track metadata/disposition editing, external audio/subtitle file muxing, lossless bitstream cropping, and multi-file batch queues.

## Consequences

* Every UI label and doc standardizes on **Segment** (retiring **Clip** to `_Avoid_` in `GLOSSARY.md`).

* Feature work and UI polish prioritize Tier 1 (Lossless Copy) and Tier 2 (Smart Cut) movie-extraction ergonomics before Tier 3 intermediates or secondary utilities.