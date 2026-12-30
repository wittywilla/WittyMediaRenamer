//! What the first run asks and Preferences begin with: the player, what is saved and how, and the look. Then the details.

use eframe::egui::{self, Color32, ComboBox, FontId, PopupCloseBehavior, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use wmr_core::lang;
use wmr_core::metadata::Mode;
use wmr_core::model::{Info, Kind};
use wmr_core::settings::{Layout, Settings, TitleStyle, Tint};
use wmr_core::template::{Style, render_with};
use wmr_core::titles::Others;
use wmr_ui::theme::{bold, colors, font};
use wmr_ui::widgets::{callout, named};

use crate::parts::{
    Cx, Tile, card, described, folder, heading, note, pick, row, section, split, spot, strong, switch, tick, tiles,
};

pub fn page(ui: &mut Ui, cx: &mut Cx<'_>) {
    heading(ui, WATCH, SAME);
    watch(ui, cx);
    section(ui, SAVE);
    saved(ui, cx);
    section(ui, FORM);
    form(ui, cx);
    ui.add_space(6.0);
    preview(ui, cx.st);
    section(ui, "How it looks");
    spot(ui, "Layout", |ui| layouts(ui, cx));
    card(ui, |ui| {
        look(ui, cx);
        split(ui);
        titles_in(ui, cx);
    });
    section(ui, "When you add files");
    card(ui, |ui| {
        search(ui, cx);
        split(ui);
        if folder(ui, "Renamed files go to", &mut cx.st.output, "Where each file is") {
            cx.changed();
        }
    });
}

/// What fewer people change.
pub fn details_page(ui: &mut Ui, cx: &mut Cx<'_>) {
    heading(ui, "Details", "Finer choices about subtitles, logos and titles.");
    section(ui, "Subtitles");
    card(ui, |ui| subtitles(ui, cx));
    section(ui, "Logos and other names");
    card(ui, |ui| extras(ui, cx));
    section(ui, "Titles in other languages");
    card(ui, |ui| other_names(ui, cx));
    section(ui, "Files");
    card(ui, |ui| {
        if folder(ui, "Converted files go to", &mut cx.st.convert_output, "Where each file is") {
            cx.changed();
        }
        split(ui);
        let about = "Read from the video when its name doesn't say the resolution.";
        if switch(ui, &mut cx.st.read_streams, "Read video quality", about) {
            cx.changed();
        }
    });
}

pub const WATCH: &str = "Where do you watch?";
/// What the servers have in common, and what they don't.
pub const SAME: &str = "Every server gets the same names and the same info. The only difference is the witty files.";
pub const SAVE: &str = "Save with each video";
pub const FORM: &str = "How it is saved";

/// What a person watches with: how names look, and in what form the rest is saved. Everything is saved for everyone;
/// whoever wants less takes the tick away.
const PLAYERS: [(&str, &str, Style, Mode); 3] = [
    ("WittyMediaServer", "One .wittyinfo archive of the same things for each video, with room for more, such as extras", Style::Witty, Mode::Witty),
    ("Plex, Jellyfin, Emby or Kodi", "Info, pictures and subtitles as separate files beside each video. All of them read the same files", Style::Servers, Mode::Standard),
    ("I just open the files", "New names, and every file stays in its folder", Style::InPlace, Mode::Standard),
];

fn player(st: &Settings) -> Option<usize> {
    // Names with a server's own IDs are chosen under Names. The files beside the videos are the same.
    let style = match st.style {
        Style::Plex | Style::Jellyfin | Style::Kodi => Style::Servers,
        s => s,
    };
    PLAYERS.iter().position(|p| p.2 == style)
}

/// The one question everything else follows from.
pub fn watch(ui: &mut Ui, cx: &mut Cx<'_>) {
    spot(ui, WATCH, |ui| {
        let now = player(cx.st);
        let all: Vec<_> = PLAYERS
            .iter()
            .enumerate()
            .map(|(i, p)| Tile { title: p.0, about: p.1, on: now == Some(i), wide: 1.0, off: false })
            .collect();
        let rows: &[usize] = if ui.available_width() < 600.0 { &[2, 1] } else { &[3] };
        if let Some(i) = tiles(ui, false, rows, &all).0
            && now != Some(i)
        {
            cx.st.style = PLAYERS[i].2;
            cx.st.preset.clear();
            // A choice of both, or of nothing, was made on purpose.
            if matches!(cx.st.metadata, Mode::Witty | Mode::Standard) {
                cx.st.metadata = PLAYERS[i].3;
            }
            cx.changed();
        }
        if now.is_none() {
            note(ui, "You use names of your own now. They are under Names.");
        }
    });
}

/// What is saved with the names. Each can be left out, whatever it is saved for.
pub fn saved(ui: &mut Ui, cx: &mut Cx<'_>) {
    spot(ui, SAVE, |ui| {
        let some = cx.st.metadata != Mode::None;
        let t = |title, about, on, wide| Tile { title, about, on, wide, off: false };
        // Nothing of it is saved: chosen again under "How it is saved".
        let grey = |x: Tile<'static>| Tile { off: !some, ..x };
        let subs = cx.st.also_subtitles;
        let all = [
            grey(t("Info", "Story, cast and ratings", some && cx.st.story, 1.0)),
            grey(t("Pictures", "Posters and backgrounds", some && cx.st.artwork, 1.0)),
            t("Subtitles", if subs { " " } else { "In as many languages as you like, where a match is sure" }, subs, 2.0),
        ];
        let rows: &[usize] = if ui.available_width() < 700.0 { &[2, 1] } else { &[3] };
        let (hit, at) = tiles(ui, true, rows, &all);
        match hit {
            Some(2) => cx.st.also_subtitles ^= true,
            Some(0) => cx.st.story ^= true,
            Some(_) => cx.st.artwork ^= true,
            None => {}
        }
        let mut changed = hit.is_some();
        if subs {
            // In the tile, below its name: every language that is chosen, and more of them at a click.
            let r = at[2];
            let place = Rect::from_min_max(pos2(r.left() + 12.0, r.bottom() - 29.0), pos2(r.right() - 10.0, r.bottom() - 6.0));
            let mut inner = ui.new_child(egui::UiBuilder::new().id_salt("languages").max_rect(place));
            changed |= languages(&mut inner, &mut cx.st.subtitle_languages);
        }
        if changed {
            cx.changed();
        }
    });
}

/// The languages beside each other, as many as there is room for, and a list of all to check as many as are wanted.
fn languages(ui: &mut Ui, list: &mut Vec<String>) -> bool {
    let k = colors(ui);
    let mut hit = false;
    let mut gone = None;
    ui.spacing_mut().item_spacing.x = 5.0;
    ui.spacing_mut().interact_size.y = 22.0;
    ui.spacing_mut().button_padding = vec2(8.0, 1.0);
    ui.horizontal(|ui| {
        let end = ui.max_rect().right();
        let more = if list.is_empty() { "Choose languages" } else { "Add languages" };
        // The button comes first: it stays where it is while languages are added.
        let menu = egui::containers::menu::MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        let b = egui::Button::new(egui::RichText::new(more).size(12.5));
        let r = ui.push_id("add", |ui| egui::containers::menu::MenuButton::from_button(b).config(menu).ui(ui, |ui| {
            ui.set_min_width(220.0);
            note(ui, "Check as many as you like.");
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                for (c, n) in lang::all() {
                    let mut on = list.iter().any(|l| l == c);
                    if tick(ui, &mut on, &n) {
                        list.retain(|l| l != c);
                        if on {
                            list.push(c.to_owned());
                        }
                        hit = true;
                    }
                }
            });
        }).0).inner;
        named(&r, "Languages of subtitles");
        let mut shown = 0;
        for (i, l) in list.iter().enumerate() {
            let name = lang::name(l);
            let w = ui.painter().layout_no_wrap(format!("{name}  ×"), font(12.5), k.text).size().x + 21.0;
            let rest = if i + 1 < list.len() { 58.0 } else { 0.0 };
            if ui.cursor().left() + w + rest > end {
                break;
            }
            let b = egui::Button::new(egui::RichText::new(format!("{name}  ×")).size(12.5)).fill(k.bg);
            let r = ui.add(b).on_hover_text(format!("Leave out {name}"));
            named(&r, &format!("Remove {name}"));
            if r.clicked() {
                gone = Some(i);
            }
            shown = i + 1;
        }
        if shown < list.len() {
            let n = list.len() - shown;
            let rest: Vec<_> = list[shown..].iter().map(|l| lang::name(l)).collect();
            ui.label(egui::RichText::new(format!("+{n} more")).size(12.5).color(k.text)).on_hover_text(rest.join(", "));
        }
    });
    if let Some(i) = gone {
        list.remove(i);
        hit = true;
    }
    hit
}

