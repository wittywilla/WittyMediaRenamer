//! How the window is arranged: three layouts over the same list, panels and keys.

use std::collections::BTreeMap;
use std::path::PathBuf;

use eframe::egui::{self, Align, CentralPanel, Color32, Frame, Key, Layout, Margin, Modifiers as M, Panel, Rect, ScrollArea, Sense, Ui, pos2, vec2};
use wmr_core::model::Kind;
use wmr_core::settings::Layout as Arrange;
use wmr_ui::theme::{Colors, Icon, bold, colors, font, icon};
use wmr_ui::tour::Mark;
use wmr_ui::widgets::icon_button;

use crate::app::{App, Filter, Tab};
use crate::bars::{files, thousands};
use crate::keys::written;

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

/// A choice that is filled when it is on.
fn chip(ui: &mut Ui, name: &str, pic: Option<Icon>, short: bool, n: usize, on: bool, tint: Option<Color32>) -> bool {
    let k = colors(ui);
    let c = tint.unwrap_or(if on { k.text } else { k.dim });
    let a = ui.painter().layout_no_wrap(if short { String::new() } else { name.to_owned() }, if on { bold(13.0) } else { font(13.0) }, c);
    let b = ui.painter().layout_no_wrap(thousands(n), font(13.0), c);
    let left = if short { 21.0 } else if pic.is_some() { 26.0 } else { 9.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(left + a.size().x + b.size().x + 14.0, 26.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, format!("{name} {}", thousands(n))));
    let p = ui.painter();
    if on || resp.hovered() || resp.has_focus() {
        p.rect_filled(r, 5.0, if on { k.raised } else { k.hover });
    }
    let y = r.center().y;
    if let Some(i) = pic {
        icon(p, Rect::from_center_size(pos2(r.left() + 15.0, y), vec2(12.5, 12.5)), i, c);
    }
    let (aw, ah, bh) = (a.size().x, a.size().y, b.size().y);
    p.galley(pos2(r.left() + left, y - ah / 2.0), a, c);
    p.galley(pos2(r.left() + left + aw + 5.0, y - bh / 2.0), b, c);
    let resp = if short { resp.on_hover_text(name) } else { resp };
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
        Panel::top("chips").frame(bar(&k, 6, 0)).resizable(false).exact_size(34.0).show(ui, |ui| self.chips(ui)).mark("tools");
        if !self.rows.is_empty() {
            Panel::top("guide").frame(bar(&k, 0, 0)).resizable(false).show(ui, |ui| self.guide(ui)).mark("guide");
            Panel::bottom("job").frame(foot(&k)).resizable(false).show(ui, |ui| self.job_bar(ui)).mark("do");
            let tall = if h < 640.0 { 150.0 } else { 220.0 };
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
        let whole = ui.available_width();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            self.adders(ui, true);
            self.hint_pick(ui);
            self.columns_menu(ui);
            self.find_box(ui, if whole < 1000.0 { 90.0 } else { 150.0 });
            let states = self.states();
            let kinds: Vec<(Kind, usize)> = self.facets.kinds.iter().map(|(k, n)| (*k, *n)).collect();
            // One list for the kinds where they don't fit beside the states.
            let side = kinds.len() > 1 && (states.len() * 112 + kinds.len() * 100) as f32 <= ui.available_width();
            if !side {
                self.kind_filter(ui);
            }
            // Where there is little room, a picture and a number each. The one that is on keeps its name.
            let short = (states.len() * 112) as f32 > ui.available_width() + 60.0;
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                (ui.spacing_mut().scroll.floating_allocated_width, ui.spacing_mut().scroll.floating_width) = (0.0, 3.0);
                ScrollArea::horizontal().id_salt("chips").auto_shrink([false, true]).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let k = colors(ui);
                        for (f, name, n) in states {
                            let warn = (f == Filter::Look && n > 0).then_some(k.warn);
                            let pic = match f {
                                Filter::All => None,
                                Filter::Go => Some(Icon::Matched),
                                Filter::Guess => Some(Icon::Guess),
                                Filter::Look => Some(Icon::Need),
                                Filter::Right => Some(Icon::Same),
                                Filter::Done => Some(Icon::Check),
                            };
                            if chip(ui, name, pic, short && pic.is_some() && self.filter != f, n, self.filter == f, warn) {
                                self.filter = f;
                                self.dirty = true;
                            }
                        }
                        if !side {
                            return;
                        }
                        ui.add_space(12.0);
                        for (kind, n) in kinds {
                            let on = self.kind_only == Some(kind);
                            if chip(ui, kind.label(), None, false, n, on, None) {
                                self.kind_only = (!on).then_some(kind);
                                self.dirty = true;
                            }
                        }
                    });
                });
            });
        });
    }

    /// The keys that matter here, the way to all of them, and how much is selected.
    pub fn key_bar(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let ctx = ui.ctx().clone();
        let cmd = |key| written(&ctx, M::COMMAND, key);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            let n = self.sel.len();
            let size = wmr_panes::network::size(self.weight());
            let s = if n == 0 { files(self.view.len()) } else if n == 1 { size } else { format!("{size} in all") };
            ui.colored_label(k.text, s);
            if ui.link("All keys").on_hover_text("What the keyboard does. F1 opens this too").clicked() {
                self.show_keys = true;
            }
            let mut all = vec![("Space".to_owned(), "tick"), ("Enter".into(), "title"), (cmd(Key::A), "all")];
            if self.tab == Tab::Rename {
                all.push((cmd(Key::L), "search"));
            }
            all.extend([(cmd(Key::I), "play"), (cmd(Key::F), "find"), ("Delete".into(), "off the list"), (cmd(Key::Enter), "start")]);
            // Whole ones only.
            let mut left = ui.available_width() - 20.0;
            let mut fits = Vec::new();
            for (key, what) in all {
                let g = [(format!("{key} "), bold(12.0)), (what.to_owned(), font(12.0))].map(|(s, f)| ui.painter().layout_no_wrap(s, f, k.dim));
                let w = g[0].size().x + g[1].size().x;
                left -= w + 14.0;
                if left < 0.0 {
                    break;
                }
                fits.push((g, w));
            }
            for ([a, b], w) in fits.into_iter().rev() {
                let (r, _) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
                let x = r.left() + a.size().x;
                ui.painter().galley(r.left_top(), a, k.dim);
                ui.painter().galley(pos2(x, r.top()), b, k.dim);
            }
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

    /// A file's kind to narrow the list down to, where there are no chips for it.
    pub fn kind_filter(&mut self, ui: &mut Ui) {
        if self.facets.kinds.len() < 2 && self.kind_only.is_none() {
            return;
        }
        let mut now = self.kind_only;
        let r = egui::ComboBox::from_id_salt("kind-only").width(92.0).selected_text(now.map_or("Every kind", Kind::label)).show_ui(ui, |ui| {
            ui.selectable_value(&mut now, None, "Every kind");
            for (kind, n) in &self.facets.kinds {
                ui.selectable_value(&mut now, Some(*kind), format!("{}  {}", kind.label(), thousands(*n)));
            }
        });
        wmr_ui::widgets::named(&r.response, "Show only this kind");
        if now != self.kind_only {
            self.kind_only = now;
            self.dirty = true;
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
