//! Folders that can't be written, files that change under the work, full disks, strange names and damaged records.
#![cfg(unix)]
mod common;

use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::sync::Once;
use std::sync::atomic::AtomicBool;

use common::{Dice, contents, media, picture, put, same, step};
use wmr_core::job;
use wmr_core::pace::{Choice, Pacer};
use wmr_core::record::{self, Db};
use wmr_core::rename::{self, Action, Batch, Step};
use wmr_core::settings::{self, Settings};

fn setup() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        settings::use_data_dir(&std::env::temp_dir().join(format!("wmr-awkward-{}", std::process::id())));
    });
}

fn go(steps: &[Step], action: Action) -> (Batch, Vec<(Step, String)>) {
    let (b, bad) = rename::apply(steps, action, &Pacer::none(), |_, _| true).unwrap();
    rename::settle(&b);
    (b, bad)
}

fn back(b: &mut Batch) -> Vec<(Step, String)> {
    job::undo(b, &Settings { pace: Choice::Off, ..Settings::default() }, None)
}

fn mode(p: &Path, m: u32) {
    fs::set_permissions(p, fs::Permissions::from_mode(m)).unwrap();
}

#[test]
fn folders_that_cant_be_written() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let p = |n: &str| t.path().join(n);
    put(&p("locked/a"), "a");
    put(&p("open/b"), "b");
    put(&p("full/x"), "x");
    let before = picture(t.path());
    mode(&p("locked"), 0o555);
    mode(&p("full"), 0o555);
    let (b, bad) = go(&[step(p("locked/a"), p("new/deep/a")), step(p("open/b"), p("full/b"))], Action::Move);
    mode(&p("locked"), 0o755);
    mode(&p("full"), 0o755);
    assert_eq!((b.steps.len(), bad.len()), (0, 2), "{bad:?}");
    // Not there twice, and no empty folder was left.
    same(&before, &picture(t.path()), "nothing could be moved");
    // A copy out of such a folder works.
    mode(&p("locked"), 0o555);
    let (mut b, bad) = go(&[step(p("locked/a"), p("new/a"))], Action::Copy);
    assert!(bad.is_empty() && p("new/a").exists());
    assert!(back(&mut b).is_empty());
    mode(&p("locked"), 0o755);
    same(&before, &picture(t.path()), "the copy was taken back");
}

/// What happens between the plan and a file's turn.
#[test]
fn files_change_under_the_work() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let p = |n: &str| t.path().join(n);
    for n in ["first", "deleted", "changed", "wanted", "swap a", "swap b"] {
        put(&p(&format!("in/{n}")), n);
    }
    let steps = [
        step(p("in/first"), p("out/first")),
        step(p("in/deleted"), p("gone/deleted")),
        step(p("in/changed"), p("out/changed")),
        step(p("in/wanted"), p("out/wanted")),
        step(p("in/swap a"), p("in/swap b")),
        step(p("in/swap b"), p("in/swap a")),
    ];
    let (mut b, bad) = rename::apply(&steps, Action::Move, &Pacer::none(), |i, _| {
        if i == 1 {
            fs::remove_file(p("in/deleted")).unwrap();
            fs::write(p("in/changed"), "changed since").unwrap();
            put(&p("out/wanted"), "a stranger's");
            put(&p("in/swap b"), "came in between");
        }
        true
    })
    .unwrap();
    rename::settle(&b);
    let now = picture(t.path());
    let held = |n: &str| now.get(n).map(String::as_str);
    assert_eq!(held("out/changed"), Some("changed since"));
    assert_eq!(held("out/wanted"), Some("a stranger's"));
    assert_eq!(held("in/wanted"), Some("wanted"));
    assert_eq!(held("in/swap b"), Some("came in between"));
    assert!(!p("gone").exists(), "an empty folder was left");
    assert_eq!(contents(&now).len(), 7, "{now:#?}");
    for n in ["swap a", "swap b"] {
        assert_eq!(now.values().filter(|v| *v == n).count(), 1);
    }
    assert!(!now.keys().any(|k| k.contains("wmr-")), "{now:#?}");
    assert!((3..=4).contains(&bad.len()), "{bad:#?}");
    back(&mut b);
    assert_eq!(contents(&picture(t.path())), contents(&now));
}

