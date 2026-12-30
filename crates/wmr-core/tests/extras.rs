//! Extras and specials: found in every server's folders, listed, numbered by one service or another, and sorted.

use std::path::Path;

use wmr_core::extras::{self, Sort, With, adopt, find, list, moved, number_by, numbers_from, sorted};
use wmr_core::lookup::{Ep, Order};
use wmr_core::pace::Pacer;
use wmr_core::rename::{Action, apply, undo};

fn put(d: &Path, names: &[&str]) {
    for n in names {
        let p = d.join(n);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, n).unwrap();
    }
}

fn order(eps: &[(u32, &str)]) -> Order {
    let eps = eps.iter().map(|(n, t)| Ep { id: format!("id-{t}"), season: 0, number: *n, title: (*t).into(), ..Ep::default() });
    Order { eps: eps.collect(), ..Order::default() }
}

#[test]
fn a_show_from_folders_to_the_list_and_back() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("Harbor (2019)");
    put(
        &d,
        &[
            "Season 01/Harbor - S01E01 - Fog.mkv",
            "Season 01/Harbor - S01E01-deleted.mkv",
            "Season 01/Featurettes/Bloopers.mkv",
            "Specials/Harbor - S00E01 - The Winter Boat.mkv",
            "Specials/Harbor - S00E01 - The Winter Boat.en.srt",
            "Specials/Before the Harbor.mkv",
            "Extras/How it was made.mkv",
            "Trailers/First look.mkv",
        ],
    );
    let mut s = find(&d).unwrap();
    assert!(s.show && s.title == "Harbor" && s.seasons == [1]);
    assert_eq!(s.extras.len(), 6, "{:#?}", s.extras);
    let at = |s: &extras::Set, t: &str| s.extras.iter().position(|x| x.title == t).unwrap_or_else(|| panic!("{t}: {:#?}", s.extras));
    assert_eq!(s.extras[at(&s, "Bloopers")].with, [With { season: 1, episode: None }]);
    assert_eq!(s.extras[at(&s, "Deleted scene")].with, [With { season: 1, episode: Some(1) }]);
    assert_eq!(s.extras[at(&s, "First look")].sort, Sort::Trailer);
    assert_eq!(s.extras[at(&s, "The Winter Boat")].special.as_ref().unwrap().episode, 1);

    // Two services that don't agree. Either counts for the whole show, or a number is given to just one.
    assert_eq!(numbers_from(&mut s, "tvdb", &order(&[(4, "The Winter Boat"), (1, "Before The Harbor")])), 2);
    assert_eq!(numbers_from(&mut s, "tmdb", &order(&[(2, "The Winter Boat")])), 1);
    let boat = at(&s, "The Winter Boat");
    assert!(s.extras[boat].disputed());
    // The other one lay among the specials without a number.
    assert_eq!(adopt(&mut s), 0, "S00E01 is taken");
    s.extras[boat].special.as_mut().unwrap().episode = 9;
    assert_eq!(adopt(&mut s), 1);
    assert_eq!(number_by(&mut s, "tmdb"), 1);
    assert_eq!(s.extras[boat].special.as_ref().unwrap().episode, 2);
    assert_eq!(number_by(&mut s, "tvdb"), 2);
    // It is a special and goes with an episode too.
    let before = at(&s, "Before the Harbor");
    s.extras[before].with = vec![With { season: 1, episode: Some(1) }];
    s.extras[before].sort = Sort::Short;

    // The same number twice can't be.
    let mut twice = s.clone();
    twice.extras[boat].special.as_mut().unwrap().episode = 1;
    assert!(sorted(&twice, |_| true).unwrap_err().contains("S00E01"));

    let steps = sorted(&s, |_| true).unwrap();
    let (mut batch, bad) = apply(&steps, Action::Move, &Pacer::none(), |_, _| true).unwrap();
    assert!(bad.is_empty(), "{bad:?}");
    for f in [
        "Specials/Harbor - S00E04 - The Winter Boat.mkv",
        "Specials/Harbor - S00E04 - The Winter Boat.en.srt",
        "Specials/Harbor - S00E01 - Before the Harbor.mkv",
        "Season 01/Deleted Scenes/S01E01 - Deleted scene.mkv",
        "Season 01/Featurettes/Bloopers.mkv",
        "Featurettes/How it was made.mkv",
        "Trailers/First look.mkv",
        "Season 01/Harbor - S01E01 - Fog.mkv",
    ] {
        assert!(d.join(f).is_file(), "{f}");
    }
    moved(&mut s, &steps);
    list(&s).unwrap();

    // Read again: all that was set is there, and the file is right by the format.
    let p = witty_format::Package::load(&std::fs::read(d.join("show.wittyinfo")).unwrap()).unwrap();
    assert!(p.doc.report.problems.is_empty(), "{:?}", p.doc.report.problems);
    let again = find(&d).unwrap();
    assert!(again.extras.iter().all(|x| x.listed && !x.missing), "{:#?}", again.extras);
    let x = &again.extras[at(&again, "Before the Harbor")];
    assert_eq!((x.sort, x.with.len(), x.special.as_ref().unwrap().from.as_str()), (Sort::Short, 1, "tvdb"));
    assert_eq!(again.extras[at(&again, "The Winter Boat")].numbers.len(), 2);
    assert!(sorted(&again, |_| true).unwrap().is_empty());

    // Written twice it is the same, and one that is gone from the folder stays listed.
    list(&again).unwrap();
    std::fs::remove_file(d.join("Trailers/First look.mkv")).unwrap();
    let gone = find(&d).unwrap();
    assert!(gone.extras[at(&gone, "First look")].missing && gone.extras.len() == 6);

    assert!(undo(&mut batch, &Pacer::none()).len() <= 1);
    assert!(d.join("Extras/How it was made.mkv").is_file());
}

