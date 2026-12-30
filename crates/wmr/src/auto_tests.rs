//! The page for automatic conversion, with real files and FFmpeg. The queue lies in a folder of the test's own.

use std::path::Path;

use eframe::egui::{Key, Modifiers, vec2};
use egui_kittest::kittest::Queryable;
use wmr_flow::office::State;
use wmr_flow::{Flow, Office, Running, flow};

use crate::app::Tab;
use crate::auto::{Place, Sums};
use crate::tests::{H, app, harness, put, shot, until};

const FILMS: [&str; 14] = [
    "Nosferatu (1922)", "The General (1926)", "A Trip to the Moon (1902)", "Metropolis (1927)", "Safety Last! (1923)", "The Kid (1921)", "Sherlock Jr. (1924)",
    "The Phantom of the Opera (1925)", "The Lost World (1925)", "Häxan (1922)", "The Cabinet of Dr. Caligari (1920)", "Night of the Living Dead (1968)", "Sintel (2010)", "Big Buck Bunny (2008)",
];

fn films(d: &Path, n: usize) -> bool {
    let Some(ff) = wmr_core::tools::find("ffmpeg") else { return false };
    std::fs::create_dir_all(d).unwrap();
    for (i, f) in FILMS.iter().take(n).enumerate() {
        let src = format!("testsrc2=s=320x180:r=24:d={}", 2.0 + i as f32 / 4.0);
        let ok = std::process::Command::new(&ff).args(["-v", "error", "-f", "lavfi", "-i", &src, "-an", "-c:v", "mpeg4", "-q:v", "2"]).arg(d.join(format!("{f}.avi"))).status().unwrap();
        assert!(ok.success());
    }
    true
}

/// The page, with an empty queue in a folder that is only for it.
fn page(d: &Path, small: bool, light: bool) -> H {
    put(d, &["list/The Gold Rush (1925).mkv"]);
    let mut h = harness(if small { vec2(900.0, 560.0) } else { vec2(1280.0, 800.0) }, light, vec![d.join("list")]);
    let a = app(&mut h);
    a.auto.with(Office::at(&d.join("queue")).unwrap());
    a.tab = Tab::Auto;
    read(&mut h);
    h
}

fn read(h: &mut H) {
    h.step();
    until(h, "read", |a| a.auto.fresh());
}

fn go(h: &mut H, p: Place) {
    app(h).auto.place = p;
    h.step();
    read(h);
}

fn ready(id: &str) -> Flow {
    Flow { on: true, ..flow::ready().into_iter().find(|f| f.id == format!("ready-{id}")).unwrap() }
}

fn press(h: &mut H, k: Key) {
    h.key_press_modifiers(Modifiers::NONE, k);
    h.step();
    h.step();
}

