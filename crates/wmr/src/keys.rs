//! What the keyboard does, and the window that tells it. ⌘ on a Mac is Ctrl elsewhere: egui's `COMMAND` is both.

use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Key, KeyboardShortcut, Modifiers as M, RichText, ScrollArea, Ui};
use wmr_ui::theme::{bold, colors, font};

use crate::app::{App, Tab};
use crate::names::{big, card, sheet};
use crate::work::Id;

pub const TABS: [(Key, Tab); 7] = [
    (Key::Num1, Tab::Rename),
    (Key::Num2, Tab::Subtitles),
    (Key::Num3, Tab::Chapters),
    (Key::Num4, Tab::Convert),
    (Key::Num5, Tab::Tools),
    (Key::Num6, Tab::Auto),
    (Key::Num7, Tab::History),
];

/// The keys for answers, by number.
pub const DIGITS: [Key; 5] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5];

const MOVES: [(Key, i64); 6] = [
    (Key::ArrowDown, 1),
    (Key::ArrowUp, -1),
    (Key::PageDown, 20),
    (Key::PageUp, -20),
    (Key::Home, i64::MIN / 2),
    (Key::End, i64::MAX / 2),
];

/// How keys are written on this system.
pub fn written(ctx: &egui::Context, m: M, k: Key) -> String {
    ctx.format_shortcut(&KeyboardShortcut::new(m, k))
}

impl App {
    pub fn go_to(&mut self, t: Tab) {
        self.tab = t;
        self.learn = false;
        if t == Tab::History {
            self.ask_past();
        }
    }

    pub fn keys(&mut self, ctx: &egui::Context) {
        let hit = |m: M, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        // The toolkit takes the focus away before this is asked.
        let typed = std::mem::replace(&mut self.typing, ctx.text_edit_focused());
        if typed && !self.typing {
            hit(M::NONE, Key::Escape);
            hit(M::NONE, Key::Enter);
        }
        if self.show_keys && hit(M::NONE, Key::F1) {
            self.show_keys = false;
            return;
        }
        if self.modal_open() || self.learn_over() || egui::Popup::is_any_open(ctx) {
            return;
        }
        // These work while something is typed too. The ones with more keys come first: the others would take them.
        if hit(M::NONE, Key::F1) || hit(M::COMMAND, Key::Slash) {
            self.show_keys = true;
            return;
        }
        if hit(M::COMMAND | M::SHIFT, Key::O) {
            self.ask_folder();
        } else if hit(M::COMMAND, Key::O) {
            self.ask_files();
        }
        if hit(M::COMMAND, Key::Comma) {
            self.go_to(if self.tab == Tab::Prefs { Tab::Rename } else { Tab::Prefs });
        }
        if hit(M::COMMAND, Key::W) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        for (k, t) in TABS {
            if hit(M::COMMAND, k) {
                self.go_to(t);
            }
        }
        for (m, by) in [(M::CTRL | M::SHIFT, TABS.len() - 1), (M::CTRL, 1)] {
            if hit(m, Key::Tab) {
                let now = TABS.iter().position(|(_, t)| *t == self.tab);
                self.go_to(TABS[now.map_or(0, |n| (n + by) % TABS.len())].1);
            }
        }
        if hit(M::COMMAND, Key::F) {
            self.focus_find = true;
        }
        if hit(M::COMMAND, Key::Enter) {
            self.go_now = true;
        }
        if self.tab == Tab::Rename && hit(M::COMMAND, Key::L) && self.counts.unasked > 0 && !self.held_up() {
            self.look_up(true);
        }
        if ctx.text_edit_focused() {
            return;
        }
        if hit(M::COMMAND, Key::Z) && !self.held_up() {
            if self.list_undo() {
                self.undo(crate::app::LIST.into());
            } else if let Some(id) = self.last.clone() {
                self.undo(id);
            }
        }
        match self.tab {
            Tab::Prefs | Tab::Auto | Tab::Tools => {}
            Tab::History => self.history_keys(ctx),
            _ => self.list_keys(ctx),
        }
    }

