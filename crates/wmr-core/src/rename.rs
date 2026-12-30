//! Moves files, never over another, and can put them all back.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::disk as fs;
use crate::model::Info;
use crate::pace::Pacer;
use crate::text::ext_of;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    #[default]
    Move,
    Copy,
    HardLink,
    SymLink,
}

impl Action {
    pub const ALL: [Action; 4] = [Action::Move, Action::Copy, Action::HardLink, Action::SymLink];
    pub fn label(self) -> &'static str {
        match self {
            Action::Move => "Rename / move",
            Action::Copy => "Copy",
            Action::HardLink => "Hard link",
            Action::SymLink => "Symbolic link",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    pub from: PathBuf,
    pub to: PathBuf,
    /// What the file was taken for. A subtitle or picture that only went along has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub info: Option<Box<Info>>,
}

/// A file made along the way, and what was in it: one changed since then isn't taken away by an undo.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Made {
    pub path: PathBuf,
    pub crc: u32,
}

impl Made {
    pub fn of(path: &Path) -> Option<Made> {
        Some(Made { path: path.to_path_buf(), crc: crc32fast::hash(&fs::read(path).ok()?) })
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Batch {
    pub id: String,
    pub when: String,
    pub action: Action,
    pub steps: Vec<Step>,
    /// Files made along the way, such as metadata.
    pub made: Vec<Made>,
    pub undone: bool,
    /// Read from a `.wittymediarenamer` file.
    pub imported: bool,
}

/// The new path of a file: `name` is what a pattern gave, under `root`.
pub fn target(file: &Path, root: &Path, name: &str) -> PathBuf {
    let ext = ext_of(&file.to_string_lossy());
    let mut p = root.to_path_buf();
    p.extend(name.split('/'));
    if !ext.is_empty() {
        // Not `with_extension`: "Dr. Lantern" would lose its end.
        let mut s = p.into_os_string();
        s.push(".");
        s.push(ext);
        p = s.into();
    }
    p
}

/// What lies in each folder, read once: a folder of ten thousand files is listed one time, not ten thousand.
#[derive(Default)]
pub struct Folders(HashMap<PathBuf, Folder>);

#[derive(Default)]
struct Folder {
    names: BTreeSet<String>,
    media: HashSet<String>,
}

impl Folders {
    fn get(&mut self, dir: &Path) -> &Folder {
        self.0.entry(dir.to_path_buf()).or_insert_with(|| {
            let mut f = Folder::default();
            for e in
                fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            {
                let n = e.file_name().to_string_lossy().into_owned();
                if let Some(i) = n.rfind('.').filter(|_| crate::detect::is_media(&dir.join(&n))) {
                    f.media.insert(n[..i].to_owned());
                }
                f.names.insert(n);
            }
            f
        })
    }

    /// Files that belong to another and go with it: subtitles, `.nfo`, `.wittyinfo`, `-poster.jpg`. Each with what
    /// stands after the shared name.
    pub fn companions(&mut self, file: &Path) -> Vec<(PathBuf, String)> {
        const EXTS: &[&str] = &[
            "srt",
            "ass",
            "ssa",
            "vtt",
            "sub",
            "idx",
            "sup",
            "smi",
            "ttml",
            "mks",
            "nfo",
            "xml",
            "edl",
            "txt",
            "json",
            "lrc",
            "jpg",
            "jpeg",
            "png",
            "webp",
            "tbn",
            "bif",
            "wittyinfo",
            "wittyaudio",
            "wittyplay",
            "bak",
        ];
        let (Some(dir), Some(stem)) = (file.parent(), file.file_stem().map(|s| s.to_string_lossy().into_owned()))
        else {
            return Vec::new();
        };
        let own = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let f = self.get(dir);
        f.names
            .range(stem.clone()..)
            .take_while(|n| n.starts_with(&stem))
            .filter(|n| **n != own && EXTS.contains(&ext_of(n).as_str()))
            .filter_map(|n| {
                let rest = &n[stem.len()..];
                if !rest.starts_with(['.', '-', '_', ' ']) {
                    return None;
                }
                // "Show 1" must not take what belongs to "Show 1.5": the longest media name wins.
                let better = rest.char_indices().skip(1).any(|(i, _)| f.media.contains(&n[..stem.len() + i]));
                (!better).then(|| (dir.join(n), rest.to_owned()))
            })
            .collect()
    }

    /// All the steps for a file: itself first, then what goes with it.
    pub fn steps_for(&mut self, file: &Path, to: &Path, info: &Info) -> Vec<Step> {
        let mut v = vec![Step { from: file.to_path_buf(), to: to.to_path_buf(), info: Some(Box::new(info.clone())) }];
        v.extend(self.companions(file).into_iter().map(|(from, tail)| Step {
            from,
            to: with_tail(to, &tail),
            info: None,
        }));
        v
    }
}

fn with_tail(target: &Path, tail: &str) -> PathBuf {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let ext = ext_of(&name);
    let stem = if ext.is_empty() { &name[..] } else { &name[..name.len() - ext.len() - 1] };
    target.with_file_name(format!("{stem}{tail}"))
}

fn fold(p: &Path) -> String {
    p.to_string_lossy().to_lowercase()
}

/// What is in the way, by step number. Two names that differ only in capitals are the same on most disks.
pub fn conflicts(steps: &[Step], action: Action) -> HashMap<usize, String> {
    let leaving: HashSet<String> = if action == Action::Move {
        steps.iter().filter(|s| s.from != s.to).map(|s| fold(&s.from)).collect()
    } else {
        HashSet::new()
    };
    // Each server's folder is listed afresh once, rather than asked about every name.
    let far: HashSet<&Path> =
        steps.iter().filter_map(|s| s.to.parent()).filter(|d| witty_netfs::is_remote(d)).collect();
    far.into_iter().for_each(fs::forget);
    let there = |p: &Path| if witty_netfs::is_remote(p) { fs::taken(p) } else { fs::symlink_metadata(p).is_ok() };
    let mut taken: HashMap<String, usize> = HashMap::new();
    let mut out = HashMap::new();
    for (i, s) in steps.iter().enumerate() {
        // The journal and the history are text: a name that isn't could not be put back.
        if s.from.to_str().is_none() || s.to.to_str().is_none() {
            out.insert(i, "Its name has signs that can't be read as text, so it was left alone".into());
            continue;
        }
        if let Some(first) = taken.insert(fold(&s.to), i) {
            let other = steps[first].from.file_name().unwrap_or_default().to_string_lossy().into_owned();
            out.insert(i, format!("{other} would get the same name"));
            taken.insert(fold(&s.to), first);
        } else if s.from != s.to && there(&s.to) && !leaving.contains(&fold(&s.to)) && !same_entry(&s.from, &s.to) {
            out.insert(i, "A file with this name is already there".into());
        }
    }
    out
}

fn other_disk(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::CrossesDevices
}

/// What is at a path: `None` when that can't be told, as on a drive that isn't answering.
fn look(p: &Path) -> Option<bool> {
    match fs::symlink_metadata(p) {
        Ok(_) => Some(true),
        Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => Some(false),
        Err(_) => None,
    }
}

fn there(p: &Path) -> bool {
    look(p) == Some(true)
}

/// Whether two names are the same entry of a folder, which the disk doesn't tell apart: other capitals, or an accent
/// written another way.
fn same_entry(a: &Path, b: &Path) -> bool {
    if witty_netfs::is_remote(a) || witty_netfs::is_remote(b) {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let of = |p: &Path| std::fs::symlink_metadata(p).ok().map(|m| (m.dev(), m.ino(), m.nlink(), m.len()));
        match (of(a), of(b)) {
            // With more names than one, only capitals are sure to be the same. Some disks give every empty file the same
            // number.
            (Some(x), Some(y)) if x == y => x.2 == 1 && x.3 > 0 || fold(a) == fold(b),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

/// The hidden name of a copy that isn't whole yet. Short, however long the file's own name is.
fn half(to: &Path, id: &str) -> PathBuf {
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    to.with_file_name(format!(".wmr-{id}-{:08x}.tmp", crc32fast::hash(name.as_bytes())))
}

/// Copies to a hidden name first, so a half copy never looks like a whole one.
fn copy(from: &Path, to: &Path, id: &str, moving: bool) -> io::Result<()> {
    let tmp = half(to, id);
    let done = fs::copy(from, &tmp).and_then(|n| {
        if n != fs::metadata(from)?.len() {
            return Err(io::Error::other("the copy came out a different size"));
        }
        // Both ends must hold the same, too: a network can lose what a size doesn't show.
        if (witty_netfs::is_remote(from) || witty_netfs::is_remote(&tmp)) && !same(from, &tmp) {
            return Err(io::Error::other("the copy came out different"));
        }
        if !witty_netfs::is_remote(&tmp) {
            // Only Windows needs leave to write for these, and a copy of a locked file has none.
            let f = std::fs::File::options().read(true).write(cfg!(windows)).open(&tmp);
            if let (Ok(f), Ok(t)) = (&f, fs::metadata(from).and_then(|m| m.modified())) {
                let _ = f.set_modified(t);
            }
            // The first is about to go: the copy must be on the disk itself, not on its way there.
            if moving && let Ok(f) = f {
                crate::disk::to_disk(&f)?;
            }
        }
        place(&tmp, to)
    });
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}

/// A rename that refuses to replace. An empty file claims the new name, which only one can do, and only that is replaced.
///
/// Not by a hard link and taking the old name away: two programs can both be told that they took it, and the file is
/// there twice. A rename has one winner.
fn place(from: &Path, to: &Path) -> io::Result<()> {
    // Servers refuse to replace by themselves, or are asked first.
    if witty_netfs::is_remote(from) || witty_netfs::is_remote(to) {
        return fs::rename(from, to);
    }
    let what = std::fs::symlink_metadata(from)?;
    if same_entry(from, to) {
        return std::fs::rename(from, to);
    }
    if what.is_dir() {
        if look(to) != Some(false) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        return std::fs::rename(from, to);
    }
    drop(std::fs::File::create_new(to)?);
    if std::fs::symlink_metadata(to)?.len() > 0 {
        // Someone has filled it already: it is theirs.
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    std::fs::rename(from, to).inspect_err(|_| {
        if std::fs::symlink_metadata(to).is_ok_and(|m| m.len() == 0) {
            let _ = std::fs::remove_file(to);
        }
    })
}

/// The copy has its name: takes the first away. When that is refused, the copy goes again, so the file isn't there
/// twice.
fn drop_first(from: &Path, to: &Path) -> io::Result<()> {
    let Err(e) = fs::remove_file(from) else { return Ok(()) };
    match look(from) {
        Some(true) => {
            let _ = fs::remove_file(to);
            Err(e)
        }
        Some(false) => Ok(()),
        None => Err(io::Error::new(e.kind(), format!("{e}. It may be there twice, also as {}", to.display()))),
    }
}

/// Keeps another copy of this program from moving the same file to another disk at the same moment.
#[cfg(unix)]
fn claim(from: &Path) -> io::Result<Option<std::fs::File>> {
    if witty_netfs::is_remote(from) {
        return Ok(None);
    }
    let f = std::fs::File::open(from)?;
    match f.try_lock() {
        Err(std::fs::TryLockError::WouldBlock) => Err(io::Error::other("another program is busy with this file")),
        // The other may have been done with it just before.
        _ => std::fs::symlink_metadata(from).map(|_| Some(f)),
    }
}

/// Elsewhere a lock would keep the file from being read, and an open file can't go twice.
#[cfg(not(unix))]
fn claim(_: &Path) -> io::Result<Option<std::fs::File>> {
    Ok(None)
}

fn move_file(from: &Path, to: &Path, id: &str) -> io::Result<()> {
    match place(from, to) {
        Err(e) if other_disk(&e) => {
            let _mine = claim(from)?;
            copy(from, to, id, true)?;
            drop_first(from, to)
        }
        r => r,
    }
}

fn one(action: Action, from: &Path, to: &Path, id: &str) -> io::Result<()> {
    // The folders this makes, deepest first: taken away again when the file doesn't get there.
    let mut new: Vec<&Path> = Vec::new();
    if let Some(d) = to.parent() {
        if !witty_netfs::is_remote(d) {
            new.extend(d.ancestors().take_while(|a| !a.as_os_str().is_empty() && look(a) == Some(false)));
        }
        fs::create_dir_all(d)?;
    }
    let done = put(action, from, to, id);
    if done.is_err() {
        // Only an empty one goes.
        let _ = new.into_iter().try_for_each(fs::remove_dir);
    }
    done
}

fn put(action: Action, from: &Path, to: &Path, id: &str) -> io::Result<()> {
    if action != Action::Move && fs::symlink_metadata(to).is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    match action {
        Action::Move => move_file(from, to, id),
        Action::Copy => copy(from, to, id, false),
        Action::HardLink | Action::SymLink if witty_netfs::is_remote(from) || witty_netfs::is_remote(to) => {
            Err(io::Error::new(io::ErrorKind::Unsupported, "links can't be made on servers: choose move or copy"))
        }
        Action::HardLink => std::fs::hard_link(from, to),
        #[cfg(unix)]
        Action::SymLink => std::os::unix::fs::symlink(from, to),
        #[cfg(windows)]
        Action::SymLink => std::os::windows::fs::symlink_file(from, to),
    }
}

/// What becomes of a file that had stepped aside for others when its batch ended early. The first two are told before they are tried, so that a crash
/// in the middle can't take one for the other.
enum End {
    GoingBack,
    GoingOn,
    /// Under its new name.
    Done,
    /// Under its old name.
    Back,
    /// Neither could be had. Why, and what it is called now.
    Odd(String),
}

/// Files that are still aside when a batch ends early: each gets its old name back. When another file of the batch has
/// that by now, it gets the new name it was to have, as half a swap can't be left.
fn end_aside<'a>(rest: &[(&'a Step, &'a Path)], id: &str, mut on: impl FnMut(usize, End)) {
    let mut by_old: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, (s, _)) in rest.iter().enumerate() {
        by_old.entry(fold(&s.from)).or_default().push(i);
    }
    let mut open = vec![true; rest.len()];
    let mut forward: Vec<usize> = (0..rest.len()).filter(|i| there(&rest[*i].0.from)).collect();
    let mut next = 0;
    loop {
        // First all those whose old name is taken: each may take the old name of another.
        if let Some(i) = forward.pop() {
            if !open[i] {
                continue;
            }
            open[i] = false;
            let (s, tmp) = rest[i];
            on(i, End::GoingOn);
            match one(Action::Move, tmp, &s.to, id) {
                Ok(()) => {
                    on(i, End::Done);
                    forward.extend(by_old.get(&fold(&s.to)).into_iter().flatten().filter(|n| open[**n]));
                }
                Err(e) => on(i, odd(s, tmp, &e)),
            }
            continue;
        }
        let Some(i) = (next..rest.len()).find(|i| open[*i]) else { return };
        next = i;
        let (s, tmp) = rest[i];
        on(i, End::GoingBack);
        match place(tmp, &s.from) {
            Ok(()) => {
                open[i] = false;
                on(i, End::Back);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => forward.push(i),
            Err(e) => {
                open[i] = false;
                on(i, odd(s, tmp, &e));
            }
        }
    }
}

/// Its names are taken: next to the old one, under a name a person can see.
fn odd(s: &Step, tmp: &Path, e: &io::Error) -> End {
    let n = s.from.file_name().unwrap_or_default().to_string_lossy();
    for k in 1..100 {
        let mark = if k == 1 { "(recovered)".to_owned() } else { format!("(recovered {k})") };
        let p = s.from.with_file_name(format!("{mark} {n}"));
        match place(tmp, &p) {
            Ok(()) => return End::Odd(format!("It is now called {} ({e})", p.display())),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(_) => break,
        }
    }
    End::Odd(format!("It is now called {} ({e})", tmp.display()))
}

/// Does the steps. Gives what was done, and what went wrong with each that wasn't.
///
/// What is planned is written down before the first file is touched, so [`recover`] can finish the story after a crash.
/// `on` is told of each step, and stops the rest by giving `false`; what was done stays done.
pub fn apply(
    steps: &[Step],
    action: Action,
    pacer: &Pacer,
    on: impl FnMut(usize, usize) -> bool,
) -> Result<(Batch, Vec<(Step, String)>), String> {
    carry_out(steps, action, pacer, on, None)
}

/// `undoes` is the batch these steps put back.
fn carry_out(
    steps: &[Step],
    action: Action,
    pacer: &Pacer,
    mut on: impl FnMut(usize, usize) -> bool,
    undoes: Option<&Batch>,
) -> Result<(Batch, Vec<(Step, String)>), String> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let now = jiff::Timestamp::now();
    let mut batch = Batch {
        id: format!(
            "{}-{:04x}-{}",
            now.as_millisecond(),
            std::process::id() & 0xffff,
            COUNT.fetch_add(1, Ordering::Relaxed)
        ),
        when: now.to_string(),
        action,
        ..Batch::default()
    };
    let blocked = conflicts(steps, action);
    let mut failed: Vec<(Step, String)> = blocked.iter().map(|(i, why)| (steps[*i].clone(), why.clone())).collect();
    let todo: Vec<&Step> =
        steps.iter().enumerate().filter(|(i, s)| !blocked.contains_key(i) && s.from != s.to).map(|(_, s)| s).collect();

    // Names that swap, or a file whose new name another still has: those step aside first.
    let sources: HashSet<String> = todo.iter().map(|s| fold(&s.from)).collect();
    let wanted: HashSet<String> = todo.iter().map(|s| fold(&s.to)).filter(|t| sources.contains(t)).collect();
    let mut aside: HashMap<PathBuf, PathBuf> = HashMap::new();
    if action == Action::Move {
        for (n, s) in todo.iter().enumerate().filter(|(_, s)| wanted.contains(&fold(&s.from))) {
            aside.insert(s.from.clone(), s.from.with_file_name(format!(".wmr-{}-{n}.tmp", batch.id)));
        }
    }
    let mut journal = Journal {
        batch: Batch { steps: todo.iter().map(|s| (*s).clone()).collect(), ..batch.clone() },
        aside: aside.clone().into_iter().collect(),
        ready: aside.is_empty(),
        undoes: undoes.cloned(),
        first: String::new(),
    };
    let no = |e: io::Error| format!("Nothing was renamed: the safety journal couldn't be written ({e})");
    let _ = fs::create_dir_all(journal_dir());
    hold(&batch.id);
    journal.write().map_err(|e| {
        settle(&batch);
        no(e)
    })?;
    if !aside.is_empty() {
        aside.retain(|from, tmp| fs::rename(from, tmp).is_ok());
        // From here on, a file that is no longer aside has its new name.
        journal.aside = aside.clone().into_iter().collect();
        journal.ready = true;
        if let Err(e) = journal.write() {
            let rest: Vec<(&Step, &Path)> =
                todo.iter().filter_map(|s| Some((*s, aside.get(&s.from)?.as_path()))).collect();
            let mut stuck = String::new();
            end_aside(&rest, &batch.id, |_, end| {
                if let End::Odd(why) = end {
                    stuck = format!("{stuck}. {why}");
                }
            });
            settle(&batch);
            return Err(no(e) + &stuck);
        }
    }
    drop(journal);
    let mut not = Not::new(&batch.id);
    let mut stopped_at = None;
    for (i, s) in todo.iter().enumerate() {
        if !on(i, todo.len()) {
            stopped_at = Some(i);
            break;
        }
        let from = aside.get(&s.from).unwrap_or(&s.from);
        match one(action, from, &s.to, &batch.id) {
            Ok(()) => {
                batch.steps.push((*s).clone());
                if i + 1 < todo.len() && !pacer.wait(&s.to, batch.steps.len(), || on(i + 1, todo.len())) {
                    stopped_at = Some(i + 1);
                    break;
                }
            }
            Err(e) => {
                not.add(i);
                let mut why = if e.kind() == io::ErrorKind::AlreadyExists {
                    "A file with this name is already there".into()
                } else {
                    e.to_string()
                };
                if let Some(tmp) = aside.get(&s.from)
                    && let Err(e) = place(tmp, &s.from)
                    && let End::Odd(more) = odd(s, tmp, &e)
                {
                    why = format!("{why}. {more}");
                }
                failed.push(((*s).clone(), why));
            }
        }
    }
    if let Some(at) = stopped_at {
        let (mut rest, mut numbers): (Vec<(&Step, &Path)>, Vec<usize>) = Default::default();
        for (i, s) in todo.iter().enumerate().skip(at) {
            match aside.get(&s.from) {
                Some(tmp) => {
                    rest.push((s, tmp));
                    numbers.push(i);
                }
                None => not.add(i),
            }
        }
        end_aside(&rest, &batch.id, |i, end| match end {
            End::GoingBack => not.add(numbers[i]),
            End::GoingOn => not.take_back(numbers[i]),
            End::Done => batch.steps.push(rest[i].0.clone()),
            End::Back => {}
            End::Odd(why) => {
                not.add(numbers[i]);
                failed.push((rest[i].0.clone(), why));
            }
        });
    }
    if action == Action::Move {
        clear_left(batch.steps.iter().map(|s| (s.from.parent(), s.to.parent())));
    }
    Ok((batch, failed))
}

/// Clears each folder once, however many files left it.
fn clear_left<'a>(moves: impl Iterator<Item = (Option<&'a Path>, Option<&'a Path>)>) {
    let mut seen = HashSet::new();
    for (from, to) in moves {
        if seen.insert(from) {
            clear_empty(from, to);
        }
    }
}

/// What a batch set out to do. It is on disk while the batch runs, and until the batch is safely recorded.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Journal {
    batch: Batch,
    /// Files that stepped aside, by their old path.
    aside: Vec<(PathBuf, PathBuf)>,
    /// All of those have stepped aside. Before that, no step was done.
    #[serde(default = "yes")]
    ready: bool,
    /// The batch that this one puts back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    undoes: Option<Batch>,
    /// What is left of another batch, whose name its hidden files have.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    first: String,
}

fn yes() -> bool {
    true
}

fn journal_dir() -> PathBuf {
    crate::settings::data_dir().join("journal")
}

fn journal_file(id: &str, end: &str) -> PathBuf {
    journal_dir().join(format!("{id}.{end}"))
}

impl Journal {
    fn write(&self) -> io::Result<()> {
        fs::create_dir_all(journal_dir())?;
        let json = serde_json::to_vec(self).map_err(io::Error::other)?;
        crate::settings::write_whole(&journal_file(&self.batch.id, "json"), &json, false)
    }
}

/// Batches this program is busy with. The lock tells another copy of it that they aren't left from a crash; the system
/// lets go of it when a program ends, however that comes about.
static HELD: Mutex<BTreeMap<String, Option<std::fs::File>>> = Mutex::new(BTreeMap::new());

fn held() -> std::sync::MutexGuard<'static, BTreeMap<String, Option<std::fs::File>>> {
    HELD.lock().unwrap_or_else(|e| e.into_inner())
}

/// Takes a batch for this program. Gives `false` when it is another's, or taken already.
fn hold(id: &str) -> bool {
    let mut all = held();
    if all.contains_key(id) {
        return false;
    }
    let path = journal_file(id, "lock");
    let mut f = None;
    for _ in 0..10 {
        f = std::fs::File::options().create(true).truncate(false).write(true).open(&path).ok();
        if f.as_ref().is_some_and(|f| matches!(f.try_lock(), Err(std::fs::TryLockError::WouldBlock))) {
            return false;
        }
        // Another copy, tidying up, may have taken it away before it was locked.
        if path.exists() {
            break;
        }
    }
    // A disk without locks gives none: then the batch is only known here.
    all.insert(id.to_owned(), f);
    true
}

/// Batches as [`recover`] gave them, with the undo that was cut short and still has its journal.
static UNDOING: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

/// The batch is recorded: its journal isn't needed.
pub fn settle(b: &Batch) {
    let undo = UNDOING.lock().unwrap_or_else(|e| e.into_inner()).remove(&b.id);
    if let Some(id) = undo {
        settle(&Batch { id, ..Batch::default() });
    }
    // The journal itself first: what is left without it means nothing.
    for end in ["json", "not", "made"] {
        let _ = std::fs::remove_file(journal_file(&b.id, end));
    }
    let lock = held().remove(&b.id);
    drop(lock);
    let _ = std::fs::remove_file(journal_file(&b.id, "lock"));
}

/// Steps that weren't done, by number. Without it, a file someone else put in the place of a new name could be taken for
/// ours after a crash. The last word on a step counts.
struct Not {
    path: PathBuf,
    file: Option<std::fs::File>,
}

impl Not {
    fn new(id: &str) -> Not {
        Not { path: journal_file(id, "not"), file: None }
    }
    fn line(&mut self, text: String) {
        if self.file.is_none() {
            self.file = std::fs::File::options().create(true).append(true).open(&self.path).ok();
        }
        if let Some(f) = &mut self.file {
            let _ = f.write_all(text.as_bytes());
        }
    }
    fn add(&mut self, i: usize) {
        self.line(format!("{i}\n"));
    }
    fn take_back(&mut self, i: usize) {
        self.line(format!("+{i}\n"));
    }
    fn read(&self) -> HashSet<usize> {
        let mut all = HashSet::new();
        for l in std::fs::read_to_string(&self.path).unwrap_or_default().lines() {
            match l.strip_prefix('+') {
                Some(n) => n.parse().ok().map(|n: usize| all.remove(&n)),
                None => l.parse().ok().map(|n| all.insert(n)),
            };
        }
        all
    }
}

thread_local! {
    /// The batch that details are written for.
    static FOR: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// Details written from here on, by this thread, go with this batch. With an empty id, with none.
pub(crate) fn details_for(id: &str) {
    FOR.with_borrow_mut(|f| id.clone_into(f));
}

/// Writes a file of details. A new one is noted beside the journal first, so that it can go again after a crash.
pub(crate) fn write_detail(path: &Path, data: &[u8], private: bool) -> io::Result<()> {
    if look(path) != Some(false) {
        // What was there before can't be made again.
        return crate::settings::write_whole(path, data, private);
    }
    FOR.with_borrow(|id| {
        if !id.is_empty() {
            let mut line = serde_json::to_vec(&Made { path: path.to_path_buf(), crc: crc32fast::hash(data) })?;
            line.push(b'\n');
            std::fs::File::options().create(true).append(true).open(journal_file(id, "made"))?.write_all(&line)?;
        }
        crate::settings::write_soon(path, data, private)
    })
}

fn read_made(id: &str) -> Vec<Made> {
    let t = std::fs::read_to_string(journal_file(id, "made")).unwrap_or_default();
    let all: Vec<Made> = t.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    // A power cut can leave one empty that wasn't.
    for m in all.iter().filter(|m| m.crc != 0 && fs::metadata(&m.path).is_ok_and(|f| f.is_file() && f.len() == 0)) {
        let _ = fs::remove_file(&m.path);
    }
    all
}

/// After a crash or a power cut: puts files that had stepped aside back under a proper name, and gives each batch as far
/// as it got, to be recorded and, if wanted, undone. One that another copy of the program is busy with is left to it.
pub fn recover() -> Vec<Batch> {
    let mut out = Vec::new();
    let mut ids = BTreeSet::new();
    for e in std::fs::read_dir(journal_dir()).into_iter().flatten().flatten() {
        let p = e.path();
        match (p.extension().and_then(|x| x.to_str()), p.file_stem().and_then(|s| s.to_str())) {
            // The rest without its journal is left from a crash before anything was touched, or after all was recorded.
            (Some("json" | "lock" | "not" | "made"), Some(id)) if !id.starts_with('.') => {
                ids.insert(id.to_owned());
            }
            (Some("tmp"), _) => {
                let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
                if old.is_some_and(|t| t > Duration::from_secs(86_400)) {
                    let _ = std::fs::remove_file(p);
                }
            }
            _ => {}
        }
    }
    // The oldest first: a later one may go on from it.
    for id in ids.into_iter().filter(|i| hold(i)) {
        let (path, bare) = (journal_file(&id, "json"), Batch { id: id.clone(), ..Batch::default() });
        let j = match std::fs::read(&path) {
            Ok(b) => serde_json::from_slice::<Journal>(&b).ok().filter(|j| j.batch.id == id),
            // Nothing to do, or another copy finished it a moment ago.
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                settle(&bare);
                continue;
            }
            Err(_) => None,
        };
        match j {
            Some(j) => out.extend(finish(j)),
            None => {
                let _ = std::fs::rename(&path, path.with_extension("unreadable"));
                settle(&bare);
            }
        }
    }
    out
}

/// Whether the move of a file, cut short, had got as far as its new name. Takes away the second of two names.
fn moved(from: &Path, to: &Path) -> bool {
    match (there(from), there(to)) {
        (false, t) => t,
        (true, false) => false,
        // One entry: how is it written?
        (true, true) if same_entry(from, to) => written_so(to),
        (true, true) => {
            // On one disk a second file that holds the same is a file of its own.
            if other_volume(from, to) && identical(from, to) {
                return drop_first(from, to).is_ok();
            }
            unclaim(to);
            false
        }
    }
}

/// Whether a folder has a name in just these letters, where the disk would take others for it too.
fn written_so(p: &Path) -> bool {
    let names = p.parent().and_then(|d| std::fs::read_dir(d).ok());
    names.into_iter().flatten().flatten().any(|e| Some(e.file_name().as_os_str()) == p.file_name())
}

/// Takes away the empty file that only claimed a name.
fn unclaim(to: &Path) {
    if !witty_netfs::is_remote(to) && fs::symlink_metadata(to).is_ok_and(|m| m.is_file() && m.len() == 0) {
        let _ = fs::remove_file(to);
    }
}

fn other_volume(a: &Path, b: &Path) -> bool {
    if witty_netfs::is_remote(a) || witty_netfs::is_remote(b) {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let of = |p: &Path| std::fs::symlink_metadata(p).ok().map(|m| m.dev());
        of(a) != of(b)
    }
    #[cfg(not(unix))]
    {
        let of = |p: &Path| {
            std::fs::canonicalize(p).ok().and_then(|p| p.components().next().map(|c| c.as_os_str().to_owned()))
        };
        of(a) != of(b)
    }
}

/// The rest of a batch that was cut short.
fn finish(j: Journal) -> Option<Batch> {
    let id = j.batch.id.clone();
    let mark = if j.first.is_empty() { &id } else { &j.first };
    let aside: HashMap<&PathBuf, &PathBuf> = j.aside.iter().map(|(a, b)| (a, b)).collect();
    let mut marks = Not::new(&id);
    let not = marks.read();
    let mut batch = Batch { steps: Vec::new(), made: read_made(&id), ..j.batch.clone() };
    let (mut waiting, mut numbers): (Vec<(&Step, &Path)>, Vec<usize>) = Default::default();
    // Files on a drive that isn't there now.
    let mut away: Vec<usize> = Vec::new();
    // Folders that may have been made for a file that didn't get there.
    let mut spare: BTreeSet<&Path> = BTreeSet::new();
    for (i, s) in j.batch.steps.iter().enumerate() {
        // A half copy has a name of its own and was never the file.
        let half = half(&s.to, mark);
        if there(&half) {
            let _ = fs::remove_file(&half);
            // It may have claimed its name already.
            unclaim(&s.to);
        }
        let tmp = aside.get(&s.from).map(|t| t.as_path());
        let seen = [Some(s.from.as_path()), Some(s.to.as_path()), tmp].map(|p| p.map_or(Some(false), look));
        let gone = |p: &Path| p.parent().is_none_or(|d| look(d) != Some(true));
        if seen.contains(&None) || (!seen.contains(&Some(true)) && gone(&s.from) && gone(&s.to)) {
            away.push(i);
            continue;
        }
        let done = match (j.batch.action, tmp) {
            (Action::Move, Some(t)) if there(t) => {
                // Its way back may have been cut when only the name was claimed.
                if not.contains(&i) {
                    unclaim(&s.from);
                }
                if j.ready && there(&s.to) && moved(t, &s.to) {
                    true
                } else {
                    waiting.push((s, t));
                    numbers.push(i);
                    false
                }
            }
            (Action::Move, Some(_)) => j.ready && !not.contains(&i) && there(&s.to),
            (Action::Move, None) => !not.contains(&i) && moved(&s.from, &s.to),
            _ => !not.contains(&i) && there(&s.to),
        };
        if done {
            batch.steps.push(s.clone());
        } else {
            spare.extend(s.to.parent().filter(|d| !witty_netfs::is_remote(d)));
        }
    }
    end_aside(&waiting, mark, |i, end| match end {
        End::GoingBack => marks.add(numbers[i]),
        End::GoingOn => marks.take_back(numbers[i]),
        End::Done => batch.steps.push(waiting[i].0.clone()),
        End::Back => {}
        End::Odd(_) => {
            marks.add(numbers[i]);
            if there(waiting[i].1) {
                away.push(numbers[i]);
            }
        }
    });
    for d in spare.into_iter().rev() {
        // Only an empty folder goes.
        let _ = d.ancestors().try_for_each(std::fs::remove_dir);
    }
    for d in j.batch.steps.iter().filter_map(|s| s.to.parent()).collect::<HashSet<_>>() {
        // Details are written into the show's folder as well.
        crate::settings::clear_halves(d);
        d.parent().into_iter().for_each(crate::settings::clear_halves);
    }
    if j.batch.action == Action::Move {
        clear_left(batch.steps.iter().map(|s| (s.from.parent(), s.to.parent())));
    }
    if !away.is_empty() {
        let all = away.len() == j.batch.steps.len();
        let steps: Vec<Step> = away.iter().map(|i| j.batch.steps[*i].clone()).collect();
        let froms: HashSet<&PathBuf> = steps.iter().map(|s| &s.from).collect();
        let later = Journal {
            aside: j.aside.iter().filter(|(f, _)| froms.contains(f)).cloned().collect(),
            batch: Batch { id: format!("{id}-r"), steps: steps.clone(), made: Vec::new(), ..j.batch.clone() },
            ready: j.ready,
            undoes: None,
            first: mark.clone(),
        };
        let mut marks = Not::new(&later.batch.id);
        away.iter().enumerate().filter(|(_, i)| not.contains(i)).for_each(|(n, _)| marks.add(n));
        // Kept for when the drive is back.
        if all || later.write().is_err() {
            held().remove(&id);
            return None;
        }
    }
    if let Some(mut of) = j.undoes {
        // The batch it was putting back is what people know: say how far that got.
        let back: HashSet<&PathBuf> = batch.steps.iter().map(|s| &s.from).collect();
        let all = of.clone();
        let left: Vec<Step> =
            of.steps.iter().filter(|s| !back.contains(&s.to) && !put_back_already(s)).cloned().collect();
        if left.len() == all.steps.len() {
            settle(&batch);
            return None;
        }
        UNDOING.lock().unwrap_or_else(|e| e.into_inner()).insert(of.id.clone(), id);
        crate::record::forget_files(&all, &left);
        of.undone = left.is_empty();
        if !of.undone {
            of.steps = left;
        }
        return Some(of);
    }
    if batch.steps.is_empty() {
        settle(&batch);
        return None;
    }
    Some(batch)
}

/// What systems leave behind in a folder, when there is nothing else in it.
fn only_litter(dir: &Path) -> Option<Vec<std::ffi::OsString>> {
    // "._Name" is what a Mac keeps beside a file on a disk of another system; here that file is gone.
    let litter = |n: &std::ffi::OsString| n == ".DS_Store" || n == "Thumbs.db" || n.to_string_lossy().starts_with("._");
    if witty_netfs::is_remote(dir) {
        let names: Vec<_> = fs::read_dir(dir).ok()?.flatten().map(|e| e.file_name()).collect();
        return names.iter().all(litter).then_some(names);
    }
    // Only as far as the first real file: a folder of thousands is asked about once for each folder in it.
    let mut names = Vec::new();
    for e in std::fs::read_dir(dir).ok()? {
        let n = e.ok()?.file_name();
        if !litter(&n) {
            return None;
        }
        names.push(n);
    }
    Some(names)
}

/// Takes away a folder a move left empty, and never one that holds anything but what systems leave behind.
pub(crate) fn clear_empty(dir: Option<&Path>, keep: Option<&Path>) {
    let mut at = dir;
    while let Some(dir) = at {
        // Never a folder something is in, nor one above where the files are.
        if keep.is_some_and(|k| k.starts_with(dir)) || dir.parent().is_none() {
            return;
        }
        let Some(names) = only_litter(dir) else { return };
        for n in names {
            let _ = fs::remove_file(dir.join(n));
        }
        if fs::remove_dir(dir).is_err() {
            return;
        }
        at = dir.parent();
    }
}

fn put_back_already(s: &Step) -> bool {
    look(&s.to) == Some(false) && there(&s.from)
}

/// Puts a batch back. Copies and links are taken away again; a file changed since then is left.
pub fn undo(b: &mut Batch, pacer: &Pacer) -> Vec<(Step, String)> {
    let (failed, way) = undo_open(b, pacer);
    if let Some(w) = way {
        settle(&w);
    }
    failed
}

/// The same, and gives the batch that did it, to be settled once the history knows.
pub(crate) fn undo_open(b: &mut Batch, pacer: &Pacer) -> (Vec<(Step, String)>, Option<Batch>) {
    let mut failed = Vec::new();
    let mut way = None;
    for m in &b.made {
        if Made::of(&m.path).as_ref() == Some(m) {
            let _ = fs::remove_file(&m.path);
        }
    }
    let mut left = Vec::new();
    if b.action == Action::Move {
        // The same careful way there and back: names that swapped swap again, and a crash can be recovered from.
        let back: Vec<Step> = b
            .steps
            .iter()
            .rev()
            .filter(|s| !put_back_already(s))
            .map(|s| Step { from: s.to.clone(), to: s.from.clone(), info: None })
            .collect();
        match carry_out(&back, Action::Move, pacer, |_, _| true, Some(b)) {
            Ok((done, not)) => {
                way = Some(done);
                let kept: HashSet<&PathBuf> = not.iter().map(|(s, _)| &s.from).collect();
                left.extend(b.steps.iter().rev().filter(|s| kept.contains(&s.to)).cloned());
                failed.extend(not);
            }
            Err(e) => {
                left.extend(b.steps.iter().rev().cloned());
                failed.extend(back.into_iter().map(|s| (s, e.clone())));
            }
        }
    } else {
        let mut gone = Vec::new();
        for s in b.steps.iter().rev() {
            let done = if look(&s.to) == Some(false) {
                Ok(())
            } else if b.action != Action::SymLink && one_file(&s.from, &s.to) {
                // A record from elsewhere can say so of a file that has no other copy.
                Err("it is the original itself, so it was kept".to_owned())
            } else if !fs::exists(&s.from) {
                Err("the original is gone, so this was kept".to_owned())
            } else if b.action == Action::SymLink && !fs::symlink_metadata(&s.to).is_ok_and(|m| m.is_symlink())
                || b.action == Action::Copy && !unchanged(&s.from, &s.to)
                || !same(&s.from, &s.to)
                || b.imported
                    && b.action != Action::SymLink
                    && !hard_linked(&s.from, &s.to)
                    && !identical(&s.from, &s.to)
            {
                Err("it was changed since, so it was kept".to_owned())
            } else {
                take_away(&s.from, &s.to)
            };
            match done {
                Ok(()) => gone.push((s.to.parent(), s.from.parent())),
                Err(e) => {
                    failed.push((Step { from: s.to.clone(), to: s.from.clone(), info: None }, e));
                    left.push(s.clone());
                }
            }
        }
        clear_left(gone.into_iter());
    }
    left.reverse();
    b.undone = left.is_empty();
    if !b.undone {
        b.steps = left;
    }
    (failed, way)
}

/// Removes a copy. Servers differ in which names are one to them (capitals, accents, "ß" as "SS"), so there the copy is
/// put aside first: when the original goes with it, they are one file, and it is put back. A link to the copy is still
/// listed then, and leads nowhere, so the original has to be read again.
fn take_away(from: &Path, to: &Path) -> Result<(), String> {
    if !witty_netfs::is_remote(from) && !witty_netfs::is_remote(to) {
        return fs::remove_file(to).map_err(|e| e.to_string());
    }
    let id = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_nanos());
    let aside = to.with_file_name(format!(".wmr-{id:x}.tmp"));
    if fs::symlink_metadata(&aside).is_ok() {
        return Err("a name for the time between is taken, so it was kept".into());
    }
    fs::rename(to, &aside).map_err(|e| e.to_string())?;
    if same(from, &aside) {
        return fs::remove_file(&aside).map_err(|e| format!("{e}. It is now called {}", aside.display()));
    }
    match fs::rename(&aside, to) {
        Ok(()) => Err("it is the original itself, so it was kept".into()),
        Err(e) => Err(format!("it was kept, but is now called {}: {e}", aside.display())),
    }
}

