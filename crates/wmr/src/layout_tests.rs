//! The three layouts: each is used with the mouse and the keyboard, and drawn on every page.

use std::sync::Arc;

use eframe::egui::{Key, Modifiers, Vec2, vec2};
use egui_kittest::kittest::Queryable;
use wmr_core::settings::Layout;

use crate::app::{App, Stand, Tab};
use crate::tests::{H, NAMES, app, harness, match_all, planned, put, shot, until};

fn open(size: Vec2, light: bool, l: Layout, more: usize) -> (tempfile::TempDir, H) {
    let d = tempfile::tempdir().unwrap();
    put(d.path(), NAMES);
    let many: Vec<String> = (1..=more).map(|n| format!("anime/[Grp] Kaze no Machi - {n:03} [1080p].mkv")).collect();
    put(d.path(), &many.iter().map(String::as_str).collect::<Vec<_>>());
    let mut h = harness(size, light, vec![d.path().to_path_buf()]);
    app(&mut h).st.layout = l;
    planned(&mut h, 8 + more);
    match_all(app(&mut h));
    until(&mut h, "planned", |a| a.settled() && a.rows.iter().any(|r| r.stand() == Stand::Ready));
    (d, h)
}

fn key(h: &mut H, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    h.step();
    h.step();
}

fn names(a: &App) -> Vec<String> {
    a.rows.iter().filter(|r| a.sel.contains(&r.id)).map(|r| r.name.clone()).collect()
}

fn every_page(l: Layout, tag: &str) {
    for (size, light, how) in [(vec2(1280.0, 800.0), false, "dark"), (vec2(1280.0, 800.0), true, "light"), (vec2(900.0, 560.0), false, "small")] {
        let (_d, mut h) = open(size, light, l, 60);
        let a = app(&mut h);
        let bad = Arc::new(vec![wmr_core::vet::Doubt { source: "TVmaze".into(), what: "The title has HTML in it".into(), value: "<b>".into() }]);
        for (word, why) in [("Night", true), ("Star", false)] {
            let r = a.rows.iter_mut().find(|r| r.name.contains(word)).unwrap();
            if why {
                r.why = Some("Choose which one it is".into());
                r.cands = Arc::new([("Night Ferry", 1987), ("The Night Ferry", 1976)].map(|(t, y)| wmr_core::lookup::Found { id: t.into(), title: t.into(), year: Some(y), score: 0.7, ..Default::default() }).to_vec());
            } else {
                r.doubts = bad.clone();
            }
        }
        crate::guide_tests::some_subtitles(a);
        a.plan();
        let at = a.view.iter().position(|i| a.rows[*i].name.contains("e02")).unwrap();
        a.pick(at, false, false);
        a.pick(at - 2, true, false);
        a.follow = true;
        until(&mut h, "planned", |a| a.settled() && a.counts.look == 2);
        for (t, name) in [(Tab::Rename, "rename"), (Tab::Subtitles, "subtitles"), (Tab::Chapters, "chapters"), (Tab::Convert, "convert"), (Tab::History, "history"), (Tab::Prefs, "prefs")] {
            app(&mut h).tab = t;
            h.step();
            h.step();
            shot(&mut h, &format!("{tag}-{name}-{how}"));
        }
    }
}

#[test]
fn wide_pages() {
    every_page(Layout::Compact, "compact");
}

