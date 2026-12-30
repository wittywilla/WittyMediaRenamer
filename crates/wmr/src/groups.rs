//! The files under their titles: a show, film or album, with what is asked about it. It stands on the same `view` as
//! everything else, put in the order of the titles, so selecting, ticking and every key mean the same on every page.

use std::collections::{BTreeSet, HashMap};

use eframe::egui::{self, Key, Modifiers as M};
use wmr_core::job;
use wmr_core::model::Kind;
use wmr_core::settings::Layout as Arrange;

use crate::app::{App, Row, Stand};
use crate::bars::{files, thousands};
use crate::issues::What;
use crate::work::Id;

#[derive(Clone, Default)]
pub struct Group {
    pub key: String,
    pub title: String,
    pub year: String,
    pub sub: String,
    pub poster: String,
    /// The folder its files go to.
    pub folder: String,
    pub kind: Kind,
    /// Its files, as places in the view.
    pub from: usize,
    pub to: usize,
    pub picked: usize,
    /// How many stand where, best first.
    pub stands: Vec<(Stand, usize)>,
    /// How many have an issue that holds them back.
    pub look: usize,
    /// Files of more than one season.
    pub seasons: bool,
}

impl Group {
    pub fn len(&self) -> usize {
        self.to - self.from
    }

    pub fn square(&self) -> bool {
        matches!(self.kind, Kind::Music | Kind::Audiobook)
    }

    /// Whether all its files stand like this.
    pub fn all(&self, s: Stand) -> bool {
        self.stands.len() == 1 && self.stands[0].0 == s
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
pub enum Line {
    Title(usize),
    /// A question, asked about the file at this place in the view.
    Ask(usize),
    /// A season begins with this file.
    Season(usize),
    /// A place in the view.
    File(usize),
    /// What can be seen and changed about the line above.
    Detail,
}

impl Line {
    /// Whether the keyboard goes past it.
    fn is_passed(self) -> bool {
        matches!(self, Line::Ask(_) | Line::Detail | Line::Season(_))
    }
}

/// How high each line is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sizes {
    pub title: f32,
    pub ask: f32,
    pub file: f32,
    /// Below this many files a title has no line of its own.
    pub least: usize,
}

impl Default for Sizes {
    fn default() -> Sizes {
        Sizes { title: 22.0, ask: 22.0, file: 22.0, least: 2 }
    }
}

impl Sizes {
    pub fn of(comfortable: bool, small: bool) -> Sizes {
        match (comfortable, small) {
            (false, _) => Sizes::default(),
            (true, false) => Sizes { title: 30.0, ask: 116.0, file: 60.0, least: 7 },
            (true, true) => Sizes { title: 28.0, ask: 116.0, file: 52.0, least: 7 },
        }
    }
}

#[derive(Default)]
pub struct Groups {
    pub list: Vec<Group>,
    /// Every title, also those that aren't shown because another one is chosen.
    pub titles: Vec<Group>,
    /// The one title that is shown, where they are listed at the left.
    pub only: Option<String>,
    /// Closed by a person.
    shut: BTreeSet<String>,
    /// Where each line begins, and how high it is.
    pub lines: Vec<(f32, f32, Line)>,
    pub high: f32,
    pub sizes: Sizes,
    /// The questions, by the place they are asked at: under the title, or under their file.
    asks: HashMap<usize, (bool, What)>,
    /// The seasons of the files of the one title that is shown.
    season_at: Vec<Option<u32>>,
    /// The current file stands for its whole title.
    pub on_title: Option<Id>,
    /// Pictures for which what was gone to is still brought into sight: heights are known only once drawn.
    pub chase: u8,
    /// The line whose details are open, and how high they were when last drawn.
    pub detail: Option<Line>,
    pub detail_high: f32,
    /// What is open in the details of a file.
    pub part: Option<(Id, crate::side::Part)>,
    /// The panel with issues and details is open.
    pub more: bool,
    /// The file whose details are open in the list.
    pub under: Option<Id>,
    /// The film was started from further down, and is brought into sight.
    pub show_film: bool,
    /// A title to bring to the top.
    pub go: Option<usize>,
    /// The first file in sight, as a place in the view.
    pub first: usize,
    /// Something changed that moves questions: they are gathered again soon.
    pub stale: bool,
}

impl Groups {
    /// Whether a title has a line of its own.
    pub fn headed(&self, g: usize) -> bool {
        self.only.is_none() && self.list[g].len() >= self.sizes.least
    }

    pub fn is_open(&self, g: usize) -> bool {
        !self.headed(g) || !self.shut.contains(&self.list[g].key)
    }

    /// The title of a place in the view.
    pub fn of(&self, at: usize) -> usize {
        self.list.partition_point(|g| g.to <= at).min(self.list.len().saturating_sub(1))
    }

    /// The title of a file.
    pub fn group_of(&self, view: &[usize], i: usize) -> Option<&Group> {
        let at = view.iter().position(|x| *x == i)?;
        self.list.get(self.of(at)).filter(|g| (g.from..g.to).contains(&at))
    }

