//! Collapsible Right Sidebar: clean `Clips` panel (2-line cards, right-click context menu with atomic
//! Batch recolor) and tonal `Inspector` with aligned fields, live duration + frame count, and Phosphor Pin/Jump buttons.

use std::collections::HashSet;

use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Stroke, Vec2};

use crate::core::models::Segment;
use crate::core::segment_store::SEGMENT_PALETTE;
use crate::core::timecode::{format_timecode, parse_timecode, seconds_to_frame};
use crate::theme::{self, Icon};

#[derive(Debug, Clone)]
pub enum SidebarAction {
    SelectSegment {
        uid: String,
        additive: bool,
    },
    JumpTo(f64),
    PlayClip(String),
    PreviewAll,
    SplitSelected,
    DeleteSelected,
    RecolorSelected(String),
    UpdateSegment {
        uid: String,
        name: String,
        start_sec: f64,
        end_sec: f64,
    },
    PinStartToPlayhead(String),
    PinEndToPlayhead(String),
}

#[derive(Default)]
pub struct InspectorDraft {
    pub active_uid: Option<String>,
    pub name: String,
    pub start_text: String,
    pub end_text: String,
    pub error: Option<String>,
}

impl InspectorDraft {
    pub fn sync_from(&mut self, seg: Option<&Segment>) {
        match seg {
            Some(s) if self.active_uid.as_deref() != Some(s.uid.as_str()) => {
                self.active_uid = Some(s.uid.clone());
                self.name = s.name.clone();
                self.start_text = format_timecode(s.start_sec, true);
                self.end_text = format_timecode(s.end_sec, true);
                self.error = None;
            }
            None => {
                self.active_uid = None;
                self.name.clear();
                self.start_text.clear();
                self.end_text.clear();
                self.error = None;
            }
            _ => {}
        }
    }
}

