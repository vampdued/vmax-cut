use std::path::PathBuf;

use egui::{CornerRadius, Stroke, Vec2};

use crate::config::{APP_VERSION, is_portable_mode};
use crate::engine::updater::UpdateManifest;
use crate::theme::{self, Icon};

use super::meta_pill;

#[derive(Debug, Clone)]
pub enum UpdatePhase {
    Idle,
    Checking,
    UpToDate {
        current: String,
    },
    Available(UpdateManifest),
    Downloading {
        manifest: UpdateManifest,
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
    },
    ReadyToInstall {
        manifest: UpdateManifest,
        installer_path: PathBuf,
    },
    Error {
        message: String,
        manifest: Option<UpdateManifest>,
    },
}

pub struct UpdateModalState {
    pub open: bool,
    pub phase: UpdatePhase,
}

impl Default for UpdateModalState {
    fn default() -> Self {
        Self {
            open: false,
            phase: UpdatePhase::Idle,
        }
    }
}

pub enum UpdateDialogOutcome {
    None,
    CheckNow,
    StartDownload(UpdateManifest),
    CancelDownload,
    InstallNow(PathBuf),
    SkipVersion(String),
    OpenUrl(String),
}

fn format_mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

pub fn show_update_dialog(
    ctx: &egui::Context,
    state: &mut UpdateModalState,
) -> UpdateDialogOutcome {
    if !state.open {
        return UpdateDialogOutcome::None;
    }

    let mut outcome = UpdateDialogOutcome::None;
    let mut keep_open = state.open;
    let mut close_clicked = false;
    let portable = is_portable_mode();
    let is_busy = matches!(
        state.phase,
        UpdatePhase::Checking | UpdatePhase::Downloading { .. }
    );

    const BODY_W: f32 = 520.0;
    const BODY_H: f32 = 270.0;

    theme::modal_window(
        ctx,
        "vmax_update_modal",
        "Software updates",
        Vec2::new(520.0, 386.0),
        !is_busy,
        &mut keep_open,
        |ui| {
            let (panel_rect, _) =
                ui.allocate_exact_size(Vec2::new(BODY_W, BODY_H), egui::Sense::hover());
            theme::locked_panel(ui, panel_rect, 14.0, |ui| {
                // Header row: current version + status pill
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("Installed: v{APP_VERSION}"))
                            .strong()
                            .color(theme::TEXT_PRIMARY),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        match &state.phase {
                            UpdatePhase::Idle | UpdatePhase::Checking => {
                                meta_pill(ui, "Checking GitHub...", false);
                            }
                            UpdatePhase::UpToDate { .. } => {
                                meta_pill(ui, "Up to date", true);
                            }
                            UpdatePhase::Available(m) => {
                                meta_pill(ui, &format!("v{} available", m.version), true);
                            }
                            UpdatePhase::Downloading { .. } => {
                                meta_pill(ui, "Downloading...", true);
                            }
                            UpdatePhase::ReadyToInstall { .. } => {
                                meta_pill(ui, "SHA-256 verified", true);
                            }
                            UpdatePhase::Error { .. } => {
                                meta_pill(ui, "Check failed", false);
                            }
                        }
                        if portable {
                            meta_pill(ui, "Portable", false);
                        }
                    });
                });

                ui.add_space(8.0);
                theme::divider_h(ui);
                ui.add_space(8.0);

                // Fixed-height body area so switching phases never shifts modal height.
                let notes_text = match &state.phase {
                    UpdatePhase::Idle | UpdatePhase::Checking => {
                        "Checking GitHub Releases for the latest VMAX Cut version...".to_string()
                    }
                    UpdatePhase::UpToDate { current } => {
                        format!("You are running the latest release (v{current}).")
                    }
                    UpdatePhase::Available(m)
                    | UpdatePhase::Downloading { manifest: m, .. }
                    | UpdatePhase::ReadyToInstall { manifest: m, .. } => {
                        if m.notes.trim().is_empty() {
                            format!("VMAX Cut v{} is ready.", m.version)
                        } else {
                            m.notes.trim().to_string()
                        }
                    }
                    UpdatePhase::Error { message, .. } => message.clone(),
                };

                let is_error = matches!(state.phase, UpdatePhase::Error { .. });
                egui::Frame::new()
                    .fill(theme::BG_RECESSED)
                    .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(BODY_W - 48.0);
                        ui.set_height(132.0);
                        egui::ScrollArea::vertical()
                            .id_salt("vmax_update_notes_scroll")
                            .max_height(130.0)
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                            )
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.label(egui::RichText::new(notes_text).small().color(
                                    if is_error {
                                        theme::ERROR_TEXT_SOFT
                                    } else {
                                        theme::TEXT_SECONDARY
                                    },
                                ));
                            });
                    });

                ui.add_space(10.0);

                // Reserved progress/status strip (always allocated to preserve zero-shift layout).
                let (prog_label, frac, active_bar) = match &state.phase {
                    UpdatePhase::Downloading {
                        downloaded_bytes,
                        total_bytes,
                        ..
                    } => {
                        let (lbl, f) = match total_bytes {
                            Some(t) if *t > 0 => (
                                format!(
                                    "Downloading installer: {} / {}",
                                    format_mb(*downloaded_bytes),
                                    format_mb(*t)
                                ),
                                (*downloaded_bytes as f32 / *t as f32).clamp(0.0, 1.0),
                            ),
                            _ => (
                                format!("Downloading installer: {}", format_mb(*downloaded_bytes)),
                                0.0,
                            ),
                        };
                        (lbl, f, true)
                    }
                    UpdatePhase::ReadyToInstall { .. } => (
                        "Installer verified. VMAX Cut will close, update, and relaunch."
                            .to_string(),
                        1.0,
                        false,
                    ),
                    UpdatePhase::Available(m) if portable => (
                        format!(
                            "Portable mode: download VMAXCut-v{}-win64-portable.zip to update.",
                            m.version
                        ),
                        0.0,
                        false,
                    ),
                    UpdatePhase::Available(m) => {
                        let size_hint = m
                            .windows_x64_installer
                            .as_ref()
                            .filter(|a| a.size_bytes > 0)
                            .map(|a| format!(" ({})", format_mb(a.size_bytes)))
                            .unwrap_or_default();
                        (
                            format!("Ready to download VMAX Cut v{}{size_hint}.", m.version),
                            0.0,
                            false,
                        )
                    }
                    _ => (String::new(), 0.0, false),
                };

                ui.label(
                    egui::RichText::new(if prog_label.is_empty() {
                        " "
                    } else {
                        &prog_label
                    })
                    .small()
                    .color(theme::TEXT_SECONDARY),
                );
                ui.add_space(4.0);
                if active_bar {
                    theme::progress_bar(ui, frac, true);
                } else {
                    let (bar_rect, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width().max(80.0), 7.0),
                        egui::Sense::hover(),
                    );
                    let p = ui.painter();
                    p.rect_filled(bar_rect, CornerRadius::same(4), theme::BG_RECESSED);
                    if frac > 0.0 {
                        let fill_rect = egui::Rect::from_min_size(
                            bar_rect.min,
                            Vec2::new((bar_rect.width() * frac).max(6.0), bar_rect.height()),
                        );
                        p.rect_filled(fill_rect, CornerRadius::same(4), theme::STATUS_TEAL_TEXT);
                    }
                }
            });

            ui.add_space(8.0);
            theme::divider_h(ui);
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                let manifest_opt = match &state.phase {
                    UpdatePhase::Available(m)
                    | UpdatePhase::Downloading { manifest: m, .. }
                    | UpdatePhase::ReadyToInstall { manifest: m, .. } => Some(m.clone()),
                    UpdatePhase::Error { manifest, .. } => manifest.clone(),
                    _ => None,
                };

                if let Some(m) = &manifest_opt
                    && theme::tonal_button(ui, "Release notes", theme::BTN_H_LG).clicked()
                {
                    outcome = UpdateDialogOutcome::OpenUrl(m.release_url.clone());
                }

                if let UpdatePhase::Available(m) = &state.phase
                    && theme::tonal_button(ui, "Skip version", theme::BTN_H_LG).clicked()
                {
                    outcome = UpdateDialogOutcome::SkipVersion(m.version.clone());
                    close_clicked = true;
                }

                ui.with_layout(
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| match &state.phase {
                        UpdatePhase::Idle | UpdatePhase::Checking => {
                            let _ = theme::tonal_button_enabled(
                                ui,
                                "Checking...",
                                theme::BTN_H_LG,
                                false,
                            );
                        }
                        UpdatePhase::UpToDate { .. } => {
                            if theme::primary_button(ui, "Close").clicked() {
                                close_clicked = true;
                            }
                            if theme::tonal_button(ui, "Check again", theme::BTN_H_LG).clicked() {
                                outcome = UpdateDialogOutcome::CheckNow;
                            }
                        }
                        UpdatePhase::Available(m) => {
                            if portable {
                                let dl_url = m
                                    .windows_x64_portable
                                    .as_ref()
                                    .map(|a| a.url.clone())
                                    .unwrap_or_else(|| m.release_url.clone());
                                if theme::primary_button(ui, "Download Portable .zip").clicked() {
                                    outcome = UpdateDialogOutcome::OpenUrl(dl_url);
                                }
                            } else if m.windows_x64_installer.is_some() {
                                if theme::primary_button(ui, "Download & Install").clicked() {
                                    outcome = UpdateDialogOutcome::StartDownload(m.clone());
                                }
                            } else if theme::primary_button(ui, "Open release").clicked() {
                                outcome = UpdateDialogOutcome::OpenUrl(m.release_url.clone());
                            }
                            if theme::tonal_button(ui, "Later", theme::BTN_H_LG).clicked() {
                                close_clicked = true;
                            }
                        }
                        UpdatePhase::Downloading { .. } => {
                            if theme::icon_label_button_h(
                                ui,
                                Icon::Close,
                                "Cancel download",
                                theme::BTN_H_LG,
                                false,
                                false,
                                true,
                            )
                            .clicked()
                            {
                                outcome = UpdateDialogOutcome::CancelDownload;
                            }
                        }
                        UpdatePhase::ReadyToInstall { installer_path, .. } => {
                            if theme::primary_button(ui, "Install & Restart").clicked() {
                                outcome = UpdateDialogOutcome::InstallNow(installer_path.clone());
                            }
                            if theme::tonal_button(ui, "Later", theme::BTN_H_LG).clicked() {
                                close_clicked = true;
                            }
                        }
                        UpdatePhase::Error { manifest, .. } => {
                            if theme::primary_button(ui, "Close").clicked() {
                                close_clicked = true;
                            }
                            if let Some(m) = manifest {
                                if !portable && m.windows_x64_installer.is_some() {
                                    if theme::tonal_button(ui, "Retry download", theme::BTN_H_LG)
                                        .clicked()
                                    {
                                        outcome = UpdateDialogOutcome::StartDownload(m.clone());
                                    }
                                } else if theme::tonal_button(ui, "Check again", theme::BTN_H_LG)
                                    .clicked()
                                {
                                    outcome = UpdateDialogOutcome::CheckNow;
                                }
                            } else if theme::tonal_button(ui, "Retry", theme::BTN_H_LG).clicked() {
                                outcome = UpdateDialogOutcome::CheckNow;
                            }
                        }
                    },
                );
            });
        },
    );

    if close_clicked {
        keep_open = false;
    }
    if !is_busy {
        state.open = keep_open;
    }
    outcome
}
