//! The panel at the right: what the selected file is, and what can be changed about it.

use std::sync::Arc;

use eframe::egui::{self, Align, Key, Layout, RichText, ScrollArea, Ui, vec2};
use wmr_core::chars::Way;
use wmr_core::job;
use wmr_core::model::Kind;
use wmr_core::vet;
use wmr_ui::theme::{Colors, Icon, bold, colors, font, icon};
use wmr_ui::widgets::{edit, named, badge, cut, icon_button, note, primary, segmented};

use crate::app::{App, Stand, Tab};
use crate::work::Lane;

/// What is open in the details of a file.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Part {
    Play,
    /// The title is written into.
    Fields,
    /// The number is.
    Number,
    Search,
    Orders,
}

/// A heading between the parts of the panel.
fn head(ui: &mut Ui, s: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(s.to_uppercase()).size(10.5).color(colors(ui).faint));
}

/// A name at the left and what it is at the right.
fn line<R>(ui: &mut Ui, label: &str, k: &Colors, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.allocate_ui_with_layout(vec2(84.0, 24.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(84.0);
            ui.label(RichText::new(label).size(12.0).color(k.dim));
        });
        add(ui)
    })
    .inner
}

impl App {
    /// Issues and details of the file at hand, in the panel at the right.
    pub fn side(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        // What is in it doesn't say how wide the panel is.
        let all = ui.available_rect_before_wrap();
        ui.allocate_rect(all, egui::Sense::hover());
        let mut ui = ui.new_child(egui::UiBuilder::new().id_salt("side").max_rect(all));
        ui.set_clip_rect(all.expand2(vec2(6.0, 0.0)).intersect(ui.clip_rect()));
        let ui = &mut ui;
        let Some(i) = self.current() else {
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                self.groups.more &= !icon_button(ui, Icon::Cross, "Close").clicked();
                ui.with_layout(Layout::left_to_right(Align::Min), |ui| note(ui, "Select a file to see its issues and details"));
            });
            return;
        };
        self.side_head(ui, i, true, &k);
        ui.separator();
        ScrollArea::vertical().id_salt(("side", self.tab as u8)).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            self.side_issues(ui, i, &k);
            self.side_rest(ui, i, &k);
            ui.add_space(10.0);
        });
    }

    /// The same under a line of the list, side by side where there is room.
    pub fn details_wide(&mut self, ui: &mut Ui, i: usize, k: &Colors) {
        ui.spacing_mut().item_spacing.y = 5.0;
        self.side_head(ui, i, false, k);
        let wide = ui.available_width();
        if wide < 720.0 {
            self.side_issues(ui, i, k);
            return self.side_rest(ui, i, k);
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 20.0;
            let left = ((wide - 20.0) * 0.5).min(560.0);
            for n in 0..2 {
                ui.allocate_ui_with_layout(vec2(left, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(left);
                    if n == 0 { self.side_issues(ui, i, k) } else { self.side_rest(ui, i, k) }
                });
            }
        });
    }

    /// What it is: its poster, its new name and its current one.
    fn side_head(&mut self, ui: &mut Ui, i: usize, panel: bool, k: &Colors) {
        let whole = self.groups.on_title.is_some() && self.groups.on_title == self.cursor && self.sel.len() > 1;
        let many = self.sel.len();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if panel {
                let square = matches!(self.rows[i].item.info.kind, Kind::Music | Kind::Audiobook);
                let (r, _) = ui.allocate_exact_size(vec2(44.0, if square { 44.0 } else { 66.0 }), egui::Sense::hover());
                self.cover(ui, r, i);
            }
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if icon_button(ui, Icon::Cross, "Close").on_hover_text("D").clicked() {
                    self.show_details(false);
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    let r = &self.rows[i];
                    let (a, b) = if whole {
                        (crate::table::title_of(r).to_owned(), format!("{}, {}", crate::bars::files(many), wmr_panes::network::size(self.weight())))
                    } else if self.listed() != Tab::Rename {
                        (r.item.name(), wmr_panes::network::size(r.item.size))
                    } else {
                        (if r.shown.is_empty() { "No new name yet".to_owned() } else { crate::groups::last(&r.shown).to_owned() }, r.name.clone())
                    };
                    ui.add(egui::Label::new(RichText::new(&a).font(bold(13.5)).color(k.text)).wrap());
                    ui.add(egui::Label::new(RichText::new(&b).font(egui::FontId::monospace(11.0)).color(k.dim)).wrap());
                    if !whole && many > 1 {
                        note(ui, &format!("{many} files are highlighted. Changes to the title, year and season apply to all of them."));
                    }
                });
            });
        });
    }

    /// The film where it plays, and what is wrong or not sure.
    fn side_issues(&mut self, ui: &mut Ui, i: usize, k: &Colors) {
        if self.film_in_list(i) {
            self.film_in_sight(ui, i);
        }
        match self.tab {
            Tab::Convert => return self.side_held(ui, i, k),
            Tab::Subtitles | Tab::Chapters => return self.side_job(ui, i, k),
            _ => {}
        }
        self.fixed_card(ui, i);
        match self.issue(i) {
            Some(q) => {
                head(ui, "Issues (1)");
                self.issue_card(ui, i, &q);
                // All that was odd about it, where there is more than one thing.
                for d in self.rows[i].doubts.iter().skip(1).take(6).filter(|_| q.what == crate::issues::What::Odd) {
                    note(ui, &if d.value.is_empty() { d.what.clone() } else { format!("{}: {}", d.what, d.value) });
                }
            }
            None => {
                head(ui, "Issues");
                note(ui, &match self.rows[i].stand() {
                    Stand::Done | Stand::Right | Stand::Left | Stand::Looking => format!("{}.", self.rows[i].says().trim_end_matches('.')),
                    _ => "No issues found.".to_owned(),
                });
            }
        }
        self.side_makers(ui, i);
    }

    /// What it was matched with, what is used in the name, and everything else that can be changed.
    fn side_rest(&mut self, ui: &mut Ui, i: usize, k: &Colors) {
        let now = self.part(i);
        let film = self.is_film(i);
        let mut go = None;
        if self.listed() != Tab::Rename {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if film && !self.film_in_list(i) && ui.button("Play").clicked() {
                    self.play_in_list();
                } else if self.film_in_list(i) && ui.button("Close the player").clicked() {
                    self.close_film();
                }
                if self.tab == Tab::Convert && ui.add_enabled(!self.held_up(), egui::Button::new("Extract tracks…")).clicked() {
                    self.look_inside(false);
                }
            });
            return;
        }
        head(ui, "Match");
        let item = self.rows[i].item.clone();
        let kind = item.info.kind.label();
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if film {
                    let on = self.film_in_list(i);
                    if ui.button(if on { "Close the player" } else { "Play" }).clicked() {
                        if on { self.close_film() } else { self.play_in_list() }
                    }
                } else if !wmr_core::netfs::is_remote(&item.path) && ui.button("Open file").on_hover_text("In the program your computer uses for it").clicked() {
                    crate::app::open(&item.path);
                }
                let on = now == Some(Part::Search);
                if ui.add(egui::Button::new(if item.found.is_some() { "Change match" } else { "Find a match" }).selected(on)).clicked() {
                    go = Some((Part::Search, !on));
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let (a, b) = match &item.found {
                        Some(f) => (crate::issues::titled(f), format!("{kind} · found on {}", f.source.label())),
                        None => ("Not matched".to_owned(), format!("{kind} · read from the file name")),
                    };
                    cut(ui, RichText::new(&a).font(bold(12.5)).color(k.text)).on_hover_text(&a);
                    cut(ui, RichText::new(&b).size(12.0).color(k.dim)).on_hover_text(&b);
                });
            });
        });
        if now == Some(Part::Search) {
            self.side_found(ui, i, k);
        } else if let Some(f) = &item.found && ui.available_width() > 300.0 {
            self.story(ui, f);
        }
        head(ui, "Details used in the name");
        self.side_fields(ui, i, k);
        if self.has_orders(i) {
            let f = item.found.as_ref().map(job::show_key).unwrap_or_default();
            let n = self.numbering.get(&f).cloned().unwrap_or_default();
            let name = self.orders.get(&f).and_then(|o| o.iter().find(|o| o.key == n.to).or(o.first())).map_or(String::new(), |o| o.label.clone());
            let on = now == Some(Part::Orders);
            line(ui, "Numbering", k, |ui| {
                if ui.add(egui::Button::new(format!("{name}…")).selected(on).truncate()).on_hover_text("The order of the episodes: as aired, on DVD, or as shown in another country").clicked() {
                    go = Some((Part::Orders, !on));
                }
            });
            if on {
                self.side_orders(ui, i, k);
                if self.sel.len() > 1 {
                    self.side_gives(ui, k);
                }
            }
        }
        head(ui, "More");
        self.side_more(ui, i, k);
        if let Some(Ok(to)) = &self.rows[i].to && let Some(d) = to.parent() {
            head(ui, "Destination");
            let s = d.display().to_string();
            ui.add(egui::Label::new(RichText::new(s).font(egui::FontId::monospace(11.0)).color(k.dim)).wrap());
        }
        if !self.rows[i].shown.is_empty() && self.rows[i].stand() != Stand::Right {
            egui::CollapsingHeader::new("How the new name is made").id_salt("pieces").show(ui, |ui| {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 118.0), egui::Sense::hover());
                self.names(ui, r, i, k);
            });
        }
        if let Some((p, on)) = go {
            if on { self.open_part(p) } else { self.groups.part = None }
        }
    }

    /// Names in other languages, what is inside, and its symbols.
    fn side_more(&mut self, ui: &mut Ui, i: usize, k: &Colors) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            if self.sel.len() == 1 {
                let n = App::count_names(&self.rows[i].item);
                let text = if n == 0 { "Titles in other languages…".to_owned() } else { format!("Titles in other languages… ({n})") };
                if ui.button(text).on_hover_text("Also what each service calls it, and networks and studios with their logos").clicked() {
                    self.open_names(i);
                }
            }
            if ui.add_enabled(!self.held_up(), egui::Button::new("Extract tracks…")).on_hover_text("Subtitles, chapters, covers, fonts, sound tracks and tags that are inside, saved as files").clicked() {
                self.look_inside(false);
            }
            if self.rows[i].stand() == Stand::Done && self.st.metadata != wmr_core::metadata::Mode::None && self.rows[i].lacks.is_none() && ui.add_enabled(!self.is_busy(Lane::Other), egui::Button::new("Save info again")).clicked() {
                self.info_again(i);
            }
        });
        self.side_chars(ui, i, k);
    }

    fn part(&self, i: usize) -> Option<Part> {
        self.groups.part.filter(|p| p.0 == self.rows[i].id).map(|p| p.1)
    }

    /// Opens something in the details of the current file.
    pub fn open_part(&mut self, p: Part) {
        let Some(i) = self.current() else { return };
        self.show_details(true);
        self.groups.part = Some((self.rows[i].id, p));
        use crate::splice::Go;
        // What is meant is written into at once.
        self.focus_title = p == Part::Fields;
        self.splice.go = match p {
            Part::Number => Some(Go::Number),
            Part::Search => Some(Go::Search),
            _ => None,
        };
        self.follow = true;
    }

    /// Plays the current file, or stops for a moment.
    pub fn play_in_list(&mut self) {
        let Some(i) = self.current() else { return };
        if !self.film_in_list(i) {
            self.open_part(Part::Play);
        }
        self.show_details(true);
        let path = self.film_path(i);
        self.preview.aim(&path, self.is_film(i));
        self.preview.toggle();
        self.groups.show_film = true;
    }

    fn close_film(&mut self) {
        self.preview.stop();
        self.preview.show_words(None);
        (self.groups.part, self.see_new, self.watch) = (None, None, None);
    }

    pub fn film_in_list(&self, i: usize) -> bool {
        let id = self.rows[i].id;
        self.part(i) == Some(Part::Play) || self.see_new == Some(id) || self.watch.as_ref().is_some_and(|w| w.id == id)
    }

    fn film_in_sight(&mut self, ui: &mut Ui, i: usize) {
        let r = ui.scope(|ui| self.side_film(ui, i)).response.rect;
        if std::mem::take(&mut self.groups.show_film) {
            ui.scroll_to_rect(r, None);
        }
    }

    fn is_film(&self, i: usize) -> bool {
        matches!(self.rows[i].item.info.kind, Kind::Movie | Kind::Episode | Kind::Anime | Kind::MusicVideo | Kind::Creator | Kind::Other)
            && wmr_core::detect::VIDEO.contains(&wmr_core::text::ext_of(&self.film_path(i).to_string_lossy()).as_str())
    }

    pub fn side_film(&mut self, ui: &mut Ui, i: usize) {
        let id = self.rows[i].id;
        let path = self.film_path(i);
        let video = self.is_film(i);
        if !matches!(self.tab, Tab::Subtitles | Tab::Tools) && self.watch.take().is_some() {
            self.preview.show_words(None);
        }
        let asks = self.preview.show(ui, &path, video);
        self.preview_asks(id, asks);
    }

    /// Saves what goes with a renamed file once more.
    pub fn info_again(&mut self, i: usize) {
        if self.is_busy(Lane::Other) {
            return;
        }
        let (id, it) = (self.rows[i].id, self.rows[i].item.clone());
        let orders = it.found.as_ref().and_then(|f| self.orders.get(&job::show_key(f))).cloned().unwrap_or_default();
        self.start(Lane::Other);
        self.work.details_again(id, it, self.st.clone(), orders);
    }

    pub fn side_job(&mut self, ui: &mut Ui, i: usize, k: &Colors) {
        if self.tab == Tab::Chapters { self.side_chapters(ui, i, k) } else { self.side_subs(ui, i, k) }
    }

    /// Whether there is more than its number to say about an episode.
    pub fn has_orders(&self, i: usize) -> bool {
        self.rows[i].item.found.as_ref().filter(|f| f.kind.is_series()).is_some_and(|f| self.orders.get(&job::show_key(f)).is_some_and(|o| !o.is_empty()))
    }

    /// What is typed about a file begins with what is known.
    fn fill_form(&mut self, i: usize) {
        let r = &self.rows[i];
        let info = &r.item.info;
        if self.form.of != Some(r.id) {
            self.form = crate::app::Form {
                of: Some(r.id),
                title: info.title.clone(),
                year: info.year.map(|y| y.to_string()).unwrap_or_default(),
                season: info.season.map(|y| y.to_string()).unwrap_or_default(),
                episode: if info.episodes.is_empty() { info.absolute.map(|a| a.to_string()).unwrap_or_default() } else { info.episodes.iter().map(u32::to_string).collect::<Vec<_>>().join("-") },
                name: info.episode_title.clone(),
                search: r.item.read.title.clone(),
            };
        }
    }

    pub fn side_fields(&mut self, ui: &mut Ui, i: usize, k: &Colors) {
        let many = self.sel.len();
        self.fill_form(i);
        let was = self.rows[i].item.info.kind;
        let series = was.is_series();
        let mut kind = was;
        let mut hit = [false; 5];
        let focus = std::mem::take(&mut self.focus_title);
        let number = self.splice.go.take_if(|g| *g == crate::splice::Go::Number).is_some();
        let f = &mut self.form;
        line(ui, "Title", k, |ui| {
            let r = ui.add(edit(&mut f.title).desired_width(f32::INFINITY));
            named(&r, "Title");
            if focus {
                r.request_focus();
            }
            hit[0] = r.changed();
        });
        line(ui, "Year", k, |ui| {
            let r = ui.add(edit(&mut f.year).desired_width(f32::INFINITY));
            named(&r, "Year");
            hit[1] = r.changed();
        });
        if series {
            line(ui, "Season", k, |ui| {
                let r = ui.add(edit(&mut f.season).desired_width(f32::INFINITY));
                named(&r, "Season");
                hit[2] = r.changed();
            });
        }
        if series && many == 1 {
            line(ui, "Episode", k, |ui| {
                let r = ui.add(edit(&mut f.episode).desired_width(f32::INFINITY)).on_hover_text("5, or 5-6 for two in one file");
                named(&r, "Episode");
                if number {
                    r.request_focus();
                }
                hit[3] = r.changed();
            });
            line(ui, "Episode title", k, |ui| {
                let r = ui.add(edit(&mut f.name).desired_width(f32::INFINITY));
                named(&r, "Episode's title");
                hit[4] = r.changed();
            });
        }
        if hit.contains(&true) {
            let nums: Vec<u32> = f.episode.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).collect();
            let eps: Vec<u32> = match nums[..] {
                [a, b] if a < b && b - a < 50 => (a..=b).collect(),
                _ => nums,
            };
            let (title, year, season, name) = (f.title.trim().to_owned(), f.year.trim().parse().ok(), f.season.trim().parse().ok(), f.name.trim().to_owned());
            let ids = self.sel.clone();
            for r in self.rows.iter_mut().filter(|r| ids.contains(&r.id)) {
                // What a person typed is no guess.
                (r.why, r.ok) = (None, true);
                let it = r.edit();
                it.problem.clear();
                for n in [&mut it.info, &mut it.read] {
                    if hit[0] { n.title.clone_from(&title) }
                    if hit[1] { n.year = year }
                    if hit[2] { n.season = season }
                    if hit[3] { n.episodes.clone_from(&eps) }
                }
                if hit[4] { it.info.episode_title.clone_from(&name) }
            }
            // The title, day and details of the episode follow its number.
            if hit[2] || hit[3] {
                let one = many == 1;
                for r in self.rows.iter_mut().filter(|r| ids.contains(&r.id)) {
                    let Some(key) = r.item.found.as_ref().map(job::show_key) else { continue };
                    let Some(orders) = self.orders.get(&key) else { continue };
                    job::corrected(r.edit(), orders, &self.numbering.get(&key).cloned().unwrap_or_default());
                    if one {
                        f.name.clone_from(&r.item.info.episode_title);
                    }
                }
            }
            self.plan();
        }
        line(ui, "Type", k, |ui| {
            let r = egui::ComboBox::from_id_salt("kind").width(150.0).selected_text(kind.label()).show_ui(ui, |ui| {
                for x in Kind::ALL {
                    ui.selectable_value(&mut kind, x, x.label());
                }
            });
            named(&r.response, "Type");
        });
        if kind != was {
            self.set_kind(kind);
        }
    }

    fn side_chars(&mut self, ui: &mut Ui, i: usize, k: &Colors) {
        let odd = self.rows[i].odd.clone();
        if odd.is_empty() {
            return;
        }
        let mut now = self.rows[i].item.chars.clone();
        let mut way = now.as_ref().map(|c| c.way);
        let mut hit = false;
        line(ui, "Symbols", k, |ui| {
            let all = [
                (None, "Default", "What is chosen for all files"),
                (Some(Way::Plain), "Plain", Way::Plain.about()),
                (Some(Way::LookAlike), "Look-alike", Way::LookAlike.about()),
                (Some(Way::Keep), "Keep", Way::Keep.about()),
            ];
            hit = segmented(ui, &mut way, &all);
        });
        if hit {
            now = way.map(|w| {
                let mut c = now.unwrap_or_default();
                c.way = w;
                c
            });
        }
        line(ui, "Instead", k, |ui| {
            for c in &odd {
                ui.label(RichText::new(format!("{c} →")).monospace());
                let own = now.as_ref().and_then(|n| n.own.get(c)).cloned();
                let mut s = own.unwrap_or_default();
                let r = ui.add(edit(&mut s).hint_text("auto").desired_width(46.0).char_limit(4)).on_hover_text("Your own replacement, in this file's name only");
                if r.changed() {
                    let n = now.get_or_insert_with(|| self.st.chars.clone());
                    if s.is_empty() { n.own.remove(c) } else { n.own.insert(*c, s) };
                    hit = true;
                }
            }
        });
        if hit {
            let ids = self.sel.clone();
            for r in self.rows.iter_mut().filter(|r| ids.contains(&r.id)) {
                r.edit().chars = now.clone();
            }
            self.plan();
        }
    }

    pub fn side_orders(&mut self, ui: &mut Ui, i: usize, k: &Colors) {
        let Some(f) = self.rows[i].item.found.clone().filter(|f| f.kind.is_series()) else { return };
        let key = job::show_key(&f);
        let Some(orders) = self.orders.get(&key).cloned().filter(|o| !o.is_empty()) else { return };
        let mut n = self.numbering.get(&key).cloned().unwrap_or_default();
        let before = n.clone();
        head(ui, "Order of the episodes");
        let ep = self.rows[i].item.ep.as_ref().map(|e| e.id.clone());
        let w = ui.available_width();
        // Where there is little room the names of the orders come first.
        let sample = w > 250.0;
        let end = if sample { w } else { w + 52.0 };
        let (a, b, c) = (end - 146.0, end - 100.0, end - 56.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, 16.0), egui::Sense::hover());
        for (x, s) in [(a, "In files"), (b + 6.0, "Write"), (c, "This one")].into_iter().take(if sample { 3 } else { 2 }) {
            ui.painter().text(r.left_center() + vec2(x, 0.0), egui::Align2::LEFT_CENTER, s, font(12.0), k.faint);
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let known = |key: &str| if orders.iter().any(|o| o.key == *key) { key.to_owned() } else { orders[0].key.clone() };
        let (from, to) = (known(&n.from), known(&n.to));
        for o in orders.iter() {
            let name = if o.region.is_empty() { o.label.clone() } else { format!("{} ({})", o.label, o.region) };
            let (r, whole) = ui.allocate_exact_size(vec2(w, 20.0), egui::Sense::hover());
            if o.key == from || o.key == to {
                ui.painter().rect_filled(r, 3.0, k.accent.gamma_multiply(0.16));
            }
            let g = crate::table::text(ui, &name, font(12.0), k.text, a - 8.0);
            ui.painter().galley(r.left_center() + vec2(4.0, -g.size().y / 2.0), g, k.text);
            for (x, slot, now, what) in [(a + 18.0, &mut n.from, &from, "Files use"), (b + 20.0, &mut n.to, &to, "Name by")] {
                let at = r.left_center() + vec2(x, 0.0);
                let resp = ui.interact(egui::Rect::from_center_size(at, vec2(30.0, 20.0)), ui.scope_id().with(("order", what, &o.key)), egui::Sense::click());
                let on = o.key == *now;
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, format!("{what}: {name}")));
                let edge = if on || resp.hovered() || resp.has_focus() { k.accent } else { k.faint };
                ui.painter().circle_stroke(at, 5.5, egui::Stroke::new(1.2, edge));
                if on {
                    ui.painter().circle_filled(at, 3.0, k.accent);
                }
                let tip = if what == "Files use" { "The order your files are numbered in now" } else { "The order the new names follow" };
                if resp.on_hover_text(tip).clicked() {
                    slot.clone_from(&o.key);
                }
            }
            if let Some(e) = ep.as_ref().filter(|_| sample).and_then(|id| o.eps.iter().find(|e| e.id == *id)) {
                ui.painter().text(r.left_center() + vec2(c, 0.0), egui::Align2::LEFT_CENTER, format!("S{:02}E{:02}", e.season, e.number), egui::FontId::monospace(12.0), k.dim);
            }
            whole.on_hover_text(format!("{name}, {} episodes", o.eps.len()));
        }
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.horizontal(|ui| {
            if ui.button("Own order from a file…").on_hover_text("A CSV with season, episode, new season, new episode, title").clicked()
                && let Some(p) = rfd::FileDialog::new().add_filter("CSV", &["csv", "txt", "tsv"]).pick_file()
            {
                let name = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                let r = std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| wmr_core::lookup::own_order(&t, &name, &orders[0]));
                match r {
                    Ok(o) => {
                        n.to = o.key.clone();
                        let mut v = (*orders).clone();
                        v.retain(|x| x.key != o.key);
                        v.push(o);
                        self.orders.insert(key.clone(), Arc::new(v));
                    }
                    Err(e) => self.toast(e, false),
                }
            }
        });
        if n != before {
            self.numbering.insert(key.clone(), n);
            self.renumber(&key);
        }
    }

    pub fn side_found(&mut self, ui: &mut Ui, i: usize, _: &Colors) {
        self.fill_form(i);
                let free = !self.is_busy(Lane::Other) && !self.is_busy(Lane::Match) && !self.held_up();
        ui.horizontal(|ui| {
            let r = ui.add(edit(&mut self.form.search).hint_text("Title").desired_width(ui.available_width() - 66.0));
            if self.splice.go.take_if(|g| *g == crate::splice::Go::Search).is_some() {
                r.request_focus();
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let on = free && !self.form.search.trim().is_empty();
            if (ui.add_enabled(on, egui::Button::new("Search")).clicked() || (enter && on)) && let Some(r) = self.rows.get(i) {
                let (id, it) = (r.id, r.item.clone());
                self.start(Lane::Other);
                self.work.search(id, it, self.form.search.trim().to_owned(), self.st.clone());
            }
        });
        let pick = self.show_results(ui, i, free);
        if let Some(f) = pick {
            self.choose(i, f);
        }
    }

    /// Takes a title for a file, and for all of the same show or all that are selected.
    pub fn choose(&mut self, i: usize, f: wmr_core::lookup::Found) {
        self.choose_for(i, f, None);
    }

    /// The same, for just these files where they are named.
    pub fn choose_for(&mut self, i: usize, mut f: wmr_core::lookup::Found, only: Option<&[crate::work::Id]>) {
        let r = &self.rows[i];
        Arc::make_mut(&mut f.names).services = wmr_core::titles::services(&r.cands, &f);
        // For every file of that show, not only the one in sight; or for just those that are selected.
        let key = job::lookup_key(&r.item.read);
        let many = self.sel.len() > 1;
        let fits = |x: &crate::app::Row| match only {
            Some(ids) => ids.contains(&x.id),
            None if many => self.sel.contains(&x.id),
            None => x.id == r.id || (f.kind.is_series() && job::lookup_key(&x.item.read) == key),
        };
        let list: Vec<_> = self.rows.iter().filter(|x| fits(x)).map(|x| (x.id, x.item.clone())).collect();
        let n = self.numbering.get(&job::show_key(&f)).cloned().unwrap_or_default();
        self.groups.part = None;
        self.start(Lane::Other);
        self.work.choose(list, f, self.st.clone(), n);
    }

    /// Old numbers and what they become, for the first of the selected files.
    pub fn side_gives(&mut self, ui: &mut Ui, k: &Colors) {
        head(ui, "What that gives");
        let w = ui.available_width();
        ui.spacing_mut().item_spacing.y = 0.0;
        for i in self.sel.iter().take(12).filter_map(|id| self.at(*id)) {
            let r = &self.rows[i];
            let read = &r.item.read;
            let old = match (read.absolute, read.episodes.first()) {
                (Some(a), None) => format!("{a:03}"),
                (_, Some(e)) => read.season.map_or_else(|| format!("{e:03}"), |s| format!("S{s:02}E{e:02}")),
                _ => "–".into(),
            };
            let (new, name) = App::short(r);
            let (b, _) = ui.allocate_exact_size(vec2(w, 18.0), egui::Sense::hover());
            let mono = egui::FontId::monospace(12.0);
            let put = |x: f32, s: &str, f, c, room: f32| {
                let g = crate::table::text(ui, s, f, c, room);
                ui.painter().galley(b.left_center() + vec2(x, -g.size().y / 2.0), g, c);
            };
            put(2.0, &old, mono.clone(), k.dim, 46.0);
            icon(ui.painter(), egui::Rect::from_center_size(b.left_center() + vec2(56.0, 0.0), vec2(9.0, 9.0)), Icon::To, k.faint);
            put(68.0, &new, mono, k.accent, 56.0);
            put(122.0, &name, font(12.0), k.text, w - 124.0);
        }
        ui.spacing_mut().item_spacing.y = 4.0;
        if self.sel.len() > 12 {
            note(ui, &format!("and {} more", self.sel.len() - 12));
        }
    }

    fn side_chapters(&mut self, ui: &mut Ui, i: usize, k: &Colors) {
        head(ui, "Chapter lists");
        let r = &mut self.rows[i];
        if r.sets.is_empty() {
            note(ui, match &r.set_note {
                Some(Err(e)) => e,
                _ => "Click “Search first” to see what this file has, what lies beside it, and what is online.",
            });
            return;
        }
        for (n, (on, s)) in r.sets.iter_mut().enumerate() {
            let doubts = vet::chapters(s, None);
            ui.push_id(n, |ui| {
                ui.horizontal(|ui| {
                    wmr_ui::widgets::check(ui, on, "");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        badge(ui, s.fit.label(), if s.fit == wmr_core::chapters::Fit::Title { k.warn } else { k.good });
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let what = match (s.chapters(), s.segments()) {
                                (c, 0) => format!("{c} chapters"),
                                (0, p) => format!("{p} parts to skip"),
                                (c, p) => format!("{c} chapters, {p} parts"),
                            };
                            cut(ui, format!("{}: {what}", s.source)).on_hover_text(format!("{}\n{}", s.note, s.license));
                        });
                    });
                });
                for d in doubts.iter().take(3) {
                    ui.colored_label(k.warn, RichText::new(format!("Odd data: {}", d.what)).size(12.0));
                }
            });
        }
        let sets: Vec<_> = r.sets.iter().filter(|(on, _)| *on).map(|(_, s)| s.clone()).collect();
        let (id, path) = (r.id, r.item.path.clone());
        let merged = wmr_core::chapters::merge(&sets);
        head(ui, "What is saved");
        for (_, m) in merged.iter().take(200) {
            ui.horizontal(|ui| {
                let s = m.start.max(0.0) as i64;
                ui.label(RichText::new(format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)).monospace().color(k.dim));
                if !m.segment.is_empty() {
                    badge(ui, &m.segment, k.info);
                }
                cut(ui, &m.title);
            });
        }
        let on = !merged.is_empty() && !self.held_up() && (self.into.0 || self.into.1);
        if primary(ui, "Save for this file", on).clicked() {
            if self.into.1 {
                self.preview.stop();
            }
            self.start(Lane::Chapters);
            self.work.save_chapters(vec![(id, path, sets)], self.into.0, self.into.1, self.st.clone());
        }
    }
}
