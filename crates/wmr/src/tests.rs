//! The window without a screen: used as a person would, and drawn to pictures.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Once};
use std::time::{Duration, Instant};

use eframe::egui::{Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use wmr_core::job::{self, Numbering};
use wmr_core::lookup::{Ep, Found, Order};
use wmr_core::metadata::Mode;
use wmr_core::model::Kind;
use wmr_core::settings::{self, Settings};
use wmr_panes::Preview;

use crate::app::{App, Stand, Tab};

fn data() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        settings::use_data_dir(&std::env::temp_dir().join(format!("wmr-window-{}", std::process::id())));
        // Nothing the window looks up by itself goes out to a real service.
        #[cfg(debug_assertions)]
        crate::results_tests::serve();
    });
}

pub type H = Harness<'static, Option<App>>;

pub fn harness(size: Vec2, light: bool, open: Vec<PathBuf>) -> H {
    data();
    // `WMR_LAYOUT=row` or `left`: every test of the window in that layout.
    let layout = std::env::var("WMR_LAYOUT").map_or_else(|_| Default::default(), |l| serde_json::from_value(l.into()).expect("a layout"));
    let st = Settings { metadata: Mode::None, light, layout, set_up: !open.is_empty(), tutorials: false, search_added: false, also_subtitles: false, ..Settings::default() };
    let mut h = Harness::builder().with_size(size).with_max_steps(8).build_ui_state(
        move |ui, app: &mut Option<App>| {
            let ctx = ui.ctx().clone();
            let app = app.get_or_insert_with(|| App::new(&ctx, st.clone(), open.clone(), Preview::new(None)));
            app.tick(&ctx);
            app.draw(ui);
        },
        None,
    );
    h.step();
    h
}

pub fn app(h: &mut H) -> &mut App {
    h.state_mut().as_mut().expect("made in the first step")
}

