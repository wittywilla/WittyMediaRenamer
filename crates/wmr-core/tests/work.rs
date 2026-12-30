//! Renaming, putting back, the records of it, and the details written along the way.
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::sync::atomic::AtomicBool;

use wmr_core::job::{self, Item, Order2};
use wmr_core::lookup::{Ep, Found, Order, Source};
use wmr_core::metadata::Mode;
use wmr_core::model::{Info, Kind};
use wmr_core::pace::Pacer;
use wmr_core::record::{self, Db};
use wmr_core::rename::{self, Action, Step};
use wmr_core::settings::{self, Settings};
use wmr_core::template::{self, Style};

fn setup() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        settings::use_data_dir(&std::env::temp_dir().join(format!("wmr-test-{}", std::process::id())));
    });
}

fn put(p: &Path, s: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, s).unwrap();
}

fn step(a: &Path, b: &Path) -> Step {
    Step { from: a.into(), to: b.into(), info: None }
}

fn tree(d: &Path) -> Vec<String> {
    let mut v = Vec::new();
    let mut todo = vec![d.to_path_buf()];
    while let Some(p) = todo.pop() {
        for e in fs::read_dir(&p).unwrap().flatten() {
            v.push(e.path().strip_prefix(d).unwrap().to_string_lossy().replace('\\', "/"));
            if e.path().is_dir() {
                todo.push(e.path());
            }
        }
    }
    v.sort();
    v
}

#[test]
fn patterns() {
    let mut i = Info {
        kind: Kind::Movie,
        title: "The Shed".into(),
        year: Some(1982),
        edition: "Remastered".into(),
        ..Info::default()
    };
    i.ids.insert("imdb".into(), "tt0099999".into());
    let r = |s: Style, i: &Info| template::render(s.pattern(i.kind), i, "x").unwrap();
    assert_eq!(r(Style::Plex, &i), "The Shed (1982) {imdb-tt0099999}/The Shed (1982) {edition-Remastered}");
    assert_eq!(r(Style::Kodi, &i), "The Shed (1982)/The Shed (1982) - Remastered");
    let e = Info {
        kind: Kind::Episode,
        title: "What? A: Show/Name".into(),
        season: Some(1),
        episodes: vec![2, 3],
        episode_title: "..".into(),
        ..Info::default()
    };
    let p = r(Style::Witty, &e);
    assert!(p.split('/').count() == 3 && !p.contains(['?', ':']), "{p}");
    let bad = Info { title: "../../etc".into(), ..Info::default() };
    assert!(!r(Style::Witty, &bad).split('/').any(|x| x == ".." || x.is_empty()));
}

#[test]
fn swap_chain_case_and_back() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let p = |n: &str| t.path().join(n);
    for n in ["a", "b", "c", "Case"] {
        put(&p(n), n);
    }
    let steps = [step(&p("a"), &p("b")), step(&p("b"), &p("a")), step(&p("c"), &p("d")), step(&p("Case"), &p("case"))];
    let (mut b, bad) = rename::apply(&steps, Action::Move, &Pacer::none(), |_, _| true).unwrap();
    assert!(bad.is_empty(), "{bad:?}");
    assert_eq!(
        (fs::read_to_string(p("a")).unwrap().as_str(), fs::read_to_string(p("b")).unwrap().as_str()),
        ("b", "a")
    );
    assert_eq!(tree(t.path()), ["a", "b", "case", "d"]);
    assert!(rename::undo(&mut b, &Pacer::none()).is_empty());
    assert!(b.undone);
    assert_eq!(tree(t.path()), ["Case", "a", "b", "c"]);
    assert_eq!(fs::read_to_string(p("a")).unwrap(), "a");
}

#[test]
fn never_replaces() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let p = |n: &str| t.path().join(n);
    put(&p("a"), "a");
    put(&p("b"), "b");
    put(&p("c"), "c");
    let steps = [step(&p("a"), &p("b")), step(&p("c"), &p("x/y"))];
    let (b, bad) = rename::apply(&steps, Action::Move, &Pacer::none(), |_, _| true).unwrap();
    assert_eq!((b.steps.len(), bad.len()), (1, 1));
    assert_eq!(fs::read_to_string(p("a")).unwrap(), "a");
    assert_eq!(fs::read_to_string(p("b")).unwrap(), "b");
    rename::settle(&b);
}

