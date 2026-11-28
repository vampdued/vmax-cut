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
//! pre-allocated layout primitives, and custom-painted panic-free controls.

pub mod fonts;
pub mod icons;
pub mod layout_primitives;
pub mod tokens;
pub mod widgets;

pub use fonts::*;
pub use icons::*;
pub use layout_primitives::*;
pub use tokens::*;
pub use widgets::*;
