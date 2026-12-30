//! Finds new and changed files in watched folders. A regular look at the whole folder finds everything; on this
//! computer's own disks the system also tells at once when something changes.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use wmr_core::pace::Place;
use wmr_core::{job, netfs};

use crate::facts;
use crate::office::{Folder, Office};
use crate::places;
use crate::store::{R, e};

/// How a watched folder is doing.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Watched {
    /// Media files in it at the last look.
    pub files: usize,
    /// Files that are still growing or came just now.
    pub settling: usize,
    /// When it was last looked through, in seconds since 1970.
    pub last: i64,
    /// The system tells of changes at once. Otherwise only the regular look finds them.
    pub notices: bool,
    pub problem: Option<String>,
}

struct Settling {
    size: u64,
    modified: i64,
    since: Instant,
}

struct One {
    folder: Folder,
    due: Instant,
    settling: HashMap<PathBuf, Settling>,
    told: Option<(RecommendedWatcher, Receiver<notify::Result<notify::Event>>)>,
    state: Watched,
}

/// Looks after all watched folders. It belongs to one thread, which calls [`Watch::round`] about once a second.
#[derive(Default)]
pub struct Watch {
    all: Vec<One>,
}

/// Files that are ready to be decided about, with the folder they were found in.
pub type Found = Vec<(PathBuf, Folder)>;

/// Whether the system can tell of changes there. For anything on a network it can't be relied on.
pub(crate) fn is_near(p: &Path) -> bool {
    !netfs::is_remote(p) && !matches!(Place::of(p), Place::Mounted | Place::Smb | Place::Nfs)
}

fn listen(p: &Path) -> Option<(RecommendedWatcher, Receiver<notify::Result<notify::Event>>)> {
    let (tell, told) = channel();
    let mut w = notify::recommended_watcher(tell).ok()?;
    w.watch(p, RecursiveMode::Recursive).ok()?;
    Some((w, told))
}

impl Watch {
    /// Takes over what a person set. Folders that stayed the same go on as they were.
    pub fn set(&mut self, folders: &[Folder]) {
        let mut old: HashMap<String, One> = self.all.drain(..).map(|o| (o.folder.id.clone(), o)).collect();
        for f in folders.iter().filter(|f| f.on) {
            let one = match old.remove(&f.id) {
                Some(mut o) if o.folder.path == f.path => {
                    if o.folder != *f {
                        o.due = Instant::now();
                    }
                    o.folder = f.clone();
                    o
                }
                _ => One {
                    folder: f.clone(),
                    due: Instant::now(),
                    settling: HashMap::new(),
                    told: None,
                    state: Watched::default(),
                },
            };
            self.all.push(one);
        }
    }

    /// Looks through a folder at the next round. No id: all.
    pub fn hurry(&mut self, id: Option<&str>) {
        for o in self.all.iter_mut().filter(|o| id.is_none_or(|i| i == o.folder.id)) {
            o.due = Instant::now();
        }
    }

    pub fn states(&self) -> HashMap<String, Watched> {
        self.all.iter().map(|o| (o.folder.id.clone(), o.state.clone())).collect()
    }

    /// Does what is due, and gives the files that stayed the same for long enough. `rules` is [`crate::office::Basis`]'s
    /// key: with another one, files that were decided about before come again.
    pub fn round(&mut self, office: &Office, rules: &str, stop: &AtomicBool) -> Found {
        let mut out = Vec::new();
        for o in &mut self.all {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            o.hear();
            if o.due <= Instant::now() {
                o.look(office, rules, stop);
            }
            out.extend(o.settled().into_iter().map(|p| (p, o.folder.clone())));
            o.state.settling = o.settling.len();
        }
        out
    }
}

