//! Look, languages, details and folders.

use eframe::egui::{self, ComboBox, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use wmr_core::lang;
use wmr_core::metadata::Mode;
use wmr_core::settings::{Layout, Settings, TitleStyle};
use wmr_core::template::Style;
use wmr_core::titles::Others;
use wmr_ui::theme::{bold, colors, font};
use wmr_ui::widgets::{field, named, note, notice, section};

use crate::parts::{Cx, cell, edged, flow, folder, pick, spot, tick};

pub fn page(ui: &mut Ui, cx: &mut Cx<'_>) {
    flow(ui, cx, &[watch, look, details], &[other_names, subtitles, folders]);
}

/// What a person watches with: how names look, and in what form the rest is saved. Everything is saved for everyone;
/// whoever wants less takes the tick away.
const PLAYERS: [(&str, &str, Style, Mode); 5] = [
    ("WittyMediaServer", "All in one .wittyinfo file for each video", Style::Witty, Mode::Witty),
    ("Plex", "Separate files beside each video", Style::Plex, Mode::Standard),
    ("Jellyfin or Emby", "Separate files beside each video", Style::Jellyfin, Mode::Standard),
    ("Kodi", "Separate files beside each video", Style::Kodi, Mode::Standard),
    ("I just open the files", "Good names, and every file stays in its folder", Style::InPlace, Mode::Standard),
];

/// The one question everything else follows from.
pub fn watch(ui: &mut Ui, cx: &mut Cx<'_>) {
    section(ui, "Where do you watch?");
    spot(ui, "Where do you watch?", |ui| {
        let now = PLAYERS.iter().find(|p| p.2 == cx.st.style && cx.st.preset.is_empty()).map(|p| p.0);
        ui.spacing_mut().interact_size.y = 20.0;
        for (name, about, style, mode) in PLAYERS {
            let hit = ui.horizontal(|ui| {
                let hit = cell(ui, 180.0, |ui| edged(ui, |ui| ui.radio(now == Some(name), name).clicked()));
                note(ui, about);
                hit
            });
            if hit.inner && now != Some(name) {
                cx.st.style = style;
                cx.st.preset.clear();
                // A choice of both, or of nothing, was made on purpose.
                if matches!(cx.st.metadata, Mode::Witty | Mode::Standard) {
                    cx.st.metadata = mode;
                }
                cx.changed();
            }
        }
        if now.is_none() {
            note(ui, "Now: names of your own. They are under Names.");
        }
    });
    spot(ui, "Search as files are added", |ui| {
        if tick(ui, &mut cx.st.search_added, "Search online for titles as soon as files are added") {
            cx.changed();
        }
        note(ui, "Only titles and years are sent, never your files.");
    });
}

pub fn look(ui: &mut Ui, cx: &mut Cx<'_>) {
    section(ui, "Look and titles");
    spot(ui, "Layout", |ui| layouts(ui, cx));
    spot(ui, "Theme", |ui| {
        if pick(ui, "Theme", &mut cx.st.light, &[(false, "Dark", ""), (true, "Light", "")]) {
            ui.ctx().set_theme(if cx.st.light { egui::Theme::Light } else { egui::Theme::Dark });
            cx.changed();
        }
    });
    spot(ui, "Text size", |ui| {
        let all = [(1.0, "Normal", ""), (1.15, "Larger", ""), (1.3, "Large", ""), (1.5, "Very large", "")];
        if pick(ui, "Text size", &mut cx.st.text_size, &all) {
            cx.changed();
        }
    });
    spot(ui, "Titles in", |ui| {
        field(ui, "Titles in", |ui| {
            let was = cx.st.title_style;
            let r = ComboBox::from_id_salt("titles").width(200.0).selected_text(was.label()).show_ui(ui, |ui| {
                for t in TitleStyle::ALL {
                    ui.selectable_value(&mut cx.st.title_style, t, t.label());
                }
            });
            named(&r.response, "Titles in");
            if was != cx.st.title_style {
                cx.changed();
            }
        });
    });
}

/// The layouts as small drawings of the window.
pub fn layouts(ui: &mut Ui, cx: &mut Cx<'_>) {
    let k = colors(ui);
    let gap = 8.0;
    let w = ((ui.available_width() - gap) / Layout::ALL.len().max(2) as f32).min(230.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for l in Layout::ALL {
            let on = cx.st.layout == l;
            let about = ui.painter().layout(l.about().to_owned(), font(12.0), k.dim, w - 16.0);
            let (r, resp) = ui.allocate_exact_size(vec2(w, 134.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, l.label()));
            let p = ui.painter();
            let edge = if on || resp.has_focus() { k.accent } else { k.line };
            let fill = if on { k.accent.gamma_multiply(0.12) } else if resp.hovered() { k.hover } else { k.tile };
            p.rect(r, 6.0, fill, Stroke::new(if on { 2.0 } else { 1.0 }, edge), StrokeKind::Inside);
            sketch(p, Rect::from_min_size(r.min + vec2(8.0, 8.0), vec2(w - 16.0, 70.0)), l, &k);
            // A ring as in other choices: which one is on is seen without its color.
            let c = r.min + vec2(15.0, 91.0);
            p.circle_stroke(c, 5.5, Stroke::new(1.2, if on { k.accent } else { k.faint }));
            if on {
                p.circle_filled(c, 3.0, k.accent);
            }
            p.text(r.min + vec2(26.0, 91.0), egui::Align2::LEFT_CENTER, l.label(), bold(13.0), k.text);
            p.galley(r.min + vec2(8.0, 101.0), about, k.dim);
            if resp.clicked() && !on {
                cx.st.layout = l;
                cx.changed();
            }
        }
    });
    ui.add_space(4.0);
}

