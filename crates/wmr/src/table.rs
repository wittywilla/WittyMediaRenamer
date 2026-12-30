//! The list of files. Only the rows in sight are drawn, so a hundred thousand cost no more than thirty.

use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{self, Align2, Color32, FontId, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use wmr_core::model::Kind;
use wmr_core::settings::Layout as Shape;
use wmr_ui::theme::{Colors, Icon, bold, colors, font, icon};
use wmr_ui::widgets::{check, choice, segmented};

use crate::app::{App, Row, Sort, Stand, Tab};
use crate::work::Id;

pub const H: f32 = 24.0;
/// The strip at the right that shows the whole list.
const MAP: f32 = 14.0;

/// How the compact list is set out, and what was worked out for its lines since it was last sifted.
pub struct Lines {
    /// Old and new names in whole, in place of the columns.
    pub whole: bool,
    /// Whether sizes are shown: by the room there is, until someone says.
    size: Option<bool>,
    kind: bool,
    /// Where the episodes begin, and what was cut, as parts of the room.
    split: [f32; 2],
    known: HashMap<Id, Arc<Cells>>,
    /// By height: 2 needs someone, 1 is a guess.
    map: Vec<u8>,
    map_at: Option<Instant>,
}

impl Default for Lines {
    fn default() -> Lines {
        Lines { whole: false, size: None, kind: false, split: [0.36, 0.70], known: HashMap::new(), map: Vec::new(), map_at: None }
    }
}

impl Lines {
    /// The rows changed.
    pub fn forget(&mut self) {
        self.known.clear();
        self.map_at = None;
    }
}

/// What a line says, and which of it the search added.
struct Cells {
    family: String,
    title: (String, bool),
    year: (String, bool),
    number: (String, bool),
    name: (String, bool),
    cut: String,
}

/// From where to where each thing goes in a row that shows whole names.
struct Cols {
    name: Range<f32>,
    new: Range<f32>,
    kind: Option<Range<f32>>,
    size: Option<Range<f32>>,
    state: Range<f32>,
}

/// The film, show or album a file belongs to.
pub fn title_of(r: &Row) -> &str {
    let i = &r.item.info;
    let t = match i.kind {
        Kind::Music if !i.album.is_empty() => &i.album,
        Kind::Creator if !i.channel.is_empty() => &i.channel,
        _ => &i.title,
    };
    if t.is_empty() { &r.name } else { t }
}

/// The episode, song or video in it.
fn name_of(r: &Row) -> &str {
    let i = &r.item.info;
    match i.kind {
        Kind::Music if !i.album.is_empty() => &i.title,
        Kind::Creator if !i.channel.is_empty() => &i.title,
        _ => &i.episode_title,
    }
}

fn number_of(i: &wmr_core::model::Info) -> String {
    match i.track {
        Some(t) if i.kind == Kind::Music => format!("{t:02}"),
        _ => i.sxe(),
    }
}

/// A title's own color: the same one every time.
pub fn spine(r: &Row) -> Color32 {
    color_of(title_of(r))
}

/// The color a title keeps in both layouts.
pub fn color_of(title: &str) -> Color32 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    title.hash(&mut h);
    egui::epaint::Hsva::new((h.finish() % 360) as f32 / 360.0, 0.62, 0.82, 1.0).into()
}

fn cells(r: &Row) -> Cells {
    let i = &r.item.info;
    // Only what a service said is new: a guess comes from the name itself.
    let found = r.item.found.is_some();
    let of = |s: String| {
        let new = found && !s.is_empty() && !crate::splice::has(&r.name, &s);
        (s, new)
    };
    let number = number_of(i);
    let new = found && !number.is_empty() && number_of(&r.item.read).is_empty();
    Cells {
        family: crate::splice::family(r),
        title: (title_of(r).to_owned(), false),
        year: of(i.year.map(|y| y.to_string()).unwrap_or_default()),
        number: (number, new),
        name: of(name_of(r).to_owned()),
        cut: if r.shown.is_empty() { String::new() } else { crate::splice::join(r).cut },
    }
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
        Stand::Read => "Guess",
        Stand::Ready => "Matched",
        Stand::Right => "Already correct",
        Stand::Done => "Renamed",
    }
}

