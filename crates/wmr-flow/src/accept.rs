//! Takes in what a worker made. The original stays as it is until the result was looked through, and each step of
//! putting things in place is written down before it is done, so that it can be finished after a power cut.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use wmr_core::convert::{Engine, Preset};
use wmr_core::{convert, detect, disk, log, metadata, netfs, text};

use crate::facts::{self, Facts, Hdr};
use crate::flow::Details;
use crate::hand::{End, Outcome, Product, Side};
use crate::health::{self, Depth, Health, clock};
use crate::office::{Folder, JobRow, Office, Output, State, int, key};
use crate::places::{self, HELD, is_there};
use crate::recipe::Recipe;
use crate::store::{R, e};

/// Minutes until the next try: 5, 20, 80, 320, and never more than a day.
pub fn pause(tries: u32) -> i64 {
    (5 * 4i64.saturating_pow(tries.saturating_sub(1).min(10))).min(24 * 60) * 60
}

/// A program that ends this often while it does the same file has a reason to.
const MOST_CRASHES: u32 = 3;

/// What is about to be done with files. It holds all that is needed to finish it later.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Plan {
    /// The new file, in the job's own folder.
    made: Option<PathBuf>,
    made_print: String,
    made_size: u64,
    seconds: f64,
    codec: String,
    /// Where it belongs.
    to: PathBuf,
    /// Where the original goes, when it makes room.
    held: Option<PathBuf>,
    days: u32,
    sides: Vec<(PathBuf, PathBuf)>,
    took: f64,
    notes: Vec<String>,
}

/// What a finished job leaves in the history.
struct Entry<'a> {
    what: &'a str,
    said: String,
    result: String,
    after: u64,
    replaced: bool,
    took: f64,
}

/// Why a result can't be kept, each in a sentence. Empty: it can.
pub fn judge(r: &Recipe, was: &Facts, new: &Facts, replaces: bool) -> Vec<String> {
    let mut out = Vec::new();
    let Some(m) = &r.make else { return out };
    let k = &r.keep;
    let sizes = wmr_core::estimate::Sizes::real(was.size, new.size);
    if let Some(p) = k.smaller_by.filter(|p| new.size as f64 > was.size as f64 * (1.0 - p / 100.0)) {
        out.push(format!("It came out {}, and at least {}% smaller was asked for", sizes.said(true), facts::figure(p)));
    } else if k.not_larger && new.size > was.size {
        out.push(format!("It came out {}", sizes.said(true)));
    }
    if (k.same_length || replaces) && (was.seconds - new.seconds).abs() > (was.seconds * 0.005).max(1.0) {
        out.push(format!("It is {} long, and the original is {}", clock(new.seconds), clock(was.seconds)));
    }
    if was.video.is_some() && new.video.is_none() {
        out.push("It has no picture".into());
    }
    if m.chosen {
        let count = |have: usize, want: usize, what: &str| {
            (have != want).then(|| format!("It has {have} {what} instead of {want}"))
        };
        let sounds = m.sounds.len() + usize::from(m.stereo.is_some());
        out.extend(count(new.sounds.len(), sounds, "sound tracks"));
        out.extend(count(new.subtitles.len(), m.subtitles.len(), "subtitle tracks"));
        out.extend(count(1 + new.more_videos.len(), m.videos.len(), "picture tracks").filter(|_| new.video.is_some()));
    } else if !was.sounds.is_empty() && new.sounds.is_empty() {
        out.push("It has no sound".into());
    } else if replaces {
        // The preset chose the tracks. What it left out would be gone with the original.
        let fewer = |have: usize, had: usize, what: &str| {
            (have < had).then(|| {
                format!(
                    "Its preset kept {have} of {had} {what}, so it can't take the original's place. Choose a preset that keeps all, or keep the original as well"
                )
            })
        };
        out.extend(fewer(new.sounds.len(), was.sounds.len(), "sound tracks"));
        out.extend(fewer(new.subtitles.len(), was.subtitles.len(), "subtitle tracks"));
    }
    let hdr = |f: &Facts| f.video.as_ref().map_or(Hdr::No, |v| v.hdr);
    if k.same_hdr && hdr(was) != Hdr::No && hdr(new) != hdr(was) {
        out.push(format!("{} got lost", hdr(was).label()));
    }
    out
}