pub fn until(h: &mut H, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(app(h)) {
        assert!(t.elapsed() < Duration::from_secs(20), "never happened: {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.step();
    h.step();
}

pub fn planned(h: &mut H, n: usize) {
    until(h, "names worked out", move |a| a.rows.len() == n && a.rows.iter().all(|r| r.to.is_some()) && a.settled());
}

pub fn put(dir: &Path, names: &[&str]) {
    for n in names {
        let p = dir.join(n);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, n).unwrap();
    }
}

pub fn shot(h: &mut H, name: &str) {
    let dir = std::env::var_os("WMR_SHOTS").map(PathBuf::from);
    if let Some(d) = dir {
        h.render().expect("drawn").save(d.join(format!("{name}.png"))).unwrap();
    }
}

fn show() -> (Found, Vec<Order>) {
    let ep = |s, n, t: &str| Ep { id: format!("{s}-{n}"), season: s, number: n, title: t.into(), aired: "2019-10-04".into(), ..Ep::default() };
    let eps = vec![ep(1, 1, "Where Is It?"), ep(1, 2, "The Second: Part 1"), ep(1, 3, "Three"), ep(1, 4, "Four / Five"), ep(1, 5, "Five")];
    let mut other = eps.clone();
    other.reverse();
    other.iter_mut().zip(1..).for_each(|(e, n)| e.number = n);
    let found = Found { id: "7".into(), kind: Kind::Episode, title: "Harbour Lights".into(), year: Some(2019), score: 1.0, full: true, seasons: Some(1), overview: "A made-up show.".into(), ..Found::default() };
    let o = |key: &str, label: &str, region: &str, eps| Order { key: key.into(), label: label.into(), region: region.into(), eps };
    (found, vec![o("aired", "As aired", "", eps), o("jp", "Broadcast", "JP", other)])
}

pub fn match_all(a: &mut App) {
    let (f, orders) = show();
    a.orders.insert(job::show_key(&f), Arc::new(orders.clone()));
    for r in a.rows.iter_mut().filter(|r| r.name.contains("arbour")) {
        job::take(Arc::make_mut(&mut r.item), &f, &orders, &Numbering::default());
        r.cands = Arc::new(vec![f.clone(), Found { id: "8".into(), title: "Harbor Lights".into(), year: Some(1999), ..f.clone() }]);
    }
    a.plan();
}

pub const NAMES: &[&str] = &[
    "tv/harbour.lights.s01e01.1080p.web.x264-GRP.mkv",
    "tv/harbour.lights.s01e02.1080p.web.x264-GRP.mkv",
    "tv/harbour.lights.s01e02.1080p.web.x264-GRP.en.srt",
    "tv/Harbour Lights - 1x03.mkv",
    "tv/harbour lights 1x04 720p.mkv",
    "films/The.Glass.Orchard.2011.2160p.UHD.BluRay.x265.mkv",
    "films/Night Ferry (1987).avi",
    "roms/Star Courier (USA) (Rev 1).sfc",
    "music/03 - Paper Moon Radio.flac",
];

#[test]
fn renames_and_puts_back() {
    let d = tempfile::tempdir().unwrap();
    put(d.path(), NAMES);
    let mut h = harness(vec2(1240.0, 760.0), false, vec![d.path().to_path_buf()]);
    planned(&mut h, 8);
    match_all(app(&mut h));
    until(&mut h, "planned again", |a| a.counts.ready > 0 && a.settled() && a.rows.iter().any(|r| r.stand() == Stand::Ready));
    let a = app(&mut h);
    assert_eq!(a.counts.odd, 3, "{:?}", a.rows.iter().map(|r| (&r.shown, &r.odd)).collect::<Vec<_>>());
    // What is only guessed waits until it is asked for.
    let (n, g) = (app(&mut h).counts.ready, app(&mut h).counts.guessed);
    assert!(n > 0 && g > 0, "{n} {g}");
    h.get_by_label(&format!("Rename {n} files"));
    h.get_by_label("Change settings").click();
    (0..8).for_each(|_| h.step());
    h.get_by_label(&format!("Rename guessed names too ({g})")).click();
    h.step();
    h.get_by_label("Done").click();
    h.step();
    h.step();
    h.get_by_label(&format!("Rename {} files", n + g)).click();
    h.step();
    until(&mut h, "renamed", |a| a.rows.iter().filter(|r| r.stand() == Stand::Done).count() > 0 && !a.held_up());
    let two = app(&mut h).rows.iter().find(|r| r.item.name().contains("S01E02")).unwrap().item.path.clone();
    assert!(two.ends_with("Harbour Lights (2019) - S01E02 - The Second - Part 1.mkv"), "{two:?}");
    assert!(two.with_extension("en.srt").exists());
    assert_eq!(std::fs::read_to_string(&two).unwrap(), NAMES[1]);
    shot(&mut h, "done");
    h.query_all_by_label("Undo").last().unwrap().click();
    h.step();
    until(&mut h, "put back", |a| a.rows.iter().all(|r| r.stand() != Stand::Done) && !a.held_up());
    for n in NAMES {
        assert_eq!(std::fs::read_to_string(d.path().join(n)).unwrap(), *n);
    }
}

#[test]
fn odd_data_waits_for_a_person() {
    let d = tempfile::tempdir().unwrap();
    put(d.path(), &NAMES[..2]);
    let mut h = harness(vec2(1240.0, 760.0), false, vec![d.path().to_path_buf()]);
    planned(&mut h, 2);
    match_all(app(&mut h));
    let a = app(&mut h);
    let bad = Arc::new(vec![wmr_core::vet::Doubt { source: "TVmaze".into(), what: "The title has HTML in it".into(), value: "<script>alert(1)</script>".into() }]);
    a.rows.iter_mut().for_each(|r| r.doubts = bad.clone());
    a.pick(0, false, false);
    a.plan();
    until(&mut h, "held back", |a| a.counts.look == 2 && a.counts.ready == 0 && a.settled());
    shot(&mut h, "odd-data");
    // By title asks in the list too.
    h.query_all_by_label("Use it anyway").last().unwrap().click();
    h.step();
    until(&mut h, "let through", |a| a.settled() && a.counts.ready == 2);
}

#[test]
fn every_screen() {
    let d = tempfile::tempdir().unwrap();
    put(d.path(), NAMES);
    let many: Vec<String> = (1..400).map(|n| format!("anime/[Grp] Kaze no Machi - {n:03} [1080p].mkv")).collect();
    put(d.path(), &many.iter().map(String::as_str).collect::<Vec<_>>());
    for (size, light, tag) in [(vec2(1280.0, 800.0), false, "dark"), (vec2(1280.0, 800.0), true, "light"), (vec2(900.0, 560.0), false, "small")] {
        let mut h = harness(size, light, vec![d.path().to_path_buf()]);
        planned(&mut h, 407);
        match_all(app(&mut h));
        let a = app(&mut h);
        let i = a.rows.iter().position(|r| r.name.contains("e02")).unwrap();
        let (id, odd) = (a.rows[i].id, a.rows.iter().position(|r| r.name.contains("Night")).unwrap());
        a.rows[odd].why = Some("Choose which one it is".into());
        (a.sel, a.cursor) = ([id].into(), Some(id));
        a.sort = (crate::app::Sort::Kind, false);
        until(&mut h, "planned", |a| a.settled() && a.counts.odd > 0);
        for (t, name) in [(Tab::Rename, "rename"), (Tab::Subtitles, "subtitles"), (Tab::Chapters, "chapters"), (Tab::Convert, "convert"), (Tab::History, "history"), (Tab::Prefs, "prefs")] {
            app(&mut h).tab = t;
            h.step();
            h.step();
            shot(&mut h, &format!("{name}-{tag}"));
        }
        app(&mut h).tab = Tab::Rename;
        app(&mut h).network.open = true;
        h.step();
        h.step();
        shot(&mut h, &format!("network-{tag}"));
    }
    let mut h = harness(vec2(1280.0, 800.0), false, vec![]);
    h.step();
    shot(&mut h, "setup");
    let mut h = harness(vec2(1280.0, 800.0), false, vec![d.path().join("nothing")]);
    h.step();
    shot(&mut h, "empty");
    for (size, light, tag) in [(vec2(1280.0, 2900.0), false, "dark"), (vec2(900.0, 2900.0), true, "light")] {
        let mut h = harness(size, light, vec![d.path().join("nothing")]);
        h.step();
        h.get_by_label("Tell me more").click();
        h.step();
        h.step();
        shot(&mut h, &format!("learn-{tag}"));
        h.get_by_label("Back").click();
        h.step();
        h.step();
        h.get_by_label("Tell me more");
    }
    for (size, light, tag) in [(vec2(1280.0, 800.0), true, "light"), (vec2(900.0, 560.0), false, "small")] {
        for (tab, name) in [(Tab::Rename, "names"), (Tab::Subtitles, "subs"), (Tab::Chapters, "marks"), (Tab::Convert, "smaller")] {
            let mut h = harness(size, light, vec![d.path().join("nothing")]);
            app(&mut h).tab = tab;
            h.step();
            h.step();
            shot(&mut h, &format!("start-{name}-{tag}"));
        }
    }
}

/// The window comes before a conversion, takes out what is ticked, and only then converts.
#[test]
fn asks_before_converting() {
    let (Some(ff), true) = (wmr_core::tools::find("ffmpeg"), wmr_core::tools::find("ffprobe").is_some()) else { return };
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("a.srt"), "1\n00:00:00,100 --> 00:00:00,900\nHello\n").unwrap();
    for n in ["Glass Orchard (2011).mkv", "Night Ferry (1987).mkv"] {
        let a = "-v error -f lavfi -i testsrc=s=128x72:d=1 -i a.srt -map 0 -map 1 -map 1 -c:v mpeg4 -c:s copy -metadata:s:s:0 language=eng -metadata:s:s:1 language=jpn -metadata title=Test";
        assert!(std::process::Command::new(&ff).current_dir(d.path()).args(a.split(' ')).arg(n).status().unwrap().success());
    }
    std::fs::remove_file(d.path().join("a.srt")).unwrap();
    let mut h = harness(vec2(1240.0, 760.0), false, vec![d.path().to_path_buf()]);
    planned(&mut h, 2);
    let a = app(&mut h);
    a.tab = Tab::Convert;
    a.preset = a.presets.iter().position(|p| p.engine == wmr_core::convert::Engine::FFmpeg).unwrap();
    // The bar under the list is lower on this page: it settles in a second step.
    h.step();
    // It can't be pressed before it is known how small they get.
    until(&mut h, "measured", |a| a.rows.iter().all(|r| r.est.is_some()));
    h.step();
    h.step();
    h.get_by_label("Convert 2 files").click();
    h.step();
    until(&mut h, "looked inside", |a| a.settled() && a.inside.as_ref().is_some_and(|w| w.parts.len() == 2));
    shot(&mut h, "inside");
    assert!(app(&mut h).rows.iter().all(|r| r.conv.is_none()), "converted without asking");
    h.get_by_label("JA 2").click();
    h.step();
    h.step();
    h.get_by_label("Copy out 2 and convert").click();
    h.step();
    until(&mut h, "converted", |a| a.settled() && a.rows.iter().all(|r| r.conv == Some(Ok(1.0))));
    assert_eq!(app(&mut h).problems, Vec::<String>::new());
    assert!(d.path().join("Night Ferry (1987).en.srt").exists());
    assert!(!d.path().join("Night Ferry (1987).ja.srt").exists());
    shot(&mut h, "converted");
}

