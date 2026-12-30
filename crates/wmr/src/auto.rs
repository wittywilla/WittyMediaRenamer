//! The page for automatic conversion: its queue, flows, watched folders, checks, figures, and the computers that work.
//!
//! What it shows is read in the background, so a long queue or a slow disk never holds up the window.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, CentralPanel, Color32, Frame, Key, Layout, Margin, Modifiers as M, Panel, Rect, Response, RichText, ScrollArea, Sense, Ui, pos2, vec2};
use wmr_core::convert::Preset;
use wmr_flow::accept::Held;
use wmr_flow::engine::{Engine, View};
use wmr_flow::figures::{Figures, Line, Sum};
use wmr_flow::health::{Depth, Health};
use wmr_flow::office::{Job, State};
use wmr_flow::{Do, Flow, Folder, Office, Output, Rules, Running, flow};
use wmr_panes::network::size;
use wmr_ui::theme::{Colors, Icon, bold, colors, font, icon};
use wmr_ui::tour::Mark;
use wmr_ui::widgets::{callout, icon_text, named, note, primary, progress, section, segmented};

use crate::app::{App, Tab};
use crate::bars::{files, thousands};

pub const ROW: f32 = 22.0;
/// Kept free at the right of a list, so that its columns stay under their names when a scroll bar comes.
const BAR: f32 = 10.0;
/// How many lines of a long list are read at once.
const LOT: u32 = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Place {
    #[default]
    Queue,
    Flows,
    Folders,
    Health,
    Figures,
    Nodes,
}

const PLACES: [(Place, &str, &str); 6] = [
    (Place::Queue, "Queue", "What runs, and what waits for its turn"),
    (Place::Flows, "Flows", "Which files, what to do with them, and when to keep the result"),
    (Place::Folders, "Watched folders", "Where new files are looked for"),
    (Place::Health, "Health checks", "Files with damage"),
    (Place::Figures, "Figures", "What it came to, and the originals that are still held"),
    (Place::Nodes, "Nodes", "The computers that work, and when"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sums {
    #[default]
    Done,
    By,
    Held,
}

/// What is to be read: only what the page shows.
#[derive(Debug, Clone, PartialEq, Default)]
struct Want {
    place: Place,
    only: Option<State>,
    from: u32,
    words: String,
    sums: Sums,
    folder: String,
}

/// What was read.
#[derive(Default)]
pub struct Seen {
    pub view: View,
    pub queue: Vec<Job>,
    pub flows: Vec<Flow>,
    pub agreed: HashSet<String>,
    pub folders: Vec<Folder>,
    pub rules: Rules,
    figures: Figures,
    lines: Vec<Line>,
    damaged: Vec<(PathBuf, i64, Health)>,
    held: Vec<Held>,
    decided: Vec<(PathBuf, String, bool)>,
    from: u32,
}

/// What is said to the person: words, and whether they are good news.
type Said = (String, bool);
/// What is being read, for what, and after which change.
type Reading = (Receiver<Result<Seen, String>>, Want, u64);

pub struct Auto {
    desk: Option<(Arc<Office>, Arc<Mutex<Engine>>)>,
    /// It can't be used, and why.
    broken: Option<String>,
    asked_early: bool,
    pub place: Place,
    want: Want,
    pub seen: Seen,
    got_any: bool,
    reading: Option<Reading>,
    read: (Want, u64, Option<Instant>),
    /// Goes up with every change made here: what was read before it is out of date.
    writes: u64,
    /// The chosen line of each list.
    pub cur: HashMap<Place, String>,
    /// Which lines are there now, from the first that was read.
    ids: Vec<String>,
    base: usize,
    follow: bool,
    /// Changed but not kept yet, by id.
    pub flows: HashMap<String, Flow>,
    pub folders: HashMap<String, Folder>,
    rules: Option<Rules>,
    /// These flows name folders of this computer. Asked about once before they are written down.
    pub names: Vec<String>,
    forget: bool,
    pub said: Vec<Said>,
    late: (Sender<Said>, Receiver<Said>),
}

impl Default for Auto {
    fn default() -> Auto {
        Auto {
            desk: None,
            broken: None,
            asked_early: false,
            place: Place::Queue,
            want: Want::default(),
            seen: Seen::default(),
            got_any: false,
            reading: None,
            read: Default::default(),
            writes: 0,
            cur: HashMap::new(),
            ids: Vec::new(),
            base: 0,
            follow: false,
            flows: HashMap::new(),
            folders: HashMap::new(),
            rules: None,
            names: Vec::new(),
            forget: false,
            said: Vec::new(),
            late: channel(),
        }
    }
}

impl Drop for Auto {
    /// What runs is ended before the program is: nothing goes on without a window.
    fn drop(&mut self) {
        self.end();
    }
}

// ---------------------------------------------------------------- lists

/// A place in a row. A picture is there so that no state is told by color alone.
pub struct Cell(pub String, pub Color32, pub Option<Icon>);

pub fn cell(s: impl Into<String>, c: Color32) -> Cell {
    Cell(s.into(), c, None)
}

/// A line of a list: its name, its places, whether it is on, and how far it is.
pub type Drawn = (String, Vec<Cell>, Option<bool>, Option<f32>);

/// Widths: a number of points, or below zero a share of what is left. 0 leaves the column out.
fn spread(w: &[f32], all: f32) -> Vec<f32> {
    let fixed: f32 = w.iter().filter(|x| **x > 0.0).sum();
    let shares: f32 = w.iter().filter(|x| **x < 0.0).map(|x| -x).sum();
    let left = (all - fixed - 12.0 - BAR).max(0.0);
    w.iter().map(|x| if *x < 0.0 { left * -x / shares } else { *x }).collect()
}

fn write_row(ui: &Ui, r: Rect, w: &[f32], cells: &[Cell], at: f32) {
    let mut x = r.left() + at;
    for (w, Cell(s, c, i)) in w.iter().zip(cells) {
        if *w <= 0.0 {
            continue;
        }
        let mut gap = 0.0;
        if let Some(i) = i {
            icon(ui.painter(), Rect::from_center_size(pos2(x + 6.0, r.center().y), vec2(11.0, 11.0)), *i, *c);
            gap = 17.0;
        }
        let mut j = egui::text::LayoutJob::simple_singleline(s.clone(), font(12.0), *c);
        j.wrap = egui::text::TextWrapping::truncate_at_width((w - gap - 10.0).max(0.0));
        let g = ui.painter().layout_job(j);
        ui.painter().galley(pos2(x + gap, r.center().y - g.size().y / 2.0), g, *c);
        x += w;
    }
}

fn head(ui: &mut Ui, w: &[f32], names: &[&str], at: f32) {
    let k = colors(ui);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    ui.painter().rect_filled(r, 0.0, k.tile);
    let w = spread(w, r.width() - at);
    write_row(ui, r, &w, &names.iter().map(|n| cell(*n, k.dim)).collect::<Vec<_>>(), at + 8.0);
}

/// One line. `tick`: it can be on or off. Gives what was pressed: the line, and its tick.
fn line(ui: &mut Ui, w: &[f32], on: bool, tick: Option<bool>, name: &str, cells: &[Cell], done: Option<f32>) -> (Response, bool) {
    let k = colors(ui);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, on, name));
    if on || resp.hovered() {
        ui.painter().rect_filled(r, 0.0, if on { k.accent.gamma_multiply(0.24) } else { k.hover });
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(r.shrink(0.5), 0.0, egui::Stroke::new(1.0, k.accent_text), egui::StrokeKind::Inside);
    }
    if let Some(d) = done {
        let mut b = r;
        b.set_top(r.bottom() - 2.0);
        b.set_width(r.width() * d.clamp(0.0, 1.0));
        ui.painter().rect_filled(b, 0.0, k.accent);
    }
    let mut hit = false;
    let at = tick.map_or(0.0, |_| 22.0);
    if let Some(t) = tick {
        let b = Rect::from_center_size(pos2(r.left() + 15.0, r.center().y), vec2(18.0, 18.0));
        let x = ui.interact(b, resp.id.with("on"), Sense::click());
        x.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, t, format!("{name}: on")));
        if x.has_focus() {
            ui.painter().rect_stroke(b, 3.0, egui::Stroke::new(1.0, k.accent_text), egui::StrokeKind::Inside);
        }
        icon(ui.painter(), b.shrink(2.5), Icon::Tick(t), if t { k.accent } else { k.faint });
        hit = x.on_hover_text(if t { "On" } else { "Off" }).clicked();
    }
    let w = spread(w, r.width() - at);
    write_row(ui, r, &w, cells, at + 8.0);
    (resp, hit)
}