/// From nothing to a converted file: a flow, a folder, the queue, its turn, and what it came to.
#[test]
fn converts_by_itself() {
    let d = tempfile::tempdir().unwrap();
    let vault = d.path().join("Movies");
    if !films(&vault, 6) {
        return;
    }
    let was = std::fs::read(vault.join("Nosferatu (1922).avi")).unwrap();
    let mut h = page(d.path(), false, false);
    shot(&mut h, "auto-first");
    go(&mut h, Place::Queue);
    h.get_by_label("See the recipes");
    shot(&mut h, "auto-begin");
    app(&mut h).auto.office().unwrap().set_running(Running::No).unwrap();
    h.get_by_label("See the recipes").click();
    h.step();
    read(&mut h);
    shot(&mut h, "auto-flows-begin");
    h.get_by_label("Edit Fix old formats").click();
    h.step();
    read(&mut h);
    assert!(!app(&mut h).auto.seen.flows[0].on, "off until a person turns it on");
    // Space turns it on, and nothing of the list of files that isn't in sight is touched.
    press(&mut h, Key::Space);
    read(&mut h);
    let a = app(&mut h);
    assert!(a.auto.seen.flows[0].on);
    a.auto.place = Place::Folders;
    a.auto.watch(&vault);
    // Files that lie still are taken after this.
    let id = a.auto.seen.folders[0].id.clone();
    let mut f = a.auto.seen.folders[0].clone();
    f.settle = 0;
    a.auto.change(|o| o.set_folders(&[f])).unwrap();
    until(&mut h, "all are in the queue", |a| a.auto.seen.view.counts.waiting == 6);
    assert_eq!(app(&mut h).auto.chosen(), Some(id.as_str()));

    go(&mut h, Place::Queue);
    press(&mut h, Key::ArrowDown);
    press(&mut h, Key::ArrowDown);
    let second = app(&mut h).auto.job().unwrap().clone();
    assert_eq!(second.id, app(&mut h).auto.seen.queue[1].id);
    h.get_by_label("Do this one next").click();
    h.step();
    read(&mut h);
    assert_eq!(app(&mut h).auto.seen.queue[0].id, second.id);
    // Delete takes it off the queue. The file stays, and so does the list of files.
    press(&mut h, Key::Delete);
    read(&mut h);
    until(&mut h, "one fewer", |a| a.auto.seen.view.counts.waiting == 5);
    assert!(second.path.exists());
    assert_eq!(app(&mut h).rows.len(), 1);
    assert!(app(&mut h).auto.job().is_some_and(|j| j.id != second.id), "the next one is chosen");

    app(&mut h).auto.change(|o| o.set_running(Running::Yes));
    until(&mut h, "something was made", |a| a.auto.seen.view.counts.waiting < 5 && a.auto.seen.view.counts.running == 0 || a.auto.seen.view.counts.waiting == 0);
    until(&mut h, "all are done", |a| a.auto.seen.view.counts.waiting + a.auto.seen.view.counts.running == 0);
    assert_eq!(app(&mut h).auto.seen.view.counts.failed, 0);
    go(&mut h, Place::Figures);
    let a = app(&mut h);
    let o = a.auto.office().unwrap();
    assert_eq!(o.figures().unwrap().all.converted + o.figures().unwrap().all.not_kept, 5);
    let l = o.history("", 0, 1).unwrap().remove(0);
    a.auto.choose(l.id.to_string());
    h.step();
    h.step();
    shot(&mut h, "auto-done");
    assert_eq!(std::fs::read(vault.join("Nosferatu (1922).avi")).unwrap(), was, "originals stay");
}

/// Every place of the page in one layout, large and small, with a flow and a file chosen.
#[test]
fn pages_of_automatic() {
    for (small, light) in [(false, false), (true, false), (false, true)] {
        let d = tempfile::tempdir().unwrap();
        let vault = d.path().join("Movies");
        if !films(&vault, FILMS.len()) {
            return;
        }
        std::fs::write(vault.join("Charade (1963).mkv"), vec![7; 5000]).unwrap();
        let mut h = page(d.path(), small, light);
        let a = app(&mut h);
        a.auto.change(|o| {
            o.set_running(Running::No)?;
            o.set_flows(&[ready("smaller"), ready("old"), ready("container"), Flow { on: false, ..ready("languages") }])
        });
        a.auto.watch(&vault);
        let mut f = a.auto.seen.folders[0].clone();
        f.settle = 0;
        a.auto.change(|o| o.set_folders(&[f]));
        until(&mut h, "in the queue", |a| a.auto.seen.view.counts.waiting >= FILMS.len() as u64);
        let tag = match (small, light) {
            (true, _) => "small",
            (_, true) => "light",
            _ => "dark",
        };
        for (p, name) in [(Place::Recipes, "recipes"), (Place::Queue, "queue"), (Place::Flows, "flows"), (Place::Folders, "folders"), (Place::Health, "health"), (Place::Figures, "figures"), (Place::Options, "options")] {
            go(&mut h, p);
            let a = app(&mut h);
            let first = match p {
                Place::Queue => Some(a.auto.seen.queue[2].id.to_string()),
                Place::Flows => Some(a.auto.seen.flows[0].id.clone()),
                Place::Folders => Some(a.auto.seen.folders[0].id.clone()),
                _ => None,
            };
            first.into_iter().for_each(|f| a.auto.choose(f));
            h.step();
            read(&mut h);
            h.step();
            shot(&mut h, &format!("auto-{name}-{tag}"));
            assert!(app(&mut h).auto.flows.is_empty() && app(&mut h).auto.folders.is_empty(), "looking at something doesn't change it: {name}");
        }
    }
}

