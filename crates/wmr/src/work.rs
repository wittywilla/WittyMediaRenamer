//! Everything slow runs here, off the window's own thread, and tells the window what it found.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use crate::saves::{Fate, Held, Settling};
use wmr_core::chapters::{self, Set};
use wmr_core::convert::{self, Preset};
use wmr_core::extract::{self, Part, Took};
use wmr_core::job::{self, Item, Numbering, Order2, Outcome};
use wmr_core::lookup::{self, Found, Order};
use wmr_core::metadata::{self, About, Mode};
use wmr_core::model::Kind;
use wmr_core::pace::Pacer;
use wmr_core::record::{self, Row as Past};
use wmr_core::rename::{self, Action, Batch, Step};
use wmr_core::settings::Settings;
use wmr_core::submatch::{self, Want};
use wmr_core::subs::{self, Sub};

use crate::subs_page::{Got, Slot, State};
use crate::tools_page::{Came, Way};
use wmr_core::titles::{self, Names};
use wmr_core::{extras, folder, log, probe, vet};

pub type Id = u32;

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum Lane {
    Scan,
    Match,
    Rename,
    Subs,
    Chapters,
    Convert,
    Extract,
    Names,
    Plan,
    History,
    Other,
    /// Looks at a folder for the library tools.
    Tools,
}

#[derive(Default)]
pub struct Plan {
    pub paths: Vec<(Id, Result<PathBuf, String>)>,
    pub clashes: HashMap<Id, String>,
    /// Characters in the new names that most systems can't store.
    pub odd: Vec<(Id, Vec<char>)>,
    /// All the waiting between files, and what for.
    pub wait: std::time::Duration,
}

pub enum Msg {
    Found(Vec<Item>),
    /// Folders with a `.wittymediarenamer` that the history doesn't know.
    Records(Vec<PathBuf>, usize),
    Looking(Vec<Id>),
    Matched { items: Vec<(Id, Item)>, all: Vec<Found>, orders: Option<(String, Vec<Order>)>, problem: Option<String> },
    Planned(Plan),
    Progress(Lane, String, f32),
    Renamed(Box<Result<Outcome, String>>),
    Beside(HashMap<PathBuf, u32>),
    Also(Box<Batch>),
    Undone { id: String, back: Vec<(PathBuf, PathBuf)>, failed: Vec<(Step, String)>, batch: Box<Batch> },
    /// All that was found for a file, and what was picked of it.
    Slots(Id, Vec<Sub>, Vec<Slot>),
    /// One of them again, or a new one.
    Slot(Id, Option<usize>, Slot),
    SubSaved(Id, usize, Result<subs::Kept, String>),
    SubsDone { saved: usize, failed: usize, place: Option<subs::Kept>, folder: Option<PathBuf> },
    SavedSubs(Id, Vec<submatch::Saved>),
    Tools(Box<Came>),
    /// The lines of one inside the `.wittyinfo`, for watching the video with it.
    SubLines(Id, String, Result<Vec<submatch::Line>, String>),
    SubNote(Id, Result<String, String>),
    Chapters(Id, Vec<Set>, Vec<String>),
    ChapterNote(Id, Result<String, String>),
    Convert(Id, Result<f32, String>),
    /// A new file, right or with doubts.
    Made(Id, Box<Held>),
    /// A held file was kept (or not).
    Settled(Id, bool, Result<(), String>),
    Measured(Id, u64, Result<wmr_core::estimate::Measured, String>),
    Inside(Id, Result<Vec<Part>, String>),
    Took(Took),
    /// What the witty files of a file say: the names of the work, and of the episode.
    Names(Id, (Option<Names>, Option<Names>)),
    Past(Vec<Past>, Vec<record::Deed>, i64),
    Said(Result<String, String>),
    /// The details of a renamed file were written again: what still didn't work.
    Details(Id, Option<String>),
    Parts(convert::Parts, BTreeMap<&'static str, Option<(PathBuf, String)>>),
    Token(Result<String, String>),
    Still(Id, Option<Vec<u8>>),
    Done(Lane),
}

pub struct Work {
    tx: Sender<Msg>,
    pub rx: Receiver<Msg>,
    wake: Arc<dyn Fn() + Send + Sync>,
    stops: HashMap<Lane, Arc<AtomicBool>>,
}

#[derive(Clone)]
pub struct Tell {
    tx: Sender<Msg>,
    wake: Arc<dyn Fn() + Send + Sync>,
    pub stop: Arc<AtomicBool>,
}

impl Tell {
    pub fn say(&self, m: Msg) {
        let _ = self.tx.send(m);
        (self.wake)();
    }
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// One thread's worth of each list, a few at once. A crash in one leaves the others going.
fn share<T: Send>(list: Vec<T>, threads: usize, tell: &Tell, f: impl Fn(T) + Sync) {
    let list = Mutex::new(list.into_iter());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let next = list.lock().unwrap_or_else(|e| e.into_inner()).next();
                    let Some(x) = next.filter(|_| !tell.stopped()) else { return };
                    // The report is written by the crash hook.
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(x)));
                }
            });
        }
    });
}

fn cores() -> usize {
    std::thread::available_parallelism().map_or(4, usize::from).clamp(2, 12)
}

impl Work {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Work {
        let (tx, rx) = channel();
        Work { tx, rx, wake: Arc::new(wake), stops: HashMap::new() }
    }

    pub fn tell(&self) -> Tell {
        Tell { tx: self.tx.clone(), wake: self.wake.clone(), stop: Arc::default() }
    }

