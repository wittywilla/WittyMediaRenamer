//! Subtitles as a newcomer needs them: what each video has, what was found for it, a look at the text and its times,
//! and only then saving.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Align, CollapsingHeader, Color32, DragValue, Frame, Layout, Margin, RichText, ScrollArea, Sense, Ui, vec2};
use wmr_core::submatch::{FONTS, Line, Look, Pick, Place, Saved, Timing, Type, Want};
use wmr_core::subs::{Kept, Sub};
use wmr_ui::theme::{Colors, bold, colors};
use wmr_ui::widgets::{badge, cut, named, note};

use crate::app::{App, Row};
use crate::bars::files;
use crate::work::{Id, Lane};

/// One subtitle that was fetched and waits for a yes. Nothing of it is on the disk.
#[derive(Clone, Debug)]
pub struct Got {
    pub pick: Pick,
    pub data: Arc<Vec<u8>>,
    pub lines: Arc<Vec<Line>>,
    /// What looks wrong about it.
    pub doubts: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum State {
    Has(Place),
    Missing(String),
    Got(Got),
    Saved(Kept),
}

/// A place for one language and type of one video.
#[derive(Clone, Debug)]
pub struct Slot {
    pub want: Want,
    pub state: State,
    /// To be saved.
    pub take: bool,
    pub timing: Timing,
    /// Turned down.
    pub not: Vec<String>,
    /// Asked for by hand, beside what is there.
    pub another: bool,
}

impl Slot {
    pub fn new(want: Want, state: State) -> Slot {
        // Only what surely fits is ticked before anyone looked at it.
        let take = matches!(&state, State::Got(g) if g.pick.sure && g.doubts.is_empty());
        Slot { want, state, take, timing: Timing::default(), not: Vec::new(), another: false }
    }
    pub fn waits(&self) -> bool {
        matches!(self.state, State::Got(_)) && !self.take
    }
}

/// What the subtitles of a file come to, in a few words, and whether that is good.
pub fn sums(slots: &[Slot]) -> (String, bool) {
    let mut good = true;
    let all: Vec<String> = slots
        .iter()
        .map(|s| {
            let l = s.want.label();
            match &s.state {
                State::Has(_) => format!("{l}: there already"),
                State::Saved(_) => format!("{l}: saved"),
                State::Got(_) if s.take => format!("{l}: ready to save"),
                State::Got(_) => {
                    good = false;
                    format!("{l}: check it")
                }
                State::Missing(_) => {
                    good = false;
                    format!("{l}: not found")
                }
            }
        })
        .collect();
    (all.join("   "), good)
}

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Tally {
    pub ready: usize,
    pub check: usize,
    pub missing: usize,
    pub there: usize,
    pub saved: usize,
}

pub fn tally<'a>(rows: impl Iterator<Item = &'a Row>) -> Tally {
    let mut t = Tally::default();
    for s in rows.flat_map(|r| &r.slots) {
        match &s.state {
            State::Has(_) => t.there += 1,
            State::Saved(_) => t.saved += 1,
            State::Missing(_) => t.missing += 1,
            State::Got(_) if s.take => t.ready += 1,
            State::Got(_) => t.check += 1,
        }
    }
    t
}

/// Each language of a file with its own state and colour.
pub fn parts(slots: &[Slot], k: &Colors) -> Vec<(String, Color32)> {
    let of = |s: &Slot| match &s.state {
        State::Has(_) => k.dim,
        State::Saved(_) => k.good,
        State::Got(_) if s.take => k.good,
        State::Got(_) => k.warn,
        State::Missing(_) => k.faint,
    };
    slots.iter().map(|s| (sums(std::slice::from_ref(s)).0, of(s))).collect()
}

/// Where the first words are spoken: names of groups, noises and music come before them.
fn first_said(lines: &[Line]) -> f64 {
    let said = |l: &&Line| {
        let t = l.text.trim_start_matches(['-', ' ', '"']).to_lowercase();
        !t.starts_with(['[', '(', '♪', '#', '<']) && !["www", "http", "subtitle", "sync", ".com", ".org"].iter().any(|w| t.contains(w))
    };
    lines.iter().find(said).or(lines.first()).map_or(0.0, |l| l.at)
}

