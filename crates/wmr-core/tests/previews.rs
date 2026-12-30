//! A video's folder of seek previews goes along with it: whole, never into another, and back again.
#![cfg(unix)]
mod common;

use std::collections::HashMap;
use std::fmt::Debug;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Once};

use libunftp::ServerBuilder;
use tokio::io::AsyncRead;
use unftp_core::auth::{AuthenticationError, Authenticator, Credentials, DefaultUser, Principal};
use unftp_core::storage::{Error, ErrorKind, Fileinfo, StorageBackend};
use unftp_sbe_fs::{Filesystem, Meta};

use common::{picture, put, same, step};
use wmr_core::job::{self, Item, Order2, Outcome};
use wmr_core::metadata::Mode;
use wmr_core::pace::{Choice, Pacer};
use wmr_core::record::{self, Db};
use wmr_core::rename::{self, Action, Batch, Folders, Step};
use wmr_core::settings::{self, Settings};

fn setup() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        settings::use_data_dir(&std::env::temp_dir().join(format!("wmr-previews-{}", std::process::id())));
    });
}

fn plain() -> Settings {
    Settings { pace: Choice::Off, artwork: false, ..Settings::default() }
}

/// A folder as Jellyfin makes it.
fn sheets(video: &Path, end: &str, mark: &str) -> PathBuf {
    let d = video.with_extension(end);
    for n in 0..4 {
        put(&d.join(format!("320 - 10x10/{n}.jpg")), &format!("{mark} sheet {n} ").repeat(900 * n));
    }
    put(&d.join(".jellyfin-trickplay"), "");
    d
}

fn run(from: &Path, to: &Path, action: Action, db: Option<&mut Db>) -> Outcome {
    let items = [(Item::new(from.to_path_buf(), None), to.to_path_buf())];
    let what = Order2 { action, metadata: Mode::None };
    let st = Settings { record_files: db.is_some(), ..plain() };
    job::run(&items, &st, what, &HashMap::new(), db, |_, _, _| true).unwrap()
}

fn go(steps: &[Step], action: Action) -> (Batch, Vec<(Step, String)>) {
    let (b, bad) = rename::apply(steps, action, &Pacer::none(), |_, _| true).unwrap();
    rename::settle(&b);
    (b, bad)
}

fn clean(at: &Path) {
    let p = picture(at);
    assert!(!p.keys().any(|k| k.contains("wmr-") || k.contains("(recovered)")), "{:?}", p.keys());
}

#[test]
fn it_goes_along_and_comes_back() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let p = |s: &str| t.path().join(s);
    let film = p("in/lantern hill.mkv");
    put(&film, "film");
    put(&p("in/lantern hill.en.srt"), "words");
    sheets(&film, "trickplay", "j");
    sheets(&film, "wittyseek", "w");
    // None of these is the film's.
    sheets(&p("in/lantern hill 2.mkv"), "trickplay", "other");
    sheets(&p("in/lantern hill.en.mkv"), "trickplay", "other");
    let before = picture(t.path());
    let mut db = Db::at(&p("../").join(format!("previews-{}.sqlite", std::process::id()))).unwrap();
    let out = run(&film, &p("out/Lantern Hill (2031).mkv"), Action::Move, Some(&mut db));
    assert!(out.failed.is_empty() && out.notes.is_empty(), "{:?} {:?}", out.failed, out.notes);
    let after = picture(t.path());
    for (end, mark) in [("trickplay", "j"), ("wittyseek", "w")] {
        let d = format!("out/Lantern Hill (2031).{end}");
        assert_eq!(
            after[&format!("{d}/320 - 10x10/1.jpg")],
            before[&format!("in/lantern hill.{end}/320 - 10x10/1.jpg")]
        );
        assert!(
            after.contains_key(&format!("{d}/.jellyfin-trickplay")) && !p(&format!("in/lantern hill.{end}")).exists()
        );
        assert!(after[&format!("{d}/320 - 10x10/3.jpg")].len() > 5, "{mark}");
    }
    assert!(p("in/lantern hill 2.trickplay").is_dir() && p("in/lantern hill.en.trickplay").is_dir());
    // In the history and in the folder's file, and back by either.
    assert_eq!(db.batch(&out.batch.id).unwrap().unwrap().steps.len(), 4);
    let mut read = record::batches_in(&p("out")).unwrap();
    assert_eq!((read.len(), read[0].steps.len()), (1, 4));
    assert!(job::undo(&mut read[0], &plain(), None).is_empty());
    same(&before, &picture(t.path()), "after the undo by the folder's file");
    let out = run(&film, &p("out/Lantern Hill (2031).mkv"), Action::Move, Some(&mut db));
    let mut b = db.batch(&out.batch.id).unwrap().unwrap();
    assert!(job::undo(&mut b, &plain(), Some(&mut db)).is_empty() && b.undone);
    same(&before, &picture(t.path()), "after the undo by the history");
}

#[test]
fn only_a_real_folder_of_a_video() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let p = |s: &str| t.path().join(s);
    for f in ["a.mkv", "b.mkv", "c.mkv", "d.mp3", "e.mkv"] {
        put(&p(f), f);
    }
    put(&p("a.trickplay"), "a file");
    sheets(&p("kept/x.mkv"), "trickplay", "x");
    symlink(p("kept/x.trickplay"), p("b.trickplay")).unwrap();
    fs::rename(sheets(&p("c.mkv"), "trickplay", "c"), p("c.trickplay.old")).unwrap();
    sheets(&p("d.mp3"), "trickplay", "d");
    sheets(&p("e.mkv"), "trickplay", "e");
    let mut f = Folders::default();
    for n in ["a.mkv", "b.mkv", "c.mkv", "d.mp3"] {
        assert_eq!(f.companions(&p(n)), Vec::new(), "{n}");
    }
    assert_eq!(f.companions(&p("e.mkv")), [(p("e.trickplay"), ".trickplay".to_owned())]);
    // What is in them isn't for renaming.
    put(&p("e.trickplay/clip.mp4"), "a clip");
    let mut found = Vec::new();
    job::scan(&[t.path().to_path_buf()], &false.into(), |p| found.push(p));
    assert_eq!(found.len(), 5, "{found:?}");
}

