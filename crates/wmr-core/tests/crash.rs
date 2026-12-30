//! Killed without warning at any moment, again and again: every file must be there once, and all of it can be undone.
#![cfg(unix)]
mod common;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use common::{Dice, again, contents, cut, media, picture, put, same, step, whole};
use wmr_core::job::{self, Item, Order2};
use wmr_core::metadata::Mode;
use wmr_core::pace::{Choice, Pacer};
use wmr_core::record::{self, Db};
use wmr_core::rename::{self, Action, Step};
use wmr_core::settings::Settings;

fn var(k: &str) -> PathBuf {
    std::env::var_os(k).unwrap().into()
}

fn plain() -> Settings {
    Settings { pace: Choice::Off, artwork: false, ..Settings::default() }
}

/// The part that gets killed. Does nothing when the tests run as usual.
#[test]
fn child() {
    let Ok(role) = std::env::var("WMR_ROLE") else { return };
    let save = |b: &rename::Batch| {
        let mut db = Db::open().unwrap();
        db.save(b).unwrap();
        rename::settle(b);
    };
    match role.as_str() {
        "rename" => {
            let (action, steps): (Action, Vec<Step>) =
                serde_json::from_slice(&fs::read(var("WMR_STEPS")).unwrap()).unwrap();
            let (b, bad) = rename::apply(&steps, action, &Pacer::none(), |_, _| true).unwrap();
            assert!(bad.is_empty(), "{:?}", bad.first());
            Db::open().unwrap().save(&b).unwrap();
            assert_eq!(record::write_files(&b), Vec::<String>::new());
            rename::settle(&b);
        }
        // As the window does it: names read, details written, records kept.
        "job" => {
            wmr_core::tools::choose("ffprobe", "/usr/bin/false");
            let (root, out) = (var("WMR_ROOT"), var("WMR_OUT"));
            let st = Settings { output: out.to_string_lossy().into_owned(), ..plain() };
            let mut items = Vec::new();
            job::scan(&[root], &false.into(), |p| {
                let i = Item::new(p, None);
                let to = job::new_path(&i, &st).unwrap();
                items.push((i, to));
            });
            let mut db = Db::open().unwrap();
            let what = Order2 { action: Action::Move, metadata: Mode::Both };
            job::run(&items, &st, what, &HashMap::new(), Some(&mut db), |_, _, _| true).unwrap();
        }
        "recover" => rename::recover().iter().for_each(save),
        // The history can't be written: all must be there again at the next start.
        "recover in vain" => drop(rename::recover()),
        "undo" => {
            let mut db = Db::open().unwrap();
            let mut ids: Vec<String> =
                db.rows("", 1 << 30).unwrap().into_iter().filter(|r| !r.undone).map(|r| r.batch).collect();
            ids.dedup();
            for id in ids {
                let mut b = db.batch(&id).unwrap().unwrap();
                let bad = job::undo(&mut b, &plain(), Some(&mut db));
                assert!(bad.is_empty(), "{:?}", bad.first());
            }
        }
        // Renames as "rename" does, but others may be at the same files: what fails is only counted.
        "rename among others" => {
            let (action, steps): (Action, Vec<Step>) =
                serde_json::from_slice(&fs::read(var("WMR_STEPS")).unwrap()).unwrap();
            let (b, _) = rename::apply(&steps, action, &Pacer::none(), |_, _| true).unwrap();
            assert_eq!(record::write_files(&b), Vec::<String>::new());
            save(&b);
        }
        // Slowly, until a file says it is enough.
        "rename slowly" => {
            let (action, steps): (Action, Vec<Step>) =
                serde_json::from_slice(&fs::read(var("WMR_STEPS")).unwrap()).unwrap();
            let (go, half) = (var("WMR_GO"), steps.len() / 2);
            let (b, bad) = rename::apply(&steps, action, &Pacer::none(), |i, _| {
                if i == half {
                    fs::write(go.with_extension("half"), "").unwrap();
                    while !go.exists() {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
                true
            })
            .unwrap();
            assert!(bad.is_empty(), "{:?}", bad.first());
            save(&b);
        }
        r => panic!("no role {r}"),
    }
}

/// What the history says is done, new name to old.
fn known(data: &Path) -> BTreeMap<PathBuf, PathBuf> {
    let p = data.join("renames.sqlite");
    if !p.exists() {
        return BTreeMap::new();
    }
    let db = Db::at(&p).unwrap();
    let mut ids: Vec<String> =
        db.rows("", 1 << 30).unwrap().into_iter().filter(|r| !r.undone).map(|r| r.batch).collect();
    ids.dedup();
    ids.iter().flat_map(|i| db.batch(i).unwrap().unwrap().steps).map(|s| (s.to, s.from)).collect()
}

struct Trial<'a> {
    name: &'a str,
    /// Holds everything that is looked at.
    root: &'a Path,
    data: &'a Path,
    start: Box<dyn Fn() -> Command + 'a>,
    rounds: usize,
    /// Copies leave the first files where they are.
    copies: bool,
}

impl Trial<'_> {
    fn run(&self) {
        let before = picture(self.root);
        let held = contents(&before);
        let role = |r: &str| again(r, self.data, &[]);
        // Once undisturbed, to know how long it takes.
        let at = Instant::now();
        whole((self.start)());
        let mut long = at.elapsed();
        let at = Instant::now();
        whole(role("undo"));
        let long_undo = at.elapsed();
        eprintln!("{}: {long:?} there, {long_undo:?} back", self.name);
        same(&before, &picture(self.root), &format!("{}: undisturbed", self.name));
        let mut d = Dice(0x9e37_79b9_7f4a_7c15 ^ self.name.len() as u64);
        let mut some = |of: Duration| of.mul_f64(d.below(1000) as f64 / 1000.0);
        let mut hit = 0;
        for round in 0..self.rounds {
            let what = format!("{}, round {round}", self.name);
            if cut((self.start)().spawn().unwrap(), some(long)) {
                hit += 1;
            } else {
                // The computer is less busy than it was.
                long = long.mul_f64(0.7);
            }
            // The recovery can be cut short as well.
            if round % 3 == 1 {
                cut(role("recover").spawn().unwrap(), some(long / 3));
            }
            whole(role("recover"));
            self.check(&before, &held, &what);
            if round % 3 == 2 {
                cut(role("undo").spawn().unwrap(), some(long_undo));
                whole(role("recover in vain"));
                whole(role("recover"));
                self.check(&before, &held, &format!("{what}, undo cut short"));
            }
            whole(role("undo"));
            whole(role("recover"));
            same(&before, &picture(self.root), &format!("{what}: after the undo"));
            let left: Vec<_> = fs::read_dir(self.data.join("journal"))
                .unwrap()
                .flatten()
                .map(|e| e.file_name())
                .filter(|n| !n.to_string_lossy().starts_with(".wmr-half"))
                .collect();
            assert!(left.is_empty(), "{what}: {left:?}");
        }
        eprintln!("{}: {hit} of {} kills came while it worked ({long:?} undisturbed)", self.name, self.rounds);
        assert!(hit * 4 >= self.rounds, "too few kills hit");
    }

    /// Every file once, and where the history says.
    fn check(&self, before: &BTreeMap<String, String>, held: &[String], what: &str) {
        let after = picture(self.root);
        let done = known(self.data);
        let hidden: Vec<_> = after.keys().filter(|k| k.contains("wmr-") || k.contains("(recovered)")).collect();
        assert!(hidden.is_empty(), "{what}: {hidden:?}");
        let mut expect = media(before);
        // A folder that goes as one piece: all that is in it.
        let mut every = BTreeMap::new();
        for (to, from) in &done {
            let (a, b) = (self.short(from), self.short(to));
            if before.contains_key(&format!("{a}/")) {
                let inside = expect.keys().filter_map(|k| k.strip_prefix(&format!("{a}/")));
                every.extend(inside.map(|k| (to.join(k), from.join(k))));
                assert!(!to.exists() || self.root.join(&b).is_dir());
            } else {
                every.insert(to.clone(), from.clone());
            }
        }
        let done = every;
        if !self.copies {
            for from in done.values() {
                assert!(
                    expect.remove(&self.short(from)).is_some(),
                    "{what}: {from:?} is noted twice or was never there"
                );
            }
        }
        for (to, from) in &done {
            let old = before.get(&self.short(from)).unwrap();
            // A copy that an undo, cut short, had taken away already is taken for undone at the next one.
            if !(self.copies && what.ends_with("undo cut short") && !to.exists()) {
                assert!(expect.insert(self.short(to), old.clone()).is_none(), "{what}: two files for {to:?}");
            }
        }
        let now: BTreeMap<_, _> = media(&after)
            .into_iter()
            .filter(|(k, _)| !k.ends_with(".nfo") && !k.contains(".wittyinfo") && !k.contains(".wittymedia"))
            .collect();
        same(&expect, &now, &format!("{what} ({} of {} done)", done.len(), held.len()));
    }

    fn short(&self, p: &Path) -> String {
        p.strip_prefix(self.root).unwrap().to_string_lossy().into_owned()
    }
}