fn sketch(p: &egui::Painter, r: Rect, l: Layout, k: &wmr_ui::theme::Colors) {
    p.rect_filled(r, 3.0, k.bg);
    let part = |x: f32, y: f32, w: f32, h: f32, c| {
        let at = pos2(r.left() + x * r.width(), r.top() + y * r.height());
        p.rect_filled(Rect::from_min_size(at, vec2(w * r.width(), h * r.height())), 1.5, c);
    };
    match l {
        Layout::Covers => {
            part(0.0, 0.0, 1.0, 0.1, k.raised);
            for n in 0..12 {
                part(0.02 + (n % 4) as f32 * 0.06, 0.15 + (n / 4) as f32 * 0.23, 0.05, 0.19, [k.accent_text, k.faint, k.accent][n % 3]);
            }
            part(0.3, 0.15, 0.08, 0.3, k.accent);
            for n in 0..7 {
                part(0.41, 0.17 + n as f32 * 0.09, if n % 2 == 0 { 0.42 } else { 0.34 }, 0.045, if n == 0 { k.text } else { k.faint });
            }
            part(0.0, 0.86, 1.0, 0.14, k.raised);
            part(0.8, 0.89, 0.17, 0.08, k.accent);
        }
        Layout::Compact => {
            part(0.0, 0.0, 1.0, 0.1, k.raised);
            for n in 0..6 {
                let y = 0.15 + n as f32 * 0.08;
                part(0.0, y, 0.012, 0.07, k.accent);
                part(0.03, y, 0.24, 0.04, k.dim);
                part(0.31, y, 0.3, 0.04, k.accent_text);
                part(0.66, y, 0.24, 0.04, k.faint);
            }
            part(0.03, 0.67, 0.09, 0.16, k.accent_text);
            part(0.16, 0.68, 0.5, 0.05, k.faint);
            part(0.16, 0.77, 0.6, 0.05, k.accent_text);
            part(0.0, 0.86, 1.0, 0.14, k.raised);
            part(0.8, 0.89, 0.17, 0.08, k.accent);
        }
    }
}

/// Languages as buttons that go when pressed, and a list to add more. True when changed.
fn chips(ui: &mut Ui, list: &mut Vec<String>, add_name: &str, of: &str) -> bool {
    ui.horizontal_wrapped(|ui| {
        let (mut gone, mut add) = (None, None);
        for (i, l) in list.iter().enumerate() {
            let n = lang::name(l);
            let r = ui.button(format!("{n}  ×")).on_hover_text("Remove");
            named(&r, &format!("Remove {n}{of}"));
            if r.clicked() {
                gone = Some(i);
            }
        }
        let r = ComboBox::from_id_salt(add_name).selected_text("Add").show_ui(ui, |ui| {
            for (c, n) in lang::all() {
                if !list.iter().any(|l| l == c) && ui.selectable_label(false, n).clicked() {
                    add = Some(c.to_owned());
                }
            }
        });
        named(&r.response, add_name);
        let hit = gone.is_some() || add.is_some();
        gone.map(|i| list.remove(i));
        list.extend(add);
        hit
    })
    .inner
}

pub fn other_names(ui: &mut Ui, cx: &mut Cx<'_>) {
    section(ui, "Other names to keep");
    spot(ui, "Titles in other languages", |ui| {
        let all = Others::ALL.map(|o| (o, o.label(), ""));
        if pick(ui, "Languages", &mut cx.st.other_titles, &all) {
            cx.changed();
        }
        if cx.st.other_titles != Others::None {
            field(ui, "Chosen", |ui| {
                if chips(ui, &mut cx.st.title_languages, "Add a title language", " titles") {
                    cx.changed();
                }
            });
            note(ui, "Episode names are fetched only in the languages you pick. They are kept in .wittyinfo files.");
        }
    });
    spot(ui, "Names at every service", |ui| {
        if tick(ui, &mut cx.st.every_service, "Ask every service what it calls a film") {
            cx.changed();
        }
    });
}