/// A stranger's record can give a folder its old name where it is, and nothing more.
#[test]
fn a_strangers_record_keeps_it_in_its_folder() {
    setup();
    for (old, new, moves) in [
        ("../../up/evil.trickplay", "b.trickplay", true),
        ("/tmp/wmr-evil.trickplay", "b.trickplay", true),
        ("../a.app", "b.trickplay", false),
        ("../.hidden.trickplay", "b.trickplay", false),
        ("../out", ".", false),
        ("../out", "..", false),
        ("a.trickplay", "../other.trickplay", false),
    ] {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("x/y/home");
        sheets(&home.join("b.mkv"), "trickplay", "b");
        sheets(&t.path().join("x/y/other.mkv"), "trickplay", "other");
        let line = serde_json::json!({"batch": "s", "when": "", "action": "move", "oldPath": old, "newName": new});
        let text = serde_json::json!({"format": "wittymediarenamer", "version": 1, "renames": [line]});
        fs::write(home.join(record::FILE), text.to_string()).unwrap();
        let before = picture(t.path());
        for b in &mut record::batches_in(&home).unwrap() {
            rename::undo(b, &Pacer::none());
        }
        let after = picture(t.path());
        if moves {
            let to = home.join(Path::new(old).file_name().unwrap());
            assert!(to.is_dir() && !home.join("b.trickplay").exists(), "{old}");
            assert_eq!(before.len(), after.len());
            assert!(
                after.keys().all(|k| k == "x/" || k.starts_with("x/y/"))
                    && !Path::new("/tmp/wmr-evil.trickplay").exists()
            );
        } else {
            same(&before, &after, old);
        }
    }
}

#[test]
fn never_into_what_is_there() {
    setup();
    for action in [Action::Move, Action::Copy] {
        for there in ["empty folder", "folder", "file", "link"] {
            let t = tempfile::tempdir().unwrap();
            let p = |s: &str| t.path().join(s);
            put(&p("a.mkv"), "a");
            sheets(&p("a.mkv"), "trickplay", "a");
            match there {
                "file" => put(&p("b.trickplay"), "mine"),
                "folder" => put(&p("b.trickplay/320 - 10x10/9.jpg"), "mine"),
                "link" => symlink(p("nowhere"), p("b.trickplay")).unwrap(),
                _ => fs::create_dir(p("b.trickplay")).unwrap(),
            }
            let mut out = run(&p("a.mkv"), &p("b.mkv"), action, None);
            assert_eq!((out.batch.steps.len(), out.failed.len()), (1, 1), "{there}");
            assert!(out.failed[0].1.contains("already there"), "{:?}", out.failed);
            assert!(p("b.mkv").exists() && p("a.trickplay/320 - 10x10/3.jpg").exists());
            assert!(!p("b.trickplay/320 - 10x10/3.jpg").exists());
            assert!(fs::symlink_metadata(p("b.trickplay")).is_ok());
            clean(t.path());
            assert!(rename::undo(&mut out.batch, &Pacer::none()).is_empty());
        }
    }
    // One that comes while the work goes on is seen as well, even an empty one.
    let t = tempfile::tempdir().unwrap();
    let p = |s: &str| t.path().join(s);
    put(&p("a.mkv"), "a");
    sheets(&p("a.mkv"), "trickplay", "a");
    let steps = [step(p("a.mkv"), p("b.mkv")), step(p("a.trickplay"), p("b.trickplay"))];
    let (b, bad) = rename::apply(&steps, Action::Move, &Pacer::none(), |i, _| {
        if i == 1 {
            let _ = fs::create_dir(p("b.trickplay"));
        }
        true
    })
    .unwrap();
    rename::settle(&b);
    assert_eq!((b.steps.len(), bad.len()), (1, 1));
    assert!(p("a.trickplay/320 - 10x10/3.jpg").exists() && picture(&p("b.trickplay")).is_empty());
}

#[test]
fn names_that_swap_and_capitals() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let p = |s: &str| t.path().join(s);
    for n in ["a", "b", "c", "caf\u{e9}"] {
        put(&p(&format!("{n}.mkv")), n);
        sheets(&p(&format!("{n}.mkv")), "trickplay", n);
    }
    let before = picture(t.path());
    let mut f = Folders::default();
    let mut steps = Vec::new();
    for (a, b) in [("a", "b"), ("b", "a"), ("c", "C"), ("caf\u{e9}", "cafe\u{301}")] {
        let (a, b) = (p(&format!("{a}.mkv")), p(&format!("{b}.mkv")));
        steps.extend(f.steps_for(&a, &b, &Item::new(a.clone(), None).info));
    }
    assert_eq!(steps.len(), 8);
    for at in 0..=steps.len() {
        let (mut b, bad) = rename::apply(&steps, Action::Move, &Pacer::none(), |i, _| i < at).unwrap();
        rename::settle(&b);
        assert!(bad.is_empty() && b.steps.len() >= at, "stopped at {at}: {bad:?}");
        clean(t.path());
        if at == steps.len() {
            let now = picture(t.path());
            assert_eq!(now["a.trickplay/320 - 10x10/1.jpg"], before["b.trickplay/320 - 10x10/1.jpg"]);
            assert!(now.contains_key("C.trickplay/") && !now.contains_key("c.trickplay/"));
        }
        let bad = rename::undo(&mut b, &Pacer::none());
        assert!(bad.is_empty(), "{bad:?}");
        same(&before, &picture(t.path()), &format!("stopped at {at}, after the undo"));
    }
}

