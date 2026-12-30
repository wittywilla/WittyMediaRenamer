//! What a newcomer needs to be told on every page: what just happened, what comes next, and what will be saved where.

use std::path::PathBuf;

use eframe::egui::{self, Align, Frame, Layout, Margin, RichText, Ui, vec2};
use wmr_core::metadata::Mode;
use wmr_core::rename::Action;
use wmr_core::subs::Kept;
use wmr_ui::theme::{Icon, bold, colors, icon};
use wmr_ui::widgets::{cut, icon_button, named, note, primary};

use crate::app::{App, Filter, Tab};
use crate::bars::{files, thousands};
use crate::work::Lane;

/// What a finished job did. It stays until it is closed or the next one begins.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub tab: Tab,
    pub good: bool,
    pub head: String,
    pub more: String,
    pub folder: Option<PathBuf>,
    pub undo: Option<String>,
}

/// What the button in the guide does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Next {
    Search,
    ShowLook,
    /// The next subtitle that waits for a check.
    ShowSub,
    Nothing,
}

/// Where chapters go with this choice of info. Other servers read them only from the video.
pub fn chapters_into(m: Mode) -> (bool, bool) {
    match m {
        Mode::Witty => (true, false),
        Mode::Both => (true, true),
        Mode::Standard => (false, true),
        // Nothing was asked for, so nothing is chosen: least of all what changes a video.
        Mode::None => (false, false),
    }
}

/// One state of things, in words.
pub struct Said {
    pub icon: Icon,
    pub warn: bool,
    pub head: String,
    pub more: String,
    pub next: Next,
    pub button: String,
}

/// "A", "A and B", "A, B and 3 more".
pub fn several(all: &[String]) -> String {
    match all {
        [] => String::new(),
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} more", rest.len()),
    }
}

impl App {
    /// The titles that were found, each once, with who said so.
    fn found_titles(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for f in self.rows.iter().filter(|r| r.done.is_none()).filter_map(|r| r.item.found.as_ref()) {
            let year = f.year.map(|y| format!(" ({y})")).unwrap_or_default();
            let t = format!("{}{year} on {}", f.title, f.source.label());
            if !out.contains(&t) {
                out.push(t);
            }
        }
        out
    }

    /// Where things stand on the page for renaming.
    pub fn guide_rename(&self) -> Said {
        let said = |icon, warn, head: String, more: &str, next, button: String| Said { icon, warn, head, more: more.into(), next, button };
        let c = &self.counts;
        if self.is_busy(Lane::Match) {
            let how = self.progress.get(&Lane::Match).map_or(String::new(), |p| format!(": {}", p.0));
            return said(Icon::Ring, false, format!("Searching online{how}"), "The best match for each title is filled in below. Nothing is renamed yet.", Next::Nothing, String::new());
        }
        let unsure = self.rows.iter().filter(|r| r.why.is_some() && r.done.is_none()).count();
        // Those that were searched for without a sure answer aren't new.
        let new = self.rows.iter().filter(|r| r.item.picked && r.item.found.is_none() && r.done.is_none() && r.why.is_none()).count();
        if unsure > 0 && new == 0 {
            let head = format!("{} need{} you: the app isn't sure which title is right", files(unsure), if unsure == 1 { "s" } else { "" });
            return said(Icon::Warn, true, head, "Select one and pick the right title from the results. Until then it isn't renamed.", Next::ShowLook, "Show them".into());
        }
        let found = self.found_titles();
        let n = self.rows.iter().filter(|r| r.done.is_none() && r.item.found.is_some()).count();
        if new > 0 {
            let head = if found.is_empty() { "The new names are guesses from the old file names".to_owned() } else { format!("Found {}. {} not searched yet", several(&found), files(new)) };
            let more = "Search online for the right titles, episode names and pictures. Nothing is renamed or saved by searching.";
            return said(Icon::Net, false, head, more, Next::Search, format!("Search online for {}", files(new)));
        }
        if !found.is_empty() {
            let head = format!("Found {}. Used for {}", several(&found), files(n));
            return said(Icon::Check, false, head, "Check the new names below. Wrong title? Select the file and search again. Nothing is renamed yet.", Next::Nothing, String::new());
        }
        if c.done > 0 {
            return said(Icon::Check, false, format!("{} renamed", files(c.done)), "Add more files, or get subtitles and chapters for these.", Next::Nothing, String::new());
        }
        said(Icon::Dot, false, format!("{} in the list", files(c.all)), "Tick the files you want to rename.", Next::Nothing, String::new())
    }