#[allow(clippy::type_complexity)]
fn episode_job(root: &Path) -> (Vec<(Item, PathBuf)>, HashMap<String, Vec<Order>>, Settings) {
    put(&root.join("in/Show.Name.S01E01.720p.mkv"), "one");
    put(&root.join("in/Show.Name.S01E01.720p.en.srt"), "sub");
    put(&root.join("in/Show.Name.S01E02.720p.mkv"), "two");
    let ep = |id: &str, n: u32, t: &str| Ep {
        id: id.into(),
        season: 1,
        number: n,
        title: t.into(),
        aired: "2020-01-01".into(),
        overview: "Plot & <more>".into(),
        ..Ep::default()
    };
    let aired = Order {
        key: "aired".into(),
        label: "As first aired".into(),
        region: String::new(),
        eps: vec![ep("10", 1, "Pilot"), ep("11", 2, "Second")],
    };
    let jp = Order {
        key: "x".into(),
        label: "Japan order".into(),
        region: "JP".into(),
        eps: vec![ep("11", 1, "Second"), ep("10", 2, "Pilot")],
    };
    let f = Found {
        source: Source::TvMaze,
        id: "5".into(),
        kind: Kind::Episode,
        title: "Show Name".into(),
        year: Some(2020),
        ids: [("tvmaze".to_owned(), "5".to_owned())].into(),
        overview: "A show".into(),
        full: true,
        ..Found::default()
    };
    let orders = vec![aired, jp];
    let st =
        Settings { output: root.join("out").to_string_lossy().into_owned(), artwork: false, ..Settings::default() };
    let mut roots = Vec::new();
    job::scan(&[root.join("in")], &AtomicBool::new(false), |p| roots.push(p));
    let items = roots
        .into_iter()
        .map(|p| {
            let mut i = Item::new(p, None);
            job::take(&mut i, &f, &orders, &job::Numbering { from: "aired".into(), to: "x".into() });
            let to = job::new_path(&i, &st).unwrap();
            (i, to)
        })
        .collect();
    (items, [(job::show_key(&f), orders)].into(), st)
}

#[test]
fn whole_job_and_back() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let (items, orders, st) = episode_job(t.path());
    let mut db = Db::at(&t.path().join("db.sqlite")).unwrap();
    let mut o = job::run(
        &items,
        &st,
        Order2 { action: Action::Move, metadata: Mode::Both },
        &orders,
        Some(&mut db),
        |_, _, _| true,
    )
    .unwrap();
    assert!(o.failed.is_empty() && o.notes.is_empty(), "{:?} {:?}", o.failed, o.notes);
    let all = tree(&t.path().join("out"));
    let s = "Show Name (2020)";
    for want in [
        "show.wittyinfo",
        "tvshow.nfo",
        "Season 01/Show Name (2020) - S01E02 - Pilot.mkv",
        "Season 01/Show Name (2020) - S01E02 - Pilot.en.srt",
        "Season 01/Show Name (2020) - S01E02 - Pilot.wittyinfo",
        "Season 01/Show Name (2020) - S01E02 - Pilot.nfo",
        "Season 01/Show Name (2020) - S01E01 - Second.mkv",
        "Season 01/.wittymediarenamer",
    ] {
        assert!(all.contains(&format!("{s}/{want}")), "{want} is missing in {all:#?}");
    }
    if let Ok(keep) = std::env::var("WMR_KEEP") {
        let _ = std::process::Command::new("cp").arg("-R").arg(t.path().join("out")).arg(keep).status();
    }
    // The folder's file knows it, and a fresh database takes it in once.
    let dir = t.path().join("out").join(s).join("Season 01");
    let found = record::batches_in(&dir).unwrap();
    assert_eq!(found[0].steps.len(), 3);
    assert!(db.knows(&found).unwrap());
    let mut other = Db::at(&t.path().join("other.sqlite")).unwrap();
    assert!(!other.knows(&found).unwrap());
    assert_eq!(other.import(found.clone()).unwrap(), 3);
    assert_eq!(other.import(found).unwrap(), 0);
    assert_eq!(other.rows("pilot", 10).unwrap().len(), 2);
    other.tell("2 subtitles saved", &["Pilot 100%.mkv".to_owned()]).unwrap();
    assert_eq!(other.deeds("100%", 9).unwrap()[0].what, "2 subtitles saved");
    assert!(other.deeds("other", 9).unwrap().is_empty());
    let back = other.batch(&o.batch.id).unwrap().unwrap();
    assert_eq!(back.steps[0].from.canonicalize().ok(), None);
    // Undo from the imported record alone.
    assert!(job::undo(&mut o.batch, &st, Some(&mut db)).is_empty());
    assert_eq!(
        tree(&t.path().join("in")),
        ["Show.Name.S01E01.720p.en.srt", "Show.Name.S01E01.720p.mkv", "Show.Name.S01E02.720p.mkv"]
    );
    assert!(!t.path().join("out").join(s).exists(), "{:?}", tree(&t.path().join("out")));
    assert!(db.batch(&o.batch.id).unwrap().unwrap().undone);
}