#[test]
fn a_copy_is_whole_and_goes_again() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let p = |s: &str| t.path().join(s);
    put(&p("a.mkv"), "a");
    let first = sheets(&p("a.mkv"), "trickplay", "a");
    let before = picture(t.path());
    let copy = || run(&p("a.mkv"), &p("out/b.mkv"), Action::Copy, None).batch;
    let mut b = copy();
    assert_eq!(b.steps.len(), 2);
    same(&picture(&first), &picture(&p("out/b.trickplay")), "the copy");
    assert!(rename::undo(&mut b, &Pacer::none()).is_empty());
    same(&before, &picture(t.path()), "after the undo");
    // An undo that was cut short had taken some away.
    let mut b = copy();
    fs::remove_file(p("out/b.trickplay/320 - 10x10/2.jpg")).unwrap();
    assert!(rename::undo(&mut b, &Pacer::none()).is_empty());
    same(&before, &picture(t.path()), "after the rest of the undo");
    // Changed, or with something new in it, it stays.
    for new in [false, true] {
        let mut b = copy();
        put(&p("out/b.trickplay/320 - 10x10").join(if new { "9.jpg" } else { "2.jpg" }), "mine");
        let bad = rename::undo(&mut b, &Pacer::none());
        assert!(bad.len() == 1 && bad[0].1.contains("changed since"), "{bad:?}");
        assert!(p("out/b.trickplay/320 - 10x10/1.jpg").exists());
        fs::remove_dir_all(p("out")).unwrap();
    }
    // With the first gone, the copy is all there is.
    let mut b = copy();
    fs::remove_dir_all(&first).unwrap();
    assert_eq!(rename::undo(&mut b, &Pacer::none()).len(), 1);
    assert!(p("out/b.trickplay/320 - 10x10/1.jpg").exists());
}

/// What can't be copied whole isn't copied at all.
#[test]
fn a_copy_that_fails_leaves_nothing() {
    setup();
    for what in ["link", "locked"] {
        let t = tempfile::tempdir().unwrap();
        let p = |s: &str| t.path().join(s);
        put(&p("a.mkv"), "a");
        let d = sheets(&p("a.mkv"), "trickplay", "a");
        let odd = d.join("320 - 10x10/8.jpg");
        if what == "link" {
            symlink(p("a.mkv"), &odd).unwrap();
        } else {
            put(&odd, "x");
            fs::set_permissions(&odd, fs::Permissions::from_mode(0o000)).unwrap();
        }
        let out = run(&p("a.mkv"), &p("out/b.mkv"), Action::Copy, None);
        assert_eq!((out.batch.steps.len(), out.failed.len()), (1, 1), "{what}");
        assert_eq!(picture(&p("out")).len(), 1, "{what}: {:?}", picture(&p("out")));
        // A plain rename takes it as it is.
        let out = run(&p("a.mkv"), &p("c.mkv"), Action::Move, None);
        assert!(out.failed.is_empty() && fs::symlink_metadata(p("c.trickplay/320 - 10x10/8.jpg")).is_ok());
    }
}

#[test]
fn links_leave_it_out_and_say_so() {
    setup();
    for action in [Action::HardLink, Action::SymLink] {
        let t = tempfile::tempdir().unwrap();
        let p = |s: &str| t.path().join(s);
        put(&p("a.mkv"), "a");
        put(&p("a.srt"), "words");
        sheets(&p("a.mkv"), "trickplay", "a");
        let before = picture(t.path());
        let mut out = run(&p("a.mkv"), &p("out/b.mkv"), action, None);
        assert_eq!((out.batch.steps.len(), out.failed.len(), out.notes.len()), (2, 0, 1), "{:?}", out.failed);
        assert!(out.notes[0].contains("seek previews"));
        // Asked for by itself, it is refused.
        let (_, bad) = go(&[step(p("a.trickplay"), p("out/b.trickplay"))], action);
        assert!(bad.len() == 1 && bad[0].1.contains("isn't linked") && !p("out/b.trickplay").exists());
        assert!(rename::undo(&mut out.batch, &Pacer::none()).is_empty());
        same(&before, &picture(t.path()), "after the undo");
    }
}

