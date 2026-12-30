//! Info and pictures can each be left out, whatever they are saved for.
use std::fs;
use wmr_core::lookup::Found;
use wmr_core::metadata::{About, Mode, Want, write};
use wmr_core::model::{Info, Kind};

#[test]
fn each_part_can_be_left_out() {
    let i = Info { kind: Kind::Movie, title: "Night Ferry".into(), year: Some(1987), ..Info::default() };
    let f = Found { kind: Kind::Movie, title: "Night Ferry".into(), year: Some(1987), overview: "A crossing in fog.".into(), genres: vec!["Drama".into()], ..Found::default() };
    let a = About { info: &i, found: Some(&f), ep: None, names: None, titles: None, orders: &[] };
    for info in [true, false] {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("Night Ferry (1987).mkv");
        fs::write(&file, "x").unwrap();
        let w = write(&file, &a, Mode::Both, Want { info, pictures: false });
        assert!(w.problems.is_empty(), "{:?}", w.problems);
        assert_eq!(file.with_extension("nfo").exists(), info);
        // The Witty file still says which film it belongs to.
        let p = witty_format::file::Package::load(&fs::read(file.with_extension("wittyinfo")).unwrap()).unwrap();
        let text = format!("{:?}", p.doc);
        assert!(text.contains("Night Ferry"));
        assert_eq!(text.contains("A crossing in fog."), info);
    }
}