/// Names are changed in their window, one becomes the title, and "Save now" writes them without renaming.
#[test]
fn names_are_edited_and_saved() {
    use wmr_core::titles::{Names, Other, Service, Title};
    let d = tempfile::tempdir().unwrap();
    let film = d.path().join("Wind Town (2019).mkv");
    std::fs::write(&film, "x").unwrap();
    let mut h = harness(vec2(1240.0, 760.0), false, vec![film.clone()]);
    planned(&mut h, 1);
    let names = Names {
        titles: [("de", "Windstadt"), ("ja", "風の町"), ("ja-Latn", "Kaze no Machi")].map(|(l, t)| Title { lang: l.into(), text: t.into(), ..Title::default() }).to_vec(),
        services: [("tmdb", "Wind Town"), ("tvdb", "The Wind Town")].map(|(s, t)| Service { source: s.into(), id: "5".into(), title: t.into(), ..Service::default() }).to_vec(),
        others: vec![Other { title: "WT".into(), note: "Working title".into(), ..Other::default() }],
        ..Names::default()
    };
    let a = app(&mut h);
    a.rows[0].edit().found = Some(wmr_core::lookup::Found { title: "Wind Town".into(), names: Arc::new(names), ..Default::default() });
    a.pick(0, false, false);
    a.groups.more = true;
    h.step();
    h.step();
    h.get_by_label("Titles in other languages… (6)").click();
    h.step();
    until(&mut h, "names read", |a| a.names.as_ref().is_some_and(|w| w.ready));
    h.step();
    shot(&mut h, "names");
    h.get_by_label("Remove other name 1").click();
    // The window is centered again.
    (0..5).for_each(|_| h.step());
    h.get_by_label("Use TheTVDB").click();
    h.step();
    until(&mut h, "planned again", |a| a.settled());
    assert_eq!(app(&mut h).rows[0].item.info.title, "The Wind Town");
    assert!(film.exists());
    h.get_by_label("Titles in other languages… (5)").click();
    h.step();
    h.step();
    h.get_by_label("Save now").click();
    h.step();
    until(&mut h, "saved", |a| a.settled());
    let (n, _) = wmr_core::metadata::names_there(&film, &app(&mut h).rows[0].item.info);
    let n = n.unwrap();
    assert_eq!((n.titles.len(), n.services.len(), n.others.len()), (3, 2, 0));
    assert!(film.exists());
}

