//! The bars around the list, the empty window, and the history.

use eframe::egui::{self, Align, Key, Layout, RichText, ScrollArea, Sense, Ui, vec2};
use wmr_core::metadata::Mode;
use wmr_core::model::Kind;
use wmr_core::rename::Action;
use wmr_ui::theme::{Icon, bold, colors, font, icon};
use wmr_ui::tour::Mark;
use wmr_ui::widgets::{edit, named, cut, icon_button, icon_text, note};

use crate::app::{App, Tab};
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
        if press(ui, Icon::Net, "Add from a server").on_hover_text("Files on another computer or a NAS: SMB, NFS, SFTP, FTP or WebDAV").clicked() {
            self.network.open = true;
        }
    }

    /// What the next files are. Hardly ever needed, so it says that it is worked out without being asked.
    pub fn hint_pick(&mut self, ui: &mut Ui) {
        let label = self.hint.map_or("New files: detect kind".to_owned(), |k| format!("New files: {}", k.label()));
        self.hint_box(ui, &label);
    }

    pub fn hint_box(&mut self, ui: &mut Ui, label: &str) {
        let r = egui::ComboBox::from_id_salt("hint").width(96.0).height(420.0).selected_text(label).show_ui(ui, |ui| {
            ui.set_min_width(250.0);
            ui.selectable_value(&mut self.hint, None, RichText::new("Detect it for me").font(bold(13.0)));
            note(ui, "Works it out from each file's name. Best for almost everything.");
            ui.separator();
            note(ui, "Or say it yourself, if it guesses wrong. All files you add next are then taken for:");
            for x in Kind::ALL {
                ui.selectable_value(&mut self.hint, Some(x), x.label());
            }
        }).response.on_hover_text("What the files are that you add next");
        named(&r, "What the files are that you add next");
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

    /// The choice of details, the same on every job.
    pub fn details(&mut self, ui: &mut Ui) {
        ui.colored_label(colors(ui).dim, "Info saved as");
        self.save_for(ui, 200.0);
        self.details_ticks(ui);
    }

    fn details_ticks(&mut self, ui: &mut Ui) {
        ui.add_enabled_ui(self.st.metadata != Mode::None, |ui| {
            if wmr_ui::widgets::check(ui, &mut self.st.story, "Info").on_hover_text("The story, cast, genres, ratings and so on").changed() {
                self.changed();
            }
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

    pub fn folder(&mut self, ui: &mut Ui, convert: bool) {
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
        if wmr_pages::naming::preset_pick(ui, &mut self.st, 150.0, "Names for") {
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
        let was = self.action;
        let r = egui::ComboBox::from_id_salt("action").width(110.0).selected_text(self.action.label()).show_ui(ui, |ui| {
            for a in Action::ALL {
                ui.selectable_value(&mut self.action, a, a.label());
            }
        });
        named(&r.response, "What to do");
        if was != self.action {
            self.plan();
        }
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
    pub fn reach(&mut self, ui: &mut Ui) {
        if self.sel.len() > 1 {
            let text = format!("Only the {} selected", thousands(self.sel.len()));
            wmr_ui::widgets::check(ui, &mut self.only_sel, text).on_hover_text("Otherwise every ticked file is used");
        }
        if self.tab == Tab::Rename && self.counts.guessed > 0 {
            let text = format!("Guesses too ({})", thousands(self.counts.guessed));
            wmr_ui::widgets::check(ui, &mut self.guesses_too, text).on_hover_text("Names made only from the old file name, without searching online. They may be wrong");
        }
    }

    /// What the same press gets besides the names.
    fn also(&mut self, ui: &mut Ui) {
        let free = !self.held_up();
        let langs: Vec<String> = self.st.subtitle_languages.iter().map(|l| wmr_core::lang::name(l)).collect();
        let tip = if langs.is_empty() { "Choose languages in Preferences first".to_owned() } else { format!("{}: found and saved right after the names, where a match is sure. The others wait for you on the Subtitles page", langs.join(", ")) };
        let mut hit = ui.add_enabled_ui(free && !langs.is_empty(), |ui| wmr_ui::widgets::check(ui, &mut self.st.also_subtitles, "Subtitles too").on_hover_text(&tip).on_disabled_hover_text(&tip).changed()).inner;
        let fit = self.chapters_fit();
        let tip = if fit { "Intros, credits and chapters are saved inside the .wittyinfo file, where a list surely fits" } else { "Chapters are kept inside a .wittyinfo file: choose “One file” or “Both together” under “Info saved as” first" };
        hit |= ui.add_enabled_ui(free && fit, |ui| wmr_ui::widgets::check(ui, &mut self.st.also_chapters, "Chapters too").on_hover_text(tip).on_disabled_hover_text(tip).changed()).inner;
        if hit {
            self.changed();
        }
    }

    /// What will be done as a sentence whose parts can be changed, and the one button that does it.
    fn rename_bar(&mut self, ui: &mut Ui) {
        let go = std::mem::take(&mut self.go_now);
        let k = colors(ui);
        let (name, on, left) = self.rename_words();
        self.save_line(ui);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let wide = ui.available_width();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let g = RichText::new(&name).font(bold(16.0)).color(if on { egui::Color32::WHITE } else { k.dim });
                let b = egui::Button::new(g).fill(if on { k.accent } else { k.line }).stroke(egui::Stroke::NONE).corner_radius(8).min_size(vec2(180.0, 48.0));
                let tip = if self.counts.guessed > 0 && !self.guesses_too { "Search online first, or tick “Guesses too”" } else { "Nothing ticked has a new name" };
                let r = ui.add_enabled(on, b).on_disabled_hover_text(tip);
                if r.on_hover_text(crate::keys::written(ui.ctx(), egui::Modifiers::COMMAND, Key::Enter)).clicked() || (go && on) {
                    self.rename();
                }
                ui.add_space(6.0);
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.horizontal(|ui| {
                        self.action_pick(ui);
                        if self.action != Action::Info {
                            ui.colored_label(k.dim, "named for");
                            self.style_pick(ui);
                            ui.colored_label(k.dim, "into");
                            self.folder_pick(ui, false, if wide < 1000.0 { 12 } else { 24 });
                        }
                        if wide >= 1080.0 {
                            ui.colored_label(k.dim, "info saved as");
                            self.save_for(ui, 170.0);
                        }
                    });
                    ui.horizontal(|ui| {
                        self.also(ui);
                        self.reach(ui);
                        // Stays open while more than one is ticked.
                        let m = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                        egui::containers::menu::MenuButton::new("More…").config(m).ui(ui, |ui| {
                            if wide < 1080.0 {
                                ui.label("Info saved as");
                                self.save_for(ui, 200.0);
                            }
                            self.details_ticks(ui);
                            self.format_tick(ui);
                        });
                        self.pauses(ui);
                        if left > 0 {
                            let t = if left == 1 { "1 file needs you first".to_owned() } else { format!("{} files need you first", thousands(left)) };
                            cut(ui, RichText::new(t).size(12.0).color(k.warn));
                        }
                    });
                });
            });
        });
    }

    pub fn many(&self) -> usize {
        if self.narrowed() { self.sel.len() } else { self.counts.ticked }
    }

    fn chapters_bar(&mut self, ui: &mut Ui) {
        let (n, free) = (self.many(), !self.held_up());
        let on = free && n > 0;
        let can = on && (self.into.0 || self.into.1);
        let text = match (n, self.into.1) {
            (0, _) => "Find chapters".into(),
            (n, true) => format!("Find and replace {} videos…", thousands(n)),
            (n, _) => format!("Find and save for {}", files(n)),
        };
        self.save_line(ui);
        ui.add_space(6.0);
        let why = if on { "Choose where to save them first" } else { "Nothing is ticked, or something else is running" };
        let hit = self.act_bar(ui, &text, can, why, |a, ui| {
            ui.horizontal(|ui| {
                ui.colored_label(colors(ui).dim, "Save them");
                wmr_ui::widgets::check(ui, &mut a.into.0, "Inside the .wittyinfo file").on_hover_text("Chapters and the parts to skip, for WittyMediaServer. The video isn't touched");
                wmr_ui::widgets::check(ui, &mut a.into.1, "In the video itself").on_hover_text("For every other player. The video is copied into a new file with the chapters, which then takes its place");
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(on, egui::Button::new("Search first")).on_hover_text("Shows what there is. Nothing is saved").clicked() {
                    let list = a.chosen();
                    a.start(Lane::Chapters);
                    a.work.find_chapters(list, a.st.clone(), None);
                }
                a.reach(ui);
            });
        });
        if hit && self.into.1 {
            self.sure = true;
        } else if hit {
            let list = self.chosen();
            self.start(Lane::Chapters);
            self.work.find_chapters(list, self.st.clone(), Some(self.into));
        }
    }

    /// What was done, day by day, the newest first.
    pub fn history(&mut self, ui: &mut Ui) {
        let go = std::mem::take(&mut self.go_now);
        let k = colors(ui);
        let free = !self.held_up();
        let mut undo = if go && free { self.past_sel.clone().filter(|b| self.past.iter().any(|p| p.batch == *b && !p.undone)) } else { None };
        let none = self.past.is_empty() && self.deeds.is_empty();
        if none && self.past_find.is_empty() {
            let r = ui.available_rect_before_wrap();
            wmr_ui::tour::put(ui.ctx(), "past", r);
            wmr_ui::tour::put(ui.ctx(), "past-top", r);
            return crate::calm::page(ui, "past-none", |ui| {
                crate::calm::heading(ui, "Nothing done yet", if self.st.keep_history { "Everything you rename is written down here, day by day. One press on Undo brings the old names back." } else { "The history is turned off, so new renames aren't added here. Preferences turns it on." });
                if crate::calm::quiet_big(ui, "Bring in old names from another folder…").on_hover_text("Adds what a folder's .wittymediarenamer file knows").clicked() {
                    self.past_import();
                }
            });
        }
        egui::Frame::new().inner_margin(egui::Margin::symmetric(24, 12)).show(ui, |ui| {
            let small = crate::calm::short(ui);
            ui.label(RichText::new("What was done").font(bold(if small { 22.0 } else { 28.0 })));
            let off = if self.st.keep_history { "" } else { " The history is turned off, so new renames aren't added." };
            ui.label(RichText::new(format!("{} renamed so far.{off}", files(self.past_all.max(0) as usize))).size(14.0).color(k.dim));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let r = ui.add(edit(&mut self.past_find).hint_text("Find an old or new name").desired_width(260.0));
                if std::mem::take(&mut self.focus_find) {
                    r.request_focus();
                }
                if r.changed() {
                    self.ask_past();
                }
                if ui.button("Bring in old names from another folder…").on_hover_text("Adds what a folder's .wittymediarenamer file knows").clicked() {
                    self.past_import();
                }
            });
        }).mark("past-top");
        wmr_ui::tour::put(ui.ctx(), "past", ui.available_rect_before_wrap());
        if none {
            return crate::calm::page(ui, "past-unknown", |ui| crate::calm::heading(ui, "Nothing with those words", ""));
        }
        let lines = self.diary();
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut area = ScrollArea::vertical().id_salt("past").auto_shrink([false, false]);
        if std::mem::take(&mut self.follow) && let Some(n) = lines.iter().position(|l| matches!(l, Past::Batch(i, _) if self.past_sel.as_ref() == Some(&self.past[*i].batch))) {
            area = area.vertical_scroll_offset((n as f32 - 2.0).max(0.0) * PAST);
        }
        area.show_rows(ui, PAST, lines.len(), |ui, range| {
            for l in &lines[range] {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), PAST), Sense::click());
                let r = r.shrink2(vec2(24.0, 0.0));
                let put = |x: f32, w: f32, s: &str, f, c| {
                    let mut j = egui::text::LayoutJob::simple_singleline(s.to_owned(), f, c);
                    j.wrap = egui::text::TextWrapping::truncate_at_width(w.max(10.0));
                    let g = ui.painter().layout_job(j);
                    ui.painter().galley(egui::pos2(r.left() + x, r.center().y - g.size().y / 2.0), g, c);
                };
                let name = |s: &str| s.rsplit(['/', '\\']).next().unwrap_or(s).to_owned();
                match l {
                    Past::Day(d) => put(0.0, r.width(), d, bold(16.0), k.text),
                    Past::Batch(at, n) => {
                        let p = &self.past[*at];
                        let on = self.past_sel.as_ref() == Some(&p.batch);
                        ui.painter().rect_filled(r.shrink2(vec2(0.0, 1.0)), 7.0, if on { k.accent.gamma_multiply(0.25) } else if resp.hovered() { k.line } else { k.raised });
                        put(12.0, 60.0, &hour(&p.when), font(13.0), k.dim);
                        let what = did(p, *n);
                        put(70.0, r.width() - 190.0, &what, bold(14.0), if p.undone { k.dim } else { k.text });
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, on, &what));
                        let b = egui::Rect::from_min_size(egui::pos2(r.right() - 88.0, r.top() + 4.0), vec2(80.0, PAST - 8.0));
                        if p.undone {
                            icon(ui.painter(), egui::Rect::from_center_size(b.left_center() + vec2(12.0, 0.0), vec2(11.0, 11.0)), Icon::Back, k.dim);
                            put(b.left() - r.left() + 24.0, 60.0, "Undone", font(13.0), k.dim);
                        } else {
                            let u = ui.new_child(egui::UiBuilder::new().id_salt(("undo", &p.batch)).max_rect(b)).add_enabled_ui(free, |ui| ui.add_sized(b.size(), egui::Button::new("Undo").fill(k.line))).inner;
                            if u.on_hover_text(format!("The old names come back for {}", files(*n))).clicked() {
                                undo = Some(p.batch.clone());
                            }
                        }
                        if resp.clicked() {
                            self.past_sel = if on { None } else { Some(p.batch.clone()) };
                        }
                    }
                    Past::File(at) => {
                        let p = &self.past[*at];
                        let half = (r.width() - 70.0) / 2.0;
                        put(70.0, half - 12.0, &name(&p.from), font(13.0), k.dim);
                        put(70.0 + half, half, &name(&p.to), font(13.0), if p.undone { k.dim } else { k.text });
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, format!("{} became {}", p.from, p.to)));
                        resp.on_hover_text(format!("Was: {}\nNow: {}", p.from, p.to));
                    }
                    Past::More(at, n) => {
                        put(70.0, r.width() - 70.0, &format!("and {}: show them", files(*n)), font(13.0), k.accent_text);
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Show all files"));
                        if resp.clicked() {
                            self.past_sel = Some(self.past[*at].batch.clone());
                        }
                    }
                    Past::Deed(at) => {
                        let d = &self.deeds[*at];
                        ui.painter().rect_filled(r.shrink2(vec2(0.0, 1.0)), 7.0, k.raised);
                        put(12.0, 60.0, &hour(&d.when), font(13.0), k.dim);
                        let head = ui.painter().layout_no_wrap(d.what.clone(), bold(14.0), k.text);
                        let w = head.size().x;
                        ui.painter().galley(egui::pos2(r.left() + 70.0, r.center().y - head.size().y / 2.0), head, k.text);
                        put(82.0 + w, r.width() - w - 94.0, &crate::guide::several(&d.files), font(13.0), k.dim);
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, &d.what));
                        resp.on_hover_text(d.files.iter().take(20).cloned().collect::<Vec<_>>().join("\n"));
                    }
                }
            }
        });
        if let Some(b) = undo {
            self.undo(b);
        }
    }

    fn past_import(&mut self) {
        if let Some(d) = rfd::FileDialog::new().pick_folder() {
            self.start(Lane::History);
            self.work.import(vec![d]);
        }
    }

    /// The lines of the diary: days, what was done on each, and the files of what is chosen or short.
    fn diary(&self) -> Vec<Past> {
        let mut out = Vec::new();
        let mut last = String::new();
        let day = |out: &mut Vec<Past>, last: &mut String, when: &str| {
            let d = day_of(when);
            if d != *last {
                out.push(Past::Day(d.clone()));
                *last = d;
            }
        };
        let mut deeds = self.deeds.iter().enumerate().peekable();
        let mut at = 0;
        while at < self.past.len() || deeds.peek().is_some() {
            let p = self.past.get(at);
            if let Some((n, d)) = deeds.next_if(|(_, d)| p.is_none_or(|p| d.when > p.when)) {
                day(&mut out, &mut last, &d.when);
                out.push(Past::Deed(n));
                continue;
            }
            let Some(p) = p else { break };
            let n = self.past[at..].iter().take_while(|x| x.batch == p.batch).count();
            day(&mut out, &mut last, &p.when);
            out.push(Past::Batch(at, n));
            let shown = if n <= 4 || self.past_sel.as_ref() == Some(&p.batch) || !self.past_find.is_empty() { n } else { 3 };
            out.extend((at..at + shown).map(Past::File));
            if shown < n {
                out.push(Past::More(at, n - shown));
            }
            at += n;
        }
        out
    }
}

