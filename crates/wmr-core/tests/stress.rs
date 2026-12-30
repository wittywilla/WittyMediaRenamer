//! Tens of thousands of files through the whole of it, checked by what is in them after every stage.
mod common;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use common::{contents, memory, picture, same};
use wmr_core::job::{self, Item, Order2};
use wmr_core::metadata::Mode;
use wmr_core::model::Kind;
use wmr_core::pace::{Choice, Pacer};
use wmr_core::record::{self, Db};
use wmr_core::rename::{self, Action, Folders, Step};
use wmr_core::settings::{self, Settings};

fn setup() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        settings::use_data_dir(&std::env::temp_dir().join(format!("wmr-stress-{}", std::process::id())));
    });
}

const WORDS: [&str; 20] = [
    "Silver", "Harbor", "Night", "Copper", "Garden", "Winter", "Lantern", "River", "Hollow", "Crown", "Paper", "Storm",
    "Velvet", "Island", "Marble", "Echo", "Falcon", "Ember", "Willow", "Signal",
];

/// Three words that belong to one number only.
fn title(n: usize, dot: &str) -> String {
    let (a, b, c) = (WORDS[n % 20], WORDS[n / 20 % 20], WORDS[n / 400 % 20]);
    format!("The{dot}{a}{dot}{b}{dot}of{dot}{c}")
}

/// Makes about `n` files as a download folder has them. Each holds its own name.
fn library(root: &Path, n: usize) -> usize {
    let mut dirs = std::collections::HashSet::new();
    let mut made = 0;
    let mut put = |p: PathBuf| {
        let d = p.parent().unwrap().to_path_buf();
        if !dirs.contains(&d) {
            fs::create_dir_all(&d).unwrap();
            dirs.insert(d);
        }
        fs::write(&p, p.strip_prefix(root).unwrap().to_string_lossy().as_bytes()).unwrap();
        made += 1;
    };
    // Two fifths episodes, half of them with subtitles in two languages.
    for i in 0..n / 5 {
        let (show, ep) = (i / 40, i % 40);
        let (t, s, e) = (title(show, "."), ep / 10 + 1, ep % 10 + 1);
        let base = format!("tv/{t}.S{s:02}.720p.WEB-DL/{t}.S{s:02}E{e:02}.720p.WEB-DL.x264-GRP");
        put(root.join(format!("{base}.mkv")));
        if i % 2 == 0 {
            put(root.join(format!("{base}.en.srt")));
            put(root.join(format!("{base}.de.forced.srt")));
        }
    }
    // A quarter films, all in one folder, among notes that stay there.
    for i in 0..n / 8 {
        let y = 1950 + i / 8000;
        put(root.join(format!("films/{}.{y}.1080p.BluRay.x265-GRP.mkv", title(i % 8000, "."))));
        put(root.join(format!("films/note {i}.txt")));
    }
    // A fifth music.
    for i in 0..n / 5 {
        let (album, track) = (i / 12, i % 12 + 1);
        put(root.join(format!("music/{} Band/Album {album} (2001)/{track:02} - Song {i}.mp3", title(album / 4, " "))));
    }
    // And films in folders of their own, with a poster.
    for i in 0..n / 13 {
        let b = format!("{} {}", title(i % 8000, " "), i / 8000 + 2);
        put(root.join(format!("more/{b} (1999)/{b} (1999).mkv")));
        put(root.join(format!("more/{b} (1999)/{b} (1999)-poster.jpg")));
    }
    made
}

