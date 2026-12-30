//! Runs all of it in the background: looks after the folders, decides, and does the jobs. The window holds one of these
//! and asks it for a [`View`] now and then.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use wmr_core::log;

use crate::hand::{Desk, VERSION, Worker};
use crate::office::{Counts, Job, Office, Running, State};
use crate::recipe::Hands;
use crate::store::R;
use crate::watch::{Watch, Watched};
use crate::work;

/// All the window shows of the engine at one moment.
#[derive(Debug, Clone, Default)]
pub struct View {
    pub counts: Counts,
    pub running: Vec<Job>,
    pub mode: Running,
    /// Why nothing begins, in a sentence.
    pub idle: Option<String>,
    /// By the folder's id.
    pub folders: HashMap<String, Watched>,
    /// Files that are being looked at before they are queued: done, and in all.
    pub looking: (usize, usize),
    /// Something is wrong with the engine itself, such as FFmpeg missing.
    pub problem: Option<String>,
    /// Why new files can't be named at the moment.
    pub names: Option<String>,
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    folders: Mutex<HashMap<String, Watched>>,
    problem: Mutex<Option<String>>,
    names: Mutex<Option<String>>,
    named_now: AtomicBool,
    hurry: Mutex<Vec<Option<String>>>,
    looked: AtomicUsize,
    to_look: AtomicUsize,
    busy: AtomicUsize,
}

pub struct Engine {
    pub office: Arc<Office>,
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

fn hold<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Files looked at with ffprobe at once.
fn lookers() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 6)
}

impl Engine {
    /// Opens the queue in the app's own folder. Nothing runs yet.
    pub fn open() -> R<Engine> {
        Ok(Engine::with(Office::open()?))
    }

    pub fn with(office: Office) -> Engine {
        Engine { office: Arc::new(office), shared: Arc::default(), threads: Vec::new() }
    }

    /// Finishes what a crash left, then goes on by itself until [`Engine::stop`] or until this is dropped.
    pub fn start(&mut self) {
        if !self.threads.is_empty() {
            return;
        }
        self.shared.stop.store(false, Ordering::Relaxed);
        let (o, s) = (self.office.clone(), self.shared.clone());
        self.threads.push(std::thread::spawn(move || finder(&o, &s)));
        let (o, s) = (self.office.clone(), self.shared.clone());
        self.threads.push(std::thread::spawn(move || manager(&o, &s)));
        let (o, s) = (self.office.clone(), self.shared.clone());
        self.threads.push(std::thread::spawn(move || namer(&o, &s)));
    }

