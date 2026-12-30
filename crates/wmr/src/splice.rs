//! A file's old name taken apart and joined to its new one.

use eframe::egui::{self, Color32, FontId, Rect, Sense, Stroke, Ui, epaint::CubicBezierShape, pos2, vec2};
use wmr_core::model::{Info};
use wmr_ui::theme::{Colors, Icon, bold, font, icon};
use wmr_ui::widgets::{Piece, pieces};

use crate::app::{App, Row, Stand};
use crate::table::{spine, text, title_of};

/// What the keyboard goes to once the fields are open.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Go {
    Number,
    Search,
}

#[derive(Default)]
pub struct Splice {
    pub go: Option<Go>,
}

/// It goes to a folder's name.
const DIR: usize = usize::MAX;

/// A piece of a name in its box.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub text: String,
    /// The box it became, or for a new one the box it came from.
    pub to: Option<usize>,
}

#[derive(Debug, Default)]
pub struct Join {
    pub old: Vec<Part>,
    pub new: Vec<Part>,
    /// What is thrown away, as it was written.
    pub cut: String,
}

type Span = (usize, usize);

fn words(s: &str) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    for (i, c) in s.char_indices() {
        if c.is_alphanumeric() || c == '\'' || c == '’' {
            match out.last_mut() {
                Some(w) if w.1 == i => w.1 += c.len_utf8(),
                _ => out.push((i, i + c.len_utf8())),
            }
        }
    }
    out
}

fn lower(s: &str) -> Vec<String> {
    words(s).iter().map(|w| s[w.0..w.1].to_lowercase()).collect()
}

/// The name, and its ending with the dot.
fn ending(s: &str) -> (&str, &str) {
    let at = s.rfind('.').filter(|i| *i > 0 && (2..=6).contains(&(s.len() - i)) && s[i + 1..].bytes().all(|b| b.is_ascii_alphanumeric()));
    s.split_at(at.unwrap_or(s.len()))
}

/// A word written like a number, `s01e03`, `1x03` or `012`, with nothing in it that the file isn't known by.
fn is_number(w: &str, i: &Info) -> bool {
    let written = w.bytes().any(|b| b.is_ascii_digit()) && w.to_lowercase().chars().all(|c| c.is_ascii_digit() || matches!(c, 's' | 'e' | 'x' | 'p'));
    let known = |n: u32| i.season == Some(n) || i.episodes.contains(&n) || i.absolute == Some(n) || i.track == Some(n);
    written && w.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty()).all(|n| n.parse().is_ok_and(known))
}

/// With the brackets around it.
fn wrapped(s: &str, (mut a, mut b): Span) -> Span {
    while let Some(c) = s[..a].chars().next_back().filter(|c| "([{¿¡".contains(*c)) {
        a -= c.len_utf8();
    }
    while let Some(c) = s[b..].chars().next().filter(|c| ")]}!?…！？".contains(*c)) {
        b += c.len_utf8();
    }
    (a, b)
}

/// Where each kept word of a name begins.
fn kept(list: &[(String, Piece)]) -> Vec<usize> {
    let (mut at, mut out) = (0, Vec::new());
    for (s, p) in list {
        if *p == Piece::Kept {
            out.extend(words(s).iter().map(|w| at + w.0));
        }
        at += s.len();
    }
    out
}

/// The new name's words by what they say: its title, year, number and so on. Also which of these is the number.
fn told(b: &str, wb: &[Span], info: &Info) -> (Vec<Span>, Option<usize>) {
    let year = info.year.map(|y| y.to_string()).unwrap_or_default();
    let mut fields: Vec<Vec<String>> = [&info.title, &info.episode_title, &info.artist, &info.album, &year].into_iter().map(|s| lower(s)).filter(|v| !v.is_empty()).collect();
    fields.sort_by_key(|v| std::cmp::Reverse(v.len()));
    let low: Vec<String> = wb.iter().map(|w| b[w.0..w.1].to_lowercase()).collect();
    let (mut out, mut number, mut rest, mut n) = (Vec::<Span>::new(), None, false, 0);
    while n < low.len() {
        let hit = fields.iter().position(|f| low[n..].starts_with(f));
        let long = match hit {
            Some(f) => fields.remove(f).len(),
            None if number.is_none() && is_number(&low[n], info) => {
                number = Some(out.len());
                1 + low[n + 1..].iter().take_while(|w| w.starts_with('e') && is_number(w, info)).count()
            }
            None => {
                if let Some(l) = out.last_mut().filter(|_| rest) {
                    l.1 += 1;
                    n += 1;
                    continue;
                }
                1
            }
        };
        rest = hit.is_none() && number != Some(out.len());
        out.push((n, n + long));
        n += long;
    }
    (out, number)
}

