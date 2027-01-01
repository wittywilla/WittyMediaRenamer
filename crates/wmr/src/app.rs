//! The window: what it holds, and what it does with what the workers tell it.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Layout, RichText, Ui, vec2};
use wmr_core::chapters::Set;
use wmr_core::convert::{self, Preset};
use wmr_core::job::{self, Item, Numbering, Order2};
use wmr_core::log;
use wmr_core::lookup::{Found, Order};
use wmr_core::model::Kind;
use wmr_core::record::Row as Past;
use wmr_core::rename::{Action, Batch};
use wmr_core::settings::{Layout as Shape, Remember, Settings};
use wmr_core::subs::Sub;
use wmr_core::vet::{self, Doubt};
use wmr_pages::{Ask, Page, Prefs, Setup};
use wmr_panes::{Network, Preview, preview};
use wmr_ui::theme::{Icon, bold, colors};
use wmr_ui::widgets::{icon_button, note, primary};

use crate::work::{Id, Lane, Msg, Work};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Rename,
    Subtitles,
    Chapters,
    Convert,
    History,
    /// Converts by itself what arrives in watched folders.
    Auto,
    /// Tidies up what is on the disk already.
    Tools,
    Prefs,
}

/// Where a file stands.
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Stand {
    Failed,
    Doubt,
    Blocked,
    Choose,
    Looking,
    Read,
    Ready,
    Right,
    /// A person said to leave it as it is.
    Left,
    Done,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Filter {
    #[default]
    All,
    Go,
    Guess,
    Look,
    /// Two files would get one name.
    Clash,
    Right,
    /// All that isn't renamed yet.
    Rest,
    Done,
}

/// In place of a run's name: undo brings back what was taken off the list.
pub const LIST: &str = "list";

impl Filter {
    fn takes(self, r: &Row, s: Stand) -> bool {
        let clash = s == Stand::Blocked && r.clash.is_some();
        match self {
            Filter::All => true,
            Filter::Go => s == Stand::Ready,
            Filter::Guess => s == Stand::Read,
            Filter::Look => !clash && matches!(s, Stand::Failed | Stand::Doubt | Stand::Blocked | Stand::Choose),
            Filter::Clash => clash,
            Filter::Right => s == Stand::Right,
            Filter::Rest => s != Stand::Done,
            Filter::Done => s == Stand::Done,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Sort {
    #[default]
    Added,
    Name,
    New,
    Title,
    Year,
    Number,
    Episode,
    Cut,
    Stand,
    Kind,
    Size,
}

#[derive(Default)]
pub struct Row {
    pub id: Id,
    pub item: Arc<Item>,
    pub name: String,
    pub to: Option<Result<PathBuf, String>>,
    /// The new path, from where it parts from the old one.
    pub shown: String,
    pub clash: Option<String>,
    pub odd: Vec<char>,
    /// Why it has no title yet.
    pub why: Option<String>,
    pub looking: bool,
    pub cands: Arc<Vec<Found>>,
    /// What is odd about what a source sent, and whether someone said to use it anyway.
    pub doubts: Arc<Vec<Doubt>>,
    pub allowed: bool,
    /// It isn't to be renamed.
    pub leave: bool,
    /// The name that was only read from the old one is right.
    pub ok: bool,
    pub done: Option<Result<(), String>>,
    /// It was renamed, but not all of its details could be written.
    pub lacks: Option<String>,
    pub subs: Vec<Sub>,
    /// The languages and types wanted for it, and how far each is.
    pub slots: Vec<crate::subs_page::Slot>,
    /// The subtitles in its `.wittyinfo`: as changed here, and as saved.
    pub saved: Option<Vec<(wmr_core::submatch::Saved, wmr_core::submatch::Saved)>>,
    pub saved_asked: bool,
    pub sub_note: Option<Result<String, String>>,
    pub sets: Vec<(bool, Set)>,
    pub set_note: Option<Result<String, String>>,
    pub conv: Option<Result<f32, String>>,
    /// What it holds, for a file of this size.
    pub meas: Option<(u64, Result<wmr_core::estimate::Measured, String>)>,
    pub est: Option<Result<wmr_core::estimate::Sizes, String>>,
    pub real: Option<wmr_core::estimate::Sizes>,
    pub held: Option<Box<crate::saves::Held>>,
}

impl Row {
    pub fn stand(&self) -> Stand {
        let right = matches!(&self.to, Some(Ok(t)) if *t == self.item.path);
        match () {
            () if matches!(self.done, Some(Err(_))) => Stand::Failed,
            () if self.looking => Stand::Looking,
            () if self.done.is_some() && right => Stand::Done,
            () if self.leave => Stand::Left,
            () if !self.doubts.is_empty() && !self.allowed => Stand::Doubt,
            () if self.why.is_some() => Stand::Choose,
            () if self.clash.is_some() || matches!(self.to, Some(Err(_))) => Stand::Blocked,
            () if right => Stand::Right,
            () if self.item.found.is_none() && !self.ok => Stand::Read,
            () => Stand::Ready,
        }
    }

    /// In a few words, for a person.
    pub fn says(&self) -> String {
        match self.stand() {
            Stand::Failed => self.done.as_ref().and_then(|d| d.as_ref().err()).cloned().unwrap_or_default(),
            Stand::Looking => "Searching online".into(),
            Stand::Done => self.lacks.as_ref().map_or_else(|| "Renamed".into(), |e| format!("Renamed, but not all of its info was saved: {e}")),
            Stand::Doubt => format!("Odd data: {}", self.doubts[0].what),
            Stand::Choose => self.why.clone().unwrap_or_default(),
            Stand::Blocked => match (&self.clash, &self.to) {
                (Some(c), _) => c.clone(),
                (_, Some(Err(e))) => e.clone(),
                _ => String::new(),
            },
            Stand::Right => "Already correct".into(),
            Stand::Left => "Not renamed: you chose to leave it".into(),
            Stand::Read => "Guessed from the old file name, not looked up yet".into(),
            Stand::Ready => "Ready".into(),
        }
    }

    /// What it is called: on the page for names what it was called before, elsewhere what it is called now.
    pub fn called(&self, tab: Tab) -> std::borrow::Cow<'_, str> {
        if tab == Tab::Rename { (&*self.name).into() } else { self.item.name().into() }
    }

    /// Whether something would come of it: a new name, or only its info.
    pub fn fits(&self, a: Action) -> bool {
        matches!(self.to, Some(Ok(_))) && (matches!(self.stand(), Stand::Ready | Stand::Read) || a == Action::Info && self.stand() == Stand::Right)
    }

    pub fn edit(&mut self) -> &mut Item {
        // The name it was given is the old one from here on.
        if self.done.take().is_some_and(|d| d.is_ok()) {
            self.name = self.item.name();
        }
        Arc::make_mut(&mut self.item)
    }
}

pub struct Toast {
    pub text: String,
    pub good: bool,
    until: Instant,
    /// A batch it offers to put back.
    undo: Option<String>,
}

#[derive(Default)]
pub struct Counts {
    pub all: usize,
    pub go: usize,
    pub guess: usize,
    pub look: usize,
    pub clash: usize,
    pub right: usize,
    pub done: usize,
    /// Ticked and able to be renamed: with a title that was found, and only guessed from the old name.
    pub ready: usize,
    pub guessed: usize,
    pub ticked: usize,
    pub odd: usize,
    pub unasked: usize,
    /// How many titles those are.
    pub untitled: usize,
    /// New files that wait to be looked at.
    pub held: usize,
}

/// What is typed about the selected file.
#[derive(Default)]
pub struct Form {
    pub of: Option<Id>,
    pub title: String,
    pub year: String,
    pub season: String,
    pub episode: String,
    pub name: String,
    pub search: String,
}

pub struct App {
    pub st: Settings,
    pub work: Work,
    pub tab: Tab,
    pub rows: Vec<Row>,
    next: Id,
    pub view: Vec<usize>,
    pub dirty: bool,
    pub counts: Counts,
    pub filter: Filter,
    pub sort: (Sort, bool),
    pub find: String,
    pub focus_find: bool,
    /// Go to the title in the side panel.
    pub focus_title: bool,
    /// The main button of this page was pressed on the keyboard.
    pub go_now: bool,
    pub show_keys: bool,
    /// Something was being typed a moment ago: Escape then only ends that.
    pub typing: bool,
    /// Letters typed to jump to a name, and when.
    pub jump: Option<(String, Instant)>,
    pub sel: BTreeSet<Id>,
    pub cursor: Option<Id>,
    pub anchor: Option<Id>,
    pub follow: bool,
    pub scrolled: f32,
    /// Where current names end, as a part of the room for both.
    pub split: f32,
    pub laid: Shape,
    pub map: crate::ledger::Map,
    /// An answer is only for the file at hand.
    pub just_one: bool,
    /// What was answered for one file, and the others with the same issue.
    pub fixed: Option<(Id, crate::issues::Act, Vec<Id>)>,
    /// All questions, one after the other.
    pub review: Option<crate::issues::Review>,
    /// "Change settings" is open.
    pub sheet: bool,
    /// On the pages other than Rename: only the files that are like this.
    pub part_only: Option<crate::layout::Only>,
    sifted_at: Instant,
    pub lines: crate::table::Lines,
    pub splice: crate::splice::Splice,
    pub groups: crate::groups::Groups,
    pub facets: crate::layout::Facets,
    pub kind_only: Option<Kind>,
    pub from_only: Option<PathBuf>,
    pub weighed: ((usize, Option<Id>, usize), u64),
    pub hint: Option<Kind>,
    pub busy: HashMap<Lane, usize>,
    pub progress: HashMap<Lane, (String, f32)>,
    plan_at: Option<Instant>,
    pub wait: Duration,
    pub orders: HashMap<String, Arc<Vec<Order>>>,
    pub numbering: HashMap<String, Numbering>,
    pub action: Action,
    pub form: Form,
    pub preview: Preview,
    pub network: Network,
    save_at: Option<Instant>,
    pub toasts: Vec<Toast>,
    pub problems: Vec<String>,
    show_problems: bool,
    records: Option<(Vec<PathBuf>, usize, bool)>,
    pub hide_odd: bool,
    pub past: Vec<Past>,
    pub deeds: Vec<wmr_core::record::Deed>,
    pub past_all: i64,
    pub past_find: String,
    pub past_sel: Option<String>,
    pub held: HashMap<String, Batch>,
    pub last: Option<String>,
    pub presets: Vec<Preset>,
    /// Presets being fetched from HandBrake: macOS may be asking about it meanwhile.
    pub fetching: Option<std::sync::mpsc::Receiver<Result<Vec<Preset>, String>>>,
    /// What was last taken off the list, and where it was.
    gone: Vec<(usize, Row)>,
    pub preset: usize,
    pub saving: crate::saves::Measuring,
    pub logos: crate::names::Logos,
    pub auto: crate::auto::Auto,
    pub results: crate::results::Results,
    /// The new file is looked at, not the old one.
    pub see_new: Option<Id>,
    pub into: (bool, bool),
    /// What the last job did, until it is closed.
    pub report: Option<crate::guide::Report>,
    pub watch: Option<crate::subs_page::Watch>,
    pub tools: crate::tools_page::Tools,
    /// The page the list was last narrowed down for.
    sifted_for: Tab,
    closing: bool,
    pub prefs: Prefs,
    /// What is typed in the Format menu.
    pub typed: wmr_pages::naming::Typed,
    pub page: Page,
    /// "Tell me more" is open.
    pub learn: bool,
    pub inside: Option<crate::inside::Inside>,
    pub names: Option<crate::names::NamesWindow>,
    pub setup: Option<Setup>,
    /// The rest of a run, after the names.
    pub run: Option<crate::run::Run>,
    /// Files came that are to be searched for.
    pub fresh: bool,
    /// Names that are only guesses are renamed too.
    pub guesses_too: bool,
    /// Jobs take the selected files instead of the ticked ones.
    pub only_sel: bool,
    /// Asked before the videos are replaced.
    pub sure: bool,
    /// The tutorial that runs, and its step.
    pub tour: Option<(&'static str, usize)>,
    tools_asked: bool,
}

impl App {
    pub fn new(ctx: &egui::Context, st: Settings, open: Vec<PathBuf>, preview: Preview) -> App {
        wmr_ui::theme::setup(ctx);
        let wake = ctx.clone();
        witty_sites(&st);
        let (prefs, setup) = (Prefs::new(&st), (!st.set_up).then(Setup::new));
        let mut a = App {
            work: Work::new(move || wake.request_repaint()),
            st,
            tab: Tab::Rename,
            rows: Vec::new(),
            next: 0,
            view: Vec::new(),
            dirty: true,
            counts: Counts::default(),
            filter: Filter::All,
            sort: (Sort::Added, false),
            find: String::new(),
            focus_find: false,
            focus_title: false,
            go_now: false,
            show_keys: false,
            typing: false,
            jump: None,
            sel: BTreeSet::new(),
            cursor: None,
            anchor: None,
            follow: false,
            scrolled: 0.0,
            split: 0.46,
            laid: Shape::Side,
            map: Default::default(),
            just_one: false,
            fixed: None,
            review: None,
            sheet: false,
            part_only: None,
            sifted_at: Instant::now(),
            lines: Default::default(),
            splice: Default::default(),
            groups: Default::default(),
            facets: Default::default(),
            kind_only: None,
            from_only: None,
            weighed: Default::default(),
            hint: None,
            busy: HashMap::new(),
            progress: HashMap::new(),
            plan_at: None,
            wait: Duration::ZERO,
            orders: HashMap::new(),
            numbering: HashMap::new(),
            action: Action::Move,
            form: Form::default(),
            preview,
            network: Network::default(),
            save_at: None,
            toasts: Vec::new(),
            problems: Vec::new(),
            show_problems: false,
            records: None,
            hide_odd: false,
            past: Vec::new(),
            deeds: Vec::new(),
            past_all: 0,
            past_find: String::new(),
            past_sel: None,
            held: HashMap::new(),
            last: None,
            presets: convert::presets(),
            fetching: None,
            gone: Vec::new(),
            preset: crate::saves::first(),
            saving: Default::default(),
            logos: Default::default(),
            auto: Default::default(),
            results: Default::default(),
            see_new: None,
            into: (true, false),
            report: None,
            watch: None,
            tools: Default::default(),
            sifted_for: Tab::Rename,
            closing: false,
            prefs,
            typed: wmr_pages::naming::Typed::default(),
            page: Page::General,
            learn: false,
            inside: None,
            names: None,
            setup,
            tour: None,
            run: None,
            fresh: false,
            guesses_too: false,
            only_sel: false,
            sure: false,
            tools_asked: false,
        };

        a.into = crate::guide::chapters_into(a.st.metadata);
        if !open.is_empty() {
            a.add(open);
        }
        a
    }

    pub fn is_busy(&self, l: Lane) -> bool {
        self.busy.get(&l).is_some_and(|n| *n > 0)
    }

    /// Files are being changed: nothing else may touch them.
    pub fn held_up(&self) -> bool {
        [Lane::Rename, Lane::Convert, Lane::Chapters, Lane::Subs, Lane::Extract].iter().any(|l| self.is_busy(*l))
    }

    /// Nothing runs and nothing waits to.
    #[cfg(test)]
    pub fn settled(&self) -> bool {
        self.plan_at.is_none() && self.busy.values().all(|n| *n == 0)
    }

    pub fn start(&mut self, l: Lane) {
        *self.busy.entry(l).or_default() += 1;
    }

    pub fn at(&self, id: Id) -> Option<usize> {
        self.rows.binary_search_by_key(&id, |r| r.id).ok()
    }

    pub fn current(&self) -> Option<usize> {
        self.cursor.filter(|c| self.sel.contains(c)).and_then(|c| self.at(c))
    }

    /// Whether only the selected files are worked on: chosen beside the main button.
    pub fn narrowed(&self) -> bool {
        self.only_sel && self.sel.len() > 1
    }

    /// Whether a job takes this file. Everywhere the same: the ticked ones, unless only the selected are asked for.
    pub fn takes(&self, r: &Row) -> bool {
        if self.narrowed() { self.sel.contains(&r.id) } else { r.item.picked }
    }

    pub fn toast(&mut self, text: impl Into<String>, good: bool) {
        self.toast_undo(text, good, None);
    }

    fn toast_undo(&mut self, text: impl Into<String>, good: bool, undo: Option<String>) {
        let secs = if good && undo.is_none() { 5 } else { 12 };
        self.toasts.push(Toast { text: text.into(), good, until: Instant::now() + Duration::from_secs(secs), undo });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    /// The settings changed: they are written a moment later, not for every letter.
    pub fn changed(&mut self) {
        self.save_at = Some(Instant::now() + Duration::from_millis(500));
        self.plan();
    }

    pub fn plan(&mut self) {
        self.dirty = true;
        self.plan_at = Some(Instant::now() + Duration::from_millis(120));
    }

    pub fn save_now(&mut self) {
        self.save_at = None;
        if let Err(e) = self.st.save() {
            log::failure("The settings couldn't be saved", &e.to_string());
            self.toast(format!("The settings couldn't be saved: {e}"), false);
        }
    }

    pub fn add(&mut self, paths: Vec<PathBuf>) {
        if self.is_busy(Lane::Scan) {
            return self.toast("Still reading the last folder: wait for it or stop it first", false);
        }
        self.start(Lane::Scan);
        self.work.scan(paths, self.hint, &self.st);
    }

    pub fn look_up(&mut self, only_new: bool) {
        if self.is_busy(Lane::Match) {
            return;
        }
        let many = !only_new;
        let list: Vec<_> = self
            .rows
            .iter()
            .filter(|r| if many { self.sel.contains(&r.id) } else { self.takes(r) && r.item.found.is_none() && r.done.is_none() && !r.ok && !r.leave })
            .map(|r| (r.id, r.item.clone()))
            .collect();
        if list.is_empty() {
            return self.toast("Every checked file has been looked up", true);
        }
        self.report = None;
        self.start(Lane::Match);
        self.work.find(list, self.st.clone(), self.numbering.clone());
    }

    pub fn rename(&mut self) {
        // Undo is about the last thing that was done.
        self.toasts.retain(|t| t.undo.as_deref() != Some(LIST));
        if self.held_up() || self.is_busy(Lane::Match) || self.plan_at.is_some() || self.is_busy(Lane::Plan) {
            return;
        }
        let list: Vec<(Item, PathBuf)> =
            self.rows.iter().filter(|r| self.takes(r) && r.fits(self.action) && (self.guesses_too || r.stand() != Stand::Read)).filter_map(|r| Some(((*r.item).clone(), r.to.as_ref()?.as_ref().ok()?.clone()))).collect();
        if list.is_empty() {
            return;
        }
        self.preview.stop();
        self.report = None;
        self.start(Lane::Rename);
        let orders = self.orders.iter().map(|(k, v)| (k.clone(), (**v).clone())).collect();
        self.work.rename(list, self.st.clone(), Order2 { action: self.action, metadata: self.st.metadata }, orders);
    }

    pub fn undo(&mut self, id: String) {
        if id == LIST {
            self.toasts.retain(|t| t.undo.as_deref() != Some(LIST));
            return self.put_back_rows();
        }
        if self.held_up() {
            return self.toast("Wait until the running job is done", false);
        }
        self.preview.stop();
        self.start(Lane::Rename);
        self.work.undo(id.clone(), self.held.get(&id).cloned(), self.st.clone());
    }

    pub fn ask_past(&mut self) {
        if !self.is_busy(Lane::History) {
            self.start(Lane::History);
            self.work.past(self.past_find.clone());
        }
    }

    /// Gives the files of a show their numbers again, after another order was chosen.
    pub fn renumber(&mut self, key: &str) {
        let Some(orders) = self.orders.get(key).cloned() else { return };
        let n = self.numbering.get(key).cloned().unwrap_or_default();
        for r in &mut self.rows {
            if let Some(f) = r.item.found.clone().filter(|f| job::show_key(f) == key) {
                job::take(r.edit(), &f, &orders, &n);
            }
        }
        self.form.of = None;
        self.plan();
    }

    fn doubts(found: Option<&Found>, orders: &[Order]) -> Arc<Vec<Doubt>> {
        Arc::new(found.map(|f| vet::title(f, orders)).unwrap_or_default())
    }

    /// An answer about files that aren't shown any more.
    fn hush(&mut self, _: &Msg) {}

    fn hear(&mut self, ctx: &egui::Context, m: Msg) {
        if self.rows.first().is_none_or(|r| r.id < crate::tools_page::FIRST) && crate::tools_page::is_ours(&m) {
            return self.with_tools(|a| if a.rows.is_empty() { a.hush(&m) } else { a.hear(ctx, m) });
        }
        match m {
            Msg::Tools(c) => self.tools_came(*c),
            Msg::Found(items) => {
                let have: std::collections::HashSet<PathBuf> = self.rows.iter().map(|r| r.item.path.clone()).collect();
                for it in items.into_iter().filter(|i| !have.contains(&i.path)) {
                    let id = self.next;
                    self.next += 1;
                    self.rows.push(Row { id, name: it.name(), item: Arc::new(it), ..Row::default() });
                    self.fresh |= self.st.search_added && id < crate::tools_page::FIRST;
                }
                self.plan();
            }
            Msg::Records(dirs, n) => match self.st.import_records {
                Remember::Always => {
                    self.start(Lane::History);
                    self.work.import(dirs);
                }
                Remember::Never => {}
                Remember::Ask => match &mut self.records {
                    Some((d, m, _)) => {
                        d.extend(dirs);
                        *m += n;
                    }
                    None => self.records = Some((dirs, n, false)),
                },
            },
            Msg::Looking(ids) => {
                for id in ids {
                    if let Some(i) = self.at(id) {
                        self.rows[i].looking = true;
                    }
                }
                self.dirty = true;
            }
            Msg::Matched { items, all, orders, problem } => {
                let doubts = Self::doubts(items.first().and_then(|(_, i)| i.found.as_ref()), orders.as_ref().map_or(&[], |o| &o.1));
                if !doubts.is_empty() {
                    log::info(&format!("{} sent odd data: {}", doubts[0].source, doubts.iter().map(|d| format!("{} ({})", d.what, d.value)).collect::<Vec<_>>().join("; ")));
                }
                if let Some((k, o)) = orders {
                    self.orders.insert(k, Arc::new(o));
                }
                let all = Arc::new(all);
                for (id, mut it) in items {
                    let Some(i) = self.at(id) else { continue };
                    let r = &mut self.rows[i];
                    r.looking = false;
                    // Ticked or moved while it was looked up.
                    it.picked = r.item.picked;
                    it.path = r.item.path.clone();
                    it.chars = r.item.chars.clone();
                    r.why = if it.found.is_some() { None } else { problem.clone() };
                    r.doubts = doubts.clone();
                    r.allowed = false;
                    r.done = None;
                    r.item = Arc::new(it);
                    if !all.is_empty() {
                        r.cands = all.clone();
                    }
                }
                self.form.of = None;
                self.plan();
            }
            Msg::Planned(p) => {
                for r in &mut self.rows {
                    r.clash = None;
                    r.odd.clear();
                }
                for (id, to) in p.paths {
                    let Some(i) = self.at(id) else { continue };
                    let r = &mut self.rows[i];
                    r.shown = to.as_ref().map(|t| parts_from(&r.item.path, t)).unwrap_or_default();
                    r.to = Some(to);
                    r.clash = p.clashes.get(&id).cloned();
                }
                for (id, o) in p.odd {
                    if let Some(i) = self.at(id) {
                        self.rows[i].odd = o;
                    }
                }
                self.wait = p.wait;
                self.dirty = true;
            }
            Msg::Progress(l, s, f) => {
                self.progress.insert(l, (s, f));
            }
            Msg::Renamed(r) => match *r {
                Err(e) => {
                    self.problems.push(e.clone());
                    self.toast(e, false);
                }
                Ok(o) => {
                    let mut bad: HashMap<PathBuf, String> = o.failed.iter().map(|(s, e)| (s.from.clone(), e.clone())).collect();
                    for r in &mut self.rows {
                        if let Some(to) = o.moved.get(&r.item.path) {
                            r.lacks = o.lacking.get(&r.item.path).cloned();
                            let it = Arc::make_mut(&mut r.item);
                            // The list goes on showing what it was called before.
                            it.path = to.clone();
                            r.done = Some(Ok(()));
                        } else if let Some(e) = bad.remove(&r.item.path) {
                            r.done = Some(Err(e));
                        }
                    }
                    self.problems.extend(o.failed.iter().map(|(s, e)| format!("{}: {e}", s.from.display())));
                    self.problems.extend(o.notes);
                    let (n, x) = (o.moved.len(), o.failed.len());
                    let s = |n: usize| if n == 1 { "" } else { "s" };
                    let text = match (n, x) {
                        (n, 0) if !o.lacking.is_empty() => format!("{n} file{} renamed. The info of {} wasn't all saved", s(n), o.lacking.len()),
                        (n, 0) => format!("{n} file{} renamed", s(n)),
                        (n, x) => format!("{n} file{} renamed, {x} not", s(n)),
                    };
                    let id = o.batch.id.clone();
                    let folder = o.moved.values().next().and_then(|p| p.parent()).map(PathBuf::from);
                    let more = match (x, o.lacking.len(), self.st.metadata) {
                        (x, ..) if x > 0 => "The ones that didn't work are still there under their old names. Each says why.",
                        (_, l, _) if l > 0 => "Some have no info yet. Select one to see why, and press “Save the info again”.",
                        (.., wmr_core::metadata::Mode::None) => "Only the names changed.",
                        (.., wmr_core::metadata::Mode::Witty) => "Their info is saved in .wittyinfo files.",
                        _ => "Their info is saved beside them.",
                    };
                    let (good, said) = (x == 0 && o.lacking.is_empty(), text.clone());
                    if !o.batch.steps.is_empty() {
                        self.last = Some(id.clone());
                        self.held.insert(id.clone(), o.batch);
                    }
                    let undo = self.last.clone().filter(|l| *l == id);
                    let report = crate::guide::Report { tab: Tab::Rename, good, head: said, more: more.into(), folder, undo: undo.clone() };
                    let now: std::collections::HashSet<&PathBuf> = o.moved.values().collect();
                    let ids = self.rows.iter().filter(|r| now.contains(&r.item.path)).map(|r| r.id).collect();
                    let report = self.go_on(report, ids);
                    self.report = report;
                    if self.tab != Tab::Rename {
                        self.toast_undo(text, x == 0, undo);
                    }
                    self.plan();
                }
            },
            Msg::Beside(m) => {
                if let Some(r) = &mut self.run {
                    r.before = m;
                }
            }
            Msg::Also(b) => drop(self.held.insert(b.id.clone(), *b)),
            Msg::Undone { id, back, failed, batch } => {
                let to: HashMap<PathBuf, PathBuf> = back.into_iter().collect();
                for r in &mut self.rows {
                    if let Some(p) = to.get(&r.item.path) {
                        let it = r.edit();
                        it.path = p.clone();
                        r.name = r.item.name();
                    }
                }
                self.problems.extend(failed.iter().map(|(s, e)| format!("{}: {e}", s.from.display())));
                if batch.undone {
                    self.held.remove(&id);
                    self.last = self.last.take().filter(|l| *l != id);
                } else {
                    self.held.insert(id, *batch);
                }
                let n = to.len();
                self.report = None;
                self.tools_undone(&to);
                self.toast(if failed.is_empty() { format!("{n} put back") } else { format!("{n} put back, {} not", failed.len()) }, failed.is_empty());
                self.plan();
            }
            Msg::Slots(id, all, slots) => self.slots_came(id, all, slots),
            Msg::Slot(id, n, s) => {
                if let Some(i) = self.at(id) {
                    match n.and_then(|n| self.rows[i].slots.get_mut(n)) {
                        Some(old) => *old = s,
                        None => self.rows[i].slots.push(s),
                    }
                }
            }
            Msg::SubSaved(id, n, r) => {
                if let Some(i) = self.at(id)
                    && let Some(s) = self.rows[i].slots.get_mut(n)
                {
                    s.take = false;
                    match r {
                        Ok(p) => s.state = crate::subs_page::State::Saved(p),
                        Err(e) => {
                            if let crate::subs_page::State::Got(g) = &mut s.state {
                                g.doubts.push(format!("It wasn't saved: {e}"));
                            }
                        }
                    }
                    self.rows[i].saved = None;
                    self.rows[i].saved_asked = false;
                }
            }
            Msg::SubsDone { saved, failed, place, folder } => match &mut self.run {
                Some(r) => (r.saved, r.failed) = (saved, failed),
                None => self.subs_done(saved, failed, place, folder),
            },
            Msg::SavedSubs(id, v) => {
                if let Some(i) = self.at(id) {
                    self.rows[i].saved = Some(v.into_iter().map(|s| (s.clone(), s)).collect());
                }
            }
            Msg::SubLines(id, file, r) => self.lines_came(id, &file, r),
            Msg::SubNote(id, r) => {
                if let Some(i) = self.at(id) {
                    self.rows[i].sub_note = Some(r);
                }
            }
            Msg::Chapters(id, sets, problems) => {
                if let Some(i) = self.at(id) {
                    self.rows[i].set_note = Some(if sets.is_empty() {
                        Err(problems.first().cloned().unwrap_or_else(|| "None found".into()))
                    } else {
                        Ok(format!("{} list{}", sets.len(), if sets.len() == 1 { "" } else { "s" }))
                    });
                    // One that may not fit, or looks odd, waits for a person.
                    self.rows[i].sets =
                        sets.into_iter().map(|s| (s.fit != wmr_core::chapters::Fit::Title && vet::chapters(&s, None).is_empty(), s)).collect();
                }
            }
            Msg::ChapterNote(id, r) => {
                if let Some(i) = self.at(id) {
                    self.rows[i].set_note = Some(r);
                }
            }
            Msg::Convert(id, r) => {
                if let Some(i) = self.at(id) {
                    self.rows[i].conv = Some(r);
                }
            }
            Msg::Made(id, h) => self.was_made(id, *h),
            Msg::Settled(id, kept, r) => self.was_settled(id, kept, r),
            Msg::Measured(id, of, m) => self.measured(id, of, m),
            Msg::Names(id, there) => self.names_read(id, there),
            Msg::Inside(id, r) => {
                if let Some(w) = &mut self.inside {
                    match r {
                        Ok(v) => drop(w.parts.insert(id, v)),
                        Err(e) => w.bad.push(e),
                    }
                }
            }
            Msg::Took(t) => {
                if let Some(w) = &mut self.inside {
                    w.took.made.extend(t.made);
                    w.took.there += t.there;
                    w.took.failed.extend(t.failed);
                }
            }
            Msg::Past(v, d, n) => {
                self.past = v;
                self.deeds = d;
                self.past_all = n;
            }
            Msg::Details(id, e) => {
                if let Some(i) = self.at(id) {
                    let old = std::mem::replace(&mut self.rows[i].lacks, e.clone());
                    self.problems.retain(|p| Some(p) != old.as_ref());
                    match e {
                        Some(e) => {
                            self.problems.push(e.clone());
                            self.toast(e, false);
                        }
                        None => self.toast("The details are saved", true),
                    }
                }
            }
            Msg::Said(Ok(s)) => self.toast(s, true),
            Msg::Said(Err(s)) => {
                self.problems.push(s.clone());
                self.toast(s, false);
            }
            Msg::Token(r) => {
                if let Ok(t) = &r {
                    self.st.opensubtitles_token.clone_from(t);
                    self.changed();
                }
                if let Some(s) = &mut self.setup {
                    s.signed_in(r.clone());
                }
                self.prefs.signed_in(r);
            }
            Msg::Parts(p, mut v) => {
                v.insert("VLC", wmr_preview::vlc::find(&crate::tools()).map(|p| (p, String::new())));
                if let Some(s) = &mut self.setup {
                    s.tools(p.clone(), v.clone());
                }
                self.prefs.tools(p, v);
            }
            Msg::Still(id, jpg) => {
                if let (Some(i), Some(img)) = (self.at(id), jpg.and_then(|j| image::load_from_memory(&j).ok())) {
                    let img = img.to_rgba8();
                    let path = self.film_path(i);
                    self.preview.still(ctx, &path, Some((img.width(), img.height(), img.into_raw())));
                }
            }
            Msg::Done(l) => {
                if let Some(n) = self.busy.get_mut(&l) {
                    *n = n.saturating_sub(1);
                }
                if !self.is_busy(l) {
                    self.progress.remove(&l);
                    if l == Lane::Extract {
                        self.took_out();
                    }
                    if l == Lane::Match {
                        self.rows.iter_mut().for_each(|r| r.looking = false);
                        self.dirty = true;
                        self.looked_up();
                    }
                }
            }
        }
    }

    /// Everything that isn't drawing. Called before each picture.
    pub fn tick(&mut self, ctx: &egui::Context) {
        let begin = Instant::now();
        self.auto_tick(ctx);
        self.results.turn(ctx);
        // A flood of news can't freeze the window.
        while begin.elapsed() < Duration::from_millis(10) {
            let Ok(m) = self.work.rx.try_recv() else { break };
            self.hear(ctx, m);
            ctx.request_repaint();
        }
        if self.save_at.is_some_and(|t| t <= begin) {
            self.save_now();
        }
        self.run_on();
        self.search_new();
        if let Some(t) = self.plan_at {
            let free = ![Lane::Plan, Lane::Rename, Lane::Scan].iter().any(|l| self.is_busy(*l));
            if free && t <= begin {
                self.plan_at = None;
                self.start(Lane::Plan);
                self.work.plan(self.rows.iter().map(|r| (r.id, r.item.clone())).collect(), self.st.clone(), self.action);
            } else if free {
                ctx.request_repaint_after(t - begin);
            }
        }
        if let Some(t) = self.save_at {
            ctx.request_repaint_after(t.saturating_duration_since(begin));
        }
        let before = self.toasts.len();
        self.toasts.retain(|t| t.until > begin);
        if let Some(t) = self.toasts.iter().map(|t| t.until).min() {
            ctx.request_repaint_after(t.saturating_duration_since(begin));
        }
        if before != self.toasts.len() {
            ctx.request_repaint();
        }
        // News about single files moves questions and counts, but not for every one of them.
        if self.groups.stale {
            let wait = Duration::from_millis(250).saturating_sub(self.sifted_at.elapsed());
            self.dirty |= wait.is_zero();
            ctx.request_repaint_after(wait);
        }
        if self.dirty || self.sifted_for != self.listed() {
            self.dirty = false;
            self.saving.over = false;
            self.sift();
        }
        self.measure();
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !dropped.is_empty() {
            self.add(dropped);
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.held_up() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.closing = true;
        }
        if self.closing && !self.held_up() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    pub fn sift(&mut self) {
        let asked = Asked::read(&self.find);
        let mut titles = std::collections::HashSet::new();
        self.facets = self.facets();
        // A choice that nothing is left of would hide everything.
        self.kind_only = self.kind_only.filter(|k| self.facets.kinds.contains_key(k));
        self.from_only = self.from_only.take().filter(|p| self.facets.places.iter().any(|x| x.0 == *p));
        let mut c = Counts { all: self.rows.len(), ..Counts::default() };
        let mut view = Vec::new();
        let filter = if self.listed() == Tab::Rename { self.filter } else { Filter::All };
        if self.sifted_for != self.listed() {
            self.part_only = None;
        }
        (self.sifted_for, self.sifted_at) = (self.listed(), Instant::now());
        for (i, r) in self.rows.iter().enumerate() {
            let s = r.stand();
            c.go += usize::from(Filter::Go.takes(r, s));
            c.look += usize::from(Filter::Look.takes(r, s));
            c.clash += usize::from(Filter::Clash.takes(r, s));
            c.right += usize::from(s == Stand::Right);
            c.done += usize::from(s == Stand::Done);
            c.guess += usize::from(s == Stand::Read);
            c.ready += usize::from(r.item.picked && r.fits(self.action) && s != Stand::Read);
            c.guessed += usize::from(r.item.picked && r.fits(self.action) && s == Stand::Read);
            c.ticked += usize::from(r.item.picked);
            c.odd += usize::from(!r.odd.is_empty() && !matches!(s, Stand::Done | Stand::Right));
            c.held += usize::from(r.held.is_some());
            if r.item.picked && s == Stand::Read {
                c.unasked += 1;
                titles.insert(crate::groups::key_of(r));
            }
            let hit = asked.fits(r);
            let narrowed = self.kind_only.is_none_or(|k| r.item.info.kind == k) && self.from_only.as_ref().is_none_or(|p| r.item.path.starts_with(p));
            if filter.takes(r, s) && hit && narrowed && self.part_only.is_none_or(|p| p.fits(r)) {
                view.push(i);
            }
        }
        self.order(&mut view);
        if self.sort.1 {
            view.reverse();
        }
        c.untitled = titles.len();
        self.view = view;
        self.counts = c;
        self.map.forget();
        self.gather();
    }

    pub fn remove(&mut self, ids: &BTreeSet<Id>) {
        let next = self.next_after(ids);
        let (gone, stay): (Vec<_>, Vec<_>) = std::mem::take(&mut self.rows).into_iter().enumerate().partition(|(_, r)| ids.contains(&r.id));
        self.rows = stay.into_iter().map(|x| x.1).collect();
        self.gone = gone;
        self.toasts.retain(|t| t.undo.as_deref() != Some(LIST));
        self.toast_undo(format!("{} removed from the list, not from your disk", crate::bars::files(self.gone.len())), true, Some(LIST.into()));
        self.sel = next.into_iter().collect();
        (self.cursor, self.anchor) = (next, next);
        self.preview.stop();
        // At once: the list is drawn before the next look at the rows.
        self.sift();
        self.plan();
    }

    /// What was taken off the list last comes back where it was.
    fn put_back_rows(&mut self) {
        let have: std::collections::HashSet<PathBuf> = self.rows.iter().map(|r| r.item.path.clone()).collect();
        let mut stay = std::mem::take(&mut self.rows).into_iter();
        for (at, r) in std::mem::take(&mut self.gone) {
            if have.contains(&r.item.path) {
                continue;
            }
            let n = at.saturating_sub(self.rows.len());
            self.rows.extend(stay.by_ref().take(n));
            self.rows.push(r);
        }
        self.rows.extend(stay);
        self.sift();
        self.plan();
    }

    /// Whether the last thing done was to take files off the list, and that can still be taken back.
    pub fn list_undo(&self) -> bool {
        self.toasts.iter().any(|t| t.undo.as_deref() == Some(LIST))
    }

    pub fn tick_rows(&mut self, ids: &BTreeSet<Id>, on: bool) {
        for r in self.rows.iter_mut().filter(|r| ids.contains(&r.id)) {
            Arc::make_mut(&mut r.item).picked = on;
            r.leave &= !on;
        }
        self.plan();
    }

    /// Selects the row at a place in the view.
    pub fn pick(&mut self, at: usize, range: bool, toggle: bool) {
        let Some(id) = self.view.get(at).map(|i| self.rows[*i].id) else { return };
        if range {
            if !toggle {
                self.sel.clear();
            }
            let a = self.anchor.and_then(|a| self.view.iter().position(|i| self.rows[*i].id == a)).unwrap_or(at);
            self.sel.extend(self.view[a.min(at)..=a.max(at)].iter().map(|i| self.rows[*i].id));
            // Where a range began stays, so that the next Shift starts there too.
            self.anchor = self.view.get(a).map(|i| self.rows[*i].id);
        } else if toggle {
            if !self.sel.remove(&id) {
                self.sel.insert(id);
            }
            self.anchor = Some(id);
        } else {
            self.sel = [id].into();
            self.anchor = Some(id);
        }
        self.cursor = Some(id);
    }

    pub fn modal_open(&self) -> bool {
        self.setup.is_some() || self.inside.is_some() || self.names.is_some() || self.show_keys || self.network.open || self.records.is_some() || self.show_problems || self.sure || self.sheet || self.closing
    }

    pub fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ctx.set_theme(if self.st.light { egui::Theme::Light } else { egui::Theme::Dark });
        wmr_ui::theme::use_theme(&ctx, self.st.tint as usize);
        let size = if self.st.text_size.is_finite() { self.st.text_size.clamp(0.8, 2.0) } else { 1.0 };
        if (ctx.zoom_factor() - size).abs() > 0.01 {
            ctx.set_zoom_factor(size);
        }
        if !matches!(self.tab, Tab::Prefs | Tab::History | Tab::Auto | Tab::Tools) {
            self.title_keys(&ctx);
        }
        self.tour_keys(&ctx);
        self.auto_keys(&ctx);
        self.keys(&ctx);
        let k = colors(ui);
        self.arrange(ui);
        if let Some(mut s) = self.setup.take() {
            let (asks, done) = s.show(&ctx, &mut self.st);
            if !std::mem::replace(&mut self.tools_asked, true) {
                self.check_tools();
            }
            self.answer(asks);
            if done {
                self.changed();
            } else {
                self.setup = Some(s);
            }
        }
        let asked = self.network.show(&ctx, &mut self.st);
        if asked.changed {
            self.changed();
        }
        if !asked.add.is_empty() {
            self.add(asked.add);
        }
        self.sheet_window(&ctx);
        self.inside_window(&ctx);
        self.names_window(&ctx);
        self.keys_window(&ctx);
        self.windows(&ctx);
        self.tour_show(&ctx);
        self.show_toasts(&ctx);
        wmr_ui::widgets::focus_ring(&ctx);
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let r = ctx.content_rect().shrink(6.0);
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop")));
            p.rect(r, 8.0, k.accent.gamma_multiply(0.18), egui::Stroke::new(2.0, k.accent), egui::StrokeKind::Inside);
            p.text(r.center(), egui::Align2::CENTER_CENTER, "Let go to add these", bold(18.0), k.text);
        }
    }

    /// The pages at the left, and what is always there at the right.
    pub fn top(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let all = ui.max_rect();
        let tight = all.width() < 1000.0;
        let pad = if tight { 8.0 } else { 11.0 };
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if all.width() >= 860.0 {
                for (t, c) in [("Witty", k.text), ("Media", k.accent), ("Renamer", k.text)] {
                    ui.label(RichText::new(t).font(bold(13.0)).color(c));
                }
                ui.add_space(if tight { 6.0 } else { 14.0 });
            }
            for (_, t) in crate::keys::TABS {
                let (name, on) = (crate::keys::page_name(t), self.tab == t);
                let g = ui.painter().layout_no_wrap(name.into(), if on { bold(13.0) } else { wmr_ui::theme::font(13.0) }, if on { k.text } else { k.dim });
                let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + pad * 2.0, all.height()), egui::Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, name));
                if resp.hovered() || resp.has_focus() {
                    ui.painter().rect_filled(r, 0.0, k.hover);
                }
                if on {
                    ui.painter().rect_filled(egui::Rect::from_min_max(r.left_bottom() - vec2(0.0, 2.0), r.max), 0.0, k.accent);
                }
                ui.painter().galley(r.center() - g.size() / 2.0, g, k.text);
                if resp.on_hover_text(crate::keys::page_key(ui.ctx(), t)).clicked() {
                    self.go_to(t);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                self.jobs(ui, tight);
            });
        });
    }

    /// What is running, adding files, help and the preferences.
    fn jobs(&mut self, ui: &mut Ui, tight: bool) {
        let k = colors(ui);
        let on = self.tab == Tab::Prefs;
        let r = if tight { icon_button(ui, Icon::Gear, "Preferences") } else { ui.button("Preferences") };
        if on {
            ui.painter().rect_stroke(r.rect, 5.0, egui::Stroke::new(1.0, k.accent), egui::StrokeKind::Inside);
        }
        if r.clicked() {
            self.tab = if on { Tab::Rename } else { Tab::Prefs };
            if !on {
                self.check_tools();
            }
        }
        self.tour_button(ui);
        self.add_menu(ui);
        let room = ui.available_width() - 40.0;
        self.lanes(ui, if room > 90.0 { room.min(190.0) } else { 0.0 });
    }

    pub fn problem_button(&mut self, ui: &mut Ui, words: bool) {
        let n = self.problems.len();
        if n == 0 {
            return;
        }
        let text = format!("{n} problem{}", if n == 1 { "" } else { "s" });
        let c = colors(ui).bad;
        let hit = if words {
            ui.add(egui::Button::new(RichText::new(&text).color(c)).frame(false)).clicked()
        } else {
            wmr_ui::widgets::icon_button_in(ui, Icon::Warn, &text, Some(c)).clicked()
        };
        self.show_problems |= hit;
    }

    /// The work that is shown: which, what it says, and how far it is where that is known.
    pub fn running(&self) -> Vec<(Lane, String, Option<f32>)> {
        let mut lanes: Vec<Lane> = self.busy.iter().filter(|(l, n)| **n > 0 && !matches!(l, Lane::Plan)).map(|(l, _)| *l).collect();
        lanes.sort();
        let of = |l: Lane| {
            let (s, f) = self.progress.get(&l).cloned().unwrap_or(("Working…".into(), 0.0));
            (l, s, (!matches!(l, Lane::Other | Lane::History)).then_some(f))
        };
        lanes.into_iter().take(2).map(of).collect()
    }

    fn windows(&mut self, ctx: &egui::Context) {
        if self.sure {
            let list = self.works();
            let size: u64 = list.iter().map(|(_, i)| i.size).sum();
            let mut done = false;
            let m = egui::Modal::new(egui::Id::unique("sure")).show(ctx, |ui| {
                ui.set_width(430.0);
                ui.label(RichText::new(format!("Replace {} with new copies?", crate::bars::files(list.len()))).font(bold(14.0)));
                ui.label(format!("To put chapters into a video, it is copied ({} in all) and the copy takes its place. Picture and sound stay the same, but this can't be undone.", wmr_panes::network::size(size)));
                note(ui, "Only lists that surely fit are saved. For WittyMediaServer, “Inside the .wittyinfo file” does the same without touching your videos.");
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if primary(ui, "Find chapters and replace the videos", true).clicked() {
                        done = true;
                        self.preview.stop();
                        self.start(Lane::Chapters);
                        self.work.find_chapters(list.clone(), self.st.clone(), Some(self.into));
                    }
                    done |= ui.add(egui::Button::new("Cancel").min_size(vec2(0.0, 26.0))).clicked();
                });
            });
            if done || m.should_close() {
                self.sure = false;
            }
        }
        if let Some((dirs, n, mut keep)) = self.records.take() {
            let mut open = true;
            let m = egui::Modal::new(egui::Id::unique("records")).show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(RichText::new("Earlier renames were found").font(bold(14.0)));
                note(ui, &format!("{} folder{} here keep a .wittymediarenamer file, with {n} renames your history doesn't have. Added to the history, they can be searched and put back.", dirs.len(), if dirs.len() == 1 { "" } else { "s" }));
                egui::ScrollArea::vertical().max_height(90.0).show(ui, |ui| {
                    for d in dirs.iter().take(200) {
                        wmr_ui::widgets::cut(ui, RichText::new(d.display().to_string()).size(12.0).color(colors(ui).faint));
                    }
                });
                wmr_ui::widgets::check(ui, &mut keep, "Do the same from now on, without asking");
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    let yes = primary(ui, "Add to history", true).clicked();
                    let no = ui.add(egui::Button::new("Leave them").min_size(vec2(0.0, 26.0))).clicked();
                    if keep && (yes || no) {
                        self.st.import_records = if yes { Remember::Always } else { Remember::Never };
                        self.changed();
                    }
                    if yes {
                        self.start(Lane::History);
                        self.work.import(dirs.clone());
                    }
                    open = !(yes || no);
                });
            });
            if open && !m.should_close() {
                self.records = Some((dirs, n, keep));
            }
        }
        if self.show_problems {
            let m = egui::Modal::new(egui::Id::unique("problems")).show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 80.0).min(680.0));
                ui.label(RichText::new("What didn't work").font(bold(14.0)));
                note(ui, &format!("The log explains each in more detail: {}", log::dir().display()));
                ui.separator();
                let h = 18.0;
                egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show_rows(ui, h, self.problems.len(), |ui, r| {
                    for p in &self.problems[r] {
                        ui.allocate_ui(vec2(ui.available_width(), h), |ui| wmr_ui::widgets::cut(ui, p.as_str()));
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("Copy all").clicked() {
                        ctx.copy_text(self.problems.join("\n"));
                    }
                    if ui.button("Open the log folder").clicked() {
                        open(&log::dir());
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if primary(ui, "Close", true).clicked() {
                            self.show_problems = false;
                        }
                        if ui.button("Clear").clicked() {
                            self.problems.clear();
                            self.show_problems = false;
                        }
                    });
                });
            });
            if m.should_close() {
                self.show_problems = false;
            }
        }
        if self.closing {
            egui::Modal::new(egui::Id::unique("closing")).show(ctx, |ui| {
                ui.set_width(340.0);
                ui.label(RichText::new("A job is still running").font(bold(14.0)));
                note(ui, "It can stop after the file it is at. Nothing is left half done, and what was renamed can be put back.");
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if primary(ui, "Stop and close", true).clicked() {
                        [Lane::Rename, Lane::Convert, Lane::Chapters, Lane::Subs, Lane::Extract].iter().for_each(|l| self.work.stop(*l));
                    }
                    if ui.add(egui::Button::new("Keep working").min_size(vec2(0.0, 26.0))).clicked() {
                        self.closing = false;
                    }
                });
            });
        }
    }

    fn show_toasts(&mut self, ctx: &egui::Context) {
        let mut undo = None;
        let mut gone = None;
        egui::Area::new(egui::Id::unique("toasts")).anchor(egui::Align2::LEFT_BOTTOM, vec2(12.0, -56.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            let k = colors(ui);
            for (i, t) in self.toasts.iter().enumerate() {
                let c = if t.good { k.good } else { k.bad };
                egui::Frame::new().fill(k.raised).stroke(egui::Stroke::new(1.0, c)).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(13.0, 13.0), egui::Sense::hover());
                        wmr_ui::theme::icon(ui.painter(), r, if t.good { Icon::Check } else { Icon::Warn }, c);
                        ui.add(egui::Label::new(&t.text).wrap_mode(egui::TextWrapMode::Extend));
                        if let Some(id) = &t.undo && ui.button("Undo").clicked() {
                            undo = Some(id.clone());
                            gone = Some(i);
                        }
                        if icon_button(ui, Icon::Cross, "Hide").clicked() {
                            gone = Some(i);
                        }
                    });
                });
            }
        });
        if let Some(i) = gone {
            self.toasts.remove(i);
        }
        if let Some(id) = undo {
            self.undo(id);
        }
    }

    pub fn check_tools(&mut self) {
        self.st.use_tools();
        self.start(Lane::Other);
        self.work.tools();
    }

    pub fn answer(&mut self, asks: Vec<Ask>) {
        for a in asks {
            match a {
                Ask::Changed => self.changed(),
                Ask::CheckTools => self.check_tools(),
                Ask::SignIn { key, user, password } => {
                    self.start(Lane::Other);
                    self.work.sign_in(key, user, password);
                }
                Ask::Tutorial(k) => self.tour_start(k),
                Ask::OpenNetwork => self.network.open = true,
                Ask::OpenFolder(p) => open(&p),
                Ask::ImportFolder(p) => {
                    self.start(Lane::History);
                    self.work.import(vec![p]);
                }
                Ask::ClearHistory => {
                    self.held.clear();
                    self.last = None;
                    self.start(Lane::History);
                    self.work.clear_past();
                }
                Ask::RestartLog => {
                    self.save_now();
                    if let Some(why) = log::start(&self.st) {
                        self.toast(why, false);
                    }
                }
            }
        }
    }

    pub fn preview_asks(&mut self, id: Id, asks: Vec<preview::Ask>) {
        for a in asks {
            match a {
                preview::Ask::Still(p) => self.work.still(id, p, 60.0),
                preview::Ask::Outside(p) => open(&p),
            }
        }
    }
}