#[test]
fn undo_from_an_imported_file_after_the_folder_moved() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let lib = t.path().join("lib");
    put(&lib.join("old.name.2001.mkv"), "x");
    let info = Info { title: "Old Name".into(), ..Info::default() };
    let s =
        Step { from: lib.join("old.name.2001.mkv"), to: lib.join("Old Name (2001).mkv"), info: Some(Box::new(info)) };
    let (b, _) = rename::apply(&[s], Action::Move, &Pacer::none(), |_, _| true).unwrap();
    assert!(record::write_files(&b).is_empty());
    rename::settle(&b);
    let moved = t.path().join("elsewhere");
    fs::rename(&lib, &moved).unwrap();
    let mut found = record::batches_in(&moved).unwrap();
    assert!(job::undo(&mut found[0], &Settings::default(), None).is_empty());
    assert_eq!(tree(&moved), ["old.name.2001.mkv"]);
}

#[test]
fn a_strangers_record_stays_in_its_folder() {
    let t = tempfile::tempdir().unwrap();
    fs::write(t.path().join(record::FILE), r#"{"format":"wittymediarenamer","version":1,"renames":[{"batch":"1","old_path":"x","oldPath":"a.mkv","newName":"../../secret"},{"batch":"1","oldPath":"a.mkv","newName":"b.mkv"}]}"#).unwrap();
    let b = record::batches_in(t.path()).unwrap();
    assert_eq!(b[0].steps.len(), 1);
    assert_eq!(b[0].steps[0].to, t.path().join("b.mkv"));
}

/// A downloaded folder can't have its files put elsewhere, whatever its record says, and also not with a seal that was
/// copied from another line.
#[test]
fn a_strangers_record_moves_nothing_out() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let pack = t.path().join("downloads/pack");
    let start = t.path().join("start");
    fs::create_dir_all(&start).unwrap();
    for n in ["a.mkv", "b.mkv", "c.plist", "d.mkv", "e.mkv", "own.mkv"] {
        put(&pack.join(n), n);
    }
    let s = Step { from: pack.join("own.mkv"), to: pack.join("Own (2001).mkv"), info: None };
    let (b, _) = rename::apply(&[s], Action::Move, &Pacer::none(), |_, _| true).unwrap();
    assert!(record::write_files(&b).is_empty());
    rename::settle(&b);
    let mut r: serde_json::Value = serde_json::from_slice(&fs::read(pack.join(record::FILE)).unwrap()).unwrap();
    let seal = r["renames"][0]["seal"].clone();
    assert_eq!(seal.as_str().unwrap().len(), 64);
    let lines = r["renames"].as_array_mut().unwrap();
    let whole = start.join("evil.mkv").to_string_lossy().into_owned();
    for (old, new) in [
        ("../../start/evil.mkv", "a.mkv"),
        (whole.as_str(), "b.mkv"),
        ("../../start/c.plist", "c.plist"),
        ("x.command", "d.mkv"),
        (".hidden.mkv", "e.mkv"),
    ] {
        lines.push(serde_json::json!({"batch": "2", "oldPath": old, "newName": new, "seal": seal}));
    }
    fs::write(pack.join(record::FILE), r.to_string()).unwrap();
    for mut b in record::batches_in(&pack).unwrap() {
        let _ = job::undo(&mut b, &Settings::default(), None);
    }
    assert!(tree(&start).is_empty(), "{:?}", tree(&start));
    let mut left = tree(&pack);
    left.retain(|n| n != record::FILE);
    assert_eq!(left, ["a.mkv", "c.plist", "d.mkv", "e.mkv", "evil.mkv", "own.mkv"]);
}

/// "Copied" from itself, from another spelling of itself, or from a link to it: an undo takes no only copy away.
#[test]
fn an_only_copy_is_never_taken_away() {
    setup();
    for action in ["copy", "hard-link", "sym-link"] {
        for old in ["Holiday.mkv", "holiday.mkv", "link.mkv"] {
            let t = tempfile::tempdir().unwrap();
            let film = t.path().join("Holiday.mkv");
            put(&film, "the only one");
            #[cfg(unix)]
            std::os::unix::fs::symlink(&film, t.path().join("link.mkv")).unwrap();
            let r = serde_json::json!({"format": "wittymediarenamer", "version": 1, "renames": [{"batch": "1", "action": action, "oldPath": old, "newName": "Holiday.mkv"}]});
            fs::write(t.path().join(record::FILE), r.to_string()).unwrap();
            for mut b in record::batches_in(t.path()).unwrap() {
                let _ = job::undo(&mut b, &Settings::default(), None);
            }
            assert_eq!(fs::read_to_string(&film).unwrap(), "the only one", "{action} {old}");
        }
    }
}

