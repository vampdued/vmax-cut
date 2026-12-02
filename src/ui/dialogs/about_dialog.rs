use egui::{CornerRadius, Stroke, Vec2};

use crate::theme;

pub fn show_about_dialog(
    ctx: &egui::Context,
    open: &mut bool,
    brand_lockup: Option<&egui::TextureHandle>,
) {
    if !*open {
        return;
    }
    let mut close_clicked = false;
    theme::modal_window(
        ctx,
        "vmax_about_modal",
        "About VMAX Cut",
        Vec2::new(560.0, 496.0),
        true,
        open,
        |ui| {
            ui.horizontal(|ui| {
                if let Some(tex) = brand_lockup {
                    ui.image((tex.id(), Vec2::splat(44.0)));
                    ui.add_space(10.0);
                }
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("VMAX Cut")
                            .strong()
                            .size(18.0)
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.label(
                        egui::RichText::new(format!(
                            "Version {} — Instant, frame-accurate video trimmer",
                            crate::config::APP_VERSION
                        ))
                        .small()
                        .color(theme::TEXT_SECONDARY),
                    );
                });
            });
            ui.add_space(8.0);

            let (sc_rect, _) = ui.allocate_exact_size(
                Vec2::new(ui.available_width().max(360.0), 354.0),
                egui::Sense::hover(),
            );
            theme::locked_panel(ui, sc_rect, 12.0, |ui| {
                ui.label(
                    egui::RichText::new("Keyboard shortcuts")
                        .small()
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                );
                ui.add_space(6.0);
                egui::ScrollArea::vertical()
                    .id_salt("vmax_shortcuts_scroll")
                    .max_height(302.0)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Grid::new("vmax_shortcuts_grid")
                            .num_columns(2)
                            .spacing([20.0, 6.0])
                            .show(ui, |ui| {
                                for (k, d) in [
                                    (
                                        "Space / J / K / L",
                                        "Play / pause · shuttle slower / pause / faster",
                                    ),
                                    ("[ / ] / \\", "Playback speed slower / faster / 1.0×"),
                                    ("Shift+M", "Mute / unmute audio"),
                                    (
                                        ", / . / Shift+, / .",
                                        "Step ±1 frame · nudge trim edge ±5 frames",
                                    ),
                                    (
                                        "T / U / Shift+K",
                                        "2-Up Trim Focus · switch In/Out · play around",
                                    ),
                                    ("Shift+Left / Right", "Fine seek ±1s"),
                                    ("Left / Right / Up / Down", "Seek ±5s / ±60s"),
                                    ("Alt+Left / Alt+Right", "Previous / next keyframe"),
                                    (
                                        "Ctrl+Left / Right / Home / End",
                                        "Previous / next boundary · start / end",
                                    ),
                                    (
                                        "= / - / Ctrl+= / - / Shift+Z / Ctrl+0",
                                        "Zoom in / out · toggle fit / reset fit",
                                    ),
                                    (
                                        "Alt or Ctrl+Wheel / Shift+Wheel",
                                        "Cursor zoom · fast horizontal pan",
                                    ),
                                    (
                                        "I / O / Shift+I / Shift+O",
                                        "Mark In / Out · pin In / Out to playhead",
                                    ),
                                    (
                                        "S / M / F2 / Del / Backspace",
                                        "Split / join / rename / delete segment",
                                    ),
                                    (
                                        "C / N / X / Ctrl+A",
                                        "Keep / Cut · keyframe snap · check · select all",
                                    ),
                                    (
                                        "Alt+Up / Down / Enter / F5",
                                        "Select previous / next · play segment / preview all",
                                    ),
                                    (
                                        "Ctrl+O / S / Shift+S / E / Q",
                                        "Open / save / save as / export / quit",
                                    ),
                                    ("Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z", "Undo / redo"),
                                    (
                                        "Ctrl+B / Ctrl+, / F1 / ? / F12 / Esc",
                                        "Segments Panel / settings / help / snapshot / close",
                                    ),
                                ] {
                                    ui.label(
                                        egui::RichText::new(k)
                                            .monospace()
                                            .small()
                                            .color(theme::SHORTCUT_KEY_BLUE),
                                    );
                                    ui.label(
                                        egui::RichText::new(d).small().color(theme::TEXT_PRIMARY),
                                    );
                                    ui.end_row();
                                }
                            });
                    });
            });

            ui.add_space(8.0);
            theme::divider_h(ui);
            ui.add_space(6.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::primary_button(ui, "Close").clicked() {
                    close_clicked = true;
                }
            });
        },
    );
    if close_clicked {
        *open = false;
    }
}

