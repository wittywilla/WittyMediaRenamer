//! The wall of covers at the left: every title in the list by its poster, those that wait for a person first.

use std::path::PathBuf;

use eframe::egui::{self, Color32, Key, Modifiers as M, Rect, Role, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use wmr_core::model::Kind;
use wmr_ui::theme::{Colors, Icon, bold, colors, font, icon};
use wmr_ui::tour::Mark;

use crate::app::{App, Filter, Tab};
use crate::bars::{files, thousands};
use crate::keys::written;

pub const MARGIN: f32 = 16.0;
const GAP: f32 = 12.0;

/// How many covers stand side by side, and how large each is.
fn shelf(small: bool) -> (usize, Vec2) {
    if small { (2, vec2(58.0, 87.0)) } else { (3, vec2(80.0, 120.0)) }
}

pub fn wide(small: bool) -> f32 {
    let (n, c) = shelf(small);
    n as f32 * (c.x + GAP) - GAP + 2.0 * MARGIN
}

/// A cover, or a plain sleeve with the title written on it.
pub fn cover(app: &mut App, ui: &Ui, r: Rect, title: &str, url: &str) {
    if app.results.has(url) {
        return app.results.draw(ui, r, url);
    }
    let k = colors(ui);
    let p = ui.painter();
    let own = crate::table::color_of(title);
    p.rect_filled(r, 4.0, own.lerp_to_gamma(Color32::BLACK, 0.55));
    // The fold at the back of a sleeve.
    p.rect_filled(Rect::from_min_size(r.min, vec2(4.0, r.height())), egui::CornerRadius { nw: 4, sw: 4, ne: 0, se: 0 }, own.lerp_to_gamma(Color32::BLACK, 0.25));
    let room = r.width() - 16.0;
    let longest = title.split_whitespace().map(|w| p.layout_no_wrap(w.to_owned(), bold(10.0), k.dim).size().x).fold(1.0, f32::max);
    let size = 9.4 * room / longest;
    // On the smallest nothing could be read, and the title stands beside it.
    if r.width() < 40.0 || size < 6.0 {
        return;
    }
    let size = size.clamp(9.0, if r.width() > 90.0 { 15.0 } else { 13.0 });
    // Broken by hand: the toolkit takes the space along to the next line.
    let mut s = String::new();
    for w in title.split_whitespace() {
        let line = s.rsplit('\n').next().unwrap_or("");
        if !line.is_empty() {
            let fits = p.layout_no_wrap(format!("{line} {w}"), bold(size), k.text).size().x <= room;
            s.push(if fits { ' ' } else { '\n' });
        }
        s.push_str(w);
    }
    let mut j = egui::text::LayoutJob::simple(s, bold(size), Color32::WHITE, room + 2.0);
    j.wrap.max_rows = ((r.height() - if r.height() < 70.0 { 12.0 } else { 26.0 }) / (size * 1.25)).max(1.0) as usize;
    p.galley(r.min + vec2(11.0, 8.0), p.layout_job(j), Color32::WHITE);
}

/// A line with a mark, a name and a number.
fn state_row(ui: &mut Ui, i: Icon, name: &str, n: usize, on: bool, tint: Option<Color32>) -> bool {
    let k = colors(ui);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(Role::RadioButton, true, on, format!("{name} {}", thousands(n))));
    if on || resp.hovered() {
        ui.painter().rect_filled(r.expand2(vec2(8.0, 0.0)), 6.0, if on { k.raised } else { k.hover });
    }
    let y = r.center().y;
    icon(ui.painter(), Rect::from_center_size(pos2(r.left() + 8.0, y), vec2(15.0, 15.0)), i, tint.unwrap_or(k.dim));
    let size = if r.width() < 150.0 { 13.0 } else { 14.0 };
    let f = if on { bold(size) } else { font(size) };
    let g = ui.painter().layout_no_wrap(thousands(n), f.clone(), if on { k.text } else { k.dim });
    let w = g.size().x;
    ui.painter().galley(pos2(r.right() - w, y - g.size().y / 2.0), g, k.dim);
    let g = crate::table::text(ui, name, f, tint.unwrap_or(k.text), r.width() - w - 28.0);
    ui.painter().galley(pos2(r.left() + if size < 14.0 { 21.0 } else { 26.0 }, y - g.size().y / 2.0), g, k.text);
    resp.clicked()
}