/// Where the number of an episode stands in a name: `S01E02`, `1x02`, or `- 012`.
fn number_in(s: &str) -> Option<Range<usize>> {
    let b = s.as_bytes();
    let digits = |from: usize| b[from.min(b.len())..].iter().take_while(|x| x.is_ascii_digit()).count();
    let is = |at: usize, c: u8| b.get(at).is_some_and(|x| x.eq_ignore_ascii_case(&c));
    let clear = |i: usize| i == 0 || !b[i - 1].is_ascii_alphanumeric();
    // What follows one number is a second one in the same file.
    let more = |mut e: usize| {
        while let Some(n) = [1, 2].into_iter().find(|n| is(e + n - 1, b'e') && (*n == 1 || is(e, b'-')) && digits(e + n) > 0) {
            e += n + digits(e + n);
        }
        e
    };
    (0..b.len()).filter(|i| clear(*i)).find_map(|i| {
        let (first, sep) = if is(i, b's') { (i + 1, b'e') } else { (i, b'x') };
        let e = first + digits(first);
        (e > first && is(e, sep) && digits(e + 1) > 0).then(|| i..more(e + 1 + digits(e + 1)))
    }).or_else(|| {
        let i = s.find(" - ").map(|i| i + 3).filter(|i| (2..=4).contains(&digits(*i)))?;
        let e = i + digits(i);
        b.get(e).is_none_or(|c| !c.is_ascii_alphanumeric()).then_some(i..e)
    })
}

/// A name in so many places, cut in its middle and never through its number or its ending.
fn middle(s: &str, most: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    // Japanese and the like take two places.
    let wide = |r: Range<usize>| c[r].iter().map(|c| if *c as u32 >= 0x1100 { 2 } else { 1 }).sum::<usize>();
    let n = c.len();
    if wide(0..n) <= most {
        return s.to_owned();
    }
    let room = most.saturating_sub(1);
    let head = |w: usize| (0..=n).rev().find(|i| wide(0..*i) <= w).unwrap_or(0);
    let tail = |w: usize| (0..=n).find(|i| wide(*i..n) <= w).unwrap_or(n);
    let put = |r: &[Range<usize>]| r.iter().filter(|r| !r.is_empty()).map(|r| c[r.clone()].iter().collect::<String>()).collect::<Vec<_>>().join("…");
    let (a, z) = (head(room * 3 / 5), tail(room - room * 3 / 5));
    let Some(num) = number_in(s) else { return put(&[0..a, z..n]) };
    let (from, to) = (s[..num.start].chars().count(), s[..num.end].chars().count());
    let end = s.rfind('.').map_or(n, |i| s[..i].chars().count()).max(to);
    if a >= to || z <= from {
        put(&[0..a, z..n])
    } else if wide(0..to) + wide(end..n) <= room {
        put(&[0..to, tail(room - wide(0..to))..n])
    } else if wide(from..n) + 3 <= room {
        put(&[0..head(room - wide(from..n)), from..n])
    } else {
        // It is long on both sides.
        let left = room.saturating_sub(1 + wide(from..to) + wide(end..n));
        put(&[0..head(left).min(from), from..to, end..n])
    }
}

/// A name with its episode number in a color of its own.
fn numbered(ui: &Ui, s: &str, f: FontId, c: Color32, ep: Color32, w: f32) -> Arc<egui::Galley> {
    let r = number_in(s).unwrap_or(0..0);
    let mut j = egui::text::LayoutJob::default();
    for (t, col) in [(&s[..r.start], c), (&s[r.clone()], ep), (&s[r.end..], c)] {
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
        Stand::Doubt | Stand::Choose => (Icon::Need, k.warn),
        Stand::Looking => (Icon::Ring, k.accent_text),
        Stand::Read => (Icon::Guess, k.dim),
        Stand::Ready => (Icon::Matched, k.text),
        Stand::Right => (Icon::Same, k.dim),
        Stand::Done => (Icon::Check, k.accent_text),
    }
}