    /// Runs something in a lane. The lane is free again when `Done` comes, even after a crash.
    pub fn run(&mut self, lane: Lane, f: impl FnOnce(&Tell) + Send + 'static) {
        let t = self.tell();
        self.stops.insert(lane, t.stop.clone());
        let spawned = std::thread::Builder::new().name(format!("{lane:?}")).stack_size(8 << 20).spawn({
            let t = t.clone();
            move || {
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&t))).is_err() {
                    t.say(Msg::Said(Err("A part of the program crashed. Your files are safe, and a report is in the log folder".into())));
                }
                t.say(Msg::Done(lane));
            }
        });
        if let Err(e) = spawned {
            t.say(Msg::Said(Err(format!("The system wouldn't start this job ({e})"))));
            t.say(Msg::Done(lane));
        }
    }

    pub fn stop(&self, lane: Lane) {
        if let Some(s) = self.stops.get(&lane) {
            s.store(true, Ordering::Relaxed);
        }
    }

    pub fn scan(&mut self, roots: Vec<PathBuf>, hint: Option<Kind>, st: &Settings) {
        let history = st.keep_history;
        self.run(Lane::Scan, move |t| {
            log::doing("looking through folders");
            let mut paths = Vec::new();
            let mut last = std::time::Instant::now();
            let records = job::scan(&roots, &t.stop, |p| {
                paths.push(p);
                if last.elapsed().as_millis() > 150 {
                    last = std::time::Instant::now();
                    t.say(Msg::Progress(Lane::Scan, format!("{} files found", paths.len()), 0.0));
                }
            });
            let total = paths.len().max(1);
            let mut done = 0;
            // In order, a block at a time, each block read by all cores at once.
            for block in paths.chunks(1024) {
                if t.stopped() {
                    break;
                }
                let per = block.len().div_ceil(cores());
                let items: Vec<Item> = std::thread::scope(|s| {
                    let hs: Vec<_> = block
                        .chunks(per)
                        .map(|c| (c, s.spawn(move || c.iter().map(|p| Item::new(p.clone(), hint)).collect::<Vec<_>>())))
                        .collect();
                    hs.into_iter()
                        .flat_map(|(c, h)| {
                            h.join().unwrap_or_else(|_| {
                                // One name crashed its reader: the others are read alone.
                                c.iter()
                                    .map(|p| {
                                        std::panic::catch_unwind(|| Item::new(p.clone(), hint))
                                            .unwrap_or_else(|_| Item { path: p.clone(), problem: "This name couldn't be read".into(), ..Item::default() })
                                    })
                                    .collect()
                            })
                        })
                        .collect()
                });
                done += block.len();
                t.say(Msg::Found(items));
                t.say(Msg::Progress(Lane::Scan, format!("{done} of {total} names read"), done as f32 / total as f32));
            }
            if history && !records.is_empty() {
                let db = record::Db::open();
                let mut n = 0;
                let new: Vec<PathBuf> = records
                    .into_iter()
                    .filter(|d| match (record::batches_in(d), &db) {
                        (Ok(b), Ok(db)) if !db.knows(&b).unwrap_or(true) => {
                            n += b.iter().map(|b| b.steps.len()).sum::<usize>();
                            true
                        }
                        (Err(e), _) => {
                            log::failure(&format!("{} couldn't be read", d.join(record::FILE).display()), &e);
                            false
                        }
                        _ => false,
                    })
                    .collect();
                if !new.is_empty() {
                    t.say(Msg::Records(new, n));
                }
            }
        });
    }

    pub fn import(&mut self, dirs: Vec<PathBuf>) {
        self.run(Lane::History, move |t| {
            let r = record::Db::open().and_then(|mut db| {
                let mut n = 0;
                for d in &dirs {
                    n += db.import(record::batches_in(d)?)?;
                }
                past(t, &db, "");
                Ok(format!("{n} earlier renames added to the history"))
            });
            t.say(Msg::Said(r));
        });
    }

    /// Looks files up, one question for all episodes of a show.
    pub fn find(&mut self, items: Vec<(Id, Arc<Item>)>, st: Settings, numbering: HashMap<String, Numbering>) {
        self.run(Lane::Match, move |t| {
            log::doing("looking titles up");
            let mut groups: BTreeMap<String, Vec<(Id, Arc<Item>)>> = BTreeMap::new();
            for (id, it) in items {
                let k = if it.read.kind == Kind::Game { format!("game|{id}") } else { job::lookup_key(&it.read) };
                groups.entry(k).or_default().push((id, it));
            }
            // The order people see: the first file of each first.
            let mut groups: Vec<_> = groups.into_values().collect();
            groups.sort_by_key(|g| g[0].0);
            let total: usize = groups.iter().map(Vec::len).sum();
            let done = Mutex::new(0usize);
            share(groups, 6, t, |g| {
                t.say(Msg::Looking(g.iter().map(|(i, _)| *i).collect()));
                one_group(t, &g, &st, &numbering);
                let mut d = done.lock().unwrap_or_else(|e| e.into_inner());
                *d += g.len();
                t.say(Msg::Progress(Lane::Match, format!("{} of {total} looked up", *d), *d as f32 / total as f32));
            });
        });
    }

    /// Gives a chosen title to files.
    pub fn choose(&mut self, items: Vec<(Id, Arc<Item>)>, f: Found, st: Settings, numbering: Numbering) {
        self.run(Lane::Other, move |t| {
            let r = lookup::details(&st, &f).and_then(|mut f| {
                let orders = if f.kind.is_series() { lookup::orders(&st, &f)? } else { Vec::new() };
                titles::episodes(&st, &mut f, &orders);
                Ok((f, orders))
            });
            match r {
                Ok((f, orders)) => {
                    let items = items
                        .into_iter()
                        .map(|(id, it)| {
                            let mut it = (*it).clone();
                            job::take(&mut it, &f, &orders, &numbering);
                            it.info.confidence = it.info.confidence.max(if it.problem.is_empty() { 99 } else { 0 });
                            (id, it)
                        })
                        .collect();
                    t.say(Msg::Matched { items, all: Vec::new(), orders: Some((job::show_key(&f), orders)), problem: None });
                }
                Err(e) => t.say(Msg::Said(Err(e))),
            }
        });
    }

    pub fn search(&mut self, id: Id, it: Arc<Item>, words: String, st: Settings) {
        self.run(Lane::Other, move |t| {
            let mut info = it.read.clone();
            info.title = words;
            info.alt_title.clear();
            info.ids.clear();
            let (all, problem) = match lookup::search(&st, &info) {
                Ok(a) if a.is_empty() => (a, Some("Nothing was found with those words".into())),
                Ok(a) => (a, None),
                Err(e) => (Vec::new(), Some(e)),
            };
            t.say(Msg::Matched { items: vec![(id, (*it).clone())], all, orders: None, problem });
        });
    }

    pub fn plan(&mut self, items: Vec<(Id, Arc<Item>)>, st: Settings, action: Action) {
        self.run(Lane::Plan, move |t| {
            let per = items.len().div_ceil(cores()).max(1);
            let paths: Vec<(Id, Result<PathBuf, String>)> = std::thread::scope(|s| {
                let hs: Vec<_> = items
                    .chunks(per)
                    .map(|c| {
                        let st = &st;
                        s.spawn(move || {
                            c.iter()
                                .map(|(id, it)| {
                                    let r = if it.problem.is_empty() { job::path_for(it, st, action) } else { Err(it.problem.clone()) };
                                    (*id, r)
                                })
                                .collect::<Vec<_>>()
                        })
                    })
                    .collect();
                hs.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
            });
            let mut ids = Vec::new();
            let mut steps = Vec::new();
            for ((id, r), (_, it)) in paths.iter().zip(&items) {
                if let (Ok(to), true) = (r, it.picked) {
                    ids.push(*id);
                    steps.push(Step { from: it.path.clone(), to: to.clone(), info: None });
                }
            }
            let clashes = rename::conflicts(&steps, action).into_iter().filter_map(|(i, why)| Some((*ids.get(i)?, why))).collect();
            let odd = items.iter().map(|(id, it)| (*id, job::odd(it, &st))).filter(|(_, o)| !o.is_empty()).collect();
            let moves: Vec<&Step> = steps.iter().filter(|s| s.from != s.to).collect();
            let wait = moves.first().map(|s| Pacer::new(&st).pace(&s.from).total(moves.len())).unwrap_or_default();
            t.say(Msg::Planned(Plan { paths, clashes, odd, wait }));
        });
    }

    pub fn rename(&mut self, items: Vec<(Item, PathBuf)>, st: Settings, what: Order2, orders: HashMap<String, Vec<Order>>) {
        self.run(Lane::Rename, move |t| {
            log::doing("renaming files");
            log::info(&format!("Renaming {} files ({}, details: {})", items.len(), what.action.label(), what.metadata.label()));
            let mut db = if st.keep_history { crate::cli::history(&st) } else { None };
            let mut last = std::time::Instant::now();
            let r = job::run(&items, &st, what, &orders, db.as_mut(), |w, i, n| {
                if last.elapsed().as_millis() > 60 || i == 0 {
                    last = std::time::Instant::now();
                    t.say(Msg::Progress(Lane::Rename, format!("{w}: {i} of {n}"), i as f32 / n.max(1) as f32));
                }
                !t.stopped()
            });
            match &r {
                Ok(o) => {
                    log::info(&format!("{} files renamed, {} not. Batch {}", o.batch.steps.len(), o.failed.len(), o.batch.id));
                    for (s, e) in &o.failed {
                        log::failure(&format!("Not renamed: {}", s.from.display()), &format!("{e}\nTo: {}", s.to.display()));
                    }
                    o.notes.iter().for_each(|n| log::failure("A detail was left out", n));
                }
                Err(e) => log::failure("The rename didn't start", e),
            }
            t.say(Msg::Renamed(Box::new(r)));
            log::doing("");
        });
    }

    pub fn undo(&mut self, id: String, held: Option<Batch>, st: Settings) {
        self.run(Lane::Rename, move |t| {
            log::doing("putting names back");
            t.say(Msg::Progress(Lane::Rename, "Putting names back".into(), 0.0));
            let mut db = if st.keep_history { crate::cli::history(&st) } else { None };
            let kept = db.as_ref().and_then(|d| d.batch(&id).ok().flatten()).or(held);
            let Some(mut b) = kept else {
                t.say(Msg::Said(Err("That batch isn't in the history any more".into())));
                return;
            };
            let all = b.steps.clone();
            let failed = job::undo(&mut b, &st, db.as_mut());
            for (s, e) in &failed {
                log::failure(&format!("Not put back: {}", s.from.display()), e);
            }
            let not: std::collections::HashSet<&PathBuf> = failed.iter().map(|(s, _)| &s.from).collect();
            let back = all.iter().filter(|s| !not.contains(&s.to)).map(|s| (s.to.clone(), s.from.clone())).collect();
            if let Some(d) = &db {
                past(t, d, "");
            }
            t.say(Msg::Undone { id, back, failed, batch: Box::new(b) });
            log::doing("");
        });
    }

    /// What is beside a batch's files before more is saved for them.
    pub fn beside(&mut self, b: Batch) {
        self.run(Lane::Rename, move |t| t.say(Msg::Beside(wmr_core::rename::beside(&b))));
    }

    /// What was saved since belongs to the batch, so that Undo takes it away too.
    pub fn also_made(&mut self, mut b: Batch, before: HashMap<PathBuf, u32>, st: Settings) {
        self.run(Lane::Rename, move |t| {
            wmr_core::rename::also_made(&mut b, &before);
            if st.keep_history && let Some(mut db) = crate::cli::history(&st) && let Err(e) = db.save(&b) {
                log::failure("The history wasn't told what was saved after the names", &e);
            }
            t.say(Msg::Also(Box::new(b)));
        });
    }

    pub fn clear_past(&mut self) {
        self.run(Lane::History, move |t| {
            let r = record::Db::open().and_then(|mut db| {
                db.clear()?;
                past(t, &db, "");
                Ok("The history is empty now".to_owned())
            });
            t.say(Msg::Said(r));
        });
    }

    pub fn past(&mut self, words: String) {
        self.run(Lane::History, move |t| match record::Db::open() {
            Ok(db) => past(t, &db, &words),
            Err(e) => t.say(Msg::Said(Err(e))),
        });
    }

    /// What each video has, and the best match for what is missing. It is fetched and looked at, not saved.
    pub fn find_subs(&mut self, items: Vec<(Id, Arc<Item>)>, st: Settings) {
        self.run(Lane::Subs, move |t| {
            log::doing("finding subtitles");
            let total = items.len();
            let done = Mutex::new(0);
            let wants = st.subtitle_wants();
            share(items, 2, t, |(id, it)| {
                let has = submatch::has(&it.path);
                let there = |w: &Want| has.iter().find(|h| h.want == *w).map(|h| h.place);
                let mut langs: Vec<String> = wants.iter().filter(|w| there(w).is_none()).map(|w| w.language.clone()).collect();
                langs.dedup();
                let found = if langs.is_empty() { Ok(Vec::new()) } else { subs::search(&st, &it.path, &it.info, &langs) };
                let length = if found.as_ref().is_ok_and(|f| !f.is_empty()) { wmr_core::probe::duration(&it.path) } else { None };
                let slots = wants.iter().map(|w| {
                    let state = match (there(w), &found) {
                        (Some(p), _) => State::Has(p),
                        (_, Err(e)) => State::Missing(format!("Couldn't search: {e}")),
                        (None, Ok(all)) => fetch(&st, w, submatch::pick(w, all, &stem(&it), &it.info), length),
                    };
                    Slot::new(w.clone(), state)
                });
                let slots: Vec<Slot> = slots.collect();
                if let Err(e) = &found {
                    log::failure(&format!("No subtitles for {}", it.name()), e);
                }
                t.say(Msg::Slots(id, found.unwrap_or_default(), slots));
                let mut d = done.lock().unwrap_or_else(|e| e.into_inner());
                *d += 1;
                t.say(Msg::Progress(Lane::Subs, format!("{} of {total} files", *d), *d as f32 / total as f32));
            });
        });
    }

    /// The next best, after one was turned down.
    pub fn another_sub(&mut self, id: Id, n: usize, it: Arc<Item>, s: Slot, all: Vec<Sub>, st: Settings) {
        self.run(Lane::Subs, move |t| {
            let p = submatch::pick_after(&s.want, &all, &stem(&it), &it.info, &s.not);
            let state = fetch(&st, &s.want, p, wmr_core::probe::duration(&it.path));
            t.say(Msg::Slot(id, Some(n), Slot { not: s.not, ..Slot::new(s.want, state) }));
        });
    }

    /// One chosen by hand, to be looked at before it is saved.
    pub fn get_sub(&mut self, id: Id, it: Arc<Item>, sub: Sub, st: Settings) {
        self.run(Lane::Subs, move |t| {
            let w = Want { language: sub.language.clone(), kind: submatch::Type::of(&sub) };
            let p = submatch::Pick { sub, sure: true, why: "Chosen by you" };
            let state = fetch(&st, &w, Some(p), wmr_core::probe::duration(&it.path));
            t.say(Msg::Slot(id, None, Slot { another: true, ..Slot::new(w, state) }));
        });
    }

    pub fn save_subs(&mut self, jobs: Vec<SaveSub>, st: Settings, mode: Mode) {
        self.run(Lane::Subs, move |t| {
            let total = jobs.len();
            let (mut saved, mut failed, mut place, mut folder) = (0, 0, None, None);
            let mut did = Vec::new();
            for (n, j) in jobs.iter().enumerate() {
                if t.stopped() {
                    break;
                }
                t.say(Msg::Progress(Lane::Subs, format!("Saving {} of {total}", n + 1), n as f32 / total as f32));
                let r = subs::keep_as(&j.item.path, &j.sub, &j.data, mode, &j.set);
                match &r {
                    Ok(p) => {
                        saved += 1;
                        did.push(j.item.name());
                        place = Some(*p);
                        folder = folder.or_else(|| j.item.path.parent().map(PathBuf::from));
                    }
                    Err(e) => {
                        failed += 1;
                        log::failure(&format!("A subtitle of {} wasn't saved", j.item.name()), e);
                    }
                }
                t.say(Msg::SubSaved(j.id, j.slot, r));
                // Its other details go with it once the title is known.
                if jobs.get(n + 1).is_none_or(|next| next.id != j.id) && j.item.found.is_some() {
                    details(&j.item, mode, &st, &[]);
                }
            }
            tell_deed(&st, &format!("{} saved", crate::subs_page::subtitles(saved)), &did);
            t.say(Msg::SubsDone { saved, failed, place, folder });
        });
    }

    pub fn tools_read(&mut self, root: PathBuf) {
        self.run(Lane::Tools, move |t| {
            log::doing("looking at a folder for the library tools");
            let tell = |c: Came| t.say(Msg::Tools(Box::new(c)));
            let say = |n: usize| {
                if n % 20 == 1 {
                    t.say(Msg::Progress(Lane::Tools, format!("{n} folders looked at"), 0.0));
                }
                !t.stopped()
            };
            let r = folder::scan(&root, say);
            let bad = r.is_err();
            tell(Came::Owners(r));
            if !bad {
                let mut sets = Vec::new();
                for d in extras::titles_in(&root) {
                    if t.stopped() {
                        break;
                    }
                    match extras::find(&d) {
                        Ok(s) => sets.push(s),
                        Err(e) => log::failure(&format!("The extras in {} weren't read", d.display()), &e),
                    }
                }
                tell(Came::Sets(Ok(sets)));
            }
            log::doing("");
        });
    }

    pub fn tools_numbers(&mut self, dir: PathBuf, title: String, year: Option<i32>, st: Settings) {
        self.run(Lane::Tools, move |t| t.say(Msg::Tools(Box::new(Came::Numbers(dir, extras::ask(&st, &title, year))))));
    }

    /// Files that are replaced or not needed any more go into the app's own folder, as a batch that can be put back.
    pub fn tools_run(&mut self, jobs: Vec<(folder::Owner, Vec<folder::Go>)>, way: Way, clear: bool, st: Settings) {
        self.run(Lane::Rename, move |t| {
            log::doing("packing or unpacking files");
            let aside = RefCell::new(Batch { action: Action::Move, ..Batch::default() });
            let home = wmr_core::settings::data_dir().join("set-aside");
            let pacer = Pacer::new(&st);
            let bin = |p: &std::path::Path| {
                let n = aside.borrow().steps.len();
                let id = aside.borrow().id.clone();
                let day = if id.is_empty() { jiff::Timestamp::now().strftime("%Y-%m-%d-%H%M%S").to_string() } else { id };
                // Many videos have a file of the same name: each has a folder of its own.
                let to = home.join(&day).join(n.to_string()).join(p.file_name().unwrap_or_default());
                let (b, bad) = rename::apply(&[Step { from: p.to_path_buf(), to, info: None }], Action::Move, &pacer, |_, _| true)?;
                if let Some((_, e)) = bad.into_iter().next() {
                    rename::settle(&b);
                    return Err(e);
                }
                rename::settle(&b);
                let mut a = aside.borrow_mut();
                if a.id.is_empty() {
                    (a.id, a.when) = (day, b.when);
                }
                a.steps.extend(b.steps);
                Ok(())
            };
            let (mut items, mut bad) = (0, Vec::new());
            let mut done = Vec::new();
            for (n, (o, go)) in jobs.iter().enumerate() {
                if t.stopped() {
                    break;
                }
                t.say(Msg::Progress(Lane::Rename, o.name(), n as f32 / jobs.len() as f32));
                let out = || o.things.iter().zip(go).filter(|(_, g)| **g == folder::Go::Unpack).map(|(x, _)| &x.file);
                let (did, b) = folder::carry_out(o, go, clear, &bin);
                items += did;
                if did > 0 {
                    done.push(o.name());
                }
                if b.is_empty() {
                    aside.borrow_mut().made.extend(out().filter_map(|p| rename::Made::of(p)));
                }
                b.iter().for_each(|e| log::failure("Not packed or unpacked", e));
                bad.extend(b);
            }
            let mut batch = aside.into_inner();
            if batch.id.is_empty() && !batch.made.is_empty() {
                let now = jiff::Timestamp::now();
                (batch.id, batch.when) = (now.strftime("%Y-%m-%d-%H%M%S").to_string(), now.to_string());
            }
            let kept = (!batch.id.is_empty()).then(|| Box::new(batch));
            // With files set aside it is among the renames already, with its Undo.
            if kept.as_ref().is_none_or(|b| b.steps.is_empty()) {
                let what = match way {
                    Way::Pack => "Packed into .wittyinfo files",
                    Way::Unpack => "Taken out of .wittyinfo files",
                    Way::Both => "Kept both, up to date",
                };
                tell_deed(&st, &format!("{what}: {items} item{}", if items == 1 { "" } else { "s" }), &done);
            }
            remember(&st, kept.as_deref(), &mut bad);
            t.say(Msg::Tools(Box::new(Came::Done { way, items, bad, batch: kept })));
            log::doing("");
        });
    }

    pub fn gaps_ask(&mut self, list: Vec<extras::Set>, st: Settings) {
        self.run(Lane::Tools, move |t| {
            log::doing("looking for missing episodes");
            for (n, s) in list.iter().enumerate() {
                if t.stopped() {
                    break;
                }
                t.say(Msg::Progress(Lane::Tools, s.title.clone(), n as f32 / list.len() as f32));
                let r = crate::tools_page::check(s, &st);
                if let Err(e) = &r {
                    log::failure(&format!("What is missing from {} isn't known", s.title), e);
                }
                t.say(Msg::Tools(Box::new(Came::Gaps(s.dir.clone(), r))));
            }
            log::doing("");
        });
    }

    pub fn gaps_keep(&mut self, jobs: Vec<(extras::Set, String, Vec<wmr_core::gaps::Season>)>) {
        self.run(Lane::Rename, move |t| {
            let (mut did, mut bad) = (Vec::new(), Vec::new());
            for (s, key, all) in jobs {
                match wmr_core::gaps::keep(&s, &key, &all) {
                    Ok(_) => did.push(s.dir),
                    Err(e) => bad.push(format!("{}: {e}", s.title)),
                }
            }
            t.say(Msg::Tools(Box::new(Came::GapsKept(did, bad))));
        });
    }

    pub fn gaps_unwanted(&mut self, s: extras::Set, all: std::collections::BTreeSet<(u32, u32)>) {
        self.run(Lane::Rename, move |t| t.say(Msg::Tools(Box::new(Came::Unwanted(wmr_core::gaps::keep_unwanted(&s, &all).map(drop))))));
    }

    pub fn tools_list(&mut self, s: extras::Set) {
        self.run(Lane::Rename, move |t| {
            let r = extras::list(&s).map(drop);
            let s = found_again(s);
            t.say(Msg::Tools(Box::new(Came::Listed(Box::new(s), r))));
        });
    }

    pub fn tools_sort(&mut self, mut s: extras::Set, steps: Vec<Step>, st: Settings) {
        self.run(Lane::Rename, move |t| {
            log::doing("sorting extras into folders");
            let on = |i: usize, n: usize| {
                t.say(Msg::Progress(Lane::Rename, format!("{i} of {n}"), i as f32 / n.max(1) as f32));
                !t.stopped()
            };
            let (n, mut bad, batch) = match rename::apply(&steps, Action::Move, &Pacer::new(&st), on) {
                Ok((b, bad)) => {
                    let bad: Vec<String> = bad.iter().map(|(s, e)| format!("{}: {e}", s.from.display())).collect();
                    extras::moved(&mut s, &b.steps);
                    (b.steps.len(), bad, Some(Box::new(b)))
                }
                Err(e) => (0, vec![e], None),
            };
            remember(&st, batch.as_deref(), &mut bad);
            if let Some(b) = &batch {
                rename::settle(b);
            }
            if let Err(e) = extras::list(&s) {
                bad.push(e);
            }
            bad.iter().for_each(|e| log::failure("An extra wasn't sorted", e));
            let s = found_again(s);
            t.say(Msg::Tools(Box::new(Came::Sorted { set: Box::new(s), n, bad, batch })));
            log::doing("");
        });
    }

    pub fn saved_subs(&mut self, id: Id, path: PathBuf) {
        self.run(Lane::Names, move |t| t.say(Msg::SavedSubs(id, submatch::saved(&path))));
    }

    pub fn saved_lines(&mut self, id: Id, path: PathBuf, file: String) {
        self.run(Lane::Names, move |t| {
            let l = submatch::read_saved(&path, &file).map(|s| submatch::lines(&s, 20_000));
            t.say(Msg::SubLines(id, file, l));
        });
    }

    pub fn adjust_sub(&mut self, id: Id, path: PathBuf, file: String, timing: submatch::Timing, first: bool, look: Option<submatch::Look>) {
        self.run(Lane::Subs, move |t| {
            t.say(Msg::Said(submatch::adjust(&path, &file, timing, first, look.as_ref()).map(|()| "The subtitle's changes are saved inside the .wittyinfo file".into())));
            t.say(Msg::SavedSubs(id, submatch::saved(&path)));
        });
    }

    /// Text tracks out of the videos, or loose subtitles nearby given their video's name.
    pub fn local_subs(&mut self, items: Vec<(Id, Arc<Item>)>, st: Settings, pair: bool) {
        self.run(Lane::Subs, move |t| {
            let mut videos: HashMap<PathBuf, usize> = HashMap::new();
            for (_, it) in &items {
                *videos.entry(it.path.parent().unwrap_or(&it.path).to_path_buf()).or_default() += 1;
            }
            let total = items.len();
            let mut steps: Vec<Step> = Vec::new();
            for (n, (id, it)) in items.iter().enumerate() {
                if t.stopped() {
                    return;
                }
                t.say(Msg::Progress(Lane::Subs, format!("{} of {total}", n + 1), n as f32 / total as f32));
                if pair {
                    let alone = videos.get(it.path.parent().unwrap_or(&it.path)) == Some(&1);
                    let p = subs::pair(&it.path, &it.info, alone);
                    t.say(Msg::SubNote(*id, if p.is_empty() { Err("None nearby".into()) } else { Ok(format!("{} paired", p.len())) }));
                    steps.extend(p.into_iter().filter(|(f, _)| !steps.iter().any(|s| s.from == *f)).map(|(from, to)| Step { from, to, info: None }).collect::<Vec<_>>());
                } else {
                    let l = &st.subtitle_languages;
                    // Pictures of text stay: "Extract" takes those.
                    let fits = |p: &Part| {
                        p.what == extract::What::Subtitle
                            && ["srt", "ass", "vtt"].contains(&p.ext.as_str())
                            && (l.is_empty() || l.contains(&p.language) || p.language == "und")
                    };
                    let r = extract::look(&it.path).and_then(|v| extract::take(&it.path, &v.into_iter().filter(fits).collect::<Vec<_>>(), &t.stop));
                    t.say(Msg::SubNote(*id, r.and_then(|v| match (v.failed.first(), v.made.len()) {
                        (Some(e), _) => Err(e.clone()),
                        (None, 0) => Err("No new text tracks".into()),
                        (None, n) => Ok(format!("{n} copied out")),
                    })));
                }
            }
            if !steps.is_empty() {
                // Through the same careful way as any rename, so it can be put back.
                match rename::apply(&steps, Action::Move, &Pacer::new(&st), |_, _| true) {
                    Ok((b, bad)) => {
                        if let Some(mut db) = crate::cli::history(&st) {
                            let _ = db.save(&b);
                        }
                        if st.record_files {
                            record::write_files(&b);
                        }
                        rename::settle(&b);
                        t.say(Msg::Said(if bad.is_empty() { Ok(format!("{} subtitles named after their videos", b.steps.len())) } else { Err(format!("{} subtitles couldn't be renamed: {}", bad.len(), bad[0].1)) }));
                    }
                    Err(e) => t.say(Msg::Said(Err(e))),
                }
            }
        });
    }

    pub fn find_chapters(&mut self, items: Vec<(Id, Arc<Item>)>, st: Settings, save: Option<(bool, bool)>) {
        self.run(Lane::Chapters, move |t| {
            log::doing("finding chapters");
            let total = items.len();
            let done = Mutex::new(0);
            let did = Mutex::new(Vec::new());
            share(items, 3, t, |(id, it)| {
                match probe::ffprobe(&it.path) {
                    Some(p) => {
                        let mut sets = chapters::local(&it.path, Some(&p));
                        let (more, problems) = chapters::online(&st, &it.path, &it.info, it.found.as_ref(), &p);
                        sets.extend(more);
                        t.say(Msg::Chapters(id, sets.clone(), problems));
                        if let Some((witty, video)) = save.filter(|_| sets.iter().any(fits)) {
                            // Without a person looking, only lists that are known to fit.
                            sets.retain(fits);
                            let r = save_chapters(&it.path, &sets, witty, video);
                            if r.is_ok() {
                                did.lock().unwrap_or_else(|e| e.into_inner()).push(it.name());
                            }
                            t.say(Msg::ChapterNote(id, r));
                        }
                    }
                    None => t.say(Msg::ChapterNote(id, Err("ffprobe couldn't read this file".into()))),
                }
                let mut d = done.lock().unwrap_or_else(|e| e.into_inner());
                *d += 1;
                t.say(Msg::Progress(Lane::Chapters, format!("Chapters: {} of {total}", *d), *d as f32 / total as f32));
            });
            let did = did.into_inner().unwrap_or_else(|e| e.into_inner());
            tell_deed(&st, &format!("Chapters saved for {}", crate::bars::files(did.len())), &did);
        });
    }

    pub fn save_chapters(&mut self, list: Vec<(Id, PathBuf, Vec<Set>)>, witty: bool, video: bool, st: Settings) {
        self.run(Lane::Chapters, move |t| {
            let total = list.len();
            let mut did = Vec::new();
            for (n, (id, p, sets)) in list.into_iter().enumerate() {
                if t.stopped() {
                    break;
                }
                t.say(Msg::Progress(Lane::Chapters, format!("Saving chapters: {} of {total}", n + 1), n as f32 / total as f32));
                let r = save_chapters(&p, &sets, witty, video);
                if r.is_ok() {
                    did.push(p.file_name().unwrap_or_default().to_string_lossy().into_owned());
                }
                t.say(Msg::ChapterNote(id, r));
            }
            tell_deed(&st, &format!("Chapters saved for {}", crate::bars::files(did.len())), &did);
        });
    }

    pub fn read_names(&mut self, id: Id, it: Arc<Item>) {
        self.run(Lane::Names, move |t| t.say(Msg::Names(id, metadata::names_there(&it.path, &it.info))));
    }

    pub fn details_again(&mut self, id: Id, it: Arc<Item>, st: Settings, orders: Arc<Vec<Order>>) {
        self.run(Lane::Other, move |t| {
            let a = About { info: &it.info, found: it.found.as_ref(), ep: it.ep.as_ref(), names: it.names.as_deref(), titles: it.titles.as_deref(), orders: &orders };
            let w = metadata::write(&it.path, &a, st.metadata, st.want());
            t.say(Msg::Details(id, w.problems.first().cloned()));
        });
    }

    pub fn save_names(&mut self, it: Arc<Item>, st: Settings, orders: Arc<Vec<Order>>) {
        self.run(Lane::Other, move |t| {
            let a = About { info: &it.info, found: it.found.as_ref(), ep: it.ep.as_ref(), names: it.names.as_deref(), titles: it.titles.as_deref(), orders: &orders };
            let w = metadata::write(&it.path, &a, Mode::Witty, st.want());
            t.say(Msg::Said(match w.problems.first() {
                Some(e) => Err(e.clone()),
                None => Ok(format!("The names of {} are saved", it.info.title)),
            }));
        });
    }

    pub fn look_inside(&mut self, items: Vec<(Id, Arc<Item>)>) {
        self.run(Lane::Extract, move |t| {
            log::doing("looking inside files");
            let total = items.len();
            let done = Mutex::new(0);
            share(items, 4, t, |(id, it)| {
                t.say(Msg::Inside(id, extract::look(&it.path).map_err(|e| format!("{}: {e}", it.name()))));
                let mut d = done.lock().unwrap_or_else(|e| e.into_inner());
                *d += 1;
                t.say(Msg::Progress(Lane::Extract, format!("Looked inside {} of {total}", *d), *d as f32 / total as f32));
            });
        });
    }

    pub fn take_out(&mut self, items: Vec<(Id, Arc<Item>, Vec<Part>)>) {
        self.run(Lane::Extract, move |t| {
            log::doing("taking parts out of files");
            let total = items.len();
            for (n, (_, it, parts)) in items.into_iter().enumerate() {
                t.say(Msg::Progress(Lane::Extract, format!("Taking out: {} of {total}", n + 1), n as f32 / total as f32));
                let r = extract::take(&it.path, &parts, &t.stop);
                let took = r.unwrap_or_else(|e| Took { failed: vec![format!("{}: {e}", it.name())], ..Took::default() });
                for f in took.failed.iter().filter(|f| !f.ends_with("Stopped")) {
                    log::failure(&format!("Not taken out of {}", it.path.display()), f);
                }
                t.say(Msg::Took(took));
                if t.stopped() {
                    return;
                }
            }
        });
    }

    pub fn convert(&mut self, items: Vec<(Id, Arc<Item>)>, p: Preset, st: Settings, mode: Mode) {
        self.run(Lane::Convert, move |t| convert_all(t, items, &p, &st, mode));
    }

    /// Keeps held files, deletes them, or makes better ones in their place.
    pub fn settle(&mut self, list: Settling, fate: Fate, st: Settings, mode: Mode) {
        type Turn = (Preset, Vec<(Id, Arc<Item>)>);
        let mut again: Vec<Turn> = Vec::new();
        if fate == Fate::Again {
            for (id, it, h) in &list {
                let Some(p) = wmr_core::estimate::gentler(&h.preset) else { continue };
                match again.iter_mut().find(|a| a.0 == p) {
                    Some(a) => a.1.push((*id, it.clone())),
                    None => again.push((p, vec![(*id, it.clone())])),
                }
            }
        }
        self.run(Lane::Convert, move |t| {
            log::doing("settling held files");
            let mut gone = Vec::new();
            for (id, it, h) in list {
                let keep = fate == Fate::Keep;
                let r = if keep { convert::keep(&h.made, &h.out) } else { convert::discard(&h.made) };
                match &r {
                    Ok(()) => log::info(&format!("{} {}", if keep { "Kept although it looked wrong:" } else { "Deleted, as it was held back:" }, h.made.path.display())),
                    Err(e) => log::failure(&format!("A held file stayed: {}", h.made.path.display()), e),
                }
                if keep && r.is_ok() {
                    details(&Item { path: h.out, ..(*it).clone() }, mode, &st, &[]);
                }
                if r.is_ok() {
                    gone.push(id);
                }
                t.say(Msg::Settled(id, keep, r));
            }
            for (p, mut items) in again {
                // One whose held file is still there keeps waiting.
                items.retain(|(id, _)| gone.contains(id));
                convert_all(t, items, &p, &st, mode);
            }
        });
    }

    /// What files hold, to tell how small they get. Quietly: nothing waits for it.
    pub fn measure(&self, list: Vec<(Id, PathBuf, u64)>) {
        let t = self.tell();
        std::thread::spawn(move || {
            let there = wmr_core::tools::find("ffprobe").is_some();
            for (id, p, size) in list {
                t.say(Msg::Measured(id, size, if there { wmr_core::estimate::measure(&p) } else { Err("FFmpeg wasn't found. Preferences, Tools says how to add it".into()) }));
            }
        });
    }

    pub fn tools(&mut self) {
        self.run(Lane::Other, |t| {
            let of = ["ffmpeg", "ffprobe", "HandBrakeCLI"].into_iter().map(|n| (n, wmr_core::tools::find(n).map(|p| (p, wmr_core::tools::version(n).unwrap_or_default())))).collect();
            t.say(Msg::Parts(convert::ffmpeg_parts(), of));
        });
    }

    pub fn sign_in(&mut self, key: String, user: String, password: String) {
        self.run(Lane::Other, move |t| t.say(Msg::Token(subs::sign_in(&key, &user, &password))));
    }

    pub fn still(&self, id: Id, path: PathBuf, at: f64) {
        let t = self.tell();
        std::thread::spawn(move || t.say(Msg::Still(id, convert::frame(&path, at, 640).ok())));
    }
}

