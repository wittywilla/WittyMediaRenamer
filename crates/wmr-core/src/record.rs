//! What was renamed, kept two ways, each of which can be turned off: a `.wittymediarenamer` file in the folder, which
//! goes where the files go, and a database beside the app.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::disk as fs;
use crate::model::Info;
use crate::rename::{Action, Batch, Made, Step};

pub const FILE: &str = ".wittymediarenamer";
const MOST: u64 = 64 << 20;

/// One rename, as a folder's file has it. Paths are from that folder, so it still holds after the folder is moved.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Entry {
    pub batch: String,
    pub when: String,
    pub action: Action,
    /// The file's very first name, when it has been renamed more than once.
    pub original_name: String,
    pub old_name: String,
    /// Where it was.
    pub old_path: String,
    pub new_name: String,
    /// Shows that this copy of the program wrote the line. Only then is `old_path` believed.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub seal: String,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "known_only")]
    pub metadata: Option<Info>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub format: String,
    pub version: u32,
    pub about: String,
    pub renames: Vec<Entry>,
}

fn name(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// A path as seen from a folder, with `/`. One on another drive stays whole.
fn from_dir(dir: &Path, p: &Path) -> String {
    let (a, b): (Vec<Component>, Vec<Component>) = (dir.components().collect(), p.components().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    // Nothing in common but the root: another disk.
    if same < 2 {
        return p.to_string_lossy().into_owned();
    }
    let up = std::iter::repeat_n("..".to_owned(), a.len() - same);
    up.chain(b[same..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned())).collect::<Vec<_>>().join("/")
}

fn to_full(dir: &Path, rel: &str) -> PathBuf {
    let mut out = dir.to_path_buf();
    let p = Path::new(rel);
    if p.is_absolute() || witty_netfs::is_remote(p) {
        return p.to_path_buf();
    }
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(n) => out.push(n),
            _ => {}
        }
    }
    out
}

/// A number only this copy of the program knows, kept with its settings.
fn secret() -> &'static [u8] {
    static SECRET: OnceLock<Vec<u8>> = OnceLock::new();
    SECRET.get_or_init(|| {
        let p = crate::settings::data_dir().join("record-key");
        let there = || std::fs::read(&p).ok().filter(|b| b.len() == 32);
        there().unwrap_or_else(|| {
            let mut b = vec![0; 32];
            if getrandom::fill(&mut b).is_err() {
                return Vec::new();
            }
            // Not kept, it holds for as long as the program runs.
            let _ = crate::settings::write_whole(&p, &b, true);
            there().unwrap_or(b)
        })
    })
}

