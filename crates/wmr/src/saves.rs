//! The Convert page: how much smaller files get, and what becomes of new files that look wrong.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Align, Color32, Layout, Margin, RichText, Ui, vec2};
use wmr_core::convert::{Engine, Made, Preset};
use wmr_core::estimate::{self, Measured, Sizes};
use wmr_core::text::size;
use wmr_ui::theme::{Colors, Icon, bold, colors, font, icon};
use wmr_ui::widgets::{callout, cut, named, note, segmented};

use crate::app::{App, Row, Tab};
use crate::bars::files;
use crate::work::{Id, Lane};

/// A new file that waits until a person says what becomes of it.
#[derive(Debug, Clone)]
pub struct Held {
    pub made: Made,
    /// The name it gets when it is kept.
    pub out: PathBuf,
    pub preset: Preset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fate {
    Keep,
    Again,
    Discard,
}

/// What is measured, and for which preset it was reckoned.
#[derive(Default)]
pub struct Measuring {
    pub open: usize,
    /// Nothing is left to ask for until the list changes.
    pub over: bool,
    pub preset: Option<usize>,
}

/// So many at once: a list can be long, and what is in sight comes first.
const BATCH: usize = 16;

fn reckon(r: &mut Row, p: Option<&Preset>) {
    r.est = r.meas.as_ref().zip(p).map(|((_, m), p)| m.clone().and_then(|m| estimate::of(&m, p)));
}

/// The worst comes first: what is missing before what is only odd.
fn graver(d: &str) -> usize {
    ["can't be read back", "no picture", "no sound", "missing", " long, and"].iter().position(|w| d.contains(w) && !d.contains("much too small")).unwrap_or(9)
}

fn worst_first(all: &[String]) -> Vec<&String> {
    let mut v: Vec<&String> = all.iter().collect();
    v.sort_by_key(|d| graver(d));
    v
}

fn copies(p: Option<&Preset>) -> bool {
    p.is_some_and(|p| p.args.windows(2).any(|w| w[0] == "-c" && w[1] == "copy"))
}

/// The three that nearly everyone wants, by the name of their preset.
const WANTS: [(&str, &str, &str); 3] = [
    ("HEVC, balanced", "Make smaller", "About half the size, and it looks the same. Takes a while"),
    ("H.264, 1080p", "Plays everywhere", "For any TV, phone or browser"),
    ("To MKV, nothing re-encoded", "Only change the file type", "To MKV. Takes a few seconds, looks and sounds the same"),
];

/// What the page begins with: smaller files, as it says.
pub fn first() -> usize {
    wmr_core::convert::presets().iter().position(|p| p.name == WANTS[0].0).unwrap_or(0)
}

impl App {
    /// The foot of a page: what to choose at the left, and the one button at the right. Gives whether it was pressed.
    pub fn act_bar(&mut self, ui: &mut Ui, text: &str, on: bool, why: &str, left: impl FnOnce(&mut App, &mut Ui)) -> bool {
        let go = std::mem::take(&mut self.go_now);
        let k = colors(ui);
        let mut hit = false;
        ui.horizontal(|ui| {
            ui.set_min_height(58.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let g = RichText::new(text).font(bold(16.0)).color(if on { Color32::WHITE } else { k.dim });
                let b = egui::Button::new(g).fill(if on { k.accent } else { k.line }).stroke(egui::Stroke::NONE).corner_radius(8).min_size(vec2(180.0, 48.0));
                let r = ui.add_enabled(on, b).on_disabled_hover_text(why).on_hover_text(crate::keys::written(ui.ctx(), egui::Modifiers::COMMAND, egui::Key::Enter));
                hit = r.clicked() || (go && on);
                ui.add_space(6.0);
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    left(self, ui);
                });
            });
        });
        hit
    }

    /// How many of the files a conversion takes haven't told yet how small they get.
    fn unmeasured(&self) -> usize {
        if self.saving.over { 0 } else { self.rows.iter().filter(|r| self.takes(r) && r.est.is_none() && r.conv.is_none()).count() }
    }

    /// The chosen files that this page can do something with: a song has no chapters, and a game isn't converted.
    pub fn works(&self) -> Vec<(Id, Arc<wmr_core::job::Item>)> {
        // A disc can't be measured, but HandBrake may read it. One of a game isn't converted.
        let disc = |r: &Row| r.item.info.kind != wmr_core::model::Kind::Game && wmr_core::detect::DISC.contains(&wmr_core::text::ext_of(&r.item.path.to_string_lossy()).as_str());
        let fits = |r: &&Row| match self.tab {
            Tab::Convert => crate::subs_page::is_video(r) || disc(r) || !matches!(r.est, Some(Err(_))),
            Tab::Chapters => crate::subs_page::has_chapters(r),
            _ => crate::subs_page::is_video(r),
        };
        self.rows.iter().filter(|r| self.takes(r)).filter(fits).map(|r| (r.id, r.item.clone())).collect()
    }

    pub fn convert_bar(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let (n, free) = (self.works().len(), !self.held_up());
        // One that waits has to be settled first, or its file would be forgotten.
        let waits = self.counts.held > 0 && self.rows.iter().any(|r| r.held.is_some() && self.takes(r));
        let can = free && n > 0 && self.preset < self.presets.len() && !waits;
        let open = if can { self.unmeasured() } else { 0 };
        let text = if open > 0 { format!("Measuring {}…", files(open)) } else if n == 0 { "Convert files".into() } else { format!("Convert {}", files(n)) };
        let why = if waits { "First say what becomes of the files that are held back" } else if open > 0 { "How small they get is known in a moment" } else { "Nothing to convert, or something else is running" };
        self.saved_words(ui);
        ui.add_space(4.0);
        let mut anyway = false;
        let hit = self.act_bar(ui, &text, can && open == 0, why, |a, ui| {
            ui.horizontal(|ui| {
                let of: Vec<(usize, &str, &str)> = WANTS.iter().filter_map(|w| Some((a.presets.iter().position(|p| p.name == w.0)?, w.1, w.2))).collect();
                segmented(ui, &mut a.preset, &of);
                if let Some(p) = a.presets.get(a.preset).filter(|_| of.iter().all(|w| w.0 != a.preset)) {
                    cut(ui, RichText::new(&p.name).font(bold(13.0)).color(k.accent_text)).on_hover_text(&p.about);
                }
            });
            ui.horizontal(|ui| {
                a.folder(ui, true);
                a.reach(ui);
                if ui.add_enabled(free && n > 0, egui::Button::new("Copy parts out…")).on_hover_text("Subtitles, chapters, covers, fonts, sound tracks and tags, saved as files. Nothing is converted").clicked() {
                    a.look_inside(false);
                }
                let m = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                egui::containers::menu::MenuButton::new("More…").config(m).ui(ui, |ui| {
                    ui.set_width(330.0);
                    a.preset_pick(ui);
                    ui.separator();
                    a.details(ui);
                });
                if open > 0 {
                    anyway = ui.button("Convert without waiting").clicked();
                }
            });
        });
        if hit || anyway {
            self.look_inside(true);
        }
    }

    /// Every preset, and those of a file.
    fn preset_pick(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let engine = |e| if e == Engine::FFmpeg { "FFmpeg" } else { "HandBrake" };
        let now = self.presets.get(self.preset).map_or(String::new(), |p| format!("{}: {}", engine(p.engine), p.name));
        ui.label("Another preset");
        let r = egui::ComboBox::from_id_salt("preset").width(310.0).height(420.0).selected_text(now).show_ui(ui, |ui| {
            let mut last = String::new();
            for (i, p) in self.presets.iter().enumerate() {
                let g = format!("{} · {}", engine(p.engine), p.group);
                if g != last {
                    ui.label(RichText::new(&g).font(bold(12.0)).color(k.accent_text));
                    last = g;
                }
                ui.selectable_value(&mut self.preset, i, &p.name).on_hover_text(&p.about);
            }
        });
        named(&r.response, "Preset");
        if let Some(p) = self.presets.get(self.preset) {
            note(ui, &p.about);
        }
        if ui.button("Add a HandBrake preset…").on_hover_text("A preset file saved in HandBrake").clicked()
            && let Some(f) = rfd::FileDialog::new().add_filter("HandBrake presets", &["json"]).pick_file()
        {
            let more = wmr_core::convert::read_handbrake(&f);
            if more.is_empty() {
                self.toast("There is no HandBrake preset in that file", false);
            } else {
                self.preset = self.presets.len();
                self.presets.extend(more);
            }
        }
    }

    /// Asks for the measures that are missing. Called before each picture.
    pub fn measure(&mut self) {
        if self.tab != Tab::Convert {
            return;
        }
        if self.saving.preset != Some(self.preset) {
            self.saving.preset = Some(self.preset);
            let p = self.presets.get(self.preset).cloned();
            self.rows.iter_mut().for_each(|r| reckon(r, p.as_ref()));
        }
        if self.saving.open > 0 || self.saving.over || self.held_up() {
            return;
        }
        let first = if self.laid == wmr_core::settings::Layout::Covers { self.groups.first } else { (self.scrolled / crate::table::H) as usize }.min(self.view.len());
        let seen = first..first + 40;
        let next: Vec<(Id, PathBuf, u64)> = (first..self.view.len())
            .chain(0..first)
            .filter_map(|n| Some((n, self.rows.get(*self.view.get(n)?)?)))
            .filter(|(n, r)| (r.item.picked || self.sel.contains(&r.id) || seen.contains(n)) && r.meas.as_ref().is_none_or(|m| m.0 != r.item.size))
            .take(BATCH)
            .map(|(_, r)| (r.id, r.item.path.clone(), r.item.size))
            .collect();
        self.saving.over = next.is_empty();
        self.saving.open = next.len();
        if !next.is_empty() {
            self.work.measure(next);
        }
    }

    pub fn measured(&mut self, id: Id, of: u64, m: Result<Measured, String>) {
        self.saving.open = self.saving.open.saturating_sub(1);
        if let Some(i) = self.at(id) {
            self.rows[i].meas = Some((of, m));
            reckon(&mut self.rows[i], self.presets.get(self.preset));
        }
    }

    pub fn was_made(&mut self, id: Id, h: Held) {
        let Some(i) = self.at(id) else { return };
        let r = &mut self.rows[i];
        if h.made.doubts.is_empty() {
            (r.conv, r.real) = (Some(Ok(1.0)), Some(h.made.sizes));
        } else {
            (r.conv, r.real) = (None, None);
            let mut h = h;
            h.made.doubts.sort_by_key(|d| graver(d));
            r.held = Some(Box::new(h));
        }
        self.dirty = true;
    }

    pub fn was_settled(&mut self, id: Id, kept: bool, r: Result<(), String>) {
        let Some(i) = self.at(id) else { return };
        match r {
            Ok(()) => {
                let h = self.rows[i].held.take();
                if kept {
                    (self.rows[i].conv, self.rows[i].real) = (Some(Ok(1.0)), h.map(|h| h.made.sizes));
                }
            }
            Err(e) => self.toast(e, false),
        }
        self.see_new = None;
        self.dirty = true;
    }

    /// What becomes of new files that were held back.
    pub fn settle_held(&mut self, ids: &[Id], fate: Fate) {
        if self.held_up() {
            return;
        }
        // The player may have one of them open.
        self.preview.stop();
        let list: Vec<_> = self.rows.iter().filter(|r| ids.contains(&r.id)).filter_map(|r| Some((r.id, r.item.clone(), r.held.as_deref()?.clone()))).collect();
        let list: Vec<_> = if fate == Fate::Again { list.into_iter().filter(|(_, _, h)| estimate::gentler(&h.preset).is_some()).collect() } else { list };
        if !list.is_empty() {
            self.start(Lane::Convert);
            self.work.settle(list, fate, self.st.clone(), self.st.metadata);
        }
    }

    pub fn held_ids(&self) -> Vec<Id> {
        self.rows.iter().filter(|r| r.held.is_some()).map(|r| r.id).collect()
    }

    /// A row's place on the pages that aren't about names: words, their color, and fainter words after them.
    pub fn tells(&self, r: &Row, k: &Colors, faint: Color32) -> (String, Color32, String) {
        let job = |n: &Option<Result<String, String>>| match n {
            Some(Ok(s)) => (s.clone(), k.good, String::new()),
            Some(Err(e)) => (e.clone(), k.warn, String::new()),
            None => ("Not searched yet".into(), faint, String::new()),
        };
        match self.tab {
            Tab::Subtitles if !crate::subs_page::is_video(r) => return ("Not a video".into(), faint, String::new()),
            Tab::Subtitles if !r.slots.is_empty() => {
                let (s, good) = crate::subs_page::sums(&r.slots);
                return (s, if good { k.good } else { k.warn }, String::new());
            }
            Tab::Subtitles => return job(&r.sub_note),
            Tab::Chapters if !crate::subs_page::has_chapters(r) => return ("Holds no chapters".into(), faint, String::new()),
            Tab::Chapters => return job(&r.set_note),
            _ => {}
        }
        if let Some(h) = &r.held {
            return (format!("Needs your look: {}", worst_first(&h.made.doubts)[0]), k.warn, String::new());
        }
        let larger = |s: Sizes, c: Color32| if s.saves() < 0.0 { k.warn } else { c };
        match (&r.conv, &r.real, &r.est) {
            (Some(Err(e)), ..) => (e.clone(), k.bad, String::new()),
            (Some(Ok(f)), ..) if *f < 1.0 => (format!("{:.0}%", f * 100.0), k.dim, String::new()),
            (Some(Ok(_)), Some(s), _) if s.before > 0 => (done_words(*s), k.good, format!("{} to {}", size(s.before), size(s.after))),
            (Some(Ok(_)), ..) => ("Done".into(), k.good, String::new()),
            (None, _, Some(Ok(_))) if copies(self.presets.get(self.preset)) => ("Same size, another file type".into(), if r.item.picked { k.text } else { k.dim }, String::new()),
            (None, _, Some(Ok(s))) => (s.said(false), larger(*s, if r.item.picked { k.text } else { k.dim }), format!("{}, {} to {}", worst(*s), size(s.before), size(s.after))),
            (None, _, Some(Err(_))) => ("–".into(), faint, String::new()),
            (None, _, None) => (if self.saving.over { "–" } else { "Measuring" }.into(), faint, String::new()),
        }
    }

    /// In full, for the tooltip.
    pub fn tells_all(&self, r: &Row) -> String {
        if self.tab != Tab::Convert {
            return r.says();
        }
        match (&r.held, &r.conv, &r.est) {
            (Some(h), ..) => format!("{}. Your original is safe", worst_first(&h.made.doubts).into_iter().cloned().collect::<Vec<_>>().join(". ")),
            (_, Some(Err(e)), _) => e.clone(),
            (_, None, Some(Ok(s))) => format!("An estimate: {}, {}", s.said(false), s.said_worst()),
            (_, None, Some(Err(e))) => format!("How much it saves isn't known: {e}"),
            (_, None, None) => "Not measured yet".into(),
            _ => "The new file was made. The old one is still there".into(),
        }
    }

    /// Of these rows together: before and after, how many are known, how many there are, and whether all are done.
    pub fn saved<'a>(rows: impl Iterator<Item = &'a Row>) -> (Sizes, usize, usize, bool) {
        let (mut sum, mut known, mut all, mut real) = (Vec::new(), 0, 0, true);
        for r in rows {
            all += 1;
            let s = r.real.filter(|_| r.conv == Some(Ok(1.0)));
            real &= s.is_some();
            if let Some(s) = s.or_else(|| r.est.as_ref()?.as_ref().ok().copied()) {
                known += 1;
                sum.push(s);
            }
        }
        (sum.into_iter().sum(), known, all, real)
    }

    /// Above the button: what all of it comes to.
    pub fn saved_words(&self, ui: &mut Ui) {
        let k = colors(ui);
        let (s, known, all, real) = App::saved(self.rows.iter().filter(|r| self.takes(r)));
        let p = self.presets.get(self.preset);
        let left = all - known;
        let unknown = if left == 0 || self.unmeasured() > 0 { String::new() } else { format!(" {} couldn't be measured.", files(left)) };
        let sizes = format!("{} becomes about {}, {}.", size(s.before), size(s.after), worst(s));
        let by = size(s.before.abs_diff(s.after));
        let (a, c, b) = match (known, real) {
            _ if all == 0 => ("Tick the files to convert".into(), k.dim, String::new()),
            (0, _) => ("A new video is made for each file".into(), k.text, format!("Your originals stay.{unknown}")),
            (_, true) => (done_words(s), k.good, format!("{} became {}. Your originals are still there.", size(s.before), size(s.after))),
            _ if copies(p) => ("Same size, only another file type".into(), k.text, format!("Takes a few seconds. Looks and sounds the same. Your originals stay.{unknown}")),
            _ if s.saves() < 2.5 => (if s.saves() < -2.5 { format!("The new files would be about {by} larger") } else { "The new files wouldn't be smaller".into() }, k.warn, format!("{sizes} Your originals stay.{unknown}")),
            _ => (format!("You gain about {by} once the originals are deleted"), k.text, format!("{sizes} Until then the copies take room too. Nothing is deleted for you.{unknown}")),
        };
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(RichText::new(a).font(bold(15.0)).color(c)).on_hover_text("Before a conversion this is an estimate. Presets that aim at a quality can't be told exactly");
        cut(ui, RichText::new(b).font(font(13.0)).color(k.dim));
    }

    /// Above the list while new files wait.
    pub fn held_strip(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let n = self.counts.held;
        egui::Frame::new().fill(k.warn.gamma_multiply(0.10)).inner_margin(Margin::symmetric(8, 3)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.set_min_size(vec2(ui.available_width(), 30.0));
                let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), egui::Sense::hover());
                icon(ui.painter(), r, Icon::Warn, k.warn);
                let short = format!("{n} need{} your look", if n == 1 { "s" } else { "" });
                let long = format!("{n} new video{} your look. Your originals are safe.", if n == 1 { " needs" } else { "s need" });
                ui.label(if ui.available_width() < 760.0 { &short } else { &long }).on_hover_text(&long);
                let ids = self.held_ids();
                self.fates(ui, &ids, " all");
            });
        });
    }

    fn fates(&mut self, ui: &mut Ui, ids: &[Id], all: &str) {
        let free = !self.held_up();
        let gentler = self.rows.iter().filter(|r| ids.contains(&r.id)).any(|r| r.held.as_ref().is_some_and(|h| estimate::gentler(&h.preset).is_some()));
        // Where something is missing, keeping it isn't what is offered first.
        let bad = self.rows.iter().filter(|r| ids.contains(&r.id)).any(|r| r.held.as_ref().is_some_and(|h| h.made.doubts.iter().any(|d| graver(d) < 9)));
        let mut all = [
            (Fate::Keep, format!("Keep{all}"), "It is right as it is", true),
            (Fate::Again, "Try again, better quality".into(), if gentler { "The new file is deleted, and a better one is made" } else { "This preset has no quality to raise" }, gentler),
        ];
        if bad {
            all.reverse();
        }
        for (fate, name, tip, on) in all {
            if ui.add_enabled(free && on, egui::Button::new(name)).on_hover_text(tip).on_disabled_hover_text(tip).clicked() {
                self.settle_held(ids, fate);
            }
        }
        let n = ids.len();
        let name = if n == 1 { "Delete the new file…".to_owned() } else { format!("Delete {n} new files…") };
        // A menu's button doesn't go to the next line by itself.
        if ui.layout().main_wrap() && ui.painter().layout_no_wrap(name.clone(), font(13.0), egui::Color32::WHITE).size().x + 24.0 > ui.available_size_before_wrap().x {
            ui.end_row();
        }
        ui.add_enabled_ui(free, |ui| {
            let k = colors(ui);
            ui.menu_button(RichText::new(name).color(k.bad), |ui| {
                ui.set_max_width(260.0);
                note(ui, "Deleted for good. Your originals stay.");
                if ui.button(if n == 1 { "Delete it".to_owned() } else { format!("Delete {n} files") }).clicked() {
                    self.settle_held(ids, Fate::Discard);
                    ui.close();
                }
            });
        });
    }

    /// In the details: why, a look at both files, and what to do.
    pub fn side_held(&mut self, ui: &mut Ui, i: usize, k: &Colors) {
        let Some(h) = self.rows[i].held.clone() else { return self.side_facts(ui, i, k) };
        let id = self.rows[i].id;
        callout(ui, k.warn, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Look at this one").font(bold(14.0)));
                let s = h.made.sizes;
                if s.before > 0 {
                    note(ui, &format!("{} to {}, {}", size(s.before), size(s.after), s.said(true)));
                }
            });
            for d in worst_first(&h.made.doubts) {
                ui.add(egui::Label::new(d).wrap());
            }
            let ids: Vec<Id> = if self.sel.len() > 1 { self.held_ids().into_iter().filter(|x| self.sel.contains(x)).collect() } else { vec![id] };
            let all = if ids.len() > 1 { format!(" {}", files(ids.len())) } else { String::new() };
            // In one line where there is room for it, so that nothing has to be scrolled to.
            let wide = ui.available_width() > 560.0;
            let look = |a: &mut App, ui: &mut Ui| {
                let mut new = a.see_new == Some(id);
                if segmented(ui, &mut new, &[(false, "Original", "Look at the old file"), (true, "New file", "Look at the one that was made")]) {
                    a.preview.stop();
                    a.see_new = new.then_some(id);
                }
            };
            if !wide {
                look(self, ui);
            }
            ui.horizontal_wrapped(|ui| {
                if wide {
                    look(self, ui);
                }
                self.fates(ui, &ids, &all);
            });
        });
        ui.add_space(4.0);
    }

    /// What a conversion makes of this file.
    fn side_facts(&mut self, ui: &mut Ui, i: usize, k: &Colors) {
        let r = &self.rows[i];
        let real = r.real.filter(|_| r.conv == Some(Ok(1.0)));
        let est = r.est.as_ref().and_then(|e| e.as_ref().ok()).copied();
        let copy = copies(self.presets.get(self.preset));
        let (head, c) = match (real, est, &r.est) {
            (Some(s), ..) => (done_words(s), k.good),
            (_, Some(_), _) if copy => ("Same size, another file type".into(), k.text),
            (_, Some(s), _) if s.saves() < 2.5 => ("This one wouldn't get smaller".into(), k.warn),
            (_, Some(s), _) => { let mut t = s.said(false); t[..1].make_ascii_uppercase(); (t, k.text) }
            (.., Some(Err(_))) => ("Its new size can't be told".into(), k.dim),
            _ if self.saving.over => return,
            _ => ("Measuring…".into(), k.dim),
        };
        ui.add_space(4.0);
        ui.label(RichText::new(head).font(bold(17.0)).color(c));
        egui::Grid::new("facts").num_columns(2).spacing(vec2(14.0, 4.0)).show(ui, |ui| {
            let mut row = |a: &str, b: String| {
                ui.label(RichText::new(a).color(k.dim));
                ui.label(b);
                ui.end_row();
            };
            row("Now", size(r.item.size));
            if let Some(s) = real.or(est) {
                row("New", if real.is_some() { size(s.after) } else { format!("about {}", size(s.after)) });
            }
            if let Some((_, Ok(m))) = &r.meas {
                let codec = if m.codec.is_empty() { String::new() } else { format!("{}, {:.0} x {:.0}", m.codec.to_uppercase(), m.width, m.height) };
                if !codec.is_empty() {
                    row("Picture", codec);
                }
                row("Sound", match m.sounds.len() { 0 => "None".into(), 1 => "1 track".into(), n => format!("{n} tracks") });
            }
            if let Some(p) = self.presets.get(self.preset) {
                row("With", p.name.clone());
            }
        });
        if let Some(Err(e)) = &r.est {
            note(ui, e);
        }
        ui.add_space(8.0);
    }

    /// The file that is looked at: the new one when that was asked for.
    pub fn film_path(&self, i: usize) -> PathBuf {
        let r = &self.rows[i];
        match &r.held {
            Some(h) if self.see_new == Some(r.id) => h.made.path.clone(),
            _ => r.item.path.clone(),
        }
    }
}

fn done_words(s: Sizes) -> String {
    if s.saves().abs() < 0.5 { "Done. Same size, as expected".into() } else { format!("Done, {}", s.said(true)) }
}

/// "at least 25%": what it is of was said before.
fn worst(s: Sizes) -> String {
    let w = s.said_worst();
    if s.saves() > 0.0 { w.trim_end_matches(" smaller").to_owned() } else { w }
}

pub type Settling = Vec<(Id, Arc<wmr_core::job::Item>, Held)>;