/// A time as a person reads it.
fn clock(t: f64) -> String {
    let s = t.max(0.0) as u64;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

pub fn subtitles(n: usize) -> String {
    format!("{n} subtitle{}", if n == 1 { "" } else { "s" })
}

/// Later or earlier, in words that need no plus or minus.
fn timing(ui: &mut Ui, t: &mut Timing) -> bool {
    let was = *t;
    ui.horizontal(|ui| {
        ui.label("Show the words");
        let r = ui.add(DragValue::new(&mut t.offset).speed(0.05).range(-600.0..=600.0).max_decimals(2).min_decimals(1).suffix(" s"));
        named(&r, "Seconds later");
        ui.label(if t.offset < 0.0 { "(earlier)" } else { "later" });
        for by in [-0.5, 0.5] {
            if ui.small_button(if by < 0.0 { "− ½ s" } else { "+ ½ s" }).clicked() {
                t.offset = (t.offset + by).clamp(-600.0, 600.0);
            }
        }
        if *t != Timing::default() && ui.small_button("Reset").clicked() {
            *t = Timing::default();
        }
    });
    ui.horizontal(|ui| {
        let all = [(1.0, "Right speed"), (25.0 / 23.976, "Made for 25 pictures a second, the video has 24"), (23.976 / 25.0, "Made for 24 pictures a second, the video has 25")];
        let now = all.iter().find(|a| (a.0 - t.rate).abs() < 1e-5).map_or("Its own speed", |a| a.1);
        ui.label("Speed").on_hover_text("When it fits at the start and drifts away later on");
        // The words are about what is wrong: the times are then stretched the other way.
        let r = egui::ComboBox::from_id_salt("rate").width(170.0).selected_text(now).show_ui(ui, |ui| {
            for (v, name) in all {
                ui.selectable_value(&mut t.rate, v, name);
            }
        });
        named(&r.response, "Speed");
    });
    *t != was
}

/// A line of text on a dark picture, as it will look.
fn sample(ui: &mut Ui, l: &Look, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::hover());
    let p = ui.painter().with_clip_rect(r);
    p.rect_filled(r, 4.0, Color32::from_rgb(46, 58, 74));
    p.rect_filled(egui::Rect::from_min_max(r.min + vec2(0.0, 48.0), r.max), 4.0, Color32::from_rgb(30, 38, 46));
    wmr_panes::preview::written(&p, r, l, text, 15.0);
}

/// The look, with a sample. Gives whether it changed.
fn look_pick(ui: &mut Ui, look: &mut Option<Look>, text: &str) -> bool {
    let was = look.clone();
    let mut own = look.is_some();
    wmr_ui::widgets::check(ui, &mut own, "Save my own look with the subtitles");
    note(ui, "Kept inside the .wittyinfo file, for WittyMediaServer. Other players use their own settings.");
    if own != look.is_some() {
        *look = own.then(Look::default);
    }
    if let Some(l) = look {
        sample(ui, l, text);
        egui::Grid::new("look").num_columns(2).spacing(vec2(10.0, 5.0)).show(ui, |ui| {
            let slide = |ui: &mut Ui, name: &str, v: &mut f32, lo: f32, hi: f32| {
                ui.label(name);
                let r = ui.add(egui::Slider::new(v, lo..=hi).show_value(false));
                named(&r, name);
                ui.end_row();
            };
            slide(ui, "Size", &mut l.size, 0.5, 3.0);
            ui.label("Letters");
            ui.horizontal(|ui| {
                let now = FONTS.iter().find(|f| f.0 == l.font).map_or("Plain", |f| f.1);
                let r = egui::ComboBox::from_id_salt("font").width(96.0).selected_text(now).show_ui(ui, |ui| {
                    for (id, name) in FONTS {
                        ui.selectable_value(&mut l.font, id.to_owned(), name);
                    }
                });
                named(&r.response, "Letters");
                wmr_ui::widgets::check(ui, &mut l.bold, "Bold");
                wmr_ui::widgets::check(ui, &mut l.italic, "Italic");
            });
            ui.end_row();
            ui.label("Colors");
            ui.horizontal(|ui| {
                for (name, c) in [("Text", &mut l.colour), ("Outline", &mut l.outline_colour), ("Box", &mut l.background)] {
                    named(&ui.color_edit_button_srgb(c), name);
                    ui.label(name);
                }
            });
            ui.end_row();
            slide(ui, "Outline", &mut l.outline, 0.0, 0.3);
            slide(ui, "Box behind", &mut l.background_opacity, 0.0, 1.0);
            slide(ui, "How high up", &mut l.height, 0.0, 1.0);
            ui.label("");
            wmr_ui::widgets::check(ui, &mut l.shadow, "Shadow");
            ui.end_row();
        });
    }
    *look != was
}