struct Clock {
    at: Instant,
    rows: Vec<(&'static str, Duration, u64)>,
}

impl Clock {
    fn new() -> Clock {
        Clock { at: Instant::now(), rows: Vec::new() }
    }
    fn lap(&mut self, what: &'static str) {
        self.rows.push((what, self.at.elapsed(), memory()));
        self.at = Instant::now();
    }
    /// What the checks take isn't counted.
    fn skip(&mut self) {
        self.at = Instant::now();
    }
}

/// All the stages, each checked. Gives how long each took and the memory after it.
fn all_stages(n: usize) -> (usize, Vec<(&'static str, Duration, u64)>) {
    setup();
    let t = tempfile::tempdir().unwrap();
    let (lib, out) = (t.path().join("in"), t.path().join("out"));
    let files = library(&lib, n);
    let before = picture(&lib);
    let held = contents(&before);
    assert_eq!(held.len(), files);
    let st = Settings {
        output: out.to_string_lossy().into_owned(),
        metadata: Mode::None,
        artwork: false,
        pace: Choice::Off,
        ..Settings::default()
    };
    let mut c = Clock::new();
    let mut found = Vec::new();
    job::scan(std::slice::from_ref(&lib), &AtomicBool::new(false), |p| found.push(p));
    c.lap("scan");
    let items: Vec<Item> = found.into_iter().map(|p| Item::new(p, None)).collect();
    c.lap("read names");
    let jobs: Vec<(Item, PathBuf)> =
        items.into_iter().filter_map(|i| job::new_path(&i, &st).ok().map(|p| (i, p))).collect();
    c.lap("plan");
    assert!(jobs.len() * 10 > files * 5, "only {} of {files} files got a name", jobs.len());
    c.skip();
    let mut folders = Folders::default();
    let steps: Vec<Step> = jobs.iter().flat_map(|(i, to)| folders.steps_for(&i.path, to, &i.info)).collect();
    c.lap("companions");
    let bad = rename::conflicts(&steps, Action::Move);
    c.lap("conflicts");
    drop((steps, folders));
    let mut db = Db::at(&t.path().join("db.sqlite")).unwrap();
    c.skip();
    let what = Order2 { action: Action::Move, metadata: Mode::None };
    let (mut last, mut renamed) = (0, Instant::now());
    let from = Instant::now();
    let mut o = job::run(&jobs, &st, what, &HashMap::new(), Some(&mut db), |_, i, _| {
        last = last.max(i);
        renamed = Instant::now();
        true
    })
    .unwrap();
    c.rows.push(("rename", renamed - from, memory()));
    c.rows.push(("records", renamed.elapsed(), memory()));
    assert!(o.notes.is_empty(), "{:?}", o.notes);
    assert_eq!(
        o.failed.len(),
        bad.len(),
        "{:?}",
        o.failed.iter().take(5).map(|(s, w)| (&s.from, &s.to, w)).collect::<Vec<_>>()
    );
    // Every file once, whatever it is called, and those renamed where the record says.
    let after = picture(t.path());
    let media: BTreeMap<_, _> =
        after.iter().filter(|(k, _)| !k.starts_with("db.sqlite")).map(|(a, b)| (a.clone(), b.clone())).collect();
    assert!(contents(&media) == held, "files were lost, doubled or changed");
    let short = |p: &Path, d: &Path| p.strip_prefix(d).unwrap().to_string_lossy().replace('\\', "/");
    let kept = db.batch(&o.batch.id).unwrap().unwrap();
    assert_eq!(kept.steps.len(), o.batch.steps.len());
    for s in &kept.steps {
        assert_eq!(after.get(&short(&s.to, t.path())), Some(&short(&s.from, &lib)));
    }
    let noted: usize = after
        .keys()
        .filter(|k| k.ends_with(record::FILE))
        .map(|k| record::read(t.path().join(k).parent().unwrap()).unwrap().renames.len())
        .sum();
    assert_eq!(noted, kept.steps.len());
    c.skip();
    let failed = job::undo(&mut o.batch, &st, Some(&mut db));
    c.lap("undo");
    assert!(failed.is_empty(), "{:?}", failed.first());
    same(&before, &picture(&lib), "after the undo");
    assert!(!out.exists(), "{:?}", picture(&out).keys().take(5).collect::<Vec<_>>());
    (files, c.rows)
}

fn tell(files: usize, rows: &[(&'static str, Duration, u64)]) {
    eprintln!("{files} files");
    for (what, t, mb) in rows {
        eprintln!(
            "  {what:<12}{:>9.2} s {:>9.1} µs a file {mb:>6} MB",
            t.as_secs_f64(),
            t.as_secs_f64() * 1e6 / files as f64
        );
    }
}

/// No stage may take much longer a file when there are more of them. Short ones are too jumpy to compare.
fn steady(few: &(usize, Vec<(&'static str, Duration, u64)>), many: &(usize, Vec<(&'static str, Duration, u64)>)) {
    for (a, b) in few.1.iter().zip(&many.1) {
        let (x, y) = (a.1.as_secs_f64() / few.0 as f64, b.1.as_secs_f64() / many.0 as f64);
        assert!(
            b.1 < Duration::from_secs(2) || y < 6.0 * x,
            "“{}” gets slower with more files: {:.1} to {:.1} µs each",
            a.0,
            x * 1e6,
            y * 1e6
        );
    }
}

#[test]
fn fifty_thousand_files_there_and_back() {
    let few = all_stages(8_000);
    tell(few.0, &few.1);
    let many = all_stages(50_000);
    tell(many.0, &many.1);
    assert!(many.0 >= 50_000, "{}", many.0);
    steady(&few, &many);
}

#[test]
#[ignore = "takes minutes"]
fn two_hundred_thousand_files_there_and_back() {
    let few = all_stages(50_000);
    tell(few.0, &few.1);
    let many = all_stages(200_000);
    tell(many.0, &many.1);
    steady(&few, &many);
}

/// One folder with everything in it, renamed where it is, twice over, with a record that grows.
#[test]
fn one_very_full_folder() {
    setup();
    let run = |n: usize| {
        let t = tempfile::tempdir().unwrap();
        let info = wmr_core::detect::detect(Path::new("/x/The.Show.S01E01.720p.WEB-DL.x264-GRP.mkv"), None);
        for i in 0..n {
            fs::write(t.path().join(format!("a{i}.mkv")), i.to_string()).unwrap();
        }
        let before = picture(t.path());
        let go = |a: char, b: char| {
            let steps: Vec<Step> = (0..n)
                .map(|i| Step {
                    from: t.path().join(format!("{a}{i}.mkv")),
                    to: t.path().join(format!("{b}{i}.mkv")),
                    info: Some(Box::new(info.clone())),
                })
                .collect();
            let (b, bad) = rename::apply(&steps, Action::Move, &Pacer::none(), |_, _| true).unwrap();
            assert!(bad.is_empty());
            let at = Instant::now();
            assert_eq!(record::write_files(&b), Vec::<String>::new());
            rename::settle(&b);
            (b, at.elapsed())
        };
        let (mut one, _) = go('a', 'b');
        let (mut two, took) = go('b', 'c');
        let r = record::read(t.path()).unwrap();
        assert_eq!(r.renames.len(), n);
        assert!(r.renames.iter().all(|e| e.original_name.starts_with('a') && e.new_name.starts_with('c')));
        let st = Settings { pace: Choice::Off, ..Settings::default() };
        assert!(job::undo(&mut two, &st, None).is_empty());
        assert!(job::undo(&mut one, &st, None).is_empty());
        same(&before, &picture(t.path()), "after both undos");
        took
    };
    let (few, many) = (run(3_000), run(15_000));
    eprintln!("writing the record of one folder: {few:?} for 3000, {many:?} for 15000");
    assert!(many < Duration::from_secs(1) || many < few * 15, "{few:?}, then {many:?}");
}

/// Many files moved out of a folder where as many stay.
#[test]
fn a_full_folder_that_stays() {
    setup();
    let run = |n: usize| {
        let t = tempfile::tempdir().unwrap();
        for i in 0..n {
            fs::create_dir_all(t.path().join("in")).unwrap();
            fs::write(t.path().join(format!("in/{i}.mkv")), i.to_string()).unwrap();
            fs::write(t.path().join(format!("in/{i}.stays")), i.to_string()).unwrap();
        }
        let steps: Vec<Step> = (0..n)
            .map(|i| common::step(t.path().join(format!("in/{i}.mkv")), t.path().join(format!("out/{i}/{i}.mkv"))))
            .collect();
        let at = Instant::now();
        let (b, _) = rename::apply(&steps, Action::Move, &Pacer::none(), |_, _| true).unwrap();
        rename::settle(&b);
        at.elapsed()
    };
    let (few, many) = (run(500), run(4_000));
    eprintln!("out of a folder that stays full: {few:?} for 500, {many:?} for 4000");
    assert!(many < Duration::from_secs(2) || many < few * 24, "{few:?}, then {many:?}");
}

/// Files dropped on the window one by one are each a place to look.
#[test]
fn many_places_to_scan() {
    let t = tempfile::tempdir().unwrap();
    let all: Vec<PathBuf> = (0..20_000).map(|i| t.path().join(format!("Some Film {i} (2001).mkv"))).collect();
    all.iter().for_each(|p| fs::write(p, "x").unwrap());
    let at = Instant::now();
    let mut n = 0;
    job::scan(&all, &AtomicBool::new(false), |_| n += 1);
    eprintln!("20000 places looked at in {:?}", at.elapsed());
    assert_eq!(n, all.len());
    assert!(at.elapsed() < Duration::from_secs(20), "{:?}", at.elapsed());
}

/// With the waits chosen by drive, asking which drive a folder is on must not cost more than the rename.
#[test]
fn many_folders_with_waits_by_place() {
    let t = tempfile::tempdir().unwrap();
    let st = Settings {
        paces: wmr_core::pace::Place::ALL.into_iter().map(|p| (p, Default::default())).collect(),
        ..Settings::default()
    };
    let p = Pacer::new(&st);
    let at = Instant::now();
    for i in 0..1_000 {
        assert!(p.wait(&t.path().join(format!("{i}/a.mkv")), i + 1, || true));
    }
    eprintln!("the place of 1000 folders: {:?}", at.elapsed());
    assert!(at.elapsed() < Duration::from_secs(4), "{:?}", at.elapsed());
}

/// Details written along the way are taken back too.
#[test]
fn a_thousand_files_with_details() {
    setup();
    // Made-up files have no length to ask for.
    wmr_core::tools::choose("ffprobe", "/usr/bin/false");
    let t = tempfile::tempdir().unwrap();
    let lib = t.path().join("in");
    library(&lib, 1_000);
    let before = picture(&lib);
    let held = contents(&before);
    let st = Settings {
        output: t.path().join("out").to_string_lossy().into_owned(),
        artwork: false,
        pace: Choice::Off,
        ..Settings::default()
    };
    let mut jobs = Vec::new();
    job::scan(std::slice::from_ref(&lib), &AtomicBool::new(false), |p| {
        let i = Item::new(p, None);
        if let Ok(to) = job::new_path(&i, &st) {
            jobs.push((i, to));
        }
    });
    assert!(
        jobs.iter().any(|(i, _)| i.info.kind == Kind::Music) && jobs.iter().any(|(i, _)| i.info.kind == Kind::Episode)
    );
    let mut db = Db::at(&t.path().join("db.sqlite")).unwrap();
    let what = Order2 { action: Action::Move, metadata: Mode::Both };
    let at = Instant::now();
    let mut o = job::run(&jobs, &st, what, &HashMap::new(), Some(&mut db), |_, _, _| true).unwrap();
    eprintln!("{} files with {} of details: {:?}", o.batch.steps.len(), o.batch.made.len(), at.elapsed());
    assert!(o.failed.is_empty(), "{:?}", o.failed.first());
    assert!(!o.batch.made.is_empty());
    let mut all = contents(&picture(&lib.parent().unwrap().join("out")));
    if lib.exists() {
        all.extend(contents(&picture(&lib)));
    }
    let all: std::collections::HashSet<String> = all.into_iter().collect();
    assert!(held.iter().all(|h| all.contains(h)), "a file was lost or changed");
    assert!(job::undo(&mut o.batch, &st, Some(&mut db)).is_empty());
    same(&before, &picture(&lib), "after the undo");
    assert!(!t.path().join("out").exists(), "{:?}", picture(&t.path().join("out")).keys().take(5).collect::<Vec<_>>());
}