fn blank(ui: &mut Ui, text: &str) {
    ui.add_space(14.0);
    let c = colors(ui).dim;
    ui.vertical_centered(|ui| ui.label(RichText::new(text).color(c)));
}

/// A name, and words beside it that wrap.
pub fn fact(ui: &mut Ui, name: &str, text: impl Into<RichText>) {
    ui.horizontal_top(|ui| {
        let c = colors(ui).dim;
        ui.allocate_ui_with_layout(vec2(74.0, 18.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(74.0);
            ui.label(RichText::new(name).size(12.0).color(c));
        });
        ui.add(egui::Label::new(text.into().size(12.0)).wrap());
    });
}

pub fn button(ui: &mut Ui, on: bool, text: &str) -> Response {
    ui.add_enabled(on, egui::Button::new(text).min_size(vec2(0.0, 24.0)))
}

fn name_of(p: &Path) -> String {
    wmr_flow::facts::name_of(p)
}

fn day(at: i64) -> String {
    jiff::Timestamp::from_second(at).map_or_else(|_| String::new(), |t| jiff::ZonedDateTime::new(t, jiff::tz::TimeZone::system()).strftime("%Y-%m-%d %H:%M").to_string())
}

fn ago(at: i64) -> String {
    match wmr_flow::now() - at {
        _ if at == 0 => "Not yet".into(),
        ..60 => "Just now".into(),
        s @ 60..3600 => format!("{} min ago", s / 60),
        s @ 3600..86_400 => format!("{} h ago", s / 3600),
        s => format!("{} days ago", s / 86_400),
    }
}

/// `45% smaller`, or nothing when that isn't known.
fn change(before: u64, after: u64) -> Option<String> {
    if before == 0 || after == 0 {
        return None;
    }
    let p = ((1.0 - after as f64 / before as f64) * 100.0).round();
    Some(match p {
        p if p >= 1.0 => format!("{p}% smaller"),
        p if p <= -1.0 => format!("{}% larger", -p),
        _ => "The same size".into(),
    })
}

fn saved(n: i64) -> String {
    if n < 0 { format!("{} more used", size(n.unsigned_abs())) } else { size(n as u64) }
}

/// High, normal and low. Any other number a flow has is written as it is.
fn rank(p: i32) -> String {
    match p {
        10 => "High".into(),
        0 => "Normal".into(),
        -10 => "Low".into(),
        p => p.to_string(),
    }
}

pub fn goes(o: &Output) -> String {
    match o {
        Output::Beside => "Beside the original".into(),
        Output::Replace { days } => format!("In its place, held {days} day{}", if *days == 1 { "" } else { "s" }),
        Output::Into { folder } if folder.as_os_str().is_empty() => "No folder yet".into(),
        Output::Into { folder } => folder.display().to_string(),
    }
}

/// Where results go. True when changed.
fn output(ui: &mut Ui, o: &mut Output, salt: &str) -> bool {
    let k = colors(ui);
    let was = o.clone();
    let mut n = match o {
        Output::Beside => 0,
        Output::Replace { .. } => 1,
        Output::Into { .. } => 2,
    };
    if segmented(ui, &mut n, &[(0, "Beside it", "The original stays"), (1, "In its place", "The original makes room, and is held for some days"), (2, "Elsewhere", "The original stays, and the result goes to another folder")]) {
        *o = match n {
            0 => Output::Beside,
            1 => Output::Replace { days: 14 },
            _ => Output::Into { folder: PathBuf::new() },
        };
    }
    match o {
        Output::Beside => drop(note(ui, "The original stays. The result goes beside it, under a name of its own.")),
        Output::Replace { days } => {
            ui.horizontal(|ui| {
                ui.label("Hold the original for");
                let unit = if *days == 1 { " day" } else { " days" };
                let r = ui.add(egui::DragValue::new(days).clamp_existing_to_range(false).range(1..=3650).suffix(unit));
                named(&r, "Days the original is held");
            });
            callout(ui, k.warn, |ui| {
                note(ui, "After that the original is deleted for good, if the result is still there and whole. Until then it can be put back under Figures.");
            });
        }
        Output::Into { folder } => {
            ui.horizontal(|ui| {
                let mut s = folder.display().to_string();
                let r = ui.add(wmr_ui::widgets::edit(&mut s).id_salt(salt).hint_text("A folder").desired_width((ui.available_width() - 74.0).max(60.0)));
                named(&r, "Folder for results");
                if r.changed() {
                    *folder = s.into();
                }
                if button(ui, true, "Choose…").clicked() && let Some(d) = rfd::FileDialog::new().pick_folder() {
                    *folder = d;
                }
            });
            note(ui, "The original stays. The same folders are made inside.");
        }
    }
    *o != was
}

// ---------------------------------------------------------------- reading and changing

fn read(o: &Office, e: &Mutex<Engine>, w: &Want) -> Result<Seen, String> {
    let view = e.lock().unwrap_or_else(|e| e.into_inner()).view();
    let mut s = Seen { view, flows: o.flows()?, agreed: o.agreed()?, folders: o.folders()?, rules: o.rules()?, from: w.from, ..Seen::default() };
    match w.place {
        Place::Queue => s.queue = o.queue(w.only, w.from, LOT)?,
        Place::Folders => s.decided = o.decisions(&w.folder, true, 0, 100)?,
        Place::Health => s.damaged = o.damaged()?,
        Place::Figures => {
            s.figures = o.figures()?;
            match w.sums {
                Sums::Done => s.lines = o.history(&w.words, 0, 5000)?,
                Sums::Held => s.held = o.held(false)?,
                Sums::By => {}
            }
        }
        Place::Flows | Place::Nodes => {}
    }
    Ok(s)
}

impl Auto {
    /// Opens the queue that is kept in the program's own folder.
    pub fn open(&mut self) {
        if self.desk.is_none() && self.broken.is_none() {
            match Office::open() {
                Ok(o) => self.with(o),
                Err(e) => {
                    wmr_core::log::failure("Automatic conversion can't be used", &e);
                    self.broken = Some(e);
                }
            }
        }
    }

    pub fn with(&mut self, o: Office) {
        let e = Engine::with(o);
        self.desk = Some((e.office.clone(), Arc::new(Mutex::new(e))));
    }

    /// Goes on with what a person turned on before, without waiting for the page to be opened.
    pub fn early(&mut self) {
        if !std::mem::replace(&mut self.asked_early, true) && self.desk.is_none() && wmr_core::settings::data_dir().join("conversions.sqlite").is_file() {
            self.open();
        }
    }

    pub fn end(&mut self) {
        if let Some((_, e)) = self.desk.take() {
            e.lock().unwrap_or_else(|e| e.into_inner()).stop();
        }
    }

    pub fn office(&self) -> Option<&Office> {
        self.desk.as_ref().map(|d| &*d.0)
    }

    fn engine(&self, f: impl FnOnce(&mut Engine)) {
        if let Some((_, e)) = &self.desk {
            f(&mut e.lock().unwrap_or_else(|e| e.into_inner()));
        }
    }

    /// Changes something, says so when that failed, and reads anew.
    pub fn change<T>(&mut self, f: impl FnOnce(&Office) -> Result<T, String>) -> Option<T> {
        let r = f(self.office()?);
        self.writes += 1;
        r.map_err(|e| self.said.push((e, false))).ok()
    }

