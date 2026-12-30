//! How the window is arranged: three layouts over the same list, panels and keys.

use std::collections::BTreeMap;
use std::path::PathBuf;

use eframe::egui::{self, Align, Align2, CentralPanel, Color32, Frame, Key, Layout, Margin, Modifiers as M, Panel, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use wmr_core::model::Kind;
use wmr_core::settings::Layout as Arrange;
use wmr_ui::theme::{Colors, Icon, bold, colors, font, icon, logo};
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

const PAGES: [(Tab, Icon, &str, Key); 7] = [
    (Tab::Rename, Icon::To, "Rename", Key::Num1),
    (Tab::Subtitles, Icon::Text, "Subtitles", Key::Num2),
    (Tab::Chapters, Icon::Marks, "Chapters", Key::Num3),
    (Tab::Convert, Icon::Film, "Convert", Key::Num4),
    (Tab::History, Icon::Past, "History", Key::Num5),
    (Tab::Auto, Icon::Ahead, "Automatic", Key::Num6),
    (Tab::Tools, Icon::Folder, "Library tools", Key::Num7),
];

fn kind_icon(k: Kind) -> Icon {
    match k {
        Kind::Movie | Kind::Episode | Kind::Anime | Kind::MusicVideo => Icon::Film,
        Kind::Music | Kind::Audiobook => Icon::Sound,
        Kind::Creator => Icon::Play,
        Kind::Disc => Icon::Ring,
        Kind::Book => Icon::Text,
        Kind::Game | Kind::Other => Icon::Dot,
    }
}

fn bar(k: &Colors, x: i8, y: i8) -> Frame {
    Frame::new().fill(k.tile).inner_margin(Margin::symmetric(x, y))
}

/// A panel that stands apart, with round corners.
fn block(k: &Colors, inner: Margin, outer: Margin) -> Frame {
    Frame::new().fill(k.tile).corner_radius(8).inner_margin(inner).outer_margin(outer)
}

/// A key, drawn as one.
fn kbd(ui: &mut Ui, s: &str) {
    let k = colors(ui);
    let g = ui.painter().layout_no_wrap(s.to_owned(), font(10.5), k.dim);
    let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 8.0, 15.0), Sense::hover());
    ui.painter().rect(r, 3.0, k.raised, Stroke::new(1.0, k.line), StrokeKind::Inside);
    ui.painter().galley(r.center() - g.size() / 2.0, g, k.dim);
}

/// A line in the rail: a picture, a name and something at the right.
fn rail_row(ui: &mut Ui, i: Icon, name: &str, right: &str, role: egui::Role, on: bool, tint: Option<Color32>) -> egui::Response {
    let k = colors(ui);
    let w = ui.available_width();
    let page = role == egui::Role::Tab;
    let (r, resp) = ui.allocate_exact_size(vec2(w, if page { 26.0 } else { 22.0 }), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(role, true, on, name));
    let p = ui.painter();
    if on || resp.hovered() || resp.has_focus() {
        let fill = match (on, page) {
            (true, true) => k.accent,
            (true, false) => k.accent.gamma_multiply(0.24),
            _ => k.hover,
        };
        p.rect_filled(r, 5.0, fill);
    }
    if resp.has_focus() {
        p.rect_stroke(r, 5.0, Stroke::new(1.0, k.accent_text), StrokeKind::Inside);
    }
    let white = on && page;
    let c = if white { Color32::WHITE } else { tint.unwrap_or(if on { k.text } else { k.dim }) };
    let small = w < 60.0;
    let x = if small { r.center().x } else { r.left() + 14.0 };
    icon(p, Rect::from_center_size(pos2(x, r.center().y), vec2(12.0, 12.0)), i, c);
    if small {
        let tip = if right.is_empty() { name.to_owned() } else { format!("{name}  {right}") };
        return resp.on_hover_text(tip);
    }
    let g = p.layout_no_wrap(right.to_owned(), font(11.0), if white { Color32::from_white_alpha(200) } else { k.faint });
    let gw = g.size().x;
    p.galley(pos2(r.right() - 8.0 - gw, r.center().y - g.size().y / 2.0), g, k.faint);
    let f = if on { bold(12.5) } else { font(12.5) };
    let c = if white { Color32::WHITE } else { tint.unwrap_or(k.text) };
    let t = crate::table::text(ui, name, f, c, w - 28.0 - gw - 14.0);
    p.galley(pos2(r.left() + 28.0, r.center().y - t.size().y / 2.0), t, c);
    resp
}