pub fn named_form(m: Mode) -> &'static str {
    match m {
        Mode::Witty => "One file",
        Mode::Standard => "Separate files",
        Mode::Both => "Both together",
        Mode::None => "No info or pictures",
    }
}

/// In what form: for one player, for the others, or for both.
pub fn form(ui: &mut Ui, cx: &mut Cx<'_>) {
    spot(ui, FORM, |ui| {
        let now = cx.st.metadata;
        let none =
            if cx.st.also_subtitles { "Subtitles are still saved, as separate files" } else { "Only the names change" };
        let all = [
            (Mode::Witty, "A .wittyinfo archive, for WittyMediaServer"),
            (Mode::Standard, "Loose .nfo, .jpg and .srt files, for all other servers"),
            (Mode::Both, "The archive and the loose files. Takes more room"),
            (Mode::None, none),
        ];
        let shown = all.map(|(m, about)| Tile { title: named_form(m), about, on: m == now, wide: 1.0, off: false });
        let rows: &[usize] = if ui.available_width() < 700.0 { &[2, 2] } else { &[4] };
        if let Some(i) = tiles(ui, false, rows, &shown).0
            && all[i].0 != now
        {
            cx.st.metadata = all[i].0;
            // A form for nothing would look like a choice that did nothing.
            if now == Mode::None && !cx.st.story && !cx.st.artwork {
                (cx.st.story, cx.st.artwork) = (true, true);
            }
            cx.changed();
        }
    });
}