fn steps_file(t: &Path, action: Action, steps: &[Step]) -> PathBuf {
    let p = t.join("steps.json");
    fs::write(&p, serde_json::to_vec(&(action, steps)).unwrap()).unwrap();
    p
}

/// A folder of seek previews, each sheet with contents of its own.
fn sheets(dir: &Path, n: usize, long: usize) {
    let name = dir.to_string_lossy().into_owned();
    (0..n).for_each(|k| put(&dir.join(format!("320 - 10x10/{k}.jpg")), &format!("{name} {k} ").repeat(long)));
}

/// Plain moves, names that swap, rings, chains and capitals only, shuffled.
fn tangle(r: &Path, n: usize) -> Vec<Step> {
    let mut v = Vec::new();
    let p = |s: String| r.join(s);
    for i in 0..n {
        put(
            &p(format!("in/{}/plain {i}.mkv", i % 20)),
            &if i % 50 == 0 { String::new() } else { format!("plain {i}") },
        );
        v.push(step(p(format!("in/{}/plain {i}.mkv", i % 20)), p(format!("out/{}/Plain {i}.mkv", i % 30))));
        if i % 4 == 0 {
            let (a, b) = (p(format!("swap/{i} a.mkv")), p(format!("swap/{i} b.mkv")));
            put(&a, &format!("swap {i} a"));
            put(&b, &format!("swap {i} b"));
            v.extend([step(&a, &b), step(&b, &a)]);
        }
        if i % 20 == 0 {
            for k in 0..5 {
                put(&p(format!("ring/{i} {k}.mkv")), &format!("ring {i} {k}"));
                v.push(step(p(format!("ring/{i} {k}.mkv")), p(format!("ring/{i} {}.mkv", (k + 1) % 5))));
                put(&p(format!("chain/{i} {k}.mkv")), &format!("chain {i} {k}"));
                v.push(step(p(format!("chain/{i} {k}.mkv")), p(format!("chain/{i} {}.mkv", k + 1))));
            }
        }
        // Folders of seek previews, some of which swap names.
        if i % 8 == 0 {
            for n in ["a", "b"] {
                sheets(&p(format!("swap/{i} {n}.trickplay")), 3, 20);
                sheets(&p(format!("in/{}/{n} {i}.wittyseek", i % 20)), 3, 20);
                v.push(step(
                    p(format!("in/{}/{n} {i}.wittyseek", i % 20)),
                    p(format!("out/{}/{n} {i}.wittyseek", i % 30)),
                ));
            }
            let (a, b) = (p(format!("swap/{i} a.trickplay")), p(format!("swap/{i} b.trickplay")));
            v.extend([step(&a, &b), step(&b, &a)]);
        }
        if i % 5 == 0 {
            put(&p(format!("caps/film {i}.mkv")), &format!("caps {i}"));
            v.push(step(p(format!("caps/film {i}.mkv")), p(format!("caps/Film {i}.mkv"))));
        }
    }
    let mut d = Dice(77);
    for i in (1..v.len()).rev() {
        v.swap(i, d.below(i + 1));
    }
    v
}