    /// Something is on that has work to do, so the engine should run.
    fn wanted(&self) -> bool {
        self.seen.flows.iter().any(|f| f.on) && (self.seen.folders.iter().any(|f| f.on) || self.seen.view.counts.waiting > 0)
    }

    /// Takes in what was read, and asks again when something changed. `shown`: the page is in sight.
    pub fn tick(&mut self, ctx: &egui::Context, shown: bool) {
        while let Ok(s) = self.late.1.try_recv() {
            self.said.push(s);
            self.writes += 1;
        }
        let Some((office, engine)) = self.desk.clone() else { return };
        if let Some((rx, want, writes)) = &self.reading {
            match rx.try_recv() {
                Ok(r) => {
                    // What was read before a change here would show the old state for a moment.
                    if *writes == self.writes {
                        match r {
                            Ok(s) => (self.seen, self.got_any) = (s, true),
                            Err(e) if self.got_any => wmr_core::log::failure("The conversion queue couldn't be read", &e),
                            Err(e) => self.broken = Some(e),
                        }
                        self.read = (want.clone(), *writes, Some(Instant::now()));
                        if self.wanted() {
                            self.engine(Engine::start);
                        }
                    }
                    self.reading = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(_) => self.reading = None,
            }
        }
        self.want.place = self.place;
        self.want.folder = if self.place == Place::Folders { self.cur.get(&Place::Folders).cloned().unwrap_or_default() } else { String::new() };
        let busy = self.seen.view.counts.running > 0 || self.seen.view.looking.1 > 0;
        let rest = Duration::from_millis(match (shown, busy) {
            (true, true) => 400,
            (true, false) => 1000,
            _ => 5000,
        });
        let old = self.read.2.is_none_or(|t| t.elapsed() >= rest);
        if old || self.read.1 != self.writes || (shown && self.read.0 != self.want) {
            let (tx, rx) = channel();
            let (want, wake) = (self.want.clone(), ctx.clone());
            self.reading = Some((rx, want.clone(), self.writes));
            std::thread::spawn(move || {
                let _ = tx.send(read(&office, &engine, &want));
                wake.request_repaint();
            });
        }
        ctx.request_repaint_after(rest);
    }

    #[cfg(test)]
    pub fn show_sums(&mut self, s: Sums) {
        self.want.sums = s;
    }

    #[cfg(test)]
    pub fn fresh(&self) -> bool {
        self.got_any && self.reading.is_none() && self.read.1 == self.writes && self.read.0 == self.want
    }

    pub fn keep_flows(&mut self, all: Vec<Flow>) -> bool {
        let ok = self.change(|o| o.set_flows(&all)).is_some();
        if ok {
            self.seen.flows = all;
        }
        ok
    }

    fn keep_folders(&mut self, all: Vec<Folder>) -> bool {
        let ok = self.change(|o| o.set_folders(&all)).is_some();
        if ok {
            self.seen.folders = all;
        }
        ok
    }

    pub fn switch_flow(&mut self, id: &str) {
        let mut all = self.seen.flows.clone();
        let Some(f) = all.iter_mut().find(|f| f.id == id) else { return };
        if !f.on && let Some((key, _)) = f.own_options() && !self.seen.agreed.contains(&key) {
            self.cur.insert(Place::Flows, id.into());
            return self.said.push(("This flow has encoder options of its own. Read them at the right and agree first".into(), false));
        }
        f.on = !f.on;
        let on = f.on;
        if self.keep_flows(all) && let Some(d) = self.flows.get_mut(id) {
            d.on = on;
        }
    }

    fn switch_folder(&mut self, id: &str) {
        let mut all = self.seen.folders.clone();
        let Some(f) = all.iter_mut().find(|f| f.id == id) else { return };
        f.on = !f.on;
        let on = f.on;
        if self.keep_folders(all) && let Some(d) = self.folders.get_mut(id) {
            d.on = on;
        }
    }

    pub fn chosen(&self) -> Option<&str> {
        self.cur.get(&self.place).map(String::as_str)
    }

    pub fn choose(&mut self, id: impl Into<String>) {
        self.cur.insert(self.place, id.into());
        self.follow = true;
    }

    /// The keys of this page. They are taken before the list of files, which isn't in sight, could have them.
    fn keys(&mut self, ctx: &egui::Context) {
        let hit = |k: Key| ctx.input_mut(|i| i.consume_key(M::NONE, k));
        let free = ctx.memory(|m| m.focused()).is_none();
        let off = hit(Key::Delete) | hit(Key::Backspace);
        let space = free && hit(Key::Space);
        let by = i64::from(hit(Key::ArrowDown)) - i64::from(hit(Key::ArrowUp)) + 20 * (i64::from(hit(Key::PageDown)) - i64::from(hit(Key::PageUp)));
        let now = self.chosen().and_then(|c| self.ids.iter().position(|i| i == c));
        if by != 0 && !self.ids.is_empty() {
            let to = now.map_or(0, |n| (n as i64 + by).clamp(0, self.ids.len() as i64 - 1) as usize);
            self.choose(self.ids[to].clone());
        }
        let Some(id) = now.map(|n| self.ids[n].clone()) else { return };
        match self.place {
            Place::Queue if off => self.take_off(&id),
            Place::Flows if space => self.switch_flow(&id),
            Place::Folders if space => self.switch_folder(&id),
            _ => {}
        }
    }

    fn take_off(&mut self, id: &str) {
        let Ok(n) = id.parse::<i64>() else { return };
        // The next line is chosen, so that several can go one after the other.
        let at = self.ids.iter().position(|i| i == id);
        if let Some(next) = at.and_then(|a| self.ids.get(a + 1).or_else(|| self.ids.get(a.checked_sub(1)?))).cloned() {
            self.choose(next);
        }
        self.change(|o| o.remove(n));
    }

    // ------------------------------------------------------------ what is drawn

    pub fn show(&mut self, ui: &mut Ui, presets: &[Preset]) {
        let k = colors(ui);
        self.open();
        let small = ui.available_width() < 800.0;
        Panel::top("auto-top").frame(Frame::new().fill(k.tile).inner_margin(Margin::symmetric(8, 4))).resizable(false).show(ui, |ui| self.top(ui, small)).mark("auto-top");
        if let Some(e) = &self.broken {
            CentralPanel::no_frame().frame(Frame::new().fill(k.bg).inner_margin(12)).show(ui, |ui| {
                callout(ui, k.bad, |ui| {
                    ui.label(RichText::new("Automatic conversion can't be used at the moment").font(bold(13.0)));
                    note(ui, e);
                });
            });
            return;
        }
        self.want.only = self.want.only.filter(|_| self.place == Place::Queue);
        Panel::top("auto-tools").frame(Frame::new().fill(k.tile).inner_margin(Margin::symmetric(8, 3))).resizable(false).show(ui, |ui| ui.horizontal(|ui| self.tools(ui))).mark("auto-tools");
        if self.has_side() {
            let w = if small { 292.0 } else { 372.0 };
            Panel::right(egui::Id::unique(("auto-side", self.place)))
                .frame(Frame::new().fill(k.tile).inner_margin(Margin::symmetric(10, 4)))
                .resizable(true)
                .default_size(w)
                .size_range(260.0..=560.0)
                .show(ui, |ui| {
                    ScrollArea::vertical().id_salt(("auto-side", self.place)).auto_shrink([false, false]).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 5.0;
                        self.side(ui, presets);
                        ui.add_space(8.0);
                    });
                });
        }
        CentralPanel::no_frame().frame(Frame::new().fill(k.bg)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            match self.place {
                Place::Queue => self.queue(ui),
                Place::Flows => self.flow_list(ui),
                Place::Folders => self.folder_list(ui),
                Place::Health => self.health(ui),
                Place::Figures => self.sums(ui),
                Place::Nodes => self.nodes(ui),
            }
        });
    }

    fn top(&mut self, ui: &mut Ui, small: bool) {
        ui.horizontal_wrapped(|ui| {
            let mut p = self.place;
            if segmented(ui, &mut p, &PLACES) {
                self.place = p;
                self.want.from = 0;
                (self.names, self.forget) = (Vec::new(), false);
            }
            let modes = [
                (Running::Yes, "Run", "What waits is converted, one after the other"),
                (Running::AfterThis, if small { "Pause after" } else { "Pause after this file" }, "What runs goes on to its end. Nothing new begins"),
                (Running::No, "Stop now", "What runs is stopped as well, and begins anew later"),
            ];
            let mut m = self.seen.view.mode;
            ui.add_space(6.0);
            if segmented(ui, &mut m, &modes) && self.change(|o| o.set_running(m)).is_some() {
                self.seen.view.mode = m;
            }
        });
    }

    /// Whether something is on at all, what runs, or why nothing does.
    fn state(&self) -> (Icon, String, bool) {
        let (s, v) = (&self.seen, &self.seen.view);
        if let Some(p) = &v.problem {
            return (Icon::Warn, p.clone(), true);
        }
        if v.looking.1 > 0 {
            return (Icon::Dot, format!("Looking at files: {} of {}", thousands(v.looking.0), thousands(v.looking.1)), false);
        }
        if v.counts.running > 0 {
            let more = if v.mode == Running::Yes { "" } else { ", then it pauses" };
            return (Icon::Play, format!("{} at once, {} wait{more}", v.counts.running, thousands(v.counts.waiting as usize)), false);
        }
        if let Some(i) = &v.idle {
            return (Icon::Pause, i.clone(), v.mode == Running::Yes);
        }
        match () {
            () if !s.flows.iter().any(|f| f.on) => (Icon::Ring, "Off: no flow is on".into(), false),
            () if v.mode != Running::Yes => (Icon::Pause, "Paused by you".into(), false),
            () if s.folders.iter().any(|f| f.on) => (Icon::Check, "Waiting for new files".into(), false),
            () => (Icon::Ring, "On, but no folder is watched".into(), false),
        }
    }

    fn tools(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        ui.spacing_mut().item_spacing.x = 6.0;
        let on = self.seen.flows.iter().any(|f| f.on);
        match self.place {
            Place::Queue => {
                let c = self.seen.view.counts;
                let words = |t: &str, n: u64| format!("{t} {}", thousands(n as usize));
                let (all, run, wait, bad) = (words("All", c.waiting + c.running + c.failed), words("Running", c.running), words("Waiting", c.waiting), words("Failed", c.failed));
                if segmented(ui, &mut self.want.only, &[(None, &all, ""), (Some(State::Running), &run, ""), (Some(State::Waiting), &wait, ""), (Some(State::Failed), &bad, "")]) {
                    self.want.from = 0;
                }
                if icon_text(ui, Icon::File, "Add files…").on_hover_text("They are looked at by the flows that are on").clicked() {
                    if !on {
                        self.said.push(("Turn on a flow first: it says what to do with the files".into(), false));
                    } else if let Some(f) = rfd::FileDialog::new().pick_files() {
                        self.engine(|e| {
                            e.start();
                            e.add(f);
                        });
                    }
                }
                if c.failed > 0 && button(ui, true, "Try all failed again").clicked() {
                    self.change(|o| o.retry(None));
                }
            }
            Place::Flows => self.flow_tools(ui),
            Place::Folders => {
                if icon_text(ui, Icon::Folder, "Watch a folder…").clicked() && let Some(d) = rfd::FileDialog::new().pick_folder() {
                    self.watch(&d);
                }
                if button(ui, on && !self.seen.folders.is_empty(), "Look through all now").clicked() {
                    self.engine(|e| {
                        e.start();
                        e.look_now(None);
                    });
                }
            }
            Place::Health => {
                let checks = self.seen.flows.iter().any(|f| f.on && f.act.iter().any(|a| matches!(a, Do::CheckHealth { .. })));
                if checks {
                    icon(ui.painter(), Rect::from_center_size(ui.cursor().left_center() + vec2(6.0, 0.0), vec2(11.0, 11.0)), Icon::Check, k.good);
                    ui.add_space(16.0);
                    ui.label("Files in watched folders are checked");
                } else if button(ui, true, "Check the watched folders").on_hover_text("Turns on the flow “Look for damage”. It plays every file through without showing it, and changes nothing").clicked() {
                    self.turn_on_checks();
                }
            }
            Place::Figures => {
                if segmented(ui, &mut self.want.sums, &[(Sums::Done, "What was done", ""), (Sums::By, "By flow and folder", ""), (Sums::Held, "Held originals", "Originals that made room and can still be put back")]) {
                    self.forget = false;
                }
                if self.want.sums == Sums::Done {
                    let w = (ui.available_width() - 270.0).clamp(80.0, 240.0);
                    let r = ui.add(wmr_ui::widgets::edit(&mut self.want.words).hint_text("Find").desired_width(w));
                    named(&r, "Find in what was done");
                    self.write_down(ui);
                }
            }
            Place::Nodes => {}
        }
        let (i, s, bad) = self.state();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.available_width() > 60.0 {
                ui.with_layout(Layout::left_to_right(Align::Center).with_main_align(Align::Max), |ui| {
                    let c = if bad { k.warn } else { k.dim };
                    let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                    icon(ui.painter(), r, i, c);
                    wmr_ui::widgets::cut(ui, RichText::new(&s).size(12.0).color(c)).on_hover_text(&s);
                });
            }
        });
    }

    fn write_down(&mut self, ui: &mut Ui) {
        let r = ui.menu_button("Save or clear", |ui| {
            for (csv, t) in [(true, "Save as a table (CSV)…"), (false, "Save as JSON…")] {
                if ui.button(t).clicked() {
                    ui.close();
                    let ext = if csv { "csv" } else { "json" };
                    if let Some(p) = rfd::FileDialog::new().set_file_name(format!("conversions.{ext}")).save_file()
                        && self.change(|o| std::fs::write(&p, if csv { o.history_csv()? } else { o.history_json()? }).map_err(|e| format!("It couldn't be saved: {e}"))).is_some()
                    {
                        self.said.push((format!("Saved as {}", name_of(&p)), true));
                    }
                }
            }
            ui.separator();
            if ui.button("Clear the list…").clicked() {
                ui.close();
                self.forget = true;
            }
        });
        named(&r.response, "Save or clear the list");
    }

    fn turn_on_checks(&mut self) {
        let mut all = self.seen.flows.clone();
        let is = |f: &Flow| f.act.len() == 1 && matches!(f.act[0], Do::CheckHealth { .. });
        match all.iter_mut().find(|f| is(f)) {
            Some(f) => f.on = true,
            None => all.extend(flow::ready().into_iter().filter(is).map(|f| Flow { id: flow::new_id(), on: true, ..f })),
        }
        if self.keep_flows(all) && self.seen.folders.is_empty() {
            self.place = Place::Folders;
            self.said.push(("Now choose a folder to look through".into(), true));
        }
    }

    pub fn watch(&mut self, d: &Path) {
        if self.seen.folders.iter().any(|f| f.path == d) {
            return self.said.push(("This folder is watched already".into(), false));
        }
        let mut all = self.seen.folders.clone();
        let f = Folder::new(d);
        let id = f.id.clone();
        all.push(f);
        if self.keep_folders(all) {
            self.choose(id);
        }
    }

    fn has_side(&self) -> bool {
        match self.place {
            Place::Queue => self.job().is_some(),
            Place::Flows => self.chosen().is_some_and(|c| self.seen.flows.iter().any(|f| f.id == c)),
            Place::Folders => self.chosen().is_some_and(|c| self.seen.folders.iter().any(|f| f.id == c)),
            Place::Health => self.chosen().is_some_and(|c| self.seen.damaged.iter().any(|d| d.0.to_string_lossy() == c)),
            Place::Figures => match self.want.sums {
                Sums::Done => self.chosen().is_some_and(|c| self.seen.lines.iter().any(|l| l.id.to_string() == c)),
                Sums::Held => self.chosen().is_some_and(|c| self.seen.held.iter().any(|h| h.id.to_string() == c)),
                Sums::By => false,
            },
            Place::Nodes => false,
        }
    }

    fn side(&mut self, ui: &mut Ui, presets: &[Preset]) {
        match self.place {
            Place::Queue => self.job_side(ui),
            Place::Flows => self.flow_side(ui, presets),
            Place::Folders => self.folder_side(ui),
            Place::Health => self.damage_side(ui),
            Place::Figures if self.want.sums == Sums::Held => self.held_side(ui),
            Place::Figures => self.line_side(ui),
            Place::Nodes => {}
        }
    }

    /// A list that can be very long: only lines in sight are drawn. `row` gives a line's name, its words, its tick, and how
    /// far it is. Gives the tick that was pressed.
    #[expect(clippy::too_many_arguments)]
    pub fn list(&mut self, ui: &mut Ui, w: &[f32], names: &[&str], all: usize, base: usize, ids: Vec<String>, row: impl Fn(&Self, usize, &Colors) -> Drawn) -> Option<String> {
        let ticks = !ids.is_empty() && row(self, 0, &colors(ui)).2.is_some();
        head(ui, w, names, if ticks { 22.0 } else { 0.0 });
        (self.ids, self.base) = (ids, base);
        let place = self.place;
        let mut area = ScrollArea::vertical().id_salt(("auto", place, self.want.sums as u8)).auto_shrink([false, false]);
        let now = self.chosen().and_then(|c| self.ids.iter().position(|i| i == c));
        if std::mem::take(&mut self.follow) && let Some(n) = now {
            area = area.vertical_scroll_offset(((base + n) as f32 * ROW - ui.available_height() / 2.0).max(0.0));
        }
        let mut ticked = None;
        let seen = area.show_rows(ui, ROW, all, |ui, range| {
            for i in range.clone() {
                let Some(n) = i.checked_sub(base).filter(|n| *n < self.ids.len()) else {
                    // Not read yet.
                    ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
                    continue;
                };
                let (name, cells, tick, done) = row(self, n, &colors(ui));
                let (r, t) = ui.push_id(&self.ids[n], |ui| line(ui, w, now == Some(n), tick, &name, &cells, done)).inner;
                if t {
                    ticked = Some(self.ids[n].clone());
                } else if r.clicked() {
                    self.cur.insert(place, self.ids[n].clone());
                }
            }
            range
        });
        if place == Place::Queue && !seen.inner.is_empty() {
            let (a, b) = (seen.inner.start, seen.inner.end);
            if a < base || (b > base + self.ids.len() && b <= all) || (self.ids.is_empty() && all > 0) {
                self.want.from = (a as u32).saturating_sub(LOT / 3);
            }
        }
        ticked
    }

    // ------------------------------------------------------------ queue

    pub fn job(&self) -> Option<&Job> {
        let c = self.chosen()?;
        self.seen.queue.iter().find(|j| j.id.to_string() == c)
    }

    fn queue(&mut self, ui: &mut Ui) {
        let c = self.seen.view.counts;
        let all = match self.want.only {
            None => c.waiting + c.running + c.failed,
            Some(State::Waiting) => c.waiting,
            Some(State::Failed) => c.failed,
            Some(_) => c.running,
        } as usize;
        if all == 0 {
            return if self.want.only.is_some() { blank(ui, "Nothing here at the moment") } else { self.begin(ui) };
        }
        let wide = ui.available_width() > 560.0;
        let w = [if wide { 176.0 } else { 118.0 }, -1.4, if wide { -0.8 } else { 0.0 }, 76.0, if wide { 104.0 } else { 0.0 }, 64.0];
        let ids = self.seen.queue.iter().map(|j| j.id.to_string()).collect();
        self.list(ui, &w, &["State", "File", "Flow", "Size", "Expected", "Priority"], all, self.seen.from as usize, ids, |a, n, k| {
            let j = &a.seen.queue[n];
            let name = name_of(&j.path);
            let (state, done) = match j.state {
                State::Running | State::Placing => (Cell(format!("{} {}%", j.stage.label(), (j.done * 100.0) as u32), k.accent_text, Some(Icon::Play)), Some(j.done)),
                State::Failed => (Cell("Failed".into(), k.bad, Some(Icon::Cross)), None),
                State::Waiting if !j.error.is_empty() => (Cell(j.error.clone(), k.warn, Some(Icon::Warn)), None),
                State::Waiting => (Cell("Waiting".into(), k.dim, Some(Icon::Ring)), None),
            };
            let will = change(j.size, j.expected).unwrap_or_else(|| "–".into());
            let c = if will.ends_with("larger") { k.warn } else { k.dim };
            (format!("{name}, {}", state.0), vec![state, cell(name, k.text), cell(&j.flow_name, k.dim), cell(size(j.size), k.dim), cell(will, c), cell(rank(j.priority), k.dim)], None, done)
        });
    }

    /// What is missing before anything can be converted, step by step.
    fn begin(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let flows = self.seen.flows.iter().filter(|f| f.on).count();
        let folders = self.seen.folders.iter().filter(|f| f.on).count();
        if flows > 0 && folders > 0 {
            return blank(ui, "Nothing waits. New files are looked for in the watched folders");
        }
        Frame::new().inner_margin(12).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.label(RichText::new("Files that arrive are converted by themselves, once two things are set").font(bold(13.0)));
            let step = |ui: &mut Ui, done: bool, text: &str, what: &str| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    icon(ui.painter(), r, if done { Icon::Check } else { Icon::Ring }, if done { k.good } else { k.dim });
                    let b = button(ui, true, what).clicked();
                    ui.label(RichText::new(text).color(k.dim));
                    b
                })
                .inner
            };
            if step(ui, flows > 0, if flows > 0 { "A flow is on" } else { "Which files, what to do with them, and when to keep the result" }, "Choose a flow") {
                self.place = Place::Flows;
            }
            if step(ui, folders > 0, if folders > 0 { "A folder is watched" } else { "Where new files arrive" }, "Watch a folder") {
                self.place = Place::Folders;
            }
            note(ui, "The original stays unless you decide otherwise for a folder. Every result is checked before it is kept.");
        });
    }

    fn job_side(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let Some(j) = self.job().cloned() else { return };
        section(ui, &name_of(&j.path));
        note(ui, &j.path.parent().unwrap_or(&j.path).display().to_string());
        if matches!(j.state, State::Running | State::Placing) {
            let w = ui.available_width();
            progress(ui, j.done, &format!("{}: {}%", j.stage.label(), (j.done * 100.0) as u32), w);
        }
        if !j.error.is_empty() {
            callout(ui, if j.state == State::Failed { k.bad } else { k.warn }, |ui| {
                ui.label(RichText::new(if j.state == State::Failed { "It failed" } else { "It waits" }).font(bold(13.0)));
                note(ui, &j.error);
                if j.state == State::Waiting && j.after > wmr_flow::now() {
                    note(ui, &format!("Tried again after {}", day(j.after)));
                }
            });
        }
        fact(ui, "Flow", &j.flow_name);
        fact(ui, "Why", &j.why);
        fact(ui, "Size", size(j.size));
        if let Some(c) = change(j.size, j.expected) {
            fact(ui, "Expected", format!("{c}, about {}", size(j.expected)));
        }
        fact(ui, "Runs on", if j.hands == wmr_flow::recipe::Hands::VideoChip { "The video chip" } else { "The processor" });
        if j.tries > 0 {
            fact(ui, "Tried", format!("{} time{}", j.tries, if j.tries == 1 { "" } else { "s" }));
        }
        if j.state == State::Waiting {
            section(ui, "Its turn");
            let mut p = j.priority;
            if segmented(ui, &mut p, &[(10, "High", ""), (0, "Normal", ""), (-10, "Low", "")]) {
                self.change(|o| o.set_priority(j.id, p));
            }
            if button(ui, true, "Do this one next").clicked() {
                self.change(|o| {
                    let top = o.queue(Some(State::Waiting), 0, 1)?.first().map_or(0, |f| f.priority);
                    o.set_priority(j.id, top.saturating_add(1))
                });
            }
        }
        section(ui, "This file");
        ui.horizontal_wrapped(|ui| {
            if (j.state == State::Failed || !j.error.is_empty()) && button(ui, true, "Try again").clicked() {
                self.change(|o| o.retry(Some(j.id)));
            }
            let t = if j.state == State::Running { "Stop and take it off" } else { "Take off the queue" };
            if button(ui, j.state != State::Placing, t).on_hover_text("The file is left alone until it or the flows change").clicked() {
                self.take_off(&j.id.to_string());
            }
        });
    }

    // ------------------------------------------------------------ watched folders

    fn folder_list(&mut self, ui: &mut Ui) {
        if self.seen.folders.is_empty() {
            return blank(ui, "No folder is watched. New files in one are looked at by the flows that are on");
        }
        let wide = ui.available_width() > 560.0;
        let w = [-0.8, if wide { -1.0 } else { 0.0 }, 58.0, if wide { 172.0 } else { 0.0 }, 84.0, if wide { 150.0 } else { 118.0 }];
        let ids: Vec<String> = self.seen.folders.iter().map(|f| f.id.clone()).collect();
        let hit = self.list(ui, &w, &["Folder", "In", "Files", "Results go", "Looked", "State"], ids.len(), 0, ids, |a, n, k| {
            let f = &a.seen.folders[n];
            let s = a.seen.view.folders.get(&f.id).cloned().unwrap_or_default();
            let state = match &s.problem {
                _ if !f.on => Cell("Off".into(), k.dim, Some(Icon::Ring)),
                Some(p) => Cell(p.clone(), k.warn, Some(Icon::Warn)),
                None if s.last == 0 => Cell("Not looked through yet".into(), k.dim, Some(Icon::Ring)),
                None if s.settling > 0 => Cell(format!("{} still growing", files(s.settling)), k.info, Some(Icon::Dot)),
                None => Cell("Watching".into(), k.good, Some(Icon::Check)),
            };
            let p = f.path.display().to_string();
            (format!("{p}, {}", state.0), vec![cell(name_of(&f.path), k.text), cell(f.path.parent().map(|p| p.display().to_string()).unwrap_or_default(), k.dim), cell(thousands(s.files), k.dim), cell(goes(&f.output), k.dim), cell(ago(s.last), k.dim), state], Some(f.on), None)
        });
        if let Some(id) = hit {
            self.switch_folder(&id);
        }
    }

    fn folder_side(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let Some(kept) = self.chosen().and_then(|c| self.seen.folders.iter().find(|f| f.id == c)).cloned() else { return };
        let mut f = self.folders.get(&kept.id).cloned().unwrap_or_else(|| kept.clone());
        section(ui, &name_of(&f.path));
        note(ui, &f.path.display().to_string());
        let s = self.seen.view.folders.get(&f.id).cloned().unwrap_or_default();
        if let Some(p) = &s.problem {
            callout(ui, k.warn, |ui| drop(note(ui, p)));
        }
        section(ui, "Results go");
        output(ui, &mut f.output, "auto-into");
        section(ui, "Flows");
        let mut all = f.flows.is_empty();
        if segmented(ui, &mut all, &[(true, "All that are on", ""), (false, "Only some", "")]) {
            f.flows = if all { Vec::new() } else { self.seen.flows.iter().filter(|f| f.on).map(|f| f.id.clone()).collect() };
            if !all && f.flows.is_empty() {
                self.said.push(("Turn on a flow first: then it can be chosen here".into(), false));
            }
        }
        if !f.flows.is_empty() {
            for x in &self.seen.flows {
                let mut on = f.flows.contains(&x.id);
                // The last one stays: none at all would mean every flow.
                let last = on && f.flows.len() == 1;
                let name = if x.on { x.name.clone() } else { format!("{} (off)", x.name) };
                if ui.add_enabled(!last, egui::Checkbox::new(&mut on, name)).changed() {
                    if on { f.flows.push(x.id.clone()) } else { f.flows.retain(|i| *i != x.id) }
                }
            }
        }
        section(ui, "New files");
        ui.horizontal(|ui| {
            ui.label("Look through it every");
            let r = ui.add(egui::DragValue::new(&mut f.every).clamp_existing_to_range(false).range(1..=1440).suffix(" min"));
            named(&r, "Minutes between two looks");
        });
        ui.horizontal(|ui| {
            ui.label("Taken when unchanged for");
            let r = ui.add(egui::DragValue::new(&mut f.settle).clamp_existing_to_range(false).range(5..=3600).suffix(" s"));
            named(&r, "Seconds a file must stay the same");
        });
        if s.last > 0 {
            note(ui, if s.notices { "This folder tells of new files at once." } else { "This folder doesn't tell of new files, so they are found at the next look." });
        }
        wmr_ui::widgets::check(ui, &mut f.room_unknown, "Go on when nobody can say how much room is left").on_hover_text("Most servers don't say it. A full one makes the conversion fail, and the original stays");
        let changed = f != kept;
        let problem = f.problem().or_else(|| matches!(&f.output, Output::Into { folder } if folder.as_os_str().is_empty()).then(|| "Choose a folder for the results".into()));
        if let Some(p) = problem.as_ref().filter(|_| changed) {
            callout(ui, k.bad, |ui| drop(note(ui, p)));
        }
        let (keep, back) = keep_row(ui, changed, problem.is_none());
        section(ui, "This folder");
        let (mut look, mut gone) = (false, false);
        ui.horizontal_wrapped(|ui| {
            look = button(ui, kept.on, "Look through it now").clicked();
            gone = button(ui, true, "Stop watching").on_hover_text("Its files stay as they are. What waits from it leaves the queue").clicked();
        });
        if look {
            self.engine(|e| {
                e.start();
                e.look_now(Some(&kept.id));
            });
        }
        if self.want.folder == kept.id && !self.seen.decided.is_empty() {
            section(ui, "Files a flow wants");
            for (p, why, _) in self.seen.decided.iter().take(100) {
                wmr_ui::widgets::cut(ui, RichText::new(name_of(p)).size(12.0)).on_hover_text(why);
            }
        }
        if gone {
            self.folders.remove(&kept.id);
            self.keep_folders(self.seen.folders.iter().filter(|x| x.id != kept.id).cloned().collect());
        } else if keep {
            // Only what is changed here: it may have been turned on or off since.
            f.on = kept.on;
            let all = self.seen.folders.iter().map(|x| if x.id == f.id { f.clone() } else { x.clone() }).collect();
            if self.keep_folders(all) {
                self.folders.remove(&kept.id);
            }
        } else if changed && !back {
            self.folders.insert(kept.id, f);
        } else {
            self.folders.remove(&kept.id);
        }
    }

    // ------------------------------------------------------------ health

    fn health(&mut self, ui: &mut Ui) {
        if self.seen.damaged.is_empty() {
            return blank(ui, "No damage was found so far");
        }
        let ids: Vec<String> = self.seen.damaged.iter().map(|d| d.0.to_string_lossy().into_owned()).collect();
        self.list(ui, &[-1.0, -1.4, 70.0, 116.0], &["File", "What was found", "Look", "When"], ids.len(), 0, ids, |a, n, k| {
            let (p, at, h) = &a.seen.damaged[n];
            let what = h.faults.first().cloned().unwrap_or_default();
            (format!("{}: {what}", name_of(p)), vec![cell(name_of(p), k.text), Cell(what, k.bad, Some(Icon::Cross)), cell(if h.depth == Depth::Full { "Full" } else { "Quick" }, k.dim), cell(day(*at), k.dim)], None, None)
        });
    }

    fn damage_side(&mut self, ui: &mut Ui) {
        let Some((p, at, h)) = self.chosen().and_then(|c| self.seen.damaged.iter().find(|d| d.0.to_string_lossy() == c)).cloned() else { return };
        section(ui, &name_of(&p));
        note(ui, &p.parent().unwrap_or(&p).display().to_string());
        fact(ui, "Looked", day(at));
        fact(ui, "How", if h.depth == Depth::Full { "All of it was played through" } else { "Start, end, tracks and a few places" });
        section(ui, "What was found");
        for f in &h.faults {
            fact(ui, "•", f);
        }
        note(ui, "A check never changes a file. When you have a whole copy, put it in this one's place: it is looked at again by itself.");
    }

    // ------------------------------------------------------------ figures

    fn sums(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let f = self.seen.figures.clone();
        Frame::new().fill(k.tile).inner_margin(Margin::symmetric(8, 5)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let part = f.all.before.max(1) as f64;
                let pc = if f.all.saved() > 0 { format!("saved, {:.0}%", f.all.saved() as f64 / part * 100.0) } else { "saved".into() };
                let mut all = vec![(saved(f.all.saved()), pc), (thousands(f.all.converted as usize), "converted".into())];
                all.extend([(f.all.copies, "used by copies"), (f.held, "in held originals")].into_iter().filter(|x| x.0 > 0).map(|(n, t)| (size(n), t.into())));
                all.extend([(f.all.not_kept, "not kept"), (f.all.failed, "failed"), (f.all.checked, "checked"), (f.all.damaged, "damaged")].into_iter().filter(|x| x.0 > 0).map(|(n, t)| (thousands(n as usize), t.into())));
                for (n, t) in all {
                    ui.label(RichText::new(n).font(bold(14.0)));
                    ui.label(RichText::new(t).size(12.0).color(k.dim));
                    ui.add_space(10.0);
                }
            });
            if self.forget {
                callout(ui, k.warn, |ui| {
                    ui.label("Clear the list of what was done? These figures begin at nothing again, and it can't be undone. No file is touched.");
                    ui.horizontal(|ui| {
                        if button(ui, true, "Clear the list").clicked() {
                            self.change(Office::clear_history);
                            self.forget = false;
                        }
                        if button(ui, true, "Keep it").clicked() {
                            self.forget = false;
                        }
                    });
                });
            }
        });
        match self.want.sums {
            Sums::Done => self.done(ui),
            Sums::By => self.by(ui, &f),
            Sums::Held => self.held(ui),
        }
    }

    fn done(&mut self, ui: &mut Ui) {
        if self.seen.lines.is_empty() {
            return blank(ui, if self.want.words.is_empty() { "Nothing was done yet" } else { "Nothing with those words" });
        }
        let wide = ui.available_width() > 560.0;
        let ids: Vec<String> = self.seen.lines.iter().map(|l| l.id.to_string()).collect();
        let w = [116.0, -1.2, 98.0, -1.3, if wide { 80.0 } else { 0.0 }, if wide { 80.0 } else { 0.0 }];
        self.list(ui, &w, &["When", "File", "What", "What came of it", "Before", "After"], ids.len(), 0, ids, |a, n, k| {
            let l = &a.seen.lines[n];
            let name = name_of(&l.path);
            let (what, c, i) = said_of(&l.what, k);
            let b = |n: u64| if n == 0 { "–".into() } else { size(n) };
            (format!("{name}: {what}"), vec![cell(day(l.at), k.dim), cell(&name, k.text), Cell(what.into(), c, Some(i)), cell(&l.said, k.dim), cell(b(l.before), k.dim), cell(b(l.after), k.dim)], None, None)
        });
    }

    fn line_side(&mut self, ui: &mut Ui) {
        let Some(l) = self.chosen().and_then(|c| self.seen.lines.iter().find(|l| l.id.to_string() == c)).cloned() else { return };
        section(ui, &name_of(&l.path));
        note(ui, &l.path.parent().unwrap_or(&l.path).display().to_string());
        fact(ui, "When", day(l.at));
        fact(ui, "Result", &l.said);
        if !l.flow.is_empty() {
            fact(ui, "Flow", &l.flow);
        }
        fact(ui, "Why", &l.why);
        if l.before > 0 && l.after > 0 {
            let c = change(l.before, l.after).unwrap_or_default();
            fact(ui, "Size", format!("{} to {}: {c}", size(l.before), size(l.after)));
        }
        if l.what == "converted" {
            fact(ui, "Original", if l.replaced { "Made room" } else { "Stayed" });
        }
        if !l.result.is_empty() {
            fact(ui, "New file", &l.result);
        }
        if l.seconds > 0.0 {
            fact(ui, "Took", crate::bars::took(Duration::from_secs_f64(l.seconds.min(1e9))));
        }
    }

    fn by(&mut self, ui: &mut Ui, f: &Figures) {
        self.ids.clear();
        let w = [-1.0, 72.0, 80.0, 80.0, 116.0, 66.0, 56.0];
        ScrollArea::vertical().id_salt("auto-by").auto_shrink([false, false]).show(ui, |ui| {
            for (name, all) in [("Flow", &f.by_flow), ("Folder", &f.by_folder)] {
                head(ui, &w, &[name, "Converted", "Before", "After", "Saved", "Not kept", "Failed"], 0.0);
                for (i, s) in all.iter().enumerate() {
                    let k = colors(ui);
                    let Sum { name, converted, before, after, not_kept, failed, .. } = s;
                    let name = if name.is_empty() { "Added by hand" } else { name };
                    let n = |n: u64| cell(thousands(n as usize), k.dim);
                    let v = s.saved();
                    let part = change(*before, *after).filter(|_| v > 0).map_or(String::new(), |c| format!(", {}", c.trim_end_matches(" smaller")));
                    let c = if v < 0 { k.warn } else { k.text };
                    let cells = [cell(name, k.text), n(*converted), cell(size(*before), k.dim), cell(size(*after), k.dim), cell(saved(v) + &part, c), n(*not_kept), n(*failed)];
                    ui.push_id(("by", name, i), |ui| line(ui, &w, false, None, &format!("{name}: {} saved", saved(v)), &cells, None));
                }
                if all.is_empty() {
                    blank(ui, "Nothing yet");
                }
                ui.add_space(10.0);
            }
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                note(ui, "Before, after and saved count originals that made room. Where the original stays, a copy takes room instead.");
            });
        });
    }

    fn held(&mut self, ui: &mut Ui) {
        if self.seen.held.is_empty() {
            return blank(ui, "No original is held. They are when results go in their place");
        }
        let ids: Vec<String> = self.seen.held.iter().map(|h| h.id.to_string()).collect();
        self.list(ui, &[-1.2, 80.0, 116.0, 116.0, -1.0], &["Original", "Size", "Since", "Held until", "State"], ids.len(), 0, ids, |a, n, k| {
            let h = &a.seen.held[n];
            let name = name_of(&h.path);
            let state = if h.said.is_empty() { Cell("Can be put back".into(), k.good, Some(Icon::Check)) } else { Cell(h.said.clone(), k.warn, Some(Icon::Warn)) };
            (format!("{name}, held until {}", day(h.until)), vec![cell(&name, k.text), cell(size(h.size), k.dim), cell(day(h.at), k.dim), cell(day(h.until), k.dim), state], None, None)
        });
    }

    fn held_side(&mut self, ui: &mut Ui) {
        let Some(h) = self.chosen().and_then(|c| self.seen.held.iter().find(|h| h.id.to_string() == c)).cloned() else { return };
        section(ui, &name_of(&h.path));
        fact(ui, "Was in", h.path.parent().unwrap_or(&h.path).display().to_string());
        fact(ui, "Is in", h.held.parent().unwrap_or(&h.held).display().to_string());
        fact(ui, "Instead", name_of(&h.result));
        fact(ui, "Until", day(h.until));
        note(ui, "Then it is deleted for good, but only if the converted file is there and whole.");
        if primary(ui, "Put the original back", h.state == "held").clicked() && let Some((o, _)) = self.desk.clone() {
            // It may have to be copied from one server to another.
            let tx = self.late.0.clone();
            let (id, name, ctx) = (h.id, name_of(&h.path), ui.ctx().clone());
            std::thread::spawn(move || {
                let _ = tx.send(o.put_back(id).map_or_else(|e| (e, false), |()| (format!("{name} is back in its place"), true)));
                ctx.request_repaint();
            });
        }
        note(ui, "The converted file is held in turn, so nothing is lost by it. The original isn't converted again.");
    }

    // ------------------------------------------------------------ nodes

    fn nodes(&mut self, ui: &mut Ui) {
        self.ids.clear();
        let k = colors(ui);
        let kept = self.seen.rules.clone();
        let mut r = self.rules.clone().unwrap_or_else(|| kept.clone());
        let c = self.seen.view.counts;
        ScrollArea::vertical().id_salt("auto-nodes").auto_shrink([false, false]).show(ui, |ui| {
            head(ui, &[-1.0, 110.0, 110.0, -1.0], &["Node", "Processor", "Video chip", "Now"], 0.0);
            let now = if c.running > 0 { Cell(format!("{} at work", files(c.running as usize)), k.accent_text, Some(Icon::Play)) } else { Cell("Nothing runs".into(), k.dim, Some(Icon::Ring)) };
            line(ui, &[-1.0, 110.0, 110.0, -1.0], true, None, "This computer", &[cell("This computer", k.text), cell(format!("{} at once", kept.limits.processor), k.dim), cell(format!("{} at once", kept.limits.video_chip), k.dim), now], None);
            Frame::new().inner_margin(Margin::symmetric(10, 2)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                let two = ui.available_width() > 640.0;
                let mut parts = |ui: &mut Ui, n: usize| match n {
                    0 => pace(ui, &mut r),
                    _ => care(ui, &mut r),
                };
                if two {
                    ui.columns(2, |c| c.iter_mut().enumerate().for_each(|(n, ui)| parts(ui, n)));
                } else {
                    (0..2).for_each(|n| parts(ui, n));
                }
                let changed = r != kept;
                let problem = r.problem();
                if let Some(p) = problem.as_ref().filter(|_| changed) {
                    callout(ui, k.bad, |ui| drop(note(ui, p)));
                }
                let (keep, back) = keep_row(ui, changed, problem.is_none());
                ui.add_space(4.0);
                callout(ui, k.info, |ui| {
                    ui.label(RichText::new("Other computers: later").font(bold(13.0)));
                    note(ui, "They will be able to take conversions from this queue. That isn't made yet, so none can be added, and nothing listens on the network.");
                });
                self.rules = if keep && self.change(|o| o.set_rules(&r)).is_some() {
                    self.seen.rules = r;
                    None
                } else {
                    (changed && !back).then_some(r)
                };
            });
        });
    }
}

