//! New files in a watched folder get their names, when it is sure what they are.

mod common;

use std::sync::atomic::AtomicBool;

use common::Bench;
use wmr_core::lookup::Found;
use wmr_core::model::Kind;
use wmr_core::record::Db;
use wmr_core::settings::Settings;
use wmr_flow::names::{Known, Namer};
use wmr_flow::{Flow, Folder, Output, Running};

#[test]
fn names_what_is_new_and_sure() {
    let b = Bench::new();
    let o = b.office(Output::Beside, Flow { on: false, ..Flow::new("None") });
    o.set_folders(&[Folder { settle: 0, ..o.folders().unwrap().remove(0) }]).unwrap();
    let f = b.films();
    let put = |n: &str| std::fs::write(f.join(n), n).unwrap();
    put("old.film.2001.mkv");
    o.set_names(true).unwrap();
    let ask = |_: &Settings, p: &std::path::Path, i: &wmr_core::model::Info| -> Result<Known, String> {
        let sure = p.to_string_lossy().contains("lantern");
        Ok(sure.then(|| {
            (Found { kind: Kind::Movie, title: "Paper Lantern".into(), year: i.year, ..Found::default() }, Vec::new())
        }))
    };
    let st = Settings { metadata: wmr_core::metadata::Mode::None, record_files: false, ..Settings::default() };
    let mut db = Db::at(&b.data().join("renames.sqlite")).unwrap();
    let (mut n, stop) = (Namer::default(), AtomicBool::new(false));
    let mut round = |db: &mut Db| {
        n.hurry();
        n.round(&o, &st, &ask, Some(db), &stop).unwrap()
    };
    assert_eq!(round(&mut db), 0, "what was there stays");
    put("paper.lantern.2020.1080p.mkv");
    put("who.knows.mkv");
    o.set_running(Running::No).unwrap();
    assert_eq!(round(&mut db), 0, "paused");
    o.set_running(Running::Yes).unwrap();
    let n = round(&mut db);
    assert_eq!(n, 1, "{:?}", o.named(true, 9));
    let (named, left) = (o.named(false, 9).unwrap(), o.named(true, 9).unwrap());
    assert!(
        named.len() == 1
            && named[0].0.is_file()
            && named[0].0.to_string_lossy().contains("/Paper Lantern (2020)/Paper Lantern (2020)"),
        "{named:?}"
    );
    assert!(left.len() == 1 && left[0].0.ends_with("who.knows.mkv") && left[0].0.is_file());
    assert!(f.join("old.film.2001.mkv").is_file());
    // Taken back, it stays taken back.
    let id = db.rows("", 9).unwrap().remove(0).batch;
    let mut batch = db.batch(&id).unwrap().unwrap();
    assert!(wmr_core::job::undo(&mut batch, &st, Some(&mut db)).is_empty());
    assert!(f.join("paper.lantern.2020.1080p.mkv").is_file());
    assert_eq!(round(&mut db), 0);
}
