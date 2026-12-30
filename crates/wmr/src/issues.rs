//! What is wrong with a file, or not sure about it: each issue in a few words, why, and every way to fix it. The list, the
//! panel and the page for questions all show the same ones.

use eframe::egui::{self, Color32, CursorIcon, Rect, Response, Role, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use wmr_core::chars::Way;
use wmr_core::job::{self, Numbering};
use wmr_core::lookup::Found;
use wmr_core::model::Kind;
use wmr_ui::theme::{Colors, bold, colors, font};

use crate::app::{App, Row, Stand, Tab};
use crate::bars::files;
use crate::saves::Fate;
use crate::side::Part;
use crate::subs_page::{Slot, State};
use crate::table::text;
use crate::work::{Id, Lane};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What {
    Failed,
    /// What a service sent looks wrong.
    Odd,
    /// More than one title fits.
    Matches,
    NoMatch,
    Clash,
    /// The number isn't in the order that is used.
    Numbers,
    NoNumber,
    /// The drive can't store these characters.
    Signs,
    NoName,
    /// Only read from the old name.
    Guess,
    /// Renamed, but not all of its info was saved.
    Info,
    Sync,
    Copy,
}

impl What {
    /// Whether it holds the file back. A guess only waits for its tick.
    pub fn holds(self) -> bool {
        !matches!(self, What::Guess | What::Info)
    }
}

#[derive(Clone)]
pub enum Act {
    Take(Box<Found>),
    /// Use what looked wrong all the same.
    Anyway,
    OldName,
    /// The guessed name is right.
    Accept,
    Search,
    Words,
    Type,
    Number,
    Leave,
    Again,
    Order(String),
    Signs(Way),
    Info,
    Fits(usize),
    Shift(usize, f64),
    Another(usize),
    Fate(Fate),
}

#[derive(Clone)]
pub struct Answer {
    pub text: String,
    /// What it comes to, where that isn't plain.
    pub gives: String,
    pub act: Act,
}

fn a(text: impl Into<String>, act: Act) -> Answer {
    Answer { text: text.into(), gives: String::new(), act }
}

#[derive(Clone)]
pub struct Issue {
    pub what: What,
    pub head: String,
    pub why: String,
    /// The answers, by number.
    pub answers: Vec<Answer>,
    /// Other ways out.
    pub more: Vec<Answer>,
}

fn is_clash(r: &Row) -> bool {
    r.stand() == Stand::Blocked && r.clash.is_some()
}

/// What to call it in the middle of a sentence.
fn noun(k: Kind) -> (&'static str, &'static str) {
    match k {
        Kind::Movie => ("film", "films"),
        Kind::Episode | Kind::Anime => ("show", "shows"),
        Kind::Game => ("game", "games"),
        Kind::Book | Kind::Audiobook => ("book", "books"),
        Kind::Music | Kind::MusicVideo => ("song", "songs"),
        _ => ("title", "titles"),
    }
}

pub fn titled(f: &Found) -> String {
    format!("{}{}", f.title, f.year.map(|y| format!(" ({y})")).unwrap_or_default())
}

impl App {
    /// The issue of a file on the page that is open, without its words: cheap enough to ask of every file.
    pub fn what(&self, r: &Row) -> Option<What> {
        match self.listed() {
            Tab::Subtitles => return r.slots.iter().any(Slot::waits).then_some(What::Sync),
            Tab::Convert => return r.held.is_some().then_some(What::Copy),
            Tab::Rename => {}
            _ => return None,
        }
        if r.leave {
            return None;
        }
        Some(match r.stand() {
            Stand::Failed => What::Failed,
            Stand::Doubt => What::Odd,
            Stand::Choose if r.cands.is_empty() => What::NoMatch,
            Stand::Choose => What::Matches,
            Stand::Blocked if is_clash(r) => What::Clash,
            Stand::Blocked if !r.item.problem.is_empty() && r.item.found.is_some() => What::Numbers,
            Stand::Blocked if r.item.info.kind.is_series() && r.item.info.sxe().is_empty() => What::NoNumber,
            Stand::Blocked if !r.odd.is_empty() && r.says().starts_with("This drive") => What::Signs,
            Stand::Blocked => What::NoName,
            Stand::Read => What::Guess,
            Stand::Done if r.lacks.is_some() => What::Info,
            _ => return None,
        })
    }

    /// The same in words, with its answers.
    pub fn issue(&self, i: usize) -> Option<Issue> {
        let r = &self.rows[i];
        let what = self.what(r)?;
        let (one, many) = noun(r.item.info.kind);
        let search = || a("Search again with different words", Act::Words);
        let own = || a("Type the title yourself", Act::Type);
        let leave = || a("Don't rename this file", Act::Leave);
        let says = r.says();
        let mut more = vec![search(), own(), leave()];
        let (head, why, answers) = match what {
            What::Failed => ("This file couldn't be renamed", says, vec![a("Try again", Act::Again)]),
            What::Odd => {
                let d = &r.doubts[0];
                let value = if d.value.is_empty() { String::new() } else { format!(": {}", d.value.chars().take(80).collect::<String>()) };
                ("Title looks wrong", format!("{} sent something odd. {}{value}", d.source, d.what), vec![a("Use it anyway", Act::Anyway), a("Use the guessed name", Act::OldName)])
            }
            What::Matches => {
                let mut list: Vec<&Found> = Vec::new();
                for f in r.cands.iter() {
                    // The same title from a second service is no other answer.
                    if list.len() < 4 && !list.iter().any(|x| x.year == f.year && x.kind.is_series() == f.kind.is_series() && wmr_core::text::key(&x.title) == wmr_core::text::key(&f.title)) {
                        list.push(f);
                    }
                }
                let key = |f: &Found| wmr_core::text::key(&f.title);
                let same = list.len() > 1 && list.iter().take(2).all(|f| key(f) == key(list[0]));
                let why = match (same, r.item.read.year) {
                    (true, None) => format!("The file name has no year, and more than one {one} is called {}.", list[0].title),
                    (true, _) => format!("More than one {one} is called {}.", list[0].title),
                    _ if list.len() == 1 => format!("This {one} was found, but its name isn't quite the same as the file's."),
                    _ => format!("Several {many} have almost the same name."),
                };
                let head = match list.len() {
                    1 => "Is this the right match?",
                    2 => "Two possible matches",
                    _ => "Several possible matches",
                };
                let answers = list.into_iter().map(|f| Answer { text: titled(f), gives: format!("found on {}", f.source.label()), act: Act::Take(Box::new(f.clone())) }).collect();
                more.insert(2, a("Use the guessed name", Act::OldName));
                (head, why, answers)
            }
            What::NoMatch if says == "Not found" => ("No match found online", "The new name is a guess from the old file name.".into(), vec![a("Search again", Act::Search), a("Use the guessed name", Act::OldName)]),
            What::NoMatch => ("The online search didn't work", says, vec![a("Search again", Act::Search), a("Use the guessed name", Act::OldName)]),
            What::Clash => ("Name conflict", if says.ends_with("would get the same name") { format!("{}, so one would overwrite the other.", says.replace("would get", "gets")) } else { format!("{says}.") }, vec![a("Don't rename this file", Act::Leave)]),
            What::Numbers => {
                more.insert(0, a("Type the episode number yourself", Act::Number));
                ("How are these episodes numbered?", format!("{says}. The files may follow another order."), self.orders_for(r))
            }
            What::NoNumber => ("Episode number missing", "The file name doesn't say which episode this is.".into(), vec![a("Type the episode number", Act::Number)]),
            What::Signs => (
                "This drive can't store some characters",
                says,
                vec![a(format!("Replace them: {}", Way::Plain.label()), Act::Signs(Way::Plain)), a(format!("Replace them: {}", Way::LookAlike.label()), Act::Signs(Way::LookAlike))],
            ),
            What::NoName => ("No new name yet", says, vec![a("Type the title yourself", Act::Type)]),
            What::Guess if r.ok => return None,
            What::Guess => ("Not looked up yet", "The new name is a guess from the old file name.".into(), vec![a("Search online", Act::Search), a("Use the guessed name", Act::Accept)]),
            What::Info => {
                more.clear();
                ("Some info wasn't saved", r.lacks.clone().unwrap_or_default(), vec![a("Save the info again", Act::Info)])
            }
            What::Sync => {
                let (n, s) = r.slots.iter().enumerate().find(|(_, s)| s.waits())?;
                more.clear();
                let why = match &s.state {
                    State::Got(g) => g.doubts.first().cloned().unwrap_or_else(|| g.pick.why.to_owned()),
                    _ => String::new(),
                };
                let mut v = vec![a("Yes", Act::Fits(n)), a("Too early", Act::Shift(n, 0.5)), a("Too late", Act::Shift(n, -0.5))];
                if self.has_another(r, n) {
                    v.push(a("Try another one", Act::Another(n)));
                }
                let l = s.want.label();
                (if r.slots.len() > 1 { return Some(Issue { what, head: format!("Is the {l} subtitle in sync?"), why, answers: v, more }) } else { "Is this subtitle in sync?" }, why, v)
            }
            What::Copy => {
                let h = r.held.as_ref()?;
                more.clear();
                let mut v = vec![a("Keep it anyway", Act::Fate(Fate::Keep))];
                if wmr_core::estimate::gentler(&h.preset).is_some() {
                    v.push(a("Convert again at higher quality", Act::Fate(Fate::Again)));
                }
                v.push(a("Delete the copy", Act::Fate(Fate::Discard)));
                ("The converted copy may be damaged", format!("{}. Your original is safe.", h.made.doubts.join(". ")), v)
            }
        };
        if matches!(what, What::Clash) {
            more.pop();
        }
        Some(Issue { what, head: head.into(), why, answers, more })
    }

    /// The orders in which a file's number is an episode.
    fn orders_for(&self, r: &Row) -> Vec<Answer> {
        let Some(key) = r.item.found.as_ref().map(job::show_key) else { return Vec::new() };
        let Some(all) = self.orders.get(&key) else { return Vec::new() };
        let n = self.numbering.get(&key).cloned().unwrap_or_default();
        let Some(to) = all.iter().find(|o| o.key == n.to).or(all.first()) else { return Vec::new() };
        all.iter()
            .filter_map(|o| {
                let mut info = r.item.read.clone();
                let e = wmr_core::lookup::number(&mut info, o, to)?;
                let gives = format!("{} becomes S{:02}E{:02} {}", r.item.read.sxe(), e.season, e.number, e.title);
                Some(Answer { text: o.label.clone(), gives, act: Act::Order(o.key.clone()) })
            })
            .take(4)
            .collect()
    }

    /// The files of the same title in the list with the same issue, this one first.
    pub fn alike(&self, i: usize) -> Vec<Id> {
        let id = self.rows[i].id;
        let what = self.what(&self.rows[i]);
        let mut out = vec![id];
        if let Some(t) = self.groups.group_of(&self.view, i) {
            out.extend(self.view[t.from..t.to].iter().map(|n| &self.rows[*n]).filter(|r| r.id != id && self.what(r) == what).map(|r| r.id));
        }
        out
    }

    /// Does what an answer says: for one file, or for all of its title with the same issue.
    pub fn act(&mut self, i: usize, act: &Act, ids: &[Id]) {
        if self.held_up() && !matches!(act, Act::Fits(_) | Act::Shift(..)) {
            return self.toast("Wait until the running job is done", false);
        }
        let id = self.rows[i].id;
        let all = |a: &mut App, f: &dyn Fn(&mut Row)| {
            for id in ids {
                if let Some(n) = a.at(*id) {
                    f(&mut a.rows[n]);
                }
            }
            a.form.of = None;
            a.plan();
        };
        match act {
            Act::Take(f) => self.choose_for(i, (**f).clone(), Some(ids)),
            Act::Anyway => all(self, &|r| r.allowed = true),
            Act::OldName => all(self, &|r| {
                (r.why, r.ok) = (None, true);
                r.doubts = Default::default();
                if r.item.found.is_some() {
                    let it = r.edit();
                    it.info = it.read.clone();
                    (it.found, it.ep) = (None, None);
                }
                r.edit().picked = true;
            }),
            Act::Accept => all(self, &|r| {
                r.ok = true;
                r.edit().picked = true;
            }),
            Act::Leave => all(self, &|r| r.leave = true),
            Act::Again => all(self, &|r| r.done = None),
            Act::Search => {
                self.sel = ids.iter().copied().collect();
                (self.cursor, self.anchor) = (Some(id), Some(id));
                self.look_up(false);
            }
            Act::Words | Act::Type | Act::Number => {
                self.go_row(id);
                if ids.len() > 1 {
                    self.sel.extend(ids);
                }
                self.open_part(match act {
                    Act::Words => Part::Search,
                    Act::Type => Part::Fields,
                    _ => Part::Number,
                });
            }
            Act::Order(o) => {
                let Some(key) = self.rows[i].item.found.as_ref().map(job::show_key) else { return };
                let n = self.numbering.entry(key.clone()).or_insert_with(Numbering::default);
                n.from.clone_from(o);
                self.renumber(&key);
            }
            Act::Signs(w) => {
                self.st.chars.way = *w;
                self.changed();
            }
            Act::Info => self.info_again(i),
            Act::Fits(n) => {
                let Some(want) = self.rows[i].slots.get(*n).map(|s| (s.want.clone(), s.timing)) else { return };
                for id in ids {
                    let Some(r) = self.at(*id) else { continue };
                    for s in self.rows[r].slots.iter_mut().filter(|s| s.want == want.0 && matches!(s.state, State::Got(_))) {
                        (s.take, s.timing) = (true, want.1);
                    }
                }
                self.watch = None;
                self.preview.show_words(None);
            }
            Act::Shift(n, by) => {
                if let Some(s) = self.rows[i].slots.get_mut(*n) {
                    s.timing.offset = (s.timing.offset + by).clamp(-600.0, 600.0);
                }
                self.go_row(id);
                self.watch_slot(i, *n);
            }
            Act::Another(n) => self.another(i, *n),
            Act::Fate(f) => self.settle_held(ids, *f),
        }
        self.dirty = true;
        self.groups.stale = true;
    }

    /// The same from the keyboard: the answer with this number for the file at hand.
    pub fn answer_number(&mut self, n: usize) -> bool {
        let Some(i) = self.current() else { return false };
        let Some(x) = self.issue(i).and_then(|q| q.answers.into_iter().nth(n)) else { return false };
        let ids = if self.just_one { vec![self.rows[i].id] } else { self.alike(i) };
        // What can't be taken back is never done to more than one by a single key.
        let ids = if matches!(x.act, Act::Fate(_)) { vec![self.rows[i].id] } else { ids };
        self.act(i, &x.act, &ids);
        true
    }
}

/// A key drawn as a cap.
pub fn cap(ui: &Ui, at: egui::Pos2, s: &str, c: Color32) -> f32 {
    let g = ui.painter().layout_no_wrap(s.to_owned(), egui::FontId::monospace(10.5), c);
    let r = Rect::from_min_size(pos2(at.x, at.y - 7.5), vec2((g.size().x + 8.0).max(15.0), 15.0));
    ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0, c.gamma_multiply(0.75)), StrokeKind::Inside);
    ui.painter().galley(r.center() - g.size() / 2.0, g, c);
    r.width()
}

