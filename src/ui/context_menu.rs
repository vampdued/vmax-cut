//! Shared Variant B grouped right-click context menu for segment items
//! across both the Segments Panel (`sidebar.rs`) and Detail Timeline (`timeline/detail.rs`).

use std::collections::HashSet;

use egui::Pos2;

use crate::core::models::{CutMode, Segment};
use crate::theme;

/// Six VMAX-harmonized accent swatches shown inline inside the context menu.
pub const CONTEXT_MENU_PALETTE: [&str; 6] = [
    "#2F5BFF", "#00B4D8", "#22C55E", "#F59E0B", "#A855F7", "#EC4899",
];

#[derive(Debug, Clone)]
struct ContextMenuState {
    anchor: Pos2,
    target_uid: String,
}

/// Typed action emitted from either Sidebar or Timeline right-click context menu.
#[derive(Debug, Clone)]
pub enum SegmentContextAction {
    PlaySegment(String),
    JumpTo(f64),
    RenameSegment(String),
    PinStartToPlayhead(String),
    PinEndToPlayhead(String),
    SplitAtPlayhead,
    DuplicateSegment(String),
    ToggleEnabled(String),
    EnableOnlySegment(String),
    RecolorSelected(String),
    DeleteSegment(String),
    MergeSelected,
    ToggleSelectedEnabled,
    DeleteSelected,
}

/// Open the floating context menu at `anchor` targeting `target_uid`.
pub fn open_segment_context_menu(
    ctx: &egui::Context,
    popup_id: egui::Id,
    target_uid: &str,
    anchor: Pos2,
) {
    ctx.data_mut(|d| {
        d.insert_temp(
            popup_id,
            ContextMenuState {
                anchor,
                target_uid: target_uid.to_string(),
            },
        );
        d.insert_temp(popup_id.with("just_opened"), true);
    });
    ctx.memory_mut(|m| m.open_popup(popup_id));
}

