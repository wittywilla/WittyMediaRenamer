//! What all of it came to: room saved, time taken, and the history of each file.

use std::fmt::Write as _;
use std::path::PathBuf;

use rusqlite::params;
use serde::Serialize;

use crate::health::Health;
use crate::office::Office;
use crate::store::{R, e};

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Sum {
    /// The flow's name or the folder's path. Empty for the whole, and for files that were added by hand.
    pub name: String,
    pub converted: u64,
    /// Bytes of originals that were replaced, and of what took their place.
    pub before: u64,
    pub after: u64,
    /// Bytes of converted files whose originals stayed: these take room, they don't save any.
    pub copies: u64,
    pub not_kept: u64,
    pub failed: u64,
    pub damaged: u64,
    pub checked: u64,
    pub seconds: f64,
}

impl Sum {
    /// Bytes saved. Below zero, more is used than before.
    pub fn saved(&self) -> i64 {
        crate::office::int(self.before) - crate::office::int(self.after)
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Figures {
    pub all: Sum,
    pub by_flow: Vec<Sum>,
    pub by_folder: Vec<Sum>,
    /// Bytes of originals that are still held. Only when they go is that room really free.
    pub held: u64,
}

/// What was done to a file, and why.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Line {
    pub id: i64,
    /// Seconds since 1970.
    pub at: i64,
    pub path: PathBuf,
    /// The new file, if there is one.
    pub result: String,
    pub flow: String,
    /// Why it was in the queue.
    pub why: String,
    /// `converted`, `not-kept`, `failed`, `damaged`, `checked`, `done` or `put-back`.
    pub what: String,
    /// What came of it, in words.
    pub said: String,
    pub before: u64,
    pub after: u64,
    pub replaced: bool,
    pub seconds: f64,
}

fn n(v: i64) -> u64 {
    v.max(0) as u64
}

impl Office {
    pub fn figures(&self) -> R<Figures> {
        let folders: std::collections::HashMap<String, String> =
            self.folders()?.into_iter().map(|f| (f.id, f.path.to_string_lossy().into_owned())).collect();
        let c = self.db();
        let sums = |by: &str, name: &str| -> R<Vec<Sum>> {
            let sql = format!(
                "SELECT {name}, SUM(what='converted'), SUM(CASE WHEN what='converted' AND replaced=1 THEN before ELSE 0 END), \
                 SUM(CASE WHEN what='converted' AND replaced=1 THEN after ELSE 0 END), \
                 SUM(CASE WHEN what='converted' AND replaced=0 THEN after ELSE 0 END), SUM(what='not-kept'), SUM(what='failed'), \
                 SUM(what='damaged'), SUM(what='checked'), SUM(seconds) FROM history WHERE what<>'put-back' {by}"
            );
            let mut q = c.prepare_cached(&sql).map_err(e)?;
            let num = |r: &rusqlite::Row<'_>, i| r.get::<_, Option<i64>>(i).map(|v| n(v.unwrap_or(0)));
            q.query_map([], |r| {
                Ok(Sum {
                    name: r.get(0)?,
                    converted: num(r, 1)?,
                    before: num(r, 2)?,
                    after: num(r, 3)?,
                    copies: num(r, 4)?,
                    not_kept: num(r, 5)?,
                    failed: num(r, 6)?,
                    damaged: num(r, 7)?,
                    checked: num(r, 8)?,
                    seconds: r.get::<_, Option<f64>>(9)?.unwrap_or(0.0),
                })
            })
            .map_err(e)?
            .collect::<Result<_, _>>()
            .map_err(e)
        };
        let mut f = Figures {
            all: sums("", "''")?.pop().unwrap_or_default(),
            by_flow: sums("GROUP BY flow ORDER BY 2 DESC", "MAX(flow_name)")?,
            by_folder: sums("GROUP BY folder ORDER BY 2 DESC", "folder")?,
            held: 0,
        };
        f.held = c
            .query_row("SELECT COALESCE(SUM(size),0) FROM held WHERE state IN ('held','going-back')", [], |r| r.get(0))
            .map(n)
            .map_err(e)?;
        for s in &mut f.by_folder {
            if let Some(p) = folders.get(&s.name) {
                s.name.clone_from(p);
            } else if !s.name.is_empty() {
                s.name = "A folder that is no longer watched".into();
            }
        }
        Ok(f)
    }

