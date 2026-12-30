//! The list of files. Only the rows in sight are drawn, so a hundred thousand cost no more than thirty.

use std::collections::BTreeSet;

use eframe::egui::{self, Align2, Color32, FontId, Rect, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use wmr_core::model::Kind;
use wmr_core::settings::Layout as Shape;
use wmr_ui::theme::{Colors, Icon, bold, colors, font, icon};
use wmr_ui::widgets::segmented;

use crate::app::{App, Row, Sort, Stand, Tab};
use crate::work::Id;

pub const H: f32 = 22.0;

/// From where to where each thing goes in a row.
struct Cols {
    /// The middle of the tick.
    tick: f32,
    name: (f32, f32),
    new: (f32, f32),
    kind: Option<(f32, f32)>,
    size: Option<(f32, f32)>,
    state: (f32, f32),
}

/// Where a file stands, in a word or two.
pub fn word(r: &Row) -> &'static str {
    match r.stand() {
        Stand::Failed => "Failed",
        Stand::Doubt => "Suspicious data",
        Stand::Blocked if r.clash.is_some() => "Name taken",
        Stand::Blocked => "No name",
        Stand::Choose => "Which one?",
        Stand::Looking => "Searching",
        Stand::Read => "A guess",
        Stand::Ready => "Ready",
        Stand::Right => "Already correct",
        Stand::Done => "Renamed",
    }
}

/// A name with its episode number in a color of its own.
fn numbered(ui: &Ui, s: &str, f: FontId, c: Color32, ep: Color32, w: f32) -> std::sync::Arc<egui::Galley> {
    let b = s.as_bytes();
    let digits = |from: usize| b[from..].iter().take_while(|x| x.is_ascii_digit()).count();
    let at = (0..b.len()).find_map(|i| {
        let n = (b[i] == b'S' && (i == 0 || b[i - 1] == b' ')).then(|| digits(i + 1)).filter(|n| *n > 0)?;
        let e = i + 1 + n;
        let m = (b.get(e) == Some(&b'E')).then(|| digits(e + 1)).filter(|m| *m > 0)?;
        Some((i, e + 1 + m))
    });
    let Some((a, z)) = at else { return text(ui, s, f, c, w) };
    let mut j = egui::text::LayoutJob::default();
    for (t, col) in [(&s[..a], c), (&s[a..z], ep), (&s[z..], c)] {
        j.append(t, 0.0, egui::TextFormat::simple(f.clone(), col));
    }
    j.break_on_newline = false;
    j.wrap = egui::text::TextWrapping::truncate_at_width(w.max(0.0));
    ui.painter().layout_job(j)
}

pub fn mark(r: &Row, k: &Colors) -> (Icon, Color32) {
    match r.stand() {
        Stand::Done if r.lacks.is_some() => (Icon::Warn, k.warn),
        Stand::Failed | Stand::Blocked => (Icon::Cross, k.bad),
        Stand::Doubt | Stand::Choose => (Icon::Warn, k.warn),
        Stand::Looking => (Icon::Ring, k.accent_text),
        Stand::Read => (Icon::Ring, k.faint),
        Stand::Ready => (Icon::Check, k.good),
        Stand::Right => (Icon::Dot, k.faint),
        Stand::Done => (Icon::Check, k.accent_text),
    }
}

pub fn text(ui: &Ui, s: &str, f: FontId, c: Color32, w: f32) -> std::sync::Arc<egui::Galley> {
    let mut j = egui::text::LayoutJob::simple_singleline(s.to_owned(), f, c);
    j.wrap = egui::text::TextWrapping::truncate_at_width(w.max(0.0));
    ui.painter().layout_job(j)
}

impl App {
    pub fn table(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        if self.listed() == Tab::Rename && self.counts.odd > 0 && !self.hide_odd {
            self.odd_strip(ui);
        }
        if self.tab == Tab::Convert && self.counts.held > 0 {
            self.held_strip(ui);
        }
        self.heads(ui);
        if self.view.is_empty() {
            ui.add_space(12.0);
            ui.vertical_centered(|ui| ui.colored_label(k.faint, "No file here fits the filter"));
            return;
        }
        // The heads above have no bar: the columns stay under them.
        ui.spacing_mut().scroll.floating_allocated_width = 0.0;
        let mut area = ScrollArea::vertical().id_salt("files").auto_shrink([false, false]);
        if std::mem::take(&mut self.follow)
            && let Some(n) = self.cursor.and_then(|c| self.view.iter().position(|i| self.rows[*i].id == c))
        {
            let now = self.scrolled;
            let (y, h) = (n as f32 * H, ui.available_height());
            if y < now {
                area = area.vertical_scroll_offset(y);
            } else if y + H > now + h {
                area = area.vertical_scroll_offset(y + H + 18.0 - h);
            }
        }
        let out = area.show_rows(ui, H, self.view.len(), |ui, range| {
            for n in range {
                self.row(ui, n, &k);
            }
        });
        self.scrolled = out.state.clamped_offset().y;
    }