#[cfg(target_os = "macos")]
fn other_disk(kind: &str) {
    setup();
    let t = tempfile::tempdir().unwrap();
    let Some(disk) = common::Disk::new(t.path(), &t.path().join("disk"), kind, "20m") else { return };
    let (home, away) = (t.path().join("home"), disk.at.join("lib"));
    fs::create_dir_all(&away).unwrap();
    let film = home.join("a.mkv");
    put(&film, "a");
    let first = sheets(&film, "trickplay", "a");
    // An extended attribute, which a disk of another kind keeps in a file of its own.
    let set = |p: &Path| {
        let _ = std::process::Command::new("/usr/bin/xattr").args(["-w", "wmr.test", "x"]).arg(p).status();
    };
    set(&first.join("320 - 10x10/1.jpg"));
    set(&first);
    let before = picture(&home);
    let to = away.join("b.mkv");
    let go = |from: &Path, to: &Path| run(from, to, Action::Move, None);
    let mut out = go(&film, &to);
    assert!(out.failed.is_empty() && !first.exists(), "{:?}", out.failed);
    let there = picture(&away);
    assert_eq!(there.len(), before.len());
    assert_eq!(there["b.trickplay/320 - 10x10/3.jpg"], before["a.trickplay/320 - 10x10/3.jpg"]);
    // Within that disk as well.
    let mut again = go(&to, &away.join("sub/c.mkv"));
    assert!(again.failed.is_empty(), "{:?}", again.failed);
    assert!(rename::undo(&mut again.batch, &Pacer::none()).is_empty());
    same(&there, &picture(&away), "after the undo on the disk");
    assert!(rename::undo(&mut out.batch, &Pacer::none()).is_empty());
    same(&before, &picture(&home), "after the undo");
    assert!(!away.exists() || picture(&away).is_empty());
    fs::create_dir_all(&away).unwrap();

    // Not whole there: it stays here, all of it, and nothing is left on the way.
    let bad = |what: &str| {
        let was = picture(&first);
        let mut out = go(&film, &to);
        assert_eq!((out.batch.steps.len(), out.failed.len()), (1, 1), "{what}: {:?}", out.failed);
        same(&was, &picture(&first), what);
        assert_eq!(picture(&away).len(), 1, "{what}: {:?}", picture(&away));
        clean(&home);
        assert!(rename::undo(&mut out.batch, &Pacer::none()).is_empty());
        fs::create_dir_all(&away).unwrap();
    };
    let odd = first.join("320 - 10x10/8.jpg");
    let elsewhere = t.path().join("elsewhere");
    put(&elsewhere, "mine");
    symlink(&elsewhere, &odd).unwrap();
    bad("a link in it");
    fs::remove_file(&odd).unwrap();
    // It can be read, and not taken away.
    let flag =
        |f: &str| assert!(std::process::Command::new("/usr/bin/chflags").arg(f).arg(&odd).status().unwrap().success());
    put(&odd, "locked");
    flag("uchg");
    bad("a locked file in it");
    flag("nouchg");
    fs::write(&odd, vec![7; 30 << 20]).unwrap();
    bad("a full disk");
    fs::remove_file(&odd).unwrap();
    same(&before, &picture(&home), "at the end");
}

#[cfg(target_os = "macos")]
#[test]
fn to_another_disk() {
    other_disk("APFS");
}

#[cfg(target_os = "macos")]
#[test]
fn to_a_disk_of_another_kind() {
    other_disk("ExFAT");
}

/// Things that only have a name as systems give it are someone's own, and go along like the rest.
#[cfg(target_os = "macos")]
#[test]
fn nothing_is_taken_for_litter() {
    setup();
    let t = tempfile::tempdir().unwrap();
    for kind in ["APFS", "ExFAT"] {
        let Some(disk) = common::Disk::new(t.path(), &t.path().join(kind), kind, "20m") else { return };
        let (film, to) = (t.path().join("home/a.mkv"), disk.at.join("lib/b.mkv"));
        put(&film, "a");
        let first = sheets(&film, "trickplay", "a");
        let own = ["._mine/kept.txt", "Thumbs.db/kept.txt", ".DS_Store/kept.txt", "._note.txt", "._0.jpg", "0.jpg"];
        own.iter().for_each(|n| put(&first.join(n), n));
        let mut out = run(&film, &to, Action::Move, None);
        let now = if out.failed.is_empty() { to.with_extension("trickplay") } else { first.clone() };
        assert!(out.failed.is_empty() || kind == "ExFAT", "{:?}", out.failed);
        for n in own {
            assert_eq!(fs::read_to_string(now.join(n)).unwrap(), n, "{kind}");
        }
        assert!(rename::undo(&mut out.batch, &Pacer::none()).is_empty());
        for n in own {
            assert_eq!(fs::read_to_string(first.join(n)).unwrap(), n, "{kind}, after the undo");
        }
        fs::remove_dir_all(first).unwrap();
    }
    // Added to a copy, or alone in a folder that a file left.
    for n in ["._mine/kept.txt", "Thumbs.db/kept.txt", "._note.txt"] {
        let film = t.path().join("one/a.mkv");
        put(&film, "a");
        sheets(&film, "trickplay", "a");
        let to = t.path().join("two/b.mkv");
        let mut out = run(&film, &to, Action::Copy, None);
        let added = to.with_extension("trickplay").join(n);
        put(&added, n);
        assert_eq!(rename::undo(&mut out.batch, &Pacer::none()).len(), 1);
        assert_eq!(fs::read_to_string(added).unwrap(), n);
        put(&t.path().join("one").join(n), n);
        let out = run(&film, &t.path().join("three/c.mkv"), Action::Move, None);
        assert!(out.failed.is_empty());
        assert_eq!(fs::read_to_string(t.path().join("one").join(n)).unwrap(), n);
        ["one", "two", "three"].iter().for_each(|d| fs::remove_dir_all(t.path().join(d)).unwrap());
    }
}

