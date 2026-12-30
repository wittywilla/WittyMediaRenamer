//! The window before a conversion: what lies inside the files, to take out or leave. Also on its own.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use eframe::egui::{self, Align, Layout, RichText, ScrollArea, vec2};
use wmr_core::extract::{Part, Took, What};
use wmr_core::job::Item;
use wmr_ui::theme::{bold, colors};
use wmr_ui::widgets::{callout, cut, note, primary, progress};

use crate::app::App;
use crate::bars::files;
use crate::work::{Id, Lane};

/// A line in the window: a kind and a language of many files, or one part of a single one.
type Key = (What, String, Option<usize>);

pub struct Inside {
    pub list: Vec<(Id, Arc<Item>)>,
    pub parts: HashMap<Id, Vec<Part>>,
    pub bad: Vec<String>,
    /// Lines that were changed from what is usual.
    turned: BTreeSet<Key>,
    /// Convert afterwards.
    convert: bool,
    /// Taking out has begun.
    pub taking: bool,
    pub took: Took,
}

fn key(p: &Part, n: usize, single: bool) -> Key {
    let l = if p.language == "und" { String::new() } else { p.language.clone() };
    (p.what, l, single.then_some(n))
}

impl Inside {
    fn lines(&self) -> BTreeMap<Key, (usize, usize, String)> {
        let single = self.list.len() == 1;
        let mut out: BTreeMap<Key, (usize, usize, String)> = BTreeMap::new();
        for v in self.parts.values() {
            let mut seen = BTreeSet::new();
            for (n, p) in v.iter().enumerate() {
                let k = key(p, n, single);
                let e = out.entry(k.clone()).or_insert_with(|| (0, 0, p.about.clone()));
                e.0 += 1;
                e.1 += usize::from(seen.insert(k));
            }
        }
        out
    }

    /// Sound tracks are large and few want tags: those start unticked, and `turned` turns them on.
    fn is_on(&self, k: &Key) -> bool {
        let usual = !matches!(k.0, What::Audio | What::Tags);
        usual != self.turned.contains(k)
    }

    fn wanted(&self) -> Vec<(Id, Arc<Item>, Vec<Part>)> {
        let single = self.list.len() == 1;
        self.list
            .iter()
            .filter_map(|(id, it)| {
                let v: Vec<Part> = self.parts.get(id)?.iter().enumerate().filter(|(n, p)| self.is_on(&key(p, *n, single))).map(|(_, p)| p.clone()).collect();
                (!v.is_empty()).then(|| (*id, it.clone(), v))
            })
            .collect()
    }
}

impl App {
    /// Looks into the chosen files and shows what they hold. With `convert`, the conversion comes after it.
    pub fn look_inside(&mut self, convert: bool) {
        // Songs hold covers and tags as well.
        let song = |r: &crate::app::Row| crate::subs_page::has_chapters(r) || wmr_core::detect::AUDIO.contains(&wmr_core::text::ext_of(&r.item.path.to_string_lossy()).as_str());
        let list: Vec<_> = if convert { self.works() } else { self.rows.iter().filter(|r| self.takes(r) && song(r)).map(|r| (r.id, r.item.clone())).collect() };
        if list.is_empty() && !convert && !self.held_up() {
            self.toast("Nothing ticked is a video or a song, so there is nothing to copy out", false);
        }
        if list.is_empty() || self.held_up() {
            return;
        }
        self.preview.stop();
        self.start(Lane::Extract);
        self.work.look_inside(list.clone());
        self.inside = Some(Inside { list, parts: HashMap::new(), bad: Vec::new(), turned: BTreeSet::new(), convert, taking: false, took: Took::default() });
    }

    /// Taking out is over: say what came of it, and go on to what was asked for.
    pub fn took_out(&mut self) {
        let Some(w) = self.inside.take_if(|w| w.taking) else { return };
        let (n, x) = (w.took.made.len(), w.took.failed.len());
        let mut text = format!("{} copied out", files(n));
        if w.took.there > 0 {
            text += &format!(", {} were there already", w.took.there);
        }
        if x > 0 {
            text += &format!(", {x} not");
        }
        self.problems.extend(w.took.failed.iter().cloned());
        let stopped = w.took.failed.iter().any(|f| f.ends_with("Stopped"));
        self.toast(text, x == 0);
        if w.convert && !stopped {
            self.convert_now(w.list);
        }
    }

    fn convert_now(&mut self, list: Vec<(Id, Arc<Item>)>) {
        if let Some(p) = self.presets.get(self.preset).cloned() {
            self.start(Lane::Convert);
            self.work.convert(list, p, self.st.clone(), self.st.metadata);
        }
    }

