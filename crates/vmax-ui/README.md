# vmax-ui

Reusable VMAX Brand Kit v1.2 dark design system for standard crates.io `egui 0.31` / `eframe 0.31` desktop apps.

## Quick Start in Another Rust + egui App

Add `vmax-ui` to your `Cargo.toml`:

```toml
[dependencies]
egui = "0.31"
vmax-ui = { path = "../vmax-cut/crates/vmax-ui" }
```

Apply the theme once in your `eframe::App` constructor:

```rust
vmax_ui::apply_theme(&cc.egui_ctx);
```

Use any VMAX primitive directly:

```rust
vmax_ui::section_frame(ui, Some("General"), |ui| {
    vmax_ui::toggle_switch(ui, &mut self.auto_save, "Auto-save project", true);
    vmax_ui::status_badge(ui, "Ready", vmax_ui::BadgeTone::Success);
});
```

## Highlights

- **Zero fork lock-in:** Runs on vanilla crates.io `egui 0.31` and `egui-phosphor 0.9`.
- **Panic-free guarantee:** `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]`.
- **Self-contained typography:** Bundles `Inter-Regular.otf`, `RobotoMono-Regular.ttf`, and an isolated `FontFamily::Name("phosphor")`.
- **Responsive toolbars:** Includes `fit_toolbar_groups()` (`ToolbarFit`) for indivisible toolbar overflow.
- **Multi-app theming:** `VmaxPalette::vmax_graphite().with_accent(...)` lets sibling apps reuse all controls with a custom accent.
