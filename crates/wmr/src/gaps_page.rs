//! Tidy up, missing episodes: every show on one line with a small bar for each episode, and what is missing below it.

use std::collections::BTreeSet;

use eframe::egui::{self, Align, CentralPanel, Color32, CursorIcon, FontId, Frame, Layout, Margin, Panel, Rect, RichText, Role, ScrollArea, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use wmr_core::extras::Set;
use wmr_core::gaps::{self, Season};
use wmr_core::lookup::Ep;
use wmr_ui::theme::{Colors, Icon, bold, colors, font, icon};
use wmr_ui::tour::Mark;
use wmr_ui::widgets::{check, edit, named};

use crate::app::App;
use crate::bars::thousands;
use crate::calm;
use crate::foot::main_button;
use crate::layout::{Spot, filter};
use crate::ledger::quiet_link;
use crate::tools_page::{Checked, Tools};
use crate::work::Lane;

const ROW: f32 = 22.0;
/// So many of a season are named before "more".
const FIRST: usize = 6;

/// Which shows are listed.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Shows {
    #[default]
    All,
    Lacking,
    Complete,
}

enum Row {
    Show(usize),
    /// A season of which nothing is there.
    Whole(usize, usize),
    Missing(usize, usize, usize),
    Unwanted(usize, usize, usize),
    More(usize, usize, usize),
    Note(String, bool),
}