#[test]
fn a_copy_changed_in_its_middle_is_kept() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let p = |n: &str| t.path().join(n);
    put(&p("a"), &"x".repeat(3_000_000));
    put(&p("b"), &"y".repeat(3_000_000));
    let (mut b, _) = go(&[step(p("a"), p("c/a")), step(p("b"), p("c/b"))], Action::Copy);
    let mut s = "x".repeat(3_000_000).into_bytes();
    s[1_500_000] = b'!';
    fs::write(p("c/a"), &s).unwrap();
    assert_eq!(back(&mut b).len(), 1);
    assert!(p("c/a").exists() && !p("c/b").exists());
}

#[cfg(target_os = "macos")]
#[test]
fn a_full_disk() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let Some(d) = common::Disk::new(t.path(), &t.path().join("small"), "HFS+", "8m") else { return };
    let p = |n: &str| t.path().join(n);
    let mut steps = Vec::new();
    for i in 0..12 {
        put(&p(&format!("in/{i}")), &format!("{i} ").repeat(700_000));
        steps.push(step(p(&format!("in/{i}")), d.at.join(format!("lib/{i}/{i}"))));
    }
    let before = picture(&p("in"));
    for action in [Action::Move, Action::Copy] {
        let (mut b, bad) = go(&steps, action);
        assert!(!bad.is_empty() && !b.steps.is_empty(), "{} moved, {} not", b.steps.len(), bad.len());
        assert!(bad.iter().all(|(_, e)| wmr_core::log::explain(e).0.contains("full")), "{:?}", bad[0].1);
        let lib = picture(&d.at.join("lib"));
        assert!(!lib.keys().any(|k| k.contains("wmr-")), "{lib:#?}");
        assert_eq!(lib.keys().filter(|k| k.ends_with('/')).count(), b.steps.len(), "{lib:#?}");
        let mut all = contents(&lib);
        if action == Action::Move {
            all.extend(contents(&picture(&p("in"))));
            all.sort();
            assert_eq!(all, contents(&before));
        }
        // The record doesn't fit either: said, and no half of one is left.
        let _ = fs::write(d.at.join("filler"), vec![1; 9 << 20]);
        for s in &mut b.steps {
            s.info = Some(Box::new(wmr_core::model::Info { flags: "x".repeat(300_000), ..Default::default() }));
        }
        let notes = record::write_files(&b);
        assert!(!notes.is_empty());
        assert!(!picture(&d.at).keys().any(|k| k.contains(".wmr-half")));
        fs::remove_file(d.at.join("filler")).unwrap();
        assert!(back(&mut b).is_empty());
        same(&before, &picture(&p("in")), "after the undo");
        assert!(!d.at.join("lib").exists(), "{:?}", picture(&d.at.join("lib")));
    }
}

