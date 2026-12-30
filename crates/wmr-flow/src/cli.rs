//! The commands for automatic conversion. They take plain words, so that any program can offer them:
//! `wmr_flow::cli::run(&words, &mut std::io::stdout())`.

use std::io::Write;
use std::path::{Path, PathBuf};

use wmr_core::text::{printable, size};

use crate::engine::{self, Engine};
use crate::flow::{self, Flow};
use crate::health::{self, Depth};
use crate::office::{Folder, Office, Output, Running};

pub const HELP: &str = "\
Automatic conversion. Nothing is converted until a recipe is turned on and `run` is given.

  recipes                            The recipes you have, and the ready ones
  recipes add NAME                   Take over a ready recipe, by its name or id
  recipes on|off|remove NAME
  recipes export FILE [NAME...]      Write recipes to a file, to pass on
  recipes import FILE                Read recipes someone passed on. They stay off until you turn them on
  recipes agree NAME                 Allow a recipe's own FFmpeg options, after reading them

  folders                          The watched folders
  folders add PATH [--replace DAYS | --into PATH] [--every MINUTES] [--settle SECONDS]
                                   --replace: results take the original's place, and originals are held for so many days
  folders remove PATH

  look PATH...                     Say what would be done with each file, and why. Changes nothing
  names [on|off]                   Name new files in watched folders that are surely known; list the rest
  add FILE...                      Put files in the queue
  run [--once]                     Watch and convert. With --once, until nothing is left to do
  pause | resume | stop            After this file | go on | at once

  queue                            What waits, runs and failed
  retry                            Try failed ones again
  health FILE... [--full]          Look for damage
  held                             Originals that made room, and until when they are held
  put-back NUMBER                  Give an original its place back
  figures                          Room saved and time taken
  history [WORDS...]               What was done, and why
  history --csv FILE | --json FILE
";

type Done = Result<(), String>;

fn io(e: std::io::Error) -> String {
    e.to_string()
}

macro_rules! say {
    ($o:expr, $($a:tt)*) => { writeln!($o, $($a)*).map_err(io)? };
}

/// Takes `--name value` out of the words.
fn option(w: &mut Vec<String>, name: &str) -> Result<Option<String>, String> {
    let Some(i) = w.iter().position(|x| x == name) else { return Ok(None) };
    if i + 1 >= w.len() {
        return Err(format!("{name} needs something after it"));
    }
    w.remove(i);
    Ok(Some(w.remove(i)))
}

fn flag(w: &mut Vec<String>, name: &str) -> bool {
    let n = w.len();
    w.retain(|x| x != name);
    w.len() < n
}

fn number(s: &str) -> Result<u32, String> {
    s.parse().map_err(|_| format!("“{}” isn't a number", printable(s)))
}

fn whole_path(s: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(s);
    if wmr_core::netfs::is_remote(&p) { Ok(p) } else { std::path::absolute(p).map_err(io) }
}

fn find<'a>(all: &'a mut [Flow], name: &str) -> Result<&'a mut Flow, String> {
    let hit = all.iter_mut().find(|f| f.id == name || f.name.eq_ignore_ascii_case(name));
    hit.ok_or_else(|| format!("There is no recipe called “{}”", printable(name)))
}

fn shown(p: &Path) -> String {
    printable(&p.to_string_lossy())
}

fn when(at: i64) -> String {
    crate::hours::zoned(at).strftime("%Y-%m-%d %H:%M").to_string()
}

