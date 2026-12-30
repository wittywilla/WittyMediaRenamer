//! What the pages and the setup share.

use std::collections::BTreeMap;
use std::path::PathBuf;

use eframe::egui::{self, Align, Color32, Id, Layout, Response, RichText, Stroke, Ui, vec2};
use wmr_core::convert::Parts;
use wmr_core::model::Kind;
use wmr_core::settings::{self, Settings};
use wmr_ui::theme::{Icon, bold, colors, font};
use wmr_ui::widgets::{badge, edit, field, icon_button, named, secret, segmented};

use crate::{Ask, Versions};

pub struct Tool {
    pub path: PathBuf,
    pub version: String,
    pub bundled: bool,
}

/// What is kept between frames.
pub struct Held {
    /// Patterns as typed, also while they are wrong.
    pub typed: crate::naming::Typed,
    /// The kind whose names are being changed.
    pub kind: Kind,
    /// A name for a preset being typed: is it to rename the one in use, and why the last didn't do.
    pub naming: Option<(bool, String, Option<String>)>,
    /// The pattern typed in last: words go there.
    pub user: String,
    pub password: String,
    pub signing: bool,
    pub signed: Option<Result<(), String>>,
    pub token: Option<String>,
    pub looked: bool,
    /// None until the app has looked.
    pub parts: Option<Parts>,
    pub tools: BTreeMap<&'static str, Option<Tool>>,
    pub guide: bool,
    pub clearing: bool,
    pub portable: bool,
    pub text: usize,
    pub lines: Vec<&'static str>,
}

impl Held {
    pub fn new(_: &Settings) -> Held {
        Held {
            typed: crate::naming::Typed::default(),
            kind: Kind::Episode,
            naming: None,
            user: String::new(),
            password: String::new(),
            signing: false,
            signed: None,
            token: None,
            looked: false,
            parts: None,
            tools: BTreeMap::new(),
            guide: false,
            clearing: false,
            portable: settings::is_portable(),
            text: usize::MAX,
            lines: Vec::new(),
        }
    }

    pub fn tools(&mut self, parts: Parts, versions: Versions) {
        self.looked = true;
        self.parts = Some(parts);
        self.tools = versions
            .into_iter()
            .map(|(n, v)| {
                let v = v.map(|(path, version)| Tool { bundled: wmr_core::tools::is_bundled(&path), path, version });
                (n, v)
            })
            .collect();
    }

    pub fn signed_in(&mut self, r: Result<String, String>) {
        self.signing = false;
        self.signed = Some(r.map(|t| self.token = Some(t)));
    }

    pub fn take_token(&mut self, st: &mut Settings, asks: &mut Vec<Ask>) {
        if let Some(t) = self.token.take() {
            st.opensubtitles_token = t;
            asks.push(Ask::Changed);
        }
    }
}

/// What a page works with.
pub struct Cx<'a> {
    pub st: &'a mut Settings,
    pub asks: &'a mut Vec<Ask>,
    pub held: &'a mut Held,
}

impl Cx<'_> {
    pub fn changed(&mut self) {
        if !self.asks.contains(&Ask::Changed) {
            self.asks.push(Ask::Changed);
        }
    }

    pub fn look(&mut self) {
        if !self.held.looked {
            self.held.looked = true;
            self.asks.push(Ask::CheckTools);
        }
    }
}

/// A hidden key, named to screen readers.
pub fn key_edit(ui: &mut Ui, name: &str, text: &mut String, width: f32) -> bool {
    // The shared control gives no response back, but its text box takes the next id.
    let id = ui.next_auto_id();
    let changed = secret(ui, name, text, "", width);
    ui.ctx().accesskit_node_builder(id, |n| n.set_label(name));
    changed
}

#[derive(Clone, Copy)]
pub struct Goal {
    pub label: &'static str,
    pub until: Option<f64>,
}

pub fn goal_id() -> Id {
    Id::unique("wmr-pages goal")
}

/// Scrolls to a setting and marks it for a moment.
pub fn seek(ui: &Ui, label: &'static str) {
    ui.data_mut(|d| d.insert_temp(goal_id(), Goal { label, until: None }));
    ui.ctx().request_repaint();
}

/// The place of a setting that the search can go to.
pub fn spot<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let r = ui.scope(add);
    let Some(g) = ui.data(|d| d.get_temp::<Goal>(goal_id())).filter(|g| g.label == label) else { return r.inner };
    let now = ui.input(|i| i.time);
    let until = g.until.unwrap_or_else(|| {
        r.response.scroll_to_me(Some(Align::Center));
        ui.data_mut(|d| d.insert_temp(goal_id(), Goal { until: Some(now + 1.6), ..g }));
        now + 1.6
    });
    if now < until {
        let s = Stroke::new(1.5, colors(ui).accent);
        ui.painter().rect_stroke(r.response.rect.expand(2.0), 5.0, s, egui::StrokeKind::Inside);
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(until - now));
    } else {
        ui.data_mut(|d| d.remove::<Goal>(goal_id()));
    }
    r.inner
}