#[test]
fn strange_names() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let p = |n: &str| t.path().join(n);
    let long = |c: char, end: &str| format!("{}{end}", c.to_string().repeat(255 - end.len()));
    let names = [
        (long('a', ".mkv"), long('b', ".mkv")),
        ("caf\u{e9}.mkv".into(), "cafe\u{301} 2.mkv".into()),
        // Composed to decomposed and the other way: on a Mac both are one name.
        ("Orv\u{e9}la.mkv".into(), "Orve\u{301}la.mkv".into()),
        ("Te\u{301}mbor.mkv".into(), "T\u{e9}mbor.mkv".into()),
        ("👩‍👩‍👧‍👦🎬.mkv".into(), "🎬👩‍👩‍👧‍👦.mkv".into()),
        ("등불 언덕.mkv".into(), "灯火の丘と海.mkv".into()),
        ("lower.mkv".into(), "LOWER.mkv".into()),
        ("ß.mkv".into(), "SS.mkv".into()),
        (" space .mkv".into(), "-dash 'quote' \"double\" $x `y`.mkv".into()),
    ];
    for (i, (a, _)) in names.iter().enumerate() {
        put(&p(a), &i.to_string());
    }
    let before = picture(t.path());
    let steps: Vec<Step> = names.iter().map(|(a, b)| step(p(a), p(b))).collect();
    for action in [Action::Move, Action::Copy] {
        let (mut b, bad) = go(&steps, action);
        let now = picture(t.path());
        if action == Action::Move {
            assert!(bad.is_empty(), "{bad:?}");
            assert_eq!(contents(&before), contents(&now));
            for (i, (_, to)) in names.iter().enumerate() {
                assert_eq!(now.get(to), Some(&i.to_string()), "{to} in {:?}", now.keys());
            }
        }
        assert_eq!(record::write_files(&b), Vec::<String>::new());
        assert!(back(&mut b).is_empty());
        same(&before, &picture(t.path()), "after the undo");
    }
    // One sign too many: said, and nothing happens.
    let (_, bad) = go(&[step(p("lower.mkv"), p(&"c".repeat(256)))], Action::Move);
    assert!(wmr_core::log::explain(&bad[0].1).0.contains("longer than"), "{bad:?}");
    same(&before, &picture(t.path()), "after a name that is too long");
    // A name that isn't text can't be written down, and doesn't hold up the others.
    use std::os::unix::ffi::OsStrExt;
    let odd = t.path().join(std::ffi::OsStr::from_bytes(b"bad \xff.mkv"));
    let (mut b, bad) = go(&[step(odd, p("x.mkv")), step(p("lower.mkv"), p("y.mkv"))], Action::Move);
    assert_eq!((b.steps.len(), bad.len()), (1, 1));
    back(&mut b);
}

#[test]
fn details_beside_the_longest_name() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join(format!("{}.json", "n".repeat(250)));
    settings::write_whole(&p, b"{}", false).unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"{}");
}

/// Locked in the Finder: it stays where it is, once, and a copy of it can be taken back.
#[cfg(target_os = "macos")]
#[test]
fn a_locked_file() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let Some(d) = common::Disk::new(t.path(), &t.path().join("other"), "APFS", "40m") else { return };
    let p = |n: &str| t.path().join("in").join(n);
    put(&p("a.mkv"), "a");
    put(&p("a.trickplay/320 - 10x10/0.jpg"), "sheet");
    let before = picture(&p(""));
    let flag = |f: &str| {
        for n in ["a.mkv", "a.trickplay/320 - 10x10/0.jpg"] {
            assert!(std::process::Command::new("/usr/bin/chflags").arg(f).arg(p(n)).status().unwrap().success());
        }
    };
    flag("uchg");
    let steps = |to: &Path| [step(p("a.mkv"), to.join("b.mkv")), step(p("a.trickplay"), to.join("b.trickplay"))];
    let far = d.at.join("lib");
    let (b, bad) = go(&steps(&far), Action::Move);
    assert!(b.steps.is_empty() && bad.len() == 2, "{bad:?}");
    assert!(bad.iter().all(|b| b.1.contains("locked")), "{bad:?}");
    assert!(!far.exists(), "{:?}", picture(&far));
    for to in [&far, &t.path().join("near")] {
        let (mut b, bad) = go(&steps(to), Action::Copy);
        assert!(bad.is_empty(), "{bad:?}");
        assert_eq!(contents(&before), contents(&picture(to)));
        assert!(back(&mut b).is_empty() && !to.exists());
    }
    same(&before, &picture(&p("")), "at the end");
    flag("nouchg");
}

/// Names that only differ in capitals are two files on some disks.
#[cfg(target_os = "macos")]
#[test]
fn capitals_that_matter() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let Some(d) = common::Disk::new(t.path(), &t.path().join("exact"), "Case-sensitive APFS", "40m") else { return };
    let p = |n: &str| d.at.join("f").join(n);
    put(&p("film.mkv"), "small");
    put(&p("Film.mkv"), "large");
    put(&p("other.mkv"), "other");
    let before = picture(&p(""));
    let (mut b, bad) = go(&[step(p("film.mkv"), p("Film.mkv")), step(p("other.mkv"), p("Other.mkv"))], Action::Move);
    assert_eq!((b.steps.len(), bad.len()), (1, 1), "{bad:?}");
    assert_eq!(contents(&before), contents(&picture(&p(""))));
    assert!(back(&mut b).is_empty());
    same(&before, &picture(&p("")), "after the undo");
}