/// An answer in one line of the list. Gives where it ends and what happened to it.
pub fn pill(ui: &mut Ui, at: egui::Pos2, n: usize, s: &str, most: f32, on: bool, k: &Colors) -> (f32, Response) {
    let g = text(ui, s, font(12.0), if on { k.text } else { k.faint }, most - 32.0);
    let r = Rect::from_min_size(pos2(at.x, at.y - 9.0), vec2(g.size().x + 32.0, 18.0));
    let resp = ui.interact(r, ui.scope_id().with(("answer", at.y.to_bits(), n)), if on { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::labeled(Role::Button, on, s));
    if on && (resp.hovered() || resp.has_focus()) {
        ui.painter().rect_filled(r, 4.0, k.raised);
    }
    ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, k.warn), StrokeKind::Inside);
    let w = cap(ui, pos2(r.left() + 4.0, at.y), &n.to_string(), k.warn);
    ui.painter().galley(pos2(r.left() + w + 9.0, at.y - g.size().y / 2.0), g, k.text);
    (r.right(), resp.on_hover_cursor(CursorIcon::PointingHand))
}

/// An answer over the whole width of a card.
pub fn wide_answer(ui: &mut Ui, n: Option<usize>, x: &Answer, on: bool) -> bool {
    let k = colors(ui);
    let w = ui.available_width();
    let c = if on { k.text } else { k.faint };
    let left = if n.is_some() { 32.0 } else { 10.0 };
    let g = ui.painter().layout(x.text.clone(), font(12.5), if n.is_some() { c } else { k.dim }, w - left - 8.0);
    let more = (!x.gives.is_empty()).then(|| ui.painter().layout(x.gives.clone(), font(11.5), k.dim, w - left - 8.0));
    let high = g.size().y + more.as_ref().map_or(0.0, |m| m.size().y + 1.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w, (high + 8.0).max(24.0)), if on { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::labeled(Role::Button, on, &x.text));
    let p = ui.painter();
    if resp.hovered() && on || resp.has_focus() {
        p.rect_filled(r, 4.0, k.raised);
    } else {
        p.rect_filled(r, 4.0, k.bg.gamma_multiply(0.6));
    }
    match n {
        Some(n) => {
            p.rect_stroke(r, 4.0, Stroke::new(1.0, k.edge), StrokeKind::Inside);
            cap(ui, pos2(r.left() + 9.0, r.center().y), &n.to_string(), k.dim);
        }
        None => {
            let s = Stroke::new(1.0, k.edge);
            let r = r.shrink(0.5);
            for (a, b) in [(r.left_top(), r.right_top()), (r.right_top(), r.right_bottom()), (r.right_bottom(), r.left_bottom()), (r.left_bottom(), r.left_top())] {
                ui.painter().extend(egui::Shape::dashed_line(&[a, b], s, 3.0, 3.0));
            }
        }
    }
    let y = r.center().y - high / 2.0;
    let below = g.size().y + 1.0;
    ui.painter().galley(pos2(r.left() + left, y), g, c);
    if let Some(m) = more {
        ui.painter().galley(pos2(r.left() + left, y + below), m, k.dim);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

impl App {
    /// The issue of a file as a card, with whom an answer is for.
    pub fn issue_card(&mut self, ui: &mut Ui, i: usize, q: &Issue) {
        let k = colors(ui);
        let free = !self.held_up() || q.what == What::Sync;
        let ids = self.alike(i);
        let whole = matches!(q.what, What::Numbers | What::Signs);
        let mut hit = None;
        egui::Frame::new().fill(k.ask).stroke(Stroke::new(1.0, k.warn)).corner_radius(6).inner_margin(egui::Margin::symmetric(9, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.add(egui::Label::new(RichText::new(&q.head).font(bold(12.5)).color(k.warn)).wrap());
            if !q.why.is_empty() {
                ui.add(egui::Label::new(RichText::new(&q.why).size(12.0).color(k.dim)).wrap());
            }
            if ids.len() > 1 && !whole {
                ui.label(RichText::new("Apply to").size(11.5).color(k.dim));
                let mut one = self.just_one;
                let all = format!("All {}", files(ids.len()));
                if halves(ui, &mut one, [&all, "Only this file"], &k) {
                    self.just_one = one;
                }
            }
            for (n, x) in q.answers.iter().enumerate() {
                if wide_answer(ui, Some(n + 1), x, free) {
                    hit = Some(x.act.clone());
                }
            }
            for x in &q.more {
                if wide_answer(ui, None, x, free) {
                    hit = Some(x.act.clone());
                }
            }
        });
        let Some(act) = hit else { return };
        let one = self.just_one && !whole;
        let to = if one { vec![self.rows[i].id] } else { ids.clone() };
        // The others may be given the same afterwards.
        self.fixed = (one && ids.len() > 1 && !matches!(act, Act::Words | Act::Type | Act::Number | Act::Shift(..) | Act::Another(_))).then(|| (self.rows[i].id, act.clone(), ids.into_iter().skip(1).collect()));
        self.act(i, &act, &to);
    }

    /// After only one file was fixed: the same for the others.
    pub fn fixed_card(&mut self, ui: &mut Ui, i: usize) {
        let Some((id, act, rest)) = self.fixed.clone() else { return };
        if id != self.rows[i].id {
            return;
        }
        let rest: Vec<Id> = rest.into_iter().filter(|x| self.at(*x).is_some_and(|n| self.what(&self.rows[n]).is_some_and(What::holds))).collect();
        if rest.is_empty() {
            return;
        }
        let k = colors(ui);
        egui::Frame::new().fill(k.good.gamma_multiply(0.10)).stroke(Stroke::new(1.0, k.good)).corner_radius(6).inner_margin(egui::Margin::symmetric(9, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Fixed for this file").font(bold(12.5)).color(k.good));
            let more = if rest.len() == 1 { "1 other file of this title has the same issue.".to_owned() } else { format!("{} other files of this title have the same issue.", rest.len()) };
            ui.add(egui::Label::new(RichText::new(more).size(12.0).color(k.dim)).wrap());
            if ui.button(format!("Apply the same fix to {}", if rest.len() == 1 { "it".to_owned() } else { format!("all {}", rest.len()) })).clicked() {
                self.fixed = None;
                self.act(i, &act, &rest);
            }
        });
    }

    /// The questions, each once: a file of every title that has one.
    fn questions(&self) -> Vec<(usize, Vec<Id>)> {
        let mut out: Vec<(usize, Vec<Id>)> = Vec::new();
        let mut had: std::collections::HashSet<(usize, u8)> = Default::default();
        for (g, t) in self.groups.list.iter().enumerate() {
            for n in &self.view[t.from..t.to] {
                let Some(w) = self.what(&self.rows[*n]).filter(|w| w.holds()) else { continue };
                if had.insert((g, w as u8)) {
                    out.push((*n, self.alike(*n)));
                }
            }
        }
        out.sort_by_key(|(i, _)| self.what(&self.rows[*i]).map_or(0, |w| w as u8));
        out
    }

    /// How many questions there are, and files that wait for them.
    pub fn review_left(&self) -> (usize, usize) {
        let all = self.questions();
        (all.len(), all.iter().map(|q| q.1.len()).sum())
    }

    pub fn review_open(&mut self) {
        if !self.rows.iter().any(|r| self.what(r).is_some_and(What::holds)) {
            return self.toast("No file needs your answer", true);
        }
        if self.filter != Default::default() || !self.find.is_empty() || self.kind_only.is_some() {
            (self.filter, self.kind_only, self.from_only) = Default::default();
            self.find.clear();
            self.sift();
        }
        self.review = Some(Default::default());
    }

    /// All questions, one after the other.
    pub fn review_page(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let all = self.questions();
        let Some(mut rv) = self.review.take() else { return };
        // One that was answered makes room for the next.
        let now = all.iter().position(|(i, _)| Some(self.rows[*i].id) == rv.at).or_else(|| all.iter().position(|(i, _)| !rv.skipped.contains(&self.rows[*i].id)));
        let Some(now) = now else {
            // Answers are still being worked out, or there is nothing left.
            if self.is_busy(Lane::Plan) || self.is_busy(Lane::Other) || self.is_busy(Lane::Match) {
                self.review = Some(rv);
                ui.centered_and_justified(|ui| ui.spinner());
            }
            return;
        };
        let (i, ids) = all[now].clone();
        let id = self.rows[i].id;
        if rv.at != Some(id) {
            (rv.at, rv.pick) = (Some(id), 0);
            self.just_one = false;
            self.go_row(id);
        }
        let Some(q) = self.issue(i) else { return };
        let area = ui.available_rect_before_wrap();
        ui.allocate_rect(area, Sense::hover());
        let small = area.width() < 1000.0;
        let left = Rect::from_min_size(area.min, vec2(if small { 220.0 } else { 300.0 }, area.height()));
        ui.painter().rect_filled(left, 0.0, k.hover);
        ui.painter().vline(left.right(), left.y_range(), Stroke::new(1.0, k.line));
        let mut l = ui.new_child(UiBuilder::new().id_salt("review-list").max_rect(left.shrink2(vec2(0.0, 6.0))));
        let mut go = None;
        egui::ScrollArea::vertical().id_salt("review-list").auto_shrink([false, false]).show(&mut l, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut last = None;
            for (n, (at, ids)) in all.iter().enumerate() {
                let w = self.what(&self.rows[*at]);
                if last != w {
                    last = w;
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        ui.label(RichText::new(self.issue(*at).map_or(String::new(), |q| q.head.to_uppercase())).size(10.5).color(k.faint));
                    });
                }
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
                let title = crate::table::title_of(&self.rows[*at]).to_owned();
                resp.widget_info(|| egui::WidgetInfo::selected(Role::ListItem, true, n == now, format!("{title}, {}", files(ids.len()))));
                if n == now || resp.hovered() {
                    ui.painter().rect_filled(r, 0.0, if n == now { k.sel } else { k.raised });
                }
                if n == now {
                    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0.0, k.warn);
                }
                self.cover(ui, Rect::from_center_size(r.left_center() + vec2(18.0, 0.0), vec2(12.0, 18.0)), *at);
                let g = text(ui, &files(ids.len()), font(11.5), k.dim, 90.0);
                let room = r.width() - 32.0 - g.size().x - 20.0;
                ui.painter().galley(pos2(r.right() - 12.0 - g.size().x, r.center().y - g.size().y / 2.0), g, k.dim);
                let g = text(ui, &title, bold(12.5), k.text, room);
                ui.painter().galley(pos2(r.left() + 32.0, r.center().y - g.size().y / 2.0), g, k.text);
                if resp.clicked() {
                    go = Some(self.rows[*at].id);
                }
            }
        });
        if go.is_some() {
            (rv.at, rv.pick) = (go, 0);
            self.review = Some(rv);
            if let Some(id) = go {
                self.go_row(id);
            }
            return;
        }
        let body = Rect::from_min_max(pos2(left.right() + 26.0, area.top() + 16.0), area.max - vec2(26.0, 12.0));
        let foot = Rect::from_min_max(pos2(body.left(), body.bottom() - 40.0), body.max);
        let mut u = ui.new_child(UiBuilder::new().id_salt(("review", id)).max_rect(Rect::from_min_max(body.min, pos2(body.right(), foot.top() - 8.0))));
        let free = !self.held_up() || q.what == What::Sync;
        let (mut answer, mut other) = (None, None);
        egui::ScrollArea::vertical().id_salt("review").auto_shrink([false, false]).show(&mut u, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.label(RichText::new(format!("Question {} of {}", now + 1, all.len())).size(12.0).color(k.dim));
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&q.head).font(bold(20.0)).color(k.warn));
                ui.label(RichText::new(crate::table::title_of(&self.rows[i])).font(bold(20.0)));
            });
            ui.add(egui::Label::new(RichText::new(&q.why).size(13.0).color(k.dim)).wrap());
            ui.add_space(6.0);
            for (n, x) in q.answers.iter().enumerate() {
                let on = n == rv.pick;
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if matches!(x.act, Act::Take(_)) { 62.0 } else { 46.0 }), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(Role::RadioButton, true, on, &x.text));
                if resp.hovered() {
                    ui.painter().rect_filled(r, 6.0, k.hover);
                }
                ui.painter().rect_stroke(r, 6.0, Stroke::new(if on { 2.0 } else { 1.0 }, if on { k.warn } else { k.edge }), StrokeKind::Inside);
                cap(ui, pos2(r.left() + 14.0, r.center().y), &(n + 1).to_string(), k.dim);
                let mut x0 = r.left() + 44.0;
                let mut about = x.gives.clone();
                if let Act::Take(f) = &x.act {
                    let ctx = ui.ctx().clone();
                    let say = crate::results::about(&Found { year: None, ..self.results.more(&ctx, &self.st, f).unwrap_or(f).clone() }).join(" · ");
                    crate::covers::cover(self, ui, Rect::from_min_size(pos2(x0, r.top() + 8.0), vec2(31.0, 46.0)), &f.title, if f.thumb.is_empty() { &f.poster } else { &f.thumb });
                    x0 += 42.0;
                    about = if say.is_empty() { about } else { format!("{say} · {}", x.gives) };
                }
                let room = r.right() - x0 - 12.0;
                let g = text(ui, &x.text, bold(13.5), k.text, room);
                let mid = r.center().y - if about.is_empty() { 0.0 } else { 9.0 };
                ui.painter().galley(pos2(x0, mid - g.size().y / 2.0), g, k.text);
                if !about.is_empty() {
                    let g = text(ui, &about, font(12.0), k.dim, room);
                    ui.painter().galley(pos2(x0, r.center().y + 10.0 - g.size().y / 2.0), g, k.dim);
                }
                if resp.clicked() {
                    rv.pick = n;
                }
                if resp.double_clicked() {
                    answer = Some(n);
                }
            }
            ui.horizontal_wrapped(|ui| {
                for x in &q.more {
                    if ui.add_enabled(free, egui::Button::new(&x.text)).clicked() {
                        other = Some(x.act.clone());
                    }
                }
            });
            ui.add_space(6.0);
            ui.label(RichText::new(if ids.len() == 1 { "THE FILE" } else { "THE FILES" }).size(10.5).color(k.faint));
            ui.spacing_mut().item_spacing.y = 2.0;
            for r in ids.iter().take(6).filter_map(|id| self.at(*id)).map(|n| &self.rows[n]) {
                wmr_ui::widgets::cut(ui, RichText::new(&r.name).font(egui::FontId::monospace(11.5)).color(k.text)).on_hover_text(r.item.path.display().to_string());
            }
            if ids.len() > 6 {
                ui.label(RichText::new(format!("and {} more", ids.len() - 6)).size(12.0).color(k.faint));
            }
        });
        let mut f = ui.new_child(UiBuilder::new().id_salt("review-foot").max_rect(foot).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let hit = |key: egui::Key| f.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        let typing = f.ctx().text_edit_focused();
        let (enter, skip_key, back) = if typing { (false, false, false) } else { (hit(egui::Key::Enter), hit(egui::Key::S), hit(egui::Key::Escape)) };
        if !typing {
            for (n, key) in crate::keys::DIGITS.into_iter().enumerate().take(q.answers.len()) {
                if hit(key) {
                    rv.pick = n;
                }
            }
        }
        let word = if ids.len() == 1 { "Apply".to_owned() } else { format!("Apply to all {}", files(ids.len())) };
        if crate::foot::main_button(&mut f, &word, "Enter", free && !q.answers.is_empty(), true).clicked() || (enter && free) {
            answer = Some(rv.pick);
        }
        let skip = f.button("Skip").on_hover_text("S").clicked() || skip_key;
        let back = f.button("Back to the list").on_hover_text("Esc").clicked() || back;
        if skip {
            rv.skipped.insert(id);
            rv.at = None;
            if all.iter().all(|(i, _)| rv.skipped.contains(&self.rows[*i].id)) {
                return;
            }
        }
        if back {
            return;
        }
        if let Some(act) = other {
            let leaves = matches!(act, Act::Words | Act::Type | Act::Number);
            self.act(i, &act, &ids);
            // It is typed in the panel beside the list.
            self.review = (!leaves).then_some(rv);
            return;
        }
        if let Some(x) = answer.and_then(|n| q.answers.get(n)) {
            // Given once: until it is worked out the next one is shown.
            if !matches!(x.act, Act::Shift(..) | Act::Another(_)) {
                rv.skipped.insert(id);
                rv.at = None;
            }
            self.act(i, &x.act, &ids);
        }
        self.review = Some(rv);
    }
}