fn convert_all(t: &Tell, items: Vec<(Id, Arc<Item>)>, p: &Preset, st: &Settings, mode: Mode) {
    log::doing("converting");
    let total = items.len();
    let dir = Some(st.convert_output.trim()).filter(|d| !d.is_empty()).map(PathBuf::from);
    for (n, (id, it)) in items.into_iter().enumerate() {
        if t.stopped() {
            t.say(Msg::Convert(id, Err("Stopped".into())));
            continue;
        }
        let out = convert::output(&it.path, dir.as_deref(), p);
        let mut last = std::time::Instant::now();
        let r = convert::run(&it.path, &out, p, &t.stop, |f| {
            if last.elapsed().as_millis() > 120 {
                last = std::time::Instant::now();
                t.say(Msg::Convert(id, Ok(f)));
                t.say(Msg::Progress(Lane::Convert, format!("Converting {} of {total}", n + 1), (n as f32 + f) / total as f32));
            }
        });
        let held = |made: &convert::Made| Box::new(Held { made: made.clone(), out: out.clone(), preset: p.clone() });
        match r {
            Ok(made) if !made.doubts.is_empty() => {
                let why = made.doubts.join(". ");
                log::failure(
                    &format!("Converted, but held back: {}", it.path.display()),
                    &format!("{why}\nHeld as: {}\nPreset: {} {:?}", made.path.display(), p.name, p.args),
                );
                t.say(Msg::Made(id, held(&made)));
            }
            Ok(new) => {
                log::info(&format!("Converted {} to {} with “{}”", it.path.display(), out.display(), p.name));
                t.say(Msg::Made(id, held(&new)));
                details(&Item { path: out, ..(*it).clone() }, mode, st, &[]);
            }
            Err(e) => {
                if e != "Stopped" {
                    log::failure(&format!("Not converted: {}", it.path.display()), &format!("{e}\nPreset: {} {:?}", p.name, p.args));
                }
                t.say(Msg::Convert(id, Err(e)));
            }
        }
    }
}

