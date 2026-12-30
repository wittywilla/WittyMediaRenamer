//! "Wrong title? Search again" against a made-up service on this computer. The titles belong to everyone: the series of 1954 and
//! the films of 1921 to 1923. The posters are drawn here.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Once};
use std::time::Duration;

use eframe::egui::{Key, Modifiers, Vec2, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use wmr_core::lookup::{Found, Source};
use wmr_core::model::Kind;
use wmr_core::settings::Layout;

use crate::app::App;
use crate::tests::{H, app, harness, planned, put, shot, until};

/// A sky, a moon, a hill and a house: another for each number, `wide` over `high`.
fn poster(n: u32, wide: u32, high: u32) -> Vec<u8> {
    let sky = [[38, 52, 92], [120, 58, 48], [32, 88, 84], [92, 72, 120], [142, 108, 52], [60, 60, 66]][n as usize % 6];
    let i = image::RgbImage::from_fn(wide, high, |x, y| {
        let (u, v) = (x as f32 / wide as f32, y as f32 / high as f32);
        let moon = ((u - 0.25 - 0.08 * n as f32 % 0.5).powi(2) + ((v - 0.24) * high as f32 / wide as f32).powi(2)).sqrt() < 0.13;
        let hill = v > 0.72 - 0.10 * (u * 5.0 + n as f32).sin();
        let house = (0.55..0.80).contains(&u) && v > 0.46 && v < 0.8 || (v > 0.36 && v <= 0.46 && (u - 0.675).abs() < (v - 0.36) * 1.6);
        let lit = (0.60..0.66).contains(&u) && (0.52..0.58).contains(&v);
        if lit || moon {
            image::Rgb([244, 226, 160])
        } else if house {
            image::Rgb([24, 22, 30])
        } else if hill {
            image::Rgb(sky.map(|c| c / 3))
        } else {
            image::Rgb(sky.map(|c| (c as f32 * (0.8 + v)).min(255.0) as u8))
        }
    });
    let mut out = Vec::new();
    i.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
    out
}

fn answer(path: &str) -> (u16, Vec<u8>) {
    if let Some(n) = path.strip_prefix("/posters.example.org/slow/") {
        std::thread::sleep(Duration::from_millis(400));
        return (200, poster(n.parse().unwrap_or(0), 120, 180));
    }
    if let Some(n) = path.strip_prefix("/posters.example.org/") {
        return n.parse().map_or((404, Vec::new()), |n| (200, poster(n, 240, 360)));
    }
    let episodes = r#"[{"id":11,"season":1,"number":1,"name":"One","type":"regular"},{"id":12,"season":2,"number":1,"name":"Two","type":"regular"}]"#;
    let s = match path.split('?').next().unwrap_or_default() {
        "/api.tvmaze.com/shows/1/seasons" => r#"[{"number":1,"episodeOrder":39}]"#,
        "/api.tvmaze.com/shows/2/seasons" => r#"[{"number":1,"episodeOrder":15},{"number":2,"episodeOrder":15},{"number":3,"episodeOrder":null}]"#,
        "/api.tvmaze.com/shows/2" => r#"{"id":2,"name":"The Adventures of Sherlock Holmes"}"#,
        "/api.tvmaze.com/shows/2/episodes" => episodes,
        _ => "null",
    };
    (200, s.as_bytes().to_vec())
}

fn talk(mut c: TcpStream) -> Option<()> {
    let mut r = BufReader::new(c.try_clone().ok()?);
    let mut first = String::new();
    r.read_line(&mut first).ok()?;
    let mut l = String::new();
    while r.read_line(&mut l).ok()? > 0 && !l.trim().is_empty() {
        l.clear();
    }
    let (status, b) = answer(first.split(' ').nth(1)?);
    write!(c, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len()).ok()?;
    c.write_all(&b).ok()
}

pub fn serve() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        wmr_core::net::fake::answer_from(Some(l.local_addr().unwrap().port()));
        std::thread::spawn(move || l.incoming().flatten().for_each(|c| drop(std::thread::spawn(move || talk(c)))));
    });
}

const FIRST: &str = "The great detective and Doctor Watson take rooms in Baker Street, and the first of their cases comes up the stairs. Filmed in Paris, with stories written for the series.";

/// Scrolls to a result, which takes a few frames.
fn bring(h: &mut H, n: &str) {
    h.get_by_label_contains(n).scroll_to_me();
    (0..40).for_each(|_| h.step());
}