/// Keeps what was changed, or goes back to what was there.
pub fn keep_row(ui: &mut Ui, changed: bool, fine: bool) -> (bool, bool) {
    if !changed {
        return (false, false);
    }
    ui.add_space(2.0);
    ui.horizontal(|ui| (primary(ui, "Save changes", fine).clicked(), button(ui, true, "Undo changes").clicked())).inner
}

fn said_of(what: &str, k: &Colors) -> (&'static str, Color32, Icon) {
    match what {
        "converted" => ("Converted", k.good, Icon::Check),
        "not-kept" => ("Not kept", k.warn, Icon::Back),
        "failed" => ("Failed", k.bad, Icon::Cross),
        "damaged" => ("Damaged", k.bad, Icon::Warn),
        "checked" => ("Whole", k.good, Icon::Check),
        "put-back" => ("Put back", k.info, Icon::Back),
        _ => ("Done", k.good, Icon::Check),
    }
}

fn at_once(ui: &mut Ui, l: &mut wmr_flow::hours::Limits) {
    let r = ui.add(egui::DragValue::new(&mut l.processor).clamp_existing_to_range(false).range(0..=16));
    named(&r, "At once on the processor");
    ui.label("processor");
    let r = ui.add(egui::DragValue::new(&mut l.video_chip).clamp_existing_to_range(false).range(0..=8));
    named(&r, "At once on the video chip");
    ui.label("video chip");
}

