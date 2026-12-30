//! A person's own keys, and what needs none.

use eframe::egui::{Align, Layout, RichText, Ui, vec2};
use wmr_ui::theme::colors;
use wmr_ui::widgets::{edit, named, note, section};

use crate::Ask;
use crate::parts::{Cx, at_right, card, cell, dense, flow, key_edit, spot, strong, tag, wide};

const LABEL: f32 = 96.0;

pub fn page(ui: &mut Ui, cx: &mut Cx<'_>) {
    ui.add_space(6.0);
    note(
        ui,
        "Every key is optional. Keys are kept only on this computer, in the settings folder, and are sent only to their own service.",
    );
    ui.add_space(2.0);
    flow(ui, cx, &[tmdb, tvdb, opensubtitles, subdl, subsource, chapterdb], &[open]);
}

type Links<'a> = &'a [(&'static str, &'static str)];

/// The name, the key and where to get one, then what it is for. True when the key changed.
fn head(ui: &mut Ui, name: &str, key: &mut String, what: &str, links: Links<'_>) -> bool {
    let hit = ui
        .horizontal(|ui| {
            cell(ui, LABEL, |ui| strong(ui, name));
            at_right(ui, |ui| {
                for (label, url) in links.iter().rev() {
                    let r = ui.hyperlink_to(*label, *url).on_hover_text(*url);
                    named(&r, &format!("{name}: {label}"));
                    ui.add_space(4.0);
                }
                let w = ui.available_width();
                ui.allocate_ui_with_layout(vec2(w, 24.0), Layout::left_to_right(Align::Center), |ui| {
                    key_edit(ui, &format!("{name} key"), key, w)
                })
                .inner
            })
        })
        .inner;
    under(ui, |ui| {
        note(ui, what);
    });
    hit
}

/// Below the key, not below the name.
fn under(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.horizontal_top(|ui| {
        ui.add_space(LABEL + ui.spacing().item_spacing.x);
        add(ui);
    });
}

fn line(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let c = colors(ui).dim;
        cell(ui, LABEL, |ui| ui.label(RichText::new(label).color(c)));
        add(ui);
    });
}

pub fn tmdb(ui: &mut Ui, cx: &mut Cx<'_>) {
    let links =
        [("Register", "https://www.themoviedb.org/signup"), ("Get a key", "https://www.themoviedb.org/settings/api")];
    let what = "Movies and shows in many languages, with posters. Without it: Wikidata and TVmaze.";
    if spot(ui, "TMDB", |ui| card(ui, |ui| head(ui, "TMDB", &mut cx.st.tmdb_key, what, &links))) {
        cx.changed();
    }
}

pub fn tvdb(ui: &mut Ui, cx: &mut Cx<'_>) {
    let links = [
        ("About keys", "https://thetvdb.com/api-information"),
        ("Get a key", "https://thetvdb.com/dashboard/account/apikey"),
    ];
    let mut hit = false;
    spot(ui, "TheTVDB", |ui| {
        card(ui, |ui| {
            let what = "Shows and anime in every episode order.";
            hit |= head(ui, "TheTVDB", &mut cx.st.tvdb_key, what, &links);
            line(ui, "PIN", |ui| {
                hit |= key_edit(ui, "TheTVDB subscriber PIN", &mut cx.st.tvdb_pin, 170.0);
                note(ui, "Only for a subscriber's own key");
            });
        });
    });
    if hit {
        cx.changed();
    }
}

pub fn opensubtitles(ui: &mut Ui, cx: &mut Cx<'_>) {
    // No link to make a key: they want one for the whole app, not one for each person.
    let links = [("Register", "https://www.opensubtitles.com/en/users/sign_up")];
    spot(ui, "OpenSubtitles", |ui| {
        card(ui, |ui| {
            let what = "Not needed: subtitles are found without it. Their key is for a whole app, not for one person. The password is never kept.";
            if head(ui, "OpenSubtitles", &mut cx.st.opensubtitles_key, what, &links) {
                cx.changed();
            }
            line(ui, "Account", |ui| sign_in(ui, cx));
            if let Some(Err(e)) = &cx.held.signed {
                let t = RichText::new(format!("Not signed in: {e}")).size(11.5).color(colors(ui).bad);
                under(ui, |ui| {
                    ui.add(eframe::egui::Label::new(t).wrap());
                });
            }
        });
    });
}

pub fn subdl(ui: &mut Ui, cx: &mut Cx<'_>) {
    let links = [("Register", "https://subdl.com/")];
    let what = "Subtitles for movies and shows. A free account has a key in its own pages.";
    if spot(ui, "SubDL", |ui| card(ui, |ui| head(ui, "SubDL", &mut cx.st.subdl_key, what, &links))) {
        cx.changed();
    }
}