    fn history_keys(&mut self, ctx: &egui::Context) {
        let hit = |k: Key| ctx.input_mut(|i| i.consume_key(M::NONE, k));
        let by = i64::from(hit(Key::ArrowDown)) - i64::from(hit(Key::ArrowUp));
        if by == 0 || self.past.is_empty() {
            return;
        }
        // From one batch to the next: they are put back whole.
        let mut all: Vec<&str> = self.past.iter().map(|p| p.batch.as_str()).collect();
        all.dedup();
        let now = self.past_sel.as_ref().and_then(|b| all.iter().position(|x| x == b));
        let to = now.map_or(0, |n| (n as i64 + by).clamp(0, all.len() as i64 - 1) as usize);
        self.past_sel = Some(all[to].to_owned());
        self.follow = true;
    }

    fn list_keys(&mut self, ctx: &egui::Context) {
        let hit = |m: M, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        // A button that was reached with Tab takes these itself.
        let free = ctx.memory(|m| m.focused()).is_none();
        if hit(M::COMMAND | M::SHIFT, Key::A) || hit(M::COMMAND, Key::D) || (free && hit(M::NONE, Key::Escape)) {
            self.sel.clear();
            self.anchor = None;
        }
        if hit(M::COMMAND, Key::A) {
            self.sel = self.view.iter().map(|i| self.rows[*i].id).collect();
            self.cursor = self.cursor.or(self.view.first().map(|i| self.rows[*i].id));
        }
        if (hit(M::NONE, Key::Delete) || hit(M::NONE, Key::Backspace)) && !self.sel.is_empty() && !self.held_up() {
            self.remove(&self.sel.clone());
        }
        let on_this = self.cursor.filter(|c| self.view.iter().any(|i| self.rows[*i].id == *c));
        if hit(M::CTRL, Key::Space) {
            if let Some(n) = on_this.and_then(|c| self.view.iter().position(|i| self.rows[*i].id == c)) {
                self.pick(n, false, true);
            }
        } else if free && hit(M::NONE, Key::Space) && !self.sel.is_empty() {
            let s = self.sel.clone();
            let on = self.rows.iter().any(|r| s.contains(&r.id) && !r.item.picked);
            self.tick_rows(&s, on);
        }
        if (hit(M::NONE, Key::F2) || (free && hit(M::NONE, Key::Enter))) && !self.sel.is_empty() {
            self.open_part(crate::side::Part::Fields);
        }
        // While a name is being typed to jump to, these are letters of it. With Shift they always are.
        if self.jump.as_ref().is_none_or(|j| j.1.elapsed() >= Duration::from_millis(900)) {
            let mut done = None;
            for (n, k) in DIGITS.into_iter().enumerate() {
                if ctx.input(|i| i.modifiers.is_none() && i.key_pressed(k)) && self.answer_number(n) {
                    done = Some((n + 1).to_string());
                }
            }
            for (k, name) in [(Key::R, "R"), (Key::D, "D")] {
                if hit(M::NONE, k) {
                    self.press(name);
                    done = Some(name.to_lowercase());
                }
            }
            if let Some(s) = done {
                // The same press comes as a letter too.
                ctx.input_mut(|i| i.events.retain(|e| !matches!(e, Event::Text(t) if *t == s)));
            }
        }
        if hit(M::COMMAND, Key::I) && !self.sel.is_empty() {
            self.play();
        }
        if !self.view.is_empty() {
            self.moves(ctx);
        }
        self.typed(ctx);
    }

    fn moves(&mut self, ctx: &egui::Context) {
        let hit = |m: M, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        let last = self.view.len() as i64 - 1;
        let now = self.cursor.and_then(|c| self.view.iter().position(|i| self.rows[*i].id == c));
        let mut go: Option<(i64, bool, bool)> = None;
        for (k, by) in MOVES {
            // On a Mac ⌘↑ and ⌘↓ are the first and the last. Elsewhere Ctrl moves and leaves what is selected.
            let far = if by < 0 { i64::MIN / 2 } else { i64::MAX / 2 };
            let mac = cfg!(target_os = "macos");
            if hit(M::COMMAND | M::SHIFT, k) {
                go = Some((if mac { far } else { by }, true, false));
            } else if hit(M::SHIFT, k) {
                go = Some((by, true, false));
            } else if hit(M::COMMAND, k) {
                go = Some((if mac { far } else { by }, false, !mac));
            } else if hit(M::NONE, k) {
                go = Some((by, false, false));
            }
        }
        let Some((by, range, only_move)) = go else { return };
        let to = match now {
            Some(n) => (n as i64).saturating_add(by).clamp(0, last),
            None if by > 1 << 40 => last,
            None => 0,
        } as usize;
        if only_move {
            self.cursor = Some(self.rows[self.view[to]].id);
        } else {
            self.pick(to, range, false);
        }
        self.follow = true;
    }