/// Clicks with ⌘ or Ctrl and Shift, and every key of the list.
#[test]
fn keyboard_and_mouse() {
    use eframe::egui::{self, Key, Modifiers as M};
    let d = tempfile::tempdir().unwrap();
    for n in ["Amber (2001).mkv", "Birch (2002).mkv", "Cedar (2003).mkv", "Clover (2004).mkv", "Dune Grass (2005).mkv", "Elm (2006).mkv"] {
        std::fs::write(d.path().join(n), n).unwrap();
    }
    let mut h = harness(vec2(1240.0, 1100.0), false, vec![d.path().to_path_buf()]);
    planned(&mut h, 6);
    app(&mut h).sort = (crate::app::Sort::Name, false);
    app(&mut h).dirty = true;
    h.step();
    h.step();
    let chosen = |h: &mut H| {
        let a = app(h);
        a.view.iter().map(|i| &a.rows[*i]).filter(|r| a.sel.contains(&r.id)).map(|r| r.name.chars().next().unwrap().to_string() + &r.name[1..2]).collect::<Vec<_>>().join(" ")
    };
    let click = |h: &mut H, n: usize, x: f32, m: M| {
        let name = ["Amber", "Birch", "Cedar", "Clover", "Dune", "Elm"][n];
        // A line of the list: in By title a film is a title of its own.
        use egui_kittest::kittest::NodeT;
        let line = |h: &H| h.query_all_by_label_contains(name).find(|n| matches!(n.accesskit_node().role(), egui::Role::ListItem | egui::Role::TreeItem)).unwrap().rect();
        let r = line(h);
        let tick = 15.0;
        let at = egui::pos2(r.left() + if x < 20.0 { tick } else { x }, r.center().y);
        h.hover_at(at);
        for pressed in [true, false] {
            h.event_modifiers(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: m }, m);
        }
        h.step();
        // Not a double click with the next one.
        for _ in 0..30 {
            h.step();
        }
    };
    let press = |h: &mut H, m: M, k: Key| {
        h.key_press_modifiers(m, k);
        h.step();
        h.step();
    };
    click(&mut h, 1, 200.0, M::NONE);
    assert_eq!(chosen(&mut h), "Bi");
    click(&mut h, 3, 200.0, M::COMMAND);
    assert_eq!(chosen(&mut h), "Bi Cl");
    click(&mut h, 5, 200.0, M::COMMAND | M::SHIFT);
    assert_eq!(chosen(&mut h), "Bi Cl Du El");
    click(&mut h, 4, 200.0, M::COMMAND);
    assert_eq!(chosen(&mut h), "Bi Cl El");
    click(&mut h, 0, 200.0, M::NONE);
    click(&mut h, 2, 200.0, M::SHIFT);
    assert_eq!(chosen(&mut h), "Am Bi Ce");
    // Shift again starts from the same place.
    click(&mut h, 1, 200.0, M::SHIFT);
    assert_eq!(chosen(&mut h), "Am Bi");
    // Ticks: one, then with Shift all up to another.
    click(&mut h, 5, 15.0, M::NONE);
    click(&mut h, 3, 15.0, M::SHIFT);
    let ticks = |h: &mut H| { let a = app(h); a.view.iter().map(|i| if a.rows[*i].item.picked { 'x' } else { '-' }).collect::<String>() };
    assert_eq!(ticks(&mut h), "xxx---");

    press(&mut h, M::NONE, Key::Home);
    press(&mut h, M::NONE, Key::ArrowDown);
    press(&mut h, M::SHIFT, Key::ArrowDown);
    press(&mut h, M::SHIFT, Key::ArrowDown);
    assert_eq!(chosen(&mut h), "Bi Ce Cl");
    press(&mut h, M::SHIFT, Key::ArrowUp);
    assert_eq!(chosen(&mut h), "Bi Ce");
    press(&mut h, M::NONE, Key::Space);
    assert_eq!(ticks(&mut h), "x-----");
    press(&mut h, M::NONE, Key::Space);
    assert_eq!(ticks(&mut h), "xxx---");
    press(&mut h, M::SHIFT, Key::End);
    assert_eq!(chosen(&mut h), "Bi Ce Cl Du El");
    press(&mut h, M::NONE, Key::Escape);
    assert_eq!(chosen(&mut h), "");
    press(&mut h, M::COMMAND, Key::A);
    assert_eq!(app(&mut h).sel.len(), 6);
    press(&mut h, M::COMMAND | M::SHIFT, Key::A);
    assert_eq!(app(&mut h).sel.len(), 0);

    // Letters: C goes to Cedar, C again to Clover.
    for want in ["Ce", "Cl"] {
        h.event(egui::Event::Text("c".into()));
        h.step();
        assert_eq!(chosen(&mut h), want);
    }
    app(&mut h).jump = None;
    h.event(egui::Event::Copy);
    h.step();
    // Enter goes to the title. What is typed there does nothing to the list.
    press(&mut h, M::NONE, Key::Enter);
    h.step();
    assert!(h.ctx.text_edit_focused());
    press(&mut h, M::NONE, Key::Backspace);
    press(&mut h, M::COMMAND, Key::A);
    assert_eq!((app(&mut h).rows.len(), chosen(&mut h).as_str()), (6, "Cl"));
    press(&mut h, M::NONE, Key::Escape);
    until(&mut h, "planned", |a| a.settled());
    // Off the list, and the next one is selected.
    press(&mut h, M::NONE, Key::Delete);
    until(&mut h, "planned", |a| a.settled());
    h.step();
    assert_eq!((app(&mut h).rows.len(), chosen(&mut h).as_str()), (5, "Du"));
    assert!(d.path().join("Clover (2004).mkv").exists());

    press(&mut h, M::COMMAND, Key::Num4);
    assert!(app(&mut h).tab == Tab::Convert);
    // The next one on the screen.
    press(&mut h, M::CTRL, Key::Tab);
    assert!(app(&mut h).tab == Tab::Tools);
    press(&mut h, M::COMMAND, Key::Comma);
    assert!(app(&mut h).tab == Tab::Prefs);
    press(&mut h, M::COMMAND, Key::Num1);
    press(&mut h, M::COMMAND, Key::F);
    h.step();
    assert!(h.ctx.text_edit_focused());
    press(&mut h, M::NONE, Key::Escape);
    press(&mut h, M::NONE, Key::F1);
    assert!(app(&mut h).show_keys);
    shot(&mut h, "keys");
    // Nothing behind an open window is reached.
    press(&mut h, M::NONE, Key::Delete);
    assert_eq!(app(&mut h).rows.len(), 5);
    press(&mut h, M::NONE, Key::Escape);
    assert!(!app(&mut h).show_keys);

    // These names are only guessed: nothing is renamed until that is asked for.
    press(&mut h, M::COMMAND, Key::Enter);
    until(&mut h, "nothing done", |a| a.settled());
    assert!(d.path().join("Amber (2001).mkv").exists());
    app(&mut h).guesses_too = true;
    // They were looked up, and not found.
    app(&mut h).rows.iter_mut().for_each(|r| (r.why, r.ok) = (None, true));
    app(&mut h).plan();
    until(&mut h, "planned", |a| a.settled());
    press(&mut h, M::COMMAND, Key::Enter);
    until(&mut h, "renamed", |a| a.settled() && a.counts.done > 0);
    assert!(d.path().join("Amber (2001)/Amber (2001).mkv").exists());
    press(&mut h, M::COMMAND, Key::Z);
    until(&mut h, "put back", |a| a.settled() && a.counts.done == 0);
    assert!(d.path().join("Amber (2001).mkv").exists());
}

