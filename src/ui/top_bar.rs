//! Standard Desktop Menu Bar (`File · Edit · Segments · View · Tools · Help`) +
//! Unified Context Strip with Undo/Redo/Save, Tracks popover, probe badge, and grouped Export Context.

use std::collections::HashSet;

use egui::{CornerRadius, Stroke, Vec2};

use crate::core::models::{ContainerFormat, ExportMode, MediaInfo, OutputDirMode};
use crate::theme::{self, Icon};
use crate::ui::shortcuts::ShortcutAction;

/// Read-only view snapshot required to render the Desktop Menu Bar and Context Strip.
pub struct TopBarView<'a> {
    pub has_media: bool,
    pub can_export: bool,
    pub checked_export_count: usize,
    pub can_undo: bool,
    pub can_redo: bool,
    pub selected_count: usize,
    pub sidebar_open: bool,
    pub media: Option<&'a MediaInfo>,
    pub playback_video_width: u32,
    pub playback_video_height: u32,
    pub output_dir_mode: OutputDirMode,
    pub custom_output_dir: &'a str,
    pub container_format: ContainerFormat,
    pub export_mode: ExportMode,
    pub merge: bool,
}

/// Typed actions emitted by the Menu Bar and Context Strip.
#[derive(Debug, Clone)]
pub enum TopBarAction {
    OpenFileDialog,
    SaveProject,
    OpenExportModal,
    OpenAudioOnlyExport,
    OpenPreferences,
    OpenAbout,
    QuickSnapshot,
    SplitSelected,
    MergeSelected,
    DeleteSelected,
    ImportChapters,
    CheckAll,
    CheckNone,
    CheckInvert,
    ToggleOutputDirMode,
    SetContainerFormat(ContainerFormat),
    SetExportMode(ExportMode),
    SetMerge(bool),
    ToggleSidebar,
    Shortcut(ShortcutAction),
}

fn export_tier_short_label(mode: ExportMode) -> &'static str {
    match mode {
        ExportMode::Copy => "Lossless Copy",
        ExportMode::SmartCut => "Smart Cut",
        ExportMode::ReEncode => "Re-encode",
        ExportMode::Ffv1 => "Archival Master",
    }
}

