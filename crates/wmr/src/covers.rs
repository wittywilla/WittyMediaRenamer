//! The wall of covers at the left: every title in the list by its poster, those that wait for a person first.

use std::path::PathBuf;

use eframe::egui::{self, Align, Color32, Key, Layout, Modifiers as M, Rect, Role, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use wmr_core::model::Kind;
use wmr_ui::theme::{Colors, Icon, bold, colors, font, icon};
use wmr_ui::tour::Mark;
use wmr_ui::widgets::{icon_button, named};

use crate::app::{App, Filter, Tab};
use crate::bars::{files, thousands};
use crate::keys::written;

const COVER: Vec2 = vec2(58.0, 87.0);
const GAP: f32 = 8.0;

/// Wide enough for so many covers side by side.
pub fn wide(small: bool) -> f32 {
    let n = if small { 2.0 } else { 4.0 };
    n * (COVER.x + GAP) - GAP + 2.0 * MARGIN
}
pub const MARGIN: f32 = 16.0;

/// A cover, or a blank sleeve with the title written on it.
pub fn cover(app: &mut App, ui: &Ui, r: Rect, title: &str, url: &str) {
    if app.results.has(url) {
        return app.results.draw(ui, r, url);
    }
    let k = colors(ui);
    let r = r.shrink(0.5);
    let p = ui.painter();
    let edge = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    p.extend(egui::Shape::dashed_line(&edge, Stroke::new(1.0, k.edge), 3.0, 3.0));
    // On the smallest nothing could be read, and the title stands beside it.
    if r.width() < 50.0 {
        return;
    }
    let room = r.width() - 10.0;
    let up = title.to_uppercase();
    let longest = up.split_whitespace().map(|w| p.layout_no_wrap(w.to_owned(), bold(10.0), k.dim).size().x).fold(1.0, f32::max);
    let size = (10.0 * room / longest).clamp(9.0, if r.width() > 70.0 { 13.0 } else { 11.0 });
    let mut j = egui::text::LayoutJob::simple(up, bold(size), k.dim, room);
    j.wrap.max_rows = ((r.height() - 24.0) / (size * 1.25)).max(1.0) as usize;
    p.galley(r.min + vec2(5.0, 6.0), p.layout_job(j), k.dim);
}

/// A line with a mark, a name and a number.
fn state_row(ui: &mut Ui, i: Icon, name: &str, n: usize, on: bool, tint: Option<Color32>) -> bool {
    let k = colors(ui);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(Role::RadioButton, true, on, format!("{name} {}", thousands(n))));
    let back = r.expand2(vec2(6.0, 0.0));
    if on || resp.hovered() {
        ui.painter().rect_filled(back, 4.0, if on { k.raised } else { k.hover });
    }
    let c = tint.unwrap_or(if on { k.text } else { k.dim });
    let y = r.center().y;
    icon(ui.painter(), Rect::from_center_size(pos2(r.left() + 7.0, y), vec2(13.0, 13.0)), i, c);
    let g = ui.painter().layout_no_wrap(thousands(n), font(13.0), k.dim);
    let w = g.size().x;
    ui.painter().galley(pos2(r.right() - w, y - g.size().y / 2.0), g, k.dim);
    let g = crate::table::text(ui, name, if on { bold(13.0) } else { font(13.0) }, tint.unwrap_or(k.text), r.width() - w - 28.0);
    ui.painter().galley(pos2(r.left() + 22.0, y - g.size().y / 2.0), g, k.text);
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
            ui.add_space(4.0);
        }
        self.only_pick(ui);
        ui.add_space(8.0);
        let foot = if small { 64.0 } else { 62.0 };
        ScrollArea::vertical().id_salt("wall").auto_shrink([false, false]).max_height((ui.available_height() - foot).max(0.0)).show_viewport(ui, |ui, seen| {
            let across = if small { 2 } else { 4 };
            let high = COVER.y + GAP;
            let n = self.groups.wall.len();
            ui.set_height(n.div_ceil(across) as f32 * high + 4.0);
            let o = ui.max_rect().min + vec2(0.0, 3.0);
            let rows = (seen.top() / high) as usize..(seen.bottom() / high).ceil() as usize;
            for at in rows.start * across..(rows.end * across).min(n) {
                let r = Rect::from_min_size(o + vec2((at % across) as f32 * (COVER.x + GAP), (at / across) as f32 * high), COVER);
                self.wall_cover(ui, r, self.groups.wall[at], &k);
            }
        }).mark("titles");
        ui.add_space(6.0);
        self.add_row(ui, small);
    }

    fn wall_cover(&mut self, ui: &mut Ui, r: Rect, g: usize, k: &Colors) {
        let Some(t) = self.groups.list.get(g).cloned() else { return };
        // A record's sleeve is square, and stands on the same shelf.
        let r = if t.square() { Rect::from_min_max(pos2(r.left(), r.bottom() - r.width()), r.max) } else { r };
        let resp = ui.interact(r, ui.scope_id().with(("wall", &t.key)), Sense::click());
        let here = self.cursor.and_then(|c| self.at(c)).is_some_and(|c| self.view[t.from..t.to].contains(&c)) && !self.sel.is_empty();
        let needs = t.needs();
        let said = format!("{} {}, {}{}", t.title, t.year, files(t.len()), if needs { ", needs you" } else { "" });
        resp.widget_info(|| egui::WidgetInfo::selected(Role::Button, true, here, &said));
        cover(self, ui, r, &t.title, &t.poster);
        let p = ui.painter();
        let n = p.layout_no_wrap(thousands(t.len()), bold(12.0), k.text);
        let b = Rect::from_min_max(r.max - n.size() - vec2(8.0, 1.0), r.max);
        p.rect_filled(b, 0.0, k.bg);
        p.galley(b.min + vec2(4.0, 0.5), n, k.text);
        let edge = if here { Some(k.text) } else if needs { Some(k.warn) } else if resp.hovered() { Some(k.edge) } else { None };
        if let Some(c) = edge {
            p.rect_stroke(r.expand(1.0), 2.0, Stroke::new(2.0, c), StrokeKind::Outside);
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
        let text = if on { format!("Only: {}", now.join(", ")) } else { "Every kind and folder".to_owned() };
        let (kind, from) = (self.kind_only, self.from_only.clone());
        ui.horizontal(|ui| {
            ui.set_max_width(ui.available_width());
            let r = ui.menu_button(crate::table::text(ui, &text, font(13.0), if on { k.text } else { k.dim }, ui.available_width() - if on { 46.0 } else { 20.0 }), |ui| {
                ui.set_min_width(190.0);
                ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    if kinds {
                        ui.label(RichText::new("Kind").font(bold(12.0)).color(k.dim));
                        let all: Vec<(Kind, usize)> = self.facets.kinds.iter().map(|x| (*x.0, *x.1)).collect();
                        for (x, n) in all {
                            let on = self.kind_only == Some(x);
                            if ui.selectable_label(on, format!("{}  {}", x.label(), thousands(n))).clicked() {
                                self.kind_only = (!on).then_some(x);
                            }
                        }
                    }
                    if places {
                        ui.add_space(4.0);
                        ui.label(RichText::new("From the folder").font(bold(12.0)).color(k.dim));
                        for (p, n) in self.facets.places.clone() {
                            let on = self.from_only.as_ref() == Some(&p);
                            if ui.selectable_label(on, format!("{}  {}", name(&p), thousands(n))).on_hover_text(p.display().to_string()).clicked() {
                                self.from_only = (!on).then_some(p);
                            }
                        }
                    }
                });
            });
            named(&r.response, &format!("Show only a kind or folder: {text}"));
            if on && icon_button(ui, Icon::Cross, "Show every kind and folder").clicked() {
                (self.kind_only, self.from_only) = (None, None);
            }
        });
        self.dirty |= kind != self.kind_only || from != self.from_only;
    }

    /// Everything that brings files in.
    pub fn add_row(&mut self, ui: &mut Ui, small: bool) {
        let ctx = ui.ctx().clone();
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        let add = |a: &mut App, ui: &mut Ui| {
            a.adders(ui, small);
            if icon_button(ui, Icon::Net, "Network").on_hover_text("Files on a server: SMB, NFS, SFTP, FTP or WebDAV").clicked() {
                a.network.open = true;
            }
        };
        ui.horizontal(|ui| add(self, ui)).mark("tools");
        ui.horizontal(|ui| {
            self.hint_pick(ui);
            if !small {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if crate::groups::link(ui, "All keys", false).on_hover_text(written(&ctx, M::NONE, Key::F1)).clicked() {
                        self.show_keys = true;
                    }
                });
            }
        });
    }
}
