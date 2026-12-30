//! What happened, for people and for troubleshooting. Every problem is written twice in one entry: what it means and
//! what to do, in plain words, then the technical details. Nothing is sent anywhere.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MOST: u64 = 5 << 20;
const KEEP: usize = 10;

struct State {
    dir: Option<PathBuf>,
    recent: VecDeque<String>,
    secrets: Vec<String>,
    doing: String,
}

static STATE: Mutex<State> =
    Mutex::new(State { dir: None, recent: VecDeque::new(), secrets: Vec::new(), doing: String::new() });

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn local_dir() -> PathBuf {
    crate::settings::data_dir().join("logs")
}

fn usable(d: &Path) -> bool {
    let probe = d.join(format!(".wmr-{}.tmp", std::process::id()));
    let ok = d.is_dir() && fs::write(&probe, b"").is_ok();
    let _ = fs::remove_file(probe);
    ok
}

/// Chooses the folder. A chosen one that is missing or can't be written to isn't made: the local one is used, and why is
/// given back to be shown.
pub fn start(st: &crate::settings::Settings) -> Option<String> {
    let chosen = st.log_dir.trim();
    let (dir, why) = if !chosen.is_empty() && usable(Path::new(chosen)) {
        (PathBuf::from(chosen), None)
    } else {
        let local = local_dir();
        let _ = fs::create_dir_all(&local);
        let why = (!chosen.is_empty()).then(|| {
            format!(
                "The log folder {chosen} can't be found or written to, so logs are saved in {} for now.",
                local.display()
            )
        });
        (local, why)
    };
    {
        let mut s = state();
        s.dir = Some(dir);
        // Servers' passwords as well.
        s.secrets = [
            &st.tmdb_key,
            &st.tvdb_key,
            &st.tvdb_pin,
            &st.chapterdb_key,
            &st.opensubtitles_key,
            &st.opensubtitles_token,
            &st.subdl_key,
            &st.subsource_key,
        ]
        .into_iter()
        .chain(st.sites.iter().map(|x| &x.password))
        .map(|k| k.trim().to_owned())
        .filter(|k| k.len() > 3)
        .collect();
        // The longest first: one may be the beginning of another.
        s.secrets.sort_by_key(|k| std::cmp::Reverse(k.len()));
    }
    if let Some(w) = &why {
        problem(
            "The chosen log folder isn't available",
            w,
            "Connect the drive it is on, or choose another folder in Preferences.",
            chosen,
        );
    }
    why
}

/// The folder in use.
pub fn dir() -> PathBuf {
    state().dir.clone().unwrap_or_else(local_dir)
}

/// Keys never reach a log, whichever message they turn up in.
fn clean(s: &State, text: &str) -> String {
    let mut t = text.to_owned();
    for k in &s.secrets {
        t = t.replace(k.as_str(), "[key hidden]").replace(&crate::net::enc(k), "[key hidden]");
    }
    t
}

fn now() -> String {
    jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S%.3f %:z").to_string()
}

fn put(text: &str) {
    let text = &crate::text::printable(text);
    let mut s = state();
    let text = clean(&s, text);
    s.recent.push_back(text.clone());
    while s.recent.len() > 200 {
        s.recent.pop_front();
    }
    let chosen = s.dir.clone().unwrap_or_else(local_dir);
    // The drive may have gone since the start.
    for d in [chosen, local_dir()] {
        if d == local_dir() {
            let _ = fs::create_dir_all(&d);
        }
        if append(&d, &text).is_ok() {
            return;
        }
    }
}

fn append(dir: &Path, text: &str) -> std::io::Result<()> {
    let p = dir.join("WittyMediaRenamer.log");
    if fs::metadata(&p).is_ok_and(|m| m.len() > MOST) {
        let _ = fs::rename(
            &p,
            dir.join(format!("WittyMediaRenamer-{}.log", jiff::ZonedDateTime::now().strftime("%Y%m%d-%H%M%S"))),
        );
        prune(dir, "WittyMediaRenamer-", ".log");
    }
    let mut f = fs::OpenOptions::new().create(true).append(true).open(p)?;
    f.write_all(text.as_bytes())
}

