//! Under the compact list: the chosen file, with its old name taken apart and joined to its new one.

use eframe::egui::{self, Align, Color32, FontId, Layout, Rect, RichText, ScrollArea, Sense, Shape, Stroke, Ui, UiBuilder, epaint::CubicBezierShape, pos2, vec2};
use wmr_core::job;
use wmr_core::lookup::Found;
use wmr_core::model::{Info, Kind};
use wmr_ui::theme::{Colors, Icon, bold, colors, font, icon};
use wmr_ui::widgets::{Piece, note, pieces};

use crate::app::{App, Row, Stand, Tab};
use crate::table::{spine, text, title_of};
use crate::work::{Id, Lane};

/// What the keyboard goes to once the fields are open.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Go {
    Number,
    Search,
}

#[derive(Default)]
pub struct Splice {
    /// The fields, results and orders stand where the names do.
    pub edit: bool,
    pub go: Option<Go>,
    /// The file whose player is open.
    film: Option<Id>,
}

/// It goes to a folder's name.
const DIR: usize = usize::MAX;

/// A piece of a name in its box.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub text: String,
    /// The box it became, or for a new one the box it came from.
    pub to: Option<usize>,
}

#[derive(Debug, Default)]
pub struct Join {
    pub old: Vec<Part>,
    pub new: Vec<Part>,
    /// What is thrown away, as it was written.
    pub cut: String,
}

type Span = (usize, usize);

fn words(s: &str) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    for (i, c) in s.char_indices() {
        if c.is_alphanumeric() || c == '\'' || c == '’' {
            match out.last_mut() {
                Some(w) if w.1 == i => w.1 += c.len_utf8(),
                _ => out.push((i, i + c.len_utf8())),
            }
        }
    }
    out
}

fn lower(s: &str) -> Vec<String> {
    words(s).iter().map(|w| s[w.0..w.1].to_lowercase()).collect()
}

/// Whether all words of one stand in the other, in a row.
pub fn has(of: &str, s: &str) -> bool {
    let (a, b) = (lower(of), lower(s));
    !b.is_empty() && a.windows(b.len()).any(|w| w == b)
}

/// The name, and its ending with the dot.
fn ending(s: &str) -> (&str, &str) {
    let at = s.rfind('.').filter(|i| *i > 0 && (2..=6).contains(&(s.len() - i)) && s[i + 1..].bytes().all(|b| b.is_ascii_alphanumeric()));
    s.split_at(at.unwrap_or(s.len()))
}

/// A word written like a number, `s01e03`, `1x03` or `012`, with nothing in it that the file isn't known by.
fn is_number(w: &str, i: &Info) -> bool {
    let written = w.bytes().any(|b| b.is_ascii_digit()) && w.to_lowercase().chars().all(|c| c.is_ascii_digit() || matches!(c, 's' | 'e' | 'x' | 'p'));
    let known = |n: u32| i.season == Some(n) || i.episodes.contains(&n) || i.absolute == Some(n) || i.track == Some(n);
    written && w.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty()).all(|n| n.parse().is_ok_and(known))
}

/// With the brackets around it.
fn wrapped(s: &str, (mut a, mut b): Span) -> Span {
    while let Some(c) = s[..a].chars().next_back().filter(|c| "([{¿¡".contains(*c)) {
        a -= c.len_utf8();
    }
    while let Some(c) = s[b..].chars().next().filter(|c| ")]}!?…！？".contains(*c)) {
        b += c.len_utf8();
    }
    (a, b)
}

/// Where each kept word of a name begins.
fn kept(list: &[(String, Piece)]) -> Vec<usize> {
    let (mut at, mut out) = (0, Vec::new());
    for (s, p) in list {
        if *p == Piece::Kept {
            out.extend(words(s).iter().map(|w| at + w.0));
        }
        at += s.len();
    }
    out
}

