//! Everything slow runs here, off the window's own thread, and tells the window what it found.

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
use wmr_core::subs::{self, Sub};
use wmr_core::titles::{self, Names};
use wmr_core::{log, probe, vet};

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
    Undone { id: String, back: Vec<(PathBuf, PathBuf)>, failed: Vec<(Step, String)>, batch: Box<Batch> },
    Subs(Id, Result<Vec<Sub>, String>),
    SubNote(Id, Result<String, String>),
    /// A subtitle that looks odd. It wasn't saved.
    SubDoubt(Id, String),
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
    Past(Vec<Past>, i64),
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

    pub fn plan(&mut self, items: Vec<(Id, Arc<Item>)>, st: Settings) {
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
                                    let r = if it.problem.is_empty() { job::new_path(it, st) } else { Err(it.problem.clone()) };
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
            let clashes = rename::conflicts(&steps, Action::Move).into_iter().filter_map(|(i, why)| Some((*ids.get(i)?, why))).collect();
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

    pub fn find_subs(&mut self, items: Vec<(Id, Arc<Item>)>, st: Settings, get: bool, mode: Mode) {
        self.run(Lane::Subs, move |t| {
            log::doing("finding subtitles");
            let total = items.len();
            let done = Mutex::new(0);
            share(items, 2, t, |(id, it)| {
                let langs = st.subtitle_languages.clone();
                let have = subs::have(&it.path);
                let want: Vec<String> = langs.into_iter().filter(|l| !get || !have.contains(l)).collect();
                if want.is_empty() {
                    t.say(Msg::SubNote(id, Ok("Has them already".into())));
                } else {
                    match subs::search(&st, &it.path, &it.info, &want) {
                        Ok(all) => {
                            t.say(Msg::Subs(id, Ok(all.clone())));
                            if get {
                                let mut got = Vec::new();
                                let mut bad = String::new();
                                for l in &want {
                                    match all.iter().find(|s| s.language == *l).map(|s| get_one(&st, &it, s, false)) {
                                        Some(Ok(_)) => got.push(l.to_uppercase()),
                                        Some(Err(e)) => bad = e,
                                        None => {}
                                    }
                                }
                                t.say(Msg::SubNote(
                                    id,
                                    if got.is_empty() { Err(if bad.is_empty() { "None found".into() } else { bad }) } else { Ok(format!("Got {}", got.join(", "))) },
                                ));
                                details(&it, mode, &st, &[]);
                            }
                        }
                        Err(e) => {
                            log::failure(&format!("No subtitles for {}", it.name()), &e);
                            t.say(Msg::Subs(id, Err(e)));
                        }
                    }
                }
                let mut d = done.lock().unwrap_or_else(|e| e.into_inner());
                *d += 1;
                t.say(Msg::Progress(Lane::Subs, format!("Subtitles: {} of {total}", *d), *d as f32 / total as f32));
            });
        });
    }

    pub fn get_sub(&mut self, id: Id, it: Arc<Item>, s: Sub, st: Settings, mode: Mode, anyway: bool) {
        self.run(Lane::Subs, move |t| {
            let r = get_one(&st, &it, &s, anyway);
            if let Err(e) = &r
                && e.starts_with(ODD)
            {
                t.say(Msg::SubDoubt(id, s.id.clone()));
            }
            if r.is_ok() {
                details(&it, mode, &st, &[]);
            }
            t.say(Msg::SubNote(id, r.map(|p| format!("Got {}", p.file_name().unwrap_or_default().to_string_lossy()))));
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
                        (None, n) => Ok(format!("{n} taken out")),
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
                            t.say(Msg::ChapterNote(id, save_chapters(&it.path, &sets, witty, video)));
                        }
                    }
                    None => t.say(Msg::ChapterNote(id, Err("ffprobe couldn't read this file".into()))),
                }
                let mut d = done.lock().unwrap_or_else(|e| e.into_inner());
                *d += 1;
                t.say(Msg::Progress(Lane::Chapters, format!("Chapters: {} of {total}", *d), *d as f32 / total as f32));
            });
        });
    }

    pub fn save_chapters(&mut self, list: Vec<(Id, PathBuf, Vec<Set>)>, witty: bool, video: bool) {
        self.run(Lane::Chapters, move |t| {
            let total = list.len();
            for (n, (id, p, sets)) in list.into_iter().enumerate() {
                if t.stopped() {
                    return;
                }
                t.say(Msg::Progress(Lane::Chapters, format!("Saving chapters: {} of {total}", n + 1), n as f32 / total as f32));
                t.say(Msg::ChapterNote(id, save_chapters(&p, &sets, witty, video)));
            }
        });
    }

    pub fn read_names(&mut self, id: Id, it: Arc<Item>) {
        self.run(Lane::Names, move |t| t.say(Msg::Names(id, metadata::names_there(&it.path, &it.info))));
    }

    pub fn details_again(&mut self, id: Id, it: Arc<Item>, st: Settings, orders: Arc<Vec<Order>>) {
        self.run(Lane::Other, move |t| {
            let a = About { info: &it.info, found: it.found.as_ref(), ep: it.ep.as_ref(), names: it.names.as_deref(), titles: it.titles.as_deref(), orders: &orders };
            let w = metadata::write(&it.path, &a, st.metadata, st.artwork);
            t.say(Msg::Details(id, w.problems.first().cloned()));
        });
    }

    pub fn save_names(&mut self, it: Arc<Item>, st: Settings, orders: Arc<Vec<Order>>) {
        self.run(Lane::Other, move |t| {
            let a = About { info: &it.info, found: it.found.as_ref(), ep: it.ep.as_ref(), names: it.names.as_deref(), titles: it.titles.as_deref(), orders: &orders };
            let w = metadata::write(&it.path, &a, Mode::Witty, st.artwork);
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
    match db.rows(words, 20_000).and_then(|r| Ok((r, db.count()?))) {
        Ok((r, n)) => t.say(Msg::Past(r, n)),
        Err(e) => t.say(Msg::Said(Err(e))),
    }
}

const ODD: &str = "Odd data: ";

fn get_one(st: &Settings, it: &Item, s: &Sub, anyway: bool) -> Result<PathBuf, String> {
    let to = subs::path_for(&it.path, s);
    if wmr_core::disk::exists(&to) {
        return Err("It has one already".into());
    }
    let data = subs::download(st, s)?;
    if !anyway && let Some(d) = vet::subtitle(s.source.label(), &data, None).first() {
        return Err(format!("{ODD}{}", d.what));
    }
    let to = subs::path_of(&it.path, s, &data);
    if wmr_core::disk::exists(&to) {
        return Err("It has one already".into());
    }
    wmr_core::settings::write_whole(&to, &data, false).map_err(|e| e.to_string())?;
    Ok(to)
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
