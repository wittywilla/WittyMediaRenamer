//! How the window is arranged: three layouts over the same list, panels and keys.

use std::collections::BTreeMap;
use std::path::PathBuf;

use eframe::egui::{self, Align, CentralPanel, Color32, Frame, Layout, Margin, Panel, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use wmr_core::model::Kind;
use wmr_core::settings::Layout as Arrange;
use wmr_ui::theme::{Colors, Icon, bold, colors, font};
use wmr_ui::tour::Mark;
use wmr_ui::widgets::icon_button;

use crate::app::{App, Filter, Tab};
use crate::bars::thousands;

/// What the files can be narrowed down by, with how many there are of each.
#[derive(Default)]
pub struct Facets {
    pub kinds: BTreeMap<Kind, usize>,
    pub places: Vec<(PathBuf, usize)>,
}

/// The band at the foot, with the one button that does it all.
fn foot(k: &Colors) -> Frame {
    Frame::new().fill(k.raised).inner_margin(Margin::symmetric(12, 8))
}

fn bar(k: &Colors, x: i8, y: i8) -> Frame {
    Frame::new().fill(k.tile).inner_margin(Margin::symmetric(x, y))
}

/// A choice with a line under it when it is on.
fn chip(ui: &mut Ui, name: &str, n: usize, on: bool, tint: Option<Color32>) -> bool {
    let k = colors(ui);
    let c = tint.unwrap_or(if on { k.text } else { k.dim });
    let a = ui.painter().layout_no_wrap(name.to_owned(), if on { bold(12.0) } else { font(12.0) }, c);
    let b = ui.painter().layout_no_wrap(thousands(n), font(12.0), k.faint);
    let (r, resp) = ui.allocate_exact_size(vec2(a.size().x + b.size().x + 17.0, 26.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, format!("{name} {}", thousands(n))));
    let p = ui.painter();
    if resp.hovered() || resp.has_focus() {
        p.rect_filled(r, 0.0, k.hover);
    }
    if on {
        p.rect_filled(Rect::from_min_max(pos2(r.left(), r.bottom() - 2.0), r.max), 0.0, k.accent);
    }
    let y = r.center().y;
    let x = r.left() + 6.0;
    let (aw, ah, bh) = (a.size().x, a.size().y, b.size().y);
    p.galley(pos2(x, y - ah / 2.0), a, c);
    p.galley(pos2(x + aw + 5.0, y - bh / 2.0), b, k.faint);
    resp.clicked()
}

impl App {
    /// The states there are files in, for the choices above or beside the list.
    pub fn states(&self) -> Vec<(Filter, &'static str, usize)> {
        let c = &self.counts;
        let all = [
            (Filter::All, "All", c.all),
            (Filter::Go, "Matched", c.go),
            (Filter::Guess, "Guesses", c.guess),
            (Filter::Look, "Needs you", c.look),
            (Filter::Right, "Already correct", c.right),
            (Filter::Done, "Done", c.done),
        ];
        // They are about names: elsewhere they would be taken for that page's own.
        let named = self.listed() == Tab::Rename;
        // One with nothing in it only takes room.
        all.into_iter().filter(|(f, _, n)| *f == Filter::All || named && (*n > 0 || self.filter == *f)).collect()
    }

    pub fn facets(&self) -> Facets {
        let mut out = Facets::default();
        self.rows.iter().for_each(|r| *out.kinds.entry(r.item.info.kind).or_default() += 1);
        if self.st.layout != Arrange::Covers {
            return out;
        }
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
            self.from_only = None;
            self.follow = true;
            self.sift();
        }
        // These two show what a file is all the time, so there is always one.
        if self.cursor.is_none() && self.sel.is_empty() && !self.view.is_empty() {
            self.pick(0, false, false);
            self.groups.on_title = self.cursor;
        }
        if self.starts() {
            // The same in every layout.
            let k = colors(ui);
            Panel::top("top").frame(bar(&k, 10, 4)).resizable(false).show(ui, |ui| self.top(ui)).mark("pages");
            CentralPanel::no_frame().show(ui, |ui| if self.learn { self.learn_page(ui) } else { self.start_page(ui) }).mark("tools");
            return;
        }
        match self.laid {
            Arrange::Covers => self.covers(ui),
            Arrange::Compact => self.compact(ui),
        }
    }

    fn preferences(&mut self, ui: &mut Ui, f: Frame) {
        let asks = CentralPanel::no_frame().frame(f).show(ui, |ui| self.prefs.show(ui, &mut self.st, &mut self.page)).mark("prefs").inner;
        self.answer(asks);
    }

    fn past_page(&mut self, ui: &mut Ui) {
        CentralPanel::no_frame().show(ui, |ui| {
            let k = colors(ui);
            ui.painter().rect_filled(ui.max_rect(), 0.0, k.bg);
            self.history(ui);
        });
    }

    fn list_or_empty(&mut self, ui: &mut Ui) {
        CentralPanel::no_frame().show(ui, |ui| {
            let k = colors(ui);
            ui.painter().rect_filled(ui.max_rect(), 0.0, k.bg);
            self.table(ui);
        }).mark("list");
    }

    fn compact(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let h = ui.max_rect().height();
        Panel::top("top").frame(bar(&k, 10, 4)).resizable(false).show(ui, |ui| self.top(ui)).mark("pages");
        match self.tab {
            Tab::Prefs => {
                // The names change as the settings do.
                if !self.view.is_empty() && h > 700.0 {
                    Panel::bottom("under").frame(Frame::new().fill(k.bg)).resizable(true).default_size(200.0).size_range(90.0..=360.0).show(ui, |ui| self.table(ui));
                }
                return self.preferences(ui, bar(&k, 10, 8));
            }
            Tab::History => return self.past_page(ui),
            Tab::Auto => return self.auto_page(ui),
            Tab::Tools => return self.tools_page(ui),
            _ => {}
        }
        Panel::top("chips").frame(bar(&k, 6, 0)).resizable(false).exact_size(28.0).show(ui, |ui| self.chips(ui)).mark("tools");
        if !self.rows.is_empty() {
            Panel::top("guide").frame(bar(&k, 0, 0)).resizable(false).show(ui, |ui| self.guide(ui)).mark("guide");
            Panel::bottom("job").frame(foot(&k)).resizable(false).show(ui, |ui| self.job_bar(ui)).mark("do");
            let tall = if h < 640.0 { 150.0 } else { 206.0 };
            Panel::bottom("dock").frame(bar(&k, 0, 0)).resizable(true).default_size(tall).size_range(110.0..=440.0).show(ui, |ui| self.dock(ui)).mark("details");
        }
        self.list_or_empty(ui);
    }

    fn covers(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let all = ui.max_rect();
        ui.painter().rect_filled(all, 0.0, k.bg);
        Panel::top("top").frame(bar(&k, 10, 4)).resizable(false).show(ui, |ui| self.top(ui)).mark("pages");
        match self.tab {
            Tab::Prefs => return self.preferences(ui, bar(&k, 16, 8)),
            Tab::History => return self.past_page(ui),
            Tab::Auto => return self.auto_page(ui),
            Tab::Tools => return self.tools_page(ui),
            _ => {}
        }
        let small = all.width() < 1000.0;
        Panel::bottom("job").frame(foot(&k)).resizable(false).show_separator_line(false).show(ui, |ui| self.job_bar(ui)).mark("do");
        Panel::left("wall")
            .frame(Frame::new().fill(k.bg).inner_margin(Margin { left: crate::covers::MARGIN as i8, right: crate::covers::MARGIN as i8, top: 12, bottom: 12 }))
            .resizable(false)
            .exact_size(crate::covers::wide(small))
            .show(ui, |ui| self.wall(ui, small));
        Panel::top("guide").frame(bar(&k, 0, 0)).resizable(false).show_separator_line(false).show(ui, |ui| self.guide(ui)).mark("guide");
        if self.groups.more {
            Panel::right("more")
                .frame(Frame::new().fill(k.bg).inner_margin(Margin::symmetric(14, 10)))
                .resizable(true)
                .default_size(if small { 300.0 } else { 350.0 })
                .size_range(280.0..=520.0)
                .show(ui, |ui| self.side(ui)).mark("details");
        }
        CentralPanel::no_frame().frame(Frame::new().fill(k.bg).inner_margin(Margin { left: 16, right: 10, top: 4, bottom: 0 })).show(ui, |ui| self.by_title(ui)).mark("list");
    }

    fn chips(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            self.adders(ui, true);
            self.hint_pick(ui);
            if self.rows.is_empty() {
                return;
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                (ui.spacing_mut().scroll.floating_allocated_width, ui.spacing_mut().scroll.floating_width) = (0.0, 3.0);
                ScrollArea::horizontal().id_salt("chips").auto_shrink([false, true]).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let k = colors(ui);
                        for (f, name, n) in self.states() {
                            let warn = (f == Filter::Look && n > 0).then_some(k.warn);
                            if chip(ui, name, n, self.filter == f, warn) {
                                self.filter = f;
                                self.dirty = true;
                            }
                        }
                        if self.facets.kinds.len() < 2 {
                            return;
                        }
                        let (r, _) = ui.allocate_exact_size(vec2(9.0, 26.0), Sense::hover());
                        ui.painter().line_segment([r.center() - vec2(0.0, 7.0), r.center() + vec2(0.0, 7.0)], Stroke::new(1.0, k.line));
                        let kinds: Vec<(Kind, usize)> = self.facets.kinds.iter().map(|(k, n)| (*k, *n)).collect();
                        for (kind, n) in kinds {
                            let on = self.kind_only == Some(kind);
                            if chip(ui, kind.label(), n, on, None) {
                                self.kind_only = (!on).then_some(kind);
                                self.dirty = true;
                            }
                        }
                    });
                });
            });
        });
    }

    /// Details side by side, under the list.
    fn dock(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let Some(i) = self.current() else {
            ui.add_space(8.0);
            ui.vertical_centered(|ui| ui.colored_label(k.faint, "Select a file to see and change what it is"));
            return;
        };
        let all = ui.max_rect();
        // What is in the columns doesn't say how high the panel is.
        ui.allocate_rect(all, Sense::hover());
        let list = matches!(self.tab, Tab::Rename | Tab::Convert);
        let (series, many) = (self.has_orders(i), self.sel.len() > 1);
        let film = ((all.height() - 40.0).max(60.0) * 16.0 / 9.0).min(all.width() * 0.2) + 16.0;
        let rest = all.width() - film;
        let mut cols = vec![(0, film)];
        if list {
            let fields = 300.0_f32.min(rest * 0.38);
            cols.push((1, fields));
            let gives = if series && many && rest > 1000.0 { 230.0 } else { 0.0 };
            let left = rest - fields - gives;
            if series {
                cols.extend([(2, left * 0.52), (3, left * 0.48)]);
            } else {
                cols.push((2, left));
            }
            if gives > 0.0 {
                cols.push((4, gives));
            }
        } else {
            cols.push((5, rest));
        }
        let mut x = all.left();
        for (what, w) in cols {
            let r = Rect::from_min_size(pos2(x, all.top()), vec2(w, all.height()));
            x += w;
            if what > 0 {
                ui.painter().line_segment([r.left_top(), r.left_bottom()], Stroke::new(1.0, k.line));
            }
            let inner = r.shrink2(vec2(8.0, 5.0));
            let mut ui = ui.new_child(UiBuilder::new().id_salt(("dock", what)).max_rect(inner));
            ui.set_clip_rect(r.intersect(ui.clip_rect()));
            if what == 0 {
                self.side_film(&mut ui, i);
                continue;
            }
            ScrollArea::vertical().id_salt(("dock-scroll", what)).auto_shrink([false, false]).show(&mut ui, |ui| match what {
                1 => {
                    self.side_says(ui, i, &k);
                    self.side_fields(ui, i, &k);
                }
                2 => self.side_found(ui, i, &k),
                3 => self.side_orders(ui, i, &k),
                4 => self.side_gives(ui, &k),
                _ => {
                    self.side_says(ui, i, &k);
                    self.side_job(ui, i, &k);
                }
            });
        }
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
