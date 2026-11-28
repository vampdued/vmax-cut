//! Responsive, Density-Optimized Segments Panel (aligned to GLOSSARY.md, ADR-0003 & ADR-0004):
//! - Header: `Segments` + count badge with tooltip, distinct `Check all` & `Uncheck all` action buttons
//! - Filter bar: recessed search field (disabled when 0 segments) with Search icon & inline Clear (`×`)
//! - Responsive segment grid: 1 col (flush full width), 2 cols (`>= 520 px`), 3 cols (`>= 800 px`)
//!   with Cut Mode visual parity (`×` prefix + danger cue) and `2 px` keyboard focus rings
//! - Fixed-height, zero-shift, flush-aligned footer: equal-half `In`/`Out` trim + `Pin`,
//!   `Split` / `Merge` / `Toggle check` + `Trash`, and Cut-Mode-aware Segment export summary

use std::collections::HashSet;

use egui::{Align2, Color32, CornerRadius, CursorIcon, Pos2, Rect, Sense, Stroke, Vec2};

use crate::core::models::{CutMode, Segment};
use crate::core::timecode::{format_timecode, parse_timecode};
use crate::engine::export_plan::{estimate_bytes_proportional, format_estimated_size};
use crate::theme::{self, Icon};
use crate::ui::context_menu::{
    SegmentContextAction, open_segment_context_menu, render_segment_context_menu,
};

const SEGMENT_PILL_H: f32 = 32.0;
const SEGMENT_ROW_GAP: f32 = 3.0;
const SEGMENT_ROW_PITCH: f32 = SEGMENT_PILL_H + SEGMENT_ROW_GAP;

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
    UncheckVisible(Vec<String>),
    ImportChapters,
    JumpTo(f64),
    PlaySegment(String),
    ToggleSelectedEnabled,
    DeleteSegment(String),
    UpdateSegment {
        uid: String,
        name: String,
        start_sec: f64,
        end_sec: f64,
    },
    PinStartToPlayhead(String),
    PinEndToPlayhead(String),
    ContextMenu(SegmentContextAction),
}

#[derive(Default)]
pub struct SegmentInlineEditor {
    pub active_uid: Option<String>,
    pub start_text: String,
    pub end_text: String,
    pub renaming_uid: Option<String>,
    pub rename_buf: String,
    rename_just_started: bool,
    last_start_sec: f64,
    last_end_sec: f64,
    start_has_focus: bool,
    end_has_focus: bool,
}

impl SegmentInlineEditor {
    pub fn begin_rename(&mut self, uid: &str, current_name: &str) {
        self.renaming_uid = Some(uid.to_string());
        self.rename_buf = current_name.to_string();
        self.rename_just_started = true;
    }

    pub fn sync_from(&mut self, seg: Option<&Segment>) {
        let next_uid = seg.map(|s| s.uid.as_str());
        if self.active_uid.as_deref() != next_uid {
            self.active_uid = next_uid.map(str::to_string);
            if let Some(s) = seg {
                self.start_text = format_timecode(s.start_sec, true);
                self.end_text = format_timecode(s.end_sec, true);
                self.last_start_sec = s.start_sec;
                self.last_end_sec = s.end_sec;
            } else {
                self.start_text.clear();
                self.end_text.clear();
                self.last_start_sec = 0.0;
                self.last_end_sec = 0.0;
            }
            return;
        }
        if let Some(s) = seg {
            if !self.start_has_focus && (s.start_sec - self.last_start_sec).abs() > 1e-4 {
                self.start_text = format_timecode(s.start_sec, true);
                self.last_start_sec = s.start_sec;
            }
            if !self.end_has_focus && (s.end_sec - self.last_end_sec).abs() > 1e-4 {
                self.end_text = format_timecode(s.end_sec, true);
                self.last_end_sec = s.end_sec;
            }
        }
    }
}

pub struct SidebarView<'a> {
    pub filter_query: &'a mut String,
    pub chapter_count: usize,
    pub source_bytes: Option<u64>,
    pub media_duration: f64,
    pub effective_export_duration: f64,
    pub cut_mode: CutMode,
    pub playhead_sec: f64,
    pub fps: f64,
}

