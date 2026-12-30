//! The bars around the list, the empty window, and the history.

use eframe::egui::{self, Align, Key, Layout, RichText, ScrollArea, Sense, Ui, vec2};
use wmr_core::convert::Engine;
use wmr_core::metadata::Mode;
use wmr_core::model::Kind;
use wmr_core::rename::Action;
use wmr_core::settings::Layout as Shape;
use wmr_ui::theme::{Icon, bold, colors, font, icon, logo};
use wmr_ui::tour::Mark;
use wmr_ui::widgets::{edit, named, cut, icon_button, icon_text, note, primary};

use crate::app::{App, Filter, Tab};
use crate::work::Lane;

pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn files(n: usize) -> String {
    format!("{} file{}", thousands(n), if n == 1 { "" } else { "s" })
}

pub fn took(d: std::time::Duration) -> String {
    let s = d.as_secs();
    match s {
        0..60 => format!("{s} s"),
        60..3600 => format!("{} min", s.div_ceil(60)),
        _ => format!("{} h {} min", s / 3600, s / 60 % 60),
    }
}

impl App {
    pub fn ask_files(&mut self) {
        if let Some(v) = rfd::FileDialog::new().pick_files() {
            self.add(v);
        }
    }

    pub fn ask_folder(&mut self) {
        if let Some(v) = rfd::FileDialog::new().pick_folders() {
            self.add(v);
        }
    }

    pub fn adders(&mut self, ui: &mut Ui, small: bool) {
        let press = |ui: &mut Ui, i, name: &str| if small { icon_button(ui, i, name) } else { icon_text(ui, i, name) };
        let ctx = ui.ctx().clone();
        let key = |m, k| crate::keys::written(&ctx, m, k);
        use egui::Modifiers as M;
        if press(ui, Icon::File, "Add files").on_hover_text(key(M::COMMAND, Key::O)).clicked() {
            self.ask_files();
        }
        if press(ui, Icon::Folder, "Add folder").on_hover_text(key(M::COMMAND | M::SHIFT, Key::O)).clicked() {
            self.ask_folder();
        }
    }

    pub fn hint_pick(&mut self, ui: &mut Ui) {
        let label = self.hint.map_or("Any kind", Kind::label);
        let r = egui::ComboBox::from_id_salt("hint").width(96.0).selected_text(format!("Add as: {label}")).show_ui(ui, |ui| {
            ui.selectable_value(&mut self.hint, None, "Any kind");
            for x in Kind::ALL {
                ui.selectable_value(&mut self.hint, Some(x), x.label());
            }
        }).response.on_hover_text("Take what is added next for this kind");
        named(&r, "Kind of what is added");
    }

