//! Real conversions of small clips, and what happens when something goes wrong.
mod common;

use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use common::*;
use wmr_flow::facts;
use wmr_flow::flow::{Do, When};
use wmr_flow::hand::{Beat, Desk, End, Outcome, Product, Worker};
use wmr_flow::health::{self, Depth};
use wmr_flow::office::State;
use wmr_flow::{Flow, Keep, Office, Output, Rules, Running};

const DAY: i64 = 86_400;

#[test]
fn replaces_holds_and_gives_back() {
    let b = Bench::new();
    let film = b.films().join("Lantern Hill (2031).mp4");
    clip(&film, 6, &[]);
    let was = std::fs::read(&film).unwrap();
    let o = b.office(Output::Replace { days: 7 }, Flow { keep: smaller(5.0), ..flow(vec![hevc()]) });
    assert_eq!(look(&o), 1);
    assert_eq!(work_all(&o), 1);

    let new = b.films().join("Lantern Hill (2031).mkv");
    assert!(new.exists() && !film.exists());
    assert_eq!(facts::read(&new).unwrap().video.unwrap().codec, "hevc");
    let h = o.held(false).unwrap().remove(0);
    assert_eq!(std::fs::read(&h.held).unwrap(), was);
    let note = std::fs::read_to_string(h.held.with_file_name("where-it-belongs.txt")).unwrap();
    assert!(note.contains("Lantern Hill (2031).mp4"));
    let f = o.figures().unwrap();
    assert!(f.all.converted == 1 && f.all.saved() > 0 && f.held == was.len() as u64);

    // Never again: not under its name, not under another.
    assert_eq!(look(&o), 0);
    let moved = b.films().join("Another Name.mkv");
    std::fs::rename(&new, &moved).unwrap();
    assert_eq!(look(&o), 0);
    assert!(o.explain(&moved).unwrap().is_none_or(|w| w.contains("made it on")));

    // Renamed since, it is still known, so the days count. But not before they are over.
    o.put_clock_forward(6 * DAY);
    assert_eq!(o.clear_held().unwrap(), 0);
    assert!(h.held.exists());
    o.put_back(h.id).unwrap();
    assert_eq!(std::fs::read(&film).unwrap(), was);
    assert!(!moved.exists());
    let f = o.figures().unwrap();
    assert!((f.all.converted, f.all.saved(), f.all.copies, f.held) == (1, 0, 0, 0), "{f:?}");
    // It was put back on purpose, so it stays as it is.
    assert_eq!(look(&o), 0);
    assert!(look(&o) == 0 && next(&o).is_none());
    let hist = o.history("", 0, 10).unwrap();
    assert_eq!(hist.iter().map(|l| l.what.as_str()).collect::<Vec<_>>(), ["put-back", "converted"]);
    assert!(o.history_csv().unwrap().lines().count() == 3 && !o.history_json().unwrap().contains("Another"));
}

#[test]
fn an_original_is_never_the_last_copy_to_go() {
    let b = Bench::new();
    let film = b.films().join("Copper Bay.mp4");
    clip(&film, 4, &[]);
    let o = b.office(Output::Replace { days: 1 }, to_mkv());
    look(&o);
    work_all(&o);
    let h = o.held(false).unwrap().remove(0);
    let new = b.films().join("Copper Bay.mkv");
    let safe = b.dir.path().join("elsewhere.mkv");
    std::fs::rename(&new, &safe).unwrap();
    o.put_clock_forward(3 * DAY);
    assert_eq!(o.clear_held().unwrap(), 0);
    assert!(h.held.exists());
    assert!(o.held(false).unwrap()[0].said.contains("only copy"));
    // A stub under its name doesn't count either.
    std::fs::write(&new, "nothing much").unwrap();
    assert_eq!(o.clear_held().unwrap(), 0);
    std::fs::rename(&safe, &new).unwrap();
    assert!(o.clear_held().unwrap() > 0);
    assert!(!h.held.exists() && !b.films().join(".wmr-held").exists());
}