/// Compact human-scannable duration (`0:35`, `12:04`, `1:05:12`) for dense segment rows.
fn format_compact_duration(sec: f64) -> String {
    let total = sec.max(0.0).round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Allocates a bounded single-row horizontal strip with vertical centering (never widens SidePanel).
fn fixed_row<R>(
    ui: &mut egui::Ui,
    height: f32,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let width = (ui.available_width() - 1.0).floor().max(1.0);
    ui.allocate_ui_with_layout(
        Vec2::new(width, height),
        egui::Layout::left_to_right(egui::Align::Center),
        add_contents,
    )
    .inner
}

/// Accessible 24×24 ghost Play button for dense segment pills.
fn row_play_button(ui: &mut egui::Ui, enabled: bool, seg_label: &str) -> egui::Response {
    let size = Vec2::splat(theme::BTN_H_SM);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let fill = if !enabled {
        Color32::TRANSPARENT
    } else if resp.is_pointer_button_down_on() {
        theme::ACCENT
    } else if resp.hovered() {
        theme::BG_CONTROL_HOVER
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(theme::RADIUS_SM), fill);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(theme::RADIUS_SM),
            Stroke::new(2.0_f32, theme::FOCUS_RING),
            egui::StrokeKind::Inside,
        );
    }
    let fg = if !enabled {
        theme::TEXT_DISABLED
    } else if resp.hovered() {
        theme::TEXT_PRIMARY
    } else {
        theme::TEXT_SECONDARY
    };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        Icon::Play.glyph(),
        theme::phosphor_font(13.0),
        fg,
    );
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let a11y_label = format!("Play {seg_label}");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, &a11y_label));
    theme::tooltip(resp, "Play segment", None)
}

