//! The first run: where one watches and what is saved, then the look. The rest is there for who asks for it.

use eframe::egui::{self, Button, Color32, CursorIcon, Id, RichText, ScrollArea, Stroke, Ui, UiBuilder, vec2};
use wmr_core::convert::Parts;
use wmr_core::metadata::Mode;
use wmr_core::settings::{Settings, data_dir};
use wmr_ui::theme::{bold, colors};
use wmr_ui::widgets::cut;

use crate::parts::{Cx, Held, at_right, card, note, row, section};
use crate::{Ask, Versions, files, general, keys, tools, tutorials};

/// Those from the third on are only for who asks for more.
const STEPS: [&str; 8] = ["Start", "Look", "Details", "Accounts", "History", "FFmpeg", "Tutorials", "Done"];
const LOOK: usize = 1;
const MORE: usize = 2;
const TOURS: usize = 6;
/// Too narrow for more than the buttons in their line.
const NARROW: f32 = 700.0;

const HEADS: [(&str, &str); 8] = [
    (general::WATCH, "Your files get names that suit it. All of this can be changed later."),
    ("How should it look?", "Pick what you like. You can switch at any time."),
    ("Titles, subtitles and logos", "Finer choices. They are good as they are."),
    (
        "Accounts, if you like",
        "Everything works without one. Some services give more with a free key, a kind of password for this app.",
    ),
    ("What should be remembered?", "This is how renames can be undone."),
    ("FFmpeg", "The program that converts videos. Most people don't need to change anything here."),
    ("Shall we show you around?", "Each tutorial takes less than a minute, and starts when you first open its page."),
    ("Ready", "Drop files or folders on the window to begin. All of this is in Preferences too."),
];

/// The first-run pages, over the whole window.
#[derive(Default)]
pub struct Setup {
    /// Made when first shown: the settings are needed.
    held: Option<Held>,
    step: usize,
    /// The tutorials were chosen from, not passed over.
    toured: bool,
    /// How high the page is, to put it in the middle.
    high: f32,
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
        let area = ctx.content_rect();
        let short = area.height() < 640.0;
        if self.step == TOURS && !std::mem::replace(&mut self.toured, true) {
            st.tutorials_wanted = tutorials::ALL.iter().map(|t| t.0.to_owned()).collect();
        }
        let mut cx = Cx { st, asks: &mut asks, held };
        let fill = ctx.global_style().visuals.panel_fill;
        let frame = egui::Frame::new().fill(fill);
        egui::Modal::new(Id::unique("setup")).frame(frame).show(ctx, |ui| {
            let (all, _) = ui.allocate_exact_size(area.size(), egui::Sense::hover());
            let edge = if short { 16.0 } else { 28.0 };
            let foot = if short { 56.0 } else { 74.0 };
            let w = (all.width() - 48.0).min(900.0);
            let room = all.height() - edge * 2.0 - foot;
            let high = self.high.min(room);
            // The buttons follow what is on the page, and stay in sight when that is long.
            let top = all.top() + edge + (room - high) * 0.42;
            let at = |y: f32, h: f32| egui::Rect::from_min_size(egui::pos2(all.center().x - w / 2.0, y), vec2(w, h));
            let mut page =
                ui.new_child(UiBuilder::new().id_salt("page").max_rect(at(top, all.bottom() - edge - foot - top)));
            let long = self.high > room + 1.0;
            let out = ScrollArea::vertical().id_salt(self.step).auto_shrink(false).show(&mut page, |ui| {
                ui.set_width(w - if long { 14.0 } else { 0.0 });
                if self.step >= MORE {
                    steps(ui, &mut self.step);
                }
                let (head, about) = HEADS[self.step];
                let k = colors(ui);
                ui.label(RichText::new(head).font(bold(if short { 26.0 } else { 34.0 })).color(k.text));
                ui.add(
                    egui::Label::new(RichText::new(about).size(if short { 14.0 } else { 15.0 }).color(k.dim)).wrap(),
                );
                ui.add_space(if short { 8.0 } else { 20.0 });
                step(ui, &mut cx, self.step, short);
            });
            if (out.content_size.y - self.high).abs() > 1.0 {
                self.high = out.content_size.y;
                ctx.request_discard("the page has another height");
            }
            let mut foot = ui.new_child(
                UiBuilder::new().id_salt("foot").max_rect(at(top + high + if short { 12.0 } else { 26.0 }, 48.0)),
            );
            done = buttons(&mut foot, &mut cx, &mut self.step, short);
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

fn steps(ui: &mut Ui, at: &mut usize) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (i, s) in STEPS.iter().enumerate() {
            let b = Button::selectable(*at == i, *s).stroke(Stroke::NONE).corner_radius(8);
            if ui.add(b).clicked() {
                *at = i;
            }
        }
    });
    ui.add_space(10.0);
}