/// Runs one command. The words are what follows the program's own name for it.
pub fn run(words: &[String], out: &mut dyn Write) -> Done {
    let Some((first, rest)) = words.split_first() else {
        return out.write_all(HELP.as_bytes()).map_err(io);
    };
    let mut w = rest.to_vec();
    match first.as_str() {
        "help" | "--help" | "-h" => out.write_all(HELP.as_bytes()).map_err(io),
        "names" => names(&Office::open()?, w, out),
        "flows" | "recipes" => flows(&Office::open()?, w, out),
        "folders" => folders(&Office::open()?, w, out),
        "look" => look(&Office::open()?, &w, out),
        "add" => {
            let o = Office::open()?;
            for p in &w {
                let p = whole_path(p)?;
                match o.add(&p) {
                    Ok(d) => say!(out, "{}\n  {}", shown(&p), d.why),
                    Err(e) => say!(out, "{}\n  Not looked at: {e}", shown(&p)),
                }
            }
            Ok(())
        }
        "run" => go(flag(&mut w, "--once"), out),
        "pause" | "resume" | "stop" => {
            let (r, s) = match first.as_str() {
                "pause" => (Running::AfterThis, "Nothing new begins. What runs goes on to its end."),
                "resume" => (Running::Yes, "Goes on."),
                _ => (Running::No, "What runs is stopped, and begins anew after `resume`."),
            };
            Office::open()?.set_running(r)?;
            say!(out, "{s}");
            Ok(())
        }
        "queue" => queue(&Office::open()?, out),
        "retry" => {
            say!(out, "{} will be tried again", Office::open()?.retry(None)?);
            Ok(())
        }
        "health" => {
            let depth = if flag(&mut w, "--full") { Depth::Full } else { Depth::Quick };
            for p in &w {
                let p = whole_path(p)?;
                let h = health::look(&p, depth, &false.into(), &mut |_| {})?;
                say!(
                    out,
                    "{}\n  {}",
                    shown(&p),
                    if h.good() { "No damage was found".into() } else { h.faults.join("\n  ") }
                );
            }
            Ok(())
        }
        "held" => {
            for h in Office::open()?.held(false)? {
                say!(out, "{:>5}  {}  {}, held until {}", h.id, shown(&h.path), size(h.size), when(h.until));
                if !h.said.is_empty() {
                    say!(out, "       {}", h.said);
                }
            }
            Ok(())
        }
        "put-back" => {
            let id = number(w.first().ok_or("Which one? `held` lists them")?)?;
            Office::open()?.put_back(id.into())?;
            say!(out, "The original is back in its place");
            Ok(())
        }
        "figures" => figures(&Office::open()?, out),
        "history" => history(&Office::open()?, w, out),
        _ => Err(format!("“{}” isn't a command. `help` lists them", printable(first))),
    }
}

fn names(o: &Office, w: Vec<String>, out: &mut dyn Write) -> Done {
    match w.first().map(String::as_str) {
        Some(s @ ("on" | "off")) => o.set_names(s == "on")?,
        Some(_) => return Err("names takes on or off".into()),
        None => {}
    }
    say!(out, "New files in watched folders are {}", if o.names_on()? { "named" } else { "not named" });
    for (p, _, _) in o.named(false, 50)? {
        say!(out, "Named: {}", printable(&p.to_string_lossy()));
    }
    for (p, _, why) in o.named(true, 50)? {
        say!(out, "Left: {}: {}", printable(&p.to_string_lossy()), printable(&why));
    }
    Ok(())
}

fn flows(o: &Office, mut w: Vec<String>, out: &mut dyn Write) -> Done {
    let mut all = o.flows()?;
    if w.is_empty() {
        let list = |out: &mut dyn Write, f: &Flow, state: &str| -> Done {
            say!(out, "{state:<6}{}\n      {}", printable(&f.name), printable(&f.about));
            Ok(())
        };
        for f in &all {
            list(out, f, if f.on { "on" } else { "off" })?;
        }
        say!(out, "\nReady to add:");
        for f in flow::ready().iter().filter(|r| !all.iter().any(|f| f.id == r.id)) {
            list(out, f, "")?;
        }
        return Ok(());
    }
    let what = w.remove(0);
    let name = w.join(" ");
    match what.as_str() {
        "add" => {
            let f = find(&mut flow::ready(), &name)?.clone();
            if all.iter().any(|x| x.id == f.id) {
                return Err("You have this one already".into());
            }
            say!(out, "“{}” was added. It is off: `recipes on {}` turns it on", f.name, f.name);
            all.push(f);
        }
        "on" => {
            let agreed = o.agreed()?;
            let f = find(&mut all, &name)?;
            f.on = true;
            for x in f.warnings() {
                say!(out, "Note: {x}.");
            }
            if f.own_options().is_some_and(|(k, _)| !agreed.contains(&k)) {
                say!(out, "It does nothing until you allow its options with `recipes agree {}`.", printable(&f.name));
            }
            say!(out, "“{}” is on", printable(&f.name));
        }
        "off" => {
            find(&mut all, &name)?.on = false;
            say!(out, "“{}” is off", printable(&name));
        }
        "remove" => {
            let id = find(&mut all, &name)?.id.clone();
            all.retain(|f| f.id != id);
            say!(out, "“{}” was removed", printable(&name));
        }
        "agree" => {
            let f = find(&mut all, &name)?.clone();
            o.agree(&f)?;
            let (_, options) = f.own_options().unwrap_or_default();
            say!(out, "These options may now be used: {}", printable(&options.join(" ")));
            return Ok(());
        }
        "export" => {
            if w.is_empty() {
                return Err("To which file?".into());
            }
            let to = w.remove(0);
            let chosen = if w.is_empty() {
                all
            } else {
                w.iter().map(|n| find(&mut all, n).cloned()).collect::<Result<Vec<_>, _>>()?
            };
            for p in flow::names_paths(&chosen) {
                say!(out, "Note: this folder of yours is named in it: {}", printable(&p));
            }
            let mut f = std::fs::File::create_new(&to).map_err(|e| format!("{}: {e}", printable(&to)))?;
            f.write_all(flow::export(&chosen).as_bytes()).map_err(io)?;
            say!(out, "{} recipes written to {}", chosen.len(), printable(&to));
            return Ok(());
        }
        "import" => {
            if std::fs::metadata(&name).map_err(io)?.len() > 1 << 20 {
                return Err("This is far too large for a file of recipes".into());
            }
            for f in flow::import(&std::fs::read_to_string(&name).map_err(io)?)? {
                say!(out, "“{}” was added. It is off", f.name);
                for x in f.warnings() {
                    say!(out, "  Note: {x}.");
                }
                all.push(f);
            }
        }
        _ => return Err("recipes takes add, on, off, remove, agree, export or import".into()),
    }
    o.set_flows(&all)
}

