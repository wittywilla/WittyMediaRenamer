//! Names in other languages, by service and by hand: in all three witty files, and what happens when they are written
//! again.

use std::path::Path;
use std::sync::Arc;

use serde_json::Value;
use wmr_core::lookup::{Ep, Found};
use wmr_core::metadata::{self, About, Mode};
use wmr_core::model::{Info, Kind};
use wmr_core::titles::{Names, Other, Service, Title};

fn t(lang: &str, text: &str) -> Title {
    Title { lang: lang.into(), text: text.into(), ..Title::default() }
}

fn load(p: &Path) -> Value {
    Value::Object(witty_format::Package::load(&std::fs::read(p).unwrap()).unwrap().doc.manifest.clone())
}

fn names() -> Names {
    Names {
        titles: vec![t("en", "Wind Town"), t("de", "Windstadt"), t("ja-Latn", "Kaze no Machi"), t("ja", "風の町"), t("sv", "Wind Town")],
        services: vec![
            Service { source: "tmdb".into(), id: "5".into(), title: "Wind Town".into(), original: "風の町".into(), chosen: true, fetched: "2026-12-29T10:00:00Z".into(), ..Service::default() },
            Service { source: "tvdb".into(), id: "9".into(), title: "The Wind Town".into(), ..Service::default() },
        ],
        others: vec![Other { title: "WT".into(), note: "Working title".into(), ..Other::default() }],
        ..Names::default()
    }
}

const X: &str = "/extensions/wittymediarenamer.names";

#[test]
fn in_every_kind_of_file() {
    let d = tempfile::tempdir().unwrap();
    for (kind, name, ext) in [(Kind::Movie, "a.mkv", "wittyinfo"), (Kind::Music, "b.flac", "wittyaudio"), (Kind::Game, "c.sfc", "wittyplay"), (Kind::Creator, "d.mp4", "wittyinfo")] {
        let file = d.path().join(name);
        std::fs::write(&file, "x").unwrap();
        let info = Info { kind, title: "Wind Town".into(), system: "Super Nintendo".into(), ..Info::default() };
        let f = Found { kind, title: "Wind Town".into(), names: Arc::new(names()), ..Found::default() };
        let mut a = About { info: &info, found: Some(&f), ep: None, names: None, titles: None, orders: &[] };
        let w = metadata::write(&file, &a, Mode::Witty, false);
        assert!(w.problems.is_empty(), "{:?}", w.problems);
        let out = file.with_extension(ext);
        let v = load(&out);
        assert_eq!(v["language"], "en");
        assert_eq!(v["translations"]["de"]["details"]["title"], "Windstadt");
        assert_eq!(v["translations"]["ja-Latn"]["details"]["title"], "Kaze no Machi");
        let keys: Vec<&String> = v["translations"].as_object().unwrap().keys().collect();
        assert_eq!(keys, ["de", "ja", "ja-Latn"]);
        assert!(v["translations"]["sv"].is_null() && v["translations"]["en"].is_null(), "{v:#}");
        assert_eq!(v.pointer(X).unwrap()["services"][1]["title"], "The Wind Town");
        assert_eq!(v.pointer(X).unwrap()["others"][0]["note"], "Working title");
        let (back, _) = metadata::names_there(&file, &info);
        let back = back.unwrap();
        assert_eq!((back.titles.len(), &back.services, &back.others), (3, &names().services, &names().others));

        // By hand: one gone, one changed, one new. Asking the services again leaves it so.
        let mut mine = back.clone();
        mine.titles.retain(|t| t.lang != "de");
        mine.titles.push(t("fr", "La ville du vent"));
        mine.services[1].correct("Corrected");
        mine.others.clear();
        a.names = Some(&mine);
        assert!(metadata::write(&file, &a, Mode::Witty, false).problems.is_empty());
        let v = load(&out);
        assert!(v["translations"]["de"].is_null() && v["translations"]["fr"]["details"]["title"] == "La ville du vent");
        a.names = None;
        metadata::write(&file, &a, Mode::Witty, false);
        let v = load(&out);
        let s = &v.pointer(X).unwrap()["services"];
        assert_eq!((&s[1]["title"], &s[1]["correction"]["title"]), (&"The Wind Town".into(), &"Corrected".into()));
        assert!(s[0]["chosen"] == true && s[1]["chosen"].is_null() && s[1]["original"].is_null());
        assert_eq!(s[0]["fetched"], "2026-12-29T10:00:00Z");
        // Once the service says the same, nothing is left to correct.
        let mut same = names();
        same.services[1].title = "Corrected".into();
        let g = Found { names: Arc::new(same), ..f.clone() };
        a.found = Some(&g);
        metadata::write(&file, &a, Mode::Witty, false);
        let v = load(&out);
        let s = &v.pointer(X).unwrap()["services"];
        assert!(s[1]["title"] == "Corrected" && s[1]["correction"].is_null(), "{s:#}");
        assert_eq!(v.pointer(X).unwrap()["others"].as_array().unwrap().len(), 0);
        assert_eq!(v["translations"]["fr"]["details"]["title"], "La ville du vent");
    }
}

