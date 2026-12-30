//! The Convert page: how much smaller files get, and what becomes of new files that look wrong.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Color32, Margin, RichText, Ui, vec2};
use wmr_core::convert::{Made, Preset};
use wmr_core::estimate::{self, Measured, Sizes};
use wmr_core::text::size;
use wmr_ui::theme::{Colors, Icon, bold, colors, font, icon};
use wmr_ui::widgets::{callout, note, segmented};

use crate::app::{App, Row, Tab};
use crate::bars::files;
use crate::work::{Id, Lane};

/// A new file that waits until a person says what becomes of it.
#[derive(Debug, Clone)]
pub struct Held {
    pub made: Made,
    /// The name it gets when it is kept.
    pub out: PathBuf,
    pub preset: Preset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fate {
    Keep,
    Again,
    Discard,
}

/// What is measured, and for which preset it was reckoned.
#[derive(Default)]
pub struct Measuring {
    pub open: usize,
    /// Nothing is left to ask for until the list changes.
    pub over: bool,
    pub preset: Option<usize>,
}

/// So many at once: a list can be long, and what is in sight comes first.
const BATCH: usize = 16;

fn reckon(r: &mut Row, p: Option<&Preset>) {
    r.est = r.meas.as_ref().zip(p).map(|((_, m), p)| m.clone().and_then(|m| estimate::of(&m, p)));
}

impl App {
    /// Asks for the measures that are missing. Called before each picture.
    pub fn measure(&mut self) {
        if self.tab != Tab::Convert {
            return;
        }
        if self.saving.preset != Some(self.preset) {
            self.saving.preset = Some(self.preset);
            let p = self.presets.get(self.preset).cloned();
            self.rows.iter_mut().for_each(|r| reckon(r, p.as_ref()));
        }
        if self.saving.open > 0 || self.saving.over || self.held_up() {
            return;
        }
        let first = if self.laid == wmr_core::settings::Layout::Covers { self.groups.first } else { (self.scrolled / crate::table::H) as usize }.min(self.view.len());
        let seen = first..first + 40;
        let next: Vec<(Id, PathBuf, u64)> = (first..self.view.len())
            .chain(0..first)
            .filter_map(|n| Some((n, self.rows.get(*self.view.get(n)?)?)))
            .filter(|(n, r)| (r.item.picked || self.sel.contains(&r.id) || seen.contains(n)) && r.meas.as_ref().is_none_or(|m| m.0 != r.item.size))
            .take(BATCH)
            .map(|(_, r)| (r.id, r.item.path.clone(), r.item.size))
            .collect();
        self.saving.over = next.is_empty();
        self.saving.open = next.len();
        if !next.is_empty() {
            self.work.measure(next);
        }
    }

    pub fn measured(&mut self, id: Id, of: u64, m: Result<Measured, String>) {
        self.saving.open = self.saving.open.saturating_sub(1);
        if let Some(i) = self.at(id) {
            self.rows[i].meas = Some((of, m));
            reckon(&mut self.rows[i], self.presets.get(self.preset));
        }
    }

    pub fn was_made(&mut self, id: Id, h: Held) {
        let Some(i) = self.at(id) else { return };
        let r = &mut self.rows[i];
        if h.made.doubts.is_empty() {
            (r.conv, r.real) = (Some(Ok(1.0)), Some(h.made.sizes));
        } else {
            (r.conv, r.real) = (None, None);
            r.held = Some(Box::new(h));
        }
        self.dirty = true;
    }

    pub fn was_settled(&mut self, id: Id, kept: bool, r: Result<(), String>) {
        let Some(i) = self.at(id) else { return };
        match r {
            Ok(()) => {
                let h = self.rows[i].held.take();
                if kept {
                    (self.rows[i].conv, self.rows[i].real) = (Some(Ok(1.0)), h.map(|h| h.made.sizes));
                }
            }
            Err(e) => self.toast(e, false),
        }
        self.see_new = None;
        self.dirty = true;
    }

    /// What becomes of new files that were held back.
    pub fn settle_held(&mut self, ids: &[Id], fate: Fate) {
        if self.held_up() {
            return;
        }
        // The player may have one of them open.
        self.preview.stop();
        let list: Vec<_> = self.rows.iter().filter(|r| ids.contains(&r.id)).filter_map(|r| Some((r.id, r.item.clone(), r.held.as_deref()?.clone()))).collect();
        let list: Vec<_> = if fate == Fate::Again { list.into_iter().filter(|(_, _, h)| estimate::gentler(&h.preset).is_some()).collect() } else { list };
        if !list.is_empty() {
            self.start(Lane::Convert);
            self.work.settle(list, fate, self.st.clone(), self.st.metadata);
        }
    }

