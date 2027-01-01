//! Compact controls. Rows are 26 points high, with a label at the left and the control beside it.

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, Layout, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, vec2};

use crate::theme::{Icon, bold, colors, font, icon};

/// Width of the labels in a [`field`].
pub const LABEL: f32 = 150.0;

/// The one thing a screen is for.
pub fn primary(ui: &mut Ui, text: &str, on: bool) -> Response {
    let k = colors(ui);
    let fill = if on { k.accent } else { k.raised };
    let t = RichText::new(text).font(bold(13.0)).color(if on { k.on_accent } else { k.faint });
    ui.add_enabled(on, egui::Button::new(t).fill(fill).min_size(vec2(0.0, 26.0)))
}

/// Boxes and rings to tick whose edge is plain to see, also when empty.
pub fn edged<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let k = colors(ui);
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets.inactive;
        w.bg_fill = k.bg;
        w.bg_stroke = Stroke::new(1.0, k.faint);
        add(ui)
    })
    .inner
}

/// A box that is filled when it is on, whether the pointer is over it or not.
pub fn ticked<R>(ui: &mut Ui, on: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    let k = colors(ui);
    edged(ui, |ui| {
        if on {
            let v = ui.visuals_mut();
            // The label would take the tick's color.
            v.override_text_color = Some(k.text);
            for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
                (w.bg_fill, w.bg_stroke, w.fg_stroke) = (k.accent, Stroke::NONE, Stroke::new(1.75, k.on_accent));
            }
        }
        add(ui)
    })
}

pub fn check<'a>(ui: &mut Ui, on: &'a mut bool, label: impl egui::IntoAtoms<'a>) -> Response {
    ticked(ui, *on, |ui| ui.checkbox(on, label))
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
    let k = crate::theme::colors_of(&ctx.global_style().visuals);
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
    let g = ui.painter().layout_no_wrap(text.to_owned(), font(13.0), k.text);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 34.0, 26.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text));
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, 5.0, k.raised);
    }
    ui.painter().rect_stroke(r, 5.0, Stroke::new(1.0, if ui.is_enabled() { k.edge } else { k.line }), StrokeKind::Inside);
    let c = if ui.is_enabled() { k.text } else { k.faint };
    let left = egui::Rect::from_center_size(egui::pos2(r.left() + 15.0, r.center().y), Vec2::splat(13.0));
    icon(ui.painter(), left, i, if ui.is_enabled() { k.accent } else { k.faint });
    ui.painter().galley(egui::pos2(r.left() + 26.0, r.center().y - g.size().y / 2.0), g, c);
    resp
}

/// One of a few, all in sight. True when changed.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, now: &mut T, all: &[(T, &str, &str)]) -> bool {
    let k = colors(ui);
    let mut changed = false;
    egui::Frame::new().stroke(Stroke::new(1.0, k.edge)).corner_radius(5).inner_margin(0).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        // In the order they are given, also in a line that is laid out from the right.
        let wide: f32 = all.iter().map(|(v, l, _)| ui.painter().layout_no_wrap((*l).to_owned(), if *now == *v { bold(12.0) } else { font(12.0) }, k.text).size().x + 20.0).sum();
        ui.allocate_ui_with_layout(vec2(wide, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            for (v, label, about) in all {
                let on = *now == *v;
                let g = ui.painter().layout_no_wrap((*label).to_owned(), if on { bold(12.0) } else { font(12.0) }, if on { k.bg } else if ui.is_enabled() { k.text } else { k.faint });
                let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 22.0), Sense::click());
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), on, *label)
                });
                if on || resp.hovered() || resp.has_focus() {
                    ui.painter().rect_filled(r, 4.0, if on { k.text } else { k.raised });
                }
                if resp.has_focus() {
                    ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, k.accent), StrokeKind::Inside);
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

/// What became of a piece of a name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Piece {
    Kept,
    Cut,
    Added,
}

/// A name in its words and what is between them.
fn words(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut from = 0;
    let mut was = None;
    for (i, c) in s.char_indices() {
        let kind = c.is_alphanumeric() || c == '\'' || c == '’';
        if was.is_some_and(|w| w != kind || !kind) {
            out.push(&s[from..i]);
            from = i;
        }
        was = Some(kind);
    }
    if from < s.len() {
        out.push(&s[from..]);
    }
    out
}

