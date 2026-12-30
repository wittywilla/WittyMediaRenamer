//! Networks, studios and labels, with logos, in each witty file.

use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use witty_format::Package;
use wmr_core::companies::{Company, Logo, picture};
use wmr_core::lookup::{Found, Person};
use wmr_core::metadata::{self, About, Mode, Written};
use wmr_core::model::{Info, Kind};
use wmr_core::titles::Names;

fn png(shade: u8) -> Vec<u8> {
    let mut out = Vec::new();
    image::RgbaImage::from_pixel(8, 4, image::Rgba([shade, 90, 90, 255]))
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

fn load(p: &Path) -> (Package, Value) {
    let p = Package::load(&std::fs::read(p).unwrap()).unwrap();
    let v = Value::Object(p.doc.manifest.clone());
    (p, v)
}

fn company(name: &str, role: &str, logo: Logo) -> Company {
    Company { name: name.into(), role: role.into(), ids: [("wikidata".to_owned(), "Q5".to_owned())].into(), logo }
}

fn write(file: &Path, info: &Info, f: &Found, own: Option<&Names>) -> Written {
    let a = About { info, found: Some(f), ep: None, names: own, titles: None, orders: &[] };
    let w = metadata::write(file, &a, Mode::Witty, true);
    assert!(w.problems.is_empty(), "{:?}", w.problems);
    w
}

#[test]
fn in_every_kind_of_file() {
    let d = tempfile::tempdir().unwrap();
    let (one, two) = (d.path().join("one.png"), d.path().join("two.png"));
    std::fs::write(&one, png(10)).unwrap();
    std::fs::write(&two, png(200)).unwrap();
    for (kind, name, ext, roles) in [
        (Kind::Movie, "a.mkv", "wittyinfo", ["studio", "distributor"]),
        (Kind::Music, "b.flac", "wittyaudio", ["label", "publisher"]),
        (Kind::Game, "c.sfc", "wittyplay", ["publisher", "developer"]),
    ] {
        let file = d.path().join(name);
        std::fs::write(&file, "x").unwrap();
        let info = Info { kind, title: "Wind Town".into(), system: "Super Nintendo".into(), ..Info::default() };
        // The same company twice: one entry, one logo, two credits.
        let companies = vec![company("Lantern Works", roles[0], Logo::File(one.clone())), company("Lantern Works", roles[1], Logo::File(one.clone())), company("Far & Wide", roles[1], Logo::None)];
        let f = Found {
            kind,
            title: "Wind Town".into(),
            studios: vec!["Lantern Works".into()],
            people: vec![Person { name: "Ada Vale".into(), role: "director".into(), character: String::new() }],
            names: Arc::new(Names { companies, ..Names::default() }),
            ..Found::default()
        };
        write(&file, &info, &f, None);
        let out = file.with_extension(ext);
        let (p, v) = load(&out);
        assert_eq!(p.files.keys().filter(|k| k.starts_with("images/companies/")).collect::<Vec<_>>(), ["images/companies/lantern-works.png"]);
        let back = metadata::names_there(&file, &info).0.unwrap();
        let got: Vec<_> = back.companies.iter().map(|c| (c.name.as_str(), c.role.as_str(), c.logo != Logo::None)).collect();
        assert_eq!(got, [("Lantern Works", roles[0], true), ("Lantern Works", roles[1], true), ("Far & Wide", roles[1], false)], "{v:#}");
        assert_eq!(back.companies[0].ids["wikidata"], "Q5");
        assert!(!back.own_companies);
        assert_eq!(picture(&back.companies[0].logo, metadata::witty_beside(&file, &info).as_ref()).unwrap(), p.files["images/companies/lantern-works.png"]);
        if kind == Kind::Movie {
            assert_eq!(v["credits"].as_array().unwrap().len(), 4, "a director and three of companies");
            assert_eq!(v["people"].as_array().unwrap().len(), 3);
        } else {
            assert_eq!(v["details"]["publisher"], "Lantern Works");
        }
        // Again: nothing changes.
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(write(&file, &info, &f, None).changed, 0);
        assert_eq!(std::fs::read(&out).unwrap(), bytes);

        // By hand: another logo, one gone, one new. Asking again leaves it so.
        let mut mine = back.clone();
        mine.own_companies = true;
        mine.companies = vec![company("Lantern Works", roles[0], Logo::File(two.clone())), company("Third", roles[1], Logo::None)];
        write(&file, &info, &f, Some(&mine));
        write(&file, &info, &f, None);
        let (p, v) = load(&out);
        let back = metadata::names_there(&file, &info).0.unwrap();
        assert!(back.own_companies);
        assert_eq!(back.companies.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Lantern Works", "Third"]);
        let logos: Vec<_> = p.files.iter().filter(|(k, _)| k.starts_with("images/companies/")).collect();
        assert_eq!(logos.len(), 1, "the old logo is gone");
        assert_eq!(image::load_from_memory(logos[0].1).unwrap().to_rgba8().get_pixel(0, 0)[0], 200);
        if kind == Kind::Movie {
            assert!(v["credits"].as_array().unwrap().iter().any(|c| c["role"] == "director"));
            assert_eq!(v["details"]["studios"], json!(["Lantern Works"]));
        }
        // And all of them away.
        mine.companies.clear();
        write(&file, &info, &f, Some(&mine));
        write(&file, &info, &f, None);
        let (p, v) = load(&out);
        assert!(!p.files.keys().any(|k| k.starts_with("images/companies/")));
        assert!(metadata::names_there(&file, &info).0.unwrap().companies.is_empty(), "{v:#}");
    }
}

#[test]
fn a_show_has_them_once_and_a_strangers_words_stay() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("Wind Town (2019)/Season 01");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Wind Town - S01E01.mkv");
    std::fs::write(&file, "x").unwrap();
    let info = Info { kind: Kind::Episode, title: "Wind Town".into(), season: Some(1), episodes: vec![1], ..Info::default() };
    let f = Found {
        kind: Kind::Episode,
        title: "Wind Town".into(),
        names: Arc::new(Names { companies: vec![company("Harbor TV", "network", Logo::None)], ..Names::default() }),
        ..Found::default()
    };
    write(&file, &info, &f, None);
    let show = d.path().join("Wind Town (2019)/show.wittyinfo");
    let (mut p, v) = load(&show);
    assert_eq!(v["credits"][0]["role"], "x-network");
    assert!(load(&file.with_extension("wittyinfo")).1["credits"].is_null());
    // Someone wrote more about it, and a logo that points nowhere.
    p.change(|m| m["people"][0]["about"] = "On the air since 1961.".into()).unwrap();
    std::fs::write(&show, p.to_bytes().unwrap()).unwrap();
    let logo = d.path().join("l.png");
    std::fs::write(&logo, png(1)).unwrap();
    let f = Found { names: Arc::new(Names { companies: vec![company("Harbor TV", "network", Logo::File(logo.clone()))], ..Names::default() }), ..f };
    write(&file, &info, &f, None);
    let (p, v) = load(&show);
    assert_eq!(v["people"][0]["about"], "On the air since 1961.");
    assert!(p.files.contains_key("images/companies/harbor-tv.png") && v["people"][0]["picture"].is_string());
    // Something that is no picture is left out and said.
    std::fs::write(&logo, "<svg onload='x'>").unwrap();
    let mine = Names { companies: vec![company("Harbor TV", "network", Logo::File(logo))], own_companies: true, ..Names::default() };
    let a = About { info: &info, found: Some(&f), ep: None, names: Some(&mine), titles: None, orders: &[] };
    let w = metadata::write(&file, &a, Mode::Witty, true);
    assert_eq!(w.problems.len(), 1, "{:?}", w.problems);
}

#[test]
fn many_taken_ids_take_no_time() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("a.mkv");
    std::fs::write(&file, "x").unwrap();
    let info = Info { kind: Kind::Movie, title: "Wind Town".into(), ..Info::default() };
    let f = Found { kind: Kind::Movie, title: "Wind Town".into(), names: Arc::new(Names { companies: (0..30).map(|n| company(&format!("Works {n}"), "studio", Logo::None)).collect(), ..Names::default() }), ..Found::default() };
    write(&file, &info, &Found { names: Arc::default(), ..f.clone() }, None);
    let out = file.with_extension("wittyinfo");
    let (mut p, _) = load(&out);
    let ids: Vec<Value> = (1..=1000).map(|n| json!({"id": format!("company{n}"), "name": format!("Someone {n}")})).collect();
    p.change(|m| drop(m.insert("people".into(), ids.into()))).unwrap();
    std::fs::write(&out, p.to_bytes().unwrap()).unwrap();
    let t = std::time::Instant::now();
    write(&file, &info, &f, None);
    assert!(t.elapsed().as_secs() < 8, "{:?}", t.elapsed());
    assert_eq!(metadata::names_there(&file, &info).0.unwrap().companies.len(), 30);
}