/// The columns, their order and whole names are chosen in one menu, and what is chosen for a file is a press away.
#[test]
fn compact_lines_are_set_out() {
    use crate::app::Sort;
    let (_d, mut h) = open(vec2(1280.0, 800.0), false, Layout::Compact, 3);
    let press = |h: &mut H, n: &str| {
        h.get_by_label(n).click();
        h.step();
        h.step();
    };
    press(&mut h, "Sort by episode or track");
    let a = app(&mut h);
    let last = |a: &App| a.rows[*a.view.last().unwrap()].item.info.episode_title.clone();
    assert_eq!((a.sort, last(a).as_str()), ((Sort::Episode, false), "Where Is It?"));
    press(&mut h, "Columns");
    shot(&mut h, "compact-columns");
    press(&mut h, "Old name and new name");
    press(&mut h, "Cut from the old name");
    assert_eq!(app(&mut h).sort.0, Sort::Cut);
    key(&mut h, Modifiers::NONE, Key::Escape);
    h.get_by_label("Sort by new name");
    shot(&mut h, "compact-whole");
    // The number is reached with one press, and Play opens the player.
    let a = app(&mut h);
    let at = a.view.iter().position(|i| a.rows[*i].name.contains("e02")).unwrap();
    a.pick(at, false, false);
    h.step();
    press(&mut h, "Change number");
    assert!(h.ctx.text_edit_focused());
    press(&mut h, "Old and new name");
    press(&mut h, "Play");
    shot(&mut h, "compact-play");
    press(&mut h, "Close the player");
    h.get_by_label("Play");
    press(&mut h, "All keys");
    assert!(app(&mut h).show_keys);
}

/// A press on the map goes to that part of the list.
#[test]
fn the_map_goes_there() {
    let (_d, mut h) = open(vec2(1280.0, 800.0), false, Layout::Compact, 200);
    assert!(app(&mut h).scrolled < 1.0);
    h.get_by_label("Map of the list").click();
    (0..3).for_each(|_| h.step());
    let half = app(&mut h).view.len() as f32 * crate::table::H / 2.0;
    let at = app(&mut h).scrolled;
    assert!((half - 400.0..half).contains(&at), "{at} of {half}");
}

#[test]
fn title_pages() {
    every_page(Layout::Covers, "covers");
}

/// Keys, a filter by kind, and the main button do the same in each.
#[test]
fn the_same_work_in_each() {
    for l in Layout::ALL {
        let (d, mut h) = open(vec2(1240.0, 760.0), false, l, 0);
        key(&mut h, Modifiers::COMMAND, Key::A);
        assert_eq!(app(&mut h).sel.len(), 8, "{l:?}");
        key(&mut h, Modifiers::COMMAND, Key::F);
        assert!(h.ctx.text_edit_focused(), "{l:?}");
        key(&mut h, Modifiers::NONE, Key::Escape);
        h.ctx.memory_mut(|m| m.stop_text_input());
        // The video format stays when it is asked to.
        h.get_by_label("More…").click();
        h.step();
        h.step();
        h.get_by_label("Video format").click();
        h.step();
        key(&mut h, Modifiers::NONE, Key::Escape);
        until(&mut h, "the format in the names", |a| a.settled() && a.rows.iter().any(|r| r.shown.ends_with("- x264.mkv")));
        let n = app(&mut h).counts.ready;
        h.get_by_label(&format!("Rename {n} files")).click();
        h.step();
        until(&mut h, "renamed", |a| a.rows.iter().any(|r| r.stand() == Stand::Done) && !a.held_up());
        let left = NAMES.iter().filter(|n| d.path().join(n).exists()).count();
        assert!(left < NAMES.len(), "{l:?}");
        key(&mut h, Modifiers::COMMAND, Key::Z);
        until(&mut h, "put back", |a| a.rows.iter().all(|r| r.stand() != Stand::Done) && !a.held_up());
        assert!(NAMES.iter().all(|n| d.path().join(n).exists()), "{l:?}");
    }
}