    pub fn inside_window(&mut self, ctx: &egui::Context) {
        if self.inside.is_none() {
            return;
        }
        let looking = self.is_busy(Lane::Extract);
        let at = self.progress.get(&Lane::Extract).cloned();
        let Some(w) = &mut self.inside else { return };
        let (mut take, mut skip, mut close) = (false, false, false);
        let m = egui::Modal::new(egui::Id::unique("inside")).show(ctx, |ui| {
            let k = colors(ui);
            ui.set_width(500.0);
            let one = (w.list.len() == 1).then(|| w.list[0].1.name());
            ui.label(RichText::new(if !w.convert { "Extract tracks" } else if w.lines().keys().any(|k| k.0 == What::Subtitle) { "The new video might lose its subtitles. Save a copy first?" } else { "The new video might lose some parts. Save a copy first?" }).font(bold(18.0)));
            cut(ui, RichText::new(one.unwrap_or_else(|| files(w.list.len()))).color(k.dim));
            if w.convert {
                note(ui, "What is ticked is saved as files beside the video, before it is converted.");
            }
            ui.add_space(2.0);
            if looking {
                let (s, f) = at.unwrap_or(("Looking inside…".into(), 0.0));
                progress(ui, f, &s, ui.available_width());
            }
            let lines = w.lines();
            if lines.is_empty() && !looking {
                note(ui, "There is nothing in here besides picture and sound.");
            }
            let single = w.list.len() == 1;
            ui.add_enabled_ui(!w.taking, |ui| {
                let h = (ctx.content_rect().height() - 260.0).clamp(120.0, 330.0);
                ScrollArea::vertical().max_height(h).auto_shrink([false, true]).show(ui, |ui| {
                    for what in What::ALL {
                        let of: Vec<_> = lines.iter().filter(|(k, _)| k.0 == what).collect();
                        if of.is_empty() {
                            continue;
                        }
                        let on = of.iter().filter(|(k, _)| w.is_on(k)).count();
                        let mut all = on == of.len();
                        ui.horizontal(|ui| {
                            let total: usize = of.iter().map(|(_, l)| l.0).sum();
                            if wmr_ui::widgets::check(ui, &mut all, RichText::new(what.label()).font(bold(13.0))).changed() {
                                for (k, _) in &of {
                                    if w.is_on(k) != all && !w.turned.remove(*k) {
                                        w.turned.insert((*k).clone());
                                    }
                                }
                            }
                            if !single {
                                ui.colored_label(k.dim, format!("{total} in {}", files(of.iter().map(|(_, l)| l.1).max().unwrap_or(0))));
                            }
                            if what == What::Audio {
                                ui.colored_label(k.faint, "besides the first of each file");
                            }
                        });
                        // One line with nothing more to say is the heading over again.
                        if of.len() == 1 && !single && of[0].0.1.is_empty() {
                            continue;
                        }
                        let row = |ui: &mut egui::Ui, w: &mut Inside, key: &Key, l: &(usize, usize, String)| {
                            let mut on = w.is_on(key);
                            let lang = if key.1.is_empty() { "No language".to_owned() } else { key.1.to_uppercase() };
                            let text = match (single, key.1.is_empty()) {
                                (true, true) => l.2.clone(),
                                (true, false) => format!("{lang}  {}", l.2),
                                _ => format!("{lang} {}", l.0),
                            };
                            if wmr_ui::widgets::check(ui, &mut on, text).changed() && !w.turned.remove(key) {
                                w.turned.insert(key.clone());
                            }
                        };
                        ui.indent(what.label(), |ui| {
                            if single {
                                of.iter().for_each(|(k, l)| row(ui, w, k, l));
                            } else {
                                ui.horizontal_wrapped(|ui| of.iter().for_each(|(k, l)| row(ui, w, k, l)));
                            }
                        });
                    }
                });
            });
            if !w.bad.is_empty() {
                callout(ui, k.warn, |ui| {
                    note(ui, &format!("{} couldn't be read: {}", files(w.bad.len()), w.bad[0]));
                });
            }
            ui.add_space(4.0);
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 26.0), Layout::right_to_left(Align::Center), |ui| {
                let n: usize = w.wanted().iter().map(|(.., v)| v.len()).sum();
                let ready = !looking && !w.taking;
                let text = match (w.convert, n) {
                    (true, 0) => "Convert".to_owned(),
                    (true, n) => format!("Copy out {n} and convert"),
                    (false, n) => format!("Copy out {n}"),
                };
                if primary(ui, &text, ready && (n > 0 || w.convert)).clicked() {
                    if n > 0 { take = true } else { skip = true }
                }
                let button = |ui: &mut egui::Ui, on, t: &str| ui.add_enabled(on, egui::Button::new(t).min_size(vec2(0.0, 26.0))).clicked();
                if w.convert && n > 0 && button(ui, ready, "Only convert") {
                    skip = true;
                }
                if button(ui, true, if w.taking { "Stop" } else { "Cancel" }) {
                    close = true;
                }
            });
        });
        close |= m.should_close() && !w.taking;
        if close {
            self.work.stop(Lane::Extract);
            // While it is taking out, its end closes the window.
            if !w.taking {
                self.inside = None;
            }
        } else if take {
            w.taking = true;
            let list = w.wanted();
            self.start(Lane::Extract);
            self.work.take_out(list);
        } else if skip && let Some(w) = self.inside.take() {
            self.convert_now(w.list);
        }
    }
}
