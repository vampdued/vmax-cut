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
            egui::menu::bar(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("Open Video / Project...").clicked() {
                        ui.close_menu();
                        actions.push(TopBarAction::OpenFileDialog);
                    }
                    if ui
                        .add_enabled(view.has_media, egui::Button::new("Save Project (Ctrl+S)"))
                        .clicked()
                    {
                        ui.close_menu();
                        actions.push(TopBarAction::SaveProject);
                    }
                    ui.separator();
                    if ui
                        .add_enabled(
                            view.can_export,
                            egui::Button::new("Export Media... (Ctrl+E)"),
                        )
                        .clicked()
                    {
                        ui.close_menu();
                        actions.push(TopBarAction::OpenExportModal);
                    }
                });

                ui.menu_button("Edit", |ui| {
                    if ui
                        .add_enabled(view.can_undo, egui::Button::new("Undo (Ctrl+Z)"))
                        .clicked()
                    {
                        ui.close_menu();
                        actions.push(TopBarAction::Shortcut(ShortcutAction::Undo));
                    }
                    if ui
                        .add_enabled(view.can_redo, egui::Button::new("Redo (Ctrl+Y)"))
                        .clicked()
                    {
                        ui.close_menu();
                        actions.push(TopBarAction::Shortcut(ShortcutAction::Redo));
                    }
                    ui.separator();
                    if ui
                        .add_enabled(
                            view.has_media,
                            egui::Button::new("Select All Segments (Ctrl+A)"),
                        )
                        .clicked()
                    {
                        ui.close_menu();
                        actions.push(TopBarAction::Shortcut(ShortcutAction::SelectAll));
                    }
                    ui.separator();
                    if ui.button("Settings...").clicked() {
                        ui.close_menu();
                        actions.push(TopBarAction::OpenPreferences);
                    }
                });

                ui.menu_button("Segments", |ui| {
                    if ui
                        .add_enabled(view.has_media, egui::Button::new("Mark In (I)"))
                        .clicked()
                    {
                        ui.close_menu();
                        actions.push(TopBarAction::Shortcut(ShortcutAction::MarkIn));
                    }
                    if ui
                        .add_enabled(view.has_media, egui::Button::new("Mark Out (O)"))
                        .clicked()
                    {
                        ui.close_menu();
                        actions.push(TopBarAction::Shortcut(ShortcutAction::MarkOut));
                    }
                    ui.separator();
                    if ui
                        .add_enabled(
                            view.selected_count == 1,
                            egui::Button::new("Split at Playhead (S)"),
                        )
                        .clicked()
                    {
                        ui.close_menu();
                        actions.push(TopBarAction::SplitSelected);
                    }
                    if ui
                        .add_enabled(
                            view.selected_count >= 2,
                            egui::Button::new("Merge Selected (M)"),
                        )
                        .clicked()
                    {
                        ui.close_menu();
                        actions.push(TopBarAction::MergeSelected);
                    }
                    if ui
                        .add_enabled(
                            view.selected_count > 0,
                            egui::Button::new("Delete Selected (Del)"),
                        )
                        .clicked()
                    {
                        ui.close_menu();
                        actions.push(TopBarAction::DeleteSelected);
                    }
                    ui.separator();
                    if ui
                        .add_enabled(
                            has_chapters,
                            egui::Button::new("Import Movie Chapters as Segments"),
                        )
                        .clicked()
                    {
                        ui.close_menu();
                        actions.push(TopBarAction::ImportChapters);
                    }
                    ui.separator();
                    if ui
                        .add_enabled(view.has_media, egui::Button::new("Check All for Export"))
                        .clicked()
                    {
                        ui.close_menu();
                        actions.push(TopBarAction::CheckAll);
                    }
                    if ui
                        .add_enabled(view.has_media, egui::Button::new("Uncheck All"))
                        .clicked()
                    {
                        ui.close_menu();
                        actions.push(TopBarAction::CheckNone);
                    }
                    if ui
                        .add_enabled(view.has_media, egui::Button::new("Invert Export Selection"))
                        .clicked()
                    {
                        ui.close_menu();
                        actions.push(TopBarAction::CheckInvert);
                    }
                });

                ui.menu_button("View", |ui| {
                    let lbl = if view.sidebar_open {
                        "Hide Segments Panel (Ctrl+B)"
                    } else {
                        "Show Segments Panel (Ctrl+B)"
                    };
                    if ui.button(lbl).clicked() {
                        ui.close_menu();
                        actions.push(TopBarAction::ToggleSidebar);
                    }
                    ui.separator();
                    if ui
                        .add_enabled(view.has_media, egui::Button::new("Zoom In (Ctrl++)"))
                        .clicked()
                    {
                        ui.close_menu();
                        actions.push(TopBarAction::Shortcut(ShortcutAction::ZoomIn));
                    }
                    if ui
                        .add_enabled(view.has_media, egui::Button::new("Zoom Out (Ctrl+-)"))
                        .clicked()
                    {
                        ui.close_menu();
                        actions.push(TopBarAction::Shortcut(ShortcutAction::ZoomOut));
                    }
                    if ui
                        .add_enabled(
                            view.has_media,
                            egui::Button::new("Reset Zoom / Fit (Ctrl+0)"),
                        )
                        .clicked()
                    {
                        ui.close_menu();
                        actions.push(TopBarAction::Shortcut(ShortcutAction::ZoomReset));
                    }
                });

                ui.menu_button("Tools", |ui| {
                    if ui
                        .add_enabled(view.has_media, egui::Button::new("Quick Snapshot (F12)"))
                        .clicked()
                    {
                        ui.close_menu();
                        actions.push(TopBarAction::QuickSnapshot);
                    }
                    if ui
                        .add_enabled(
                            view.can_export,
                            egui::Button::new("Audio-Only Extraction..."),
                        )
                        .clicked()
                    {
                        ui.close_menu();
                        actions.push(TopBarAction::OpenAudioOnlyExport);
                    }
                });

                ui.menu_button("Help", |ui| {
                    if ui.button("About VMAX Cut & Shortcuts...").clicked() {
                        ui.close_menu();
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
                        "Save Project (Ctrl+S)",
                    )
                    .clicked()
                    {
                        actions.push(TopBarAction::SaveProject);
                    }

                    ui.separator();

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
                        format!("{sel_tracks} of {tot_tracks} tracks")
                    } else {
                        "No tracks".to_string()
                    };
                    let tracks_tip = if view.has_media {
                        format!(
                            "{sel_tracks} of {tot_tracks} tracks selected for export. Click to change."
                        )
                    } else {
                        "Open a video first".to_string()
                    };
                    ui.add_enabled_ui(view.media.is_some(), |ui| {
                        ui.menu_button(
                            egui::RichText::new(tracks_lbl).small().color(if view.has_media {
                                theme::TEXT_PRIMARY
                            } else {
                                theme::TEXT_DISABLED
                            }),
                            |ui| {
                                ui.set_min_width(310.0);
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
                                                    "Clear",
                                                    theme::BTN_H_SM,
                                                )
                                                .clicked()
                                                {
                                                    selected_track_ids.clear();
                                                }
                                                if theme::tonal_button(
                                                    ui,
                                                    "Select all",
                                                    theme::BTN_H_SM,
                                                )
                                                .clicked()
                                                {
                                                    for t in &m.tracks {
                                                        if matches!(
                                                            t.codec_type.as_str(),
                                                            "audio" | "subtitle"
                                                        ) {
                                                            selected_track_ids
                                                                .insert(t.stream_index);
                                                        }
                                                    }
                                                }
                                            },
                                        );
                                    });
                                    ui.separator();
                                    egui::ScrollArea::vertical().max_height(210.0).show(ui, |ui| {
                                        for t in &m.tracks {
                                            if t.codec_type == "video" {
                                                let mut v_on = true;
                                                ui.add_enabled(
                                                    false,
                                                    egui::Checkbox::new(
                                                        &mut v_on,
                                                        format!(
                                                            "#{} {} · video (required)",
                                                            t.stream_index,
                                                            t.codec_name.to_ascii_uppercase()
                                                        ),
                                                    ),
                                                )
                                                .on_disabled_hover_text(
                                                    "Video track is included unless Audio-only is selected.",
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
                                            if ui.checkbox(&mut checked, row).changed() {
                                                if checked {
                                                    selected_track_ids.insert(t.stream_index);
                                                } else {
                                                    selected_track_ids.remove(&t.stream_index);
                                                }
                                            }
                                        }
                                    });
                                    ui.separator();
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new("Lang priority:")
                                                .small()
                                                .color(theme::TEXT_SECONDARY),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(lang_order_csv)
                                                .desired_width(150.0)
                                                .hint_text("eng, jpn (ISO 639-2)"),
                                        );
                                    });
                                }
                            },
                        )
                        .response
                        .on_hover_text(tracks_tip.clone())
                        .on_disabled_hover_text(tracks_tip);
                    });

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
                            Vec2::new(92.0, theme::BTN_H_SM),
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
                            "Header probed",
                            egui::FontId::proportional(11.0),
                            theme::STATUS_TEAL_TEXT,
                        );
                        pill_resp.on_hover_text(
                            "Track info was read from the file header so opening was instant. No features are limited.",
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

                        ui.separator();

                        ui.add_enabled_ui(view.has_media, |ui| {
                            let mut merge_val = view.merge;
                            egui::ComboBox::from_id_salt("top_export_shape")
                                .width(110.0)
                                .selected_text(if merge_val {
                                    "Merge 1 file"
                                } else {
                                    "Separate files"
                                })
                                .show_ui(ui, |ui| {
                                    if ui
                                        .selectable_value(
                                            &mut merge_val,
                                            false,
                                            "Separate files (1 per segment)",
                                        )
                                        .changed()
                                    {
                                        actions.push(TopBarAction::SetMerge(false));
                                    }
                                    if ui
                                        .selectable_value(&mut merge_val, true, "Merge into 1 file")
                                        .changed()
                                    {
                                        actions.push(TopBarAction::SetMerge(true));
                                    }
                                })
                                .response
                                .on_hover_text("Output file layout")
                                .on_disabled_hover_text("Open a video first");

                            let mut mode_val = view.export_mode;
                            egui::ComboBox::from_id_salt("top_export_tier")
                                .width(118.0)
                                .selected_text(export_tier_short_label(mode_val))
                                .show_ui(ui, |ui| {
                                    for (m, lbl) in [
                                        (ExportMode::Copy, "Lossless Copy"),
                                        (ExportMode::SmartCut, "Smart Cut"),
                                        (ExportMode::ReEncode, "Re-encode"),
                                        (ExportMode::Ffv1, "Archival Master"),
                                    ] {
                                        if ui.selectable_value(&mut mode_val, m, lbl).changed() {
                                            actions.push(TopBarAction::SetExportMode(m));
                                        }
                                    }
                                })
                                .response
                                .on_hover_text("Export tier (synced with Export dialog)")
                                .on_disabled_hover_text("Open a video first");

                            ui.separator();

                            let mut cont_val = view.container_format;
                            egui::ComboBox::from_id_salt("top_container_fmt")
                                .width(106.0)
                                .selected_text(cont_val.label())
                                .show_ui(ui, |ui| {
                                    for c in ContainerFormat::ALL {
                                        if ui.selectable_value(&mut cont_val, c, c.label()).changed()
                                        {
                                            actions.push(TopBarAction::SetContainerFormat(c));
                                        }
                                    }
                                })
                                .response
                                .on_hover_text("Output container format")
                                .on_disabled_hover_text("Open a video first");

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
                            if theme::icon_label_button_h(
                                ui,
                                Icon::Folder,
                                &out_lbl,
                                theme::BTN_H_MD,
                                view.output_dir_mode == OutputDirMode::Custom,
                                false,
                                view.has_media,
                            )
                            .on_hover_text(
                                "Output folder: click to toggle Source folder vs. Custom folder",
                            )
                            .on_disabled_hover_text("Open a video first")
                            .clicked()
                            {
                                actions.push(TopBarAction::ToggleOutputDirMode);
                            }
                        });
                    });
                },
            );
        });

    actions
}