/// How much at once, and when.
fn pace(ui: &mut Ui, r: &mut Rules) {
    section(ui, "How many at once");
    ui.horizontal(|ui| at_once(ui, &mut r.limits));
    section(ui, "At other times");
    let mut gone = None;
    for (i, s) in r.hours.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (t, name) in [(&mut s.from, "From"), (&mut s.to, "to")] {
                    ui.label(name);
                    let x = ui.add(wmr_ui::widgets::edit(t).desired_width(42.0));
                    named(&x, if name == "to" { "Until what time" } else { "From what time" });
                }
                let days: [(&str, &[u8]); 3] = [("Every day", &[]), ("Monday to Friday", &[1, 2, 3, 4, 5]), ("Weekends", &[6, 7])];
                let now = days.iter().find(|d| d.1 == s.days).map_or("Some days", |d| d.0);
                let x = egui::ComboBox::from_id_salt("days").width(118.0).selected_text(now).show_ui(ui, |ui| {
                    for (t, d) in days {
                        if ui.selectable_label(s.days == d, t).clicked() {
                            s.days = d.to_vec();
                        }
                    }
                });
                named(&x.response, "On which days");
                at_once(ui, &mut s.limits);
                if wmr_ui::widgets::icon_button(ui, Icon::Cross, "Remove this time").clicked() {
                    gone = Some(i);
                }
            });
        });
    }
    if let Some(i) = gone {
        r.hours.remove(i);
    }
    if ui.horizontal(|ui| button(ui, r.hours.len() < 20, "Add a time").clicked()).inner {
        r.hours.push(wmr_flow::hours::Slot { from: "08:00".into(), to: "22:00".into(), limits: wmr_flow::hours::Limits { processor: 0, video_chip: 0 }, ..Default::default() });
    }
    note(ui, "0 and 0: nothing begins at that time. The first line that holds is used.");
}

