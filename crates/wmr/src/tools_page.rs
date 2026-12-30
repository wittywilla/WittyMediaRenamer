//! Library tools: what lies around videos goes into their `.wittyinfo` or out of it, and a show's specials, extras and
//! trailers are kept in order, with their subtitles.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Align, CentralPanel, ComboBox, DragValue, Frame, Layout, Margin, Panel, RichText, ScrollArea, Sense, Stroke, Ui, vec2};
use wmr_core::extras::{self, Set, Sort, Special, With};
use wmr_core::folder::{self, Go, Owner, State, Thing};
use wmr_core::gaps::{self, Season};
use wmr_core::lookup::Order;
use wmr_core::rename::Batch;
use wmr_ui::theme::{Colors, Icon, bold, colors, font};
use wmr_ui::tour::Mark;
use wmr_ui::widgets::{badge, callout, cut, edit, named, note, primary, segmented};

use crate::app::{App, Row, Tab};
use crate::bars::files;
use crate::calm;
use crate::guide::Report;
use crate::work::{Id, Lane, Msg};

/// Rows of this page have ids from here on.
pub const FIRST: Id = 1 << 31;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum View {
    #[default]
    Files,
    Extras,
    Missing,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Way {
    #[default]
    Pack,
    Unpack,
    Both,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Which {
    #[default]
    All,
    Loose,
    Inside,
    Changed,
    Lacks,
    Alone,
    Broken,
}

/// Which extras of a show are listed.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Part {
    #[default]
    All,
    Specials,
    Whole,
    Season(u32),
}

/// What services list for a show, against what is there.
pub struct Checked {
    pub lists: Vec<(&'static str, Vec<Season>)>,
    /// Whose list counts.
    pub by: usize,
    pub saved: bool,
}

pub enum Came {
    Gaps(PathBuf, Result<Vec<(&'static str, Vec<Season>)>, String>),
    /// How many shows were written, and what went wrong.
    GapsKept(Vec<PathBuf>, Vec<String>),
    Unwanted(Result<(), String>),
    Owners(Result<Vec<Owner>, String>),
    Sets(Result<Vec<Set>, String>),
    Done { way: Way, items: usize, bad: Vec<String>, batch: Option<Box<Batch>> },
    Numbers(PathBuf, Result<Vec<(&'static str, Order)>, String>),
    Listed(Box<Set>, Result<(), String>),
    Sorted { set: Box<Set>, n: usize, bad: Vec<String>, batch: Option<Box<Batch>> },
}

/// What a .wittyinfo file holds, or why it can't be read.
type Looked = Result<Vec<(&'static str, String)>, String>;

#[derive(Default)]
pub struct Tools {
    pub root: Option<PathBuf>,
    pub view: View,
    pub owners: Option<Vec<Owner>>,
    pub sets: Option<Vec<Set>>,
    pub way: Way,
    pub which: Which,
    /// Unticked.
    off: HashSet<(usize, usize)>,
    /// For what differs: whether the one in the folder is right.
    side: HashMap<(usize, usize), bool>,
    /// The files stay in the folder after packing.
    pub keep: bool,
    /// The one looked into, and what it holds.
    look: Option<(PathBuf, Looked)>,
    shut: HashSet<usize>,
    pub at: usize,
    pub part: Part,
    pub ticked: BTreeSet<usize>,
    /// Shows with changes that aren't saved.
    changed: BTreeSet<PathBuf>,
    find: String,
    pub checked: HashMap<PathBuf, Result<Checked, String>>,
    no_specials: bool,
    /// Shows with nothing missing aren't listed.
    only_missing: bool,
    /// Seasons whose missing episodes are all listed by name.
    long: HashSet<(usize, u32)>,
    /// The titles in the list were opened here once: after that a person chooses.
    opened: bool,
    pub report: Option<Report>,
    pub rows: Vec<Row>,
    sel: BTreeSet<Id>,
    cursor: Option<Id>,
    problem: Option<String>,
    next: Id,
}

fn s00(n: u32) -> String {
    format!("S00E{n:02}")
}

fn items(n: usize) -> String {
    if n == 1 { "1 item".into() } else { format!("{} items", crate::bars::thousands(n)) }
}

impl Tools {
    /// What happens with an item, by all that was chosen.
    pub fn go(&self, o: usize, t: usize) -> Go {
        let Some(x) = self.owners.as_ref().and_then(|l| l.get(o)?.things.get(t)) else { return Go::Leave };
        if self.off.contains(&(o, t)) {
            return Go::Leave;
        }
        match (x.state, self.way) {
            (State::Loose, Way::Pack | Way::Both) | (State::Same, Way::Pack) if x.state == State::Loose || !self.keep => Go::Pack,
            (State::Inside, Way::Unpack | Way::Both) => Go::Unpack,
            (State::Differs, w) => match self.side.get(&(o, t)) {
                Some(true) if w != Way::Unpack => Go::Pack,
                Some(false) if w != Way::Pack => Go::Unpack,
                _ => Go::Leave,
            },
            _ => Go::Leave,
        }
    }

    fn all(&self) -> impl Iterator<Item = (usize, usize, &Owner, &Thing)> {
        self.owners.iter().flatten().enumerate().flat_map(|(o, x)| x.things.iter().enumerate().map(move |(t, y)| (o, t, x, y)))
    }

    /// How many go in, come out, and wait for a choice.
    pub fn sums(&self) -> (usize, usize, usize) {
        let mut s = (0, 0, 0);
        for (o, t, _, x) in self.all() {
            match self.go(o, t) {
                Go::Pack => s.0 += 1,
                Go::Unpack => s.1 += 1,
                Go::Leave => s.2 += usize::from(x.state == State::Differs && !self.side.contains_key(&(o, t))),
            }
        }
        s
    }

    fn count(&self, w: Which) -> usize {
        self.owners.iter().flatten().filter(|o| Tools::takes(w, o)).count()
    }

    fn takes(w: Which, o: &Owner) -> bool {
        let any = |s: State| o.things.iter().any(|t| t.state == s);
        match w {
            Which::All => true,
            Which::Loose => any(State::Loose),
            Which::Inside => any(State::Inside),
            Which::Changed => any(State::Differs),
            Which::Lacks => !o.lacks().is_empty(),
            Which::Alone => o.alone,
            Which::Broken => o.problem.is_some(),
        }
    }

    fn set(&self) -> Option<&Set> {
        self.sets.as_ref()?.get(self.at)
    }

    /// The extras that are listed now.
    pub fn shown(&self) -> Vec<usize> {
        let Some(s) = self.set() else { return Vec::new() };
        let fits = |x: &extras::Extra| match self.part {
            Part::All => true,
            Part::Specials => x.special.is_some(),
            Part::Whole => x.with.is_empty() && x.special.is_none(),
            Part::Season(n) => x.with.iter().any(|w| w.season == n),
        };
        (0..s.extras.len()).filter(|i| fits(&s.extras[*i])).collect()
    }

    fn hand(&mut self) -> Vec<usize> {
        let shown: HashSet<usize> = self.shown().into_iter().collect();
        self.ticked.iter().copied().filter(|i| shown.contains(i)).collect()
    }

    fn touched(&mut self) {
        if let Some(d) = self.set().map(|s| s.dir.clone()) {
            self.changed.insert(d);
        }
        // They were searched by what has just changed.
        self.rows.clear();
    }

    pub fn dirty(&self) -> bool {
        self.set().is_some_and(|s| self.changed.contains(&s.dir) || s.extras.iter().any(|x| !x.listed))
    }
}

const WAYS: [(Way, &str, &str); 3] = [
    (Way::Pack, "Pack into one file", "Posters, subtitles and info go into one .wittyinfo file for each video. WittyMediaServer reads it. Plex, Jellyfin, Emby and Kodi can't."),
    (Way::Unpack, "Take out as files", "Posters, subtitles and info come out as files beside each video, for Plex, Jellyfin, Emby, Kodi and others. The .wittyinfo file stays."),
    (Way::Both, "Keep both", "Everything is inside the .wittyinfo file and beside the video. After you add or change files, do it again: it finds what is different."),
];

impl App {
    /// Does something with this page's own files in place of those in the list.
    pub fn with_tools<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> R {
        let swap = |a: &mut App| {
            std::mem::swap(&mut a.rows, &mut a.tools.rows);
            std::mem::swap(&mut a.sel, &mut a.tools.sel);
            std::mem::swap(&mut a.cursor, &mut a.tools.cursor);
            std::mem::swap(&mut a.report, &mut a.tools.report);
        };
        swap(self);
        let r = f(self);
        swap(self);
        r
    }

    pub fn tools_open(&mut self, root: PathBuf) {
        self.tools = Tools { view: self.tools.view, way: self.tools.way, keep: self.tools.keep, root: Some(root), which: self.tools.which, opened: true, ..Tools::default() };
        self.tools_read();
    }

    /// Looks at the folder again. What was chosen for items starts anew: they may be others now.
    pub fn tools_read(&mut self) {
        let Some(root) = self.tools.root.clone() else { return };
        if self.is_busy(Lane::Tools) {
            return;
        }
        (self.tools.off, self.tools.side, self.tools.problem) = Default::default();
        (self.tools.owners, self.tools.sets, self.tools.look) = (None, None, None);
        self.tools.rows.clear();
        self.start(Lane::Tools);
        self.work.tools_read(root);
    }

    pub fn tools_came(&mut self, c: Came) {
        let t = &mut self.tools;
        let done = |good, head, more: String, undo| Some(Report { tab: Tab::Tools, good, head, more, folder: None, undo });
        match c {
            Came::Owners(Ok(l)) => {
                // Those with nothing to do are shut, or a large library would be one long list.
                t.shut = l.iter().enumerate().filter(|(_, o)| o.things.iter().all(|x| x.state == State::Same)).map(|(i, _)| i).collect();
                t.owners = Some(l);
            }
            Came::Sets(Ok(l)) => {
                t.changed.clear();
                t.at = t.at.min(l.len().saturating_sub(1));
                t.ticked.clear();
                t.sets = Some(l);
                t.checked.clear();
            }
            Came::Gaps(dir, r) => {
                let r = r.map(|lists| Checked { by: 0, saved: false, lists });
                t.checked.insert(dir, r);
            }
            Came::GapsKept(did, bad) => {
                for d in &did {
                    if let Some(Ok(c)) = t.checked.get_mut(d) {
                        c.saved = true;
                    }
                }
                let n = did.len();
                let head = format!("The missing episodes were saved for {}", if n == 1 { "1 show".into() } else { format!("{n} shows") });
                let more = bad.first().cloned().unwrap_or_else(|| "It is in each show's show.wittyinfo file, with today's date.".into());
                t.report = done(bad.is_empty(), head, more, None);
                self.problems.extend(bad);
            }
            Came::Unwanted(r) => {
                if let Err(e) = r {
                    t.report = done(false, "It couldn't be saved that you don't want it".into(), e, None);
                }
            }
            Came::Owners(Err(e)) | Came::Sets(Err(e)) => t.problem = Some(e),
            Came::Done { way, items: n, bad, batch } => {
                let head = match way {
                    Way::Pack => format!("{} packed", items(n)),
                    Way::Unpack => format!("{} unpacked", items(n)),
                    Way::Both => format!("{} brought up to date", items(n)),
                };
                let head = if bad.is_empty() { head } else { format!("{head}, {} not", bad.len()) };
                let moved = batch.as_ref().is_some_and(|b| !b.steps.is_empty());
                let more = match bad.first() {
                    Some(b) => b.clone(),
                    None if moved => "The loose files were moved into this app's own folder, not deleted. Undo brings them back.".into(),
                    None => "Your videos weren't changed.".into(),
                };
                t.report = done(bad.is_empty(), head, more, batch.as_ref().map(|b| b.id.clone()));
                self.problems.extend(bad);
                self.tools_batch(batch);
                self.tools_read();
            }
            Came::Numbers(dir, r) => {
                let Some(s) = t.sets.iter_mut().flatten().find(|s| s.dir == dir) else { return };
                match r {
                    Ok(all) => {
                        let mut said = Vec::new();
                        let mut any = 0;
                        for (key, o) in &all {
                            let n = extras::numbers_from(s, key, o);
                            any += n;
                            said.push(format!("{} lists {n}", wmr_core::titles::service_name(key)));
                        }
                        extras::adopt(s);
                        let differ = s.extras.iter().filter(|x| x.disputed()).count();
                        let more = match (any, differ) {
                            (0, _) => "No service lists any of these as a special. You can still give them a number yourself.".into(),
                            (_, 0) => format!("{}. They agree on the numbers.", crate::guide::several(&said)),
                            (_, n) => format!("{}. They number {} differently: choose below whose numbers to use.", crate::guide::several(&said), items(n)),
                        };
                        t.report = done(any > 0, if any > 0 { "Found numbers for the specials" } else { "No numbers for the specials" }.into(), more, None);
                        if any > 0 {
                            t.changed.insert(dir);
                        }
                    }
                    Err(e) => t.report = done(false, "The numbers couldn't be looked up".into(), e, None),
                }
            }
            Came::Listed(set, r) => {
                match r {
                    Ok(()) => {
                        let n = set.extras.len();
                        let file = set.witty.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        t.report = done(true, format!("{} listed in {file}", items(n)), "The videos stay where they are. WittyMediaServer reads the list.".into(), None);
                        t.put(*set);
                    }
                    Err(e) => t.report = done(false, "The list wasn't saved".into(), e, None),
                }
            }
            Came::Sorted { set, n, bad, batch } => {
                let head = if bad.is_empty() { format!("{} sorted into folders", files(n)) } else { format!("{} sorted into folders, {} not", files(n), bad.len()) };
                let more = bad.first().cloned().unwrap_or_else(|| "Plex, Jellyfin and Emby find them there. The list in the .wittyinfo file has the new places.".into());
                t.report = done(bad.is_empty(), head, more, batch.as_ref().map(|b| b.id.clone()));
                t.put(*set);
                self.problems.extend(bad);
                self.tools_batch(batch);
            }
        }
    }

    fn tools_batch(&mut self, b: Option<Box<Batch>>) {
        if let Some(b) = b {
            self.last = Some(b.id.clone());
            self.held.insert(b.id.clone(), *b);
        }
    }

    /// Files were put back: the lists have to say so too.
    pub fn tools_undone(&mut self, back: &HashMap<PathBuf, PathBuf>) {
        self.tools.report = None;
        if self.tools.root.is_none() {
            return;
        }
        let steps: Vec<wmr_core::rename::Step> = back.iter().map(|(a, b)| wmr_core::rename::Step { from: a.clone(), to: b.clone(), info: None }).collect();
        for s in self.tools.sets.iter_mut().flatten() {
            if s.extras.iter().any(|x| back.contains_key(&x.file)) {
                extras::moved(s, &steps);
                if let Err(e) = extras::list(s) {
                    self.problems.push(e);
                }
            }
        }
        self.tools_read();
    }

    pub fn tools_page(&mut self, ui: &mut Ui) {
        let go = std::mem::take(&mut self.go_now);
        let k = colors(ui);
        let bar = |y| Frame::new().fill(k.tile).inner_margin(Margin::symmetric(10, y));
        Panel::top("tools-top").frame(bar(6)).resizable(false).show(ui, |ui| self.tools_top(ui)).mark("lib-top");
        if self.tools.report.is_some() {
            Panel::top("tools-said").frame(bar(5)).resizable(false).show(ui, |ui| self.tools_said(ui));
        }
        if self.tools.root.is_none() {
            if !std::mem::replace(&mut self.tools.opened, true) && let Some(d) = self.loaded_in() {
                self.tools_open(d);
            } else {
                CentralPanel::no_frame().show(ui, |ui| self.tools_start(ui));
                return;
            }
        }
        if let Some(p) = self.tools.problem.clone() {
            CentralPanel::no_frame().show(ui, |ui| {
                ui.painter().rect_filled(ui.max_rect(), 0.0, k.bg);
                calm::page(ui, "tools-problem", |ui| {
                    calm::heading(ui, "This folder can't be read", &p);
                    if calm::big(ui, "Choose another folder").clicked() {
                        self.tools_ask();
                    }
                });
            });
            return;
        }
        let ready = match self.tools.view {
            View::Files => self.tools.owners.is_some(),
            View::Extras | View::Missing => self.tools.sets.is_some(),
        };
        if !ready {
            CentralPanel::no_frame().show(ui, |ui| {
                ui.painter().rect_filled(ui.max_rect(), 0.0, k.bg);
                calm::page(ui, "tools-wait", |ui| {
                    calm::heading(ui, "Looking at the folder", "Nothing is changed.");
                    ui.spinner();
                });
            });
            return;
        }
        match self.tools.view {
            View::Files => self.tools_files(ui, go),
            View::Extras => self.tools_extras(ui, go),
            View::Missing => self.tools_missing(ui, go),
        }
    }

    fn tools_top(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let free = !self.held_up() && !self.is_busy(Lane::Tools);
        ui.horizontal(|ui| {
            let views = [(View::Files, "Posters and subtitles", "The files around your videos"), (View::Extras, "Trailers and extras", "Specials, extras and trailers: what they are, what they belong to, and their subtitles"), (View::Missing, "Missing episodes", "Episodes, specials and seasons you don't have")];
            segmented(ui, &mut self.tools.view, &views);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Look into a file…").on_hover_text("Shows what is inside any .wittyinfo file").clicked()
                    && let Some(f) = rfd::FileDialog::new().add_filter("Witty info", &["wittyinfo"]).pick_file()
                {
                    let r = folder::inside(&f);
                    self.tools.look = Some((f, r));
                    self.tools.view = View::Files;
                    self.tools.root.get_or_insert_with(PathBuf::new);
                    self.tools.owners.get_or_insert_with(Vec::new);
                }
                if self.tools.root.is_some() && ui.add_enabled(free, egui::Button::new("Scan for changes")).on_hover_text("Looks at the folder again, for files that were added or changed").clicked() {
                    self.tools_read();
                }
                if self.tools.root.is_some() && ui.add_enabled(free, egui::Button::new("Choose a folder…")).clicked() {
                    self.tools_ask();
                }
                if let Some(r) = &self.tools.root {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        cut(ui, RichText::new(r.to_string_lossy()).color(k.dim)).on_hover_text(r.to_string_lossy());
                    });
                }
            });
        });
    }

    fn tools_said(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let Some(r) = &self.tools.report else { return };
        let (good, undo) = (r.good, r.undo.clone());
        let (mut close, mut back) = (false, false);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = wmr_ui::widgets::icon_button(ui, wmr_ui::theme::Icon::Cross, "Close this message").clicked();
                back = undo.is_some() && ui.button("Undo").clicked();
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new(&r.head).font(bold(13.0)).color(if good { k.good } else { k.warn }));
                    note(ui, &r.more);
                });
            });
        });
        if close {
            self.tools.report = None;
        }
        if back && !self.held_up() && let Some(id) = undo {
            self.start(Lane::Rename);
            let held = self.held.get(&id).cloned();
            self.work.undo(id, held, self.st.clone());
        }
    }

    fn tools_ask(&mut self) {
        if let Some(d) = rfd::FileDialog::new().pick_folder() {
            self.tools_open(d);
        }
    }

    /// The folder that all titles in the list lie in, unless that is a whole disk or home.
    fn loaded_in(&self) -> Option<PathBuf> {
        let mut dirs = self.rows.iter().filter_map(|r| r.item.path.parent());
        let mut all = dirs.next()?.to_path_buf();
        for d in dirs {
            while !d.starts_with(&all) {
                all.pop();
            }
        }
        // From within a season, the show is meant.
        if wmr_core::detect::season_of_dir(&all.file_name()?.to_string_lossy()).is_some() {
            all.pop();
        }
        let home = std::env::home_dir().is_some_and(|h| h.starts_with(&all));
        (!home && all.components().count() > 3).then_some(all)
    }

    /// Nothing chosen yet: what this page is for.
    fn tools_start(&mut self, ui: &mut Ui) {
        ui.painter().rect_filled(ui.max_rect(), 0.0, colors(ui).bg);
        let free = !self.is_busy(Lane::Tools);
        calm::page(ui, "tools-start", |ui| {
            calm::heading(ui, "Tidy up the library you have", "Choose a show, a film or everything. It is only looked at first: you see every change before it is made.");
            let ways = [
                (Icon::File, "Fewer files in your folders", "Pack posters, subtitles and info into one file for each video", View::Files, Some(Way::Pack), Which::All),
                (Icon::Out, "Files for Plex, Jellyfin and others", "Take posters, subtitles and info out again, as files beside each video", View::Files, Some(Way::Unpack), Which::All),
                (Icon::Need, "Missing episodes", "See which episodes, specials and seasons you don't have", View::Missing, None, Which::All),
                (Icon::Warn, "Videos that lack something", "Find those without a poster, subtitles or info, and files that are damaged", View::Files, None, Which::Lacks),
                (Icon::Film, "Trailers and bonus videos", "Say what each one is, give specials their number, and sort them into folders", View::Extras, None, Which::All),
                (Icon::Text, "Subtitles for bonus videos", "Specials are searched by their number, so more is found", View::Extras, None, Which::All),
            ];
            let mut to = None;
            calm::sheet(ui, |ui| {
                for (n, (i, head, more, view, way, which)) in ways.into_iter().enumerate() {
                    if n > 0 {
                        calm::between(ui);
                    }
                    if ui.add_enabled_ui(free, |ui| calm::way(ui, i, head, more)).inner.clicked() {
                        to = Some((view, way, which));
                    }
                }
            });
            ui.add_space(18.0);
            if calm::big(ui, "Choose a folder").clicked() && free {
                self.tools_ask();
            }
            if let Some((view, way, which)) = to {
                (self.tools.view, self.tools.which) = (view, which);
                self.tools.way = way.unwrap_or(self.tools.way);
                self.tools_ask();
            }
        });
    }

    // ------------------------------------------------------------ Files around videos

    fn tools_files(&mut self, ui: &mut Ui, go: bool) {
        let k = colors(ui);
        let bar = |y| Frame::new().fill(k.tile).inner_margin(Margin::symmetric(10, y));
        Panel::top("tools-which").frame(bar(4)).resizable(false).show(ui, |ui| self.which_bar(ui)).mark("lib-which");
        Panel::bottom("tools-do").frame(bar(7)).resizable(false).show(ui, |ui| self.do_bar(ui, go)).mark("do");
        if self.tools.look.is_some() {
            Panel::right("tools-look").frame(bar(8)).resizable(true).default_size(290.0).size_range(230.0..=480.0).show(ui, |ui| self.look_in(ui)).mark("details");
        }
        CentralPanel::no_frame().show(ui, |ui| {
            ui.painter().rect_filled(ui.max_rect(), 0.0, k.bg);
            self.things(ui);
        }).mark("lib-list");
    }

    fn which_bar(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let t = &mut self.tools;
        let l = t.owners.as_deref().unwrap_or_default();
        let all = [
            (Which::All, "All", ""),
            (Which::Loose, "With loose files", "Files in the folder that aren't inside the .wittyinfo yet"),
            (Which::Inside, "Only inside", "Inside the .wittyinfo, and not in the folder"),
            (Which::Changed, "Changed", "In both places, and not the same"),
            (Which::Lacks, "Incomplete", "Without info, a picture or subtitles"),
            (Which::Alone, "No video", "A .wittyinfo file whose video was renamed or deleted"),
            (Which::Broken, "Can't be read", "Damaged, or not a .wittyinfo file at all"),
        ];
        ui.horizontal_wrapped(|ui| {
            for (w, name, about) in all {
                let n = l.iter().filter(|o| Tools::takes(w, o)).count();
                if n == 0 && w != Which::All && t.which != w {
                    continue;
                }
                let bad = matches!(w, Which::Changed | Which::Broken | Which::Alone);
                let text = RichText::new(format!("{name} {n}")).color(if bad { k.warn } else { k.text });
                let r = ui.selectable_label(t.which == w, text);
                if (if about.is_empty() { r } else { r.on_hover_text(about) }).clicked() {
                    t.which = w;
                }
            }
        });
    }

    fn things(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let mut open: Option<usize> = None;
        let t = &mut self.tools;
        let owners = t.owners.take().unwrap_or_default();
        let mut lines: Vec<(usize, Option<usize>)> = Vec::new();
        for (i, o) in owners.iter().enumerate().filter(|(_, o)| Tools::takes(t.which, o)) {
            lines.push((i, None));
            if !t.shut.contains(&i) {
                lines.extend((0..o.things.len()).map(|n| (i, Some(n))));
            }
        }
        t.owners = Some(owners);
        if lines.is_empty() {
            let (head, more) = if t.which == Which::All { ("No videos here", "There is no video in this folder. Choose another one above.") } else { ("None of these", "No video in this folder is like that.") };
            return calm::page(ui, "tools-none", |ui| calm::heading(ui, head, more));
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().id_salt("things").auto_shrink([false, false]).show_rows(ui, 30.0, lines.len(), |ui, range| {
            for (i, n) in lines[range].iter().copied() {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                let mut ui = ui.new_child(egui::UiBuilder::new().id_salt((i, n)).max_rect(r.shrink2(vec2(10.0, 0.0))).layout(Layout::left_to_right(Align::Center)));
                match n {
                    None => {
                        ui.painter().rect_filled(r, 0.0, k.tile);
                        if self.owner_line(&mut ui, i, &k) {
                            open = Some(i);
                        }
                    }
                    Some(n) => self.thing_line(&mut ui, i, n, &k),
                }
            }
        });
        if let Some(i) = open {
            let p = self.tools.owners.as_ref().map(|l| l[i].witty.clone()).unwrap_or_default();
            let r = folder::inside(&p);
            self.tools.look = Some((p, r));
        }
    }

    /// Gives whether its file is to be looked into.
    fn owner_line(&mut self, ui: &mut Ui, i: usize, k: &Colors) -> bool {
        let t = &mut self.tools;
        let Some(o) = t.owners.as_ref().map(|l| &l[i]) else { return false };
        let mut look = false;
        let shut = t.shut.contains(&i);
        let mark = if shut { wmr_ui::theme::Icon::Shut } else { wmr_ui::theme::Icon::Open };
        if wmr_ui::widgets::icon_button(ui, mark, if shut { "Show its files" } else { "Hide its files" }).clicked() && !t.shut.remove(&i) {
            t.shut.insert(i);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if o.things.iter().any(|x| x.state != State::Loose) {
                look = ui.add(egui::Button::new("What's inside?").min_size(vec2(0.0, 24.0))).clicked();
            }
            let lacks = o.lacks();
            if let Some(p) = &o.problem {
                badge(ui, "Can't be read", k.warn).on_hover_text(p);
            } else if o.alone {
                badge(ui, "Its video isn't here", k.warn).on_hover_text("The video was renamed or deleted without this file. Nothing is done with it by itself");
            } else if !lacks.is_empty() {
                badge(ui, &match lacks[..] {
                    [a, b, c] => format!("No {a}, {b} or {c}"),
                    _ => format!("No {}", lacks.join(" or ")),
                }, k.dim);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if o.video.is_none() {
                    badge(ui, "Show", k.info);
                }
                cut(ui, RichText::new(o.name()).font(bold(13.0))).on_hover_text(o.witty.to_string_lossy());
            });
        });
        look
    }

    fn thing_line(&mut self, ui: &mut Ui, i: usize, n: usize, k: &Colors) {
        let at = (i, n);
        let go = self.tools.go(i, n);
        let t = &mut self.tools;
        let Some(x) = t.owners.as_ref().map(|l| &l[i].things[n]) else { return };
        ui.add_space(24.0);
        let name = x.what.label();
        let could = go != Go::Leave || t.off.contains(&at) || (x.state == State::Differs && t.side.contains_key(&at));
        let mut on = go != Go::Leave;
        let r = wmr_ui::widgets::edged(ui, |ui| ui.add_enabled(could, egui::Checkbox::without_text(&mut on)));
        named(&r, &name);
        if r.changed() && !t.off.remove(&at) {
            t.off.insert(at);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (does, c) = match go {
                Go::Pack if x.state == State::Same => ("Inside already: the loose file is set aside", k.good),
                Go::Pack => ("Goes in", k.good),
                Go::Unpack => ("Comes out", k.good),
                Go::Leave if x.state == State::Differs && !t.side.contains_key(&at) => ("Choose which one is right", k.warn),
                Go::Leave => ("Stays as it is", k.faint),
            };
            ui.colored_label(c, RichText::new(does).size(12.0));
            if x.state == State::Differs {
                for (folder, name) in [(false, "The one inside"), (true, "The one in the folder")] {
                    if ui.selectable_label(t.side.get(&at) == Some(&folder), name).clicked() {
                        t.side.insert(at, folder);
                        t.off.remove(&at);
                    }
                }
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.label(&name);
                let file = x.file.file_name().unwrap_or_default().to_string_lossy();
                let place = match x.state {
                    State::Loose => format!("in the folder: {file}"),
                    State::Inside => "inside the .wittyinfo".into(),
                    State::Same => format!("inside, and in the folder: {file}"),
                    State::Differs => format!("inside, and changed in the folder: {file}"),
                };
                cut(ui, RichText::new(place).size(12.0).color(if x.state == State::Differs { k.warn } else { k.faint }));
            });
        });
    }

    fn look_in(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let Some((p, r)) = &self.tools.look else { return };
        let mut close = false;
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = wmr_ui::widgets::icon_button(ui, wmr_ui::theme::Icon::Cross, "Close").clicked();
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| cut(ui, RichText::new("What's inside").font(bold(13.5))));
            });
        });
        cut(ui, RichText::new(p.file_name().unwrap_or_default().to_string_lossy()).size(12.0).color(k.dim));
        ui.add_space(4.0);
        ScrollArea::vertical().id_salt("look-in").auto_shrink([false, false]).show(ui, |ui| match r {
            Ok(l) => {
                for (name, v) in l {
                    ui.label(RichText::new(*name).size(12.0).color(k.faint));
                    ui.add(egui::Label::new(RichText::new(v).size(13.0)).wrap());
                    ui.add_space(3.0);
                }
            }
            Err(e) => {
                ui.colored_label(k.warn, "This file can't be read.");
                note(ui, e);
                note(ui, "Nothing was changed. Saving the info again on the Rename page makes a new one.");
            }
        });
        if close {
            self.tools.look = None;
        }
    }

    fn do_bar(&mut self, ui: &mut Ui, go: bool) {
        let k = colors(ui);
        let free = !self.held_up() && !self.is_busy(Lane::Tools);
        let (pack, out, ask) = self.tools.sums();
        ui.horizontal_wrapped(|ui| {
            segmented(ui, &mut self.tools.way, &WAYS);
            if self.tools.way == Way::Pack {
                ui.add_space(8.0);
                let mut away = !self.tools.keep;
                if wmr_ui::widgets::check(ui, &mut away, "Then move the leftover files away").on_hover_text("Into this app's own folder. Undo or the History page brings them back").changed() {
                    self.tools.keep = !away;
                }
            }
        });
        let (n, about) = (pack + out, WAYS.iter().find(|w| w.0 == self.tools.way).map_or("", |w| w.2));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.set_min_height(44.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if n > 0 {
                    let text = match self.tools.way {
                        Way::Pack => format!("Pack {}", items(pack)),
                        Way::Unpack => format!("Take out {}", items(out)),
                        Way::Both => format!("Update {}", items(n)),
                    };
                    if primary(ui, &text, free).clicked() || (go && free) {
                        self.tools_run();
                    }
                }
                if ask > 0 {
                    let mut all = None;
                    ui.menu_button(format!("{ask} changed: choose for all"), |ui| {
                        for (folder, name) in [(true, "Those in the folder are right"), (false, "Those inside are right")] {
                            if ui.button(name).clicked() {
                                all = Some(folder);
                                ui.close();
                            }
                        }
                    });
                    if let Some(f) = all {
                        let l: Vec<_> = self.tools.all().filter(|x| x.3.state == State::Differs).map(|x| (x.0, x.1)).collect();
                        for at in l {
                            self.tools.side.entry(at).or_insert(f);
                        }
                    }
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let (s, c) = match self.tools.way {
                        _ if n == 0 && ask > 0 => (format!("{} changed in both places. Choose which one is right.", items(ask)), k.warn),
                        _ if n == 0 => match (self.tools.count(Which::Lacks), self.tools.count(Which::Broken)) {
                            (0, 0) => ("All tidy. Nothing left to do.".into(), k.good),
                            (l, b) => {
                                let mut s = "Nothing left to pack or take out.".to_owned();
                                if l > 0 {
                                    s += &format!(" Something is still missing for {}.", files(l));
                                }
                                if b > 0 {
                                    s += &format!(" {} can't be read.", files(b));
                                }
                                (s, k.text)
                            }
                        },
                        Way::Pack => (format!("{} will go into .wittyinfo files", items(pack)), k.text),
                        Way::Unpack => (format!("{} will come out as files", items(out)), k.text),
                        Way::Both => (format!("{} will be brought up to date", items(n)), k.text),
                    };
                    cut(ui, RichText::new(s).font(bold(15.0)).color(c));
                    cut(ui, RichText::new(about).size(13.0).color(k.dim)).on_hover_text(format!("{about} Your videos aren't changed."));
                });
            });
        });
    }

    pub fn tools_run(&mut self) {
        let t = &self.tools;
        let mut jobs = Vec::new();
        for (i, o) in t.owners.iter().flatten().enumerate() {
            let go: Vec<Go> = (0..o.things.len()).map(|n| t.go(i, n)).collect();
            if go.iter().any(|g| *g != Go::Leave) {
                jobs.push((o.clone(), go));
            }
        }
        if jobs.is_empty() || self.held_up() {
            return;
        }
        let (way, clear) = (t.way, t.way == Way::Pack && !t.keep);
        self.preview.stop();
        self.tools.report = None;
        self.start(Lane::Rename);
        self.work.tools_run(jobs, way, clear, self.st.clone());
    }

    // ------------------------------------------------------------ Specials, extras and trailers

    fn tools_extras(&mut self, ui: &mut Ui, go: bool) {
        let k = colors(ui);
        let bar = |x, y| Frame::new().fill(k.tile).inner_margin(Margin::symmetric(x, y));
        let n = self.tools.sets.as_ref().map_or(0, Vec::len);
        if n == 0 {
            ui.painter().rect_filled(ui.max_rect(), 0.0, k.bg);
            return calm::page(ui, "tools-none", |ui| calm::heading(ui, "No show or film here", "Choose the folder of a show or a film, or one with several in it."));
        }
        let small = ui.available_width() < 980.0;
        if n > 1 {
            Panel::left("tools-shows").frame(bar(6, 6)).resizable(true).default_size(if small { 150.0 } else { 210.0 }).size_range(130.0..=340.0).show(ui, |ui| self.shows(ui)).mark("lib-shows");
        }
        Panel::bottom("tools-save").frame(bar(10, 7)).resizable(false).show(ui, |ui| self.save_bar(ui, go)).mark("do");
        Panel::top("tools-parts").frame(bar(10, 5)).resizable(false).show(ui, |ui| self.parts(ui)).mark("lib-parts");
        if !self.tools.hand().is_empty() {
            Panel::right("tools-edit").frame(bar(8, 8)).resizable(true).default_size(if small { 270.0 } else { 340.0 }).size_range(250.0..=520.0).show(ui, |ui| self.edit_extras(ui)).mark("details");
        }
        CentralPanel::no_frame().show(ui, |ui| {
            ui.painter().rect_filled(ui.max_rect(), 0.0, k.bg);
            self.extras_list(ui);
        }).mark("lib-list");
    }

    fn shows(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let t = &mut self.tools;
        ui.add(edit(&mut t.find).hint_text("Find a show or film").desired_width(f32::INFINITY));
        let find = wmr_core::text::key(&t.find);
        let mut to = None;
        let missing = t.view == View::Missing;
        if missing {
            wmr_ui::widgets::check(ui, &mut t.only_missing, "Only with something missing");
        }
        let (no_specials, only) = (t.no_specials, t.only_missing && missing);
        let lacks = |s: &Set| t.checked.get(&s.dir).and_then(|c| c.as_ref().ok()).map(|c| c.count(no_specials));
        ScrollArea::vertical().id_salt("shows").auto_shrink([false, false]).show(ui, |ui| {
            for (i, s) in t.sets.iter().flatten().enumerate().filter(|(_, s)| !missing || (s.show && (!only || lacks(s).is_some_and(|n| n > 0)))).filter(|(_, s)| find.is_empty() || wmr_core::text::key(&s.title).contains(&find)) {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let new = s.extras.iter().any(|x| !x.listed);
                        if missing {
                            match (t.checked.get(&s.dir), lacks(s)) {
                                (_, Some(0)) => drop(ui.label(RichText::new("Complete").size(12.0).color(k.good))),
                                (_, Some(n)) => drop(ui.label(RichText::new(n.to_string()).size(12.0).color(k.warn)).on_hover_text("Missing")),
                                (Some(Err(_)), _) => drop(ui.label(RichText::new("?").size(12.0).color(k.warn)).on_hover_text("Couldn't be checked")),
                                _ => {}
                            }
                        } else {
                        ui.label(RichText::new(s.extras.len().to_string()).size(12.0).color(if new { k.warn } else { k.faint })).on_hover_text(if new { "Some aren't listed in the .wittyinfo yet" } else { "Extras and specials" });
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center).with_main_justify(true).with_main_align(Align::Min), |ui| {
                            if ui.add(egui::Button::selectable(t.at == i, &s.title).truncate()).clicked() {
                                to = Some(i);
                            }
                        });
                    });
                });
            }
        });
        if let Some(i) = to.filter(|i| *i != t.at) {
            (t.at, t.part) = (i, Part::All);
            t.ticked.clear();
            t.rows.clear();
        }
    }

    /// The whole show or one season, and whose numbers its specials have.
    fn parts(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let free = !self.held_up() && !self.is_busy(Lane::Tools);
        let Some(s) = self.tools.set().cloned() else { return };
        ui.horizontal(|ui| {
            ui.label(RichText::new(&s.title).font(bold(14.0)));
            if s.show {
                let name = |p: Part| match p {
                    Part::All => "Everything".to_owned(),
                    Part::Specials => "Specials".into(),
                    Part::Whole => "The whole show's".into(),
                    Part::Season(n) => format!("Season {n}"),
                };
                let was = self.tools.part;
                let r = ComboBox::from_id_salt("part").selected_text(name(was)).show_ui(ui, |ui| {
                    for p in [Part::All, Part::Specials, Part::Whole].into_iter().chain(s.seasons.iter().map(|n| Part::Season(*n))) {
                        ui.selectable_value(&mut self.tools.part, p, name(p));
                    }
                });
                named(&r.response, "Which ones to show");
                if was != self.tools.part {
                    self.tools.ticked.clear();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let look = ui.add_enabled(free, egui::Button::new("Look up special numbers")).on_hover_text("Asks each service what it lists as this show's specials. Nothing is changed by that");
                    if look.clicked() {
                        self.start(Lane::Tools);
                        let year = wmr_core::detect::detect(&s.dir.join("x.mkv"), None).year;
                        self.work.tools_numbers(s.dir.clone(), s.title.clone(), year, self.st.clone());
                    }
                    let mut by: BTreeMap<&String, usize> = BTreeMap::new();
                    s.extras.iter().flat_map(|x| x.numbers.keys()).for_each(|k| *by.entry(k).or_default() += 1);
                    if !by.is_empty() {
                        let r = ComboBox::from_id_salt("by").selected_text("Use the numbers of…").show_ui(ui, |ui| {
                            for (key, n) in &by {
                                if ui.selectable_label(false, format!("{} (lists {n})", wmr_core::titles::service_name(key))).clicked()
                                    && let Some(set) = self.tools.sets.as_mut().and_then(|l| l.get_mut(self.tools.at))
                                {
                                    extras::number_by(set, key);
                                    self.tools.touched();
                                }
                            }
                        });
                        named(&r.response, "Whose numbers for the whole show");
                        r.response.on_hover_text("For all specials of this show at once. Each can still be changed by itself: select it");
                    }
                });
            }
        });
        let differ = s.extras.iter().filter(|x| x.disputed()).count();
        let twice = extras::clashes(&s);
        if let Some((n, l)) = twice.first() {
            ui.colored_label(k.warn, format!("{} specials have the number {}. Give all but one another number.", l.len(), s00(*n)));
        } else if differ > 0 {
            note(ui, &format!("Websites number {} differently. Choose the one your media server takes its info from under “Use the numbers of…”.", items(differ)));
        }
    }

    // ------------------------------------------------------------ What's missing

    fn tools_missing(&mut self, ui: &mut Ui, go: bool) {
        let k = colors(ui);
        let bar = |x, y| Frame::new().fill(k.tile).inner_margin(Margin::symmetric(x, y));
        let shows: Vec<usize> = self.tools.sets.iter().flatten().enumerate().filter(|(_, s)| s.show).map(|(i, _)| i).collect();
        if shows.is_empty() {
            ui.painter().rect_filled(ui.max_rect(), 0.0, k.bg);
            return calm::page(ui, "tools-none", |ui| calm::heading(ui, "No show here", "Choose the folder of a show, or one with shows in it."));
        }
        if !shows.contains(&self.tools.at) {
            self.tools.at = shows[0];
            self.tools.ticked.clear();
        }
        let free = !self.held_up() && !self.is_busy(Lane::Tools);
        if shows.len() > 1 {
            Panel::left("tools-shows").frame(bar(6, 6)).resizable(true).default_size(210.0).size_range(130.0..=340.0).show(ui, |ui| self.shows(ui)).mark("lib-shows");
        }
        Panel::bottom("tools-gaps").frame(bar(10, 7)).resizable(false).show(ui, |ui| {
            let sum = self.tools.checked.values().filter(|c| c.as_ref().is_ok_and(|c| !c.saved)).count();
            ui.horizontal(|ui| {
                ui.set_min_height(30.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let all = if shows.len() == 1 { "Check this show".to_owned() } else { format!("Check all {} shows", shows.len()) };
                    if sum > 0 {
                        if primary(ui, "Save this list", free).on_hover_text("Into each show's show.wittyinfo file, with today's date, so that WittyMediaServer can show what is missing").clicked() || (go && free) {
                            self.gaps_keep();
                        }
                        if ui.add_enabled(free, egui::Button::new("Check again").min_size(vec2(0.0, 26.0))).clicked() {
                            self.gaps_ask(&shows);
                        }
                    } else if primary(ui, &all, free).clicked() || (go && free) {
                        self.gaps_ask(&shows);
                    }
                    if shows.len() > 1 && ui.add_enabled(free, egui::Button::new("Check only this one").min_size(vec2(0.0, 26.0))).clicked() {
                        self.gaps_ask(&[self.tools.at]);
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        wmr_ui::widgets::check(ui, &mut self.tools.no_specials, "Leave out specials");
                        
                    });
                });
            });
        }).mark("do");
        CentralPanel::no_frame().frame(Frame::new().fill(k.bg).inner_margin(Margin::symmetric(24, 16))).show(ui, |ui| self.gaps_of(ui, free)).mark("lib-gaps");
    }

    fn gaps_ask(&mut self, which: &[usize]) {
        let list: Vec<Set> = which.iter().filter_map(|i| self.tools.sets.as_ref()?.get(*i)).cloned().collect();
        self.tools.report = None;
        self.start(Lane::Tools);
        self.work.gaps_ask(list, self.st.clone());
    }

    fn gaps_keep(&mut self) {
        let t = &self.tools;
        let mut jobs = Vec::new();
        for s in t.sets.iter().flatten() {
            if let Some(Ok(c)) = t.checked.get(&s.dir)
                && !c.saved
                && let Some((key, all)) = c.lists.get(c.by)
            {
                jobs.push((s.clone(), (*key).to_owned(), all.clone()));
            }
        }
        self.tools.report = None;
        self.start(Lane::Rename);
        self.work.gaps_keep(jobs);
    }

    fn gaps_of(&mut self, ui: &mut Ui, free: bool) {
        let k = colors(ui);
        let t = &mut self.tools;
        let Some(s) = t.sets.as_ref().and_then(|l| l.get(t.at)).cloned() else { return };
        let c = match t.checked.get_mut(&s.dir) {
            None => {
                let ask = if self.is_busy(Lane::Tools) { "Being looked up now." } else { "Compares your folder with the episode lists online. Nothing is downloaded." };
                calm::heading(ui, &s.title, ask);
                return;
            }
            Some(Err(e)) => {
                calm::heading(ui, &s.title, "");
                callout(ui, k.warn, |ui| {
                    ui.label("This show couldn't be checked.");
                    note(ui, e);
                });
                return;
            }
            Some(Ok(c)) => c,
        };
        let n = c.count(t.no_specials);
        let (text, col) = match n {
            0 => ("Nothing is missing.".to_owned(), k.good),
            1 => ("1 episode is missing.".into(), k.text),
            n => (format!("{n} episodes are missing."), k.text),
        };
        cut(ui, RichText::new(&s.title).size(15.0).color(k.dim));
        ui.label(RichText::new(text).font(bold(if calm::short(ui) { 22.0 } else { 26.0 })).color(col));
        ui.add_space(4.0);
        let name = |i: usize| wmr_core::titles::service_name(c.lists[i].0);
        let mut by = c.by;
        ui.horizontal_wrapped(|ui| {
            if c.lists.len() > 1 {
                ui.label("Checked against the episode list of");
                let r = ComboBox::from_id_salt("gaps-by").selected_text(name(by)).show_ui(ui, |ui| {
                    for i in 0..c.lists.len() {
                        ui.selectable_value(&mut by, i, name(i));
                    }
                });
                named(&r.response, "Whose episode list");
                r.response.on_hover_text("Websites count some shows differently. Use the one your files are numbered by");
            } else if !c.lists.is_empty() {
                ui.label(format!("Checked against {}'s episode list.", name(0)));
            }
            if n > 0 && ui.button("Copy list").on_hover_text("The missing episodes as text").clicked() {
                let all: Vec<String> = c.lists[c.by].1.iter().filter(|x| x.season > 0 || !t.no_specials).flat_map(|x| x.missing.iter().map(|e| line_of(&s.title, x.season, e))).collect();
                ui.ctx().copy_text(all.join("\n"));
            }
        });
        if by != c.by {
            (c.by, c.saved) = (by, false);
        }
        ui.add_space(6.0);
        let (at, no_specials, long) = (t.at, t.no_specials, &mut t.long);
        let Some((_, all)) = c.lists.get(c.by) else { return };
        let mut turn = None;
        ScrollArea::vertical().id_salt("gaps").auto_shrink([false, false]).show(ui, |ui| {
            legend(ui, &k);
            for x in all.iter().filter(|x| x.season > 0 || !no_specials) {
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    let name = if x.season == 0 { "Specials".to_owned() } else { format!("Season {}", x.season) };
                    ui.label(RichText::new(name).font(bold(16.0)));
                    let (says, c) = match x {
                        _ if x.listed == 0 => ("not aired yet".to_owned(), k.dim),
                        _ if x.missing.is_empty() && x.unwanted.is_empty() => (format!("all {} there", x.listed), k.good),
                        _ if x.missing.is_empty() => (format!("{} there, and you don't want the others", x.have), k.good),
                        _ if x.whole() && x.season > 0 => ("the whole season is missing".into(), k.dim),
                        _ => (format!("{} of {} there", x.have, x.listed), k.dim),
                    };
                    ui.colored_label(c, says);
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    let mut all: Vec<(u32, Tile, Option<&wmr_core::lookup::Ep>)> = x.had.iter().map(|n| (*n, Tile::Had, None)).collect();
                    all.extend(x.missing.iter().map(|e| (e.number, Tile::Missing, Some(e))));
                    all.extend(x.unwanted.iter().map(|e| (e.number, Tile::Unwanted, Some(e))));
                    all.extend(x.coming.iter().map(|e| (e.number, Tile::Coming, Some(e))));
                    all.sort_by_key(|a| a.0);
                    for (n, kind, e) in all {
                        if tile(ui, n, x.season, kind, e, free, &k) {
                            turn = Some((x.season, n));
                        }
                    }
                });
                ui.add_space(4.0);
                let most = if long.contains(&(at, x.season)) { usize::MAX } else { 6 };
                for e in x.missing.iter().take(most) {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let r = ui.add_enabled(free, egui::Button::new("I don't want this one"));
                            named(&r, &format!("I don't want S{:02}E{:02}", x.season, e.number));
                            if r.clicked() {
                                turn = Some((x.season, e.number));
                            }
                            ui.label(RichText::new(&e.aired).size(13.0).color(k.dim));
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| cut(ui, format!("{}. {}", e.number, e.title)));
                        });
                    });
                }
                if x.missing.len() > most && ui.button(format!("Show {} more", x.missing.len() - most)).clicked() {
                    long.insert((at, x.season));
                }
                if !x.coming.is_empty() {
                    let next = x.coming.iter().map(|e| e.aired.as_str()).filter(|d| !d.is_empty()).min().map_or_else(String::new, |d| format!(", the next on {d}"));
                    note(ui, &format!("{} still to come{next}. They don't count as missing.", episodes(x.coming.len())));
                }
            }
        });
        if let Some(at) = turn {
            self.unwanted(&s, at);
        }
    }

    /// Not wanted, or wanted after all. It is kept in the show's file at once.
    fn unwanted(&mut self, s: &Set, at: (u32, u32)) {
        let Some(Ok(c)) = self.tools.checked.get_mut(&s.dir) else { return };
        let mut un: BTreeSet<(u32, u32)> = c.lists[c.by].1.iter().flat_map(|x| x.unwanted.iter().map(|e| (x.season, e.number))).collect();
        if !un.remove(&at) {
            un.insert(at);
        }
        c.lists.iter_mut().for_each(|l| gaps::sort_out(&mut l.1, &un));
        c.saved = false;
        self.start(Lane::Rename);
        self.work.gaps_unwanted(s.clone(), un);
    }

    fn extras_list(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let shown = self.tools.shown();
        if shown.is_empty() {
            calm::page(ui, "extras-none", |ui| {
                calm::heading(ui, "No trailers or extras here", "Put them in a folder such as Trailers, Featurettes, Deleted Scenes or Season 00 in the folder of the show or film, then press “Scan for changes”.");
            });
            return;
        }
        let clash: HashSet<usize> = self.tools.set().map(extras::clashes).unwrap_or_default().into_iter().flat_map(|c| c.1).collect();
        let t = &mut self.tools;
        Frame::new().inner_margin(Margin::symmetric(10, 4)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let mut all = shown.iter().all(|i| t.ticked.contains(i));
                if wmr_ui::widgets::check(ui, &mut all, format!("Select all {}", shown.len())).changed() {
                    t.ticked = if all { shown.iter().copied().collect() } else { BTreeSet::new() };
                    t.rows.clear();
                }
                note(ui, "Select one or more to say what they are, or to find subtitles.");
            });
        });
        let Some(s) = t.sets.as_ref().and_then(|l| l.get(t.at)) else { return };
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().id_salt("extras").auto_shrink([false, false]).show_rows(ui, 38.0, shown.len(), |ui, range| {
            for i in shown[range].iter().copied() {
                let x = &s.extras[i];
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
                let on = t.ticked.contains(&i);
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, on, &x.title));
                if on || resp.hovered() {
                    ui.painter().rect_filled(r, 0.0, if on { k.accent.gamma_multiply(0.2) } else { k.hover });
                }
                ui.painter().line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, k.line));
                let mut ui = ui.new_child(egui::UiBuilder::new().id_salt(i).max_rect(r.shrink2(vec2(10.0, 3.0))).layout(Layout::left_to_right(Align::Center)));
                let mut tick = on;
                let c = wmr_ui::widgets::edged(&mut ui, |ui| ui.add(egui::Checkbox::without_text(&mut tick)));
                named(&c, &format!("Select {}", x.title));
                if c.changed() {
                    if !t.ticked.remove(&i) {
                        t.ticked.insert(i);
                    }
                    t.rows.clear();
                } else if resp.clicked() {
                    if ui.input(|i| i.modifiers.command) {
                        if !t.ticked.remove(&i) {
                            t.ticked.insert(i);
                        }
                    } else {
                        t.ticked = BTreeSet::from([i]);
                    }
                    t.rows.clear();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if x.missing {
                        badge(ui, "Not in the folder", k.warn).on_hover_text("It is listed in the .wittyinfo, but its video isn't there now");
                    } else if !x.listed {
                        badge(ui, "New", k.info).on_hover_text("Not listed in the .wittyinfo yet");
                    }
                    if let Some(n) = &x.special {
                        let c = if clash.contains(&i) { k.warn } else { k.good };
                        badge(ui, &format!("Special {}", s00(n.episode)), c);
                    }
                    if x.special.is_none() && x.numbers.values().any(|n| n.season == 0) {
                        badge(ui, "Listed as a special", k.info).on_hover_text("A service lists it as an official special. Select it to make it one");
                    }
                    if x.disputed() {
                        badge(ui, "Numbers differ", k.warn);
                    }
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        cut(ui, RichText::new(&x.title).size(13.0));
                        let place = x.file.strip_prefix(&s.dir).unwrap_or(&x.file).to_string_lossy();
                        cut(ui, RichText::new(format!("{} · {} · {place}", x.sort.label(), belongs(x, s.show))).size(12.0).color(k.faint)).on_hover_text(place);
                    });
                });
            }
        });
    }

    fn edit_extras(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let hand = self.tools.hand();
        let Some(mut s) = self.tools.set().cloned() else { return };
        let one = if let [i] = hand[..] { Some(i) } else { None };
        if one.is_some_and(|i| !s.extras[i].missing) {
            self.tool_rows(&hand);
            self.with_tools(|a| {
                if !a.rows.is_empty() {
                    a.side_film(ui, 0);
                }
            });
        }
        ScrollArea::vertical().id_salt("edit-extras").auto_shrink([false, false]).show(ui, |ui| {
            let mut did = false;
            if let Some(i) = one {
                ui.label(RichText::new("Title").size(12.0).color(k.faint));
                let r = ui.add(edit(&mut s.extras[i].title).desired_width(f32::INFINITY));
                named(&r, "Title");
                did |= r.changed();
            } else {
                ui.label(RichText::new(format!("{} selected", items(hand.len()))).font(bold(13.5)));
                note(ui, "What you change here is changed for all of them.");
            }
            ui.horizontal(|ui| {
                ui.label("It is a");
                let first = s.extras[hand[0]].sort;
                let same = hand.iter().all(|i| s.extras[*i].sort == first);
                let r = ComboBox::from_id_salt("sort").width(190.0).selected_text(if same { first.label() } else { "Different things" }).show_ui(ui, |ui| {
                    for x in Sort::ALL {
                        if ui.selectable_label(same && x == first, x.label()).clicked() {
                            hand.iter().for_each(|i| s.extras[*i].sort = x);
                            did = true;
                        }
                    }
                });
                named(&r.response, "What it is");
            });
            if s.show {
                did |= goes_with(ui, &mut s, &hand);
                did |= official(ui, &mut s, &hand, &k);
            }
            if did {
                if let Some(x) = self.tools.sets.as_mut().and_then(|l| l.get_mut(self.tools.at)) {
                    *x = s.clone();
                }
                self.tools.touched();
            }
            if hand.iter().any(|i| s.extras[*i].missing) {
                callout(ui, k.warn, |ui| {
                    note(ui, "The video isn't in the folder now. The list keeps it in case it comes back.");
                    if ui.button("Take it off the list").clicked()
                        && let Some(x) = self.tools.sets.as_mut().and_then(|l| l.get_mut(self.tools.at))
                    {
                        let gone: HashSet<usize> = hand.iter().copied().filter(|i| x.extras[*i].missing).collect();
                        let mut n = 0;
                        x.extras.retain(|_| {
                            n += 1;
                            !gone.contains(&(n - 1))
                        });
                        self.tools.ticked.clear();
                        self.tools.touched();
                    }
                });
                return;
            }
            self.extra_subs(ui, &hand, &k);
        });
    }

    /// The selected ones as files to work on, with what they are searched by.
    fn tool_rows(&mut self, hand: &[usize]) {
        let t = &mut self.tools;
        let Some(s) = t.sets.as_ref().and_then(|l| l.get(t.at)) else { return };
        if !t.rows.is_empty() {
            return;
        }
        // An id is never used twice: an answer to the ones before must not land here.
        t.next = t.next.max(FIRST).wrapping_add(10_000).max(FIRST);
        for (n, i) in hand.iter().enumerate().filter(|(_, i)| !s.extras[**i].missing).take(9_999) {
            let it = extras::item(s, &s.extras[*i]);
            t.rows.push(Row { id: t.next + n as Id, name: it.name(), item: Arc::new(it), ..Row::default() });
        }
        t.sel.clear();
        t.cursor = None;
    }

    /// Subtitles for what is selected: the same as on the Subtitles page, found by the special's number.
    fn extra_subs(&mut self, ui: &mut Ui, hand: &[usize], k: &Colors) {
        ui.add_space(8.0);
        ui.separator();
        ui.label(RichText::new("Subtitles").font(bold(13.5)));
        note(ui, "Find subtitles for bonus episodes here. A special is searched by its number, not by its file name.");
        self.tool_rows(hand);
        let n = self.tools.rows.len();
        let numbered = self.tools.set().is_some_and(|s| hand.iter().all(|i| s.extras[*i].special.is_some()));
        if !numbered {
            note(ui, "Few services have subtitles for extras that aren't official specials, so check what is found.");
        }
        let free = !self.held_up();
        self.with_tools(|a| {
            ui.horizontal_wrapped(|ui| {
                a.wants_pick(ui);
                let ready = a.sub_tally().ready;
                if ready > 0 {
                    if primary(ui, &format!("Save {}", crate::subs_page::subtitles(ready)), free).clicked() {
                        a.save_subs();
                    }
                    if ui.add_enabled(free, egui::Button::new("Search again")).clicked() {
                        a.find_subs();
                    }
                } else if primary(ui, &format!("Find subtitles for {}", files(n)), free && n > 0 && !a.st.subtitle_languages.is_empty()).clicked() {
                    a.find_subs();
                }
            });
            ui.horizontal(|ui| {
                ui.colored_label(k.dim, "Save for");
                a.save_for(ui, 180.0);
            });
            for i in 0..a.rows.len().min(40) {
                if n > 1 {
                    ui.add_space(4.0);
                    cut(ui, RichText::new(&a.rows[i].name).font(bold(12.0)));
                    if a.rows[i].slots.is_empty() {
                        continue;
                    }
                }
                ui.push_id(("extra-subs", i), |ui| a.side_subs(ui, i, k));
            }
        });
    }

    fn save_bar(&mut self, ui: &mut Ui, go: bool) {
        let k = colors(ui);
        let free = !self.held_up() && !self.is_busy(Lane::Tools);
        let Some(s) = self.tools.set() else { return };
        let hand: BTreeSet<usize> = self.tools.ticked.clone();
        let picks = |i: usize| hand.is_empty() || hand.contains(&i);
        let plan = extras::sorted(s, picks);
        let moves = plan.as_ref().map_or(0, |p| p.iter().filter(|x| s.extras.iter().any(|e| e.file == x.from)).count());
        let (dirty, any) = (self.tools.dirty(), !s.extras.is_empty());
        let file = s.witty.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let (mut list, mut sort) = (false, false);
        ui.horizontal(|ui| {
            ui.set_min_height(30.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let can = free && dirty;
                list = primary(ui, if dirty { "Save this list" } else { "Saved" }, can).on_hover_text(format!("Writes what each one is and where it belongs into {file}. No video is moved")).clicked() || (go && can);
                let text = if moves == 0 { "Sort into folders".to_owned() } else { format!("Sort {} into folders", files(moves)) };
                let r = ui.add_enabled(free && moves > 0, egui::Button::new(text).min_size(vec2(0.0, 26.0)));
                let why = match &plan {
                    Err(e) => e.as_str(),
                    _ if any => "They are in the right folders already",
                    _ => "There is nothing to sort",
                };
                let r = r.on_disabled_hover_text(why).on_hover_ui(|ui| {
                    ui.set_max_width(560.0);
                    for x in plan.iter().flatten().take(14) {
                        let rel = |p: &std::path::Path| p.strip_prefix(&s.dir).unwrap_or(p).to_string_lossy().into_owned();
                        ui.label(RichText::new(rel(&x.from)).size(12.0).color(k.dim));
                        ui.label(RichText::new(format!("    goes to {}", rel(&x.to))).size(12.0));
                    }
                });
                sort = r.clicked();
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let (text, c) = match (dirty, moves) {
                        (true, _) => (format!("Your choices go into {file}. No video is moved by that."), k.text),
                        (_, 0) => ("All sorted and saved. Nothing left to do.".into(), k.good),
                        _ => ("Saved. Using Plex or Jellyfin? Sort them into folders, so they show up there too.".into(), k.text),
                    };
                    ui.add(egui::Label::new(RichText::new(text).size(14.0).color(c)).wrap());
                });
            });
        });
        if (list || sort) && let Some(s) = self.tools.set().cloned() {
            self.preview.stop();
            self.tools.report = None;
            self.start(Lane::Rename);
            if sort {
                self.work.tools_sort(s, plan.unwrap_or_default(), self.st.clone());
            } else {
                self.work.tools_list(s);
            }
        }
    }
}