impl Office {
    pub(crate) fn accept(&self, o: &Outcome) -> R<()> {
        let Some(j) = self.held_by(&o.lease, &o.worker)? else {
            // Whatever it made, the job is someone else's by now.
            return Err("This job was given to someone else, so its result isn't used".into());
        };
        let entry = |what, said: String| Entry {
            what,
            said,
            result: String::new(),
            after: 0,
            replaced: false,
            took: o.seconds,
        };
        match &o.end {
            End::Stopped { why } => {
                places::drop_work(&j.work);
                if j.dropped {
                    return self.close(&j, None, None);
                }
                // Being stopped is no failure. A full disk may take a while to change.
                let wait = if why.contains("nearly full") { 10 * 60 } else { 0 };
                self.again(&j, why, wait, false)
            }
            End::Failed { why } => {
                places::drop_work(&j.work);
                self.failed(&j, why, o.seconds)
            }
            End::Changed => self.changed_meanwhile(&j),
            End::Damaged { health } => {
                places::drop_work(&j.work);
                self.remember_health(&j.source.print, &j.source.path, health)?;
                let said = format!("The original is damaged, so it wasn't converted. {}", health.faults.join(". "));
                self.close(&j, Some(("refused", said.clone())), Some(entry("damaged", said)))
            }
            End::Refused { why } => {
                places::drop_work(&j.work);
                self.close(&j, Some(("refused", why.clone())), Some(entry("not-kept", why.clone())))
            }
            End::Made { product } => match self.take(&j, o, product) {
                Ok(()) => Ok(()),
                Err(why) => {
                    // Once files are being moved, only finishing it is right: the plan stays.
                    let state: Option<String> = self
                        .db()
                        .query_row("SELECT state FROM jobs WHERE id=?1", [j.job.id], |r| r.get(0))
                        .optional()
                        .map_err(e)?;
                    if state.as_deref() == Some(key(&State::Placing).as_str()) {
                        log::failure(&format!("Not put in place yet: {}", j.source.path.display()), &why);
                        return Err(why);
                    }
                    places::drop_work(&j.work);
                    self.failed(&j, &why, o.seconds)
                }
            },
        }
    }

    fn changed_meanwhile(&self, j: &JobRow) -> R<()> {
        places::drop_work(&j.work);
        let c = self.db();
        // The next look decides about it as the file it is now.
        c.execute("DELETE FROM files WHERE path=?1", [j.source.path.to_string_lossy()]).map_err(e)?;
        c.execute("DELETE FROM jobs WHERE id=?1 AND lease=?2", params![j.job.id, j.lease]).map_err(e)?;
        drop(c);
        log::info(&format!("Changed while it was converted, so the result wasn't used: {}", j.source.path.display()));
        self.changed();
        Ok(())
    }

    fn still_same(j: &JobRow) -> bool {
        disk::symlink_metadata(&j.source.path).is_ok_and(|m| m.is_file())
            && facts::stat(&j.source.path).is_ok_and(|s| s == (j.source.size, j.source.modified))
            && places::fingerprint(&j.source.path).is_ok_and(|p| p == j.source.print)
    }

    fn take(&self, j: &JobRow, o: &Outcome, p: &Product) -> R<()> {
        let folder = self.folder(&j.job.folder, &j.source.path)?.ok_or("The watched folder was taken away")?;
        if !Office::still_same(j) {
            return self.changed_meanwhile(j);
        }
        if !places::within(&j.source.path, &folder.path) {
            return Err("It leads out of the watched folder".into());
        }
        let mut plan = Plan { took: o.seconds, ..Plan::default() };
        for h in p.before.iter() {
            self.remember_health(&j.source.print, &j.source.path, h)?;
        }
        // Only what lies in the job's own folder is taken, whatever the worker says.
        let ours = |f: &Path| f.parent() == Some(&j.work) && disk::symlink_metadata(f).is_ok_and(|m| m.is_file());
        match (&j.recipe.make, &p.file) {
            (Some(m), Some(file)) => {
                if !ours(file) {
                    return Err("The result isn't where it should be".into());
                }
                let new = facts::read(file)?;
                let mut bad = judge(&j.recipe, &j.facts, &new, folder.replaces());
                // The folder may have been set to replace originals only after the work began.
                let least = if folder.replaces() { Depth::Quick } else { Depth::None };
                let after = match &p.after {
                    // Those on other computers can say what they like.
                    Some(h) if j.here && h.depth >= least => h.clone(),
                    _ => {
                        let d = if folder.replaces() { Depth::Quick } else { j.recipe.keep.check.min(Depth::Quick) };
                        health::look(file, d, &AtomicBool::new(false), &mut |_| {})?
                    }
                };
                bad.extend(after.faults.iter().cloned());
                if !bad.is_empty() {
                    let said = bad.join(". ");
                    places::drop_work(&j.work);
                    let e = Entry {
                        what: "not-kept",
                        said: said.clone(),
                        result: String::new(),
                        after: new.size,
                        replaced: false,
                        took: o.seconds,
                    };
                    return self.close(j, Some(("refused", said)), Some(e));
                }
                places::settle(file).map_err(|e| e.to_string())?;
                plan.made_print = places::fingerprint(file).map_err(|e| e.to_string())?;
                self.remember_health(&plan.made_print, file, &after)?;
                (plan.made_size, plan.seconds) = (new.size, new.seconds);
                plan.codec = new.video.map(|v| v.codec).unwrap_or_default();
                plan.made = Some(file.clone());
                plan.to = self.goal(j, &folder, &m.ext, true)?;
                if let Output::Replace { days } = folder.output {
                    plan.days = days.max(1);
                    plan.held = Some(self.held_place(&folder.path, j));
                }
            }
            (Some(_), None) => return Err("The worker handed in no file".into()),
            (None, _) => plan.to = self.goal(j, &folder, "", !p.sides.is_empty())?,
        }
        plan.sides = sides(&p.sides, &plan.to, &mut plan.notes, ours);
        self.write_plan(j, &plan, "running")?;
        self.place(j, plan)
    }