#[test]
fn titles_open_and_are_walked_through() {
    let (_d, mut h) = open(vec2(1240.0, 760.0), false, Layout::Covers, 5);
    let a = app(&mut h);
    // Every file is under exactly one title.
    assert_eq!(a.groups.list.iter().map(|g| g.to - g.from).sum::<usize>(), a.rows.len());
    assert!(a.groups.list.len() < a.rows.len());
    let show = a.groups.list.iter().position(|g| g.to - g.from == 4).expect("the show");
    a.pick_title(show, false, false);
    h.step();
    assert!(names(app(&mut h)).iter().all(|n| n.contains("arbour")));
    assert_eq!(app(&mut h).sel.len(), 4);
    // A short one is open from the start.
    assert!(app(&mut h).groups.is_open(show));
    key(&mut h, Modifiers::NONE, Key::ArrowLeft);
    assert!(!app(&mut h).groups.is_open(show));
    key(&mut h, Modifiers::NONE, Key::ArrowRight);
    assert!(app(&mut h).groups.is_open(show));
    key(&mut h, Modifiers::NONE, Key::ArrowDown);
    assert_eq!(app(&mut h).sel.len(), 1);
    key(&mut h, Modifiers::SHIFT, Key::ArrowDown);
    assert_eq!(app(&mut h).sel.len(), 2);
    // Back to its title, and closed.
    key(&mut h, Modifiers::NONE, Key::ArrowLeft);
    assert_eq!(app(&mut h).sel.len(), 4);
    key(&mut h, Modifiers::NONE, Key::ArrowLeft);
    assert!(!app(&mut h).groups.is_open(show));
    // Up goes past the closed files.
    key(&mut h, Modifiers::NONE, Key::ArrowUp);
    assert!(names(app(&mut h)).iter().all(|n| !n.contains("arbour")));
    // From end to end with Shift is everything.
    key(&mut h, Modifiers::NONE, Key::Home);
    key(&mut h, Modifiers::SHIFT, Key::End);
    let a = app(&mut h);
    assert_eq!(a.sel.len(), a.rows.len());
    // Space unticks all of a title.
    a.pick_title(show, false, false);
    h.step();
    key(&mut h, Modifiers::NONE, Key::Space);
    until(&mut h, "unticked", |a| a.settled());
    assert_eq!(app(&mut h).rows.iter().filter(|r| !r.item.picked).count(), 4);
}

/// A cover goes to its title, and what stands in the list is what will be written.
#[test]
fn the_wall_leads_to_the_list() {
    let (_d, mut h) = open(vec2(1280.0, 800.0), false, Layout::Covers, 20);
    h.query_all_by_label_contains("Harbour Lights 2019, 4 files").next().expect("its cover").click();
    (0..4).for_each(|_| h.step());
    assert!(names(app(&mut h)).iter().all(|n| n.contains("arbour")));
    let a = app(&mut h);
    for r in a.rows.iter().filter(|r| r.stand() == Stand::Ready) {
        assert!(r.shown.contains(&a.written(r, &r.item.info.episode_title).expect("its title")), "{}", r.shown);
    }
    let line = h.get_by_label_contains("Use harbour.lights.s01e02").rect();
    assert!(line.bottom() < 700.0, "in sight: {line:?}");
    // The details stay with one place: the panel at the right takes over from what was open in the list.
    shot(&mut h, "covers-title-dark");
    h.get_by_label("Wrong show?").click();
    (0..4).for_each(|_| h.step());
    shot(&mut h, "covers-wrong-dark");
    h.get_by_label("Wrong title? Search again");
    h.get_by_label("All details").click();
    (0..4).for_each(|_| h.step());
    h.get_by_label("Wrong title? Search again");
    h.get_by_label("Copy parts out…");
    shot(&mut h, "covers-panel-dark");
}

#[test]
fn a_question_is_answered_in_the_list() {
    let (_d, mut h) = open(vec2(1240.0, 760.0), false, Layout::Covers, 0);
    let a = app(&mut h);
    let bad = Arc::new(vec![wmr_core::vet::Doubt { source: "TVmaze".into(), what: "The title has HTML in it".into(), value: "<b>".into() }]);
    a.rows.iter_mut().filter(|r| r.name.contains("arbour")).for_each(|r| r.doubts = bad.clone());
    a.sel.clear();
    a.plan();
    until(&mut h, "held back", |a| a.settled() && a.counts.look == 4);
    h.get_by_label("Needs you 4").click();
    (0..3).for_each(|_| h.step());
    h.get_by_label("Use it anyway").click();
    h.step();
    until(&mut h, "let through", |a| a.settled() && a.counts.look == 0);
}

