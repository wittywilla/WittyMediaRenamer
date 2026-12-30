//! The program is killed for real, by the system, in the middle of its work. Each time it goes on where it was, and
//! no original is ever lost.
mod common;

use std::path::Path;
use std::process::{Child, Command, Stdio};

use common::*;
use wmr_flow::{Flow, Office, Output, engine::run_dry};

/// Not a test: what the killed program does. It stops at the step it is told and waits there for its end.
#[test]
#[ignore = "run by the others"]
fn child() {
    let Ok(dir) = std::env::var("WMR_FLOW_TEST_DIR") else { return };
    let at = std::env::var("WMR_FLOW_TEST_STEP").unwrap_or_default();
    let dir = Path::new(&dir).to_path_buf();
    wmr_core::settings::use_data_dir(&dir.join("logs"));
    let mark = dir.join("reached");
    let o = Office::at(&dir.join("data")).unwrap().with_steps(move |s| {
        if s == at {
            std::fs::write(&mark, s).unwrap();
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
    });
    if std::env::var("WMR_FLOW_TEST_BACK").is_ok() {
        let h = o.held(false).unwrap().remove(0);
        o.put_back(h.id).unwrap();
        return;
    }
    let mut e = wmr_flow::Engine::with(o);
    run_dry(&mut e, true, |_| true).unwrap();
}

struct Killed(Child);
impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(b: &Bench, step: &str, back: bool) -> Killed {
    let _ = std::fs::remove_file(b.dir.path().join("reached"));
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args(["--exact", "child", "--ignored"]).env("WMR_FLOW_TEST_DIR", b.dir.path()).env("WMR_FLOW_TEST_STEP", step);
    if back {
        c.env("WMR_FLOW_TEST_BACK", "1");
    }
    Killed(c.stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap())
}

/// The original, byte for byte, is somewhere, and no file under a plain name is a half one.
fn nothing_lost(b: &Bench, original: &str, whole: &[&str], when: &str) {
    let all = everything(&b.films());
    assert!(all.iter().any(|(_, f)| f == original), "{when}: the original is gone. {all:#?}");
    for (p, f) in &all {
        let hidden =
            p.strip_prefix(b.films()).unwrap().components().any(|c| c.as_os_str().to_string_lossy().starts_with('.'));
        if hidden || f == original || whole.contains(&f.as_str()) {
            continue;
        }
        let h = wmr_flow::health::look(p, wmr_flow::health::Depth::Full, &false.into(), &mut |_| {}).unwrap();
        assert!(h.good(), "{when}: {} is a half file", p.display());
    }
}

#[cfg(unix)]
/// FFmpegs that work in this test's own folder.
fn working(b: &Bench) -> usize {
    let out = Command::new("ps").args(["-axww", "-o", "command="]).output().unwrap().stdout;
    let films = b.films().to_string_lossy().into_owned();
    String::from_utf8_lossy(&out).lines().filter(|l| l.contains("ffmpeg") && l.contains(&films)).count()
}

fn finish(b: &Bench) -> Office {
    let o = Office::at(&b.data()).unwrap();
    o.recover().unwrap();
    work_all(&o);
    o
}

#[cfg(unix)]
#[test]
fn killed_while_converting() {
    let b = Bench::new();
    let film = b.films().join("Amber Coast.mp4");
    clip(&film, 40, &[]);
    let print = everything(&b.films())[0].1.clone();
    drop(b.office(Output::Replace { days: 7 }, flow(vec![hevc()])));
    for n in 1..=2 {
        let c = start(&b, "", false);
        until(40, "the conversion", || {
            std::fs::read_dir(b.films()).unwrap().flatten().any(|e| {
                e.file_name().to_string_lossy().starts_with(".wmr-work-")
                    && std::fs::read_dir(e.path()).is_ok_and(|d| d.flatten().count() > 0)
            })
        });
        drop(c);
        nothing_lost(&b, &print, &[], "while converting");
        assert!(film.exists());
        let o = Office::at(&b.data()).unwrap();
        assert_eq!(o.counts().unwrap().running, 1, "it was running when it was killed");
        assert_eq!(working(&b), 1, "FFmpeg goes on by itself");
        assert_eq!(o.recover().unwrap(), 1);
        until(5, "the end of the FFmpeg that was left", || working(&b) == 0);
        let q = o.queue(None, 0, 9).unwrap().remove(0);
        assert_eq!((o.counts().unwrap().waiting, q.tries), (1, 0), "kill {n}");
        let c = Office::at(&b.data()).unwrap();
        assert_eq!(c.recover().unwrap(), 0);
    }
    let o = finish(&b);
    assert_eq!(o.counts().unwrap(), Default::default());
    assert!(b.films().join("Amber Coast.mkv").exists());
    nothing_lost(&b, &print, &[], "at the end");
    assert_eq!(everything(&b.films()).len(), 3);
}

#[test]
fn killed_at_each_step_of_putting_in_place() {
    std::thread::scope(|s| {
        for step in ["planned", "original-held", "result-placed", "written-down"] {
            s.spawn(move || {
                let b = Bench::new();
                clip(&b.films().join("Amber Coast.mp4"), 4, &[]);
                let print = everything(&b.films())[0].1.clone();
                drop(b.office(Output::Replace { days: 7 }, flow(vec![hevc()])));
                let c = start(&b, step, false);
                until(50, step, || b.dir.path().join("reached").exists());
                drop(c);
                nothing_lost(&b, &print, &[], step);
                // A name that was claimed just as the power went.
                let new = b.films().join("Amber Coast.mkv");
                if step == "original-held" {
                    std::fs::write(&new, "").unwrap();
                }
                let o = finish(&b);
                nothing_lost(&b, &print, &[], step);
                assert_eq!(o.counts().unwrap(), Default::default(), "{step}");
                assert!(new.exists() && !b.films().join("Amber Coast.mp4").exists(), "{step}");
                let h = o.held(false).unwrap();
                assert_eq!((h.len(), h[0].print.as_str()), (1, print.as_str()), "{step}");
                assert_eq!(o.history("", 0, 9).unwrap().len(), 1, "{step}: written down once");
                // The new one, the original, and the note beside it.
                assert_eq!(everything(&b.films()).len(), 3, "{step}: {:#?}", everything(&b.films()));
                assert_eq!(look(&o), 0, "{step}: it would be converted again");
            });
        }
    });
}

#[test]
fn killed_while_an_original_goes_back() {
    let b = Bench::new();
    let film = b.films().join("Amber Coast.mp4");
    clip(&film, 3, &[]);
    let print = everything(&b.films())[0].1.clone();
    let o = b.office(Output::Replace { days: 7 }, Flow { ..to_mkv() });
    look(&o);
    work_all(&o);
    drop(o);
    let c = start(&b, "converted-aside", true);
    until(30, "the step", || b.dir.path().join("reached").exists());
    drop(c);
    nothing_lost(&b, &print, &[], "going back");
    assert!(!film.exists());
    let o = finish(&b);
    assert!(film.exists() && o.held(false).unwrap().is_empty());
    nothing_lost(&b, &print, &[], "gone back");
}

#[test]
fn a_file_that_ends_the_program_is_given_up() {
    let b = Bench::new();
    clip(&b.films().join("Amber Coast.mp4"), 3, &[]);
    let was = everything(&b.films());
    let o = b.office(Output::Replace { days: 7 }, flow(vec![hevc()]));
    look(&o);
    for _ in 0..3 {
        // An office that is dropped with a job on its hands is as good as one that was killed.
        let one = Office::at(&b.data()).unwrap();
        next(&one).expect("the job");
        drop(one);
        assert_eq!(o.recover().unwrap(), 1);
    }
    let j = o.queue(None, 0, 9).unwrap().remove(0);
    assert!(j.state == wmr_flow::office::State::Failed && j.error.contains("ended 3 times"), "{j:?}");
    assert_eq!(everything(&b.films()), was);
}
