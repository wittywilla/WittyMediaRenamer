//! Links and files that somebody put where the engine works, a queue that was begun anew, and originals all the same.
#![cfg(unix)]
mod common;

use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::time::Duration;

use common::*;
use wmr_flow::hand::{Desk, End, Outcome, Product};
use wmr_flow::health::Depth;
use wmr_flow::{Flow, Folder, Keep, Office, Output, Rules};

const DAY: i64 = 86_400;
const KEEP: Output = Output::Replace { days: 1 };

/// Ends the test when the work doesn't end by itself.
fn work_soon(o: Office) -> Office {
    let (tell, told) = channel();
    std::thread::spawn(move || {
        work_all(&o);
        let _ = tell.send(o);
    });
    told.recv_timeout(Duration::from_secs(40)).expect("it never ends")
}

/// The numbers of jobs begin again, and so could the names of holding folders. The same goes for two computers.
#[test]
fn a_queue_begun_anew_takes_no_held_original() {
    let b = Bench::new();
    let (one, two) = (b.films().join("Season 1/Episode 1.mp4"), b.films().join("Season 2/Episode 1.mp4"));
    for (p, s) in [(&one, 4), (&two, 5)] {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        if s == 4 {
            clip(p, s, &[]);
        }
    }
    let first = std::fs::read(&one).unwrap();
    let o = b.office(KEEP, to_mkv());
    look(&o);
    work_all(&o);
    let a = o.held(false).unwrap().remove(0);
    drop(o);
    // Its converted file is lost, so what is held is the only copy.
    std::fs::remove_file(one.with_extension("mkv")).unwrap();
    std::fs::rename(b.data(), b.dir.path().join("old data")).unwrap();
    clip(&two, 5, &[]);
    let o = b.office(KEEP, to_mkv());
    look(&o);
    work_all(&o);
    let h = o.held(false).unwrap().remove(0);
    assert!(h.held != a.held && !two.exists(), "{h:?}");
    o.put_clock_forward(3 * DAY);
    o.clear_held().unwrap();
    assert!(!h.held.exists());
    assert_eq!(std::fs::read(&a.held).expect("the first original"), first);
}

#[test]
fn links_in_the_holding_and_working_folders_lead_nowhere() {
    for case in 0..2 {
        let b = Bench::new();
        let film = b.films().join("Lantern Hill.mp4");
        clip(&film, 4, &[]);
        let was = std::fs::read(&film).unwrap();
        let outside = b.dir.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("mine.txt"), "mine").unwrap();
        let o = b.office(KEEP, to_mkv());
        look(&o);
        let t = next(&o).unwrap();
        symlink(&outside, if case == 0 { b.films().join(".wmr-held") } else { t.work.clone() }).unwrap();
        work(&o, &t);
        assert_eq!(std::fs::read_to_string(outside.join("mine.txt")).unwrap(), "mine", "{case}");
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 1, "{case}: something was written outside");
        let safe = [Some(film.clone()), o.held(false).unwrap().first().map(|h| h.held.clone())];
        assert!(safe.iter().flatten().any(|p| std::fs::read(p).is_ok_and(|f| f == was)), "{case}");
    }
}

/// A link that leads nowhere has the name of the result.
#[test]
fn a_broken_link_doesnt_hold_it_up() {
    let b = Bench::new();
    let film = b.films().join("Lantern Hill.mp4");
    clip(&film, 4, &[]);
    symlink("nowhere", film.with_extension("mkv")).unwrap();
    let o = b.office(KEEP, to_mkv());
    look(&o);
    let o = work_soon(o);
    assert_eq!(o.counts().unwrap(), Default::default());
    assert!(b.films().join("Lantern Hill (converted).mkv").exists());
    assert_eq!(o.held(false).unwrap().len(), 1);
}

/// It begins as a copy without a look at the result, and is to replace the original once it is done.
#[test]
fn what_replaces_is_looked_at_whatever_was_said_first() {
    let b = Bench::new();
    let film = b.films().join("Lantern Hill.mp4");
    clip(&film, 20, &[]);
    let o = b.office(Output::Beside, Flow { keep: Keep { check: Depth::None, ..Keep::default() }, ..to_mkv() });
    look(&o);
    let t = next(&o).unwrap();
    std::fs::create_dir_all(&t.work).unwrap();
    let made = t.work.join("result.mkv");
    clip(&made, 20, &["-metadata", "title=x"]);
    let mut bytes = std::fs::read(&made).unwrap();
    let (n, from) = (bytes.len(), bytes.len() / 8);
    bytes[from..n / 8 * 7].fill(0x55);
    std::fs::write(&made, bytes).unwrap();
    o.set_folders(&[Folder { id: "films".into(), output: KEEP, ..Folder::new(&b.films()) }]).unwrap();
    let after = Some(wmr_flow::health::Health::default());
    let product = Product { file: Some(made), after, ..Product::default() };
    let _ = o.hand_in(&Outcome { lease: t.lease, worker: o.id.clone(), seconds: 1.0, end: End::Made { product } });
    assert!(film.exists() && o.held(false).unwrap().is_empty(), "{:?}", o.history("", 0, 1));
}

#[test]
fn only_the_held_original_itself_is_ever_cleared() {
    for case in 0..2 {
        let b = Bench::new();
        let film = b.films().join("Lantern Hill.mp4");
        clip(&film, 4, &[]);
        let was = std::fs::read(&film).unwrap();
        let o = b.office(KEEP, to_mkv());
        look(&o);
        work_all(&o);
        let h = o.held(false).unwrap().remove(0);
        let dir = h.held.parent().unwrap().to_path_buf();
        let kept = if case == 0 {
            // Its folder is a link now, to one with another film of that name.
            let other = b.dir.path().join("other");
            std::fs::create_dir_all(&other).unwrap();
            std::fs::write(other.join("Lantern Hill.mp4"), "another").unwrap();
            std::fs::rename(&dir, b.dir.path().join("away")).unwrap();
            symlink(&other, &dir).unwrap();
            other.join("Lantern Hill.mp4")
        } else {
            // What should stand in for it is only a link to it.
            std::fs::remove_file(&h.result).unwrap();
            symlink(&h.held, &h.result).unwrap();
            h.held.clone()
        };
        o.put_clock_forward(3 * DAY);
        o.clear_held().unwrap();
        let left = std::fs::read(&kept).expect("the file");
        assert!(if case == 0 { left == b"another" } else { left == was }, "{case}");
    }
}

#[test]
fn results_wait_for_their_drive_and_stay_in_their_folder() {
    let b = Bench::new();
    let show = b.films().join("Show/Season 1");
    std::fs::create_dir_all(&show).unwrap();
    clip(&show.join("Episode 1.mp4"), 4, &[]);
    let base: PathBuf = std::fs::canonicalize(b.dir.path()).unwrap();
    let away = base.join("drive/small");
    let o = b.office(Output::Into { folder: away.clone() }, to_mkv());
    look(&o);
    assert!(next(&o).is_none() && !base.join("drive").exists());
    std::fs::create_dir_all(&away).unwrap();
    let outside = base.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    symlink(&outside, away.join("Show")).unwrap();
    o.set_rules(&Rules { keep_free: 0.0, tries: 1, ..Rules::default() }).unwrap();
    o.put_clock_forward(120);
    let t = next(&o).unwrap();
    work(&o, &t);
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0, "a folder was made outside");
    assert!(show.join("Episode 1.mp4").exists());
}
