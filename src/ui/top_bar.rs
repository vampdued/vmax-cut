//! Top Workspace Bar module (DaVinci Resolve Cut-Page style) returning typed `TopBarAction`s
//! so `VmaxCutApp` stays a thin coordinator with zero inline menu/toolbar layout noise.

use std::path::Path;

use egui::{Color32, CornerRadius, Stroke, Vec2};

use crate::config::WorkspaceLayoutMode;
use crate::core::models::MediaInfo;
use crate::theme::{self, Icon};
use crate::ui::shortcuts::ShortcutAction;

/// Read-only view snapshot required to render the Top Workspace Bar.
pub struct TopBarView<'a> {
    pub has_media: bool,
    pub can_export: bool,
    pub has_segments: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub selected_count: usize,
    pub workspace_mode: WorkspaceLayoutMode,
    pub media: Option<&'a MediaInfo>,
    pub current_video_path: Option<&'a Path>,
    pub playback_video_width: u32,
    pub playback_video_height: u32,
}

/// Typed actions emitted by the Top Workspace Bar.
#[derive(Debug, Clone)]
pub enum TopBarAction {
    OpenFileDialog,
    SaveProject,
    ImportCsv,
    ExportCsv,
    OpenExportModal,
    OpenPreferences,
    OpenAbout,
    QuickSnapshot,
    PreviewExternalEdl,
    SplitSelected,
    MergeSelected,
    DeleteSelected,
    SetWorkspaceMode(WorkspaceLayoutMode),
    Shortcut(ShortcutAction),
}