pub fn text(ui: &Ui, s: &str, f: FontId, c: Color32, w: f32) -> Arc<egui::Galley> {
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
        if self.view.is_empty() {
            self.heads(ui);
            ui.add_space(24.0);
            ui.vertical_centered(|ui| ui.label(egui::RichText::new("No file here fits the filter").font(bold(17.0)).color(k.dim)));
            return;
        }
        let all = ui.available_rect_before_wrap();
        let mut left = all;
        left.max.x -= MAP;
        let list = Rect::from_min_max(all.min + vec2(0.0, 26.0), all.max);
        let to = self.map(ui, Rect::from_min_max(pos2(left.right(), list.top()), list.max), &k);
        ui.scope_builder(UiBuilder::new().max_rect(left), |ui| {
            self.heads(ui);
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
            if let Some(y) = to {
                area = area.vertical_scroll_offset(y);
            }
            let out = area.show_rows(ui, H, self.view.len(), |ui, range| {
                for n in range {
                    self.row(ui, n, &k);
                }
            });
            self.scrolled = out.state.clamped_offset().y;
        });
    }

    /// Whether a line waits for someone, or is a guess, on the page that is open.
    fn wants(&self, r: &Row) -> u8 {
        let needs = match self.listed() {
            Tab::Rename => match r.stand() {
                s if s < Stand::Looking => true,
                s => return u8::from(s == Stand::Read),
            },
            Tab::Subtitles => r.slots.iter().any(crate::subs_page::Slot::waits),
            Tab::Convert => r.held.is_some() || matches!(r.conv, Some(Err(_))),
            _ => false,
        };
        if needs { 2 } else { 0 }
    }

    /// The whole list, however long: what needs someone and where. Gives the place that was pressed.
    fn map(&mut self, ui: &mut Ui, r: Rect, k: &Colors) -> Option<f32> {
        let n = self.view.len();
        let whole = n as f32 * H;
        // Beside a short list each mark stands at its line.
        let high = r.height().min(whole);
        let px = high.max(1.0) as usize;
        // On the other pages lines change without the list being sifted.
        let old = self.lines.map_at.is_none_or(|t| self.listed() != Tab::Rename && t.elapsed().as_millis() > 500);
        if old || self.lines.map.len() != px {
            let mut map = vec![0; px];
            for (at, i) in self.view.iter().enumerate() {
                let w = self.wants(&self.rows[*i]);
                if w > 0 {
                    let (a, b) = (at * px / n, ((at + 1) * px / n).max(at * px / n + 1));
                    map[a..b.min(px)].iter_mut().for_each(|m| *m = w.max(*m));
                }
            }
            (self.lines.map, self.lines.map_at) = (map, Some(Instant::now()));
        }
        let p = ui.painter();
        let bar = |a: f32, b: f32| Rect::from_min_max(pos2(r.left() + 3.0, r.top() + a), pos2(r.right() - 3.0, r.top() + b));
        let mut at = 0;
        for run in self.lines.map.chunk_by(|a, b| a == b) {
            if run[0] > 0 {
                // A single one in thousands is still seen.
                let long = if run[0] == 2 { run.len().max(3) } else { run.len() };
                p.rect_filled(bar(at as f32, (at + long) as f32), 1.0, if run[0] == 2 { k.warn } else { k.line });
            }
            at += run.len();
        }
        if whole > r.height() {
            let part = |y: f32| y / whole * high;
            let seen = bar(part(self.scrolled), part(self.scrolled + r.height()).max(part(self.scrolled) + 6.0)).expand2(vec2(2.0, 0.0));
            p.rect_filled(seen, 2.0, k.text.gamma_multiply(0.14));
        }
        let resp = ui.interact(r, ui.scope_id().with("map"), Sense::click_and_drag());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Map of the list"));
        let at = resp.interact_pointer_pos().filter(|_| resp.clicked() || resp.dragged());
        resp.on_hover_text(match self.listed() {
            Tab::Rename => "The whole list. Yellow needs you, gray is a guess. Press to go there",
            _ => "The whole list. Yellow needs you. Press to go there",
        });
        at.map(|p| ((p.y - r.top()) / high * whole - r.height() / 2.0).clamp(0.0, (whole - r.height()).max(0.0)))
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

    /// Whether lines are taken apart into title, year, number and so on.
    fn in_parts(&self) -> bool {
        self.laid == Shape::Compact && self.listed() == Tab::Rename && !self.lines.whole
    }

    /// Where the kind, the size and the state go: at the end, each when it is asked for.
    fn ends(&self, w: f32) -> (Option<Range<f32>>, Option<Range<f32>>, Range<f32>) {
        let rename = self.listed() == Tab::Rename;
        let state = w - if rename { 122.0 } else { 0.0 }..w;
        let size = (self.lines.size.unwrap_or(!rename || w >= 1000.0)).then(|| state.start - 74.0..state.start);
        let x = size.as_ref().map_or(state.start, |s| s.start);
        ((self.lines.kind || !rename).then(|| x - 98.0..x), size, state)
    }

    /// Title, year, number, episode and what was cut.
    fn parts_at(&self, w: f32) -> [Range<f32>; 5] {
        let (kind, size, state) = self.ends(w);
        let end = kind.or(size).map_or(state.start, |x| x.start);
        let (left, year, num) = (56.0, 50.0, 78.0);
        let room = (end - left - year - num).max(120.0);
        let [a, b] = self.lines.split;
        let y = left + room * a;
        let e = y + year + num;
        let c = left + year + num + room * b;
        [left..y, y..y + year, y + year..e, e..c, c..end]
    }

    /// Where everything stands in a row of this width.
    fn cols(&self, w: f32) -> Cols {
        let split = self.split[self.laid as usize];
        let two = |left: f32, right: f32| {
            let mid = left + (right - left).max(80.0) * split;
            (left..mid, mid..right)
        };
        match self.laid {
            Shape::Compact => {
                let (kind, size, state) = self.ends(w);
                let end = kind.as_ref().or(size.as_ref()).map_or(state.start, |x| x.start);
                let (name, new) = two(30.0, end);
                Cols { name, new, kind, size, state }
            }
            Shape::Covers => {
                let last = if w >= 540.0 { 114.0 } else { 28.0 };
                let size = if w >= 640.0 { 66.0 } else { 0.0 };
                let (name, new) = two(50.0, w - last - size);
                Cols { name, new, kind: None, size: (size > 0.0).then_some(w - last - size..w - last), state: w - last..w }
            }
        }
    }

    /// Its page: in the preferences the list is seen as it is while renaming.
    pub fn listed(&self) -> Tab {
        if self.tab == Tab::Prefs { Tab::Rename } else { self.tab }
    }

    fn heads(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let (r, back) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
        ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, k.line));
        // The tick for all that are shown.
        let on = !self.view.is_empty() && self.view.iter().take(2000).all(|i| self.rows[*i].item.picked);
        let t = Rect::from_center_size(r.left_center() + vec2(17.0, 0.0), vec2(14.0, 14.0));
        let hit = ui.interact(t.expand(4.0), ui.scope_id().with("all"), Sense::click()).on_hover_text("Tick or untick all that are shown");
        hit.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, "All"));
        icon(ui.painter(), t, Icon::Tick(on), if on { k.accent } else { k.faint });
        if hit.clicked() {
            let ids: BTreeSet<Id> = self.view.iter().map(|i| self.rows[*i].id).collect();
            self.tick_rows(&ids, !on);
        }
        let parts = self.in_parts();
        let (all, kind, size, state) = if parts {
            let [t, y, n, e, c] = self.parts_at(r.width());
            let (kind, size, state) = self.ends(r.width());
            (vec![(t, "Title", Sort::Title), (y, "Year", Sort::Year), (n, "Number", Sort::Number), (e, "Episode or track", Sort::Episode), (c, "Cut from the old name", Sort::Cut)], kind, size, state)
        } else {
            let c = self.cols(r.width());
            let (first, second) = match self.listed() {
                Tab::Subtitles => ("Name", "Subtitles"),
                Tab::Chapters => ("Name", "Chapters"),
                Tab::Convert => ("Name", "Space saved"),
                _ => ("Old name", "New name"),
            };
            (vec![(c.name, first, Sort::Name), (c.new, second, Sort::New)], c.kind, c.size, c.state)
        };
        let grips: Vec<f32> = if parts { vec![all[1].0.start, all[4].0.start] } else { vec![all[1].0.start] };
        let ends = [kind.map(|x| (x, "Kind", Sort::Kind)), size.map(|x| (x, "Size", Sort::Size)), (state.end - state.start > 40.0).then_some((state, "State", Sort::Stand))];
        for (at, name, by) in all.into_iter().chain(ends.into_iter().flatten()) {
            let c = Rect::from_min_max(pos2(r.left() + at.start + 6.0, r.top()), pos2(r.left() + at.end - 5.0, r.bottom()));
            let resp = ui.interact(c, ui.scope_id().with(("head", name)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Sort by {}", name.to_lowercase())));
            let on = self.sort.0 == by;
            let label = match (on, self.sort.1) {
                (true, false) => format!("{name} ↑"),
                (true, true) => format!("{name} ↓"),
                _ => name.to_owned(),
            };
            let col = if on || resp.hovered() { k.text } else { k.dim };
            let g = text(ui, &label, if on { bold(12.0) } else { font(12.0) }, col, c.width());
            ui.painter().galley(pos2(c.left(), c.center().y - g.size().y / 2.0), g, col);
            if resp.clicked() {
                // Up, down, then the order they were added in.
                self.sort = match (on, self.sort.1) {
                    (true, false) => (by, true),
                    (true, true) => (Sort::Added, false),
                    _ => (by, false),
                };
                self.dirty = true;
            }
            resp.context_menu(|ui| self.columns(ui));
        }
        back.context_menu(|ui| self.columns(ui));
        for (n, x) in grips.into_iter().enumerate() {
            let x = r.left() + x;
            let grip = ui.interact(Rect::from_center_size(pos2(x, r.center().y), vec2(9.0, 24.0)), ui.scope_id().with(("split", n)), Sense::drag());
            let live = grip.hovered() || grip.dragged();
            ui.painter().vline(x, r.y_range().shrink(7.0), Stroke::new(1.0, if live { k.accent } else { k.line }));
            if live {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            let Some(p) = grip.interact_pointer_pos().filter(|_| grip.dragged()) else { continue };
            if parts {
                let [t, _, num, _, cut] = self.parts_at(r.width());
                let fixed = num.end - t.end;
                let room = cut.end - t.start - fixed;
                let x = p.x - r.left() - t.start;
                let [a, b] = &mut self.lines.split;
                if n == 0 { *a = (x / room).clamp(0.12, *b - 0.12) } else { *b = ((x - fixed) / room).clamp(*a + 0.12, 0.92) }
            } else {
                let c = self.cols(r.width());
                self.split[self.laid as usize] = ((p.x - r.left() - c.name.start) / (c.new.end - c.name.start)).clamp(0.2, 0.8);
            }
        }
    }

    pub fn columns_menu(&mut self, ui: &mut Ui) {
        let stay = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let (r, _) = egui::containers::menu::MenuButton::new("Columns").config(stay).ui(ui, |ui| self.columns(ui));
        r.on_hover_text("What each line shows, and in what order they stand");
    }

    /// What each line shows, and the order of the lines.
    fn columns(&mut self, ui: &mut Ui) {
        ui.set_min_width(210.0);
        let head = |ui: &mut Ui, s: &str| drop(ui.label(egui::RichText::new(s).font(bold(13.0))));
        let page = self.listed();
        if page == Tab::Rename {
            head(ui, "Show");
            for (whole, name) in [(false, "Title, year, number, episode"), (true, "Old name and new name")] {
                if choice(ui, self.lines.whole == whole, name).clicked() {
                    self.lines.whole = whole;
                }
            }
            let mut size = self.ends(ui.ctx().content_rect().width()).1.is_some();
            if check(ui, &mut size, "Size").changed() {
                self.lines.size = Some(size);
            }
            check(ui, &mut self.lines.kind, "Kind");
            ui.add_space(6.0);
        }
        head(ui, "Sort by");
        let second = match page {
            Tab::Subtitles => "Subtitles",
            Tab::Chapters => "Chapters",
            Tab::Convert => "Space saved",
            _ => "New name",
        };
        let mut all = vec![(Sort::Added, "The order they were added")];
        if page == Tab::Rename {
            all.extend([(Sort::Title, "Title"), (Sort::Year, "Year"), (Sort::Number, "Number"), (Sort::Episode, "Episode or track"), (Sort::Cut, "Cut from the old name"), (Sort::Name, "Old name")]);
        } else {
            all.push((Sort::Name, "Name"));
        }
        all.extend([(Sort::New, second), (Sort::Stand, "State"), (Sort::Kind, "Kind"), (Sort::Size, "Size")]);
        for (by, name) in all {
            if choice(ui, self.sort.0 == by, name).clicked() {
                self.sort.0 = by;
                self.dirty = true;
            }
        }
        if check(ui, &mut self.sort.1, "The other way round").changed() {
            self.dirty = true;
        }
    }

    /// Puts the view in the chosen order.
    pub fn order(&self, view: &mut [usize]) {
        let (rows, tab) = (&self.rows, self.listed());
        let natural = wmr_core::job::natural;
        let place = |r: &Row| {
            let i = &r.item.info;
            (i.disc.unwrap_or(0), i.season.unwrap_or(0), i.episode().or(i.absolute).or(i.track).unwrap_or(0), i.date.clone())
        };
        match self.sort.0 {
            Sort::Added => {}
            Sort::Name => view.sort_by_cached_key(|i| natural(&rows[*i].called(tab))),
            Sort::New => match tab {
                Tab::Rename => view.sort_by_cached_key(|i| natural(&rows[*i].shown)),
                Tab::Convert => {
                    let saves = |i: &usize| rows[*i].real.as_ref().or(rows[*i].est.as_ref().and_then(|e| e.as_ref().ok())).map_or(f64::MIN, |s| f64::from(s.saves()));
                    view.sort_by(|a, b| saves(b).total_cmp(&saves(a)));
                }
                _ => view.sort_by_cached_key(|i| (!crate::subs_page::is_video(&rows[*i]), self.tells(&rows[*i], &wmr_ui::theme::DARK, Color32::GRAY).0)),
            },
            Sort::Title => view.sort_by_cached_key(|i| (natural(title_of(&rows[*i])), place(&rows[*i]))),
            Sort::Year => view.sort_by_key(|i| rows[*i].item.info.year.unwrap_or(i32::MAX)),
            Sort::Number => view.sort_by_cached_key(|i| place(&rows[*i])),
            Sort::Episode => view.sort_by_cached_key(|i| natural(name_of(&rows[*i]))),
            Sort::Cut => view.sort_by_cached_key(|i| if rows[*i].shown.is_empty() { String::new() } else { crate::splice::join(&rows[*i]).cut.to_lowercase() }),
            Sort::Stand => view.sort_by_key(|i| rows[*i].stand()),
            Sort::Kind => view.sort_by_key(|i| rows[*i].item.info.kind),
            Sort::Size => view.sort_by_key(|i| std::cmp::Reverse(rows[*i].item.size)),
        }
    }

    fn known(&mut self, i: usize) -> Arc<Cells> {
        let r = &self.rows[i];
        self.lines.known.entry(r.id).or_insert_with(|| Arc::new(cells(r))).clone()
    }

    pub fn row(&mut self, ui: &mut Ui, n: usize, k: &Colors) {
        let Some(i) = self.view.get(n).copied().filter(|i| *i < self.rows.len()) else { return };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), H), Sense::hover());
        let row = &self.rows[i];
        let id = row.id;
        let resp = ui.interact(r, ui.scope_id().with(("row", id)), Sense::click());
        let on = self.sel.contains(&id);
        let tab = self.listed();
        resp.widget_info(|| {
            let s = match tab {
                Tab::Rename => format!("{}, {}: {}", row.name, row.says(), row.shown),
                _ if self.has_none(row) => row.called(tab).into_owned(),
                _ => format!("{}, {}", row.called(tab), self.tells(row, k, k.faint).0),
            };
            egui::WidgetInfo::selected(egui::Role::ListItem, true, on, s)
        });
        let p = ui.painter();
        if on || resp.hovered() {
            p.rect_filled(r, 0.0, if on { k.was_on } else { k.hover });
        }
        if self.cursor == Some(id) && !self.sel.is_empty() {
            // Where the keyboard is.
            for y in [r.top() + 0.5, r.bottom() - 0.5] {
                p.hline(r.x_range(), y, Stroke::new(1.0, k.text));
            }
        }
        let tick = if self.laid == Shape::Compact { 17.0 } else { 35.0 };
        let picked = row.item.picked;
        let t = Rect::from_center_size(r.left_center() + vec2(tick, 0.0), vec2(14.0, 14.0));
        icon(p, t, Icon::Tick(picked), if picked { k.accent } else { k.faint });
        let box_ = ui.interact(t.expand(4.0), ui.scope_id().with(("tick", id)), Sense::hover());
        box_.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, picked, format!("Use {}", row.name)));
        if self.in_parts() { self.pieces_of(ui, r, n, i, k) } else { self.whole(ui, r, i, on, k) }
        let says = self.tells_all(&self.rows[i]);
        let resp = resp.on_hover_ui(|ui| tip(ui, &self.rows[i], &says));
        let pos = resp.interact_pointer_pos();
        if resp.clicked() {
            if pos.is_some_and(|p| p.x < r.left() + tick + 13.0) {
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
            self.play();
        }
        if resp.secondary_clicked() && !on {
            self.pick(n, false, false);
        }
        resp.context_menu(|ui| self.menu(ui, i));
    }

    /// A line taken apart: what the file is, and what is left of its old name.
    fn pieces_of(&mut self, ui: &mut Ui, r: Rect, n: usize, i: usize, k: &Colors) {
        let c = self.known(i);
        let same = |a: &mut App, n: Option<usize>| n.and_then(|n| a.view.get(n)).copied().is_some_and(|i| a.known(i).family == c.family);
        let (above, below) = (same(self, n.checked_sub(1)), same(self, Some(n + 1)));
        let row = &self.rows[i];
        let stand = row.stand();
        let p = ui.painter().clone();
        if above || below {
            p.rect_filled(Rect::from_min_size(r.min, vec2(4.0, H)), 0.0, spine(row));
        }
        let [title, year, number, name, cut] = self.parts_at(r.width());
        // The line's own words are strong. What stays as it is, or is left out, steps back.
        let strong = if row.item.picked && stand != Stand::Right { k.text } else { k.dim };
        let put = |at: &Range<f32>, s: &str, f: FontId, c: Color32| {
            let g = text(ui, s, f, c, at.end - at.start - 12.0);
            p.galley(pos2(r.left() + at.start + 6.0, r.center().y - g.size().y / 2.0), g, c);
        };
        let shade = |new: bool, c: Color32| if new && strong == k.text { k.accent_text } else { c };
        put(&title, &c.title.0, if above { font(13.0) } else { bold(13.0) }, if above { k.dim } else { strong });
        let asks = stand == Stand::Choose;
        if asks && c.year.0.is_empty() {
            put(&year, "?", bold(13.0), k.warn);
        }
        put(&year, &c.year.0, font(13.0), shade(c.year.1, strong));
        put(&number, &c.number.0, bold(13.0), shade(c.number.1, strong));
        let (pic, col) = mark(row, k);
        let says = match stand {
            Stand::Choose => crate::splice::question(row),
            Stand::Failed | Stand::Doubt | Stand::Blocked | Stand::Looking => row.says(),
            Stand::Done if row.lacks.is_some() => row.says(),
            _ => String::new(),
        };
        let mut over = false;
        if !says.is_empty() {
            // What is in the way may take the room of what was cut.
            over = p.layout_no_wrap(says.clone(), font(13.0), col).size().x > name.end - name.start - 12.0;
            put(&(name.start..if over { cut.end } else { name.end }), &says, font(13.0), col);
        } else if !c.name.0.is_empty() {
            put(&name, &c.name.0, font(13.0), shade(c.name.1, strong));
        } else if row.item.info.kind.is_series() && row.item.found.is_none() {
            put(&name, "not searched yet", font(12.0), k.faint);
        }
        if !over && !c.cut.is_empty() {
            let w = cut.end - cut.start - 12.0;
            let g = wmr_ui::widgets::marked(ui, &[(c.cut.clone(), wmr_ui::widgets::Piece::Cut)], FontId::monospace(12.0), k.dim, w);
            p.galley(pos2(r.left() + cut.start + 6.0, r.center().y - g.size().y / 2.0), g, k.faint);
        }
        self.end_cells(ui, r, i, self.ends(r.width()), (pic, col), k.dim);
        if !above {
            self.cover(ui, Rect::from_center_size(r.left_center() + vec2(43.0, 0.0), vec2(14.0, 21.0)), i);
        }
    }

    /// The kind, the size and the state of a line.
    fn end_cells(&self, ui: &Ui, r: Rect, i: usize, (kind, size, state): (Option<Range<f32>>, Option<Range<f32>>, Range<f32>), (pic, col): (Icon, Color32), c: Color32) {
        let (row, p) = (&self.rows[i], ui.painter());
        let put = |x: f32, s: &str, c: Color32, w: f32| {
            let g = text(ui, s, font(12.0), c, w);
            p.galley(pos2(r.left() + x, r.center().y - g.size().y / 2.0), g, c);
        };
        if let Some(x) = kind {
            put(x.start + 6.0, row.item.info.kind.label(), c, x.end - x.start - 8.0);
        }
        if let Some(x) = size {
            put(x.start + 6.0, &wmr_panes::network::size(row.item.size), c, x.end - x.start - 8.0);
        }
        let w = state.end - state.start;
        if self.listed() != Tab::Rename {
            if self.laid == Shape::Covers && w > 60.0 {
                put(state.start + 6.0, row.item.info.kind.label(), c, w - 8.0);
            }
            return;
        }
        icon(p, Rect::from_center_size(r.left_center() + vec2(state.start + 13.0, 0.0), vec2(12.5, 12.5)), pic, col);
        if w > 60.0 {
            put(state.start + 26.0, word(row), col, w - 28.0);
        }
    }

    /// Whether this page has nothing for such a file: a song has no subtitles.
    fn has_none(&self, r: &Row) -> bool {
        !crate::subs_page::is_video(r)
            && match self.listed() {
                Tab::Subtitles | Tab::Chapters => true,
                Tab::Convert => r.conv.is_none() && r.held.is_none() && !matches!(r.est, Some(Ok(_))),
                _ => false,
            }
    }

    /// A line with its names in whole, or with what the open page has to say about it.
    fn whole(&self, ui: &Ui, r: Rect, i: usize, on: bool, k: &Colors) {
        let (row, tab, p) = (&self.rows[i], self.listed(), ui.painter());
        let c = self.cols(r.width());
        let stand = row.stand();
        let (pic, col) = mark(row, k);
        // On the lilac of a selected row the faintest color can't be read.
        let faint = if on { k.dim } else { k.faint };
        let fade = if row.item.picked { k.text } else { k.dim };
        let compact = self.laid == Shape::Compact;
        let face = if compact { FontId::monospace(12.0) } else { font(12.0) };
        let lay = |x: f32, g: Arc<egui::Galley>, c: Color32| {
            let w = g.size().x;
            p.galley(pos2(r.left() + x, r.center().y - g.size().y / 2.0), g, c);
            w
        };
        let put = |x: f32, s: &str, c: Color32, w: f32| lay(x, text(ui, s, font(12.0), c, w), c);
        let one = p.layout_no_wrap("0000000000".into(), face.clone(), fade).size().x / 10.0;
        let short = |s: &str, room: f32| if compact { middle(s, (room / one) as usize) } else { s.to_owned() };
        let room = c.name.end - c.name.start - 12.0;
        lay(c.name.start + 6.0, text(ui, &short(&row.called(tab), room), face.clone(), if tab == Tab::Rename { k.dim } else { fade }, room + 2.0), k.dim);
        let (mid, room) = (c.new.start + 6.0, c.new.end - c.new.start - 12.0);
        if tab == Tab::Rename {
            match stand {
                Stand::Right => drop(lay(mid, text(ui, &short(&row.name, room), face, faint, room), faint)),
                Stand::Ready | Stand::Read | Stand::Done if !row.shown.is_empty() && compact => {
                    let s = row.shown.replace('\\', "/");
                    let at = s.rfind('/').map_or(0, |i| i + 1);
                    // The name itself is what is read: folders give way first.
                    let name = numbered(ui, &short(&s[at..], room), face.clone(), fade, k.accent_text, room + 2.0);
                    let left = room - name.size().x;
                    let dir = if left < 40.0 { 0.0 } else { lay(mid, text(ui, &s[..at], face, faint, left), faint) };
                    lay(mid + dir, name, fade);
                }
                Stand::Ready | Stand::Read | Stand::Done if !row.shown.is_empty() => {
                    // A name that is only guessed is fainter than one that was looked for.
                    let fade = if stand == Stand::Read { k.dim } else { fade };
                    let (num, name) = App::short(row);
                    let mut x = mid;
                    if !num.is_empty() {
                        x += lay(mid, text(ui, &num, bold(12.0), fade, room), fade) + 7.0;
                    }
                    lay(x, text(ui, &name, face, fade, mid + room - x), fade);
                }
                _ => drop(put(mid, &row.says(), col, room)),
            }
        } else if let (Tab::Convert, Some(Ok(f))) = (tab, &row.conv)
            && *f < 1.0
        {
            let b = Rect::from_min_size(pos2(r.left() + mid, r.center().y - 3.0), vec2((room - 40.0).clamp(20.0, 220.0), 6.0));
            p.rect_filled(b, 3.0, k.line);
            p.rect_filled(Rect::from_min_size(b.min, vec2(b.width() * f, 6.0)), 3.0, k.accent);
            p.text(b.right_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, format!("{:.0}%", f * 100.0), font(12.0), k.dim);
        } else if !self.has_none(row) {
            if self.tab == Tab::Subtitles && row.slots.len() > 1 {
                // Each language has its own colour.
                let mut x = 0.0;
                for (s, c) in crate::subs_page::parts(&row.slots, k) {
                    if room - x > 30.0 {
                        x += put(mid + x, &s, c, room - x) + 12.0;
                    }
                }
            } else {
            let (s, c, more) = self.tells(row, k, faint);
            let w = put(mid, &s, c, room);
            if !more.is_empty() && room - w > 60.0 {
                put(mid + w + 8.0, &more, faint, room - w - 8.0);
            }
            }
        }
        self.end_cells(ui, r, i, (c.kind, c.size, c.state), (pic, col), faint);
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
        if ui.button("Play here").clicked() {
            self.play();
        }
        if ui.button("Open in your own player").clicked() {
            crate::app::open(&path);
        }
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

pub fn tip(ui: &mut Ui, r: &Row, says: &str) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_names_keep_their_number_and_ending() {
        let s = "Harbour Lights of the Northern Coast (2019) - S01E02 - The Second Time Around the Old Lighthouse.mkv";
        for most in 24..=s.len() {
            let m = middle(s, most);
            assert!(m.chars().count() <= most && m.contains("S01E02") && m.ends_with(".mkv"), "{most}: {m}");
        }
        assert_eq!(middle(s, 200), s);
        assert_eq!(&"show.s01e02-e03.mkv"[number_in("show.s01e02-e03.mkv").unwrap()], "s01e02-e03");
        assert_eq!(number_in("[Grp] Kumo - 012 [1080p].mkv"), Some(13..16));
        assert_eq!(number_in("Night Ferry (1987).avi"), None);
        assert!(middle("風の町のとても長い名前のファイル.mkv", 14).ends_with(".mkv"));
    }
}
