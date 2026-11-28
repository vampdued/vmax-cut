use egui::{Align2, CornerRadius, FontId, Pos2, Sense, Stroke, Ui, Vec2};

use crate::fonts::phosphor_font;
use crate::icons::Icon;
use crate::layout_primitives::divider_h;
use crate::tokens::*;

use super::buttons::danger_icon_button;

/// Custom VMAX modal window shell replacing raw `egui::Window` title bar chrome.
/// Renders a frameless `BG_PANEL` container (`RADIUS_LG`, `BORDER_STRONG`) with
/// a custom `32 px` header, left-aligned title, and Phosphor `Icon::Close` button.
pub fn modal_window(
    ctx: &egui::Context,
    id_salt: &str,
    title: &str,
    size: Vec2,
    closable: bool,
    open: &mut bool,
    add_contents: impl FnOnce(&mut Ui),
) {
    let mut close_clicked = false;
    egui::Window::new(title)
        .id(egui::Id::new(id_salt))
        .title_bar(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .collapsible(false)
        .resizable(false)
        .fixed_size(size)
        .frame(
            egui::Frame::new()
                .fill(BG_PANEL)
                .corner_radius(CornerRadius::same(RADIUS_LG))
                .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
                .inner_margin(egui::Margin::same(14)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(title)
                        .size(15.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                if closable {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if danger_icon_button(
                            ui,
                            Icon::Close,
                            Vec2::splat(BTN_H_SM),
                            true,
                            "Close",
                            Some("Esc"),
                        )
                        .clicked()
                        {
                            close_clicked = true;
                        }
                    });
                }
            });
            divider_h(ui);
            add_contents(ui);
        });
    if close_clicked {
        *open = false;
    }
}

/// Custom VMAX disclosure header replacing `egui::CollapsingHeader` with a
/// full-width hover row and Phosphor `Icon::CaretRight` / `Icon::CaretDown`.
pub fn disclosure_section(
    ui: &mut Ui,
    id_salt: &str,
    title: &str,
    default_open: bool,
    add_body: impl FnOnce(&mut Ui),
) {
    let id = ui.make_persistent_id(id_salt);
    let mut is_open = ui
        .ctx()
        .data_mut(|d| d.get_temp::<bool>(id).unwrap_or(default_open));
    let w = ui.available_width().max(120.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, BTN_H_MD), Sense::click());

    let key_toggle = resp.has_focus()
        && ui.input(|i| i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::Enter));
    if resp.clicked() || key_toggle {
        is_open = !is_open;
        ui.ctx().data_mut(|d| d.insert_temp(id, is_open));
    }

    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM), BG_CONTROL_HOVER);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_SM),
            Stroke::new(2.0_f32, FOCUS_RING),
            egui::StrokeKind::Inside,
        );
    }
    let caret = if is_open {
        Icon::CaretDown
    } else {
        Icon::CaretRight
    };
    ui.painter().text(
        Pos2::new(rect.left() + 10.0, rect.center().y),
        Align2::CENTER_CENTER,
        caret.glyph(),
        phosphor_font(12.0),
        TEXT_SECONDARY,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 24.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(12.5),
        if resp.hovered() || is_open {
            TEXT_PRIMARY
        } else {
            TEXT_SECONDARY
        },
    );

    if is_open {
        ui.indent(id.with("body"), |ui| {
            ui.add_space(4.0);
            add_body(ui);
        });
    }
}