/// An original that made room is held, listed, and can be put back.
#[test]
fn an_original_comes_back() {
    let d = tempfile::tempdir().unwrap();
    let vault = d.path().join("Movies");
    if !films(&vault, 1) {
        return;
    }
    let film = vault.join("Nosferatu (1922).avi");
    let was = std::fs::read(&film).unwrap();
    let mut h = page(d.path(), false, false);
    let a = app(&mut h);
    a.auto.change(|o| o.set_flows(&[ready("old")]));
    let mut f = wmr_flow::Folder::new(&vault);
    (f.settle, f.output) = (0, wmr_flow::Output::Replace { days: 7 });
    a.auto.change(|o| o.set_folders(&[f]));
    a.auto.place = Place::Figures;
    a.auto.show_sums(Sums::Held);
    until(&mut h, "held", |a| a.auto.office().unwrap().held(false).is_ok_and(|h| h.len() == 1) && a.auto.seen.view.counts.running == 0);
    assert!(!film.exists());
    let id = app(&mut h).auto.office().unwrap().held(false).unwrap()[0].id;
    app(&mut h).auto.choose(id.to_string());
    until(&mut h, "listed", |a| a.auto.fresh());
    read(&mut h);
    h.step();
    shot(&mut h, "auto-held");
    h.get_by_label("Put the old one back").click();
    h.step();
    // An empty file holds the name for a moment, until the original is moved over it.
    until(&mut h, "back", |_| std::fs::metadata(&film).is_ok_and(|m| m.len() > 0));
    assert_eq!(std::fs::read(&film).unwrap(), was);
}

/// Encoder options of someone else's flow run only after a person agreed.
#[test]
fn asks_about_options() {
    let d = tempfile::tempdir().unwrap();
    let mut h = page(d.path(), false, false);
    let mut f = Flow::new("From someone else");
    f.act = vec![flow::Do::OwnOptions { options: ["-c:v", "libx265"].map(String::from).to_vec(), to: flow::Wrap::Mkv }];
    let p = d.path().join("flows.json");
    std::fs::write(&p, flow::export(&[f])).unwrap();
    go(&mut h, Place::Flows);
    app(&mut h).auto.import(&p);
    read(&mut h);
    press(&mut h, Key::Space);
    read(&mut h);
    assert!(!app(&mut h).auto.seen.flows[0].on);
    shot(&mut h, "auto-options");
    h.get_by_label("I know these options, use them").click();
    h.step();
    read(&mut h);
    press(&mut h, Key::Space);
    read(&mut h);
    assert!(app(&mut h).auto.seen.flows[0].on);
}

/// 50,000 files wait: only those in sight are read and drawn.
#[test]
#[ignore = "takes a while: measures"]
fn long_queue_is_fast() {
    let d = tempfile::tempdir().unwrap();
    if !films(&d.path().join("Movies"), 1) {
        return;
    }
    let mut h = page(d.path(), false, false);
    let a = app(&mut h);
    a.auto.change(|o| {
        o.set_running(Running::No)?;
        o.set_flows(&[ready("old")])
    });
    a.auto.watch(&d.path().join("Movies"));
    let mut f = a.auto.seen.folders[0].clone();
    f.settle = 0;
    a.auto.change(|o| o.set_folders(&[f]));
    until(&mut h, "one waits", |a| a.auto.seen.view.counts.waiting == 1);
    // The same line many times over, by SQLite's own program.
    let cols = "folder,size,modified,print,facts,flow,flow_name,recipe,why,hands,expected,worst,priority,added";
    let sql = format!("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<49999) INSERT INTO jobs(path,{cols}) SELECT path||i,{cols} FROM jobs,n;");
    let ok = std::process::Command::new("sqlite3").arg(d.path().join("queue/conversions.sqlite")).arg(sql).status().unwrap();
    assert!(ok.success());
    app(&mut h).auto.change(|o| o.set_running(Running::No));
    until(&mut h, "many wait", |a| a.auto.seen.view.counts.waiting == 50_000);
    h.step();
    let n = app(&mut h).auto.seen.view.counts.waiting;
    let mut worst = std::time::Duration::ZERO;
    for _ in 0..60 {
        let t = std::time::Instant::now();
        h.step();
        worst = worst.max(t.elapsed());
    }
    println!("{n} waiting: {worst:?} at worst");
    assert!(app(&mut h).auto.seen.queue.len() <= 600 && State::Waiting == app(&mut h).auto.seen.queue[0].state);
}
