use std::path::PathBuf;

use egui::{Color32, CornerRadius, Vec2};

use crate::config::reveal_in_file_manager;
use crate::theme::{self, Icon};

#[derive(Default)]
pub struct ExportProgressModal {
    pub open: bool,
    pub running: bool,
    pub fraction: f32,
    pub status: String,
    pub outputs: Vec<PathBuf>,
    pub error: Option<String>,
}

pub fn show_export_progress_dialog(ctx: &egui::Context, state: &mut ExportProgressModal) -> bool {
    if !state.open {
        return false;
    }
    let mut cancel_requested = false;
    let mut keep_open = state.open;

    let show_outputs = !state.running && state.error.is_none() && !state.outputs.is_empty();
    let modal_h = if show_outputs { 252.0 } else { 224.0 };
    let panel_h = if show_outputs { 146.0 } else { 118.0 };

    theme::modal_window(
        ctx,
        "vmax_export_progress_modal",
        "Export progress",
        Vec2::new(480.0, modal_h),
        !state.running,
        &mut keep_open,
        |ui| {
            let (prog_rect, _) = ui.allocate_exact_size(
                Vec2::new(ui.available_width().max(320.0), panel_h),
                egui::Sense::hover(),
            );
            theme::locked_panel(ui, prog_rect, 12.0, |ui| {
                let pct = (state.fraction.clamp(0.0, 1.0) * 100.0).round() as u32;
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!("{pct}%"))
                                .monospace()
                                .strong()
                                .color(theme::FOCUS_RING),
                        );
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&state.status).color(theme::TEXT_PRIMARY),
                                )
                                .truncate(),
                            );
                        });
                    });
                });
                ui.add_space(8.0);
                if state.running {
                    theme::progress_bar(ui, state.fraction, true);
                } else {
                    let bar_col = if state.error.is_some() {
                        theme::CUT_DANGER
                    } else {
                        theme::STATUS_TEAL_TEXT
                    };
                    let (bar_rect, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width().max(80.0), 7.0),
                        egui::Sense::hover(),
                    );
                    let p = ui.painter();
                    p.rect_filled(bar_rect, CornerRadius::same(4), theme::BG_RECESSED);
                    let frac = state.fraction.clamp(0.0, 1.0);
                    if frac > 0.0 {
                        let fill_rect = egui::Rect::from_min_size(
                            bar_rect.min,
                            Vec2::new((bar_rect.width() * frac).max(6.0), bar_rect.height()),
                        );
                        p.rect_filled(fill_rect, CornerRadius::same(4), bar_col);
                    }
                }
                if state.running {
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(
                            "Finished segments are kept; the current file is discarded if canceled.",
                        )
                        .small()
                        .color(theme::TEXT_DISABLED),
                    );
                }
                if show_outputs {
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new("Written files")
                            .small()
                            .strong()
                            .color(theme::TEXT_SECONDARY),
                    );
                    ui.add_space(3.0);
                    egui::ScrollArea::vertical()
                        .id_salt("vmax_export_outputs_scroll")
                        .max_height(56.0)
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                        )
                        .show(ui, |ui| {
                            for path in &state.outputs {
                                let name = path
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("output");
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(format!("• {name}"))
                                            .monospace()
                                            .small()
                                            .color(theme::TEXT_PRIMARY),
                                    )
                                    .truncate(),
                                );
                            }
                        });
                }
                if let Some(err) = &state.error {
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical()
                        .id_salt("vmax_export_err_scroll")
                        .max_height(40.0)
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                        )
                        .show(ui, |ui| {
                            ui.colored_label(Color32::from_rgb(0xFF, 0x6B, 0x6B), err);
                        });
                }
            });

            ui.add_space(8.0);
            theme::divider_h(ui);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if !state.running
                    && let Some(first) = state.outputs.first()
                    && theme::icon_label_button_h(
                        ui,
                        Icon::Folder,
                        "Reveal output folder",
                        theme::BTN_H_LG,
                        false,
                        false,
                        true,
                    )
                    .clicked()
                {
                    let _ = reveal_in_file_manager(first);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if state.running {
                        if theme::icon_label_button_h(
                            ui,
                            Icon::Close,
                            "Cancel export",
                            theme::BTN_H_LG,
                            false,
                            false,
                            true,
                        )
                        .clicked()
                        {
                            cancel_requested = true;
                        }
                    } else if theme::primary_button(ui, "Close").clicked() {
                        state.open = false;
                    }
                });
            });
        },
    );

    if !keep_open && !state.running {
        state.open = false;
    }
    cancel_requested
}
