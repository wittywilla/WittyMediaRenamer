//! The library tools: packing and going back, and specials with their numbers, in each layout.

use std::path::Path;

use eframe::egui::vec2;
use egui_kittest::kittest::Queryable;
use wmr_core::lookup::{Ep, Order};
use wmr_core::settings::Layout;

use crate::app::Tab;
use crate::guide_tests::walk;
use crate::tests::{app, harness, put, shot, until};
use crate::tools_page::{Came, View, Way};

fn library(d: &Path) {
    put(
        d,
        &[
            "Harbor Lights (2019)/Season 01/Harbor Lights - S01E01 - Fog.mkv",
            "Harbor Lights (2019)/Season 01/Harbor Lights - S01E02 - Ropes.mkv",
            "Harbor Lights (2019)/Season 01/Featurettes/Bloopers.mkv",
            "Harbor Lights (2019)/Season 00/Harbor Lights - S00E01 - The Winter Boat.mkv",
            "Harbor Lights (2019)/Season 00/Before the Harbor.mkv",
            "Harbor Lights (2019)/Extras/How it was made.mkv",
            "Harbor Lights (2019)/Trailers/First look.mkv",
            "Paper Moon Radio (1998)/Paper Moon Radio (1998).mkv",
            "Paper Moon Radio (1998)/Paper Moon Radio (1998)-trailer.mkv",
        ],
    );
    for (n, text) in [("Fog", "Good evening."), ("Ropes", "Hold on.")] {
        let e = if n == "Fog" { "01" } else { "02" };
        let p = d.join(format!("Harbor Lights (2019)/Season 01/Harbor Lights - S01E{e} - {n}.en.srt"));
        std::fs::write(p, format!("1\n00:00:01,000 --> 00:00:02,000\n{text}\n")).unwrap();
    }
    let mut b = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(8, 12, image::Rgb([70, 60, 140])).write_to(&mut b, image::ImageFormat::Png).unwrap();
    std::fs::write(d.join("Harbor Lights (2019)/poster.png"), b.into_inner()).unwrap();
    std::fs::write(d.join("Paper Moon Radio (1998)/Old name.wittyinfo"), b"PK broken").unwrap();
}

fn order(eps: &[(u32, &str)]) -> Order {
    let eps = eps.iter().map(|(n, t)| Ep { id: (*t).into(), season: 0, number: *n, title: (*t).into(), ..Ep::default() });
    Order { eps: eps.collect(), ..Order::default() }
}

#[test]
fn packed_and_put_back() {
    let d = tempfile::tempdir().unwrap();
    library(d.path());
    let mut h = harness(vec2(1280.0, 800.0), false, vec![]);
        app(&mut h).setup = None;
    app(&mut h).tab = Tab::Tools;
    h.step();
    shot(&mut h, "tools-start");
    let before = walk(d.path());
    app(&mut h).tools_open(d.path().to_path_buf());
    until(&mut h, "looked at", |a| a.settled() && a.tools.sets.is_some());
    h.step();
    h.step();
    shot(&mut h, "tools-files");
    // Only looked at so far.
    assert_eq!(walk(d.path()), before);
    let n = app(&mut h).tools.sums();
    assert_eq!(n, (3, 0, 0));
    h.get_by_label("Pack 3 items").click();
    h.step();
    until(&mut h, "packed", |a| a.settled() && a.tools.report.is_some() && a.tools.sets.is_some());
    h.step();
    shot(&mut h, "tools-packed");
    assert!(app(&mut h).tools.report.as_ref().unwrap().good, "{}", app(&mut h).tools.report.as_ref().unwrap().more);
    let now = walk(d.path());
    assert!(!now.iter().any(|n| n.ends_with(".srt") || n.ends_with("poster.png")), "{now:?}");
    assert_eq!(now.iter().filter(|n| n.ends_with(".wittyinfo")).count(), 4);
    // The loose files come back with one press.
    h.query_all_by_label("Undo").last().unwrap().click();
    h.step();
    until(&mut h, "put back", |a| a.settled() && a.tools.report.is_none() && a.tools.sets.is_some());
    assert!(before.iter().all(|n| walk(d.path()).contains(n)));
    // Both places have everything now, so there is nothing to bring up to date.
    app(&mut h).tools.way = Way::Both;
    assert_eq!(app(&mut h).tools.sums(), (0, 0, 0));
}