enum Hit {
    Fold(usize),
    Turn(usize, (u32, u32)),
    Long(usize, u32),
    By(usize, usize),
    Ask(usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Bar {
    Had,
    Missing,
    Unwanted,
    Coming,
}

fn line_of(show: &str, season: u32, e: &Ep) -> String {
    let day = if e.aired.is_empty() { String::new() } else { format!(" ({})", e.aired) };
    format!("{show} S{season:02}E{:02} {}{day}", e.number, e.title)
}

/// `2019-10-03` as a person writes it.
fn day(s: &str) -> String {
    s.parse::<jiff::civil::Date>().map_or_else(|_| s.to_owned(), |d| d.strftime("%-d %B %Y").to_string())
}

fn put(ui: &Ui, x: f32, y: f32, s: &str, f: FontId, c: Color32, w: f32) -> f32 {
    let g = crate::table::text(ui, s, f, c, w.max(8.0));
    let wide = g.size().x;
    ui.painter().galley(pos2(x, y - g.size().y / 2.0), g, c);
    wide
}

/// A link at a place of its own in a row, that says what it is about.
fn link(ui: &mut Ui, right: f32, y: f32, id: &str, s: &str, says: &str, c: Color32) -> bool {
    let g = ui.painter().layout_no_wrap(s.to_owned(), font(11.5), c);
    let r = Rect::from_min_size(pos2(right - g.size().x, y - 9.0), vec2(g.size().x, 18.0));
    let resp = ui.interact(r.expand2(vec2(4.0, 0.0)), ui.scope_id().with(id), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| egui::WidgetInfo::labeled(Role::Button, ui.is_enabled(), says));
    ui.painter().galley(pos2(r.left(), y - g.size().y / 2.0), g, c);
    ui.painter().hline(r.x_range(), y + 7.0, Stroke::new(1.0, if resp.hovered() || resp.has_focus() { colors(ui).text } else { colors(ui).edge }));
    resp.clicked()
}

/// One small bar for each episode, as wide as there is room for.
fn bars(ui: &mut Ui, r: Rect, all: &[Season], no_specials: bool, k: &Colors) {
    let mut list: Vec<(u32, u32, Bar, Option<&Ep>)> = Vec::new();
    for s in all.iter().filter(|s| s.season > 0 || !no_specials) {
        let from = list.len();
        list.extend(s.had.iter().map(|n| (s.season, *n, Bar::Had, None)));
        list.extend(s.missing.iter().map(|e| (s.season, e.number, Bar::Missing, Some(e))));
        list.extend(s.unwanted.iter().map(|e| (s.season, e.number, Bar::Unwanted, Some(e))));
        list.extend(s.coming.iter().map(|e| (s.season, e.number, Bar::Coming, Some(e))));
        list[from..].sort_by_key(|x| x.1);
    }
    if list.is_empty() || r.width() < 20.0 {
        return;
    }
    let step = (r.width() / list.len() as f32).min(9.0);
    let wide = if step > 4.0 { step - 2.0 } else { step };
    let p = ui.painter();
    let color = |b: Bar| match b {
        Bar::Had => k.accent.lerp_to_gamma(k.bg, 0.45),
        Bar::Missing => k.warn,
        Bar::Unwanted | Bar::Coming => k.line,
    };
    let place = |n: usize| Rect::from_min_size(pos2(r.left() + n as f32 * step, r.center().y - 5.0), vec2(wide, 10.0));
    // What is missing is painted last: it is seen even where many share a point.
    for last in [false, true] {
        for (n, x) in list.iter().enumerate().filter(|(_, x)| (x.2 == Bar::Missing) == last) {
            let b = place(n);
            p.rect_filled(if last { b.with_max_x(b.right().max(b.left() + 2.0)) } else { b }, if step > 4.0 { 1.0 } else { 0.0 }, color(x.2));
        }
    }
    let at = ui.interact(r.with_max_x(r.left() + step * list.len() as f32), ui.scope_id().with("bars"), Sense::hover());
    if let Some(x) = at.hover_pos().and_then(|p| list.get(((p.x - r.left()) / step) as usize)) {
        let name = x.3.map_or(String::new(), |e| format!(" - {}", e.title));
        let says = match x.2 {
            Bar::Had => "You have it",
            Bar::Missing => "Missing",
            Bar::Unwanted => "Ignored",
            Bar::Coming => "Not aired yet",
        };
        at.on_hover_text(format!("S{:02}E{:02}{name}\n{says}", x.0, x.1));
    }
}

impl Tools {
    fn seasons(&self, i: usize) -> Option<&[Season]> {
        let s = self.sets.as_ref()?.get(i)?;
        let c = self.checked.get(&s.dir)?.as_ref().ok()?;
        c.lists.get(c.by).map(|l| l.1.as_slice())
    }

    fn lacks(&self, i: usize) -> Option<usize> {
        let s = self.sets.as_ref()?.get(i)?;
        self.checked.get(&s.dir)?.as_ref().ok().map(|c| c.count(self.no_specials))
    }

    /// All that is missing in the shows that are listed, as text.
    fn missing_text(&self, shows: &[usize]) -> String {
        let mut out = Vec::new();
        for i in shows {
            let title = &self.sets.as_ref().unwrap()[*i].title;
            for s in self.seasons(*i).unwrap_or_default().iter().filter(|s| s.season > 0 || !self.no_specials) {
                out.extend(s.missing.iter().map(|e| line_of(title, s.season, e)));
            }
        }
        out.join("\n")
    }
}

impl App {
    pub fn tools_missing(&mut self, ui: &mut Ui, go: bool) {
        let k = colors(ui);
        let shows: Vec<usize> = self.tools.sets.iter().flatten().enumerate().filter(|(_, s)| s.show).map(|(i, _)| i).collect();
        if shows.is_empty() {
            return calm::page(ui, "tools-none", |ui| calm::heading(ui, "No show here", "Choose the folder of a show, or one with shows in it."));
        }
        let bar = |x| Frame::new().fill(k.hover).inner_margin(Margin::symmetric(x, 0));
        Panel::top("gaps-filter").frame(bar(5)).resizable(false).exact_size(28.0).show(ui, |ui| self.gaps_filter(ui, &shows)).mark("lib-shows");
        Panel::bottom("tools-gaps").frame(bar(12)).resizable(false).exact_size(44.0).show(ui, |ui| self.gaps_foot(ui, &shows, go)).mark("do");
        CentralPanel::no_frame().frame(Frame::new().fill(k.bg)).show(ui, |ui| self.gaps_list(ui, &shows)).mark("lib-gaps");
    }

    fn gaps_filter(&mut self, ui: &mut Ui, shows: &[usize]) {
        let k = colors(ui);
        let t = &mut self.tools;
        let lacks: Vec<Option<usize>> = shows.iter().map(|i| t.lacks(*i)).collect();
        let (some, none) = (lacks.iter().filter(|n| n.is_some_and(|n| n > 0)).count(), lacks.iter().filter(|n| **n == Some(0)).count());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().interact_size.y = 20.0;
            let w = if ui.available_width() < 900.0 { 110.0 } else { 220.0 };
            let r = ui.add(edit(&mut t.find).hint_text(RichText::new("Search shows").font(FontId::monospace(11.0))).font(FontId::monospace(11.0)).min_size(vec2(0.0, 20.0)).desired_width(w));
            named(&r, "Search shows");
            check(ui, &mut t.no_specials, RichText::new("Leave out specials").size(12.0));
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (w, name, n, spot) in [(Shows::All, "All shows", shows.len(), Spot::None), (Shows::Lacking, "Incomplete", some, Spot::Full(k.warn)), (Shows::Complete, "Complete", none, Spot::Full(k.good))] {
                    if (w == Shows::All || some + none > 0) && filter(ui, name, n, spot, t.shows == w, false) {
                        t.shows = w;
                    }
                }
            });
        });
    }

    fn gaps_foot(&mut self, ui: &mut Ui, shows: &[usize], go: bool) {
        let k = colors(ui);
        let free = !self.held_up() && !self.is_busy(Lane::Tools);
        let t = &self.tools;
        let known = t.checked.values().filter(|c| c.is_ok()).count();
        let sum = t.checked.values().filter(|c| c.as_ref().is_ok_and(|c| !c.saved)).count();
        let lacks: Vec<usize> = shows.iter().filter_map(|i| t.lacks(*i)).collect();
        let (all, of) = (lacks.iter().sum::<usize>(), lacks.iter().filter(|n| **n > 0).count());
        let (mut ask, mut save, mut copy, mut file) = (false, false, false, false);
        let many = shows.len() > 1;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if known == 0 {
                let name = if many { format!("Check all {} shows", thousands(shows.len())) } else { "Check this show".to_owned() };
                ask = main_button(ui, &name, "", free, true).clicked() || (go && free);
            } else {
                let s = if sum > 0 { "Save this list" } else { "Saved" };
                save = main_button(ui, s, "", free && sum > 0, true).on_hover_text("Into each show's show.wittyinfo file, with today's date, so that WittyMediaServer can show what is missing").clicked() || (go && free && sum > 0);
                file = all > 0 && ui.button("Save list as a text file…").clicked();
                copy = all > 0 && ui.button("Copy list").on_hover_text("The missing episodes as text").clicked();
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.add_space(5.0);
                let (a, c) = match (known, all) {
                    (0, _) if self.is_busy(Lane::Tools) => ("Looking up the episode lists…".to_owned(), k.text),
                    (0, _) => ("Which episodes don't you have?".to_owned(), k.text),
                    (_, 0) => ("Nothing is missing.".to_owned(), k.good),
                    (_, n) => {
                        let what = if n == 1 { "1 episode is missing".to_owned() } else { format!("{} episodes are missing", thousands(n)) };
                        (if many { format!("{what} across {of} of your {} shows.", thousands(shows.len())) } else { format!("{what}.") }, k.text)
                    }
                };
                wmr_ui::widgets::cut(ui, RichText::new(a).font(bold(12.5)).color(c));
                ui.horizontal(|ui| {
                    ui.spacing_mut().interact_size.y = 16.0;
                    let b = if known == 0 { "Your folder is compared with the episode lists online. Nothing is downloaded." } else { "Each small bar is one episode. Orange means missing." };
                    ui.label(RichText::new(b).size(11.5).color(k.dim));
                    ask |= known > 0 && free && quiet_link(ui, "Check again").clicked();
                });
            });
        });
        if ask {
            self.gaps_ask(shows);
        }
        if save {
            self.gaps_keep();
        }
        if copy {
            ui.ctx().copy_text(self.tools.missing_text(shows));
            self.toast("The list is copied", true);
        }
        if file && let Some(p) = rfd::FileDialog::new().set_file_name("Missing episodes.txt").save_file() {
            match std::fs::write(&p, self.tools.missing_text(shows) + "\n") {
                Ok(()) => self.toast("The list is saved", true),
                Err(e) => self.toast(format!("The list couldn't be saved: {e}"), false),
            }
        }
    }

    fn gaps_list(&mut self, ui: &mut Ui, shows: &[usize]) {
        let k = colors(ui);
        let free = !self.held_up() && !self.is_busy(Lane::Tools);
        let t = &self.tools;
        let find = wmr_core::text::key(&t.find);
        let sets = t.sets.as_deref().unwrap_or_default();
        let mut rows = Vec::new();
        for i in shows.iter().copied() {
            let lacks = t.lacks(i);
            let fits = match t.shows {
                Shows::All => true,
                Shows::Lacking => lacks.is_some_and(|n| n > 0),
                Shows::Complete => lacks == Some(0),
            };
            if !fits || !(find.is_empty() || wmr_core::text::key(&sets[i].title).contains(&find)) {
                continue;
            }
            rows.push(Row::Show(i));
            if t.folded.contains(&i) {
                continue;
            }
            if let Some(Err(e)) = t.checked.get(&sets[i].dir) {
                rows.push(Row::Note(e.clone(), true));
            }
            for (n, s) in t.seasons(i).unwrap_or_default().iter().enumerate().filter(|(_, s)| s.season > 0 || !t.no_specials) {
                let long = t.long.contains(&(i, s.season));
                if s.whole() && s.season > 0 && s.missing.len() > 1 && !long {
                    rows.push(Row::Whole(i, n));
                } else {
                    let most = if long || s.missing.len() == FIRST + 1 { usize::MAX } else { FIRST };
                    rows.extend((0..s.missing.len().min(most)).map(|e| Row::Missing(i, n, e)));
                    if s.missing.len() > most {
                        rows.push(Row::More(i, n, s.missing.len() - most));
                    }
                }
                rows.extend((0..s.unwanted.len()).map(|e| Row::Unwanted(i, n, e)));
                if !s.coming.is_empty() {
                    let next = s.coming.iter().map(|e| e.aired.as_str()).filter(|d| !d.is_empty()).min().map_or_else(String::new, |d| format!(", the next on {}", day(d)));
                    let what = if s.coming.len() == 1 { "1 episode".to_owned() } else { format!("{} episodes", s.coming.len()) };
                    rows.push(Row::Note(format!("Season {}: {what} still to come{next}. Not counted as missing.", s.season), false));
                }
            }
        }
        if rows.is_empty() {
            return calm::page(ui, "gaps-none", |ui| calm::heading(ui, "None of these", "No show in this folder is like that."));
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.spacing_mut().scroll.fade.strength = 0.0;
        let w = ui.available_width();
        let aired = (w * 0.67).max(w - 420.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, 20.0), Sense::hover());
        put(ui, r.left() + 30.0, r.center().y, "SHOW AND MISSING EPISODES", font(10.5), k.faint, aired - 40.0);
        put(ui, r.left() + aired, r.center().y, "FIRST AIRED", font(10.5), k.faint, 120.0);
        let mut hit = None;
        ScrollArea::vertical().id_salt("gaps").auto_shrink([false, false]).show_rows(ui, ROW, rows.len(), |ui, range| {
            for n in range {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
                let mut ui = ui.new_child(UiBuilder::new().id_salt(("gap", n)).max_rect(r));
                if let Some(h) = self.gap_row(&mut ui, r, &rows[n], aired, free, &k) {
                    hit = Some(h);
                }
            }
        });
        let t = &mut self.tools;
        match hit {
            Some(Hit::Fold(i)) => {
                if !t.folded.remove(&i) {
                    t.folded.insert(i);
                }
            }
            Some(Hit::Long(i, s)) => drop(t.long.insert((i, s))),
            Some(Hit::By(i, by)) => {
                let dir = t.sets.as_ref().unwrap()[i].dir.clone();
                if let Some(Ok(c)) = t.checked.get_mut(&dir) {
                    (c.by, c.saved) = (by, false);
                }
            }
            Some(Hit::Ask(i)) => self.gaps_ask(&[i]),
            Some(Hit::Turn(i, at)) => {
                let s = t.sets.as_ref().unwrap()[i].clone();
                self.unwanted(&s, at);
            }
            None => {}
        }
    }

    fn gap_row(&mut self, ui: &mut Ui, r: Rect, row: &Row, aired: f32, free: bool, k: &Colors) -> Option<Hit> {
        let y = r.center().y;
        let end = r.right() - 12.0;
        let title = |a: &App, i: usize| a.tools.sets.as_ref().map(|l| l[i].title.clone()).unwrap_or_default();
        let mut hit = None;
        match row {
            Row::Show(i) => {
                let i = *i;
                let name = title(self, i);
                let resp = ui.interact(r, ui.scope_id().with("show"), Sense::click());
                let shut = self.tools.folded.contains(&i);
                let (dir, lacks) = (self.tools.sets.as_ref()?[i].dir.clone(), self.tools.lacks(i));
                ui.painter().rect_filled(r, 0.0, if resp.hovered() || resp.has_focus() { k.raised } else { k.hover });
                ui.painter().hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0, k.line));
                icon(ui.painter(), Rect::from_center_size(pos2(r.left() + 17.0, y), vec2(8.0, 8.0)), if shut { Icon::Shut } else { Icon::Open }, k.dim);
                crate::covers::cover(self, ui, Rect::from_min_size(pos2(r.left() + 30.0, r.top() + 2.5), vec2(12.0, 17.0)), &name, "");
                let checked = self.tools.checked.get(&dir);
                let (says, c) = match (checked, lacks) {
                    (_, Some(0)) => ("Complete".to_owned(), k.good),
                    (_, Some(n)) => (format!("{} missing", thousands(n)), k.warn),
                    (Some(Err(_)), _) => ("Couldn't be checked".to_owned(), k.warn),
                    _ => ("Not checked yet".to_owned(), k.dim),
                };
                resp.widget_info(|| egui::WidgetInfo::selected(Role::TreeItem, true, !shut, format!("{name}, {says}")));
                let g = ui.painter().layout_no_wrap(says.clone(), font(12.0), c);
                let mut right = end - g.size().x;
                ui.painter().galley(pos2(right, y - g.size().y / 2.0), g, c);
                right -= 14.0;
                if !matches!(checked, Some(Ok(_))) && free {
                    if link(ui, right, y, "ask", "Check only this one", &format!("Check only {name}"), k.dim) {
                        hit = Some(Hit::Ask(i));
                    }
                    right -= 120.0;
                }
                if let Some(Ok(c)) = checked
                    && c.lists.len() > 1
                {
                    let of = |n: usize| wmr_core::titles::service_name(c.lists[n].0);
                    let words = format!("Episode list: {}", of(c.by));
                    let g = ui.painter().layout_no_wrap(words.clone(), font(12.0), k.dim);
                    let b = Rect::from_min_size(pos2(right - g.size().x - 14.0, y - 9.0), vec2(g.size().x + 14.0, 18.0));
                    let m = ui.interact(b, ui.scope_id().with("by"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    m.widget_info(|| egui::WidgetInfo::labeled(Role::Button, true, format!("{words}, {name}")));
                    let c1 = if m.hovered() || m.has_focus() { k.text } else { k.dim };
                    ui.painter().galley_with_override_text_color(pos2(b.left(), y - g.size().y / 2.0), g, c1);
                    icon(ui.painter(), Rect::from_center_size(pos2(b.right() - 5.0, y), vec2(7.0, 7.0)), Icon::Open, c1);
                    egui::Popup::menu(&m).show(|ui| {
                        for n in 0..c.lists.len() {
                            if ui.radio(n == c.by, of(n)).clicked() {
                                hit = Some(Hit::By(i, n));
                                ui.close();
                            }
                        }
                    });
                    m.on_hover_text("Websites count some shows differently. Use the one your files are numbered by");
                    right = b.left() - 14.0;
                }
                let mut x = r.left() + 50.0;
                x += put(ui, x, y, &name, bold(13.5), k.text, (right - x) * 0.5) + 8.0;
                if let Some(l) = self.tools.seasons(i) {
                    let l: Vec<&Season> = l.iter().filter(|s| s.season > 0 || !self.tools.no_specials).collect();
                    let (have, of) = (l.iter().map(|s| s.have).sum::<usize>(), l.iter().map(|s| s.listed).sum::<usize>());
                    x += put(ui, x, y, &format!("you have {} of {} episodes", thousands(have), thousands(of)), font(12.0), k.dim, right - x) + 16.0;
                    let r = Rect::from_x_y_ranges(x..=right.max(x), r.y_range());
                    bars(ui, r, self.tools.seasons(i).unwrap_or_default(), self.tools.no_specials, k);
                }
                if resp.clicked() && hit.is_none() {
                    hit = Some(Hit::Fold(i));
                }
            }
            Row::Whole(i, n) => {
                let s = &self.tools.seasons(*i)?[*n];
                let x = r.left() + 30.0;
                let w = put(ui, x, y, &format!("{} - ", title(self, *i)), font(12.5), k.faint, aired * 0.5);
                put(ui, x + w, y, &format!("Season {}: all {} episodes", s.season, s.missing.len()), font(12.5), k.text, aired - w - 40.0);
                put(ui, r.left() + aired, y, &day(&s.missing[0].aired), font(12.0), k.dim, 130.0);
                if link(ui, end, y, "long", "Show them", &format!("Show the episodes of season {}", s.season), k.text) {
                    hit = Some(Hit::Long(*i, s.season));
                }
            }
            Row::Missing(i, n, e) | Row::Unwanted(i, n, e) => {
                let gone = matches!(row, Row::Unwanted(..));
                let s = &self.tools.seasons(*i)?[*n];
                let e = if gone { &s.unwanted[*e] } else { &s.missing[*e] };
                let c = if gone { k.faint } else { k.text };
                let x = r.left() + 30.0;
                let w = put(ui, x, y, &format!("{} - ", title(self, *i)), font(12.5), k.faint, aired * 0.5);
                put(ui, x + w, y, &format!("S{:02}E{:02} - {}", s.season, e.number, e.title), font(12.5), c, aired - w - 40.0);
                put(ui, r.left() + aired, y, &day(&e.aired), font(12.0), if gone { k.faint } else { k.dim }, 130.0);
                let at = (s.season, e.number);
                let (word, says) = if gone { ("Don't ignore", "Count as missing again") } else { ("Ignore", "Ignore") };
                if link(ui, end, y, "turn", word, &format!("{says} S{:02}E{:02}", at.0, at.1), if free { c } else { k.faint }) && free {
                    hit = Some(Hit::Turn(*i, at));
                }
            }
            Row::More(i, n, more) => {
                let s = self.tools.seasons(*i)?[*n].season;
                let what = format!("{} more of season {s}", thousands(*more));
                put(ui, r.left() + 30.0, y, &what, font(12.0), k.dim, aired);
                if link(ui, end, y, "more", "Show them", &format!("Show {what}"), k.text) {
                    hit = Some(Hit::Long(*i, s));
                }
            }
            Row::Note(s, bad) => drop(put(ui, r.left() + 30.0, y, s, font(12.0), if *bad { k.warn } else { k.faint }, r.width() - 50.0)),
        }
        hit
    }

    pub fn gaps_ask(&mut self, which: &[usize]) {
        let list: Vec<Set> = which.iter().filter_map(|i| self.tools.sets.as_ref()?.get(*i)).cloned().collect();
        self.tools.report = None;
        self.start(Lane::Tools);
        self.work.gaps_ask(list, self.st.clone());
    }

    fn gaps_keep(&mut self) {
        let t = &self.tools;
        let mut jobs = Vec::new();
        for s in t.sets.iter().flatten() {
            if let Some(Ok(c)) = t.checked.get(&s.dir)
                && !c.saved
                && let Some((key, all)) = c.lists.get(c.by)
            {
                jobs.push((s.clone(), (*key).to_owned(), all.clone()));
            }
        }
        self.tools.report = None;
        self.start(Lane::Rename);
        self.work.gaps_keep(jobs);
    }

    /// Not wanted, or wanted after all. It is kept in the show's file at once.
    fn unwanted(&mut self, s: &Set, at: (u32, u32)) {
        let Some(Ok(c)) = self.tools.checked.get_mut(&s.dir) else { return };
        let mut un: BTreeSet<(u32, u32)> = c.lists[c.by].1.iter().flat_map(|x| x.unwanted.iter().map(|e| (x.season, e.number))).collect();
        if !un.remove(&at) {
            un.insert(at);
        }
        c.lists.iter_mut().for_each(|l| gaps::sort_out(&mut l.1, &un));
        c.saved = false;
        self.start(Lane::Rename);
        self.work.gaps_unwanted(s.clone(), un);
    }
}

impl Checked {
    pub fn count(&self, no_specials: bool) -> usize {
        self.lists.get(self.by).map_or(0, |(_, l)| l.iter().filter(|s| s.season > 0 || !no_specials).map(|s| s.missing.len()).sum())
    }
}