/// `cargo test --release -- --ignored huge`: how long a picture takes with a list of fifty thousand.
#[test]
#[ignore = "measures"]
fn huge_list() {
    let mut h = harness(vec2(1280.0, 800.0), false, vec![PathBuf::from("/nothing/here")]);
    let a = app(&mut h);
    for id in 0..50_000u32 {
        let path = PathBuf::from(format!("/media/tv/Show {}/show.{}.s{:02}e{:02}.1080p.mkv", id / 500, id / 500, id / 25 % 20 + 1, id % 25 + 1));
        let item = job::Item::new(path, None);
        a.rows.push(crate::app::Row { id, name: item.name(), item: Arc::new(item), ..Default::default() });
    }
    let t = Instant::now();
    a.plan();
    until(&mut h, "planned", |a| a.settled() && a.rows.iter().all(|r| r.to.is_some()));
    println!("planned in {:?}", t.elapsed());
    let time = |h: &mut H, what: &str, f: &dyn Fn(&mut App)| {
        let t = Instant::now();
        for _ in 0..20 {
            f(app(h));
            h.step();
        }
        let ms = t.elapsed().as_secs_f64() * 50.0;
        println!("{what}: {ms:.1} ms a picture");
        ms
    };
    let still = time(&mut h, "resting", &|_| {});
    time(&mut h, "going down", &|a| {
        let n = a.cursor.unwrap_or(0) as usize + 500;
        a.pick(n, false, false);
        a.follow = true;
    });
    time(&mut h, "all selected", &|a| a.sel = (0..50_000).collect());
    time(&mut h, "finding", &|a| {
        a.find = "s03e1".into();
        a.dirty = true;
    });
    time(&mut h, "sorting", &|a| {
        a.sort = (crate::app::Sort::Name, false);
        a.find.clear();
        a.dirty = true;
    });
    assert!(still < 16.0);
}