/// `cargo test --release -- --ignored huge_in_each`: a list of fifty thousand in each layout.
#[test]
#[ignore = "measures"]
fn huge_in_each() {
    use std::time::Instant;
    for l in Layout::ALL {
        let mut h = harness(vec2(1280.0, 800.0), false, vec!["/nothing/here".into()]);
        let a = app(&mut h);
        a.st.layout = l;
        for id in 0..50_000u32 {
            let path = std::path::PathBuf::from(format!("/media/tv/Show {}/show.{}.s{:02}e{:02}.1080p.mkv", id / 50, id / 50, id / 25 % 2 + 1, id % 25 + 1));
            let item = wmr_core::job::Item::new(path, None);
            a.rows.push(crate::app::Row { id, name: item.name(), item: Arc::new(item), ..Default::default() });
        }
        a.plan();
        until(&mut h, "planned", |a| a.settled() && a.rows.iter().all(|r| r.to.is_some()));
        let mut time = |what: &str, f: &dyn Fn(&mut App)| {
            let t = Instant::now();
            for _ in 0..20 {
                f(app(&mut h));
                h.step();
            }
            let ms = t.elapsed().as_secs_f64() * 50.0;
            println!("{l:?}, {what}: {ms:.1} ms a picture");
            ms
        };
        let still = time("resting", &|_| {});
        time("going down", &|a| {
            let n = a.view.iter().position(|i| Some(a.rows[*i].id) == a.cursor).unwrap_or(0) + 700;
            a.pick(n, false, false);
            a.follow = true;
        });
        time("all selected", &|a| a.sel = (0..50_000).collect());
        time("sifted again", &|a| a.dirty = true);
        assert!(still < 16.0, "{l:?}");
    }
}