    /// Where the result belongs. Without an ending, only the place and name count. `make`: something will be put there.
    fn goal(&self, j: &JobRow, folder: &Folder, ext: &str, make: bool) -> R<PathBuf> {
        let src = &j.source.path;
        let parent = src.parent().unwrap_or(src);
        let mut dir = match &folder.output {
            Output::Replace { .. } | Output::Beside => parent.to_path_buf(),
            Output::Into { folder: f } => {
                let mut d = f.clone();
                if !j.recipe.into.is_empty() {
                    d.extend(j.recipe.into.split('/'));
                }
                d.join(parent.strip_prefix(&folder.path).unwrap_or(Path::new("")))
            }
        };
        if folder.output == Output::Beside && !j.recipe.into.is_empty() {
            dir.extend(j.recipe.into.split('/'));
        }
        if make {
            // A link that was put there leads elsewhere, and no folder is to be made there either.
            let root = match &folder.output {
                Output::Into { folder } => folder,
                _ => parent,
            };
            let inside = |d: &Path| if places::within(d, root) { Ok(()) } else { Err(OUTSIDE) };
            if !netfs::is_remote(&dir) {
                inside(places::there(&dir).unwrap_or(&dir))?;
            }
            disk::create_dir_all(&dir).map_err(|e| e.to_string())?;
            inside(&dir)?;
        }
        if ext.is_empty() {
            return Ok(dir.join(src.file_name().unwrap_or_default()));
        }
        let stem = src.file_stem().unwrap_or_default().to_string_lossy();
        let same = dir.join(format!("{stem}.{ext}"));
        // The original makes room for it.
        if folder.replaces() && same == *src {
            return Ok(same);
        }
        Ok(free_name(src, &dir, ext))
    }

    fn write_plan(&self, j: &JobRow, p: &Plan, from: &str) -> R<()> {
        let s = serde_json::to_string(p).map_err(|e| e.to_string())?;
        let n = self
            .db()
            .execute(
                "UPDATE jobs SET state='placing', stage='placing', done=0, plan=?3 WHERE id=?1 AND lease=?2 AND state=?4",
                params![j.job.id, j.lease, s, from],
            )
            .map_err(e)?;
        if n == 1 { Ok(()) } else { Err("This job was given to someone else".into()) }
    }

    /// Does what the plan says, or what is left of it. Doing it twice changes nothing.
    fn place(&self, j: &JobRow, p: Plan) -> R<()> {
        let moving = || self.moving.lock().unwrap_or_else(|e| e.into_inner());
        if !moving().insert(j.job.id) {
            return Err("It is being put in place already".into());
        }
        let done = self.place_now(j, p);
        moving().remove(&j.job.id);
        done
    }