fn folders(o: &Office, mut w: Vec<String>, out: &mut dyn Write) -> Done {
    let mut all = o.folders()?;
    if w.is_empty() {
        for f in &all {
            let to = match &f.output {
                Output::Beside => "results beside the originals".into(),
                Output::Replace { days } => format!("results replace originals, which are held for {days} days"),
                Output::Into { folder } => format!("results go to {}", shown(folder)),
            };
            say!(out, "{}\n  {to}. Looked through every {} minutes", shown(&f.path), f.every);
        }
        return Ok(());
    }
    match w.remove(0).as_str() {
        "add" => {
            let (replace, into) = (option(&mut w, "--replace")?, option(&mut w, "--into")?);
            let (every, settle) = (option(&mut w, "--every")?, option(&mut w, "--settle")?);
            let [p] = w.as_slice() else { return Err("Give one folder at a time".into()) };
            let p = whole_path(p)?;
            if !wmr_core::disk::is_dir(&p) {
                return Err(format!("{} isn't a folder", shown(&p)));
            }
            if all.iter().any(|f| f.path == p) {
                return Err("This folder is watched already".into());
            }
            let mut f = Folder::new(&p);
            f.output = match (replace, into) {
                (Some(_), Some(_)) => return Err("Either --replace or --into".into()),
                (Some(d), _) => Output::Replace { days: number(&d)? },
                (_, Some(i)) => {
                    let folder = whole_path(&i)?;
                    if !wmr_core::disk::is_dir(&folder) {
                        return Err(format!("{} isn't a folder", shown(&folder)));
                    }
                    Output::Into { folder }
                }
                _ => Output::Beside,
            };
            if let Some(n) = every {
                f.every = number(&n)?;
            }
            if let Some(n) = settle {
                f.settle = number(&n)?;
            }
            all.push(f);
            say!(out, "{} is watched while `run` is going or the window is open", shown(&p));
        }
        "remove" => {
            let p = whole_path(&w.join(" "))?;
            let n = all.len();
            all.retain(|f| f.path != p);
            if all.len() == n {
                return Err("This folder isn't watched".into());
            }
            say!(out, "{} isn't watched any more. Nothing in it was changed", shown(&p));
        }
        _ => return Err("folders takes add or remove".into()),
    }
    o.set_folders(&all)
}