impl App {
    pub fn wall(&mut self, ui: &mut Ui, small: bool) {
        let k = colors(ui);
        ui.spacing_mut().item_spacing.y = 0.0;
        if self.listed() == Tab::Rename {
            let mut all = self.states();
            // Those that wait for a person come first, and all of them last.
            all.sort_by_key(|s| match s.0 {
                Filter::Look => 0,
                Filter::Guess => 1,
                Filter::Go => 2,
                Filter::Right => 3,
                Filter::Done => 4,
                Filter::All => 5,
            });
            for (f, name, n) in all {
                let (i, tint) = match f {
                    Filter::Look => (Icon::Need, Some(k.warn)),
                    Filter::Guess => (Icon::Guess, None),
                    Filter::Go => (Icon::Matched, None),
                    Filter::Right => (Icon::Same, None),
                    Filter::Done => (Icon::Check, None),
                    Filter::All => (Icon::Dot, None),
                };
                if state_row(ui, i, name, n, self.filter == f, tint) {
                    self.filter = f;
                    self.dirty = true;
                }
            }
        }
        self.only_pick(ui);
        ui.add_space(12.0);
        ui.spacing_mut().scroll.floating_allocated_width = 0.0;
        // Room at the sides for the edge around a chosen one.
        let all = ui.available_rect_before_wrap();
        let shown = Rect::from_min_max(all.min - vec2(4.0, 0.0), all.max + vec2(MARGIN - 2.0, -52.0));
        ui.allocate_rect(Rect::from_min_max(all.min, pos2(all.right(), shown.bottom())), Sense::hover());
        let mut inner = ui.new_child(egui::UiBuilder::new().id_salt("wall").max_rect(shown));
        ScrollArea::vertical().id_salt("wall").auto_shrink([false, false]).show_viewport(&mut inner, |ui, seen| {
            let (across, size) = shelf(small);
            let high = size.y + GAP;
            let n = self.groups.wall.len();
            ui.set_height(n.div_ceil(across) as f32 * high + 8.0);
            let o = ui.max_rect().min + vec2(4.0, 4.0);
            let rows = (seen.top() / high) as usize..(seen.bottom() / high).ceil() as usize;
            for at in rows.start * across..(rows.end * across).min(n) {
                let r = Rect::from_min_size(o + vec2((at % across) as f32 * (size.x + GAP), (at / across) as f32 * high), size);
                self.wall_cover(ui, r, self.groups.wall[at], &k);
            }
        });
        wmr_ui::tour::put(ui.ctx(), "titles", shown);
        ui.add_space(8.0);
        self.add_row(ui, small);
    }

    fn wall_cover(&mut self, ui: &mut Ui, r: Rect, g: usize, k: &Colors) {
        let Some(t) = self.groups.list.get(g).cloned() else { return };
        // A record's sleeve is square, and stands on the same shelf.
        let r = if t.square() { Rect::from_min_max(pos2(r.left(), r.bottom() - r.width()), r.max) } else { r };
        let resp = ui.interact(r, ui.scope_id().with(("wall", &t.key)), Sense::click());
        let here = !self.sel.is_empty() && self.cursor.and_then(|c| self.at(c)).is_some_and(|c| self.view[t.from..t.to].contains(&c));
        let needs = t.needs();
        let said = format!("{} {}, {}{}", t.title, t.year, files(t.len()), if needs { ", needs you" } else { "" });
        resp.widget_info(|| egui::WidgetInfo::selected(Role::Button, true, here, &said));
        cover(self, ui, r, &t.title, &t.poster);
        let p = ui.painter();
        if t.len() > 1 {
            let n = p.layout_no_wrap(thousands(t.len()), bold(12.0), k.text);
            let b = Rect::from_min_max(r.max - n.size() - vec2(15.0, 9.0), r.max - vec2(5.0, 5.0));
            p.rect_filled(b, 4.0, k.bg);
            p.galley(b.center() - n.size() / 2.0, n, k.text);
        }
        let edge = if here { Some(k.text) } else if needs { Some(k.warn) } else if resp.hovered() { Some(k.edge) } else { None };
        if let Some(c) = edge {
            p.rect_stroke(r.expand(1.0), 5.0, Stroke::new(2.0, c), StrokeKind::Outside);
        }
        let resp = resp.on_hover_text(format!("{} {}\n{}", t.title, t.year, t.sub));
        if resp.clicked() {
            let m = ui.input(|i| i.modifiers);
            self.pick_title(g, m.shift, m.command);
            self.groups.go = Some(g);
        }
        if resp.secondary_clicked() && !here {
            self.pick_title(g, false, false);
        }
        let i = self.view[t.from];
        resp.context_menu(|ui| self.menu(ui, i));
    }