    /// The line of a place in the view, or of its title when that is closed.
    fn line_of(&self, v: usize) -> Line {
        let g = self.of(v);
        if self.is_open(g) { Line::File(v) } else { Line::Title(g) }
    }

    pub fn place(&self, l: Line) -> Option<usize> {
        self.lines.iter().position(|x| x.2 == l)
    }

    pub fn lay(&mut self) {
        let mut out: Vec<(f32, f32, Line)> = Vec::with_capacity(self.list.len() + self.list.last().map_or(0, |g| g.to));
        let mut y = 0.0;
        let detail = self.detail_high.max(60.0);
        let s = self.sizes;
        // Titles to choose from are shown by their posters where there is room.
        let ask = |v: usize| if s.ask < 30.0 || self.asks.get(&v).is_some_and(|a| a.1 == What::Matches) { s.ask } else { 34.0 };
        let mut put = |h: f32, l: Line| {
            out.push((y, h, l));
            y += h;
            if self.detail == Some(l) {
                out.push((y, detail, Line::Detail));
                y += detail;
            }
        };
        for g in 0..self.list.len() {
            let t = &self.list[g];
            let headed = self.headed(g);
            if headed {
                put(s.title, Line::Title(g));
            }
            let open = self.is_open(g);
            // What is asked about all of it stands over its files.
            if headed || self.only.is_some() {
                for v in (t.from..t.to).filter(|v| self.asks.get(v).is_some_and(|a| a.0)) {
                    put(ask(v), Line::Ask(v));
                }
            }
            if !open {
                continue;
            }
            let mut season = None;
            for v in t.from..t.to {
                if self.only.is_some() && t.seasons {
                    let now = self.season_at.get(v - t.from).copied().flatten();
                    if now != season || v == t.from {
                        season = now;
                        put(s.title, Line::Season(v));
                    }
                }
                put(s.file, Line::File(v));
                let below = self.asks.get(&v).is_some_and(|a| !a.0 || !(headed || self.only.is_some()));
                if below {
                    put(ask(v), Line::Ask(v));
                }
            }
        }
        self.high = y + 12.0;
        self.lines = out;
    }

    pub fn set_open(&mut self, g: usize, on: bool) {
        let key = self.list[g].key.clone();
        if on { self.shut.remove(&key) } else { self.shut.insert(key) };
        self.lay();
    }