    /// Copying, pasting, and letters that jump to a name.
    fn typed(&mut self, ctx: &egui::Context) {
        let events: Vec<Event> = ctx.input(|i| {
            i.events.iter().filter(|e| matches!(e, Event::Copy | Event::Paste(_) | Event::Text(_))).cloned().collect()
        });
        for e in events {
            match e {
                Event::Copy => {
                    let v: Vec<&str> = self
                        .view
                        .iter()
                        .map(|i| &self.rows[*i])
                        .filter(|r| self.sel.contains(&r.id))
                        .map(|r| if r.shown.is_empty() { r.name.as_str() } else { r.shown.as_str() })
                        .collect();
                    if !v.is_empty() {
                        ctx.copy_text(v.join("\n"));
                    }
                }
                Event::Paste(t) => {
                    let v: Vec<std::path::PathBuf> = t
                        .lines()
                        .take(10_000)
                        .map(|l| std::path::PathBuf::from(l.trim().trim_matches('"')))
                        .filter(|p| p.is_absolute() && p.exists())
                        .collect();
                    if v.is_empty() {
                        self.toast("Paste files by their full paths, one on each line", false);
                    } else {
                        self.add(v);
                    }
                }
                Event::Text(t) => {
                    let old =
                        self.jump.take().filter(|(_, at)| at.elapsed() < Duration::from_millis(900)).map(|(s, _)| s);
                    let fresh = old.is_none();
                    let mut s = old.unwrap_or_default();
                    if !(fresh && t.trim().is_empty()) {
                        s.push_str(&t.to_lowercase());
                        self.jump_to(&s);
                        self.jump = Some((s, Instant::now()));
                    }
                }
                _ => {}
            }
        }
    }

    fn jump_to(&mut self, s: &str) {
        let first = s.chars().next().unwrap_or(' ');
        // The same letter again goes to the next one with it.
        let again = s.chars().count() > 1 && s.chars().all(|c| c == first);
        let one = first.to_string();
        let (want, step) = if again { (one.as_str(), 1) } else { (s, usize::from(s.chars().count() == 1)) };
        let n = self.view.len();
        let now = self.cursor.and_then(|c| self.view.iter().position(|i| self.rows[*i].id == c));
        let from = now.map_or(0, |x| x + step);
        let fits = |at: &usize| self.rows[self.view[*at]].name.to_lowercase().starts_with(want);
        if let Some(at) = (0..n).map(|k| (from + k) % n).find(fits) {
            self.pick(at, false, false);
            self.follow = true;
        }
    }

    /// The row that is selected once these are gone.
    pub fn next_after(&self, gone: &std::collections::BTreeSet<Id>) -> Option<Id> {
        let ids: Vec<Id> = self.view.iter().map(|i| self.rows[*i].id).collect();
        let last = ids.iter().rposition(|i| gone.contains(i))?;
        ids[last..].iter().chain(ids[..last].iter().rev()).find(|i| !gone.contains(i)).copied()
    }

    pub fn keys_window(&mut self, ctx: &egui::Context) {
        if self.show_keys && keys_list(ctx) {
            self.show_keys = false;
        }
    }
}