#[test]
fn tracks_subtitles_and_a_folder_for_results() {
    let b = Bench::new();
    let sub = b.films().join("Show/Season 1");
    std::fs::create_dir_all(&sub).unwrap();
    rich(&sub.join("Quiet Harbor S01E01.mkv"), 5);
    let l = |s: &str| vec![s.to_owned()];
    let act = vec![
        Do::Convert { preset: "HEVC, small".into(), with: Default::default() },
        Do::KeepSound { languages: l("en"), unknown: true },
        Do::AddStereo { kbps: 128 },
        Do::KeepSubtitles { languages: l("en"), unknown: true },
        Do::TakeSubtitlesOut { languages: vec![] },
        Do::WriteDetails { how: wmr_flow::flow::Details::Witty },
    ];
    let out = std::fs::canonicalize(b.dir.path()).unwrap().join("small");
    std::fs::create_dir_all(&out).unwrap();
    let o = b.office(Output::Into { folder: out.clone() }, Flow { into: "HEVC".into(), ..flow(act) });
    assert_eq!(look(&o), 1);
    work_all(&o);
    let hist = o.history("", 0, 9).unwrap();
    assert_eq!(hist[0].what, "converted", "{}", hist[0].said);
    let new = out.join("HEVC/Show/Season 1/Quiet Harbor S01E01.mkv");
    let f = facts::read(&new).unwrap();
    let sounds: Vec<_> = f.sounds.iter().map(|s| (s.codec.as_str(), s.language.as_str(), s.channels)).collect();
    assert_eq!(sounds, [("opus", "en", 6), ("aac", "en", 2)]);
    assert_eq!(f.subtitles.iter().map(|s| s.language.as_str()).collect::<Vec<_>>(), ["en"]);
    for tail in [".en.srt", ".fr.srt", ".wittyinfo"] {
        let p = new.with_file_name(format!("Quiet Harbor S01E01{tail}"));
        assert!(std::fs::metadata(&p).unwrap().len() > 10, "{tail}");
    }
    // The original has nothing new beside it, and nothing is left over.
    assert_eq!(everything(&b.films()).len(), 1);
    assert!(everything(&out).iter().all(|(p, _)| !p.to_string_lossy().contains(".wmr-")));
    assert_eq!(look(&o), 0);
}

#[test]
fn what_isnt_good_enough_is_thrown_away_once() {
    let b = Bench::new();
    let film = b.films().join("Paper Boats.mp4");
    clip(&film, 5, &[]);
    let was = everything(&b.films());
    let o = b.office(Output::Replace { days: 7 }, Flow { keep: smaller(99.0), ..flow(vec![hevc()]) });
    look(&o);
    work_all(&o);
    assert_eq!(everything(&b.films()), was);
    let l = o.history("", 0, 9).unwrap().remove(0);
    assert_eq!(l.what, "not-kept");
    assert!(l.said.contains("99% smaller was asked for") || l.said.contains("already larger"), "{}", l.said);
    // The same flow isn't tried again, another one is.
    assert_eq!(look(&o), 0);
    o.set_flows(&[Flow { keep: Keep::default(), ..flow(vec![hevc()]) }]).unwrap();
    assert_eq!(look(&o), 1);
}

