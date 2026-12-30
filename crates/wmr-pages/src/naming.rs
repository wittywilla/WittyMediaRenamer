//! Choosing and changing how files are named, for the preferences and for the main window.

use crate::parts::{cell, edged};
use eframe::egui::{self, ComboBox, RichText, TextEdit, Ui, vec2};
use wmr_core::model::{Info, Kind};
use wmr_core::settings::Settings;
use wmr_core::template::{FIELDS, Style, folders_and_name, keeping_format, ready_made, render, render_with};
use wmr_ui::theme::{bold, colors};
use wmr_ui::widgets::{cut, edit, named, note};

/// The list of ready-made and own presets. True when another was chosen.
pub fn preset_pick(ui: &mut Ui, st: &mut Settings, width: f32, name: &str) -> bool {
    let mut to: Option<Result<Style, String>> = None;
    let r = ComboBox::from_id_salt(name).width(width).truncate().selected_text(st.naming()).show_ui(ui, |ui| {
        for s in Style::READY {
            if ui.selectable_label(st.style == s, s.label()).clicked() {
                to = Some(Ok(s));
            }
        }
        if !st.presets.is_empty() {
            ui.separator();
            note(ui, "Your own");
            for p in &st.presets {
                if ui.selectable_label(st.preset() == Some(p), &p.name).clicked() {
                    to = Some(Err(p.name.clone()));
                }
            }
        }
    });
    named(&r.response, name);
    match to {
        Some(Ok(s)) => st.style = s,
        Some(Err(p)) => st.use_preset(&p),
        None => return false,
    }
    true
}

/// What is typed for one kind. It stays while it can't be used.
#[derive(Default)]
pub struct Typed {
    of: Option<(String, Kind, String)>,
    folders: String,
    name: String,
    /// The box typed in last: is it the folders', and its id.
    last: Option<(bool, egui::Id)>,
}

/// The parts that can be added with a click: what they add, and what they are called.
fn parts(kind: Kind) -> &'static [(&'static str, &'static str)] {
    match kind {
        Kind::Movie => &[
            ("{title}", "Title"),
            ("< ({year})>", "Year"),
            ("< - {edition}>", "Edition"),
            ("< - {resolution}>", "Resolution"),
            ("< - {source}>", "Source"),
            ("< - {video_codec}>", "Video codec"),
            ("< - {audio_codec}>", "Audio codec"),
            ("< - {hdr}>", "HDR"),
            ("< - {group}>", "Release group"),
            ("< [{imdb}]>", "IMDb id"),
        ],
        Kind::Episode | Kind::Anime => &[
            ("{title}", "Title"),
            ("< ({year})>", "Year"),
            ("{sxe}", "S01E02"),
            ("< - {episode_title}>", "Episode title"),
            ("< - {absolute:03}>", "Absolute number"),
            ("< - {date}>", "Air date"),
            ("< - {resolution}>", "Resolution"),
            ("< - {source}>", "Source"),
            ("< - {video_codec}>", "Video codec"),
            ("< - {group}>", "Release group"),
        ],
        Kind::Music | Kind::MusicVideo => &[
            ("{title}", "Title"),
            ("{artist} - ", "Artist"),
            ("< - {album}>", "Album"),
            ("<{track:02} - >", "Track number"),
            ("<{disc}->", "Disc number"),
            ("< ({year})>", "Year"),
        ],
        Kind::Audiobook => &[
            ("{title}", "Title"),
            ("{artist} - ", "Author"),
            ("<{track:02} - >", "Number"),
            ("{chapter}", "Chapter"),
            ("< ({year})>", "Year"),
        ],
        Kind::Game => &[
            ("{title}", "Title"),
            ("< ({region})>", "Region"),
            ("< ({languages})>", "Languages"),
            ("< (Disc {disc})>", "Disc"),
            ("< ({revision})>", "Revision"),
            ("< {flags}>", "Other marks"),
            ("< [{serial}]>", "Serial"),
        ],
        Kind::Disc => {
            &[("{title}", "Title"), ("< ({year})>", "Year"), ("< - Disc {disc}>", "Disc"), ("< [{serial}]>", "Serial")]
        }
        Kind::Creator => &[
            ("{title}", "Title"),
            ("{channel} - ", "Channel"),
            ("<{date} - >", "Upload date"),
            ("< [{video_id}]>", "Video id"),
            ("< - {resolution}>", "Resolution"),
        ],
        Kind::Book => {
            &[("{title}", "Title"), ("<{artist} - >", "Author"), ("< {track:03}>", "Number"), ("< ({year})>", "Year")]
        }
        Kind::Other => &[("{title}", "Title"), ("{original}", "Old name")],
    }
}

/// Puts text where the cursor was, or at the end.
fn insert(ui: &Ui, text: &mut String, id: Option<egui::Id>, word: &str) {
    let n = text.chars().count();
    let mut state = id.and_then(|i| TextEdit::load_state(ui.ctx(), i)).unwrap_or_default();
    let at = state.cursor.char_range().map_or(n, |r| r.primary.index.0).min(n);
    let byte = text.char_indices().nth(at).map_or(text.len(), |(i, _)| i);
    text.insert_str(byte, word);
    if let Some(id) = id {
        let end = egui::text::CCursor::new(at + word.chars().count());
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
        state.store(ui.ctx(), id);
        ui.memory_mut(|m| m.request_focus(id));
    }
}

