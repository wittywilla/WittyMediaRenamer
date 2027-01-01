//! The steps the window and the command line share: scan, match, name, rename, undo.

use crate::disk;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::chars::{self, Chars};
use crate::lookup::{self, AIRED, Ep, Found, Order};
use crate::metadata::{self, About, Mode};
use crate::model::{Info, Kind};
use crate::pace::Pacer;
use crate::record::{self, Db};
use crate::rename::{self, Action, Batch, Folders, Step};
use crate::settings::Settings;
use crate::titles::{self, Names, Title};
use crate::{detect, template};

/// A file in the list.
#[derive(Debug, Clone, Default)]
pub struct Item {
    pub path: PathBuf,
    pub size: u64,
    pub info: Info,
    /// What was read before any lookup, to number episodes from again.
    pub read: Info,
    pub found: Option<Found>,
    pub ep: Option<Ep>,
    /// All names of the show, film, song or game, once a person changed them.
    pub names: Option<Arc<Names>>,
    /// The same for an episode's own title.
    pub titles: Option<Vec<Title>>,
    pub picked: bool,
    /// What becomes of characters most systems can't store, when this file differs from the rest.
    pub chars: Option<Chars>,
    pub problem: String,
}

impl Item {
    pub fn new(path: PathBuf, hint: Option<Kind>) -> Item {
        let info = detect::detect(&path, hint);
        let size = disk::seen(&path).map(|m| m.len()).unwrap_or(0);
        Item { size, picked: !info.locked, read: info.clone(), info, path, ..Item::default() }
    }

    pub fn name(&self) -> String {
        self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }
}

/// Finds media under some files and folders. Links are not followed, so a loop can't catch it.
pub fn scan(roots: &[PathBuf], stop: &AtomicBool, mut on: impl FnMut(PathBuf)) -> Vec<PathBuf> {
    let mut records = Vec::new();
    let mut todo: Vec<PathBuf> = roots.to_vec();
    todo.reverse();
    let mut seen = HashSet::new();
    let named: HashSet<&PathBuf> = roots.iter().collect();
    while let Some(p) = todo.pop() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let Ok(m) = disk::seen(&p) else { continue };
        if m.is_file() {
            if (named.contains(&p) || !detect::is_extra(&p)) && detect::is_media(&p) && seen.insert(p.clone()) {
                on(p);
            }
        } else if m.is_dir() {
            if disk::seen(&p.join(record::FILE)).is_ok() {
                records.push(p.clone());
            }
            let mut inside: Vec<PathBuf> = disk::read_dir(&p)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                .map(|e| e.path())
                .filter(|p| !detect::is_apps_own(p))
                .collect();
            // A video's seek previews go with it, and hold nothing to rename.
            inside.retain(|p| !rename::is_previews(p) || disk::seen(p).is_ok_and(|m| m.is_file()));
            // A disc's folder is one thing: what is in it keeps its names.
            if inside.iter().any(|i| i.ends_with("VIDEO_TS") || i.ends_with("BDMV")) {
                continue;
            }
            inside.sort_by_cached_key(|p| natural(&p.to_string_lossy()));
            inside.reverse();
            todo.extend(inside);
        }
    }
    records
}

/// "Episode 2" before "Episode 10".
pub fn natural(s: &str) -> Vec<(u64, String)> {
    let mut out: Vec<(u64, String)> = Vec::new();
    let mut num = String::new();
    for c in s.to_lowercase().chars() {
        if c.is_ascii_digit() && num.len() < 18 {
            num.push(c);
            continue;
        }
        if !num.is_empty() {
            out.push((num.parse().unwrap_or(0), String::new()));
            num.clear();
        }
        match out.last_mut().filter(|(n, _)| *n == u64::MAX) {
            Some((_, w)) => w.push(c),
            None => out.push((u64::MAX, c.to_string())),
        }
    }
    if !num.is_empty() {
        out.push((num.parse().unwrap_or(0), String::new()));
    }
    out
}

/// Files that are one lookup: the episodes of a show, or one of anything else.
pub fn lookup_key(i: &Info) -> String {
    let k = crate::text::key(&i.title);
    match i.kind {
        Kind::Episode | Kind::Anime => format!("{}|{k}|{}", i.kind.key(), i.year.unwrap_or(0)),
        Kind::Music | Kind::MusicVideo => {
            format!("music|{k}|{}|{}", crate::text::key(&i.artist), crate::text::key(&i.album))
        }
        Kind::Creator => format!("yt|{}", i.video_id),
        _ => format!("{}|{k}|{}", i.kind.key(), i.year.unwrap_or(0)),
    }
}

