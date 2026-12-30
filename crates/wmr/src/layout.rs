//! How the window is arranged: the bar with the pages, the line with filters, the list, the panel and the foot. The three
//! layouts differ only in where a file's issues and details open.

use std::collections::BTreeMap;
use std::path::PathBuf;

use eframe::egui::{self, Align, CentralPanel, Color32, CornerRadius, CursorIcon, Frame, Layout, Margin, Panel, Rect, RichText, Role, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use wmr_core::model::Kind;
use wmr_core::settings::Layout as Arrange;
use wmr_ui::theme::{Colors, Icon, bold, colors, font};
use wmr_ui::tour::Mark;
use wmr_ui::widgets::{icon_button, segmented};

use crate::app::{App, Filter, Row, Sort, Tab};
use crate::bars::{files, thousands};
use crate::subs_page::State;

/// What the files can be narrowed down by, with how many there are of each.
#[derive(Default)]
pub struct Facets {
    pub kinds: BTreeMap<Kind, usize>,
    pub places: Vec<(PathBuf, usize)>,
}

/// What the files of the other pages can be narrowed down to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Only {
    /// Subtitles that were found and fit.
    Ready,
    Check,
    Has,
    Missing,
    /// A conversion makes it smaller.
    Shrinks,
    Small,
    Review,
}

impl Only {
    pub fn fits(self, r: &Row) -> bool {
        let slot = |f: fn(&State) -> bool| r.slots.iter().any(|s| f(&s.state));
        let saves = r.est.as_ref().and_then(|e| e.as_ref().ok()).map(|s| s.saves());
        match self {
            Only::Ready => r.slots.iter().any(|s| s.take && matches!(s.state, State::Got(_))),
            Only::Check => r.slots.iter().any(crate::subs_page::Slot::waits),
            Only::Has => slot(|s| matches!(s, State::Has(_) | State::Saved(_))),
            Only::Missing => slot(|s| matches!(s, State::Missing(_))),
            Only::Shrinks => saves.is_some_and(|s| s >= 2.5),
            Only::Small => saves.is_some_and(|s| s < 2.5),
            Only::Review => r.held.is_some(),
        }
    }
}

/// What stands before the words of a filter.
#[derive(Clone, Copy)]
pub enum Spot {
    None,
    Full(Color32),
    Ring(Color32),
}

fn bar(fill: Color32, x: i8, y: i8) -> Frame {
    Frame::new().fill(fill).inner_margin(Margin::symmetric(x, y))
}

