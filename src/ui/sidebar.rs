//! Focused Segments Panel (ADR-0003 & ADR-0004):
//! - Header: `Segments (checked/total)`, `Chapters (N)` import, `All/None`
//! - Filter row: instant search (`Filter segments...`) + `Check shown`
//! - Scrollable list: compact 50 px cards with 3 px color stripe, checkbox, inline rename, duration + est MB
//! - Compact footer: 1-row `In`/`Out` pin editor, batch actions, Keyframe-Snap honesty bar, `Export total`

use std::collections::HashSet;

use egui::{Color32, CornerRadius, Stroke, Vec2};

use crate::core::models::{ExportMode, Segment};
use crate::core::timecode::{format_timecode, parse_timecode};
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
    CheckVisible(Vec<String>),
    ImportChapters,
    JumpTo(f64),
    PlaySegment(String),
    SplitSelected,
    MergeSelected,
    ToggleSelectedEnabled,
    DeleteSelected,
    DeleteSegment(String),
    UpdateSegment {
        uid: String,
        name: String,
        start_sec: f64,
        end_sec: f64,
    },
    PinStartToPlayhead(String),
    PinEndToPlayhead(String),
    SwitchToSmartCut,
}

#[derive(Default)]
pub struct SegmentInlineEditor {
    pub active_uid: Option<String>,
    pub start_text: String,
    pub end_text: String,
    pub renaming_uid: Option<String>,
    pub rename_buf: String,
}

impl SegmentInlineEditor {
    pub fn sync_from(&mut self, seg: Option<&Segment>) {
        let next_uid = seg.map(|s| s.uid.clone());
        if self.active_uid != next_uid {
            self.active_uid = next_uid;
            if let Some(s) = seg {
                self.start_text = format_timecode(s.start_sec, true);
                self.end_text = format_timecode(s.end_sec, true);
            } else {
                self.start_text.clear();
                self.end_text.clear();
            }
        }
    }
}

pub struct SidebarView<'a> {
    pub filter_query: &'a mut String,
    pub chapter_count: usize,
    pub source_bytes: Option<u64>,
    pub media_duration: f64,
    pub export_mode: ExportMode,
    pub snap_keyframes: bool,
}

fn format_est_size(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("~{:.2} GB", b / 1e9)
    } else {
        format!("~{} MB", (b / 1e6).round() as u64)
    }
}

fn estimate_bytes(source_bytes: Option<u64>, media_dur: f64, seg_dur: f64) -> Option<u64> {
    let total = source_bytes?;
    if media_dur <= 0.0 || seg_dur <= 0.0 {
        return None;
    }
    Some(((total as f64) * (seg_dur / media_dur).clamp(0.0, 1.0)).round() as u64)
}

/// Allocates a bounded single-row horizontal strip with vertical centering.
/// Unlike `ui.horizontal_centered`, this never expands vertically to fill the parent panel.
fn fixed_row<R>(
    ui: &mut egui::Ui,
    height: f32,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        Vec2::new(width, height),
        egui::Layout::left_to_right(egui::Align::Center),
        add_contents,
    )
    .inner
}