/// The likeliest titles, and the first of them in full. Below 0.72 nothing is chosen: a person should.
pub const SURE: f64 = 0.72;

pub fn find(st: &Settings, path: &Path, info: &Info) -> Result<(Vec<Found>, Option<Found>), String> {
    let all = if info.kind == Kind::Game { crate::games::identify(path, info)? } else { lookup::search(st, info)? };
    let best = match all.first().filter(|f| f.score >= SURE && !tied(info, &all)) {
        Some(f) => {
            let mut f = f.clone();
            let more = lookup::elsewhere(st, info, &all, &f);
            let known: Vec<Found> = all.iter().cloned().chain(more).collect();
            Arc::make_mut(&mut f.names).services = titles::services(&known, &f);
            let mut f = lookup::details(st, &f)?;
            if f.kind == Kind::Game {
                // The list's own name has the region and more in it.
                crate::companies::fill(st, &info.title, &mut f);
            }
            Some(f)
        }
        None => None,
    };
    Ok((all, best))
}

/// Whether another title fits as well, so that only a person can tell: two of one name from different years, and no year
/// in the file's name.
pub fn tied(info: &Info, all: &[Found]) -> bool {
    let Some(best) = all.first() else { return false };
    let key = |f: &Found| crate::text::key(&f.title);
    info.year.is_none()
        && info.ids.is_empty()
        && all.iter().skip(1).filter(|f| f.score >= SURE && best.score - f.score < 0.03 && f.kind == best.kind).any(|f| {
            // The same one at two services may differ by a year, or lack it.
            key(f) == key(best) && f.year.zip(best.year).is_some_and(|(a, b)| a.abs_diff(b) > 1)
        })
}

/// After a person gave an episode another number, as the names count it: its title, day and details follow, so that
/// nothing of the old one is kept.
pub fn corrected(item: &mut Item, orders: &[Order], n: &Numbering) {
    if item.found.is_none() || orders.is_empty() || !item.info.kind.is_series() {
        return;
    }
    let pick = |k: &str| orders.iter().find(|o| o.key == k).or(orders.first());
    let (Some(from), Some(to)) = (pick(&n.from), pick(&n.to)) else { return };
    let mut i = item.info.clone();
    i.date.clear();
    i.episode_title.clear();
    i.absolute = None;
    item.ep = if i.season.is_some() && !i.episodes.is_empty() { lookup::number(&mut i, to, to) } else { None };
    item.problem.clear();
    if item.ep.is_none() && !i.sxe().is_empty() {
        item.problem = format!("{} isn't in “{}”", i.sxe(), to.label);
    }
    // What the file is read as changes with it: another order chosen later starts from there.
    let mut back = i.clone();
    if item.ep.is_some() && lookup::number(&mut back, to, from).is_some() {
        (item.read.season, item.read.episodes, item.read.absolute) = (back.season, back.episodes, None);
    }
    item.info = i;
}

/// Which order a show's files are numbered in, and which to write.
#[derive(Debug, Clone, PartialEq)]
pub struct Numbering {
    pub from: String,
    pub to: String,
}

impl Default for Numbering {
    fn default() -> Self {
        Numbering { from: AIRED.into(), to: AIRED.into() }
    }
}

/// Gives a file its title, and an episode its number and name.
pub fn take(item: &mut Item, f: &Found, orders: &[Order], n: &Numbering) {
    let mut info = item.read.clone();
    item.problem.clear();
    item.ep = None;
    if f.kind == Kind::Game {
        crate::games::take(&mut info, f);
    } else {
        lookup::take(&mut info, f);
        if info.kind.is_series() {
            let pick = |k: &str| orders.iter().find(|o| o.key == k).or(orders.first());
            if let (Some(from), Some(to)) = (pick(&n.from), pick(&n.to)) {
                item.ep = lookup::number(&mut info, from, to);
                if item.ep.is_none() {
                    item.problem = format!("{} isn't in “{}”", item.read.sxe(), to.label);
                    info.confidence = info.confidence.min(50);
                }
            }
        }
    }
    item.info = info;
    item.found = Some(f.clone());
}