/// HMAC-SHA256 over what an undo goes by.
fn seal(e: &Entry) -> String {
    let key = secret();
    if key.is_empty() {
        return String::new();
    }
    let pad = |x: u8| (0..64).map(|i| key.get(i).copied().unwrap_or(0) ^ x).collect::<Vec<u8>>();
    let mut inner = Sha256::new();
    inner.update(pad(0x36));
    for part in [&e.batch, &json(&e.action), &e.old_path, &e.new_name] {
        inner.update((part.len() as u64).to_le_bytes());
        inner.update(part.as_bytes());
    }
    let mut outer = Sha256::new();
    outer.update(pad(0x5c));
    outer.update(inner.finalize());
    outer.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Where an undo puts a file. A line someone else wrote only gives it its old name, in the folder it is in: otherwise
/// a downloaded folder could have its files put anywhere, such as among the programs that start with the computer.
fn old_place(dir: &Path, e: &Entry) -> Option<PathBuf> {
    if !e.seal.is_empty() && e.seal == seal(e) {
        return Some(to_full(dir, &e.old_path));
    }
    let old = e.old_path.rsplit(['/', '\\']).next()?;
    let ext = |n: &str| n.rsplit_once('.').map(|(_, x)| x.to_lowercase());
    let fine = !old.is_empty()
        && !old.starts_with('.')
        && !old.contains(char::is_control)
        && !(cfg!(windows) && old.contains(':'))
        && ext(old) == ext(&e.new_name);
    fine.then(|| dir.join(old))
}

pub fn read(dir: &Path) -> Result<Record, String> {
    let p = dir.join(FILE);
    let size = fs::metadata(&p).map_err(|e| e.to_string())?.len();
    if size > MOST {
        return Err("it is too large".into());
    }
    let r: Record = serde_json::from_slice(&fs::read(&p).map_err(|e| e.to_string())?)
        .map_err(|e| format!("it can't be read ({e})"))?;
    if r.format != "wittymediarenamer" {
        return Err("it isn't one of this program's files".into());
    }
    if r.version > 1 {
        return Err("a newer version of this program wrote it".into());
    }
    Ok(r)
}

/// A record as it is written. A very long one is packed tighter, and then keeps only the names, which are enough to put
/// everything back: one that is too long couldn't be read again.
fn text(mut r: Record) -> Result<Vec<u8>, String> {
    r.format = "wittymediarenamer".into();
    r.version = 1;
    r.about = "What WittyMediaRenamer renamed in this folder. Open the folder in it to put names back.".into();
    let fits = |j: &Vec<u8>| j.len() as u64 <= MOST;
    let say = |e: serde_json::Error| e.to_string();
    let mut json = serde_json::to_vec_pretty(&r).map_err(say)?;
    if !fits(&json) {
        json = serde_json::to_vec(&r).map_err(say)?;
    }
    if !fits(&json) {
        r.renames.iter_mut().for_each(|e| e.metadata = None);
        json = serde_json::to_vec(&r).map_err(say)?;
    }
    if fits(&json) { Ok(json) } else { Err("it would be too large".into()) }
}

/// Only what is known of a file: the rest would be most of the record.
fn known_only<S: serde::Serializer>(i: &Option<Info>, s: S) -> Result<S::Ok, S::Error> {
    use serde_json::Value;
    let mut v = serde_json::to_value(i).map_err(serde::ser::Error::custom)?;
    if let Some(m) = v.as_object_mut() {
        m.retain(|k, v| {
            k == "kind"
                || !match v {
                    Value::Null => true,
                    Value::Bool(b) => !*b,
                    Value::Number(n) => n.as_u64() == Some(0) && k == "confidence",
                    Value::String(s) => s.is_empty(),
                    Value::Array(a) => a.is_empty(),
                    Value::Object(o) => o.is_empty(),
                }
        });
    }
    v.serialize(s)
}

/// Two copies of the program may work in one folder: each waits for the other's turn with the record files to end. A
/// disk without locks has no turns, and one that hangs isn't waited for forever.
struct Turn(#[allow(dead_code)] Option<std::fs::File>);

fn turn() -> Turn {
    let p = crate::settings::data_dir().join("records.lock");
    let Ok(f) = std::fs::File::options().create(true).truncate(false).write(true).open(p) else { return Turn(None) };
    for _ in 0..600 {
        match f.try_lock() {
            Err(std::fs::TryLockError::WouldBlock) => std::thread::sleep(std::time::Duration::from_millis(50)),
            _ => break,
        }
    }
    Turn(Some(f))
}

/// A folder's file while it is worked on.
struct Page {
    lines: Vec<Option<Entry>>,
    /// Earlier batches' lines by the name a file has now.
    earlier: HashMap<String, usize>,
    /// This batch's own, when it was written before.
    own: HashMap<String, usize>,
    changed: bool,
}

impl Page {
    /// One that can't be read is set aside, not lost.
    fn open(dir: &Path, batch: &str) -> Result<Page, String> {
        let r = match read(dir) {
            Ok(r) => r,
            Err(_) if fs::symlink_metadata(dir.join(FILE)).is_err() => Record::default(),
            Err(e) => {
                set_aside(&dir.join(FILE)).map_err(|x| format!("{}: {e}, and {x}", dir.join(FILE).display()))?;
                Record::default()
            }
        };
        let (mut earlier, mut own) = (HashMap::new(), HashMap::new());
        for (i, e) in r.renames.iter().enumerate() {
            let names = if e.batch == batch { &mut own } else { &mut earlier };
            names.entry(e.new_name.clone()).or_insert(i);
        }
        Ok(Page { lines: r.renames.into_iter().map(Some).collect(), earlier, own, changed: false })
    }

    fn close(self) -> Record {
        Record { renames: self.lines.into_iter().flatten().collect(), ..Record::default() }
    }
}

/// Gives a damaged file another name, never one that is taken.
fn set_aside(p: &Path) -> std::io::Result<()> {
    let to = (0..1000)
        .map(|n| {
            let mut s = p.as_os_str().to_owned();
            s.push(if n == 0 { ".unreadable".to_owned() } else { format!(".unreadable-{n}") });
            PathBuf::from(s)
        })
        .find(|p| fs::symlink_metadata(p).is_err());
    fs::rename(p, to.ok_or(std::io::ErrorKind::AlreadyExists)?)
}

/// Writes what is left of each folder's file. Gives what went wrong.
fn put_all(all: impl Iterator<Item = (PathBuf, Record)>) -> Vec<String> {
    let mut bad = Vec::new();
    let mut texts = Vec::new();
    for (dir, r) in all {
        let p = dir.join(FILE);
        if r.renames.is_empty() {
            let _ = fs::remove_file(p);
            // Only that file may have been keeping the folder.
            crate::rename::clear_empty(Some(&dir), None);
            continue;
        }
        match text(r) {
            Ok(t) => texts.push((p, t)),
            Err(e) => bad.push(format!("{}: {e}", p.display())),
        }
    }
    bad.extend(
        crate::settings::write_many(texts.into_iter()).into_iter().map(|(p, e)| format!("{}: {e}", p.display())),
    );
    bad
}

/// Writes a batch into the files of the folders it ended in. Gives what went wrong.
pub fn write_files(b: &Batch) -> Vec<String> {
    let _turn = turn();
    let mut bad = Vec::new();
    let mut pages: BTreeMap<PathBuf, Option<Page>> = BTreeMap::new();
    let mut open = |pages: &mut BTreeMap<PathBuf, Option<Page>>, dir: &Path| {
        if !pages.contains_key(dir) {
            let p = Page::open(dir, &b.id).map_err(|e| bad.push(e)).ok();
            pages.insert(dir.to_path_buf(), p);
        }
    };
    for s in &b.steps {
        let (Some(from), Some(to)) = (s.from.parent(), s.to.parent()) else { continue };
        let mut original = name(&s.from);
        open(&mut pages, from);
        if let Some(old) = pages.get_mut(from).and_then(Option::as_mut)
            && let Some(i) = old.earlier.get(&original).copied()
            && let Some(e) = &old.lines[i]
        {
            original = if e.original_name.is_empty() { e.old_name.clone() } else { e.original_name.clone() };
            if b.action == Action::Move {
                old.lines[i] = None;
                old.changed = true;
            }
        }
        open(&mut pages, to);
        let Some(page) = pages.get_mut(to).and_then(Option::as_mut) else { continue };
        let mut line = Entry {
            batch: b.id.clone(),
            when: b.when.clone(),
            action: b.action,
            original_name: original,
            old_name: name(&s.from),
            old_path: from_dir(to, &s.from),
            new_name: name(&s.to),
            seal: String::new(),
            metadata: s.info.as_deref().cloned(),
        };
        line.seal = seal(&line);
        page.changed = true;
        match page.own.get(&line.new_name) {
            Some(i) => page.lines[*i] = Some(line),
            None => page.lines.push(Some(line)),
        }
    }
    bad.extend(put_all(pages.into_iter().filter_map(|(d, p)| Some((d, p.filter(|p| p.changed)?.close())))));
    bad
}

/// Takes an undone batch out of the folders' files.
pub fn forget_files(b: &Batch, still: &[Step]) {
    let _turn = turn();
    let dirs: HashSet<&Path> = b.steps.iter().filter_map(|s| s.to.parent()).collect();
    let mine: HashSet<&PathBuf> = b.steps.iter().map(|s| &s.to).collect();
    // One read from a folder may have got a number after its id here.
    let id = if b.imported { b.id.split('+').next().unwrap_or_default() } else { &b.id };
    let kept: HashSet<PathBuf> = still.iter().map(|s| s.to.clone()).collect();
    put_all(dirs.into_iter().filter_map(|d| {
        let mut r = read(d).ok()?;
        let n = r.renames.len();
        r.renames.retain(|e| {
            let p = d.join(&e.new_name);
            e.batch != id || kept.contains(&p) || !mine.contains(&p)
        });
        (r.renames.len() != n).then(|| (d.to_path_buf(), r))
    }));
}

/// A folder's file as batches that can be put back.
pub fn batches_in(dir: &Path) -> Result<Vec<Batch>, String> {
    let mut out: BTreeMap<String, Batch> = BTreeMap::new();
    for e in read(dir)?.renames {
        // The file may be a stranger's: a new name is only ever a name in this folder.
        if e.new_name.is_empty()
            || e.new_name.contains(['/', '\\', '\0'])
            || e.new_name == "."
            || e.new_name.starts_with("..")
            || cfg!(windows) && e.new_name.contains(':')
            || e.old_path.is_empty()
        {
            continue;
        }
        let Some(from) = old_place(dir, &e) else { continue };
        let b = out.entry(e.batch.clone()).or_insert_with(|| Batch {
            id: e.batch.clone(),
            when: e.when.clone(),
            action: e.action,
            imported: true,
            ..Batch::default()
        });
        b.steps.push(Step { from, to: dir.join(&e.new_name), info: e.metadata.map(Box::new) });
    }
    Ok(out.into_values().collect())
}

/// The database of everything that was renamed.
pub struct Db(Connection);

/// A line of the history.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Row {
    pub batch: String,
    pub when: String,
    pub from: String,
    pub to: String,
    pub title: String,
    pub undone: bool,
    pub action: Action,
}

type R<T> = Result<T, String>;
fn e(e: rusqlite::Error) -> String {
    format!("The rename history: {e}")
}

/// Something that was done besides renaming. It is only told: there is nothing to put back.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Deed {
    pub when: String,
    pub what: String,
    pub files: Vec<String>,
}