impl Checked {
    pub fn count(&self, no_specials: bool) -> usize {
        self.lists.get(self.by).map_or(0, |(_, l)| l.iter().filter(|s| s.season > 0 || !no_specials).map(|s| s.missing.len()).sum())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tile {
    Had,
    Missing,
    Unwanted,
    Coming,
}

fn line_of(show: &str, season: u32, e: &wmr_core::lookup::Ep) -> String {
    let day = if e.aired.is_empty() { String::new() } else { format!(" ({})", e.aired) };
    format!("{show} S{season:02}E{:02} {}{day}", e.number, e.title)
}

fn paint_tile(ui: &Ui, r: egui::Rect, text: &str, kind: Tile, k: &Colors) {
    let p = ui.painter();
    let line = |c| p.rect_stroke(r.shrink(0.75), 6.0, Stroke::new(1.5, c), egui::StrokeKind::Inside);
    let c = match kind {
        Tile::Had => {
            p.rect_filled(r, 6.0, k.accent);
            egui::Color32::WHITE
        }
        Tile::Missing => {
            line(k.warn);
            k.text
        }
        Tile::Unwanted | Tile::Coming => {
            p.rect_filled(r, 6.0, k.raised);
            k.faint
        }
    };
    let g = p.layout_no_wrap(text.to_owned(), if kind == Tile::Had { bold(13.0) } else { font(13.0) }, c);
    p.galley(r.center() - g.size() / 2.0, g, c);
    if kind == Tile::Unwanted {
        p.line_segment([r.left_bottom() + vec2(8.0, -8.0), r.right_top() + vec2(-8.0, 8.0)], Stroke::new(1.5, k.faint));
    }
}

/// An episode's number: filled when it is there, hollow when it is missing. Gives whether it was turned to wanted or not.
fn tile(ui: &mut Ui, n: u32, season: u32, kind: Tile, e: Option<&wmr_core::lookup::Ep>, free: bool, k: &Colors) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(38.0, 30.0), Sense::click());
    let says = match kind {
        Tile::Had => "there",
        Tile::Missing => "missing",
        Tile::Unwanted => "not wanted",
        Tile::Coming => "not aired yet",
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Episode {n}: {says}")));
    paint_tile(ui, r, &n.to_string(), kind, k);
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_stroke(r.expand(1.5), 7.0, Stroke::new(1.0, k.accent_text), egui::StrokeKind::Outside);
    }
    let mut turned = false;
    let title = e.map_or_else(|| format!("S{season:02}E{n:02} is there"), |e| format!("{}. {}", e.number, e.title));
    let resp = resp.on_hover_text(e.map_or_else(|| title.clone(), |e| if e.aired.is_empty() { format!("{title}: {says}") } else { format!("{title}, {}: {says}", e.aired) }));
    if matches!(kind, Tile::Missing | Tile::Unwanted) {
        egui::Popup::menu(&resp).show(|ui| {
            ui.label(RichText::new(&title).font(bold(13.0)));
            if ui.add_enabled(free, egui::Button::new(if kind == Tile::Missing { "I don't want this one" } else { "I want it after all" })).clicked() {
                turned = true;
                ui.close();
            }
        });
    }
    turned
}