/// The characters in a file's new name that most systems can't store, before anything is done about them.
pub fn odd(item: &Item, st: &Settings) -> Vec<char> {
    if item.info.locked {
        return Vec::new();
    }
    name_of(item, st, &Chars::marking()).map(|n| chars::marked(&n)).unwrap_or_default()
}

fn name_of(item: &Item, st: &Settings, chars: &Chars) -> Result<String, String> {
    let i = &item.info;
    let pattern = st.pattern(i.kind);
    let pattern = if st.keep_format { template::keeping_format(pattern, i.kind) } else { pattern };
    // Numbered only by a date or across the show: there is no season to make a folder of.
    let pattern =
        if i.season.is_none() && i.kind.is_series() { pattern.replace("/Season {season:02}", "") } else { pattern };
    let old = item.path.file_stem().unwrap_or_default().to_string_lossy();
    template::render_with(&pattern, i, &old, chars)
}

/// The path a file has after this action.
pub fn path_for(item: &Item, st: &Settings, action: Action) -> Result<PathBuf, String> {
    if action == Action::Info { Ok(item.path.clone()) } else { new_path(item, st) }
}

/// The new path of a file: its own when it is to keep it.
pub fn new_path(item: &Item, st: &Settings) -> Result<PathBuf, String> {
    let i = &item.info;
    if i.locked {
        return Ok(item.path.clone());
    }
    if i.kind.is_series() && i.sxe().is_empty() {
        return Err("The episode number isn't known".into());
    }
    let name = name_of(item, st, item.chars.as_ref().unwrap_or(&st.chars))?;
    let here = item.path.parent().unwrap_or(Path::new("."));
    let root = if !st.output.trim().is_empty() { PathBuf::from(st.output.trim()) } else { home_of(here, &name) };
    if chars::has_odd(&name.replace('/', "")) && chars::refuses(&root) {
        let bad: Vec<String> =
            chars::ODD.iter().filter(|c| **c != '/' && name.contains(**c)).map(char::to_string).collect();
        return Err(format!("This drive can't store {} in a name: choose a replacement", bad.join(" ")));
    }
    Ok(rename::target(&item.path, &root, &name))
}

/// Without an output folder, files stay where they are: folders they are in already, by name, aren't made again
/// inside themselves.
fn home_of(here: &Path, name: &str) -> PathBuf {
    let folders: Vec<&str> = name.split('/').rev().skip(1).collect();
    let mut at = here.to_path_buf();
    // From the deepest: "Show (2020)/Season 01" matches the two folders it is in.
    for skip in 0..folders.len() {
        let rest = &folders[skip..];
        let mut up = here.to_path_buf();
        let same = rest.iter().all(|f| {
            let ok = up.file_name().is_some_and(|n| same_folder(&n.to_string_lossy(), f));
            up.pop();
            ok
        });
        if same {
            at = up;
            break;
        }
    }
    at
}

fn same_folder(have: &str, want: &str) -> bool {
    if have.eq_ignore_ascii_case(want) {
        return true;
    }
    let (a, b) = (detect::season_of_dir(have), detect::season_of_dir(want));
    crate::text::rx!(ONLY, r"(?i)^(?:season|series|s|specials?)[\s._-]*\d*$");
    if ONLY.is_match(have) || ONLY.is_match(want) {
        return ONLY.is_match(have) && ONLY.is_match(want) && a.is_some() && a == b;
    }
    // "The.Show.2020.1080p" is the folder of "The Show (2020)", and gets that name by the move.
    crate::text::rx!(TAIL, r"\s*[\[({].*$");
    let bare = crate::text::key(&TAIL.replace(want, ""));
    !bare.is_empty()
        && (crate::text::key(&crate::text::spaced(&TAIL.replace(have, ""))) == bare
            || crate::text::key(&detect::dir_title(have).0) == bare)
}

#[derive(Debug, Default)]
pub struct Outcome {
    pub batch: Batch,
    pub failed: Vec<(Step, String)>,
    pub notes: Vec<String>,
    /// Old path to new, for the files themselves.
    pub moved: HashMap<PathBuf, PathBuf>,
    /// Why some details of a renamed file couldn't be written, by its old path.
    pub lacking: HashMap<PathBuf, String>,
}