/// The new name's words by what they say: its title, year, number and so on. Also which of these is the number.
fn told(b: &str, wb: &[Span], info: &Info) -> (Vec<Span>, Option<usize>) {
    let year = info.year.map(|y| y.to_string()).unwrap_or_default();
    let mut fields: Vec<Vec<String>> = [&info.title, &info.episode_title, &info.artist, &info.album, &year].into_iter().map(|s| lower(s)).filter(|v| !v.is_empty()).collect();
    fields.sort_by_key(|v| std::cmp::Reverse(v.len()));
    let low: Vec<String> = wb.iter().map(|w| b[w.0..w.1].to_lowercase()).collect();
    let (mut out, mut number, mut rest, mut n) = (Vec::<Span>::new(), None, false, 0);
    while n < low.len() {
        let hit = fields.iter().position(|f| low[n..].starts_with(f));
        let long = match hit {
            Some(f) => fields.remove(f).len(),
            None if number.is_none() && is_number(&low[n], info) => {
                number = Some(out.len());
                1 + low[n + 1..].iter().take_while(|w| w.starts_with('e') && is_number(w, info)).count()
            }
            None => {
                if let Some(l) = out.last_mut().filter(|_| rest) {
                    l.1 += 1;
                    n += 1;
                    continue;
                }
                1
            }
        };
        rest = hit.is_none() && number != Some(out.len());
        out.push((n, n + long));
        n += long;
    }
    (out, number)
}

pub fn join(r: &Row) -> Join {
    let shown = r.shown.replace('\\', "/");
    let (dirs, file) = shown.rsplit_once('/').unwrap_or(("", &shown));
    let ((a, a_end), (b, b_end)) = (ending(&r.name), ending(file));
    let (wa, wb) = (words(a), words(b));
    let (boxes, number) = told(b, &wb, &r.item.info);
    // Kept words come in the same order in both.
    let (pa, pb) = pieces(a, b);
    let mut to: Vec<Option<usize>> = vec![None; wa.len()];
    for (x, y) in kept(&pa).into_iter().zip(kept(&pb)) {
        if let (Ok(x), Ok(y)) = (wa.binary_search_by_key(&x, |w| w.0), wb.binary_search_by_key(&y, |w| w.0)) {
            to[x] = boxes.iter().position(|b| b.1 > y);
        }
    }
    // The same number in another way of writing it.
    if number.is_some() && !to.contains(&number) {
        let from = (0..wa.len()).find(|n| to[*n].is_none() && is_number(&a[wa[*n].0..wa[*n].1], &r.item.read));
        for n in from.into_iter().flat_map(|f| f..wa.len()).take_while(|n| is_number(&a[wa[*n].0..wa[*n].1], &r.item.read)) {
            to[n] = number;
        }
    }
    let above = lower(dirs);
    for (w, t) in wa.iter().zip(&mut to).filter(|x| x.1.is_none()) {
        *t = above.contains(&a[w.0..w.1].to_lowercase()).then_some(DIR);
    }

    let mut runs: Vec<(Span, Option<usize>)> = Vec::new();
    for (w, t) in wa.iter().zip(&to) {
        match runs.last_mut() {
            // Words that go stand alone, unless they are written as one.
            Some(l) if l.1 == *t && (t.is_some() || &a[l.0.1..w.0] == "-") => l.0.1 = w.1,
            _ => runs.push((*w, *t)),
        }
    }
    let mut out = Join::default();
    let mut from = None;
    for (n, (s, t)) in runs.iter().enumerate() {
        let s = wrapped(a, *s);
        out.old.push(Part { text: a[s.0..s.1].to_owned(), to: *t });
        if t.is_none() {
            let first = *from.get_or_insert(s.0);
            if runs.get(n + 1).is_none_or(|x| x.1.is_some()) {
                out.cut += if out.cut.is_empty() { "" } else { " " };
                out.cut += &a[first..s.1];
                from = None;
            }
        }
    }
    for (n, x) in boxes.iter().enumerate() {
        let s = wrapped(b, (wb[x.0].0, wb[x.1 - 1].1));
        out.new.push(Part { text: b[s.0..s.1].to_owned(), to: out.old.iter().position(|o| o.to == Some(n)) });
    }
    let same = !b_end.is_empty() && a_end.eq_ignore_ascii_case(b_end);
    let (x, y) = (out.old.len(), out.new.len());
    if !a_end.is_empty() {
        out.old.push(Part { text: a_end.into(), to: same.then_some(y) });
    }
    if !b_end.is_empty() {
        out.new.push(Part { text: b_end.into(), to: same.then_some(x) });
    }
    out
}