impl One {
    /// What the system said since the last time.
    fn hear(&mut self) {
        let Some((_, told)) = &self.told else { return };
        let mut paths = HashSet::new();
        let mut all = false;
        // So that a flood of notices doesn't hold everything up: after that many a look at the whole is quicker.
        for ev in told.try_iter().take(20_000) {
            match ev {
                Ok(ev) if ev.need_rescan() => all = true,
                Ok(ev) if matches!(ev.kind, notify::EventKind::Access(_)) => {}
                Ok(ev) => paths.extend(ev.paths),
                Err(_) => all = true,
            }
        }
        if all || paths.len() > 5_000 {
            self.due = Instant::now();
            return;
        }
        for p in paths {
            // Our own unfinished files, and anything else that is hidden.
            let Ok(rest) = p.strip_prefix(&self.folder.path) else {
                // Some systems tell the real path of a folder that was chosen through a link.
                self.due = self.due.min(Instant::now() + Duration::from_secs(2));
                continue;
            };
            if rest.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')) {
                continue;
            }
            match std::fs::symlink_metadata(&p) {
                Ok(m) if m.is_dir() => self.due = self.due.min(Instant::now() + Duration::from_secs(2)),
                Ok(m) if m.is_file() && facts::may_convert(&p) && !wmr_core::detect::is_extra(&p) => self.notice(p),
                _ => {}
            }
        }
    }

    fn notice(&mut self, p: PathBuf) {
        let Ok((size, modified)) = facts::stat(&p) else { return };
        let s = self.settling.entry(p).or_insert(Settling { size, modified, since: Instant::now() });
        if (s.size, s.modified) != (size, modified) {
            *s = Settling { size, modified, since: Instant::now() };
        }
    }

    fn look(&mut self, office: &Office, rules: &str, stop: &AtomicBool) {
        let every = Duration::from_secs(u64::from(self.folder.every.max(1)) * 60);
        self.due = Instant::now() + every;
        let root = &self.folder.path;
        if places::is_there(root) != Some(true) || wmr_core::disk::read_dir(root).is_err() {
            // Nothing is forgotten: the drive may only be unplugged.
            self.state.problem = Some("This folder isn't there at the moment, or can't be opened".into());
            self.told = None;
            self.due = Instant::now() + every.min(Duration::from_secs(60));
            return;
        }
        self.state.problem = None;
        if self.told.is_none() && is_near(root) {
            self.told = listen(root);
        }
        self.state.notices = self.told.is_some();
        // A chosen folder may itself be a link. Those further in aren't followed.
        let real =
            if netfs::is_remote(root) { root.clone() } else { std::fs::canonicalize(root).unwrap_or(root.clone()) };
        let known = office.looked(&self.folder.id).unwrap_or_default();
        let mut here = HashSet::new();
        let mut new = Vec::new();
        job::scan(std::slice::from_ref(&real), stop, |p| {
            if !facts::may_convert(&p) {
                return;
            }
            let p = match p.strip_prefix(&real) {
                Ok(rest) if real != *root => root.join(rest),
                _ => p,
            };
            let Ok(now) = facts::stat(&p) else { return };
            if known.get(&p).is_none_or(|(size, modified, by)| (*size, *modified) != now || by != rules) {
                new.push(p.clone());
            }
            here.insert(p);
        });
        if stop.load(Ordering::Relaxed) {
            return;
        }
        for p in new {
            // Decided about before and unchanged since: only the flows are others, so there is nothing to wait for.
            let steady = known.get(&p).is_some_and(|(s, m, _)| facts::stat(&p).is_ok_and(|n| n == (*s, *m)));
            self.notice(p.clone());
            if steady && let Some(s) = self.settling.get_mut(&p) {
                s.since = Instant::now().checked_sub(Duration::from_secs(self.folder.settle.into())).unwrap_or(s.since);
            }
        }
        self.state.files = here.len();
        self.state.last = office.now();
        // One folder that couldn't be read looks as if it were empty. So few are forgotten only when the rest is there.
        let gone: Vec<&PathBuf> = known.keys().filter(|p| !here.contains(*p)).collect();
        if !here.is_empty() {
            let gone: Vec<&PathBuf> = gone.into_iter().filter(|p| places::is_there(p) == Some(false)).collect();
            let _ = office.forget_gone(&gone);
        }
    }

    fn settled(&mut self) -> Vec<PathBuf> {
        let wait = Duration::from_secs(self.folder.settle.into());
        let ripe: Vec<PathBuf> =
            self.settling.iter().filter(|(_, s)| s.since.elapsed() >= wait).map(|(p, _)| p.clone()).collect();
        let mut out = Vec::new();
        for p in ripe {
            let Some(s) = self.settling.get_mut(&p) else { continue };
            match facts::stat(&p) {
                Ok(n) if n == (s.size, s.modified) => {
                    self.settling.remove(&p);
                    out.push(p);
                }
                // It still grows, so the wait begins anew.
                Ok((size, modified)) => *s = Settling { size, modified, since: Instant::now() },
                Err(_) => drop(self.settling.remove(&p)),
            }
        }
        out.sort_by_cached_key(|p| job::natural(&p.to_string_lossy()));
        out
    }
}

type Known = HashMap<PathBuf, (u64, i64, String)>;

impl Office {
    /// What is known of the files in a folder: size, time, and by which rules they were decided about.
    fn looked(&self, folder: &str) -> R<Known> {
        let c = self.db();
        let mut q = c.prepare_cached("SELECT path, size, modified, looked FROM files WHERE folder=?1").map_err(e)?;
        q.query_map([folder], |r| {
            let size = r.get::<_, i64>(1)?.max(0) as u64;
            Ok((PathBuf::from(r.get::<_, String>(0)?), (size, r.get(2)?, r.get(3)?)))
        })
        .map_err(e)?
        .collect::<Result<_, _>>()
        .map_err(e)
    }

    fn forget_gone(&self, gone: &[&PathBuf]) -> R<()> {
        if gone.is_empty() {
            return Ok(());
        }
        let mut c = self.db();
        let t = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(e)?;
        for p in gone {
            let p = p.to_string_lossy();
            t.execute("DELETE FROM files WHERE path=?1", [&p]).map_err(e)?;
            t.execute("DELETE FROM jobs WHERE path=?1 AND state IN ('waiting','failed')", [&p]).map_err(e)?;
        }
        t.commit().map_err(e)?;
        drop(c);
        self.changed();
        Ok(())
    }
}