    /// Only one kind, or only what came from one folder.
    fn only_pick(&mut self, ui: &mut Ui) {
        let (kinds, places) = (self.facets.kinds.len() > 1, self.facets.places.len() > 1);
        if !kinds && !places {
            return;
        }
        let k = colors(ui);
        let name = |p: &PathBuf| p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned();
        let mut now: Vec<String> = self.kind_only.map(|k| k.label().to_owned()).into_iter().collect();
        now.extend(self.from_only.as_ref().map(name));
        let on = !now.is_empty();
        let text = if on { now.join(", ") } else { "Every kind".to_owned() };
        let (kind, from) = (self.kind_only, self.from_only.clone());
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(Role::Button, true, format!("Show only a kind or folder: {text}")));
        if on || resp.hovered() {
            ui.painter().rect_filled(r.expand2(vec2(8.0, 0.0)), 6.0, if on { k.raised } else { k.hover });
        }
        let at = |x: f32| Rect::from_center_size(pos2(x, r.center().y), vec2(13.0, 13.0));
        icon(ui.painter(), at(r.left() + 8.0), Icon::Film, k.dim);
        let g = crate::table::text(ui, &text, if on { bold(14.0) } else { font(14.0) }, k.text, r.width() - 52.0);
        ui.painter().galley(pos2(r.left() + 26.0, r.center().y - g.size().y / 2.0), g, k.text);
        icon(ui.painter(), at(r.right() - 6.0), Icon::Open, k.dim);
        egui::Popup::menu(&resp).show(|ui| {
            ui.set_min_width(200.0);
            ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                if ui.selectable_label(!on, "Every kind and folder").clicked() {
                    (self.kind_only, self.from_only) = (None, None);
                }
                if kinds {
                    ui.separator();
                    let all: Vec<(Kind, usize)> = self.facets.kinds.iter().map(|x| (*x.0, *x.1)).collect();
                    for (x, n) in all {
                        let on = self.kind_only == Some(x);
                        if ui.selectable_label(on, format!("{}  {}", x.label(), thousands(n))).clicked() {
                            self.kind_only = (!on).then_some(x);
                        }
                    }
                }
                if places {
                    ui.separator();
                    for (p, n) in self.facets.places.clone() {
                        let on = self.from_only.as_ref() == Some(&p);
                        if ui.selectable_label(on, format!("From “{}”  {}", name(&p), thousands(n))).on_hover_text(p.display().to_string()).clicked() {
                            self.from_only = (!on).then_some(p);
                        }
                    }
                }
            });
        });
        self.dirty |= kind != self.kind_only || from != self.from_only;
    }

    /// Everything that brings files in, behind one button.
    fn add_row(&mut self, ui: &mut Ui, small: bool) {
        let ctx = ui.ctx().clone();
        let k = colors(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let w = ui.available_width() - if small { 0.0 } else { 82.0 };
            let b = egui::Button::new(RichText::new(if small { "Add" } else { "Add more files" }).size(14.0)).fill(k.raised).stroke(Stroke::NONE).corner_radius(8).min_size(vec2(w, 38.0));
            let r = ui.add(b);
            egui::Popup::menu(&r).show(|ui| {
                ui.set_min_width(210.0);
                let key = |m, k| written(&ctx, m, k);
                if ui.add(egui::Button::new("Add files").shortcut_text(key(M::COMMAND, Key::O))).clicked() {
                    self.ask_files();
                }
                if ui.add(egui::Button::new("Add folder").shortcut_text(key(M::COMMAND | M::SHIFT, Key::O))).clicked() {
                    self.ask_folder();
                }
                if ui.button("Add from a server").on_hover_text("Files on another computer or a NAS: SMB, NFS, SFTP, FTP or WebDAV").clicked() {
                    self.network.open = true;
                }
                ui.separator();
                ui.menu_button(self.hint.map_or("New files: detect kind".to_owned(), |k| format!("New files: {}", k.label())), |ui| {
                    ui.selectable_value(&mut self.hint, None, "Detect it for me");
                    for x in Kind::ALL {
                        ui.selectable_value(&mut self.hint, Some(x), x.label());
                    }
                }).response.on_hover_text("What the files are that you add next");
                if small && ui.add(egui::Button::new("All keys").shortcut_text(key(M::NONE, Key::F1))).clicked() {
                    self.show_keys = true;
                }
            });
            if !small && crate::groups::link(ui, "All keys", false).on_hover_text(written(&ctx, M::NONE, Key::F1)).clicked() {
                self.show_keys = true;
            }
        }).mark("tools");
    }
}