pub fn join(r: &Row) -> Join {
    let shown = r.shown.replace('\\', "/");
    let (dirs, file) = shown.rsplit_once('/').unwrap_or(("", &shown));
    let ((a, a_end), (b, b_end)) = (ending(&r.name), ending(file));
    let (wa, wb) = (words(a), words(b));
    let (boxes, number) = told(b, &wb, &r.item.info);
    // Kept words come in the same order in both.
    let (pa, pb) = pieces(a, b);
    let mut to: Vec<Option<usize>> = vec![None; wa.len()];
    for (x, y) in kept(&pa).into_iter().zip(kept(&pb)) {
        if let (Ok(x), Ok(y)) = (wa.binary_search_by_key(&x, |w| w.0), wb.binary_search_by_key(&y, |w| w.0)) {
            to[x] = boxes.iter().position(|b| b.1 > y);
        }
    }
    // The same number in another way of writing it.
    if number.is_some() && !to.contains(&number) {
        let from = (0..wa.len()).find(|n| to[*n].is_none() && is_number(&a[wa[*n].0..wa[*n].1], &r.item.read));
        for n in from.into_iter().flat_map(|f| f..wa.len()).take_while(|n| is_number(&a[wa[*n].0..wa[*n].1], &r.item.read)) {
            to[n] = number;
        }
    }
    let above = lower(dirs);
    for (w, t) in wa.iter().zip(&mut to).filter(|x| x.1.is_none()) {
        *t = above.contains(&a[w.0..w.1].to_lowercase()).then_some(DIR);
    }

    let mut runs: Vec<(Span, Option<usize>)> = Vec::new();
    for (w, t) in wa.iter().zip(&to) {
        match runs.last_mut() {
            // Words that go stand alone, unless they are written as one.
            Some(l) if l.1 == *t && (t.is_some() || &a[l.0.1..w.0] == "-") => l.0.1 = w.1,
            _ => runs.push((*w, *t)),
        }
    }
    let mut out = Join::default();
    let mut from = None;
    for (n, (s, t)) in runs.iter().enumerate() {
        let s = wrapped(a, *s);
        out.old.push(Part { text: a[s.0..s.1].to_owned(), to: *t });
        if t.is_none() {
            let first = *from.get_or_insert(s.0);
            if runs.get(n + 1).is_none_or(|x| x.1.is_some()) {
                out.cut += if out.cut.is_empty() { "" } else { " " };
                out.cut += &a[first..s.1];
                from = None;
            }
        }
    }
    for (n, x) in boxes.iter().enumerate() {
        let s = wrapped(b, (wb[x.0].0, wb[x.1 - 1].1));
        out.new.push(Part { text: b[s.0..s.1].to_owned(), to: out.old.iter().position(|o| o.to == Some(n)) });
    }
    let same = !b_end.is_empty() && a_end.eq_ignore_ascii_case(b_end);
    let (x, y) = (out.old.len(), out.new.len());
    if !a_end.is_empty() {
        out.old.push(Part { text: a_end.into(), to: same.then_some(y) });
    }
    if !b_end.is_empty() {
        out.new.push(Part { text: b_end.into(), to: same.then_some(x) });
    }
    out
}

/// Widths that fit together: the widest give way first.
fn fit(all: &mut [f32], room: f32) {
    let sum = |cap: f32| all.iter().map(|w| w.min(cap)).sum::<f32>();
    let (mut lo, mut hi) = (16.0, all.iter().copied().fold(16.0, f32::max));
    if sum(hi) <= room {
        return;
    }
    for _ in 0..20 {
        let mid = (lo + hi) / 2.0;
        if sum(mid) > room { hi = mid } else { lo = mid }
    }
    all.iter_mut().for_each(|w| *w = w.min(lo));
}

/// How high the new name's boxes are.
const TALL: f32 = 34.0;
const LOW: f32 = 24.0;

