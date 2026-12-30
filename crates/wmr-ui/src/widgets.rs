//! Compact controls. Rows are 26 points high, with a label at the left and the control beside it.

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, Layout, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, vec2};

use crate::theme::{Icon, bold, colors, font, icon};

/// Width of the labels in a [`field`].
pub const LABEL: f32 = 150.0;

/// The one thing a screen is for.
pub fn primary(ui: &mut Ui, text: &str, on: bool) -> Response {
    let k = colors(ui);
    let fill = if on { k.accent } else { k.raised };
    let t = RichText::new(text).font(bold(12.5)).color(if on { Color32::WHITE } else { k.faint });
    ui.add_enabled(on, egui::Button::new(t).fill(fill).min_size(vec2(0.0, 26.0)))
}

/// With an edge around the box or ring, so that an empty one is seen.
fn edged(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> Response) -> Response {
    let k = colors(ui);
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets.inactive;
        w.bg_fill = k.bg;
        w.bg_stroke = Stroke::new(1.0, k.faint);
        add(ui)
    })
    .inner
}

pub fn check<'a>(ui: &mut Ui, on: &'a mut bool, label: impl egui::IntoAtoms<'a>) -> Response {
    edged(ui, |ui| ui.checkbox(on, label))
}

pub fn choice<'a>(ui: &mut Ui, on: bool, label: impl egui::IntoAtoms<'a>) -> Response {
    edged(ui, |ui| ui.radio(on, label))
}

/// A ring around what the keyboard is on, drawn over whatever it is.
pub fn focus_ring(ctx: &egui::Context) {
    if ctx.text_edit_focused() {
        return;
    }
    let Some(r) = ctx.memory(|m| m.focused()).and_then(|id| ctx.read_response(id)) else { return };
    let k = if ctx.global_style().visuals.dark_mode { crate::theme::DARK } else { crate::theme::LIGHT };
    let p = ctx.layer_painter(r.layer_id);
    p.rect_stroke(r.interact_rect.expand(2.0), 6.0, Stroke::new(2.0, k.text), StrokeKind::Outside);
}

/// A picture to press, named on hover and to screen readers.
pub fn icon_button(ui: &mut Ui, i: Icon, name: &str) -> Response {
    icon_button_in(ui, i, name, None)
}

pub fn icon_button_in(ui: &mut Ui, i: Icon, name: &str, color: Option<Color32>) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    let k = colors(ui);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), name));
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, 5.0, k.raised);
    }
    let c = color.unwrap_or(if resp.hovered() { k.text } else { k.dim });
    icon(ui.painter(), r.shrink(5.5), i, if ui.is_enabled() { c } else { k.line });
    resp.on_hover_text(name)
}

/// A picture and a word.
pub fn icon_text(ui: &mut Ui, i: Icon, text: &str) -> Response {
    let k = colors(ui);
    let g = ui.painter().layout_no_wrap(text.to_owned(), font(12.5), k.text);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 34.0, 26.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text));
    let fill = if resp.hovered() || resp.has_focus() { k.line } else { k.raised };
    ui.painter().rect_filled(r, 5.0, fill);
    let c = if ui.is_enabled() { k.text } else { k.faint };
    let left = egui::Rect::from_center_size(egui::pos2(r.left() + 15.0, r.center().y), Vec2::splat(13.0));
    icon(ui.painter(), left, i, if ui.is_enabled() { k.accent_text } else { k.faint });
    ui.painter().galley(egui::pos2(r.left() + 26.0, r.center().y - g.size().y / 2.0), g, c);
    resp
}

/// One of a few, all in sight. True when changed.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, now: &mut T, all: &[(T, &str, &str)]) -> bool {
    let k = colors(ui);
    let mut changed = false;
    egui::Frame::new().fill(k.bg).stroke(Stroke::new(1.0, k.line)).corner_radius(6).inner_margin(2).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.horizontal(|ui| {
            for (v, label, about) in all {
                let on = *now == *v;
                let g = ui.painter().layout_no_wrap((*label).to_owned(), font(12.0), if on { Color32::WHITE } else { k.dim });
                let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 16.0, 20.0), Sense::click());
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), on, *label)
                });
                if on || resp.hovered() || resp.has_focus() {
                    ui.painter().rect_filled(r, 4.0, if on { k.accent } else { k.raised });
                }
                if resp.has_focus() {
                    ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, k.accent_text), StrokeKind::Inside);
                }
                ui.painter().galley(r.center() - g.size() / 2.0, g, k.text);
                let resp = if about.is_empty() { resp } else { resp.on_hover_text(*about) };
                if resp.clicked() && !on {
                    *now = *v;
                    changed = true;
                }
            }
        });
    });
    changed
}