    pub fn open_all(&mut self, on: bool) {
        self.shut = if on { BTreeSet::new() } else { self.list.iter().map(|g| g.key.clone()).collect() };
        self.lay();
    }
}

pub fn key_of(r: &Row) -> String {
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

impl App {
    /// Puts the view in the order of its titles, and finds what has to be asked.
    pub fn gather(&mut self) {
        let mut at: HashMap<String, usize> = HashMap::new();
        let mut list: Vec<(Group, Vec<usize>)> = Vec::new();
        // For each title: what is asked, for how many, and of which file first.
        let mut asks: Vec<Vec<(What, usize, usize)>> = Vec::new();
        for &i in &self.view {
            let r = &self.rows[i];
            let key = key_of(r);
            let g = *at.entry(key).or_insert_with_key(|key| {
                list.push((first_of(r, key.clone()), Vec::new()));
                asks.push(Vec::new());
                list.len() - 1
            });
            let (t, all) = &mut list[g];
            if let Some(w) = self.what(r).filter(|w| w.holds()) {
                t.look += 1;
                match asks[g].iter_mut().find(|a| a.0 == w) {
                    Some(a) => a.1 += 1,
                    None => asks[g].push((w, 1, all.len())),
                }
            }
            all.push(i);
            let s = r.stand();
            t.picked += usize::from(r.item.picked);
            match t.stands.iter_mut().find(|x| x.0 == s) {
                Some(x) => x.1 += 1,
                None => t.stands.push((s, 1)),
            }
            if t.poster.is_empty() && let Some(f) = &r.item.found {
                t.poster.clone_from(if f.thumb.is_empty() { &f.poster } else { &f.thumb });
            }
            if t.folder.is_empty() && let Some((dirs, _)) = r.shown.split_once(['/', '\\']) {
                dirs.clone_into(&mut t.folder);
            }
        }
        // Where the titles are listed at the left, one of them is shown.
        let s = &mut self.groups;
        s.only = s.only.take().filter(|k| self.st.layout == Arrange::Left && at.contains_key(k));
        let only = s.only.as_ref().map(|k| at[k]);
        self.view.clear();
        let today = jiff::Timestamp::now().strftime("%Y-%m-%d").to_string();
        let (mut out, mut titles, mut places) = (Vec::with_capacity(list.len()), Vec::new(), HashMap::new());
        let left = self.st.layout == Arrange::Left;
        for (g, (mut t, all)) in list.into_iter().enumerate() {
            let shown = only.is_none_or(|o| o == g);
            t.from = self.view.len();
            t.to = t.from + all.len();
            t.sub = if all.len() == 1 { self.rows[all[0]].name.clone() } else { self.about_files(&mut t, &all, &today) };
            t.stands.sort_by_key(|s| std::cmp::Reverse(s.0));
            if left {
                titles.push(t.clone());
            }
            if !shown {
                continue;
            }
            for (w, n, first) in &asks[g] {
                places.insert(t.from + first, (*n > 1, *w));
            }
            if only.is_some() {
                self.groups.season_at = all.iter().map(|i| self.rows[*i].item.info.season).collect();
            }
            self.view.extend(all);
            out.push(t);
        }
        let s = &mut self.groups;
        (s.list, s.titles, s.asks, s.stale) = (out, titles, places, false);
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

    pub fn ids_of(&self, g: usize) -> Vec<Id> {
        let t = &self.groups.list[g];
        self.view[t.from..t.to].iter().map(|i| self.rows[*i].id).collect()
    }

    pub fn view_of(&self, id: Id) -> Option<usize> {
        self.view.iter().position(|i| self.rows[*i].id == id)
    }

    /// Selects one file, and shows it.
    pub fn go_row(&mut self, id: Id) {
        if self.view_of(id).is_none() && self.groups.only.take().is_some() {
            self.sift();
        }
        let Some(v) = self.view_of(id) else { return };
        self.go_file(v, false);
        self.groups.on_title = None;
    }

    /// Selects a whole title.
    pub fn pick_title(&mut self, g: usize, range: bool, toggle: bool) {
        let ids = self.ids_of(g);
        let first = ids[0];
        let began = self.anchor.filter(|_| range).and_then(|a| self.view_of(a));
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

    fn now(&self) -> Option<Line> {
        let c = self.cursor?;
        let v = self.view_of(c)?;
        let g = self.groups.of(v);
        let t = &self.groups.list[g];
        let whole = self.groups.on_title == Some(c) && t.from == v && self.groups.headed(g) && self.sel.len() >= t.len();
        Some(if whole { Line::Title(g) } else { self.groups.line_of(v) })
    }

    pub fn line_now(&self) -> Option<usize> {
        self.groups.place(self.now()?)
    }

    /// The line whose details unfold in the list.
    pub fn detail_line(&self) -> Option<Line> {
        let i = self.current().filter(|_| self.st.layout == Arrange::Row)?;
        if self.groups.under == Some(self.rows[i].id) { self.now() } else { None }
    }

    /// Whether issues and details of the current file are in sight.
    pub fn details_open(&self) -> bool {
        if self.st.layout == Arrange::Row { self.groups.under.is_some() && self.groups.under == self.cursor } else { self.groups.more }
    }

    pub fn show_details(&mut self, on: bool) {
        if self.st.layout == Arrange::Row {
            self.groups.under = self.cursor.filter(|_| on);
            self.follow |= on;
        } else {
            self.groups.more = on;
        }
    }

    /// Goes to a file, opening its title where it is hidden.
    fn go_file(&mut self, v: usize, range: bool) {
        let g = self.groups.of(v);
        if !self.groups.is_open(g) {
            self.groups.set_open(g, true);
        }
        self.pick(v, range, false);
        // A range that began on a closed title has all of it.
        if range && let Some(a) = self.anchor.and_then(|a| self.view_of(a)) {
            let g = self.groups.of(a);
            if !self.groups.is_open(g) {
                self.sel.extend(self.ids_of(g));
            }
        }
        self.follow = true;
    }

    /// Up and down over titles and files, left and right to close and open. The other keys are the same everywhere.
    pub fn title_keys(&mut self, ctx: &egui::Context) {
        if self.view.is_empty() || self.groups.list.is_empty() || self.review.is_some() || self.modal_open() || egui::Popup::is_any_open(ctx) || ctx.text_edit_focused() {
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
                    } else {
                        self.groups.set_open(g, side > 0);
                    }
                }
                Line::File(v) if side < 0 && self.groups.headed(self.groups.of(v)) => self.pick_title(self.groups.of(v), false, false),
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
            let skip = |l: Line| l.is_passed() || (range && matches!(l, Line::Title(g) if self.groups.is_open(g)));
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
                Line::File(v) => {
                    self.go_file(v, range);
                    self.groups.on_title = None;
                }
                _ => {}
            }
            return;
        }
    }

    /// Gives the lines their places again when what is open changed, and keeps the current one where it was on screen.
    pub fn settle(&mut self, small: bool) -> bool {
        let (want, sizes) = (self.detail_line(), Sizes::of(self.st.comfortable, small));
        let s = &mut self.groups;
        if (want, sizes) == (s.detail, s.sizes) {
            return false;
        }
        let now = self.now();
        let s = &mut self.groups;
        let y = |s: &Groups| now.and_then(|l| s.place(l)).map(|n| s.lines[n].0);
        let old = y(s);
        (s.detail, s.sizes) = (want, sizes);
        s.lay();
        let Some((a, b)) = old.zip(y(s)).filter(|(a, b)| a != b) else { return false };
        self.scrolled = (self.scrolled + b - a).max(0.0);
        true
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
