//! How files are named.

use std::collections::BTreeMap;

use eframe::egui::{self, Align, ComboBox, Layout, RichText, ScrollArea, TextEdit, Ui, vec2};
use wmr_core::chars::{Chars, ODD, Way};
use wmr_core::model::{Info, Kind};
use wmr_core::template::{FIELDS, Style, keeping_format, pattern_for, render, render_with};
use wmr_ui::theme::{Icon, colors};
use wmr_ui::widgets::{cut, edit, icon_button, named, note, section};

use crate::parts::{Cx, cell, edged, spot, wide};

const LABEL: f32 = 112.0;

/// A file of each kind, with its old name. All are in the public domain or openly licensed.
fn sample(kind: Kind) -> (Info, &'static str) {
    let s = str::to_owned;
    let base = Info { kind, ..Info::default() };
    let id = |k: &str, v: &str| BTreeMap::from([(s(k), s(v))]);
    match kind {
        Kind::Movie => (
            Info {
                title: s("Big Buck Bunny"),
                year: Some(2008),
                edition: s("60fps"),
                resolution: s("1080p"),
                source: s("BluRay"),
                video_codec: s("x265"),
                video_format: s("x265"),
                ids: id("imdb", "tt1254207"),
                ..base
            },
            "big.buck.bunny.2008.60fps.1080p.bluray.x265",
        ),
        Kind::Episode => (
            Info {
                title: s("Caminandes"),
                year: Some(2013),
                season: Some(1),
                episodes: vec![2],
                episode_title: s("Gran Dillama"),
                resolution: s("1080p"),
                ..base
            },
            "caminandes.s01e02.1080p",
        ),
        Kind::Anime => (
            Info {
                title: s("Pepper & Carrot"),
                season: Some(1),
                episodes: vec![3],
                absolute: Some(3),
                episode_title: s("The Secret Ingredients"),
                ..base
            },
            "[Group] Pepper & Carrot - 03",
        ),
        Kind::Music => (
            Info {
                title: s("Aria"),
                artist: s("Kimiko Ishizaka"),
                album: s("Open Goldberg Variations"),
                year: Some(2012),
                track: Some(1),
                ..base
            },
            "01 aria",
        ),
        Kind::MusicVideo => {
            (Info { title: s("Snappy Songs"), artist: s("Sissle and Blake"), year: Some(1923), ..base }, "sissle_and_blake_snappy_songs")
        }
        Kind::Audiobook => (
            Info {
                title: s("Moby Dick"),
                artist: s("Herman Melville"),
                year: Some(1851),
                track: Some(1),
                episode_title: s("Loomings"),
                ..base
            },
            "mobydick_001",
        ),
        Kind::Game => (
            Info { title: s("Tobu Tobu Girl"), system: s("gb"), region: s("World"), revision: s("Rev 1"), ..base },
            "tobutobugirl_v1.1",
        ),
        Kind::Disc => {
            (Info { title: s("Elephants Dream"), year: Some(2006), disc: Some(1), ..base }, "ELEPHANTS_DREAM_D1")
        }
        Kind::Creator => (
            Info {
                title: s("Big Buck Bunny 60fps 4K"),
                channel: s("Blender"),
                date: s("2014-11-10"),
                video_id: s("aqz-KE-bpKQ"),
                ..base
            },
            "Big Buck Bunny 60fps 4K [aqz-KE-bpKQ]",
        ),
        Kind::Book => (Info { title: s("Dracula"), artist: s("Bram Stoker"), year: Some(1897), ..base }, "dracula"),
        Kind::Other => (Info { title: s("Holiday 2024"), ..base }, "holiday 2024"),
    }
}

/// Everything filled in, so that only a mistake in the pattern itself is one.
fn full(kind: Kind) -> Info {
    let s = || "A1".to_owned();
    Info {
        kind,
        title: s(),
        year: Some(2000),
        season: Some(1),
        episodes: vec![1],
        absolute: Some(1),
        date: "2000-01-01".into(),
        episode_title: s(),
        part: Some(1),
        edition: s(),
        resolution: s(),
        source: s(),
        video_codec: s(),
        video_format: s(),
        audio_codec: s(),
        channels: s(),
        hdr: s(),
        group: s(),
        language: s(),
        artist: s(),
        album: s(),
        album_artist: s(),
        track: Some(1),
        disc: Some(1),
        system: s(),
        region: s(),
        revision: s(),
        flags: s(),
        serial: s(),
        channel: s(),
        video_id: s(),
        playlist: s(),
        ids: ["imdb", "tmdb", "tvdb", "tvmaze"].map(|k| (k.to_owned(), s())).into(),
        ..Info::default()
    }
}

