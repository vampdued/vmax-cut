//! Standard Desktop Menu Bar (`File · Edit · Segments · View · Tools · Help`) +
//! Variant C Ultra-Minimal Context Strip:
//! - Left: Open, Save, Undo/Redo, Tracks N/M popover
//! - Center: Source filename, technical specs, and Instant open badge
//! - Right: Primary Export N CTA, Help, Segments Panel toggle, Settings

use std::collections::HashSet;
use std::path::PathBuf;

use egui::{CornerRadius, Stroke, Vec2};

use crate::core::models::{CutMode, MediaInfo};
use crate::engine::content_detect::DetectionKind;
use crate::theme::{self, Icon};
use crate::ui::shortcuts::ShortcutAction;
use crate::ui::track_selector::{TrackSelectorOpts, show_track_selector};

/// Read-only view snapshot required to render the Desktop Menu Bar and Variant C Context Strip.
pub struct TopBarView<'a> {
    pub has_media: bool,
    pub is_dirty: bool,
    pub project_name: Option<&'a str>,
    pub can_export: bool,
    pub cut_mode: CutMode,
    pub checked_export_count: usize,
    pub modal_open: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub selected_count: usize,
    pub can_split: bool,
    pub sidebar_open: bool,
    pub show_waveform: bool,
    pub media: Option<&'a MediaInfo>,
    pub source_bytes: Option<u64>,
    pub playback_video_width: u32,
    pub playback_video_height: u32,
    pub recent_files: &'a [PathBuf],
    pub available_update_version: Option<&'a str>,
}

/// Typed actions emitted by the Menu Bar and Variant C Context Strip.
#[derive(Debug, Clone)]
pub enum TopBarAction {
    OpenAudioOnlyExport,
    DetectContent(DetectionKind),
    OpenSceneDetectDialog,
    ToggleWaveform,
    ImportChapters,
    CheckAll,
    CheckNone,
    CheckInvert,
    OpenRecent(PathBuf),
    ClearRecentFiles,
    CheckForUpdates,
    OpenAvailableUpdate,
    Shortcut(ShortcutAction),
}