/// What the choices do to one film: the old name, the new one, and the files beside it.
pub fn preview(ui: &mut Ui, st: &Settings) {
    let k = colors(ui);
    let (witty, loose) =
        (matches!(st.metadata, Mode::Witty | Mode::Both), matches!(st.metadata, Mode::Standard | Mode::Both));
    let langs: &[String] = if st.also_subtitles { &st.subtitle_languages } else { &[] };
    let old = "NightFerry_1987_[DVDRip]";
    let info = Info { kind: Kind::Movie, title: "Night Ferry".into(), year: Some(1987), ..Info::default() };
    let name = render_with(&st.pattern(Kind::Movie), &info, old, &st.chars).unwrap_or_else(|_| old.into());
    let name = name.rsplit('/').next().unwrap_or_default().to_owned();
    let mut files = Vec::new();
    if witty {
        files.push(format!("{name}.wittyinfo"));
    }
    if loose && st.story {
        files.push(format!("{name}.nfo"));
    }
    if loose && st.artwork {
        files.push(format!("{name}-poster.jpg"));
    }
    if st.metadata != Mode::Witty {
        files.extend(langs.iter().map(|l| format!("{name}.{l}.srt")));
    }
    let inside: Vec<&str> = [(st.story, "story"), (st.artwork, "poster"), (!langs.is_empty(), "subtitles")]
        .into_iter()
        .filter(|x| x.0)
        .map(|x| x.1)
        .collect();
    let words = match (&inside[..], st.metadata) {
        _ if files.is_empty() => "Only the name changes".to_owned(),
        ([], Mode::Witty) => "Says which film it is".to_owned(),
        ([a], Mode::Witty) => format!("With the {a} inside"),
        ([a @ .., b], Mode::Witty) => format!("With {} and {b} inside", a.join(", ")),
        _ => String::new(),
    };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 98.0), Sense::hover());
    let said = format!("Example: {name}.avi. {}. {words}", files.join(", "));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &said));
    let p = ui.painter().with_clip_rect(r);
    p.rect_filled(r, 10.0, k.raised);
    let pic = Rect::from_min_size(r.min + vec2(14.0, 13.0), vec2(50.0, 72.0));
    if st.metadata != Mode::None && st.artwork {
        ferry(&p, pic)
    } else {
        _ = p.rect_filled(pic, 4.0, k.line)
    }
    let x = pic.right() + 16.0;
    let right = r.right() - 14.0;
    // The files take a second line when they don't fit in one: laid out first, then put in the middle.
    let chips: Vec<_> =
        files.into_iter().map(|f| p.layout_no_wrap(f, FontId::monospace(11.5), k.accent)).collect();
    let (mut at, mut line, mut places) = (x, 0, Vec::new());
    for g in &chips {
        let w = g.size().x + 14.0;
        if at > x && at + w > right {
            (at, line) = (x, line + 1);
        }
        places.push((at, line));
        at += w + 6.0;
    }
    let lines = line.min(1);
    let mut y = r.center().y - 33.0 - lines as f32 * 11.0;
    let f = egui::text::TextFormat {
        font_id: FontId::monospace(12.0),
        color: k.faint,
        strikethrough: Stroke::new(1.0, k.faint),
        ..Default::default()
    };
    p.galley(pos2(x, y), p.layout_job(egui::text::LayoutJob::single_section(format!("{old}.avi"), f)), k.faint);
    y += 17.0;
    p.text(pos2(x, y), egui::Align2::LEFT_TOP, format!("{name}.avi"), bold(16.0), k.text);
    y += 25.0;
    let more = line > 1;
    for (g, (at, line)) in chips.into_iter().zip(places).filter(|c| c.1.1 < 2) {
        let b = Rect::from_min_size(pos2(at, y + line as f32 * 23.0), g.size() + vec2(14.0, 6.0));
        p.rect_filled(b, 4.0, k.accent.gamma_multiply(0.16));
        p.galley(b.min + vec2(7.0, 3.0), g, k.accent);
    }
    let words = if more { "and more".to_owned() } else { words };
    let g = p.layout_no_wrap(words, font(12.5), k.dim);
    if at > x {
        at += 6.0;
    }
    if at + g.size().x <= right {
        p.galley(pos2(at, y + lines as f32 * 23.0 + 3.0), g, k.dim);
    }
}