fn results() -> Vec<Found> {
    let f = |source, id: &str, title: &str, year, score, pic: &str| Found {
        source,
        id: id.into(),
        kind: Kind::Episode,
        title: title.into(),
        year: Some(year),
        score,
        thumb: if pic.is_empty() { String::new() } else { format!("https://posters.example.org/{pic}") },
        ..Found::default()
    };
    let tmdb = |f: Found, seasons, episodes| Found { seasons: Some(seasons), episodes: Some(episodes), ..f };
    vec![
        Found { overview: FIRST.into(), network: "Syndicated".into(), genres: vec!["Crime".into(), "Mystery".into()], ..f(Source::TvMaze, "1", "Sherlock Holmes", 1954, 1.0, "0") },
        Found { overview: FIRST.into(), ..tmdb(f(Source::Tmdb, "21", "Sherlock Holmes", 1954, 1.0, "1"), 1, 39) },
        Found { overview: "Fifteen short films after the stories.".into(), ..f(Source::TvMaze, "2", "The Adventures of Sherlock Holmes", 1921, 0.62, "2") },
        tmdb(f(Source::Tmdb, "22", "The Adventures of Sherlock Holmes", 1921, 0.61, "3"), 1, 15),
        // A picture that isn't there, and none at all.
        tmdb(f(Source::Tmdb, "23", "The Further Adventures of Sherlock Holmes", 1922, 0.58, "gone"), 1, 15),
        f(Source::TvMaze, "3", "The Further Adventures of Sherlock Holmes", 1922, 0.57, "slow/4"),
        f(Source::TvMaze, "4", "The Last Adventures of Sherlock Holmes", 1923, 0.55, ""),
        f(Source::TvMaze, "5", "The Hound of the Baskervilles", 1921, 0.2, "5"),
        f(Source::TvMaze, "6", "The Sign of Four", 1923, 0.1, "slow/6"),
    ]
}

fn open(size: Vec2, light: bool, l: Option<Layout>) -> (tempfile::TempDir, H) {
    let d = tempfile::tempdir().unwrap();
    put(d.path(), &["tv/sherlock.holmes.s01e01.1080p.mkv", "tv/sherlock.holmes.s01e02.1080p.mkv", "films/A Trip to the Moon (1902).mkv", "films/Nosferatu (1922).mkv"]);
    let mut h = harness(size, light, vec![d.path().to_path_buf()]);
    if let Some(l) = l {
        app(&mut h).st.layout = l;
    }
    planned(&mut h, 4);
    let a = app(&mut h);
    let all = Arc::new(results());
    for r in a.rows.iter_mut().filter(|r| r.name.contains("holmes")) {
        wmr_core::job::take(Arc::make_mut(&mut r.item), &all[0], &[], &Default::default());
        r.cands = all.clone();
    }
    a.plan();
    until(&mut h, "planned", App::settled);
    let a = app(&mut h);
    let at = a.view.iter().position(|i| a.rows[*i].name.contains("s01e01")).unwrap();
    a.pick(at, false, false);
    // In Covers the results are opened under the file.
    a.open_part(crate::side::Part::Search);
    h.step();
    until(&mut h, "pictures and facts", |a| a.results.at_rest());
    (d, h)
}

/// In the compact layout the results are one press away.
fn edit(h: &mut H) {
    h.get_by_label("Edit").click();
    h.step();
    h.step();
}

#[test]
fn drawn_in_each_layout() {
    for (l, tag) in [(Layout::Covers, "covers"), (Layout::Compact, "compact")] {
        for (size, light, how) in [(vec2(1280.0, 800.0), false, "dark"), (vec2(1280.0, 800.0), true, "light"), (vec2(900.0, 560.0), false, "small")] {
            let (_d, mut h) = open(size, light, Some(l));
            shot(&mut h, &format!("{tag}-results-{how}"));
            if l == Layout::Compact {
                edit(&mut h);
                shot(&mut h, &format!("{tag}-edit-{how}"));
            }
            if how == "small" {
                bring(&mut h, "from TMDB, fits 100%");
                until(&mut h, "pictures", |a| a.results.at_rest());
                shot(&mut h, &format!("{tag}-results-small-down"));
            }
            assert!(app(&mut h).results.counts().0 > 0, "{l:?} {how}: no poster came");
        }
    }
}