    fn place_now(&self, j: &JobRow, mut p: Plan) -> R<()> {
        self.step("planned");
        let src = &j.source.path;
        let no = |what: &str, e: std::io::Error| format!("{what}: {e}");
        let sure = |f: &Path| is_there(f).ok_or_else(|| format!("{} can't be reached at the moment", f.display()));
        if let Some(made) = p.made.clone() {
            // Known before it has its name, or a look at the folder in between would take it for a new file.
            self.mark(&p.made_print, "made", j, &p.to, p.seconds, &p.codec, "")?;
            // The same for a name that was claimed for the original just before the power went.
            if let Some(held) = p.held.as_ref().filter(|_| j.source.size > 0)
                && disk::metadata(held).is_ok_and(|m| m.is_file() && m.len() == 0)
            {
                let _ = disk::remove_file(held);
            }
            let there = p.held.as_deref().map(sure).transpose()?;
            if let Some(held) = p.held.as_ref().filter(|_| there == Some(true))
                && places::fingerprint(held).map_err(|e| no("The holding folder can't be read", e))? != j.source.print
            {
                let why = format!("Another file is in its holding folder: {}", held.display());
                // Without the original in its place, nothing is certain enough to go on.
                if !Office::still_same(j) {
                    return Err(why);
                }
                places::drop_work(&j.work);
                return self.undo_plan(j, &why);
            }
            if let Some(held) = p.held.as_ref().filter(|_| there == Some(false)) {
                if !sure(&made)? {
                    // Nothing was moved yet, and there is nothing to move.
                    return self.undo_plan(j, "The result is gone");
                }
                if !Office::still_same(j) {
                    return self.changed_meanwhile(j);
                }
                if let Err(why) = note_origin(held, src) {
                    places::drop_work(&j.work);
                    return self.undo_plan(j, &why);
                }
                match places::place(src, held) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
                        // A disk within the watched folder: held on that disk instead.
                        clear_held(held);
                        let near = self.held_place(src.parent().unwrap_or(src), j);
                        if let Err(why) = note_origin(&near, src) {
                            places::drop_work(&j.work);
                            return self.undo_plan(j, &why);
                        }
                        p.held = Some(near.clone());
                        self.write_plan(j, &p, "placing")?;
                        places::place(src, &near)
                            .map_err(|e| no("The original can't be moved to the holding folder", e))?;
                    }
                    Err(e) => {
                        places::drop_work(&j.work);
                        return self.undo_plan(j, &no("The original can't be moved to the holding folder", e));
                    }
                }
            }
            self.step("original-held");
            if sure(&made)? {
                let mut tries = 0;
                loop {
                    // A name that was claimed when the power went: empty, and only ours can be.
                    if disk::symlink_metadata(&p.to).is_ok_and(|m| m.is_file() && m.len() == 0) {
                        let _ = disk::remove_file(&p.to);
                    }
                    match places::carry(&made, &p.to) {
                        Ok(()) => break,
                        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && tries < 20 => {
                            tries += 1;
                            let ext = text::ext_of(&p.to.to_string_lossy());
                            p.to = free_name(src, p.to.parent().unwrap_or(&p.to), &ext);
                            self.write_plan(j, &p, "placing")?;
                        }
                        Err(e) => return self.back_out(j, &p, &no("The result can't be put in place", e)),
                    }
                }
            } else if !places::fingerprint(&p.to).is_ok_and(|f| f == p.made_print) {
                return self.back_out(j, &p, "The result is gone");
            }
        }
        self.step("result-placed");
        for (from, to) in &p.sides {
            if is_there(from) == Some(true)
                && let Err(e) = places::carry(from, to)
            {
                p.notes.push(format!("{} wasn't kept: {e}", facts::name_of(to)));
            }
        }
        if let Some(d) = j.recipe.details {
            let shown = if p.made.is_some() { &p.to } else { src };
            p.notes.extend(details(shown, d));
        }
        self.finish(j, &p)
    }

    /// The plan can't be carried out and the original is where it was.
    fn undo_plan(&self, j: &JobRow, why: &str) -> R<()> {
        self.db()
            .execute("UPDATE jobs SET state='running', plan='' WHERE id=?1 AND lease=?2", params![j.job.id, j.lease])
            .map_err(e)?;
        self.failed(j, why, 0.0)
    }

    /// The original has moved, but its successor can't be had: it gets its place back.
    fn back_out(&self, j: &JobRow, p: &Plan, why: &str) -> R<()> {
        let src = &j.source.path;
        if let Some(held) = &p.held
            && is_there(held) != Some(false)
        {
            // If this fails too, as when the drive was pulled out, the plan stays and is tried again later.
            places::place(held, src)
                .map_err(|e| format!("{why}. The original is safe in {}, and will be put back: {e}", held.display()))?;
            clear_held(held);
        }
        places::drop_work(&j.work);
        self.undo_plan(j, why)
    }

    fn finish(&self, j: &JobRow, p: &Plan) -> R<()> {
        places::drop_work(&j.work);
        let mut said: Vec<String> = Vec::new();
        let what = if p.made.is_some() {
            let s = wmr_core::estimate::Sizes::real(j.source.size, p.made_size);
            said.push(format!(
                "{}: {} instead of {}",
                capital(&s.said(true)),
                text::size(p.made_size),
                text::size(j.source.size)
            ));
            "converted"
        } else if j.recipe.check != Depth::None {
            let h = self.health_of(&j.source.print)?;
            let bad = h.into_iter().flat_map(|h| h.faults).collect::<Vec<_>>();
            said.push(if bad.is_empty() { "No damage was found".into() } else { bad.join(". ") });
            if bad.is_empty() { "checked" } else { "damaged" }
        } else {
            said.push(capital(&j.recipe.said()));
            "done"
        };
        said.extend(p.notes.iter().cloned());
        let now = self.now();
        if let (Some(held), Some(_)) = (&p.held, &p.made) {
            self.db()
                .execute(
                    "INSERT OR REPLACE INTO held(id, path, held, result, print, made, size, seconds, at, until) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                    params![
                        j.job.id, j.source.path.to_string_lossy(), held.to_string_lossy(), p.to.to_string_lossy(), j.source.print,
                        p.made_print, int(j.source.size), p.seconds, now, now + i64::from(p.days) * 86_400
                    ],
                )
                .map_err(e)?;
        }
        self.step("written-down");
        let result = if p.made.is_some() { p.to.to_string_lossy().into_owned() } else { String::new() };
        let entry =
            Entry { what, said: said.join(". "), result, after: p.made_size, replaced: p.held.is_some(), took: p.took };
        self.close(j, Some((if p.made.is_some() { "converted" } else { "done" }, String::new())), Some(entry))
    }

    #[allow(clippy::too_many_arguments)]
    fn mark(&self, print: &str, what: &str, j: &JobRow, path: &Path, seconds: f64, codec: &str, said: &str) -> R<()> {
        self.db()
            .execute(
                "INSERT OR REPLACE INTO marks VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                params![
                    print,
                    what,
                    j.recipe.flow,
                    j.recipe.digest,
                    self.now(),
                    path.to_string_lossy(),
                    seconds,
                    codec,
                    said
                ],
            )
            .map(drop)
            .map_err(e)
    }

    /// Takes a job out of the queue for good, with what is to be remembered of it: all of that, or none.
    fn close(&self, j: &JobRow, mark: Option<(&str, String)>, h: Option<Entry<'_>>) -> R<()> {
        let now = self.now();
        let path = j.source.path.to_string_lossy();
        let mut c = self.db();
        let t = c.transaction_with_behavior(TransactionBehavior::Immediate).map_err(e)?;
        let n = t.execute("DELETE FROM jobs WHERE id=?1 AND lease=?2", params![j.job.id, j.lease]).map_err(e)?;
        if n == 0 {
            return Err("This job was given to someone else".into());
        }
        if let Some((what, said)) = mark {
            t.execute(
                "INSERT OR REPLACE INTO marks VALUES(?1,?2,?3,?4,?5,?6,0,'',?7)",
                params![j.source.print, what, j.recipe.flow, j.recipe.digest, now, path, said],
            )
            .map_err(e)?;
        }
        if let Some(h) = h {
            t.execute("UPDATE files SET acts=0, why=?2 WHERE path=?1", params![path, h.said]).map_err(e)?;
            t.execute(
                "INSERT INTO history(at, path, result, folder, flow, flow_name, why, what, said, before, after, replaced, seconds) \
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
                params![
                    now, path, h.result, j.job.folder, j.recipe.flow, j.recipe.flow_name, j.job.why, h.what, h.said,
                    int(j.source.size), int(h.after), h.replaced, h.took
                ],
            )
            .map_err(e)?;
            log::info(&format!("{}: {}. {}", h.what, j.source.path.display(), h.said));
        }
        t.commit().map_err(e)?;
        drop(c);
        self.changed();
        Ok(())
    }

    /// Back into the queue.
    fn again(&self, j: &JobRow, why: &str, wait: i64, counts: bool) -> R<()> {
        self.db()
            .execute(
                "UPDATE jobs SET state='waiting', worker='', plan='', need=0, disk='', work='', tries=tries+?4, after=?3, error=?5 WHERE id=?1 AND lease=?2",
                params![j.job.id, j.lease, self.now() + wait, i64::from(counts), why],
            )
            .map_err(e)?;
        self.changed();
        Ok(())
    }

    fn failed(&self, j: &JobRow, why: &str, took: f64) -> R<()> {
        let tries = j.job.tries + 1;
        let most = self.rules()?.tries.max(1);
        log::failure(&format!("Not converted: {}", j.source.path.display()), why);
        if tries < most {
            return self.again(j, why, pause(tries), true);
        }
        self.give_up(j, why, tries, took)
    }

    fn give_up(&self, j: &JobRow, why: &str, tries: u32, took: f64) -> R<()> {
        let c = self.db();
        c.execute(
            "UPDATE jobs SET state='failed', worker='', plan='', need=0, disk='', work='', tries=?3, error=?4 WHERE id=?1 AND lease=?2",
            params![j.job.id, j.lease, tries, why],
        )
        .map_err(e)?;
        c.execute(
            "INSERT INTO history(at, path, result, folder, flow, flow_name, why, what, said, before, after, replaced, seconds) \
             VALUES(?1,?2,'',?3,?4,?5,?6,'failed',?7,?8,0,0,?9)",
            params![
                self.now(), j.source.path.to_string_lossy(), j.job.folder, j.recipe.flow, j.recipe.flow_name, j.job.why, why,
                int(j.source.size), took
            ],
        )
        .map_err(e)?;
        drop(c);
        self.changed();
        Ok(())
    }

    // ------------------------------------------------------------ after a power cut

    /// Finds jobs whose worker is gone, finishes what was half in place, and queues the rest again. Safe to call at any
    /// time and by several at once. Gives how many there were.
    pub fn recover(&self) -> R<usize> {
        let mut n = 0;
        for mut j in self.all_leased()? {
            // One of our own that is still being placed failed at it before: it is tried again.
            if self.moving.lock().unwrap_or_else(|e| e.into_inner()).contains(&j.job.id) {
                continue;
            }
            let mine = j.worker == self.id && j.job.state == State::Placing && j.until < self.now();
            if !mine && !self.gone(&j.worker, j.here, j.until) {
                continue;
            }
            // Only one can take it over.
            let took = self
                .db()
                .execute(
                    "UPDATE jobs SET lease=lease+1, worker=?3, here=1, until=?4 WHERE id=?1 AND lease=?2 AND state IN ('running','placing')",
                    params![j.job.id, j.lease, self.id, self.now() + 60],
                )
                .map_err(e)?;
            if took == 0 {
                continue;
            }
            j.lease += 1;
            n += 1;
            let done = if j.job.state == State::Placing {
                match serde_json::from_str::<Plan>(&j.plan) {
                    Ok(p) => self.place(&j, p),
                    Err(_) => self.lost(&j),
                }
            } else {
                self.lost(&j)
            };
            if let Err(e) = done {
                log::failure(&format!("Not finished yet: {}", j.source.path.display()), &e);
            }
        }
        for h in self.held(true)?.into_iter().filter(|h| h.state == "going-back") {
            if let Err(e) = self.put_back(h.id) {
                log::failure(&format!("Not put back yet: {}", h.path.display()), &e);
            }
        }
        Ok(n)
    }

    fn lost(&self, j: &JobRow) -> R<()> {
        if j.here {
            places::end_program(&j.work);
        }
        places::drop_work(&j.work);
        let crashes = j.crashes + 1;
        self.db()
            .execute("UPDATE jobs SET crashes=?3 WHERE id=?1 AND lease=?2", params![j.job.id, j.lease, crashes])
            .map_err(e)?;
        if crashes >= MOST_CRASHES {
            return self.give_up(
                j,
                &format!("The program ended {crashes} times while it did this file"),
                j.job.tries + 1,
                0.0,
            );
        }
        if j.dropped {
            return self.close(j, None, None);
        }
        self.again(j, "", 0, false)
    }

    // ------------------------------------------------------------ originals that made room

    /// Originals in holding folders, the newest first. Those that were put back or taken away only with `all`.
    pub fn held(&self, all: bool) -> R<Vec<Held>> {
        let c = self.db();
        let mut q = c
            .prepare("SELECT id, path, held, result, print, made, size, seconds, at, until, state, said FROM held WHERE ?1 OR state IN ('held','going-back') ORDER BY id DESC")
            .map_err(e)?;
        let path = |r: &rusqlite::Row<'_>, i| r.get::<_, String>(i).map(PathBuf::from);
        q.query_map([all], |r| {
            Ok(Held {
                id: r.get(0)?,
                path: path(r, 1)?,
                held: path(r, 2)?,
                result: path(r, 3)?,
                print: r.get(4)?,
                made: r.get(5)?,
                size: r.get::<_, i64>(6)?.max(0) as u64,
                seconds: r.get(7)?,
                at: r.get(8)?,
                until: r.get(9)?,
                state: r.get(10)?,
                said: r.get(11)?,
            })
        })
        .map_err(e)?
        .collect::<Result<_, _>>()
        .map_err(e)
    }

    /// Gives an original its place back. The converted file goes to the holding folder in turn, so nothing is lost by
    /// trying.
    pub fn put_back(&self, id: i64) -> R<()> {
        let h = self.held(false)?.into_iter().find(|h| h.id == id).ok_or("That original isn't held any more")?;
        self.db().execute("UPDATE held SET state='going-back' WHERE id=?1", [id]).map_err(e)?;
        let aside = h.held.with_file_name(format!("converted-{}", facts::name_of(&h.result)));
        if is_there(&h.held) == Some(true) {
            let now = self.now_at(&h.result, &h.made, &h.held)?;
            // Only when it stands where the original belongs or beside it, and is ours.
            if let Some(r) = now
                && is_there(&aside) == Some(false)
            {
                places::place(&r, &aside).map_err(|e| format!("The converted file can't be moved: {e}"))?;
            }
            self.step("converted-aside");
            places::place(&h.held, &h.path).map_err(|e| match e.kind() {
                std::io::ErrorKind::AlreadyExists => {
                    format!(
                        "Another file is now called {}. The original stays in {}",
                        h.path.display(),
                        h.held.display()
                    )
                }
                _ => format!("The original can't be moved back: {e}. It is in {}", h.held.display()),
            })?;
        } else if is_there(&h.path) != Some(true) {
            return Err(format!("The original isn't in {} any more, or its drive isn't there", h.held.display()));
        }
        let c = self.db();
        c.execute("UPDATE held SET state='back', said='Put back' WHERE id=?1", [id]).map_err(e)?;
        // 2: replaced once, but not any more, so it saves nothing.
        c.execute(
            "UPDATE history SET replaced=2 WHERE path=?1 AND result=?2 AND replaced=1",
            [h.path.to_string_lossy(), h.result.to_string_lossy()],
        )
        .map_err(e)?;
        c.execute(
            "INSERT OR REPLACE INTO marks VALUES(?1,'back','','',?2,?3,0,'','')",
            params![h.print, self.now(), h.path.to_string_lossy()],
        )
        .map_err(e)?;
        c.execute(
            "INSERT INTO history(at, path, result, folder, flow, flow_name, why, what, said, before, after, replaced, seconds) \
             VALUES(?1,?2,'','','','','You asked for it','put-back','The original is back in its place',?3,0,0,0)",
            params![self.now(), h.path.to_string_lossy(), int(h.size)],
        )
        .map_err(e)?;
        drop(c);
        self.changed();
        Ok(())
    }

    /// Where a file made here is now: under its own name, or renamed since. A link to the one that is to go is no other.
    fn now_at(&self, result: &Path, made: &str, not: &Path) -> R<Option<PathBuf>> {
        let is = |p: &Path| places::fingerprint(p).is_ok_and(|f| f == made) && !places::same_place(p, not);
        if is(result) {
            return Ok(Some(result.into()));
        }
        let all: Vec<String> = {
            let c = self.db();
            let mut q = c.prepare_cached("SELECT path FROM files WHERE print=?1").map_err(e)?;
            q.query_map([made], |r| r.get(0)).map_err(e)?.collect::<Result<_, _>>().map_err(e)?
        };
        Ok(all.into_iter().map(PathBuf::from).find(|p| is(p)))
    }

    /// Takes away originals whose days are over. Only ones whose converted file is there and whole: an original is never
    /// the last copy. Gives how many bytes became free.
    pub fn clear_held(&self) -> R<u64> {
        let now = self.now();
        let mut freed = 0;
        for h in self.held(true)?.into_iter().filter(|h| h.until <= now && matches!(h.state.as_str(), "held" | "back"))
        {
            let (gone, other) = match h.state.as_str() {
                "held" => (h.held.clone(), self.stands_in(&h)?),
                // The converted file that had to go. The original must be back.
                _ => (
                    h.held.with_file_name(format!("converted-{}", facts::name_of(&h.result))),
                    self.now_at(&h.path, &h.print, &h.held)?,
                ),
            };
            let print = if h.state == "held" { &h.print } else { &h.made };
            let said = match (is_there(&gone), other) {
                (None, _) => continue,
                (Some(true), None) => {
                    let why = "Kept: the converted file isn't where it was, so this may be the only copy";
                    self.db().execute("UPDATE held SET said=?2 WHERE id=?1", params![h.id, why]).map_err(e)?;
                    continue;
                }
                (Some(true), Some(o))
                    if places::same_place(&o, &gone) || !places::fingerprint(&gone).is_ok_and(|f| f == *print) =>
                {
                    let why = "Kept: another file is there now, or it can't be read";
                    self.db().execute("UPDATE held SET said=?2 WHERE id=?1", params![h.id, why]).map_err(e)?;
                    continue;
                }
                (Some(true), Some(_)) => {
                    if let Err(x) = disk::remove_file(&gone) {
                        log::failure(&format!("Not taken away: {}", gone.display()), &x.to_string());
                        continue;
                    }
                    freed += h.size;
                    "Taken away after its days were over"
                }
                (Some(false), _) => "It wasn't there any more",
            };
            clear_held(&gone);
            self.db().execute("UPDATE held SET state='gone', said=?2 WHERE id=?1", params![h.id, said]).map_err(e)?;
            self.changed();
        }
        Ok(freed)
    }

    /// The converted file, if it is there and can be played.
    fn stands_in(&self, h: &Held) -> R<Option<PathBuf>> {
        if let Some(p) = self.now_at(&h.result, &h.made, &h.held)? {
            return Ok(Some(p));
        }
        // Under its own name but changed since, as when tags or chapters were put in: then it must still be as long and
        // play.
        let same = facts::read(&h.result).is_ok_and(|f| (f.seconds - h.seconds).abs() < 1.5);
        let whole =
            || health::look(&h.result, Depth::Quick, &AtomicBool::new(false), &mut |_| {}).is_ok_and(|h| h.good());
        Ok((same && whole()).then(|| h.result.clone()))
    }

    /// Where an original waits that makes room.
    fn held_place(&self, root: &Path, j: &JobRow) -> PathBuf {
        let dir = root.join(HELD).join(places::job_name(j.job.id, j.lease, &self.id));
        dir.join(j.source.path.file_name().unwrap_or_default())
    }

    pub(crate) fn health_of(&self, print: &str) -> R<Option<Health>> {
        let c = self.db();
        let mut q = c
            .prepare_cached("SELECT depth, faults, seconds FROM health WHERE print=?1 ORDER BY at DESC, depth LIMIT 1")
            .map_err(e)?;
        q.query_row([print], |r| {
            Ok(Health {
                depth: if r.get::<_, String>(0)? == "full" { Depth::Full } else { Depth::Quick },
                faults: serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or_default(),
                seconds: r.get(2)?,
            })
        })
        .optional()
        .map_err(e)
    }
}

