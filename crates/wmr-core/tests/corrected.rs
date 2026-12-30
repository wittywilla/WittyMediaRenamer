//! What a person corrects takes everything of the wrong title with it.
use std::fs::{self, File};
use std::path::Path;
use std::time::{Duration, SystemTime};
use wmr_core::job::{self, Numbering};
use wmr_core::lookup::{Ep, Found, Order};
use wmr_core::metadata::{About, Mode, write};
use wmr_core::model::{Info, Kind};

fn order(shift: u32) -> Order {
    let eps = (1..=4)
        .map(|n| Ep { id: format!("e{n}"), season: 1, number: (n + shift - 1) % 4 + 1, title: format!("Part {n}"), ..Ep::default() })
        .collect();
    Order { key: if shift == 0 { "aired" } else { "dvd" }.into(), label: "One".into(), eps, ..Order::default() }
}

fn show(year: i32, score: f32) -> Found {
    Found { id: year.to_string(), kind: Kind::Episode, title: "Harbour Lights".into(), year: Some(year as _), score: score as _, ..Found::default() }
}

#[test]
fn another_number_brings_its_own_title() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("Harbour Lights S01E01.mkv");
    fs::write(&p, "x").unwrap();
    let orders = [order(0), order(1)];
    let mut it = job::Item::new(p, None);
    job::take(&mut it, &show(2019, 1.0), &orders, &Numbering::default());
    assert_eq!(it.info.episode_title, "Part 1");
    it.info.episodes = vec![3];
    job::corrected(&mut it, &orders, &Numbering::default());
    assert_eq!((it.info.episode_title.as_str(), it.ep.as_ref().unwrap().id.as_str()), ("Part 3", "e3"));
    // Another order chosen later starts from the corrected episode.
    job::take(&mut it, &show(2019, 1.0), &orders, &Numbering { from: "aired".into(), to: "dvd".into() });
    assert_eq!((it.info.episode_title.as_str(), it.info.episodes.clone()), ("Part 3", vec![4]));
    it.info.episodes = vec![9];
    job::corrected(&mut it, &orders, &Numbering::default());
    assert!(it.ep.is_none() && it.info.episode_title.is_empty() && !it.problem.is_empty());
}

#[test]
fn two_of_one_name_are_for_a_person() {
    let two = [show(2019, 0.98), show(1999, 0.97)];
    let mut i = Info { kind: Kind::Episode, title: "Harbour Lights".into(), ..Info::default() };
    assert!(job::tied(&i, &two));
    assert!(!job::tied(&i, &[show(2019, 0.98), show(2018, 0.98)]), "the same one at two services");
    i.year = two[0].year;
    assert!(!job::tied(&i, &two));
}

#[test]
fn each_episode_has_its_part_and_only_our_pictures_go() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("Harbour Lights S01E01-E02.mkv");
    fs::write(&file, "x").unwrap();
    let orders = [order(0)];
    let save = |n: usize, more: bool| {
        let e = &orders[0].eps[n];
        let i = Info { kind: Kind::Episode, title: "Harbour Lights".into(), season: Some(1), episodes: if more { vec![1, 2] } else { vec![e.number] }, episode_title: e.title.clone(), ..Info::default() };
        let f = show(2019, 1.0);
        write(&file, &About { info: &i, found: Some(&f), ep: Some(e), names: None, titles: None, orders: &orders }, Mode::Standard, false)
    };
    save(0, true);
    let nfo = file.with_extension("nfo");
    let text = fs::read_to_string(&nfo).unwrap();
    assert_eq!(text.matches("<episodedetails>").count(), 2, "{text}");
    assert!(text.contains("Part 1") && text.contains("Part 2"));

    let pic = d.path().join("Harbour Lights S01E01-E02-thumb.jpg");
    let dated = |p: &Path, t: SystemTime| File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
    let then = SystemTime::now() - Duration::from_secs(9000);
    // One added a good while later is a person's own.
    fs::write(&pic, "own").unwrap();
    dated(&nfo, then);
    save(2, false);
    assert!(pic.exists());
    // One saved with it was the wrong episode's.
    dated(&nfo, then);
    dated(&pic, then + Duration::from_secs(2));
    save(3, false);
    assert!(!pic.exists());
}
