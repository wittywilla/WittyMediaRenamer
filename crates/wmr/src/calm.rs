//! How a page speaks: one large heading, room around it, and buttons that are filled, not outlined.

use eframe::egui::{self, Color32, CursorIcon, Margin, Response, RichText, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use wmr_ui::theme::{Icon, bold, colors, icon};

/// Whether there is little height, as in a small window.
pub fn short(ui: &Ui) -> bool {
    ui.ctx().content_rect().height() < 620.0
}

/// A column in the middle with room at its sides, that scrolls when it has to.
pub fn page(ui: &mut Ui, salt: &str, add: impl FnOnce(&mut Ui)) {
    let all = ui.available_width();
    let w = (all - if all < 700.0 { 32.0 } else { 64.0 }).min(860.0);
    ScrollArea::vertical().id_salt(salt).auto_shrink([false, false]).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(((all - w) / 2.0).max(0.0).floor());
            ui.vertical(|ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing = vec2(10.0, 0.0);
                ui.add_space(if short(ui) { 16.0 } else { 36.0 });
                add(ui);
                ui.add_space(24.0);
            });
        });
    });
}

pub fn heading(ui: &mut Ui, title: &str, about: &str) {
    let k = colors(ui);
    ui.add(egui::Label::new(RichText::new(title).font(bold(if short(ui) { 24.0 } else { 30.0 })).color(k.text)).wrap());
    if !about.is_empty() {
        ui.add_space(6.0);
        ui.add(egui::Label::new(RichText::new(about).size(15.0).color(k.dim)).wrap());
    }
    ui.add_space(if short(ui) { 12.0 } else { 20.0 });
}

/// The one thing to press on a page.
pub fn big(ui: &mut Ui, text: &str) -> Response {
    let k = colors(ui);
    let b = egui::Button::new(RichText::new(text).font(bold(15.0)).color(Color32::WHITE)).fill(k.accent).stroke(Stroke::NONE).corner_radius(8);
    let w = ui.painter().layout_no_wrap(text.to_owned(), bold(15.0), k.text).size().x;
    // Sized from without, so that the words stand in the middle in every kind of row.
    ui.add_sized(vec2((w + 40.0).max(170.0), 42.0), b).on_hover_cursor(CursorIcon::PointingHand)
}

/// What else can be pressed beside it.
pub fn quiet_big(ui: &mut Ui, text: &str) -> Response {
    let k = colors(ui);
    ui.scope(|ui| {
        ui.spacing_mut().button_padding.x = 16.0;
        ui.add(egui::Button::new(RichText::new(text).size(15.0).color(k.text)).fill(k.raised).stroke(Stroke::NONE).corner_radius(8).min_size(vec2(0.0, 42.0)))
    })
    .inner
}

/// Any other button: filled, with no line around it.
pub fn quiet(ui: &mut Ui, on: bool, text: &str) -> Response {
    let k = colors(ui);
    let fill = if ui.visuals().dark_mode { k.line } else { k.raised };
    ui.add_enabled(on, egui::Button::new(text).fill(fill).stroke(Stroke::NONE).corner_radius(6).min_size(vec2(0.0, 28.0)))
}

/// A sheet that rows lie on, with a line between them.
pub fn sheet(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let k = colors(ui);
    egui::Frame::new().fill(k.raised).corner_radius(10).inner_margin(Margin::symmetric(18, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

pub fn between(ui: &mut Ui) {
    let k = colors(ui);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, k.line));
}

/// On or off.
pub fn switch(ui: &mut Ui, on: bool, name: &str) -> Response {
    let k = colors(ui);
    let (r, resp) = ui.allocate_exact_size(vec2(42.0, 26.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), on, name));
    let b = r.shrink2(vec2(1.0, 2.0));
    ui.painter().rect_filled(b, 11.0, if on { k.accent } else { k.faint.gamma_multiply(0.6) });
    let x = if on { b.right() - 11.0 } else { b.left() + 11.0 };
    ui.painter().circle_filled(pos2(x, b.center().y), 8.0, Color32::WHITE);
    if resp.has_focus() {
        ui.painter().rect_stroke(r, 13.0, Stroke::new(1.5, k.accent_text), egui::StrokeKind::Inside);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// A row that is a button as a whole: a picture, what it is, and what it is for.
pub fn way(ui: &mut Ui, i: Icon, title: &str, about: &str) -> Response {
    let k = colors(ui);
    let high = if short(ui) { 50.0 } else { 64.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), high), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), title));
    let p = ui.painter();
    if resp.hovered() || resp.has_focus() {
        p.rect_filled(r.expand2(vec2(10.0, -3.0)), 8.0, k.line);
    }
    icon(p, egui::Rect::from_center_size(pos2(r.left() + 14.0, r.center().y), vec2(20.0, 20.0)), i, k.accent_text);
    let x = r.left() + 44.0;
    let row = |s: &str, f: egui::FontId, c: Color32| {
        let mut j = egui::text::LayoutJob::simple_singleline(s.to_owned(), f, c);
        j.wrap = egui::text::TextWrapping::truncate_at_width(r.right() - x - 28.0);
        p.layout_job(j)
    };
    let (a, b) = (row(title, bold(16.0), k.text), row(about, egui::FontId::proportional(13.5), k.dim));
    let top = r.center().y - (a.size().y + b.size().y + 2.0) / 2.0;
    let low = top + a.size().y + 2.0;
    p.galley(pos2(x, top), a, k.text);
    p.galley(pos2(x, low), b, k.dim);
    icon(p, egui::Rect::from_center_size(pos2(r.right() - 10.0, r.center().y), vec2(12.0, 12.0)), Icon::Ahead, k.dim);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}