pub fn page(ui: &mut Ui, cx: &mut Cx<'_>) {
    spot(ui, "Naming style", |ui| {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let c = colors(ui).dim;
            cell(ui, LABEL, |ui| ui.label(RichText::new("Names for").color(c)));
            let was = cx.st.style;
            let r = ComboBox::from_id_salt("style").width(190.0).selected_text(was.label()).show_ui(ui, |ui| {
                for s in Style::ALL {
                    ui.selectable_value(&mut cx.st.style, s, s.label());
                }
            });
            named(&r.response, "Naming style");
            if was != cx.st.style {
                cx.changed();
            }
            if was != Style::Custom && ui.button("Change these patterns").clicked() {
                // What was changed by hand before is kept.
                for k in Kind::ALL {
                    if !cx.st.patterns.contains_key(k.key()) {
                        let p = was.pattern(k).to_owned();
                        if p != Style::Witty.pattern(k) {
                            cx.st.patterns.insert(k.key().into(), p.clone());
                        }
                        cx.held.drafts.insert(k, p);
                    }
                }
                cx.st.style = Style::Custom;
                cx.changed();
            }
        });
    });
    spot(ui, "Video format", |ui| {
        ui.horizontal(|ui| {
            let c = colors(ui).dim;
            cell(ui, LABEL, |ui| ui.label(RichText::new("Video format").color(c)));
            if edged(ui, |ui| ui.checkbox(&mut cx.st.keep_format, "Keep it from the old name")).changed() {
                cx.changed();
            }
            note(ui, "x264, x.265, HEVC, as the old name writes it. Added at the end.");
        });
    });
    spot(ui, "Odd characters", |ui| odd(ui, cx));
    ui.add_space(6.0);
    let size = ui.available_size();
    let words = (size.x * 0.34).clamp(236.0, 420.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(size.x - words - 8.0, size.y), Layout::top_down(Align::Min), |ui| {
            ui.set_width(size.x - words - 8.0);
            ScrollArea::vertical().id_salt("patterns").auto_shrink(false).show(ui, |ui| {
                ui.set_width(ui.available_width() - 12.0);
                spot(ui, "Patterns", |ui| {
                    for k in Kind::ALL {
                        pattern(ui, cx, k);
                    }
                });
            });
        });
        ui.allocate_ui_with_layout(vec2(words, size.y), Layout::top_down(Align::Min), |ui| {
            ui.set_width(words);
            ScrollArea::vertical().id_salt("words").auto_shrink(false).show(ui, |ui| help(ui, cx));
        });
    });
}

const TITLE: &str = "What Is Art?: Part 1/2";

/// What becomes of characters most systems can't store.
fn odd(ui: &mut Ui, cx: &mut Cx<'_>) {
    let k = colors(ui);
    let c = &mut cx.st.chars;
    let was = c.clone();
    let label = |ui: &mut Ui, t: &str| cell(ui, LABEL, |ui| ui.label(RichText::new(t).color(k.dim)));
    let w = ((ui.available_width() - LABEL) / 3.0 - 6.0).min(300.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 20.0;
        ui.horizontal(|ui| {
            label(ui, "Odd characters");
            for way in Way::ALL {
                let r = cell(ui, w, |ui| edged(ui, |ui| ui.radio(c.way == way, way.label())));
                if r.on_hover_text(way.about()).clicked() {
                    c.way = way;
                }
            }
        });
        ui.spacing_mut().interact_size.y = 15.0;
        ui.horizontal(|ui| {
            cell(ui, LABEL, |ui| note(ui, "Example"));
            for way in Way::ALL {
                let mut like = c.clone();
                like.way = way;
                let t = like.clean(TITLE);
                let col = if c.way == way { k.accent_text } else { k.dim };
                cell(ui, w, |ui| cut(ui, RichText::new(t).size(11.5).color(col)));
            }
        });
    });
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        label(ui, "My replacements");
        ui.spacing_mut().item_spacing.x = 4.0;
        for o in ODD {
            ui.label(RichText::new(o).monospace());
            let normal = Chars::new(c.way).clean(&o.to_string());
            let own = c.own.get(&o);
            let hint = if own.is_some() || normal.is_empty() { "none".to_owned() } else { normal };
            let mut t = own.cloned().unwrap_or_default();
            let e = wide(edit(&mut t), 42.0)
                .char_limit(8)
                .text_color(k.accent_text)
                .hint_text(RichText::new(hint).size(10.5));
            let r = ui.add(e);
            named(&r, &format!("Instead of {o}"));
            if r.changed() {
                // These can't be put back in this way, so they don't stay in the box either.
                t.retain(|c| !ODD.contains(&c) && !c.is_control());
                c.own.insert(o, t);
            }
        }
        if !c.own.is_empty() && icon_button(ui, Icon::Back, "My replacements: remove them all").clicked() {
            c.own.clear();
        }
    });
    let t = match c.way {
        Way::Keep => {
            "Even so, / is never kept, because it parts folders. If a drive can't store a character, you are asked what to put \
             instead."
        }
        Way::Plain => "Works on every system. What you type above goes first.",
        Way::LookAlike => "Wide signs that look alike and work on every system. What you type above goes first.",
    };
    note(ui, &format!("{t} The example is “{TITLE}”."));
    if *c != was {
        cx.changed();
    }
}

