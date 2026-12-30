//! The band at the foot: what the big button will do, in one sentence, and the button. All that can be chosen about it is
//! in one window, "Change settings".

use eframe::egui::{self, Align, Color32, CursorIcon, FontId, Key, Layout, Response, RichText, Role, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use wmr_core::metadata::Mode;
use wmr_core::rename::Action;
use wmr_ui::theme::{bold, colors, font};
use wmr_ui::tour::Mark;
use wmr_ui::widgets::{check, note, segmented};

use crate::app::{App, Tab};
use crate::bars::{files, thousands};
use crate::guide::several;
use crate::issues::cap;
use crate::keys::written;
use crate::ledger::quiet_link;
use crate::names::{big, sheet};
use crate::saves::WANTS;
use crate::subs_page::subtitles;
use crate::work::Lane;

/// The one button that does it, with its key. Not `strong`, it is only outlined.
pub fn main_button(ui: &mut Ui, s: &str, key: &str, on: bool, strong: bool) -> Response {
    let k = colors(ui);
    let c = match (on, strong) {
        (false, _) => k.faint,
        (_, true) => k.on_accent,
        _ => k.accent,
    };
    let g = ui.painter().layout_no_wrap(s.to_owned(), bold(13.5), c);
    let kw = if key.is_empty() { 0.0 } else { ui.painter().layout_no_wrap(key.to_owned(), FontId::monospace(10.5), c).size().x + 18.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + kw + 34.0, 32.0), if on { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::labeled(Role::Button, on, s));
    let p = ui.painter();
    let near = on && (resp.hovered() || resp.has_focus());
    if on && strong {
        p.rect_filled(r, 5.0, if near { k.accent.lerp_to_gamma(k.text, 0.18) } else { k.accent });
    } else {
        p.rect_filled(r, 5.0, if near { k.raised } else { Color32::TRANSPARENT });
        p.rect_stroke(r, 5.0, Stroke::new(1.0, if on { k.accent } else { k.line }), StrokeKind::Inside);
    }
    let y = r.center().y;
    let w = g.size().x;
    p.galley(pos2(r.left() + 17.0, y - g.size().y / 2.0), g, c);
    if !key.is_empty() {
        cap(ui, pos2(r.left() + 17.0 + w + 10.0, y), key, c);
    }
    if on { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
}

/// Some words with a weight and a color each, on one line.
fn told(ui: &mut Ui, parts: &[(String, bool, Color32)], size: f32) -> Response {
    let mut j = egui::text::LayoutJob::default();
    for (s, strong, c) in parts {
        j.append(s, 0.0, egui::TextFormat::simple(if *strong { bold(size) } else { font(size) }, *c));
    }
    ui.add(egui::Label::new(j).truncate())
}

/// A row of the window for settings.
fn set<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let k = colors(ui);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(118.0, 26.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(118.0);
            ui.label(RichText::new(label).color(k.dim));
        });
        ui.vertical(add).inner
    })
    .inner
}