/// A choice with a line under it when it is on.
fn chip(ui: &mut Ui, name: &str, n: usize, on: bool, tint: Option<Color32>) -> bool {
    let k = colors(ui);
    let c = tint.unwrap_or(if on { k.text } else { k.dim });
    let a = ui.painter().layout_no_wrap(name.to_owned(), if on { bold(12.0) } else { font(12.0) }, c);
    let b = ui.painter().layout_no_wrap(thousands(n), font(11.0), k.faint);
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
            (Filter::Go, "Ready", c.go),
            (Filter::Guess, "Guesses", c.guess),
            (Filter::Look, "Need your check", c.look),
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
        if self.st.layout != Arrange::Titles {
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
        if self.laid != Arrange::Workbench && self.cursor.is_none() && self.sel.is_empty() && !self.view.is_empty() {
            self.pick(0, false, false);
            self.groups.on_title = self.cursor;
        }
        match self.laid {
            Arrange::Workbench => self.workbench(ui),
            Arrange::Wide => self.wide(ui),
            Arrange::Titles => self.titled(ui),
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
            if self.rows.is_empty() { self.empty(ui) } else { self.table(ui) }
        }).mark("list");
    }

    fn workbench(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        Panel::top("top").frame(bar(&k, 8, 4)).resizable(false).show(ui, |ui| self.top(ui)).mark("pages");
        match self.tab {
            Tab::Prefs => return self.preferences(ui, bar(&k, 10, 8)),
            Tab::History => return self.past_page(ui),
            Tab::Auto => return self.auto_page(ui),
            Tab::Tools => return self.tools_page(ui),
            _ => {}
        }
        Panel::top("tools").frame(bar(&k, 8, 4)).resizable(false).show(ui, |ui| self.toolbar(ui)).mark("tools");
        if !self.rows.is_empty() {
            Panel::top("guide").frame(bar(&k, 0, 0)).resizable(false).show(ui, |ui| self.guide(ui)).mark("guide");
            Panel::bottom("keys").frame(bar(&k, 8, 1)).resizable(false).exact_size(22.0).show(ui, |ui| self.key_bar(ui));
            Panel::bottom("job").frame(bar(&k, 8, 5)).resizable(false).show(ui, |ui| self.job_bar(ui)).mark("do");
            let narrow = ui.max_rect().width() < 1000.0;
            Panel::right("side").frame(bar(&k, 8, 6)).resizable(true).default_size(if narrow { 260.0 } else { 320.0 }).size_range(260.0..=520.0).show(ui, |ui| self.side(ui)).mark("details");
        }
        self.list_or_empty(ui);
    }

    fn wide(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let h = ui.max_rect().height();
        Panel::top("top-wide").frame(bar(&k, 0, 0)).resizable(false).exact_size(29.0).show(ui, |ui| self.top_wide(ui)).mark("pages");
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
            Panel::bottom("keys").frame(bar(&k, 8, 1)).resizable(false).exact_size(22.0).show(ui, |ui| self.key_bar(ui));
            let f = if self.tab == Tab::Rename { bar(&k, 0, 0) } else { bar(&k, 8, 5) };
            Panel::bottom("job-wide").frame(f).resizable(false).show(ui, |ui| self.job_bar(ui)).mark("do");
            let tall = if h < 640.0 { 150.0 } else { 206.0 };
            Panel::bottom("dock").frame(bar(&k, 0, 0)).resizable(true).default_size(tall).size_range(110.0..=440.0).show(ui, |ui| self.dock(ui)).mark("details");
        }
        self.list_or_empty(ui);
    }

    fn titled(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let all = ui.max_rect();
        ui.painter().rect_filled(all, 0.0, k.ground);
        let small = all.width() < 1000.0;
        let m = |left, right, top, bottom| Margin { left, right, top, bottom };
        Panel::left("rail")
            .frame(block(&k, Margin::symmetric(6, 6), m(6, 3, 6, 6)))
            .resizable(false)
            .show_separator_line(false)
            .exact_size(if small { 49.0 } else { 199.0 })
            .show(ui, |ui| self.rail(ui, small)).mark("pages");
        let main = m(3, 6, 6, 6);
        match self.tab {
            Tab::Prefs => return self.preferences(ui, block(&k, Margin::symmetric(10, 8), main)),
            Tab::History => {
                CentralPanel::no_frame().frame(block(&k, Margin::symmetric(0, 5), main)).show(ui, |ui| self.history(ui));
                return;
            }
            Tab::Tools => {
                CentralPanel::no_frame().frame(block(&k, Margin::symmetric(0, 5), main)).show(ui, |ui| self.tools_page(ui));
                return;
            }
            Tab::Auto => {
                CentralPanel::no_frame().frame(block(&k, Margin::symmetric(0, 5), main)).show(ui, |ui| self.auto_page(ui));
                return;
            }
            _ => {}
        }
        if self.rows.is_empty() {
            CentralPanel::no_frame().frame(block(&k, Margin::same(8), main)).show(ui, |ui| self.empty(ui));
            return;
        }
        Panel::top("guide").frame(block(&k, Margin::same(0), m(3, 6, 6, 0))).resizable(false).show_separator_line(false).show(ui, |ui| self.guide(ui)).mark("guide");
        Panel::bottom("job-titles").frame(block(&k, Margin::symmetric(9, 6), m(3, 6, 3, 6))).resizable(false).show_separator_line(false).show(ui, |ui| self.job_bar(ui)).mark("do");
        Panel::right("side-titles")
            .frame(block(&k, Margin::symmetric(10, 8), m(3, 6, 6, 3)))
            .resizable(true)
            .show_separator_line(false)
            .default_size(if small { 280.0 } else { 324.0 })
            .size_range(260.0..=520.0)
            .show(ui, |ui| self.side_by_title(ui)).mark("details");
        CentralPanel::no_frame().frame(block(&k, Margin::symmetric(0, 4), m(3, 3, 6, 3))).show(ui, |ui| self.by_title(ui)).mark("list");
    }

    /// Goes to a page. The programs are looked for when the preferences open.
    fn open_page(&mut self, t: Tab) {
        let new = self.tab != t;
        self.go_to(t);
        if t == Tab::Prefs && new {
            self.check_tools();
        }
    }

    fn top_wide(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(38.0, 28.0), Sense::hover());
            logo(ui.painter(), Rect::from_center_size(r.center(), vec2(20.0, 20.0)));
            let ctx = ui.ctx().clone();
            let mut go = None;
            let pages = PAGES.iter().map(|p| (Some(p.0), p.2, written(&ctx, M::COMMAND, p.3)));
            let more = [(None, "Network", String::new()), (Some(Tab::Prefs), "Preferences", written(&ctx, M::COMMAND, Key::Comma))];
            for (t, name, key) in pages.chain(more) {
                let on = t == Some(self.tab);
                let g = ui.painter().layout_no_wrap(name.into(), if on { bold(12.5) } else { font(12.5) }, if on { Color32::WHITE } else { k.dim });
                let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 28.0), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, name));
                let p = ui.painter();
                if on || resp.hovered() || resp.has_focus() {
                    p.rect_filled(r, 0.0, if on { k.accent } else { k.hover });
                }
                p.line_segment([r.right_top(), r.right_bottom()], Stroke::new(1.0, k.line));
                p.galley(r.center() - g.size() / 2.0, g, k.text);
                let resp = if key.is_empty() { resp } else { resp.on_hover_text(key) };
                if resp.clicked() {
                    go = Some(t);
                }
            }
            match go {
                Some(Some(t)) => self.open_page(t),
                Some(None) => self.network.open = true,
                None => {}
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.add_space(6.0);
                if !matches!(self.tab, Tab::Prefs | Tab::History | Tab::Auto | Tab::Tools) && !self.rows.is_empty() {
                    let w = (ui.available_width() - 230.0).clamp(110.0, 300.0);
                    self.find_box(ui, w);
                }
                self.tour_button(ui);
                let w = (ui.available_width() - 110.0).clamp(60.0, 190.0);
                self.lanes(ui, w);
            });
        });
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

    fn rail(&mut self, ui: &mut Ui, small: bool) {
        let k = colors(ui);
        let ctx = ui.ctx().clone();
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
            logo(ui.painter(), Rect::from_center_size(r.center(), vec2(20.0, 20.0)));
            if !small {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (t, c) in [("Witty", k.text), ("Media", k.accent_text), ("Renamer", k.text)] {
                    ui.label(RichText::new(t).font(bold(12.5)).color(c));
                }
            }
        });
        let cmd = |key| written(&ctx, M::COMMAND, key).replace("Comma", ",");
        for (t, i, name, key) in PAGES {
            if rail_row(ui, i, name, &cmd(key), egui::Role::Tab, self.tab == t, None).clicked() {
                self.open_page(t);
            }
        }
        if rail_row(ui, Icon::Net, "Network", "", egui::Role::Tab, false, None).clicked() {
            self.network.open = true;
        }
        if rail_row(ui, Icon::Gear, "Preferences", &cmd(Key::Comma), egui::Role::Tab, self.tab == Tab::Prefs, None).clicked() {
            self.open_page(if self.tab == Tab::Prefs { Tab::Rename } else { Tab::Prefs });
        }
        if rail_row(ui, Icon::Play, "Tutorial", "", egui::Role::Button, false, None).clicked() && let Some(k) = self.tour_here() {
            self.tour = Some((k, 0));
        }
        ui.add_space(6.0);
        if rail_row(ui, Icon::File, "Add files", &cmd(Key::O), egui::Role::Button, false, Some(k.accent_text)).clicked() {
            self.ask_files();
        }
        if rail_row(ui, Icon::Folder, "Add folder", &written(&ctx, M::COMMAND | M::SHIFT, Key::O), egui::Role::Button, false, Some(k.accent_text)).clicked() {
            self.ask_folder();
        }
        if !small {
            ui.add_space(3.0);
            self.hint_pick(ui);
        }
        // What runs stays in sight at the bottom.
        let busy = self.busy_now();
        let low = if busy > 0 || self.has_problems() { 26.0 * (busy as f32 + f32::from(u8::from(self.has_problems()))) } else { 0.0 };
        let list = !matches!(self.tab, Tab::Prefs | Tab::History | Tab::Auto | Tab::Tools) && !self.rows.is_empty();
        ScrollArea::vertical().id_salt("rail").auto_shrink([false, false]).max_height((ui.available_height() - low).max(0.0)).show(ui, |ui| {
            if list {
                self.rail_facets(ui, small, &k);
            }
        });
        if low > 0.0 {
            let w = if small { 0.0 } else { ui.available_width() - 34.0 };
            ui.with_layout(Layout::bottom_up(Align::Min), |ui| self.lanes(ui, w));
        }
    }

    fn rail_facets(&mut self, ui: &mut Ui, small: bool, k: &Colors) {
        let head = |ui: &mut Ui, s: &str| {
            ui.add_space(6.0);
            if small {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 3.0), Sense::hover());
                ui.painter().line_segment([r.left_center(), r.right_center()], Stroke::new(1.0, k.line));
            } else {
                ui.label(RichText::new(s).font(bold(11.0)).color(k.dim));
            }
        };
        let radio = egui::Role::RadioButton;
        if self.listed() == Tab::Rename {
            head(ui, "State");
            for (f, name, n) in self.states() {
                let (i, tint) = match f {
                    Filter::All => (Icon::Dot, None),
                    Filter::Go => (Icon::Check, None),
                    Filter::Guess => (Icon::Ring, None),
                    Filter::Look => (Icon::Warn, Some(k.warn)),
                    Filter::Right => (Icon::Ring, None),
                    Filter::Done => (Icon::Check, Some(k.accent_text)),
                };
                if rail_row(ui, i, name, &thousands(n), radio, self.filter == f, tint).clicked() {
                    self.filter = f;
                    self.dirty = true;
                }
            }
        }
        if self.facets.kinds.len() > 1 {
            head(ui, "Kind");
            let kinds: Vec<(Kind, usize)> = self.facets.kinds.iter().map(|(k, n)| (*k, *n)).collect();
            for (kind, n) in kinds {
                let on = self.kind_only == Some(kind);
                if rail_row(ui, kind_icon(kind), kind.label(), &thousands(n), radio, on, None).clicked() {
                    self.kind_only = (!on).then_some(kind);
                    self.dirty = true;
                }
            }
        }
        if self.facets.places.len() > 1 {
            head(ui, "Where from");
            for (p, n) in self.facets.places.clone() {
                let on = self.from_only.as_ref() == Some(&p);
                let name = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned();
                if rail_row(ui, Icon::Dir, &name, &thousands(n), radio, on, None).on_hover_text(p.display().to_string()).clicked() {
                    self.from_only = (!on).then_some(p);
                    self.dirty = true;
                }
            }
        }
    }

    /// The keys that matter here, and what is selected.
    fn key_bar(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let ctx = ui.ctx().clone();
        let cmd = |key| written(&ctx, M::COMMAND, key);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let n = self.sel.len();
            let s = if n == 0 { files(self.view.len()) } else { format!("{} selected · {}", thousands(n), wmr_panes::network::size(self.weight())) };
            ui.label(RichText::new(s).size(11.0).color(k.dim));
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let mut all = vec![("↑ ↓".to_owned(), "Move"), ("Space".into(), "Tick"), ("Enter".into(), "Change the title"), (cmd(Key::A), "Select all")];
                if self.tab == Tab::Rename {
                    all.push((cmd(Key::L), "Search"));
                }
                all.extend([(cmd(Key::I), "Play"), (cmd(Key::F), "Find"), ("Delete".into(), "Take off the list"), (cmd(Key::Enter), "Start")]);
                for (key, what) in all {
                    // Whole ones only, with room left for the last.
                    let w = ui.painter().layout_no_wrap(format!("{key}{what}"), font(11.0), k.dim).size().x + 26.0;
                    if w > ui.available_width() - 80.0 {
                        break;
                    }
                    kbd(ui, &key);
                    ui.label(RichText::new(what).size(11.0).color(k.dim));
                    ui.add_space(4.0);
                }
                kbd(ui, "F1");
                if ui.add(egui::Label::new(RichText::new("All keys").size(11.0).color(k.accent_text)).sense(Sense::click())).clicked() {
                    self.show_keys = true;
                }
            });
        });
    }

    /// The size of what is selected, added up again only when that changes.
    fn weight(&mut self) -> u64 {
        let now = (self.sel.len(), self.cursor, self.rows.len());
        if self.weighed.0 != now {
            self.weighed = (now, self.sel.iter().filter_map(|i| self.at(*i)).map(|i| self.rows[i].item.size).sum());
        }
        self.weighed.1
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

    /// The title first, then the file.
    fn side_by_title(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let Some(i) = self.current() else {
            ui.add_space(8.0);
            ui.set_min_width(ui.available_width());
            ui.colored_label(k.faint, "Select a title or a file to see and change what it is");
            return;
        };
        ScrollArea::vertical().id_salt("side-titles").auto_shrink([false, false]).show(ui, |ui| {
            if !self.chosen_card(ui, i) {
                let item = self.rows[i].item.clone();
                let info = &item.info;
                let title = if info.title.is_empty() { &self.rows[i].name } else { &info.title };
                ui.add(egui::Label::new(RichText::new(title).font(bold(15.0))).truncate());
                let mut about: Vec<String> = info.year.map(|y| y.to_string()).into_iter().collect();
                about.push(info.kind.label().into());
                ui.label(RichText::new(about.join(" · ")).size(11.5).color(k.dim));
            }
            self.side_says(ui, i, &k);
            if matches!(self.tab, Tab::Rename | Tab::Convert) {
                self.side_found(ui, i, &k);
                self.side_orders(ui, i, &k);
                ui.separator();
                self.side_fields(ui, i, &k);
            } else {
                self.side_job(ui, i, &k);
            }
            ui.add_space(6.0);
            self.side_film(ui, i);
        });
    }

    /// The main button with a second line. Its name is the first line, as on the plain one.
    pub fn big_button(ui: &mut Ui, r: Rect, title: &str, under: &str, on: bool, round: u8) -> bool {
        let k = colors(ui);
        let resp = ui.interact(r, ui.scope_id().with("go"), if on { Sense::click() } else { Sense::hover() });
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, title));
        let p = ui.painter();
        p.rect_filled(r, round, if on { k.accent } else { k.raised });
        if on && (resp.hovered() || resp.has_focus()) {
            p.rect_filled(r, round, Color32::from_white_alpha(22));
        }
        let (a, b) = if on { (Color32::WHITE, Color32::from_white_alpha(225)) } else { (k.faint, k.faint) };
        let c = r.center();
        if under.is_empty() {
            p.text(c, Align2::CENTER_CENTER, title, bold(13.0), a);
        } else {
            p.text(c - vec2(0.0, 8.0), Align2::CENTER_CENTER, title, bold(13.0), a);
            let g = crate::table::text(ui, under, font(11.0), b, r.width() - 14.0);
            p.galley(pos2(c.x - g.size().x / 2.0, c.y + 1.5), g, b);
        }
        resp.clicked()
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
