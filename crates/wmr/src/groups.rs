//! The list by title: files under their show, film or album, each title with its cover. It stands on the same `view` as
//! the plain list, put in the order of the titles, so selecting, ticking and every key mean the same in both.

use std::collections::{BTreeSet, HashMap};

use eframe::egui::{self, Align, Color32, FontId, Key, Layout, Modifiers as M, Rect, Response, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use wmr_core::job;
use wmr_core::model::{Info, Kind};
use wmr_ui::theme::{Colors, Icon, bold, colors, font, icon};
use wmr_ui::widgets::{Piece, icon_button, marked, named, pieces};

use crate::app::{App, Row, Sort, Stand, Tab};
use crate::bars::{files, thousands};
use crate::covers::cover;
use crate::side::Part;
use crate::table::{mark, text, word};
use crate::work::Id;

/// The heading of a title with its files under it, a title on one line, and a file.
const HEAD: f32 = 56.0;
const SMALL: f32 = 104.0;
const LINE: f32 = 30.0;
/// So many files of a long title are shown before the rest is asked for.
const FEW: usize = 4;
const CARD: Vec2 = vec2(212.0, 90.0);
/// From the text's edge to where words begin: the tick stands between.
const WORDS: f32 = 30.0;

#[derive(Clone, Default)]
pub struct Group {
    pub key: String,
    pub title: String,
    pub year: String,
    pub sub: String,
    pub poster: String,
    kind: Kind,
    /// Its files, as places in the view.
    pub from: usize,
    pub to: usize,
    picked: usize,
    /// How many stand where, best first.
    stands: Vec<(Stand, usize)>,
    look: usize,
    /// Files of more than one season: a number alone doesn't tell them apart.
    seasons: bool,
    /// A file whose question can be answered for the title.
    ask: Option<Id>,
    /// It is whether odd data may be used, not which title it is.
    odd: bool,
}

impl Group {
    pub fn len(&self) -> usize {
        self.to - self.from
    }

    pub fn needs(&self) -> bool {
        self.look > 0
    }

    pub fn square(&self) -> bool {
        matches!(self.kind, Kind::Music | Kind::Audiobook)
    }

    /// What a person calls it.
    fn noun(&self) -> &'static str {
        noun(self.kind, self.len() > 1)
    }
}

pub fn noun(k: Kind, many: bool) -> &'static str {
    match k {
        Kind::Movie => "film",
        Kind::Episode | Kind::Anime => "show",
        Kind::Music if many => "album",
        Kind::Music | Kind::MusicVideo => "song",
        Kind::Game => "game",
        Kind::Book | Kind::Audiobook => "book",
        _ => "title",
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Line {
    Title(usize),
    Ask(usize),
    /// A place in the view.
    File(usize),
    /// What can be seen and changed about the line above.
    Detail,
    /// The files that aren't shown yet.
    More(usize),
    /// Room up to the end of the cover.
    End(usize),
}

impl Line {
    /// Whether the keyboard goes past it.
    fn is_passed(self) -> bool {
        matches!(self, Line::Ask(_) | Line::Detail | Line::End(_))
    }
}

/// How many of a title's files are in the list.
#[derive(Clone, Copy, PartialEq)]
enum Open {
    Shut,
    Few,
    All,
}

/// What depends on how wide the list is.
#[derive(Clone, Copy, PartialEq, Default)]
struct Shape {
    art: Vec2,
    /// Candidates stand beside their question, not under it.
    beside: bool,
}

impl Shape {
    fn of(w: f32) -> Shape {
        Shape { art: if w < 760.0 { vec2(58.0, 87.0) } else { vec2(84.0, 126.0) }, beside: w >= 1180.0 }
    }

    /// Where the text begins.
    fn left(self) -> f32 {
        self.art.x + 12.0
    }

    fn art_of(self, t: &Group) -> Vec2 {
        if t.square() { Vec2::splat(self.art.x) } else { self.art }
    }
}

#[derive(Default)]
pub struct Groups {
    pub list: Vec<Group>,
    /// The same for the wall: those that need a person first.
    pub wall: Vec<usize>,
    /// Opened or closed by a person.
    open: HashMap<String, Open>,
    /// Where each line begins, and how high it is.
    lines: Vec<(f32, f32, Line)>,
    high: f32,
    /// Whether questions are asked in the list.
    asking: bool,
    /// The current file stands for its whole title.
    pub on_title: Option<Id>,
    /// Pictures for which what was gone to is still brought into sight: heights are known only once drawn.
    chase: u8,
    shape: Shape,
    /// The line whose details are open, and how high they were when last drawn.
    detail: Option<Line>,
    detail_high: f32,
    /// What is open in the details of a file.
    pub part: Option<(Id, Part)>,
    /// All that can be changed, in a panel at the right.
    pub more: bool,
    /// The film was started from further down, and is brought into sight.
    pub show_film: bool,
    /// A title to bring to the top.
    pub go: Option<usize>,
    /// The first file in sight, as a place in the view.
    pub first: usize,
}

impl Groups {
    fn open_of(&self, g: usize) -> Open {
        let t = &self.list[g];
        match self.open.get(&t.key) {
            // One file alone has nothing to be closed for.
            _ if t.len() < 2 => Open::Shut,
            Some(o) => *o,
            None if t.len() <= FEW + 2 || self.list.len() == 1 => Open::All,
            None => Open::Few,
        }
    }

    /// Whether the details are those of a file under its title.
    pub fn is_line(&self) -> bool {
        matches!(self.detail, Some(Line::File(_)))
    }

    /// Whether what is asked about the current title stands above its details.
    pub fn asks_now(&self) -> bool {
        matches!(self.detail, Some(Line::Title(g)) if g < self.list.len() && self.asks(g))
    }

    /// Whether the details are those of a title with one file.
    pub fn is_single(&self) -> bool {
        matches!(self.detail, Some(Line::Title(g)) if self.list.get(g).is_some_and(|t| t.len() == 1))
    }

    pub fn is_open(&self, g: usize) -> bool {
        self.open_of(g) == Open::All
    }

    /// How many of its files have a line.
    fn shown(&self, g: usize) -> usize {
        let n = self.list[g].len();
        match self.open_of(g) {
            Open::Shut => 0,
            Open::Few => FEW.min(n),
            Open::All => n,
        }
    }

    /// The title of a place in the view.
    fn of(&self, at: usize) -> usize {
        self.list.partition_point(|g| g.to <= at).min(self.list.len().saturating_sub(1))
    }

    /// The line of a place in the view, or of its title when it has none of its own.
    fn line_of(&self, v: usize) -> Line {
        let g = self.of(v);
        if v < self.list[g].from + self.shown(g) { Line::File(v) } else { Line::Title(g) }
    }

    fn place(&self, l: Line) -> Option<usize> {
        self.lines.iter().position(|x| x.2 == l)
    }

    fn asks(&self, g: usize) -> bool {
        self.asking && self.list[g].ask.is_some()
    }

    fn lay(&mut self) {
        let mut out: Vec<(f32, f32, Line)> = Vec::new();
        let mut y = 0.0;
        let ask = |g: usize| if self.list[g].odd { SMALL } else if self.shape.beside { 116.0 } else { 184.0 };
        let detail = self.detail_high.max(60.0);
        let mut put = |h: f32, l: Line| {
            out.push((y, h, l));
            y += h;
            if self.detail == Some(l) {
                out.push((y, detail, Line::Detail));
                y += detail;
            }
            y
        };
        for g in 0..self.list.len() {
            let t = &self.list[g];
            let shown = self.shown(g);
            if shown == 0 {
                // A single one is its own question.
                let whole = self.asks(g) && t.len() == 1;
                put(if whole { ask(g) } else { SMALL }, Line::Title(g));
                if self.asks(g) && !whole {
                    put(ask(g), Line::Ask(g));
                }
                continue;
            }
            let top = put(HEAD, Line::Title(g)) - HEAD;
            if self.asks(g) {
                put(ask(g), Line::Ask(g));
            }
            let mut end = top;
            for v in t.from..t.from + shown {
                end = put(LINE, Line::File(v));
            }
            if shown < t.len() {
                end = put(LINE + 2.0, Line::More(g));
            }
            put((top + self.shape.art_of(t).y + 22.0 - end).max(12.0), Line::End(g));
        }
        self.high = y + 24.0;
        self.lines = out;
    }

    fn set_open(&mut self, g: usize, to: Open) {
        self.open.insert(self.list[g].key.clone(), to);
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


fn first_of(r: &Row, key: String) -> Group {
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
        ..Group::default()
    }
}

/// A tick that can also say "some of them".
fn tick(p: &egui::Painter, r: Rect, n: usize, of: usize, k: &Colors) {
    if n == 0 || n == of {
        return icon(p, r, Icon::Tick(n > 0), if n > 0 { k.accent } else { k.faint });
    }
    p.rect_filled(r, 3.0, k.accent);
    p.line_segment([r.center() - vec2(3.5, 0.0), r.center() + vec2(3.5, 0.0)], Stroke::new(1.8, Color32::WHITE));
}

/// Something small that can be done: words, with a ground only when pointed at.
pub fn link(ui: &mut Ui, s: &str, on: bool) -> Response {
    let k = colors(ui);
    let c = if !ui.is_enabled() { k.faint } else if on { k.accent_text } else { k.dim };
    let g = ui.painter().layout_no_wrap(s.to_owned(), font(13.0), c);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 16.0, 28.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(Role::Button, ui.is_enabled(), on, s));
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, 6.0, k.line);
    }
    ui.painter().galley(r.center() - g.size() / 2.0, g, c);
    resp
}