/// Songs, games and books have no subtitles.
pub fn is_video(r: &Row) -> bool {
    wmr_core::detect::VIDEO.contains(&wmr_core::text::ext_of(&r.item.path.to_string_lossy()).as_str())
}

/// Films, and audiobooks and sound in a file that can hold chapters.
pub fn has_chapters(r: &Row) -> bool {
    is_video(r) || matches!(wmr_core::text::ext_of(&r.item.path.to_string_lossy()).as_str(), "m4b" | "mka")
}

/// What a card's buttons ask for.
enum Asked {
    Another(usize),
    Remove(usize),
    Get(Sub),
    Adjust(String, Timing, bool),
    /// Play the video with this subtitle, from a moment on.
    Watch(String, Option<Arc<Vec<Line>>>, f64),
    Unwatch,
    /// These times for the same language of every selected file.
    ForAll(Want, Timing),
}

/// The subtitle that shows over the video in the preview.
pub struct Watch {
    pub id: Id,
    /// The found subtitle's id, or the file inside the `.wittyinfo`.
    pub key: String,
    /// None while they are being read.
    pub lines: Option<Arc<Vec<Line>>>,
}

/// The button that plays the video with a subtitle.
fn watch_button(ui: &mut Ui, on: bool, can: bool) -> bool {
    let text = if on { "Stop showing it" } else { "Play from the first words" };
    ui.add_enabled(can, egui::Button::new(RichText::new(text).font(bold(13.0))).min_size(vec2(0.0, 32.0)))
        .on_hover_text("Plays the video in the preview with this subtitle over it. Nothing is saved")
        .on_disabled_hover_text("VLC wasn't found. Preferences, under Tools, says how to add it")
        .clicked()
}

impl App {
    /// The files this page works on.
    fn sub_rows(&self) -> Vec<usize> {
        (0..self.rows.len()).filter(|i| is_video(&self.rows[*i]) && self.takes(&self.rows[*i])).collect()
    }

    fn sub_list(&self) -> Vec<(Id, Arc<wmr_core::job::Item>)> {
        self.sub_rows().into_iter().map(|i| (self.rows[i].id, self.rows[i].item.clone())).collect()
    }

    pub fn sub_count(&self) -> usize {
        self.sub_rows().len()
    }

    pub fn sub_tally(&self) -> Tally {
        tally(self.sub_rows().into_iter().map(|i| &self.rows[i]))
    }

    pub fn find_subs(&mut self) {
        let list = self.sub_list();
        if list.is_empty() || self.st.subtitle_languages.is_empty() || self.held_up() {
            return;
        }
        self.report = None;
        self.start(Lane::Subs);
        self.work.find_subs(list, self.st.clone());
    }

    pub fn save_subs(&mut self) {
        let rows = self.sub_rows();
        self.save_subs_of(rows);
    }