#[test]
fn a_file_that_changes_meanwhile_is_left_alone() {
    let b = Bench::new();
    let film = b.films().join("Glass Orchard.mp4");
    clip(&film, 6, &[]);
    let o = b.office(Output::Replace { days: 7 }, flow(vec![hevc()]));
    look(&o);
    let t = next(&o).unwrap();
    // Someone adds to it while it is converted.
    let add = || std::fs::File::options().append(true).open(&film).unwrap().write_all(&[0; 4096]).unwrap();
    std::thread::scope(|s| {
        s.spawn(|| {
            until(30, "the conversion", || std::fs::read_dir(&t.work).is_ok_and(|d| d.count() > 0));
            add();
        });
        work(&o, &t);
    });
    let now = everything(&b.films());
    assert_eq!(now.len(), 1, "{now:?}");
    assert_eq!(o.counts().unwrap(), Default::default());
    assert!(o.history("", 0, 9).unwrap().is_empty());
    // And once more between the end of the work and the acceptance.
    assert_eq!(look(&o), 1);
    let t = next(&o).unwrap();
    std::fs::create_dir_all(&t.work).unwrap();
    let made = t.work.join("result.mkv");
    clip(&made, 6, &[]);
    add();
    let p = Product { file: Some(made.clone()), size: std::fs::metadata(&made).unwrap().len(), ..Product::default() };
    let end = End::Made { product: p };
    o.hand_in(&Outcome { lease: t.lease, worker: o.id.clone(), seconds: 1.0, end }).unwrap();
    assert_eq!(everything(&b.films()).len(), 1);
    assert_eq!(std::fs::metadata(&film).unwrap().len(), t.source.size + 4096);
}

#[test]
fn never_starts_without_room() {
    let b = Bench::new();
    clip(&b.films().join("Salt Road.mp4"), 5, &[]);
    let left = Arc::new(AtomicU64::new(10_000_000));
    let l = left.clone();
    let o = b.office(Output::Beside, flow(vec![hevc()]));
    let data = b.data();
    drop(o);
    let o = Office::at(&data).unwrap().with_room(move |_| Some(l.load(Ordering::Relaxed)));
    look(&o);
    assert!(next(&o).is_none());
    let why = o.idle_because().unwrap().unwrap();
    assert!(why.starts_with("There isn't enough room"), "{why}");
    // Room comes back, and it is asked again a while later.
    left.store(200_000_000_000, Ordering::Relaxed);
    o.put_clock_forward(61);
    let t = next(&o).unwrap();
    // The disk fills up while it runs: it stops, isn't counted as a failure, and waits.
    o.set_rules(&Rules { keep_free: 5.0, ..Rules::default() }).unwrap();
    left.store(1_000_000_000, Ordering::Relaxed);
    work(&o, &t);
    let j = o.queue(None, 0, 9).unwrap().remove(0);
    assert_eq!((j.state, j.tries, j.error.as_str()), (State::Waiting, 0, "The disk is nearly full"));
    assert_eq!(everything(&b.films()).len(), 1);
    // Nobody knows: then not, unless it was allowed.
    let o2 = Office::at(&data).unwrap().with_room(|_| None);
    o2.put_clock_forward(3600);
    assert!(next(&o2).is_none());
    let mut f = o2.folders().unwrap();
    f[0].room_unknown = true;
    o2.set_folders(&f).unwrap();
    o2.put_clock_forward(3600);
    assert!(next(&o2).is_some());
}

#[test]
fn failures_wait_longer_each_time_and_end() {
    let b = Bench::new();
    let film = b.films().join("Iron Meadow.mp4");
    clip(&film, 3, &[]);
    let o = b.office(Output::Replace { days: 7 }, flow(vec![hevc()]));
    look(&o);
    let was = everything(&b.films());
    let mut waits = Vec::new();
    for _ in 0..4 {
        let t = next(&o).expect("another try");
        let end = End::Failed { why: "the network went away".into() };
        o.hand_in(&Outcome { lease: t.lease, worker: o.id.clone(), seconds: 1.0, end }).unwrap();
        let j = o.queue(None, 0, 1).unwrap().remove(0);
        if j.state == State::Waiting {
            waits.push((j.after - o.now() + 30) / 60);
            assert!(next(&o).is_none(), "it must wait first");
            o.put_clock_forward(j.after - o.now() + 1);
        }
    }
    assert_eq!(waits, [5, 20, 80]);
    let j = o.queue(None, 0, 1).unwrap().remove(0);
    assert_eq!((j.state, j.tries), (State::Failed, 4));
    // Looking again doesn't begin it anew. A person can.
    assert_eq!(look(&o), 0);
    o.put_clock_forward(10 * DAY);
    assert!(next(&o).is_none());
    assert_eq!(o.retry(None).unwrap(), 1);
    assert!(next(&o).is_some());
    assert_eq!(everything(&b.films()), was);
}