/// Keeps the newest few. Their names sort by date.
fn prune(dir: &Path, start: &str, end: &str) {
    let mut old: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.file_name().to_string_lossy().starts_with(start) && e.file_name().to_string_lossy().ends_with(end)
        })
        .map(|e| e.path())
        .collect();
    old.sort();
    for p in old.iter().rev().skip(KEEP) {
        let _ = fs::remove_file(p);
    }
}

/// Something that went as it should. A name with a line break in it must not look like an entry of its own.
pub fn info(text: &str) {
    put(&format!("[{}] INFO  {}\n", now(), indent(text, "    ")));
}

/// Every further line stands in from the edge, where only entries begin.
fn indent(text: &str, by: &str) -> String {
    text.trim_end().lines().collect::<Vec<_>>().join(&format!("\n{by}")).replace('\r', " ")
}

/// What the program is busy with, for a crash report.
pub fn doing(text: &str) {
    text.clone_into(&mut state().doing);
}

/// A problem: what happened, what it means, what to do, and the details.
pub fn problem(what: &str, means: &str, try_this: &str, technical: &str) {
    let far = " ".repeat(19);
    let mut t = format!(
        "[{}] ERROR {}\n    What it means: {}\n    What to do:    {}\n",
        now(),
        indent(what, "    "),
        indent(means, &far),
        indent(try_this, &far)
    );
    if !technical.trim().is_empty() {
        let _ = writeln!(t, "    Technical:     {}", indent(technical.trim(), &far));
    }
    put(&t);
}

/// A problem known only by its message: says in plain words what such a message usually means.
pub fn failure(what: &str, technical: &str) {
    let (means, todo) = explain(technical);
    problem(what, means, todo, technical);
}

pub fn explain(e: &str) -> (&'static str, &'static str) {
    let l = e.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| l.contains(w));
    if has(&["permission denied", "access is denied", "operation not permitted", "os error 13)", "os error 5)"]) {
        (
            "The computer didn't let the program change this file or folder.",
            "Check that you may write there. On a Mac, look in System Settings, Privacy & Security, Files and Folders. Close other programs that use the file.",
        )
    } else if has(&["no space", "disk full", "os error 28)", "os error 112)"]) {
        ("The drive is full.", "Free some space on it, then run the job again. The original file is untouched.")
    } else if has(&["already there", "already exists", "appeared meanwhile"]) {
        (
            "Another file has that name. Nothing is ever replaced, so this file kept its old name.",
            "Move or rename the other file, or change the naming pattern.",
        )
    } else if has(&["no such file", "cannot find the", "os error 2)", "os error 3)"]) {
        (
            "The file or folder isn't where it was. It may have been moved, or its drive was disconnected.",
            "Connect the drive, or add the folder again.",
        )
    } else if has(&["name too long", "os error 63)", "os error 36)", "os error 206)"]) {
        ("The new name is longer than this drive allows.", "Use a shorter naming pattern in Preferences.")
    } else if has(&["read-only", "os error 30)"]) {
        (
            "The drive can only be read, not written to.",
            "Copy the files to another drive, or choose an output folder elsewhere.",
        )
    } else if has(&["didn't accept the key"]) {
        (
            "The service refused the key that was entered.",
            "Check the key in Preferences. A new one can take some minutes to work.",
        )
    } else if has(&["enough requests"]) {
        ("The service limits how much can be asked in a time, and that is used up.", "Wait a while, then try again.")
    } else if has(&["can't be reached", "timeout", "timed out", "dns", "connection"]) {
        (
            "The service couldn't be reached over the internet.",
            "Check the connection. The service may also be down for a while. Your files are untouched.",
        )
    } else if has(&["wasn't found"]) {
        (
            "A helper program this job needs isn't there.",
            "Preferences, Tools shows which are found and lets you choose one.",
        )
    } else {
        (
            "This step didn't work. The rest carried on.",
            "Try again. If it keeps happening, send this log to whoever helps you: the technical line says where it failed.",
        )
    }
}

