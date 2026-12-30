//! The command line, for scripts and for computers without a screen.

/// What files and services say is printed too, so nothing in it may steer the terminal.
macro_rules! println {
    ($($t:tt)*) => { std::println!("{}", wmr_core::text::printable(&format!($($t)*))) };
}
macro_rules! eprintln {
    ($($t:tt)*) => { std::eprintln!("{}", wmr_core::text::printable(&format!($($t)*))) };
}

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use clap::{Parser, Subcommand};
use wmr_core::job::{self, Item, Numbering, Order2};
use wmr_core::metadata::Mode;
use wmr_core::model::Kind;
use wmr_core::record::{self, Db};
use wmr_core::rename::Action;
use wmr_core::settings::Settings;
use wmr_core::template::Style;
use wmr_core::{chapters, convert, estimate, lookup, subs};

#[derive(Parser)]
#[command(
    name = "wittymediarenamer",
    version,
    about = "Names media files by what they are. Without a command, the window opens."
)]
pub struct Args {
    /// Keep settings, history and logs in this folder
    #[arg(long, global = true)]
    data: Option<PathBuf>,
    #[command(subcommand)]
    pub command: Option<Command>,
    /// Files and folders to open in the window
    pub open: Vec<PathBuf>,
}

#[derive(Subcommand)]
pub enum Command {
    /// Convert by itself what arrives in watched folders. Alone, it lists its commands
    #[command(disable_help_flag = true)]
    Auto {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        words: Vec<String>,
    },
    /// Show the new names, and with --go rename
    Rename {
        paths: Vec<PathBuf>,
        #[arg(long)]
        go: bool,
        /// Only read names: ask no service
        #[arg(long)]
        offline: bool,
        /// witty, standard, both or none
        #[arg(long)]
        metadata: Option<String>,
        /// move, copy, hardlink or symlink
        #[arg(long, default_value = "move")]
        action: String,
        /// witty, plex, jellyfin, kodi or inplace
        #[arg(long)]
        style: Option<String>,
        /// Put the result under this folder
        #[arg(long)]
        output: Option<PathBuf>,
        /// Take every file for this kind, such as movie, anime or game
        #[arg(long)]
        kind: Option<String>,
        /// The order the files are numbered in
        #[arg(long, default_value = "aired")]
        from_order: String,
        /// The order to number them in
        #[arg(long, default_value = "aired")]
        to_order: String,
    },
    /// List the episode orders a show has
    Orders {
        title: String,
        #[arg(long)]
        anime: bool,
    },
    /// Find subtitles
    Subs {
        paths: Vec<PathBuf>,
        #[arg(long, default_value = "en")]
        lang: String,
        #[arg(long)]
        get: bool,
    },
    /// Find chapters and parts to skip
    Chapters {
        paths: Vec<PathBuf>,
        /// Save into .wittyinfo
        #[arg(long)]
        save: bool,
        /// Put chapters into the video itself
        #[arg(long)]
        embed: bool,
        /// Read them from this file instead
        #[arg(long)]
        file: Option<PathBuf>,
    },
    /// Convert with a ready choice. Without one, they are listed
    Convert {
        paths: Vec<PathBuf>,
        #[arg(long)]
        preset: Option<String>,
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Show what was renamed
    History { words: Vec<String> },
    /// Put a batch back: the newest, or by id
    Undo { id: Option<String> },
    /// Take .wittymediarenamer files into the history
    Import { folders: Vec<PathBuf> },
}

impl Args {
    pub fn use_data(&self) {
        if let Some(d) = &self.data {
            wmr_core::settings::use_data_dir(d);
        }
    }
}

pub fn history(st: &Settings) -> Option<Db> {
    if !st.keep_history {
        return None;
    }
    match Db::open() {
        Ok(d) => Some(d),
        Err(e) => {
            wmr_core::log::failure("The rename history can't be opened", &e);
            None
        }
    }
}

pub fn run(c: Command, mut st: Settings) -> Result<(), String> {
    match c {
        Command::Rename { paths, go, offline, metadata, action, style, output, kind, from_order, to_order } => {
            if let Some(s) = style {
                if let Some(p) = st.presets.iter().map(|p| p.name.clone()).find(|n| n.eq_ignore_ascii_case(&s)) {
                    st.use_preset(&p);
                } else {
                st.style = [Style::Witty, Style::Plex, Style::Jellyfin, Style::Kodi, Style::InPlace, Style::Custom]
                    .into_iter()
                    .find(|x| format!("{x:?}").eq_ignore_ascii_case(&s))
                    .ok_or("That style isn't known")?;
                }
            }
            if let Some(o) = output {
                st.output = o.to_string_lossy().into_owned();
            }
            let hint = kind.map(|k| Kind::from_key(&k).ok_or("That kind isn't known")).transpose()?;
            let action = [Action::Move, Action::Copy, Action::HardLink, Action::SymLink]
                .into_iter()
                .find(|a| format!("{a:?}").eq_ignore_ascii_case(&action))
                .ok_or("That action isn't known")?;
            let mode = metadata
                .map(|m| Mode::from_key(&m).ok_or("Metadata is witty, standard, both or none"))
                .transpose()?
                .unwrap_or(st.metadata);
            let mut found = Vec::new();
            job::scan(&paths, &AtomicBool::new(false), |p| found.push(p));
            let mut known: HashMap<String, Option<lookup::Found>> = HashMap::new();
            let mut orders: HashMap<String, Vec<lookup::Order>> = HashMap::new();
            let n = Numbering { from: from_order, to: to_order };
            let mut jobs = Vec::new();
            for p in found {
                let mut it = Item::new(p, hint);
                if !offline && !it.info.locked && it.info.kind != Kind::Book {
                    let key = if it.info.kind == Kind::Game {
                        it.path.to_string_lossy().into_owned()
                    } else {
                        job::lookup_key(&it.info)
                    };
                    let f = known.entry(key).or_insert_with(|| match job::find(&st, &it.path, &it.info) {
                        Ok((_, best)) => best,
                        Err(e) => {
                            eprintln!("  {}: {e}", it.info.title);
                            None
                        }
                    });
                    if let Some(f) = f {
                        let k = job::show_key(f);
                        if f.kind.is_series() && !orders.contains_key(&k) {
                            let o = lookup::orders(&st, f)?;
                            wmr_core::titles::episodes(&st, f, &o);
                            orders.insert(k.clone(), o);
                        }
                        let none = Vec::new();
                        job::take(&mut it, f, orders.get(&k).unwrap_or(&none), &n);
                    }
                }
                let new = job::new_path(&it, &st);
                println!("{} [{} {}%]", it.path.display(), it.info.kind.label(), it.info.confidence);
                match new {
                    Ok(to) if it.problem.is_empty() => {
                        println!("  -> {}", to.display());
                        jobs.push((it, to));
                    }
                    Ok(_) => println!("  !! {}", it.problem),
                    Err(e) => println!("  !! {e}"),
                }
            }
            if go {
                let mut db = history(&st);
                let o = job::run(&jobs, &st, Order2 { action, metadata: mode }, &orders, db.as_mut(), |_, _, _| true)?;
                println!(
                    "\n{} renamed, {} not. To put them back: wittymediarenamer undo {}",
                    o.batch.steps.len(),
                    o.failed.len(),
                    o.batch.id
                );
                for (s, e) in &o.failed {
                    wmr_core::log::failure(&format!("Not renamed: {}", s.from.display()), e);
                    println!("  {}: {e}", s.from.display());
                }
                o.notes.iter().for_each(|n| println!("  {n}"));
            } else {
                println!("\nNothing was changed. Add --go to rename.");
            }
        }
        Command::Orders { title, anime } => {
            let info = wmr_core::model::Info {
                kind: if anime { Kind::Anime } else { Kind::Episode },
                title,
                ..Default::default()
            };
            let (_, best) = job::find(&st, &PathBuf::new(), &info)?;
            let f = best.ok_or("No show with that name was found")?;
            println!("{} ({}) from {}", f.title, f.year.unwrap_or(0), f.source.label());
            for o in lookup::orders(&st, &f)? {
                println!("  {:<18} {:<34} {:<3} {} episodes", o.key, o.label, o.region, o.eps.len());
            }
        }
        Command::Subs { paths, lang, get } => {
            let langs: Vec<String> = lang.split(',').map(str::to_owned).collect();
            for p in paths {
                let it = Item::new(p, None);
                let mut info = it.info.clone();
                if let Ok((_, Some(f))) = job::find(&st, &it.path, &it.info) {
                    lookup::take(&mut info, &f);
                }
                let all = subs::search(&st, &it.path, &info, &langs)?;
                println!("{}: {} found", it.name(), all.len());
                for x in all.iter().take(5) {
                    println!(
                        "  {} {:>5.0} {:<13} {}{}",
                        x.language,
                        x.score,
                        x.source.label(),
                        if x.exact { "[exact] " } else { "" },
                        x.release
                    );
                }
                if get && let Some(x) = all.first() {
                    let data = subs::download(&st, x)?;
                    let to = subs::path_of(&it.path, x, &data);
                    if to.exists() {
                        return Err(format!("{} is already there", to.display()));
                    }
                    wmr_core::settings::write_whole(&to, &data, false).map_err(|e| e.to_string())?;
                    println!("  saved {}", to.display());
                }
            }
        }
        Command::Chapters { paths, save, embed, file } => {
            for p in paths {
                let it = Item::new(p.clone(), None);
                let probe = wmr_core::probe::ffprobe(&p).ok_or("ffprobe couldn't read this file")?;
                let sets = if let Some(f) = &file {
                    let marks = chapters::parse(
                        &std::fs::read(f).map_err(|e| e.to_string())?,
                        &wmr_core::text::ext_of(&f.to_string_lossy()),
                    )?;
                    vec![chapters::Set {
                        source: "A file".into(),
                        fit: chapters::Fit::Exact,
                        marks,
                        ..Default::default()
                    }]
                } else {
                    let found = job::find(&st, &p, &it.info).ok().and_then(|(_, f)| f);
                    let mut s = chapters::local(&p, Some(&probe));
                    let (more, problems) = chapters::online(&st, &p, &it.info, found.as_ref(), &probe);
                    problems.iter().for_each(|e| eprintln!("  {e}"));
                    s.extend(more);
                    s
                };
                println!("{}", it.name());
                for s in &sets {
                    println!(
                        "  {}: {} chapters, {} parts. {}. {}",
                        s.source,
                        s.chapters(),
                        s.segments(),
                        s.fit.label(),
                        s.note
                    );
                    for m in s.marks.iter().take(6) {
                        println!("     {:>8.1} {:>8.1}  {} {}", m.start, m.end.unwrap_or(0.0), m.segment, m.title);
                    }
                }
                if save {
                    println!("  saved {}", chapters::save_witty(&p, &sets, false)?.display());
                }
                if embed {
                    chapters::embed(&p, &sets)?;
                    println!("  put into the video");
                }
            }
        }
        Command::Convert { paths, preset, output } => {
            let all = convert::presets();
            let Some(name) = preset else {
                for p in &all {
                    println!("{:<10} {:<34} {}", format!("{:?}", p.engine), p.name, p.about);
                }
                return Ok(());
            };
            let p = all
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(&name))
                .ok_or("There is no such choice. Run convert alone to list them")?;
            for i in paths {
                let out = convert::output(&i, output.as_deref(), p);
                if let Ok(s) = estimate::measure(&i).and_then(|m| estimate::of(&m, p)) {
                    eprintln!("{}: {}, {}", i.display(), s.said(false), s.said_worst());
                }
                let made = convert::run(&i, &out, p, &AtomicBool::new(false), |f| eprint!("\r{:>3.0} %", f * 100.0))?;
                eprint!("\r");
                println!("{} ({})", made.path.display(), made.sizes.said(true));
                for d in &made.doubts {
                    println!("  Look at this one: {d}. The original is untouched");
                }
            }
        }
        Command::History { words } => {
            for r in history(&st).ok_or("The history is turned off")?.rows(&words.join(" "), 200)? {
                println!(
                    "{} {}{}\n  {}\n  -> {}",
                    r.batch,
                    r.when,
                    if r.undone { " (put back)" } else { "" },
                    r.from,
                    r.to
                );
            }
        }
        Command::Auto { words } => wmr_flow::cli::run(&words, &mut std::io::stdout())?,
        Command::Undo { id } => {
            let mut db = history(&st).ok_or("The history is turned off")?;
            let id = match id {
                Some(i) => i,
                None => db.rows("", 5000)?.into_iter().find(|r| !r.undone).ok_or("There is nothing to put back")?.batch,
            };
            let mut b = db.batch(&id)?.ok_or("There is no such batch")?;
            let n = b.steps.len();
            let bad = job::undo(&mut b, &st, Some(&mut db));
            println!("{} put back, {} not", n - bad.len(), bad.len());
            for (s, e) in bad {
                println!("  {}: {e}", s.from.display());
            }
        }
        Command::Import { folders } => {
            let mut db = history(&st).ok_or("The history is turned off")?;
            let mut n = 0;
            for d in job::scan(&folders, &AtomicBool::new(false), |_| {}) {
                match record::batches_in(&d) {
                    Ok(b) => n += db.import(b)?,
                    Err(e) => eprintln!("{}: {e}", d.display()),
                }
            }
            println!("{n} renames added to the history");
        }
    }
    Ok(())
}