/// What a rename job is asked to do.
#[derive(Debug, Clone, Copy)]
pub struct Order2 {
    pub action: Action,
    pub metadata: Mode,
}

/// Renames, then writes the details, then the record. `orders` gives a show's orders by its source and id.
pub fn run(
    items: &[(Item, PathBuf)],
    st: &Settings,
    what: Order2,
    orders: &HashMap<String, Vec<Order>>,
    db: Option<&mut Db>,
    mut on: impl FnMut(&str, usize, usize) -> bool,
) -> Result<Outcome, String> {
    let mut folders = Folders::default();
    let mut steps: Vec<Step> = Vec::new();
    let mut claimed = HashSet::new();
    let mut unlinked = 0;
    for (it, to) in items {
        for s in folders.steps_for(&it.path, to, &it.info) {
            if matches!(what.action, Action::HardLink | Action::SymLink)
                && rename::is_previews(&s.from)
                && rename::is_folder(&s.from)
            {
                unlinked += 1;
                continue;
            }
            // Two videos can share a subtitle by name; the first takes it.
            if claimed.insert(s.from.clone()) {
                steps.push(s);
            }
        }
    }
    let (batch, failed) = rename::apply(&steps, what.action, &Pacer::new(st), |i, n| on("Renaming", i, n))?;
    let mut out = Outcome { batch, failed, ..Outcome::default() };
    if unlinked > 0 {
        out.notes.push(format!(
            "Folders of seek previews can't be linked, so {unlinked} stayed only beside the first video. Copying takes them along"
        ));
    }
    let done: HashSet<PathBuf> = out.batch.steps.iter().map(|s| s.to.clone()).collect();
    for (it, to) in items {
        if done.contains(to) || (it.path == *to && disk::exists(to)) {
            out.moved.insert(it.path.clone(), to.clone());
        }
    }
    if what.metadata != Mode::None {
        let mut written: Vec<PathBuf> = Vec::new();
        rename::details_for(&out.batch.id);
        for (n, (it, to)) in items.iter().enumerate().filter(|(_, (it, _))| out.moved.contains_key(&it.path)) {
            if !on("Writing details", n, items.len()) {
                out.notes.push("Stopped before every file had its details".into());
                break;
            }
            let none = Vec::new();
            let os = it.found.as_ref().and_then(|f| orders.get(&show_key(f))).unwrap_or(&none);
            let w = metadata::write_with(
                to,
                &About {
                    info: &it.info,
                    found: it.found.as_ref(),
                    ep: it.ep.as_ref(),
                    names: it.names.as_deref(),
                    titles: it.titles.as_deref(),
                    orders: os,
                },
                what.metadata,
                st.want(),
                st.keep_name.then(|| it.name()).as_deref(),
            );
            written.extend(w.made.iter().map(|m| m.path.clone()));
            out.batch.made.extend(w.made);
            if let Some(p) = w.problems.first() {
                out.lacking.insert(it.path.clone(), p.clone());
            }
            out.notes.extend(w.problems);
        }
        rename::details_for("");
        crate::settings::flush(&written);
    }
    if !out.batch.steps.is_empty() || !out.batch.made.is_empty() {
        let mut safe = true;
        if let Some(db) = db
            && let Err(e) = db.save(&out.batch)
        {
            out.notes.push(e);
            safe = false;
        }
        if st.record_files {
            out.notes.extend(record::write_files(&out.batch));
        }
        if safe {
            rename::settle(&out.batch);
        }
    } else {
        rename::settle(&out.batch);
    }
    Ok(out)
}

pub fn show_key(f: &Found) -> String {
    format!("{:?}:{}", f.source, f.id)
}

/// Puts a batch back and takes it out of the records.
pub fn undo(b: &mut Batch, st: &Settings, db: Option<&mut Db>) -> Vec<(Step, String)> {
    let all = b.clone();
    let (failed, way) = rename::undo_open(b, &Pacer::new(st));
    record::forget_files(&all, if b.undone { &[] } else { &b.steps });
    // If the history can't be told now, the journal tells it at the next start.
    if db.is_none_or(|db| db.save(b).is_ok())
        && let Some(w) = way
    {
        rename::settle(&w);
    }
    failed
}