fn legend(ui: &mut Ui, k: &Colors) {
    ui.horizontal_wrapped(|ui| {
        for (kind, name) in [(Tile::Had, "You have it"), (Tile::Missing, "Missing"), (Tile::Unwanted, "You don't want it"), (Tile::Coming, "Not aired yet")] {
            let (r, _) = ui.allocate_exact_size(vec2(18.0, 16.0), Sense::hover());
            paint_tile(ui, r, "", kind, k);
            ui.label(RichText::new(name).size(13.0).color(k.dim));
            ui.add_space(8.0);
        }
    });
}

fn episodes(n: usize) -> String {
    if n == 1 { "1 episode".into() } else { format!("{n} episodes") }
}

/// Asks what each show should have, and compares.
pub fn check(s: &Set, st: &wmr_core::settings::Settings) -> Result<Vec<(&'static str, Vec<Season>)>, String> {
    let year = wmr_core::detect::detect(&s.dir.join("x.mkv"), None).year;
    let lists = extras::ask(st, &s.title, year)?;
    let mut set = s.clone();
    for (key, o) in &lists {
        extras::numbers_from(&mut set, key, o);
    }
    let have = gaps::have(&set);
    let today = jiff::Timestamp::now().strftime("%Y-%m-%d").to_string();
    let mut out: Vec<_> = lists.iter().map(|(key, o)| (*key, gaps::find(&set, &have, key, o, &today))).collect();
    let un = gaps::unwanted(&set.witty);
    out.iter_mut().for_each(|l| gaps::sort_out(&mut l.1, &un));
    // The list that knows most of what is there is likely the one the files are numbered by.
    out.sort_by_key(|(_, l)| std::cmp::Reverse(l.iter().map(|s| s.have).sum::<usize>()));
    Ok(out)
}