/// An original that made room for its successor.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Held {
    pub id: i64,
    /// Where it belongs.
    pub path: PathBuf,
    /// Where it is.
    pub held: PathBuf,
    pub result: PathBuf,
    pub print: String,
    pub made: String,
    pub size: u64,
    pub seconds: f64,
    pub at: i64,
    /// Until then it is held for certain.
    pub until: i64,
    /// `held`, `going-back`, `back` or `gone`.
    pub state: String,
    pub said: String,
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// As the converter names them: never the name of a file that is there.
fn free_name(src: &Path, dir: &Path, ext: &str) -> PathBuf {
    let p = Preset {
        engine: Engine::FFmpeg,
        group: String::new(),
        name: String::new(),
        about: String::new(),
        ext: ext.into(),
        args: Vec::new(),
        file: None,
    };
    convert::output(src, Some(dir), &p)
}

const OUTSIDE: &str = "The place for the result leads out of the chosen folder";
const ORIGIN: &str = "where-it-belongs.txt";

/// The holding folder explains itself, should the program or its data be gone.
fn note_origin(held: &Path, src: &Path) -> R<()> {
    let dir = held.parent().ok_or("The holding folder has no place")?;
    let no = |e: std::io::Error| format!("The holding folder can't be made: {e}");
    places::make_own(dir).map_err(no)?;
    let text = format!(
        "WittyMediaRenamer converted this file and keeps the original here for some days.\nIt belongs here:\n{}\n",
        src.display()
    );
    let to = dir.join(ORIGIN);
    if netfs::is_remote(&to) {
        return disk::write_whole(&to, text.as_bytes()).map_err(no);
    }
    // Made anew, so that it isn't written through a link.
    let _ = std::fs::remove_file(&to);
    std::fs::File::create_new(&to).and_then(|mut f| f.write_all(text.as_bytes())).map_err(no)
}