fn look(o: &Office, paths: &[String], out: &mut dyn Write) -> Done {
    let basis = o.prepare()?;
    let folders = o.folders()?;
    let mut files = Vec::new();
    let roots = paths.iter().map(|p| whole_path(p)).collect::<Result<Vec<_>, _>>()?;
    wmr_core::job::scan(&roots, &false.into(), |p| files.push(p));
    let (mut acts, mut all, mut before, mut after) = (0, 0, 0u64, 0u64);
    for p in files.into_iter().filter(|p| crate::facts::may_convert(p)) {
        let f = match folders.iter().find(|f| p.starts_with(&f.path)) {
            Some(f) => f.clone(),
            None => o.folder("", &p)?.unwrap_or_default(),
        };
        all += 1;
        say!(out, "{}", shown(&p));
        match o.weigh(&basis, &p, &f) {
            Ok(w) => {
                say!(out, "  {}", w.decision.why);
                w.decision.notes.iter().try_for_each(|n| writeln!(out, "  Note: {n}")).map_err(io)?;
                acts += usize::from(w.decision.acts());
                if let Some(e) = w.decision.expected {
                    before += e.before;
                    after += e.after;
                }
            }
            Err(e) => say!(out, "  Not looked at: {e}"),
        }
    }
    say!(out, "\n{acts} of {all} files would be worked on. Nothing was changed.");
    if before > 0 {
        say!(out, "{} would become about {}.", size(before), size(after));
    }
    Ok(())
}

fn go(once: bool, out: &mut dyn Write) -> Done {
    let mut e = Engine::open()?;
    let folders = e.office.folders()?.iter().any(|f| f.on);
    if once {
        let mut last = String::new();
        engine::run_dry(&mut e, folders, |v| {
            let s = progress(v);
            if s != last {
                let _ = writeln!(out, "{s}");
                last = s;
            }
            true
        })?;
        return figures(&e.office, out);
    }
    e.start();
    say!(out, "Watching. Ctrl+C ends it; what is halfway begins anew the next time");
    let mut last = String::new();
    loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
        let v = e.view();
        let s = match (&v.problem, &v.idle) {
            (Some(p), _) => p.clone(),
            (_, Some(i)) => i.clone(),
            _ => progress(&v),
        };
        if s != last {
            say!(out, "{s}");
            last = s;
        }
    }
}

fn progress(v: &engine::View) -> String {
    let mut s = format!("{} waiting, {} failed", v.counts.waiting, v.counts.failed);
    for j in &v.running {
        // Whole tenths, so that a log doesn't fill up.
        s += &format!(
            "\n  {}: {} {:.0} %",
            crate::facts::name_of(&j.path),
            j.stage.label(),
            (j.done * 10.0).floor() * 10.0
        );
    }
    s
}

fn queue(o: &Office, out: &mut dyn Write) -> Done {
    let n = o.counts()?;
    say!(out, "{} waiting ({}), {} running, {} failed", n.waiting, size(n.bytes), n.running, n.failed);
    if let Some(i) = o.idle_because()? {
        say!(out, "{i}");
    }
    for j in o.queue(None, 0, 200)? {
        say!(out, "{:>6}  {}\n        {}", j.id, shown(&j.path), j.why);
        if !j.error.is_empty() {
            say!(out, "        {:?}: {}", j.state, printable(&j.error));
        }
    }
    Ok(())
}

fn figures(o: &Office, out: &mut dyn Write) -> Done {
    let f = o.figures()?;
    let a = &f.all;
    let saved = |n: i64| {
        if n < 0 { format!("{} more is used", size(n.unsigned_abs())) } else { format!("{} saved", size(n as u64)) }
    };
    say!(out, "{} converted, {}, in {}", a.converted, saved(a.saved()), health::clock(a.seconds));
    if f.held > 0 {
        say!(out, "{} of originals are still held, and take room until then", size(f.held));
    }
    if a.copies > 0 {
        say!(out, "{} of converted files stand beside their originals", size(a.copies));
    }
    say!(out, "{} results weren't kept, {} failed, {} files are damaged", a.not_kept, a.failed, a.damaged);
    for s in f.by_flow.iter().chain(&f.by_folder) {
        let name = if s.name.is_empty() { "Added by hand" } else { &s.name };
        say!(out, "  {}: {} converted, {}", printable(name), s.converted, saved(s.saved()));
    }
    Ok(())
}

fn history(o: &Office, mut w: Vec<String>, out: &mut dyn Write) -> Done {
    for (name, csv) in [("--csv", true), ("--json", false)] {
        if let Some(to) = option(&mut w, name)? {
            let text = if csv { o.history_csv()? } else { o.history_json()? };
            let mut f = std::fs::File::create_new(&to).map_err(|e| format!("{}: {e}", printable(&to)))?;
            f.write_all(text.as_bytes()).map_err(io)?;
            say!(out, "Written to {}", printable(&to));
            return Ok(());
        }
    }
    for l in o.history(&w.join(" "), 0, 200)? {
        say!(out, "{}  {}\n  {}\n  {}", when(l.at), shown(&l.path), printable(&l.why), printable(&l.said));
    }
    Ok(())
}