/// Render the standard Desktop Menu Bar and Variant C Ultra-Minimal Context Strip.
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
            if view.modal_open {
                ui.disable();
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                theme::menu_bar_trigger(ui, "vmax_menu_file", "File", |ui| {
                    if theme::menu_item(ui, "Open video or project...", "Ctrl+O", true) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::OpenFile));
                    }
                    if theme::menu_item(ui, "Save project", "Ctrl+S", view.has_media) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::SaveProject));
                    }
                    if theme::menu_item(ui, "Save project as...", "Ctrl+Shift+S", view.has_media) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::SaveProjectAs));
                    }
                    theme::divider_h(ui);
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new("Open recent")
                                .small()
                                .color(theme::TEXT_SECONDARY),
                        );
                    });
                    if view.recent_files.is_empty() {
                        let _ = theme::menu_item(ui, "No recent files", "", false);
                    } else {
                        for path in view.recent_files {
                            let name = path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .map(str::to_string)
                                .unwrap_or_else(|| path.display().to_string());
                            let label = theme::truncate_middle(&name, 30);
                            if theme::menu_item(ui, &label, "", true) {
                                actions.push(TopBarAction::OpenRecent(path.clone()));
                            }
                        }
                        if theme::menu_item(ui, "Clear recent files", "", true) {
                            actions.push(TopBarAction::ClearRecentFiles);
                        }
                    }
                    theme::divider_h(ui);
                    if theme::menu_item(ui, "Export segments...", "Ctrl+E", view.can_export) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::OpenExport));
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
                    if theme::menu_item(ui, "Settings...", "Ctrl+,", true) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::OpenPreferences));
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
                    if theme::menu_item(ui, "Split at playhead", "S", view.can_split) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::SplitAtPlayhead));
                    }
                    if theme::menu_item(ui, "Join selected", "M", view.selected_count >= 2) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::MergeSelected));
                    }
                    if theme::menu_item(ui, "Delete selected", "Del", view.selected_count > 0) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::DeleteSelected));
                    }
                    theme::divider_h(ui);
                    if theme::menu_item(ui, "Import chapters as segments", "", has_chapters) {
                        actions.push(TopBarAction::ImportChapters);
                    }
                    theme::divider_h(ui);
                    if theme::menu_item(ui, "Check all", "", view.has_media) {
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
                        actions.push(TopBarAction::Shortcut(ShortcutAction::ToggleSidebar));
                    }
                    theme::divider_h(ui);
                    if theme::menu_item(ui, "Zoom in", "=", view.has_media) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::ZoomIn));
                    }
                    if theme::menu_item(ui, "Zoom out", "-", view.has_media) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::ZoomOut));
                    }
                    if theme::menu_item(ui, "Toggle fit / detail zoom", "Shift+Z", view.has_media) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::ZoomToggleFit));
                    }
                    if theme::menu_item(ui, "Reset zoom / fit", "Ctrl+0", view.has_media) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::ZoomReset));
                    }
                    theme::divider_h(ui);
                    if theme::menu_item_checked(
                        ui,
                        "Show audio waveform",
                        "",
                        view.show_waveform,
                        true,
                    ) {
                        actions.push(TopBarAction::ToggleWaveform);
                    }
                });

                theme::menu_bar_trigger(ui, "vmax_menu_tools", "Tools", |ui| {
                    if theme::menu_item(ui, "Save frame snapshot", "F12", view.has_media) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::QuickSnapshot));
                    }
                    if theme::menu_item(ui, "Audio-only extraction...", "", view.can_export) {
                        actions.push(TopBarAction::OpenAudioOnlyExport);
                    }
                    theme::divider_h(ui);
                    if theme::menu_item(ui, "Detect segments (silence)", "", view.has_media) {
                        actions.push(TopBarAction::DetectContent(DetectionKind::Silence));
                    }
                    if theme::menu_item(ui, "Detect segments (black frames)", "", view.has_media) {
                        actions.push(TopBarAction::DetectContent(DetectionKind::BlackFrames));
                    }
                    if theme::menu_item(ui, "Detect scene cuts...", "", view.has_media) {
                        actions.push(TopBarAction::OpenSceneDetectDialog);
                    }
                });

                theme::menu_bar_trigger(ui, "vmax_menu_help", "Help", |ui| {
                    if theme::menu_item(ui, "About VMAX Cut & shortcuts...", "F1", true) {
                        actions.push(TopBarAction::Shortcut(ShortcutAction::OpenShortcuts));
                    }
                    theme::divider_h(ui);
                    if theme::menu_item(ui, "Check for updates...", "", true) {
                        actions.push(TopBarAction::CheckForUpdates);
                    }
                });
            });
        });

    // 2. Variant C Ultra-Minimal Context Strip (3 locked zones via theme::split_h)
    egui::TopBottomPanel::top("vmax_context_strip")
        .frame(
            egui::Frame::new()
                .fill(theme::BG_ELEVATED)
                .inner_margin(egui::Margin::symmetric(10, 6))
                .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE)),
        )
        .show(ctx, |ui| {
            if view.modal_open {
                ui.disable();
            }
            let strip_w = ui.available_width().max(360.0);
            let (strip_rect, _) =
                ui.allocate_exact_size(Vec2::new(strip_w, theme::BTN_H_MD), egui::Sense::hover());

            let left_w = 344.0_f32.min(strip_w * 0.36);
            let right_w = if view.available_update_version.is_some() {
                356.0_f32.min(strip_w * 0.42)
            } else {
                244.0_f32.min(strip_w * 0.28)
            };
            let [left_rect, center_rect, right_rect] =
                theme::split_h(strip_rect, [left_w, -1.0, right_w], 8.0);

            // LEFT ZONE: Open · Save | Undo · Redo | Tracks N/M
            let mut left_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(left_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            left_ui.set_clip_rect(left_rect);
            left_ui.spacing_mut().item_spacing.x = 6.0;
            left_ui.spacing_mut().interact_size.y = theme::BTN_H_MD;
            left_ui.spacing_mut().button_padding = Vec2::new(8.0, 3.0);
            {
                let ui = &mut left_ui;

                let open_r = theme::icon_label_button_h(
                    ui,
                    Icon::Folder,
                    "Open",
                    theme::BTN_H_MD,
                    false,
                    false,
                    true,
                );
                if theme::tooltip(open_r, "Open video or project", Some("Ctrl+O")).clicked() {
                    actions.push(TopBarAction::Shortcut(ShortcutAction::OpenFile));
                }

                let save_r = theme::icon_label_button_h(
                    ui,
                    Icon::Save,
                    "Save",
                    theme::BTN_H_MD,
                    view.has_media && view.is_dirty,
                    false,
                    view.has_media,
                );
                let save_tip = if !view.has_media {
                    "Open a video first".to_string()
                } else if let Some(proj) = view.project_name {
                    if view.is_dirty {
                        format!("Save {proj} (unsaved changes)")
                    } else {
                        format!("Saved {proj}")
                    }
                } else if view.is_dirty {
                    "Save project (unsaved changes)".to_string()
                } else {
                    "Save project".to_string()
                };
                if theme::tooltip(
                    save_r,
                    &save_tip,
                    if view.has_media { Some("Ctrl+S") } else { None },
                )
                .clicked()
                {
                    actions.push(TopBarAction::Shortcut(ShortcutAction::SaveProject));
                }

                theme::divider_v(ui, theme::BTN_H_MD);

                if theme::toggle_icon_button(
                    ui,
                    Icon::Undo,
                    Vec2::splat(theme::BTN_H_MD),
                    false,
                    view.can_undo,
                    "Undo",
                    Some("Ctrl+Z"),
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
                    "Redo",
                    Some("Ctrl+Y"),
                )
                .clicked()
                {
                    actions.push(TopBarAction::Shortcut(ShortcutAction::Redo));
                }

                theme::divider_v(ui, theme::BTN_H_MD);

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

                let tracks_lbl = format!("Tracks {sel_tracks}/{tot_tracks}");
                let tracks_tip = if view.has_media {
                    format!(
                        "Included tracks for export ({sel_tracks} of {tot_tracks}). Click to change."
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
                            show_track_selector(
                                ui,
                                m,
                                selected_track_ids,
                                lang_order_csv,
                                &TrackSelectorOpts {
                                    heading: "Included streams",
                                    scroll_id: "top_bar_tracks_scroll",
                                    max_height: 210.0,
                                    audio_only: false,
                                    show_rule_subtext: false,
                                    compact_lang_input: true,
                                },
                            );
                        }
                    },
                );
                theme::tooltip(tracks_resp, &tracks_tip, None);
            }

            // CENTER ZONE: Source filename + specs + Instant open pill (mathematically centered)
            let mut center_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(center_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            center_ui.set_clip_rect(center_rect);
            center_ui.spacing_mut().item_spacing.x = 8.0;
            {
                let ui = &mut center_ui;
                if let Some(info) = view.media {
                    let (w, h) =
                        if view.playback_video_width > 0 && view.playback_video_height > 0 {
                            (view.playback_video_width, view.playback_video_height)
                        } else {
                            (info.width, info.height)
                        };
                    let size_str = view
                        .source_bytes
                        .map(|len| {
                            let b = len as f64;
                            if b >= 1e9 {
                                format!(" · {:.1} GB", b / 1e9)
                            } else {
                                format!(" · {:.0} MB", b / 1e6)
                            }
                        })
                        .unwrap_or_default();
                    let raw_name = info
                        .path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Source video");
                    let narrow_center = center_rect.width() < 340.0;
                    let specs_text = if narrow_center {
                        format!("{w}×{h} · {}", info.video_codec.to_ascii_uppercase())
                    } else {
                        format!(
                            "{w}×{h} · {} · {:.2} fps{size_str}",
                            info.video_codec.to_ascii_uppercase(),
                            info.avg_fps
                        )
                    };

                    let specs_font = egui::FontId::monospace(11.5);
                    let pill_w = 88.0_f32;
                    let specs_w = ui.fonts(|f| {
                        f.layout_no_wrap(specs_text.clone(), specs_font, theme::TEXT_SECONDARY)
                            .size()
                            .x
                    });
                    let total_w = specs_w + pill_w + 8.0;
                    let left_pad = ((center_rect.width() - total_w) * 0.5).max(0.0);
                    if left_pad > 0.0 {
                        ui.add_space(left_pad);
                    }

                    let specs_resp = ui.label(
                        egui::RichText::new(&specs_text)
                            .monospace()
                            .small()
                            .color(theme::TEXT_SECONDARY),
                    );
                    theme::tooltip(specs_resp, raw_name, None);

                    let (pill_rect, pill_resp) = ui.allocate_exact_size(
                        Vec2::new(pill_w, theme::BTN_H_MD - 2.0),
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
                        "Zero-Full-Scan: opened from container headers without scanning the full file.",
                        None,
                    );
                } else {
                    let hint = "Ctrl+O · MP4, MKV, MOV, WebM or .vmaxcut project";
                    let hint_w = ui.fonts(|f| {
                        f.layout_no_wrap(
                            hint.to_string(),
                            egui::FontId::proportional(12.0),
                            theme::TEXT_SECONDARY,
                        )
                        .size()
                        .x
                    });
                    let left_pad = ((center_rect.width() - hint_w) * 0.5).max(0.0);
                    if left_pad > 0.0 {
                        ui.add_space(left_pad);
                    }
                    ui.label(egui::RichText::new(hint).small().color(theme::TEXT_SECONDARY));
                }
            }

            // RIGHT ZONE: Primary Export N CTA | Help · Toggle Segments Panel · Settings
            let mut right_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(right_rect)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            right_ui.set_clip_rect(right_rect);
            right_ui.spacing_mut().item_spacing.x = 6.0;
            right_ui.spacing_mut().interact_size.y = theme::BTN_H_MD;
            right_ui.spacing_mut().button_padding = Vec2::new(8.0, 3.0);
            {
                let ui = &mut right_ui;

                if theme::toggle_icon_button(
                    ui,
                    Icon::Settings,
                    Vec2::splat(theme::BTN_H_MD),
                    false,
                    true,
                    "Settings",
                    Some("Ctrl+,"),
                )
                .clicked()
                {
                    actions.push(TopBarAction::Shortcut(ShortcutAction::OpenPreferences));
                }
                if theme::toggle_icon_button(
                    ui,
                    Icon::Sidebar,
                    Vec2::splat(theme::BTN_H_MD),
                    view.sidebar_open,
                    true,
                    "Toggle Segments Panel",
                    Some("Ctrl+B"),
                )
                .clicked()
                {
                    actions.push(TopBarAction::Shortcut(ShortcutAction::ToggleSidebar));
                }
                if theme::toggle_icon_button(
                    ui,
                    Icon::Help,
                    Vec2::splat(theme::BTN_H_MD),
                    false,
                    true,
                    "About VMAX Cut & keyboard shortcuts",
                    Some("F1"),
                )
                .clicked()
                {
                    actions.push(TopBarAction::Shortcut(ShortcutAction::OpenShortcuts));
                }

                theme::divider_v(ui, theme::BTN_H_MD);

                let export_lbl = if view.checked_export_count > 0 {
                    format!("Export {}", view.checked_export_count)
                } else {
                    "Export".to_string()
                };
                let exp_tip = if !view.can_export {
                    "Select at least one segment to export"
                } else if view.cut_mode == CutMode::Cut {
                    "Export video with checked segments removed"
                } else {
                    "Export checked segments"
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
                let exp_sc = if view.can_export {
                    Some("Ctrl+E")
                } else {
                    None
                };
                if theme::tooltip(exp_r, exp_tip, exp_sc).clicked() {
                    actions.push(TopBarAction::Shortcut(ShortcutAction::OpenExport));
                }

                if let Some(upd_ver) = view.available_update_version {
                    let upd_lbl = format!("Update v{upd_ver}");
                    let upd_btn = ui.add(
                        egui::Button::new(
                            egui::RichText::new(upd_lbl)
                                .small()
                                .strong()
                                .color(theme::TEXT_PRIMARY),
                        )
                        .fill(theme::accent_soft())
                        .stroke(Stroke::new(1.0_f32, theme::ACCENT))
                        .corner_radius(CornerRadius::same(theme::RADIUS_SM))
                        .min_size(Vec2::new(0.0, theme::BTN_H_MD - 2.0)),
                    );
                    if theme::tooltip(upd_btn, "A newer version of VMAX Cut is available", None)
                        .clicked()
                    {
                        actions.push(TopBarAction::OpenAvailableUpdate);
                    }
                }
            }
        });

    actions
}