    pub fn odd_strip(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let mut signs: Vec<char> = Vec::new();
        for r in self.rows.iter().filter(|r| !r.odd.is_empty()).take(500) {
            signs.extend(r.odd.iter().filter(|c| !signs.contains(c)).copied().collect::<Vec<_>>());
        }
        let list: String = signs.iter().map(|c| format!(" {c}")).collect();
        egui::Frame::new().fill(k.warn.gamma_multiply(0.10)).inner_margin(egui::Margin::symmetric(8, 3)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.set_min_height(30.0);
                let small = ui.available_width() < 700.0;
                let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                icon(ui.painter(), r, Icon::Warn, k.warn);
                let n = self.counts.odd;
                let s = if n == 1 { "" } else { "s" };
                let short = format!("{n} title{s} with{list}");
                if ui.available_width() < 560.0 { ui.label(short).on_hover_text("Many systems can't store these symbols") } else { ui.label(format!("{n} title{s} with symbols many systems can't store:{list}")) };
                use wmr_core::chars::Way;
                let all = Way::ALL.map(|w| (w, w.label(), w.about()));
                if segmented(ui, &mut self.st.chars.way, &all) {
                    self.changed();
                }
                if !small {
                    ui.colored_label(k.dim, "for all files");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if wmr_ui::widgets::icon_button(ui, Icon::Cross, "Hide this").clicked() {
                        self.hide_odd = true;
                    }
                });
            });
        });
    }

    /// Where everything stands in a row of this width.
    fn cols(&self, w: f32) -> Cols {
        let split = self.split[self.laid as usize];
        let two = |left: f32, right: f32| {
            let mid = left + (right - left).max(80.0) * split;
            ((left, mid), (mid, right))
        };
        match self.laid {
            Shape::Workbench => {
                let words = w >= 600.0;
                let (kind, last) = if words { (88.0, 114.0) } else { (0.0, 28.0) };
                let (name, new) = two(28.0, w - kind - last);
                Cols { tick: 15.0, name, new, kind: words.then_some((w - kind - last, w - last)), size: None, state: (w - last, w) }
            }
            Shape::Wide => {
                let (name, new) = two(140.0, w - 68.0);
                Cols { tick: 15.0, name, new, kind: None, size: Some((w - 68.0, w)), state: (28.0, 140.0) }
            }
            Shape::Titles => {
                let last = if w >= 540.0 { 114.0 } else { 28.0 };
                let size = if w >= 640.0 { 66.0 } else { 0.0 };
                let (name, new) = two(50.0, w - last - size);
                Cols { tick: 35.0, name, new, kind: None, size: (size > 0.0).then_some((w - last - size, w - last)), state: (w - last, w) }
            }
        }
    }

    /// Its page: in the preferences the list is seen as it is while renaming.
    pub fn listed(&self) -> Tab {
        if self.tab == Tab::Prefs { Tab::Rename } else { self.tab }
    }

    fn heads(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
        ui.painter().rect_filled(r, 0.0, k.tile);
        ui.painter().line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, k.line));
        let c = self.cols(r.width());
        // The tick for all that are shown.
        let on = !self.view.is_empty() && self.view.iter().take(2000).all(|i| self.rows[*i].item.picked);
        let t = Rect::from_center_size(r.left_center() + vec2(15.0, 0.0), vec2(14.0, 14.0));
        let hit = ui.interact(t.expand(4.0), ui.scope_id().with("all"), Sense::click()).on_hover_text("Tick or untick all that are shown");
        hit.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, "All"));
        icon(ui.painter(), t, Icon::Tick(on), if on { k.accent } else { k.faint });
        if hit.clicked() {
            let ids: BTreeSet<Id> = self.view.iter().map(|i| self.rows[*i].id).collect();
            self.tick_rows(&ids, !on);
        }
        let second = match self.listed() {
            Tab::Subtitles => "Subtitles",
            Tab::Chapters => "Chapters",
            Tab::Convert => "Space saved",
            _ if self.laid == Shape::Wide => "New name, with its folders",
            _ => "New name",
        };
        // Where the list isn't about new names, the place of the state has the size or the kind.
        let last = match (self.listed(), self.laid) {
            (Tab::Rename, _) => ("State", Sort::Stand),
            (_, Shape::Workbench) => ("Size", Sort::Size),
            _ => ("Kind", Sort::Kind),
        };
        let mut all = vec![(c.name, "Old name", Sort::Name), (c.new, second, Sort::New), (c.state, last.0, last.1)];
        all.extend(c.kind.map(|x| (x, "Kind", Sort::Kind)));
        all.extend(c.size.map(|x| (x, "Size", Sort::Size)));
        for ((a, b), name, by) in all {
            let c = Rect::from_min_max(pos2(r.left() + a + 6.0, r.top()), pos2(r.left() + b - 5.0, r.bottom()));
            let resp = ui.interact(c, ui.scope_id().with(("head", name)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Sort by {}", name.to_lowercase())));
            let on = self.sort.0 == by;
            let label = match (on, self.sort.1) {
                (true, false) => format!("{name} ↑"),
                (true, true) => format!("{name} ↓"),
                _ if b - a < 40.0 => String::new(),
                _ => name.to_owned(),
            };
            let col = if on || resp.hovered() { k.text } else { k.dim };
            ui.painter().with_clip_rect(c.expand(3.0)).text(c.left_center(), Align2::LEFT_CENTER, label, font(11.0), col);
            if resp.clicked() {
                // Up, down, then the order they were added in.
                self.sort = match (on, self.sort.1) {
                    (true, false) => (by, true),
                    (true, true) => (Sort::Added, false),
                    _ => (by, false),
                };
                self.dirty = true;
            }
        }
        let x = r.left() + c.new.0;
        let grip = ui.interact(Rect::from_center_size(pos2(x, r.center().y), vec2(9.0, 22.0)), ui.scope_id().with("split"), Sense::drag());
        ui.painter().line_segment([pos2(x, r.top() + 5.0), pos2(x, r.bottom() - 5.0)], Stroke::new(1.0, if grip.hovered() || grip.dragged() { k.accent } else { k.line }));
        if grip.hovered() || grip.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if let Some(p) = grip.interact_pointer_pos() {
            self.split[self.laid as usize] = ((p.x - r.left() - c.name.0) / (c.new.1 - c.name.0)).clamp(0.2, 0.8);
        }
    }

    pub fn row(&mut self, ui: &mut Ui, n: usize, k: &Colors) {
        let Some(i) = self.view.get(n).copied().filter(|i| *i < self.rows.len()) else { return };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), H), Sense::hover());
        let row = &self.rows[i];
        let id = row.id;
        let resp = ui.interact(r, ui.scope_id().with(("row", id)), Sense::click());
        let (stand, on) = (row.stand(), self.sel.contains(&id));
        let tab_of = self.listed();
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, on, if tab_of == Tab::Rename { format!("{}, {}: {}", row.name, row.says(), row.shown) } else { format!("{}, {}", row.called(tab_of), self.tells(row, k, k.faint).0) }));
        let p = ui.painter();
        let c = self.cols(r.width());
        let part = |a: f32, b: f32| Rect::from_min_max(pos2(r.left() + a, r.top()), pos2(r.left() + b, r.bottom()));
        // Old names stand on a darker ground and new ones on a lighter, selected or not.
        let (was, will) = if on { (k.was_on, k.will_on) } else { (k.was, k.will) };
        if on {
            p.rect_filled(r, 0.0, k.was_on);
        }
        p.rect_filled(part(c.name.0, c.name.1), 0.0, was);
        p.rect_filled(part(c.new.0, c.new.1), 0.0, will);
        if resp.hovered() {
            p.rect_filled(r, 0.0, k.text.gamma_multiply(0.05));
        }
        if self.cursor == Some(id) && !self.sel.is_empty() {
            // Where the keyboard is.
            p.rect_stroke(r.shrink(0.5), 0.0, Stroke::new(1.0, k.accent_text), egui::StrokeKind::Inside);
        }
        let picked = row.item.picked;
        let t = Rect::from_center_size(r.left_center() + vec2(c.tick, 0.0), vec2(14.0, 14.0));
        icon(p, t, Icon::Tick(picked), if picked { k.accent } else { k.faint });
        let box_ = ui.interact(t.expand(4.0), ui.scope_id().with(("tick", id)), Sense::hover());
        box_.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, picked, format!("Use {}", row.name)));
        let (pic, col) = mark(row, k);
        // On the lilac of a selected row the faintest color can't be read.
        let faint = if on { k.dim } else { k.faint };
        let fade = if picked { k.text } else { k.dim };
        let wide = self.laid == Shape::Wide;
        let names = if wide { FontId::monospace(11.5) } else { font(12.0) };
        let lay = |x: f32, g: std::sync::Arc<egui::Galley>, c: Color32| {
            let w = g.size().x;
            p.galley(pos2(r.left() + x, r.center().y - g.size().y / 2.0), g, c);
            w
        };
        let put = |x: f32, s: &str, c: Color32, w: f32| lay(x, text(ui, s, font(12.0), c, w), c);
        let tab = self.listed();
        lay(c.name.0 + 6.0, text(ui, &row.called(tab), names.clone(), if tab == Tab::Rename { k.dim } else { fade }, c.name.1 - c.name.0 - 12.0), k.dim);
        let (mid, room) = (c.new.0 + 6.0, c.new.1 - c.new.0 - 12.0);
        match tab {
            Tab::Rename => match stand {
                Stand::Right => drop(lay(mid, text(ui, &row.name, names, faint, room), faint)),
                Stand::Ready | Stand::Read | Stand::Done if !row.shown.is_empty() => {
                    // A name that is only guessed is fainter than one that was looked for.
                    let fade = if stand == Stand::Read { k.dim } else { fade };
                    let s = row.shown.replace('\\', "/");
                    let at = s.rfind('/').map_or(0, |i| i + 1);
                    // The name itself is what is read: folders give way first.
                    match self.laid {
                        Shape::Wide => {
                            let name = numbered(ui, &s[at..], names.clone(), fade, k.accent_text, room);
                            let dir = lay(mid, text(ui, &s[..at], names, faint, (room - name.size().x).max(0.0)), faint);
                            lay(mid + dir, name, fade);
                        }
                        Shape::Workbench => {
                            let w = lay(mid, text(ui, &s[at..], names.clone(), fade, room), fade);
                            if at > 0 && room - w > 50.0 {
                                lay(mid + w + 8.0, text(ui, &s[..at - 1], font(11.5), faint, room - w - 8.0), faint);
                            }
                        }
                        Shape::Titles => {
                            let (num, name) = App::short(row);
                            let mut x = mid;
                            if !num.is_empty() {
                                x += lay(mid, text(ui, &num, bold(12.0), fade, room), fade) + 7.0;
                            }
                            lay(x, text(ui, &name, names, fade, mid + room - x), fade);
                        }
                    }
                }
                _ => drop(put(mid, &row.says(), col, room)),
            },
            _ => {
                if let (Tab::Convert, Some(Ok(f))) = (tab, &row.conv)
                    && *f < 1.0
                {
                    let b = Rect::from_min_size(pos2(r.left() + mid, r.center().y - 3.0), vec2((room - 40.0).clamp(20.0, 220.0), 6.0));
                    p.rect_filled(b, 3.0, k.line);
                    p.rect_filled(Rect::from_min_size(b.min, vec2(b.width() * f, 6.0)), 3.0, k.accent);
                    p.text(b.right_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, format!("{:.0}%", f * 100.0), font(11.0), k.dim);
                } else {
                    let (s, c, more) = self.tells(row, k, faint);
                    let w = put(mid, &s, c, room);
                    if !more.is_empty() && room - w > 60.0 {
                        lay(mid + w + 8.0, text(ui, &more, font(11.5), faint, room - w - 8.0), faint);
                    }
                }
            }
        }
        let size = || wmr_panes::network::size(row.item.size);
        let small = |(a, b): (f32, f32), s: &str| {
            lay(a + 6.0, text(ui, s, font(11.5), faint, b - a - 8.0), faint);
        };
        if let Some(x) = c.kind {
            small(x, row.item.info.kind.label());
        }
        if let Some(x) = c.size {
            small(x, &size());
        }
        let (a, b) = c.state;
        if tab == Tab::Rename {
            icon(p, Rect::from_center_size(r.left_center() + vec2(a + 13.0, 0.0), vec2(11.5, 11.5)), pic, col);
            if b - a > 60.0 {
                lay(a + 25.0, text(ui, word(row), font(12.0), col, b - a - 27.0), col);
            }
        } else if b - a > 60.0 {
            let s = if self.laid == Shape::Workbench { size() } else { row.item.info.kind.label().to_owned() };
            small(c.state, &s);
        }
        let says = self.tells_all(row);
        let resp = resp.on_hover_ui(|ui| tip(ui, &self.rows[i], &says));
        let pos = resp.interact_pointer_pos();
        if resp.clicked() {
            if pos.is_some_and(|p| p.x < r.left() + c.tick + 13.0) {
                let from = self.anchor.filter(|_| ui.input(|i| i.modifiers.shift));
                let from = from.and_then(|a| self.view.iter().position(|i| self.rows[*i].id == a));
                // With Shift all from the last one, as when selecting.
                let ids = match from {
                    Some(a) => self.view[a.min(n)..=a.max(n)].iter().map(|i| self.rows[*i].id).collect(),
                    None if on => self.sel.clone(),
                    None => [id].into(),
                };
                self.tick_rows(&ids, !picked);
                self.anchor = Some(id);
            } else {
                let m = ui.input(|i| i.modifiers);
                self.pick(n, m.shift, m.command);
            }
        }
        if resp.double_clicked() {
            self.preview.toggle();
        }
        if resp.secondary_clicked() && !on {
            self.pick(n, false, false);
        }
        resp.context_menu(|ui| self.menu(ui, i));
    }

    pub fn menu(&mut self, ui: &mut Ui, i: usize) {
        ui.set_min_width(180.0);
        let ids = self.sel.clone();
        let many = ids.len();
        let free = !self.held_up();
        if ui.add_enabled(free, egui::Button::new(if many > 1 { format!("Search online for {many} files") } else { "Search online".into() })).clicked() {
            self.look_up(false);
        }
        if ui.add_enabled(free, egui::Button::new("Extract subtitles, covers and more…")).clicked() {
            self.look_inside(false);
        }
        if self.rows.iter().any(|r| ids.contains(&r.id) && !r.doubts.is_empty() && !r.allowed) && ui.button("Use the odd data anyway").clicked() {
            self.rows.iter_mut().filter(|r| ids.contains(&r.id)).for_each(|r| r.allowed = true);
            self.plan();
        }
        if self.rows.iter().any(|r| ids.contains(&r.id) && r.why.is_some()) && ui.button("Go by the old name").clicked() {
            self.rows.iter_mut().filter(|r| ids.contains(&r.id)).for_each(|r| r.why = None);
            self.plan();
        }
        ui.menu_button("It is a…", |ui| {
            for kind in Kind::ALL {
                if ui.button(kind.label()).clicked() {
                    self.set_kind(kind);
                    ui.close();
                }
            }
        });
        ui.separator();
        if ui.button("Tick").clicked() {
            self.tick_rows(&ids, true);
        }
        if ui.button("Untick").clicked() {
            self.tick_rows(&ids, false);
        }
        ui.separator();
        let path = self.rows[i].item.path.clone();
        if ui.button("Copy the new name").clicked() {
            let all: Vec<&str> = self.rows.iter().filter(|r| ids.contains(&r.id)).map(|r| r.shown.as_str()).collect();
            ui.ctx().copy_text(all.join("\n"));
        }
        if !wmr_core::netfs::is_remote(&path) && ui.button("Open its folder").clicked() {
            crate::app::open(path.parent().unwrap_or(&path));
        }
        if ui.add_enabled(free, egui::Button::new("Take off the list")).on_hover_text("The file itself stays where it is").clicked() {
            self.remove(&ids);
        }
    }

    pub fn set_kind(&mut self, kind: Kind) {
        let ids = self.sel.clone();
        for r in self.rows.iter_mut().filter(|r| ids.contains(&r.id)) {
            // Read again as that kind: a number means something else in each.
            let old = r.item.clone();
            let it = r.edit();
            *it = wmr_core::job::Item::new(old.path.clone(), Some(kind));
            it.picked = old.picked;
            it.chars = old.chars.clone();
            it.names = old.names.clone();
            it.info.kind = kind;
            it.read.kind = kind;
            r.why = None;
            r.doubts = Default::default();
            r.cands = Default::default();
        }
        self.form.of = None;
        self.plan();
    }
}

fn tip(ui: &mut Ui, r: &Row, says: &str) {
    let k = colors(ui);
    ui.set_max_width(560.0);
    ui.label(egui::RichText::new(says).font(bold(12.0)));
    ui.colored_label(k.dim, r.item.path.display().to_string());
    if let Some(Ok(t)) = &r.to
        && *t != r.item.path
    {
        ui.label(t.display().to_string());
    }
    for n in &r.item.info.notes {
        ui.colored_label(k.faint, n);
    }
}