/// The pieces of a name side by side: the old one small, the new one large.
fn boxes(ui: &Ui, parts: &[Part], left: f32, y: f32, room: f32, old: bool, k: &Colors) -> Vec<Rect> {
    let p = ui.painter();
    let face = |size: f32| if old { FontId::monospace(size) } else { bold(size) };
    let natural = |size: f32, pad: f32| parts.iter().map(|x| p.layout_no_wrap(x.text.clone(), face(size), k.text).size().x + pad).collect::<Vec<_>>();
    let sizes: &[(f32, f32, f32)] = if old { &[(13.0, 16.0, 6.0), (12.0, 10.0, 4.0)] } else { &[(19.0, 22.0, 6.0), (16.0, 16.0, 5.0), (13.0, 12.0, 4.0)] };
    let (mut size, mut pad, mut gap) = sizes[0];
    let mut wide = Vec::new();
    for s in sizes {
        (size, pad, gap) = *s;
        wide = natural(size, pad);
        if wide.iter().sum::<f32>() + gap * (parts.len() as f32) <= room {
            break;
        }
    }
    fit(&mut wide, room - gap * parts.len() as f32);
    let mut x = left;
    parts.iter().zip(wide).map(|(part, w)| {
        let r = Rect::from_min_size(pos2(x, y), vec2(w, if old { LOW } else { TALL }));
        x += w + gap;
        let (fill, c) = match (part.to.is_some(), old) {
            (true, true) => (k.raised, k.dim),
            (false, true) => (Color32::TRANSPARENT, k.faint),
            (true, false) => (k.raised, k.text),
            (false, false) => (k.accent.gamma_multiply(if ui.visuals().dark_mode { 0.32 } else { 0.16 }), k.accent),
        };
        p.rect_filled(r, 5.0, fill);
        let g = text(ui, &part.text, face(size), c, w - pad + 1.0);
        let at = r.center() - g.size() / 2.0;
        let long = g.size().x;
        p.galley(at, g, c);
        if old && part.to.is_none() {
            p.hline(at.x..=at.x + long, r.center().y + 0.5, Stroke::new(1.0, c));
        }
        r
    }).collect()
}

impl App {
    /// Plays or pauses the chosen file, and opens the player for it where that isn't always in sight.
    pub fn play(&mut self) {
        self.play_in_list();
    }

    /// The poster, or a plain card in the title's own color.
    pub fn cover(&mut self, ui: &Ui, r: Rect, i: usize) {
        let row = &self.rows[i];
        let item = row.item.clone();
        let url = item.found.as_ref().map_or("", |f| if f.thumb.is_empty() { &f.poster } else { &f.thumb });
        if self.results.has(url) {
            return self.results.draw(ui, r, url);
        }
        let own = spine(row);
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        if r.width() < 40.0 {
            p.rect_filled(r, 2.0, own.lerp_to_gamma(Color32::BLACK, 0.25));
            return;
        }
        p.rect_filled(r, 5.0, own.lerp_to_gamma(Color32::BLACK, 0.5));
        p.circle_filled(r.right_bottom() - vec2(r.width() * 0.2, r.height() * 0.1), r.width() * 0.45, own.lerp_to_gamma(Color32::BLACK, 0.25));
        let mut j = egui::text::LayoutJob::simple(title_of(row).to_owned(), bold((r.width() / 7.0).clamp(11.0, 17.0)), Color32::WHITE, r.width() - 16.0);
        j.wrap.max_rows = 5;
        p.galley(r.min + vec2(9.0, 9.0), p.layout_job(j), Color32::WHITE);
    }