/// The page with all questions: which is asked, which answer is chosen, and what was passed over.
#[derive(Default)]
pub struct Review {
    pub at: Option<Id>,
    pub pick: usize,
    pub skipped: std::collections::HashSet<Id>,
}

/// Two choices over the whole width, the chosen one filled.
fn halves(ui: &mut Ui, second: &mut bool, names: [&str; 2], k: &Colors) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let mut hit = false;
    for (n, name) in names.into_iter().enumerate() {
        let on = *second == (n == 1);
        let half = Rect::from_min_size(r.min + vec2(n as f32 * r.width() / 2.0, 0.0), vec2(r.width() / 2.0, r.height()));
        let resp = ui.interact(half, ui.scope_id().with(("half", n)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(Role::RadioButton, true, on, name));
        if on {
            ui.painter().rect_filled(half, 4.0, k.warn);
        } else if resp.hovered() {
            ui.painter().rect_filled(half, 4.0, k.raised);
        }
        let g = text(ui, name, if on { bold(12.0) } else { font(12.0) }, if on { wmr_ui::theme::on(k.warn) } else { k.text }, half.width() - 8.0);
        ui.painter().galley(half.center() - g.size() / 2.0, g, k.text);
        if resp.clicked() && !on {
            *second = n == 1;
            hit = true;
        }
    }
    ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, k.warn), StrokeKind::Inside);
    hit
}
