//! The list of files. Only the rows in sight are drawn, so a hundred thousand cost no more than thirty.

use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{self, Color32, FontId, Sense, Ui, vec2};
use wmr_core::model::Kind;
use wmr_ui::theme::{Colors, Icon, bold, colors, icon};
use wmr_ui::widgets::{check, choice, segmented};

use crate::app::{App, Row, Sort, Stand, Tab};

/// What the list shows besides names, and what is chosen about it.
#[derive(Default)]
pub struct Lines {
    /// Whether sizes are shown: by the room there is, until someone says.
    pub size: Option<bool>,
    pub kind: bool,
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

pub fn spine(r: &Row) -> Color32 {
    color_of(title_of(r))
}

/// The color a title keeps in both layouts.
pub fn color_of(title: &str) -> Color32 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    title.hash(&mut h);
    egui::epaint::Hsva::new((h.finish() % 360) as f32 / 360.0, 0.62, 0.82, 1.0).into()
}

/// Where the number of an episode stands in a name: `S01E02`, `1x02`, or `- 012`.
pub fn number_in(s: &str) -> Option<Range<usize>> {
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
pub fn middle(s: &str, most: usize) -> String {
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
pub fn mark(r: &Row, k: &Colors) -> (Icon, Color32) {
    match r.stand() {
        Stand::Done if r.lacks.is_some() => (Icon::Warn, k.warn),
        Stand::Failed | Stand::Blocked => (Icon::Cross, k.bad),
        Stand::Doubt | Stand::Choose => (Icon::Need, k.warn),
        Stand::Looking => (Icon::Ring, k.accent),
        Stand::Read => (Icon::Guess, k.dim),
        Stand::Ready => (Icon::Matched, k.text),
        Stand::Left => (Icon::Dot, k.faint),
        Stand::Right => (Icon::Same, k.dim),
        Stand::Done => (Icon::Check, k.accent),
    }
}

pub fn text(ui: &Ui, s: &str, f: FontId, c: Color32, w: f32) -> Arc<egui::Galley> {
    let mut j = egui::text::LayoutJob::simple_singleline(s.to_owned(), f, c);
    j.wrap = egui::text::TextWrapping::truncate_at_width(w.max(0.0));
    ui.painter().layout_job(j)
}

impl App {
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

    pub fn listed(&self) -> Tab {
        if self.tab == Tab::Prefs { Tab::Rename } else { self.tab }
    }

    /// What each line shows, and the order of the lines.
    pub fn columns(&mut self, ui: &mut Ui) {
        ui.set_min_width(210.0);
        let head = |ui: &mut Ui, s: &str| drop(ui.label(egui::RichText::new(s).font(bold(13.0))));
        let page = self.listed();
        head(ui, "Show");
        let mut size = self.lines.size.unwrap_or(ui.ctx().content_rect().width() >= 1000.0);
        if check(ui, &mut size, "Size").changed() {
            self.lines.size = Some(size);
        }
        if page == Tab::Rename {
            check(ui, &mut self.lines.kind, "Type");
        }
        ui.add_space(6.0);
        head(ui, "Sort by");
        let second = match page {
            Tab::Subtitles => "Subtitles",
            Tab::Chapters => "Chapters",
            Tab::Convert => "Space saved",
            _ => "New name",
        };
        let mut all = vec![(Sort::Added, "Date added")];
        if page == Tab::Rename {
            all.extend([(Sort::Title, "Title"), (Sort::Year, "Year"), (Sort::Number, "Number"), (Sort::Episode, "Episode or track"), (Sort::Cut, "Cut from the old name"), (Sort::Name, "Current name")]);
        } else {
            all.push((Sort::Name, "Name"));
        }
        all.extend([(Sort::New, second), (Sort::Stand, "Issues"), (Sort::Kind, "Type"), (Sort::Size, "Size")]);
        for (by, name) in all {
            if choice(ui, self.sort.0 == by, name).clicked() {
                self.sort.0 = by;
                self.dirty = true;
            }
        }
        if check(ui, &mut self.sort.1, "Reverse the order").changed() {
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
                    let saves = |i: &usize| rows[*i].real.as_ref().or(rows[*i].est.as_ref().and_then(|e| e.as_ref().ok())).map_or(f64::MIN, |s| s.saves());
                    view.sort_by(|a, b| saves(b).total_cmp(&saves(a)));
                }
                _ => view.sort_by_cached_key(|i| (!crate::subs_page::is_video(&rows[*i]), self.tells(&rows[*i], &wmr_ui::theme::theme_colors(0, false), Color32::GRAY).0)),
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

    pub fn menu(&mut self, ui: &mut Ui, i: usize) {
        ui.set_min_width(180.0);
        let ids = self.sel.clone();
        let many = ids.len();
        let free = !self.held_up();
        if ui.add_enabled(free, egui::Button::new(if many > 1 { format!("Search online for {many} files") } else { "Search online".into() })).clicked() {
            self.look_up(false);
        }
        if ui.add_enabled(free, egui::Button::new("Extract tracks…")).clicked() {
            self.look_inside(false);
        }
        if self.rows.iter().any(|r| ids.contains(&r.id) && !r.doubts.is_empty() && !r.allowed) && ui.button("Use the odd data anyway").clicked() {
            self.rows.iter_mut().filter(|r| ids.contains(&r.id)).for_each(|r| r.allowed = true);
            self.plan();
        }
        if self.rows.iter().any(|r| ids.contains(&r.id) && r.why.is_some()) && ui.button("Use the guessed name").clicked() {
            self.rows.iter_mut().filter(|r| ids.contains(&r.id)).for_each(|r| (r.why, r.ok) = (None, true));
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
        if ui.button("Check").clicked() {
            self.tick_rows(&ids, true);
        }
        if ui.button("Uncheck").clicked() {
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
        if ui.add_enabled(free, egui::Button::new("Remove from the list")).on_hover_text("The file itself stays where it is").clicked() {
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
            (r.why, r.ok, r.leave) = (None, false, false);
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