    /// Ends what runs and waits for it. It goes on at the next start; a file that was halfway begins anew.
    pub fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }

    pub fn is_running(&self) -> bool {
        !self.threads.is_empty()
    }

    /// Looks through a folder now, or all of them.
    pub fn look_now(&self, folder: Option<&str>) {
        hold(&self.shared.hurry).push(folder.map(str::to_owned));
        self.shared.named_now.store(true, Ordering::Relaxed);
    }

    /// Adds files a person chose. In the background, as each has to be read. What came of them is in the queue and in
    /// [`Office::explain`].
    pub fn add(&self, files: Vec<PathBuf>) {
        let (o, s) = (self.office.clone(), self.shared.clone());
        std::thread::spawn(move || {
            let all =
                files.into_iter().map(|p| (p.clone(), o.folder("", &p).ok().flatten().unwrap_or_default())).collect();
            decide_all(&o, &s, all);
        });
    }

    pub fn view(&self) -> View {
        let o = &self.office;
        View {
            counts: o.counts().unwrap_or_default(),
            running: o.queue(Some(State::Running), 0, 100).unwrap_or_default(),
            mode: o.running().unwrap_or_default(),
            idle: o.idle_because().ok().flatten(),
            folders: hold(&self.shared.folders).clone(),
            looking: (self.shared.looked.load(Ordering::Relaxed), self.shared.to_look.load(Ordering::Relaxed)),
            problem: hold(&self.shared.problem).clone(),
            names: hold(&self.shared.names).clone(),
        }
    }

    /// Whether nothing is left that could be done now: no look, no job.
    pub fn is_idle(&self) -> bool {
        self.shared.busy.load(Ordering::Relaxed) == 0 && self.shared.to_look.load(Ordering::Relaxed) == 0
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Decides about files with several hands, and queues them by lots. Gives how many are new in the queue.
fn decide_all(o: &Office, s: &Shared, all: Vec<(PathBuf, crate::Folder)>) -> usize {
    if all.is_empty() {
        return 0;
    }
    let basis = match o.prepare() {
        Ok(b) => b,
        Err(e) => {
            *hold(&s.problem) = Some(e);
            return 0;
        }
    };
    s.to_look.fetch_add(all.len(), Ordering::Relaxed);
    let next = AtomicUsize::new(0);
    let new = AtomicUsize::new(0);
    let write = |lot: &mut Vec<_>| {
        match o.record(lot) {
            Ok(n) => drop(new.fetch_add(n, Ordering::Relaxed)),
            Err(e) => log::failure("Files couldn't be put in the conversion queue", &e),
        }
        lot.clear();
    };
    std::thread::scope(|t| {
        for _ in 0..lookers().min(all.len()) {
            t.spawn(|| {
                let mut lot = Vec::new();
                while let Some((p, f)) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if s.stop.load(Ordering::Relaxed) {
                        break;
                    }
                    if crate::places::within(p, &f.path) {
                        match o.weigh(&basis, p, f) {
                            Ok(w) => lot.push(w),
                            Err(e) => log::info(&format!("Not looked at yet: {}: {e}", p.display())),
                        }
                    }
                    s.looked.fetch_add(1, Ordering::Relaxed);
                    if lot.len() >= 200 {
                        write(&mut lot);
                    }
                }
                if !lot.is_empty() {
                    write(&mut lot);
                }
            });
        }
    });
    // Both begin anew once all is looked at.
    if s.to_look.fetch_sub(all.len(), Ordering::Relaxed) == all.len() {
        s.looked.store(0, Ordering::Relaxed);
    }
    new.into_inner()
}