/// What a key does: the keys, each on a cap of its own, and the words.
type Lines = Vec<(Vec<String>, &'static str)>;

/// The number key of a page, as it is written here.
pub fn page_key(ctx: &egui::Context, t: Tab) -> String {
    TABS.iter().find(|x| x.1 == t).map_or(String::new(), |x| written(ctx, M::COMMAND, x.0))
}

pub fn page_name(t: Tab) -> &'static str {
    match t {
        Tab::Rename => "Rename",
        Tab::Subtitles => "Subtitles",
        Tab::Chapters => "Chapters",
        Tab::Convert => "Convert",
        Tab::History => "Undo",
        Tab::Auto => "Automatic",
        Tab::Tools => "Tidy up",
        Tab::Prefs => "Preferences",
    }
}

fn groups(ctx: &egui::Context) -> [(&'static str, Lines); 4] {
    let c = |k| vec![written(ctx, M::COMMAND, k)];
    let cs = |k| vec![written(ctx, M::COMMAND | M::SHIFT, k)];
    let of = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let mac = ctx.os().is_mac();
    let cmd = if mac { "⌘ " } else { "Ctrl+" };
    let far = if mac { of(&["⌘ ↑ ↓", "Home", "End"]) } else { of(&["Home", "End"]) };
    let mut pages: Lines = TABS.iter().map(|(_, t)| (vec![page_key(ctx, *t)], page_name(*t))).collect();
    pages.extend([(c(Key::Comma), page_name(Tab::Prefs)), (of(&["Ctrl+Tab"]), "The next page")]);
    let any = vec![
        (c(Key::Enter), "Press the main button of the page"),
        (c(Key::Z), "Undo the last rename"),
        (c(Key::L), "Search online for titles"),
        (c(Key::F), "Find"),
        (c(Key::W), "Close the app"),
        (of(&["F1"]), "This list"),
    ];
    let files = vec![
        (c(Key::O), "Add files"),
        (cs(Key::O), "Add a folder"),
        (c(Key::V), "Add files by their copied paths"),
        (c(Key::C), "Copy the new names"),
        (of(&["Space"]), "Check or uncheck"),
        (of(&["Enter", "F2"]), "Change the title"),
        (of(&["R"]), "Answer all questions"),
        (of(&["1", "2", "3"]), "Choose an answer for the current file"),
        (of(&["D"]), "Issues and details"),
        (c(Key::I), "Play or pause the preview"),
        (of(&["Delete"]), "Remove from the list. The file stays"),
    ];
    let mut selecting = vec![
        (vec![format!("{cmd}click")], "Add one, or take it out"),
        (of(&["Shift+click"]), "All from the last one to here"),
        (vec![format!("{cmd}Shift+click")], "Add all from the last one to here"),
        (of(&["↑ ↓", "Page up", "Page down"]), "Move. Shift selects"),
        (far, "First and last"),
        (of(&["Ctrl+Space"]), "Add the current one, or take it out"),
        (c(Key::A), "Select all that are shown"),
        (of(&["Esc"]), "Select nothing"),
        (of(&["← →"]), "Close and open a title"),
        (of(&["Letters"]), "Jump to a name (Shift+R, Shift+D)"),
    ];
    if !mac {
        selecting.insert(5, (of(&["Ctrl+↑ ↓"]), "Move, and keep what is selected"));
    }
    [("Pages", pages), ("Files", files), ("Anywhere", any), ("Selecting", selecting)]
}

fn cap(ui: &mut Ui, s: &str) {
    let k = colors(ui);
    let g = ui.painter().layout_no_wrap(s.to_owned(), font(12.0), k.text);
    let (r, resp) = ui.allocate_exact_size(egui::vec2(g.size().x + 14.0, 20.0), egui::Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, s));
    ui.painter().rect_filled(r, 5.0, k.line);
    ui.painter().galley(r.center() - g.size() / 2.0, g, k.text);
}

fn group(ui: &mut Ui, (name, list): &(&'static str, Lines)) {
    card(ui, |ui| {
        ui.label(RichText::new(*name).font(bold(15.0)));
        ui.add_space(4.0);
        ui.spacing_mut().interact_size.y = 22.0;
        for (keys, what) in list {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let x = ui.cursor().left();
                keys.iter().for_each(|s| cap(ui, s));
                // The words stand in one line below each other, unless the keys need more.
                let gap = x + 128.0 - ui.cursor().left();
                ui.add_space(gap.max(4.0));
                ui.add(egui::Label::new(RichText::new(*what).color(colors(ui).dim)).truncate());
            });
        }
    });
    ui.add_space(10.0);
}