/// Plays a clip in the window, without a sound: `WMR_CLIP=clip.mp4 WMR_APP=target/debug/wittymediarenamer`.
#[test]
#[ignore = "needs VLC and a clip"]
fn plays_in_the_window() {
    let (Some(clip), Some(program)) = (std::env::var_os("WMR_CLIP"), std::env::var_os("WMR_APP")) else { return };
    let mut h = harness(vec2(1240.0, 760.0), false, vec![PathBuf::from(clip)]);
    planned(&mut h, 1);
    let make = move || {
        let mut c = std::process::Command::new(&program);
        c.arg(crate::HELPER).env(wmr_preview::vlc::MUTE, "1");
        c
    };
    let a = app(&mut h);
    a.preview = Preview::new(Some(Box::new(wmr_preview::remote::Remote::new("VLC", make, || {}))));
    a.pick(0, false, false);
    h.step();
    app(&mut h).play();
    until(&mut h, "a picture", |a| a.preview.is_showing());
    std::thread::sleep(Duration::from_millis(500));
    h.step();
    shot(&mut h, "playing");
    // A subtitle that was only found shows over it, moved in time as it is set.
    let a = app(&mut h);
    a.preview.stop();
    a.tab = Tab::Subtitles;
    a.rows[0].slots = vec![crate::guide_tests::got("en", true, "Made for exactly this file")];
    if let crate::subs_page::State::Got(g) = &mut a.rows[0].slots[0].state {
        g.lines = std::sync::Arc::new(vec![wmr_core::submatch::Line { at: 41.0, until: 44.0, text: "The harbor light is out.".into() }]);
    }
    a.rows[0].slots[0].timing.offset = -38.0;
    h.step();
    h.step();
    h.get_by_label("Play from the first words").click();
    h.step();
    until(&mut h, "the place it was sent to", |a| a.preview.is_showing() && a.preview.said().is_some());
    shot(&mut h, "watching");
    app(&mut h).preview.stop();
}