#[test]
fn leases_and_a_worker_that_lies() {
    let b = Bench::new();
    let film = b.films().join("North Window.mp4");
    clip(&film, 5, &[]);
    let was = std::fs::read(&film).unwrap();
    let o = b.office(Output::Replace { days: 7 }, flow(vec![hevc()]));
    look(&o);
    let far = Worker { id: "far".into(), here: false, ..me(&o) };
    let t = o.next(&far).unwrap().unwrap();
    // All that passes between them is plain data.
    let again: wmr_flow::hand::Ticket = serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap();
    assert_eq!(again, t);
    assert!(next(&o).is_none(), "handed out twice");
    let old = o.next(&Worker { version: 99, ..far.clone() });
    assert!(old.is_err());

    // It goes silent. The job goes to someone else, and its late answer counts for nothing.
    assert_eq!(o.recover().unwrap(), 0);
    o.put_clock_forward(wmr_flow::office::LEASE + 1);
    assert_eq!(o.recover().unwrap(), 1);
    assert!(matches!(o.beat(&Beat { lease: t.lease, ..Beat::default() }), Ok(wmr_flow::hand::Answer::Stop { .. })));
    let t2 = o.next(&far).unwrap().unwrap();
    assert!(t2.lease.number > t.lease.number);
    let hand = |t: &wmr_flow::hand::Ticket, file: std::path::PathBuf| {
        let product = Product { file: Some(file), size: 1, ..Product::default() };
        o.hand_in(&Outcome { lease: t.lease, worker: "far".into(), seconds: 1.0, end: End::Made { product } })
    };
    assert!(hand(&t, film.clone()).is_err());
    // It hands in a file that isn't in its folder: here, the original itself.
    let _ = hand(&t2, film.clone());
    assert_eq!(std::fs::read(&film).unwrap(), was);
    // Then one that is far too short, with the word that all is well.
    o.put_clock_forward(DAY);
    let t3 = o.next(&far).unwrap().unwrap();
    std::fs::create_dir_all(&t3.work).unwrap();
    let short = t3.work.join("result.mkv");
    clip(&short, 1, &[]);
    hand(&t3, short).unwrap();
    assert_eq!(std::fs::read(&film).unwrap(), was);
    let l = o.history("", 0, 1).unwrap().remove(0);
    assert!(l.what == "not-kept" && l.said.contains("long, and the original is"), "{}", l.said);
    assert_eq!(everything(&b.films()).len(), 1);
}