#[allow(clippy::too_many_arguments)]
pub fn show_sidebar(
    ui: &mut egui::Ui,
    segments: &[Segment],
    selected_uids: &HashSet<String>,
    editor: &mut SegmentInlineEditor,
    view: &mut SidebarView<'_>,
    has_media: bool,
) -> Vec<SidebarAction> {
    let mut actions = Vec::new();
    let checked_count = segments.iter().filter(|s| s.enabled).count();
    let total_count = segments.len();

    let single_selected = if selected_uids.len() == 1 {
        selected_uids
            .iter()
            .next()
            .and_then(|uid| segments.iter().find(|s| &s.uid == uid))
    } else {
        None
    };
    editor.sync_from(single_selected);

    // 1. Header (UI-08, CP-02: explicit noun count + All / Clear buttons)
    fixed_row(ui, 26.0, |ui| {
        ui.label(
            egui::RichText::new("Segments")
                .strong()
                .color(theme::TEXT_PRIMARY),
        );
        ui.label(
            egui::RichText::new(format!("{checked_count} of {total_count}"))
                .monospace()
                .small()
                .color(theme::TEXT_SECONDARY),
        );

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if ui
                .add_enabled(
                    has_media && checked_count > 0,
                    egui::Button::new(egui::RichText::new("Clear").small())
                        .min_size(Vec2::new(42.0, 22.0)),
                )
                .on_hover_text("Uncheck all segments")
                .clicked()
            {
                actions.push(SidebarAction::DisableAll);
            }
            if ui
                .add_enabled(
                    has_media && total_count > 0,
                    egui::Button::new(egui::RichText::new("All").small())
                        .min_size(Vec2::new(32.0, 22.0)),
                )
                .on_hover_text("Check all segments for export")
                .clicked()
            {
                actions.push(SidebarAction::EnableAll);
            }
            if view.chapter_count > 0
                && ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new(format!("From chapters · {}", view.chapter_count))
                                .small(),
                        )
                        .min_size(Vec2::new(0.0, 22.0)),
                    )
                    .on_hover_text("Import embedded movie chapters as Segments")
                    .clicked()
            {
                actions.push(SidebarAction::ImportChapters);
            }
        });
    });

    ui.add_space(6.0);

    // 2. Smart Filter Bar
    let q_lower = view.filter_query.trim().to_ascii_lowercase();
    let visible_indices: Vec<usize> = segments
        .iter()
        .enumerate()
        .filter(|(_, seg)| q_lower.is_empty() || seg.name.to_ascii_lowercase().contains(&q_lower))
        .map(|(i, _)| i)
        .collect();

    fixed_row(ui, 28.0, |ui| {
        let input_w = if q_lower.is_empty() {
            ui.available_width()
        } else {
            (ui.available_width() - 92.0).max(80.0)
        };
        ui.add(
            egui::TextEdit::singleline(view.filter_query)
                .desired_width(input_w)
                .margin(egui::Margin::symmetric(8, 5))
                .background_color(Color32::from_rgb(0x12, 0x14, 0x19))
                .hint_text("Filter segments by name..."),
        );
        if !q_lower.is_empty() && ui.small_button("Check shown").clicked() {
            let uids = visible_indices
                .iter()
                .map(|&i| segments[i].uid.clone())
                .collect();
            actions.push(SidebarAction::CheckVisible(uids));
        }
    });

    ui.add_space(6.0);
    ui.separator();
    ui.add_space(4.0);

    // 3. Scrollable Segments List (reserves exact bounded height so Export total is never clipped)
    let show_honesty_bar = single_selected.is_some() && view.export_mode == ExportMode::Copy;
    let footer_h = if show_honesty_bar { 172.0 } else { 132.0 };
    let list_h = (ui.available_height() - footer_h).max(96.0);

    egui::ScrollArea::vertical()
        .max_height(list_h)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if !has_media || segments.is_empty() {
                ui.add_space(18.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(
                            "Press I to mark Start and O to mark End, or import chapters.",
                        )
                        .small()
                        .color(theme::TEXT_SECONDARY),
                    );
                });
                return;
            }
            if visible_indices.is_empty() && !q_lower.is_empty() {
                ui.add_space(18.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "No segments match \"{}\".",
                            view.filter_query.trim()
                        ))
                        .small()
                        .color(theme::TEXT_SECONDARY),
                    );
                    ui.add_space(6.0);
                    if ui.small_button("Clear filter").clicked() {
                        view.filter_query.clear();
                    }
                });
                return;
            }

            for &idx in &visible_indices {
                let seg = &segments[idx];
                let is_sel = selected_uids.contains(&seg.uid);
                let fill = if is_sel {
                    Color32::from_rgba_unmultiplied(47, 91, 255, 42)
                } else {
                    theme::BG_ELEVATED
                };
                let stroke_col = if is_sel {
                    theme::ACCENT
                } else {
                    theme::BORDER_SUBTLE
                };
                let accent_col = theme::parse_hex_color(&seg.color);

                let frame_resp = egui::Frame::new()
                    .fill(fill)
                    .corner_radius(CornerRadius::same(5))
                    .inner_margin(egui::Margin {
                        left: 11,
                        right: 8,
                        top: 6,
                        bottom: 6,
                    })
                    .stroke(Stroke::new(1.0_f32, stroke_col))
                    .show(ui, |ui| {
                        fixed_row(ui, 36.0, |ui| {
                            let mut enabled = seg.enabled;
                            if ui
                                .checkbox(&mut enabled, "")
                                .on_hover_text("Include in export")
                                .changed()
                            {
                                actions.push(SidebarAction::ToggleEnabled(seg.uid.clone()));
                            }

                            let text_w = (ui.available_width() - 62.0).max(100.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(text_w, 36.0),
                                egui::Layout::top_down(egui::Align::LEFT),
                                |ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    let is_renaming =
                                        editor.renaming_uid.as_deref() == Some(seg.uid.as_str());
                                    if is_renaming {
                                        let te = ui.add(
                                            egui::TextEdit::singleline(&mut editor.rename_buf)
                                                .desired_width(text_w - 4.0),
                                        );
                                        if te.lost_focus()
                                            || ui.input(|i| i.key_pressed(egui::Key::Enter))
                                        {
                                            let new_name = editor.rename_buf.trim().to_string();
                                            actions.push(SidebarAction::UpdateSegment {
                                                uid: seg.uid.clone(),
                                                name: new_name,
                                                start_sec: seg.start_sec,
                                                end_sec: seg.end_sec,
                                            });
                                            editor.renaming_uid = None;
                                        } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                            editor.renaming_uid = None;
                                        }
                                    } else {
                                        let display_name = if seg.name.trim().is_empty() {
                                            format!("Segment {:02}", idx + 1)
                                        } else {
                                            seg.name.clone()
                                        };
                                        let title_resp = ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(display_name).strong().color(
                                                    if seg.enabled {
                                                        theme::TEXT_PRIMARY
                                                    } else {
                                                        theme::TEXT_SECONDARY
                                                    },
                                                ),
                                            )
                                            .truncate()
                                            .sense(egui::Sense::click()),
                                        );
                                        if title_resp.double_clicked() {
                                            editor.renaming_uid = Some(seg.uid.clone());
                                            editor.rename_buf = seg.name.clone();
                                        }
                                    }

                                    let dur = seg.duration();
                                    let size_part =
                                        estimate_bytes(view.source_bytes, view.media_duration, dur)
                                            .map(|b| format!(" · {}", format_est_size(b)))
                                            .unwrap_or_default();
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(format!(
                                                "{} → {} ({}{size_part})",
                                                format_timecode(seg.start_sec, false),
                                                format_timecode(seg.end_sec, false),
                                                format_timecode(dur, false),
                                            ))
                                            .monospace()
                                            .small()
                                            .color(theme::TEXT_SECONDARY),
                                        )
                                        .truncate(),
                                    );
                                },
                            );

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new("×")
                                                    .color(theme::TEXT_DISABLED),
                                            )
                                            .fill(Color32::TRANSPARENT)
                                            .stroke(Stroke::NONE)
                                            .min_size(Vec2::splat(24.0)),
                                        )
                                        .on_hover_text("Delete Segment")
                                        .clicked()
                                    {
                                        actions.push(SidebarAction::DeleteSegment(seg.uid.clone()));
                                    }
                                    if theme::toggle_icon_button(
                                        ui,
                                        Icon::Play,
                                        Vec2::splat(24.0),
                                        false,
                                        has_media,
                                        "Play Segment",
                                    )
                                    .clicked()
                                    {
                                        actions.push(SidebarAction::PlaySegment(seg.uid.clone()));
                                    }
                                },
                            );
                        });
                    })
                    .response;

                // Paint crisp 3 px left color stripe matching the timeline bar
                let stripe_rect = egui::Rect::from_min_max(
                    egui::Pos2::new(frame_resp.rect.left() + 1.0, frame_resp.rect.top() + 3.0),
                    egui::Pos2::new(frame_resp.rect.left() + 4.0, frame_resp.rect.bottom() - 3.0),
                );
                ui.painter().rect_filled(
                    stripe_rect,
                    CornerRadius::same(2),
                    if seg.enabled {
                        accent_col
                    } else {
                        Color32::from_rgba_unmultiplied(
                            accent_col.r(),
                            accent_col.g(),
                            accent_col.b(),
                            85,
                        )
                    },
                );

                if frame_resp.interact(egui::Sense::click()).clicked() {
                    let (ctrl, shift) =
                        ui.input(|i| (i.modifiers.ctrl || i.modifiers.command, i.modifiers.shift));
                    actions.push(SidebarAction::SelectSegment {
                        uid: seg.uid.clone(),
                        additive: ctrl,
                        range: shift,
                    });
                    if !ctrl && !shift {
                        actions.push(SidebarAction::JumpTo(seg.start_sec));
                    }
                }
                ui.add_space(5.0);
            }
        });

    // 4. Compact Footer (always visible at bottom: In/Out pin + Batch Actions + Honesty Bar + Export Total)
    ui.add_space(4.0);
    ui.separator();
    ui.add_space(6.0);

    // 1-row active Segment In/Out edit & pin
    ui.add_enabled_ui(single_selected.is_some(), |ui| {
        fixed_row(ui, 26.0, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().interact_size.y = 24.0;
            ui.label(
                egui::RichText::new("In")
                    .small()
                    .color(theme::TEXT_SECONDARY),
            );
            let s_resp = ui.add(
                egui::TextEdit::singleline(&mut editor.start_text)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(94.0),
            );
            if theme::icon_button(
                ui,
                Icon::Pin,
                Vec2::splat(24.0),
                false,
                single_selected.is_some(),
                "Pin Segment In to Playhead",
            )
            .clicked()
                && let Some(seg) = single_selected
            {
                actions.push(SidebarAction::PinStartToPlayhead(seg.uid.clone()));
            }
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new("Out")
                    .small()
                    .color(theme::TEXT_SECONDARY),
            );
            let e_resp = ui.add(
                egui::TextEdit::singleline(&mut editor.end_text)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(94.0),
            );
            if theme::icon_button(
                ui,
                Icon::Pin,
                Vec2::splat(24.0),
                false,
                single_selected.is_some(),
                "Pin Segment Out to Playhead",
            )
            .clicked()
                && let Some(seg) = single_selected
            {
                actions.push(SidebarAction::PinEndToPlayhead(seg.uid.clone()));
            }

            if (s_resp.lost_focus() || e_resp.lost_focus())
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                && let Some(seg) = single_selected
                && let (Ok(s), Ok(e)) = (
                    parse_timecode(&editor.start_text),
                    parse_timecode(&editor.end_text),
                )
                && e > s + 0.01
            {
                actions.push(SidebarAction::UpdateSegment {
                    uid: seg.uid.clone(),
                    name: seg.name.clone(),
                    start_sec: s,
                    end_sec: e,
                });
            }
        });
    });

    ui.add_space(6.0);

    // Contextual Batch Actions
    let sel_count = selected_uids.len();
    fixed_row(ui, 26.0, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.spacing_mut().interact_size.y = 24.0;
        if ui
            .add_enabled(
                sel_count == 1,
                egui::Button::new("Split").min_size(Vec2::new(52.0, 24.0)),
            )
            .on_hover_text("Split at Playhead (S)")
            .clicked()
        {
            actions.push(SidebarAction::SplitSelected);
        }
        if ui
            .add_enabled(
                sel_count >= 2,
                egui::Button::new("Merge").min_size(Vec2::new(56.0, 24.0)),
            )
            .on_hover_text("Merge Selected (M)")
            .clicked()
        {
            actions.push(SidebarAction::MergeSelected);
        }
        if ui
            .add_enabled(
                sel_count > 0,
                egui::Button::new("Keep / Cut").min_size(Vec2::new(72.0, 24.0)),
            )
            .on_hover_text("Include or exclude selected segments in export (X)")
            .clicked()
        {
            actions.push(SidebarAction::ToggleSelectedEnabled);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if theme::icon_button(
                ui,
                Icon::Trash,
                Vec2::splat(24.0),
                false,
                sel_count > 0,
                "Delete Selected (Del)",
            )
            .clicked()
            {
                actions.push(SidebarAction::DeleteSelected);
            }
        });
    });

    // Lossless Copy Keyframe-Snap Honesty Bar (UI-10: WCAG AA contrast + explicit verb button)
    if show_honesty_bar {
        ui.add_space(6.0);
        egui::Frame::new()
            .fill(Color32::from_rgb(0x18, 0x20, 0x33))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(egui::Margin::symmetric(8, 4))
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x33, 0x47, 0x73)))
            .show(ui, |ui| {
                fixed_row(ui, 22.0, |ui| {
                    let msg = if view.snap_keyframes {
                        "Lossless Copy: cuts snap to keyframe"
                    } else {
                        "Lossless Copy: raw cut (may freeze start)"
                    };
                    ui.label(
                        egui::RichText::new(msg)
                            .small()
                            .color(Color32::from_rgb(0xD8, 0xE2, 0xFF)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Use Smart Cut").clicked() {
                            actions.push(SidebarAction::SwitchToSmartCut);
                        }
                    });
                });
            });
    }

    // Export Total Footer
    ui.add_space(6.0);
    let enabled_dur: f64 = segments
        .iter()
        .filter(|s| s.enabled)
        .map(Segment::duration)
        .sum();
    let total_size = estimate_bytes(view.source_bytes, view.media_duration, enabled_dur)
        .map(|b| format!(" · {}", format_est_size(b)))
        .unwrap_or_default();
    fixed_row(ui, 20.0, |ui| {
        ui.label(
            egui::RichText::new("Export total")
                .small()
                .color(theme::TEXT_SECONDARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(format!(
                    "{}{total_size}",
                    format_timecode(enabled_dur, false)
                ))
                .monospace()
                .small()
                .color(theme::TEXT_PRIMARY),
            );
        });
    });

    actions
}