/// What is saved is told for each file and for all, and a new file that looks wrong waits for a person.
#[test]
fn savings_and_held_files() {
    use crate::saves::Held;
    use wmr_core::convert::Made;
    use wmr_core::estimate::{Measured, Sizes};
    for (l, tag) in [(Layout::Compact, "compact"), (Layout::Covers, "covers")] {
        for (size, end) in [(vec2(1280.0, 800.0), "dark"), (vec2(900.0, 560.0), "small")] {
            let d = tempfile::tempdir().unwrap();
            let names = ["Night Ferry (1987).mkv", "The Glass Orchard (2011).mkv", "Harbour Lights - S01E01.mkv", "Harbour Lights - S01E02.mkv", "Harbour Lights - S01E03.mkv"];
            put(d.path(), &names);
            let mut h = harness(size, false, vec![d.path().to_path_buf()]);
            planned(&mut h, names.len());
            let a = app(&mut h);
            a.st.layout = l;
            a.tab = Tab::Convert;
            a.preset = a.presets.iter().position(|p| p.args.iter().any(|x| x == "-crf")).unwrap();
            let p = a.presets[a.preset].clone();
            for (n, r) in a.rows.iter_mut().enumerate() {
                let bytes = 4_700_000_000;
                let m = Measured { size: bytes, seconds: 6000.0, codec: if n == 0 { "hevc" } else { "h264" }.into(), kbps: if n == 0 { 900.0 } else { 6000.0 }, width: 1920.0, height: 1080.0, fps: 24.0, ..Measured::default() };
                r.meas = Some((r.item.size, if n == 1 { Err("Its length isn't known".into()) } else { Ok(m) }));
            }
            let held = |n: usize| {
                let path = d.path().join(format!("{n} (check this).mkv"));
                std::fs::write(&path, "new").unwrap();
                Held { made: Made { path, sizes: Sizes::real(4_700_000_000, 90_000_000), doubts: vec!["It is far smaller than these settings give".into(), "One of 2 sound tracks is missing".into()] }, out: d.path().join(format!("{n} new.mkv")), preset: p.clone() }
            };
            a.dirty = true;
            h.step();
            h.step();
            let a = app(&mut h);
            assert!(a.rows.iter().enumerate().all(|(n, r)| r.est.as_ref().is_some_and(|e| e.is_ok() == (n != 1))));
            let before = a.rows[2].est.clone();
            // At once with another preset, with nothing measured again.
            let (was, other) = (a.preset, a.presets.iter().position(|p| p.args.iter().any(|x| x.contains("x265"))).unwrap());
            a.preset = if other == was { was + 1 } else { other };
            h.step();
            assert_ne!(app(&mut h).rows[2].est, before);
            app(&mut h).preset = was;
            h.step();
            shot(&mut h, &format!("{tag}-saves-{end}"));

            let ids: Vec<_> = app(&mut h).rows.iter().map(|r| r.id).collect();
            for n in [0, 2, 3] {
                app(&mut h).was_made(ids[n], held(n));
            }
            let a = app(&mut h);
            let at = a.view.iter().position(|v| a.rows[*v].id == ids[0]).unwrap();
            a.pick(at, false, false);
            h.step();
            h.step();
            assert_eq!(app(&mut h).counts.held, 3);
            h.get_by_label("New file").click();
            h.step();
            h.step();
            let a = app(&mut h);
            assert!(a.film_path(0).ends_with("0 (check this).mkv"));
            shot(&mut h, &format!("{tag}-held-{end}"));

            // One is kept: it gets its name. The others go. The originals are never touched.
            h.get_by_label("Keep").click();
            until(&mut h, "kept", |a| a.settled() && a.counts.held == 2);
            assert!(d.path().join("0 new.mkv").exists() && !d.path().join("0 (check this).mkv").exists());
            assert_eq!(app(&mut h).rows[0].conv, Some(Ok(1.0)));
            h.step();
            h.step();
            h.get_by_label("Delete 2 new files…").click();
            h.step();
            h.step();
            shot(&mut h, &format!("{tag}-delete-{end}"));
            h.get_by_label("Delete 2 files").click();
            until(&mut h, "discarded", |a| a.settled() && a.counts.held == 0);
            assert!(!d.path().join("2 (check this).mkv").exists() && !d.path().join("2 new.mkv").exists());
            assert!(names.iter().all(|n| d.path().join(n).exists()));
        }
    }
}

