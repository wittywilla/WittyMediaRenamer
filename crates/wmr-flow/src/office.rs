//! Keeps the queue: decides about files, hands out jobs, and accepts what comes back. Several of these may be open on
//! the same data at once, also in several copies of the program.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use wmr_core::{disk, netfs, text};

use crate::decide::{self, Decision, Shelf};
use crate::facts::{self, Facts, Kind};
use crate::flow::Flow;
use crate::hand::{Answer, Beat, Desk, Lease, Outcome, Source, Stage, Ticket, VERSION, Worker};
use crate::health::{Depth, Health};
use crate::hours::{self, Limits, Slot};
use crate::places;
use crate::recipe::{Hands, Recipe};
use crate::store::{self, R, e};

/// How long a job stays with a worker that says nothing.
pub const LEASE: i64 = 90;
const MINUTE: i64 = 60;

/// Where results go.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "where", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Output {
    /// Next to the original, which stays.
    #[default]
    Beside,
    /// In the original's place. The original goes to a holding folder for so many days, and then for good.
    Replace { days: u32 },
    /// In another folder, with the same folders inside. The original stays.
    Into { folder: PathBuf },
}

/// A folder that is watched, and what becomes of results from it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Folder {
    pub id: String,
    pub path: PathBuf,
    pub on: bool,
    pub output: Output,
    /// Ids of the flows for it. None: all that are on.
    pub flows: Vec<String>,
    /// Minutes between two looks at the whole of it.
    pub every: u32,
    /// Seconds a file must have stayed the same.
    pub settle: u32,
    /// Convert although nobody can say how much room is left there, as on most servers.
    pub room_unknown: bool,
}

impl Default for Folder {
    fn default() -> Folder {
        Folder {
            id: String::new(),
            path: PathBuf::new(),
            on: true,
            output: Output::Beside,
            flows: Vec::new(),
            every: 15,
            settle: 30,
            room_unknown: false,
        }
    }
}

impl Folder {
    pub fn new(path: &Path) -> Folder {
        Folder { id: crate::flow::new_id(), path: path.into(), ..Folder::default() }
    }

    pub fn problem(&self) -> Option<String> {
        if self.path.to_str().is_none() {
            return Some("The folder's name has signs that can't be read as text".into());
        }
        if !netfs::is_remote(&self.path) && !self.path.is_absolute() {
            return Some("The folder needs its whole path".into());
        }
        match &self.output {
            Output::Replace { days: 0 } => Some("Originals are held for at least one day".into()),
            Output::Into { folder }
                if folder.to_str().is_none() || (!netfs::is_remote(folder) && !folder.is_absolute()) =>
            {
                Some("The folder for results needs its whole path".into())
            }
            _ => None,
        }
    }

    pub fn replaces(&self) -> bool {
        matches!(self.output, Output::Replace { .. })
    }
}

/// How the engine works, for all folders.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    /// Jobs at once.
    pub limits: Limits,
    /// Other limits at times of the day. The first that holds is used.
    pub hours: Vec<Slot>,
    /// GB that must stay free on every disk that is written to.
    pub keep_free: f64,
    /// A job that fails is tried this many times in all.
    pub tries: u32,
    /// Files that are damaged already aren't converted.
    pub check_first: Depth,
    /// For files added by hand, outside any watched folder.
    pub by_hand: Output,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules {
            limits: Limits::default(),
            hours: Vec::new(),
            keep_free: 5.0,
            tries: 4,
            check_first: Depth::Quick,
            by_hand: Output::Beside,
        }
    }
}

impl Rules {
    pub fn problem(&self) -> Option<String> {
        if !self.keep_free.is_finite() || !(0.0..1e6).contains(&self.keep_free) {
            return Some("The room to keep free isn't a sensible number".into());
        }
        if self.by_hand == (Output::Replace { days: 0 }) {
            return Some("Originals are held for at least one day".into());
        }
        self.hours.iter().find_map(Slot::problem)
    }