/// Takes the emptied folder of one original away.
fn clear_held(held: &Path) {
    if let Some(d) = held.parent().filter(|d| d.parent().is_some_and(|p| p.file_name().is_some_and(|n| n == HELD))) {
        let left = disk::read_dir(d).into_iter().flatten().flatten().any(|e| e.file_name() != ORIGIN);
        if !left {
            let _ = disk::remove_file(d.join(ORIGIN));
            let _ = disk::remove_dir(d);
            if let Some(p) = d.parent() {
                let _ = disk::remove_dir(p);
            }
        }
    }
}

fn sides(all: &[Side], video: &Path, notes: &mut Vec<String>, ours: impl Fn(&Path) -> bool) -> Vec<(PathBuf, PathBuf)> {
    let stem = video.file_stem().unwrap_or_default().to_string_lossy();
    let mut out = Vec::new();
    for s in all.iter().take(500) {
        // From a worker, so no more than an ending.
        let plain = s.tail.starts_with('.')
            && s.tail.len() < 60
            && s.tail.chars().all(|c| c.is_ascii_alphanumeric() || c == '.');
        if !plain || !ours(&s.file) {
            continue;
        }
        let to = video.with_file_name(format!("{stem}{}", s.tail));
        if is_there(&to) == Some(false) {
            out.push((s.file.clone(), to));
        } else {
            notes.push(format!("{} was there already", facts::name_of(&to)));
        }
    }
    out
}