#[test]
fn a_show_and_its_episode() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("Wind Town/Season 01");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("e.mkv");
    std::fs::write(&file, "x").unwrap();
    let info = Info { kind: Kind::Anime, title: "Wind Town".into(), season: Some(1), episodes: vec![2], episode_title: "The Gate".into(), ..Info::default() };
    let ep = Ep { id: "77".into(), season: 1, number: 2, title: "The Gate".into(), ..Ep::default() };
    let eps = [("77".to_owned(), vec![t("de", "Das Tor")])].into_iter().collect();
    let f = Found { kind: Kind::Anime, title: "Wind Town".into(), names: Arc::new(names()), episode_titles: Arc::new(eps), ..Found::default() };
    let mut a = About { info: &info, found: Some(&f), ep: Some(&ep), names: None, titles: None, orders: &[] };
    let w = metadata::write(&file, &a, Mode::Witty, false);
    assert!(w.problems.is_empty(), "{:?}", w.problems);
    let v = load(&dir.join("e.wittyinfo"));
    assert_eq!(v["translations"]["de"]["details"]["title"], "Das Tor");
    assert!(v["translations"]["ja-Latn"].is_null());
    assert_eq!(v.pointer(X).unwrap()["services"][0]["of"], "show");
    let show = load(&d.path().join("Wind Town/show.wittyinfo"));
    assert_eq!(show["translations"]["de"]["details"]["title"], "Windstadt");
    let (n, e) = metadata::names_there(&file, &info);
    assert_eq!((n.unwrap().titles.len(), e.unwrap().titles), (3, vec![t("de", "Das Tor")]));
    let mine = [t("de", "Die Pforte"), t("es", "La puerta")];
    a.titles = Some(&mine);
    metadata::write(&file, &a, Mode::Witty, false);
    let v = load(&dir.join("e.wittyinfo"));
    assert_eq!((&v["translations"]["de"]["details"]["title"], &v["translations"]["es"]["details"]["title"]), (&"Die Pforte".into(), &"La puerta".into()));
}

/// The name a file had at first stays in all three formats, however often it is renamed.
#[test]
fn the_first_name_is_kept() {
    for (kind, ext) in [(wmr_core::model::Kind::Movie, "wittyinfo"), (wmr_core::model::Kind::Music, "wittyaudio"), (wmr_core::model::Kind::Game, "wittyplay")] {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("Wind Town.bin");
        std::fs::write(&file, "x").unwrap();
        let info = wmr_core::model::Info { kind, title: "Wind Town".into(), system: "snes".into(), ..Default::default() };
        let a = About { info: &info, found: None, ep: None, names: None, titles: None, orders: &[] };
        let was = |n: Option<&str>| {
            let w = metadata::write_with(&file, &a, Mode::Witty, false, n);
            assert!(w.problems.is_empty(), "{:?}", w.problems);
            load(&file.with_extension(ext))["extensions"][metadata::FILE_KEY]["originalName"].clone()
        };
        assert!(was(None).is_null(), "{ext}");
        assert!(was(Some("Wind Town.bin")).is_null(), "{ext}: the same name says nothing");
        assert_eq!(was(Some("wind.town.x.264.bin")), "wind.town.x.264.bin", "{ext}");
        assert_eq!(was(Some("second name.bin")), "wind.town.x.264.bin", "{ext}");
        assert_eq!(was(None), "wind.town.x.264.bin", "{ext}");
    }
}

#[test]
fn the_video_format_stays_as_it_was_written() {
    use wmr_core::{job, settings::Settings, template::Style};
    let name = |file: &str, st: &Settings| {
        let it = job::Item::new(std::path::Path::new("/v").join(file), None);
        job::new_path(&it, st).unwrap().file_name().unwrap().to_string_lossy().into_owned()
    };
    let keep = Settings { keep_format: true, ..Settings::default() };
    for (old, new) in [
        ("The.Glass.Orchard.2011.1080p.BluRay.x.264-GRP.mkv", "The Glass Orchard (2011) - 1080p - x.264.mkv"),
        ("The.Glass.Orchard.2011.1080p.BluRay.H.265-GRP.mkv", "The Glass Orchard (2011) - 1080p - H.265.mkv"),
        ("The Glass Orchard (2011) [1080p] [HEVC].mkv", "The Glass Orchard (2011) - 1080p - HEVC.mkv"),
        ("The.Glass.Orchard.2011.1080p.mkv", "The Glass Orchard (2011) - 1080p.mkv"),
        ("pale.harbor.s03e01.1080p.web.x265-GRP.mkv", "Pale Harbor - S03E01 - x265.mkv"),
        // Named so already, it stays so.
        ("The Glass Orchard (2011) - 1080p - x.264.mkv", "The Glass Orchard (2011) - 1080p - x.264.mkv"),
    ] {
        assert_eq!(name(old, &keep), new);
        assert!(!name(old, &Settings::default()).contains("26"), "{old}");
    }
    // A pattern that has the format isn't given another.
    let own = [("movie".to_owned(), "{title} {video_format}".to_owned())].into();
    let st = Settings { keep_format: true, style: Style::Custom, patterns: own, ..Settings::default() };
    assert_eq!(name("The.Glass.Orchard.2011.x.264-GRP.mkv", &st), "The Glass Orchard x.264.mkv");
    // The number of a part stays last.
    let part = name("The.Glass.Orchard.2011.x265.cd2.mkv", &keep);
    assert!(part.contains("x265") && part.ends_with("part2.mkv"), "{part}");
}
