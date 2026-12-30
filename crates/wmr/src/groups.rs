//! The list by title: files under their show, film or album. It stands on the same `view` as the plain list, put in
//! the order of the titles, so selecting, ticking and every key mean the same in both.

use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};

use eframe::egui::{self, Align, Align2, Color32, Key, Layout, Modifiers as M, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use wmr_core::job;
use wmr_core::model::Kind;
use wmr_ui::theme::{Colors, Icon, bold, colors, font, icon};
use wmr_ui::widgets::named;

use crate::app::{App, Row, Sort, Stand, Tab};
use crate::bars::{files, thousands};
use crate::table::{H, mark, text};
use crate::work::Id;

const TITLE: f32 = 35.0;
const ASK: f32 = 30.0;

#[derive(Clone, Default)]
pub struct Group {
    key: String,
    title: String,
    year: String,
    sub: String,
    kind: Kind,
    /// Its files, as places in the view.
    pub from: usize,
    pub to: usize,
    picked: usize,
    ready: usize,
    /// Not looked up yet: named by the old name.
    read: usize,
    look: usize,
    done: usize,
    /// A file whose question can be answered for the title.
    ask: Option<Id>,
    show: Option<String>,
}

impl Group {
    fn len(&self) -> usize {
        self.to - self.from
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Line {
    Title(usize),
    Ask(usize),
    /// A place in the view.
    File(usize),
}

impl Line {
    fn height(self) -> f32 {
        match self {
            Line::Title(_) => TITLE,
            Line::Ask(_) => ASK,
            Line::File(_) => H,
        }
    }
}

#[derive(Default)]
pub struct Groups {
    pub list: Vec<Group>,
    /// Opened or closed by a person.
    open: HashMap<String, bool>,
    lines: Vec<(f32, Line)>,
    high: f32,
    /// Whether questions are asked in the list.
    asking: bool,
    /// The current file stands for its whole title.
    pub on_title: Option<Id>,
    /// The list was scrolled once more, after its height was known.
    twice: bool,
}

impl Groups {
    pub fn is_open(&self, g: usize) -> bool {
        let t = &self.list[g];
        // One title alone has nothing to be closed for.
        t.len() > 1 && self.open.get(&t.key).copied().unwrap_or(self.list.len() == 1)
    }

    /// The title of a place in the view.
    fn of(&self, at: usize) -> usize {
        self.list.partition_point(|g| g.to <= at).min(self.list.len().saturating_sub(1))
    }

    fn lay(&mut self) {
        let mut lines = Vec::new();
        let mut y = 0.0;
        let mut put = |l: Line| {
            lines.push((y, l));
            y += l.height();
        };
        for (g, t) in self.list.iter().enumerate() {
            put(Line::Title(g));
            if self.asking && t.ask.is_some() {
                put(Line::Ask(g));
            }
            if self.is_open(g) {
                (t.from..t.to).for_each(|n| put(Line::File(n)));
            }
        }
        (self.lines, self.high) = (lines, y);
    }

    fn set_open(&mut self, g: usize, on: bool) {
        self.open.insert(self.list[g].key.clone(), on);
        self.lay();
    }
}

fn key_of(r: &Row) -> String {
    let i = &r.item.info;
    match (&r.item.found, i.kind) {
        (_, Kind::Music) if !i.album.is_empty() => {
            let who = if i.album_artist.is_empty() { &i.artist } else { &i.album_artist };
            format!("music|{}|{}", who.to_lowercase(), i.album.to_lowercase())
        }
        (_, Kind::Creator) if !i.channel.is_empty() => format!("channel|{}", i.channel.to_lowercase()),
        (Some(f), Kind::Episode | Kind::Anime | Kind::Movie) => job::show_key(f),
        _ => job::lookup_key(i),
    }
}

fn first_of(r: &Row, key: String, from: usize) -> Group {
    let i = &r.item.info;
    let title = match i.kind {
        Kind::Music if !i.album.is_empty() => &i.album,
        Kind::Creator if !i.channel.is_empty() => &i.channel,
        _ => &i.title,
    };
    Group {
        key,
        title: if title.is_empty() { r.name.clone() } else { title.clone() },
        year: if i.kind == Kind::Creator { String::new() } else { i.year.map(|y| y.to_string()).unwrap_or_default() },
        kind: i.kind,
        from,
        show: r.item.found.as_ref().filter(|f| f.kind.is_series()).map(job::show_key),
        ..Group::default()
    }
}

/// A small picture made of the title itself: the same one every time.
fn tile(p: &egui::Painter, r: Rect, title: &str) {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    title.hash(&mut h);
    let hue = (h.finish() % 360) as f32 / 360.0;
    p.rect_filled(r, 3.0, Color32::from(egui::epaint::Hsva::new(hue, 0.62, 0.13, 1.0)));
    let s: String = title.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).take(2).filter_map(|w| w.chars().next()).flat_map(char::to_uppercase).collect();
    p.text(r.center(), Align2::CENTER_CENTER, s, bold(r.height() * 0.44), Color32::from_gray(235));
}

/// A tick that can also say "some of them".
fn tick(p: &egui::Painter, r: Rect, n: usize, of: usize, k: &Colors) {
    if n == 0 || n == of {
        return icon(p, r, Icon::Tick(n > 0), if n > 0 { k.accent } else { k.faint });
    }
    p.rect_filled(r, 3.0, k.accent);
    p.line_segment([r.center() - vec2(3.5, 0.0), r.center() + vec2(3.5, 0.0)], Stroke::new(1.8, Color32::WHITE));
}

impl App {
    /// Puts the view in the order of its titles.
    pub fn gather(&mut self) {
        let mut at: HashMap<String, usize> = HashMap::new();
        let mut list: Vec<(Group, Vec<usize>)> = Vec::new();
        for &i in &self.view {
            let r = &self.rows[i];
            let key = key_of(r);
            let g = *at.entry(key).or_insert_with_key(|key| {
                list.push((first_of(r, key.clone(), 0), Vec::new()));
                list.len() - 1
            });
            let (t, all) = &mut list[g];
            all.push(i);
            let s = r.stand();
            t.picked += usize::from(r.item.picked);
            t.ready += usize::from(s == Stand::Ready);
            t.read += usize::from(s == Stand::Read);
            t.done += usize::from(s == Stand::Done);
            t.look += usize::from(s < Stand::Looking);
            if t.ask.is_none() && (s == Stand::Doubt || (s == Stand::Choose && !r.cands.is_empty())) {
                t.ask = Some(r.id);
            }
        }
        self.view.clear();
        let mut out = Vec::with_capacity(list.len());
        for (mut t, all) in list {
            let r = &self.rows[all[0]];
            t.from = self.view.len();
            t.sub = if all.len() == 1 {
                r.name.clone()
            } else {
                let who = if t.kind == Kind::Music { r.item.info.artist.as_str() } else { r.item.found.as_ref().map_or("", |f| f.source.label()) };
                format!("{} · {}{}{who}", t.kind.label(), files(all.len()), if who.is_empty() { "" } else { " · " })
            };
            self.view.extend(all);
            t.to = self.view.len();
            out.push(t);
        }
        self.groups.list = out;
        self.groups.asking = self.tab == Tab::Rename;
        self.groups.lay();
    }

    fn ids_of(&self, g: usize) -> Vec<Id> {
        let t = &self.groups.list[g];
        self.view[t.from..t.to].iter().map(|i| self.rows[*i].id).collect()
    }

    /// Selects a whole title.
    pub fn pick_title(&mut self, g: usize, range: bool, toggle: bool) {
        let ids = self.ids_of(g);
        let first = ids[0];
        let began = self.anchor.filter(|_| range).and_then(|a| self.view.iter().position(|i| self.rows[*i].id == a));
        if let Some(a) = began {
            let (mut lo, mut hi) = (a.min(self.groups.list[g].from), a.max(self.groups.list[g].to - 1));
            let b = self.groups.of(a);
            if !self.groups.is_open(b) {
                lo = lo.min(self.groups.list[b].from);
                hi = hi.max(self.groups.list[b].to - 1);
            }
            if !toggle {
                self.sel.clear();
            }
            self.sel.extend(self.view[lo..=hi].iter().map(|i| self.rows[*i].id));
        } else if toggle && ids.iter().all(|i| self.sel.contains(i)) {
            self.sel.retain(|i| !ids.contains(i));
            self.anchor = Some(first);
        } else {
            if !toggle {
                self.sel.clear();
            }
            self.sel.extend(&ids);
            self.anchor = Some(first);
        }
        self.cursor = Some(first);
        self.groups.on_title = Some(first);
    }

    fn line_now(&self) -> Option<usize> {
        let c = self.cursor?;
        let v = self.view.iter().position(|i| self.rows[*i].id == c)?;
        let g = self.groups.of(v);
        let t = &self.groups.list[g];
        let whole = self.groups.on_title == Some(c) && t.from == v && self.sel.len() >= t.len();
        let want = if whole || !self.groups.is_open(g) { Line::Title(g) } else { Line::File(v) };
        self.groups.lines.iter().position(|l| l.1 == want)
    }

    fn go_line(&mut self, n: usize, range: bool) {
        match self.groups.lines[n].1 {
            Line::Title(g) => self.pick_title(g, range, false),
            Line::File(v) => {
                self.pick(v, range, false);
                // A range that began on a closed title has all of it.
                if range && let Some(a) = self.anchor.and_then(|a| self.view.iter().position(|i| self.rows[*i].id == a)) {
                    let g = self.groups.of(a);
                    if !self.groups.is_open(g) {
                        self.sel.extend(self.ids_of(g));
                    }
                }
            }
            Line::Ask(_) => {}
        }
        self.follow = true;
    }

    /// Up and down over titles and files, left and right to close and open. The other keys are the same everywhere.
    pub fn title_keys(&mut self, ctx: &egui::Context) {
        if self.view.is_empty() || self.groups.list.is_empty() || self.modal_open() || egui::Popup::is_any_open(ctx) || ctx.text_edit_focused() {
            return;
        }
        let hit = |m: M, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        let now = self.line_now();
        let side = i32::from(hit(M::NONE, Key::ArrowRight)) - i32::from(hit(M::NONE, Key::ArrowLeft));
        if side != 0 && let Some(n) = now {
            match self.groups.lines[n].1 {
                Line::Title(g) => {
                    let open = self.groups.is_open(g);
                    if side > 0 && open {
                        self.pick(self.groups.list[g].from, false, false);
                        self.groups.on_title = None;
                    } else if self.groups.list[g].len() > 1 {
                        self.groups.set_open(g, side > 0);
                    }
                }
                Line::File(v) if side < 0 => self.pick_title(self.groups.of(v), false, false),
                _ => {}
            }
            self.follow = true;
        }
        for (k, by) in [(Key::ArrowDown, 1_i64), (Key::ArrowUp, -1), (Key::PageDown, 20), (Key::PageUp, -20), (Key::Home, i64::MIN / 2), (Key::End, i64::MAX / 2)] {
            let range = hit(M::SHIFT, k);
            if !range && !hit(M::NONE, k) {
                continue;
            }
            let last = self.groups.lines.len() as i64 - 1;
            let mut to = now.map_or(if by == i64::MAX / 2 { last } else { 0 }, |n| (n as i64).saturating_add(by).clamp(0, last));
            // Questions aren't stopped at. A range goes over the heading of an open title: its files follow.
            let skip = |l: Line| matches!(l, Line::Ask(_)) || (range && matches!(l, Line::Title(g) if self.groups.is_open(g)));
            let step = by.signum();
            while (0..=last).contains(&to) && skip(self.groups.lines[to as usize].1) {
                to += step;
            }
            if !(0..=last).contains(&to) {
                to = (to - step).clamp(0, last);
                while (0..=last).contains(&to) && matches!(self.groups.lines[to as usize].1, Line::Ask(_)) {
                    to -= step;
                }
            }
            self.go_line(to.clamp(0, last) as usize, range);
            return;
        }
    }

    pub fn by_title(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
        self.titles_head(ui, &k);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(r, 0.0, k.line);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        if self.tab == Tab::Rename && self.counts.odd > 0 && !self.hide_odd {
            self.odd_strip(ui);
        }
        if self.tab == Tab::Convert && self.counts.held > 0 {
            self.held_strip(ui);
        }
        if self.view.is_empty() {
            ui.add_space(12.0);
            ui.vertical_centered(|ui| ui.colored_label(k.faint, "No file here fits the filter"));
            return;
        }
        if self.groups.asking != (self.tab == Tab::Rename) {
            self.groups.asking = self.tab == Tab::Rename;
            self.groups.lay();
        }
        ui.spacing_mut().scroll.floating_allocated_width = 0.0;
        let mut area = ScrollArea::vertical().id_salt("titles").auto_shrink([false, false]);
        let follow = std::mem::take(&mut self.follow);
        if follow {
            // A file that was gone to by other means is shown, whatever its title is.
            if let Some(v) = self.cursor.filter(|c| self.groups.on_title != Some(*c)).and_then(|c| self.view.iter().position(|i| self.rows[*i].id == c)) {
                let g = self.groups.of(v);
                if self.groups.list[g].len() > 1 && !self.groups.is_open(g) {
                    self.groups.set_open(g, true);
                }
            }
            if let Some(n) = self.line_now() {
                let (y, l) = self.groups.lines[n];
                let (now, h) = (self.scrolled, ui.available_height());
                if y < now {
                    area = area.vertical_scroll_offset(y);
                } else if y + l.height() > now + h {
                    // With a little of what follows: the edge fades.
                    area = area.vertical_scroll_offset(y + l.height() + 18.0 - h);
                }
            }
        }
        let high = self.groups.high;
        let out = area.show_viewport(ui, |ui, seen| {
            ui.set_height(high);
            let first = self.groups.lines.partition_point(|l| l.0 + l.1.height() <= seen.top());
            let Some(from) = self.groups.lines.get(first).map(|l| l.0) else { return };
            ui.allocate_space(vec2(ui.available_width(), from));
            // Opening one in the middle changes the lines: these are the ones that are drawn.
            let lines: Vec<Line> = self.groups.lines[first..].iter().take_while(|l| l.0 < seen.bottom()).map(|l| l.1).collect();
            for l in lines {
                match l {
                    Line::Title(g) if g < self.groups.list.len() => self.title_row(ui, g, &k),
                    Line::Ask(g) if g < self.groups.list.len() => self.ask_row(ui, g, &k),
                    Line::File(n) => self.row(ui, n, &k),
                    _ => {}
                }
            }
        });
        self.scrolled = out.state.clamped_offset().y;
        // A title that was just opened makes the list higher than the scroll area knew of.
        let seen = self.scrolled..self.scrolled + out.inner_rect.height();
        let there = |n: usize| self.groups.lines.get(n).is_some_and(|(y, l)| *y + 1.0 >= seen.start && y + l.height() <= seen.end + 1.0);
        if follow && !self.groups.twice && self.line_now().is_some_and(|n| !there(n)) {
            (self.follow, self.groups.twice) = (true, true);
            ui.ctx().request_repaint();
        } else if follow {
            self.groups.twice = false;
        }
    }

    fn titles_head(&mut self, ui: &mut Ui, k: &Colors) {
        let r = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 34.0));
        ui.allocate_rect(r, Sense::hover());
        let mut ui = ui.new_child(UiBuilder::new().id_salt("titles-head").max_rect(r.shrink2(vec2(8.0, 0.0))).layout(Layout::left_to_right(Align::Center)));
        let ui = &mut ui;
        let all = !self.view.is_empty() && self.view.iter().take(2000).all(|i| self.rows[*i].item.picked);
        let (t, resp) = ui.allocate_exact_size(vec2(18.0, 24.0), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, all, "All"));
        icon(ui.painter(), Rect::from_center_size(t.center(), vec2(14.0, 14.0)), Icon::Tick(all), if all { k.accent } else { k.faint });
        if resp.on_hover_text("Tick or untick all that are shown").clicked() {
            let ids: BTreeSet<Id> = self.view.iter().map(|i| self.rows[*i].id).collect();
            self.tick_rows(&ids, !all);
        }
        let many = self.groups.list.iter().any(|g| g.len() > 1);
        if many {
            for (on, name) in [(true, "Open all"), (false, "Close all")] {
                if ui.button(name).clicked() {
                    self.groups.open = self.groups.list.iter().map(|g| (g.key.clone(), on)).collect();
                    self.groups.lay();
                    self.follow = on;
                }
            }
        }
        if ui.available_width() > 470.0 {
            let n = self.groups.list.len();
            ui.colored_label(k.dim, format!("{} title{}, {}", thousands(n), if n == 1 { "" } else { "s" }, files(self.view.len())));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            self.find_box(ui, 120.0);
            if self.tab == Tab::Rename {
                self.look_button(ui);
            }
            const SORTS: [(Sort, &str); 6] =
                [(Sort::Added, "As added"), (Sort::Name, "Old name"), (Sort::New, "New name"), (Sort::Stand, "State"), (Sort::Kind, "Kind"), (Sort::Size, "Size")];
            let mut by = self.sort.0;
            let now = SORTS.iter().find(|s| s.0 == by).map_or("", |s| s.1);
            let r = egui::ComboBox::from_id_salt("sort").width(84.0).selected_text(now).show_ui(ui, |ui| {
                for (s, name) in SORTS {
                    ui.selectable_value(&mut by, s, name);
                }
            });
            named(&r.response, "Sort by");
            if by != self.sort.0 {
                self.sort = (by, false);
                self.dirty = true;
            }
        });
    }

    fn title_row(&mut self, ui: &mut Ui, g: usize, k: &Colors) {
        let t = self.groups.list[g].clone();
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), TITLE), Sense::hover());
        let resp = ui.interact(r, ui.scope_id().with(("title", &t.key)), Sense::click());
        let (many, open) = (t.len() > 1, self.groups.is_open(g));
        let mine = |a: &App, i: usize| a.rows[a.view[i]].id;
        let all = self.sel.len() >= t.len() && (t.from..t.to).all(|i| self.sel.contains(&mine(self, i)));
        let here = self.cursor.is_some_and(|c| if open { self.groups.on_title == Some(c) && all && mine(self, t.from) == c } else { (t.from..t.to).any(|i| mine(self, i) == c) });
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::TreeItem, true, all, format!("{} {}, {}", t.title, t.year, t.sub)));
        let p = ui.painter();
        if all {
            p.rect_filled(r, 0.0, k.was_on);
        } else if here && !open {
            p.rect_filled(r, 0.0, k.accent.gamma_multiply(0.14));
        }
        if resp.hovered() {
            p.rect_filled(r, 0.0, k.text.gamma_multiply(0.05));
        }
        p.line_segment([r.left_bottom() - vec2(0.0, 0.5), r.right_bottom() - vec2(0.0, 0.5)], Stroke::new(1.0, k.line));
        if here {
            p.rect_stroke(r.shrink(0.5), 0.0, Stroke::new(1.0, k.accent_text), StrokeKind::Inside);
        }
        let y = r.center().y;
        let at = |x: f32, s: f32| Rect::from_center_size(pos2(r.left() + x, y), vec2(s, s));
        if many {
            icon(p, at(12.0, 11.0), if open { Icon::Open } else { Icon::Shut }, k.dim);
        }
        tick(p, at(35.0, 14.0), t.picked, t.len(), k);
        tile(p, Rect::from_center_size(pos2(r.left() + 74.0, y), vec2(44.0, 27.0)), &t.title);
        // From the right: how it stands, then the order its episodes go by.
        let mut x = r.right() - 12.0;
        let row = &self.rows[self.view[t.from]];
        let one = |x: &mut f32, i: Icon, c: Color32, s: String| {
            let g = p.layout_no_wrap(s, font(11.5), c);
            *x -= g.size().x;
            p.galley(pos2(*x, y - g.size().y / 2.0), g, c);
            *x -= 10.0;
            icon(p, Rect::from_center_size(pos2(*x, y), vec2(11.0, 11.0)), i, c);
            *x -= 16.0;
        };
        if self.tab == Tab::Rename {
            if many {
                let rest = t.len() - t.ready - t.read - t.look - t.done;
                for (n, i, c, what) in [(t.ready, Icon::Check, k.good, "ready"), (t.read, Icon::Ring, k.faint, "not looked up"), (t.look, Icon::Warn, k.warn, "to settle"), (t.done, Icon::Check, k.accent_text, "renamed"), (rest, Icon::Dot, k.faint, "right")] {
                    if n > 0 {
                        one(&mut x, i, c, if n == t.len() { format!("{} {what}", thousands(n)) } else { thousands(n) });
                    }
                }
            } else {
                let (i, c) = mark(row, k);
                one(&mut x, i, c, crate::table::word(row).into());
            }
            if r.width() > 520.0 && let Some(o) = t.show.as_ref().and_then(|s| self.order_words(s)) {
                let g = p.layout_no_wrap(o, font(11.0), k.dim);
                let b = Rect::from_min_size(pos2(x - g.size().x - 14.0, y - 9.0), vec2(g.size().x + 14.0, 18.0));
                p.rect_stroke(b, 4.0, Stroke::new(1.0, k.line), StrokeKind::Inside);
                p.galley(b.center() - g.size() / 2.0, g, k.dim);
                x = b.left() - 10.0;
            }
        }
        if self.tab != Tab::Rename {
            let room = (x - r.left() - 104.0) * 0.55;
            let rows = || (t.from..t.to).map(|n| &self.rows[self.view[n]]);
            let (s, c) = if !many {
                let (s, c, more) = self.tells(row, k, k.faint);
                (if more.is_empty() || r.width() < 560.0 { s } else { format!("{s}  {more}") }, c)
            } else if self.tab == Tab::Convert {
                let held = rows().filter(|r| r.held.is_some()).count();
                let bad = rows().filter(|r| matches!(r.conv, Some(Err(_)))).count();
                let (sum, known, _, real) = App::saved(rows());
                match (held, bad, known) {
                    (1.., ..) => (format!("{} held back", thousands(held)), k.warn),
                    (_, 1.., _) => (format!("{} not converted", thousands(bad)), k.bad),
                    (.., 0) => (String::new(), k.faint),
                    _ => (sum.said(real), if sum.saves() < 0.0 { k.warn } else if real { k.good } else { k.dim }),
                }
            } else {
                let of = |r: &Row| (if self.tab == Tab::Subtitles { &r.sub_note } else { &r.set_note }).as_ref().map(Result::is_ok);
                let (good, bad) = (rows().filter(|r| of(r) == Some(true)).count(), rows().filter(|r| of(r) == Some(false)).count());
                match (good, bad) {
                    (0, 0) => (String::new(), k.faint),
                    (g, 0) => (format!("{} done", thousands(g)), k.good),
                    (g, b) => (format!("{} done, {} not", thousands(g), thousands(b)), k.warn),
                }
            };
            let g = text(ui, &s, font(11.5), c, room);
            x -= g.size().x;
            p.galley(pos2(x, y - g.size().y / 2.0), g, c);
            x -= 10.0;
        }
        let left = r.left() + 104.0;
        let logo = if self.st.logos && x - left > 300.0 { crate::logos::first(&row.item).filter(|c| !self.logos.failed(&c.logo)) } else { None };
        let logo = logo.map(|c| {
            x -= crate::logos::ROOM;
            let b = Rect::from_min_size(pos2(x, y - 12.0), vec2(crate::logos::ROOM, 24.0));
            x -= 10.0;
            (b, c)
        });
        let year = p.layout_no_wrap(t.year.clone(), font(11.5), k.dim);
        let name = text(ui, &t.title, bold(12.5), k.text, x - left - year.size().x - 6.0);
        let nw = name.size().x;
        p.galley(pos2(left, r.top() + 3.0), name, k.text);
        p.galley(pos2(left + nw + 5.0, r.top() + 4.0), year, k.dim);
        p.galley(pos2(left, r.top() + 18.5), text(ui, &t.sub, font(11.0), k.dim, x - left), k.dim);
        let pos = resp.interact_pointer_pos().map(|p| p.x - r.left());
        if resp.clicked() {
            match pos {
                Some(x) if x < 24.0 && many => self.groups.set_open(g, !open),
                Some(x) if x < 48.0 => {
                    let on = t.picked < t.len();
                    // With Shift all from the last one, as in the list of files.
                    let from = self.anchor.filter(|_| ui.input(|i| i.modifiers.shift)).and_then(|a| self.view.iter().position(|i| self.rows[*i].id == a));
                    let ids = match from {
                        Some(a) => self.view[a.min(t.from)..=a.max(t.to - 1)].iter().map(|i| self.rows[*i].id).collect(),
                        None => self.ids_of(g).into_iter().collect(),
                    };
                    self.tick_rows(&ids, on);
                    self.anchor = Some(self.rows[self.view[t.from]].id);
                }
                _ => {
                    let m = ui.input(|i| i.modifiers);
                    self.pick_title(g, m.shift, m.command);
                }
            }
        }
        if resp.double_clicked() && many && pos.is_some_and(|x| x >= 48.0) {
            self.groups.set_open(g, !open);
        }
        if resp.secondary_clicked() && !all {
            self.pick_title(g, false, false);
        }
        let i = self.view[t.from];
        resp.context_menu(|ui| self.menu(ui, i));
        if let Some((b, c)) = logo {
            self.row_logo(ui, b, i, &c);
        }
    }

    /// "Absolute → Aired".
    fn order_words(&self, show: &str) -> Option<String> {
        let all = self.orders.get(show).filter(|o| o.len() > 1)?;
        let n = self.numbering.get(show).cloned().unwrap_or_default();
        let of = |key: &str| all.iter().find(|o| o.key == key).or(all.first()).map(|o| o.label.clone()).unwrap_or_default();
        let (a, b) = (of(&n.from), of(&n.to));
        Some(if a == b { b } else { format!("{a} → {b}") })
    }

    /// What is asked about a title, with its answers.
    fn ask_row(&mut self, ui: &mut Ui, g: usize, k: &Colors) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ASK), Sense::hover());
        let Some(i) = self.groups.list[g].ask.and_then(|id| self.at(id)) else { return };
        ui.painter().rect_filled(r, 0.0, k.warn.gamma_multiply(0.10));
        ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0.0, k.warn);
        let inner = Rect::from_min_max(r.min + vec2(28.0, 0.0), r.max - vec2(10.0, 0.0));
        let mut ui = ui.new_child(UiBuilder::new().id_salt(("ask", &self.groups.list[g].key)).max_rect(inner).layout(Layout::left_to_right(Align::Center)));
        let ui = &mut ui;
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.set_clip_rect(inner.intersect(ui.clip_rect()));
        let row = &self.rows[i];
        let free = !self.held_up();
        if row.stand() == Stand::Doubt {
            let says = row.says();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(free, egui::Button::new("Go by the old name")).clicked() {
                    self.settle_odd(i, false);
                } else if ui.add_enabled(free, egui::Button::new("Use it anyway")).clicked() {
                    self.settle_odd(i, true);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(says).size(11.5).color(k.warn)).truncate());
                });
            });
            return;
        }
        ui.colored_label(k.warn, egui::RichText::new("Which one?").size(11.5));
        let cands = row.cands.clone();
        let mut pick = None;
        let free = free && !self.is_busy(crate::work::Lane::Other);
        for f in cands.iter() {
            let year = f.year.map(|y| format!(" ({y})")).unwrap_or_default();
            let mut t: String = f.title.chars().take(30).collect();
            if t.len() < f.title.len() {
                t.push('…');
            }
            let b = format!("{t}{year}");
            // Only whole buttons: the rest are in the panel at the side.
            let w = ui.painter().layout_no_wrap(b.clone(), font(12.5), k.text).size().x + 16.0;
            if w > ui.available_width() - 130.0 {
                break;
            }
            if ui.add_enabled(free, egui::Button::new(b)).on_hover_ui(|ui| self.glimpse(ui, f)).clicked() {
                pick = Some(f.clone());
            }
        }
        if ui.add_enabled(free, egui::Button::new("Go by the old name").frame(false)).clicked() {
            for id in self.ids_of(g) {
                if let Some(n) = self.at(id) {
                    self.rows[n].why = None;
                }
            }
            self.plan();
        }
        if let Some(f) = pick {
            self.pick_title(g, false, false);
            self.choose(i, f);
        }
    }

    /// The name in short, under its title: "S02E08" and the episode's own.
    pub fn short(row: &Row) -> (String, String) {
        let i = &row.item.info;
        if i.kind.is_series() && !i.episodes.is_empty() {
            let eps: Vec<String> = i.episodes.iter().map(|e| format!("E{e:02}")).collect();
            return (format!("S{:02}{}", i.season.unwrap_or(1), eps.join("-")), i.episode_title.clone());
        }
        let s = row.shown.replace('\\', "/");
        (String::new(), s.rsplit('/').next().unwrap_or(&s).to_owned())
    }
}
