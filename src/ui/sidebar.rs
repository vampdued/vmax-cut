//! Collapsible Right Sidebar: clean `Clips` panel (2-line cards, right-click context menu with atomic
//! Batch recolor) and tonal `Inspector` with aligned fields, live duration + frame count, and Phosphor Pin/Jump buttons.

use std::collections::HashSet;

use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Stroke, Vec2};

use crate::config::SidebarSide;
use crate::core::models::Segment;
use crate::core::segment_store::SEGMENT_PALETTE;
use crate::core::timecode::{format_timecode, parse_timecode, seconds_to_frame};
use crate::theme::{self, Icon};

#[derive(Debug, Clone)]
pub enum SidebarAction {
    SelectSegment {
        uid: String,
        additive: bool,
        range: bool,
    },
    ToggleEnabled(String),
    EnableAll,
    DisableAll,
    InvertEnabled,
    EnableOnly(String),
    JumpTo(f64),
    PlayClip(String),
    PreviewAll,
    SplitSelected,
    MergeSelected,
    ToggleSelectedEnabled,
    DeleteSelected,
    RecolorSelected(String),
    ToggleSidebarSide,
    LayoutOptionChanged,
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

pub struct SidebarViewOptions<'a> {
    pub compact_rows: &'a mut bool,
    pub inspector_expanded: &'a mut bool,
    pub filter_query: &'a mut String,
    pub triage_mode: bool,
    pub sidebar_side: SidebarSide,
}

