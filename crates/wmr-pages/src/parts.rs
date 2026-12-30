//! What the pages and the setup share.

use std::collections::BTreeMap;
use std::path::PathBuf;

use eframe::egui::{self, Align, Color32, Id, Layout, Response, RichText, Stroke, Ui, vec2};
use wmr_core::convert::Parts;
use wmr_core::model::Kind;
use wmr_core::settings::{self, Settings};
use wmr_ui::theme::{Icon, bold, colors, font};
use wmr_ui::widgets::{badge, edit, icon_button, named, segmented};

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
    let at = ui.make_persistent_id(name);
    let mut show = ui.data(|d| d.get_temp::<bool>(at)).unwrap_or(false);
    let r = ui.add(wide(edit(text).password(!show), width - 64.0));
    named(&r, name);
    if ui.add(egui::Button::new(if show { "Hide" } else { "Show" }).min_size(vec2(56.0, 26.0))).clicked() {
        show = !show;
        ui.data_mut(|d| d.insert_temp(at, show));
    }
    r.changed()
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

/// What a page is about.
pub fn heading(ui: &mut Ui, title: &str, about: &str) {
    let k = colors(ui);
    ui.label(RichText::new(title).font(bold(26.0)).color(k.text));
    if !about.is_empty() {
        ui.add(egui::Label::new(RichText::new(about).size(14.0).color(k.dim)).wrap());
    }
    ui.add_space(8.0);
}

/// A heading over what belongs together.
pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(16.0);
    ui.label(RichText::new(title).font(bold(16.0)).color(colors(ui).text));
    ui.add_space(3.0);
}

/// Explaining text that wraps.
pub fn note(ui: &mut Ui, text: &str) -> Response {
    ui.add(egui::Label::new(RichText::new(text).size(12.5).color(colors(ui).dim)).wrap())
}

/// A calm block for what belongs together: raised, without an outline.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let fill = colors(ui).raised;
    let r =
        egui::Frame::new().fill(fill).corner_radius(10).inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            add(ui)
        });
    ui.add_space(4.0);
    r.inner
}

/// Between two rows of a [`card`].
pub fn split(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 7.0), egui::Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, colors(ui).line));
}

/// One of a few large things to choose.
pub struct Tile<'a> {
    pub title: &'a str,
    pub about: &'a str,
    pub on: bool,
    /// How many shares of its row it takes.
    pub wide: f32,
    /// Greyed out: it can't be pressed now.
    pub off: bool,
}

