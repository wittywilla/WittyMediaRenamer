//! The list of files under their titles, with questions asked right where they belong. Only the lines in sight are drawn,
//! so a hundred thousand files cost no more than thirty.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{self, Align, Color32, CursorIcon, FontId, Galley, Layout, Rect, Response, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use wmr_core::convert::Engine;
use wmr_core::metadata::Mode;
use wmr_core::model::Kind;
use wmr_core::text::size;
use wmr_ui::theme::{Colors, Icon, bold, colors, font, icon};
use wmr_ui::widgets::{Piece, pieces};

use crate::app::{App, Row, Sort, Stand, Tab};
use crate::bars::{files, thousands};
use crate::groups::{Line, last, noun};
use crate::issues::{Act, What, pill};
use crate::subs_page::State;
use crate::table::{middle, number_in, text};
use crate::work::Id;

/// The strip at the right that shows the whole list.
const MAP: f32 = 12.0;
/// Where names begin: the tick stands before them.
const LEFT: f32 = 30.0;
const HEADS: f32 = 20.0;

pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

/// What was worked out for the strip.
#[derive(Default)]
pub struct Map {
    marks: Vec<u8>,
    at: Option<Instant>,
}

impl Map {
    pub fn forget(&mut self) {
        self.at = None;
    }
}

/// A column: where it goes, its heading, and what a press on that sorts by.
struct Col {
    at: Range<f32>,
    name: String,
    by: Option<Sort>,
    right: bool,
}

fn col(at: Range<f32>, name: impl Into<String>, by: Option<Sort>, right: bool) -> Col {
    Col { at, name: name.into(), by, right }
}

/// A tick box: filled when on, with a dash when only some of it is.
/// One that is checked but waits for something is dim.
fn tick(p: &egui::Painter, at: egui::Pos2, n: usize, of: usize, go: bool, k: &Colors) {
    let r = Rect::from_center_size(at, vec2(13.0, 13.0));
    if n == 0 || n == of {
        return icon(p, r, Icon::Tick(n > 0), if n == 0 { k.edge } else if go { k.accent } else { k.faint });
    }
    p.rect_filled(r, 3.0, k.accent);
    p.line_segment([r.center() - vec2(3.0, 0.0), r.center() + vec2(3.0, 0.0)], Stroke::new(1.8, k.on_accent));
}

/// Words in several colors on one line, cut off at a width.
fn runs(ui: &Ui, parts: &[(&str, FontId, Color32)], w: f32, gone: bool) -> Arc<Galley> {
    let mut j = egui::text::LayoutJob::default();
    for (s, f, c) in parts {
        let mut t = egui::TextFormat::simple(f.clone(), *c);
        t.valign = Align::Center;
        t.italics = gone;
        j.append(s, 0.0, t);
    }
    j.break_on_newline = false;
    j.wrap = egui::text::TextWrapping::truncate_at_width(w.max(0.0));
    ui.painter().layout_job(j)
}