#[cfg(target_os = "macos")]
#[test]
fn a_disk_without_hard_links() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let Some(d) = common::Disk::new(t.path(), &t.path().join("stick"), "ExFAT", "40m") else { return };
    let p = |n: String| d.at.join("f").join(n);
    let mut steps = Vec::new();
    for i in 0..100 {
        // Some are empty.
        put(&p(format!("{i}")), &if i % 10 == 0 { String::new() } else { i.to_string() });
        steps.push(step(p(format!("{i}")), p(format!("{}", (i + 1) % 100))));
        put(&p(format!("cap {i}")), &format!("cap {i}"));
        steps.push(step(p(format!("cap {i}")), p(format!("CAP {i}"))));
    }
    put(&p("taken".into()), "taken");
    put(&p("wants".into()), "wants");
    let before = picture(&p(String::new()));
    let (mut b, bad) = go(&steps, Action::Move);
    assert!(bad.is_empty(), "{:?}", bad.first());
    assert_eq!(contents(&before), contents(&picture(&p(String::new()))));
    assert!(back(&mut b).is_empty());
    same(&before, &picture(&p(String::new())), "after the undo");
    // Something is there by the time it is its turn.
    let (b, bad) = rename::apply(&[step(p("wants".into()), p("late".into()))], Action::Move, &Pacer::none(), |_, _| {
        put(&p("late".into()), "late");
        true
    })
    .unwrap();
    rename::settle(&b);
    assert_eq!(bad.len(), 1);
    assert_eq!(fs::read_to_string(p("late".into())).unwrap(), "late");
    assert_eq!(fs::read_to_string(p("wants".into())).unwrap(), "wants");
}

#[test]
fn links_in_a_ring() {
    let t = tempfile::tempdir().unwrap();
    put(&t.path().join("a/b/film.2001.mkv"), "x");
    symlink(t.path(), t.path().join("a/b/up")).unwrap();
    symlink(t.path().join("a/two"), t.path().join("a/one")).unwrap();
    symlink(t.path().join("a/one"), t.path().join("a/two")).unwrap();
    symlink(t.path().join("nowhere"), t.path().join("a/lost.mkv")).unwrap();
    let mut n = Vec::new();
    job::scan(&[t.path().to_path_buf()], &AtomicBool::new(false), |p| n.push(p));
    assert_eq!(n, [t.path().join("a/b/film.2001.mkv")]);
}

#[test]
fn a_damaged_history() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("renames.sqlite");
    let batch = |id: &str| Batch { id: id.into(), steps: vec![step("/x/a", "/x/b")], ..Batch::default() };
    Db::at(&p).unwrap().save(&batch("1")).unwrap();
    let good = fs::read(&p).unwrap();
    let mut torn = good.clone();
    torn[..100].fill(0x55);
    let mut middle = good.clone();
    let n = middle.len();
    middle[100..n].fill(0xee);
    for (n, bad) in
        [torn, middle, b"not a database, but long enough to be looked at as if it were one........".to_vec()]
            .into_iter()
            .enumerate()
    {
        for e in ["-wal", "-shm"] {
            let _ = fs::remove_file(t.path().join(format!("renames.sqlite{e}")));
        }
        fs::write(&p, &bad).unwrap();
        let mut db = Db::at(&p).unwrap_or_else(|e| panic!("{n}: {e}"));
        db.save(&batch("2")).unwrap();
        assert_eq!(db.rows("", 10).unwrap().len(), 1);
        // What was there is kept.
        assert!(fs::read_dir(t.path()).unwrap().flatten().any(|e| fs::read(e.path()).is_ok_and(|b| b == bad)), "{n}");
    }
    // An empty one is a new one.
    fs::write(t.path().join("empty"), "").unwrap();
    assert_eq!(Db::at(&t.path().join("empty")).unwrap().count().unwrap(), 0);
    // One that may not be read is an error, and stays.
    let q = t.path().join("locked.sqlite");
    Db::at(&q).unwrap().save(&batch("3")).unwrap();
    mode(&q, 0o000);
    assert!(Db::at(&q).is_err());
    mode(&q, 0o644);
    assert_eq!(Db::at(&q).unwrap().count().unwrap(), 1);
}