#[test]
fn damage_is_found_and_damaged_files_arent_converted() {
    let b = Bench::new();
    let good = b.films().join("Good.mkv");
    clip(&good, 20, &[]);
    let whole = std::fs::read(&good).unwrap();
    let cut = b.films().join("Cut.mkv");
    std::fs::write(&cut, &whole[..whole.len() / 2]).unwrap();
    let mut torn = whole.clone();
    let mid = torn.len() / 2;
    torn[mid..mid + 60_000].iter_mut().enumerate().for_each(|(i, b)| *b = (i * 31) as u8);
    let holed = b.films().join("Holed.mkv");
    std::fs::write(&holed, torn).unwrap();
    let look_at = |p, d| health::look(p, d, &false.into(), &mut |_| {}).unwrap();
    for d in [Depth::Quick, Depth::Full] {
        assert_eq!(look_at(&good, d).faults, Vec::<String>::new());
        assert!(!look_at(&cut, d).good(), "{d:?}");
    }
    assert!(!look_at(&holed, Depth::Full).good());
    let text = b.films().join("Words.mp4");
    std::fs::write(&text, "not a video").unwrap();
    assert!(!look_at(&text, Depth::Quick).good());

    let was = everything(&b.films());
    let o = b.office(
        Output::Replace { days: 7 },
        Flow { when: vec![When::Name { has: "cut".into() }], ..flow(vec![hevc()]) },
    );
    look(&o);
    work_all(&o);
    assert_eq!(everything(&b.films()), was);
    let l = o.history("", 0, 9).unwrap().remove(0);
    assert!(l.what == "damaged" && l.said.contains("isn't") || l.said.contains("wasn't converted"), "{}", l.said);
    assert_eq!(o.damaged().unwrap().len(), 1);

    // A flow that only looks: all are looked at once, and nothing changes.
    o.set_flows(&[flow(vec![Do::CheckHealth { depth: Depth::Full }])]).unwrap();
    assert_eq!(look(&o), 3);
    work_all(&o);
    assert_eq!(everything(&b.films()), was);
    assert_eq!(o.damaged().unwrap().iter().filter(|d| d.2.depth == Depth::Full).count(), 2);
    assert_eq!(look(&o), 0);
}

#[test]
fn pause_stop_take_out_and_two_at_once() {
    let b = Bench::new();
    for n in 1..=3 {
        clip(&b.films().join(format!("Tall Grass {n}.mp4")), 3, &["-metadata", &format!("title=n{n}")]);
    }
    let o = b.office(Output::Beside, flow(vec![hevc()]));
    assert_eq!(look(&o), 3);
    // A second copy of the program on the same data.
    let two = Office::at(&b.data()).unwrap();
    assert_eq!(look(&two), 0);
    let last = o.queue(None, 0, 9).unwrap().remove(2);
    two.set_priority(last.id, 5).unwrap();
    let t = next(&o).unwrap();
    assert_eq!(t.source.path, last.path);
    assert!(next(&two).is_none(), "one at a time, over both copies");
    assert_eq!(two.recover().unwrap(), 0, "the other copy is alive");

    o.set_running(Running::No).unwrap();
    work(&o, &t);
    let j = o.queue(None, 0, 1).unwrap().remove(0);
    assert_eq!((j.state, j.error.as_str(), j.tries), (State::Waiting, "Paused by you", 0));
    assert!(next(&two).is_none());
    assert_eq!(two.idle_because().unwrap().unwrap(), "Paused by you");
    o.set_running(Running::Yes).unwrap();
    let t = next(&two).unwrap();
    o.remove(t.lease.job).unwrap();
    work(&two, &t);
    assert_eq!(o.counts().unwrap().waiting, 2);
    assert_eq!(everything(&b.films()).len(), 3);
    // By the clock: nothing at any time of the day.
    let none = wmr_flow::hours::Limits { processor: 0, video_chip: 0 };
    let half =
        |from: &str, to: &str| wmr_flow::hours::Slot { from: from.into(), to: to.into(), limits: none, days: vec![] };
    let rules = Rules { hours: vec![half("00:00", "12:00"), half("12:00", "24:00")], ..o.rules().unwrap() };
    o.set_rules(&rules).unwrap();
    assert!(next(&o).is_none());
    assert_eq!(o.idle_because().unwrap().unwrap(), "Nothing is converted at this time of day");
}

#[test]
fn others_files_are_never_written_over() {
    let b = Bench::new();
    let film = b.films().join("Blue Kettle.mp4");
    clip(&film, 3, &[]);
    let theirs = b.films().join("Blue Kettle.mkv");
    let o = b.office(Output::Replace { days: 7 }, to_mkv());
    look(&o);
    // It appears after everything was decided.
    std::fs::write(&theirs, "someone else's").unwrap();
    work_all(&o);
    assert_eq!(std::fs::read(&theirs).unwrap(), b"someone else's");
    assert!(b.films().join("Blue Kettle (converted).mkv").exists());
    let h = o.held(false).unwrap().remove(0);
    std::fs::write(&film, "a new one").unwrap();
    assert!(o.put_back(h.id).unwrap_err().contains("stays in"));
    assert!(h.held.exists());
    assert_eq!(std::fs::read(&film).unwrap(), b"a new one");
}