fn ferry(p: &egui::Painter, r: Rect) {
    let c = Color32::from_rgb;
    let at = |x: f32, y: f32| r.min + r.size() * vec2(x, y);
    p.rect_filled(r, 4.0, c(0xc2, 0x4d, 0x3f));
    let hull = vec![at(0.12, 0.6), at(0.88, 0.6), at(0.76, 0.76), at(0.24, 0.76)];
    p.add(Shape::convex_polygon(hull, c(0x2a, 0x12, 0x1c), Stroke::NONE));
    p.rect_filled(Rect::from_min_max(at(0.28, 0.46), at(0.72, 0.6)), 0.0, c(0xf7, 0xe3, 0xc8));
    p.rect_filled(Rect::from_min_max(at(0.44, 0.28), at(0.55, 0.46)), 0.0, c(0x2a, 0x12, 0x1c));
}

pub fn search(ui: &mut Ui, cx: &mut Cx<'_>) {
    spot(ui, "Search as files are added", |ui| {
        let about = "Only what the names say is sent, never your files.";
        if switch(ui, &mut cx.st.search_added, "Look up titles as soon as files are added", about) {
            cx.changed();
        }
    });
}

/// Light or dark, and how large.
pub fn look(ui: &mut Ui, cx: &mut Cx<'_>) {
    spot(ui, "Theme", |ui| {
        if pick(ui, "Light or dark", &mut cx.st.light, &[(false, "Dark", ""), (true, "Light", "")]) {
            ui.ctx().set_theme(if cx.st.light { egui::Theme::Light } else { egui::Theme::Dark });
            cx.changed();
        }
        ui.add_space(8.0);
        tints(ui, cx);
    });
    split(ui);
    spot(ui, "Text size", |ui| {
        let all = [(1.0, "Normal", ""), (1.15, "A bit larger", ""), (1.3, "Large", ""), (1.5, "Very large", "")];
        if pick(ui, "Text size", &mut cx.st.text_size, &all) {
            cx.changed();
        }
    });
    split(ui);
    spot(ui, "Row height", |ui| {
        let all = [(false, "Compact", "As many files as possible"), (true, "Comfortable", "Posters and larger names")];
        if pick(ui, "Row height", &mut cx.st.comfortable, &all) {
            cx.changed();
        }
    });
}

