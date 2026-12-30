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
    assert!(app(&mut h).tour.is_none(), "there is nothing to point at without files");
    let d = tempfile::tempdir().unwrap();
    put(d.path(), &["Night Ferry (1987).mkv"]);
    app(&mut h).add(vec![d.path().to_path_buf()]);
    until(&mut h, "read", |a| !a.rows.is_empty() && a.settled());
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

/// Before there are files it is about choosing some. With them it goes on, and "Tell me more" can be read in between.
#[test]
fn begins_on_the_start_page_and_goes_on_with_files() {
    for (size, light, tag) in [(vec2(1280.0, 800.0), false, "dark"), (vec2(900.0, 560.0), true, "small")] {
        let d = tempfile::tempdir().unwrap();
        put(d.path(), &["Night Ferry (1987).mkv"]);
        let mut h = harness(size, light, vec![d.path().join("nothing")]);
        let steps = |h: &mut crate::tests::H| (0..8).for_each(|_| h.step());
        app(&mut h).st.tutorials = true;
        steps(&mut h);
        shot(&mut h, &format!("start-offer-{tag}"));
        // The offer covers no button.
        let offer = h.get_by_label("Show me").rect();
        for b in ["Choose a folder", "Choose files", "From a server or NAS", "Tell me more"] {
            assert!(!h.get_by_label(b).rect().expand(6.0).intersects(offer), "{tag}: {b}");
        }
        h.get_by_label("Show me").click();
        steps(&mut h);
        shot(&mut h, &format!("start-tour-{tag}"));
        app(&mut h).add(vec![d.path().to_path_buf()]);
        until(&mut h, "read", |a| !a.rows.is_empty() && a.settled());
        steps(&mut h);
        assert_eq!(app(&mut h).tour, Some(("rename", 0)));
        h.get_by_label("Next").click();
        steps(&mut h);
        until(&mut h, "searched", |a| a.settled());
        steps(&mut h);
        h.get_by_label("Tell me more").click();
        steps(&mut h);
        shot(&mut h, &format!("learn-over-{tag}"));
        assert!(h.query_by_label("What this app does for you").is_some() && h.query_by_label("Next").is_none());
        h.get_by_label("Back").click();
        steps(&mut h);
        assert_eq!(app(&mut h).tour, Some(("rename", 1)));
        shot(&mut h, &format!("start-then-{tag}"));
        h.get_by_label("End").click();
        steps(&mut h);
        assert!(!app(&mut h).learn && app(&mut h).st.tutorials_seen.contains("rename"));
    }
}

/// A show with every kind of name, where the window is lowest.
#[test]
fn names_of_a_show_fit_a_low_window() {
    use wmr_core::companies::Company;
    use wmr_core::titles::{Names, Other, Service, Title};
    for (size, light, tag) in [(vec2(1280.0, 800.0), true, "light"), (vec2(900.0, 560.0), false, "small")] {
        let d = tempfile::tempdir().unwrap();
        put(d.path(), &["Harbour Lights S01E01.mkv"]);
        let mut h = harness(size, light, vec![d.path().to_path_buf()]);
        until(&mut h, "read", |a| !a.rows.is_empty() && a.settled());
        match_all(app(&mut h));
        let title = |l: &str, t: &str| Title { lang: l.into(), text: t.into(), ..Title::default() };
        let names = Names {
            titles: vec![title("de", "Hafenlichter"), title("fr", "Lumières du port"), title("nl", "Havenlichten"), title("it", "Luci del porto"), title("es", "Luces del puerto")],
            services: [("tvmaze", "Harbour Lights"), ("tmdb", "Harbor Lights")].map(|(s, t)| Service { source: s.into(), title: t.into(), ..Service::default() }).to_vec(),
            others: vec![Other { title: "HL".into(), ..Other::default() }],
            companies: vec![Company { name: "Harbor TV".into(), role: "network".into(), ..Company::default() }, Company { name: "Lantern Works".into(), role: "studio".into(), ..Company::default() }],
            ..Names::default()
        };
        app(&mut h).rows[0].edit().names = Some(std::sync::Arc::new(names));
        app(&mut h).open_names(0);
        (0..6).for_each(|_| h.step());
        shot(&mut h, &format!("names-{tag}"));
        // Many: they are closed at first, and say what is in them.
        assert!(h.query_by_label("Name, German").is_none());
        assert!(h.get_by_label("Save now").rect().bottom() < size.y);
        h.get_by_label("Networks, studios and their logos").scroll_to_me();
        (0..6).for_each(|_| h.step());
        h.get_by_label("Networks, studios and their logos").click();
        (0..6).for_each(|_| h.step());
        assert!(h.query_by_label("Name of Studio 2").is_some());
        shot(&mut h, &format!("names-open-{tag}"));
    }
}
