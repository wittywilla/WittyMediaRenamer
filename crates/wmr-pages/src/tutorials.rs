//! Which tutorials there are, and the choice of them.

use eframe::egui::{Button, RichText, Ui};
use wmr_core::settings::Settings;
use wmr_ui::theme::{bold, colors};

use crate::Ask;
use crate::parts::{Cx, card, cell, heading, note, section, split, spot, tick};

/// The key, the name, and what it shows.
pub const ALL: [(&str, &str, &str); 12] = [
    ("rename", "Rename", "Find the right title, check the new names, rename, and take it back"),
    ("subtitles", "Subtitles", "Find what is missing, check it on the video, and save it"),
    ("chapters", "Chapters", "Chapter names, and where the intro and credits are"),
    ("convert", "Convert", "Smaller or more widely playable files, and what is inside a video"),
    ("history", "History", "See what was renamed, and put names back"),
    ("auto", "Automatic", "Folders whose new files are converted by themselves"),
    ("files", "Library tools: files around videos", "Pack loose files into one, or take them out"),
    (
        "extras",
        "Library tools: specials, extras and trailers",
        "Say what they are, number them, and find their subtitles",
    ),
    ("missing", "Library tools: missing episodes", "Episodes, specials and seasons you don't have"),
    ("prefs", "Preferences", "Where everything can be set, and how to find it"),
    ("network", "Network servers", "Files on a NAS or another computer"),
    ("names", "Names", "What each service calls a title, and in other languages"),
];

/// The choice in the first run.
pub fn choose(ui: &mut Ui, st: &mut Settings) {
    ui.horizontal(|ui| {
        if ui.button("All of them").clicked() {
            st.tutorials_wanted = ALL.iter().map(|t| t.0.to_owned()).collect();
        }
        if ui.button("None").clicked() {
            st.tutorials_wanted.clear();
        }
    });
    ui.add_space(4.0);
    card(ui, |ui| {
        for (key, name, about) in ALL {
            let mut on = st.tutorials_wanted.contains(key);
            ui.horizontal(|ui| {
                ui.set_height(22.0);
                if cell(ui, 320.0, |ui| tick(ui, &mut on, name)) {
                    if on {
                        st.tutorials_wanted.insert(key.into());
                    } else {
                        st.tutorials_wanted.remove(key);
                    }
                }
                note(ui, about);
            });
        }
    });
    note(ui, "You can start any of them later with the ? button on its page, or in Preferences.");
}

/// What was left out in the first run isn't offered again.
pub fn chosen(st: &mut Settings) {
    st.tutorials = !st.tutorials_wanted.is_empty();
    st.tutorials_seen = ALL.iter().map(|t| t.0.to_owned()).filter(|k| !st.tutorials_wanted.contains(k)).collect();
}

pub fn page(ui: &mut Ui, cx: &mut Cx<'_>) {
    heading(ui, "Tutorials", "Each takes less than a minute, and every step can be skipped.");
    spot(ui, "Tutorials", |ui| {
        card(ui, |ui| {
            if tick(ui, &mut cx.st.tutorials, "Offer a tutorial the first time I open a page") {
                if !cx.st.tutorials {
                    cx.st.tutorials_wanted.clear();
                }
                cx.changed();
            }
            if ui.add_enabled(!cx.st.tutorials_seen.is_empty(), Button::new("Offer all of them again")).clicked() {
                cx.st.tutorials = true;
                cx.st.tutorials_seen.clear();
                cx.changed();
            }
        })
    });
    section(ui, "Start one now");
    let k = colors(ui);
    card(ui, |ui| {
        for (n, (key, name, about)) in ALL.into_iter().enumerate() {
            if n > 0 {
                split(ui);
            }
            ui.horizontal(|ui| {
                if ui.button("Start").on_hover_text(format!("Tutorial: {name}")).clicked() {
                    cx.asks.push(Ask::Tutorial(key));
                }
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(name).font(bold(14.0)));
                        if cx.st.tutorials_seen.contains(key) {
                            ui.label(RichText::new("seen or skipped").size(12.0).color(k.dim));
                        }
                    });
                    note(ui, about);
                });
            });
        }
    });
}
