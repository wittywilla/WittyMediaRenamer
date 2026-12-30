//! The first run: a few short steps, each of which can be passed over.

use eframe::egui::{self, Button, Id, RichText, ScrollArea, Ui, vec2};
use wmr_core::convert::Parts;
use wmr_core::metadata::Mode;
use wmr_core::settings::{Settings, data_dir};
use wmr_ui::theme::{bold, colors, logo};
use wmr_ui::widgets::{cut, field, note, primary, section};

use crate::parts::{Cx, Held, at_right, cell, dense};
use crate::{Ask, Versions, files, general, keys, tools, tutorials};

const STEPS: [&str; 7] = ["Start", "Info", "Accounts", "History", "FFmpeg", "Tutorials", "Done"];
const TOURS: usize = 5;

/// The first-run pages, in one window over the rest.
#[derive(Default)]
pub struct Setup {
    /// Made when first shown: the settings are needed.
    held: Option<Held>,
    step: usize,
    /// The tutorials were chosen from, not passed over.
    toured: bool,
}

impl Setup {
    pub fn new() -> Setup {
        Setup::default()
    }

    /// The answer to [`Ask::CheckTools`].
    pub fn tools(&mut self, parts: Parts, versions: Versions) {
        if let Some(h) = &mut self.held {
            h.tools(parts, versions);
        }
    }

    /// The answer to [`Ask::SignIn`]. It is put in the settings at the next `show`.
    pub fn signed_in(&mut self, r: Result<String, String>) {
        if let Some(h) = &mut self.held {
            h.signed_in(r);
        }
    }

    /// True when it is finished: `set_up` is set then, and `Changed` asked for.
    pub fn show(&mut self, ctx: &egui::Context, st: &mut Settings) -> (Vec<Ask>, bool) {
        let mut asks = Vec::new();
        let mut done = false;
        // There is room here, so the guides are open from the start.
        let held = self.held.get_or_insert_with(|| Held { guide: true, ..Held::new(st) });
        held.take_token(st, &mut asks);
        let area = ctx.content_rect().size();
        let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(egui::Margin::symmetric(14, 11));
        egui::Modal::new(Id::unique("setup")).frame(frame).show(ctx, |ui| {
            ui.set_width((area.x - 60.0).clamp(480.0, 700.0));
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(24.0, 24.0), egui::Sense::hover());
                logo(ui.painter(), r);
                ui.label(RichText::new("Welcome to WittyMediaRenamer").font(bold(17.0)));
                // One page is enough to begin. The others are there for who asks for them.
                if self.step == 0 {
                    return;
                }
                at_right(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (i, s) in STEPS.iter().enumerate().rev() {
                        if ui.add(Button::selectable(self.step == i, *s)).clicked() {
                            self.step = i;
                        }
                    }
                });
            });
            ui.separator();
            let h = (area.y - 150.0).clamp(240.0, 500.0);
            if self.step == TOURS && !std::mem::replace(&mut self.toured, true) {
                st.tutorials_wanted = tutorials::ALL.iter().map(|t| t.0.to_owned()).collect();
            }
            let mut cx = Cx { st, asks: &mut asks, held };
            ScrollArea::vertical().id_salt(self.step).auto_shrink(false).max_height(h).min_scrolled_height(h).show(
                ui,
                |ui| {
                    egui::Frame::new().inner_margin(egui::Margin { right: 10, ..Default::default() }).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        step(ui, &mut cx, self.step);
                    });
                },
            );
            ui.separator();
            ui.horizontal(|ui| {
                let last = self.step + 1 == STEPS.len();
                if self.step == 0 {
                    if ui.button("More choices…").on_hover_text("Accounts, history, FFmpeg and tutorials. All of it is in Preferences too").clicked() {
                        self.step = 1;
                    }
                    at_right(ui, |ui| done = primary(ui, "Start", true).clicked());
                    return;
                }
                if !last
                    && ui
                        .button("Skip the rest")
                        .on_hover_text("Keep what is set. All of it is in Preferences too.")
                        .clicked()
                {
                    done = true;
                }
                at_right(ui, |ui| {
                    if primary(ui, if last { "Finish" } else { "Next" }, true).clicked() {
                        if last { done = true } else { self.step += 1 }
                    }
                    if self.step > 0 && ui.add(Button::new("Back").min_size(vec2(0.0, 26.0))).clicked() {
                        self.step -= 1;
                    }
                });
            });
        });
        if done {
            st.set_up = true;
            if self.toured {
                tutorials::chosen(st);
            }
            if !asks.contains(&Ask::Changed) {
                asks.push(Ask::Changed);
            }
        }
        (asks, done)
    }
}