/// Large choices, so many in each row: rings, of which one is on, or boxes to tick. Gives what was pressed, and where
/// each is.
pub fn tiles(ui: &mut Ui, ticks: bool, rows: &[usize], all: &[Tile<'_>]) -> (Option<usize>, Vec<egui::Rect>) {
    const EDGE: f32 = 12.0;
    let k = colors(ui);
    let gap = 8.0;
    let full = ui.available_width();
    let (mut hit, mut at, mut n) = (None, Vec::new(), 0);
    ui.spacing_mut().item_spacing = vec2(gap, gap);
    for count in rows {
        let row = &all[n..n + count];
        let shares: f32 = row.iter().map(|t| t.wide).sum();
        // What takes two shares also takes the gap between them, so that rows line up.
        let share = (full - gap * (shares - 1.0)) / shares;
        let laid: Vec<_> = row
            .iter()
            .map(|t| {
                let w = share * t.wide + gap * (t.wide - 1.0);
                let fits = |size| {
                    let g = ui.painter().layout_no_wrap(t.title.to_owned(), bold(size), k.text);
                    (g.size().x <= w - EDGE * 2.0 - 20.0).then_some(g)
                };
                let small = || ui.painter().layout_no_wrap(t.title.to_owned(), bold(12.0), k.text);
                let title = fits(14.0).or_else(|| fits(13.0)).unwrap_or_else(small);
                (w, title, ui.painter().layout(t.about.to_owned(), font(12.5), k.dim, w - EDGE * 2.0))
            })
            .collect();
        let high = laid.iter().map(|l| l.2.size().y).fold(0.0, f32::max) + 20.0 + 4.0 + EDGE * 1.7;
        ui.horizontal(|ui| {
            for (t, (w, title, about)) in row.iter().zip(laid) {
                let (r, resp) = ui.allocate_exact_size(vec2(w, high), if t.off { egui::Sense::hover() } else { egui::Sense::click() });
                let role = if ticks { egui::Role::CheckBox } else { egui::Role::RadioButton };
                resp.widget_info(|| egui::WidgetInfo::selected(role, ui.is_enabled() && !t.off, t.on, t.title));
                let mut p = ui.painter().clone();
                if t.off {
                    p.multiply_opacity(0.45);
                }
                let p = &p;
                let fill = if t.on { k.raised.lerp_to_gamma(k.accent, 0.2) } else { k.raised };
                p.rect_filled(r, 10.0, if resp.hovered() && !t.off { fill.lerp_to_gamma(k.edge, 0.2) } else { fill });
                let y = r.top() + EDGE * 0.85 + 10.0;
                let m = egui::Rect::from_center_size(egui::pos2(r.right() - EDGE - 7.0, y), vec2(16.0, 16.0));
                let edge = Stroke::new(1.5, k.edge);
                match (ticks, t.on) {
                    (true, true) => {
                        p.rect_filled(m, 4.0, k.accent);
                        wmr_ui::theme::icon(p, m.shrink(3.0), Icon::Check, k.on_accent);
                    }
                    (true, false) => _ = p.rect_stroke(m, 4.0, edge, egui::StrokeKind::Inside),
                    (false, true) => {
                        p.circle_filled(m.center(), 8.0, k.accent);
                        p.circle_filled(m.center(), 3.0, k.on_accent);
                    }
                    (false, false) => _ = p.circle_stroke(m.center(), 7.25, edge),
                }
                p.galley(egui::pos2(r.left() + EDGE, y - title.size().y / 2.0), title, k.text);
                p.galley(egui::pos2(r.left() + EDGE, y + 14.0), about, k.dim);
                let resp = if t.off { resp } else { resp.on_hover_cursor(egui::CursorIcon::PointingHand) };
                if resp.clicked() {
                    hit = Some(at.len());
                }
                at.push(r);
            }
        });
        n += count;
    }
    (hit, at)
}

/// A setting on a line of its own: its name, and its control at the same place as in the others.
pub fn row<R>(ui: &mut Ui, title: &str, about: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let k = colors(ui);
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        let w = (ui.available_width() * 0.45).min(300.0);
        ui.allocate_ui_with_layout(vec2(w, 28.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.add_space(if about.is_empty() { 5.0 } else { 0.0 });
            ui.label(RichText::new(title).size(14.0).color(k.text));
            if !about.is_empty() {
                note(ui, about);
            }
        });
        add(ui)
    })
    .inner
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
        row(ui, label, "", |ui| {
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
    let k = colors(ui);
    edged(ui, |ui| {
        if *on {
            let w = &mut ui.visuals_mut().widgets;
            for w in [&mut w.inactive, &mut w.hovered, &mut w.active] {
                (w.bg_fill, w.bg_stroke, w.fg_stroke) = (k.accent, Stroke::NONE, Stroke::new(1.5, k.on_accent));
            }
        }
        wmr_ui::widgets::check(ui, on, RichText::new(label).size(14.0).color(k.text)).changed()
    })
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
    ui.label(RichText::new(text).font(bold(14.0)).color(colors(ui).text))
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
    let g = ui.painter().layout_no_wrap(text.to_owned(), font(13.0), colors(ui).on_accent);
    g.size().x + ui.spacing().button_padding.x * 2.0
}

/// A line to type in that is exactly this wide.
pub fn wide(e: egui::TextEdit<'_>, width: f32) -> egui::TextEdit<'_> {
    e.min_size(vec2(width, 26.0)).desired_width(width - 8.0).align(egui::Align2::LEFT_CENTER)
}

/// A folder to type or choose. True when changed.
pub fn folder(ui: &mut Ui, label: &str, path: &mut String, hint: &str) -> bool {
    let mut changed = false;
    spot(ui, label, |ui| {
        row(ui, label, "", |ui| {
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
    spot(ui, label, |ui| described(ui, on, label, about))
}

/// The same, for what the search has another name for.
pub fn described(ui: &mut Ui, on: &mut bool, label: &str, about: &str) -> bool {
    ui.scope(|ui| {
        // The words belong to the box: closer to it than to the next one.
        ui.spacing_mut().interact_size.y = 20.0;
        ui.spacing_mut().item_spacing.y = 1.0;
        let c = tick(ui, on, label);
        ui.horizontal_top(|ui| {
            ui.add_space(21.0);
            note(ui, about);
        });
        c
    })
    .inner
}