    /// The parts of the old name, and what became of each in the new one.
    pub fn names(&mut self, ui: &mut Ui, r: Rect, i: usize, k: &Colors) {
        let row = &self.rows[i];
        let stand = row.stand();
        let j = join(row);
        let shown = row.shown.replace('\\', "/");
        let dirs = shown.rsplit_once('/').map_or(String::new(), |x| x.0.replace('/', " / "));
        let p = ui.painter().clone();
        let deep = (r.height() - LOW - TALL - 34.0).clamp(20.0, 62.0);
        let (y0, y1) = (r.top() + 4.0, r.top() + 4.0 + LOW + deep);
        let old = boxes(ui, &j.old, r.left(), y0, r.width(), true, k);
        for b in old.iter().zip(&j.old).filter(|x| x.1.to.is_none()).map(|x| x.0) {
            icon(&p, Rect::from_center_size(pos2(b.center().x, b.bottom() + 6.0), vec2(10.0, 10.0)), Icon::Cross, k.faint);
        }
        let from = row.item.found.as_ref().map_or("added".to_owned(), |f| format!("added from {}", f.source.label()));
        let said;
        let mut room = r.width();
        if j.new.is_empty() {
            let (_, c) = crate::table::mark(row, k);
            said = row.says();
            let g = p.layout(said.clone(), bold(15.0), c, r.width());
            p.galley(pos2(r.left(), y1 + 4.0), g, c);
        } else {
            let new = boxes(ui, &j.new, r.left(), y1, r.width(), false, k);
            for (a, part) in old.iter().zip(&j.old) {
                if let Some(b) = part.to.and_then(|t| new.get(t)) {
                    let (a, b) = (a.center_bottom(), b.center_top());
                    let bend = vec2(0.0, deep * 0.55);
                    p.add(CubicBezierShape::from_points_stroke([a, a + bend, b - bend, b], false, Color32::TRANSPARENT, Stroke::new(1.5, k.edge)));
                }
            }
            // In the color of what it is about, beside it or below it.
            if j.new.iter().any(|x| x.to.is_none()) {
                let g = p.layout_no_wrap(from.clone(), font(13.0), k.accent);
                let end = new.last().map_or(r.left(), |b| b.right()) + 14.0;
                let at = if end + g.size().x <= r.right() { pos2(end, y1 + (TALL - g.size().y) / 2.0) } else { pos2(r.right() - g.size().x, y1 + TALL + 7.0) };
                room = if at.y > y1 + TALL { room - g.size().x - 12.0 } else { room };
                p.galley(at, g, k.accent);
            }
            let below = match stand {
                Stand::Right => "This name is right already".to_owned(),
                Stand::Choose | Stand::Doubt => "Not used until you decide".to_owned(),
                _ if dirs.is_empty() => String::new(),
                _ => format!("in the folder {dirs}"),
            };
            let c = if matches!(stand, Stand::Choose | Stand::Doubt) { k.warn } else { k.dim };
            p.galley(pos2(r.left(), y1 + TALL + 7.0), text(ui, &below, font(13.0), c, room), c);
            said = format!("New name: {shown}, {from}");
        }
        let resp = ui.interact(r, ui.scope_id().with("names"), Sense::hover());
        let whole = format!("Old name: {}\n{said}", row.name);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &whole));
        resp.on_hover_text(whole.as_str());
    }

}

#[cfg(test)]
mod tests {
    use wmr_core::job;
    use super::*;

    fn row(old: &str, new: &str, f: impl Fn(&mut Info)) -> Row {
        let mut item = job::Item::new(format!("/x/{old}").into(), None);
        f(&mut item.info);
        Row { name: old.into(), shown: new.into(), item: std::sync::Arc::new(item), ..Row::default() }
    }

    #[test]
    fn the_pieces_of_two_names_are_joined() {
        let r = row("saltmarsh.signal.1x03.720p.x264-GRP.mkv", "Saltmarsh Signal (2021)/Season 01/Saltmarsh Signal (2021) - S01E03 - The Drowned Bell.mkv", |i| {
            i.year = Some(2021);
            i.episode_title = "The Drowned Bell".into();
        });
        let j = join(&r);
        let of = |v: &[Part]| v.iter().map(|p| p.text.clone()).collect::<Vec<_>>();
        assert_eq!(of(&j.old), ["saltmarsh.signal", "1x03", "720p", "x264-GRP", ".mkv"]);
        assert_eq!(of(&j.new), ["Saltmarsh Signal", "(2021)", "S01E03", "The Drowned Bell", ".mkv"]);
        assert_eq!(j.old.iter().map(|p| p.to).collect::<Vec<_>>(), [Some(0), Some(2), None, None, Some(4)]);
        assert_eq!(j.new.iter().map(|p| p.to.is_some()).collect::<Vec<_>>(), [true, false, true, false, true]);
        assert_eq!(j.cut, "720p.x264-GRP");
        // What only moves to the folder isn't thrown away, and nothing at all is fine too.
        assert_eq!(join(&row("Lantern (1962).avi", "Lantern (1962)/Lantern.avi", |_| {})).cut, "");
        assert!(join(&row("[].mkv", "", |_| {})).new.is_empty());
    }
}