fn pattern(ui: &mut Ui, cx: &mut Cx<'_>, kind: Kind) {
    let k = colors(ui);
    let (info, old) = sample(kind);
    let own = cx.st.style == Style::Custom;
    let mut wrong = None;
    ui.spacing_mut().item_spacing.y = 1.0;
    ui.horizontal(|ui| {
        cell(ui, LABEL, |ui| ui.label(kind.label()));
        if !own {
            let p = pattern_for(cx.st.style, kind, &cx.st.patterns);
            let p = if cx.st.keep_format { keeping_format(p, kind) } else { p };
            cut(ui, RichText::new(&p).monospace().color(k.dim));
            return;
        }
        let normal = Style::Witty.pattern(kind);
        let d = cx.held.drafts.entry(kind).or_default();
        let reset = if d == normal { 0.0 } else { 30.0 };
        let line = wide(edit(d), ui.available_width() - reset).font(egui::TextStyle::Monospace).hint_text(normal);
        let r = ui.add(line);
        named(&r, &format!("Pattern for {}", kind.label()));
        if r.has_focus() {
            cx.held.pattern = Some((kind, r.id));
        }
        let back = reset > 0.0
            && icon_button(ui, Icon::Back, &format!("{}: back to the normal pattern", kind.label())).clicked();
        if back {
            normal.clone_into(d);
        }
        wrong = if d.trim().is_empty() { None } else { render(d, &full(kind), old).err() };
        if (back || r.changed()) && wrong.is_none() {
            keep(cx, kind);
        }
    });
    ui.horizontal_top(|ui| {
        ui.add_space(LABEL + ui.spacing().item_spacing.x);
        let p = pattern_for(cx.st.style, kind, &cx.st.patterns);
        let text = match (wrong, render_with(&p, &info, old, &cx.st.chars)) {
            (Some(e), _) => RichText::new(format!("Not used: {e}")).color(k.bad),
            (None, Ok(n)) => RichText::new(n).color(k.accent_text),
            (None, Err(e)) => RichText::new(format!("{e} for “{old}”")).color(k.warn),
        };
        ui.add(egui::Label::new(text.size(11.5)).wrap());
    });
    ui.add_space(3.0);
}

/// Puts a good draft in the settings.
fn keep(cx: &mut Cx<'_>, kind: Kind) {
    let d = cx.held.drafts.get(&kind).cloned().unwrap_or_default();
    if d.trim().is_empty() || d == Style::Witty.pattern(kind) {
        cx.st.patterns.remove(kind.key());
    } else {
        cx.st.patterns.insert(kind.key().into(), d);
    }
    cx.changed();
}

/// Puts a word where the cursor was in the pattern typed in last.
fn insert(ui: &Ui, cx: &mut Cx<'_>, word: &str) {
    let Some((kind, id)) = cx.held.pattern else { return };
    let d = cx.held.drafts.entry(kind).or_default();
    let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    let n = d.chars().count();
    let at = state.cursor.char_range().map_or(n, |r| r.primary.index.0).min(n);
    let byte = d.char_indices().nth(at).map_or(d.len(), |(i, _)| i);
    let word = format!("{{{word}}}");
    d.insert_str(byte, &word);
    let end = egui::text::CCursor::new(at + word.chars().count());
    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
    state.store(ui.ctx(), id);
    ui.memory_mut(|m| m.request_focus(id));
    if render(d, &full(kind), "a").is_ok() {
        keep(cx, kind);
    }
}

fn help(ui: &mut Ui, cx: &mut Cx<'_>) {
    let k = colors(ui);
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.spacing_mut().interact_size.y = 17.0;
    let row = |ui: &mut Ui, a: &str, b: &str| {
        ui.horizontal(|ui| {
            cell(ui, 114.0, |ui| ui.label(RichText::new(a).monospace().color(k.accent_text)));
            note(ui, b);
        });
    };
    row(ui, "/", "A folder");
    row(ui, "< - {year}>", "Left out when empty");
    row(ui, "{season:02}", "Two digits");
    row(ui, "{title|dots}", "Or underscores, upper, lower");
    row(ui, "{title|article}", "Lattice, The");
    row(ui, "{title|initial}", "First letter");
    spot(ui, "Words", |ui| {
        section(ui, "Words");
        let on = cx.st.style == Style::Custom && cx.held.pattern.is_some();
        if cx.st.style == Style::Custom {
            note(ui, "Click one to put it in the pattern you are typing.");
        }
        for (w, about) in FIELDS {
            ui.horizontal(|ui| {
                let t = RichText::new(*w).monospace().color(if on { k.accent_text } else { k.text });
                let hit = cell(ui, 114.0, |ui| {
                    if !on {
                        ui.label(t);
                        return false;
                    }
                    let r = ui.link(t);
                    named(&r, &format!("Insert {w}"));
                    r.clicked()
                });
                note(ui, about);
                if hit {
                    insert(ui, cx, w);
                }
            });
        }
    });
}