/// Whether taking one away would take the other away too: two spellings of one name, or a link to the other.
fn one_file(a: &Path, b: &Path) -> bool {
    let far = witty_netfs::is_remote(a) || witty_netfs::is_remote(b);
    a == b
        || far && fold(a) == fold(b)
        || !far && (same_entry(a, b) || std::fs::canonicalize(a).is_ok_and(|x| std::fs::canonicalize(b).is_ok_and(|y| x == y)))
}

/// Whether a copy is still what was copied. Both have the same time then; when not, all of it is compared.
fn unchanged(a: &Path, b: &Path) -> bool {
    let of = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok();
    witty_netfs::is_remote(a) || witty_netfs::is_remote(b) || of(a).is_some() && of(a) == of(b) || identical(a, b)
}

/// Whether two names on this computer are one file on the disk, so that nothing has to be read to compare them.
fn hard_linked(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    if !witty_netfs::is_remote(a) && !witty_netfs::is_remote(b) {
        use std::os::unix::fs::MetadataExt;
        let of = |p: &Path| std::fs::metadata(p).ok().map(|m| (m.dev(), m.ino(), m.nlink()));
        return of(a).is_some_and(|m| m.2 > 1 && m.1 != 0) && of(a) == of(b);
    }
    let _ = (a, b);
    false
}

/// Whether two files hold the same, by size and by both ends. Enough for what this program copied itself, as reading a
/// large film from a server takes long. A stranger's record can name two files that were made to look the same this way.
fn same(a: &Path, b: &Path) -> bool {
    let of = |p: &Path| fs::File::open(p).ok().and_then(|f| witty_format::fit::fingerprint(f).ok());
    let (x, y) = (of(a), of(b));
    x.is_some() && x == y
}

/// Whether two files hold the same, read from end to end.
fn identical(a: &Path, b: &Path) -> bool {
    use std::io::Read;
    let (Ok(mut x), Ok(mut y)) = (fs::File::open(a), fs::File::open(b)) else { return false };
    let len = |p: &Path| fs::metadata(p).map(|m| m.len()).ok();
    if len(a).is_none() || len(a) != len(b) {
        return false;
    }
    let (mut p, mut q) = (vec![0; 1 << 18], vec![0; 1 << 18]);
    loop {
        let Ok(n) = x.read(&mut p) else { return false };
        if n == 0 {
            return true;
        }
        if y.read_exact(&mut q[..n]).is_err() || p[..n] != q[..n] {
            return false;
        }
    }
}