    pub fn held_ids(&self) -> Vec<Id> {
        self.rows.iter().filter(|r| r.held.is_some()).map(|r| r.id).collect()
    }

    /// A row's place on the pages that aren't about names: words, their color, and fainter words after them.
    pub fn tells(&self, r: &Row, k: &Colors, faint: Color32) -> (String, Color32, String) {
        let job = |n: &Option<Result<String, String>>| match n {
            Some(Ok(s)) => (s.clone(), k.good, String::new()),
            Some(Err(e)) => (e.clone(), k.warn, String::new()),
            None => ("Not searched yet".into(), faint, String::new()),
        };
        match self.tab {
            Tab::Subtitles if !crate::subs_page::is_video(r) => return ("Not a video".into(), faint, String::new()),
            Tab::Subtitles if !r.slots.is_empty() => {
                let (s, good) = crate::subs_page::sums(&r.slots);
                return (s, if good { k.good } else { k.warn }, String::new());
            }
            Tab::Subtitles => return job(&r.sub_note),
            Tab::Chapters => return job(&r.set_note),
            _ => {}
        }
        if let Some(h) = &r.held {
            return (format!("Held back: {}", h.made.doubts[0]), k.warn, String::new());
        }
        let larger = |s: Sizes, c: Color32| if s.saves() < 0.0 { k.warn } else { c };
        match (&r.conv, &r.real, &r.est) {
            (Some(Err(e)), ..) => (e.clone(), k.bad, String::new()),
            (Some(Ok(f)), ..) if *f < 1.0 => (format!("{:.0}%", f * 100.0), k.dim, String::new()),
            (Some(Ok(_)), Some(s), _) if s.before > 0 => (format!("Converted, {}", s.said(true)), larger(*s, k.good), format!("{} to {}", size(s.before), size(s.after))),
            (Some(Ok(_)), ..) => ("Converted".into(), k.good, String::new()),
            (None, _, Some(Ok(s))) => (s.said(false), larger(*s, if r.item.picked { k.text } else { k.dim }), format!("{}, {} to {}", worst(*s), size(s.before), size(s.after))),
            (None, _, Some(Err(_))) => ("–".into(), faint, String::new()),
            (None, _, None) => (if self.saving.over { "–" } else { "Measuring" }.into(), faint, String::new()),
        }
    }

    /// In full, for the tooltip.
    pub fn tells_all(&self, r: &Row) -> String {
        if self.tab != Tab::Convert {
            return r.says();
        }
        match (&r.held, &r.conv, &r.est) {
            (Some(h), ..) => format!("Held back. {}. The original is untouched", h.made.doubts.join(". ")),
            (_, Some(Err(e)), _) => e.clone(),
            (_, None, Some(Ok(s))) => format!("An estimate: {}, {}", s.said(false), s.said_worst()),
            (_, None, Some(Err(e))) => format!("How much it saves isn't known: {e}"),
            (_, None, None) => "Not measured yet".into(),
            _ => "The new file was made. The old one is still there".into(),
        }
    }

    /// Of these rows together: before and after, how many are known, how many there are, and whether all are done.
    pub fn saved<'a>(rows: impl Iterator<Item = &'a Row>) -> (Sizes, usize, usize, bool) {
        let (mut sum, mut known, mut all, mut real) = (Vec::new(), 0, 0, true);
        for r in rows {
            all += 1;
            let s = r.real.filter(|_| r.conv == Some(Ok(1.0)));
            real &= s.is_some();
            if let Some(s) = s.or_else(|| r.est.as_ref()?.as_ref().ok().copied()) {
                known += 1;
                sum.push(s);
            }
        }
        (sum.into_iter().sum(), known, all, real)
    }