fn step(ui: &mut Ui, cx: &mut Cx<'_>, n: usize) {
    match n {
        0 => {
            note(
                ui,
                "Give your films, shows, music and games proper names, with their pictures and subtitles. Nothing changes until you have seen the new names and pressed the button, and you can undo it.",
            );
            general::watch(ui, cx);
            general::saved(ui, cx);
            general::form(ui, cx);
            section(ui, "How your files are shown");
            general::layouts(ui, cx);
        }
        1 => {
            general::details(ui, cx);
            example(ui, cx);
            section(ui, "Where the app keeps its own things");
            cut(ui, RichText::new(data_dir().display().to_string()).monospace());
            note(ui, files::whereabouts(cx.held.portable));
        }
        2 => {
            note(
                ui,
                "All of this is optional: shows, films, music and games are found without it. Some services ask for a free account and give you a key, a kind of password for this app. It stays on this computer.",
            );
            keys::tmdb(ui, cx);
            keys::tvdb(ui, cx);
            keys::subdl(ui, cx);
            keys::subsource(ui, cx);
            keys::chapterdb(ui, cx);
        }
        3 => {
            files::keeping(ui, cx);
            ui.add_space(6.0);
            files::found(ui, cx);
        }
        4 => tools::nonfree(ui, cx),
        TOURS => tutorials::choose(ui, cx.st),
        _ => summary(ui, cx),
    }
}

/// What a folder looks like with the chosen details.
fn example(ui: &mut Ui, cx: &mut Cx<'_>) {
    section(ui, "A folder then looks like this");
    let (m, art) = (cx.st.metadata, cx.st.artwork);
    let witty = matches!(m, Mode::Witty | Mode::Both);
    let standard = matches!(m, Mode::Standard | Mode::Both);
    let k = colors(ui);
    for (on, name, what) in [
        (true, "Big Buck Bunny (2008).mkv", "The movie"),
        (
            witty,
            "Big Buck Bunny (2008).wittyinfo",
            if art { "Details and pictures in one file" } else { "Details in one file" },
        ),
        (standard && cx.st.story, "Big Buck Bunny (2008).nfo", "Details"),
        (standard && art, "Big Buck Bunny (2008)-poster.jpg", "Poster"),
        (standard && art, "Big Buck Bunny (2008)-fanart.jpg", "Background"),
    ] {
        if on {
            dense(ui, |ui| {
                ui.horizontal(|ui| {
                    cell(ui, 230.0, |ui| ui.label(RichText::new(name).monospace().color(k.accent_text)));
                    note(ui, what);
                })
            });
        }
    }
}

fn summary(ui: &mut Ui, cx: &mut Cx<'_>) {
    let st = &*cx.st;
    section(ui, "Ready");
    let yes = |b: bool| if b { "On" } else { "Off" };
    let keys: Vec<&str> = [
        ("TMDB", &st.tmdb_key),
        ("TheTVDB", &st.tvdb_key),
        ("OpenSubtitles", &st.opensubtitles_key),
        ("SubDL", &st.subdl_key),
        ("SubSource", &st.subsource_key),
        ("ChapterDB", &st.chapterdb_key),
    ]
    .into_iter()
    .filter(|k| !k.1.trim().is_empty())
    .map(|k| k.0)
    .collect();
    let langs: Vec<String> = st.subtitle_languages.iter().map(|l| wmr_core::lang::name(l)).collect();
    let or_none = |s: String| if s.is_empty() { "None".into() } else { s };
    for (l, v) in [
        ("Layout", st.layout.label().to_owned()),
        ("Theme", if st.light { "Light" } else { "Dark" }.to_owned()),
        ("Titles in", st.title_style.label().to_owned()),
        ("Subtitles", or_none(langs.join(", "))),
        ("Save info for", st.metadata.label().to_owned()),
        ("Everything found", yes(st.everything() && st.metadata != Mode::None).to_owned()),
        ("Pictures", yes(st.artwork && st.metadata != Mode::None).to_owned()),
        ("Logos", yes(st.logos && st.metadata != Mode::None).to_owned()),
        ("Accounts", or_none(keys.join(", "))),
        ("Tutorials", match st.tutorials_wanted.len() {
            0 => "Off".to_owned(),
            n if n == tutorials::ALL.len() => "All".to_owned(),
            n => n.to_string(),
        }),
        ("Rename history", yes(st.keep_history).to_owned()),
        ("Record in each folder", yes(st.record_files).to_owned()),
        ("Old name in Witty files", yes(st.keep_name).to_owned()),
    ] {
        field(ui, l, |ui| cut(ui, v));
    }
    ui.add_space(4.0);
    note(ui, "Drop files or folders on the window to begin. Everything here can be changed in Preferences.");
}