fn one_group(t: &Tell, g: &[(Id, Arc<Item>)], st: &Settings, numbering: &HashMap<String, Numbering>) {
    let first = &g[0].1;
    // What the streams say fills what the names leave out.
    let read = |it: &Item| {
        let mut it = it.clone();
        let video = matches!(it.read.kind, Kind::Movie | Kind::Episode | Kind::Anime);
        if st.read_streams && video && it.read.resolution.is_empty() && it.size > 0 && let Some(v) = probe::ffprobe(&it.path) {
            probe::fill_from_streams(&mut it.read, &v);
            it.info = it.read.clone();
        }
        it
    };
    let same = |problem: Option<String>, all: Vec<Found>| Msg::Matched { items: g.iter().map(|(i, it)| (*i, read(it))).collect(), all, orders: None, problem };
    match job::find(st, &first.path, &first.read) {
        Ok((all, Some(mut best))) => {
            let orders = if best.kind.is_series() { lookup::orders(st, &best) } else { Ok(Vec::new()) };
            match orders {
                Ok(orders) => {
                    titles::episodes(st, &mut best, &orders);
                    let key = job::show_key(&best);
                    let n = numbering.get(&key).cloned().unwrap_or_default();
                    let items = g
                        .iter()
                        .map(|(i, it)| {
                            let mut it = read(it);
                            job::take(&mut it, &best, &orders, &n);
                            (*i, it)
                        })
                        .collect();
                    t.say(Msg::Matched { items, all, orders: Some((key, orders)), problem: None });
                }
                Err(e) => {
                    log::failure(&format!("The episodes of {} couldn't be read", best.title), &e);
                    t.say(same(Some(e), all));
                }
            }
        }
        Ok((all, None)) => {
            let why = if all.is_empty() { "Not found" } else { "Choose which one it is" };
            t.say(same(Some(why.into()), all));
        }
        Err(e) => {
            log::failure(&format!("{} couldn't be looked up", first.read.title), &e);
            t.say(same(Some(e), Vec::new()));
        }
    }
}