/// Widths that fit together: the widest give way first.
fn fit(all: &mut [f32], room: f32) {
    let sum = |cap: f32| all.iter().map(|w| w.min(cap)).sum::<f32>();
    let (mut lo, mut hi) = (16.0, all.iter().copied().fold(16.0, f32::max));
    if sum(hi) <= room {
        return;
    }
    for _ in 0..20 {
        let mid = (lo + hi) / 2.0;
        if sum(mid) > room { hi = mid } else { lo = mid }
    }
    all.iter_mut().for_each(|w| *w = w.min(lo));
}

/// How high the new name's boxes are.
const TALL: f32 = 34.0;
const LOW: f32 = 24.0;

/// The pieces of a name side by side: the old one small, the new one large.
fn boxes(ui: &Ui, parts: &[Part], left: f32, y: f32, room: f32, old: bool, k: &Colors) -> Vec<Rect> {
    let p = ui.painter();
    let face = |size: f32| if old { FontId::monospace(size) } else { bold(size) };
    let natural = |size: f32, pad: f32| parts.iter().map(|x| p.layout_no_wrap(x.text.clone(), face(size), k.text).size().x + pad).collect::<Vec<_>>();
    let sizes: &[(f32, f32, f32)] = if old { &[(13.0, 16.0, 6.0), (12.0, 10.0, 4.0)] } else { &[(19.0, 22.0, 6.0), (16.0, 16.0, 5.0), (13.0, 12.0, 4.0)] };
    let (mut size, mut pad, mut gap) = sizes[0];
    let mut wide = Vec::new();
    for s in sizes {
        (size, pad, gap) = *s;
        wide = natural(size, pad);
        if wide.iter().sum::<f32>() + gap * (parts.len() as f32) <= room {
            break;
        }
    }
    fit(&mut wide, room - gap * parts.len() as f32);
    let mut x = left;
    parts.iter().zip(wide).map(|(part, w)| {
        let r = Rect::from_min_size(pos2(x, y), vec2(w, if old { LOW } else { TALL }));
        x += w + gap;
        let (fill, c) = match (part.to.is_some(), old) {
            (true, true) => (k.raised, k.dim),
            (false, true) => (Color32::TRANSPARENT, k.faint),
            (true, false) => (k.raised, k.text),
            (false, false) => (k.accent.gamma_multiply(if ui.visuals().dark_mode { 0.32 } else { 0.16 }), k.accent_text),
        };
        p.rect_filled(r, 5.0, fill);
        let g = text(ui, &part.text, face(size), c, w - pad + 1.0);
        let at = r.center() - g.size() / 2.0;
        let long = g.size().x;
        p.galley(at, g, c);
        if old && part.to.is_none() {
            p.hline(at.x..=at.x + long, r.center().y + 0.5, Stroke::new(1.0, c));
        }
        r
    }).collect()
}

/// Buttons that are there without asking for attention.
pub fn quiet(ui: &mut Ui) {
    let k = colors(ui);
    let w = &mut ui.visuals_mut().widgets;
    w.inactive.weak_bg_fill = k.raised;
    for x in [&mut w.inactive, &mut w.hovered, &mut w.open] {
        x.bg_stroke = Stroke::new(1.0, k.line);
    }
}