/// The color themes, each shown in its own colors.
fn tints(ui: &mut Ui, cx: &mut Cx<'_>) {
    let k = colors(ui);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for (n, t) in Tint::ALL.into_iter().enumerate() {
            let on = cx.st.tint == t;
            let own = wmr_ui::theme::theme_colors(n, cx.st.light);
            let g = ui.painter().layout_no_wrap(t.label().to_owned(), if on { bold(13.0) } else { font(13.0) }, own.text);
            let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 62.0, 34.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, t.label()));
            let p = ui.painter();
            p.rect_filled(r, 6.0, own.bg);
            for (at, c) in [own.accent, own.warn, own.sel].into_iter().enumerate() {
                p.circle_filled(pos2(r.left() + 14.0 + at as f32 * 13.0, r.center().y), 5.0, c);
            }
            p.galley(pos2(r.left() + 50.0, r.center().y - g.size().y / 2.0), g, own.text);
            let edge = if on { Stroke::new(2.0, k.accent) } else { Stroke::new(1.0, if resp.hovered() { k.text } else { k.edge }) };
            p.rect_stroke(r, 6.0, edge, egui::StrokeKind::Inside);
            if resp.clicked() && !on {
                cx.st.tint = t;
                wmr_ui::theme::use_theme(ui.ctx(), n);
                cx.changed();
            }
        }
    });
}