/// Changes how a kind is named, shown on a file. `full` has every value, so that only a mistake in a pattern is one.
/// True when the settings changed.
pub fn editor(ui: &mut Ui, st: &mut Settings, t: &mut Typed, info: &Info, old: &str, full: &Info) -> bool {
    let k = colors(ui);
    let kind = info.kind;
    let now = st.pattern(kind);
    let of = (st.naming().to_owned(), kind, now.clone());
    if t.of.as_ref() != Some(&of) {
        let (f, n) = folders_and_name(&now);
        t.folders = f.strip_suffix('/').unwrap_or(f).to_owned();
        n.clone_into(&mut t.name);
        t.last = None;
        t.of = Some(of);
    }
    let like = |st: &Settings, p: &str| {
        let p = if st.keep_format { keeping_format(p.to_owned(), kind) } else { p.to_owned() };
        render_with(&p, info, old, &st.chars)
    };
    let mut hit = false;
    let choices = ready_made(kind);
    if !choices.is_empty() {
        ui.label(RichText::new("Choose how a file is called").font(bold(13.0)));
        for p in choices {
            let text = like(st, p).unwrap_or_else(|e| e);
            if edged(ui, |ui| ui.radio(*p == t.name, text).clicked()) && *p != t.name {
                (*p).clone_into(&mut t.name);
                hit = true;
            }
        }
        ui.add_space(6.0);
    }
    ui.label(
        RichText::new(if choices.is_empty() { "Write how a file is called" } else { "Or write your own" })
            .font(bold(13.0)),
    );
    for (label, folder) in [("Folders", true), ("File name", false)] {
        ui.horizontal(|ui| {
            cell(ui, 64.0, |ui| ui.label(RichText::new(label).color(k.dim)));
            let text = if folder { &mut t.folders } else { &mut t.name };
            let e = edit(text).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace);
            let r = ui.add(if folder { e.hint_text("No folders") } else { e });
            named(&r, label);
            if r.has_focus() {
                t.last = Some((folder, r.id));
            }
            hit |= r.changed();
        });
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        ui.label(RichText::new("Add").color(k.dim));
        let last = t.last;
        let mut add = |ui: &mut Ui, what: &str| {
            let (folder, id) = last.map_or((false, None), |(f, i)| (f, Some(i)));
            insert(ui, if folder { &mut t.folders } else { &mut t.name }, id, what);
            hit = true;
        };
        for (what, label) in parts(kind) {
            if ui.button(*label).on_hover_text(*what).clicked() {
                add(ui, what);
            }
        }
        let r = egui::containers::menu::MenuButton::new("More…").ui(ui, |ui| {
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for (f, about) in FIELDS {
                    let f = format!("{{{f}}}");
                    if ui.button(*about).on_hover_text(&f).clicked() {
                        add(ui, &f);
                    }
                }
            });
        });
        r.0.on_hover_text("Everything a name can hold");
    });
    let join = if t.folders.is_empty() || t.folders.ends_with('/') || t.folders.ends_with("/>") { "" } else { "/" };
    let new = format!("{}{join}{}", t.folders, t.name);
    let wrong = if t.name.trim().is_empty() {
        Some("The file name is empty".to_owned())
    } else {
        render(&new, full, "a").err()
    };
    let mut changed = false;
    if hit && wrong.is_none() && new != now {
        st.set_pattern(kind, &new);
        t.of = Some((st.naming().to_owned(), kind, st.pattern(kind)));
        changed = true;
    }
    ui.add_space(4.0);
    let result = match (wrong, like(st, &new)) {
        (Some(e), _) => RichText::new(format!("Not used: {e}")).color(k.bad),
        (None, Ok(n)) => RichText::new(n).color(k.accent_text),
        (None, Err(e)) => RichText::new(format!("{e} for “{old}”")).color(k.warn),
    };
    ui.horizontal_top(|ui| {
        cell(ui, 64.0, |ui| ui.label(RichText::new("Result").color(k.dim)));
        ui.add(egui::Label::new(result).wrap());
    });
    let base = st.base_style();
    if st.pattern(kind) != base.pattern(kind) && ui.button(format!("Back to how {} names it", base.label())).clicked() {
        st.set_pattern(kind, base.pattern(kind));
        changed = true;
    }
    note(ui, "A part between < and > is left out when the file has nothing for it. / starts a folder.");
    changed
}

/// One line for what is in use, for places with little room.
pub fn in_use(ui: &mut Ui, st: &Settings) {
    let own = st.preset().is_some();
    let t = if own {
        format!("Changes are saved in “{}”.", st.naming())
    } else {
        format!("{} stays as it is: a change makes “{} - Custom”.", st.naming(), st.naming())
    };
    cut(ui, RichText::new(t).size(12.0).color(colors(ui).dim));
}
