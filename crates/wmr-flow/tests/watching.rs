//! Watched folders, and the engine that runs by itself.
mod common;

use std::io::Write;
use std::time::{Duration, Instant};

use common::*;
use wmr_flow::watch::Watch;
use wmr_flow::{Engine, Office, Output};

/// Rounds for so long, or until enough was found.
fn rounds(w: &mut Watch, o: &Office, seconds: f32, enough: usize) -> Vec<String> {
    let key = "k";
    let end = Instant::now() + Duration::from_secs_f32(seconds);
    let mut all = Vec::new();
    while Instant::now() < end && all.len() < enough {
        all.extend(w.round(o, key, &false.into()).into_iter().map(|(p, _)| wmr_flow::facts::name_of(&p)));
        std::thread::sleep(Duration::from_millis(100));
    }
    all
}

#[test]
fn waits_until_a_file_stopped_growing() {
    let b = Bench::new();
    let o = b.office(Output::Beside, to_mkv());
    let mut w = Watch::default();
    w.set(&o.folders().unwrap());
    assert!(rounds(&mut w, &o, 0.5, 1).is_empty());
    let state = &w.states()["films"];
    assert!(state.problem.is_none() && state.notices);

    // It comes in pieces for three seconds, each less than a second after the one before.
    let film = b.films().join("Slow River.mkv");
    let all_there = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut f = std::fs::File::create(&film).unwrap();
            for _ in 0..8 {
                f.write_all(&[7; 1000]).unwrap();
                f.sync_all().unwrap();
                std::thread::sleep(Duration::from_millis(400));
            }
            all_there.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        // Only the system's notice can find it: the next regular look is half an hour away.
        let found = rounds(&mut w, &o, 20.0, 1);
        assert!(all_there.load(std::sync::atomic::Ordering::SeqCst), "taken while it still grew");
        assert_eq!(found, ["Slow River.mkv"]);
    });
    assert_eq!(std::fs::metadata(&film).unwrap().len(), 8000);
    // Not media, hidden, or unfinished downloads.
    for n in ["a.txt", ".b.mkv", "c.mkv.part", "d.jpg"] {
        std::fs::write(b.films().join(n), "x").unwrap();
    }
    assert!(rounds(&mut w, &o, 2.5, 1).is_empty());
}

#[cfg(unix)]
#[test]
fn links_lead_nowhere_and_a_missing_folder_forgets_nothing() {
    let b = Bench::new();
    let outside = b.dir.path().join("private");
    std::fs::create_dir_all(&outside).unwrap();
    clip(&outside.join("Secret.mkv"), 1, &[]);
    clip(&b.films().join("Inside.mp4"), 1, &[]);
    std::os::unix::fs::symlink(&outside, b.films().join("way out")).unwrap();
    std::os::unix::fs::symlink(outside.join("Secret.mkv"), b.films().join("Link.mkv")).unwrap();
    std::os::unix::fs::symlink(b.films(), b.films().join("round and round")).unwrap();
    let o = b.office(Output::Beside, to_mkv());
    let was = everything(&outside);
    let mut e = Engine::with(o);
    wmr_flow::engine::run_dry(&mut e, true, |_| true).unwrap();
    let names: Vec<_> = e.office.history("", 0, 9).unwrap().iter().map(|l| wmr_flow::facts::name_of(&l.path)).collect();
    assert_eq!(names, ["Inside.mp4"]);
    assert_eq!(everything(&outside), was);

    let n = e.office.decisions("films", false, 0, 99).unwrap().len();
    let away = b.dir.path().join("away");
    std::fs::rename(b.films(), &away).unwrap();
    let mut w = Watch::default();
    w.set(&e.office.folders().unwrap());
    assert!(rounds(&mut w, &e.office, 0.5, 1).is_empty());
    assert!(w.states()["films"].problem.is_some());
    assert_eq!(e.office.decisions("films", false, 0, 99).unwrap().len(), n);
}

#[test]
fn runs_by_itself_and_two_at_once_share_the_work() {
    let b = Bench::new();
    for n in 0..6 {
        clip(&b.films().join(format!("Small Hours {n}.mp4")), 2, &["-metadata", &format!("title=n{n}")]);
    }
    let one = b.office(Output::Replace { days: 7 }, to_mkv());
    let two = Office::at(&b.data()).unwrap();
    std::thread::scope(|s| {
        for o in [one, two] {
            s.spawn(|| {
                let mut e = Engine::with(o);
                wmr_flow::engine::run_dry(&mut e, true, |_| true).unwrap();
            });
        }
    });
    let o = Office::at(&b.data()).unwrap();
    let h = o.history("", 0, 99).unwrap();
    assert_eq!((h.len(), h.iter().filter(|l| l.what == "converted").count()), (6, 6), "{h:#?}");
    let plain =
        std::fs::read_dir(b.films()).unwrap().flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.'));
    assert_eq!(plain.count(), 6);

    // One that arrives while it runs is found, done, and its result isn't taken for a new file.
    let mut e = Engine::with(o);
    e.start();
    until(10, "the first look", || e.view().folders.get("films").is_some_and(|f| f.last > 0));
    clip(&b.dir.path().join("new.mp4"), 2, &[]);
    std::fs::rename(b.dir.path().join("new.mp4"), b.films().join("Late Guest.mp4")).unwrap();
    until(30, "the new file", || b.films().join("Late Guest.mkv").exists() && e.view().counts == Default::default());
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(e.office.history("", 0, 99).unwrap().len(), 7);
    e.stop();
    assert!(!e.is_running());
}