fn rounds(n: usize) -> usize {
    std::env::var("WMR_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(n)
}

#[test]
fn killed_while_renaming() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("files"), t.path().join("data"));
    let steps = tangle(&root, 1_600);
    let f = steps_file(t.path(), Action::Move, &steps);
    Trial {
        name: "moves",
        root: &root,
        data: &data,
        start: Box::new(|| again("rename", &data, &[("WMR_STEPS", &f)])),
        rounds: rounds(8),
        copies: false,
    }
    .run();
}

#[test]
fn killed_while_copying() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("files"), t.path().join("data"));
    let mut steps = Vec::new();
    for i in 0..1_500 {
        put(&root.join(format!("in/{i}.mkv")), &format!("{i} ").repeat(if i % 10 == 0 { 100_000 } else { 1 }));
        steps.push(step(root.join(format!("in/{i}.mkv")), root.join(format!("out/{}/{i}.mkv", i % 9))));
        if i % 10 == 0 {
            sheets(&root.join(format!("in/{i}.trickplay")), 12, 200);
            steps.push(step(root.join(format!("in/{i}.trickplay")), root.join(format!("out/{}/{i}.trickplay", i % 9))));
        }
    }
    let f = steps_file(t.path(), Action::Copy, &steps);
    Trial {
        name: "copies",
        root: &root,
        data: &data,
        start: Box::new(|| again("rename", &data, &[("WMR_STEPS", &f)])),
        rounds: rounds(6),
        copies: true,
    }
    .run();
}