/// Render the unified single top workspace bar and return any triggered actions.
pub fn show_top_bar(ctx: &egui::Context, view: &TopBarView<'_>) -> Vec<TopBarAction> {
    let mut actions = Vec::new();

    egui::TopBottomPanel::top("vmax_workspace_bar")
        .frame(
            egui::Frame::new()
                .fill(theme::BG_ELEVATED)
                .inner_margin(egui::Margin::symmetric(10, 6)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                // Compact app menu (`☰` Phosphor List icon) replacing full top menu bar
                ui.menu_button(
                    egui::RichText::new(Icon::Menu.glyph())
                        .font(theme::phosphor_font(17.0))
                        .color(theme::TEXT_SECONDARY),
                    |ui| {
                        ui.menu_button("File", |ui| {
                            if ui.button("Open Video / Project...").clicked() {
                                ui.close_menu();
                                actions.push(TopBarAction::OpenFileDialog);
                            }
                            if ui
                                .add_enabled(
                                    view.has_media,
                                    egui::Button::new("Save Project (Ctrl+S)"),
                                )
                                .clicked()
                            {
                                ui.close_menu();
                                actions.push(TopBarAction::SaveProject);
                            }
                            ui.separator();
                            if ui.button("Import CSV...").clicked() {
                                ui.close_menu();
                                actions.push(TopBarAction::ImportCsv);
                            }
                            if ui
                                .add_enabled(view.has_segments, egui::Button::new("Export CSV..."))
                                .clicked()
                            {
                                ui.close_menu();
                                actions.push(TopBarAction::ExportCsv);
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
                            if ui.button("Preferences...").clicked() {
                                ui.close_menu();
                                actions.push(TopBarAction::OpenPreferences);
                            }
                        });
                        ui.menu_button("Clips", |ui| {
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
                        });
                        ui.menu_button("Tools", |ui| {
                            if ui
                                .add_enabled(
                                    view.has_media,
                                    egui::Button::new("Quick Snapshot (F12)"),
                                )
                                .clicked()
                            {
                                ui.close_menu();
                                actions.push(TopBarAction::QuickSnapshot);
                            }
                            if ui
                                .add_enabled(
                                    view.can_export,
                                    egui::Button::new("Preview in External mpv (EDL)"),
                                )
                                .clicked()
                            {
                                ui.close_menu();
                                actions.push(TopBarAction::PreviewExternalEdl);
                            }
                            ui.separator();
                            let sb_lbl = if view.workspace_mode != WorkspaceLayoutMode::Focus {
                                "Hide Clips & Inspector (Ctrl+B)"
                            } else {
                                "Show Clips & Inspector (Ctrl+B)"
                            };
                            if ui.button(sb_lbl).clicked() {
                                ui.close_menu();
                                actions.push(TopBarAction::Shortcut(ShortcutAction::ToggleSidebar));
                            }
                            if ui.button("Cycle Workspace Layout (Tab)").clicked() {
                                ui.close_menu();
                                actions.push(TopBarAction::Shortcut(
                                    ShortcutAction::CycleWorkspaceLayout,
                                ));
                            }
                        });
                        ui.separator();
                        if ui.button("About VMAX Cut & Shortcuts...").clicked() {
                            ui.close_menu();
                            actions.push(TopBarAction::OpenAbout);
                        }
                    },
                );

                if theme::icon_label_button(ui, Icon::Open, "Open", false, false, true).clicked() {
                    actions.push(TopBarAction::OpenFileDialog);
                }
                if theme::icon_label_button(ui, Icon::Save, "Save", false, false, view.has_media)
                    .clicked()
                {
                    actions.push(TopBarAction::SaveProject);
                }
                ui.separator();
                if theme::icon_button(
                    ui,
                    Icon::Undo,
                    Vec2::splat(30.0),
                    false,
                    view.can_undo,
                    "Undo (Ctrl+Z)",
                )
                .clicked()
                {
                    actions.push(TopBarAction::Shortcut(ShortcutAction::Undo));
                }
                if theme::icon_button(
                    ui,
                    Icon::Redo,
                    Vec2::splat(30.0),
                    false,
                    view.can_redo,
                    "Redo (Ctrl+Y)",
                )
                .clicked()
                {
                    actions.push(TopBarAction::Shortcut(ShortcutAction::Redo));
                }

                // Centered middle-truncated media metadata pill (never pushes right cluster)
                let (media_pill_text, media_tooltip) = if let Some(info) = view.media {
                    let raw_name = info
                        .path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Media");
                    let short_name = theme::truncate_middle(raw_name, 38);
                    let (w, h) = if view.playback_video_width > 0 && view.playback_video_height > 0
                    {
                        (view.playback_video_width, view.playback_video_height)
                    } else {
                        (info.width, info.height)
                    };
                    let pill = format!(
                        "{short_name}   {w}x{h}  ·  {}  ·  {:.2} fps{}",
                        info.video_codec.to_ascii_uppercase(),
                        info.avg_fps,
                        if info.is_vfr { " (VFR)" } else { "" }
                    );
                    (pill, info.path.display().to_string())
                } else if let Some(p) = view.current_video_path {
                    let raw = p
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Loading...");
                    (theme::truncate_middle(raw, 42), p.display().to_string())
                } else {
                    (
                        "No Media  ·  Drop a video or click Open".to_string(),
                        String::new(),
                    )
                };

                let right_cluster_w = 354.0_f32;
                let avail = (ui.available_width() - right_cluster_w).max(60.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(avail, 30.0),
                    egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                    |ui| {
                        let pill_resp = egui::Frame::new()
                            .fill(theme::BG_CANVAS)
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::symmetric(12, 4))
                            .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(media_pill_text)
                                        .monospace()
                                        .small()
                                        .color(if view.has_media {
                                            theme::TEXT_PRIMARY
                                        } else {
                                            theme::TEXT_SECONDARY
                                        }),
                                );
                            })
                            .response;
                        if !media_tooltip.is_empty() {
                            pill_resp.on_hover_text(media_tooltip);
                        }
                    },
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::icon_label_button(
                        ui,
                        Icon::Export,
                        "Export",
                        false,
                        true,
                        view.can_export,
                    )
                    .on_hover_text("Export Media (Ctrl+E)")
                    .clicked()
                    {
                        actions.push(TopBarAction::OpenExportModal);
                    }
                    if theme::icon_button(
                        ui,
                        Icon::Settings,
                        Vec2::splat(30.0),
                        false,
                        true,
                        "Preferences",
                    )
                    .clicked()
                    {
                        actions.push(TopBarAction::OpenPreferences);
                    }
                    if theme::icon_button(
                        ui,
                        Icon::Camera,
                        Vec2::splat(30.0),
                        false,
                        view.has_media,
                        "Quick Snapshot (F12)",
                    )
                    .clicked()
                    {
                        actions.push(TopBarAction::QuickSnapshot);
                    }
                    // Recessed segmented Workspace Switcher (Std | Focus | Triage, shortcut: Tab)
                    egui::Frame::new()
                        .fill(theme::BG_CANVAS)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(egui::Margin::same(2))
                        .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            for mode in WorkspaceLayoutMode::ALL.into_iter().rev() {
                                let active = view.workspace_mode == mode;
                                let btn = egui::Button::new(
                                    egui::RichText::new(mode.short_label()).small().color(
                                        if active {
                                            theme::TEXT_PRIMARY
                                        } else {
                                            theme::TEXT_SECONDARY
                                        },
                                    ),
                                )
                                .fill(if active {
                                    theme::ACCENT
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(4));
                                let tip = match mode {
                                    WorkspaceLayoutMode::Standard => {
                                        "Standard Edit: Viewer + Clip Bin (Tab)"
                                    }
                                    WorkspaceLayoutMode::Focus => {
                                        "Cinema Focus: 100% Viewer & Timeline (Tab / Ctrl+B)"
                                    }
                                    WorkspaceLayoutMode::Triage => {
                                        "Clip Triage: Wide 2-Column Clip Bin + Mini Viewer (Tab)"
                                    }
                                };
                                if ui
                                    .add_sized(Vec2::new(44.0, 24.0), btn)
                                    .on_hover_text(tip)
                                    .clicked()
                                {
                                    actions.push(TopBarAction::SetWorkspaceMode(mode));
                                }
                            }
                        });
                });
            });
        });

    actions
}