fn past(t: &Tell, db: &record::Db, words: &str) {
    match db.rows(words, 20_000).and_then(|r| Ok((r, db.deeds(words, 5000)?, db.count()?))) {
        Ok((r, d, n)) => t.say(Msg::Past(r, d, n)),
        Err(e) => t.say(Msg::Said(Err(e))),
    }
}

fn stem(it: &Item) -> String {
    it.path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// Fetches what was picked and looks for what is wrong with it.
fn fetch(st: &Settings, want: &Want, pick: Option<submatch::Pick>, length: Option<f64>) -> State {
    let Some(pick) = pick else { return State::Missing("None was found".into()) };
    match subs::download(st, &pick.sub) {
        Err(e) => State::Missing(format!("One was found, but it couldn't be fetched: {e}")),
        Ok(data) => {
            let text = subs::to_utf8(&data);
            let mut doubts: Vec<String> = vet::subtitle(pick.sub.source.label(), &data, length).into_iter().map(|d| d.what).collect();
            if !submatch::letters_fit(&want.language, &text) {
                doubts.push(format!("The text doesn't look like {}", wmr_core::lang::name(&want.language)));
            }
            State::Got(Got { pick, lines: Arc::new(submatch::lines(&text, 20_000)), data: Arc::new(data), doubts })
        }
    }
}

/// A subtitle to save, with what a person set about it.
pub struct SaveSub {
    pub id: Id,
    pub slot: usize,
    pub item: Arc<Item>,
    pub sub: Sub,
    pub data: Arc<Vec<u8>>,
    pub set: subs::Set,
}

/// So that the history can put it back.
/// Read from the disk again. The numbers that were offered online stay known, or a special that waits for its number
/// would be taken for any other extra.
fn found_again(old: extras::Set) -> extras::Set {
    let Ok(mut s) = extras::find(&old.dir) else { return old };
    for x in s.extras.iter_mut().filter(|x| x.numbers.is_empty()) {
        if let Some(o) = old.extras.iter().find(|o| o.file == x.file) {
            x.numbers = o.numbers.clone();
        }
    }
    s
}

/// Told in the history, besides renames.
fn tell_deed(st: &Settings, what: &str, files: &[String]) {
    if !files.is_empty()
        && let Some(mut db) = crate::cli::history(st)
        && let Err(e) = db.tell(what, files)
    {
        log::failure("The history wasn't told what was done", &e);
    }
}

fn remember(st: &Settings, b: Option<&Batch>, bad: &mut Vec<String>) {
    if let Some(b) = b.filter(|b| !b.steps.is_empty())
        && st.keep_history
        && let Some(mut db) = crate::cli::history(st)
        && let Err(e) = db.save(b)
    {
        bad.push(e);
    }
}

fn details(it: &Item, mode: Mode, st: &Settings, orders: &[Order]) {
    if mode != Mode::None {
        let w = metadata::write(&it.path, &About { info: &it.info, found: it.found.as_ref(), ep: it.ep.as_ref(), names: it.names.as_deref(), titles: it.titles.as_deref(), orders }, mode, st.artwork);
        w.problems.iter().for_each(|p| log::failure(&format!("A detail of {} was left out", it.name()), p));
    }
}

/// Known to be for this copy of the video, with nothing odd in it.
fn fits(s: &Set) -> bool {
    s.fit != chapters::Fit::Title && vet::chapters(s, None).is_empty()
}

fn save_chapters(p: &std::path::Path, sets: &[Set], witty: bool, video: bool) -> Result<String, String> {
    let mut did = Vec::new();
    // The video first: that changes its fingerprint, which the Witty file keeps.
    if video {
        chapters::embed(p, sets)?;
        did.push("the video");
    }
    if witty {
        chapters::save_witty(p, sets, true)?;
        did.push(".wittyinfo");
    }
    Ok(format!("Saved in {}", did.join(" and ")))
}