/// Asks the real services, without a key. The names come from outside: "Title|year".
#[test]
#[ignore = "asks the internet"]
fn live() {
    use wmr_core::{job, settings::Settings};
    let st = Settings::default();
    for (var, kind) in [("WMR_FILM", Kind::Movie), ("WMR_SHOW", Kind::Episode), ("WMR_GAME", Kind::Game), ("WMR_SONG", Kind::Music)] {
        let Ok(t) = std::env::var(var) else { continue };
        let mut p = t.split('|');
        let title = p.next().unwrap().to_owned();
        let more = p.next().unwrap_or_default().to_owned();
        let info = Info { kind, title, year: more.parse().ok(), artist: if kind == Kind::Music { more } else { String::new() }, season: Some(1), episodes: vec![1], ..Info::default() };
        let t0 = std::time::Instant::now();
        let f = if kind == Kind::Game {
            let mut f = Found { kind, title: info.title.clone(), source: wmr_core::lookup::Source::GameList, ..Found::default() };
            wmr_core::companies::fill(&st, &info.title, &mut f);
            Some(f)
        } else {
            job::find(&st, Path::new("x"), &info).unwrap().1
        };
        let f = f.expect("found");
        println!("{} {:?} in {:?}, title logo: {}", f.title, f.source, t0.elapsed(), !f.logo.is_empty());
        for c in &f.names.companies {
            let b = if c.logo == Logo::None { "no logo".into() } else { picture(&c.logo, None).map_or_else(|e| e, |b| format!("{} bytes", b.len())) };
            println!("  {} {}: {b}", c.role, c.name);
        }
    }
}
