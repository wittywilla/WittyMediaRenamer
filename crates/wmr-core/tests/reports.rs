//! What is left to read after something went wrong.
mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use common::again;
use wmr_core::log;
use wmr_core::settings::Settings;

const KEY: &str = "k3y/With+Signs&0123456789";
const PASSWORD: &str = "pass word öf a server";

fn settings() -> Settings {
    let mut st = Settings {
        tmdb_key: KEY.into(),
        log_dir: std::env::var("WMR_LOGS").unwrap_or_default(),
        ..Settings::default()
    };
    st.sites.push(wmr_core::netfs::Site { password: PASSWORD.into(), ..Default::default() });
    st
}

/// Does nothing when the tests run as usual.
#[test]
fn child() {
    let Ok(role) = std::env::var("WMR_ROLE") else { return };
    let say = |s: &str| fs::write(std::env::var_os("WMR_SAY").unwrap(), s).unwrap();
    let secret = || format!("asked https://x.test/?key={}&u={KEY} as {PASSWORD}", wmr_core::net::enc(KEY));
    match role.as_str() {
        "worker" => {
            log::start(&settings());
            log::catch_crashes();
            log::doing("renaming 12 files");
            log::info(&secret());
            let all: Vec<_> = (0..8)
                .map(|i| {
                    std::thread::Builder::new()
                        .name(format!("worker {i}"))
                        .spawn(move || panic!("worker {i} fell: {}", secret()))
                        .unwrap()
                })
                .collect();
            assert!(all.into_iter().all(|t| t.join().is_err()));
            log::info("carried on with a name\n[2031-01-01 00:00:00.000 +00:00] ERROR forged\r[too]");
            log::problem(
                "one\n[2031] INFO  forged",
                "two\n[2031] forged",
                "three\n[2031] forged",
                "four\n[2031] forged",
            );
        }
        "main" => {
            log::start(&settings());
            log::catch_crashes();
            // Out of reach of the test's own net.
            let v: Vec<u8> = Vec::new();
            let i = std::hint::black_box(7);
            let _ = v[i];
        }
        "folder" => say(&log::start(&settings()).unwrap_or_default()),
        "begin" => {
            log::start(&settings());
            let bad = log::begin();
            say(&bad.to_string());
            if std::env::var_os("WMR_STAY").is_some() {
                std::thread::sleep(Duration::from_secs(60));
            }
            log::end();
        }
        r => panic!("no role {r}"),
    }
}

fn crashes(d: &Path) -> Vec<String> {
    let all = fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path());
    all.filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("crash-"))
        .map(|p| fs::read_to_string(p).unwrap())
        .collect()
}

fn clean(t: &str) {
    for k in [KEY, PASSWORD, &wmr_core::net::enc(KEY)] {
        assert!(!t.contains(k), "a key is in it: {t}");
    }
}

fn run(role: &str, data: &Path, more: &[(&str, &Path)]) -> bool {
    again(role, data, more).output().unwrap().status.success()
}

#[test]
fn threads_that_crash_leave_a_report_each() {
    let t = tempfile::tempdir().unwrap();
    assert!(run("worker", t.path(), &[]));
    let all = crashes(&t.path().join("logs"));
    assert_eq!(all.len(), 8);
    for r in &all {
        clean(r);
        for want in [
            "== What happened ==",
            "== Are my files safe? ==",
            "== What to do ==",
            "It was busy with: renaming 12 files",
            "== Technical details ==",
            "Error:    worker ",
            "reports.rs:",
            "Thread:   worker ",
            "-- Backtrace --",
            "[key hidden]",
        ] {
            assert!(r.contains(want), "{want} is missing: {r}");
        }
        assert!(r.find("== What happened ==") < r.find("== Technical details =="));
    }
    let l = fs::read_to_string(t.path().join("logs/WittyMediaRenamer.log")).unwrap();
    clean(&l);
    assert_eq!(l.matches("Part of the program crashed").count(), 8);
    assert!(l.contains("What it means:") && l.contains("carried on"));
    // Entries can't be made up by a name with a line break in it.
    assert_eq!(l.matches("forged").count(), 5);
    assert!(!l.contains('\r') && !l.lines().any(|l| l.starts_with("[2031")), "{l}");
}

#[test]
fn a_crash_of_the_main_part_leaves_a_report() {
    let t = tempfile::tempdir().unwrap();
    assert!(!run("main", t.path(), &[]));
    let all = crashes(&t.path().join("logs"));
    assert_eq!(all.len(), 1);
    assert!(all[0].contains("index out of bounds") && all[0].contains("nothing in particular"), "{}", all[0]);
}

#[test]
fn a_log_folder_that_isnt_there() {
    let t = tempfile::tempdir().unwrap();
    let (data, mine, say) = (t.path().join("data"), t.path().join("mine"), t.path().join("say"));
    let ask = |logs: &Path| {
        assert!(run("folder", &data, &[("WMR_LOGS", logs), ("WMR_SAY", &say)]));
        fs::read_to_string(&say).unwrap()
    };
    let why = ask(&mine);
    assert!(why.contains("can't be found") && why.contains(&data.join("logs").display().to_string()), "{why}");
    assert!(!mine.exists());
    assert!(
        fs::read_to_string(data.join("logs/WittyMediaRenamer.log"))
            .unwrap()
            .contains("The chosen log folder isn't available")
    );
    // A crash is told of there, too.
    assert!(run("worker", &data, &[("WMR_LOGS", &mine)]));
    assert_eq!(crashes(&data.join("logs")).len(), 8);
    fs::create_dir(&mine).unwrap();
    assert_eq!(ask(&mine), "");
    assert!(run("worker", &data, &[("WMR_LOGS", &mine)]));
    assert_eq!(crashes(&mine).len(), 8);
}

#[test]
fn a_run_that_ended_badly_is_noticed() {
    let t = tempfile::tempdir().unwrap();
    let (data, say) = (t.path().join("data"), t.path().join("say"));
    let ask = || {
        assert!(run("begin", &data, &[("WMR_SAY", &say)]));
        fs::read_to_string(&say).unwrap()
    };
    let stay = |say: &PathBuf| {
        let mut c: Command = again("begin", &data, &[("WMR_SAY", say), ("WMR_STAY", Path::new("1"))]);
        let c = c.spawn().unwrap();
        while fs::read_to_string(say).unwrap_or_default().is_empty() {
            std::thread::sleep(Duration::from_millis(5));
        }
        c
    };
    assert_eq!(ask(), "false");
    assert_eq!(ask(), "false");
    let other = t.path().join("other");
    let mut c = stay(&other);
    // Still open isn't ended badly, and closing the second doesn't hide the end of the first.
    assert_eq!(ask(), "false");
    c.kill().unwrap();
    c.wait().unwrap();
    assert_eq!(ask(), "true");
    assert_eq!(ask(), "false");
    assert!(fs::read_to_string(data.join("logs/WittyMediaRenamer.log")).unwrap().contains("didn't close properly"));
}