/// The whole job with details: what was written along the way goes too.
#[test]
fn killed_in_a_whole_job() {
    let t = tempfile::tempdir().unwrap();
    let (root, data) = (t.path().join("files"), t.path().join("data"));
    for i in 0..400 {
        let b = format!("in/Show.{}.S01/Show.{}.S01E{:02}.720p.WEB-DL.x264-GRP", i / 50, i / 50, i % 50 + 1);
        put(&root.join(format!("{b}.mkv")), &format!("video {i}"));
        put(&root.join(format!("{b}.en.srt")), &format!("words {i}"));
        if i % 4 == 0 {
            sheets(&root.join(format!("{b}.trickplay")), 5, 50);
        }
    }
    let (i, o) = (root.join("in"), root.join("out"));
    Trial {
        name: "whole job",
        root: &root,
        data: &data,
        start: Box::new(|| again("job", &data, &[("WMR_ROOT", &i), ("WMR_OUT", &o)])),
        rounds: rounds(5),
        copies: false,
    }
    .run();
}

/// To another disk and back: a copy, then the first is taken away. On a disk with hard links and one without.
#[cfg(target_os = "macos")]
fn other_disk(kind: &str) {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("files");
    fs::create_dir_all(&root).unwrap();
    let Some(disk) = common::Disk::new(t.path(), &root.join("disk"), kind, "120m") else { return };
    // Things the system keeps on a new disk would be in the way of comparing.
    let (there, data) = (disk.at.clone(), t.path().join("data"));
    let mut steps = Vec::new();
    for i in 0..150 {
        // Some big, some empty.
        put(
            &root.join(format!("in/{i}.mkv")),
            &format!("{i} ").repeat(if i % 5 == 0 { 300_000 } else { usize::from(i % 7 > 0) }),
        );
        steps.push(step(root.join(format!("in/{i}.mkv")), there.join(format!("lib/{}/{i}.mkv", i % 9))));
        if i % 3 == 0 {
            sheets(&root.join(format!("in/{i}.trickplay")), 10, 100);
            steps
                .push(step(root.join(format!("in/{i}.trickplay")), there.join(format!("lib/{}/{i}.trickplay", i % 9))));
        }
        // And names that swap on that disk.
        if i % 4 == 0 {
            let (a, b) = (there.join(format!("s/{i}a.mkv")), there.join(format!("s/{i}b.mkv")));
            put(&a, &format!("{i}a"));
            put(&b, &format!("{i}b"));
            steps.extend([step(&a, &b), step(&b, &a)]);
        }
    }
    let _ = fs::remove_dir_all(there.join(".fseventsd"));
    put(&there.join(".fseventsd/no_log"), "");
    let f = steps_file(t.path(), Action::Move, &steps);
    Trial {
        name: kind,
        root: &root,
        data: &data,
        start: Box::new(|| again("rename", &data, &[("WMR_STEPS", &f)])),
        rounds: rounds(5),
        copies: false,
    }
    .run();
}

#[cfg(target_os = "macos")]
#[test]
fn killed_while_moving_to_another_disk() {
    other_disk("APFS");
}

#[cfg(target_os = "macos")]
#[test]
fn killed_while_moving_to_a_disk_without_hard_links() {
    other_disk("ExFAT");
}