impl Tools {
    /// A set as it is after a job: read again, so that what is listed is what the file says.
    fn put(&mut self, s: Set) {
        self.changed.remove(&s.dir);
        self.rows.clear();
        self.ticked.clear();
        if let Some(x) = self.sets.iter_mut().flatten().find(|x| x.dir == s.dir) {
            *x = s;
        }
    }
}

fn belongs(x: &extras::Extra, show: bool) -> String {
    match x.with.as_slice() {
        [] if show => "The whole show".into(),
        [] => "The film".into(),
        l => l.iter().map(|w| w.label()).collect::<Vec<_>>().join(", "),
    }
}

/// The seasons and episodes it goes with. Gives whether that changed.
fn goes_with(ui: &mut Ui, s: &mut Set, hand: &[usize]) -> bool {
    let mut did = false;
    let first = s.extras[hand[0]].with.clone();
    let same = hand.iter().all(|i| s.extras[*i].with == first);
    let mut now = if same { first } else { Vec::new() };
    ui.horizontal_wrapped(|ui| {
        ui.label("It belongs to");
        if !same {
            note(ui, "different places");
        } else if now.is_empty() {
            note(ui, "the whole show");
        }
        let mut gone = None;
        for (n, w) in now.iter().enumerate() {
            let r = ui.small_button(format!("{}  ×", w.label())).on_hover_text("Take this away");
            named(&r, &format!("Take away {}", w.label()));
            if r.clicked() {
                gone = Some(n);
            }
        }
        if let Some(n) = gone {
            now.remove(n);
            did = true;
        }
    });
    let id = ui.scope_id().with("add-with");
    let (mut season, mut episode) = ui.data(|d| d.get_temp::<(u32, u32)>(id)).unwrap_or((s.seasons.first().copied().unwrap_or(1), 0));
    ui.horizontal(|ui| {
        ui.label("Season");
        named(&ui.add(DragValue::new(&mut season).range(1..=999)), "Season");
        ui.label("episode");
        let r = ui.add(DragValue::new(&mut episode).range(0..=9999).custom_formatter(|n, _| if n < 1.0 { "all".into() } else { format!("{n:.0}") }));
        named(&r, "Episode");
        let w = With { season, episode: (episode > 0).then_some(episode) };
        if ui.add_enabled(!now.contains(&w), egui::Button::new("Add")).on_hover_text("It can belong to several episodes or seasons at once").clicked() {
            now.push(w);
            now.sort();
            did = true;
        }
    });
    ui.data_mut(|d| d.insert_temp(id, (season, episode)));
    if did {
        hand.iter().for_each(|i| s.extras[*i].with = now.clone());
    }
    did
}

