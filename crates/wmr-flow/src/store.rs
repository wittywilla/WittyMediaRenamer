//! What is kept: the queue, what is known of each file, and what was done. One SQLite file beside the app's other data.

use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub(crate) type R<T> = Result<T, String>;

pub(crate) fn e(e: rusqlite::Error) -> String {
    match e.sqlite_error_code() {
        Some(ErrorCode::DiskFull) => "The disk with the program's own data is full (no space left)".into(),
        _ => format!("The conversion queue: {e}"),
    }
}

pub const FILE: &str = "conversions.sqlite";

const TABLES: &str = "
CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS flows(id TEXT PRIMARY KEY, seq INTEGER NOT NULL, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS folders(id TEXT PRIMARY KEY, seq INTEGER NOT NULL, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS agreed(key TEXT PRIMARY KEY, at INTEGER NOT NULL);
-- What each file is and what was decided. size and modified tell whether that still holds.
CREATE TABLE IF NOT EXISTS files(
  path TEXT PRIMARY KEY, folder TEXT NOT NULL, size INTEGER NOT NULL, modified INTEGER NOT NULL,
  print TEXT NOT NULL, facts TEXT NOT NULL, looked TEXT NOT NULL, acts INTEGER NOT NULL, why TEXT NOT NULL) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS files_print ON files(print);
CREATE INDEX IF NOT EXISTS files_folder ON files(folder);
CREATE TABLE IF NOT EXISTS jobs(
  id INTEGER PRIMARY KEY AUTOINCREMENT, path TEXT NOT NULL UNIQUE, folder TEXT NOT NULL,
  size INTEGER NOT NULL, modified INTEGER NOT NULL, print TEXT NOT NULL, facts TEXT NOT NULL,
  flow TEXT NOT NULL, flow_name TEXT NOT NULL, recipe TEXT NOT NULL, why TEXT NOT NULL, hands TEXT NOT NULL,
  expected INTEGER NOT NULL, worst INTEGER NOT NULL, priority INTEGER NOT NULL, added INTEGER NOT NULL,
  state TEXT NOT NULL DEFAULT 'waiting', tries INTEGER NOT NULL DEFAULT 0, crashes INTEGER NOT NULL DEFAULT 0,
  after INTEGER NOT NULL DEFAULT 0, error TEXT NOT NULL DEFAULT '', dropped INTEGER NOT NULL DEFAULT 0,
  lease INTEGER NOT NULL DEFAULT 0, worker TEXT NOT NULL DEFAULT '', here INTEGER NOT NULL DEFAULT 1,
  until INTEGER NOT NULL DEFAULT 0, stage TEXT NOT NULL DEFAULT '', done REAL NOT NULL DEFAULT 0,
  started INTEGER NOT NULL DEFAULT 0, disk TEXT NOT NULL DEFAULT '', need INTEGER NOT NULL DEFAULT 0,
  work TEXT NOT NULL DEFAULT '', plan TEXT NOT NULL DEFAULT '');
CREATE INDEX IF NOT EXISTS jobs_next ON jobs(state, hands, priority DESC, id);
-- These hold all that a page of the queue and the counts ask for, or each would read every job.
CREATE INDEX IF NOT EXISTS jobs_page ON jobs(state, priority DESC, id);
CREATE INDEX IF NOT EXISTS jobs_count ON jobs(state, size);
CREATE INDEX IF NOT EXISTS jobs_error ON jobs(priority DESC, id) WHERE state='waiting' AND error<>'';
-- What is remembered of a file by its contents, whatever it is called later.
CREATE TABLE IF NOT EXISTS marks(
  print TEXT NOT NULL, what TEXT NOT NULL, flow TEXT NOT NULL, digest TEXT NOT NULL, at INTEGER NOT NULL,
  path TEXT NOT NULL, seconds REAL NOT NULL, codec TEXT NOT NULL, said TEXT NOT NULL, PRIMARY KEY(print, what, flow)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS marks_path ON marks(path);
CREATE TABLE IF NOT EXISTS health(
  print TEXT NOT NULL, depth TEXT NOT NULL, good INTEGER NOT NULL, faults TEXT NOT NULL, seconds REAL NOT NULL,
  at INTEGER NOT NULL, path TEXT NOT NULL, PRIMARY KEY(print, depth)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS history(
  id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, path TEXT NOT NULL, result TEXT NOT NULL, folder TEXT NOT NULL,
  flow TEXT NOT NULL, flow_name TEXT NOT NULL, why TEXT NOT NULL, what TEXT NOT NULL, said TEXT NOT NULL,
  before INTEGER NOT NULL, after INTEGER NOT NULL, replaced INTEGER NOT NULL, seconds REAL NOT NULL);
CREATE INDEX IF NOT EXISTS history_at ON history(at);
CREATE TABLE IF NOT EXISTS held(
  id INTEGER PRIMARY KEY, path TEXT NOT NULL, held TEXT NOT NULL, result TEXT NOT NULL, print TEXT NOT NULL,
  made TEXT NOT NULL, size INTEGER NOT NULL, seconds REAL NOT NULL, at INTEGER NOT NULL, until INTEGER NOT NULL,
  state TEXT NOT NULL DEFAULT 'held', said TEXT NOT NULL DEFAULT '');
PRAGMA user_version=1;
";

fn try_open(path: &Path) -> Result<Connection, rusqlite::Error> {
    let c = Connection::open(path)?;
    c.busy_timeout(Duration::from_secs(20))?;
    // On a Mac only `fullfsync` really waits for the disk, and a power cut must not lose where an original went.
    c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA fullfsync=ON;")?;
    let version: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version == 0 {
        c.execute_batch(&format!("BEGIN IMMEDIATE; {TABLES} COMMIT;"))?;
    }
    // Came later. Older versions leave it alone.
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS named(path TEXT PRIMARY KEY, folder TEXT NOT NULL, at INTEGER NOT NULL, said TEXT NOT NULL) WITHOUT ROWID;",
    )?;
    Ok(c)
}

/// Opens it. A damaged one is never begun anew by itself: it knows where originals are held.
pub(crate) fn open(path: &Path) -> R<Connection> {
    let c = try_open(path).map_err(|x| match x.sqlite_error_code() {
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => format!(
            "The file with the conversion queue is damaged: {}. No media file is affected. Originals that made room are \
             in the folders named {} in your watched folders, each with a note of where it belongs. Move the damaged file \
             away to begin anew",
            path.display(),
            crate::places::HELD
        ),
        _ => e(x),
    })?;
    let version: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(e)?;
    if version != 1 {
        return Err("The conversion queue was written by a newer version of the program".into());
    }
    Ok(c)
}

pub(crate) fn get<T: DeserializeOwned>(c: &Connection, key: &str) -> R<Option<T>> {
    let s: Option<String> =
        c.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0)).optional().map_err(e)?;
    Ok(s.and_then(|s| serde_json::from_str(&s).ok()))
}

pub(crate) fn set<T: Serialize>(c: &Connection, key: &str, v: &T) -> R<()> {
    let s = serde_json::to_string(v).map_err(|e| e.to_string())?;
    c.execute(
        "INSERT INTO settings VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![key, s],
    )
    .map(drop)
    .map_err(e)
}

/// Rows of a list a person ordered: flows or folders.
pub(crate) fn listed<T: DeserializeOwned>(c: &Connection, table: &str) -> R<Vec<T>> {
    let mut q = c.prepare_cached(&format!("SELECT json FROM {table} ORDER BY seq, id")).map_err(e)?;
    let rows = q.query_map([], |r| r.get::<_, String>(0)).map_err(e)?;
    rows.map(|r| serde_json::from_str(&r.map_err(e)?).map_err(|x| format!("The conversion queue can't be read: {x}")))
        .collect()
}

pub(crate) fn relist<T: Serialize>(c: &mut Connection, table: &str, all: &[(String, &T)]) -> R<()> {
    let t = c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(e)?;
    t.execute(&format!("DELETE FROM {table}"), []).map_err(e)?;
    for (i, (id, v)) in all.iter().enumerate() {
        let j = serde_json::to_string(v).map_err(|e| e.to_string())?;
        t.execute(&format!("INSERT INTO {table} VALUES(?1, ?2, ?3)"), params![id, i as i64, j]).map_err(e)?;
    }
    t.commit().map_err(e)
}