pub fn subsource(ui: &mut Ui, cx: &mut Cx<'_>) {
    let links = [("Register", "https://subsource.net/")];
    let what = "Subtitles for movies and shows. A free account has a key in its own pages.";
    if spot(ui, "SubSource", |ui| card(ui, |ui| head(ui, "SubSource", &mut cx.st.subsource_key, what, &links))) {
        cx.changed();
    }
}

fn sign_in(ui: &mut Ui, cx: &mut Cx<'_>) {
    let k = colors(ui);
    if !cx.st.opensubtitles_token.is_empty() {
        tag(ui, "Signed in", k.good);
        if ui.button("Sign out").clicked() {
            cx.st.opensubtitles_token.clear();
            cx.held.signed = None;
            cx.changed();
        }
        return;
    }
    let h = &mut *cx.held;
    let w = ((ui.available_width() - 70.0) / 2.0 - 6.0).max(60.0);
    let r = ui.add(wide(edit(&mut h.user), w).hint_text("User name"));
    named(&r, "OpenSubtitles user name");
    let r = ui.add(wide(edit(&mut h.password), w).password(true).hint_text("Password"));
    named(&r, "OpenSubtitles password");
    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(eframe::egui::Key::Enter));
    let key = cx.st.opensubtitles_key.trim();
    let ready = !h.signing && !key.is_empty() && !h.user.trim().is_empty() && !h.password.is_empty();
    let b = ui.add_enabled(ready, eframe::egui::Button::new(if h.signing { "Wait…" } else { "Sign in" }));
    let b = b.on_disabled_hover_text("Needs the key, the user name and the password");
    if ready && (b.clicked() || enter) {
        h.signing = true;
        h.signed = None;
        let password = std::mem::take(&mut h.password);
        cx.asks.push(Ask::SignIn { key: key.to_owned(), user: h.user.trim().to_owned(), password });
    }
}

pub fn chapterdb(ui: &mut Ui, cx: &mut Cx<'_>) {
    let links = [("Register", "https://chapterdb.net/register"), ("Get a key", "https://chapterdb.net/developers")];
    let what = "More chapter lists, on top of ChaptersDB, which needs no key. This is chapterdb.net, another service with nearly the same name.";
    if spot(ui, "ChapterDB", |ui| card(ui, |ui| head(ui, "ChapterDB", &mut cx.st.chapterdb_key, what, &links))) {
        cx.changed();
    }
}

/// Sources that need no key: name, page, use.
pub const OPEN: &[(&str, &str, &str)] = &[
    ("TVmaze", "https://www.tvmaze.com/", "Shows and their episodes"),
    ("Wikidata", "https://www.wikidata.org/", "Movies"),
    ("Wikipedia", "https://www.wikipedia.org/", "Short descriptions"),
    ("AniList", "https://anilist.co/", "Anime titles"),
    ("MusicBrainz", "https://musicbrainz.org/", "Songs, albums and artists"),
    ("Cover Art Archive", "https://coverartarchive.org/", "Album covers"),
    ("YouTube", "https://www.youtube.com/", "A video's title and channel"),
    ("Subvault", "https://www.subvault.tv/", "Subtitles for shows"),
    ("OpenSubtitles.org", "https://www.opensubtitles.org/", "Subtitles, while no key is set"),
    ("ChaptersDB", "https://chaptersdb.com/", "Chapters of movies and shows"),
    ("TheIntroDB", "https://theintrodb.org/", "Intros, recaps and credits"),
    ("IntroDB", "https://introdb.app/", "Intros, recaps and credits"),
    ("AniSkip", "https://api.aniskip.com/", "Anime openings and endings"),
    ("SponsorBlock", "https://sponsor.ajay.app/", "Sponsors and chapters on YouTube"),
    ("TheDiscDB", "https://thediscdb.com/", "Chapters of DVDs and Blu-rays"),
    ("libretro database", "https://github.com/libretro/libretro-database", "Games, by checksum or serial"),
];

fn open(ui: &mut Ui, _: &mut Cx<'_>) {
    spot(ui, "No key needed", |ui| {
        section(ui, "No key needed");
        // Side by side where they are under the keys instead of beside them.
        let across = if ui.available_width() > 600.0 { 2 } else { 1 };
        let w = ui.available_width() / across as f32 - 6.0;
        let rows = OPEN.len().div_ceil(across);
        dense(ui, |ui| {
            for i in 0..rows {
                ui.horizontal(|ui| {
                    for (name, url, what) in OPEN.iter().skip(i).step_by(rows) {
                        cell(ui, w, |ui| {
                            cell(ui, 122.0, |ui| ui.hyperlink_to(*name, *url).on_hover_text(*url));
                            note(ui, what);
                        });
                    }
                });
            }
        });
    });
}
