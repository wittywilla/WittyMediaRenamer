//! What a newcomer is told, and subtitles that are looked at before they are saved.

use std::sync::Arc;

use eframe::egui::vec2;
use egui_kittest::kittest::Queryable;
use wmr_core::metadata::Mode;
use wmr_core::submatch::{self, Pick, Place, Type, Want};
use wmr_core::subs::Sub;

use crate::app::{App, Tab};
use crate::guide::Next;
use crate::subs_page::{Got, Slot, State};
use crate::tests::{NAMES, app, harness, match_all, put, shot, until};

const SRT: &str = "1\n00:00:41,500 --> 00:00:43,000\nThe harbor light is out.\n\n2\n00:00:44,000 --> 00:00:46,500\nThen someone has to climb up there.\n\n3\n00:01:02,000 --> 00:01:04,000\nTake the lantern.\n";

#[allow(clippy::field_reassign_with_default)]
pub fn got(language: &str, sure: bool, why: &'static str) -> Slot {
    let mut sub = Sub::default();
    (sub.language, sub.id, sub.release) = (language.into(), format!("{language}-{sure}"), "Arbour.Lane.S01E01.WEB.h264-GRP".into());
    let g = Got { pick: Pick { sub, sure, why }, data: Arc::new(SRT.into()), lines: Arc::new(submatch::lines(SRT, 99)), doubts: Vec::new() };
    Slot::new(Want { language: language.into(), kind: Type::Full }, State::Got(g))
}

/// As after a search: some sure, some to check, some there already, some not found.
pub fn some_subtitles(a: &mut App) {
    a.st.subtitle_languages = vec!["en".into(), "ja".into()];
    let want = |l: &str| Want { language: l.into(), kind: Type::Full };
    for r in a.rows.iter_mut().filter(|r| r.name.contains("e0") || r.name.contains("E0")) {
        let second = r.name.to_lowercase().contains("e02");
        r.slots = if second {
            vec![Slot::new(want("en"), State::Has(Place::Video)), got("ja", false, "The title fits. Check that the times fit")]
        } else {
            vec![got("en", true, "Made for the same release"), Slot::new(want("ja"), State::Missing("None was found".into()))]
        };
    }
}

#[test]
fn subtitles_are_looked_at_and_then_saved_inside() {
    let d = tempfile::tempdir().unwrap();
    put(d.path(), &NAMES[..4]);
    let mut h = harness(vec2(1280.0, 800.0), false, vec![d.path().to_path_buf()]);
    app(&mut h).st.metadata = Mode::Witty;
    until(&mut h, "read", |a| !a.rows.is_empty() && a.settled());
    let a = app(&mut h);
    a.tab = Tab::Subtitles;
    assert_eq!(a.guide_subs().next, Next::Nothing);
    a.rows[0].slots = vec![got("en", true, "Made for exactly this file"), got("ja", false, "The title fits. Check that the times fit")];
    // Only the sure one is ticked, and the other is asked about.
    let t = a.sub_tally();
    assert_eq!((t.ready, t.check), (1, 1));
    assert_eq!(a.guide_subs().next, Next::ShowSub);
    a.sel.clear();
    h.step();
    h.get_by_label("Show the next to check").click();
    h.step();
    h.step();
    let a = app(&mut h);
    assert_eq!(a.current(), Some(0));
    a.rows[0].slots[1].take = true;
    a.rows[0].slots[1].timing.offset = 1.5;
    a.st.subtitle_look = Some(submatch::Look { colour: [255, 232, 80], size: 1.2, ..submatch::Look::default() });
    h.step();
    h.step();
    shot(&mut h, "check-subtitles");
    h.get_by_label("How the text looks").click();
    (0..12).for_each(|_| h.step());
    h.get_by_label("How the text looks").scroll_to_me();
    (0..12).for_each(|_| h.step());
    shot(&mut h, "check-look");
    h.get_by_label("Save 2 subtitles").click();
    h.step();
    until(&mut h, "saved", |a| a.report.is_some() && a.settled());
    let a = app(&mut h);
    let r = a.report.clone().unwrap();
    assert!(r.good && r.head == "2 subtitles saved" && r.more.contains("inside the .wittyinfo file"), "{r:?}");
    let video = a.rows[0].item.path.clone();
    let there = submatch::saved(&video);
    assert_eq!(there.iter().map(|s| (s.language.as_str(), s.timing.offset)).collect::<Vec<_>>(), [("en", 0.0), ("ja", 1.5)]);
    // Nothing but the one file came to lie beside the videos.
    let loose = |d: &std::path::Path| walk(d).into_iter().filter(|n| n.ends_with(".srt")).count();
    (0..6).for_each(|_| h.step());
    until(&mut h, "read again", |a| a.settled());
    shot(&mut h, "saved-subtitles");
    assert_eq!(loose(d.path()), NAMES[..4].iter().filter(|n| n.ends_with(".srt")).count());
}

pub fn walk(d: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(d).unwrap().flatten().flat_map(|e| if e.path().is_dir() { walk(&e.path()) } else { vec![e.path().display().to_string()] }).collect()
}

#[test]
fn what_was_found_is_said_and_what_will_be_saved() {
    let d = tempfile::tempdir().unwrap();
    put(d.path(), NAMES);
    let mut h = harness(vec2(1280.0, 800.0), false, vec![d.path().to_path_buf()]);
    until(&mut h, "read", |a| !a.rows.is_empty() && a.settled());
    let g = app(&mut h).guide_rename();
    assert_eq!(g.next, Next::Search);
    assert!(g.head.contains("guesses") && g.button.starts_with("Search online for"), "{}: {}", g.head, g.button);
    match_all(app(&mut h));
    until(&mut h, "planned", |a| a.settled());
    let g = app(&mut h).guide_rename();
    assert!(g.head.starts_with("Found ") && g.head.contains(" on "), "{}", g.head);
    for (m, has, not) in [(Mode::Witty, ".wittyinfo", "separate"), (Mode::Standard, "separate files", ".wittyinfo"), (Mode::None, "No info is saved", ".wittyinfo")] {
        let a = app(&mut h);
        a.st.metadata = m;
        let s = a.will_save();
        assert!(s.contains(has) && !s.contains(not), "{m:?}: {s}");
    }
}