#[test]
fn copies_and_links_are_taken_away_again() {
    setup();
    for action in [Action::Copy, Action::HardLink, Action::SymLink] {
        // Windows lets only some people make symbolic links.
        if cfg!(windows) && action == Action::SymLink {
            continue;
        }
        let t = tempfile::tempdir().unwrap();
        put(&t.path().join("in/a.mkv"), "a film");
        let steps = [
            step(&t.path().join("in/a.mkv"), &t.path().join("in/B.mkv")),
            step(&t.path().join("in/a.mkv"), &t.path().join("out/a.mkv")),
        ];
        for s in &steps {
            let (mut b, bad) = rename::apply(std::slice::from_ref(s), action, &Pacer::none(), |_, _| true).unwrap();
            assert!(bad.is_empty() && s.to.exists(), "{bad:?}");
            assert!(job::undo(&mut b, &Settings::default(), None).is_empty(), "{action:?} {:?}", s.to);
        }
        assert_eq!(tree(t.path()), ["in", "in/a.mkv"], "{action:?}");
    }
}

#[test]
fn stopped_halfway_keeps_every_file() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let p = |n: usize| t.path().join(format!("{n}"));
    for n in 0..100 {
        put(&p(n), &n.to_string());
    }
    // Every name is another's: all step aside first.
    let steps: Vec<Step> = (0..100).map(|n| step(&p(n), &p((n + 1) % 100))).collect();
    let (b, bad) = rename::apply(&steps, Action::Move, &Pacer::none(), |i, _| i < 50).unwrap();
    let mut held: Vec<usize> =
        tree(t.path()).iter().map(|n| fs::read_to_string(t.path().join(n)).unwrap().parse().unwrap()).collect();
    held.sort();
    assert_eq!(held, (0..100).collect::<Vec<_>>(), "{} done, {} failed", b.steps.len(), bad.len());
    rename::settle(&b);
}

#[test]
fn stays_in_the_folders_it_has() {
    let st = Settings { style: Style::Witty, ..Settings::default() };
    let i = Item::new("/tv/Show Name (2020)/Season 1/show.name.s01e02.mkv".into(), None);
    assert_eq!(
        job::new_path(&i, &st).unwrap(),
        Path::new("/tv/Show Name (2020)/Season 01/Show Name (2020) - S01E02.mkv")
    );
    let i = Item::new("/m/The.Lattice.1999.1080p-X/The.Lattice.1999.1080p-X.mkv".into(), None);
    assert_eq!(job::new_path(&i, &st).unwrap(), Path::new("/m/The Lattice (1999)/The Lattice (1999) - 1080p.mkv"));
}

/// A stranger's record can call two files a copy that only have the same size, time and ends.
#[test]
fn a_twin_from_a_stranger_is_kept() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let film = |middle: u8| [vec![1; 1 << 20], vec![middle; 1 << 20], vec![1; 1 << 20]].concat();
    let (old, new) = (t.path().join("Old.mkv"), t.path().join("New.mkv"));
    let undo = |action: &str| {
        let line = serde_json::json!({"batch": "1", "action": action, "oldPath": "Old.mkv", "newName": "New.mkv"});
        let r = serde_json::json!({"format": "wittymediarenamer", "version": 1, "renames": [line]});
        fs::write(t.path().join(record::FILE), r.to_string()).unwrap();
        let mut all = record::batches_in(t.path()).unwrap();
        all.iter_mut().flat_map(|b| job::undo(b, &Settings::default(), None)).count()
    };
    for action in ["copy", "hard-link"] {
        fs::write(&old, film(2)).unwrap();
        fs::write(&new, film(3)).unwrap();
        let when = fs::metadata(&old).unwrap().modified().unwrap();
        fs::File::options().write(true).open(&new).unwrap().set_modified(when).unwrap();
        assert_eq!(undo(action), 1, "{action}");
        assert!(fs::read(&new).unwrap() == film(3), "{action}");
        // Real ones still go.
        fs::remove_file(&new).unwrap();
        if action == "copy" {
            fs::copy(&old, &new).unwrap();
        } else {
            fs::hard_link(&old, &new).unwrap();
        }
        assert_eq!(undo(action), 0, "{action}");
        assert!(old.exists() && !new.exists(), "{action}");
    }
}
