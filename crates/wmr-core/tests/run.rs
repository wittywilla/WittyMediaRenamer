//! What one run saves after the names goes again with its undo, and nothing else does.
use std::fs;
use wmr_core::pace::Pacer;
use wmr_core::rename::{self, Action, Step};

#[test]
fn what_came_after_the_names_goes_with_them() {
    let d = tempfile::tempdir().unwrap();
    let at = |n: &str| d.path().join(n);
    fs::write(at("one.mkv"), "film").unwrap();
    // A subtitle with the new name was there before.
    fs::write(at("New One.sv.srt"), "own").unwrap();
    let steps = [Step { from: at("one.mkv"), to: at("New One.mkv"), info: None }];
    let (mut b, failed) = rename::apply(&steps, Action::Move, &Pacer::none(), |_, _| true).unwrap();
    assert!(failed.is_empty());
    fs::write(at("New One.wittyinfo"), "info").unwrap();
    b.made.push(rename::Made::of(&at("New One.wittyinfo")).unwrap());
    let before = rename::beside(&b);
    assert_eq!(before.len(), 2);
    fs::write(at("New One.wittyinfo"), "info and a subtitle").unwrap();
    fs::write(at("New One.en.srt"), "found").unwrap();
    fs::write(at("New One and Two.en.srt"), "of another").unwrap();
    rename::also_made(&mut b, &before);
    assert!(rename::undo(&mut b, &Pacer::none()).is_empty());
    let mut left: Vec<_> = fs::read_dir(d.path()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    left.sort();
    assert_eq!(left, ["New One and Two.en.srt", "New One.sv.srt", "one.mkv"]);
}