fn until(p: &Path) {
    let end = Instant::now() + Duration::from_secs(60);
    while !p.exists() {
        assert!(Instant::now() < end, "{} never came", p.display());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A second copy of the program, opened during a rename, must not take it for one that crashed.
#[test]
fn another_copy_starts_in_the_middle() {
    let t = tempfile::tempdir().unwrap();
    let (root, data, go) = (t.path().join("files"), t.path().join("data"), t.path().join("go"));
    let steps = tangle(&root, 300);
    let before = picture(&root);
    let f = steps_file(t.path(), Action::Move, &steps);
    let first = again("rename slowly", &data, &[("WMR_STEPS", &f), ("WMR_GO", &go)]).spawn().unwrap();
    until(&go.with_extension("half"));
    let middle = picture(&root);
    whole(again("recover", &data, &[]));
    same(&middle, &picture(&root), "the second copy touched files");
    fs::write(&go, "").unwrap();
    let o = first.wait_with_output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(known(&data).len(), steps.len());
    whole(again("undo", &data, &[]));
    same(&before, &picture(&root), "after the undo");
}

/// Two copies at the same files at once, each with names of its own, and then with the same names.
#[test]
fn two_copies_at_once() {
    for same_names in [false, true] {
        let t = tempfile::tempdir().unwrap();
        let (root, data) = (t.path().join("files"), t.path().join("data"));
        let n = 1_500;
        let make = |who: usize| -> Vec<Step> {
            let who = if same_names { 0 } else { who };
            (0..n).map(|i| step(root.join(format!("in/{i}.mkv")), root.join(format!("out/{} {who}.mkv", i)))).collect()
        };
        (0..n).for_each(|i| put(&root.join(format!("in/{i}.mkv")), &i.to_string()));
        let before = picture(&root);
        let runs: Vec<_> = (0..3)
            .map(|w| {
                let d = t.path().join(format!("w{w}"));
                fs::create_dir_all(&d).unwrap();
                let f = steps_file(&d, Action::Move, &make(w));
                again("rename among others", &data, &[("WMR_STEPS", &f)]).spawn().unwrap()
            })
            .collect();
        for r in runs {
            let o = r.wait_with_output().unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        }
        let after = picture(&root);
        assert!(
            contents(&before) == contents(&after),
            "{} files, then {}",
            contents(&before).len(),
            contents(&after).len()
        );
        // Each is known to the one that did it, and all are in the folder's record.
        let done = known(&data);
        assert_eq!(done.len(), n);
        for (to, from) in &done {
            assert_eq!(fs::read_to_string(to).unwrap(), from.file_stem().unwrap().to_string_lossy());
        }
        assert_eq!(record::read(&root.join("out")).unwrap().renames.len(), n);
        whole(again("undo", &data, &[]));
        same(&before, &picture(&root), "after the undo");
    }
}

/// Three at once at the same folders of seek previews: each folder ends in one place, whole.
#[test]
fn many_at_the_same_folders() {
    for same_names in [false, true] {
        let t = tempfile::tempdir().unwrap();
        let (root, data) = (t.path().join("files"), t.path().join("data"));
        let n = 500;
        (0..n).for_each(|i| sheets(&root.join(format!("in/{i}.trickplay")), 3, 4));
        let before = picture(&root);
        let runs: Vec<_> = (0..3)
            .map(|w| {
                let d = t.path().join(format!("w{w}"));
                fs::create_dir_all(&d).unwrap();
                let who = if same_names { 0 } else { w };
                let steps: Vec<Step> = (0..n)
                    .map(|i| {
                        step(root.join(format!("in/{i}.trickplay")), root.join(format!("out/{i} {who}.trickplay")))
                    })
                    .collect();
                let f = steps_file(&d, Action::Move, &steps);
                again("rename among others", &data, &[("WMR_STEPS", &f)]).spawn().unwrap()
            })
            .collect();
        for r in runs {
            let o = r.wait_with_output().unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        }
        assert!(contents(&before) == contents(&picture(&root)), "sheets were lost or doubled");
        let done = known(&data);
        assert_eq!(done.len(), n);
        assert!(done.keys().all(|to| fs::read_dir(to.join("320 - 10x10")).unwrap().count() == 3));
        whole(again("undo", &data, &[]));
        same(&before, &picture(&root), "after the undo");
    }
}

/// The drive isn't there when the program starts again: what is to be done waits for it.
#[test]
fn the_drive_was_gone_after_the_crash() {
    let t = tempfile::tempdir().unwrap();
    let (root, data, go) = (t.path().join("files"), t.path().join("data"), t.path().join("go"));
    let steps = tangle(&root, 300);
    let before = picture(&root);
    let f = steps_file(t.path(), Action::Move, &steps);
    let mut first = again("rename slowly", &data, &[("WMR_STEPS", &f), ("WMR_GO", &go)]).spawn().unwrap();
    until(&go.with_extension("half"));
    first.kill().unwrap();
    first.wait().unwrap();
    let elsewhere = t.path().join("unplugged");
    fs::rename(&root, &elsewhere).unwrap();
    whole(again("recover", &data, &[]));
    assert!(!root.exists() && known(&data).is_empty());
    fs::rename(&elsewhere, &root).unwrap();
    whole(again("recover", &data, &[]));
    assert!(known(&data).len() >= steps.len() / 2);
    assert!(!picture(&root).keys().any(|k| k.contains("wmr-")));
    whole(again("undo", &data, &[]));
    same(&before, &picture(&root), "after the undo");
}