/// A media server made the folder anew before the program could tidy up: both are there to be seen, and it is said.
#[test]
fn its_old_name_is_taken_after_a_crash() {
    setup();
    let _one = ONE.lock();
    let journal = settings::data_dir().join("journal");
    fs::create_dir_all(&journal).unwrap();
    let t = tempfile::tempdir().unwrap();
    let (from, to) = (sheets(&t.path().join("in/a.mkv"), "trickplay", "a"), t.path().join("out/b.trickplay"));
    let was = picture(&from);
    put(&to.join("320 - 10x10/1.jpg"), "part");
    let id = "taken";
    let old = from.with_file_name(format!(".wmr-{id}-{:08x}.old.tmp", crc32fast::hash(b"a.trickplay")));
    fs::rename(&from, &old).unwrap();
    put(&from.join("new.jpg"), "made anew");
    let b = Batch { id: id.into(), steps: vec![step(&from, &to)], ..Batch::default() };
    let line = serde_json::json!({"batch": b, "aside": []});
    let file = journal.join(format!("{id}.json"));
    fs::write(&file, line.to_string()).unwrap();
    // First where nothing can be written: it waits for the next start.
    fs::set_permissions(t.path().join("in"), fs::Permissions::from_mode(0o500)).unwrap();
    rename::recover();
    fs::set_permissions(t.path().join("in"), fs::Permissions::from_mode(0o700)).unwrap();
    assert!(old.exists() && file.exists());
    rename::recover();
    assert!(!old.exists() && !file.exists());
    same(&was, &picture(&t.path().join("in/(recovered) a.trickplay")), "the first one");
    assert_eq!(fs::read_to_string(from.join("new.jpg")).unwrap(), "made anew");
    assert!(to.join("320 - 10x10/1.jpg").exists());
    let log = fs::read_to_string(wmr_core::log::dir().join("WittyMediaRenamer.log")).unwrap();
    assert!(log.contains("(recovered) a.trickplay"), "{log}");
}

/// For tests that recover: each would take what the other laid out.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The moments in which a crash is unlikely to be caught by chance, set up by hand.
#[test]
fn found_half_way_after_a_crash() {
    setup();
    let _one = ONE.lock();
    let name = |p: &Path, id: &str, end: &str| {
        let n = p.file_name().unwrap().to_string_lossy().into_owned();
        p.with_file_name(format!(".wmr-{id}-{:08x}.{end}", crc32fast::hash(n.as_bytes())))
    };
    let journal = settings::data_dir().join("journal");
    fs::create_dir_all(&journal).unwrap();
    for (i, case) in ["claimed", "half a copy", "half gone", "changed meanwhile", "copy lost"].iter().enumerate() {
        let t = tempfile::tempdir().unwrap();
        let p = |s: &str| t.path().join(s);
        put(&p("in/a.mkv"), "a");
        let from = sheets(&p("in/a.mkv"), "trickplay", "a");
        let before = picture(t.path());
        let to = p("out/b.trickplay");
        fs::create_dir_all(p("out")).unwrap();
        let id = format!("test{i}");
        let (half, old) = (name(&to, &id, "tmp"), name(&from, &id, "old.tmp"));
        let copy = |to: &Path, n: usize| {
            fs::create_dir_all(to).unwrap();
            (0..n).for_each(|k| {
                let f = format!("320 - 10x10/{k}.jpg");
                put(&to.join(&f), &fs::read_to_string(from.join(&f)).unwrap());
            });
        };
        match *case {
            "claimed" => fs::create_dir(&to).unwrap(),
            "half a copy" => {
                copy(&half, 2);
                fs::create_dir(&to).unwrap();
            }
            "half gone" => {
                copy(&to, 4);
                put(&to.join(".jellyfin-trickplay"), "");
                fs::rename(&from, &old).unwrap();
                fs::remove_file(old.join("320 - 10x10/2.jpg")).unwrap();
            }
            "changed meanwhile" => {
                copy(&to, 3);
                put(&to.join(".jellyfin-trickplay"), "");
                fs::rename(&from, &old).unwrap();
            }
            _ => fs::rename(&from, &old).unwrap(),
        }
        let b = Batch { id: id.clone(), steps: vec![step(&from, &to)], ..Batch::default() };
        fs::write(
            journal.join(format!("{id}.json")),
            serde_json::to_vec(&serde_json::json!({"batch": b, "aside": []})).unwrap(),
        )
        .unwrap();
        let mut got: Vec<Batch> = rename::recover().into_iter().filter(|b| b.id == id).collect();
        clean(t.path());
        if *case == "half gone" {
            assert_eq!(got.len(), 1);
            assert!(!from.exists());
            rename::settle(&got[0]);
            assert!(rename::undo(&mut got[0], &Pacer::none()).is_empty());
        } else {
            assert!(got.is_empty() && !to.exists(), "{case}: {got:?}");
        }
        let _ = fs::remove_dir(p("out"));
        same(&before, &picture(t.path()), case);
    }
}

#[derive(Debug)]
struct Door;

#[async_trait::async_trait]
impl Authenticator for Door {
    async fn authenticate(&self, user: &str, _: &Credentials) -> Result<Principal, AuthenticationError> {
        Ok(Principal { username: user.into() })
    }
}

/// Files of a server. If it is shy, it says that nothing is there where a name begins with ".wmr-", and still renames it.
/// With its place on the disk, it takes a whole folder away when asked for a file.
#[derive(Debug)]
struct Shy(Filesystem, bool, Option<PathBuf>);

impl Shy {
    fn ask(&self, p: &Path) -> Result<(), Error> {
        let hidden = p.components().any(|c| c.as_os_str().to_string_lossy().starts_with(".wmr-"));
        if self.1 && hidden { Err(ErrorKind::PermanentFileNotAvailable.into()) } else { Ok(()) }
    }
}

#[async_trait::async_trait]
impl StorageBackend<DefaultUser> for Shy {
    type Metadata = Meta;

    fn supported_features(&self) -> u32 {
        StorageBackend::<DefaultUser>::supported_features(&self.0)
    }

    async fn metadata<P: AsRef<Path> + Send + Debug>(&self, u: &DefaultUser, p: P) -> Result<Meta, Error> {
        self.ask(p.as_ref())?;
        self.0.metadata(u, p).await
    }

    async fn symlink_metadata<P: AsRef<Path> + Send + Debug>(&self, u: &DefaultUser, p: P) -> Result<Meta, Error> {
        self.ask(p.as_ref())?;
        self.0.symlink_metadata(u, p).await
    }