    /// False when there was nothing to save.
    pub fn save_subs_of(&mut self, rows: Vec<usize>) -> bool {
        if self.held_up() {
            return false;
        }
        let types = self.st.subtitle_wants();
        let mut jobs = Vec::new();
        for i in rows {
            let r = &self.rows[i];
            for (n, s) in r.slots.iter().enumerate().filter(|(_, s)| s.take) {
                let State::Got(g) = &s.state else { continue };
                let first = types.iter().find(|w| w.language == s.want.language).is_some_and(|w| w.kind == s.want.kind);
                let several = types.iter().filter(|w| w.language == s.want.language).count() > 1;
                let set = wmr_core::subs::Set { timing: s.timing, default: first && several, look: self.st.subtitle_look.clone(), another: s.another };
                jobs.push(crate::work::SaveSub { id: r.id, slot: n, item: r.item.clone(), sub: g.pick.sub.clone(), data: g.data.clone(), set });
            }
        }
        if jobs.is_empty() {
            return false;
        }
        self.report = None;
        self.start(Lane::Subs);
        self.work.save_subs(jobs, self.st.clone(), self.st.metadata);
        true
    }

    /// Goes to the next file with a subtitle that waits for a check.
    pub fn next_check(&mut self) {
        let from = self.current().and_then(|c| self.view.iter().position(|i| *i == c)).map_or(0, |n| n + 1);
        let n = self.view.len();
        let next = (0..n).map(|d| (from + d) % n).find(|at| self.rows[self.view[*at]].slots.iter().any(Slot::waits));
        if let Some(at) = next {
            self.pick(at, false, false);
            self.groups.on_title = None;
            self.follow = true;
        }
    }

    pub fn subs_done(&mut self, saved: usize, failed: usize, place: Option<Kept>, folder: Option<PathBuf>) {
        let head = if failed == 0 { format!("{} saved", subtitles(saved)) } else { format!("{} saved, {failed} not", subtitles(saved)) };
        let more = place.map_or_else(|| "The files that didn't work say why.".to_owned(), |p| format!("They are {}. Your videos weren't changed.", p.label()));
        self.report = Some(crate::guide::Report { tab: crate::app::Tab::Subtitles, good: failed == 0, head, more, folder, undo: None });
    }

    pub fn subs_bar(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let (rows, free) = (self.sub_rows(), !self.held_up());
        let t = self.sub_tally();
        let can_find = free && !rows.is_empty() && !self.st.subtitle_languages.is_empty();
        let (text, on) = match (t.ready, rows.len()) {
            (1.., _) => (format!("Save {}", subtitles(t.ready)), free),
            (_, 0) => ("Find subtitles".into(), false),
            (_, n) => (format!("Find subtitles for {}", files(n)), can_find),
        };
        let why = if self.st.subtitle_languages.is_empty() { "Choose languages first" } else { "No video is ticked, or something else is running" };
        self.save_line(ui);
        ui.add_space(6.0);
        let hit = self.act_bar(ui, &text, on, why, |a, ui| {
            ui.horizontal(|ui| {
                ui.colored_label(k.dim, "I want");
                a.wants_pick(ui);
                if t.ready > 0 && ui.add_enabled(can_find, egui::Button::new("Search again")).clicked() {
                    a.find_subs();
                }
                let stay = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                egui::containers::menu::MenuButton::new("More…").config(stay).ui(ui, |ui| {
                    ui.set_width(340.0);
                    ui.label("Info saved as");
                    a.save_for(ui, 320.0);
                    ui.separator();
                    let more = [
                        (false, "Copy subtitles out of the video", "Saves the subtitles inside a video as files beside it. The video isn't changed"),
                        (true, "Match loose subtitle files", "Gives subtitle files that lie in the folder the name of their video, so that players find them"),
                    ];
                    for (pair, name, about) in more {
                        if ui.add_enabled(free && !rows.is_empty(), egui::Button::new(name)).on_hover_text(about).clicked() {
                            let list = a.sub_list();
                            a.start(Lane::Subs);
                            a.work.local_subs(list, a.st.clone(), pair);
                            ui.close();
                        }
                        note(ui, about);
                    }
                    ui.separator();
                    if ui.button("Subtitles for bonus episodes…").clicked() {
                        a.tab = crate::app::Tab::Tools;
                        a.tools.view = crate::tools_page::View::Extras;
                        ui.close();
                    }
                    note(ui, "Library tools finds more for specials and extras");
                });
            });
            ui.horizontal(|ui| a.reach(ui));
        });
        if hit && t.ready > 0 {
            self.save_subs();
        } else if hit {
            self.find_subs();
        }
    }