impl Db {
    pub fn open() -> R<Db> {
        Db::at(&crate::settings::data_dir().join("renames.sqlite"))
    }

    /// One that is damaged is set aside and a new one begun: the folders' own files still know their renames.
    pub fn at(path: &Path) -> R<Db> {
        let damaged = |e: &rusqlite::Error| {
            use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
            matches!(e.sqlite_error_code(), Some(DatabaseCorrupt | NotADatabase))
        };
        match Db::try_at(path) {
            Err(x) if damaged(&x) => {
                let beside = |end: &str| {
                    let mut s = path.as_os_str().to_owned();
                    s.push(end);
                    PathBuf::from(s)
                };
                set_aside(path).map_err(|_| e(x))?;
                for end in ["-wal", "-shm"].map(beside).iter().filter(|p| p.exists()) {
                    let _ = set_aside(end);
                }
                crate::log::problem(
                    "The rename history was damaged",
                    "It couldn't be read, so a new one was begun. No media file is affected.",
                    "Nothing. The old one is still beside it, with “unreadable” in its name. Adding a folder again brings back what its own record knows.",
                    &path.display().to_string(),
                );
                Db::try_at(path).map_err(e)
            }
            r => r.map_err(e),
        }
    }

    fn try_at(path: &Path) -> Result<Db, rusqlite::Error> {
        let c = Connection::open(path)?;
        c.busy_timeout(std::time::Duration::from_secs(5))?;
        c.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
             CREATE TABLE IF NOT EXISTS batches(id TEXT PRIMARY KEY, at TEXT NOT NULL, action TEXT NOT NULL, undone INTEGER NOT NULL, imported INTEGER NOT NULL, made TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS renames(batch TEXT NOT NULL REFERENCES batches(id) ON DELETE CASCADE, seq INTEGER NOT NULL, old TEXT NOT NULL, new TEXT NOT NULL, title TEXT NOT NULL, info TEXT, PRIMARY KEY(batch, seq), UNIQUE(batch, old, new));
             CREATE TABLE IF NOT EXISTS deeds(at TEXT NOT NULL, what TEXT NOT NULL, files TEXT NOT NULL);
             CREATE INDEX IF NOT EXISTS by_new ON renames(new);
             PRAGMA foreign_keys=ON;",
        )?;
        Ok(Db(c))
    }