impl App {
    /// Plays or pauses the chosen file, and opens the player for it where that isn't always in sight.
    pub fn play(&mut self) {
        let Some(i) = self.current() else { return };
        self.splice.film = Some(self.rows[i].id);
        let path = self.film_path(i);
        self.preview.aim(&path, crate::subs_page::is_video(&self.rows[i]));
        self.preview.toggle();
    }

    fn film_open(&self, i: usize) -> bool {
        self.preview.is_open() || self.splice.film == Some(self.rows[i].id)
    }

    /// The poster, or a plain card in the title's own color.
    pub fn cover(&mut self, ui: &Ui, r: Rect, i: usize) {
        let row = &self.rows[i];
        let item = row.item.clone();
        let url = item.found.as_ref().map_or("", |f| if f.thumb.is_empty() { &f.poster } else { &f.thumb });
        if self.results.has(url) {
            return self.results.draw(ui, r, url);
        }
        let own = spine(row);
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        if r.width() < 40.0 {
            p.rect_filled(r, 2.0, own.lerp_to_gamma(Color32::BLACK, 0.35));
            return;
        }
        p.rect_filled(r, 5.0, own.lerp_to_gamma(Color32::BLACK, 0.55));
        p.circle_filled(r.right_bottom() - vec2(r.width() * 0.2, r.height() * 0.1), r.width() * 0.45, own.lerp_to_gamma(Color32::BLACK, 0.35));
        let mut j = egui::text::LayoutJob::simple(title_of(row).to_owned(), bold((r.width() / 7.0).clamp(11.0, 17.0)), Color32::WHITE, r.width() - 16.0);
        j.wrap.max_rows = 5;
        p.galley(r.min + vec2(9.0, 9.0), p.layout_job(j), Color32::WHITE);
    }

    /// The chosen file, under the list.
    pub fn dock(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let all = ui.max_rect();
        // What is in the columns doesn't say how high the panel is.
        ui.allocate_rect(all, Sense::hover());
        quiet(ui);
        let mut head = ui.new_child(UiBuilder::new().id_salt("dock-head").max_rect(Rect::from_min_size(all.min + vec2(10.0, 4.0), vec2(all.width() - 20.0, 26.0))).layout(Layout::left_to_right(Align::Center)));
        let Some(i) = self.current() else {
            head.colored_label(k.dim, "Select a file to see and change what it is");
            return self.key_bar(&mut head);
        };
        let path = self.film_path(i);
        self.preview.aim(&path, crate::subs_page::is_video(&self.rows[i]));
        let named = matches!(self.tab, Tab::Rename | Tab::Convert);
        // Enter goes to the title, wherever its field is.
        self.splice.edit |= named && self.focus_title;
        self.focus_title &= named;
        self.dock_head(&mut head, i, named, &k);
        let body = Rect::from_min_max(pos2(all.left(), all.top() + 34.0), all.max);
        let film = self.film_open(i);
        let edit = named && self.splice.edit;
        let first = if film {
            ((body.height() - 34.0).max(60.0) * 16.0 / 9.0).min(all.width() * 0.3) + 16.0
        } else if edit {
            0.0
        } else {
            ((body.height() - 14.0) / 1.5).clamp(40.0, 130.0) + 26.0
        };
        let rest = all.width() - first;
        let mut cols = Vec::new();
        if first > 0.0 {
            cols.push((0, first));
        }
        match self.tab {
            _ if edit => {
                let (series, many) = (self.has_orders(i), self.sel.len() > 1);
                let fields = 300.0_f32.min(rest * 0.38);
                let gives = if series && many && rest > 1000.0 { 230.0 } else { 0.0 };
                let left = rest - fields - gives;
                cols.push((1, fields));
                if series {
                    cols.extend([(2, left * 0.52), (3, left * 0.48)]);
                } else {
                    cols.push((2, left));
                }
                if gives > 0.0 {
                    cols.push((4, gives));
                }
            }
            Tab::Rename => {
                let facts = (rest * 0.36).clamp(270.0, 420.0);
                cols.extend([(6, rest - facts), (7, facts)]);
            }
            _ => cols.push((5, rest)),
        }
        let mut x = body.left();
        for (n, (what, w)) in cols.into_iter().enumerate() {
            let r = Rect::from_min_size(pos2(x, body.top()), vec2(w, body.height()));
            x += w;
            if n > 0 && edit {
                ui.painter().vline(r.left(), r.y_range().shrink(6.0), Stroke::new(1.0, k.line));
            }
            let mut ui = ui.new_child(UiBuilder::new().id_salt(("dock", what)).max_rect(r.shrink2(vec2(10.0, 2.0))));
            ui.set_clip_rect(r.intersect(ui.clip_rect()));
            match what {
                0 if film => self.side_film(&mut ui, i),
                0 => {
                    let w = r.width() - 26.0;
                    self.cover(&ui, Rect::from_min_size(r.min + vec2(14.0, 2.0), vec2(w, w * 1.5)), i);
                }
                6 => self.names(&mut ui, r.shrink2(vec2(10.0, 0.0)), i, &k),
                _ => drop(ScrollArea::vertical().id_salt(("dock-scroll", what)).auto_shrink([false, false]).show(&mut ui, |ui| match what {
                    1 => {
                        self.side_says(ui, i, &k);
                        self.side_fields(ui, i, &k);
                    }
                    2 => self.side_found(ui, i, &k),
                    3 => self.side_orders(ui, i, &k),
                    4 => self.side_gives(ui, &k),
                    7 => self.facts(ui, i, &k),
                    _ => {
                        self.side_says(ui, i, &k);
                        if self.tab == Tab::Convert { self.saves(ui, i, &k) } else { self.side_job(ui, i, &k) }
                    }
                })),
            }
        }
    }