#[test]
fn damaged_journals_and_records() {
    setup();
    let dir = settings::data_dir().join("journal");
    fs::create_dir_all(&dir).unwrap();
    let bad: [&[u8]; 6] =
        [b"", b"{", b"\0\0\0\0", b"[]", b"{\"batch\":{\"id\":\"another\"},\"aside\":[]}", &[0xff; 5000]];
    for (i, b) in bad.iter().enumerate() {
        fs::write(dir.join(format!("bad{i}.json")), b).unwrap();
    }
    let got = rename::recover();
    assert!(got.is_empty(), "{got:?}");
    let left = || {
        fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("bad"))
            .collect::<Vec<_>>()
    };
    assert_eq!(left().len(), bad.len(), "{:?}", left());
    assert!(left().iter().all(|n| n.ends_with(".unreadable")));
    assert!(rename::recover().is_empty());
    assert_eq!(left().len(), bad.len());

    let t = tempfile::tempdir().unwrap();
    let f = t.path().join(record::FILE);
    put(&t.path().join("a"), "a");
    let mut now = "a".to_owned();
    for (i, b) in bad.iter().enumerate() {
        fs::write(&f, b).unwrap();
        let next = format!("b{i}");
        let (b, _) = go(&[step(t.path().join(&now), t.path().join(&next))], Action::Move);
        assert_eq!(record::write_files(&b), Vec::<String>::new());
        assert_eq!(record::read(t.path()).unwrap().renames.len(), 1);
        now = next;
    }
    // Each damaged one is still there.
    let kept = fs::read_dir(t.path())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains("unreadable"))
        .count();
    assert_eq!(kept, bad.len());
}

/// A stranger's file can carry the id of a batch of ours. What it says goes into a batch of its own.
#[test]
fn a_borrowed_id() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let (ours, theirs) = (t.path().join("ours"), t.path().join("theirs"));
    put(&ours.join("a.mkv"), "a");
    put(&theirs.join("new.mkv"), "theirs");
    let mut db = Db::at(&t.path().join("db.sqlite")).unwrap();
    let (b, _) = go(&[step(ours.join("a.mkv"), ours.join("b.mkv"))], Action::Move);
    db.save(&b).unwrap();
    record::write_files(&b);
    let line = serde_json::json!({"batch": b.id, "when": b.when, "action": "move", "oldPath": "old.mkv", "newName": "new.mkv"});
    let text = serde_json::json!({"format": "wittymediarenamer", "version": 1, "renames": [line]});
    fs::write(theirs.join(record::FILE), text.to_string()).unwrap();
    let read = record::batches_in(&theirs).unwrap();
    assert!(!db.knows(&read).unwrap());
    assert_eq!(db.import(read.clone()).unwrap(), 1);
    assert!(db.knows(&read).unwrap());
    assert_eq!(db.import(read).unwrap(), 0);
    // Ours, read again, is known.
    assert!(db.knows(&record::batches_in(&ours).unwrap()).unwrap());
    let own = db.batch(&b.id).unwrap().unwrap();
    assert!(own.steps.len() == 1 && !own.imported);
    let row = db.rows("new.mkv", 9).unwrap().remove(0);
    let mut other = db.batch(&row.batch).unwrap().unwrap();
    assert!(other.id != b.id && other.imported);
    assert!(job::undo(&mut other, &Settings { pace: Choice::Off, ..Settings::default() }, Some(&mut db)).is_empty());
    assert!(theirs.join("old.mkv").exists() && ours.join("b.mkv").exists());
    // The line is gone with it, and with it the file that held nothing else.
    assert!(!theirs.join(record::FILE).exists() && ours.join(record::FILE).exists());
}