#[test]
fn told_apart_and_chosen() {
    let (_d, mut h) = open(vec2(1280.0, 1000.0), false, None);
    // Two of the same name and year: a screen reader hears which is which.
    let on = h.get_by_label("Sherlock Holmes, 1954, from TVmaze, fits 100%");
    assert!(on.accesskit_node().toggled().is_some());
    h.get_by_label("Sherlock Holmes, 1954, from TMDB, fits 100%");
    // Seasons weren't in the results of the search: they were asked for, once for the chosen one.
    until(&mut h, "seasons", |a| a.results.known_of(Source::TvMaze, "1").is_some_and(|f| f.seasons == Some(1) && f.episodes == Some(39)));
    // Three of each service, until the rest is asked for.
    assert!(h.query_by_label_contains("The Sign of Four").is_none());
    h.get_by_label("3 more from TVmaze").click_accesskit();
    h.step();
    h.step();
    h.get_by_label_contains("The Sign of Four");
    h.get_by_label("Show fewer").click_accesskit();
    h.step();
    h.step();
    assert!(h.query_by_label_contains("The Sign of Four").is_none());
    let at = |h: &H, n: &str| h.get_by_label_contains(n).rect();
    let n = "The Adventures of Sherlock Holmes, 1921, from TVmaze";
    // Pointed at: more of it, and still nothing is changed.
    bring(&mut h, n);
    let p = at(&h, n).center();
    h.hover_at(p);
    h.step();
    until(&mut h, "more about it", |a| a.results.known_of(Source::TvMaze, "2").is_some_and(|f| f.seasons == Some(3) && f.episodes.is_none()));
    shot(&mut h, "results-pointed-at");
    h.get_by_label_contains(n).click();
    h.step();
    until(&mut h, "taken for both", |a| a.rows.iter().filter(|r| r.item.found.as_ref().is_some_and(|f| f.id == "2" && f.source == Source::TvMaze)).count() == 2 && a.settled());
    assert!(app(&mut h).rows.iter().filter(|r| r.name.contains("holmes")).all(|r| r.cands.len() == 9));
}

/// Pictures that take long, or never come, are nothing a person waits for.
#[test]
fn typing_goes_on_while_posters_come() {
    let (_d, mut h) = open(vec2(1280.0, 1000.0), false, None);
    let a = app(&mut h);
    let many: Vec<Found> = (0..60).map(|n| Found { id: format!("9{n}"), thumb: format!("https://posters.example.org/slow/{}", 100 + n), ..results()[0].clone() }).collect();
    a.rows.iter_mut().for_each(|r| r.cands = Arc::new(many.clone()));
    let (id, source) = (a.rows[a.current().unwrap()].id, Source::TvMaze);
    a.results.open.insert((id, source));
    (0..3).for_each(|_| h.step());
    assert!(!app(&mut h).results.at_rest());
    // Two pictures' time, had they been waited for one after the other.
    let t = std::time::Instant::now();
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    h.step();
    h.event(eframe::egui::Event::Text("holmes".into()));
    h.step();
    h.step();
    assert!(t.elapsed() < Duration::from_millis(1200), "{:?}", t.elapsed());
    // Only what is in sight is fetched, not all sixty.
    until(&mut h, "those in sight", |a| a.results.at_rest());
    let (here, _) = app(&mut h).results.counts();
    assert!((1..45).contains(&here), "{here}");
}

/// The panel keeps its width, however long the list is looked at.
#[test]
fn the_panel_stays_as_wide() {
    for l in Layout::ALL {
        for with in [false, true] {
            let (_d, mut h) = open(vec2(900.0, 560.0), false, Some(l));
            (app(&mut h).groups.more, app(&mut h).groups.part) = (true, None);
            if !with {
                app(&mut h).rows.iter_mut().for_each(|r| r.cands = Arc::new(Vec::new()));
            }
            if l == Layout::Compact {
                edit(&mut h);
            }
            (0..5).for_each(|_| h.step());
            let wide = |h: &H| h.get_by_label("Wrong title? Search again").rect();
            let before = wide(&h);
            (0..60).for_each(|_| h.step());
            assert_eq!(before.left(), wide(&h).left(), "{l:?} {with}");
        }
    }
}

/// Nothing at the foot goes under the main button, whatever the width.
#[test]
fn the_foot_fits() {
    for w in [900.0, 1000.0, 1100.0, 1280.0, 1700.0] {
        for l in Layout::ALL {
            let (_d, mut h) = open(vec2(w, 700.0), false, Some(l));
            app(&mut h).st.output = "/Volumes/Archive/A long name for a folder".into();
            app(&mut h).guesses_too = true;
            (0..4).for_each(|_| h.step());
            let end = h.get_by_label("Rename 4 files").rect().left();
            for n in ["More…", "Format…"] {
                assert!(h.get_by_label(n).rect().right() <= end, "{w} {l:?}: {n}");
            }
        }
    }
    let (_d, mut h) = open(vec2(900.0, 560.0), false, Some(Layout::Covers));
    h.get_by_label("More…").click();
    h.step();
    h.step();
    h.get_by_label("Video format").click();
    h.step();
    h.step();
    // It stays open for the next one.
    h.get_by_label("Pictures");
    assert!(app(&mut h).st.keep_format);
}