/// What is typed in the search field: words, and `type:` and `year:`.
#[derive(Default, Debug, PartialEq)]
pub struct Asked {
    words: Vec<String>,
    kinds: Vec<String>,
    years: Option<(i32, i32)>,
}

impl Asked {
    pub fn read(s: &str) -> Asked {
        let mut out = Asked::default();
        for w in s.to_lowercase().split_whitespace() {
            if let Some(k) = w.strip_prefix("type:").filter(|k| !k.is_empty()) {
                out.kinds.push(k.to_owned());
            } else if let Some(y) = w.strip_prefix("year:").and_then(years) {
                out.years = Some(y);
            } else if !matches!(w, "type:" | "year:") {
                out.words.push(w.to_owned());
            }
        }
        out
    }

    fn fits(&self, r: &Row) -> bool {
        let i = &r.item.info;
        // A show is found as a series and as an episode, and the other way round.
        let kind = |k: &String| {
            let own = i.kind.label().to_lowercase();
            own.contains(k.as_str()) || (i.kind == Kind::Episode && ["series", "show", "tv"].iter().any(|x| x.starts_with(k.as_str()))) || (i.kind == Kind::Movie && ["movie", "film"].iter().any(|x| x.starts_with(k.as_str())))
        };
        (self.kinds.is_empty() || self.kinds.iter().any(kind))
            && self.years.is_none_or(|(a, b)| i.year.is_some_and(|y| (a..=b).contains(&y)))
            && (self.words.is_empty() || {
                let t = format!("{}\n{}", r.name, r.shown).to_lowercase();
                self.words.iter().all(|w| t.contains(w))
            })
    }
}