    fn guide_says(&self) -> Said {
        let plain = |icon, head: &str, more: &str| Said { icon, warn: false, head: head.into(), more: more.into(), next: Next::Nothing, button: String::new() };
        match self.tab {
            Tab::Subtitles => self.guide_subs(),
            Tab::Chapters => plain(Icon::Marks, "Skip intros and jump between scenes", "Chapters let a player do that. If we're sure a list fits, we save it. If not, we ask you."),
            Tab::Convert => plain(Icon::Film, "Make smaller or more compatible copies", "Choose what you want below. New files are made, and your originals stay as they are."),
            _ => self.guide_rename(),
        }
    }

    pub fn guide(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let report = self.report.clone().filter(|r| r.tab == self.tab);
        let said = match &report {
            Some(r) => Said { icon: if r.good { Icon::Check } else { Icon::Warn }, warn: !r.good, head: r.head.clone(), more: r.more.clone(), next: Next::Nothing, button: String::new() },
            None => self.guide_says(),
        };
        // What was done is said louder than what could be done.
        let (c, high, size) = match &report {
            Some(r) if r.good => (k.good, 48.0, wmr_ui::theme::TITLE),
            Some(_) => (k.warn, 48.0, wmr_ui::theme::TITLE),
            None => (if said.warn { k.warn } else { k.accent }, 34.0, 13.0),
        };
        Frame::new().fill(c.gamma_multiply(0.13)).inner_margin(Margin::symmetric(10, 5)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(high);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(r) = &report {
                        if icon_button(ui, Icon::Cross, "Close this message").clicked() {
                            self.report = None;
                        }
                        if let Some(id) = &r.undo
                            && ui.button("Undo").on_hover_text("Gives these files their old names back").clicked()
                        {
                            self.report = None;
                            self.undo(id.clone());
                        }
                        if let Some(d) = &r.folder
                            && ui.button("Show in folder").clicked()
                        {
                            crate::app::open(d);
                        }
                    } else if said.next != Next::Nothing {
                        let on = !self.held_up();
                        if primary(ui, &said.button, on).clicked() {
                            match said.next {
                                Next::Search => self.look_up(true),
                                Next::ShowLook => {
                                    self.filter = Filter::Look;
                                    self.dirty = true;
                                }
                                Next::ShowSub => self.next_check(),
                                Next::Nothing => {}
                            }
                        }
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                        icon(ui.painter(), r, said.icon, if said.warn { k.warn } else if report.is_some() { k.good } else { k.accent_text });
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            cut(ui, RichText::new(&said.head).font(bold(size)).color(k.text)).on_hover_text(&said.head);
                            cut(ui, RichText::new(&said.more).size(12.0).color(k.dim)).on_hover_text(&said.more);
                        });
                    });
                });
            });
        });
    }

    /// Whom the details are for: one choice that says what it makes.
    pub fn save_for(&mut self, ui: &mut Ui, w: f32) {
        let was = self.st.metadata;
        let r = egui::ComboBox::from_id_salt("details").width(w).height(400.0).selected_text(was.label()).show_ui(ui, |ui| {
            ui.set_min_width(330.0);
            for m in Mode::ALL {
                ui.selectable_value(&mut self.st.metadata, m, RichText::new(m.label()).font(bold(13.0)));
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    note(ui, m.about());
                });
                ui.add_space(3.0);
            }
        });
        named(&r.response, "Info saved as");
        r.response.on_hover_text(was.about());
        if was != self.st.metadata {
            self.into = chapters_into(self.st.metadata);
            self.changed();
        }
    }

    /// What it leaves behind, when that can't be taken back or won't be seen elsewhere.
    fn save_warns(&self) -> bool {
        self.tab == Tab::Chapters && self.into.1
    }

    /// What the main button of this page will leave behind.
    pub fn will_save(&self) -> String {
        let mode = self.st.metadata;
        match self.tab {
            Tab::Subtitles => format!("Subtitles are saved {}. Your videos aren't changed.{}", Kept::with(mode).label(), if mode == Mode::Witty { " Only WittyMediaServer reads them there: for other players choose “Both together”." } else { "" }),
            Tab::Chapters => match self.into {
                (true, false) => "Chapters are saved inside the .wittyinfo file. Your videos aren't changed.".into(),
                (false, true) => "Your videos are replaced by new copies with the chapters inside. This can't be undone.".into(),
                (true, true) => "Into the .wittyinfo file, and your videos are replaced by new copies with the chapters inside. This can't be undone.".into(),
                (false, false) => "Choose where chapters are saved.".into(),
            },
            Tab::Convert => "A new video is made for each file. Your originals stay as they are.".into(),
            _ => {
                let name = match self.action {
                    Action::Move => "Each file gets its new name",
                    Action::Copy => "Each file is copied under its new name",
                    Action::Info => "No file is renamed",
                    _ => "Each file gets a link with its new name",
                };
                // A tick alone doesn't rename what was only guessed, or what a person is asked about.
                let c = &self.counts;
                let n = c.ready + if self.guesses_too { c.guessed } else { 0 };
                let some = format!("{} of {} ticked files {} new name", thousands(n), thousands(c.ticked), if n == 1 { "gets its" } else { "get their" });
                let name = if self.action == Action::Move && !self.narrowed() && n > 0 && n + c.right + c.done < c.ticked { &some } else { name };
                let mut inside = Vec::new();
                if self.st.story {
                    inside.push("info".to_owned());
                }
                if self.st.artwork {
                    inside.push("posters".into());
                }
                let both = mode == Mode::Both;
                let witty = format!("one .wittyinfo file with {}{} inside", inside.join(", "), if self.st.logos { ", logos" } else { "" });
                let mode = if inside.is_empty() { Mode::None } else { mode };
                let loose = format!("separate files for {}", inside.join(" and "));
                let names = match mode {
                    Mode::None => format!("{name}. No info is saved."),
                    Mode::Witty => format!("{name}, and {witty}."),
                    Mode::Standard => format!("{name}, and {loose} beside it."),
                    Mode::Both => format!("{name}, {witty}{} {loose}.", if both { ", and" } else { "" }),
                };
                // The rest of the run, once the names are done.
                match self.extras_said() {
                    more if more.is_empty() || self.action == Action::Info => names,
                    more => format!("{names} Then {more} are looked for and saved."),
                }
            }
        }
    }

    pub fn save_line(&self, ui: &mut Ui) {
        let k = colors(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let warn = self.save_warns();
            if warn {
                let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), egui::Sense::hover());
                icon(ui.painter(), r, Icon::Warn, k.warn);
            }
            let mut s = self.will_save();
            // A filter doesn't hold anything back.
            if self.tab == Tab::Rename && !self.narrowed() && self.view.len() < self.rows.len() {
                let seen = self.view.iter().filter(|i| self.rows[**i].item.picked).count();
                let hidden = self.counts.ticked.saturating_sub(seen);
                if hidden > 0 {
                    s = format!("Also {} hidden by the filter. {s}", if hidden == 1 { "1 ticked file".to_owned() } else { format!("{} ticked files", thousands(hidden)) });
                }
            }
            cut(ui, RichText::new(&s).font(bold(14.0)).color(if warn { k.warn } else { k.text })).on_hover_text(&s);
        });
    }

    /// Where things stand with subtitles.
    pub fn guide_subs(&self) -> Said {
        let said = |icon, head: String, more: &str| Said { icon, warn: false, head, more: more.into(), next: Next::Nothing, button: String::new() };
        if self.is_busy(Lane::Subs) {
            let how = self.progress.get(&Lane::Subs).map_or(String::new(), |p| format!(": {}", p.0));
            return said(Icon::Ring, format!("Working on subtitles{how}"), "Each video is looked at first, then the best match is fetched for what is missing.");
        }
        let t = self.sub_tally();
        let mut parts = Vec::new();
        for (n, what) in [(t.ready, "ready to save"), (t.check, "to check"), (t.missing, "not found"), (t.there, "there already"), (t.saved, "saved")] {
            if n > 0 {
                parts.push(format!("{} {what}", thousands(n)));
            }
        }
        if parts.is_empty() {
            let langs: Vec<String> = self.st.subtitle_languages.iter().map(|l| wmr_core::lang::name(l)).collect();
            let what = if langs.is_empty() { "subtitles".into() } else { format!("{} subtitles", several(&langs)) };
            return said(Icon::Text, format!("Find {what} for {}", files(self.sub_count())), "The best match for each video is fetched for you to check. Nothing is saved until you press Save.");
        }
        let head = format!("Subtitles: {}", parts.join(", "));
        if t.check > 0 {
            return Said { icon: Icon::Warn, warn: true, head, more: "The app isn't sure about some. Play each from the first words. Do they come at the right time? Then press “They fit”.".into(), next: Next::ShowSub, button: "Show the next to check".into() };
        }
        let more = if t.ready > 0 { "Select a file to read its subtitles first, or save them all now." } else { "Select a file to see its subtitles and change when they show." };
        said(Icon::Check, head, more)
    }
}