/// Invented companies with drawn logos: in the details and on the title rows, names where there is none, nothing when
/// nothing is known, and no logo at all once they are turned off.
#[test]
fn logos_of_companies() {
    use wmr_core::companies::{Company, Logo};
    use wmr_core::titles::Names;
    for (l, tag) in [(Layout::Compact, "compact"), (Layout::Covers, "covers")] {
        for (size, end) in [(vec2(1280.0, 800.0), "dark"), (vec2(900.0, 560.0), "small")] {
            let d = tempfile::tempdir().unwrap();
            let names = ["Night Ferry (1987).mkv", "The Glass Orchard (2011).mkv", "Harbour Lights - S01E01.mkv"];
            put(d.path(), &names);
            let logo = |name: &str, ink: [u8; 4]| {
                let p = d.path().join(name);
                image::RgbaImage::from_fn(180, 60, |x, y| image::Rgba(if (x / 20 + y / 20) % 2 == 0 || y > 48 { ink } else { [0; 4] })).save(&p).unwrap();
                Logo::File(p)
            };
            let c = |name: &str, role: &str, logo: Logo| Company { name: name.into(), role: role.into(), logo, ..Company::default() };
            let harbor = logo("harbor.png", [255, 255, 255, 255]);
            let list = vec![
                c("Paper Boat", "distributor", Logo::None),
                c("Lantern Works", "studio", logo("lantern.png", [20, 20, 24, 255])),
                c("Harbor TV", "network", harbor.clone()),
                c("Harbor TV", "distributor", Logo::None),
            ];
            let mut h = harness(size, false, vec![d.path().to_path_buf()]);
            planned(&mut h, names.len());
            let a = app(&mut h);
            a.st.layout = l;
            for (n, r) in a.rows.iter_mut().enumerate().filter(|(n, _)| *n != 1) {
                let mut it = (*r.item).clone();
                it.names = Some(std::sync::Arc::new(Names { companies: if n == 0 { list.clone() } else { list[1..2].to_vec() }, ..Names::default() }));
                r.item = std::sync::Arc::new(it);
            }
            assert_eq!(crate::logos::first(&a.rows[0].item).unwrap().logo, harbor);
            assert!(crate::logos::first(&a.rows[1].item).is_none());
            let id = a.rows[0].id;
            let at = a.view.iter().position(|v| a.rows[*v].id == id).unwrap();
            a.pick(at, false, false);
            let shown = |h: &H| h.query_all_by_label("The logo of Harbor TV").count();
            let start = std::time::Instant::now();
            while (shown(&h) == 0 || h.query_all_by_label("The logo of Lantern Works").count() == 0) && start.elapsed().as_secs() < 20 {
                std::thread::sleep(std::time::Duration::from_millis(10));
                h.step();
            }
            h.step();
            // One company, once in the details. The title row has it too.
            assert_eq!(shown(&h), if l == Layout::Covers { 2 } else { 1 }, "{tag} {end}");
            assert!(h.query_by_label("Paper Boat").is_some());
            shot(&mut h, &format!("{tag}-logos-{end}"));
            app(&mut h).st.logos = false;
            h.step();
            h.step();
            assert_eq!(shown(&h), 0);
            assert!(h.query_by_label("Harbor TV").is_some());
        }
    }
}

/// "Try again, better quality" with a real film, without sound: the held file goes, a better one is made from the
/// original, and the original stays as it is.
#[test]
fn a_held_file_is_made_again() {
    use crate::saves::{Fate, Held};
    let Some(ff) = wmr_core::tools::find("ffmpeg") else { return };
    let d = tempfile::tempdir().unwrap();
    let film = d.path().join("Night Ferry (1987).mkv");
    let ok = std::process::Command::new(ff).args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=24:d=2", "-an", "-c:v", "mpeg4", "-q:v", "2"]).arg(&film).status().unwrap();
    assert!(ok.success());
    let was = std::fs::read(&film).unwrap();
    let mut h = harness(vec2(1280.0, 800.0), false, vec![d.path().to_path_buf()]);
    planned(&mut h, 1);
    let a = app(&mut h);
    a.tab = Tab::Convert;
    a.preset = a.presets.iter().position(|p| p.args.iter().any(|x| x == "-crf")).unwrap();
    let (p, id) = (a.presets[a.preset].clone(), a.rows[0].id);
    let bad = d.path().join("held (check this).mkv");
    std::fs::write(&bad, "new").unwrap();
    let made = wmr_core::convert::Made { path: bad.clone(), sizes: wmr_core::estimate::Sizes::real(was.len() as u64, 3), doubts: vec!["It is far smaller than these settings give".into()] };
    a.was_made(id, Held { made, out: d.path().join("new.mkv"), preset: p.clone() });
    h.step();
    app(&mut h).settle_held(&[id], Fate::Again);
    until(&mut h, "made again", |a| a.settled() && (a.rows[0].held.is_some() || a.rows[0].conv.is_some()));
    assert!(!bad.exists());
    assert_eq!(std::fs::read(&film).unwrap(), was);
    let r = &app(&mut h).rows[0];
    let new = match &r.held {
        Some(n) => {
            assert_ne!(n.preset, p, "with better settings than before");
            n.made.path.clone()
        }
        None => {
            assert_eq!(r.conv, Some(Ok(1.0)));
            std::fs::read_dir(d.path()).unwrap().map(|e| e.unwrap().path()).find(|x| *x != film && x.extension().is_some_and(|e| e == "mkv")).expect("a new file")
        }
    };
    assert!(wmr_core::estimate::measure(&new).unwrap().seconds > 1.5);
}