/// The list of all keys. True once it is to be closed. Where not all of it fits it scrolls, and says so.
fn keys_list(ctx: &egui::Context) -> bool {
    let all = groups(ctx);
    let room = ctx.content_rect().size();
    let wide = room.x >= 860.0;
    let mut close = false;
    let m = egui::Modal::new(egui::Id::unique("keys")).frame(sheet(ctx)).show(ctx, |ui| {
        ui.set_width(if wide { 800.0 } else { (room.x - 60.0).min(420.0) });
        ui.label(RichText::new("Keyboard and mouse").font(bold(22.0)));
        ui.add_space(8.0);
        ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
        let push = egui::Id::unique("keys on");
        let mut area = ScrollArea::vertical().max_height((room.y - 150.0).max(120.0)).min_scrolled_height((room.y - 150.0).max(120.0)).auto_shrink([false, true]);
        if let Some(to) = ui.data_mut(|d| d.remove_temp::<f32>(push)) {
            area = area.vertical_scroll_offset(to);
        }
        let out = area.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if wide {
                ui.spacing_mut().item_spacing.x = 12.0;
                ui.columns(2, |c| {
                    all[..2].iter().for_each(|g| group(&mut c[0], g));
                    all[2..].iter().for_each(|g| group(&mut c[1], g));
                });
            } else {
                all.iter().for_each(|g| group(ui, g));
            }
        });
        let (seen, at) = (out.inner_rect.height(), out.state.clamped_offset().y);
        let more = at + seen + 1.0 < out.content_size.y;
        if more {
            // What goes on below fades out.
            let (r, bg) = (out.inner_rect, colors(ui).bg);
            for n in 0..14 {
                let y = r.bottom() - 28.0 + n as f32 * 2.0;
                ui.painter().rect_filled(egui::Rect::from_x_y_ranges(r.x_range(), y..=y + 2.0), 0.0, bg.gamma_multiply(n as f32 / 14.0));
            }
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            // Its place stays when the end is reached, so that nothing moves.
            if out.content_size.y > seen + 1.0 && big(ui, if more { "More below ↓" } else { "Back to the top ↑" }, false, true).clicked() {
                let to = if more { at + seen - 40.0 } else { 0.0 };
                ui.data_mut(|d| d.insert_temp(push, to));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| close = big(ui, "Close", true, true).clicked());
        });
    });
    close || m.should_close()
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};

    fn picture(h: &mut Harness<'static>, name: &str) {
        if let Some(d) = std::env::var_os("WMR_SHOTS") {
            h.render().expect("drawn").save(std::path::Path::new(&d).join(format!("{name}.png"))).unwrap();
        }
    }

    fn list(x: f32, y: f32, name: &str) -> Harness<'static> {
        let mut set = false;
        let mut h = Harness::builder().with_size(egui::vec2(x, y)).build_ui(move |ui| {
            if !std::mem::replace(&mut set, true) {
                wmr_ui::theme::setup(ui.ctx());
            }
            keys_list(ui.ctx());
        });
        (0..4).for_each(|_| h.step());
        picture(&mut h, name);
        h
    }

    /// Where not all of it is seen, that is plain to see.
    #[test]
    fn the_list_of_keys_shows_all_or_says_there_is_more() {
        let h = list(1240.0, 760.0, "keys-1240");
        assert!(h.query_by_label("More below ↓").is_none() && h.query_by_label("This list").is_some());
        assert!(h.query_by_label("Tidy up").is_some() && h.query_by_label("Close").is_some());
        assert!(list(900.0, 560.0, "keys-900").query_by_label("More below ↓").is_some());
        let mut h = list(480.0, 400.0, "keys-small");
        for _ in 0..12 {
            let Some(b) = h.query_by_label("More below ↓") else { break };
            b.click();
            (0..3).for_each(|_| h.step());
        }
        assert!(h.query_by_label("Back to the top ↑").is_some());
        picture(&mut h, "keys-small-end");
    }
}