/// What an episode or a track is called by itself.
fn own(i: &Info) -> &str {
    if i.kind.is_series() { &i.episode_title } else { &i.title }
}

/// Its number, short where the title has only one season.
fn number(i: &Info, seasons: bool) -> String {
    let eps = |v: &[u32]| v.iter().map(u32::to_string).collect::<Vec<_>>().join("-");
    match i.kind {
        k if k.is_series() && (seasons || i.episodes.is_empty()) => i.sxe(),
        k if k.is_series() => eps(&i.episodes),
        _ => i.track.or(i.part).map(|n| n.to_string()).unwrap_or_default(),
    }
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
                list.push((first_of(r, key.clone()), Vec::new()));
                list.len() - 1
            });
            let (t, all) = &mut list[g];
            all.push(i);
            let s = r.stand();
            t.picked += usize::from(r.item.picked);
            t.look += usize::from(s < Stand::Looking);
            match t.stands.iter_mut().find(|x| x.0 == s) {
                Some(x) => x.1 += 1,
                None => t.stands.push((s, 1)),
            }
            if t.poster.is_empty() && let Some(f) = &r.item.found {
                t.poster.clone_from(if f.thumb.is_empty() { &f.poster } else { &f.thumb });
            }
            if t.ask.is_none() && (s == Stand::Doubt || (s == Stand::Choose && !r.cands.is_empty())) {
                (t.ask, t.odd) = (Some(r.id), s == Stand::Doubt);
            }
        }
        self.view.clear();
        let today = jiff::Timestamp::now().strftime("%Y-%m-%d").to_string();
        let mut out = Vec::with_capacity(list.len());
        for (mut t, all) in list {
            t.from = self.view.len();
            t.sub = if all.len() == 1 { self.rows[all[0]].name.clone() } else { self.about_files(&mut t, &all, &today) };
            t.stands.sort_by_key(|s| std::cmp::Reverse(s.0));
            self.view.extend(all);
            t.to = self.view.len();
            out.push(t);
        }
        let s = &mut self.groups;
        s.wall = (0..out.len()).collect();
        s.wall.sort_by_key(|g| !out[*g].needs());
        s.list = out;
        s.asking = self.tab == Tab::Rename;
        s.detail = None;
        self.groups.detail = self.detail_line();
        self.groups.lay();
    }

    /// What there is of a title: its season, and how many of its episodes, as far as that is known.
    fn about_files(&self, t: &mut Group, all: &[usize], today: &str) -> String {
        let of = |n: &usize| &self.rows[*n].item;
        if t.kind == Kind::Music {
            let who = &of(&all[0]).info.artist;
            return format!("{who}{}{} tracks", if who.is_empty() { "" } else { " · " }, thousands(all.len()));
        }
        let seasons: BTreeSet<u32> = all.iter().filter_map(|n| of(n).info.season).collect();
        t.seasons = seasons.len() > 1;
        let many = files(all.len());
        let Some(show) = of(&all[0]).found.as_ref().filter(|f| f.kind.is_series()).map(job::show_key) else {
            let read = t.kind.is_series() && all.iter().all(|n| self.rows[*n].stand() == Stand::Read);
            return if read { format!("{many}, titles read from the file names") } else { many };
        };
        let mut s = match (seasons.first(), seasons.last()) {
            (Some(0), Some(0)) => "Specials".to_owned(),
            (Some(a), Some(b)) if a == b => format!("Season {a}"),
            (Some(a), Some(b)) => format!("Seasons {a} to {b}"),
            _ => String::new(),
        };
        let n = self.numbering.get(&show).cloned().unwrap_or_default();
        let orders = self.orders.get(&show);
        let pick = |key: &str| orders.and_then(|o| o.iter().find(|o| o.key == key).or(o.first()));
        let mut here = String::new();
        if let Some(o) = pick(&n.to) {
            let have: BTreeSet<(u32, u32)> = all.iter().flat_map(|n| of(n).info.episodes.iter().map(|e| (of(n).info.season.unwrap_or(1), *e))).collect();
            // One without a day may never have been shown, unless this service knows no days at all.
            let days = o.eps.iter().any(|e| !e.aired.is_empty());
            let listed = o.eps.iter().filter(|e| seasons.contains(&e.season) && (have.contains(&(e.season, e.number)) || !days || (!e.aired.is_empty() && e.aired.as_str() <= today)));
            let (mut there, mut full) = (0, 0);
            for e in listed {
                full += 1;
                there += usize::from(have.contains(&(e.season, e.number)));
            }
            if full > 0 {
                here = if there == full { format!("all {full} episodes here") } else { format!("{there} of {full} episodes here") };
            }
        }
        if here.is_empty() {
            here = many;
        }
        s = if s.is_empty() { here } else { format!("{s} · {here}") };
        if let (Some(a), Some(b)) = (pick(&n.from), pick(&n.to))
            && a.key != b.key
        {
            s = format!("{s} · numbered by “{}”, not “{}”", b.label, a.label);
        }
        s
    }

    fn ids_of(&self, g: usize) -> Vec<Id> {
        let t = &self.groups.list[g];
        self.view[t.from..t.to].iter().map(|i| self.rows[*i].id).collect()
    }

    fn view_of(&self, id: Id) -> Option<usize> {
        self.view.iter().position(|i| self.rows[*i].id == id)
    }

    /// Selects a whole title.
    pub fn pick_title(&mut self, g: usize, range: bool, toggle: bool) {
        let ids = self.ids_of(g);
        let first = ids[0];
        let began = self.anchor.filter(|_| range).and_then(|a| self.view_of(a));
        if let Some(a) = began {
            let (mut lo, mut hi) = (a.min(self.groups.list[g].from), a.max(self.groups.list[g].to - 1));
            let b = self.groups.of(a);
            if self.groups.shown(b) == 0 {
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

    fn now(&self) -> Option<Line> {
        let c = self.cursor?;
        let v = self.view_of(c)?;
        let g = self.groups.of(v);
        let t = &self.groups.list[g];
        let whole = self.groups.on_title == Some(c) && t.from == v && self.sel.len() >= t.len();
        Some(if whole { Line::Title(g) } else { self.groups.line_of(v) })
    }

    fn line_now(&self) -> Option<usize> {
        self.groups.place(self.now()?)
    }

    fn detail_line(&self) -> Option<Line> {
        self.current().and_then(|_| self.now())
    }

    /// Goes to a file, opening its title where it is hidden.
    fn go_file(&mut self, v: usize, range: bool) {
        let g = self.groups.of(v);
        if self.groups.list[g].len() > 1 && self.groups.line_of(v) != Line::File(v) {
            self.groups.set_open(g, Open::All);
        }
        self.pick(v, range, false);
        // A range that began on a closed title has all of it.
        if range && let Some(a) = self.anchor.and_then(|a| self.view_of(a)) {
            let g = self.groups.of(a);
            if self.groups.shown(g) == 0 {
                self.sel.extend(self.ids_of(g));
            }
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
            match self.groups.lines[n].2 {
                Line::Title(g) => {
                    if side > 0 && self.groups.is_open(g) {
                        self.pick(self.groups.list[g].from, false, false);
                        self.groups.on_title = None;
                    } else if self.groups.list[g].len() > 1 {
                        self.groups.set_open(g, if side > 0 { Open::All } else { Open::Shut });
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
            // A range goes over the heading of an open title: its files follow.
            let skip = |l: Line| l.is_passed() || (range && matches!(l, Line::Title(g) if self.groups.shown(g) > 0));
            let step = by.signum();
            let of = |n: i64| self.groups.lines[n as usize].2;
            while (0..=last).contains(&to) && skip(of(to)) {
                to += step;
            }
            if !(0..=last).contains(&to) {
                to = (to - step).clamp(0, last);
                while (0..=last).contains(&to) && of(to).is_passed() {
                    to -= step;
                }
            }
            match of(to.clamp(0, last)) {
                Line::Title(g) => {
                    self.pick_title(g, range, false);
                    self.follow = true;
                }
                // The hidden files open as they are walked into.
                Line::More(g) => {
                    let t = &self.groups.list[g];
                    self.go_file(if step > 0 { t.from + FEW } else { t.to - 1 }, range);
                }
                Line::File(v) => self.go_file(v, range),
                _ => {}
            }
            return;
        }
    }

    /// Gives the lines their places again when what is open changed, and keeps the current one where it was on screen.
    fn settle(&mut self, w: f32) -> bool {
        let (want, shape, asking) = (self.detail_line(), Shape::of(w), self.tab == Tab::Rename);
        let s = &mut self.groups;
        if (want, shape, asking) == (s.detail, s.shape, s.asking) {
            return false;
        }
        let y = |s: &Groups| want.and_then(|l| s.place(l)).map(|n| s.lines[n].0);
        let old = y(s);
        (s.detail, s.shape, s.asking) = (want, shape, asking);
        s.lay();
        let Some((a, b)) = old.zip(y(s)).filter(|(a, b)| a != b) else { return false };
        self.scrolled = (self.scrolled + b - a).max(0.0);
        true
    }

    pub fn by_title(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
        self.titles_head(ui, &k);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        // One that is too wide doesn't make the list wider.
        let r = ui.available_rect_before_wrap();
        let mut strip = ui.new_child(UiBuilder::new().id_salt("strips").max_rect(r).layout(Layout::top_down(Align::Min)));
        if self.tab == Tab::Rename && self.counts.odd > 0 && !self.hide_odd {
            self.odd_strip(&mut strip);
        }
        if self.tab == Tab::Convert && self.counts.held > 0 {
            self.held_strip(&mut strip);
        }
        let high = strip.min_rect().height();
        ui.allocate_space(vec2(r.width(), high));
        if self.view.is_empty() {
            ui.add_space(16.0);
            ui.vertical_centered(|ui| {
                ui.colored_label(k.dim, "No file here fits the filter");
                if link(ui, "Show all files", false).clicked() {
                    (self.filter, self.kind_only, self.from_only, self.dirty) = (Default::default(), None, None, true);
                    self.find.clear();
                }
            });
            return;
        }
        // Enter goes to the title of the file, wherever that is.
        if self.focus_title && let Some(i) = self.current().filter(|_| !self.groups.more) {
            self.groups.part = Some((self.rows[i].id, Part::Fields));
            self.groups.chase = 4;
        }
        // A film goes on only while it is seen.
        if !self.current().is_some_and(|i| self.film_in_list(i)) {
            self.preview.stop();
        }
        ui.spacing_mut().scroll.floating_allocated_width = 0.0;
        // A field that is written in brings itself into sight: at once, or it pulls against what is done here.
        ui.style_mut().scroll_animation = egui::style::ScrollAnimation::none();
        if std::mem::take(&mut self.follow) {
            // A file that was gone to by other means is shown, whatever its title is.
            if let Some(v) = self.cursor.filter(|c| self.groups.on_title != Some(*c)).and_then(|c| self.view_of(c)) {
                let g = self.groups.of(v);
                if self.groups.list[g].len() > 1 && self.groups.line_of(v) != Line::File(v) {
                    self.groups.set_open(g, Open::All);
                }
            }
            self.groups.chase = 4;
        }
        let w = ui.available_width();
        let mut to = self.settle(w).then_some(self.scrolled);
        let room = ui.available_height();
        if let Some(n) = self.groups.go.take().and_then(|g| self.groups.place(Line::Title(g))) {
            to = Some(self.groups.lines[n].0);
        } else if self.groups.chase > 0 {
            self.groups.chase -= 1;
            ui.ctx().request_repaint();
            if let Some(n) = self.line_now() {
                let (y, h, _) = self.groups.lines[n];
                let more = self.groups.lines.get(n + 1).filter(|l| l.2 == Line::Detail).map_or(0.0, |l| l.1);
                // With a little of what follows: the edge fades.
                let end = y + (h + more + 18.0).min(room);
                if y < self.scrolled {
                    to = Some(y);
                } else if end > self.scrolled + room {
                    to = Some(end - room);
                }
            }
        }
        let mut area = ScrollArea::vertical().id_salt("titles").auto_shrink([false, false]);
        if let Some(y) = to {
            area = area.vertical_scroll_offset(y.min(self.groups.high - room).max(0.0));
        }
        let high = self.groups.high;
        let out = area.show_viewport(ui, |ui, seen| {
            ui.set_height(high);
            let first = self.groups.lines.partition_point(|l| l.0 + l.1 <= seen.top());
            // Opening one in the middle changes the lines: these are the ones that are drawn.
            let lines: Vec<(f32, f32, Line)> = self.groups.lines[first..].iter().take_while(|l| l.0 < seen.bottom()).copied().collect();
            let o = ui.max_rect().min;
            // The bar at the right stands on nothing.
            let w = w - 12.0;
            self.covers_of(ui, &lines, seen, &k);
            let mut found = false;
            for (y, h, l) in lines {
                let r = Rect::from_min_size(o + vec2(0.0, y), vec2(w, h));
                match l {
                    Line::Title(g) if g < self.groups.list.len() => {
                        if !std::mem::replace(&mut found, true) {
                            self.groups.first = self.groups.list[g].from;
                        }
                        self.title_row(ui, r, g, &k);
                    }
                    Line::Ask(g) if g < self.groups.list.len() => self.ask_block(ui, r, g, &k),
                    Line::File(v) => {
                        if !std::mem::replace(&mut found, true) {
                            self.groups.first = v;
                        }
                        self.file_row(ui, r, v, &k);
                    }
                    Line::More(g) if g < self.groups.list.len() => self.more_row(ui, r, g),
                    Line::Detail => self.detail_row(ui, r, &k),
                    _ => {}
                }
            }
        });
        self.scrolled = out.state.clamped_offset().y;
    }

    /// The covers of the titles whose files are listed: one stays in sight as long as any of its files is.
    fn covers_of(&mut self, ui: &mut Ui, lines: &[(f32, f32, Line)], seen: Rect, k: &Colors) {
        let o = ui.max_rect().min;
        let ends: Vec<usize> = {
            let mut v: Vec<usize> = lines.iter().filter_map(|l| match l.2 {
                Line::Title(g) | Line::More(g) | Line::End(g) | Line::Ask(g) => Some(g),
                Line::File(v) => Some(self.groups.of(v)),
                Line::Detail => None,
            }).collect();
            v.dedup();
            v
        };
        for g in ends {
            if g >= self.groups.list.len() || self.groups.shown(g) == 0 {
                continue;
            }
            let (Some(a), Some(z)) = (self.groups.place(Line::Title(g)), self.groups.place(Line::End(g))) else { continue };
            let (top, end) = (self.groups.lines[a].0, self.groups.lines[z].0 + self.groups.lines[z].1);
            let t = self.groups.list[g].clone();
            if top > 0.0 {
                ui.painter().hline(o.x..=o.x + ui.max_rect().width(), o.y + top, Stroke::new(1.0, k.raised));
            }
            // A title on one line after it has no line of its own above it.
            if end + 30.0 < self.groups.high {
                ui.painter().hline(o.x..=o.x + ui.max_rect().width(), o.y + end, Stroke::new(1.0, k.raised));
            }
            let art = self.groups.shape.art_of(&t);
            let y = (top + 10.0).max((seen.top() + 6.0).min(end - 12.0 - art.y));
            let r = Rect::from_min_size(o + vec2(0.0, y), art);
            cover(self, ui, r, &t.title, &t.poster);
            let resp = ui.interact(r, ui.scope_id().with(("art", &t.key)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(Role::Image, true, format!("Cover of {}", t.title)));
            if resp.clicked() {
                let m = ui.input(|i| i.modifiers);
                self.pick_title(g, m.shift, m.command);
                self.follow = true;
            }
        }
    }

    fn titles_head(&mut self, ui: &mut Ui, k: &Colors) {
        let r = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 36.0));
        ui.allocate_rect(r, Sense::hover());
        ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, k.raised));
        let mut ui = ui.new_child(UiBuilder::new().id_salt("titles-head").max_rect(r).layout(Layout::left_to_right(Align::Center)));
        let ui = &mut ui;
        let all = !self.view.is_empty() && self.view.iter().take(2000).all(|i| self.rows[*i].item.picked);
        let (t, resp) = ui.allocate_exact_size(vec2(18.0, 24.0), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(Role::CheckBox, true, all, "All"));
        icon(ui.painter(), Rect::from_center_size(t.center(), vec2(14.0, 14.0)), Icon::Tick(all), if all { k.accent } else { k.faint });
        if resp.on_hover_text("Tick or untick all that are shown").clicked() {
            let ids: BTreeSet<Id> = self.view.iter().map(|i| self.rows[*i].id).collect();
            self.tick_rows(&ids, !all);
        }
        let n = self.groups.list.len();
        let chosen = self.sel.len();
        let mut s = format!("{} title{}, {}", thousands(n), if n == 1 { "" } else { "s" }, files(self.view.len()));
        if chosen > 1 {
            s = format!("{} selected, {}", thousands(chosen), wmr_panes::network::size(self.weight()));
        }
        if ui.available_width() > 560.0 {
            ui.colored_label(k.dim, s);
        }
        if self.groups.list.iter().any(|g| g.len() > 1) {
            for (to, name) in [(Open::All, "Open all"), (Open::Shut, "Close all")] {
                if link(ui, name, false).clicked() {
                    self.groups.open = self.groups.list.iter().map(|g| (g.key.clone(), to)).collect();
                    self.groups.detail = self.detail_line();
                    self.groups.lay();
                    self.follow = to == Open::All;
                }
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            self.find_box(ui, if r.width() < 480.0 { 76.0 } else { 130.0 });
            const SORTS: [(Sort, &str); 11] =
                [(Sort::Added, "As added"), (Sort::Title, "Title"), (Sort::Year, "Year"), (Sort::Number, "Number"), (Sort::Episode, "Episode or track"), (Sort::Cut, "Cut from the old name"), (Sort::Name, "Old name"), (Sort::New, "New name"), (Sort::Stand, "State"), (Sort::Kind, "Kind"), (Sort::Size, "Size")];
            let (mut by, turned) = self.sort;
            if by != Sort::Added {
                let (i, tip) = if turned { (Icon::Open, "Turned around: press for the usual order") } else { (Icon::Shut, "Turn the order around") };
                if icon_button(ui, i, tip).clicked() {
                    self.sort.1 = !turned;
                    self.dirty = true;
                }
            }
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

    /// A title or an episode's own, as it will be written in the name, if it is in it.
    pub fn written(&self, r: &Row, s: &str) -> Option<String> {
        let c = r.item.chars.as_ref().unwrap_or(&self.st.chars).clean(s);
        (!c.is_empty() && r.shown.contains(&c)).then_some(c)
    }

    /// Old name in monospace, what is dropped from it struck through.
    fn old_name(&self, ui: &Ui, r: &Row, w: f32, k: &Colors) -> std::sync::Arc<egui::Galley> {
        let f = FontId::monospace(12.0);
        if self.listed() != Tab::Rename || !matches!(r.stand(), Stand::Ready | Stand::Read | Stand::Done) || r.shown.is_empty() {
            return text(ui, &r.called(self.listed()), f, k.dim, w);
        }
        marked(ui, &pieces(&r.name, last(&r.shown)).0, f, k.dim, w)
    }

    /// The ground of a line, and what a press on it does. Gives where it was pressed.
    fn ground(&self, ui: &Ui, r: Rect, resp: &Response, on: bool, open: bool, k: &Colors) {
        let p = ui.painter();
        if on || open {
            p.rect_filled(r, 0.0, if open { k.raised } else { k.was_on });
        } else if resp.hovered() {
            p.rect_filled(r, 0.0, k.hover);
        }
        if open {
            p.rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0.0, k.text);
        }
    }

    fn state(&self, ui: &Ui, r: Rect, row: &Row, words: bool, k: &Colors) {
        let (i, c) = mark(row, k);
        let c = if c == k.text { k.dim } else { c };
        icon(ui.painter(), Rect::from_center_size(r.left_center() + vec2(7.0, 0.0), vec2(13.0, 13.0)), i, c);
        if words {
            let g = text(ui, word(row), font(12.0), c, r.width() - 20.0);
            ui.painter().galley(pos2(r.left() + 20.0, r.center().y - g.size().y / 2.0), g, c);
        }
    }

    /// Ticks a title, or with Shift all from the last one.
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

    fn title_row(&mut self, ui: &mut Ui, r: Rect, g: usize, k: &Colors) {
        let t = self.groups.list[g].clone();
        let (many, shown) = (t.len() > 1, self.groups.shown(g));
        let head = shown > 0;
        let left = self.groups.shape.left();
        let i = self.view[t.from];
        let mut body = r;
        body.min.x += left;
        let resp = ui.interact(r, ui.scope_id().with(("title", &t.key)), Sense::click());
        let all = self.sel.len() >= t.len() && self.view[t.from..t.to].iter().all(|i| self.sel.contains(&self.rows[*i].id));
        resp.widget_info(|| egui::WidgetInfo::selected(Role::TreeItem, true, all, format!("{} {}, {}", t.title, t.year, t.sub)));
        self.ground(ui, if head { Rect::from_min_max(pos2(body.left(), r.top() + 6.0), r.max) } else { body }, &resp, all, self.groups.detail == Some(Line::Title(g)), k);
        let asks = self.groups.asks(g) && !many;
        let y = if head { r.top() + 28.0 } else if asks { r.top() + 21.0 } else { r.center().y };
        tick(ui.painter(), Rect::from_center_size(pos2(body.left() + 12.0, y), vec2(14.0, 14.0)), t.picked, t.len(), k);
        if !head {
            let size = if t.square() { Vec2::splat(58.0) } else { vec2(58.0, 87.0) };
            let art = Rect::from_min_size(pos2(body.left() - 12.0 - size.x, if asks { r.top() + 8.0 } else { y - size.y / 2.0 }), size);
            cover(self, ui, art, &t.title, &t.poster);
        }
        if asks {
            self.question(ui, body, g, k);
        } else {
            self.title_words(ui, body, g, i, head, k);
        }
        let pos = resp.interact_pointer_pos().map(|p| p.x - body.left());
        if resp.clicked() {
            if pos.is_some_and(|x| (0.0..WORDS - 2.0).contains(&x)) {
                self.tick_title(ui, g);
            } else {
                let m = ui.input(|i| i.modifiers);
                self.pick_title(g, m.shift, m.command);
                self.follow = true;
            }
        }
        if resp.double_clicked() && pos.is_some_and(|x| x >= WORDS) {
            if many {
                let to = if self.groups.is_open(g) { Open::Shut } else { Open::All };
                self.groups.set_open(g, to);
            } else {
                self.play();
            }
        }
        if resp.secondary_clicked() && !all {
            self.pick_title(g, false, false);
        }
        resp.context_menu(|ui| self.menu(ui, i));
        if !many {
            let says = self.tells_all(&self.rows[i]);
            resp.on_hover_ui(|ui| crate::table::tip(ui, &self.rows[i], &says));
        }
    }

    /// The words on a title's line: from the right how it stands and what can be done, then its name.
    fn title_words(&mut self, ui: &mut Ui, r: Rect, g: usize, i: usize, head: bool, k: &Colors) {
        let t = self.groups.list[g].clone();
        let many = t.len() > 1;
        let y = if head { r.top() + 28.0 } else { r.center().y };
        let mut rest = Rect::from_min_max(pos2(r.left() + WORDS, y - 14.0), pos2(r.right() - 6.0, y + 14.0));
        if many {
            let b = Rect::from_min_max(pos2(rest.right() - 24.0, y - 12.0), pos2(rest.right(), y + 12.0));
            let mut ui = ui.new_child(UiBuilder::new().id_salt(("open", &t.key)).max_rect(b));
            let open = self.groups.open_of(g);
            let (i, name) = if open == Open::Shut { (Icon::Shut, format!("Show the files of {}", t.title)) } else { (Icon::Open, format!("Hide the files of {}", t.title)) };
            if icon_button(&mut ui, i, &name).clicked() {
                self.groups.set_open(g, if open == Open::Shut { Open::All } else { Open::Shut });
            }
            rest.max.x = b.left() - 6.0;
        }
        if !many && self.tab == Tab::Rename {
            let b = Rect::from_min_max(pos2(rest.right() - 122.0, rest.top()), rest.max);
            self.state(ui, b, &self.rows[i], true, k);
            rest.max.x = b.left() - 8.0;
        } else {
            rest.max.x = self.title_tells(ui, rest, g, k);
        }
        if many && self.tab == Tab::Rename && !self.groups.asks(g) && !matches!(self.groups.detail, Some(l) if self.is_in(l, g)) {
            // What the whole title may need: to be looked for, or to be another one.
            let read = t.stands.len() == 1 && t.stands[0].0 == Stand::Read;
            let name = if read { "Look up this title".to_owned() } else { format!("Wrong {}?", t.noun()) };
            let mut ui = ui.new_child(UiBuilder::new().id_salt(("wrong", &t.key)).max_rect(rest).layout(Layout::right_to_left(Align::Center)));
            let free = !self.held_up() && !self.is_busy(crate::work::Lane::Match);
            let hit = if read { ui.add_enabled(free, egui::Button::new(name)).clicked() } else { link(&mut ui, &name, false).clicked() };
            rest.max.x = ui.min_rect().left() - 12.0;
            if hit {
                self.pick_title(g, false, false);
                if read {
                    self.look_up(false);
                } else {
                    self.open_part(Part::Search);
                }
            }
        }
        if self.st.logos && rest.width() > 420.0 && let Some(c) = crate::logos::first(&self.rows[i].item).filter(|c| !self.logos.failed(&c.logo)) {
            let b = Rect::from_min_size(pos2(rest.right() - crate::logos::ROOM, y - 12.0), vec2(crate::logos::ROOM, 24.0));
            self.row_logo(ui, b, i, &c);
            rest.max.x = b.left() - 10.0;
        }
        let row = &self.rows[i];
        let p = ui.painter();
        let put = |x: &mut f32, y: f32, s: &str, f: FontId, c: Color32| {
            let g = text(ui, s, f, c, rest.right() - *x);
            let w = g.size().x;
            // All on one line of writing, whatever their size.
            p.galley(pos2(*x, y - g.rows.first().map_or(0.0, |r| r.glyphs.first().map_or(0.0, |g| g.pos.y))), g, c);
            *x += w + 8.0;
        };
        let title = self.written(row, &t.title).unwrap_or_else(|| t.title.clone());
        let mut x = rest.left();
        if head {
            put(&mut x, y + 7.0, &title, bold(20.0), k.text);
            let more = if t.year.is_empty() { t.sub.clone() } else { format!("{} · {}", t.year, t.sub) };
            return put(&mut x, y + 7.0, &more, font(13.0), k.dim);
        }
        if many {
            put(&mut x, y - 4.0, &title, bold(17.0), k.text);
            put(&mut x, y - 4.0, &t.year, font(13.0), k.dim);
            x = rest.left();
            return put(&mut x, y + 17.0, &t.sub, font(13.0), k.dim);
        }
        // As on the start page: how it was, and under it in large how it will be.
        if self.tab == Tab::Rename && matches!(row.stand(), Stand::Ready | Stand::Read | Stand::Done) && !row.shown.is_empty() {
            let g = self.old_name(ui, row, rest.width(), k);
            p.galley(pos2(rest.left(), y - 20.0), g, k.dim);
            return put(&mut x, y + 15.0, last(&row.shown), bold(17.0), if row.item.picked { k.text } else { k.dim });
        }
        put(&mut x, y - 4.0, &title, bold(17.0), k.text);
        put(&mut x, y - 4.0, &t.year, font(13.0), k.dim);
        let info = &row.item.info;
        if info.kind.is_series() || t.title != info.title {
            let name = self.written(row, own(info)).unwrap_or_default();
            put(&mut x, y - 4.0, &format!("{} {name}", if info.kind.is_series() { info.sxe() } else { number(info, false) }), font(14.0), k.accent_text);
        }
        let g = self.old_name(ui, row, rest.width(), k);
        p.galley(pos2(rest.left(), y + 4.0), g, k.dim);
    }

    fn is_in(&self, l: Line, g: usize) -> bool {
        match l {
            Line::Title(x) => x == g,
            Line::File(v) => self.groups.of(v) == g,
            _ => false,
        }
    }

    /// How a title stands, said once for all its files. Gives where that begins.
    fn title_tells(&self, ui: &Ui, r: Rect, g: usize, k: &Colors) -> f32 {
        let t = &self.groups.list[g];
        let many = t.len() > 1;
        let y = r.center().y;
        let mut x = r.right();
        if self.tab == Tab::Rename {
            for (s, n) in t.stands.iter().rev() {
                let Some(row) = (t.from..t.to).map(|v| &self.rows[self.view[v]]).find(|r| r.stand() == *s) else { continue };
                let (i, c) = mark(row, k);
                let c = if c == k.text { k.dim } else { c };
                let w = word(row);
                let w = if t.stands.len() == 1 { w.to_owned() } else { format!("{} {}", thousands(*n), w.to_lowercase()) };
                let g = ui.painter().layout_no_wrap(w, font(12.0), c);
                x -= g.size().x;
                ui.painter().galley(pos2(x, y - g.size().y / 2.0), g, c);
                x -= 12.0;
                icon(ui.painter(), Rect::from_center_size(pos2(x, y), vec2(13.0, 13.0)), i, c);
                x -= 20.0;
            }
            return x;
        }
        let room = r.width() * 0.5;
        let row = &self.rows[self.view[t.from]];
        let rows = || (t.from..t.to).map(|n| &self.rows[self.view[n]]);
        let (s, c) = if !many {
            let (s, c, more) = self.tells(row, k, k.faint);
            (if more.is_empty() || r.width() < 560.0 { s } else { format!("{s}  {more}") }, c)
        } else if self.tab == Tab::Convert {
            let held = rows().filter(|r| r.held.is_some()).count();
            let bad = rows().filter(|r| matches!(r.conv, Some(Err(_)))).count();
            let (sum, known, _, real) = App::saved(rows());
            match (held, bad, known) {
                (1.., ..) => (format!("{} need{} your look", thousands(held), if held == 1 { "s" } else { "" }), k.warn),
                (_, 1.., _) => (format!("{} not converted", thousands(bad)), k.bad),
                (.., 0) => (String::new(), k.faint),
                _ => (sum.said(real), if sum.saves() < 0.0 { k.warn } else if real { k.good } else { k.dim }),
            }
        } else if self.tab == Tab::Subtitles && rows().any(|r| !r.slots.is_empty()) {
            let n = crate::subs_page::tally(rows());
            let l: Vec<String> = [(n.check, "to check"), (n.ready, "ready to save"), (n.missing, "not found"), (n.saved, "saved"), (n.there, "there already")].iter().filter(|x| x.0 > 0).map(|x| format!("{} {}", thousands(x.0), x.1)).collect();
            (l.join(", "), if n.check > 0 { k.warn } else if n.ready + n.saved > 0 { k.good } else { k.dim })
        } else {
            let of = |r: &Row| (if self.tab == Tab::Subtitles { &r.sub_note } else { &r.set_note }).as_ref().map(Result::is_ok);
            let (good, bad) = (rows().filter(|r| of(r) == Some(true)).count(), rows().filter(|r| of(r) == Some(false)).count());
            match (good, bad) {
                (0, 0) => (String::new(), k.faint),
                (g, 0) => (format!("{} done", thousands(g)), k.good),
                (g, b) => (format!("{} done, {} not", thousands(g), thousands(b)), k.warn),
            }
        };
        let g = text(ui, &s, font(12.0), c, room);
        x -= g.size().x;
        ui.painter().galley(pos2(x, y - g.size().y / 2.0), g, c);
        x - 12.0
    }

    /// The files of a long title that aren't shown yet.
    fn more_row(&mut self, ui: &mut Ui, r: Rect, g: usize) {
        let t = &self.groups.list[g];
        let n = t.len() - self.groups.shown(g);
        let same = t.stands.len() == 1 && t.stands[0].0 == Stand::Read;
        let s = format!("{} more{}", thousands(n), if same { ", all read the same way" } else { "" });
        let b = Rect::from_min_max(pos2(r.left() + self.groups.shape.left() + WORDS, r.top()), r.max);
        let mut ui = ui.new_child(UiBuilder::new().id_salt(("more", &t.key)).max_rect(b));
        if link(&mut ui, &s, false).clicked() {
            self.groups.set_open(g, Open::All);
        }
    }

    fn file_row(&mut self, ui: &mut Ui, r: Rect, v: usize, k: &Colors) {
        let Some(i) = self.view.get(v).copied().filter(|i| *i < self.rows.len()) else { return };
        let mut r = r;
        r.min.x += self.groups.shape.left();
        let row = &self.rows[i];
        let (id, stand, tab) = (row.id, row.stand(), self.listed());
        let resp = ui.interact(r, ui.scope_id().with(("row", id)), Sense::click());
        let on = self.sel.contains(&id);
        resp.widget_info(|| egui::WidgetInfo::selected(Role::ListItem, true, on, if tab == Tab::Rename { format!("{}, {}: {}", row.name, row.says(), row.shown) } else { format!("{}, {}", row.called(tab), self.tells(row, k, k.faint).0) }));
        self.ground(ui, r, &resp, on, self.groups.detail == Some(Line::File(v)), k);
        if self.cursor == Some(id) && self.sel.len() > 1 && self.groups.on_title != Some(id) {
            // Where the keyboard is.
            ui.painter().rect_stroke(r.shrink(0.5), 0.0, Stroke::new(1.0, k.accent_text), StrokeKind::Inside);
        }
        let picked = row.item.picked;
        let y = r.center().y;
        let t = Rect::from_center_size(pos2(r.left() + 12.0, y), vec2(14.0, 14.0));
        icon(ui.painter(), t, Icon::Tick(picked), if picked { k.accent } else { k.faint });
        let box_ = ui.interact(t.expand(4.0), ui.scope_id().with(("tick", id)), Sense::hover());
        box_.widget_info(|| egui::WidgetInfo::selected(Role::CheckBox, true, picked, format!("Use {}", row.name)));
        let lay = |x: f32, g: std::sync::Arc<egui::Galley>| ui.painter().galley(pos2(x, y - g.size().y / 2.0), g, k.text);
        let group = &self.groups.list[self.groups.of(v)];
        let info = &row.item.info;
        let mut x = r.left() + WORDS;
        let num = number(info, group.seasons);
        if !num.is_empty() || info.kind.is_series() || info.kind == Kind::Music {
            let w = if group.seasons || info.episodes.is_empty() && info.kind.is_series() { 60.0 } else { 26.0 };
            lay(x, text(ui, &num, bold(14.0), k.text, w));
            x += w + 6.0;
        }
        let end = r.right() - 6.0;
        if tab == Tab::Rename {
            // Where all stand alike the heading has said how.
            let words = group.stands.len() > 1;
            let b = Rect::from_min_max(pos2(end - if words { 122.0 } else { 20.0 }, r.top()), pos2(end, r.bottom()));
            self.state(ui, b, row, words, k);
            let end = b.left() - 10.0;
            let mid = x + (end - x) * if words { 0.44 } else { 0.42 };
            let good = matches!(stand, Stand::Ready | Stand::Read | Stand::Right | Stand::Done) && !row.shown.is_empty();
            let (name, c) = if good {
                let name = self.written(row, own(info)).unwrap_or_else(|| last(&row.shown).to_owned());
                let new = !wmr_core::text::key(&row.name).contains(&wmr_core::text::key(&name));
                (name, if stand == Stand::Right || !picked { k.dim } else if new && stand != Stand::Read { k.accent_text } else { k.text })
            } else {
                (row.says(), mark(row, k).1)
            };
            lay(x, text(ui, &name, font(14.0), c, mid - x - 12.0));
            lay(mid, self.old_name(ui, row, end - mid, k));
        } else {
            let mid = x + (end - x) * 0.55;
            lay(x, text(ui, &row.called(tab), font(13.0), if picked { k.text } else { k.dim }, mid - x - 12.0));
            if let (Tab::Convert, Some(Ok(f))) = (tab, &row.conv) && *f < 1.0 {
                let b = Rect::from_min_size(pos2(mid, y - 3.0), vec2((end - mid - 40.0).clamp(20.0, 220.0), 6.0));
                ui.painter().rect_filled(b, 3.0, k.line);
                ui.painter().rect_filled(Rect::from_min_size(b.min, vec2(b.width() * f, 6.0)), 3.0, k.accent);
                lay(b.right() + 8.0, text(ui, &format!("{:.0}%", f * 100.0), font(12.0), k.dim, 40.0));
            } else if tab == Tab::Subtitles && row.slots.len() > 1 {
                // Each language has its own colour.
                let mut at = mid;
                for (s, c) in crate::subs_page::parts(&row.slots, k) {
                    if end - at > 30.0 {
                        let g = text(ui, &s, font(12.0), c, end - at);
                        let w = g.size().x + 12.0;
                        lay(at, g);
                        at += w;
                    }
                }
            } else {
                let (s, c, more) = self.tells(row, k, k.dim);
                let g = text(ui, &s, font(12.0), c, end - mid);
                let w = g.size().x + 8.0;
                lay(mid, g);
                if !more.is_empty() && end - mid - w > 60.0 {
                    lay(mid + w, text(ui, &more, font(12.0), k.dim, end - mid - w));
                }
            }
        }
        let says = self.tells_all(row);
        let pos = resp.interact_pointer_pos();
        if resp.clicked() {
            if pos.is_some_and(|p| p.x < r.left() + WORDS - 2.0) {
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
                self.follow = true;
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
        resp.on_hover_ui(|ui| crate::table::tip(ui, &self.rows[i], &says));
    }

    fn detail_row(&mut self, ui: &mut Ui, r: Rect, k: &Colors) {
        let Some(i) = self.current() else { return };
        let whole = matches!(self.groups.detail, Some(Line::Title(g)) if self.groups.list.get(g).is_some_and(|t| t.len() > 1));
        let mut b = r;
        b.min.x += self.groups.shape.left();
        ui.painter().rect_filled(b, 0.0, k.raised);
        ui.painter().rect_filled(Rect::from_min_size(b.min, vec2(3.0, b.height())), 0.0, k.text);
        wmr_ui::tour::put(ui.ctx(), "details", b.intersect(ui.clip_rect()));
        let inner = Rect::from_min_max(b.min + vec2(WORDS, 2.0), pos2(b.right() - 12.0, f32::INFINITY));
        let mut ui = ui.new_child(UiBuilder::new().id_salt(("detail", self.rows[i].id)).max_rect(inner).layout(Layout::top_down(Align::Min)));
        ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
        self.detail(&mut ui, i, whole);
        let high = (ui.min_rect().bottom() - r.top() + 8.0).ceil();
        if (high - self.groups.detail_high).abs() > 0.5 {
            self.groups.detail_high = high;
            self.groups.lay();
            ui.ctx().request_repaint();
        }
    }

    /// What is asked about a title of several files, under its heading.
    fn ask_block(&mut self, ui: &mut Ui, r: Rect, g: usize, k: &Colors) {
        let mut b = r;
        b.min.x += self.groups.shape.left();
        self.question(ui, b, g, k);
    }

    /// A question with its answers: titles by their covers, or what to do with odd data.
    fn question(&mut self, ui: &mut Ui, r: Rect, g: usize, k: &Colors) {
        let t = self.groups.list[g].clone();
        let Some(i) = t.ask.and_then(|id| self.at(id)) else { return };
        let row = &self.rows[i];
        let odd = row.stand() == Stand::Doubt;
        let free = !self.held_up() && (odd || !self.is_busy(crate::work::Lane::Other));
        let inner = Rect::from_min_max(r.min + vec2(WORDS, 10.0), r.max - vec2(6.0, 4.0));
        let beside = self.groups.shape.beside;
        let cands = row.cands.clone();
        // From the right: the ways out of it, then as many covers as there is room for.
        let outs = 156.0;
        let room = if beside { inner.width() - outs - 250.0 } else { inner.width() };
        let n = if odd { 0 } else { cands.len().min(((room / (CARD.x + 10.0)) as usize).clamp(1, 4)) };
        let cards = n as f32 * (CARD.x + 10.0);
        let words = if odd { inner.width() - 300.0 } else if beside { inner.width() - outs - cards - 6.0 } else { inner.width() - 260.0 };
        let head = if odd { "Is this right?".to_owned() } else { format!("Which {} is this?", t.noun()) };
        let why = if odd { row.says() } else { row.why.clone().unwrap_or_default() };
        let p = ui.painter();
        icon(p, Rect::from_center_size(inner.min + vec2(8.0, 11.0), vec2(16.0, 16.0)), Icon::Need, k.warn);
        p.galley(inner.min + vec2(24.0, 0.0), text(ui, &head, bold(17.0), k.text, words - 24.0), k.text);
        let name = marked(ui, &[(row.name.clone(), Piece::Kept)], FontId::monospace(12.0), k.text, words);
        p.galley(inner.min + vec2(0.0, 25.0), name, k.text);
        let mut j = egui::text::LayoutJob::simple(if t.len() > 1 { format!("{why}. The answer is for all {}", files(t.len())) } else { why }, font(12.0), if odd { k.warn } else { k.dim }, words);
        j.wrap.max_rows = 2;
        p.galley(inner.min + vec2(0.0, 45.0), p.layout_job(j), k.dim);
        let mut act = None;
        let y = if beside || odd { inner.top() } else { inner.top() + 72.0 };
        let ways = Rect::from_min_max(pos2(inner.right() - if odd { 290.0 } else if beside { outs - 12.0 } else { 256.0 }, inner.top() + if odd { 10.0 } else if beside { 14.0 } else { 0.0 }), inner.max);
        let dir = if beside || odd { Layout::top_down(Align::Min) } else { Layout::right_to_left(Align::Min) };
        let mut side = ui.new_child(UiBuilder::new().id_salt(("ask", &t.key)).max_rect(ways).layout(dir));
        side.spacing_mut().item_spacing = vec2(8.0, 4.0);
        if odd {
            side.with_layout(Layout::right_to_left(Align::Min), |ui| {
                for (name, yes) in [("Go by the old name", false), ("Use it anyway", true)] {
                    if ui.add_enabled(free, egui::Button::new(name)).clicked() {
                        act = Some(yes);
                    }
                }
            });
            if let Some(yes) = act {
                self.settle_odd(i, yes);
            }
            return;
        }
        let another = link(&mut side, &format!("Another {}", t.noun()), false).on_hover_text("Every result, and a search with other words").clicked();
        let old = side.add_enabled_ui(free, |ui| link(ui, "Go by the old name", false)).inner.clicked();
        let mut pick = None;
        // They stand out from what is behind them, chosen or not.
        let ground = if self.groups.detail == Some(Line::Title(g)) || self.view[t.from..t.to].iter().all(|i| self.sel.contains(&self.rows[*i].id)) { k.bg } else { k.raised };
        let at = if beside { pos2(inner.right() - outs - cards, inner.top()) } else { pos2(inner.left(), y) };
        for (n, f) in cands.iter().take(n).enumerate() {
            let b = Rect::from_min_size(at + vec2(n as f32 * (CARD.x + 10.0), 0.0), CARD);
            if self.candidate(ui, b, &t.key, f, free, ground) {
                pick = Some(f.clone());
            }
        }
        if another {
            self.pick_title(g, false, false);
            self.open_part(Part::Search);
        } else if old && free {
            for id in self.ids_of(g) {
                if let Some(n) = self.at(id) {
                    self.rows[n].why = None;
                }
            }
            self.plan();
        } else if let Some(f) = pick {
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

/// The name itself, without its folders.
pub fn last(s: &str) -> &str {
    s.rsplit(['/', '\\']).next().unwrap_or(s)
}