    /// Adds a batch whole, or replaces what is known of it.
    pub fn save(&mut self, b: &Batch) -> R<()> {
        let t = self.0.transaction().map_err(e)?;
        t.execute("DELETE FROM renames WHERE batch=?1", [&b.id]).map_err(e)?;
        t.execute(
            "INSERT OR REPLACE INTO batches VALUES(?1,?2,?3,?4,?5,?6)",
            params![b.id, b.when, json(&b.action), b.undone, b.imported, json(&b.made)],
        )
        .map_err(e)?;
        {
            let mut q = t.prepare("INSERT OR IGNORE INTO renames VALUES(?1,?2,?3,?4,?5,?6)").map_err(e)?;
            for (i, s) in b.steps.iter().enumerate() {
                let title = s.info.as_ref().map(|i| i.title.clone()).unwrap_or_default();
                q.execute(params![
                    b.id,
                    i as i64,
                    s.from.to_string_lossy(),
                    s.to.to_string_lossy(),
                    title,
                    s.info.as_ref().map(json)
                ])
                .map_err(e)?;
            }
        }
        t.commit().map_err(e)
    }

    pub fn batch(&self, id: &str) -> R<Option<Batch>> {
        let head = self
            .0
            .query_row("SELECT at,action,undone,imported,made FROM batches WHERE id=?1", [id], |r| {
                Ok(Batch {
                    id: id.to_owned(),
                    when: r.get(0)?,
                    action: serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or_default(),
                    undone: r.get(2)?,
                    imported: r.get(3)?,
                    made: serde_json::from_str::<Vec<Made>>(&r.get::<_, String>(4)?).unwrap_or_default(),
                    steps: Vec::new(),
                })
            })
            .optional()
            .map_err(e)?;
        let Some(mut b) = head else { return Ok(None) };
        let mut q = self.0.prepare_cached("SELECT old,new,info FROM renames WHERE batch=?1 ORDER BY seq").map_err(e)?;
        let rows = q
            .query_map([id], |r| {
                let info: Option<String> = r.get(2)?;
                Ok(Step {
                    from: r.get::<_, String>(0)?.into(),
                    to: r.get::<_, String>(1)?.into(),
                    info: info.and_then(|i| serde_json::from_str(&i).ok()),
                })
            })
            .map_err(e)?;
        b.steps = rows.collect::<Result<_, _>>().map_err(e)?;
        Ok(Some(b))
    }