/// The buttons under the page. True when it is over.
fn buttons(ui: &mut Ui, cx: &mut Cx<'_>, at: &mut usize, short: bool) -> bool {
    let k = colors(ui);
    let high = if short { 40.0 } else { 48.0 };
    let mut done = false;
    let first = *at == 0;
    let wide = ui.available_width() >= NARROW;
    let last = *at + 1 == STEPS.len();
    let quiet = |t: &str| {
        let t = RichText::new(t.to_owned()).size(15.0).color(k.text);
        Button::new(t).fill(k.raised).stroke(Stroke::NONE).corner_radius(8).min_size(vec2(0.0, high))
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.spacing_mut().button_padding.x = 16.0;
        let text = if last {
            "Finish"
        } else if *at == LOOK {
            "Start"
        } else {
            "Next"
        };
        let t = RichText::new(text).font(bold(16.0)).color(Color32::WHITE);
        let b = Button::new(t).fill(k.accent).stroke(Stroke::NONE).corner_radius(8).min_size(vec2(160.0, high));
        if ui.add(b).on_hover_cursor(CursorIcon::PointingHand).clicked() {
            if last || *at == LOOK { done = true } else { *at += 1 }
        }
        if *at > 0 && !done && ui.add(quiet("Back")).clicked() {
            *at -= 1;
        }
        if *at < MORE {
            let b = ui.add(quiet("More choices…"));
            if b.on_hover_text("Titles, accounts, history, FFmpeg and tutorials. All of it is in Preferences too")
                .clicked()
            {
                *at = MORE;
            }
            if first && wide {
                at_right(ui, |ui| {
                    ui.add_sized(vec2(330.0, 36.0), |ui: &mut Ui| ui.vertical(|ui| general::search(ui, cx)).response)
                });
            }
        } else if !last {
            at_right(ui, |ui| {
                let b = ui.add(quiet("Skip the rest"));
                done |= b.on_hover_text("Keep what is set. All of it is in Preferences too").clicked();
            });
        }
    });
    done
}

fn step(ui: &mut Ui, cx: &mut Cx<'_>, n: usize, short: bool) {
    match n {
        0 => {
            let gap = if short { 4.0 } else { 12.0 };
            let narrow = ui.ctx().content_rect().width() - 48.0 < NARROW;
            let title = |ui: &mut Ui, t: &str| {
                ui.add_space(gap);
                ui.label(RichText::new(t).font(bold(if short { 15.0 } else { 18.0 })).color(colors(ui).text));
                ui.add_space(gap / 4.0);
            };
            general::watch(ui, cx);
            title(ui, general::SAVE);
            general::saved(ui, cx);
            title(ui, general::FORM);
            general::form(ui, cx);
            ui.add_space(gap / 2.0);
            general::preview(ui, cx.st);
            // Else it is beside the buttons.
            if narrow {
                ui.add_space(gap);
                general::search(ui, cx);
            }
        }
        LOOK => {
            general::layouts(ui, cx);
            card(ui, |ui| general::look(ui, cx));
        }
        MORE => {
            card(ui, |ui| general::titles_in(ui, cx));
            section(ui, "Subtitles");
            card(ui, |ui| general::subtitles(ui, cx));
            section(ui, "Logos and other names");
            card(ui, |ui| general::extras(ui, cx));
            section(ui, "Where the app keeps its own things");
            card(ui, |ui| {
                cut(ui, RichText::new(data_dir().display().to_string()).monospace());
                note(ui, files::whereabouts(cx.held.portable));
            });
        }
        3 => {
            keys::tmdb(ui, cx);
            keys::tvdb(ui, cx);
            keys::subdl(ui, cx);
            keys::subsource(ui, cx);
            keys::chapterdb(ui, cx);
        }
        4 => card(ui, |ui| {
            files::keeping(ui, cx);
            crate::parts::split(ui);
            files::found(ui, cx);
        }),
        5 => tools::nonfree(ui, cx),
        TOURS => tutorials::choose(ui, cx.st),
        _ => summary(ui, cx),
    }
}

fn summary(ui: &mut Ui, cx: &mut Cx<'_>) {
    let st = &*cx.st;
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
    card(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (l, v) in [
            ("Layout", st.layout.label().to_owned()),
            ("Theme", if st.light { "Light" } else { "Dark" }.to_owned()),
            ("Titles in", st.title_style.label().to_owned()),
            ("Subtitles", if st.also_subtitles { or_none(langs.join(", ")) } else { "Off".into() }),
            (general::FORM, general::named_form(st.metadata).to_owned()),
            ("Info", yes(st.story && st.metadata != Mode::None).to_owned()),
            ("Everything found", yes(st.everything() && st.metadata != Mode::None).to_owned()),
            ("Pictures", yes(st.artwork && st.metadata != Mode::None).to_owned()),
            ("Logos", yes(st.logos && st.metadata != Mode::None).to_owned()),
            ("Accounts", or_none(keys.join(", "))),
            (
                "Tutorials",
                match st.tutorials_wanted.len() {
                    0 => "Off".to_owned(),
                    n if n == tutorials::ALL.len() => "All".to_owned(),
                    n => n.to_string(),
                },
            ),
            ("Rename history", yes(st.keep_history).to_owned()),
            ("Record in each folder", yes(st.record_files).to_owned()),
            ("Old name in Witty files", yes(st.keep_name).to_owned()),
        ] {
            row(ui, l, "", |ui| cut(ui, RichText::new(v).size(14.0)));
        }
    });
}