/// Care for disks and files.
fn care(ui: &mut Ui, r: &mut Rules) {
    section(ui, "Care");
    ui.horizontal(|ui| {
        ui.label("Always leave free");
        let x = ui.add(egui::DragValue::new(&mut r.keep_free).clamp_existing_to_range(false).range(0.0..=100_000.0).suffix(" GB"));
        named(&x, "GB that stay free");
    });
    ui.horizontal(|ui| {
        ui.label("Try a file");
        let unit = if r.tries == 1 { " time" } else { " times" };
        let x = ui.add(egui::DragValue::new(&mut r.tries).clamp_existing_to_range(false).range(1..=20).suffix(unit));
        named(&x, "How often a file is tried");
    });
    ui.horizontal(|ui| {
        ui.label("Look at originals first");
        segmented(ui, &mut r.check_first, &[(Depth::None, "No", ""), (Depth::Quick, "Quickly", "Start, end, tracks and a few places"), (Depth::Full, "All of it", "Plays it through first, which takes a while")]);
    });
    section(ui, "Files added by hand: results go");
    output(ui, &mut r.by_hand, "auto-hand");
}

impl App {
    /// The page, and what it has to say.
    pub fn auto_page(&mut self, ui: &mut Ui) {
        // It is put back below: nothing in between can fail.
        let mut a = std::mem::take(&mut self.auto);
        a.show(ui, &self.presets);
        self.auto = a;
    }

    /// Before the keys of the other pages.
    pub fn auto_keys(&mut self, ctx: &egui::Context) {
        if self.tab == Tab::Auto && !self.modal_open() && !egui::Popup::is_any_open(ctx) && !ctx.text_edit_focused() {
            self.auto.keys(ctx);
        }
    }

    pub fn auto_tick(&mut self, ctx: &egui::Context) {
        self.auto.early();
        self.auto.tick(ctx, self.tab == Tab::Auto);
        for (s, good) in std::mem::take(&mut self.auto.said) {
            self.toast(s, good);
        }
    }
}