    fn keep_free_bytes(&self) -> u64 {
        (self.keep_free.max(0.0) * 1e9) as u64
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Running {
    #[default]
    Yes,
    /// Nothing new begins. What runs goes on to its end.
    AfterThis,
    /// What runs is stopped as well, and begins anew later.
    No,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    Waiting,
    Running,
    Placing,
    Failed,
}

impl State {
    fn of(s: &str) -> State {
        match s {
            "running" => State::Running,
            "placing" => State::Placing,
            "failed" => State::Failed,
            _ => State::Waiting,
        }
    }
}

/// A line of the queue.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Job {
    pub id: i64,
    pub path: PathBuf,
    pub folder: String,
    pub flow: String,
    pub flow_name: String,
    /// Why it is in the queue, in a sentence.
    pub why: String,
    pub hands: Hands,
    pub priority: i32,
    pub state: State,
    pub size: u64,
    /// Bytes afterwards, about. 0 when that can't be told.
    pub expected: u64,
    pub tries: u32,
    /// Not before this moment, in seconds since 1970.
    pub after: i64,
    /// Why it waits or failed. Empty when it only waits for its turn.
    pub error: String,
    pub stage: Stage,
    /// 0 to 1, of this stage.
    pub done: f32,
    pub started: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct Counts {
    pub waiting: u64,
    pub running: u64,
    pub failed: u64,
    /// Bytes of all that waits.
    pub bytes: u64,
}

/// A file that was looked at, and what came of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Weighed {
    pub source: Source,
    pub facts: Facts,
    pub folder: String,
    pub decision: Decision,
    pub(crate) looked: String,
}

/// The rules as they were when a look began.
pub struct Basis {
    pub(crate) shelf: Shelf,
    pub(crate) flows: Vec<Flow>,
    pub(crate) key: String,
}

type RoomOf = Box<dyn Fn(&Path) -> Option<u64> + Send + Sync>;

pub struct Office {
    db: Mutex<Connection>,
    pub(crate) dir: PathBuf,
    /// This office's own name, as a worker's and as a mark that it is open.
    pub id: String,
    /// Locked as long as this office lives. The system lets go of it however the program ends.
    _open: File,
    room: RoomOf,
    /// Seconds the clock is put forward, for tests.
    ahead: AtomicI64,
    turn: AtomicU64,
    /// Jobs whose files are being put in place by this very office, which can take long on another disk.
    pub(crate) moving: Mutex<HashSet<i64>>,
    /// Told of each step while files are put in place, for tests that end the program there.
    step: Box<dyn Fn(&str) + Send + Sync>,
}

pub(crate) struct JobRow {
    pub job: Job,
    pub source: Source,
    pub facts: Facts,
    pub recipe: Recipe,
    pub worst: u64,
    pub crashes: u32,
    pub dropped: bool,
    pub lease: i64,
    pub worker: String,
    pub here: bool,
    pub until: i64,
    pub work: PathBuf,
    pub plan: String,
}

const COLS: &str = "id, path, folder, flow, flow_name, why, hands, priority, state, size, expected, tries, after, error, \
    stage, done, started, modified, print, facts, recipe, worst, crashes, dropped, lease, worker, here, until, work, plan";

fn word<T: serde::de::DeserializeOwned + Default>(s: &str) -> T {
    serde_json::from_value(serde_json::Value::String(s.into())).unwrap_or_default()
}
pub(crate) fn key<T: Serialize>(v: &T) -> String {
    serde_json::to_value(v).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
}
/// SQLite's numbers have a sign.
pub(crate) fn int(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn job_of(r: &Row<'_>) -> rusqlite::Result<Job> {
    Ok(Job {
        id: r.get(0)?,
        path: PathBuf::from(r.get::<_, String>(1)?),
        folder: r.get(2)?,
        flow: r.get(3)?,
        flow_name: r.get(4)?,
        why: r.get(5)?,
        hands: word(&r.get::<_, String>(6)?),
        priority: r.get(7)?,
        state: State::of(&r.get::<_, String>(8)?),
        size: r.get::<_, i64>(9)?.max(0) as u64,
        expected: r.get::<_, i64>(10)?.max(0) as u64,
        tries: r.get(11)?,
        after: r.get(12)?,
        error: r.get(13)?,
        stage: word(&r.get::<_, String>(14)?),
        done: r.get::<_, f64>(15)? as f32,
        started: r.get(16)?,
    })
}

/// The error is the number of a job that can't be read: one from another version.
fn row_of(r: &Row<'_>) -> rusqlite::Result<Result<JobRow, i64>> {
    let job = job_of(r)?;
    let (Ok(facts), Ok(recipe)) =
        (serde_json::from_str(&r.get::<_, String>(19)?), serde_json::from_str(&r.get::<_, String>(20)?))
    else {
        return Ok(Err(job.id));
    };
    Ok(Ok(JobRow {
        source: Source { path: job.path.clone(), size: job.size, modified: r.get(17)?, print: r.get(18)? },
        facts,
        recipe,
        worst: r.get::<_, i64>(21)?.max(0) as u64,
        crashes: r.get(22)?,
        dropped: r.get(23)?,
        lease: r.get(24)?,
        worker: r.get(25)?,
        here: r.get(26)?,
        until: r.get(27)?,
        work: PathBuf::from(r.get::<_, String>(28)?),
        plan: r.get(29)?,
        job,
    }))
}

/// Why a job can't begin.
enum Block {
    /// Later, perhaps.
    Wait(String),
    /// The file isn't there any more, or is another one.
    Gone,
    Never(String),
}

struct Ready {
    disk: String,
    need: u64,
    /// Bytes on that disk that may be used, -1 when that isn't known. Counted again as the job is given out, since
    /// another one may have begun there in between.
    free: i64,
    within: PathBuf,
}

impl Office {
    /// Opens the queue in the app's own folder for data.
    pub fn open() -> R<Office> {
        Office::at(wmr_core::settings::data_dir())
    }

    pub fn at(dir: &Path) -> R<Office> {
        std::fs::create_dir_all(dir).map_err(|e| format!("The folder for the program's data can't be used: {e}"))?;
        static N: AtomicU32 = AtomicU32::new(0);
        let id = format!(
            "{:x}-{:x}-{}",
            jiff::Timestamp::now().as_microsecond(),
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        );
        let open =
            File::create_new(lock_path(dir, &id)).map_err(|e| format!("The program's data can't be used: {e}"))?;
        open.try_lock().map_err(|e| format!("The program's data can't be locked: {e}"))?;
        let db = store::open(&dir.join(store::FILE)).inspect_err(|_| {
            let _ = std::fs::remove_file(lock_path(dir, &id));
        })?;
        Ok(Office {
            db: Mutex::new(db),
            dir: dir.into(),
            id,
            _open: open,
            room: Box::new(places::free),
            ahead: AtomicI64::new(0),
            turn: AtomicU64::new(0),
            moving: Mutex::default(),
            step: Box::new(|_| {}),
        })
    }

    /// Asks someone else how much room there is.
    #[doc(hidden)]
    pub fn with_room(mut self, room: impl Fn(&Path) -> Option<u64> + Send + Sync + 'static) -> Office {
        self.room = Box::new(room);
        self
    }

    #[doc(hidden)]
    pub fn with_steps(mut self, step: impl Fn(&str) + Send + Sync + 'static) -> Office {
        self.step = Box::new(step);
        self
    }
    pub(crate) fn step(&self, name: &str) {
        (self.step)(name);
    }

    #[doc(hidden)]
    pub fn put_clock_forward(&self, seconds: i64) {
        self.ahead.fetch_add(seconds, Ordering::Relaxed);
    }

    pub fn now(&self) -> i64 {
        crate::now() + self.ahead.load(Ordering::Relaxed)
    }

    pub(crate) fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Goes up whenever this office changed something: the window asks again only then, or now and then for what other
    /// copies did.
    pub fn turn(&self) -> u64 {
        self.turn.load(Ordering::Relaxed)
    }
    pub(crate) fn changed(&self) {
        self.turn.fetch_add(1, Ordering::Relaxed);
    }

    // ------------------------------------------------------------ what a person sets

    pub fn rules(&self) -> R<Rules> {
        Ok(store::get(&self.db(), "rules")?.unwrap_or_default())
    }

    pub fn set_rules(&self, r: &Rules) -> R<()> {
        if let Some(p) = r.problem() {
            return Err(p);
        }
        store::set(&self.db(), "rules", r)?;
        self.changed();
        Ok(())
    }

    pub fn flows(&self) -> R<Vec<Flow>> {
        store::listed(&self.db(), "flows")
    }

    /// Keeps these flows, in this order. One that can't be used may be kept, but not turned on.
    pub fn set_flows(&self, flows: &[Flow]) -> R<()> {
        let mut ids = HashSet::new();
        for f in flows {
            if f.id.is_empty() || !ids.insert(&f.id) {
                return Err("Two recipes have the same id".into());
            }
            if let Some(p) = f.problems().first().filter(|_| f.on) {
                return Err(format!("“{}” can't be turned on: {p}", f.name));
            }
        }
        store::relist(&mut self.db(), "flows", &flows.iter().map(|f| (f.id.clone(), f)).collect::<Vec<_>>())?;
        self.changed();
        Ok(())
    }

    /// A person on this computer has read the warning about a flow's own encoder options and agrees.
    pub fn agree(&self, f: &Flow) -> R<()> {
        let (k, _) = f.own_options().ok_or("This recipe has no options of its own")?;
        self.db().execute("INSERT OR IGNORE INTO agreed VALUES(?1, ?2)", params![k, self.now()]).map_err(e)?;
        self.changed();
        Ok(())
    }

    pub fn agreed(&self) -> R<HashSet<String>> {
        let c = self.db();
        let mut q = c.prepare("SELECT key FROM agreed").map_err(e)?;
        q.query_map([], |r| r.get(0)).map_err(e)?.collect::<Result<_, _>>().map_err(e)
    }

    pub fn folders(&self) -> R<Vec<Folder>> {
        store::listed(&self.db(), "folders")
    }

    pub fn set_folders(&self, all: &[Folder]) -> R<()> {
        let mut ids = HashSet::new();
        for f in all {
            if let Some(p) = f.problem() {
                return Err(p);
            }
            if f.id.is_empty() || !ids.insert(&f.id) {
                return Err("Two folders have the same id".into());
            }
        }
        let mut c = self.db();
        store::relist(&mut c, "folders", &all.iter().map(|f| (f.id.clone(), f)).collect::<Vec<_>>())?;
        // What waited for a folder that is gone waits no more.
        let ids: Vec<&String> = all.iter().map(|f| &f.id).collect();
        let j = serde_json::to_string(&ids).unwrap_or_default();
        for t in ["DELETE FROM jobs WHERE state IN ('waiting','failed') AND", "DELETE FROM files WHERE"] {
            c.execute(&format!("{t} folder<>'' AND folder NOT IN (SELECT value FROM json_each(?1))"), [&j])
                .map_err(e)?;
        }
        drop(c);
        self.changed();
        Ok(())
    }

    pub(crate) fn folder(&self, id: &str, file: &Path) -> R<Option<Folder>> {
        if id.is_empty() {
            let output = self.rules()?.by_hand;
            return Ok(Some(Folder { path: file.parent().unwrap_or(file).into(), output, ..Folder::default() }));
        }
        Ok(self.folders()?.into_iter().find(|f| f.id == id))
    }

    pub fn running(&self) -> R<Running> {
        Ok(store::get(&self.db(), "running")?.unwrap_or_default())
    }

    /// Goes on, stops after what runs now, or stops at once. It stays so until it is changed, also after a restart.
    pub fn set_running(&self, r: Running) -> R<()> {
        store::set(&self.db(), "running", &r)?;
        self.changed();
        Ok(())
    }

    // ------------------------------------------------------------ deciding

    /// Reads the flows and presets once, for a look at many files.
    pub fn prepare(&self) -> R<Basis> {
        let flows = self.flows()?;
        let mut shelf = Shelf::new(self.agreed()?);
        shelf.now = self.now();
        let mut agreed: Vec<&String> = shelf.agreed.iter().collect();
        agreed.sort();
        let on: Vec<&Flow> = flows.iter().filter(|f| f.on).collect();
        let mut j = serde_json::to_string(&(&on, agreed)).unwrap_or_default();
        // An answer about a file's age holds for a day.
        if j.contains("\"if\":\"age\"") {
            j += &(shelf.now / 86_400).to_string();
        }
        let key = crate::flow::hex(&<sha2::Sha256 as sha2::Digest>::digest(j.as_bytes())[..8]);
        Ok(Basis { shelf, flows, key })
    }

    /// Looks at a file and decides, without changing or remembering anything.
    pub fn weigh(&self, d: &Basis, path: &Path, folder: &Folder) -> R<Weighed> {
        if path.to_str().is_none() {
            return Err("Its name has signs that can't be read as text".into());
        }
        let (size, modified) = facts::stat(path).map_err(|e| e.to_string())?;
        let (facts, print) = match self.known(path, size, modified)? {
            Some(k) => k,
            None => {
                let print = places::fingerprint(path).map_err(|e| e.to_string())?;
                // One that can't be read is known too, or it would be asked about at each look.
                let blank = || Facts { path: path.into(), size, modified, ..Facts::default() };
                let f = match facts::read(path) {
                    Ok(f) => f,
                    Err(e) if e.starts_with("FFmpeg can't") => blank(),
                    Err(e) => return Err(e),
                };
                if facts::stat(path).ok() != Some((size, modified)) {
                    return Err("It is still being written".into());
                }
                (f, print)
            }
        };
        let source = Source { path: path.into(), size, modified, print };
        let mine: Vec<Flow>;
        let flows = if folder.flows.is_empty() {
            &d.flows
        } else {
            mine = d.flows.iter().filter(|f| folder.flows.contains(&f.id)).cloned().collect();
            &mine
        };
        let mut decision = decide::decide(&facts, flows, &d.shelf);
        if facts.kind == Kind::Other && facts.container.is_empty() {
            decision.why = "Left alone: FFmpeg can't read it. It may be damaged".into();
        }
        if let Some(why) = self.remembered(&source, &facts, &decision)? {
            decision.recipe = None;
            decision.expected = None;
            decision.why = why;
        }
        Ok(Weighed { source, facts, folder: folder.id.clone(), decision, looked: d.key.clone() })
    }

    fn known(&self, path: &Path, size: u64, modified: i64) -> R<Option<(Facts, String)>> {
        let c = self.db();
        let mut q =
            c.prepare_cached("SELECT facts, print FROM files WHERE path=?1 AND size=?2 AND modified=?3").map_err(e)?;
        let r: Option<(String, String)> = q
            .query_row(params![path.to_string_lossy(), int(size), modified], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .map_err(e)?;
        Ok(r.and_then(|(f, p)| Some((serde_json::from_str(&f).ok()?, p))))
    }

    /// Why a file isn't done again. By what is in it, so another name makes no difference.
    fn remembered(&self, s: &Source, f: &Facts, d: &Decision) -> R<Option<String>> {
        let Some(r) = &d.recipe else { return Ok(None) };
        let c = self.db();
        let mut q = c
            .prepare_cached("SELECT what, flow, digest, at, said, print, seconds, codec FROM marks WHERE print=?1 OR (path=?2 AND what='made')")
            .map_err(e)?;
        let mut rows = q.query(params![s.print, s.path.to_string_lossy()]).map_err(e)?;
        let codec = f.video.as_ref().map(|v| v.codec.as_str()).unwrap_or_default();
        while let Some(m) = rows.next().map_err(e)? {
            let get = |i: usize| m.get::<_, String>(i).map_err(e);
            let (what, flow, digest, said) = (get(0)?, get(1)?, get(2)?, get(4)?);
            let day = day(m.get(3).map_err(e)?);
            if get(5)? != s.print {
                // The one that was made there, changed since, as when chapters or tags were put in.
                let same = (m.get::<_, f64>(6).map_err(e)? - f.seconds).abs() < 1.5 && get(7)? == codec;
                if !same {
                    continue;
                }
            }
            let why = match what.as_str() {
                "made" if r.make.is_some() => format!("Left alone: this program made it on {day}"),
                "back" if r.make.is_some() => format!("Left alone: you had this original put back on {day}"),
                "converted" if flow == r.flow && r.make.is_some() => {
                    format!("Left alone: it was converted with “{}” on {day}", r.flow_name)
                }
                "refused" if digest == r.digest => format!("Left alone: on {day} its result wasn't kept. {said}"),
                "done" if digest == r.digest => format!("Left alone: “{}” was done for it on {day}", r.flow_name),
                _ => continue,
            };
            return Ok(Some(why));
        }
        Ok(None)
    }

    /// Writes down what was decided, and puts what is to be done in the queue. Gives how many are new there.
    pub fn record(&self, all: &[Weighed]) -> R<usize> {
        let now = self.now();
        let flows: HashMap<String, i32> = self.flows()?.into_iter().map(|f| (f.id, f.priority)).collect();
        let mut c = self.db();
        let t = c.transaction_with_behavior(TransactionBehavior::Immediate).map_err(e)?;
        let mut new = 0;
        {
            let mut file = t
                .prepare_cached(
                    "INSERT INTO files VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9) ON CONFLICT(path) DO UPDATE SET folder=excluded.folder, \
                     size=excluded.size, modified=excluded.modified, print=excluded.print, facts=excluded.facts, \
                     looked=excluded.looked, acts=excluded.acts, why=excluded.why",
                )
                .map_err(e)?;
            let mut gone =
                t.prepare_cached("DELETE FROM jobs WHERE path=?1 AND state IN ('waiting','failed')").map_err(e)?;
            // One that runs is left alone. One that failed gets another chance only when the file or the flow is another.
            let mut add = t
                .prepare_cached(
                    "INSERT INTO jobs(path, folder, size, modified, print, facts, flow, flow_name, recipe, why, hands, \
                     expected, worst, priority, added) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15) \
                     ON CONFLICT(path) DO UPDATE SET folder=excluded.folder, size=excluded.size, modified=excluded.modified, \
                     print=excluded.print, facts=excluded.facts, flow=excluded.flow, flow_name=excluded.flow_name, \
                     recipe=excluded.recipe, why=excluded.why, hands=excluded.hands, expected=excluded.expected, \
                     worst=excluded.worst, state='waiting', tries=0, crashes=0, after=0, error='', dropped=0 \
                     WHERE state IN ('waiting','failed') AND (print<>excluded.print OR recipe<>excluded.recipe OR folder<>excluded.folder)",
                )
                .map_err(e)?;
            for w in all {
                let path = w.source.path.to_string_lossy();
                let facts = serde_json::to_string(&w.facts).map_err(|e| e.to_string())?;
                let (size, modified, print) = (int(w.source.size), w.source.modified, &w.source.print);
                let d = &w.decision;
                file.execute(params![path, w.folder, size, modified, print, facts, w.looked, d.acts(), d.why])
                    .map_err(e)?;
                let Some(r) = &d.recipe else {
                    gone.execute([&path]).map_err(e)?;
                    continue;
                };
                let recipe = serde_json::to_string(r).map_err(|e| e.to_string())?;
                let x = d.expected.unwrap_or_default();
                let priority = flows.get(&r.flow).copied().unwrap_or(0);
                new += add
                    .execute(params![
                        path,
                        w.folder,
                        size,
                        modified,
                        print,
                        facts,
                        r.flow,
                        r.flow_name,
                        recipe,
                        d.why,
                        key(&r.hands),
                        int(x.after),
                        int(x.worst),
                        priority,
                        now
                    ])
                    .map_err(e)?;
            }
        }
        t.commit().map_err(e)?;
        drop(c);
        self.changed();
        Ok(new)
    }

    /// Looks at one file and queues it if a flow fits: for files a person adds by hand.
    pub fn add(&self, path: &Path) -> R<Decision> {
        let d = self.prepare()?;
        let folder = self.folder("", path)?.unwrap_or_default();
        let w = self.weigh(&d, path, &folder)?;
        self.record(std::slice::from_ref(&w))?;
        Ok(w.decision)
    }

    /// Forgets what was done with a file, so that the flows may have it again.
    pub fn forget(&self, path: &Path) -> R<()> {
        let print = places::fingerprint(path).map_err(|e| e.to_string())?;
        let p = path.to_string_lossy();
        let c = self.db();
        c.execute("DELETE FROM marks WHERE print=?1 OR (path=?2 AND what='made')", params![print, p]).map_err(e)?;
        c.execute("DELETE FROM jobs WHERE path=?1 AND state='failed'", [&p]).map_err(e)?;
        c.execute("DELETE FROM files WHERE path=?1", [&p]).map_err(e)?;
        drop(c);
        self.changed();
        Ok(())
    }

    // ------------------------------------------------------------ the queue

    /// Lines of the queue: what runs first, then by turn, failures last. What is being put in place counts as running.
    pub fn queue(&self, only: Option<State>, from: u32, most: u32) -> R<Vec<Job>> {
        let which = match only {
            None => "1",
            Some(State::Running) => "state IN ('running','placing')",
            Some(State::Waiting) => "state='waiting'",
            Some(State::Placing) => "state='placing'",
            Some(State::Failed) => "state='failed'",
        };
        // One state is in the right order already.
        let first = match only {
            None => "CASE state WHEN 'placing' THEN 0 WHEN 'running' THEN 0 WHEN 'waiting' THEN 1 ELSE 2 END,",
            Some(_) => "",
        };
        let c = self.db();
        // The numbers first, from an index, and only then the lines themselves.
        let sql = format!(
            "SELECT {COLS} FROM jobs WHERE id IN (SELECT id FROM jobs WHERE {which} ORDER BY {first} priority DESC, id LIMIT ?1 OFFSET ?2) \
             ORDER BY {first} priority DESC, id"
        );
        let mut q = c.prepare_cached(&sql).map_err(e)?;
        q.query_map(params![most, from], job_of).map_err(e)?.collect::<Result<_, _>>().map_err(e)
    }

    pub fn counts(&self) -> R<Counts> {
        let c = self.db();
        let mut q = c.prepare_cached("SELECT state, COUNT(*), SUM(size) FROM jobs GROUP BY state").map_err(e)?;
        let mut rows = q.query([]).map_err(e)?;
        let mut n = Counts::default();
        while let Some(r) = rows.next().map_err(e)? {
            let (s, k, b): (String, i64, i64) = (r.get(0).map_err(e)?, r.get(1).map_err(e)?, r.get(2).map_err(e)?);
            match State::of(&s) {
                State::Waiting => (n.waiting, n.bytes) = (k as u64, b.max(0) as u64),
                State::Failed => n.failed = k as u64,
                _ => n.running += k as u64,
            }
        }
        Ok(n)
    }

    pub fn set_priority(&self, job: i64, priority: i32) -> R<()> {
        self.db().execute("UPDATE jobs SET priority=?2 WHERE id=?1", params![job, priority]).map_err(e)?;
        self.changed();
        Ok(())
    }

    /// Takes a job out of the queue. One that runs is stopped first. The file is left alone until it or the flows change.
    pub fn remove(&self, job: i64) -> R<()> {
        let c = self.db();
        c.execute("DELETE FROM jobs WHERE id=?1 AND state IN ('waiting','failed')", [job]).map_err(e)?;
        c.execute("UPDATE jobs SET dropped=1 WHERE id=?1", [job]).map_err(e)?;
        drop(c);
        self.changed();
        Ok(())
    }

    /// Tries failed ones again: one, or all.
    pub fn retry(&self, job: Option<i64>) -> R<usize> {
        let n = self
            .db()
            .execute(
                "UPDATE jobs SET state='waiting', tries=0, crashes=0, after=0, error='' WHERE (?1 IS NULL OR id=?1) AND (state='failed' OR (state='waiting' AND error<>''))",
                [job],
            )
            .map_err(e)?;
        self.changed();
        Ok(n)
    }

    /// How many jobs may run now.
    pub fn limits(&self) -> R<Limits> {
        let r = self.rules()?;
        let (day, at) = hours::local(self.now());
        Ok(hours::limits(&r.hours, r.limits, day, at))
    }

    /// Why nothing begins, in a sentence, or nothing when all is well.
    pub fn idle_because(&self) -> R<Option<String>> {
        let l = self.limits()?;
        let n = self.counts()?;
        Ok(match self.running()? {
            _ if n.waiting == 0 || n.running > 0 => None,
            Running::AfterThis | Running::No => Some("Paused by you".into()),
            Running::Yes if l == (Limits { processor: 0, video_chip: 0 }) => {
                Some("Nothing is converted at this time of day".into())
            }
            Running::Yes => {
                let c = self.db();
                c.query_row(
                    "SELECT error FROM jobs WHERE state='waiting' AND error<>'' ORDER BY priority DESC, id LIMIT 1",
                    [],
                    |r| r.get(0),
                )
                .optional()
                .map_err(e)?
            }
        })
    }

    fn look_before(&self, j: &JobRow, folder: &Folder, rules: &Rules) -> Result<Ready, Block> {
        let p = &j.source.path;
        match facts::stat(p) {
            Ok(s) if s == (j.source.size, j.source.modified) => {}
            Ok(_) => return Err(Block::Gone),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && places::is_there(&folder.path) == Some(true) => {
                return Err(Block::Gone);
            }
            Err(_) => return Err(Block::Wait("Its folder or drive isn't there at the moment".into())),
        }
        if !places::within(p, &folder.path) {
            return Err(Block::Never("It leads out of the watched folder".into()));
        }
        // It was a file when it was looked at.
        if !disk::symlink_metadata(p).is_ok_and(|m| m.is_file()) {
            return Err(Block::Gone);
        }
        // Made anew, it would be on this computer's own disk while the drive is out.
        if let Output::Into { folder } = &folder.output
            && !disk::is_dir(folder)
        {
            return Err(Block::Wait("The folder for results or its drive isn't there at the moment".into()));
        }
        let within = match &folder.output {
            Output::Into { folder } => folder.clone(),
            _ => p.parent().unwrap_or(p).to_path_buf(),
        };
        if j.recipe.make.is_none() {
            return Ok(Ready { disk: String::new(), need: 0, free: -1, within });
        }
        // What is made for a server is made here first.
        let mut need = if j.worst > 0 { j.worst } else { j.source.size / 5 * 6 };
        need = need.saturating_add(16 << 20);
        let here = std::env::temp_dir();
        let mut at = vec![within.as_path()];
        if netfs::is_remote(&within) {
            at.push(&here);
        }
        let mut spare = -1;
        for d in at {
            let Some(free) = (self.room)(d) else {
                if folder.room_unknown {
                    continue;
                }
                return Err(Block::Wait(
                    "Nobody can say how much room is left where the result goes. Allow it for this folder to go on"
                        .into(),
                ));
            };
            let disk = places::disk_of(d);
            let taken: i64 = self
                .db()
                .query_row(
                    "SELECT COALESCE(SUM(need),0) FROM jobs WHERE state IN ('running','placing') AND disk=?1",
                    [&disk],
                    |r| r.get(0),
                )
                .map_err(|x| Block::Wait(e(x)))?;
            let stay = rules.keep_free_bytes();
            if free < need.saturating_add(taken.max(0) as u64).saturating_add(stay) {
                return Err(Block::Wait(format!(
                    "There isn't enough room: up to {} may be needed, {} is free, and {} is to stay free",
                    text::size(need),
                    text::size(free),
                    text::size(stay)
                )));
            }
            if d == within {
                spare = int(free - stay);
            }
        }
        Ok(Ready { disk: places::disk_of(&within), need, free: spare, within })
    }

    fn next_for(&self, w: &Worker, hands: Hands) -> R<Option<Ticket>> {
        let limit = self.limits()?.of(hands);
        let now = self.now();
        let rules = self.rules()?;
        let folders: HashMap<String, Folder> = self.folders()?.into_iter().map(|f| (f.id.clone(), f)).collect();
        // Read by lots, so that many that can't begin don't keep back those that can.
        loop {
            let lot: Vec<Result<JobRow, i64>> = {
                let c = self.db();
                let n: u32 = c
                    .query_row(
                        "SELECT COUNT(*) FROM jobs WHERE state IN ('running','placing') AND hands=?1",
                        [key(&hands)],
                        |r| r.get(0),
                    )
                    .map_err(e)?;
                if n >= limit {
                    return Ok(None);
                }
                let sql = format!(
                    "SELECT {COLS} FROM jobs WHERE state='waiting' AND hands=?1 AND after<=?2 ORDER BY priority DESC, id LIMIT 20"
                );
                let mut q = c.prepare_cached(&sql).map_err(e)?;
                q.query_map(params![key(&hands), now], row_of).map_err(e)?.collect::<Result<_, _>>().map_err(e)?
            };
            if lot.is_empty() {
                return Ok(None);
            }
            for j in lot {
                let j = match j {
                    Ok(j) => j,
                    Err(id) => {
                        // The next look decides about the file anew.
                        let c = self.db();
                        c.execute("DELETE FROM files WHERE path=(SELECT path FROM jobs WHERE id=?1)", [id])
                            .map_err(e)?;
                        c.execute("DELETE FROM jobs WHERE id=?1", [id]).map_err(e)?;
                        continue;
                    }
                };
                let folder = if j.job.folder.is_empty() {
                    self.folder("", &j.source.path)?
                } else {
                    folders.get(&j.job.folder).cloned()
                };
                let ready = match &folder {
                    None => Err(Block::Gone),
                    // By hand it is this file that was asked for.
                    Some(f) => self.look_before(&j, f, &rules),
                };
                match (ready, folder) {
                    (Ok(r), Some(f)) => {
                        if let Some(t) = self.lease(w, &j, &r, &f, &rules, limit, hands)? {
                            return Ok(Some(t));
                        }
                    }
                    (Err(Block::Wait(why)), _) => {
                        self.db()
                            .execute(
                                "UPDATE jobs SET after=?2, error=?3 WHERE id=?1 AND state='waiting'",
                                params![j.job.id, now + MINUTE, why],
                            )
                            .map_err(e)?;
                    }
                    (Err(Block::Never(why)), _) => {
                        self.db()
                            .execute(
                                "UPDATE jobs SET state='failed', error=?2 WHERE id=?1 AND state='waiting'",
                                params![j.job.id, why],
                            )
                            .map_err(e)?;
                    }
                    _ => {
                        // The next look finds the file anew, if it is still there.
                        let c = self.db();
                        c.execute("DELETE FROM jobs WHERE id=?1 AND state='waiting'", [j.job.id]).map_err(e)?;
                        c.execute("DELETE FROM files WHERE path=?1", [j.source.path.to_string_lossy()]).map_err(e)?;
                    }
                }
                self.changed();
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn lease(
        &self,
        w: &Worker,
        j: &JobRow,
        r: &Ready,
        f: &Folder,
        rules: &Rules,
        limit: u32,
        hands: Hands,
    ) -> R<Option<Ticket>> {
        let now = self.now();
        let number = j.lease + 1;
        let work = places::work_dir(&r.within, &places::job_name(j.job.id, number, &self.id));
        let mut c = self.db();
        // All in one go: two copies of the program can ask at the same moment.
        let t = c.transaction_with_behavior(TransactionBehavior::Immediate).map_err(e)?;
        let n = t
            .execute(
                "UPDATE jobs SET state='running', lease=?2, worker=?3, here=?4, until=?5, stage='starting', done=0, \
                 started=?6, disk=?7, need=?8, work=?9, error='', dropped=0, plan='' WHERE id=?1 AND state='waiting' AND lease=?2-1 AND \
                 (SELECT COUNT(*) FROM jobs WHERE state IN ('running','placing') AND hands=?10) < ?11 AND \
                 (?12 < 0 OR ?12 >= ?8 + (SELECT COALESCE(SUM(need),0) FROM jobs WHERE state IN ('running','placing') AND disk=?7))",
                params![
                    j.job.id, number, w.id, w.here, now + LEASE, now, r.disk, int(r.need), work.to_string_lossy(),
                    key(&hands), limit, r.free
                ],
            )
            .map_err(e)?;
        t.commit().map_err(e)?;
        drop(c);
        if n == 0 {
            return Ok(None);
        }
        self.changed();
        let keep = &j.recipe.keep;
        let least = |a: Depth| if f.replaces() { a.max(Depth::Quick) } else { a };
        let most = keep.smaller_by.map(|p| (j.source.size as f64 * (1.0 - p / 100.0)) as u64);
        Ok(Some(Ticket {
            lease: Lease { job: j.job.id, number, until: now + LEASE },
            source: j.source.clone(),
            facts: j.facts.clone(),
            recipe: j.recipe.clone(),
            work,
            check_first: rules.check_first,
            check_after: least(keep.check),
            most_bytes: most.or(keep.not_larger.then_some(j.source.size)),
        }))
    }

    /// The job with this lease, if it is still valid.
    pub(crate) fn held_by(&self, l: &Lease, worker: &str) -> R<Option<JobRow>> {
        let c = self.db();
        let sql =
            format!("SELECT {COLS} FROM jobs WHERE id=?1 AND lease=?2 AND state='running' AND (?3='' OR worker=?3)");
        let mut q = c.prepare_cached(&sql).map_err(e)?;
        Ok(q.query_row(params![l.job, l.number, worker], row_of).optional().map_err(e)?.and_then(Result::ok))
    }

    pub(crate) fn all_leased(&self) -> R<Vec<JobRow>> {
        let c = self.db();
        let sql = format!("SELECT {COLS} FROM jobs WHERE state IN ('running','placing')");
        let mut q = c.prepare_cached(&sql).map_err(e)?;
        let rows: Vec<Result<JobRow, i64>> =
            q.query_map([], row_of).map_err(e)?.collect::<Result<_, _>>().map_err(e)?;
        Ok(rows.into_iter().flatten().collect())
    }

    /// Whether whoever has a job is no longer there.
    pub(crate) fn gone(&self, worker: &str, here: bool, until: i64) -> bool {
        if !here {
            return until < self.now();
        }
        if worker == self.id {
            return false;
        }
        // A computer that slept has old times but living programs, so the lock tells and not the clock.
        let p = lock_path(&self.dir, worker);
        match File::open(&p) {
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
            Ok(f) => {
                let free = f.try_lock().is_ok();
                if free {
                    let _ = std::fs::remove_file(&p);
                }
                free
            }
        }
    }

    pub(crate) fn remember_health(&self, print: &str, path: &Path, h: &Health) -> R<()> {
        if h.depth == Depth::None {
            return Ok(());
        }
        let faults = serde_json::to_string(&h.faults).unwrap_or_default();
        self.db()
            .execute(
                "INSERT OR REPLACE INTO health VALUES(?1,?2,?3,?4,?5,?6,?7)",
                params![print, key(&h.depth), h.good(), faults, h.seconds, self.now(), path.to_string_lossy()],
            )
            .map(drop)
            .map_err(e)
    }
}

pub(crate) fn lock_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("conversions-{id}.lock"))
}

pub(crate) fn day(at: i64) -> String {
    let z = hours::zoned(at);
    z.strftime("%Y-%m-%d").to_string()
}

impl Drop for Office {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(lock_path(&self.dir, &self.id));
    }
}

impl Desk for Office {
    fn next(&self, w: &Worker) -> R<Option<Ticket>> {
        if w.version != VERSION {
            return Err("This worker has another version of the program".into());
        }
        if self.running()? != Running::Yes {
            return Ok(None);
        }
        for h in [Hands::VideoChip, Hands::Processor] {
            if w.free.contains(&h)
                && let Some(t) = self.next_for(w, h)?
            {
                return Ok(Some(t));
            }
        }
        Ok(None)
    }

    fn beat(&self, b: &Beat) -> R<Answer> {
        let stop = |why: &str| Ok(Answer::Stop { why: why.into() });
        let Some(j) = self.held_by(&b.lease, "")? else { return stop("This job was given to someone else") };
        if j.dropped {
            return stop("It was taken out of the queue");
        }
        if self.running()? == Running::No {
            return stop("Paused by you");
        }
        if j.recipe.make.is_some() {
            // What others write to the disk can't be foreseen, so it is looked at all the time.
            let least = self.rules()?.keep_free_bytes() / 2;
            if (self.room)(&j.work).is_some_and(|f| f < least) {
                return stop("The disk is nearly full");
            }
        }
        let until = self.now() + LEASE;
        self.db()
            .execute(
                "UPDATE jobs SET until=?3, stage=?4, done=?5 WHERE id=?1 AND lease=?2 AND state='running'",
                params![b.lease.job, b.lease.number, until, key(&b.stage), f64::from(b.done.clamp(0.0, 1.0))],
            )
            .map_err(e)?;
        self.changed();
        Ok(Answer::GoOn { until })
    }

    fn hand_in(&self, o: &Outcome) -> R<()> {
        self.accept(o)
    }
}