/// What the foot of a page says and does.
struct Foot {
    says: Vec<(String, bool, Color32)>,
    more: String,
    main: String,
    on: bool,
    /// Why it can't be pressed.
    why: &'static str,
    /// A second button beside it.
    other: Option<(String, bool, &'static str)>,
    hints: Vec<(&'static str, String)>,
}

impl App {
    fn rename_foot(&self, ui: &Ui) -> Foot {
        let k = colors(ui);
        let c = &self.counts;
        let (name, on, _) = self.rename_words();
        let n = self.rename_count();
        let looking = self.is_busy(Lane::Match);
        let new = c.unasked > 0 && !looking && !self.held_up();
        let titles = |n: usize| format!("{} title{}", thousands(n), if n == 1 { "" } else { "s" });
        let mut says = Vec::new();
        let doing = match self.action {
            Action::Move => "renamed",
            Action::Copy => "copied under a new name",
            Action::Info => "given an info file",
            _ => "linked under a new name",
        };
        if self.narrowed() {
            says.push((thousands(n), true, k.text));
            says.push((format!(" of the {} highlighted files will be {doing}.", thousands(self.sel.len())), false, k.text));
        } else if looking {
            says.push(("Looking up titles online.".into(), true, k.text));
            says.push(("  Nothing is renamed yet.".into(), false, k.dim));
        } else if n == 0 && c.unasked > 0 {
            says.push((format!("{} not looked up yet.", files(c.unasked)), true, k.text));
            says.push(("  The new names are guesses until then. Looking up changes nothing on your disk.".into(), false, k.dim));
        } else {
            says.push((thousands(n), true, k.text));
            says.push((format!(" of {} will be {doing}.", files(c.all)), true, k.text));
            let mut left = Vec::new();
            let mut put = |n: usize, s: &str, strong: bool| {
                if n > 0 {
                    left.push((format!("{} {s}", thousands(n)), strong));
                }
            };
            put(if self.guesses_too { 0 } else { c.guess }, "guessed", false);
            put(c.look, if c.look == 1 { "that needs your answer" } else { "that need your answer" }, true);
            put(c.clash, if c.clash == 1 { "with a name conflict" } else { "with name conflicts" }, true);
            put(c.right, "already correct", false);
            put(c.done, "renamed", false);
            put((c.go + c.guess).saturating_sub(c.ready + c.guessed), "unchecked", false);
            if !left.is_empty() {
                says.push(("  Not included: ".into(), false, k.dim));
                let last = left.len() - 1;
                for (i, (s, strong)) in left.into_iter().enumerate() {
                    says.push((s, false, if strong { k.warn } else { k.dim }));
                    says.push((if i == last { "." } else { ", " }.into(), false, k.dim));
                }
            }
            // A filter doesn't hold anything back.
            if n > 0 && self.view.len() < self.rows.len() && self.groups.only.is_none() {
                says.push(("  This includes files hidden by the filter.".into(), false, k.dim));
            }
        }
        let folder = if self.st.output.trim().is_empty() { "Files stay in their folders".to_owned() } else { format!("Into {}", self.st.output.trim()) };
        let mut more = vec![folder, format!("{} naming", self.st.naming())];
        more.push(self.kept_said());
        let extras = self.extras_said();
        if !extras.is_empty() && self.action != Action::Info {
            more.push(format!("{extras} looked up after renaming"));
        }
        let mut hints = Vec::new();
        if c.look + c.clash > 0 {
            hints.push(("R", "answer questions".to_owned()));
        }
        hints.extend([("D", "issues and details".to_owned()), ("F1", "shortcuts".to_owned())]);
        let look = format!("Look up {}", titles(c.untitled));
        let (main, on, other) = if looking {
            (name, false, None)
        } else if new && n == 0 {
            (look, true, None)
        } else {
            (name, on, new.then_some((look, true, "Finds the right titles, episode names and pictures. Nothing is renamed by this")))
        };
        Foot { says, more: more.join(" · "), main, on, why: "There is nothing to rename yet", other, hints }
    }

    /// What is saved with each file, in a few words.
    fn kept_said(&self) -> String {
        let mut what = Vec::new();
        if self.st.story {
            what.push("info");
        }
        if self.st.artwork {
            what.push("artwork");
        }
        let what = if what.is_empty() { "nothing else".to_owned() } else { what.join(" and ") };
        match self.st.metadata {
            _ if what == "nothing else" => "no info saved".into(),
            Mode::None => "no info saved".into(),
            Mode::Witty => format!("{what} saved as .wittyinfo"),
            Mode::Standard => format!("{what} saved as separate files"),
            Mode::Both => format!("{what} saved as .wittyinfo and as separate files"),
        }
    }

    fn subs_foot(&self, ui: &Ui) -> Foot {
        let k = colors(ui);
        let t = self.sub_tally();
        let (n, free) = (self.sub_count(), !self.held_up());
        let langs: Vec<String> = self.st.subtitle_languages.iter().map(|l| wmr_core::lang::name(l)).collect();
        let mut says = Vec::new();
        if self.is_busy(Lane::Subs) {
            says.push(("Working on subtitles.".into(), true, k.text));
            says.push(("  Each video is checked first, then the best match is downloaded for what is missing.".into(), false, k.dim));
        } else if t.ready + t.check + t.missing + t.there + t.saved == 0 {
            says.push((if langs.is_empty() { "Choose the languages you want.".into() } else { format!("{} subtitles will be looked up for {}.", several(&langs), if n == 1 { "1 video".into() } else { format!("{} videos", thousands(n)) }) }, true, k.text));
            says.push(("  You see them before anything is saved.".into(), false, k.dim));
        } else {
            says.push((thousands(t.ready), true, k.text));
            says.push((format!(" subtitle{} ready to save.", if t.ready == 1 { " is" } else { "s are" }), true, k.text));
            if t.check > 0 {
                says.push((format!("  {} need{} checking first.", thousands(t.check), if t.check == 1 { "s" } else { "" }), false, k.warn));
            }
        }
        let ready = t.ready > 0;
        let mut hints = Vec::new();
        if t.check > 0 {
            hints.push(("R", if t.check == 1 { "check it now".to_owned() } else { format!("check the {} now", thousands(t.check)) }));
        }
        hints.push(("D", "read and play".to_owned()));
        let find = free && n > 0 && !langs.is_empty();
        Foot {
            says,
            more: self.will_save(),
            main: if ready { format!("Save {}", subtitles(t.ready)) } else if n == 0 { "Find subtitles".into() } else { format!("Find subtitles for {}", files(n)) },
            on: if ready { free } else { find },
            why: if langs.is_empty() { "Choose languages first" } else { "No video is checked, or something else is running" },
            other: (ready || t.check + t.missing > 0).then_some(("Search again".to_owned(), find, "Looks for what is still missing")).filter(|_| ready),
            hints,
        }
    }

    fn chapters_foot(&self, ui: &Ui) -> Foot {
        let k = colors(ui);
        let (n, free) = (self.works().len(), !self.held_up());
        let on = free && n > 0;
        let main = match (n, self.into.1) {
            (0, _) => "Find chapters".into(),
            (n, true) => format!("Find and replace {} videos…", thousands(n)),
            (n, _) => format!("Find and save for {}", files(n)),
        };
        let says = vec![(format!("Chapters and intros will be looked up for {}.", files(n)), true, k.text), ("  Only lists that surely fit are saved. You are asked about the others.".into(), false, k.dim)];
        Foot {
            says,
            more: self.will_save(),
            main,
            on: on && (self.into.0 || self.into.1),
            why: if on { "Choose where to save them first" } else { "No video is checked, or something else is running" },
            other: Some(("Search first".into(), on, "Shows what there is. Nothing is saved")),
            hints: vec![("D", "lists and times".to_owned())],
        }
    }

    fn convert_foot(&self, ui: &Ui) -> Foot {
        let (n, free) = (self.works().len(), !self.held_up());
        // One that waits has to be settled first, or its file would be forgotten.
        let waits = self.counts.held > 0 && self.rows.iter().any(|r| r.held.is_some() && self.takes(r));
        let can = free && n > 0 && self.preset < self.presets.len() && !waits;
        let open = if can { self.unmeasured() } else { 0 };
        let (says, more) = self.saved_words(ui);
        let mut hints = Vec::new();
        if waits {
            hints.push(("R", "check the copies".to_owned()));
        }
        hints.push(("D", "sizes and details".to_owned()));
        Foot {
            says: vec![says],
            more,
            main: if open > 0 { format!("Measuring {}…", files(open)) } else if n == 0 { "Convert files".into() } else { format!("Convert {}", files(n)) },
            on: can && open == 0,
            why: if waits { "First answer the questions about the converted copies" } else if open > 0 { "The new sizes are known in a moment" } else { "Nothing to convert, or something else is running" },
            other: (open > 0).then_some(("Convert without waiting".into(), true, "Starts before all sizes are known")),
            hints,
        }
    }

    pub fn foot(&mut self, ui: &mut Ui) {
        let go = std::mem::take(&mut self.go_now);
        let k = colors(ui);
        let small = ui.max_rect().width() < 1000.0;
        let f = match self.tab {
            Tab::Subtitles => self.subs_foot(ui),
            Tab::Chapters => self.chapters_foot(ui),
            Tab::Convert => self.convert_foot(ui),
            _ => self.rename_foot(ui),
        };
        let key = if small { String::new() } else { written(ui.ctx(), egui::Modifiers::COMMAND, Key::Enter) };
        let (mut hit, mut second) = (false, false);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let r = main_button(ui, &f.main, &key, f.on, true);
            hit = if f.on { r.clicked() } else { r.on_hover_text(f.why).clicked() && false } || (go && f.on);
            if let Some((name, on, tip)) = &f.other {
                second = main_button(ui, name, "", *on, false).on_hover_text(*tip).clicked();
            }
            if self.sel.len() > 1 {
                let only = format!("Only the {} highlighted", thousands(self.sel.len()));
                segmented(ui, &mut self.only_sel, &[(false, "All checked", "Every checked file in the list"), (true, &only, "Only what is highlighted, checked or not")]);
            } else if !small && ui.available_width() > 900.0 - 260.0 {
                self.hints(ui, &f.hints);
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let two = 34.0;
                ui.add_space(((ui.available_height() - two) / 2.0).max(0.0));
                let whole: String = f.says.iter().map(|x| x.0.as_str()).collect();
                told(ui, &f.says, 12.5).on_hover_text(whole);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 9.0;
                    ui.spacing_mut().interact_size.y = 16.0;
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        // The sentence gives way, not the links after it.
                        let links = if self.tab == Tab::Convert { 200.0 } else { 104.0 };
                        let g = ui.painter().layout_no_wrap(f.more.clone(), font(11.5), k.dim).size().x;
                        let w = (g + 2.0).min((ui.available_width() - links).max(0.0));
                        ui.allocate_ui_with_layout(vec2(w, 16.0), Layout::left_to_right(Align::Center), |ui| told(ui, &[(f.more.clone(), false, k.dim)], 11.5).on_hover_text(self.will_save()));
                        if quiet_link(ui, "Change settings").mark("settings").clicked() {
                            self.sheet = true;
                        }
                        if self.tab == Tab::Convert && quiet_link(ui, "Extract tracks").on_hover_text("Subtitles, chapters, covers, fonts and sound tracks, saved as files. Nothing is converted").clicked() && !self.held_up() {
                            self.look_inside(false);
                        }
                    });
                });
            });
        });
        if second {
            match self.tab {
                Tab::Subtitles => self.find_subs(),
                Tab::Chapters => {
                    let list = self.works();
                    self.start(Lane::Chapters);
                    self.work.find_chapters(list, self.st.clone(), None);
                }
                Tab::Convert => self.look_inside(true),
                _ => self.look_up(true),
            }
        } else if hit {
            match self.tab {
                Tab::Subtitles if self.sub_tally().ready > 0 => self.save_subs(),
                Tab::Subtitles => self.find_subs(),
                Tab::Chapters if self.into.1 => self.sure = true,
                Tab::Chapters => {
                    let list = self.works();
                    self.start(Lane::Chapters);
                    self.work.find_chapters(list, self.st.clone(), Some(self.into));
                }
                Tab::Convert => self.look_inside(true),
                _ if self.rename_count() > 0 => self.rename(),
                _ => self.look_up(true),
            }
        }
    }

    /// The keys that matter here. They can be pressed with the mouse too.
    fn hints(&mut self, ui: &mut Ui, all: &[(&'static str, String)]) {
        let k = colors(ui);
        for (key, what) in all.iter().rev() {
            let g = ui.painter().layout_no_wrap(what.clone(), font(11.5), k.dim);
            let w = ui.painter().layout_no_wrap((*key).to_owned(), FontId::monospace(10.5), k.dim).size().x.max(7.0) + 8.0;
            let (r, resp) = ui.allocate_exact_size(vec2(w + 5.0 + g.size().x, 18.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(Role::Button, true, what));
            let c = if resp.hovered() || resp.has_focus() { k.text } else { k.dim };
            cap(ui, r.left_center(), key, c);
            ui.painter().galley_with_override_text_color(pos2(r.left() + w + 5.0, r.center().y - g.size().y / 2.0), g, c);
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.press(key);
            }
        }
    }

    /// What the keys of the list's pages do.
    pub fn press(&mut self, key: &str) {
        match key {
            "R" => self.review_open(),
            "D" => {
                let on = !self.details_open();
                self.show_details(on);
            }
            _ => self.show_keys = true,
        }
    }

    /// All that can be chosen about the job of the page.
    pub fn sheet_window(&mut self, ctx: &egui::Context) {
        if !self.sheet {
            return;
        }
        let k = wmr_ui::theme::colors_of(&ctx.global_style().visuals);
        let mut close = false;
        let head = match self.tab {
            Tab::Subtitles => "Subtitle settings",
            Tab::Chapters => "Chapter settings",
            Tab::Convert => "Conversion settings",
            _ => "Rename settings",
        };
        let room = ctx.content_rect().size();
        let m = egui::Modal::new(egui::Id::unique("sheet")).frame(sheet(ctx)).show(ctx, |ui| {
            ui.set_width((room.x - 80.0).min(620.0));
            ui.label(RichText::new(head).font(bold(20.0)));
            ui.label(RichText::new("Used for every file from now on. Changes are kept at once.").size(12.0).color(k.dim));
            ui.add_space(10.0);
            egui::ScrollArea::vertical().max_height((room.y - 200.0).max(160.0)).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 9.0;
                match self.tab {
                    Tab::Subtitles => self.sheet_subs(ui),
                    Tab::Chapters => {
                        set(ui, "Save them", |ui| {
                            check(ui, &mut self.into.0, "Inside the .wittyinfo file");
                            note(ui, "Chapters and the parts to skip, for WittyMediaServer. The video isn't touched.");
                            check(ui, &mut self.into.1, "In the video itself");
                            note(ui, "For every other player. The video is copied into a new file with the chapters, which then takes its place. This can't be undone.");
                        });
                    }
                    Tab::Convert => self.sheet_convert(ui),
                    _ => self.sheet_rename(ui),
                }
            });
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| close = big(ui, "Done", true, true).clicked());
        });
        if close || m.should_close() {
            self.sheet = false;
        }
    }

    fn sheet_rename(&mut self, ui: &mut Ui) {
        set(ui, "Action", |ui| {
            self.action_pick(ui);
            if self.wait.as_secs() > 0 {
                note(ui, &format!("Includes {} of short pauses, so that the drive or server keeps up. Preferences, Pauses changes them.", crate::bars::took(self.wait)));
            }
        });
        if self.action != Action::Info {
            set(ui, "Name style", |ui| {
                self.style_pick(ui);
                if check(ui, &mut self.st.keep_format, "Keep the video format in the name").on_hover_text("x264, x265 or HEVC, as the old name writes it").changed() {
                    self.changed();
                }
            });
            set(ui, "Folder", |ui| self.folder_pick(ui, false, 40));
        }
        set(ui, "Save with each file", |ui| {
            self.save_for(ui, 260.0);
            self.details_ticks(ui);
        });
        set(ui, "After renaming", |ui| self.also(ui));
        set(ui, "Guessed names", |ui| {
            let n = self.counts.guessed;
            check(ui, &mut self.guesses_too, if n > 0 { format!("Rename guessed names too ({})", thousands(n)) } else { "Rename guessed names too".to_owned() });
            note(ui, "These names come only from the old file name. They may be wrong.");
        });
    }

    fn sheet_subs(&mut self, ui: &mut Ui) {
        set(ui, "Languages", |ui| self.wants_pick(ui));
        set(ui, "Save them", |ui| self.save_for(ui, 260.0));
        let free = !self.held_up() && self.sub_count() > 0;
        set(ui, "More tools", |ui| {
            let more = [
                (false, "Copy subtitles out of the video", "Saves the subtitles inside a video as files beside it. The video isn't changed."),
                (true, "Match loose subtitle files", "Gives subtitle files in the folder the name of their video, so that players find them."),
            ];
            for (pair, name, about) in more {
                if ui.add_enabled(free, egui::Button::new(name)).clicked() {
                    self.local_subs(pair);
                    self.sheet = false;
                }
                note(ui, about);
            }
            if ui.button("Subtitles for bonus episodes…").clicked() {
                self.tab = Tab::Tools;
                self.tools.view = crate::tools_page::View::Extras;
                self.sheet = false;
            }
            note(ui, "“Tidy up” finds more for specials and extras.");
        });
    }

    fn sheet_convert(&mut self, ui: &mut Ui) {
        set(ui, "Make it", |ui| {
            self.aims(ui);
            self.preset_pick(ui);
        });
        set(ui, "Folder", |ui| self.folder_pick(ui, true, 40));
        set(ui, "Save with each file", |ui| {
            self.save_for(ui, 260.0);
            self.details_ticks(ui);
        });
    }

    /// The three things people want from a conversion.
    pub fn aims(&mut self, ui: &mut Ui) {
        let of: Vec<(usize, &str, &str)> = WANTS.iter().filter_map(|w| Some((self.presets.iter().position(|p| p.name == w.0)?, w.1, w.2))).collect();
        segmented(ui, &mut self.preset, &of);
    }
}