/// Details from the file's own name and tags. Nothing is asked online.
fn details(file: &Path, how: Details) -> Vec<String> {
    let mut info = detect::detect(file, None);
    if let Some(v) = wmr_core::probe::ffprobe(file) {
        wmr_core::probe::fill_from_streams(&mut info, &v);
    }
    let a = metadata::About { info: &info, found: None, ep: None, names: None, titles: None, orders: &[] };
    let mode = match how {
        Details::Witty => metadata::Mode::Witty,
        Details::Standard => metadata::Mode::Standard,
        Details::Both => metadata::Mode::Both,
    };
    metadata::write(file, &a, mode, false).problems
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts::{Track, Video};
    use crate::recipe::{Hands, How, Make};

    #[test]
    fn a_preset_that_drops_tracks_replaces_nothing() {
        let make = Make {
            how: How::Copy,
            ext: "mkv".into(),
            videos: Vec::new(),
            sounds: Vec::new(),
            subtitles: Vec::new(),
            covers: Vec::new(),
            attached: Vec::new(),
            stereo: None,
            surround: Vec::new(),
            first_sound: false,
            chosen: false,
            hdr: Hdr::No,
        };
        let r = Recipe {
            flow: String::new(),
            flow_name: String::new(),
            digest: String::new(),
            hands: Hands::Processor,
            make: Some(make),
            take_out: Vec::new(),
            details: None,
            check: Default::default(),
            keep: Default::default(),
            into: String::new(),
        };
        let film = |sounds: usize, subtitles: usize| Facts {
            size: 1000,
            seconds: 60.0,
            video: Some(Video::default()),
            sounds: vec![Track::default(); sounds],
            subtitles: vec![Track::default(); subtitles],
            ..Facts::default()
        };
        let bad = |new: &Facts, replaces| judge(&r, &film(2, 3), new, replaces).len();
        assert_eq!(bad(&film(2, 3), true), 0);
        assert_eq!(bad(&film(1, 3), true), 1);
        assert_eq!(bad(&film(1, 0), true), 2);
        // The original stays, so nothing is lost.
        assert_eq!(bad(&film(1, 0), false), 0);
        assert_eq!(bad(&film(0, 3), false), 1);
    }
}