/// Render the standard Desktop Menu Bar and unified Context Strip (with non-blocking Tracks popover).
pub fn show_top_bar(
    ctx: &egui::Context,
    view: &TopBarView<'_>,
    selected_track_ids: &mut HashSet<usize>,
    lang_order_csv: &mut String,
) -> Vec<TopBarAction> {
    let mut actions = Vec::new();
    let has_chapters = view.media.is_some_and(|m| !m.chapters.is_empty());

    // 1. Standard Desktop Menu Bar
    egui::TopBottomPanel::top("vmax_menubar")
        .frame(
            egui::Frame::new()
                .fill(theme::BG_PANEL)
                .inner_margin(egui::Margin::symmetric(10, 4))
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                theme::menu_bar_trigger(ui, "vmax_menu_file", "File", |ui| {
                    if theme::menu_item(ui, "Open video / project...", "Ctrl+O", true) {
                        actions.push(TopBarAction::OpenFileDialog);
                    }
                    if theme::menu_item(ui, "Save project", "Ctrl+S", view.has_media) {
                        actions.push(TopBarAction::SaveProject);
                    }
                    theme::divider_h(ui);
                    if theme::menu_item(ui, "Export segments...", "Ctrl+E", view.can_export) {
                        actions.push(TopBarAction::OpenExportModal);
                    }
                });

                theme::menu_bar_trigger(ui, "vmax_menu_edit", "Edit", |ui| {
                    if theme::menu_item(ui, "Undo", "Ctrl+Z", view.can_undo) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::Undo));
                    }
                    if theme::menu_item(ui, "Redo", "Ctrl+Y", view.can_redo) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::Redo));
                    }
                    theme::divider_h(ui);
                    if theme::menu_item(ui, "Select all segments", "Ctrl+A", view.has_media) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::SelectAll));
                    }
                    theme::divider_h(ui);
                    if theme::menu_item(ui, "Settings...", "", true) {
                        actions.push(TopBarAction::OpenPreferences);
                    }
                });

                theme::menu_bar_trigger(ui, "vmax_menu_segments", "Segments", |ui| {
                    if theme::menu_item(ui, "Mark In", "I", view.has_media) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::MarkIn));
                    }
                    if theme::menu_item(ui, "Mark Out", "O", view.has_media) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::MarkOut));
                    }
                    theme::divider_h(ui);
                    if theme::menu_item(ui, "Split at playhead", "S", view.selected_count == 1) {
                        actions.push(TopBarAction::SplitSelected);
                    }
                    if theme::menu_item(ui, "Merge selected", "M", view.selected_count >= 2) {
                        actions.push(TopBarAction::MergeSelected);
                    }
                    if theme::menu_item(ui, "Delete selected", "Del", view.selected_count > 0) {
                        actions.push(TopBarAction::DeleteSelected);
                    }
                    theme::divider_h(ui);
                    if theme::menu_item(
                        ui,
                        "Import chapters as segments",
                        "",
                        has_chapters,
                    ) {
                        actions.push(TopBarAction::ImportChapters);
                    }
                    theme::divider_h(ui);
                    if theme::menu_item(ui, "Check all for export", "", view.has_media) {
                        actions.push(TopBarAction::CheckAll);
                    }
                    if theme::menu_item(ui, "Uncheck all", "", view.has_media) {
                        actions.push(TopBarAction::CheckNone);
                    }
                    if theme::menu_item(ui, "Invert export selection", "", view.has_media) {
                        actions.push(TopBarAction::CheckInvert);
                    }
                });

                theme::menu_bar_trigger(ui, "vmax_menu_view", "View", |ui| {
                    let lbl = if view.sidebar_open {
                        "Hide Segments Panel"
                    } else {
                        "Show Segments Panel"
                    };
                    if theme::menu_item(ui, lbl, "Ctrl+B", true) {
                        actions.push(TopBarAction::ToggleSidebar);
                    }
                    theme::divider_h(ui);
                    if theme::menu_item(ui, "Zoom in", "Ctrl++", view.has_media) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::ZoomIn));
                    }
                    if theme::menu_item(ui, "Zoom out", "Ctrl+-", view.has_media) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::ZoomOut));
                    }
                    if theme::menu_item(ui, "Reset zoom / Fit", "Ctrl+0", view.has_media) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::ZoomReset));
                    }
                });

                theme::menu_bar_trigger(ui, "vmax_menu_tools", "Tools", |ui| {
                    if theme::menu_item(ui, "Quick snapshot", "F12", view.has_media) {
                        actions.push(TopBarAction::QuickSnapshot);
                    }
                    if theme::menu_item(ui, "Audio-only extraction...", "", view.can_export) {
                        actions.push(TopBarAction::OpenAudioOnlyExport);
                    }
                });

                theme::menu_bar_trigger(ui, "vmax_menu_help", "Help", |ui| {
                    if theme::menu_item(ui, "About VMAX Cut & shortcuts...", "", true) {
                        actions.push(TopBarAction::OpenAbout);
                    }
                });
            });
        });

    // 2. Unified Context Strip (uniform 26 px control height, clean spacing, consistent Phosphor icons)
    egui::TopBottomPanel::top("vmax_context_strip")
        .frame(
            egui::Frame::new()
                .fill(theme::BG_ELEVATED)
                .inner_margin(egui::Margin::symmetric(10, 6))
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE)),
        )
        .show(ctx, |ui| {
            let strip_w = ui.available_width();
            ui.allocate_ui_with_layout(
                Vec2::new(strip_w, theme::BTN_H_MD),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.spacing_mut().interact_size.y = theme::BTN_H_MD;
                    ui.spacing_mut().button_padding = Vec2::new(8.0, 3.0);

                    // History & Project Actions (uniform 26x26 tonal icon buttons)
                    if theme::toggle_icon_button(
                        ui,
                        Icon::Undo,
                        Vec2::splat(theme::BTN_H_MD),
                        false,
                        view.can_undo,
                        "Undo (Ctrl+Z)",
                    )
                    .clicked()
                    {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::Undo));
                    }
                    if theme::toggle_icon_button(
                        ui,
                        Icon::Redo,
                        Vec2::splat(theme::BTN_H_MD),
                        false,
                        view.can_redo,
                        "Redo (Ctrl+Y)",
                    )
                    .clicked()
                    {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::Redo));
                    }
                    if theme::toggle_icon_button(
                        ui,
                        Icon::Save,
                        Vec2::splat(theme::BTN_H_MD),
                        false,
                        view.has_media,
                        "Save project (Ctrl+S)",
                    )
                    .clicked()
                    {
                        actions.push(TopBarAction::SaveProject);
                    }

                    theme::divider_v(ui, theme::BTN_H_MD);

                    // Non-blocking Tracks popover
                    let (sel_tracks, tot_tracks) = if let Some(m) = view.media {
                        let selectable = m
                            .tracks
                            .iter()
                            .filter(|t| matches!(t.codec_type.as_str(), "audio" | "subtitle"))
                            .count();
                        let chosen = m
                            .tracks
                            .iter()
                            .filter(|t| {
                                matches!(t.codec_type.as_str(), "audio" | "subtitle")
                                    && selected_track_ids.contains(&t.stream_index)
                            })
                            .count();
                        let vid = usize::from(m.tracks.iter().any(|t| t.codec_type == "video"));
                        (chosen + vid, selectable + vid)
                    } else {
                        (0, 0)
                    };

                    let tracks_lbl = if view.has_media {
                        format!("Export tracks: {sel_tracks}/{tot_tracks}")
                    } else {
                        "Export tracks: 0/0".to_string()
                    };
                    let tracks_tip = if view.has_media {
                        format!(
                            "{sel_tracks} of {tot_tracks} tracks selected for export. Click to change."
                        )
                    } else {
                        "Open a video first".to_string()
                    };
                    let tracks_resp = theme::popover_button(
                        ui,
                        "vmax_tracks_popover",
                        &tracks_lbl,
                        view.media.is_some(),
                        310.0,
                        |ui| {
                            if let Some(m) = view.media {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new("Tracks & Streams")
                                            .small()
                                            .strong()
                                            .color(theme::TEXT_PRIMARY),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if theme::tonal_button(
                                                ui,
                                                "Uncheck all",
                                                theme::BTN_H_SM,
                                            )
                                            .clicked()
                                            {
                                                selected_track_ids.clear();
                                            }
                                            if theme::tonal_button(
                                                ui,
                                                "Check all",
                                                theme::BTN_H_SM,
                                            )
                                            .clicked()
                                            {
                                                for t in &m.tracks {
                                                    if matches!(
                                                        t.codec_type.as_str(),
                                                        "audio" | "subtitle"
                                                    ) {
                                                        selected_track_ids.insert(t.stream_index);
                                                    }
                                                }
                                            }
                                        },
                                    );
                                });
                                theme::divider_h(ui);
                                egui::ScrollArea::vertical().max_height(210.0).show(ui, |ui| {
                                    for t in &m.tracks {
                                        if t.codec_type == "video" {
                                            let mut v_on = true;
                                            let v_lbl = format!(
                                                "#{} {} · video (required)",
                                                t.stream_index,
                                                t.codec_name.to_ascii_uppercase()
                                            );
                                            let cb = theme::checkbox(ui, &mut v_on, &v_lbl, false);
                                            theme::tooltip(
                                                cb,
                                                "Video track is included unless Audio-only is selected.",
                                                None,
                                            );
                                            continue;
                                        }
                                        let mut checked =
                                            selected_track_ids.contains(&t.stream_index);
                                        let title_part = if t.title.is_empty() {
                                            String::new()
                                        } else {
                                            format!(" {}", t.title)
                                        };
                                        let row = format!(
                                            "#{} [{}]{} · {} ({})",
                                            t.stream_index,
                                            t.language,
                                            title_part,
                                            t.codec_name,
                                            t.codec_type
                                        );
                                        if theme::checkbox(ui, &mut checked, &row, true).changed() {
                                            if checked {
                                                selected_track_ids.insert(t.stream_index);
                                            } else {
                                                selected_track_ids.remove(&t.stream_index);
                                            }
                                        }
                                    }
                                });
                                theme::divider_h(ui);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new("Lang priority:")
                                            .small()
                                            .color(theme::TEXT_SECONDARY),
                                    );
                                    theme::text_input(
                                        ui,
                                        lang_order_csv,
                                        theme::TextInputOpts::new(156.0)
                                            .height(theme::BTN_H_SM)
                                            .monospace()
                                            .hint("eng, jpn (ISO 639-2)"),
                                    );
                                });
                            }
                        },
                    );
                    theme::tooltip(tracks_resp, &tracks_tip, None);

                    // Source specs + muted plain-language probe status
                    if let Some(info) = view.media {
                        let (w, h) =
                            if view.playback_video_width > 0 && view.playback_video_height > 0 {
                                (view.playback_video_width, view.playback_video_height)
                            } else {
                                (info.width, info.height)
                            };
                        let size_str = std::fs::metadata(&info.path)
                            .ok()
                            .map(|md| {
                                let b = md.len() as f64;
                                if b >= 1e9 {
                                    format!(" · {:.1} GB", b / 1e9)
                                } else {
                                    format!(" · {:.0} MB", b / 1e6)
                                }
                            })
                            .unwrap_or_default();
                        ui.label(
                            egui::RichText::new(format!(
                                "{w}×{h} · {} · {:.2} fps{size_str}",
                                info.video_codec.to_ascii_uppercase(),
                                info.avg_fps
                            ))
                            .monospace()
                            .small()
                            .color(theme::TEXT_SECONDARY),
                        );
                        let (pill_rect, pill_resp) = ui.allocate_exact_size(
                            Vec2::new(92.0, theme::BTN_H_MD),
                            egui::Sense::hover(),
                        );
                        let p = ui.painter();
                        p.rect_filled(
                            pill_rect,
                            CornerRadius::same(theme::RADIUS_SM),
                            theme::STATUS_TEAL_BG,
                        );
                        p.rect_stroke(
                            pill_rect,
                            CornerRadius::same(theme::RADIUS_SM),
                            Stroke::new(1.0_f32, theme::STATUS_TEAL_BORDER),
                            egui::StrokeKind::Inside,
                        );
                        p.text(
                            pill_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "Instant open",
                            egui::FontId::proportional(11.0),
                            theme::STATUS_TEAL_TEXT,
                        );
                        theme::tooltip(
                            pill_resp,
                            "Opened from the file header without scanning the full file. All editing features are ready.",
                            None,
                        );
                    } else {
                        ui.label(
                            egui::RichText::new("Drop a video here, or choose File → Open")
                                .small()
                                .color(theme::TEXT_SECONDARY),
                        );
                    }

                    // Right-aligned grouped Export Context + Utility Icons (all 26 px uniform height)
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;

                        if theme::toggle_icon_button(
                            ui,
                            Icon::Settings,
                            Vec2::splat(theme::BTN_H_MD),
                            false,
                            true,
                            "Settings",
                        )
                        .clicked()
                        {
                            actions.push(TopBarAction::OpenPreferences);
                        }
                        if theme::toggle_icon_button(
                            ui,
                            Icon::Sidebar,
                            Vec2::splat(theme::BTN_H_MD),
                            view.sidebar_open,
                            true,
                            "Toggle Segments Panel (Ctrl+B)",
                        )
                        .clicked()
                        {
                            actions.push(TopBarAction::ToggleSidebar);
                        }
                        if theme::toggle_icon_button(
                            ui,
                            Icon::Help,
                            Vec2::splat(theme::BTN_H_MD),
                            false,
                            true,
                            "About VMAX Cut & Keyboard Shortcuts",
                        )
                        .clicked()
                        {
                            actions.push(TopBarAction::OpenAbout);
                        }

                        theme::divider_v(ui, theme::BTN_H_MD);

                        // Primary Export CTA — always reachable on Top Context Strip even when sidebar is collapsed
                        let export_lbl = if view.checked_export_count > 0 {
                            format!("Export {}", view.checked_export_count)
                        } else {
                            "Export".to_string()
                        };
                        let exp_tip = if view.can_export {
                            "Export checked segments"
                        } else {
                            "Select at least one segment to export"
                        };
                        let exp_r = theme::icon_label_button_h(
                            ui,
                            Icon::Export,
                            &export_lbl,
                            theme::BTN_H_MD,
                            false,
                            true,
                            view.can_export,
                        );
                        let exp_sc = if view.can_export { Some("Ctrl+E") } else { None };
                        if theme::tooltip(exp_r, exp_tip, exp_sc).clicked() {
                            actions.push(TopBarAction::OpenExportModal);
                        }

                        {
                            let merge_val = view.merge;
                            let shape_resp = theme::select_dropdown(
                                ui,
                                theme::DropdownOpts::new(
                                    "top_export_shape",
                                    114.0,
                                    if merge_val {
                                        "Merge 1 file"
                                    } else {
                                        "Separate files"
                                    },
                                )
                                .popup_min_w(210.0)
                                .enabled(view.has_media),
                                |ui| {
                                    if theme::dropdown_option(
                                        ui,
                                        "Separate files (1 per segment)",
                                        !merge_val,
                                    ) {
                                        actions.push(TopBarAction::SetMerge(false));
                                    }
                                    if theme::dropdown_option(ui, "Merge into 1 file", merge_val) {
                                        actions.push(TopBarAction::SetMerge(true));
                                    }
                                },
                            );
                            theme::tooltip(
                                shape_resp,
                                if view.has_media {
                                    "Output file layout"
                                } else {
                                    "Open a video first"
                                },
                                None,
                            );

                            let mode_val = view.export_mode;
                            let tier_resp = theme::select_dropdown(
                                ui,
                                theme::DropdownOpts::new(
                                    "top_export_tier",
                                    114.0,
                                    export_tier_short_label(mode_val),
                                )
                                .popup_min_w(160.0)
                                .enabled(view.has_media),
                                |ui| {
                                    for (m, lbl) in [
                                        (ExportMode::Copy, "Lossless Copy"),
                                        (ExportMode::SmartCut, "Smart Cut"),
                                        (ExportMode::ReEncode, "Re-encode"),
                                        (ExportMode::Ffv1, "Archival Master"),
                                    ] {
                                        if theme::dropdown_option(ui, lbl, mode_val == m) {
                                            actions.push(TopBarAction::SetExportMode(m));
                                        }
                                    }
                                },
                            );
                            theme::tooltip(
                                tier_resp,
                                if view.has_media {
                                    "Export tier (synced with Export dialog)"
                                } else {
                                    "Open a video first"
                                },
                                None,
                            );

                            theme::divider_v(ui, theme::BTN_H_MD);

                            let cont_val = view.container_format;
                            let cont_resp = theme::select_dropdown(
                                ui,
                                theme::DropdownOpts::new(
                                    "top_container_fmt",
                                    114.0,
                                    cont_val.label(),
                                )
                                .popup_min_w(156.0)
                                .enabled(view.has_media),
                                |ui| {
                                    for c in ContainerFormat::ALL {
                                        if theme::dropdown_option(ui, c.label(), cont_val == c) {
                                            actions.push(TopBarAction::SetContainerFormat(c));
                                        }
                                    }
                                },
                            );
                            theme::tooltip(
                                cont_resp,
                                if view.has_media {
                                    "Output container format"
                                } else {
                                    "Open a video first"
                                },
                                None,
                            );

                            let out_lbl = match view.output_dir_mode {
                                OutputDirMode::SameAsSource => "Output: Source".to_string(),
                                OutputDirMode::Custom => {
                                    if view.custom_output_dir.trim().is_empty() {
                                        "Output: Custom".to_string()
                                    } else {
                                        format!(
                                            "Out: {}",
                                            theme::truncate_middle(view.custom_output_dir, 14)
                                        )
                                    }
                                }
                            };
                            let out_resp = theme::icon_label_button_h(
                                ui,
                                Icon::Folder,
                                &out_lbl,
                                theme::BTN_H_MD,
                                view.output_dir_mode == OutputDirMode::Custom,
                                false,
                                view.has_media,
                            );
                            let out_tip = if view.has_media {
                                "Output folder: click to toggle Source folder vs. Custom folder"
                            } else {
                                "Open a video first"
                            };
                            if theme::tooltip(out_resp, out_tip, None).clicked() {
                                actions.push(TopBarAction::ToggleOutputDirMode);
                            }
                        }
                    });
                },
            );
        });

    actions
}