    /// The languages and types that every video should have.
    pub fn wants_pick(&mut self, ui: &mut Ui) {
        let mut s: Vec<String> = self.st.subtitle_languages.iter().map(|l| wmr_core::lang::name(l)).collect();
        if s.is_empty() {
            s.push("Choose languages".into());
        }
        let types: BTreeSet<Type> = self.st.subtitle_wants().iter().map(|w| w.kind).collect();
        let mut shown = crate::guide::several(&s);
        if types.len() > 1 || !types.contains(&Type::Full) {
            shown = format!("{shown}, {} type{}", types.len().max(1), if types.len() > 1 { "s" } else { "" });
        }
        let stay = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let (r, _) = egui::containers::menu::MenuButton::new(shown).config(stay).ui(ui, |ui| {
            ui.set_width(340.0);
            if wmr_pages::general::subtitle_wants(ui, &mut self.st) {
                self.changed();
            }
        });
        named(&r, "Languages and types");
        r.on_hover_text("Every video gets each of these, matched by itself where that is sure");
    }

    pub fn side_subs(&mut self, ui: &mut Ui, i: usize, k: &Colors) {
        if !is_video(&self.rows[i]) {
            note(ui, "This isn't a video, so it needs no subtitles.");
            return;
        }
        let it = &self.rows[i].item;
        let extra = it.info.season == Some(0) || it.path.parent().and_then(|d| d.file_name()).is_some_and(|d| wmr_core::extras::Sort::of_folder(&d.to_string_lossy()).is_some());
        if extra && self.tab != crate::app::Tab::Tools {
            let dir = it.path.ancestors().skip(1).find(|d| {
                let n = d.file_name().unwrap_or_default().to_string_lossy();
                wmr_core::extras::Sort::of_folder(&n).is_none() && wmr_core::detect::season_of_dir(&n).is_none()
            });
            let dir = dir.map(std::path::Path::to_path_buf);
            let mut go = false;
            wmr_ui::widgets::callout(ui, k.info, |ui| {
                note(ui, "This is a bonus episode. Library tools finds more subtitles for it, because it knows its number.");
                go = ui.button("Open it in Library tools").clicked();
            });
            if go && let Some(d) = dir {
                self.tab = crate::app::Tab::Tools;
                self.tools.view = crate::tools_page::View::Extras;
                self.tools_open(d);
                return;
            }
        }
        let mut asked = None;
        let id = self.rows[i].id;
        if self.rows[i].saved.is_none() && !self.rows[i].saved_asked {
            self.rows[i].saved_asked = true;
            self.start(Lane::Names);
            self.work.saved_subs(id, self.rows[i].item.path.clone());
        }
        let free = !self.held_up();
        if self.rows[i].slots.is_empty() {
            let bad = self.rows[i].sub_note.as_ref().and_then(|n| n.as_ref().err()).cloned();
            note(ui, bad.as_deref().unwrap_or("Not searched yet. What is found is shown here first, so you can read it before it is saved."));
        }
        let watched = self.watch.as_ref().filter(|w| w.id == id).map(|w| w.key.clone());
        let on = Shown { key: watched.as_deref(), can: self.preview.has_player() };
        let text = self.rows[i].slots.iter().find_map(|s| match &s.state {
            State::Got(g) => g.lines.iter().find(|l| l.text.chars().count() < 34).map(|l| l.text.clone()),
            _ => None,
        });
        let many = self.sel.len();
        let all = std::mem::take(&mut self.rows[i].subs);
        for (n, s) in self.rows[i].slots.iter_mut().enumerate() {
            ui.push_id(("slot", n), |ui| {
                if let Some(a) = card(ui, n, s, &all, (free, many), on, k) {
                    asked = Some(a);
                }
            });
        }
        if !all.is_empty() {
            CollapsingHeader::new(format!("All {} found", all.len())).id_salt("all-found").show(ui, |ui| {
                note(ui, "Any of these can be added too, also a second one in the same language.");
                for (n, s) in all.iter().enumerate().take(60) {
                    ui.push_id(n, |ui| {
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.add_enabled(free, egui::Button::new("Look at it")).clicked() {
                                    asked = Some(Asked::Get(s.clone()));
                                }
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    badge(ui, &s.language.to_uppercase(), k.info);
                                    marks(ui, s, k);
                                    cut(ui, RichText::new(&s.release).size(12.0)).on_hover_text(told(s));
                                });
                            });
                        });
                    });
                }
            });
        }
        self.rows[i].subs = all;
        if let Some(saved) = self.rows[i].saved.as_mut().filter(|s| !s.is_empty()) {
            CollapsingHeader::new(format!("Inside the .wittyinfo file: {}", saved.len())).id_salt("saved").default_open(true).show(ui, |ui| {
                for (n, (now, was)) in saved.iter_mut().enumerate() {
                    ui.push_id(("saved", n), |ui| {
                        if let Some(a) = saved_card(ui, now, was, free, on) {
                            asked = Some(a);
                        }
                    });
                }
            });
        }
        CollapsingHeader::new("How the text looks").id_salt("look").show(ui, |ui| {
            if look_pick(ui, &mut self.st.subtitle_look, text.as_deref().unwrap_or("This is how it will look")) {
                self.changed();
            }
        });
        self.words_now(i);
        let Some(a) = asked else { return };
        let it = self.rows[i].item.clone();
        match a {
            Asked::Remove(n) => drop(self.rows[i].slots.remove(n)),
            Asked::Another(n) => {
                let all = self.rows[i].subs.clone();
                let s = &mut self.rows[i].slots[n];
                if let State::Got(g) = &s.state {
                    s.not.push(g.pick.sub.id.clone());
                }
                let s = s.clone();
                self.start(Lane::Subs);
                self.work.another_sub(id, n, it, s, all, self.st.clone());
            }
            Asked::ForAll(want, t) => {
                let mut n = 0;
                for r in self.rows.iter_mut().filter(|r| self.sel.contains(&r.id)) {
                    for s in r.slots.iter_mut().filter(|s| s.want.language == want.language && matches!(s.state, State::Got(_))) {
                        s.timing = t;
                        n += 1;
                    }
                }
                self.toast(format!("{} have this timing now. Nothing is saved yet", subtitles(n)), true);
            }
            Asked::Unwatch => {
                self.watch = None;
                self.preview.show_words(None);
            }
            Asked::Watch(key, lines, at) => {
                if lines.is_none() {
                    self.start(Lane::Names);
                    self.work.saved_lines(id, it.path.clone(), key.clone());
                }
                self.watch = Some(Watch { id, key, lines });
                self.words_now(i);
                self.preview.play_at(at);
            }
            Asked::Get(sub) => {
                self.start(Lane::Subs);
                self.work.get_sub(id, it, sub, self.st.clone());
            }
            Asked::Adjust(file, t, first) => {
                self.start(Lane::Subs);
                self.work.adjust_sub(id, it.path.clone(), file, t, first, self.st.subtitle_look.clone());
            }
        }
    }

    /// Gives the preview the subtitle that is watched, with its times and look as they are set right now.
    fn words_now(&mut self, i: usize) {
        let r = &self.rows[i];
        let words = self.watch.as_ref().filter(|w| w.id == r.id).and_then(|w| {
            let own = || self.st.subtitle_look.clone();
            let found = r.slots.iter().find(|s| matches!(&s.state, State::Got(g) if g.pick.sub.id == w.key)).map(|s| (s.timing, own()));
            let saved = || r.saved.iter().flatten().find(|(s, _)| s.file == w.key).map(|(s, _)| (s.timing, s.look.clone()));
            let (timing, look) = found.or_else(saved)?;
            Some(wmr_panes::preview::Words { lines: w.lines.clone()?, timing, look: look.unwrap_or_default() })
        });
        self.preview.show_words(words);
    }

    pub fn lines_came(&mut self, id: Id, key: &str, lines: Result<Vec<Line>, String>) {
        let Some(w) = self.watch.as_mut().filter(|w| w.id == id && w.key == key) else { return };
        match lines {
            Ok(l) => {
                let at = first_said(&l);
                w.lines = Some(Arc::new(l));
                if let Some(i) = self.at(id) {
                    self.words_now(i);
                    let t = self.rows[i].saved.iter().flatten().find(|(s, _)| s.file == key).map_or_else(Timing::default, |s| s.0.timing);
                    self.preview.play_at(at * t.rate + t.offset - LEAD);
                }
            }
            Err(e) => {
                self.watch = None;
                self.toast(e, false);
            }
        }
    }

    pub fn slots_came(&mut self, id: Id, all: Vec<Sub>, slots: Vec<Slot>) {
        if let Some(i) = self.at(id) {
            let r = &mut self.rows[i];
            // What a person asked for by hand stays until it is saved.
            let own: Vec<Slot> = r.slots.drain(..).filter(|s| s.another && matches!(s.state, State::Got(_))).collect();
            r.slots = slots;
            r.slots.extend(own);
            r.subs = all;
            r.sub_note = None;
            r.saved_asked = false;
            r.saved = None;
        }
    }
}

