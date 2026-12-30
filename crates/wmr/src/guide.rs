//! What a newcomer needs to be told on every page: what just happened, what comes next, and what will be saved where.

use std::path::PathBuf;

use eframe::egui::{self, Align, Layout, RichText, Ui, vec2};
use wmr_core::metadata::Mode;
use wmr_core::rename::Action;
use wmr_core::subs::Kept;
use wmr_ui::theme::{font, Icon, bold, colors, icon};
use wmr_ui::widgets::{icon_button, named, note};

use crate::app::{App, Tab};
use crate::bars::{files, thousands};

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

    /// After titles were looked up: what was found and where, so that nobody has to guess that it happened.
    pub fn looked_up(&mut self) {
        let found = self.found_titles();
        let left = self.rows.iter().filter(|r| r.why.is_some() && r.done.is_none()).count();
        if self.tab != Tab::Rename || (found.is_empty() && left == 0) {
            return;
        }
        let head = if found.is_empty() { "No title was found online".to_owned() } else { format!("Found {}", several(&found)) };
        let more = match left {
            0 => "Check the new names below. Nothing is renamed yet.".to_owned(),
            n => format!("{} need{} your answer. Nothing is renamed yet.", files(n), if n == 1 { "s" } else { "" }),
        };
        self.report = Some(Report { tab: Tab::Rename, good: !found.is_empty(), head, more, folder: None, undo: None });
    }

    /// What the last job did, over the list.
    pub fn banner(&mut self, ui: &mut Ui) {
        let Some(r) = self.report.clone() else { return };
        let k = colors(ui);
        let c = if r.good { k.good } else { k.warn };
        ui.painter().rect_filled(ui.max_rect().expand2(egui::vec2(12.0, 0.0)), 0.0, c.gamma_multiply(0.13));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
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
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let (at, _) = ui.allocate_exact_size(vec2(15.0, 15.0), egui::Sense::hover());
                icon(ui.painter(), at, if r.good { Icon::Check } else { Icon::Warn }, c);
                let whole = format!("{}. {}", r.head, r.more);
                let mut j = egui::text::LayoutJob::default();
                j.append(&r.head, 0.0, egui::TextFormat::simple(bold(14.0), k.text));
                j.append(&r.more, 12.0, egui::TextFormat::simple(font(12.5), k.dim));
                ui.add(egui::Label::new(j).truncate()).on_hover_text(whole);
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
                let some = format!("{} of {} checked files {} new name", thousands(n), thousands(c.ticked), if n == 1 { "gets its" } else { "get their" });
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
}