pub fn show_sidebar(
    ui: &mut egui::Ui,
    segments: &[Segment],
    selected_uids: &HashSet<String>,
    inspector: &mut InspectorDraft,
    fps: f64,
    has_media: bool,
    scroll_to_uid: Option<&str>,
) -> Vec<SidebarAction> {
    let mut actions = Vec::new();

    // Header: `Clips` + fixed-width right-aligned count badge (zero shift as count grows)
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("Clips")
                .strong()
                .color(theme::TEXT_PRIMARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let count_lbl = match segments.len() {
                0 => "0 clips".to_string(),
                1 => "1 clip".to_string(),
                n => format!("{n} clips"),
            };
            let (rect, _) = ui.allocate_exact_size(Vec2::new(68.0, 18.0), egui::Sense::hover());
            ui.painter().text(
                Pos2::new(rect.right(), rect.center().y),
                Align2::RIGHT_CENTER,
                count_lbl,
                FontId::monospace(11.5),
                theme::TEXT_SECONDARY,
            );
        });
    });

    ui.add_space(4.0);

    // Inset dark clip bin
    let list_height = (ui.available_height() - 256.0).max(130.0);
    egui::Frame::new()
        .fill(Color32::from_rgb(0x0E, 0x0F, 0x12))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            ui.set_min_height(list_height);
            egui::ScrollArea::vertical()
                .max_height(list_height)
                .show(ui, |ui| {
                    if segments.is_empty() {
                        ui.add_space(list_height * 0.34);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new("No clips marked.")
                                    .color(theme::TEXT_SECONDARY),
                            );
                            ui.label(
                                egui::RichText::new("Press I and O to mark a clip range.")
                                    .small()
                                    .color(theme::TEXT_DISABLED),
                            );
                        });
                    }
                    for seg in segments {
                        let selected = selected_uids.contains(&seg.uid);
                        let fill = if selected {
                            theme::ACCENT
                        } else {
                            theme::BG_ELEVATED
                        };
                        let sub_col = if selected {
                            theme::TEXT_MUTED_ON_ACCENT
                        } else {
                            theme::TEXT_SECONDARY
                        };

                        let frame = egui::Frame::new()
                            .fill(fill)
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::symmetric(8, 7))
                            .stroke(if selected {
                                Stroke::new(1.0_f32, theme::FOCUS_RING)
                            } else {
                                Stroke::NONE
                            });

                        let resp = frame
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (swatch_rect, _) = ui.allocate_exact_size(
                                        Vec2::new(4.0, 30.0),
                                        egui::Sense::hover(),
                                    );
                                    let swatch_col = if selected {
                                        theme::TEXT_PRIMARY
                                    } else {
                                        theme::parse_hex_color(&seg.color)
                                    };
                                    ui.painter().rect_filled(
                                        swatch_rect,
                                        CornerRadius::same(2),
                                        swatch_col,
                                    );
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(&seg.name)
                                                    .strong()
                                                    .color(theme::TEXT_PRIMARY),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        egui::RichText::new(format!(
                                                            "{:.2}s",
                                                            seg.duration()
                                                        ))
                                                        .monospace()
                                                        .small()
                                                        .color(sub_col),
                                                    );
                                                },
                                            );
                                        });
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{}  –  {}",
                                                format_timecode(seg.start_sec, true),
                                                format_timecode(seg.end_sec, true),
                                            ))
                                            .monospace()
                                            .size(11.0)
                                            .color(sub_col),
                                        );
                                    });
                                });
                            })
                            .response
                            .interact(egui::Sense::click());

                        resp.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::Button,
                                true,
                                selected,
                                format!(
                                    "{} ({} to {})",
                                    seg.name,
                                    format_timecode(seg.start_sec, true),
                                    format_timecode(seg.end_sec, true),
                                ),
                            )
                        });

                        if scroll_to_uid == Some(seg.uid.as_str()) {
                            resp.scroll_to_me(Some(egui::Align::Center));
                        }
                        if resp.clicked() {
                            let additive = ui.input(|i| {
                                i.modifiers.ctrl || i.modifiers.command || i.modifiers.shift
                            });
                            actions.push(SidebarAction::SelectSegment {
                                uid: seg.uid.clone(),
                                additive,
                            });
                        }
                        if resp.double_clicked() {
                            actions.push(SidebarAction::PlayClip(seg.uid.clone()));
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Play Clip").clicked() {
                                actions.push(SidebarAction::PlayClip(seg.uid.clone()));
                                ui.close_menu();
                            }
                            if ui.button("Jump to In").clicked() {
                                actions.push(SidebarAction::JumpTo(seg.start_sec));
                                ui.close_menu();
                            }
                            if ui.button("Jump to Out").clicked() {
                                actions.push(SidebarAction::JumpTo(seg.end_sec));
                                ui.close_menu();
                            }
                            ui.separator();
                            ui.menu_button("Set Color", |ui| {
                                ui.horizontal(|ui| {
                                    for hex in SEGMENT_PALETTE {
                                        let col = theme::parse_hex_color(hex);
                                        let (r, b) = ui.allocate_exact_size(
                                            Vec2::splat(18.0),
                                            egui::Sense::click(),
                                        );
                                        ui.painter().rect_filled(r, CornerRadius::same(4), col);
                                        if b.clicked() {
                                            if !selected {
                                                actions.push(SidebarAction::SelectSegment {
                                                    uid: seg.uid.clone(),
                                                    additive: false,
                                                });
                                            }
                                            actions.push(SidebarAction::RecolorSelected(
                                                hex.to_string(),
                                            ));
                                            ui.close_menu();
                                        }
                                    }
                                });
                            });
                            if ui.button("Split at Playhead (S)").clicked() {
                                actions.push(SidebarAction::SelectSegment {
                                    uid: seg.uid.clone(),
                                    additive: false,
                                });
                                actions.push(SidebarAction::SplitSelected);
                                ui.close_menu();
                            }
                            if ui.button("Delete Clip").clicked() {
                                if !selected {
                                    actions.push(SidebarAction::SelectSegment {
                                        uid: seg.uid.clone(),
                                        additive: false,
                                    });
                                }
                                actions.push(SidebarAction::DeleteSelected);
                                ui.close_menu();
                            }
                        });
                        ui.add_space(4.0);
                    }
                });
        });

    ui.add_space(6.0);

    // Paired tonal secondary Play Clip / Preview All buttons
    let single_uid = if selected_uids.len() == 1 {
        selected_uids.iter().next().cloned()
    } else {
        None
    };
    let col_btn_w = ((ui.available_width() - 8.0) * 0.5).max(100.0);
    ui.horizontal(|ui| {
        let play_enabled = has_media && single_uid.is_some();
        if theme::secondary_icon_label_button(ui, Icon::Play, "Play Clip", col_btn_w, play_enabled)
            .clicked()
            && let Some(uid) = &single_uid
        {
            actions.push(SidebarAction::PlayClip(uid.clone()));
        }

        let prev_enabled = has_media && !segments.is_empty();
        if theme::secondary_icon_label_button(
            ui,
            Icon::PreviewAll,
            "Preview All",
            col_btn_w,
            prev_enabled,
        )
        .clicked()
        {
            actions.push(SidebarAction::PreviewAll);
        }
    });

    ui.add_space(8.0);

    // Tonal Inspector card with exact vertical alignment on Name / In / Out
    let single_seg = single_uid
        .as_deref()
        .and_then(|uid| segments.iter().find(|s| s.uid == uid));
    inspector.sync_from(single_seg);

    ui.label(
        egui::RichText::new("Inspector")
            .small()
            .strong()
            .color(theme::TEXT_SECONDARY),
    );
    ui.add_space(2.0);
    egui::Frame::new()
        .fill(theme::BG_ELEVATED)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            let enabled = single_seg.is_some();
            ui.add_enabled_ui(enabled, |ui| {
                ui.horizontal(|ui| {
                    let (lbl_r, _) =
                        ui.allocate_exact_size(Vec2::new(42.0, 22.0), egui::Sense::hover());
                    ui.painter().text(
                        Pos2::new(lbl_r.left(), lbl_r.center().y),
                        Align2::LEFT_CENTER,
                        "Name:",
                        FontId::proportional(12.5),
                        theme::TEXT_SECONDARY,
                    );
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut inspector.name)
                            .hint_text("Clip name")
                            .desired_width(f32::INFINITY),
                    );
                    if resp.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                        && let Some(seg) = single_seg
                    {
                        try_apply_inspector(seg, inspector, &mut actions);
                    }
                });

                ui.horizontal(|ui| {
                    let (lbl_r, _) =
                        ui.allocate_exact_size(Vec2::new(42.0, 22.0), egui::Sense::hover());
                    ui.painter().text(
                        Pos2::new(lbl_r.left(), lbl_r.center().y),
                        Align2::LEFT_CENTER,
                        "In:",
                        FontId::proportional(12.5),
                        theme::TEXT_SECONDARY,
                    );
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut inspector.start_text)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(124.0),
                    );
                    if resp.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                        && let Some(seg) = single_seg
                    {
                        try_apply_inspector(seg, inspector, &mut actions);
                    }
                    if theme::icon_button(
                        ui,
                        Icon::Pin,
                        Vec2::splat(28.0),
                        false,
                        enabled,
                        "Set In to playhead",
                    )
                    .clicked()
                        && let Some(seg) = single_seg
                    {
                        actions.push(SidebarAction::PinStartToPlayhead(seg.uid.clone()));
                    }
                    if theme::icon_button(
                        ui,
                        Icon::Jump,
                        Vec2::splat(28.0),
                        false,
                        enabled,
                        "Jump to In",
                    )
                    .clicked()
                        && let Some(seg) = single_seg
                    {
                        actions.push(SidebarAction::JumpTo(seg.start_sec));
                    }
                });

                ui.horizontal(|ui| {
                    let (lbl_r, _) =
                        ui.allocate_exact_size(Vec2::new(42.0, 22.0), egui::Sense::hover());
                    ui.painter().text(
                        Pos2::new(lbl_r.left(), lbl_r.center().y),
                        Align2::LEFT_CENTER,
                        "Out:",
                        FontId::proportional(12.5),
                        theme::TEXT_SECONDARY,
                    );
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut inspector.end_text)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(124.0),
                    );
                    if resp.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter))
                        && let Some(seg) = single_seg
                    {
                        try_apply_inspector(seg, inspector, &mut actions);
                    }
                    if theme::icon_button(
                        ui,
                        Icon::Pin,
                        Vec2::splat(28.0),
                        false,
                        enabled,
                        "Set Out to playhead",
                    )
                    .clicked()
                        && let Some(seg) = single_seg
                    {
                        actions.push(SidebarAction::PinEndToPlayhead(seg.uid.clone()));
                    }
                    if theme::icon_button(
                        ui,
                        Icon::Jump,
                        Vec2::splat(28.0),
                        false,
                        enabled,
                        "Jump to Out",
                    )
                    .clicked()
                        && let Some(seg) = single_seg
                    {
                        actions.push(SidebarAction::JumpTo(seg.end_sec));
                    }
                });

                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    let len_text = if let Some(seg) = single_seg {
                        let frames = seconds_to_frame(seg.duration(), fps);
                        format!("Length:  {:.3}s  ({frames} f)", seg.duration())
                    } else {
                        "Length:  --".to_string()
                    };
                    ui.label(
                        egui::RichText::new(len_text)
                            .monospace()
                            .small()
                            .color(theme::TEXT_SECONDARY),
                    );
                    if let Some(seg) = single_seg {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Apply").clicked() {
                                try_apply_inspector(seg, inspector, &mut actions);
                            }
                        });
                    }
                });

                let (err_rect, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 16.0),
                    egui::Sense::hover(),
                );
                if let Some(err) = &inspector.error {
                    ui.painter().text(
                        Pos2::new(err_rect.left(), err_rect.center().y),
                        Align2::LEFT_CENTER,
                        err,
                        FontId::proportional(11.0),
                        theme::CUT_DANGER,
                    );
                }
            });
        });

    actions
}

fn try_apply_inspector(
    seg: &Segment,
    inspector: &mut InspectorDraft,
    actions: &mut Vec<SidebarAction>,
) {
    match (
        parse_timecode(&inspector.start_text),
        parse_timecode(&inspector.end_text),
    ) {
        (Ok(s), Ok(e)) if e - s >= 0.01 => {
            inspector.error = None;
            actions.push(SidebarAction::UpdateSegment {
                uid: seg.uid.clone(),
                name: inspector.name.clone(),
                start_sec: s,
                end_sec: e,
            });
        }
        _ => {
            inspector.error = Some("Invalid In/Out timecodes (Out must exceed In).".to_string());
        }
    }
}