    /// What converting it does, large.
    fn saves(&mut self, ui: &mut Ui, i: usize, k: &Colors) {
        let row = &self.rows[i];
        if row.held.is_some() {
            return;
        }
        let (says, _, more) = self.tells(row, k, k.dim);
        if says != "–" {
            ui.label(RichText::new(says).font(bold(19.0)));
            if !more.is_empty() {
                ui.label(RichText::new(more).color(k.dim));
            }
        }
        note(ui, &self.tells_all(row));
    }

    /// What is shown of the file, and whom a change is for.
    fn dock_head(&mut self, ui: &mut Ui, i: usize, named: bool, k: &Colors) {
        ui.spacing_mut().item_spacing.x = 4.0;
        if named {
            let first = if self.tab == Tab::Rename { "Old and new name" } else { "This file" };
            for (edit, name) in [(false, first), (true, "Edit")] {
                let on = self.splice.edit == edit;
                let g = ui.painter().layout_no_wrap(name.to_owned(), if on { bold(13.0) } else { font(13.0) }, if on { k.text } else { k.dim });
                let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 18.0, 24.0), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, name));
                if on || resp.hovered() {
                    ui.painter().rect_filled(r, 5.0, if on { k.raised } else { k.hover });
                }
                ui.painter().galley(r.center() - g.size() / 2.0, g, k.text);
                let tip = if edit { "Change its title and number, search again, choose an episode order" } else { "What the file is, and what becomes of it" };
                if resp.on_hover_text(tip).clicked() {
                    self.splice.edit = edit;
                }
            }
        } else {
            let g = text(ui, title_of(&self.rows[i]), bold(15.0), k.text, 260.0);
            ui.label(g);
        }
        ui.add_space(4.0);
        let many = self.sel.len();
        let video = crate::subs_page::is_video(&self.rows[i]);
        if self.film_open(i) {
            if ui.button("Close the player").clicked() {
                self.preview.stop();
                self.splice.film = None;
            }
        } else if video && (self.tab != Tab::Rename || self.splice.edit) && ui.button("Play").on_hover_text("Plays this file here").clicked() {
            self.play();
        }
        if many > 1 {
            let what = match self.tab {
                Tab::Rename | Tab::Convert => ": title, year and season change for all of them",
                _ => ". This is one of them",
            };
            ui.add_space(4.0);
            ui.label(RichText::new(format!("{} files selected{what}", crate::bars::thousands(many))).color(k.accent_text));
        }
        self.key_bar(ui);
    }

    /// The old name above, the new one under it, and between them what became of each piece.
    fn names(&mut self, ui: &mut Ui, r: Rect, i: usize, k: &Colors) {
        let row = &self.rows[i];
        let stand = row.stand();
        let j = join(row);
        let shown = row.shown.replace('\\', "/");
        let dirs = shown.rsplit_once('/').map_or(String::new(), |x| x.0.replace('/', " / "));
        let p = ui.painter().clone();
        let deep = (r.height() - LOW - TALL - 34.0).clamp(20.0, 62.0);
        let (y0, y1) = (r.top() + 4.0, r.top() + 4.0 + LOW + deep);
        let old = boxes(ui, &j.old, r.left(), y0, r.width(), true, k);
        for b in old.iter().zip(&j.old).filter(|x| x.1.to.is_none()).map(|x| x.0) {
            icon(&p, Rect::from_center_size(pos2(b.center().x, b.bottom() + 6.0), vec2(10.0, 10.0)), Icon::Cross, k.faint);
        }
        let from = row.item.found.as_ref().map_or("added".to_owned(), |f| format!("from {}", f.source.label()));
        let said;
        if j.new.is_empty() {
            let (_, c) = crate::table::mark(row, k);
            said = row.says();
            let g = p.layout(said.clone(), bold(15.0), c, r.width());
            p.galley(pos2(r.left(), y1 + 4.0), g, c);
        } else {
            let new = boxes(ui, &j.new, r.left(), y1, r.width(), false, k);
            for (a, part) in old.iter().zip(&j.old) {
                if let Some(b) = part.to.and_then(|t| new.get(t)) {
                    let (a, b) = (a.center_bottom(), b.center_top());
                    let bend = vec2(0.0, deep * 0.55);
                    p.add(CubicBezierShape::from_points_stroke([a, a + bend, b - bend, b], false, Color32::TRANSPARENT, Stroke::new(1.5, k.edge)));
                }
            }
            let dots: Vec<_> = new.iter().zip(&j.new).filter(|x| x.1.to.is_none()).map(|x| x.0.center_top() - vec2(0.0, (deep * 0.24).clamp(6.0, 14.0))).collect();
            for d in &dots {
                p.vline(d.x, d.y..=y1, Stroke::new(1.5, k.accent_text));
                p.add(Shape::circle_filled(*d, 3.5, k.accent_text));
            }
            if let Some(at) = dots.last() {
                let g = p.layout_no_wrap(from.clone(), font(12.0), k.accent_text);
                let x = if at.x + 9.0 + g.size().x <= r.right() { at.x + 9.0 } else { at.x - 9.0 - g.size().x };
                let b = Rect::from_min_size(pos2(x, at.y - g.size().y / 2.0), g.size());
                p.rect_filled(b.expand(1.0), 0.0, k.tile);
                p.galley(b.min, g, k.accent_text);
            }
            let below = match stand {
                Stand::Right => "This name is right already".to_owned(),
                Stand::Choose | Stand::Doubt => "Not used until you decide".to_owned(),
                _ if dirs.is_empty() => String::new(),
                _ => format!("in the folder {dirs}"),
            };
            let c = if matches!(stand, Stand::Choose | Stand::Doubt) { k.warn } else { k.dim };
            p.galley(pos2(r.left(), y1 + TALL + 7.0), text(ui, &below, font(13.0), c, r.width()), c);
            said = format!("New name: {shown}, {from}");
        }
        let resp = ui.interact(r, ui.scope_id().with("names"), Sense::hover());
        let whole = format!("Old name: {}\n{said}", row.name);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &whole));
        resp.on_hover_text(whole.as_str());
    }

    /// What it is, what can be done with it, and the other titles it could be.
    fn facts(&mut self, ui: &mut Ui, i: usize, k: &Colors) {
        ui.spacing_mut().item_spacing.y = 3.0;
        let item = self.rows[i].item.clone();
        let info = &item.info;
        let g = text(ui, title_of(&self.rows[i]), bold(19.0), k.text, ui.available_width());
        ui.label(g);
        let mut about: Vec<String> = Vec::new();
        if info.kind == Kind::Music {
            about.extend([&info.artist, &info.title].into_iter().filter(|s| !s.is_empty()).cloned());
        }
        about.extend(info.year.map(|y| y.to_string()));
        about.push(info.kind.label().into());
        if let Some(f) = &item.found {
            about.extend(f.seasons.map(|n| format!("{n} season{}", if n == 1 { "" } else { "s" })));
            about.push(f.source.label().into());
        }
        let g = text(ui, &about.join(" · "), font(13.0), k.dim, ui.available_width());
        ui.label(g);
        ui.add_space(3.0);
        let asks = self.rows[i].stand() == Stand::Choose;
        if asks {
            self.others(ui, i, true, k);
        }
        ui.horizontal(|ui| {
            if crate::subs_page::is_video(&self.rows[i]) && !self.film_open(i) && ui.button("Play").on_hover_text("Plays this file here").clicked() {
                self.play();
            }
            let series = info.kind.is_series();
            if ui.button(if series { "Change number" } else { "Change title" }).clicked() {
                self.splice.edit = true;
                if series { self.splice.go = Some(Go::Number) } else { self.focus_title = true }
            }
            if ui.button("Search again").on_hover_text("Is this the wrong title? Look for the right one").clicked() {
                self.splice.edit = true;
                self.splice.go = Some(Go::Search);
            }
        });
        // A question says for itself what is in the way.
        if asks { self.side_makers(ui, i) } else { self.side_says(ui, i, k) }
        if !self.rows[i].doubts.is_empty() && !self.rows[i].allowed {
            self.side_doubts(ui, i, k);
        }
        if !asks {
            self.others(ui, i, false, k);
        }
    }

    /// The other titles that were found, each taken with one press.
    fn others(&mut self, ui: &mut Ui, i: usize, asks: bool, k: &Colors) {
        let (cands, item) = (self.rows[i].cands.clone(), self.rows[i].item.clone());
        let is_on = |f: &&Found| item.found.as_ref().is_some_and(|x| x.id == f.id && x.source == f.source);
        let free = !self.is_busy(Lane::Other) && !self.is_busy(Lane::Match) && !self.held_up();
        let fits = ((ui.available_width() + 6.0) / 176.0).floor().max(1.0) as usize;
        let list: Vec<&Found> = cands.iter().filter(|f| !is_on(f)).take(if asks { fits * 2 } else { fits }).collect();
        if list.is_empty() {
            return;
        }
        ui.add_space(2.0);
        ui.label(RichText::new(if asks { "Which one is it?" } else { "Wrong title? Take another" }).font(bold(13.0)).color(if asks { k.warn } else { k.text }));
        let mut take = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            for f in list {
                let url = if f.thumb.is_empty() { &f.poster } else { &f.thumb };
                let (r, resp) = ui.allocate_exact_size(vec2(170.0, 46.0), if free { Sense::click() } else { Sense::hover() });
                let about = f.year.map(|y| y.to_string()).into_iter().chain([f.source.label().to_owned()]).collect::<Vec<_>>().join(" · ");
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, free, format!("Take {}, {about}", f.title)));
                ui.painter().rect_filled(r, 5.0, if resp.hovered() || resp.has_focus() { k.line } else { k.raised });
                let mut x = r.left() + 10.0;
                if self.results.has(url) {
                    self.results.draw(ui, Rect::from_min_size(r.min + vec2(3.0, 3.0), vec2(27.0, 40.0)), url);
                    x += 27.0;
                }
                let room = r.right() - x - 6.0;
                ui.painter().galley(pos2(x, r.top() + 6.0), text(ui, &f.title, font(13.0), k.text, room), k.text);
                ui.painter().galley(pos2(x, r.top() + 24.0), text(ui, &about, font(12.0), k.dim, room), k.dim);
                if resp.on_hover_ui(|ui| self.glimpse(ui, f)).clicked() {
                    take = Some(f.clone());
                }
            }
        });
        if let Some(f) = take {
            self.choose(i, f);
        }
    }
}

