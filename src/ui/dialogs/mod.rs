//! Standardized, Zero-Shift VMAX-styled modals:
//! - Shared modal backdrop scrim (`show_modal_backdrop`) for visual focus isolation
//! - Zero-shift Export Media modal (`export_dialog.rs`)
//! - Zero-shift 3-tab Settings modal (`preferences_dialog.rs`)
//! - Standardized Export Progress (`progress_dialog.rs`), About VMAX Cut & Unsaved Changes (`about_dialog.rs`)

mod about_dialog;
mod export_dialog;
mod preferences_dialog;
mod progress_dialog;
mod scene_detect_dialog;
mod update_dialog;

use egui::{Color32, CornerRadius, Stroke};

use crate::theme;

pub use about_dialog::{
    RecoveryOutcome, UnsavedChangesOutcome, show_about_dialog, show_recovery_dialog,
    show_unsaved_changes_dialog,
};
pub use export_dialog::{ExportDialogOutcome, ExportModalState, ExportTab, show_export_dialog};
pub use preferences_dialog::{
    PreferencesDialogOutcome, PreferencesModalState, PrefsTab, show_preferences_dialog,
};
pub use progress_dialog::{ExportProgressModal, show_export_progress_dialog};
pub use scene_detect_dialog::{
    SceneDetectDialogOutcome, SceneDetectModalState, show_scene_detect_dialog,
};
pub use update_dialog::{UpdateDialogOutcome, UpdateModalState, UpdatePhase, show_update_dialog};

/// Paint a soft full-viewport backdrop scrim behind any open modal window.
pub fn show_modal_backdrop(ctx: &egui::Context) {
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new("vmax_modal_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 150));
        });
}

pub(super) fn meta_pill(ui: &mut egui::Ui, text: &str, accent: bool) {
    let fill = if accent {
        theme::accent_soft()
    } else {
        theme::BG_CONTROL
    };
    let stroke = if accent {
        theme::ACCENT
    } else {
        theme::BORDER_SUBTLE
    };
    egui::Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
        .stroke(Stroke::new(1.0_f32, stroke))
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).small().color(if accent {
                theme::TEXT_PRIMARY
            } else {
                theme::TEXT_SECONDARY
            }));
        });
}