/// A heading over a group of rows.
pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(title).font(bold(13.0)).color(colors(ui).text));
    ui.add_space(1.0);
}

/// A line to type in, its text in the middle of the row.
pub fn edit(s: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(s).align(egui::Align2::LEFT_CENTER).min_size(vec2(0.0, 24.0))
}

/// Gives something that shows only its value a name for screen readers.
pub fn named(r: &Response, name: &str) {
    r.ctx.accesskit_node_builder(r.id, |n| n.set_label(name));
}

/// Small explaining text that wraps.
pub fn note(ui: &mut Ui, text: &str) -> Response {
    let c = colors(ui).dim;
    ui.add(egui::Label::new(RichText::new(text).size(11.5).color(c)).wrap())
}

/// Something that has to be seen: a heading and words in a frame of their own.
pub fn notice(ui: &mut Ui, title: &str, text: &str) {
    let k = colors(ui);
    let frame = egui::Frame::new().fill(k.warn.gamma_multiply(0.12)).stroke(egui::Stroke::new(1.0, k.warn)).corner_radius(6).inner_margin(8);
    frame.show(ui, |ui| {
        ui.label(RichText::new(title).font(bold(13.0)).color(k.warn));
        ui.add(egui::Label::new(RichText::new(text).size(12.0).color(k.text)).wrap());
    });
}

/// A label, and what belongs to it.
pub fn field<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let c = colors(ui).dim;
        ui.allocate_ui_with_layout(vec2(LABEL, 24.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(LABEL);
            ui.label(RichText::new(label).color(c));
        });
        add(ui)
    })
    .inner
}

/// A key or a password: hidden until its owner wants to see it. True when changed.
pub fn secret(ui: &mut Ui, id: &str, text: &mut String, hint: &str, width: f32) -> bool {
    let at = ui.make_persistent_id(id);
    let mut show = ui.data(|d| d.get_temp::<bool>(at)).unwrap_or(false);
    let r = ui.add(edit(text).password(!show).hint_text(hint).desired_width(width - 58.0));
    if ui.small_button(if show { "Hide" } else { "Show" }).clicked() {
        show = !show;
        ui.data_mut(|d| d.insert_temp(at, show));
    }
    r.changed()
}

/// A short word in a colored frame.
pub fn badge(ui: &mut Ui, text: &str, color: Color32) -> Response {
    // On a light ground the word itself is dark: the color is around it.
    let ink = if ui.visuals().dark_mode { color } else { colors(ui).text };
    let g = ui.painter().layout_no_wrap(text.to_owned(), font(11.0), ink);
    let (r, resp) = ui.allocate_exact_size(g.size() + vec2(10.0, 4.0), Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::same(4), color.gamma_multiply(if ui.visuals().dark_mode { 0.14 } else { 0.24 }));
    ui.painter().galley(r.center() - g.size() / 2.0, g, ink);
    resp
}

/// Something to read, with a colored edge: `color` says how serious it is.
pub fn callout(ui: &mut Ui, color: Color32, add: impl FnOnce(&mut Ui)) {
    let r = egui::Frame::new().fill(color.gamma_multiply(0.09)).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
    let mut edge = r.response.rect;
    edge.set_width(3.0);
    ui.painter().rect_filled(edge, 2.0, color);
}

/// Text cut off at a width, in full on hover.
pub fn cut(ui: &mut Ui, text: impl Into<RichText>) -> Response {
    ui.add(egui::Label::new(text.into()).truncate())
}

/// How far something is, with words on it.
pub fn progress(ui: &mut Ui, done: f32, text: &str, width: f32) {
    let k = colors(ui);
    let (r, _) = ui.allocate_exact_size(vec2(width, 18.0), Sense::hover());
    let p = ui.painter().with_clip_rect(r);
    p.rect_filled(r, 4.0, k.raised);
    let mut f = r;
    f.set_width(r.width() * done.clamp(0.0, 1.0));
    p.rect_filled(f, 4.0, k.accent.gamma_multiply(0.55));
    p.text(r.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, text, font(11.0), k.text);
}