/// Same size, same time, same beginning and end: a stranger's record calls one the copy of the other.
#[test]
fn another_file_that_looks_the_same() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let p = |n: &str| t.path().join(n);
    let mut data = vec![7u8; 5 << 20];
    fs::write(p("old.mkv"), &data).unwrap();
    data[2_600_000] = 8;
    let undo = |action: &str| {
        let line = serde_json::json!({"batch": "s", "action": action, "oldPath": "old.mkv", "newName": "new.mkv"});
        let text = serde_json::json!({"format": "wittymediarenamer", "version": 1, "renames": [line]});
        fs::write(p(record::FILE), text.to_string()).unwrap();
        back(&mut record::batches_in(t.path()).unwrap()[0])
    };
    for action in ["copy", "hard-link"] {
        fs::write(p("new.mkv"), &data).unwrap();
        let time = fs::metadata(p("old.mkv")).unwrap().modified().unwrap();
        fs::File::options().write(true).open(p("new.mkv")).unwrap().set_modified(time).unwrap();
        let bad = undo(action);
        assert!(bad.len() == 1 && bad[0].1.contains("changed since"), "{action}: {bad:?}");
        assert!(fs::read(p("new.mkv")).unwrap() == data);
        // A true one goes.
        fs::remove_file(p("new.mkv")).unwrap();
        if action == "copy" {
            fs::copy(p("old.mkv"), p("new.mkv")).unwrap();
        } else {
            fs::hard_link(p("old.mkv"), p("new.mkv")).unwrap();
        }
        assert!(undo(action).is_empty() && !p("new.mkv").exists() && p("old.mkv").exists());
    }
}

/// Look-alike and kept signs, from the lookup's title to the disk and back.
#[test]
fn signs_as_a_person_wants_them() {
    use wmr_core::chars::{Chars, Way};
    setup();
    let t = tempfile::tempdir().unwrap();
    let out = t.path().join("out");
    let title = "Who: *Me*? <Or> \"You\" | Us";
    let mut items = Vec::new();
    let st = Settings {
        output: out.to_string_lossy().into_owned(),
        artwork: false,
        pace: Choice::Off,
        chars: Chars::new(Way::LookAlike),
        ..Settings::default()
    };
    for (i, own) in [None, Some(Chars::new(Way::Keep)), Some(Chars::new(Way::Plain))].into_iter().enumerate() {
        let from = t.path().join(format!("in/{i}.2031.mkv"));
        put(&from, &i.to_string());
        put(&from.with_extension("en.srt"), "words");
        put(&from.with_extension("trickplay").join("320 - 10x10/0.jpg"), "sheet");
        let mut it = job::Item::new(from, None);
        (it.info.kind, it.info.title, it.info.year) = (wmr_core::model::Kind::Movie, title.into(), Some(2031));
        it.chars = own;
        assert_eq!(job::odd(&it, &st).len(), 7);
        let to = job::new_path(&it, &st).unwrap();
        items.push((it, to));
    }
    let before = picture(t.path());
    let what = job::Order2 { action: Action::Move, metadata: wmr_core::metadata::Mode::None };
    let mut db = Db::at(&settings::data_dir().join("signs.sqlite")).unwrap();
    let mut o = job::run(&items, &st, what, &HashMap::new(), Some(&mut db), |_, _, _| true).unwrap();
    assert!(o.failed.is_empty() && o.batch.steps.len() == 9, "{:?}", o.failed);
    let names: Vec<String> =
        items.iter().map(|(_, to)| to.file_stem().unwrap().to_string_lossy().into_owned()).collect();
    assert!(names[0].starts_with("Who： ＊Me＊？ ＜Or＞ ＂You＂ ｜ Us"), "{names:?}");
    assert!(names[1].starts_with(title), "{names:?}");
    assert!(!wmr_core::chars::has_odd(&names[2]), "{names:?}");
    for (_, to) in &items {
        assert!(to.exists() && to.with_extension("en.srt").exists() && to.with_extension("trickplay").is_dir());
    }
    // The folder's own file knows them as well.
    let known: usize = items
        .iter()
        .map(|(_, to)| to.parent().unwrap())
        .collect::<std::collections::HashSet<_>>()
        .into_iter()
        .map(|d| record::batches_in(d).unwrap().iter().map(|b| b.steps.len()).sum::<usize>())
        .sum();
    assert_eq!(known, 9);
    assert!(job::undo(&mut o.batch, &st, Some(&mut db)).is_empty());
    same(&before, &picture(t.path()), "after the undo");
}