pub enum UnsavedChangesOutcome {
    None,
    SaveAndClose,
    DiscardAndClose,
    Cancel,
}

pub fn show_unsaved_changes_dialog(
    ctx: &egui::Context,
    open: &mut bool,
    pending_action_label: &str,
) -> UnsavedChangesOutcome {
    if !*open {
        return UnsavedChangesOutcome::None;
    }
    let mut outcome = UnsavedChangesOutcome::None;
    let mut keep_open = *open;

    theme::modal_window(
        ctx,
        "vmax_unsaved_modal",
        "Unsaved changes",
        Vec2::new(420.0, 178.0),
        true,
        &mut keep_open,
        |ui| {
            let panel_w = (ui.available_width() - 26.0).max(260.0);
            egui::Frame::new()
                .fill(theme::BG_ELEVATED)
                .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(panel_w);
                    ui.label(
                        egui::RichText::new("You have unsaved segment edits.")
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "Save your project before {pending_action_label}?"
                        ))
                        .small()
                        .color(theme::TEXT_SECONDARY),
                    );
                });

            ui.add_space(8.0);
            theme::divider_h(ui);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if theme::danger_tonal_button(ui, "Discard changes", theme::BTN_H_LG).clicked() {
                    outcome = UnsavedChangesOutcome::DiscardAndClose;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let save_lbl = if pending_action_label.contains("closing") {
                        "Save & close"
                    } else if pending_action_label.contains("update") {
                        "Save & update"
                    } else {
                        "Save & open"
                    };
                    if theme::primary_button(ui, save_lbl).clicked() {
                        outcome = UnsavedChangesOutcome::SaveAndClose;
                    }
                    if theme::tonal_button(ui, "Cancel", theme::BTN_H_LG).clicked() {
                        outcome = UnsavedChangesOutcome::Cancel;
                    }
                });
            });
        },
    );

    if !keep_open && matches!(outcome, UnsavedChangesOutcome::None) {
        outcome = UnsavedChangesOutcome::Cancel;
    }
    if !matches!(outcome, UnsavedChangesOutcome::None) {
        *open = false;
    }
    outcome
}

pub enum RecoveryOutcome {
    None,
    Restore,
    Discard,
}

pub fn show_recovery_dialog(
    ctx: &egui::Context,
    open: &mut bool,
    video_name: &str,
    segment_count: usize,
) -> RecoveryOutcome {
    if !*open {
        return RecoveryOutcome::None;
    }
    let mut outcome = RecoveryOutcome::None;
    let mut keep_open = *open;

    theme::modal_window(
        ctx,
        "vmax_recovery_modal",
        "Recover unsaved session",
        Vec2::new(440.0, 184.0),
        true,
        &mut keep_open,
        |ui| {
            let panel_w = (ui.available_width() - 26.0).max(260.0);
            let seg_noun = if segment_count == 1 {
                "segment"
            } else {
                "segments"
            };
            egui::Frame::new()
                .fill(theme::BG_ELEVATED)
                .corner_radius(CornerRadius::same(theme::RADIUS_MD))
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(panel_w);
                    ui.label(
                        egui::RichText::new("An unsaved editing session was found.")
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "Restore {segment_count} {seg_noun} for {video_name}?"
                        ))
                        .small()
                        .color(theme::TEXT_SECONDARY),
                    );
                });

            ui.add_space(8.0);
            theme::divider_h(ui);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if theme::danger_tonal_button(ui, "Discard", theme::BTN_H_LG).clicked() {
                    outcome = RecoveryOutcome::Discard;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::primary_button(ui, "Restore edits").clicked() {
                        outcome = RecoveryOutcome::Restore;
                    }
                });
            });
        },
    );

    if !keep_open && matches!(outcome, RecoveryOutcome::None) {
        outcome = RecoveryOutcome::Discard;
    }
    if !matches!(outcome, RecoveryOutcome::None) {
        *open = false;
    }
    outcome
}