    pub fn find_box(&mut self, ui: &mut Ui, w: f32) {
        let r = ui.add(edit(&mut self.find).hint_text("Find").desired_width(w));
        if std::mem::take(&mut self.focus_find) {
            r.request_focus();
        }
        if r.changed() {
            self.dirty = true;
        }
        if r.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
            self.find.clear();
            self.dirty = true;
        }
    }

    pub fn toolbar(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        ui.horizontal(|ui| {
            // Pictures alone when there is little room.
            let small = ui.available_width() < 1240.0 && !self.rows.is_empty();
            self.adders(ui, small);
            let net = if small { icon_button(ui, Icon::Net, "Network") } else { icon_text(ui, Icon::Net, "Network") };
            if net.on_hover_text("Files on a server: SMB, NFS, SFTP, FTP or WebDAV").clicked() {
                self.network.open = true;
            }
            self.hint_pick(ui);
            if self.rows.is_empty() {
                return;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.find_box(ui, 120.0);
                self.kind_filter(ui);
                ui.spacing_mut().item_spacing.x = 2.0;
                for (f, name, n) in self.states().into_iter().rev() {
                    let on = self.filter == f;
                    let warn = f == Filter::Look && n > 0;
                    let text = RichText::new(format!("{name} {}", thousands(n))).size(11.5).color(if warn { k.warn } else if on { k.text } else { k.dim });
                    if ui.add(egui::Button::new(text).fill(if on { k.line } else { egui::Color32::TRANSPARENT })).clicked() {
                        self.filter = f;
                        self.dirty = true;
                    }
                }
            });
        });
    }

    /// The choice of details, the same on every job.
    fn details(&mut self, ui: &mut Ui) {
        ui.colored_label(colors(ui).dim, "Save info for");
        self.save_for(ui, 200.0);
        self.details_ticks(ui);
    }

    fn details_ticks(&mut self, ui: &mut Ui) {
        ui.add_enabled_ui(self.st.metadata != Mode::None, |ui| {
            if wmr_ui::widgets::check(ui, &mut self.st.artwork, "Pictures").on_hover_text("Posters and other pictures: inside the .wittyinfo file, or as files of their own for other servers").changed() {
                self.changed();
            }
            let mut all = self.st.everything();
            let about = "Networks and studios with their logos, titles in every language, and what each service calls it. Kept inside the .wittyinfo file, for titles searched from now on";
            if wmr_ui::widgets::check(ui, &mut all, "Logos and other names").on_hover_text(about).changed() {
                self.st.set_everything(all);
                self.changed();
            }
        });
    }

    fn folder(&mut self, ui: &mut Ui, convert: bool) {
        ui.colored_label(colors(ui).dim, "Into");
        self.folder_pick(ui, convert, 22);
    }

    fn folder_pick(&mut self, ui: &mut Ui, convert: bool, most: usize) {
        let dir = if convert { &mut self.st.convert_output } else { &mut self.st.output };
        let label = if dir.trim().is_empty() {
            "The same folder".to_owned()
        } else {
            std::path::Path::new(dir.trim()).file_name().map_or_else(|| dir.clone(), |n| n.to_string_lossy().into_owned())
        };
        let mut hit = false;
        let shown = if label.chars().count() > most { label.chars().take(most - 1).chain(['…']).collect() } else { label };
        let r = ui.menu_button(shown, |ui| {
            if ui.button("The same folder").clicked() {
                dir.clear();
                hit = true;
            }
            if ui.button("Choose a folder…").clicked()
                && let Some(p) = rfd::FileDialog::new().pick_folder()
            {
                *dir = p.to_string_lossy().into_owned();
                hit = true;
            }
        });
        let full = if dir.is_empty() { "Files stay in the folder they are in" } else { dir.as_str() };
        r.response.on_hover_text(full);
        if hit {
            self.changed();
        }
    }

    pub fn job_bar(&mut self, ui: &mut Ui) {
        match self.tab {
            Tab::Subtitles => self.subs_bar(ui),
            Tab::Chapters => self.chapters_bar(ui),
            Tab::Convert => self.convert_bar(ui),
            _ => self.rename_bar(ui),
        }
    }

    fn style_pick(&mut self, ui: &mut Ui) {
        let w = if self.laid == Shape::Titles { 130.0 } else { 170.0 };
        if wmr_pages::naming::preset_pick(ui, &mut self.st, w, "Names for") {
            self.changed();
        }
        self.name_pick(ui);
    }

    /// How file names look, changed on the file at hand.
    fn name_pick(&mut self, ui: &mut Ui) {
        use egui::containers::menu::{MenuButton, MenuConfig};
        let at = self.current().or_else(|| self.rows.iter().position(|r| r.item.picked)).unwrap_or(0);
        let stay = MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let (r, _) = MenuButton::new("Format…").config(stay).ui(ui, |ui| {
            ui.set_width(500.0);
            let Some(item) = self.rows.get(at).map(|r| r.item.clone()) else {
                note(ui, "Add a file first: the names are shown on it.");
                return;
            };
            wmr_pages::naming::in_use(ui, &self.st);
            let old = item.path.file_stem().unwrap_or_default().to_string_lossy();
            if wmr_pages::naming::editor(ui, &mut self.st, &mut self.typed, &item.info, &old, &wmr_pages::every_value(item.info.kind)) {
                self.changed();
            }
            if ui.link("All kinds and presets").clicked() {
                self.page = wmr_pages::Page::Names;
                self.go_to(Tab::Prefs);
                ui.close();
            }
        });
        r.on_hover_text("How the new names look: with or without the year, the quality and so on");
    }

    /// Whether names keep the video format they had.
    fn format_tick(&mut self, ui: &mut Ui) {
        if wmr_ui::widgets::check(ui, &mut self.st.keep_format, "Video format").on_hover_text("Keep x264, x265 or HEVC in the name, as the old one writes it").changed() {
            self.changed();
        }
    }

    fn action_pick(&mut self, ui: &mut Ui) {
        let r = egui::ComboBox::from_id_salt("action").width(110.0).selected_text(self.action.label()).show_ui(ui, |ui| {
            for a in Action::ALL {
                ui.selectable_value(&mut self.action, a, a.label());
            }
        });
        named(&r.response, "What to do");
    }

    fn pauses(&self, ui: &mut Ui) {
        if self.wait.as_secs() > 0 {
            ui.colored_label(colors(ui).faint, format!("+ {} of pauses", took(self.wait))).on_hover_text("Short rests between files, so that the drive or server keeps up. Preferences → Pauses changes them");
        }
    }

    /// What the main button of the page says, and whether it can be pressed.
    fn rename_words(&self) -> (String, bool, usize) {
        let guess = |r: &crate::app::Row| r.stand() == crate::app::Stand::Read;
        let n = if self.narrowed() {
            self.rows.iter().filter(|r| self.takes(r) && r.fits(self.action) && (self.guesses_too || !guess(r))).count()
        } else {
            self.counts.ready + if self.guesses_too { self.counts.guessed } else { 0 }
        };
        let on = n > 0 && !self.held_up() && !self.is_busy(Lane::Match) && !self.is_busy(Lane::Plan);
        let verb = match self.action {
            Action::Move => "Rename",
            Action::Copy => "Copy",
            Action::Info => "Save info for",
            _ => "Link",
        };
        let c = &self.counts;
        let left = if self.narrowed() { 0 } else { c.ticked.saturating_sub(c.ready + c.guessed + c.right + c.done) };
        let on = on && (self.action != Action::Info || self.st.metadata != Mode::None);
        // Nothing to do is no number.
        let text = if n == 0 { format!("{verb} files") } else { format!("{verb} {}", files(n)) };
        (text, on, left)
    }

    /// Which files the main button takes, where that isn't plain from the ticks.
    fn reach(&mut self, ui: &mut Ui) {
        if self.sel.len() > 1 {
            let text = format!("Only the {} selected", thousands(self.sel.len()));
            wmr_ui::widgets::check(ui, &mut self.only_sel, text).on_hover_text("Otherwise every ticked file is used");
        }
        if self.tab == Tab::Rename {
            let free = !self.held_up();
            let langs: Vec<String> = self.st.subtitle_languages.iter().map(|l| wmr_core::lang::name(l)).collect();
            let tip = if langs.is_empty() { "Choose languages in Preferences first".to_owned() } else { format!("{}: found and saved right after the names, where a match is sure. The others wait for you on the Subtitles page", langs.join(", ")) };
            let mut hit = ui.add_enabled_ui(free && !langs.is_empty(), |ui| wmr_ui::widgets::check(ui, &mut self.st.also_subtitles, "Subtitles too").on_hover_text(&tip).on_disabled_hover_text(&tip).changed()).inner;
            let fit = self.chapters_fit();
            let tip = if fit { "Intros, credits and chapters are saved inside the .wittyinfo file, where a list surely fits" } else { "Chapters are kept inside a .wittyinfo file: choose “Save info for WittyMediaServer” or “Both” first" };
            hit |= ui.add_enabled_ui(free && fit, |ui| wmr_ui::widgets::check(ui, &mut self.st.also_chapters, "Chapters too").on_hover_text(tip).on_disabled_hover_text(tip).changed()).inner;
            if hit {
                self.changed();
            }
        }
        if self.tab == Tab::Rename && self.counts.guessed > 0 {
            let text = format!("Guesses too ({})", thousands(self.counts.guessed));
            wmr_ui::widgets::check(ui, &mut self.guesses_too, text).on_hover_text("Names made only from the old file name, without searching online. They may be wrong");
        }
    }

    fn rename_bar(&mut self, ui: &mut Ui) {
        let go = std::mem::take(&mut self.go_now);
        let k = colors(ui);
        let (name, on, left) = self.rename_words();
        if self.laid == Shape::Workbench {
            self.save_line(ui);
            ui.horizontal(|ui| {
                ui.colored_label(k.dim, "Names for");
                self.style_pick(ui);
                self.folder(ui, false);
                self.action_pick(ui);
                self.pauses(ui);
            });
            ui.horizontal(|ui| {
                ui.set_min_height(30.0);
                self.details(ui);
                self.format_tick(ui);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if primary(ui, &name, on).on_disabled_hover_text("Search online first, or tick “Guesses too”").clicked() || (go && on) {
                        self.rename();
                    }
                    self.reach(ui);
                    if left > 0 {
                        cut(ui, RichText::new(format!("{} ticked but held back", thousands(left))).size(11.5).color(k.warn));
                    }
                });
            });
            return;
        }
        // One large button at the end, with what it will take under it.
        let wide = self.laid == Shape::Wide;
        if wide {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                self.save_line(ui);
            });
        } else {
            self.save_line(ui);
        }
        let mut under = Vec::new();
        if left > 0 {
            under.push(format!("{} held back", thousands(left)));
        }
        if self.wait.as_secs() > 0 {
            under.push(format!("{} of pauses", took(self.wait)));
        }
        under.push(crate::keys::written(ui.ctx(), egui::Modifiers::COMMAND, Key::Enter));
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), if wide { 60.0 } else { 42.0 }), Sense::hover());
        let b = if wide { 210.0 } else { 186.0 };
        let mut button = r;
        button.set_left(r.right() - b);
        if App::big_button(ui, button, &name, &under.join(" · "), on, if wide { 0 } else { 6 }) || (go && on) {
            self.rename();
        }
        let mut rest = r;
        rest.set_right(r.right() - b - 8.0);
        if wide {
            ui.painter().line_segment([r.left_top(), r.right_top()], egui::Stroke::new(1.0, k.line));
            rest = rest.shrink2(vec2(8.0, 3.0));
        }
        let mut ui = ui.new_child(egui::UiBuilder::new().id_salt("job-parts").max_rect(rest));
        ui.set_clip_rect(rest.expand(2.0).intersect(ui.clip_rect()));
        if wide {
            ui.horizontal(|ui| {
                ui.colored_label(k.dim, "Names for");
                self.style_pick(ui);
                self.folder(ui, false);
                self.action_pick(ui);
            });
            ui.horizontal(|ui| {
                self.details(ui);
                self.format_tick(ui);
                self.reach(ui);
            });
            return;
        }
        // Under a name there is room only for what is chosen most: the rest is in the preferences.
        // A folder's own name takes more room than "The same folder".
        let room = rest.width() - if self.st.output.trim().is_empty() { 0.0 } else { 70.0 };
        let (short, tight, least) = (room < 1060.0, room < 900.0, room < 800.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 2.0);
            let part = |ui: &mut Ui, name: &str, add: &mut dyn FnMut(&mut Ui)| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(name).size(11.0).color(k.dim));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        add(ui);
                    });
                });
            };
            part(ui, "Names for", &mut |ui| self.style_pick(ui));
            part(ui, "Into", &mut |ui| self.folder_pick(ui, false, if least { 15 } else { 22 }));
            if !least {
                part(ui, "How", &mut |ui| self.action_pick(ui));
            }
            if !least {
                part(ui, "Keep", &mut |ui| self.format_tick(ui));
            }
            part(ui, "Save info for", &mut |ui| {
                self.save_for(ui, if short { 130.0 } else { 200.0 });
                if tight {
                    // Stays open while more than one is ticked.
                    let m = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                    let r = egui::containers::menu::MenuButton::new("More").config(m).ui(ui, |ui| {
                        self.details_ticks(ui);
                        if least {
                            ui.separator();
                            self.format_tick(ui);
                            self.action_pick(ui);
                        }
                    });
                    named(&r.0, "More to save");
                } else {
                    self.details_ticks(ui);
                }
            });
        });
    }

    pub fn many(&self) -> usize {
        if self.narrowed() { self.sel.len() } else { self.counts.ticked }
    }

    fn chapters_bar(&mut self, ui: &mut Ui) {
        let go = std::mem::take(&mut self.go_now);
        let k = colors(ui);
        let (n, free) = (self.many(), !self.held_up());
        ui.horizontal(|ui| {
            ui.colored_label(k.dim, "Save chapters");
            wmr_ui::widgets::check(ui, &mut self.into.0, "Inside the .wittyinfo file").on_hover_text("Chapters and the parts to skip, for WittyMediaServer. The video isn't touched");
            wmr_ui::widgets::check(ui, &mut self.into.1, "In the video itself").on_hover_text("For every other player. The video is copied into a new file with the chapters, which then takes its place");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let on = free && n > 0;
                let can = on && (self.into.0 || self.into.1);
                let text = if self.into.1 { format!("Find and replace {} videos…", thousands(n)) } else { format!("Find and save for {}", files(n)) };
                if primary(ui, &text, can).on_hover_text("Saves only lists that are known to fit this copy. Others wait for you").clicked() || (go && can) {
                    if self.into.1 {
                        self.sure = true;
                    } else {
                        let list = self.chosen();
                        self.start(Lane::Chapters);
                        self.work.find_chapters(list, self.st.clone(), Some(self.into));
                    }
                }
                if ui.add_enabled(on, egui::Button::new("Search first").min_size(vec2(0.0, 26.0))).clicked() {
                    let list = self.chosen();
                    self.start(Lane::Chapters);
                    self.work.find_chapters(list, self.st.clone(), None);
                }
                self.reach(ui);
            });
        });
        self.save_line(ui);
    }

    fn convert_bar(&mut self, ui: &mut Ui) {
        let go = std::mem::take(&mut self.go_now);
        let k = colors(ui);
        let (n, free) = (self.many(), !self.held_up());
        ui.horizontal(|ui| {
            let engine = |e| if e == Engine::FFmpeg { "FFmpeg" } else { "HandBrake" };
            let now = self.presets.get(self.preset).map_or(String::new(), |p| format!("{}: {}", engine(p.engine), p.name));
            let r = egui::ComboBox::from_id_salt("preset").width(250.0).height(420.0).selected_text(now).show_ui(ui, |ui| {
                let mut last = String::new();
                for (i, p) in self.presets.iter().enumerate() {
                    let g = format!("{} · {}", engine(p.engine), p.group);
                    if g != last {
                        ui.label(RichText::new(&g).font(bold(11.0)).color(k.accent_text));
                        last = g;
                    }
                    ui.selectable_value(&mut self.preset, i, &p.name).on_hover_text(&p.about);
                }
            });
            named(&r.response, "Preset");
            if ui.button("Import…").on_hover_text("A preset file saved in HandBrake").clicked()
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
            self.folder(ui, true);
            if let Some(p) = self.presets.get(self.preset) {
                cut(ui, RichText::new(&p.about).size(11.5).color(k.dim));
            }
        });
        ui.horizontal(|ui| {
            ui.set_min_height(30.0);
            self.details(ui);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // One that waits has to be settled first, or its file would be forgotten.
                let waits = self.counts.held > 0 && self.rows.iter().any(|r| r.held.is_some() && self.takes(r));
                let can = free && n > 0 && self.preset < self.presets.len() && !waits;
                if primary(ui, &format!("Convert {}", files(n)), can).on_hover_text("Makes new files. The old ones stay").on_disabled_hover_text(if waits { "First say what becomes of the files that are held back" } else { "Nothing to convert, or something else is running" }).clicked() || (go && can) {
                    self.look_inside(true);
                }
                if ui.add_enabled(free && n > 0, egui::Button::new("Extract parts…").min_size(vec2(0.0, 26.0))).on_hover_text("Subtitles, chapters, covers, fonts, sound tracks and tags, saved as files. Nothing is converted").clicked() {
                    self.look_inside(false);
                }
                self.reach(ui);
                if ui.available_width() > 90.0 {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.separator();
                        self.saved_words(ui);
                    });
                }
            });
        });
    }

    pub fn empty(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let h = ui.available_height();
        ui.vertical_centered(|ui| {
            ui.add_space((h * 0.5 - 90.0).max(10.0));
            let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
            logo(ui.painter(), r);
            ui.add_space(6.0);
            ui.label(RichText::new("Drop files or folders here").font(bold(17.0)));
            ui.colored_label(k.dim, "Films, series, anime, music, ROMs, disc images, YouTube downloads, books");
            ui.colored_label(k.faint, "Nothing is renamed until you have seen the new names and pressed Rename");
        });
    }

    pub fn history(&mut self, ui: &mut Ui) {
        let go = std::mem::take(&mut self.go_now);
        let k = colors(ui);
        let mut undo = None;
        egui::Frame::new().fill(k.tile).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let r = ui.add(edit(&mut self.past_find).hint_text("Find an old or new name").desired_width(260.0));
                if std::mem::take(&mut self.focus_find) {
                    r.request_focus();
                }
                if r.changed() {
                    self.ask_past();
                }
                ui.colored_label(k.dim, format!("{} renamed so far", files(self.past_all.max(0) as usize)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let n = self.past_sel.as_ref().map_or(0, |b| self.past.iter().filter(|p| p.batch == *b && !p.undone).count());
                    let text = if n == 0 { "Undo a rename".to_owned() } else { format!("Undo: old names for {}", files(n)) };
                    if primary(ui, &text, n > 0 && !self.held_up()).on_hover_text("All that were renamed together").clicked() || (go && n > 0 && !self.held_up()) {
                        undo = self.past_sel.clone();
                    }
                    if ui.add(egui::Button::new("Import a folder…").min_size(vec2(0.0, 26.0))).on_hover_text("Adds what a folder's .wittymediarenamer file knows").clicked()
                        && let Some(d) = rfd::FileDialog::new().pick_folder()
                    {
                        self.start(Lane::History);
                        self.work.import(vec![d]);
                    }
                });
            });
        }).mark("past-top");
        wmr_ui::tour::put(ui.ctx(), "past", ui.available_rect_before_wrap());
        if !self.st.keep_history {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                note(ui, "The history is turned off, so new renames aren't added here.");
            });
        }
        if self.past.is_empty() {
            ui.add_space(14.0);
            ui.vertical_centered(|ui| ui.colored_label(k.faint, if self.past_find.is_empty() { "Everything you rename is listed here. Select it and press Undo to get the old names back" } else { "Nothing with those words" }));
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut area = ScrollArea::vertical().id_salt("past").auto_shrink([false, false]);
        if std::mem::take(&mut self.follow) && let Some(n) = self.past_sel.as_ref().and_then(|b| self.past.iter().position(|p| p.batch == *b)) {
            area = area.vertical_scroll_offset((n as f32 - 3.0).max(0.0) * 22.0);
        }
        area.show_rows(ui, 22.0, self.past.len(), |ui, range| {
            for i in range {
                let p = &self.past[i];
                let first = i == 0 || self.past[i - 1].batch != p.batch;
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
                let on = self.past_sel.as_ref() == Some(&p.batch);
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, on, format!("{} became {}", p.from, p.to)));
                if on || resp.hovered() {
                    ui.painter().rect_filled(r, 0.0, if on { k.accent.gamma_multiply(0.2) } else { k.hover });
                }
                if first && i > 0 {
                    ui.painter().line_segment([r.left_top(), r.right_top()], egui::Stroke::new(1.0, k.line));
                }
                let name = |s: &str| s.rsplit(['/', '\\']).next().unwrap_or(s).to_owned();
                let half = (r.width() - 150.0 - 90.0) / 2.0;
                let put = |x: f32, w: f32, s: &str, c| {
                    let mut j = egui::text::LayoutJob::simple_singleline(s.to_owned(), font(12.0), c);
                    j.wrap = egui::text::TextWrapping::truncate_at_width(w - 10.0);
                    let g = ui.painter().layout_job(j);
                    ui.painter().galley(egui::pos2(r.left() + x, r.center().y - g.size().y / 2.0), g, c);
                };
                if first {
                    put(10.0, 140.0, &p.when.replace('T', " ").chars().take(16).collect::<String>(), k.dim);
                }
                put(150.0, half, &name(&p.from), k.dim);
                put(150.0 + half, half, &name(&p.to), if p.undone { k.faint } else { k.text });
                if p.undone {
                    icon(ui.painter(), egui::Rect::from_center_size(egui::pos2(r.right() - 80.0, r.center().y), vec2(11.0, 11.0)), Icon::Back, k.faint);
                    put(r.width() - 68.0, 68.0, "Put back", k.faint);
                }
                if resp.on_hover_text(format!("{}\n→ {}", p.from, p.to)).clicked() {
                    self.past_sel = Some(p.batch.clone());
                }
            }
        });
        if let Some(b) = undo {
            self.undo(b);
        }
    }
}