    /// The newest renames, or those whose names hold some words.
    pub fn rows(&self, words: &str, most: usize) -> R<Vec<Row>> {
        let like = format!("%{}%", words.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let mut q = self
            .0
            .prepare_cached(
                "SELECT r.batch,b.at,r.old,r.new,r.title,b.undone,b.action FROM renames r JOIN batches b ON b.id=r.batch
                 WHERE r.old LIKE ?1 ESCAPE '\\' OR r.new LIKE ?1 ESCAPE '\\' OR r.title LIKE ?1 ESCAPE '\\'
                 ORDER BY b.at DESC, r.seq LIMIT ?2",
            )
            .map_err(e)?;
        let rows = q
            .query_map(params![like, most as i64], |r| {
                Ok(Row {
                    batch: r.get(0)?,
                    when: r.get(1)?,
                    from: r.get(2)?,
                    to: r.get(3)?,
                    title: r.get(4)?,
                    undone: r.get(5)?,
                    action: serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default(),
                })
            })
            .map_err(e)?;
        rows.collect::<Result<_, _>>().map_err(e)
    }

    /// Whether every rename in these batches is known already.
    pub fn knows(&self, batches: &[Batch]) -> R<bool> {
        for b in batches {
            let have = self.names_of(b)?.0;
            if !b.steps.iter().all(|s| have.contains(&(name(&s.from), name(&s.to)))) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The names that are known of a batch read from a folder: which may have moved, or have only a part of it. With them,
    /// the batch that more of its steps can go to. Never one of our own: anyone can write its id into a file.
    fn names_of(&self, b: &Batch) -> R<(HashSet<(String, String)>, Batch)> {
        let mut names = HashSet::new();
        let mut id = b.id.clone();
        for n in 1.. {
            let Some(have) = self.batch(&id)? else { break };
            names.extend(have.steps.iter().map(|s| (name(&s.from), name(&s.to))));
            if have.imported && have.action == b.action {
                return Ok((names, have));
            }
            id = format!("{}+{n}", b.id);
        }
        Ok((names, Batch { id, steps: Vec::new(), made: Vec::new(), imported: true, ..b.clone() }))
    }

    /// Adds batches read from folders. Gives how many renames were new.
    pub fn import(&mut self, batches: Vec<Batch>) -> R<usize> {
        let mut new = 0;
        for b in batches {
            let (known, mut to) = self.names_of(&b)?;
            let add: Vec<Step> =
                b.steps.into_iter().filter(|s| !known.contains(&(name(&s.from), name(&s.to)))).collect();
            if !add.is_empty() {
                new += add.len();
                to.steps.extend(add);
                self.save(&to)?;
            }
        }
        Ok(new)
    }

    pub fn tell(&mut self, what: &str, files: &[String]) -> R<()> {
        let now = jiff::Timestamp::now().to_string();
        self.0.execute("INSERT INTO deeds VALUES(?1,?2,?3)", params![now, what, json(&files)]).map(drop).map_err(e)
    }

    /// The newest of those, or the ones that hold some words.
    pub fn deeds(&self, words: &str, most: usize) -> R<Vec<Deed>> {
        let like = format!("%{}%", words.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let mut q = self
            .0
            .prepare_cached("SELECT at,what,files FROM deeds WHERE what LIKE ?1 ESCAPE '\\' OR files LIKE ?1 ESCAPE '\\' ORDER BY at DESC LIMIT ?2")
            .map_err(e)?;
        let rows = q.query_map(params![like, most as i64], |r| {
            let files = serde_json::from_str(&r.get::<_, String>(2)?).unwrap_or_default();
            Ok(Deed { when: r.get(0)?, what: r.get(1)?, files })
        });
        rows.map_err(e)?.collect::<Result<_, _>>().map_err(e)
    }

    pub fn count(&self) -> R<i64> {
        self.0.query_row("SELECT count(*) FROM renames", [], |r| r.get(0)).map_err(e)
    }

    pub fn clear(&mut self) -> R<()> {
        self.0.execute_batch("DELETE FROM renames; DELETE FROM batches; DELETE FROM deeds; VACUUM;").map_err(e)
    }
}

fn json<T: Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_default()
}