/// Two titles in a few words, for the list: "1962 or 1998?"
pub fn question(r: &Row) -> String {
    let Some(a) = r.cands.first() else { return r.says() };
    let Some(b) = r.cands.iter().find(|b| (&b.title, b.year) != (&a.title, a.year)) else {
        return format!("Is it {}{}?", a.title, a.year.map(|y| format!(" ({y})")).unwrap_or_default());
    };
    let same = wmr_core::text::key(&a.title) == wmr_core::text::key(&b.title);
    match (a.year, b.year) {
        _ if same && a.kind.is_series() != b.kind.is_series() => "A film or a series?".into(),
        (Some(x), Some(y)) if same && x != y => format!("{} or {}?", x.min(y), x.max(y)),
        _ => format!("{} or {}?", a.title, b.title),
    }
}

/// Files of one title have this in common.
pub fn family(r: &Row) -> String {
    match &r.item.found {
        Some(f) if f.kind.is_series() => job::show_key(f),
        _ => format!("{}|{}", title_of(r), if r.item.info.kind == Kind::Music { r.item.info.album_artist.as_str() } else { "" }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(old: &str, new: &str, f: impl Fn(&mut Info)) -> Row {
        let mut item = job::Item::new(format!("/x/{old}").into(), None);
        f(&mut item.info);
        Row { name: old.into(), shown: new.into(), item: std::sync::Arc::new(item), ..Row::default() }
    }

    #[test]
    fn the_pieces_of_two_names_are_joined() {
        let r = row("saltmarsh.signal.1x03.720p.x264-GRP.mkv", "Saltmarsh Signal (2021)/Season 01/Saltmarsh Signal (2021) - S01E03 - The Drowned Bell.mkv", |i| {
            i.year = Some(2021);
            i.episode_title = "The Drowned Bell".into();
        });
        let j = join(&r);
        let of = |v: &[Part]| v.iter().map(|p| p.text.clone()).collect::<Vec<_>>();
        assert_eq!(of(&j.old), ["saltmarsh.signal", "1x03", "720p", "x264-GRP", ".mkv"]);
        assert_eq!(of(&j.new), ["Saltmarsh Signal", "(2021)", "S01E03", "The Drowned Bell", ".mkv"]);
        assert_eq!(j.old.iter().map(|p| p.to).collect::<Vec<_>>(), [Some(0), Some(2), None, None, Some(4)]);
        assert_eq!(j.new.iter().map(|p| p.to.is_some()).collect::<Vec<_>>(), [true, false, true, false, true]);
        assert_eq!(j.cut, "720p.x264-GRP");
        // What only moves to the folder isn't thrown away, and nothing at all is fine too.
        assert_eq!(join(&row("Lantern (1962).avi", "Lantern (1962)/Lantern.avi", |_| {})).cut, "");
        assert!(join(&row("[].mkv", "", |_| {})).new.is_empty());
    }
}