/// Render a single compact segment pill with exact width (works identically in 1, 2, or 3 columns).
#[allow(clippy::too_many_arguments)]
fn show_segment_pill(
    ui: &mut egui::Ui,
    pill_w: f32,
    idx: usize,
    seg: &Segment,
    is_sel: bool,
    cut_mode: CutMode,
    editor: &mut SegmentInlineEditor,
    source_bytes: Option<u64>,
    media_duration: f64,
    has_media: bool,
    actions: &mut Vec<SidebarAction>,
) {
    let is_cut = cut_mode == CutMode::Cut;
    let accent_col = if is_cut && seg.enabled {
        theme::CUT_DANGER
    } else {
        theme::parse_hex_color(&seg.color)
    };
    let is_renaming = editor.renaming_uid.as_deref() == Some(seg.uid.as_str());
    let dur = seg.duration();
    let display_name = if seg.name.trim().is_empty() {
        format!("Segment {:02}", idx + 1)
    } else {
        seg.name.clone()
    };

    let row_fill = if is_sel {
        if is_cut && seg.enabled {
            theme::cut_danger_soft()
        } else {
            theme::accent_soft()
        }
    } else if idx % 2 == 1 {
        theme::BG_ROW_ALT
    } else {
        theme::BG_ELEVATED
    };
    let row_stroke = if is_sel {
        Stroke::new(
            1.0_f32,
            if is_cut && seg.enabled {
                theme::CUT_DANGER
            } else {
                theme::ACCENT
            },
        )
    } else {
        Stroke::new(1.0_f32, theme::BORDER_SUBTLE)
    };

    // Exact Rect-partitioned segment pill: 0 magic width subtractions, immune to overflow
    let (pill_rect, _) =
        ui.allocate_exact_size(Vec2::new(pill_w.max(154.0), SEGMENT_PILL_H), Sense::hover());
    ui.painter()
        .rect_filled(pill_rect, CornerRadius::same(theme::RADIUS_SM), row_fill);
    ui.painter().rect_stroke(
        pill_rect,
        CornerRadius::same(theme::RADIUS_SM),
        row_stroke,
        egui::StrokeKind::Inside,
    );

    let inner = Rect::from_min_max(
        Pos2::new(pill_rect.left() + 10.0, pill_rect.top() + 3.0),
        Pos2::new(pill_rect.right() - 4.0, pill_rect.bottom() - 3.0),
    );
    let [cb_rect, body_rect, actions_rect] = theme::split_h(inner, [18.0, -1.0, 50.0], 5.0);

    // 1) Export checkbox (exact disjoint slot)
    let mut cb_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(cb_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let mut enabled = seg.enabled;
    let cb_tip = if is_cut {
        "Mark segment for removal"
    } else {
        "Include segment in export"
    };
    let cb_resp = theme::checkbox(&mut cb_ui, &mut enabled, "", true);
    cb_resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, enabled, cb_tip)
    });
    if theme::tooltip(cb_resp, cb_tip, None).changed() {
        actions.push(SidebarAction::ToggleEnabled(seg.uid.clone()));
    }

    // 2) Middle clickable body: index (+ Cut × cue) | truncated name | right-aligned duration
    let mut body_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(body_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    body_ui.set_clip_rect(ui.clip_rect().intersect(body_rect));
    if is_renaming {
        let te = theme::text_input(
            &mut body_ui,
            &mut editor.rename_buf,
            theme::TextInputOpts::new((body_rect.width() - 2.0).max(60.0)).height(theme::BTN_H_SM),
        );
        if editor.rename_just_started {
            te.request_focus();
            editor.rename_just_started = false;
        }
        if body_ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            editor.renaming_uid = None;
        } else if te.lost_focus() || body_ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            let new_name = editor.rename_buf.trim().to_string();
            actions.push(SidebarAction::UpdateSegment {
                uid: seg.uid.clone(),
                name: new_name,
                start_sec: seg.start_sec,
                end_sec: seg.end_sec,
            });
            editor.renaming_uid = None;
        }
    } else {
        let [idx_rect, name_rect, dur_rect] = theme::split_h(body_rect, [24.0, -1.0, 40.0], 4.0);
        let idx_col = if is_cut && seg.enabled {
            theme::CUT_DANGER
        } else if is_sel {
            theme::TEXT_MUTED_ON_ACCENT
        } else {
            theme::TEXT_DISABLED
        };
        let idx_txt = if is_cut && seg.enabled {
            format!("×{:02}", idx + 1)
        } else {
            format!("{:02}", idx + 1)
        };
        let mut idx_ui = body_ui.new_child(
            egui::UiBuilder::new()
                .max_rect(idx_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        idx_ui.add(
            egui::Label::new(
                egui::RichText::new(idx_txt)
                    .monospace()
                    .size(10.5)
                    .color(idx_col),
            )
            .selectable(false),
        );

        let mut name_ui = body_ui.new_child(
            egui::UiBuilder::new()
                .max_rect(name_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        name_ui.set_clip_rect(body_ui.clip_rect().intersect(name_rect));
        name_ui.add(
            egui::Label::new(egui::RichText::new(&display_name).size(12.0).color(
                if seg.enabled || is_sel {
                    theme::TEXT_PRIMARY
                } else {
                    theme::TEXT_DISABLED
                },
            ))
            .truncate()
            .selectable(false),
        );

        let mut dur_ui = body_ui.new_child(
            egui::UiBuilder::new()
                .max_rect(dur_rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        dur_ui.add(
            egui::Label::new(
                egui::RichText::new(format_compact_duration(dur))
                    .monospace()
                    .size(10.5)
                    .color(if is_sel {
                        theme::TEXT_PRIMARY
                    } else {
                        theme::TEXT_SECONDARY
                    }),
            )
            .selectable(false),
        );
    }

    let mut body_focused = false;
    if !is_renaming {
        let raw_body_resp = ui.interact(
            body_rect,
            ui.id().with(("seg_body", &seg.uid)),
            Sense::click(),
        );
        let body_resp = if raw_body_resp.hovered() {
            let size_tip = estimate_bytes_proportional(source_bytes, media_duration, dur)
                .map(|b| format!(" · {}", format_estimated_size(b)))
                .unwrap_or_default();
            let tip = format!(
                "{display_name}\n{} → {} ({}{size_tip})\nClick to jump · Double-click to rename",
                format_timecode(seg.start_sec, true),
                format_timecode(seg.end_sec, true),
                format_timecode(dur, false),
            );
            theme::tooltip(raw_body_resp, &tip, None)
        } else {
            raw_body_resp
        };
        body_resp.widget_info(|| {
            let state_word = if !seg.enabled {
                "unchecked"
            } else if is_cut {
                "marked to cut"
            } else {
                "included in export"
            };
            let a11y_txt = format!(
                "{display_name}, {}, {state_word}",
                format_compact_duration(dur)
            );
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &a11y_txt)
        });
        body_focused = body_resp.has_focus();
        if body_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let kb_activate = body_focused
            && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space));
        if body_resp.double_clicked() {
            editor.renaming_uid = Some(seg.uid.clone());
            editor.rename_buf = seg.name.clone();
            editor.rename_just_started = true;
        } else if body_resp.clicked() || kb_activate {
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
        if body_resp.secondary_clicked() {
            let anchor = body_resp
                .interact_pointer_pos()
                .unwrap_or_else(|| Pos2::new(pill_rect.right() - 8.0, pill_rect.center().y));
            if !is_sel {
                actions.push(SidebarAction::SelectSegment {
                    uid: seg.uid.clone(),
                    additive: false,
                    range: false,
                });
            }
            open_segment_context_menu(
                ui.ctx(),
                egui::Id::new("vmax_sidebar_ctx_menu"),
                &seg.uid,
                anchor,
            );
        }
    }

    // 3) Symmetrical 24×24 Play & Remove ghost buttons (exact disjoint slot)
    let mut act_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(actions_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    act_ui.spacing_mut().item_spacing.x = 2.0;
    if theme::danger_icon_button(
        &mut act_ui,
        Icon::Close,
        Vec2::splat(theme::BTN_H_SM),
        true,
        "Remove segment",
    )
    .clicked()
    {
        actions.push(SidebarAction::DeleteSegment(seg.uid.clone()));
    }
    if row_play_button(&mut act_ui, has_media, &display_name).clicked() {
        actions.push(SidebarAction::PlaySegment(seg.uid.clone()));
    }

    if body_focused {
        ui.painter().rect_stroke(
            pill_rect,
            CornerRadius::same(theme::RADIUS_SM),
            Stroke::new(2.0_f32, theme::FOCUS_RING),
            egui::StrokeKind::Inside,
        );
    }

    // Crisp 3 px left color bar matching the timeline segment color (or danger red in Cut Mode)
    let stripe_rect = Rect::from_min_max(
        Pos2::new(pill_rect.left() + 1.0, pill_rect.top() + 3.0),
        Pos2::new(pill_rect.left() + 4.0, pill_rect.bottom() - 3.0),
    );
    ui.painter().rect_filled(
        stripe_rect,
        CornerRadius::same(1),
        if seg.enabled {
            accent_col
        } else {
            Color32::from_rgba_unmultiplied(accent_col.r(), accent_col.g(), accent_col.b(), 70)
        },
    );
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
    let is_cut = view.cut_mode == CutMode::Cut;

    // Explicit vertical rhythm so the fixed-height footer never shifts or clips.
    ui.spacing_mut().item_spacing.y = 0.0;

    let single_selected = if selected_uids.len() == 1 {
        selected_uids
            .iter()
            .next()
            .and_then(|uid| segments.iter().find(|s| &s.uid == uid))
    } else {
        None
    };
    editor.sync_from(single_selected);

    // -----------------------------------------------------------------------
    // 1. HEADER: Segments + Count Badge | Parallel Check all / Uncheck all buttons
    // -----------------------------------------------------------------------
    fixed_row(ui, 26.0, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(
            egui::RichText::new("Segments")
                .size(13.5)
                .strong()
                .color(theme::TEXT_PRIMARY),
        );

        let badge_txt = format!("{checked_count}/{total_count}");
        let badge_fill = if checked_count > 0 {
            if is_cut {
                theme::cut_danger_soft()
            } else {
                theme::accent_soft()
            }
        } else {
            theme::BG_CONTROL
        };
        let badge_stroke = if checked_count > 0 {
            if is_cut {
                theme::CUT_DANGER
            } else {
                theme::ACCENT
            }
        } else {
            theme::BORDER_SUBTLE
        };
        let seg_noun = if total_count == 1 {
            "segment"
        } else {
            "segments"
        };
        let badge_tip = if is_cut {
            format!("{checked_count} of {total_count} {seg_noun} marked to cut")
        } else {
            format!("{checked_count} of {total_count} {seg_noun} checked for export")
        };
        let (badge_rect, badge_resp) =
            ui.allocate_exact_size(Vec2::new(38.0, theme::BTN_H_SM), Sense::hover());
        ui.painter()
            .rect_filled(badge_rect, CornerRadius::same(theme::RADIUS_SM), badge_fill);
        ui.painter().rect_stroke(
            badge_rect,
            CornerRadius::same(theme::RADIUS_SM),
            Stroke::new(1.0_f32, badge_stroke),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            badge_rect.center(),
            Align2::CENTER_CENTER,
            badge_txt,
            egui::FontId::monospace(10.5),
            if checked_count > 0 {
                theme::TEXT_PRIMARY
            } else {
                theme::TEXT_SECONDARY
            },
        );
        theme::tooltip(badge_resp, &badge_tip, None);

        // Distinct, parallel-verb action buttons (no double-dimming, no toggle illusion)
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let can_uncheck = has_media && checked_count > 0;
            let uncheck_resp =
                theme::tonal_button_fixed(ui, "Uncheck all", 78.0, theme::BTN_H_SM, can_uncheck);
            if theme::tooltip(uncheck_resp, "Uncheck all segments", None).clicked() {
                actions.push(SidebarAction::DisableAll);
            }
            let can_check_all = has_media && total_count > 0 && checked_count < total_count;
            let check_resp =
                theme::tonal_button_fixed(ui, "Check all", 78.0, theme::BTN_H_SM, can_check_all);
            if theme::tooltip(check_resp, "Check all segments", None).clicked() {
                actions.push(SidebarAction::EnableAll);
            }
        });
    });

    ui.add_space(6.0);

    // -----------------------------------------------------------------------
    // 2. SLIM RECESSED SEARCH BAR (disabled when 0 segments)
    // -----------------------------------------------------------------------
    let q_lower = view.filter_query.trim().to_ascii_lowercase();
    let visible_indices: Vec<usize> = segments
        .iter()
        .enumerate()
        .filter(|(_, seg)| q_lower.is_empty() || seg.name.to_ascii_lowercase().contains(&q_lower))
        .map(|(i, _)| i)
        .collect();

    let search_enabled = has_media && !segments.is_empty();
    ui.add_enabled_ui(search_enabled, |ui| {
        fixed_row(ui, 26.0, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let has_query = !view.filter_query.is_empty();
            let all_visible_checked =
                !visible_indices.is_empty() && visible_indices.iter().all(|&i| segments[i].enabled);
            let toggle_lbl = if all_visible_checked {
                "Uncheck shown"
            } else {
                "Check shown"
            };
            let toggle_btn_w = if all_visible_checked { 96.0 } else { 86.0 };
            let count_txt = if q_lower.is_empty() {
                String::new()
            } else {
                format!("{} of {}", visible_indices.len(), segments.len())
            };
            let count_w = if q_lower.is_empty() { 0.0 } else { 48.0 };
            let row_w = ui.available_width();
            let check_btn_w = if q_lower.is_empty() {
                0.0
            } else {
                toggle_btn_w + 6.0
            };
            let clear_btn_w = if has_query {
                theme::BTN_H_SM + 6.0
            } else {
                0.0
            };
            let input_w = (row_w - count_w - check_btn_w - clear_btn_w - 4.0)
                .floor()
                .max(84.0);
            theme::text_input(
                ui,
                view.filter_query,
                theme::TextInputOpts::new(input_w)
                    .height(theme::BTN_H_SM)
                    .leading_icon(Icon::Search)
                    .hint("Filter segments..."),
            );
            if has_query
                && theme::danger_icon_button(
                    ui,
                    Icon::Close,
                    Vec2::splat(theme::BTN_H_SM),
                    true,
                    "Clear filter",
                )
                .clicked()
            {
                view.filter_query.clear();
            }

            if !q_lower.is_empty() {
                ui.add_sized(
                    Vec2::new(42.0, theme::BTN_H_SM),
                    egui::Label::new(
                        egui::RichText::new(&count_txt)
                            .monospace()
                            .size(10.5)
                            .color(theme::TEXT_SECONDARY),
                    ),
                );
                let btn_enabled = !visible_indices.is_empty();
                if theme::tonal_button_fixed(
                    ui,
                    toggle_lbl,
                    toggle_btn_w,
                    theme::BTN_H_SM,
                    btn_enabled,
                )
                .clicked()
                {
                    let uids = visible_indices
                        .iter()
                        .map(|&i| segments[i].uid.clone())
                        .collect();
                    if all_visible_checked {
                        actions.push(SidebarAction::UncheckVisible(uids));
                    } else {
                        actions.push(SidebarAction::CheckVisible(uids));
                    }
                }
            }
        });
    });

    ui.add_space(6.0);
    theme::divider_h(ui);
    ui.add_space(5.0);

    // -----------------------------------------------------------------------
    // 3. EXACT VERTICAL RECT PARTITION: [list_rect (flex) | footer_rect (fixed)]
    // -----------------------------------------------------------------------
    let two_row_trim = ui.available_width() < 332.0;
    let clip_ctx_h = if single_selected.is_some() {
        20.0_f32
    } else {
        0.0_f32
    };
    let footer_h = if two_row_trim {
        104.0_f32 + clip_ctx_h
    } else {
        72.0_f32 + clip_ctx_h
    };
    let body_size = Vec2::new(
        ui.available_width().max(200.0),
        ui.available_height().max(footer_h + 80.0),
    );
    let (body_rect, _) = ui.allocate_exact_size(body_size, Sense::hover());
    let [list_rect, footer_rect] = theme::split_v(body_rect, [-1.0, footer_h], 0.0);
    let list_h = list_rect.height().max(80.0);

    let mut list_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(list_rect)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    list_ui.set_clip_rect(ui.clip_rect().intersect(list_rect));
    list_ui.spacing_mut().item_spacing.y = 0.0;
    {
        let ui = &mut list_ui;

        if !has_media || segments.is_empty() || (visible_indices.is_empty() && !q_lower.is_empty())
        {
            egui::ScrollArea::vertical()
                .max_height(list_h)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(22.0);
                    if !has_media {
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new("No video open")
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new("Open a video to mark segments.")
                                    .small()
                                    .color(theme::TEXT_SECONDARY),
                            );
                        });
                    } else if segments.is_empty() {
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new("No segments yet")
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new("Press I for In, O for Out.")
                                    .small()
                                    .color(theme::TEXT_SECONDARY),
                            );
                            if view.chapter_count > 0 {
                                ui.add_space(10.0);
                                let ch_word = if view.chapter_count == 1 {
                                    "chapter"
                                } else {
                                    "chapters"
                                };
                                let imp_r = theme::tonal_button(
                                    ui,
                                    &format!("Import {} {ch_word}", view.chapter_count),
                                    theme::BTN_H_MD,
                                );
                                if theme::tooltip(
                                    imp_r,
                                    "Import embedded chapters as segments",
                                    None,
                                )
                                .clicked()
                                {
                                    actions.push(SidebarAction::ImportChapters);
                                }
                            }
                        });
                    } else {
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new("No matching segments")
                                    .small()
                                    .color(theme::TEXT_SECONDARY),
                            );
                            ui.add_space(6.0);
                            if theme::tonal_button(ui, "Clear filter", theme::BTN_H_SM).clicked() {
                                view.filter_query.clear();
                            }
                        });
                    }
                });
        } else {
            // Virtualized responsive segment grid: compute column count outside show_rows,
            // and compute pill width INSIDE show_rows so cards stay flush when no scrollbar is shown.
            let outer_w = (ui.available_width() - 2.0).floor().max(200.0);
            let max_cols: usize = if outer_w >= 500.0 { 2 } else { 1 };
            let cols = max_cols.min(visible_indices.len().max(1));
            let col_gap = 6.0_f32;
            let total_rows = visible_indices.len().div_ceil(cols);
            let row_h = SEGMENT_ROW_PITCH;

            egui::ScrollArea::vertical()
                .max_height(list_h)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                .auto_shrink([false, false])
                .show_rows(ui, row_h, total_rows, |ui, row_range| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let inner_grid_w = (ui.available_width() - 2.0).floor().max(200.0);
                    let pill_w = ((inner_grid_w - col_gap * (cols.saturating_sub(1) as f32))
                        / cols as f32)
                        .floor();
                    for row in row_range {
                        let start = row * cols;
                        let end = (start + cols).min(visible_indices.len());
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = col_gap;
                            for &idx in &visible_indices[start..end] {
                                let seg = &segments[idx];
                                let is_sel = selected_uids.contains(&seg.uid);
                                show_segment_pill(
                                    ui,
                                    pill_w,
                                    idx,
                                    seg,
                                    is_sel,
                                    view.cut_mode,
                                    editor,
                                    view.source_bytes,
                                    view.media_duration,
                                    has_media,
                                    &mut actions,
                                );
                            }
                        });
                        ui.add_space(SEGMENT_ROW_GAP);
                    }
                });
        }
    }

    // -----------------------------------------------------------------------
    // 4. FIXED-HEIGHT, FLUSH-ALIGNED FOOTER (exact locked footer_rect)
    // -----------------------------------------------------------------------
    let mut footer_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(footer_rect)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    let footer_clip = ui.clip_rect().intersect(footer_rect);
    footer_ui.set_clip_rect(footer_clip);
    footer_ui
        .painter()
        .rect_filled(footer_rect, 0.0, theme::BG_PANEL);
    footer_ui.spacing_mut().item_spacing.y = 0.0;
    let ui = &mut footer_ui;
    ui.add_space(4.0);
    theme::divider_h(ui);
    ui.add_space(6.0);

    // Row 1: Smart zero-shift slot — 1 selected: active In/Out trim; 2+ selected: Include/Exclude; 0 selected: quiet hint
    let sel_count = selected_uids.len();
    let mut s_lost_enter = false;
    let mut e_lost_enter = false;
    let mut s_focused = false;
    let mut e_focused = false;
    let trim_invalid = single_selected.is_some()
        && match (
            parse_timecode(&editor.start_text),
            parse_timecode(&editor.end_text),
        ) {
            (Ok(s), Ok(e)) => e <= s + 0.01,
            _ => true,
        };
    if let Some(active_seg) = single_selected {
        let seg_hidden_by_filter = !q_lower.is_empty()
            && !visible_indices
                .iter()
                .any(|&i| segments[i].uid == active_seg.uid);
        let dot_col = if view.cut_mode == CutMode::Cut && active_seg.enabled {
            theme::CUT_DANGER
        } else {
            theme::parse_hex_color(&active_seg.color)
        };
        let active_name = if active_seg.name.trim().is_empty() {
            "Untitled segment"
        } else {
            active_seg.name.as_str()
        };
        fixed_row(ui, 16.0, |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let (dot_r, _) = ui.allocate_exact_size(Vec2::new(7.0, 16.0), Sense::hover());
            ui.painter().circle_filled(dot_r.center(), 3.0, dot_col);
            ui.label(
                egui::RichText::new("Editing")
                    .size(10.5)
                    .color(theme::TEXT_DISABLED),
            );
            ui.add(
                egui::Label::new(
                    egui::RichText::new(active_name)
                        .size(11.0)
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                )
                .truncate(),
            );
            if seg_hidden_by_filter {
                ui.label(
                    egui::RichText::new("· hidden by filter")
                        .size(10.5)
                        .color(theme::WARNING_AMBER),
                );
            }
        });
        ui.add_space(4.0);
        ui.add_enabled_ui(true, |ui| {
            let row_h = theme::BTN_H_MD;
            if two_row_trim {
                let label_w = 22.0_f32;
                let input_w = (ui.available_width() - label_w - row_h - 14.0)
                    .floor()
                    .clamp(94.0, 148.0);
                fixed_row(ui, row_h, |ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.add_sized(
                        Vec2::new(label_w, row_h),
                        egui::Label::new(
                            egui::RichText::new("In")
                                .size(11.0)
                                .color(theme::TEXT_SECONDARY),
                        ),
                    );
                    let s_resp = theme::text_input(
                        ui,
                        &mut editor.start_text,
                        theme::TextInputOpts::new(input_w)
                            .height(row_h)
                            .monospace()
                            .invalid(trim_invalid)
                            .enabled(single_selected.is_some())
                            .hint("--:--:--.---"),
                    );
                    s_focused = s_resp.has_focus();
                    if s_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        s_lost_enter = true;
                    }
                    if theme::toggle_icon_button(
                        ui,
                        Icon::Pin,
                        Vec2::splat(row_h),
                        false,
                        single_selected.is_some(),
                        "Set In to playhead",
                    )
                    .clicked()
                        && let Some(seg) = single_selected
                    {
                        actions.push(SidebarAction::PinStartToPlayhead(seg.uid.clone()));
                    }
                });
                ui.add_space(6.0);
                fixed_row(ui, row_h, |ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.add_sized(
                        Vec2::new(label_w, row_h),
                        egui::Label::new(
                            egui::RichText::new("Out")
                                .size(11.0)
                                .color(theme::TEXT_SECONDARY),
                        ),
                    );
                    let e_resp = theme::text_input(
                        ui,
                        &mut editor.end_text,
                        theme::TextInputOpts::new(input_w)
                            .height(row_h)
                            .monospace()
                            .invalid(trim_invalid)
                            .enabled(single_selected.is_some())
                            .hint("--:--:--.---"),
                    );
                    e_focused = e_resp.has_focus();
                    if e_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        e_lost_enter = true;
                    }
                    if theme::toggle_icon_button(
                        ui,
                        Icon::Pin,
                        Vec2::splat(row_h),
                        false,
                        single_selected.is_some(),
                        "Set Out to playhead",
                    )
                    .clicked()
                        && let Some(seg) = single_selected
                    {
                        actions.push(SidebarAction::PinEndToPlayhead(seg.uid.clone()));
                    }
                });
            } else {
                let in_label_w = 16.0_f32;
                let out_label_w = 24.0_f32;
                let mid_gap = 6.0_f32;
                let avail_w = (ui.available_width() - 8.0).floor().max(316.0);
                // 7 items in row (In, input, Pin, mid_gap, Out, input, Pin) = 6 spacing gaps
                let fixed_overhead = in_label_w + out_label_w + row_h * 2.0 + 4.0 * 6.0 + mid_gap;
                let input_w = ((avail_w - fixed_overhead) * 0.5)
                    .floor()
                    .clamp(96.0, 132.0);
                fixed_row(ui, row_h, |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.spacing_mut().interact_size.y = row_h;

                    // Atomic In group
                    ui.add_sized(
                        Vec2::new(in_label_w, row_h),
                        egui::Label::new(
                            egui::RichText::new("In")
                                .size(11.0)
                                .color(theme::TEXT_SECONDARY),
                        ),
                    );
                    let s_resp = theme::text_input(
                        ui,
                        &mut editor.start_text,
                        theme::TextInputOpts::new(input_w)
                            .height(row_h)
                            .monospace()
                            .invalid(trim_invalid)
                            .enabled(single_selected.is_some())
                            .hint("--:--:--.---"),
                    );
                    s_focused = s_resp.has_focus();
                    if s_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        s_lost_enter = true;
                    }
                    if theme::toggle_icon_button(
                        ui,
                        Icon::Pin,
                        Vec2::splat(row_h),
                        false,
                        single_selected.is_some(),
                        "Set In to playhead",
                    )
                    .clicked()
                        && let Some(seg) = single_selected
                    {
                        actions.push(SidebarAction::PinStartToPlayhead(seg.uid.clone()));
                    }

                    ui.add_space(mid_gap);

                    // Atomic Out group
                    ui.add_sized(
                        Vec2::new(out_label_w, row_h),
                        egui::Label::new(
                            egui::RichText::new("Out")
                                .size(11.0)
                                .color(theme::TEXT_SECONDARY),
                        ),
                    );
                    let e_resp = theme::text_input(
                        ui,
                        &mut editor.end_text,
                        theme::TextInputOpts::new(input_w)
                            .height(row_h)
                            .monospace()
                            .invalid(trim_invalid)
                            .enabled(single_selected.is_some())
                            .hint("--:--:--.---"),
                    );
                    e_focused = e_resp.has_focus();
                    if e_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        e_lost_enter = true;
                    }
                    if theme::toggle_icon_button(
                        ui,
                        Icon::Pin,
                        Vec2::splat(row_h),
                        false,
                        single_selected.is_some(),
                        "Set Out to playhead",
                    )
                    .clicked()
                        && let Some(seg) = single_selected
                    {
                        actions.push(SidebarAction::PinEndToPlayhead(seg.uid.clone()));
                    }
                });
            }
        });
    } else if sel_count >= 2 {
        let all_selected_enabled = segments
            .iter()
            .filter(|s| selected_uids.contains(&s.uid))
            .all(|s| s.enabled);
        let toggle_lbl = if all_selected_enabled {
            "Uncheck"
        } else {
            "Check"
        };
        fixed_row(ui, theme::BTN_H_MD, |ui| {
            ui.label(
                egui::RichText::new(format!("{sel_count} selected"))
                    .size(12.0)
                    .strong()
                    .color(theme::TEXT_PRIMARY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let toggle_icon = if all_selected_enabled {
                    Icon::Close
                } else {
                    Icon::Check
                };
                let inc_r = theme::icon_label_button_h(
                    ui,
                    toggle_icon,
                    toggle_lbl,
                    theme::BTN_H_MD,
                    false,
                    false,
                    true,
                );
                if theme::tooltip(inc_r, "Check or uncheck selected segments", Some("X")).clicked()
                {
                    actions.push(SidebarAction::ToggleSelectedEnabled);
                }
            });
        });
    } else {
        fixed_row(ui, theme::BTN_H_MD, |ui| {
            ui.label(
                egui::RichText::new("Select a segment to trim In/Out")
                    .size(11.5)
                    .color(theme::TEXT_SECONDARY),
            );
        });
    }
    editor.start_has_focus = s_focused;
    editor.end_has_focus = e_focused;
    if (s_lost_enter || e_lost_enter)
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

    // Row 3: Cut-Mode-aware Segment Summary Strip (GLOSSARY.md compliant)
    ui.add_space(6.0);
    let summary_dur = view.effective_export_duration;
    let total_size =
        estimate_bytes_proportional(view.source_bytes, view.media_duration, summary_dur)
            .map(|b| format!(" · {}", format_estimated_size(b)))
            .unwrap_or_default();
    let summary_lbl = if is_cut {
        match checked_count {
            0 => "No segments marked to cut".to_string(),
            1 => "1 segment to cut".to_string(),
            n => format!("{n} segments to cut"),
        }
    } else {
        match checked_count {
            0 => "No segments checked".to_string(),
            1 => "1 segment to export".to_string(),
            n => format!("{n} segments to export"),
        }
    };

    fixed_row(ui, 18.0, |ui| {
        ui.label(egui::RichText::new(summary_lbl).size(11.5).color(
            if is_cut && checked_count > 0 {
                theme::CUT_DANGER
            } else {
                theme::TEXT_SECONDARY
            },
        ));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                egui::RichText::new(format!(
                    "{}{total_size}",
                    format_timecode(summary_dur, false)
                ))
                .monospace()
                .size(11.5)
                .strong()
                .color(theme::TEXT_PRIMARY),
            );
        });
    });

    for ctx_act in render_segment_context_menu(
        ui.ctx(),
        egui::Id::new("vmax_sidebar_ctx_menu"),
        segments,
        selected_uids,
        view.cut_mode,
        view.playhead_sec,
        view.fps,
        has_media,
    ) {
        actions.push(SidebarAction::ContextMenu(ctx_act));
    }

    actions
}