    async fn list<P: AsRef<Path> + Send + Debug>(
        &self,
        u: &DefaultUser,
        p: P,
    ) -> Result<Vec<Fileinfo<PathBuf, Meta>>, Error> {
        self.ask(p.as_ref())?;
        let mut all = self.0.list(u, p).await?;
        all.retain(|f| self.ask(Path::new(f.path.file_name().unwrap_or_default())).is_ok());
        Ok(all)
    }

    async fn get<P: AsRef<Path> + Send + Debug>(
        &self,
        u: &DefaultUser,
        p: P,
        at: u64,
    ) -> Result<Box<dyn AsyncRead + Send + Sync + Unpin>, Error> {
        self.ask(p.as_ref())?;
        self.0.get(u, p, at).await
    }

    async fn put<P: AsRef<Path> + Send + Debug, I: AsyncRead + Send + Sync + Unpin + 'static>(
        &self,
        u: &DefaultUser,
        i: I,
        p: P,
        at: u64,
    ) -> Result<u64, Error> {
        self.0.put(u, i, p, at).await
    }

    async fn del<P: AsRef<Path> + Send + Debug>(&self, u: &DefaultUser, p: P) -> Result<(), Error> {
        self.ask(p.as_ref())?;
        let at = self.2.as_ref().map(|d| d.join(p.as_ref().strip_prefix("/").unwrap_or(p.as_ref())));
        if let Some(d) = at.filter(|d| d.is_dir() && !d.is_symlink()) {
            return fs::remove_dir_all(d).map_err(Error::from);
        }
        self.0.del(u, p).await
    }

    async fn mkd<P: AsRef<Path> + Send + Debug>(&self, u: &DefaultUser, p: P) -> Result<(), Error> {
        self.0.mkd(u, p).await
    }

    async fn rename<P: AsRef<Path> + Send + Debug>(&self, u: &DefaultUser, from: P, to: P) -> Result<(), Error> {
        self.0.rename(u, from, to).await
    }

    async fn rmd<P: AsRef<Path> + Send + Debug>(&self, u: &DefaultUser, p: P) -> Result<(), Error> {
        self.ask(p.as_ref())?;
        self.0.rmd(u, p).await
    }

    async fn cwd<P: AsRef<Path> + Send + Debug>(&self, u: &DefaultUser, p: P) -> Result<(), Error> {
        self.ask(p.as_ref())?;
        self.0.cwd(u, p).await
    }
}

/// An FTP server on this computer, for as long as the second is kept.
fn server(root: &Path) -> (wmr_core::netfs::Site, tokio::runtime::Runtime) {
    serve(root, false, false)
}

fn serve(root: &Path, shy: bool, greedy: bool) -> (wmr_core::netfs::Site, tokio::runtime::Runtime) {
    use wmr_core::netfs;
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let port = loop {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let root = root.to_path_buf();
        let run = rt.spawn(async move {
            let b = ServerBuilder::new(Box::new(move || {
                Shy(Filesystem::new(root.clone()).unwrap(), shy, greedy.then(|| root.clone()))
            }))
            .authenticator(Arc::new(Door));
            b.passive_ports(49152..=65535).build().unwrap().listen(format!("127.0.0.1:{port}")).await.is_ok()
        });
        let up = || std::net::TcpStream::connect(("127.0.0.1", port)).is_ok();
        while !run.is_finished() && !up() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // Another program may have been quicker to take the port.
        std::thread::sleep(std::time::Duration::from_millis(50));
        if !run.is_finished() {
            break port;
        }
    };
    let site = netfs::Site {
        scheme: netfs::Scheme::Ftp,
        host: "127.0.0.1".into(),
        port,
        user: "me".into(),
        password: "x".into(),
        ..Default::default()
    };
    // Two tests have one each.
    static ALL: std::sync::Mutex<Vec<netfs::Site>> = std::sync::Mutex::new(Vec::new());
    let mut all = ALL.lock().unwrap();
    all.push(site.clone());
    netfs::set_sites(all.clone());
    (site, rt)
}

/// To an FTP server on this computer, within it, and back.
#[test]
fn to_a_server_and_back() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let (home, shared) = (t.path().join("home"), t.path().join("shared"));
    fs::create_dir_all(&shared).unwrap();
    let film = home.join("a.mkv");
    put(&film, "a");
    let first = sheets(&film, "trickplay", "a");
    let before = picture(&home);

    let (site, _running) = server(&shared);
    let far = |n: &str| site.root().join(n);

    let mut out = run(&film, &far("lib/b.mkv"), Action::Move, None);
    assert!(out.failed.is_empty() && !first.exists(), "{:?}", out.failed);
    let there = picture(&shared.join("lib"));
    assert_eq!(there.len(), before.len());
    assert_eq!(there["b.trickplay/320 - 10x10/3.jpg"], before["a.trickplay/320 - 10x10/3.jpg"]);
    let mut again = run(&far("lib/b.mkv"), &far("lib/c.mkv"), Action::Move, None);
    assert!(again.failed.is_empty() && shared.join("lib/c.trickplay").is_dir(), "{:?}", again.failed);
    assert!(rename::undo(&mut again.batch, &Pacer::none()).is_empty());
    same(&there, &picture(&shared.join("lib")), "after the undo on the server");
    // One that is there on the server stays as it is.
    put(&shared.join("lib/d.trickplay/mine.jpg"), "mine");
    let mut kept = run(&far("lib/b.mkv"), &far("lib/d.mkv"), Action::Move, None);
    assert_eq!((kept.batch.steps.len(), kept.failed.len()), (1, 1));
    assert_eq!(picture(&shared.join("lib/d.trickplay")).len(), 1);
    assert!(rename::undo(&mut kept.batch, &Pacer::none()).is_empty());
    fs::remove_dir_all(shared.join("lib/d.trickplay")).unwrap();
    assert!(rename::undo(&mut out.batch, &Pacer::none()).is_empty());
    same(&before, &picture(&home), "after the undo");
    clean(&shared);
    // A copy from it, and that taken back.
    let mut out = run(&film, &far("lib/b.mkv"), Action::Copy, None);
    assert!(out.failed.is_empty() && first.exists(), "{:?}", out.failed);
    same(&there, &picture(&shared.join("lib")), "the copy");
    let mut near = run(&far("lib/b.mkv"), &home.join("n.mkv"), Action::Copy, None);
    assert!(near.failed.is_empty(), "{:?}", near.failed);
    same(&picture(&first), &picture(&home.join("n.trickplay")), "the copy of the copy");
    assert!(rename::undo(&mut near.batch, &Pacer::none()).is_empty());
    assert!(rename::undo(&mut out.batch, &Pacer::none()).is_empty());
    assert!(!shared.join("lib/b.trickplay").exists());
    same(&before, &picture(&home), "at the end");
}