/// Renames and everything else that was done, day by day. One that is undone says so.
#[test]
fn history_is_a_diary() {
    let mut h = harness(vec2(1240.0, 760.0), false, Vec::new());
    let now = jiff::Timestamp::now().to_string();
    let row = |b: &str, when: &str, n: usize, undone| wmr_core::record::Row { batch: b.into(), when: when.into(), from: format!("/v/harbour.lights.e{n:02}.mkv"), to: format!("/v/Harbour Lights - S01E{n:02}.mkv"), undone, ..Default::default() };
    let a = app(&mut h);
    a.setup = None;
    a.tab = Tab::History;
    a.past = (1..=6).map(|n| row("b", &now, n, false)).chain((1..=2).map(|n| row("a", "2026-01-05T10:00:00Z", n, true))).collect();
    a.past_all = 8;
    a.deeds = vec![wmr_core::record::Deed { when: "2026-01-06T10:00:00Z".into(), what: "2 subtitles saved".into(), files: vec!["Night Ferry (1987).mkv".into()] }];
    h.step();
    h.step();
    for n in ["Renamed 6 files", "2 subtitles saved", "Renamed 2 files"] {
        let _ = h.get_by_label(n);
    }
    // The page is called that too.
    assert_eq!(h.query_all_by_label("Undo").count(), 2, "nothing to undo twice");
    shot(&mut h, "history-diary");
    h.get_by_label("Show all files").click();
    h.step();
    h.step();
    shot(&mut h, "history-open");
    assert!(h.query_by_label("Show all files").is_none());
}