#[test]
fn a_renamed_file_is_shown_by_its_new_name() {
    for l in Layout::ALL {
        let d = tempfile::tempdir().unwrap();
        let s = d.path().join("Harbour Lights (2019)/Season 01");
        std::fs::create_dir_all(&s).unwrap();
        for e in 1..=3 {
            std::fs::write(s.join(format!("harbour.lights.2019.s01e0{e}.1080p.x265-abc.mkv")), b"x").unwrap();
        }
        let mut h = harness(vec2(1240.0, 700.0), false, vec![d.path().to_path_buf()]);
        app(&mut h).st.layout = l;
        app(&mut h).st.metadata = wmr_core::metadata::Mode::Witty;
        planned(&mut h, 3);
        match_all(app(&mut h));
        until(&mut h, "planned again", |a| a.counts.ready == 3 && a.settled());
        // A folder in its place: the details of one can't be written.
        let one = app(&mut h).rows.iter().find(|r| r.name.contains("s01e01")).unwrap().to.clone().unwrap().unwrap();
        let block = one.with_extension("wittyinfo");
        std::fs::create_dir_all(block.join("x")).unwrap();
        app(&mut h).rename();
        until(&mut h, "renamed", |a| a.rows.iter().all(|r| r.stand() == Stand::Done) && a.settled());
        let a = app(&mut h);
        assert!(a.rows.iter().all(|r| r.shown.contains("Harbour Lights (2019) - S01E0") && r.called(Tab::Subtitles).starts_with("Harbour Lights (2019) - S01E0") && r.name.starts_with("harbour") && r.item.path.exists()));
        let i = a.rows.iter().position(|r| r.item.path == one).unwrap();
        assert!(a.rows[i].says().starts_with("Renamed, but") && !a.problems.is_empty());
        assert_eq!(a.rows.iter().filter(|r| r.lacks.is_some()).count(), 1);
        let id = a.rows[i].id;
        a.sel = [id].into();
        a.cursor = Some(id);
        h.step();
        h.step();
        if let Ok(o) = std::env::var("WMR_PICTURES") {
            h.render().unwrap().save(format!("{o}/lacks-{l:?}.png")).unwrap();
        }
        std::fs::remove_dir_all(&block).unwrap();
        h.get_by_label("Save the info again").click();
        h.step();
        until(&mut h, "saved", |a| a.rows[i].lacks.is_none());
        assert!(block.is_file() && app(&mut h).problems.is_empty());
    }
}

#[test]
fn names_are_changed_from_the_format_menu() {
    for l in Layout::ALL {
        let (_d, mut h) = open(vec2(1240.0, 760.0), false, l, 0);
        let i = app(&mut h).rows.iter().position(|r| r.name.contains("S01E02") || r.name.contains("s01e02")).unwrap();
        let (id, kind) = (app(&mut h).rows[i].id, app(&mut h).rows[i].item.info.kind);
        app(&mut h).sel = [id].into();
        app(&mut h).cursor = Some(id);
        h.step();
        h.get_by_label("Format…").click();
        h.step();
        h.step();
        let own = app(&mut h).st.pattern(kind);
        h.get_by_label("Harbour Lights - S01E02 - The Second - Part 1").click();
        h.step();
        h.step();
        if let Ok(o) = std::env::var("WMR_PICTURES") {
            h.render().unwrap().save(format!("{o}/format-{l:?}.png")).unwrap();
        }
        let a = app(&mut h);
        assert_ne!(a.st.pattern(kind), own);
        assert_eq!(a.st.naming(), "WittyMediaServer - Custom");
        until(&mut h, "planned", |a| a.settled() && a.rows[i].shown.ends_with("Harbour Lights - S01E02 - The Second - Part 1.mkv"));
        assert!(h.query_by_label("Or write your own").is_some(), "it stays open");
    }
}