fn format_compact_dur(sec: f64) -> String {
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

/// Render the shared Variant B NLE Grouped context menu when `popup_id` is open.
#[allow(clippy::too_many_arguments)]
pub fn render_segment_context_menu(
    ctx: &egui::Context,
    popup_id: egui::Id,
    segments: &[Segment],
    selected_uids: &HashSet<String>,
    cut_mode: CutMode,
    playhead_sec: f64,
    fps: f64,
    has_media: bool,
) -> Vec<SegmentContextAction> {
    let mut actions = Vec::new();
    if !ctx.memory(|m| m.is_popup_open(popup_id)) {
        return actions;
    }

    let Some(state) = ctx.data(|d| d.get_temp::<ContextMenuState>(popup_id)) else {
        ctx.memory_mut(|m| m.close_popup());
        return actions;
    };

    let Some((idx, seg)) = segments
        .iter()
        .enumerate()
        .find(|(_, s)| s.uid == state.target_uid)
    else {
        ctx.memory_mut(|m| m.close_popup());
        return actions;
    };

    let is_multi = selected_uids.len() >= 2 && selected_uids.contains(&state.target_uid);
    let total_count = segments.len();

    theme::show_context_menu_popup(ctx, popup_id, 240.0, state.anchor, |ui| {
        if is_multi {
            let n = selected_uids.len();
            theme::menu_header(ui, &format!("{n} segments selected"));

            if theme::menu_item(ui, &format!("Join {n} segments"), "M", true) {
                actions.push(SegmentContextAction::MergeSelected);
            }
            let all_enabled = segments
                .iter()
                .filter(|s| selected_uids.contains(&s.uid))
                .all(|s| s.enabled);
            let toggle_lbl = match (cut_mode, all_enabled) {
                (CutMode::Cut, true) => format!("Keep {n} intact"),
                (CutMode::Cut, false) => format!("Mark {n} to cut"),
                (CutMode::Keep, true) => format!("Uncheck {n} segments"),
                (CutMode::Keep, false) => format!("Check {n} segments"),
            };
            if theme::menu_item(ui, &toggle_lbl, "X", true) {
                actions.push(SegmentContextAction::ToggleSelectedEnabled);
            }
            if let Some(hex) =
                theme::menu_color_swatches(ui, "Color all", None, &CONTEXT_MENU_PALETTE)
            {
                actions.push(SegmentContextAction::RecolorSelected(hex));
            }
            theme::divider_h(ui);
            if theme::menu_item_danger(ui, &format!("Delete {n} segments"), "Del", true) {
                actions.push(SegmentContextAction::DeleteSelected);
            }
        } else {
            let seg_name = if seg.name.trim().is_empty() {
                format!("Segment {:02}", idx + 1)
            } else {
                seg.name.clone()
            };
            let header = format!(
                "{} · {}",
                theme::truncate_middle(&seg_name, 20),
                format_compact_dur(seg.duration())
            );
            theme::menu_header(ui, &header);

            if theme::menu_item(ui, "Play segment", "Enter", has_media) {
                actions.push(SegmentContextAction::PlaySegment(seg.uid.clone()));
            }
            if theme::menu_item(ui, "Jump to start", "", has_media) {
                actions.push(SegmentContextAction::JumpTo(seg.start_sec));
            }
            let frame_step = if fps.is_finite() && fps > 1.0 {
                1.0 / fps
            } else {
                1.0 / 30.0
            };
            let end_frame_t = if seg.auto_detected {
                (seg.end_sec - frame_step).max(seg.start_sec)
            } else {
                seg.end_sec
            };
            if theme::menu_item(ui, "Jump to end", "", has_media) {
                actions.push(SegmentContextAction::JumpTo(end_frame_t));
            }

            theme::divider_h(ui);

            if theme::menu_item(ui, "Rename...", "F2", true) {
                actions.push(SegmentContextAction::RenameSegment(seg.uid.clone()));
            }
            if theme::menu_item(ui, "Pin In to playhead", "Shift+I", has_media) {
                actions.push(SegmentContextAction::PinStartToPlayhead(seg.uid.clone()));
            }
            if theme::menu_item(ui, "Pin Out to playhead", "Shift+O", has_media) {
                actions.push(SegmentContextAction::PinEndToPlayhead(seg.uid.clone()));
            }
            let can_split = has_media
                && playhead_sec > seg.start_sec + 0.02
                && playhead_sec < seg.end_sec - 0.02;
            if theme::menu_item(ui, "Split at playhead", "S", can_split) {
                actions.push(SegmentContextAction::SplitAtPlayhead);
            }
            if theme::menu_item(ui, "Duplicate segment", "", true) {
                actions.push(SegmentContextAction::DuplicateSegment(seg.uid.clone()));
            }

            theme::divider_h(ui);

            let check_lbl = match (cut_mode, seg.enabled) {
                (CutMode::Cut, true) => "Keep intact",
                (CutMode::Cut, false) => "Mark to cut",
                (CutMode::Keep, true) => "Uncheck segment",
                (CutMode::Keep, false) => "Check segment",
            };
            if theme::menu_item(ui, check_lbl, "X", true) {
                actions.push(SegmentContextAction::ToggleEnabled(seg.uid.clone()));
            }
            let only_lbl = if cut_mode == CutMode::Cut {
                "Cut only this"
            } else {
                "Check only this"
            };
            if theme::menu_item(ui, only_lbl, "", total_count > 1) {
                actions.push(SegmentContextAction::EnableOnlySegment(seg.uid.clone()));
            }
            if let Some(hex) = theme::menu_color_swatches(
                ui,
                "Color",
                Some(seg.color.as_str()),
                &CONTEXT_MENU_PALETTE,
            ) {
                actions.push(SegmentContextAction::RecolorSelected(hex));
            }

            theme::divider_h(ui);

            if theme::menu_item_danger(ui, "Delete segment", "Del", true) {
                actions.push(SegmentContextAction::DeleteSegment(seg.uid.clone()));
            }
        }
    });

    actions
}