    /// The newest first. `words` is looked for in names, flows and what came of it.
    pub fn history(&self, words: &str, from: u32, most: u32) -> R<Vec<Line>> {
        let c = self.db();
        let like = format!("%{}%", words.trim().replace('!', "!!").replace('%', "!%").replace('_', "!_"));
        let mut q = c
            .prepare_cached(
                "SELECT id, at, path, result, flow_name, why, what, said, before, after, replaced, seconds FROM history \
                 WHERE ?1='%%' OR path LIKE ?1 ESCAPE '!' OR result LIKE ?1 ESCAPE '!' OR flow_name LIKE ?1 ESCAPE '!' OR \
                 said LIKE ?1 ESCAPE '!' ORDER BY id DESC LIMIT ?2 OFFSET ?3",
            )
            .map_err(e)?;
        q.query_map(params![like, most, from], |r| {
            Ok(Line {
                id: r.get(0)?,
                at: r.get(1)?,
                path: PathBuf::from(r.get::<_, String>(2)?),
                result: r.get(3)?,
                flow: r.get(4)?,
                why: r.get(5)?,
                what: r.get(6)?,
                said: r.get(7)?,
                before: n(r.get(8)?),
                after: n(r.get(9)?),
                replaced: r.get(10)?,
                seconds: r.get(11)?,
            })
        })
        .map_err(e)?
        .collect::<Result<_, _>>()
        .map_err(e)
    }

    /// The whole history as a table for a spreadsheet.
    pub fn history_csv(&self) -> R<String> {
        let mut out =
            String::from("when,file,result,flow,why,what,said,bytes before,bytes after,original replaced,seconds\r\n");
        for l in self.history("", 0, u32::MAX)? {
            let when = jiff::Timestamp::from_second(l.at).unwrap_or_default();
            let words = [&l.path.to_string_lossy().into_owned(), &l.result, &l.flow, &l.why, &l.what, &l.said];
            let words: Vec<String> = words.into_iter().map(|w| cell(w)).collect();
            let _ =
                write!(out, "{when},{},{},{},{},{:.1}\r\n", words.join(","), l.before, l.after, l.replaced, l.seconds);
        }
        Ok(out)
    }

    pub fn history_json(&self) -> R<String> {
        serde_json::to_string_pretty(&self.history("", 0, u32::MAX)?).map_err(|e| e.to_string())
    }

    /// Forgets the history. What was done with each file is still remembered, so nothing is converted again.
    pub fn clear_history(&self) -> R<()> {
        self.db().execute("DELETE FROM history", []).map_err(e)?;
        self.changed();
        Ok(())
    }

    /// Files that were looked through for damage so far, and when the last one was.
    pub fn checked(&self) -> R<(i64, i64)> {
        self.db()
            .query_row("SELECT COUNT(DISTINCT print), COALESCE(MAX(at), 0) FROM health", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .map_err(e)
    }

    /// Files whose last look found damage: where they were, when, and what is wrong.
    pub fn damaged(&self) -> R<Vec<(PathBuf, i64, Health)>> {
        let c = self.db();
        let mut q = c
            .prepare_cached("SELECT path, at, faults, seconds, depth FROM health h WHERE good=0 AND EXISTS (SELECT 1 FROM files f WHERE f.print=h.print) ORDER BY path")
            .map_err(e)?;
        q.query_map([], |r| {
            let faults = serde_json::from_str(&r.get::<_, String>(2)?).unwrap_or_default();
            let depth =
                if r.get::<_, String>(4)? == "full" { crate::health::Depth::Full } else { crate::health::Depth::Quick };
            Ok((PathBuf::from(r.get::<_, String>(0)?), r.get(1)?, Health { depth, faults, seconds: r.get(3)? }))
        })
        .map_err(e)?
        .collect::<Result<_, _>>()
        .map_err(e)
    }
}

/// A name can begin with a sign that a spreadsheet takes for a sum.
fn cell(s: &str) -> String {
    let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{s}") } else { s.to_owned() };
    format!("\"{}\"", s.replace('"', "\"\""))
}