/// `1999`, `<2000`, `>=1990` or `1990-1999`, as the first and last year. None while it is still being typed.
fn years(s: &str) -> Option<(i32, i32)> {
    let n = |s: &str| s.parse::<i32>().ok();
    if let Some(y) = s.strip_prefix("<=").and_then(n) {
        Some((i32::MIN, y))
    } else if let Some(y) = s.strip_prefix(">=").and_then(n) {
        Some((y, i32::MAX))
    } else if let Some(y) = s.strip_prefix('<').and_then(n) {
        Some((i32::MIN, y - 1))
    } else if let Some(y) = s.strip_prefix('>').and_then(n) {
        Some((y + 1, i32::MAX))
    } else if let Some((a, b)) = s.split_once('-') {
        Some((n(a)?, n(b)?))
    } else {
        n(s).map(|y| (y, y))
    }
}

fn witty_sites(st: &Settings) {
    wmr_core::netfs::set_sites(st.sites.clone());
}

/// The new path without the folders it shares with the old one.
fn parts_from(from: &std::path::Path, to: &std::path::Path) -> String {
    let same = from.components().zip(to.components()).take_while(|(a, b)| a == b).count();
    let rest: PathBuf = to.components().skip(same).collect();
    if rest.as_os_str().is_empty() { to.file_name().unwrap_or_default().to_string_lossy().into_owned() } else { rest.to_string_lossy().into_owned() }
}

/// Opens a file or folder in the system's own way.
pub fn open(p: &std::path::Path) {
    let program = if cfg!(target_os = "macos") { "/usr/bin/open" } else if cfg!(windows) { "explorer" } else { "xdg-open" };
    if let Err(e) = wmr_core::tools::command(std::path::Path::new(program)).arg(wmr_core::tools::arg_path(p)).spawn() {
        log::failure(&format!("{} couldn't be opened", p.display()), &e.to_string());
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.tick(ctx);
    }
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.draw(ui);
    }
    fn on_exit(&mut self) {
        self.save_now();
        self.auto.end();
        log::end();
    }
}