const PAST: f32 = 34.0;

/// A line of the history. The numbers are places in the list of renames or of other deeds.
enum Past {
    Day(String),
    Batch(usize, usize),
    File(usize),
    More(usize, usize),
    Deed(usize),
}

fn did(p: &wmr_core::record::Row, n: usize) -> String {
    let aside = p.to.contains("set-aside");
    let what = match p.action {
        _ if aside => return format!("Packed: {} moved away", files(n)),
        Action::Move => "Renamed",
        Action::Copy => "Copied",
        Action::Info => "Info saved for",
        _ => "Linked",
    };
    format!("{what} {}", files(n))
}

fn local(when: &str) -> Option<jiff::ZonedDateTime> {
    Some(when.parse::<jiff::Timestamp>().ok()?.to_zoned_datetime(jiff::tz::TimeZone::system()))
}

fn hour(when: &str) -> String {
    local(when).map_or_else(|| when.get(11..16).unwrap_or("").to_owned(), |z| z.strftime("%H:%M").to_string())
}

fn day_of(when: &str) -> String {
    let Some(d) = local(when).map(|z| z.date()) else { return when.chars().take(10).collect() };
    let now = jiff::ZonedDateTime::now().date();
    match () {
        () if d == now => "Today".into(),
        () if now.yesterday().is_ok_and(|y| y == d) => "Yesterday".into(),
        () => d.strftime("%A, %-d %B %Y").to_string(),
    }
}