#[test]
fn a_film_has_extras_and_no_specials() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("Rain (2001)");
    put(&d, &["Rain (2001).mkv", "Rain (2001)-trailer.mkv", "Interviews/The director.mkv"]);
    let s = find(&d).unwrap();
    assert!(!s.show && s.extras.len() == 2 && s.witty.ends_with("Rain (2001).wittyinfo"));
    list(&s).unwrap();
    assert!(find(&d).unwrap().extras.iter().all(|x| x.listed));
    let steps = sorted(&s, |_| true).unwrap();
    assert_eq!(steps.len(), 1);
    assert!(steps[0].to.ends_with("Trailers/Rain (2001).mkv"));
}

#[test]
fn what_is_missing_is_found_and_kept() {
    use wmr_core::gaps;
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("Harbor (2019)");
    put(&d, &["Season 01/Harbor - S01E01-E02 - Fog.mkv", "Season 01/Harbor - S01E04.mkv", "Season 00/Harbor - S00E01 - The Winter Boat.mkv"]);
    let mut s = find(&d).unwrap();
    let ep = |season, number, aired: &str, title: &str| Ep { id: format!("{season}x{number}"), season, number, aired: aired.into(), title: title.into(), ..Ep::default() };
    let list = Order {
        eps: vec![
            ep(1, 1, "2019-01-01", "Fog"),
            ep(1, 2, "2019-01-08", "Ropes"),
            ep(1, 3, "2019-01-15", "Salt"),
            ep(1, 4, "2019-01-22", "Tide"),
            ep(2, 1, "2020-01-01", "Ice"),
            ep(2, 2, "2020-01-08", "Thaw"),
            ep(3, 1, "2031-01-01", "Later"),
            ep(3, 2, "", "Some day"),
            // Another number here than the file has.
            ep(0, 5, "2019-12-24", "The Winter Boat"),
            ep(0, 6, "2020-12-24", "The Other Boat"),
        ],
        ..Order::default()
    };
    numbers_from(&mut s, "tvdb", &list);
    let have = gaps::have(&s);
    assert_eq!(have.iter().copied().collect::<Vec<_>>(), [(1, 1), (1, 2), (1, 4)]);
    let all = gaps::find(&s, &have, "tvdb", &list, "2026-12-30");
    let says: Vec<_> = all.iter().map(|x| (x.season, x.have, x.listed, x.missing.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), x.coming.len())).collect();
    assert_eq!(says, [(1, 3, 4, vec!["Salt"], 0), (2, 0, 2, vec!["Ice", "Thaw"], 0), (3, 0, 0, vec![], 2), (0, 1, 2, vec!["The Other Boat"], 0)]);
    assert!(all[1].whole() && !all[2].whole());
    gaps::keep(&s, "tvdb", &all).unwrap();
    let p = witty_format::Package::load(&std::fs::read(d.join("show.wittyinfo")).unwrap()).unwrap();
    assert!(p.doc.report.problems.is_empty(), "{:?}", p.doc.report.problems);
    let (_, system, n) = gaps::kept(&s.witty).unwrap();
    assert_eq!((system.as_str(), n), ("tvdb", 4));
    // The list of extras is written beside it, not over it.
    list_again(&s);
    assert!(gaps::kept(&s.witty).is_some());
    // One that isn't wanted doesn't count, and that is remembered.
    gaps::keep_unwanted(&s, &[(2, 1)].into()).unwrap();
    let mut all = all;
    gaps::sort_out(&mut all, &gaps::unwanted(&s.witty));
    assert_eq!((all[1].missing.len(), all[1].unwanted.len(), all[0].had.as_slice()), (1, 1, &[1, 2, 4][..]));
    gaps::keep(&s, "tvdb", &all).unwrap();
    assert_eq!(gaps::kept(&s.witty).unwrap().2, 3);
    let p = witty_format::Package::load(&std::fs::read(d.join("show.wittyinfo")).unwrap()).unwrap();
    assert!(p.doc.report.problems.is_empty(), "{:?}", p.doc.report.problems);
}

fn list_again(s: &extras::Set) {
    list(s).unwrap();
}