/// A stranger's record says "copy" of a file that is there once, with a spelling that the server takes for the same.
#[test]
fn an_only_copy_on_a_server() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let (site, _running) = server(t.path());
    let d = t.path().join("d");
    for action in ["copy", "hard-link", "sym-link", "move"] {
        for (old, new) in [
            ("Caf\u{e9}.mkv", "Cafe\u{301}.mkv"),
            ("Stra\u{df}e.mkv", "STRASSE.mkv"),
            ("LANTERN.mkv", "lantern.mkv"),
            ("lantern.mkv", "lantern.mkv"),
        ] {
            put(&d.join(new), "the only one");
            let line = serde_json::json!({"batch": "b", "action": action, "oldPath": old, "newName": new});
            let text = serde_json::json!({"format": "wittymediarenamer", "version": 1, "renames": [line]});
            fs::write(d.join(record::FILE), text.to_string()).unwrap();
            for b in &mut record::batches_in(&site.root().join("d")).unwrap() {
                rename::undo(b, &Pacer::none());
            }
            let left: Vec<String> = fs::read_dir(&d)
                .unwrap()
                .flatten()
                .filter(|e| e.file_name() != record::FILE)
                .map(|e| fs::read_to_string(e.path()).unwrap())
                .collect();
            assert_eq!(left, ["the only one"], "{action} {old} {new}");
            fs::remove_dir_all(&d).unwrap();
        }
    }
    // The folder is what has two spellings, which no list of its files shows. A film, and a folder of previews.
    for (a, b) in [("Caf\u{e9}", "Cafe\u{301}"), ("Stra\u{df}e", "STRASSE")] {
        put(&d.join(b).join("x.mkv"), "the only one");
        sheets(&d.join(b).join("x.mkv"), "trickplay", "x");
        let before = picture(&d);
        let far = |n: &str, f: &str| site.root().join("d").join(n).join(f);
        for f in ["x.mkv", "x.trickplay"] {
            for action in [Action::Copy, Action::HardLink] {
                let steps = vec![step(far(a, f), far(b, f))];
                let mut batch = Batch { id: "../b".into(), action, steps, ..Batch::default() };
                let bad = rename::undo(&mut batch, &Pacer::none());
                assert_eq!(bad.len(), 1);
                same(&before, &picture(&d), &format!("{action:?} of {f}: {bad:?}"));
            }
        }
        fs::remove_dir_all(&d).unwrap();
    }
    // The original is only a link to the copy: the folder itself, or each sheet in it.
    for inside in [false, true] {
        let new = sheets(&d.join("new.mkv"), "trickplay", "x");
        let old = d.join("old.trickplay");
        if inside {
            fs::create_dir_all(old.join("320 - 10x10")).unwrap();
            for n in [
                ".jellyfin-trickplay",
                "320 - 10x10/0.jpg",
                "320 - 10x10/1.jpg",
                "320 - 10x10/2.jpg",
                "320 - 10x10/3.jpg",
            ] {
                symlink(new.join(n), old.join(n)).unwrap();
            }
        } else {
            symlink(&new, &old).unwrap();
        }
        let before = picture(&new);
        let far = |n: &str| site.root().join("d").join(n);
        let steps = vec![step(far("old.trickplay"), far("new.trickplay"))];
        let mut batch = Batch { id: "b".into(), action: Action::Copy, steps, ..Batch::default() };
        assert_eq!(rename::undo(&mut batch, &Pacer::none()).len(), 1);
        same(&before, &picture(&new), "a folder that was linked to");
        clean(&d);
        fs::remove_dir_all(&d).unwrap();
    }
    // A real copy beside its original goes again, also when only the folder's record knows it.
    put(&d.join("a.mkv"), "a film");
    let far = |n: &str| site.root().join("d").join(n);
    let mut db = Db::at(&t.path().join("db.sqlite")).unwrap();
    let out = run(&far("a.mkv"), &far("b.mkv"), Action::Copy, Some(&mut db));
    assert!(out.failed.is_empty() && d.join("b.mkv").exists(), "{:?}", out.failed);
    for b in &mut record::batches_in(&far("")).unwrap() {
        let bad = rename::undo(b, &Pacer::none());
        assert!(bad.is_empty(), "{bad:?}");
    }
    assert!(d.join("a.mkv").exists() && !d.join("b.mkv").exists());
}