fn told(s: &Sub) -> String {
    let n = if s.downloads > 0 { format!(", downloaded {} times", crate::bars::thousands(s.downloads as usize)) } else { String::new() };
    format!("{}\nFrom {}{n}", s.release, s.source.label())
}

fn marks(ui: &mut Ui, s: &Sub, k: &Colors) {
    for (on, t, c) in [(s.exact, "for this file", k.good), (s.machine, "by a program", k.warn), (s.hearing_impaired, "SDH", k.dim), (s.forced, "foreign parts", k.dim)] {
        if on {
            badge(ui, t, c);
        }
    }
}

fn boxed(ui: &mut Ui, k: &Colors, add: impl FnOnce(&mut Ui)) {
    Frame::new().fill(k.raised).corner_radius(8).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        add(ui);
    });
    ui.add_space(6.0);
}

/// Seconds of the video before a line, to see it come.
const LEAD: f64 = 1.5;

/// What the preview shows, for the cards' buttons.
#[derive(Clone, Copy)]
struct Shown<'a> {
    key: Option<&'a str>,
    can: bool,
}

fn card(ui: &mut Ui, n: usize, s: &mut Slot, all: &[Sub], (free, many): (bool, usize), on: Shown<'_>, k: &Colors) -> Option<Asked> {
    let mut asked = None;
    // The language, and the one thing there is to say about it.
    let head = |ui: &mut Ui, s: &Slot, says: &str, c: Color32| {
        ui.label(RichText::new(s.want.label()).font(bold(15.0)));
        ui.add(egui::Label::new(RichText::new(says).color(c)).wrap());
    };
    match &s.state {
        State::Has(p) => boxed(ui, k, |ui| head(ui, s, &format!("There already, {}.", p.label()), k.dim)),
        State::Saved(p) => boxed(ui, k, |ui| head(ui, s, &format!("Saved {}.", p.label()), k.good)),
        State::Missing(why) => boxed(ui, k, |ui| head(ui, s, why, k.dim)),
        State::Got(g) => {
            let g = g.clone();
            let id = g.pick.sub.id.clone();
            let says = if s.take { "It fits. Ready to save.".to_owned() } else { g.doubts.first().cloned().unwrap_or_else(|| format!("{}.", g.pick.why)) };
            boxed(ui, k, |ui| {
                head(ui, s, &says, if s.take { k.good } else { k.warn });
                ui.add_space(4.0);
                let first = first_said(&g.lines);
                let play = |t: &Timing| Asked::Watch(id.clone(), Some(g.lines.clone()), first * t.rate + t.offset - LEAD);
                let shown = on.key == Some(id.as_str());
                if watch_button(ui, shown, on.can) {
                    asked = Some(if shown { Asked::Unwatch } else { play(&s.timing) });
                }
                if shown {
                    ui.label("Do the words come when they are spoken?");
                    ui.horizontal(|ui| {
                        for (name, by) in [("Too early", 0.5), ("They fit", 0.0), ("Too late", -0.5)] {
                            if ui.button(name).clicked() {
                                if by == 0.0 {
                                    s.take = true;
                                    asked = Some(Asked::Unwatch);
                                } else {
                                    s.timing.offset = (s.timing.offset + by).clamp(-600.0, 600.0);
                                    asked = Some(play(&s.timing));
                                }
                            }
                        }
                    });
                }
                if many > 1 && s.timing != Timing::default() && ui.button("Apply this timing to all selected").clicked() {
                    asked = Some(Asked::ForAll(s.want.clone(), s.timing));
                }
                ui.horizontal(|ui| {
                    wmr_ui::widgets::check(ui, &mut s.take, "Save this one");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if s.another {
                            if ui.button("Leave it out").clicked() {
                                asked = Some(Asked::Remove(n));
                            }
                            return;
                        }
                        let more = all.iter().any(|x| x.language == s.want.language && x.id != id && !s.not.contains(&x.id));
                        if ui.add_enabled(free && more, egui::Button::new("Try another")).on_disabled_hover_text("There is no other in this language").clicked() {
                            asked = Some(Asked::Another(n));
                        }
                    });
                });
                CollapsingHeader::new("Read it").id_salt("text").show(ui, |ui| {
                    (ui.spacing_mut().interact_size.y, ui.spacing_mut().item_spacing.y) = (14.0, 2.0);
                    if on.can {
                        note(ui, "Press a line to jump there.");
                    }
                    ScrollArea::vertical().id_salt("read").max_height(150.0).auto_shrink([false, true]).show_rows(ui, 16.0, g.lines.len(), |ui, r| {
                        for l in &g.lines[r] {
                            ui.horizontal(|ui| {
                                let at = l.at * s.timing.rate + s.timing.offset;
                                ui.label(RichText::new(clock(at)).monospace().size(12.0).color(k.dim));
                                let r = cut(ui, RichText::new(&l.text).size(12.5)).on_hover_text(&l.text);
                                if on.can && r.interact(Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    asked = Some(Asked::Watch(id.clone(), Some(g.lines.clone()), at - LEAD));
                                }
                            });
                        }
                    });
                });
                CollapsingHeader::new("Exact timing and where it is from").id_salt("exact").show(ui, |ui| {
                    timing(ui, &mut s.timing);
                    ui.horizontal(|ui| marks(ui, &g.pick.sub, k));
                    cut(ui, RichText::new(format!("{} · {}", g.pick.sub.source.label(), g.pick.sub.release)).size(12.5).color(k.dim)).on_hover_text(told(&g.pick.sub));
                    for d in &g.doubts {
                        note(ui, d);
                    }
                });
            });
        }
    }
    asked
}

fn saved_card(ui: &mut Ui, now: &mut Saved, was: &Saved, free: bool, on: Shown<'_>) -> Option<Asked> {
    let mut asked = None;
    let k = colors(ui);
    boxed(ui, &k, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(Want { language: now.language.clone(), kind: now.kind }.label()).font(bold(13.0)));
            cut(ui, RichText::new(now.file.trim_start_matches("subtitles/")).size(12.0).color(k.faint));
        });
        timing(ui, &mut now.timing);
        let shown = on.key == Some(now.file.as_str());
        if watch_button(ui, shown, on.can) {
            asked = Some(if shown { Asked::Unwatch } else { Asked::Watch(now.file.clone(), None, 0.0) });
        }
        ui.horizontal(|ui| {
            wmr_ui::widgets::check(ui, &mut now.default, "Show this one first").on_hover_text("When there are several in this language");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(free, egui::Button::new(if now == was { "Give it the look below" } else { "Save changes" })).clicked() {
                    asked = Some(Asked::Adjust(now.file.clone(), now.timing, now.default));
                }
            });
        });
    });
    asked
}