#[test]
fn specials_in_each_layout() {
    for (l, tag) in Layout::ALL.into_iter().zip(["covers", "compact"]) {
        let d = tempfile::tempdir().unwrap();
        library(d.path());
        let mut h = harness(vec2(1280.0, 800.0), false, vec![]);
        app(&mut h).setup = None;
        let a = app(&mut h);
        (a.st.layout, a.tab, a.tools.view) = (l, Tab::Tools, View::Extras);
        a.tools_open(d.path().to_path_buf());
        until(&mut h, "looked at", |a| a.settled() && a.tools.sets.is_some());
        let a = app(&mut h);
        let show = a.tools.sets.as_ref().unwrap()[0].dir.clone();
        assert_eq!(a.tools.sets.as_ref().unwrap().iter().map(|s| s.extras.len()).collect::<Vec<_>>(), [5, 1]);
        let says = vec![("tvdb", order(&[(4, "The Winter Boat"), (1, "Before the Harbor")])), ("tmdb", order(&[(2, "The Winter Boat")]))];
        a.tools_came(Came::Numbers(show.clone(), Ok(says)));
        let at = a.tools.sets.as_ref().unwrap()[0].extras.iter().position(|x| x.title == "The Winter Boat").unwrap();
        a.tools.ticked.insert(at);
        (0..4).for_each(|_| h.step());
        shot(&mut h, &format!("{tag}-tools-extras"));
        let _ = h.get_by_label("Find subtitles for 1 file");
        // The number of another service, by a press.
        h.get_by_label_contains("TheTVDB: S00E04").click();
        h.step();
        h.step();
        app(&mut h).tools.ticked.clear();
        h.step();
        h.step();
        h.get_by_label_contains(" files into folders").click();
        h.step();
        until(&mut h, "sorted", |a| a.settled() && a.tools.report.is_some_and_good());
        assert!(show.join("Season 00/Harbor Lights - S00E04 - The Winter Boat.mkv").is_file(), "{:?}", walk(&show));
        assert!(show.join("Season 00/Before the Harbor.mkv").is_file() || show.join("Season 00/Harbor Lights - S00E01 - Before the Harbor.mkv").is_file(), "{:?}", walk(&show));
        assert!(show.join("Featurettes/How it was made.mkv").is_file());
        assert!(show.join("show.wittyinfo").is_file());
        h.step();
        shot(&mut h, &format!("{tag}-tools-sorted"));
    }
}

trait Good {
    fn is_some_and_good(&self) -> bool;
}

impl Good for Option<crate::guide::Report> {
    fn is_some_and_good(&self) -> bool {
        self.as_ref().is_some_and(|r| r.good && r.head.contains("sorted"))
    }
}

#[test]
fn missing_episodes_are_listed_and_kept() {
    let d = tempfile::tempdir().unwrap();
    library(d.path());
    let mut h = harness(vec2(1280.0, 800.0), false, vec![]);
    app(&mut h).setup = None;
    let a = app(&mut h);
    (a.tab, a.tools.view) = (Tab::Tools, View::Missing);
    a.tools_open(d.path().to_path_buf());
    until(&mut h, "looked at", |a| a.settled() && a.tools.sets.is_some());
    let a = app(&mut h);
    let s = a.tools.sets.as_ref().unwrap()[0].clone();
    let ep = |season, number, title: &str, aired: &str| Ep { id: format!("{season}-{number}"), season, number, title: title.into(), aired: aired.into(), ..Ep::default() };
    let list = Order {
        eps: vec![
            ep(1, 1, "Fog", "2019-03-01"),
            ep(1, 2, "Ropes", "2019-03-08"),
            ep(1, 3, "Salt", "2019-03-15"),
            ep(2, 1, "Ice", "2020-03-01"),
            ep(2, 2, "Thaw", "2020-03-08"),
            ep(3, 1, "Landfall", "2090-01-01"),
            ep(0, 1, "The Winter Boat", "2019-12-24"),
            ep(0, 2, "The Other Boat", "2020-12-24"),
        ],
        ..Order::default()
    };
    let have = wmr_core::gaps::have(&s);
    let all = wmr_core::gaps::find(&s, &have, "tvmaze", &list, "2026-12-30");
    a.tools_came(Came::Gaps(s.dir.clone(), Ok(vec![("tvmaze", all)])));
    (0..3).for_each(|_| h.step());
    let _ = h.get_by_label("4 episodes are missing.");
    shot(&mut h, "tools-missing");
    h.get_by_label("Ignore S01E03").click();
    h.step();
    until(&mut h, "remembered", |a| a.settled());
    assert_eq!(wmr_core::gaps::unwanted(&s.witty), [(1, 3)].into());
    (0..3).for_each(|_| h.step());
    let _ = h.get_by_label("3 episodes are missing.");
    h.get_by_label("Save this list").click();
    h.step();
    until(&mut h, "saved", |a| a.settled() && a.tools.report.as_ref().is_some_and(|r| r.good));
    assert_eq!(wmr_core::gaps::kept(&s.witty).unwrap().2, 3);
}
