//! The tutorials: offered, chosen, skipped, and started again.

use eframe::egui::{self, vec2};
use egui_kittest::kittest::Queryable;
use wmr_core::settings::Layout;

use crate::app::Tab;
use crate::tests::{app, harness, match_all, put, shot, until};
use crate::tour::steps;

#[test]
fn offered_once_walked_through_and_turned_off() {
    let d = tempfile::tempdir().unwrap();
    put(d.path(), &["Harbour Lights S01E01.mkv", "Harbour Lights S01E02.mkv"]);
    let mut h = harness(vec2(1280.0, 800.0), false, vec![d.path().to_path_buf()]);
    until(&mut h, "read", |a| !a.rows.is_empty() && a.settled());
    match_all(app(&mut h));
    until(&mut h, "planned", |a| a.settled());
    app(&mut h).st.tutorials = true;
    (0..3).for_each(|_| h.step());
    shot(&mut h, "tour-offer");
    h.get_by_label("Show me").click();
    (0..3).for_each(|_| h.step());
    for n in 0..steps("rename").len() {
        assert_eq!(app(&mut h).tour, Some(("rename", n)));
        shot(&mut h, &format!("tour-rename-{n}"));
        let last = n + 1 == steps("rename").len();
        h.get_by_label(if last { "Got it" } else { "Next" }).click();
        (0..3).for_each(|_| h.step());
    }
    let a = app(&mut h);
    assert!(a.tour.is_none() && a.st.tutorials_seen.contains("rename"));
    // The next page offers its own, and all can be turned off there.
    a.tab = Tab::Convert;
    (0..3).for_each(|_| h.step());
    h.get_by_label("Show me").click();
    (0..3).for_each(|_| h.step());
    h.get_by_label("No more tutorials").click();
    (0..3).for_each(|_| h.step());
    app(&mut h).tab = Tab::Subtitles;
    (0..3).for_each(|_| h.step());
    assert!(!app(&mut h).st.tutorials && h.query_by_label("Show me").is_none());
    // The button starts one all the same.
    h.get_by_label("Tutorial for this page").click();
    (0..3).for_each(|_| h.step());
    assert_eq!(app(&mut h).tour, Some(("subtitles", 0)));
    shot(&mut h, "tour-subtitles");
}

#[test]
fn chosen_in_the_first_run() {
    let mut h = harness(vec2(1280.0, 800.0), false, vec![]);
    (0..3).for_each(|_| h.step());
    h.get_by_label("More choices…").click();
    (0..3).for_each(|_| h.step());
    h.get_by_label("Tutorials").click();
    (0..3).for_each(|_| h.step());
    shot(&mut h, "tour-choose");
    h.get_by_label("None").click();
    h.step();
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Chapters").click();
    h.step();
    h.get_by_label("Done").click();
    (0..3).for_each(|_| h.step());
    h.get_by_label("Finish").click();
    (0..3).for_each(|_| h.step());
    let a = app(&mut h);
    assert!(a.tour.is_none(), "not chosen: not offered");
    a.tab = Tab::Chapters;
    (0..3).for_each(|_| h.step());
    assert_eq!(app(&mut h).tour, Some(("chapters", 0)));
    app(&mut h).tour = None;
    app(&mut h).st.tutorials_wanted.clear();
}

#[test]
fn every_one_starts_in_every_layout() {
    for (l, name) in [(Layout::Covers, "covers"), (Layout::Compact, "compact")] {
        let mut h = harness(vec2(960.0, 620.0), false, vec![]);
        app(&mut h).setup = None;
        app(&mut h).st.layout = l;
        for (key, ..) in wmr_pages::tutorials::ALL {
            if key == "names" {
                continue;
            }
            app(&mut h).network.open = false;
            h.step();
            app(&mut h).tour_start(key);
            (0..4).for_each(|_| h.step());
            assert_eq!(app(&mut h).tour, Some((key, 0)), "{key}");
            let r = h.get_by_label("Next").rect();
            assert!(r.right() < 960.0 && r.bottom() < 620.0, "{key}: {r:?}");
            shot(&mut h, &format!("{name}-tour-{key}"));
            h.get_by_label("End").click();
            (0..3).for_each(|_| h.step());
            assert!(app(&mut h).tour.is_none(), "{key} was skipped");
        }
    }
}