#[allow(clippy::too_many_arguments)]
pub fn show_sidebar(
    ui: &mut egui::Ui,
    segments: &[Segment],
    selected_uids: &HashSet<String>,
    inspector: &mut InspectorDraft,
    opts: &mut SidebarViewOptions<'_>,
    fps: f64,
    has_media: bool,
    scroll_to_uid: Option<&str>,
) -> Vec<SidebarAction> {
    let mut actions = Vec::new();

    // Header: `Clips` + checked/total count & live checked duration (zero-shift tabular mono)
    let enabled_count = segments.iter().filter(|s| s.enabled).count();
    let enabled_dur: f64 = segments
        .iter()
        .filter(|s| s.enabled)
        .map(Segment::duration)
        .sum();
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("Clips")
                .strong()
                .color(theme::TEXT_PRIMARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let summary_lbl = if segments.is_empty() {
                "0 clips".to_string()
            } else {
                format!(
                    "{enabled_count}/{} · {}",
                    segments.len(),
                    format_timecode(enabled_dur, false)
                )
            };
            let (rect, _) = ui.allocate_exact_size(Vec2::new(146.0, 18.0), egui::Sense::hover());
            ui.painter().text(
                Pos2::new(rect.right(), rect.center().y),
                Align2::RIGHT_CENTER,
                summary_lbl,
                FontId::monospace(11.5),
                if enabled_count == 0 && !segments.is_empty() {
                    theme::TEXT_DISABLED
                } else {
                    theme::TEXT_SECONDARY
                },
            );
        });
    });

    // Quick bulk export-checkbox controls (All / None / Invert) + Density & Dock toggles
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        let has_clips = !segments.is_empty();
        ui.add_enabled_ui(has_clips, |ui| {
            let mk_btn = |lbl: &str, active: bool| {
                egui::Button::new(egui::RichText::new(lbl).small().color(if active {
                    theme::TEXT_PRIMARY
                } else {
                    theme::TEXT_SECONDARY
                }))
                .fill(if active {
                    theme::ACCENT
                } else {
                    theme::BG_CONTROL
                })
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(4))
            };
            if ui
                .add_sized(Vec2::new(34.0, 22.0), mk_btn("All", false))
                .on_hover_text("Include all clips in export")
                .clicked()
            {
                actions.push(SidebarAction::EnableAll);
            }
            if ui
                .add_sized(Vec2::new(42.0, 22.0), mk_btn("None", false))
                .on_hover_text("Exclude all clips from export")
                .clicked()
            {
                actions.push(SidebarAction::DisableAll);
            }
            if ui
                .add_sized(Vec2::new(44.0, 22.0), mk_btn("Invert", false))
                .on_hover_text("Invert export checkboxes")
                .clicked()
            {
                actions.push(SidebarAction::InvertEnabled);
            }
        });

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let dock_lbl = match opts.sidebar_side {
                SidebarSide::Right => "Dock L",
                SidebarSide::Left => "Dock R",
            };
            let dock_btn = egui::Button::new(
                egui::RichText::new(dock_lbl)
                    .small()
                    .color(theme::TEXT_SECONDARY),
            )
            .fill(theme::BG_CONTROL)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(4));
            if ui
                .add_sized(Vec2::new(48.0, 22.0), dock_btn)
                .on_hover_text("Switch Clip Bin between Left and Right dock")
                .clicked()
            {
                actions.push(SidebarAction::ToggleSidebarSide);
            }

            let density_btn = egui::Button::new(
                egui::RichText::new(if *opts.compact_rows {
                    "1-Line"
                } else {
                    "2-Line"
                })
                .small()
                .color(if *opts.compact_rows {
                    theme::TEXT_PRIMARY
                } else {
                    theme::TEXT_SECONDARY
                }),
            )
            .fill(if *opts.compact_rows {
                theme::ACCENT
            } else {
                theme::BG_CONTROL
            })
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(4));
            if ui
                .add_sized(Vec2::new(48.0, 22.0), density_btn)
                .on_hover_text("Toggle Compact 1-line vs. Comfortable 2-line clip rows")
                .clicked()
            {
                *opts.compact_rows = !*opts.compact_rows;
                actions.push(SidebarAction::LayoutOptionChanged);
            }
        });
    });

    // Show inline filter box only when 4+ clips exist (or a filter is active) to preserve Clip Bin height
    if segments.len() >= 4 || !opts.filter_query.is_empty() {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let clear_w = if opts.filter_query.is_empty() {
                0.0
            } else {
                26.0
            };
            let filter_w = (ui.available_width() - clear_w).max(80.0);
            ui.add(
                egui::TextEdit::singleline(opts.filter_query)
                    .hint_text("Filter clips by name...")
                    .desired_width(filter_w),
            );
            if !opts.filter_query.is_empty()
                && ui
                    .add_sized(Vec2::new(22.0, 22.0), egui::Button::new("x"))
                    .on_hover_text("Clear filter")
                    .clicked()
            {
                opts.filter_query.clear();
            }
        });
    }

    ui.add_space(4.0);

    let filter_lc = opts.filter_query.trim().to_ascii_lowercase();
    let visible_segments: Vec<&Segment> = if filter_lc.is_empty() {
        segments.iter().collect()
    } else {
        segments
            .iter()
            .filter(|s| s.name.to_ascii_lowercase().contains(&filter_lc))
            .collect()
    };

    // Dynamic Clip Bin height: accurate reserves prevent Batch Bar clipping and maximize visible rows
    let is_multi_select = selected_uids.len() >= 2;
    let show_inspector_body = *opts.inspector_expanded && !segments.is_empty() && !opts.triage_mode;
    let footer_reserve = if is_multi_select {
        178.0
    } else if show_inspector_body {
        246.0
    } else {
        80.0
    };
    let list_height = (ui.available_height() - footer_reserve).max(120.0);
    let compact_rows = *opts.compact_rows;
    let use_two_cols = opts.triage_mode && ui.available_width() >= 480.0;

    egui::Frame::new()
        .fill(Color32::from_rgb(0x0E, 0x0F, 0x12))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            ui.set_min_height(list_height);
            egui::ScrollArea::vertical()
                .max_height(list_height)
                .show(ui, |ui| {
                    if visible_segments.is_empty() {
                        ui.add_space(list_height * 0.34);
                        ui.vertical_centered(|ui| {
                            let empty_title = if segments.is_empty() {
                                "No clips marked."
                            } else {
                                "No clips match filter."
                            };
                            ui.label(egui::RichText::new(empty_title).color(theme::TEXT_SECONDARY));
                            if segments.is_empty() {
                                ui.label(
                                    egui::RichText::new("Press I and O to mark a clip range.")
                                        .small()
                                        .color(theme::TEXT_DISABLED),
                                );
                            }
                        });
                    } else if use_two_cols {
                        for pair in visible_segments.chunks(2) {
                            ui.columns(2, |cols| {
                                render_clip_row(
                                    &mut cols[0],
                                    pair[0],
                                    selected_uids,
                                    compact_rows,
                                    scroll_to_uid,
                                    &mut actions,
                                );
                                if let Some(second) = pair.get(1) {
                                    render_clip_row(
                                        &mut cols[1],
                                        second,
                                        selected_uids,
                                        compact_rows,
                                        scroll_to_uid,
                                        &mut actions,
                                    );
                                }
                            });
                            ui.add_space(if compact_rows { 2.0 } else { 4.0 });
                        }
                    } else {
                        for seg in &visible_segments {
                            render_clip_row(
                                ui,
                                seg,
                                selected_uids,
                                compact_rows,
                                scroll_to_uid,
                                &mut actions,
                            );
                            ui.add_space(if compact_rows { 2.0 } else { 4.0 });
                        }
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
    let col_btn_w = if opts.triage_mode {
        142.0_f32
    } else {
        ((ui.available_width() - 8.0) * 0.5).max(100.0)
    };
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

    // Contextual Batch Actions Bar when 2+ clips are selected; otherwise Collapsible Inspector Accordion
    let single_seg = single_uid
        .as_deref()
        .and_then(|uid| segments.iter().find(|s| s.uid == uid));
    inspector.sync_from(single_seg);

    if is_multi_select {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!("Batch Actions ({} selected)", selected_uids.len()))
                    .small()
                    .strong()
                    .color(theme::FOCUS_RING),
            );
        });
        ui.add_space(2.0);
        egui::Frame::new()
            .fill(theme::BG_ELEVATED)
            .corner_radius(CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .button("Toggle Export (X)")
                        .on_hover_text("Include or exclude all selected clips")
                        .clicked()
                    {
                        actions.push(SidebarAction::ToggleSelectedEnabled);
                    }
                    if ui
                        .button("Merge (M)")
                        .on_hover_text("Merge adjacent selected clips")
                        .clicked()
                    {
                        actions.push(SidebarAction::MergeSelected);
                    }
                    if ui
                        .button("Delete")
                        .on_hover_text("Delete all selected clips (Del)")
                        .clicked()
                    {
                        actions.push(SidebarAction::DeleteSelected);
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Color:")
                            .small()
                            .color(theme::TEXT_SECONDARY),
                    );
                    for hex in SEGMENT_PALETTE {
                        let col = theme::parse_hex_color(hex);
                        let (r, b) =
                            ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::click());
                        ui.painter().rect_filled(r, CornerRadius::same(4), col);
                        if b.on_hover_text("Apply color to selected clips").clicked() {
                            actions.push(SidebarAction::RecolorSelected(hex.to_string()));
                        }
                    }
                });
            });
        return actions;
    }

    // Crisp painted vector chevron (avoids missing Unicode triangle tofu in Inter-Regular.otf)
    let is_expanded = show_inspector_body;
    let header_resp = ui
        .horizontal(|ui| {
            let (chev_rect, chev_resp) =
                ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::click());
            let c = chev_rect.center();
            let chev_stroke = Stroke::new(1.5_f32, theme::TEXT_SECONDARY);
            if is_expanded {
                ui.painter().line_segment(
                    [Pos2::new(c.x - 3.5, c.y - 1.5), Pos2::new(c.x, c.y + 2.0)],
                    chev_stroke,
                );
                ui.painter().line_segment(
                    [Pos2::new(c.x, c.y + 2.0), Pos2::new(c.x + 3.5, c.y - 1.5)],
                    chev_stroke,
                );
            } else {
                ui.painter().line_segment(
                    [Pos2::new(c.x - 1.5, c.y - 3.5), Pos2::new(c.x + 2.0, c.y)],
                    chev_stroke,
                );
                ui.painter().line_segment(
                    [Pos2::new(c.x + 2.0, c.y), Pos2::new(c.x - 1.5, c.y + 3.5)],
                    chev_stroke,
                );
            }
            let lbl = if is_expanded {
                "Inspector"
            } else if opts.triage_mode {
                "Inspector (switch to Std to edit)"
            } else {
                "Inspector (collapsed)"
            };
            let lbl_resp = ui.add(
                egui::Button::new(
                    egui::RichText::new(lbl)
                        .small()
                        .strong()
                        .color(theme::TEXT_SECONDARY),
                )
                .frame(false),
            );
            chev_resp.union(lbl_resp)
        })
        .inner;
    if header_resp.clicked() && !opts.triage_mode {
        *opts.inspector_expanded = !*opts.inspector_expanded;
        actions.push(SidebarAction::LayoutOptionChanged);
    }
    if !is_expanded {
        return actions;
    }

    ui.add_space(2.0);
    egui::Frame::new()
        .fill(theme::BG_ELEVATED)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(10, 8))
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