/// What is saved with the names. Each can be left out, whatever it is saved for.
pub fn saved(ui: &mut Ui, cx: &mut Cx<'_>) {
    section(ui, "Save with each video");
    spot(ui, "Save with each video", |ui| {
        let on = cx.st.metadata != Mode::None;
        let mut hit = ui
            .add_enabled_ui(on, |ui| {
                let a = tick(ui, &mut cx.st.story, "Info: story, cast, genres and ratings");
                tick(ui, &mut cx.st.artwork, "Pictures: posters, backgrounds and covers") || a
            })
            .inner;
        hit |= tick(ui, &mut cx.st.also_subtitles, "Subtitles, where a match is sure");
        if cx.st.also_subtitles {
            hit |= chips(ui, &mut cx.st.subtitle_languages, "Add a subtitle language", "");
        }
        if hit {
            cx.changed();
        }
    });
}

/// In what form: for one player, for the others, or for both.
pub fn form(ui: &mut Ui, cx: &mut Cx<'_>) {
    section(ui, "Save it for");
    spot(ui, "Details files", |ui| {
        for m in Mode::ALL {
            ui.spacing_mut().interact_size.y = 20.0;
            ui.horizontal(|ui| {
                let hit = cell(ui, 196.0, |ui| edged(ui, |ui| ui.radio(cx.st.metadata == m, m.label()).clicked()));
                note(ui, m.about());
                if hit && cx.st.metadata != m {
                    cx.st.metadata = m;
                    cx.changed();
                }
            });
        }
    });
}

pub fn details(ui: &mut Ui, cx: &mut Cx<'_>) {
    form(ui, cx);
    saved(ui, cx);
    spot(ui, "Everything found", |ui| {
        ui.add_enabled_ui(cx.st.metadata != Mode::None, |ui| {
            let mut all = cx.st.everything();
            if tick(ui, &mut all, "Logos and other names") {
                cx.st.set_everything(all);
                cx.changed();
            }
            note(ui, "Networks and studios with their logos, titles in every language, and what each service calls it. Kept inside the .wittyinfo file.");
        });
    });
    spot(ui, "Pictures", |ui| {
        let on = cx.st.metadata != Mode::None;
        ui.add_enabled_ui(on, |ui| {
            if tick(ui, &mut cx.st.logos, "Logos of titles, networks and studios, from Wikimedia Commons") {
                cx.changed();
            }
            if cx.st.logos {
                notice(ui, "Logos: copyright and trademarks", wmr_core::companies::RIGHTS);
            }
        });
    });
}

/// The languages and types of subtitles that every video should have. Gives whether they changed.
pub fn subtitle_wants(ui: &mut Ui, st: &mut wmr_core::settings::Settings) -> bool {
    use wmr_core::submatch::Type;
    note(ui, "Every video gets a subtitle in each of these languages:");
    let mut hit = chips(ui, &mut st.subtitle_languages, "Add a subtitle language", "");
    note(ui, "And of each of these types:");
    let mut types: Vec<Type> = Type::ALL.into_iter().filter(|t| st.subtitle_wants().iter().any(|w| w.kind == *t)).collect();
    if types.is_empty() {
        types = if st.subtitle_types.is_empty() { vec![Type::Full] } else { st.subtitle_types.clone() };
    }
    for t in Type::ALL {
        let mut on = types.contains(&t);
        if tick(ui, &mut on, t.label()) {
            types.retain(|x| *x != t);
            if on {
                types.push(t);
            }
            types.sort();
            // One there has to be.
            if !types.is_empty() {
                st.hearing_impaired = types.contains(&Type::Sdh) && !types.contains(&Type::Full);
                st.subtitle_types = types.clone();
                hit = true;
            }
        }
        note(ui, t.about());
    }
    hit
}

pub fn subtitles(ui: &mut Ui, cx: &mut Cx<'_>) {
    section(ui, "Subtitles");
    spot(ui, "Subtitle languages", |ui| {
        if subtitle_wants(ui, cx.st) {
            cx.changed();
        }
    });
}

fn folders(ui: &mut Ui, cx: &mut Cx<'_>) {
    section(ui, "Folders and reading");
    let a = folder(ui, "Renamed files go to", &mut cx.st.output, "Where each file is");
    let b = folder(ui, "Converted files go to", &mut cx.st.convert_output, "Where each file is");
    if a || b {
        cx.changed();
    }
    spot(ui, "Read video quality", |ui| {
        let t = "Read the resolution from the video when its name doesn't say it";
        if tick(ui, &mut cx.st.read_streams, t) {
            cx.changed();
        }
    });
}