/// Waits, but not longer than until the engine is to stop.
fn nap(s: &Shared, d: Duration) {
    let end = Instant::now() + d;
    while !s.stop.load(Ordering::Relaxed) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn finder(o: &Office, s: &Shared) {
    let mut w = Watch::default();
    let mut key = String::new();
    let mut folders = Vec::new();
    while !s.stop.load(Ordering::Relaxed) {
        if let (Ok(f), Ok(b)) = (o.folders(), o.prepare()) {
            if f != folders {
                w.set(&f);
                folders = f;
            }
            if b.key != key {
                key = b.key;
                w.hurry(None);
            }
            for h in std::mem::take(&mut *hold(&s.hurry)) {
                w.hurry(h.as_deref());
            }
            // Without flows there is nothing to decide, and a first look would only ask ffprobe for nothing.
            if b.flows.iter().any(|f| f.on) {
                let found = w.round(o, &key, &s.stop);
                *hold(&s.folders) = w.states();
                decide_all(o, s, found);
            }
            *hold(&s.folders) = w.states();
        }
        nap(s, Duration::from_secs(1));
    }
}

fn namer(o: &Office, s: &Shared) {
    let mut n = crate::names::Namer::default();
    while !s.stop.load(Ordering::Relaxed) {
        if o.names_on().unwrap_or(false) {
            if s.named_now.swap(false, Ordering::Relaxed) {
                n.hurry();
            }
            let st = wmr_core::settings::Settings::load();
            let mut db = if st.keep_history { wmr_core::record::Db::open().ok() } else { None };
            if let Err(e) = n.round(o, &st, &crate::names::online, db.as_mut(), &s.stop) {
                log::failure("New files couldn't be named", &e);
            }
            *hold(&s.names) = n.problem.clone();
        }
        nap(s, Duration::from_secs(2));
    }
}

fn manager(o: &Arc<Office>, s: &Arc<Shared>) {
    let mut jobs: Vec<(Hands, JoinHandle<()>)> = Vec::new();
    let mut recovered: Option<Instant> = None;
    let mut cleared: Option<Instant> = None;
    while !s.stop.load(Ordering::Relaxed) {
        if recovered.is_none_or(|t| t.elapsed() > Duration::from_secs(20)) {
            recovered = Some(Instant::now());
            if let Err(e) = o.recover() {
                log::failure("Unfinished conversions couldn't be looked at", &e);
            }
        }
        if cleared.is_none_or(|t| t.elapsed() > Duration::from_secs(1800)) {
            cleared = Some(Instant::now());
            if let Err(e) = o.clear_held() {
                log::failure("Held originals couldn't be looked at", &e);
            }
        }
        let (done, going): (Vec<_>, Vec<_>) = jobs.into_iter().partition(|(_, j)| j.is_finished());
        jobs = going;
        done.into_iter().for_each(|(_, j)| drop(j.join()));
        s.busy.store(jobs.len(), Ordering::Relaxed);
        let ready = work::ready();
        *hold(&s.problem) = ready.clone().err();
        let free = o.limits().unwrap_or_default();
        let room = |h: Hands| (free.of(h) as usize).saturating_sub(jobs.iter().filter(|(x, _)| *x == h).count());
        let mut hands = vec![Hands::VideoChip; room(Hands::VideoChip).min(1)];
        hands.extend(vec![Hands::Processor; room(Hands::Processor).min(1)]);
        let me = Worker { id: o.id.clone(), name: "This computer".into(), version: VERSION, here: true, free: hands };
        let ticket = if ready.is_ok() && !me.free.is_empty() { o.next(&me) } else { Ok(None) };
        match ticket {
            Ok(Some(t)) => {
                let (o, s2) = (o.clone(), s.clone());
                let h = t.recipe.hands;
                s.busy.fetch_add(1, Ordering::Relaxed);
                jobs.push((
                    h,
                    std::thread::spawn(move || {
                        if let Err(e) = work::do_job(&*o, &o.id, &t, &s2.stop) {
                            log::failure(&format!("Not finished: {}", t.source.path.display()), &e);
                        }
                    }),
                ));
                // Perhaps there is room for another.
                continue;
            }
            Ok(None) => {}
            Err(e) => *hold(&s.problem) = Some(e),
        }
        nap(s, Duration::from_millis(500));
    }
    jobs.into_iter().for_each(|(_, j)| drop(j.join()));
    s.busy.store(0, Ordering::Relaxed);
}

/// Goes on until nothing is left that can be done now, for the command line. `on` is asked about twice a second whether
/// to go on.
pub fn run_dry(e: &mut Engine, folders: bool, mut on: impl FnMut(&View) -> bool) -> R<()> {
    let settle = e.office.folders()?.iter().filter(|f| f.on).map(|f| f.settle).max().unwrap_or(0);
    let least = if folders { Duration::from_secs(u64::from(settle) + 3) } else { Duration::from_secs(1) };
    let begun = Instant::now();
    e.start();
    let mut quiet = 0;
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let v = e.view();
        let more = on(&v);
        if let Some(p) = &v.problem {
            e.stop();
            return Err(p.clone());
        }
        let growing = folders && v.folders.values().any(|f| f.settling > 0);
        let left = v.counts.running > 0 || (v.counts.waiting > 0 && v.idle.is_none()) || growing || !e.is_idle();
        quiet = if left || begun.elapsed() < least { 0 } else { quiet + 1 };
        if !more || quiet >= 4 {
            e.stop();
            return Ok(());
        }
    }
}

impl Office {
    /// What was decided about a file, in a sentence, if it was looked at.
    pub fn explain(&self, path: &Path) -> R<Option<String>> {
        use rusqlite::OptionalExtension;
        self.db()
            .query_row("SELECT why FROM files WHERE path=?1", [path.to_string_lossy()], |r| r.get(0))
            .optional()
            .map_err(crate::store::e)
    }

    /// Files that were looked at and what was decided, by name: for a list in the window.
    pub fn decisions(&self, folder: &str, only_acts: bool, from: u32, most: u32) -> R<Vec<(PathBuf, String, bool)>> {
        let c = self.db();
        let mut q = c
            .prepare_cached("SELECT path, why, acts FROM files WHERE folder=?1 AND (acts OR NOT ?2) ORDER BY path LIMIT ?3 OFFSET ?4")
            .map_err(crate::store::e)?;
        q.query_map(rusqlite::params![folder, only_acts, most, from], |r| {
            Ok((PathBuf::from(r.get::<_, String>(0)?), r.get(1)?, r.get(2)?))
        })
        .map_err(crate::store::e)?
        .collect::<Result<_, _>>()
        .map_err(crate::store::e)
    }
}