fn render_clip_row(
    ui: &mut egui::Ui,
    seg: &Segment,
    selected_uids: &HashSet<String>,
    compact: bool,
    scroll_to_uid: Option<&str>,
    actions: &mut Vec<SidebarAction>,
) {
    let selected = selected_uids.contains(&seg.uid);
    let enabled = seg.enabled;
    let fill = if selected {
        theme::ACCENT
    } else if enabled {
        theme::BG_ELEVATED
    } else {
        theme::BG_PANEL
    };
    let title_col = if selected || enabled {
        theme::TEXT_PRIMARY
    } else {
        theme::TEXT_DISABLED
    };
    let sub_col = if selected {
        theme::TEXT_MUTED_ON_ACCENT
    } else if enabled {
        theme::TEXT_SECONDARY
    } else {
        theme::TEXT_DISABLED
    };

    let pad_y = if compact { 4 } else { 7 };
    let frame = egui::Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(8, pad_y))
        .stroke(if selected {
            Stroke::new(1.0_f32, theme::FOCUS_RING)
        } else {
            Stroke::NONE
        });

    let mut checkbox_clicked = false;
    let resp = frame
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                // 1-click export checkbox (decoupled from editor selection)
                let cb_sz = if compact { 16.0 } else { 18.0 };
                let (cb_rect, cb_resp) =
                    ui.allocate_exact_size(Vec2::splat(cb_sz), egui::Sense::click());
                let box_rect = cb_rect.shrink(1.0);
                if enabled {
                    let cb_fill = if selected {
                        theme::TEXT_PRIMARY
                    } else {
                        theme::ACCENT
                    };
                    let check_col = if selected {
                        theme::ACCENT
                    } else {
                        theme::TEXT_PRIMARY
                    };
                    ui.painter()
                        .rect_filled(box_rect, CornerRadius::same(4), cb_fill);
                    let p1 = Pos2::new(box_rect.left() + 3.0, box_rect.center().y + 0.5);
                    let p2 = Pos2::new(box_rect.center().x - 1.0, box_rect.bottom() - 3.0);
                    let p3 = Pos2::new(box_rect.right() - 2.8, box_rect.top() + 3.0);
                    ui.painter()
                        .line_segment([p1, p2], Stroke::new(1.8_f32, check_col));
                    ui.painter()
                        .line_segment([p2, p3], Stroke::new(1.8_f32, check_col));
                } else {
                    let stroke_col = if selected {
                        theme::TEXT_MUTED_ON_ACCENT
                    } else {
                        theme::BORDER_STRONG
                    };
                    ui.painter().rect_stroke(
                        box_rect,
                        CornerRadius::same(4),
                        Stroke::new(1.5_f32, stroke_col),
                        egui::StrokeKind::Inside,
                    );
                }
                cb_resp.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::Checkbox,
                        true,
                        enabled,
                        format!("Include {} in export", seg.name),
                    )
                });
                let cb_resp = cb_resp.on_hover_text(if enabled {
                    "Included in export (click to exclude, or press X)"
                } else {
                    "Excluded from export (click to include, or press X)"
                });
                if cb_resp.clicked() {
                    checkbox_clicked = true;
                    actions.push(SidebarAction::ToggleEnabled(seg.uid.clone()));
                }

                let swatch_h = if compact { 16.0 } else { 30.0 };
                let (swatch_rect, _) =
                    ui.allocate_exact_size(Vec2::new(4.0, swatch_h), egui::Sense::hover());
                let swatch_col = if selected {
                    theme::TEXT_PRIMARY
                } else if enabled {
                    theme::parse_hex_color(&seg.color)
                } else {
                    theme::BORDER_STRONG
                };
                ui.painter()
                    .rect_filled(swatch_rect, CornerRadius::same(2), swatch_col);

                if compact {
                    ui.label(
                        egui::RichText::new(theme::truncate_middle(&seg.name, 18))
                            .strong()
                            .size(12.0)
                            .color(title_col),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!("{:.1}s", seg.duration()))
                                .monospace()
                                .size(11.0)
                                .color(sub_col),
                        );
                        ui.label(
                            egui::RichText::new(format_timecode(seg.start_sec, false))
                                .monospace()
                                .size(11.0)
                                .color(sub_col),
                        );
                    });
                } else {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&seg.name).strong().color(title_col));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(format!("{:.2}s", seg.duration()))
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
                }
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
    if resp.clicked() && !checkbox_clicked {
        let additive = ui.input(|i| i.modifiers.ctrl || i.modifiers.command);
        let range = ui.input(|i| i.modifiers.shift);
        actions.push(SidebarAction::SelectSegment {
            uid: seg.uid.clone(),
            additive,
            range,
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
        let toggle_lbl = if seg.enabled {
            "Exclude from Export (X)"
        } else {
            "Include in Export (X)"
        };
        if ui.button(toggle_lbl).clicked() {
            actions.push(SidebarAction::ToggleEnabled(seg.uid.clone()));
            ui.close_menu();
        }
        if ui.button("Export Only This Clip").clicked() {
            actions.push(SidebarAction::EnableOnly(seg.uid.clone()));
            ui.close_menu();
        }
        ui.separator();
        ui.menu_button("Set Color", |ui| {
            ui.horizontal(|ui| {
                for hex in SEGMENT_PALETTE {
                    let col = theme::parse_hex_color(hex);
                    let (r, b) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::click());
                    ui.painter().rect_filled(r, CornerRadius::same(4), col);
                    if b.clicked() {
                        if !selected {
                            actions.push(SidebarAction::SelectSegment {
                                uid: seg.uid.clone(),
                                additive: false,
                                range: false,
                            });
                        }
                        actions.push(SidebarAction::RecolorSelected(hex.to_string()));
                        ui.close_menu();
                    }
                }
            });
        });
        if ui.button("Split at Playhead (S)").clicked() {
            actions.push(SidebarAction::SelectSegment {
                uid: seg.uid.clone(),
                additive: false,
                range: false,
            });
            actions.push(SidebarAction::SplitSelected);
            ui.close_menu();
        }
        if ui.button("Delete Clip").clicked() {
            if !selected {
                actions.push(SidebarAction::SelectSegment {
                    uid: seg.uid.clone(),
                    additive: false,
                    range: false,
                });
            }
            actions.push(SidebarAction::DeleteSelected);
            ui.close_menu();
        }
    });
}