    /// Beside the button: what all of it saves.
    pub fn saved_words(&self, ui: &mut Ui) {
        let k = colors(ui);
        let (s, known, all, real) = App::saved(self.rows.iter().filter(|r| self.takes(r)));
        if all == 0 || known == 0 {
            return;
        }
        let mut a = s.said(real);
        a[..1].make_ascii_uppercase();
        let mut b = format!("{} to {}", size(s.before), size(s.after));
        if !real {
            b = format!("{b}, {}", worst(s));
        }
        if known < all {
            b = format!("{b} ({known} of {all})");
        }
        let tip = if real { "What the new files take" } else { "An estimate. Presets that aim at a quality can't be told exactly. In brackets: how many could be measured" };
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(RichText::new(a).font(bold(12.0)).color(if s.saves() < 0.0 { k.warn } else { k.text })).on_hover_text(tip);
            ui.add(egui::Label::new(RichText::new(b).font(font(12.0)).color(k.dim)).truncate());
        });
    }

    /// Above the list while new files wait.
    pub fn held_strip(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let n = self.counts.held;
        egui::Frame::new().fill(k.warn.gamma_multiply(0.10)).inner_margin(Margin::symmetric(8, 3)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.set_min_size(vec2(ui.available_width(), 30.0));
                let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), egui::Sense::hover());
                icon(ui.painter(), r, Icon::Warn, k.warn);
                let short = format!("{n} held back");
                let long = format!("{n} new file{} wrong and {} held back. The originals are untouched", if n == 1 { " looks" } else { "s look" }, if n == 1 { "is" } else { "are" });
                ui.label(if ui.available_width() < 760.0 { &short } else { &long }).on_hover_text(&long);
                let ids = self.held_ids();
                self.fates(ui, &ids, " all");
            });
        });
    }

    fn fates(&mut self, ui: &mut Ui, ids: &[Id], all: &str) {
        let free = !self.held_up();
        let gentler = self.rows.iter().filter(|r| ids.contains(&r.id)).any(|r| r.held.as_ref().is_some_and(|h| estimate::gentler(&h.preset).is_some()));
        for (fate, name, tip, on) in [
            (Fate::Keep, format!("Keep{all}"), "It is right as it is", true),
            (Fate::Again, "Try again, better quality".into(), if gentler { "The held file goes, and a better one is made" } else { "This preset has no quality to raise" }, gentler),
        ] {
            if ui.add_enabled(free && on, egui::Button::new(name)).on_hover_text(tip).on_disabled_hover_text(tip).clicked() {
                self.settle_held(ids, fate);
            }
        }
        let n = ids.len();
        let name = if n == 1 { "Delete the new file…".to_owned() } else { format!("Delete {n} new files…") };
        // A menu's button doesn't go to the next line by itself.
        if ui.layout().main_wrap() && ui.painter().layout_no_wrap(name.clone(), font(13.0), egui::Color32::WHITE).size().x + 24.0 > ui.available_size_before_wrap().x {
            ui.end_row();
        }
        ui.add_enabled_ui(free, |ui| {
            let k = colors(ui);
            ui.menu_button(RichText::new(name).color(k.bad), |ui| {
                ui.set_max_width(260.0);
                note(ui, "Deleted for good. Your originals stay.");
                if ui.button(if n == 1 { "Delete it".to_owned() } else { format!("Delete {n} files") }).clicked() {
                    self.settle_held(ids, Fate::Discard);
                    ui.close();
                }
            });
        });
    }

    /// In the details: why, a look at both files, and what to do.
    pub fn side_held(&mut self, ui: &mut Ui, i: usize, k: &Colors) {
        let Some(h) = self.rows[i].held.clone() else { return };
        let id = self.rows[i].id;
        callout(ui, k.warn, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Held back").font(bold(13.0)));
                let s = h.made.sizes;
                if s.before > 0 {
                    note(ui, &format!("{} to {}, {}", size(s.before), size(s.after), s.said(true)));
                }
            });
            for d in &h.made.doubts {
                note(ui, d);
            }
            let ids: Vec<Id> = if self.sel.len() > 1 { self.held_ids().into_iter().filter(|x| self.sel.contains(x)).collect() } else { vec![id] };
            let all = if ids.len() > 1 { format!(" {}", files(ids.len())) } else { String::new() };
            // In one line where there is room for it, so that nothing has to be scrolled to.
            let wide = ui.available_width() > 560.0;
            let look = |a: &mut App, ui: &mut Ui| {
                let mut new = a.see_new == Some(id);
                if segmented(ui, &mut new, &[(false, "Original", "Look at the old file"), (true, "New file", "Look at the one that was made")]) {
                    a.preview.stop();
                    a.see_new = new.then_some(id);
                }
            };
            if !wide {
                look(self, ui);
            }
            ui.horizontal_wrapped(|ui| {
                if wide {
                    look(self, ui);
                }
                self.fates(ui, &ids, &all);
            });
        });
        ui.add_space(4.0);
    }

    /// The file that is looked at: the new one when that was asked for.
    pub fn film_path(&self, i: usize) -> PathBuf {
        let r = &self.rows[i];
        match &r.held {
            Some(h) if self.see_new == Some(r.id) => h.made.path.clone(),
            _ => r.item.path.clone(),
        }
    }
}

/// "at least 25%": what it is of was said before.
fn worst(s: Sizes) -> String {
    let w = s.said_worst();
    if s.saves() > 0.0 { w.trim_end_matches(" smaller").to_owned() } else { w }
}

pub type Settling = Vec<(Id, Arc<wmr_core::job::Item>, Held)>;