fn about_system() -> String {
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    format!(
        "Program:  WittyMediaRenamer {}\nSystem:   {} ({}), {} processors\nRunning:  {exe}\nData:     {}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::thread::available_parallelism().map_or(0, usize::from),
        crate::settings::data_dir().display(),
    )
}

/// The text of a crash report.
fn report(what: &str, place: &str, thread: &str, trace: &str) -> String {
    let s = state();
    let doing = if s.doing.is_empty() { "nothing in particular" } else { &s.doing };
    let recent: String = s.recent.iter().map(String::as_str).collect();
    let t = format!(
        "WITTYMEDIARENAMER CRASH REPORT\n{when}\n\n\
         == What happened ==\n\
         The program ran into a mistake of its own and part of it had to stop. It was busy with: {doing}.\n\n\
         == Are my files safe? ==\n\
         Files are never overwritten, and each rename is written down before it starts. If a rename was cut short, the\n\
         program finds that the next time it opens, puts back any file that was halfway, and lists the rest under History,\n\
         where they can be undone.\n\n\
         == What to do ==\n\
         1. Open the program again. It checks for unfinished work by itself.\n\
         2. If it happens again, pass this file on with a few words about what you were doing.\n\
            It names files on this computer, so read it first. Your keys are left out. Nothing was sent anywhere.\n\n\
         == Technical details ==\n\
         Error:    {what}\nWhere:    {place}\nThread:   {thread}\n{sys}\n\
         -- Backtrace --\n{trace}\n\n-- Last log entries --\n{recent}",
        when = now(),
        sys = about_system(),
    );
    clean(&s, &t)
}

/// Writes a report for every crash, in the log folder.
pub fn catch_crashes() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let what = p
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| p.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown".into());
        let place = p.location().map(ToString::to_string).unwrap_or_default();
        let thread = std::thread::current().name().unwrap_or("unnamed").to_owned();
        let text = report(&what, &place, &thread, &std::backtrace::Backtrace::force_capture().to_string());
        // Two threads can crash at the same moment.
        static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = format!("crash-{}-{n}.txt", jiff::ZonedDateTime::now().strftime("%Y%m%d-%H%M%S-%3f"));
        for d in [dir(), local_dir()] {
            if d == local_dir() {
                let _ = fs::create_dir_all(&d);
            }
            if fs::write(d.join(&name), &text).is_ok() {
                prune(&d, "crash-", ".txt");
                break;
            }
        }
        problem(
            "Part of the program crashed",
            "The program made a mistake of its own. Your files are safe.",
            &format!("Open {name} in this folder: it explains more."),
            &format!("{what} at {place}"),
        );
        before(p);
    }));
}

/// Held while this copy is the one that keeps the mark.
static RUNNING: Mutex<Option<fs::File>> = Mutex::new(None);

/// Whether this copy is the first of those that are open.
fn alone() -> bool {
    let p = crate::settings::data_dir().join("running.lock");
    let Ok(f) = fs::File::options().create(true).truncate(false).write(true).open(p) else { return true };
    let free = !matches!(f.try_lock(), Err(fs::TryLockError::WouldBlock));
    if free {
        *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }
    free
}

/// Marks this run as going on. Gives whether the last one ended without closing, as when the power fails or the system
/// ends a program: such an end can't write a report of its own.
pub fn begin() -> bool {
    let p = crate::settings::data_dir().join("running");
    let _ = fs::create_dir_all(crate::settings::data_dir());
    // The mark of another copy that is still open says nothing about an end.
    let old = if alone() {
        let old = fs::read_to_string(&p).ok();
        let _ = fs::write(&p, std::process::id().to_string());
        old
    } else {
        None
    };
    info(&format!("Started\n{}", about_system()));
    if old.is_some() {
        problem(
            "The program didn't close properly last time",
            "It was ended from outside: a power cut, a forced quit, or a crash in a part it uses, such as VLC.",
            "Nothing, if all looks well. Unfinished renames are checked now.",
            "The mark of the last run was still there",
        );
    }
    old.is_some()
}

pub fn end() {
    info("Closed");
    let mut mine = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    if mine.is_some() {
        let _ = fs::remove_file(crate::settings::data_dir().join("running"));
        *mine = None;
    }
}