/// The copy, or a folder in it, is only a link to a folder of the original, and the server shows it as a folder.
#[test]
fn a_copy_that_leads_to_the_original() {
    setup();
    for shy in [false, true] {
        let t = tempfile::tempdir().unwrap();
        let (site, _running) = serve(t.path(), shy, false);
        let d = t.path().join("d");
        let (old, new) = (d.join("old.trickplay"), d.join("new.trickplay"));
        for case in ["whole", "one", "another", "real", "inside", "film"] {
            sheets(&d.join("old.mkv"), "trickplay", "x");
            if case == "whole" {
                symlink("old.trickplay", &new).unwrap();
            } else {
                sheets(&d.join("new.mkv"), "trickplay", "x");
            }
            if case == "one" {
                fs::remove_dir_all(new.join("320 - 10x10")).unwrap();
                symlink("../old.trickplay/320 - 10x10", new.join("320 - 10x10")).unwrap();
            }
            if case == "another" {
                // The same sheets are in two folders of the original, and the copy leads to the other one.
                fs::create_dir(old.join("640")).unwrap();
                for n in 0..4 {
                    let n = format!("{n}.jpg");
                    fs::copy(old.join("320 - 10x10").join(&n), old.join("640").join(&n)).unwrap();
                }
                fs::remove_dir_all(new.join("320 - 10x10")).unwrap();
                symlink("../old.trickplay/640", new.join("320 - 10x10")).unwrap();
            }
            let mut names = ["old.trickplay", "new.trickplay"];
            if case == "film" {
                // The original is the link here, and the copy the only file.
                names = ["old.mkv", "new.mkv"];
                put(&d.join("new.mkv"), "the only one");
                symlink("new.mkv", d.join("old.mkv")).unwrap();
            }
            if case == "inside" {
                // A real copy, though it lies in its original.
                names[1] = "old.trickplay/new.trickplay";
                fs::rename(&new, old.join("new.trickplay")).unwrap();
            }
            let before = picture(&d);
            let far = names.map(|n| site.root().join("d").join(n));
            let steps = vec![step(far[0].clone(), far[1].clone())];
            let mut batch = Batch { id: "b".into(), action: Action::Copy, steps, ..Batch::default() };
            let bad = rename::undo(&mut batch, &Pacer::none());
            if ["real", "inside"].contains(&case) {
                assert!(bad.is_empty() && !d.join(names[1]).exists() && old.exists(), "shy {shy}, {case}: {bad:?}");
            } else {
                assert_eq!(bad.len(), 1, "shy {shy}, {case}");
                same(&before, &picture(&d), &format!("shy {shy}, {case}: {bad:?}"));
            }
            clean(&d);
            fs::remove_dir_all(&d).unwrap();
        }
    }
}

/// A folder in it is only a link to the sheets of a third film, which keeps them.
#[test]
fn a_link_to_the_sheets_of_another() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let (site, _running) = server(t.path());
    let d = t.path().join("d");
    let far = |n: &str| site.root().join("d").join(n);
    let third = sheets(&d.join("third.mkv"), "trickplay", "x");
    let before = picture(&third);
    let inside = "320 - 10x10";
    for whole in [false, true] {
        let new = sheets(&d.join("new.mkv"), "trickplay", "x");
        sheets(&d.join("old.mkv"), "trickplay", "x");
        let (at, to) = if whole {
            (new.clone(), "third.trickplay".into())
        } else {
            (new.join(inside), Path::new("../third.trickplay").join(inside))
        };
        fs::remove_dir_all(&at).unwrap();
        symlink(to, at).unwrap();
        let steps = vec![step(far("old.trickplay"), far("new.trickplay"))];
        let mut batch = Batch { id: "b".into(), action: Action::Copy, steps, ..Batch::default() };
        let bad = rename::undo(&mut batch, &Pacer::none());
        assert!(bad.is_empty() && !new.is_symlink() && !new.exists(), "{bad:?}");
        same(&before, &picture(&third), "after undo");
    }
    // Moved to this computer, too.
    let a = sheets(&d.join("a.mkv"), "trickplay", "x");
    fs::remove_dir_all(a.join(inside)).unwrap();
    symlink(Path::new("../third.trickplay").join(inside), a.join(inside)).unwrap();
    let to = t.path().join("home/a.trickplay");
    let (_, bad) =
        rename::apply(&[step(far("a.trickplay"), to.clone())], Action::Move, &Pacer::none(), |_, _| true).unwrap();
    assert!(bad.is_empty() && !a.exists(), "{bad:?}");
    same(&before, &picture(&third), "after a move");
    same(&before, &picture(&to), "the moved one");
    clean(&d);
}

/// A server that takes a whole folder away when asked for a file, with a file in it that it never told of.
#[test]
fn a_server_that_takes_too_much() {
    setup();
    let t = tempfile::tempdir().unwrap();
    let (site, _running) = serve(t.path(), true, true);
    let d = t.path().join("d");
    let new = sheets(&d.join("new.mkv"), "trickplay", "x");
    let old = sheets(&d.join("old.mkv"), "trickplay", "x");
    let before = picture(&old);
    put(&new.join("320 - 10x10/.wmr-own"), "never told of");
    let far = |n: &str| site.root().join("d").join(n);
    let steps = vec![step(far("old.trickplay"), far("new.trickplay"))];
    let mut batch = Batch { id: "b".into(), action: Action::Copy, steps, ..Batch::default() };
    let bad = rename::undo(&mut batch, &Pacer::none());
    assert_eq!(bad.len(), 1);
    assert_eq!(fs::read_to_string(new.join("320 - 10x10/.wmr-own")).unwrap(), "never told of", "{bad:?}");
    same(&before, &picture(&old), "the original");
}
