//! The commands, as a person would type them. One test, since they all use the app's own folder for data.
mod common;

use common::*;

#[test]
fn from_a_flow_to_the_figures() {
    let b = Bench::new();
    let try_it = |line: &[&str]| {
        let words: Vec<String> = line.iter().map(|s| (*s).to_owned()).collect();
        let mut out = Vec::new();
        wmr_flow::cli::run(&words, &mut out).map(|()| String::from_utf8(out).unwrap())
    };
    let run = |line: &[&str]| try_it(line).unwrap_or_else(|e| panic!("{line:?}: {e}"));
    let films = b.films();
    let films = films.to_str().unwrap();
    let file = |n: &str| b.dir.path().join(n).to_str().unwrap().to_owned();
    clip(&b.films().join("Winter Garden.mov"), 3, &[]);

    assert!(run(&[]).contains("Automatic conversion"));
    assert!(try_it(&["dance"]).is_err() && try_it(&["flows", "on", "nothing"]).is_err());
    let list = run(&["flows"]);
    assert!(list.contains("Ready to add"), "{list}");
    run(&["flows", "add", "ready-container"]);
    assert!(try_it(&["flows", "add", "ready-container"]).is_err());
    assert!(run(&["look", films]).contains("no recipe is turned on"));
    run(&["flows", "on", "ready-container"]);
    let said = run(&["look", films]);
    assert!(said.contains("1 of 1 files would be worked on"), "{said}");
    assert_eq!(everything(&b.films()).len(), 1);

    run(&["flows", "export", &file("flows.json")]);
    assert!(try_it(&["flows", "export", &file("flows.json")]).is_err(), "it would be written over");
    assert!(run(&["flows", "import", &file("flows.json")]).contains("It is off"));
    run(&["folders", "add", films, "--replace", "3", "--settle", "1"]);
    assert!(try_it(&["folders", "add", films]).is_err());
    assert!(run(&["folders"]).contains("held for 3 days"));
    run(&["pause"]);
    assert!(run(&["run", "--once"]).contains("0 converted"));
    assert!(run(&["queue"]).contains("Paused by you"));
    run(&["resume"]);
    let said = run(&["run", "--once"]);
    assert!(said.contains("1 converted"), "{said}");
    assert!(run(&["health", b.films().join("Winter Garden.mkv").to_str().unwrap(), "--full"]).contains("No damage"));
    assert!(run(&["history", "winter"]).contains("Winter Garden"));
    run(&["history", "--csv", &file("h.csv")]);
    assert!(std::fs::read_to_string(file("h.csv")).unwrap().contains("Winter Garden"));
    let held = run(&["held"]);
    let id = held.split_whitespace().next().unwrap();
    run(&["put-back", id]);
    assert!(b.films().join("Winter Garden.mov").exists());
    assert!(run(&["held"]).is_empty());
}