/// A filter: its words, a bold number, and a line under the one that is on.
pub fn filter(ui: &mut Ui, name: &str, n: usize, spot: Spot, on: bool, tight: bool) -> bool {
    let k = colors(ui);
    let c = if on { k.text } else { k.dim };
    let a = ui.painter().layout_no_wrap(name.to_owned(), font(12.0), c);
    let b = ui.painter().layout_no_wrap(thousands(n), bold(12.0), k.text);
    let left = if matches!(spot, Spot::None) { 0.0 } else { 12.0 };
    let gap = if tight { 5.0 } else { 7.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(left + a.size().x + b.size().x + 4.0 + gap * 2.0, 28.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(Role::RadioButton, true, on, format!("{name} {}", thousands(n))));
    let p = ui.painter();
    if !on && (resp.hovered() || resp.has_focus()) {
        p.rect_filled(r.shrink2(vec2(0.0, 3.0)), CornerRadius::same(4), k.raised);
    }
    if on {
        p.rect_filled(Rect::from_min_max(pos2(r.left() + gap, r.bottom() - 2.0), pos2(r.right() - gap, r.bottom())), 0.0, k.text);
    }
    let (x, y) = (r.left() + gap, r.center().y);
    let at = pos2(x + 3.5, y);
    match spot {
        Spot::None => {}
        Spot::Full(c) => drop(p.circle_filled(at, 3.5, c)),
        Spot::Ring(c) => (0..6).for_each(|n| {
            // A dashed ring: not sure yet.
            let turn = |t: f32| at + 3.5 * egui::Vec2::angled(t * std::f32::consts::TAU / 6.0);
            p.line_segment([turn(n as f32), turn(n as f32 + 0.55)], Stroke::new(1.3, c));
        }),
    }
    let w = a.size().x;
    p.galley(pos2(x + left, y - a.size().y / 2.0), a, c);
    p.galley(pos2(x + left + w + 4.0, y - b.size().y / 2.0), b, c);
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

impl App {
    pub fn facets(&self) -> Facets {
        let mut out = Facets::default();
        self.rows.iter().for_each(|r| *out.kinds.entry(r.item.info.kind).or_default() += 1);
        // The folders just below the one they all share.
        let mut top: Option<PathBuf> = None;
        for r in &self.rows {
            let dir = r.item.path.parent().unwrap_or(&r.item.path);
            match &mut top {
                None => top = Some(dir.to_path_buf()),
                Some(t) => while !dir.starts_with(&*t) && t.pop() {},
            }
        }
        let Some(top) = top else { return out };
        let mut all: BTreeMap<PathBuf, usize> = BTreeMap::new();
        for r in &self.rows {
            let rest = r.item.path.strip_prefix(&top).unwrap_or(&r.item.path);
            let mut c = rest.components();
            if let (Some(first), Some(_)) = (c.next(), c.next()) {
                *all.entry(top.join(first)).or_default() += 1;
            }
        }
        out.places = all.into_iter().collect();
        out.places.sort_by_key(|p| std::cmp::Reverse(p.1));
        out.places.truncate(12);
        out
    }

    /// Everything between the edges of the window.
    pub fn arrange(&mut self, ui: &mut Ui) {
        if self.laid != self.st.layout {
            self.laid = self.st.layout;
            self.follow = true;
            self.sift();
        }
        // The panel always has a file to show.
        if self.cursor.is_none() && self.sel.is_empty() && !self.view.is_empty() {
            self.pick(0, false, false);
            self.groups.on_title = None;
        }
        let k = colors(ui);
        let all = ui.max_rect();
        ui.painter().rect_filled(all, 0.0, k.bg);
        Panel::top("top").frame(bar(k.bg, 10, 0)).resizable(false).exact_size(34.0).show(ui, |ui| self.top(ui)).mark("pages");
        if self.starts() {
            CentralPanel::no_frame().show(ui, |ui| if self.learn { self.learn_page(ui) } else { self.start_page(ui) }).mark("tools");
            return;
        }
        match self.tab {
            Tab::Prefs => {
                let asks = CentralPanel::no_frame().frame(bar(k.bg, 16, 8)).show(ui, |ui| self.prefs.show(ui, &mut self.st, &mut self.page)).mark("prefs").inner;
                return self.answer(asks);
            }
            Tab::History => return drop(CentralPanel::no_frame().show(ui, |ui| self.history(ui))),
            Tab::Auto => return self.auto_page(ui),
            Tab::Tools => return self.tools_page(ui),
            _ => {}
        }
        let small = all.width() < 1000.0;
        if self.review.is_some() {
            Panel::top("filters").frame(bar(k.hover, 12, 0)).resizable(false).exact_size(28.0).show(ui, |ui| self.review_line(ui));
            CentralPanel::no_frame().show(ui, |ui| self.review_page(ui)).mark("list");
            return;
        }
        if self.report.as_ref().is_some_and(|r| r.tab == self.tab) {
            Panel::top("banner").frame(bar(k.bg, 12, 0)).resizable(false).exact_size(40.0).show(ui, |ui| self.banner(ui)).mark("guide");
        }
        if self.tab == Tab::Convert {
            Panel::top("wants").frame(bar(k.bg, 12, 0)).resizable(false).exact_size(38.0).show(ui, |ui| self.convert_line(ui, small)).mark("wants");
        }
        Panel::top("filters").frame(bar(k.hover, 5, 0)).resizable(false).exact_size(28.0).show(ui, |ui| self.filter_line(ui, small)).mark("tools");
        Panel::bottom("foot").frame(bar(k.hover, 12, 0)).resizable(false).exact_size(if small { 42.0 } else { 44.0 }).show(ui, |ui| self.foot(ui)).mark("do");
        if self.st.layout == Arrange::Left {
            Panel::left("titles").frame(bar(k.hover, 6, 6)).resizable(true).default_size(if small { 220.0 } else { 300.0 }).size_range(170.0..=460.0).show(ui, |ui| self.titles_list(ui)).mark("titles");
        }
        if self.groups.more && self.st.layout != Arrange::Row {
            Panel::right("panel").frame(bar(k.hover, 12, 10)).resizable(true).default_size(if small { 300.0 } else { 348.0 }).size_range(280.0..=560.0).show(ui, |ui| self.side(ui)).mark("details");
        }
        if self.st.layout == Arrange::Left && self.groups.only.is_some() {
            Panel::top("title").frame(bar(k.bg, 12, 8)).resizable(false).show_separator_line(false).show(ui, |ui| self.title_head(ui));
        } else if self.tab == Tab::Rename && self.st.comfortable && self.rows.len() <= 30 && !small && self.report.is_none() {
            Panel::top("few").frame(bar(k.bg, 14, 12)).resizable(false).show_separator_line(false).show(ui, |ui| self.few_head(ui));
        }
        CentralPanel::no_frame().show(ui, |ui| self.list(ui)).mark("list");
    }

    /// With only a few files there is room to say how things stand.
    fn few_head(&self, ui: &mut Ui) {
        let k = colors(ui);
        let c = &self.counts;
        let asks = c.look + c.clash;
        let ready = c.ready + if self.guesses_too { c.guessed } else { 0 };
        let mut s = match (ready, c.all) {
            (0, _) if c.unasked > 0 => format!("{} added. Look up the titles next.", files(c.all)),
            (0, _) => format!("None of your {} can be renamed yet.", files(c.all)),
            (n, a) if n == a => format!("Your {} {} ready to rename.", files(a), if a == 1 { "is" } else { "are" }),
            (n, a) => format!("{n} of your {} {} ready to rename.", files(a), if n == 1 { "is" } else { "are" }),
        };
        if c.done == c.all {
            s = format!("Your {} {} the right name now.", files(c.all), if c.all == 1 { "has" } else { "have" });
        }
        if asks > 0 {
            s += &format!(" {asks} need{} your answer.", if asks == 1 { "s" } else { "" });
        }
        ui.label(RichText::new(s).font(bold(22.0)).color(k.text));
        ui.label(RichText::new("Check the new names below. Nothing changes until you click Rename, and you can always undo it.").size(13.0).color(k.dim));
    }

    /// The line with what there is, how many of each, and how the list looks.
    fn filter_line(&mut self, ui: &mut Ui, small: bool) {
        let k = colors(ui);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.spacing_mut().interact_size.y = 20.0;
            ui.spacing_mut().button_padding.y = 1.0;
            self.find_box(ui, if small { 96.0 } else { 236.0 });
            if small {
                // One menu for what has no room.
                let stay = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                let (r, _) = egui::containers::menu::MenuButton::new("View").config(stay).ui(ui, |ui| {
                    self.rows_pick(ui);
                    ui.separator();
                    self.kinds(ui);
                    ui.separator();
                    self.columns(ui);
                });
                r.on_hover_text("Row height, types and order");
            } else {
                self.sort_menu(ui);
                self.kind_menu(ui);
                self.rows_pick(ui);
            }
            if self.tab == Tab::Subtitles {
                self.wants_pick(ui);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = if small { 2.0 } else { 4.0 };
                ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
                if self.listed() == Tab::Rename { self.states(ui, &k, small) } else { self.sorts(ui, &k, small) }
            });
        });
    }

    fn states(&mut self, ui: &mut Ui, k: &Colors, small: bool) {
        let c = &self.counts;
        let all = [
            (Filter::All, "All", c.all, Spot::None),
            (Filter::Go, "Ready", c.go, Spot::Full(k.good)),
            (Filter::Guess, "Guessed", c.guess, Spot::Ring(k.dim)),
            (Filter::Look, if small { "Needs answer" } else { "Needs your answer" }, c.look, Spot::Full(k.warn)),
            (Filter::Right, "Already correct", c.right, Spot::Full(k.faint)),
            (Filter::Clash, "Name conflict", c.clash, Spot::Full(k.bad)),
            (Filter::Rest, "Remaining", if c.done > 0 { c.all - c.done } else { 0 }, Spot::None),
            (Filter::Done, "Renamed", c.done, Spot::Full(k.good)),
        ];
        for (f, name, n, spot) in all {
            // One with nothing in it only takes room.
            if (n > 0 || f == Filter::All || self.filter == f) && filter(ui, name, n, spot, self.filter == f, small) {
                (self.filter, self.dirty) = (f, true);
                if f == Filter::All {
                    self.groups.only = None;
                }
            }
        }
    }

    fn sorts(&mut self, ui: &mut Ui, k: &Colors, small: bool) {
        let count = |o: Only| self.rows.iter().filter(|r| o.fits(r)).count();
        let all: Vec<(Only, &str, usize, Spot)> = match self.tab {
            Tab::Subtitles => vec![
                (Only::Ready, "Found", count(Only::Ready), Spot::Full(k.good)),
                (Only::Check, "Needs checking", count(Only::Check), Spot::Full(k.warn)),
                (Only::Has, "Already have", count(Only::Has), Spot::Full(k.faint)),
                (Only::Missing, "Not found", count(Only::Missing), Spot::Ring(k.dim)),
            ],
            Tab::Convert => vec![
                (Only::Shrinks, "Can shrink", count(Only::Shrinks), Spot::Full(k.good)),
                (Only::Small, "Already small", count(Only::Small), Spot::Full(k.faint)),
                (Only::Review, "Needs review", count(Only::Review), Spot::Full(k.warn)),
            ],
            _ => Vec::new(),
        };
        if filter(ui, "All", self.counts.all, Spot::None, self.part_only.is_none(), small) {
            (self.part_only, self.dirty) = (None, true);
        }
        for (o, name, n, spot) in all {
            if (n > 0 || self.part_only == Some(o)) && filter(ui, name, n, spot, self.part_only == Some(o), small) {
                (self.part_only, self.dirty) = (Some(o), true);
            }
        }
    }

    fn rows_pick(&mut self, ui: &mut Ui) {
        if segmented(ui, &mut self.st.comfortable, &[(false, "Compact", "As many files as possible"), (true, "Comfortable", "Posters and larger names")]) {
            self.follow = true;
            self.changed();
        }
    }

    /// A quiet menu in the line.
    fn quiet_menu(ui: &mut Ui, name: String, tip: &str, add: impl FnOnce(&mut Ui)) {
        let k = colors(ui);
        let g = ui.painter().layout_no_wrap(name.clone(), font(12.0), k.dim);
        let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 22.0, 20.0), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(Role::Button, true, &name));
        let c = if resp.hovered() || resp.has_focus() { k.text } else { k.dim };
        ui.painter().galley_with_override_text_color(pos2(r.left() + 4.0, r.center().y - g.size().y / 2.0), g, c);
        wmr_ui::theme::icon(ui.painter(), Rect::from_center_size(pos2(r.right() - 9.0, r.center().y), vec2(7.0, 7.0)), Icon::Open, c);
        if resp.has_focus() {
            ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0, k.edge), StrokeKind::Inside);
        }
        egui::Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(add);
        resp.on_hover_text(tip);
    }

    fn sort_menu(&mut self, ui: &mut Ui) {
        let by = match self.sort.0 {
            Sort::Added => "date added",
            Sort::Name => "current name",
            Sort::New => "new name",
            Sort::Title => "title",
            Sort::Year => "year",
            Sort::Number => "number",
            Sort::Episode => "episode",
            Sort::Cut => "removed text",
            Sort::Stand => "issues",
            Sort::Kind => "type",
            Sort::Size => "size",
        };
        App::quiet_menu(ui, format!("Sort: {by}"), "The order of the list, and what each line shows", |ui| self.columns(ui));
    }

    fn kind_menu(&mut self, ui: &mut Ui) {
        if self.facets.kinds.len() < 2 && self.facets.places.len() < 2 && self.kind_only.is_none() && self.from_only.is_none() {
            return;
        }
        let place = self.from_only.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        let name = match (self.kind_only, place) {
            (Some(k), None) => k.label().to_owned(),
            (None, Some(p)) => p,
            (Some(k), Some(p)) => format!("{} in {p}", k.label()),
            _ => "All types".into(),
        };
        App::quiet_menu(ui, name.chars().take(26).collect(), "Show only one type or folder", |ui| self.kinds(ui));
    }

    /// The types and folders the list can be narrowed down to.
    fn kinds(&mut self, ui: &mut Ui) {
        ui.set_min_width(190.0);
        let was = (self.kind_only, self.from_only.clone());
        ui.radio_value(&mut self.kind_only, None, "All types");
        for (kind, n) in &self.facets.kinds {
            ui.radio_value(&mut self.kind_only, Some(*kind), format!("{}  {}", kind.label(), thousands(*n)));
        }
        if self.facets.places.len() > 1 {
            ui.separator();
            ui.radio_value(&mut self.from_only, None, "All folders");
            for (p, n) in &self.facets.places {
                let name = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy();
                ui.radio_value(&mut self.from_only, Some(p.clone()), format!("{name}  {}", thousands(*n))).on_hover_text(p.display().to_string());
            }
        }
        self.dirty |= was != (self.kind_only, self.from_only.clone());
    }

    /// Over the list of the page for converting: what is wanted, and what that means.
    fn convert_line(&mut self, ui: &mut Ui, small: bool) {
        let k = colors(ui);
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            self.aims(ui);
            let now = self.presets.get(self.preset).map(|p| (p.name.clone(), p.about.clone()));
            let own = crate::saves::WANTS.iter().find(|w| now.as_ref().is_some_and(|n| n.0 == w.0)).map(|w| w.2.to_owned());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("More options").on_hover_text("Every preset, the folder, and what is saved with the new files").clicked() {
                    self.sheet = true;
                }
                if !small && let Some((name, about)) = now {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        wmr_ui::widgets::cut(ui, RichText::new(own.unwrap_or(name)).size(12.5).color(k.dim)).on_hover_text(about);
                    });
                }
            });
        });
    }

    fn review_line(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let (n, waits) = self.review_left();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_button(ui, Icon::Cross, "Back to the list").clicked() {
                self.review = None;
            }
            if ui.available_width() > 620.0 {
                ui.label(RichText::new("1 to 5 choose · Enter apply and continue · S skip · Esc back").size(11.5).color(k.faint));
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.label(RichText::new(format!("{n} question{} left", if n == 1 { "" } else { "s" })).font(bold(12.5)).color(k.text));
                ui.label(RichText::new(if waits == 1 { "1 file is waiting for your answer".to_owned() } else { format!("{} are waiting for your answers", files(waits)) }).size(12.0).color(k.dim));
            });
        });
    }

    /// The size of what is selected, added up again only when that changes.
    pub fn weight(&mut self) -> u64 {
        let now = (self.sel.len(), self.cursor, self.rows.len());
        if self.weighed.0 != now {
            self.weighed = (now, self.sel.iter().filter_map(|i| self.at(*i)).map(|i| self.rows[i].item.size).sum());
        }
        self.weighed.1
    }

    /// What is running, with a way to stop it, and what went wrong.
    pub fn lanes(&mut self, ui: &mut Ui, w: f32) {
        self.problem_button(ui, w > 0.0);
        for (l, s, f) in self.running() {
            ui.allocate_ui_with_layout(vec2(if w > 0.0 { w + 32.0 } else { 26.0 }, 24.0), Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                match f {
                    None => drop(ui.spinner()),
                    Some(f) => {
                        let name = if w > 0.0 { "Stop".to_owned() } else { format!("Stop: {s}") };
                        if icon_button(ui, Icon::Cross, &name).clicked() {
                            self.work.stop(l);
                            if let Some(r) = &mut self.run {
                                r.stopped = true;
                            }
                        }
                        if w > 0.0 {
                            wmr_ui::widgets::progress(ui, f, &s, w);
                        }
                    }
                }
            });
        }
    }
}