/// Written twice, as after a crash between two steps, a batch is there once.
#[test]
fn a_record_written_twice() {
    setup();
    let t = tempfile::tempdir().unwrap();
    put(&t.path().join("a"), "a");
    let (b, _) = go(&[step(t.path().join("a"), t.path().join("b"))], Action::Move);
    record::write_files(&b);
    record::write_files(&b);
    assert_eq!(record::read(t.path()).unwrap().renames.len(), 1);
}

/// Stop, at every moment there is.
#[test]
fn stopped_at_any_moment() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let p = |s: String| t.path().join(s);
    let mut steps = Vec::new();
    for i in 0..6 {
        for k in 0..4 {
            put(&p(format!("ring/{i}{k}")), &format!("ring {i}{k}"));
            steps.push(step(p(format!("ring/{i}{k}")), p(format!("ring/{i}{}", (k + 1) % 4))));
            put(&p(format!("chain/{i}{k}")), &format!("chain {i}{k}"));
            steps.push(step(p(format!("chain/{i}{k}")), p(format!("chain/{i}{}", k + 1))));
        }
        put(&p(format!("plain/{i}")), &format!("plain {i}"));
        steps.push(step(p(format!("plain/{i}")), p(format!("new/{i}/{i}"))));
        put(&p(format!("caps/x{i}")), &format!("caps {i}"));
        steps.push(step(p(format!("caps/x{i}")), p(format!("caps/X{i}"))));
    }
    let before = picture(t.path());
    let mut d = Dice(5);
    for round in 0..4 {
        for i in (1..steps.len()).rev() {
            steps.swap(i, d.below(i + 1));
        }
        for at in 0..=steps.len() {
            let (mut b, bad) = rename::apply(&steps, Action::Move, &Pacer::none(), |i, _| i < at).unwrap();
            rename::settle(&b);
            let what = format!("round {round}, stopped at {at}");
            assert!(bad.is_empty(), "{what}: {bad:?}");
            assert!(b.steps.len() >= at, "{what}");
            let mut want = media(&before);
            let moved: HashMap<String, String> = b
                .steps
                .iter()
                .map(|s| {
                    let n = |p: &Path| p.strip_prefix(t.path()).unwrap().to_string_lossy().into_owned();
                    (n(&s.to), want.remove(&n(&s.from)).unwrap())
                })
                .collect();
            want.extend(moved);
            same(&want, &media(&picture(t.path())), &what);
            assert!(back(&mut b).is_empty());
            same(&before, &picture(t.path()), &format!("{what}, after the undo"));
        }
    }
}

/// A link under the name of a file that is only half written yet must not lead the writing elsewhere.
#[test]
fn a_link_in_place_of_a_half_file() {
    setup();
    let t = tempfile::tempdir().unwrap();
    put(&t.path().join("precious"), "mine");
    // The number each write takes isn't known here, so many are laid out.
    for n in 0..3_000 {
        symlink(t.path().join("precious"), t.path().join(format!(".wmr-half-{}-{n}.tmp", std::process::id()))).unwrap();
    }
    let to = t.path().join("details.json");
    // It may give up, but never follows one.
    let done = settings::write_whole(&to, b"new", false);
    assert_eq!(fs::read_to_string(t.path().join("precious")).unwrap(), "mine");
    assert!(done.is_err() || fs::read(&to).unwrap() == b"new");
    for e in fs::read_dir(t.path()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with('.')) {
        fs::remove_file(e.path()).unwrap();
    }
    settings::write_whole(&to, b"newer", false).unwrap();
    assert_eq!(fs::read(&to).unwrap(), b"newer");
}