/// Whether it is an official special, and under which number.
fn official(ui: &mut Ui, s: &mut Set, hand: &[usize], k: &Colors) -> bool {
    let mut did = false;
    let mut on = hand.iter().all(|i| s.extras[*i].special.is_some());
    if wmr_ui::widgets::check(ui, &mut on, "Official special").on_hover_text("It also shows among the show's Specials, under a number such as S00E04. It can still belong to an episode or season").changed() {
        did = true;
        for i in hand {
            if on {
                let used: HashSet<u32> = s.extras.iter().filter_map(|x| x.special.as_ref()).map(|n| n.episode).collect();
                let x = &mut s.extras[*i];
                if x.special.is_none() {
                    // What a service says, or else the first free number.
                    let says = x.numbers.iter().find(|(_, n)| n.season == 0 && !used.contains(&n.episode)).map(|(k, n)| Special { episode: n.episode, from: k.clone() });
                    x.special = says.or_else(|| (1..).find(|n| !used.contains(n)).map(|episode| Special { episode, from: String::new() }));
                }
            } else {
                s.extras[*i].special = None;
            }
        }
    }
    let [i] = hand else { return did };
    let x = &mut s.extras[*i];
    let Some(sp) = &mut x.special else { return did };
    ui.horizontal(|ui| {
        ui.label("Its number: S00E");
        let r = ui.add(DragValue::new(&mut sp.episode).range(0..=9999).custom_formatter(|n, _| format!("{n:02.0}")));
        named(&r, "Special number");
        if r.changed() {
            sp.from.clear();
            did = true;
        }
        if sp.from.is_empty() {
            note(ui, "chosen by you");
        }
    });
    for (key, n) in &x.numbers {
        let at = format!("{}: S{:02}E{:02}  {}", wmr_core::titles::service_name(key), n.season, n.episode, n.title);
        if n.season == 0 {
            if wmr_ui::widgets::choice(ui, sp.from == *key, at).clicked() {
                *sp = Special { episode: n.episode, from: key.clone() };
                did = true;
            }
        } else {
            ui.colored_label(k.dim, at).on_hover_text("This service has it as an episode of a season, not as a special");
        }
    }
    if x.numbers.is_empty() {
        note(ui, "“Look up special numbers” above shows what each service calls it.");
    }
    did
}

/// Whether an answer is for a file of this page.
pub fn is_ours(m: &Msg) -> bool {
    let id = match m {
        Msg::Slots(id, ..) | Msg::Slot(id, ..) | Msg::SubSaved(id, ..) | Msg::SavedSubs(id, ..) | Msg::SubLines(id, ..) | Msg::SubNote(id, ..) | Msg::Still(id, ..) => *id,
        _ => return false,
    };
    id >= FIRST
}
