# ADR-0005: Dark-Only Brand Design System, Zero-Shift Modal Shell, and Input-Before-Paint Timeline

* **Status**: Accepted
* **Date**: 2026-11-23

## Decision

We lock VMAX Cut v3 to a dark-only NLE design system anchored on official VMAX Brand Kit Graphite (`#17181B`) and Max Blue (`#2F5BFF`) with WCAG-boosted text (`#C3C9D1`, `#8C94A3`) and 3.0:1+ interactive control borders (`#626B80`), isolated Phosphor Regular iconography in `FontFamily::Name("phosphor")`, a unified zero-shift modal shell (`set_min_size` + `set_max_size`, backdrop scrim, gated shortcuts, disabled-never-unmounted controls, and tonal `dropdown_option` menus), and an input-before-paint Dual-Scale Timeline with live playhead/video sync during Segment edge trimming. Full token tables and component rules live in `DESIGN_SYSTEM.md`.

## Considered Options

- **Multi-theme (including `daylight` light mode from `release-themes.json`)**: Rejected because video grading/trimming requires a dark surround around `#000000` video frames and maintaining two contrast-verified palettes doubles UI test surface for zero NLE benefit.
- **Default `egui::ComboBox` + `ui.selectable_value` and unconstrained `allocate_ui_with_layout` modal tabs**: Rejected because default `ComboBox` paints high-glare solid `#2F5BFF` blocks with cramped popups, and `allocate_ui_with_layout` shrinks to child `min_rect`, causing ~170 px vertical jumps when switching Settings tabs.
- **Paint-before-input timeline updates**: Rejected because reading `eff_time` before handling Overview Ribbon drags desyncs `scroll_x` from the playhead by 1 frame, causing visible mid-timeline jitter during rapid scrubbing.

## Consequences

- Every modal and dropdown must use the shared primitives in `src/theme.rs` and `src/ui/dialogs.rs`; raw `ui.selectable_value` blocks and conditionally unmounted form rows are disallowed.
- `src/theme.rs` unit tests enforce WCAG 2.1 AA/AAA text and 1.4.11 non-text border contrast ratios in CI (`scripts/check.ps1`).
- Responsive window startup and Segments Panel max-width bounds remain intentionally deferred from this ADR and will be finalized separately.