pub fn titles_in(ui: &mut Ui, cx: &mut Cx<'_>) {
    spot(ui, "Titles in", |ui| {
        row(ui, "Titles in", "", |ui| {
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
    let gap = 10.0;
    let n = Layout::ALL.len() as f32;
    let w = ((ui.available_width() - gap * (n - 1.0)) / n).min(460.0);
    let high = (w * 0.44).min(116.0).round();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for l in Layout::ALL {
            let on = cx.st.layout == l;
            let about = ui.painter().layout(l.about().to_owned(), font(12.5), k.dim, w - 24.0);
            let (r, resp) = ui.allocate_exact_size(vec2(w, high + 48.0 + about.size().y), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, l.label()));
            let p = ui.painter();
            let fill = if on {
                k.raised.lerp_to_gamma(k.accent, 0.2)
            } else if resp.hovered() {
                k.line
            } else {
                k.raised
            };
            p.rect_filled(r, 10.0, fill);
            sketch(p, Rect::from_min_size(r.min + vec2(12.0, 12.0), vec2(w - 24.0, high)), l, &k);
            let y = r.top() + high + 28.0;
            // A ring as in the other choices: which one is on is seen without its color.
            let c = pos2(r.right() - 20.0, y);
            if on {
                p.circle_filled(c, 8.0, k.accent);
                p.circle_filled(c, 3.0, k.on_accent);
            } else {
                p.circle_stroke(c, 7.25, Stroke::new(1.5, k.edge));
            }
            p.text(pos2(r.left() + 12.0, y), egui::Align2::LEFT_CENTER, l.label(), bold(14.0), k.text);
            p.galley(pos2(r.left() + 12.0, y + 11.0), about, k.dim);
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
    part(0.0, 0.0, 1.0, 0.1, k.line);
    part(0.0, 0.88, 1.0, 0.12, k.line);
    part(0.82, 0.905, 0.16, 0.07, k.accent);
    // A title with its files: old names, new names.
    let files = |x: f32, w: f32, y: f32, n: usize| {
        for n in 0..n {
            let y = y + n as f32 * 0.09;
            part(x, y, 0.4 * w, 0.045, k.faint);
            part(x + 0.46 * w, y, if n % 2 == 0 { 0.5 } else { 0.42 } * w, 0.045, k.text);
        }
    };
    match l {
        Layout::Side => {
            part(0.0, 0.14, 0.7, 0.08, k.raised);
            files(0.03, 0.64, 0.26, 3);
            part(0.0, 0.54, 0.7, 0.08, k.raised);
            files(0.03, 0.64, 0.66, 2);
            part(0.72, 0.1, 0.28, 0.78, k.hover);
            part(0.74, 0.15, 0.24, 0.3, k.ask);
            part(0.75, 0.19, 0.16, 0.05, k.warn);
            for n in 0..4 {
                part(0.74, 0.52 + n as f32 * 0.085, 0.24, 0.045, k.line);
            }
        }
        Layout::Row => {
            part(0.0, 0.14, 1.0, 0.08, k.raised);
            files(0.03, 0.94, 0.26, 2);
            part(0.03, 0.43, 0.94, 0.27, k.hover);
            part(0.05, 0.47, 0.3, 0.19, k.ask);
            part(0.06, 0.5, 0.18, 0.05, k.warn);
            part(0.4, 0.48, 0.5, 0.05, k.line);
            part(0.4, 0.58, 0.42, 0.05, k.line);
            files(0.03, 0.94, 0.75, 1);
        }
        Layout::Left => {
            part(0.0, 0.1, 0.28, 0.78, k.hover);
            for n in 0..6 {
                let y = 0.15 + n as f32 * 0.115;
                if n == 1 {
                    part(0.01, y - 0.025, 0.26, 0.11, k.sel);
                }
                part(0.025, y, 0.025, 0.07, k.accent);
                part(0.07, y + 0.01, if n % 2 == 0 { 0.17 } else { 0.12 }, 0.045, k.text);
            }
            part(0.32, 0.15, 0.06, 0.17, k.accent);
            part(0.41, 0.17, 0.3, 0.06, k.text);
            files(0.32, 0.65, 0.4, 5);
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

fn other_names(ui: &mut Ui, cx: &mut Cx<'_>) {
    spot(ui, "Titles in other languages", |ui| {
        let all = Others::ALL.map(|o| (o, o.label(), ""));
        if pick(ui, "Languages to keep", &mut cx.st.other_titles, &all) {
            cx.changed();
        }
        if cx.st.other_titles != Others::None {
            row(ui, "Episode names in", "Fetched only in the languages you pick.", |ui| {
                if chips(ui, &mut cx.st.title_languages, "Add a title language", " titles") {
                    cx.changed();
                }
            });
        }
        note(ui, "These are kept inside .wittyinfo files.");
    });
}

/// Logos, and what each service calls a title.
pub fn extras(ui: &mut Ui, cx: &mut Cx<'_>) {
    let on = cx.st.metadata != Mode::None;
    if !on {
        note(ui, "Not used now, because no info or pictures are saved.");
    }
    ui.add_enabled_ui(on, |ui| {
        spot(ui, "Everything found", |ui| {
            let mut all = cx.st.everything();
            if switch(
                ui,
                &mut all,
                "Logos and other names",
                "All of it: logos, titles in every language, and what each service calls it.",
            ) {
                cx.st.set_everything(all);
                cx.changed();
            }
        });
        split(ui);
        spot(ui, "Logos", |ui| {
            if switch(
                ui,
                &mut cx.st.logos,
                "Logos of titles, networks and studios",
                "From Wikimedia Commons, kept inside the .wittyinfo file.",
            ) {
                cx.changed();
            }
            if cx.st.logos {
                callout(ui, colors(ui).warn, |ui| {
                    strong(ui, "Logos: copyright and trademarks");
                    note(ui, wmr_core::companies::RIGHTS);
                });
            }
        });
    });
    split(ui);
    spot(ui, "Names at every service", |ui| {
        if tick(ui, &mut cx.st.every_service, "Ask every service what it calls a film") {
            cx.changed();
        }
    });
}

/// The languages and types of subtitles that every video should have. Gives whether they changed.
pub fn subtitle_wants(ui: &mut Ui, st: &mut Settings) -> bool {
    use wmr_core::submatch::Type;
    note(ui, "Every video gets a subtitle in each of these languages:");
    let mut hit = chips(ui, &mut st.subtitle_languages, "Add a subtitle language", "");
    note(ui, "And of each of these types:");
    let mut types: Vec<Type> =
        Type::ALL.into_iter().filter(|t| st.subtitle_wants().iter().any(|w| w.kind == *t)).collect();
    if types.is_empty() {
        types = if st.subtitle_types.is_empty() { vec![Type::Full] } else { st.subtitle_types.clone() };
    }
    for t in Type::ALL {
        let mut on = types.contains(&t);
        if described(ui, &mut on, t.label(), t.about()) {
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
    }
    hit
}

pub fn subtitles(ui: &mut Ui, cx: &mut Cx<'_>) {
    spot(ui, "Subtitle languages", |ui| {
        if subtitle_wants(ui, cx.st) {
            cx.changed();
        }
    });
}