#[test]
fn a_damaged_or_newer_queue_is_never_begun_anew() {
    let b = Bench::new();
    let file = b.data().join("conversions.sqlite");
    std::fs::create_dir_all(b.data()).unwrap();
    std::fs::write(&file, "no database ".repeat(1000)).unwrap();
    let said = Office::at(&b.data()).err().unwrap();
    assert!(said.contains("No media file is affected") && said.contains(".wmr-held"), "{said}");
    assert!(std::fs::read_to_string(&file).unwrap().starts_with("no database"));
    std::fs::remove_file(&file).unwrap();
    drop(Office::at(&b.data()).unwrap());
    rusqlite::Connection::open(&file).unwrap().execute_batch("PRAGMA user_version=7").unwrap();
    assert!(Office::at(&b.data()).err().unwrap().contains("newer version"));
}

/// A disk of 24 MB that is really full.
#[cfg(target_os = "macos")]
#[test]
fn a_disk_that_is_really_full() {
    use std::process::Command;
    let b = Bench::new();
    let image = b.dir.path().join("small.dmg");
    let mount = std::fs::canonicalize(b.dir.path()).unwrap().join("small");
    let run = |c: &mut Command| assert!(c.output().unwrap().status.success(), "{c:?}");
    run(Command::new("hdiutil").args(["create", "-size", "24m", "-fs", "HFS+", "-volname", "wmrtest"]).arg(&image));
    run(Command::new("hdiutil").args(["attach", "-nobrowse", "-noautoopen", "-mountpoint"]).arg(&mount).arg(&image));
    struct Out(std::path::PathBuf);
    impl Drop for Out {
        fn drop(&mut self) {
            let _ = Command::new("hdiutil").args(["detach", "-force"]).arg(&self.0).output();
        }
    }
    let _out = Out(mount.clone());
    // Noise can't be made small, so its size is the one asked for.
    let noise = "testsrc2=s=320x180:r=24:d=20,noise=alls=80:allf=t";
    let a = ["-f", "lavfi", "-i", noise, "-c:v", "libx264", "-preset", "ultrafast", "-b:v", "7M"];
    ffmpeg(&a, &b.films().join("Long Winter.mp4"));
    let was = everything(&b.films());
    assert!(std::fs::metadata(&was[0].0).unwrap().len() > 15_000_000);
    std::fs::write(mount.join("filler"), vec![1u8; 9_000_000]).unwrap();
    let o = b.office(Output::Into { folder: mount.clone() }, to_mkv());
    look(&o);
    // The real figure is enough to say no.
    assert!(next(&o).is_none());
    assert!(o.idle_because().unwrap().unwrap().contains("enough room"));
    // Were the figure wrong, the disk itself says no in the middle of the job.
    drop(o);
    let o = Office::at(&b.data()).unwrap().with_room(|_| Some(1 << 40));
    o.put_clock_forward(120);
    let t = next(&o).unwrap();
    work(&o, &t);
    let j = o.queue(None, 0, 1).unwrap().remove(0);
    assert_eq!((j.state, j.tries), (State::Waiting, 1), "{}", j.error);
    assert_eq!(everything(&b.films()), was);
    assert_eq!(everything(&mount).iter().filter(|(p, _)| p.extension().is_some_and(|e| e == "mkv")).count(), 0);
    assert!(!t.work.exists());
    // With room it goes on.
    std::fs::remove_file(mount.join("filler")).unwrap();
    o.put_clock_forward(3600);
    work_all(&o);
    assert!(mount.join("Long Winter.mkv").exists(), "{:?}", o.queue(None, 0, 1));
}