/// A framed block for one thing.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let k = colors(ui);
    egui::Frame::new()
        .stroke(Stroke::new(1.0, k.line))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(9, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

type Group = fn(&mut Ui, &mut Cx<'_>);

/// Groups in one column, or in two where there is room.
pub fn flow(ui: &mut Ui, cx: &mut Cx<'_>, left: &[Group], right: &[Group]) {
    if ui.available_width() < 780.0 {
        for g in left.iter().chain(right) {
            g(ui, cx);
        }
        return;
    }
    let w = (ui.available_width() - 20.0) / 2.0;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 20.0;
        for all in [left, right] {
            ui.allocate_ui_with_layout(vec2(w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing.x = 6.0;
                for g in all {
                    g(ui, cx);
                }
            });
        }
    });
}

/// A label and one of a few, on one line.
pub fn pick<T: PartialEq + Copy>(ui: &mut Ui, label: &str, now: &mut T, all: &[(T, &str, &str)]) -> bool {
    pick_and(ui, label, now, all, |_, _| {})
}

/// The same, with something after it.
pub fn pick_and<T: PartialEq + Copy>(
    ui: &mut Ui,
    label: &str,
    now: &mut T,
    all: &[(T, &str, &str)],
    more: impl FnOnce(&mut Ui, &mut T),
) -> bool {
    ui.scope(|ui| {
        // The frame around the choices is a little higher than a row: both are given its height.
        ui.spacing_mut().interact_size.y = 26.0;
        field(ui, label, |ui| {
            ui.spacing_mut().interact_size.y = 20.0;
            let hit = segmented(ui, now, all);
            ui.spacing_mut().interact_size.y = 24.0;
            more(ui, now);
            hit
        })
    })
    .inner
}

/// Boxes and rings to tick, with an edge that is seen when they are empty.
pub fn edged<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let k = colors(ui);
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets.inactive;
        w.bg_fill = k.bg;
        w.bg_stroke = Stroke::new(1.0, k.faint);
        add(ui)
    })
    .inner
}

pub fn tick(ui: &mut Ui, on: &mut bool, label: &str) -> bool {
    edged(ui, |ui| ui.checkbox(on, label).changed())
}

/// Rows of small text, closer together than rows of controls.
pub fn dense<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 17.0;
        ui.spacing_mut().item_spacing.y = 3.0;
        add(ui)
    })
    .inner
}

/// The rest of a row, from the right.
pub fn at_right<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.with_layout(Layout::right_to_left(Align::Center), add).inner
}

pub fn strong(ui: &mut Ui, text: &str) -> Response {
    ui.label(RichText::new(text).font(bold(12.5)).color(colors(ui).text))
}

/// Something that is as wide as it is told, whatever is in it.
pub fn cell<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let h = ui.spacing().interact_size.y;
    ui.allocate_ui_with_layout(vec2(width, h), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_width(width);
        ui.set_max_width(width);
        add(ui)
    })
    .inner
}

/// A [`badge`] that screen readers can read.
pub fn tag(ui: &mut Ui, text: &str, color: Color32) {
    let r = badge(ui, text, color);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
}

/// How wide a button with these words is.
pub fn button_width(ui: &Ui, text: &str) -> f32 {
    let g = ui.painter().layout_no_wrap(text.to_owned(), font(12.5), Color32::WHITE);
    g.size().x + ui.spacing().button_padding.x * 2.0
}

/// A line to type in that is exactly this wide.
pub fn wide(e: egui::TextEdit<'_>, width: f32) -> egui::TextEdit<'_> {
    e.min_size(vec2(width, 24.0)).desired_width(width - 8.0).align(egui::Align2::LEFT_CENTER)
}

/// A folder to type or choose. True when changed.
pub fn folder(ui: &mut Ui, label: &str, path: &mut String, hint: &str) -> bool {
    let mut changed = false;
    spot(ui, label, |ui| {
        field(ui, label, |ui| {
            let gap = ui.spacing().item_spacing.x;
            let clear = if path.is_empty() { 0.0 } else { 24.0 + gap };
            let w = ui.available_width() - button_width(ui, "Choose…") - gap - clear;
            let r = ui.add(wide(edit(path), w).hint_text(hint));
            named(&r, label);
            changed |= r.changed();
            let b = ui.button("Choose…");
            named(&b, &format!("{label}: choose a folder"));
            if b.clicked()
                && let Some(p) = pick_folder(path)
            {
                *path = p.to_string_lossy().into_owned();
                changed = true;
            }
            if clear > 0.0 && icon_button(ui, Icon::Cross, &format!("{label}: clear")).clicked() {
                path.clear();
                changed = true;
            }
        });
    });
    changed
}

pub fn pick_folder(from: &str) -> Option<PathBuf> {
    let d = rfd::FileDialog::new();
    if from.trim().is_empty() { d } else { d.set_directory(from.trim()) }.pick_folder()
}

/// A switch with what it does under it. True when changed.
pub fn switch(ui: &mut Ui, on: &mut bool, label: &str, about: &str) -> bool {
    spot(ui, label, |ui| {
        let c = tick(ui, on, label);
        ui.horizontal_top(|ui| {
            ui.add_space(21.0);
            wmr_ui::widgets::note(ui, about);
        });
        c
    })
}