fn place(ui: &Ui, x: f32, y: f32, g: Arc<Galley>) -> f32 {
    let w = g.size().x;
    ui.painter().galley(pos2(x, y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
    w
}

/// Where the ending with its dot begins.
fn ending(s: &str) -> usize {
    s.rfind('.').filter(|i| *i > 0 && s.len() - i <= 6).unwrap_or(s.len())
}

impl App {
    /// Whether the window is so small that some columns are left out.
    fn is_tight(w: f32) -> bool {
        w < 760.0
    }

    /// The columns of the page that is open, for a list this wide.
    fn cols(&self, w: f32) -> Vec<Col> {
        let end = w - 8.0;
        let tight = App::is_tight(w);
        let sized = self.lines.size.unwrap_or(!tight || self.tab == Tab::Convert);
        let size = if sized { 70.0 } else { 0.0 };
        let mut out = Vec::new();
        match self.listed() {
            Tab::Rename => {
                let kind = if self.lines.kind { 92.0 } else { 0.0 };
                let issues = if tight { 92.0 } else { 132.0 };
                let room = end - LEFT - 20.0 - issues - size - kind;
                let mid = LEFT + room * self.split.clamp(0.2, 0.8);
                out.push(col(LEFT..mid, "Current name", Some(Sort::Name), false));
                out.push(col(mid + 20.0..end - issues - size - kind, "New name", Some(Sort::New), false));
                out.push(col(end - issues - size - kind..end - size - kind, "Issues", Some(Sort::Stand), false));
                if kind > 0.0 {
                    out.push(col(end - size - kind..end - size, "Type", Some(Sort::Kind), false));
                }
            }
            Tab::Subtitles => {
                let all = self.st.subtitle_wants();
                let most = ((w * 0.5) / 124.0).max(1.0) as usize;
                let n = all.len().clamp(1, most);
                let each = (w * 0.5 / n as f32).min(170.0);
                let from = end - size - each * n as f32;
                out.push(col(LEFT..from, "Video", Some(Sort::Name), false));
                if all.is_empty() {
                    out.push(col(from..from + each, "Subtitles", Some(Sort::New), false));
                }
                for (i, x) in all.iter().take(n).enumerate() {
                    let left = all.len() - n;
                    let name = if i + 1 == n && left > 0 { format!("{} +{left}", x.label()) } else { x.label() };
                    let at = from + each * i as f32;
                    out.push(col(at..at + each, name, (i == 0).then_some(Sort::New), false));
                }
            }
            Tab::Chapters => {
                let from = end - size - (w * 0.42).min(420.0);
                out.push(col(LEFT..from, "Video", Some(Sort::Name), false));
                out.push(col(from..end - size, "Chapters", Some(Sort::New), false));
            }
            _ => {
                let bar = if tight { 0.0 } else { 170.0 };
                let codec = if w < 900.0 { 0.0 } else { 100.0 };
                let mut x = end - 82.0;
                let mut back = vec![col(x..end, "You save", Some(Sort::New), true)];
                x -= 78.0;
                back.push(col(x..x + 78.0, "New size", None, true));
                if bar > 0.0 {
                    x -= bar;
                    back.push(col(x + 14.0..x + bar - 6.0, "New size, compared", None, false));
                }
                x -= size;
                back.push(col(x..x + size, "Size", Some(Sort::Size), true));
                if codec > 0.0 {
                    x -= codec;
                    back.push(col(x..x + codec, "Format", None, false));
                }
                back.push(col(LEFT..x, "Video", Some(Sort::Name), false));
                back.reverse();
                return back;
            }
        }
        if size > 0.0 {
            out.push(col(end - size..end, "Size", Some(Sort::Size), true));
        }
        out
    }

    fn heads(&mut self, ui: &mut Ui, w: f32) {
        let k = colors(ui);
        let (r, back) = ui.allocate_exact_size(vec2(ui.available_width(), HEADS), Sense::click());
        ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, k.line));
        // The tick for all that are shown.
        let picked = self.view.iter().take(2000).filter(|i| self.rows[**i].item.picked).count();
        let of = self.view.len().min(2000);
        let at = r.left_center() + vec2(17.0, 0.0);
        let hit = ui.interact(Rect::from_center_size(at, vec2(22.0, HEADS)), ui.scope_id().with("all"), Sense::click()).on_hover_text("Check or uncheck all files in the list");
        hit.widget_info(|| egui::WidgetInfo::selected(Role::CheckBox, true, of > 0 && picked == of, "All"));
        tick(ui.painter(), at, picked, of.max(1), true, &k);
        if hit.clicked() {
            let ids: BTreeSet<Id> = self.view.iter().map(|i| self.rows[*i].id).collect();
            self.tick_rows(&ids, picked < of);
        }
        let mut cols = self.cols(w);
        if self.listed() == Tab::Rename && self.st.comfortable {
            // Both names stand one over the other.
            cols = vec![col(LEFT..w * 0.6, "Current and new name", Some(Sort::New), false)];
        }
        for c in &cols {
            let b = Rect::from_min_max(pos2(r.left() + c.at.start, r.top()), pos2(r.left() + c.at.end - 4.0, r.bottom()));
            let on = c.by.is_some_and(|b| b == self.sort.0);
            let mut s = c.name.to_uppercase();
            if on {
                s += if self.sort.1 { " ↓" } else { " ↑" };
            }
            let resp = ui.interact(b, ui.scope_id().with(("head", &c.name)), if c.by.is_some() { Sense::click() } else { Sense::hover() });
            let ink = if on || (c.by.is_some() && resp.hovered()) { k.text } else { k.faint };
            let g = text(ui, &s, font(10.5), ink, b.width());
            let x = if c.right { b.right() + 4.0 - g.size().x } else { b.left() };
            place(ui, x, b.center().y, g);
            let Some(by) = c.by else { continue };
            resp.widget_info(|| egui::WidgetInfo::labeled(Role::Button, true, format!("Sort by {}", c.name.to_lowercase())));
            if resp.clicked() {
                // Up, down, then the order they were added in.
                self.sort = match (on, self.sort.1) {
                    (true, false) => (by, true),
                    (true, true) => (Sort::Added, false),
                    _ => (by, false),
                };
                self.dirty = true;
            }
            resp.context_menu(|ui| self.columns(ui));
        }
        back.context_menu(|ui| self.columns(ui));
        if self.listed() != Tab::Rename || self.st.comfortable {
            return;
        }
        // Between the names: how much room each gets.
        let (a, b) = (cols[0].at.start, cols[1].at.end);
        let x = r.left() + cols[0].at.end + 8.0;
        let grip = ui.interact(Rect::from_center_size(pos2(x, r.center().y), vec2(10.0, HEADS)), ui.scope_id().with("split"), Sense::drag());
        if grip.hovered() || grip.dragged() {
            ui.painter().vline(x, r.y_range().shrink(3.0), Stroke::new(1.0, k.accent));
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        if let Some(p) = grip.interact_pointer_pos().filter(|_| grip.dragged()) {
            self.split = ((p.x - r.left() - a - 8.0) / (b - a - 20.0)).clamp(0.2, 0.8);
        }
    }

    /// The whole list of the page that is open.
    pub fn list(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        ui.painter().rect_filled(ui.max_rect(), 0.0, k.bg);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        if self.listed() == Tab::Rename && self.counts.odd > 0 && !self.hide_odd {
            self.odd_strip(ui);
        }
        let whole = ui.available_rect_before_wrap();
        let w = whole.width() - MAP;
        self.heads(ui, w);
        if self.view.is_empty() {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.colored_label(k.dim, "No files match this filter");
                ui.add_space(6.0);
                if ui.button("Show all files").clicked() {
                    self.show_all();
                }
            });
            return;
        }
        // A film goes on only while it is seen.
        if !self.current().is_some_and(|i| self.film_in_list(i) && self.details_open()) {
            self.preview.stop();
        }
        let area = ui.available_rect_before_wrap();
        let small = ui.ctx().content_rect().width() < 1000.0;
        if std::mem::take(&mut self.follow) {
            // A file that was gone to by other means is shown, whatever its title is.
            if let Some(v) = self.cursor.filter(|c| self.groups.on_title != Some(*c)).and_then(|c| self.view_of(c)) {
                let g = self.groups.of(v);
                if !self.groups.is_open(g) {
                    self.groups.set_open(g, true);
                }
            }
            self.groups.chase = 3;
        }
        let mut to = self.settle(small).then_some(self.scrolled);
        let room = area.height();
        if let Some(n) = self.groups.go.take().and_then(|g| self.groups.place(Line::Title(g))) {
            to = Some(self.groups.lines[n].0);
        } else if self.groups.chase > 0 {
            self.groups.chase -= 1;
            ui.ctx().request_repaint();
            if let Some(n) = self.line_now() {
                let (y, h, l) = self.groups.lines[n];
                let below = self.groups.lines.get(n + 1).filter(|l| matches!(l.2, Line::Detail | Line::Ask(_))).map_or(0.0, |l| l.1);
                // The title's own line stays over its files.
                let above = if matches!(l, Line::File(_)) { self.groups.sizes.title } else { 0.0 };
                let end = y + (h + below).min(room);
                if y - above < self.scrolled {
                    to = Some((y - above).max(0.0));
                } else if end > self.scrolled + room {
                    to = Some(end - room);
                }
            }
        }
        let strip = Rect::from_min_max(pos2(area.right() - MAP, area.top()), area.max);
        to = self.map(ui, strip, &k).or(to);
        let list = Rect::from_min_max(area.min, pos2(strip.left(), area.bottom()));
        ui.allocate_rect(area, Sense::hover());
        let mut ui = ui.new_child(UiBuilder::new().id_salt("files").max_rect(list));
        ui.spacing_mut().scroll.floating_allocated_width = 0.0;
        ui.spacing_mut().scroll.floating_width = 0.0;
        ui.style_mut().scroll_animation = egui::style::ScrollAnimation::none();
        // The strip at the right shows that there is more. A faded row can't be read.
        ui.spacing_mut().scroll.fade.strength = 0.0;
        let mut scroll = ScrollArea::vertical().id_salt("files").auto_shrink([false, false]).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        let high = self.groups.high;
        if let Some(y) = to {
            scroll = scroll.vertical_scroll_offset(y.min(high - room).max(0.0));
        }
        let out = scroll.show_viewport(&mut ui, |ui, seen| {
            ui.set_height(high);
            let first = self.groups.lines.partition_point(|l| l.0 + l.1 <= seen.top());
            // Closing one changes the lines: these are the ones that are drawn.
            let lines: Vec<(f32, f32, Line)> = self.groups.lines[first..].iter().take_while(|l| l.0 < seen.bottom()).copied().collect();
            let o = ui.max_rect().min;
            let cols = self.cols(w);
            let mut found = false;
            // The title whose files go on above the edge stays in sight.
            let top = lines.first().and_then(|l| match l.2 {
                Line::File(v) | Line::Ask(v) => Some(self.groups.of(v)),
                _ => None,
            });
            for (y, h, l) in lines {
                let r = Rect::from_min_size(o + vec2(0.0, y), vec2(w, h));
                let v = match l {
                    Line::Title(g) => self.groups.list.get(g).map(|t| t.from),
                    Line::File(v) => Some(v),
                    _ => None,
                };
                if let Some(v) = v.filter(|_| !found) {
                    found = true;
                    self.groups.first = v;
                }
                match l {
                    Line::Title(g) if g < self.groups.list.len() => self.title_line(ui, r, g, "title", &k),
                    Line::Ask(v) => self.ask_line(ui, r, v, &k),
                    Line::File(v) => self.file_line(ui, r, v, &cols, &k),
                    Line::Season(v) => self.season_line(ui, r, v, &k),
                    Line::Detail => self.detail_line_in(ui, r, &k),
                    Line::Title(_) => {}
                }
            }
            if let Some(g) = top.filter(|g| self.groups.headed(*g)) {
                let h = self.groups.sizes.title;
                // The next title pushes it away.
                let next = self.groups.place(Line::Title(g + 1)).map_or(f32::INFINITY, |n| self.groups.lines[n].0 - seen.top());
                let r = Rect::from_min_size(o + vec2(0.0, seen.top() + (next - h).min(0.0)), vec2(w, h));
                let mut over = ui.new_child(UiBuilder::new().id_salt("stuck").max_rect(r));
                self.title_line(&mut over, r, g, "stuck", &k);
            }
        });
        self.scrolled = out.state.clamped_offset().y;
    }

    pub fn show_all(&mut self) {
        (self.filter, self.kind_only, self.from_only, self.part_only, self.dirty) = (Default::default(), None, None, None, true);
        self.groups.only = None;
        self.find.clear();
    }

    /// Whether a line waits for someone, or is a guess, on the page that is open.
    fn wants(&self, r: &Row) -> u8 {
        match self.what(r) {
            Some(w) if w.holds() => 2,
            Some(What::Guess) => 1,
            _ if self.tab == Tab::Convert && matches!(r.conv, Some(Err(_))) => 2,
            _ => 0,
        }
    }

    /// The whole list, however long: what needs someone and where. Gives the place that was pressed.
    fn map(&mut self, ui: &mut Ui, r: Rect, k: &Colors) -> Option<f32> {
        let whole = self.groups.high;
        // Beside a short list each mark stands at its line.
        let high = r.height().min(whole);
        let px = high.max(1.0) as usize;
        // On the other pages lines change without the list being sifted.
        let old = self.map.at.is_none_or(|t| self.listed() != Tab::Rename && t.elapsed().as_millis() > 500);
        if old || self.map.marks.len() != px {
            let mut map = vec![0; px];
            for (y, h, l) in &self.groups.lines {
                let Line::File(v) = l else { continue };
                let w = self.view.get(*v).map_or(0, |i| self.wants(&self.rows[*i]));
                if w > 0 {
                    let a = ((y / whole * high) as usize).min(px - 1);
                    let b = ((((y + h) / whole) * high) as usize).clamp(a + 1, px);
                    map[a..b].iter_mut().for_each(|m| *m = w.max(*m));
                }
            }
            (self.map.marks, self.map.at) = (map, Some(Instant::now()));
        }
        let p = ui.painter();
        let bar = |a: f32, b: f32| Rect::from_min_max(pos2(r.left() + 3.0, r.top() + a), pos2(r.right() - 3.0, r.top() + b));
        let mut at = 0;
        for run in self.map.marks.chunk_by(|a, b| a == b) {
            if run[0] > 0 {
                // A single one in thousands is still seen.
                let long = if run[0] == 2 { run.len().max(3) } else { run.len() };
                p.rect_filled(bar(at as f32, (at + long) as f32), 1.0, if run[0] == 2 { k.warn } else { k.line });
            }
            at += run.len();
        }
        if whole > r.height() {
            let part = |y: f32| y / whole * high;
            let seen = bar(part(self.scrolled), part(self.scrolled + r.height()).max(part(self.scrolled) + 10.0)).expand2(vec2(2.0, 0.0));
            p.rect_filled(seen, 3.0, k.text.gamma_multiply(0.22));
        }
        let resp = ui.interact(r, ui.scope_id().with("map"), Sense::click_and_drag());
        resp.widget_info(|| egui::WidgetInfo::labeled(Role::Button, true, "Map of the list"));
        let at = resp.interact_pointer_pos().filter(|_| resp.clicked() || resp.dragged());
        resp.on_hover_text("The whole list. Amber marks files with issues. Click to go there");
        at.map(|p| ((p.y - r.top()) / high * whole - r.height() / 2.0).clamp(0.0, (whole - r.height()).max(0.0)))
    }

    /// Checks a title, or with Shift all from the last one.
    fn tick_title(&mut self, ui: &Ui, g: usize) {
        let t = self.groups.list[g].clone();
        let from = self.anchor.filter(|_| ui.input(|i| i.modifiers.shift)).and_then(|a| self.view_of(a));
        let ids = match from {
            Some(a) => self.view[a.min(t.from)..=a.max(t.to - 1)].iter().map(|i| self.rows[*i].id).collect(),
            None => self.ids_of(g).into_iter().collect(),
        };
        self.tick_rows(&ids, t.picked < t.len());
        self.anchor = Some(self.rows[self.view[t.from]].id);
    }

    fn title_line(&mut self, ui: &mut Ui, r: Rect, g: usize, salt: &str, k: &Colors) {
        let t = self.groups.list[g].clone();
        let resp = ui.interact(r, ui.scope_id().with((salt, &t.key)), Sense::click());
        let all = self.groups.on_title.is_some() && self.groups.on_title == self.cursor && self.sel.len() >= t.len() && self.view[t.from..t.to].iter().all(|i| self.sel.contains(&self.rows[*i].id));
        if salt == "title" {
            resp.widget_info(|| egui::WidgetInfo::selected(Role::TreeItem, true, all, format!("{} {}, {}", t.title, t.year, t.sub)));
        }
        let p = ui.painter();
        p.rect_filled(r, 0.0, if all { k.sel } else if resp.hovered() { k.raised } else { k.hover });
        p.hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0, k.line));
        if t.look > 0 && self.listed() == Tab::Rename {
            p.rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0.0, k.warn);
        }
        let y = r.center().y;
        let open = self.groups.is_open(g);
        // The triangle; on it the tick for all of its files comes up.
        let box_ = Rect::from_center_size(pos2(r.left() + 17.0, y), vec2(26.0, r.height()));
        let over = resp.hover_pos().is_some_and(|p| box_.contains(p)) || (t.picked > 0 && t.picked < t.len());
        let check = ui.interact(box_, ui.scope_id().with((salt, "tick", &t.key)), Sense::hover());
        if salt == "title" {
            check.widget_info(|| egui::WidgetInfo::selected(Role::CheckBox, true, t.picked == t.len(), format!("Use all of {}", t.title)));
        }
        if over || all {
            tick(ui.painter(), pos2(r.left() + 17.0, y), t.picked, t.len(), true, k);
        } else {
            icon(ui.painter(), Rect::from_center_size(pos2(r.left() + 17.0, y), vec2(10.0, 10.0)), if open { Icon::Open } else { Icon::Shut }, k.dim);
        }
        let mut end = r.right() - 8.0;
        end = self.title_state(ui, Rect::from_min_max(r.min, pos2(end, r.max.y)), g, salt, k) - 12.0;
        let i = self.view[t.from];
        if self.st.logos && end - r.left() > 620.0 && let Some(c) = crate::logos::first(&self.rows[i].item).filter(|c| !self.logos.failed(&c.logo)) {
            let b = Rect::from_min_size(pos2(end - crate::logos::ROOM, r.top() + 2.0), vec2(crate::logos::ROOM, r.height() - 4.0));
            if salt == "title" {
                self.row_logo(ui, b, i, &c);
            }
            end = b.left() - 10.0;
        }
        let high = r.height() - 4.0;
        let mut x = r.left() + LEFT;
        let wide = if t.square() { high } else { high / 1.5 };
        self.cover(ui, Rect::from_min_size(pos2(x, r.top() + 2.5), vec2(wide, high)), i);
        x += 20.0_f32.max(wide + 7.0);
        x += place(ui, x, y, text(ui, &t.title, bold(13.0), k.text, end - x)) + 8.0;
        let mut about: Vec<String> = Vec::new();
        about.extend(Some(t.year.clone()).filter(|y| !y.is_empty()));
        about.push(match t.kind {
            Kind::Episode => "Series".into(),
            k => k.label().to_owned(),
        });
        about.push(files(t.len()));
        x += place(ui, x, y, text(ui, &about.join(" · "), font(12.0), k.dim, end - x)) + 8.0;
        if self.listed() == Tab::Rename && !t.folder.is_empty() && end - x > 60.0 {
            place(ui, x, y, text(ui, &format!("{}/", t.folder), mono(11.0), k.faint, end - x));
        }
        let pos = resp.interact_pointer_pos();
        if resp.clicked() {
            let m = ui.input(|i| i.modifiers);
            if pos.is_some_and(|p| p.x < r.left() + LEFT) {
                // The arrow opens and closes; where a tick shows, that is what is pressed.
                if over || all { self.tick_title(ui, g) }
            } else {
                self.pick_title(g, m.shift, m.command);
            }
            self.follow = salt == "title" && self.groups.on_title.is_some();
        }
        if resp.double_clicked() && pos.is_some_and(|p| p.x >= r.left() + LEFT) {
            self.groups.set_open(g, !open);
        }
        if resp.secondary_clicked() && !all {
            self.pick_title(g, false, false);
        }
        resp.context_menu(|ui| {
            if ui.button(if open { "Close this title" } else { "Open this title" }).clicked() {
                self.groups.set_open(g, !open);
            }
            if ui.button("Close all titles").clicked() {
                self.groups.open_all(false);
            }
            if ui.button("Open all titles").clicked() {
                self.groups.open_all(true);
            }
            ui.separator();
            self.menu(ui, i);
        });
        if salt == "title" {
            resp.on_hover_text(&t.sub);
        }
    }

    /// What there is to say about all files of a title, at the right. Gives where that begins.
    fn title_state(&mut self, ui: &mut Ui, r: Rect, g: usize, salt: &str, k: &Colors) -> f32 {
        let t = self.groups.list[g].clone();
        let y = r.center().y;
        let rename = self.listed() == Tab::Rename;
        if t.look > 0 {
            let all = t.look == t.len() && t.len() > 1;
            let s = match (self.tab, t.look) {
                (Tab::Subtitles, 1) => "1 needs checking".to_owned(),
                (Tab::Subtitles, n) => format!("{} need checking", thousands(n)),
                (Tab::Convert, 1) => "1 needs review".to_owned(),
                (Tab::Convert, n) => format!("{} need review", thousands(n)),
                (_, n) if all => format!("Fix all {}", files(n)),
                (_, 1) => "1 file with an issue".to_owned(),
                (_, n) => format!("{} with issues", files(n)),
            };
            let ink = if all && rename { wmr_ui::theme::on(k.warn) } else { k.warn };
            let g = ui.painter().layout_no_wrap(s.clone(), if rename { bold(12.0) } else { font(12.0) }, ink);
            let b = Rect::from_min_size(pos2(r.right() - g.size().x - 20.0, y - 9.0), vec2(g.size().x + 20.0, 18.0));
            let resp = ui.interact(b, ui.scope_id().with((salt, "fix", &t.key)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::labeled(Role::Button, true, &s));
            if all && rename {
                ui.painter().rect_filled(b, 4.0, k.warn);
            } else if rename {
                if resp.hovered() || resp.has_focus() {
                    ui.painter().rect_filled(b, 4.0, k.ask);
                }
                ui.painter().rect_stroke(b, 4.0, Stroke::new(1.0, k.warn), StrokeKind::Inside);
            }
            ui.painter().galley(b.center() - g.size() / 2.0, g, ink);
            if resp.on_hover_text("Shows the issue and its answers, for all files at once").clicked() {
                let first = self.view[t.from..t.to].iter().copied().find(|i| self.what(&self.rows[*i]).is_some_and(What::holds));
                if let Some(i) = first {
                    self.go_row(self.rows[i].id);
                    self.just_one = false;
                    self.show_details(true);
                }
            }
            return b.left();
        }
        let (s, c) = if rename {
            if t.all(Stand::Right) {
                ("already correct".to_owned(), k.dim)
            } else if t.all(Stand::Done) {
                ("renamed".to_owned(), k.good)
            } else if t.all(Stand::Read) {
                ("not looked up yet".to_owned(), k.dim)
            } else if t.stands.iter().any(|s| s.0 == Stand::Looking) {
                ("looking it up…".to_owned(), k.accent)
            } else if let Some((_, n)) = t.stands.iter().find(|s| s.0 == Stand::Read) {
                (format!("{} guessed", thousands(*n)), k.dim)
            } else {
                ("no issues".to_owned(), k.dim)
            }
        } else {
            self.title_says(g, k)
        };
        let g = text(ui, &s, font(12.0), c, r.width() * 0.5);
        let x = r.right() - g.size().x;
        place(ui, x, y, g);
        x
    }

    fn title_says(&self, g: usize, k: &Colors) -> (String, Color32) {
        let t = &self.groups.list[g];
        let rows = || (t.from..t.to).map(|n| &self.rows[self.view[n]]);
        match self.tab {
            Tab::Convert => {
                let bad = rows().filter(|r| matches!(r.conv, Some(Err(_)))).count();
                let (sum, known, _, real) = App::saved(rows());
                match (bad, known) {
                    (1.., _) => (format!("{} not converted", thousands(bad)), k.bad),
                    (_, 0) => (String::new(), k.faint),
                    _ => (sum.said(real), if sum.saves() < 0.0 { k.warn } else if real { k.good } else { k.dim }),
                }
            }
            Tab::Subtitles => {
                let n = crate::subs_page::tally(rows());
                let l: Vec<String> = [(n.ready, "ready to save"), (n.missing, "not found"), (n.saved, "saved")].iter().filter(|x| x.0 > 0).map(|x| format!("{} {}", thousands(x.0), x.1)).collect();
                (l.join(", "), if n.saved > 0 && n.ready == 0 { k.good } else { k.dim })
            }
            _ => {
                let of = |r: &Row| r.set_note.as_ref().map(Result::is_ok);
                let (good, bad) = (rows().filter(|r| of(r) == Some(true)).count(), rows().filter(|r| of(r) == Some(false)).count());
                match (good, bad) {
                    (0, 0) => (String::new(), k.faint),
                    (g, 0) => (format!("{} found", thousands(g)), k.dim),
                    (g, b) => (format!("{} found, {} not", thousands(g), thousands(b)), k.dim),
                }
            }
        }
    }

    fn season_line(&mut self, ui: &mut Ui, r: Rect, v: usize, k: &Colors) {
        let g = self.groups.of(v);
        let t = &self.groups.list[g];
        let of = |v: usize| self.view.get(v).and_then(|i| self.rows[*i].item.info.season);
        let now = of(v);
        let n = (v..t.to).take_while(|v| of(*v) == now).count();
        ui.painter().rect_filled(r, 0.0, k.hover);
        let s = match now {
            Some(0) => "Specials".to_owned(),
            Some(n) => format!("Season {n}"),
            None => "No season".to_owned(),
        };
        let x = r.left() + 11.0;
        let w = place(ui, x, r.center().y, text(ui, &s, bold(12.5), k.text, 200.0));
        place(ui, x + w + 8.0, r.center().y, text(ui, &files(n), font(12.0), k.dim, 200.0));
    }

    /// The new name: its number is strong, and what the title's line has said already steps back.
    fn new_name(&self, ui: &Ui, row: &Row, headed: bool, size: f32, w: f32, k: &Colors) -> Arc<Galley> {
        let s = last(&row.shown);
        let stand = row.stand();
        let off = !row.item.picked && !matches!(self.what(row), Some(x) if x.holds());
        let (ink, back) = match () {
            () if stand == Stand::Right || off => (k.faint, k.faint),
            () if stand == Stand::Read && !row.ok => (k.dim, k.faint),
            () => (k.text, k.dim),
        };
        let quiet = stand == Stand::Read && !row.ok;
        let strong = |c: Color32| if c == k.text { bold(size) } else { font(size) };
        let end = ending(s);
        let one = ui.painter().layout_no_wrap("n".into(), font(size), ink).size().x;
        let fits = ui.painter().layout_no_wrap(s.to_owned(), font(size), ink).size().x <= w;
        let short;
        // Cut in its middle, so that number and ending stay.
        let (s, end) = if fits {
            (s, end)
        } else {
            short = middle(s, (w / one * 1.04) as usize);
            (&*short, ending(&short))
        };
        let num = number_in(s).filter(|_| row.item.info.kind.is_series());
        let parts: Vec<(&str, FontId, Color32)> = match num {
            Some(n) => vec![
                (&s[..n.start], font(size), if headed { back } else { ink }),
                (&s[n.clone()], strong(ink), ink),
                (&s[n.end..end.max(n.end)], font(size), ink),
                (&s[end.max(n.end)..], font(size), back),
            ],
            None => {
                // Of several versions of a film only what tells them apart is read.
                let title = if headed { s.find(") - ").map_or(0, |i| i + 1) } else { 0 };
                vec![(&s[..title], font(size), back), (&s[title..end.max(title)], if headed && title > 0 { strong(ink) } else { font(size) }, ink), (&s[end.max(title)..], font(size), back)]
            }
        };
        runs(ui, &parts, w, quiet)
    }

    /// The old name in fixed letters: what it shares with the new one is read, the rest steps back.
    fn old_name(&self, ui: &Ui, row: &Row, w: f32, k: &Colors) -> Arc<Galley> {
        let f = mono(11.5);
        let one = ui.painter().layout_no_wrap("0000000000".into(), f.clone(), k.text).size().x / 10.0;
        let s = middle(&row.name, (w / one) as usize);
        let lit = if row.item.picked || self.what(row).is_some() { k.text } else { k.dim };
        if row.shown.is_empty() || row.stand() == Stand::Right {
            return runs(ui, &[(&s, f, if row.stand() == Stand::Right { k.dim } else { lit })], w, false);
        }
        let all = pieces(&s, last(&row.shown)).0;
        let cut = ending(&s);
        let num = number_in(&s);
        let mut at = 0;
        let mut out = Vec::new();
        for (t, p) in &all {
            let r = at..at + t.len();
            at = r.end;
            // Its number is read too, though it is written in another way.
            let kept = *p == Piece::Kept || num.as_ref().is_some_and(|n| n.start >= r.start && n.end <= r.end && r.len() <= n.len() + 2) || r.start >= cut;
            out.push((t.as_str(), f.clone(), if kept { lit } else { k.faint }));
        }
        runs(ui, &out, w, false)
    }

    fn file_line(&mut self, ui: &mut Ui, r: Rect, v: usize, cols: &[Col], k: &Colors) {
        let Some(i) = self.view.get(v).copied().filter(|i| *i < self.rows.len()) else { return };
        let tab = self.listed();
        let row = &self.rows[i];
        let (id, picked) = (row.id, row.item.picked);
        let what = self.what(row);
        let headed = self.groups.only.is_some() || self.groups.headed(self.groups.of(v));
        let resp = ui.interact(r, ui.scope_id().with(("row", id)), Sense::click());
        let on = self.sel.contains(&id);
        resp.widget_info(|| {
            let s = if tab == Tab::Rename { format!("{}, {}: {}", row.name, row.says(), row.shown) } else { format!("{}, {}", row.called(tab), self.tells(row, k, k.faint).0) };
            egui::WidgetInfo::selected(Role::ListItem, true, on, s)
        });
        let p = ui.painter();
        if on || resp.hovered() {
            p.rect_filled(r, 0.0, if on { k.sel } else { k.raised.gamma_multiply(0.6) });
        }
        if what.is_some_and(What::holds) {
            p.rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0.0, if what == Some(What::Clash) || what == Some(What::Failed) { k.bad } else { k.warn });
        }
        if self.cursor == Some(id) && on && self.groups.on_title != Some(id) {
            // Where the keyboard is.
            p.rect_stroke(r.shrink(0.5), 0.0, Stroke::new(1.0, k.edge), StrokeKind::Inside);
        }
        let y = r.center().y;
        let at = pos2(r.left() + 17.0, y);
        let goes = tab != Tab::Rename || !(what.is_some_and(What::holds) || (row.stand() == Stand::Read && !self.guesses_too) || row.stand() == Stand::Right);
        tick(p, at, usize::from(picked), 1, goes, k);
        let box_ = ui.interact(Rect::from_center_size(at, vec2(22.0, 20.0)), ui.scope_id().with(("tick", id)), Sense::hover());
        box_.widget_info(|| egui::WidgetInfo::selected(Role::CheckBox, true, picked, format!("Use {}", row.name)));
        let mut open = false;
        match tab {
            Tab::Rename if self.st.comfortable => open = self.roomy(ui, r, v, i, what, k),
            Tab::Rename => {
                let c = &cols[0].at;
                place(ui, r.left() + c.start, y, self.old_name(ui, row, c.end - c.start - 8.0, k));
                let c = &cols[1].at;
                let room = c.end - c.start - 10.0;
                let x = r.left() + c.start;
                let same = row.stand() == Stand::Right;
                if row.shown.is_empty() {
                    if same || row.to.is_some() {
                        place(ui, x, y, text(ui, &row.says(), font(12.5), k.dim, room));
                    }
                } else {
                    if same {
                        place(ui, x - 16.0, y, text(ui, "=", font(12.0), k.faint, 12.0));
                    } else {
                        icon(ui.painter(), Rect::from_center_size(pos2(x - 12.0, y), vec2(9.0, 9.0)), Icon::To, k.dim);
                    }
                    place(ui, x, y, self.new_name(ui, row, headed, 13.0, room, k));
                }
                let c = &cols[2].at;
                open = self.issue_cell(ui, Rect::from_min_max(pos2(x + room + 8.0, r.top()), pos2(r.left() + c.end, r.bottom())), i, what, resp.hovered() || on, false, k);
                let faint = if on { k.dim } else { k.faint };
                if let Some(c) = cols.iter().find(|c| c.name == "Type") {
                    place(ui, r.left() + c.at.start, y, text(ui, row_kind(&self.rows[i]), font(12.0), faint, 88.0));
                }
                if let Some(c) = cols.iter().find(|c| c.name == "Size") {
                    let g = text(ui, &size(self.rows[i].item.size), mono(11.0), faint, 70.0);
                    place(ui, r.left() + c.at.end - g.size().x, y, g);
                }
            }
            _ => self.other_cells(ui, r, i, cols, headed, k),
        }
        if open {
            if !on || self.cursor != Some(id) {
                self.pick(v, false, false);
            }
            self.groups.on_title = None;
            let was = self.details_open() && on;
            self.show_details(!was || self.st.layout != wmr_core::settings::Layout::Row);
            return;
        }
        let pos = resp.interact_pointer_pos();
        if resp.clicked() {
            if pos.is_some_and(|p| p.x < r.left() + LEFT - 2.0) {
                // With Shift all from the last one, as when selecting.
                let from = self.anchor.filter(|_| ui.input(|i| i.modifiers.shift)).and_then(|a| self.view_of(a));
                let ids = match from {
                    Some(a) => self.view[a.min(v)..=a.max(v)].iter().map(|i| self.rows[*i].id).collect(),
                    None if on => self.sel.clone(),
                    None => [id].into(),
                };
                self.tick_rows(&ids, !picked);
                self.anchor = Some(id);
            } else {
                let m = ui.input(|i| i.modifiers);
                self.pick(v, m.shift, m.command);
                self.groups.on_title = None;
            }
        }
        if resp.double_clicked() {
            self.play();
        }
        if resp.secondary_clicked() && !on {
            self.pick(v, false, false);
            self.groups.on_title = None;
        }
        resp.context_menu(|ui| self.menu(ui, i));
        let says = self.tells_all(&self.rows[i]);
        resp.on_hover_ui(|ui| crate::table::tip(ui, &self.rows[i], &says));
    }

    /// How many issues a file has, or a way to its details. True when that was pressed.
    #[allow(clippy::too_many_arguments)]
    fn issue_cell(&self, ui: &mut Ui, r: Rect, i: usize, what: Option<What>, near: bool, right: bool, k: &Colors) -> bool {
        let row = &self.rows[i];
        let (s, c) = match (what, row.stand()) {
            (Some(What::Guess), _) if !row.ok => ("Guessed", k.dim),
            (Some(w), _) if w.holds() || w == What::Info => ("1 issue", k.warn),
            (_, Stand::Done) => ("Renamed", k.good),
            (_, Stand::Looking) => ("Looking it up", k.accent),
            (_, Stand::Right) => ("Correct", k.faint),
            _ if row.leave => ("Not renamed", k.dim),
            _ => ("Edit", if near { k.dim } else { k.faint }),
        };
        let g = ui.painter().layout_no_wrap(s.to_owned(), font(12.0), c);
        let w = g.size().x + 16.0;
        let x = if right { r.right() - w } else { r.left() };
        let b = Rect::from_min_size(pos2(x, r.center().y - 9.0), vec2(w, 18.0));
        let resp = ui.interact(b, ui.scope_id().with(("issue", row.id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        resp.widget_info(|| egui::WidgetInfo::labeled(Role::Button, true, format!("{s}: {}", row.name)));
        if resp.hovered() || resp.has_focus() || (c == k.warn && near) {
            ui.painter().rect_stroke(b, 4.0, Stroke::new(1.0, if c == k.warn { k.warn } else { k.edge }), StrokeKind::Inside);
        }
        ui.painter().galley(b.center() - g.size() / 2.0, g, c);
        resp.on_hover_text("Issues and details of this file (D)").clicked()
    }

    /// A file with its poster, the old name crossed out over the new one, and what is saved with it.
    fn roomy(&mut self, ui: &mut Ui, r: Rect, v: usize, i: usize, what: Option<What>, k: &Colors) -> bool {
        ui.painter().hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0, k.line));
        let y = r.center().y;
        let high = r.height() - 12.0;
        let square = matches!(self.rows[i].item.info.kind, Kind::Music | Kind::Audiobook);
        let wide = high / 1.5;
        let art = if square { vec2(wide, wide) } else { vec2(wide, high) };
        self.cover(ui, Rect::from_center_size(pos2(r.left() + LEFT + 6.0 + wide / 2.0, y), art), i);
        let row = &self.rows[i];
        let x = r.left() + LEFT + wide + 18.0;
        let mut end = r.right() - 10.0;
        let tight = App::is_tight(r.width());
        let waits = what.is_some_and(What::holds);
        // What is saved beside or inside it.
        if !tight && !waits && !matches!(row.stand(), Stand::Right | Stand::Done) && self.st.metadata != Mode::None {
            let kind = row.item.info.kind;
            let ext = match kind {
                Kind::Music | Kind::Audiobook => ".wittyaudio",
                Kind::Game => ".wittyplay",
                _ => ".wittyinfo",
            };
            let chip = if self.st.metadata == Mode::Standard { "+ info files".to_owned() } else { format!("+ {ext}") };
            let g = ui.painter().layout_no_wrap(chip, mono(11.0), k.dim);
            let b = Rect::from_min_size(pos2(end - g.size().x - 12.0, y - 19.0), vec2(g.size().x + 12.0, 17.0));
            ui.painter().rect_filled(b, 3.0, k.raised);
            ui.painter().galley(b.center() - g.size() / 2.0, g, k.dim);
            let mut has = Vec::new();
            if self.st.artwork {
                has.push(match kind { Kind::Music | Kind::Audiobook => "cover art", Kind::Game => "box art", _ => "poster" });
            }
            if self.st.story {
                has.push(match kind { Kind::Music | Kind::Audiobook => "tags", Kind::Game => "game info", _ => "plot" });
            }
            let video = crate::subs_page::is_video(row);
            if video && self.st.also_subtitles && !self.st.subtitle_languages.is_empty() {
                has.push("subtitles");
            }
            if video && self.st.also_chapters && self.chapters_fit() {
                has.push("chapters");
            }
            let g = text(ui, &has.join(", "), font(11.5), k.faint, 260.0);
            let w = g.size().x;
            place(ui, end - w, y + 10.0, g);
            end = (end - w).min(b.left()) - 12.0;
        }
        let cell = Rect::from_min_max(pos2(end - 110.0, r.top()), pos2(end, r.bottom()));
        let hit = self.issue_cell(ui, cell, i, what, waits, true, k);
        end = cell.left() - 8.0;
        let row = &self.rows[i];
        let old = text(ui, &row.name, mono(11.5), k.faint, end - x);
        let w = old.size().x;
        place(ui, x, y - 10.0, old);
        if !row.shown.is_empty() && row.stand() != Stand::Right {
            ui.painter().hline(x..=x + w, y - 9.5, Stroke::new(1.0, k.faint));
        }
        let ask = what == Some(What::Matches);
        let s = if ask { format!("Which {} is this?", noun(row.item.info.kind, true)) } else if row.shown.is_empty() { row.says() } else { last(&row.shown).to_owned() };
        let c = if ask { k.warn } else if row.stand() == Stand::Right || !row.item.picked { k.dim } else { k.text };
        let _ = v;
        place(ui, x, y + 9.0, text(ui, &s, bold(15.0), c, end - x));
        hit
    }

    /// What the pages for subtitles, chapters and conversion say about a file.
    fn other_cells(&mut self, ui: &mut Ui, r: Rect, i: usize, cols: &[Col], headed: bool, k: &Colors) {
        let y = r.center().y;
        let row = &self.rows[i];
        let name = row.item.name();
        let c = &cols[0].at;
        let mut x = r.left() + c.start;
        let room = r.left() + c.end - 12.0;
        if self.st.comfortable {
            let high = r.height() - 12.0;
            self.cover(ui, Rect::from_min_size(pos2(x + 6.0, r.top() + 6.0), vec2(high / 1.5, high)), i);
            x += high / 1.5 + 18.0;
        }
        let row = &self.rows[i];
        let ink = if row.item.picked { k.text } else { k.dim };
        let end = ending(&name);
        let num = number_in(&name).filter(|_| row.item.info.kind.is_series());
        let split = num.as_ref().map_or(0, |n| if headed { n.start } else { 0 });
        let g = runs(ui, &[(&name[..split], font(13.0), k.dim), (&name[split..end.max(split)], font(13.0), ink), (&name[end.max(split)..], font(13.0), k.dim)], room - x, false);
        place(ui, x, y, g);
        let put = |c: &Col, s: &str, f: FontId, ink: Color32| {
            let g = text(ui, s, f, ink, c.at.end - c.at.start - if c.right { 0.0 } else { 8.0 });
            place(ui, if c.right { r.left() + c.at.end - g.size().x } else { r.left() + c.at.start }, y, g);
        };
        let of = |n: &str| cols.iter().find(|c| c.name == n);
        if let Some(c) = of("Size") {
            put(c, &size(row.item.size), mono(11.0), k.faint);
        }
        match self.tab {
            Tab::Subtitles => {
                let langs = &cols[1..cols.len() - usize::from(of("Size").is_some())];
                if row.slots.is_empty() {
                    let (s, c, _) = self.tells(row, k, k.faint);
                    if let Some(first) = langs.first() {
                        put(first, &s, font(12.0), c);
                    }
                    return;
                }
                let wants = self.st.subtitle_wants();
                for (c, w) in langs.iter().zip(&wants) {
                    let Some(s) = row.slots.iter().find(|s| s.want == *w) else { continue };
                    let (t, ink) = match &s.state {
                        State::Has(_) => ("Already have it", k.faint),
                        State::Saved(_) => ("Saved", k.good),
                        State::Missing(_) => ("Not found", k.faint),
                        State::Got(_) if s.take => ("Ready to save", k.text),
                        State::Got(_) => ("Needs checking", k.warn),
                    };
                    put(c, t, font(12.0), ink);
                }
            }
            Tab::Chapters => {
                let (s, c, _) = self.tells(row, k, k.faint);
                put(&cols[1], &s, font(12.0), c);
            }
            _ => {
                let engine = self.presets.get(self.preset).map(|p| p.engine);
                if let (Some(c), Some((_, Ok(m)))) = (of("Format"), &row.meas) {
                    put(c, &codec(&m.codec), font(12.0), k.dim);
                }
                let sizes = row.real.filter(|_| row.conv == Some(Ok(1.0))).or(row.est.as_ref().and_then(|e| e.as_ref().ok()).copied());
                let done = row.conv == Some(Ok(1.0));
                let bar = of("New size, compared");
                let track = |f: f32, c: Color32| {
                    if let Some(b) = bar {
                        let b = Rect::from_min_size(pos2(r.left() + b.at.start, y - 3.0), vec2(b.at.end - b.at.start, 6.0));
                        ui.painter().rect_filled(b, 3.0, k.raised);
                        ui.painter().rect_filled(Rect::from_min_size(b.min, vec2(b.width() * f.clamp(0.0, 1.0), 6.0)), 3.0, c);
                    }
                };
                let last = cols.last();
                let said = bar.or(last);
                match (&row.conv, sizes) {
                    (Some(Err(e)), _) => drop(said.map(|c| place(ui, r.left() + c.at.start, y, text(ui, e, font(12.0), k.bad, r.right() - r.left() - c.at.start - 8.0)))),
                    (Some(Ok(f)), _) if *f < 1.0 => {
                        track(*f, k.accent);
                        if let Some(c) = last {
                            put(c, &format!("{:.0}%", f * 100.0), mono(11.0), k.text);
                        }
                    }
                    (_, Some(s)) if s.saves() >= 2.5 || done => {
                        track((s.after as f64 / s.before.max(1) as f64) as f32, if done { k.good } else { k.accent });
                        if let Some(c) = of("New size") {
                            put(c, &size(s.after), mono(11.0), if done { k.good } else { k.text });
                        }
                        if let Some(c) = last {
                            put(c, &if s.after > s.before { format!("+ {}", size(s.after - s.before)) } else { format!("− {}", size(s.before - s.after)) }, mono(11.0), if done { k.good } else { k.dim });
                        }
                    }
                    (_, Some(s)) => drop(said.map(|c| put(c, if s.saves() < -2.5 { "would get larger" } else { "already small" }, font(12.0), k.faint))),
                    _ => {
                        let s = match (&row.est, self.saving.over) {
                            (Some(Err(_)), _) if engine == Some(Engine::HandBrake) => "size not known",
                            (Some(Err(_)), _) | (None, true) => "–",
                            _ => "Measuring…",
                        };
                        if let Some(c) = said {
                            put(c, s, font(12.0), k.faint);
                        }
                    }
                }
            }
        }
    }

    /// A question about one file or a whole title, with its answers in the same line.
    fn ask_line(&mut self, ui: &mut Ui, r: Rect, v: usize, k: &Colors) {
        let Some(i) = self.view.get(v).copied() else { return };
        let Some(q) = self.issue(i) else { return };
        let ids = self.alike(i);
        let free = !self.held_up() || q.what == What::Sync;
        let mut act = None;
        let tall = r.height() > 60.0;
        let mut r = r;
        if self.st.comfortable {
            r = Rect::from_min_max(r.min + vec2(LEFT + 6.0, 1.0), r.max - vec2(10.0, 4.0));
        }
        let back = ui.interact(r, ui.scope_id().with(("ask", self.rows[i].id)), Sense::click());
        let p = ui.painter();
        p.rect_filled(r, if self.st.comfortable { 6.0 } else { 0.0 }, k.ask);
        if self.st.comfortable {
            p.rect_stroke(r, 6.0, Stroke::new(1.0, k.warn), StrokeKind::Inside);
        } else {
            p.rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0.0, k.warn);
        }
        let y = if tall { r.top() + 15.0 } else { r.center().y };
        let mut x = r.left() + if self.st.comfortable { 12.0 } else { LEFT };
        if !self.st.comfortable {
            place(ui, r.left() + 14.0, y, text(ui, "?", bold(12.5), k.warn, 12.0));
        }
        x += place(ui, x, y, text(ui, &q.head, bold(12.5), k.warn, r.width() * 0.4)) + 10.0;
        let end = r.right() - 10.0;
        let mut why = q.why.clone();
        if ids.len() > 1 {
            why = format!("Your answer applies to all {}. {why}", files(ids.len()));
        }
        if tall {
            place(ui, x, y, text(ui, &why, font(12.0), k.dim, end - x));
            let cards: Vec<&crate::issues::Answer> = q.answers.iter().filter(|a| matches!(a.act, Act::Take(_))).collect();
            let other = 150.0;
            let from = r.left() + 12.0;
            let n = cards.len().min((((end - from - other) / 216.0) as usize).max(1));
            let w = ((end - from - other) / n as f32 - 8.0).min(360.0);
            for (at, a) in cards.into_iter().take(n).enumerate() {
                let Act::Take(f) = &a.act else { continue };
                let b = Rect::from_min_max(pos2(from + at as f32 * (w + 8.0), r.top() + 28.0), pos2(from + at as f32 * (w + 8.0) + w, r.bottom() - 7.0));
                ui.painter().rect_stroke(b, 6.0, Stroke::new(1.0, k.edge), StrokeKind::Inside);
                if self.candidate(ui, b.shrink(1.0), &self.rows[i].id.to_string(), f, free, k.bg) {
                    act = Some(a.act.clone());
                }
            }
            let b = Rect::from_min_max(pos2(from + n as f32 * (w + 8.0), r.top() + 28.0), pos2(end, r.bottom() - 7.0));
            let mut c = ui.new_child(UiBuilder::new().id_salt(("neither", self.rows[i].id)).max_rect(b).layout(Layout::top_down(Align::Min)));
            c.spacing_mut().item_spacing.y = 5.0;
            if c.add_enabled(free, egui::Button::new("Neither: search again")).clicked() {
                act = Some(Act::Words);
            }
            if c.button("More choices").clicked() {
                self.go_row(self.rows[i].id);
                self.show_details(true);
            }
        } else {
            let n = q.answers.len().max(1) as f32;
            let most = ((end - x) / n - 6.0).clamp(80.0, 280.0);
            for (n, a) in q.answers.iter().enumerate() {
                if x + 60.0 > end {
                    break;
                }
                let (to, resp) = pill(ui, pos2(x, y), n + 1, &a.text, most.min(end - x), free, k);
                x = to + 8.0;
                if free && resp.on_hover_text(if a.gives.is_empty() { &q.why } else { &a.gives }).clicked() {
                    act = Some(a.act.clone());
                }
            }
            let link = match q.what {
                What::Sync if self.preview.has_player() => "Play with subtitles",
                What::Copy => "Compare them",
                _ => "",
            };
            if !link.is_empty() && end - x > 130.0 {
                let g = text(ui, link, font(12.0), k.text, end - x);
                let b = Rect::from_min_size(pos2(x, y - 9.0), vec2(g.size().x, 18.0));
                let resp = ui.interact(b, ui.scope_id().with(("look", self.rows[i].id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                resp.widget_info(|| egui::WidgetInfo::labeled(Role::Button, true, link));
                if resp.hovered() || resp.has_focus() {
                    ui.painter().hline(b.x_range(), b.bottom() - 2.0, Stroke::new(1.0, k.text));
                }
                x += place(ui, x, y, g) + 12.0;
                if resp.clicked() {
                    self.go_row(self.rows[i].id);
                    self.show_details(true);
                    if q.what == What::Sync && let Some(n) = self.rows[i].slots.iter().position(crate::subs_page::Slot::waits) {
                        self.watch_slot(i, n);
                    }
                }
            }
            if end - x > 70.0 {
                place(ui, x, y, text(ui, &why, font(12.0), k.dim, end - x));
            }
        }
        if let Some(act) = act {
            self.act(i, &act, &ids);
        } else if back.on_hover_text(why).clicked() {
            self.go_row(self.rows[i].id);
            self.show_details(true);
        }
    }

    /// Issues and details of the file above, unfolded in the list.
    fn detail_line_in(&mut self, ui: &mut Ui, r: Rect, k: &Colors) {
        let Some(i) = self.current() else { return };
        ui.painter().rect_filled(r, 0.0, k.hover);
        ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0.0, k.accent);
        wmr_ui::tour::put(ui.ctx(), "details", r.intersect(ui.clip_rect()));
        let inner = Rect::from_min_max(r.min + vec2(LEFT, 6.0), pos2(r.right() - 12.0, f32::INFINITY));
        let mut ui = ui.new_child(UiBuilder::new().id_salt(("detail", self.rows[i].id)).max_rect(inner).layout(Layout::top_down(Align::Min)));
        self.details_wide(&mut ui, i, k);
        let high = (ui.min_rect().bottom() - r.top() + 10.0).ceil();
        if (high - self.groups.detail_high).abs() > 0.5 {
            self.groups.detail_high = high;
            self.groups.lay();
            ui.ctx().request_repaint();
        }
    }

    /// The titles at the left: those with issues first, then all others.
    pub fn titles_list(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        ui.painter().rect_filled(ui.max_rect().expand(8.0), 0.0, k.hover);
        ui.spacing_mut().item_spacing.y = 0.0;
        let h = if self.st.comfortable { 40.0 } else { 24.0 };
        let (ask, rest): (Vec<usize>, Vec<usize>) = (0..self.groups.titles.len()).partition(|g| self.groups.titles[*g].look > 0);
        enum L {
            All,
            Head(String),
            Title(usize),
        }
        let titles = |n: usize| format!("{} title{}", thousands(n), if n == 1 { "" } else { "s" });
        let mut lines = vec![L::All];
        if !ask.is_empty() {
            lines.push(L::Head(format!("NEEDS YOUR ANSWER · {}", titles(ask.len()).to_uppercase())));
        }
        let both = !ask.is_empty();
        lines.extend(ask.into_iter().map(L::Title));
        if both && !rest.is_empty() {
            lines.push(L::Head(format!("ALL OTHER TITLES · {}", titles(rest.len()).to_uppercase())));
        }
        lines.extend(rest.into_iter().map(L::Title));
        let count: usize = self.groups.titles.iter().map(crate::groups::Group::len).sum();
        let mut go = None;
        ScrollArea::vertical().id_salt("titles").auto_shrink([false, false]).show_rows(ui, h, lines.len(), |ui, range| {
            for l in &lines[range] {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
                let y = r.center().y;
                let (name, n, on) = match l {
                    L::Head(s) => {
                        place(ui, r.left() + 8.0, y + 2.0, text(ui, s, font(10.5), k.faint, r.width() - 12.0));
                        continue;
                    }
                    L::All => ("All titles".to_owned(), files(count), self.groups.only.is_none()),
                    L::Title(g) => {
                        let t = &self.groups.titles[*g];
                        (t.title.clone(), thousands(t.len()), self.groups.only.as_ref() == Some(&t.key))
                    }
                };
                resp.widget_info(|| egui::WidgetInfo::selected(Role::ListItem, true, on, format!("{name}, {n}")));
                if on || resp.hovered() {
                    ui.painter().rect_filled(r, 4.0, if on { k.sel } else { k.raised });
                }
                let mut x = r.left() + 8.0;
                let g = text(ui, &n, font(12.0), k.dim, 90.0);
                let end = r.right() - 8.0 - g.size().x;
                place(ui, end, y, g);
                if let L::Title(g) = l {
                    let t = self.groups.titles[*g].clone();
                    let art = if self.st.comfortable { vec2(22.0, 33.0) } else { vec2(13.0, 19.0) };
                    crate::covers::cover(self, ui, Rect::from_min_size(pos2(x, y - art.y / 2.0), art), &t.title, &t.poster);
                    x += art.x + 8.0;
                    x += place(ui, x, y, text(ui, &t.title, if on { bold(13.0) } else { font(13.0) }, k.text, end - x - 8.0)) + 6.0;
                    if end - x > 34.0 {
                        place(ui, x, y, text(ui, &t.year, font(12.0), k.faint, end - x - 6.0));
                    }
                    if resp.clicked() {
                        go = Some(Some(t.key));
                    }
                } else {
                    place(ui, x, y, text(ui, &name, bold(13.0), k.text, end - x - 8.0));
                    if resp.clicked() {
                        go = Some(None);
                    }
                }
            }
        });
        if let Some(to) = go {
            self.groups.only = to;
            self.sel.clear();
            self.cursor = None;
            self.scrolled = 0.0;
            self.sift();
            if !self.view.is_empty() {
                self.pick(0, false, false);
            }
            self.groups.on_title = None;
            self.follow = true;
        }
    }

    /// Over the files of the one title that is shown.
    pub fn title_head(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        if self.groups.only.is_none() {
            return;
        }
        let Some(t) = self.groups.list.first().cloned() else { return };
        let i = self.view[t.from];
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(if t.square() { 60.0 } else { 40.0 }, 60.0), Sense::hover());
            crate::covers::cover(self, ui, r, &t.title, &t.poster);
            ui.add_space(6.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Edit match and details").clicked() {
                    self.pick_title(0, false, false);
                    self.show_details(true);
                }
                if ui.button("Play").clicked() {
                    self.pick(self.view.iter().position(|x| *x == i).unwrap_or(0), false, false);
                    self.play();
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.add_space(8.0);
                    ui.spacing_mut().item_spacing.y = 3.0;
                    let g = runs(ui, &[(&t.title, bold(18.0), k.text), ("  ", font(18.0), k.dim), (&t.year, font(16.0), k.dim)], ui.available_width(), false);
                    ui.label(g);
                    let from = self.rows[i].item.found.as_ref().map(|f| format!(" · matched on {}", f.source.label())).unwrap_or_default();
                    wmr_ui::widgets::cut(ui, egui::RichText::new(format!("{}{from}", t.sub)).size(12.5).color(k.dim));
                });
            });
        });
        ui.add_space(4.0);
    }
}

fn row_kind(r: &Row) -> &'static str {
    r.item.info.kind.label()
}

/// How a person writes a video format.
fn codec(s: &str) -> String {
    match s {
        "h264" => "H.264".into(),
        "hevc" => "HEVC".into(),
        "av1" => "AV1".into(),
        "mpeg2video" => "MPEG-2".into(),
        "mpeg4" => "MPEG-4 (old)".into(),
        _ => s.to_uppercase(),
    }
}

/// A plain response to something that opens more.
pub fn quiet_link(ui: &mut Ui, s: &str) -> Response {
    let k = colors(ui);
    ui.add(egui::Label::new(egui::RichText::new(s).size(11.5).color(k.text).underline()).sense(Sense::click())).on_hover_cursor(CursorIcon::PointingHand)
}