/// Files taken off the list come back where they were.
#[test]
fn off_the_list_and_back() {
    let d = tempfile::tempdir().unwrap();
    let all: Vec<PathBuf> = ["a", "b", "c", "d", "e"].iter().map(|n| d.path().join(format!("Night Ferry {n} (1987).mkv"))).collect();
    all.iter().for_each(|p| std::fs::write(p, "x").unwrap());
    let mut h = harness(vec2(1240.0, 760.0), false, all);
    planned(&mut h, 5);
    let names = |h: &mut H| app(h).rows.iter().map(|r| r.name.clone()).collect::<Vec<_>>();
    let was = names(&mut h);
    let some: std::collections::BTreeSet<_> = [0, 2, 4].iter().map(|n| app(&mut h).rows[*n].id).collect();
    app(&mut h).remove(&some);
    h.step();
    assert_eq!(names(&mut h).len(), 2);
    h.step();
    h.query_all_by_label("Undo").last().unwrap().click();
    h.step();
    h.step();
    assert_eq!(names(&mut h), was);
}

/// A song has parts to copy out, an audiobook has chapters, and a game has neither.
#[test]
fn songs_and_books_keep_their_tools() {
    let d = tempfile::tempdir().unwrap();
    let all: Vec<PathBuf> = ["03 - Paper Moon Radio.flac", "The Glass Orchard.m4b", "Star Courier (USA).sfc"].iter().map(|n| d.path().join(n)).collect();
    all.iter().for_each(|p| std::fs::write(p, "x").unwrap());
    let mut h = harness(vec2(1240.0, 760.0), false, all);
    planned(&mut h, 3);
    let a = app(&mut h);
    a.tab = Tab::Chapters;
    assert_eq!(a.works().len(), 1);
    a.tab = Tab::Rename;
    a.look_inside(false);
    assert_eq!(a.inside.as_ref().map(|i| i.list.len()), Some(2));
}