/// The parts of a name, in order.
pub type Pieces = Vec<(String, Piece)>;

/// What of the old name was kept and cut, and what of the new one was kept and added: the longest run of words both have,
/// in order. Only words count: what is between them goes with the word before it.
pub fn pieces(old: &str, new: &str) -> (Pieces, Pieces) {
    let (a, b) = (words(old), words(new));
    let word = |s: &str| s.chars().next().is_some_and(char::is_alphanumeric);
    // "1x04" and "S01E04" say the same in other letters: only the same letters count as kept.
    let same = |x: &str, y: &str| word(x) && x.to_lowercase() == y.to_lowercase();
    let mut best = vec![vec![0u16; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            best[i][j] = if same(a[i], b[j]) { best[i + 1][j + 1] + 1 } else { best[i + 1][j].max(best[i][j + 1]) };
        }
    }
    let (mut ka, mut kb) = (vec![false; a.len()], vec![false; b.len()]);
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if same(a[i], b[j]) {
            (ka[i], kb[j]) = (true, true);
            (i, j) = (i + 1, j + 1);
        } else if best[i + 1][j] >= best[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    let join = |w: &[&str], kept: &[bool], other: Piece| {
        let mut out: Vec<(String, Piece)> = Vec::new();
        for (n, s) in w.iter().enumerate() {
            let p = if word(s) {
                if kept[n] { Piece::Kept } else { other }
            } else {
                // Between two of a kind it is of that kind, else it belongs to what is kept.
                let next = (n + 1..w.len()).find(|m| word(w[*m])).map_or(Piece::Kept, |m| if kept[m] { Piece::Kept } else { other });
                let last = out.last().map_or(next, |l| l.1);
                if last == next { next } else { Piece::Kept }
            };
            match out.last_mut() {
                Some((t, q)) if *q == p => t.push_str(s),
                _ => out.push(((*s).to_owned(), p)),
            }
        }
        out
    };
    (join(&a, &ka, Piece::Cut), join(&b, &kb, Piece::Added))
}

/// A name with its pieces marked: cut ones struck through, added ones in the accent. Cut off at `w`.
pub fn marked(ui: &Ui, parts: &[(String, Piece)], f: egui::FontId, kept: Color32, w: f32) -> std::sync::Arc<egui::Galley> {
    let k = colors(ui);
    let mut j = egui::text::LayoutJob::default();
    for (s, p) in parts {
        let c = match p {
            Piece::Kept => kept,
            Piece::Cut => k.faint,
            Piece::Added => k.accent,
        };
        let mut t = egui::TextFormat::simple(f.clone(), c);
        if *p == Piece::Cut {
            t.strikethrough = Stroke::new(1.0, c);
        }
        j.append(s, 0.0, t);
    }
    j.break_on_newline = false;
    j.wrap = egui::text::TextWrapping::truncate_at_width(w.max(0.0));
    ui.painter().layout_job(j)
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
    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(c)).wrap())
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
    let g = ui.painter().layout_no_wrap(text.to_owned(), font(12.0), ink);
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
    p.text(r.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, text, font(12.0), k.text);
}

#[cfg(test)]
mod tests {
    use super::{Piece::*, pieces};

    #[test]
    fn what_was_kept_cut_and_added() {
        let (a, b) = pieces("saltmarsh.signal.s01e03.1080p.web.x264-GRP.mkv", "Saltmarsh Signal (2021) - S01E03 - The Drowned Bell.mkv");
        let of = |v: &[(String, super::Piece)], p| v.iter().filter(|x| x.1 == p).map(|x| x.0.as_str()).collect::<Vec<_>>().join("|");
        assert_eq!(of(&a, Cut), "1080p.web.x264-GRP");
        assert_eq!((of(&b, Added), of(&b, Cut)), ("2021|The Drowned Bell".to_owned(), String::new()));
        assert_eq!(a.iter().map(|x| x.0.as_str()).collect::<String>(), "saltmarsh.signal.s01e03.1080p.web.x264-GRP.mkv");
        assert_eq!(pieces("", "").0.len(), 0);
    }
}
