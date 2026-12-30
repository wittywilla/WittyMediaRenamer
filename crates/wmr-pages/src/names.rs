//! How files are named.

use std::collections::BTreeMap;

use eframe::egui::{self, Align, Layout, RichText, ScrollArea, Ui, vec2};
use wmr_core::chars::{Chars, ODD, Way};
use wmr_core::model::{Info, Kind};
use wmr_core::template::{keeping_format, render_with};
use wmr_ui::theme::{Icon, bold, colors};
use wmr_ui::widgets::{cut, edit, icon_button, named, note};

use crate::naming;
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
pub fn full(kind: Kind) -> Info {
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
        presets(ui, cx);
    });
    ui.add_space(2.0);
    let size = ui.available_size();
    let high = (size.y - 128.0).max(150.0);
    let list = (size.x * 0.4).clamp(230.0, 440.0);
    spot(ui, "Patterns", |ui| {
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(list, high), Layout::top_down(Align::Min), |ui| {
                ui.set_width(list);
                ScrollArea::vertical().id_salt("kinds").auto_shrink(false).show(ui, |ui| kinds(ui, cx));
            });
            let w = (ui.available_width() - 4.0).max(200.0);
            ui.allocate_ui_with_layout(vec2(w, high), Layout::top_down(Align::Min), |ui| {
                ui.set_width(w);
                ScrollArea::vertical().id_salt("change").auto_shrink(false).show(ui, |ui| {
                    ui.set_width(ui.available_width() - 12.0);
                    let kind = cx.held.kind;
                    ui.label(RichText::new(kind.label()).font(bold(14.0)));
                    let (info, old) = sample(kind);
                    if naming::editor(ui, cx.st, &mut cx.held.typed, &info, old, &full(kind)) {
                        cx.changed();
                    }
                });
            });
        });
    });
    ui.separator();
    spot(ui, "Odd characters", |ui| odd(ui, cx));
}

/// Which preset is in use, and what can be done with it.
fn presets(ui: &mut Ui, cx: &mut Cx<'_>) {
    ui.horizontal(|ui| {
        let c = colors(ui).dim;
        ui.label(RichText::new("Preset").color(c));
        if naming::preset_pick(ui, cx.st, 210.0, "Preset") {
            cx.held.naming = None;
            cx.changed();
        }
        if ui.button("Save as new…").clicked() {
            cx.held.naming = Some((false, String::new(), None));
        }
        if cx.st.preset().is_some() {
            if ui.button("Rename…").clicked() {
                cx.held.naming = Some((true, cx.st.naming().to_owned(), None));
            }
            if ui.button("Delete").on_hover_text("Goes back to the preset it began as").clicked() {
                cx.st.delete_preset();
                cx.held.naming = None;
                cx.changed();
            }
        }
        ui.add_space(8.0);
        spot(ui, "Video format", |ui| {
            let r = edged(ui, |ui| ui.checkbox(&mut cx.st.keep_format, "Keep the video format"));
            if r.on_hover_text("x264, x.265 or HEVC, as the old name writes it. Added at the end").changed() {
                cx.changed();
            }
        });
    });
    if let Some((rename, name, wrong)) = &mut cx.held.naming {
        let (mut go, mut stop) = (false, false);
        ui.horizontal(|ui| {
            ui.label(if *rename { "New name" } else { "Name of the new preset" });
            let r = ui.add(wide(edit(name), 220.0).char_limit(60));
            named(&r, "Name of the preset");
            go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) || ui.button("Save").clicked();
            stop = ui.button("Cancel").clicked();
            if let Some(e) = wrong {
                ui.colored_label(colors(ui).bad, e.as_str());
            }
        });
        if go {
            let done = if *rename { cx.st.rename_preset(name) } else { cx.st.save_preset(name) };
            match done {
                Ok(()) => {
                    stop = true;
                    cx.changed();
                }
                Err(e) => *wrong = Some(e),
            }
        }
        if stop {
            cx.held.naming = None;
        }
    } else {
        naming::in_use(ui, cx.st);
    }
}

/// Every kind with an example. A click chooses the one to change.
fn kinds(ui: &mut Ui, cx: &mut Cx<'_>) {
    let k = colors(ui);
    ui.spacing_mut().item_spacing.y = 1.0;
    let w = ui.available_width() - 12.0;
    for kind in Kind::ALL {
        let (info, old) = sample(kind);
        let (r, resp) = ui.allocate_exact_size(vec2(w, 36.0), egui::Sense::click());
        let on = cx.held.kind == kind;
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, format!("Change {}", kind.label())));
        if resp.clicked() {
            cx.held.kind = kind;
        }
        if on || resp.hovered() || resp.has_focus() {
            ui.painter().rect_filled(r, 5.0, if on { k.accent.gamma_multiply(0.35) } else { k.hover });
        }
        let p = cx.st.pattern(kind);
        let own = p != cx.st.base_style().pattern(kind);
        let p = if cx.st.keep_format { keeping_format(p, kind) } else { p };
        let name = render_with(&p, &info, old, &cx.st.chars).unwrap_or_else(|e| e);
        let mut ui = ui.new_child(egui::UiBuilder::new().id_salt(kind.key()).max_rect(r.shrink2(vec2(8.0, 2.0))));
        ui.spacing_mut().item_spacing.y = 0.0;
        let head = if own { format!("{} · changed", kind.label()) } else { kind.label().to_owned() };
        // Text that can be selected would take the click.
        for t in [RichText::new(head).size(13.0), RichText::new(name.rsplit('/').next().unwrap_or(&name)).size(12.0).color(k.accent_text)] {
            ui.add(egui::Label::new(t).selectable(false).truncate());
        }
    }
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
                cell(ui, w, |ui| cut(ui, RichText::new(t).size(12.0).color(col)));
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
                .hint_text(RichText::new(hint).size(12.0));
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
