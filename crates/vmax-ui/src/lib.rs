#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unimplemented,
        clippy::todo,
        clippy::unreachable
    )
)]

//! `vmax-ui` — Reusable VMAX Brand Kit dark design system for `egui 0.31` desktop apps.
//!
//! Includes WCAG-verified tokens, bundled Inter + Roboto Mono typography, isolated Phosphor Icons,
//! 48+ custom-painted controls, [`VmaxPalette`] multi-app theming, and [`fit_toolbar_groups`]
//! responsive toolbar overflow geometry.

pub mod core_ui;
pub mod layout;
pub mod palette;

pub use core_ui::*;
pub use layout::{ToolbarFit, fit_toolbar_groups};
pub use palette::VmaxPalette;
