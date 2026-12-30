//! What a search found: by the service it came from, each with a small poster. The chosen one is larger and says more,
//! and so does one that is pointed at. Pictures and facts come in the background, and only for what is in sight.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{self, Align, Align2, Color32, ColorImage, FontId, Layout, Rect, Role, RichText, Sense, Stroke, StrokeKind, TextureHandle, Ui, Vec2, pos2, vec2};
use wmr_core::lookup::{self, Found, Order, Source};
use wmr_core::settings::Settings;
use wmr_ui::theme::{bold, colors, font};
use wmr_ui::widgets::badge;

use crate::app::App;
use crate::work::Id;

/// Results of each service before "more" is asked for.
const FEW: usize = 3;
/// Pictures fetched at the same time.
const HANDS: usize = 4;
const MOST_KEPT: usize = 250;
const MOST_FACTS: usize = 2000;
const SMALL: Vec2 = vec2(26.0, 38.0);

enum Pic {
    Coming,
    Here(TextureHandle),
    /// The service has none, or it can't be shown.
    Gone,
}

enum Come {
    Pic(String, Result<ColorImage, String>),
    Facts(Key, Option<Box<Found>>),
}

type Key = (Source, String);

pub struct Results {
    pics: HashMap<String, Pic>,
    /// Drawn since the last turn: only these are fetched, so what was scrolled past isn't waited for.
    wanted: Vec<String>,
    going: usize,
    facts: HashMap<Key, Option<Box<Found>>>,
    asking: bool,
    /// Services whose results are all shown, by file.
    pub open: HashSet<(Id, Source)>,
    way: (Sender<Come>, Receiver<Come>),
}

impl Default for Results {
    fn default() -> Results {
        Results { pics: HashMap::new(), wanted: Vec::new(), going: 0, facts: HashMap::new(), asking: false, open: HashSet::new(), way: channel() }
    }
}

/// Large enough for the poster of the chosen one on a sharp screen.
fn shrink(data: &[u8]) -> Result<ColorImage, String> {
    let mut r = image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut most = image::Limits::default();
    (most.max_image_width, most.max_image_height, most.max_alloc) = (Some(8000), Some(8000), Some(256 << 20));
    r.limits(most);
    let i = r.decode().map_err(|e| e.to_string())?.thumbnail(200, 280).to_rgba8();
    Ok(ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()))
}

impl Results {
    /// Once a frame: takes in what came, and sends for what is in sight.
    pub fn turn(&mut self, ctx: &egui::Context) {
        // A few at a time, so that many small uploads don't make one long frame.
        for c in self.way.1.try_iter().take(6) {
            match c {
                Come::Pic(url, r) => {
                    self.going -= 1;
                    let p = r.map_or(Pic::Gone, |i| Pic::Here(ctx.load_texture("poster", i, egui::TextureOptions::LINEAR)));
                    self.pics.insert(url, p);
                }
                Come::Facts(k, f) => {
                    self.asking = false;
                    if self.facts.len() > MOST_FACTS {
                        self.facts.clear();
                    }
                    self.facts.insert(k, f);
                }
            }
            ctx.request_repaint();
        }
        let wanted = std::mem::take(&mut self.wanted);
        if self.pics.len() > MOST_KEPT {
            self.pics.retain(|u, p| matches!(p, Pic::Coming) || wanted.contains(u));
        }
        for url in wanted {
            if self.going >= HANDS {
                break;
            }
            if self.pics.contains_key(&url) {
                continue;
            }
            self.pics.insert(url.clone(), Pic::Coming);
            self.going += 1;
            let (tell, ctx) = (self.way.0.clone(), ctx.clone());
            std::thread::spawn(move || {
                let r = std::panic::catch_unwind(|| wmr_core::net::kept_picture(&url).and_then(|b| shrink(&b))).unwrap_or_else(|_| Err("It can't be opened".into()));
                let _ = tell.send(Come::Pic(url, r));
                ctx.request_repaint();
            });
        }
    }

    /// Whether there is a picture to leave room for: one that is there or may still come.
    pub fn has(&self, url: &str) -> bool {
        !url.is_empty() && !matches!(self.pics.get(url), Some(Pic::Gone))
    }

    pub fn draw(&mut self, ui: &Ui, r: Rect, url: &str) {
        self.wanted.push(url.to_owned());
        match self.pics.get(url) {
            Some(Pic::Here(t)) => {
                // Covers of music are square: the whole picture, never a cut or stretched one.
                let by = (r.width() / t.resolution_vec2().x).min(r.height() / t.resolution_vec2().y);
                egui::Image::new(t).corner_radius(2.0).paint_at(ui, Rect::from_center_size(r.center(), t.resolution_vec2() * by));
            }
            _ => drop(ui.painter().rect_filled(r, 2.0, colors(ui).raised)),
        }
    }

    /// Seasons and network, where the search didn't say. One question at a time: the services count them.
    fn more(&mut self, ctx: &egui::Context, st: &Settings, f: &Found) -> Option<&Found> {
        if !lookup::has_glance(f) {
            return None;
        }
        let key = (f.source, f.id.clone());
        if !self.facts.contains_key(&key) && !self.asking {
            self.asking = true;
            let (tell, ctx, st, f, key) = (self.way.0.clone(), ctx.clone(), st.clone(), f.clone(), key.clone());
            std::thread::spawn(move || {
                let r = std::panic::catch_unwind(|| lookup::glance(&st, &f)).ok().and_then(Result::ok);
                let _ = tell.send(Come::Facts(key, r.map(Box::new)));
                ctx.request_repaint();
            });
        }
        self.known(f)
    }

    /// The seasons as counted in the episodes that were fetched for a show: nothing has to be asked for that.
    fn count(&mut self, f: &Found, orders: &[Order]) {
        let key = (f.source, f.id.clone());
        let Some(aired) = orders.iter().find(|o| o.key == lookup::AIRED) else { return };
        if !lookup::has_glance(f) || self.facts.contains_key(&key) {
            return;
        }
        let real = || aired.eps.iter().filter(|e| e.season > 0 && e.season < u32::MAX);
        let seasons = real().map(|e| e.season).collect::<HashSet<_>>().len() as u32;
        if seasons > 0 {
            let d = Found { seasons: Some(seasons), episodes: Some(real().count() as u32), ..f.clone() };
            self.facts.insert(key, Some(Box::new(d)));
        }
    }

    fn known(&self, f: &Found) -> Option<&Found> {
        self.facts.get(&(f.source, f.id.clone()))?.as_deref()
    }

    #[cfg(all(test, debug_assertions))]
    pub fn at_rest(&self) -> bool {
        self.going == 0 && !self.asking && self.wanted.iter().all(|u| self.pics.contains_key(u))
    }

    #[cfg(all(test, debug_assertions))]
    pub fn known_of(&self, s: Source, id: &str) -> Option<&Found> {
        self.facts.get(&(s, id.to_owned()))?.as_deref()
    }

    #[cfg(all(test, debug_assertions))]
    pub fn counts(&self) -> (usize, usize) {
        let here = self.pics.values().filter(|p| matches!(p, Pic::Here(_))).count();
        (here, self.pics.len() - here)
    }
}

/// What there is to say, in the order in which it tells titles apart.
fn about(f: &Found) -> Vec<String> {
    let mut v: Vec<String> = f.year.map(|y| y.to_string()).into_iter().collect();
    v.extend([&f.network, &f.album].into_iter().filter(|s| !s.is_empty()).cloned());
    let s = |n: u32| if n == 1 { "" } else { "s" };
    v.extend(f.seasons.map(|n| format!("{n} season{}", s(n))));
    v.extend(f.episodes.map(|n| format!("{n} episode{}", s(n))));
    if !f.genres.is_empty() {
        v.push(f.genres.iter().take(2).cloned().collect::<Vec<_>>().join(", "));
    }
    v.extend(f.countries.first().cloned());
    v
}

fn name(f: &Found) -> String {
    if f.artist.is_empty() { f.title.clone() } else { format!("{} – {}", f.artist, f.title) }
}

/// The same for a screen reader.
fn said(f: &Found) -> String {
    let year = f.year.map(|y| format!(", {y}")).unwrap_or_default();
    let fit = if f.score > 0.0 { format!(", fits {}", fits(f)) } else { String::new() };
    format!("{}{year}, from {}{fit}", name(f), f.source.label())
}

fn fits(f: &Found) -> String {
    if f.score > 0.0 { format!("{:.0}%", f.score * 100.0) } else { String::new() }
}

/// Text that wraps, but takes no more than so many lines.
fn lines(ui: &mut Ui, s: &str, f: FontId, c: Color32, most: usize) {
    let mut j = egui::text::LayoutJob::simple(s.to_owned(), f, c, ui.available_width());
    j.wrap.max_rows = most;
    ui.add(egui::Label::new(j).selectable(false));
}

impl App {
    /// A poster, and beside it what tells this title from another.
    fn card(&mut self, ui: &mut Ui, f: &Found, tall: f32, text: usize) {
        let k = colors(ui);
        let ctx = ui.ctx().clone();
        let facts = self.results.more(&ctx, &self.st, f).unwrap_or(f).clone();
        let url = if f.thumb.is_empty() { &f.poster } else { &f.thumb };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if self.results.has(url) {
                let (r, resp) = ui.allocate_exact_size(vec2(tall / 1.5, tall), Sense::hover());
                resp.widget_info(|| egui::WidgetInfo::labeled(Role::Image, true, format!("Picture of {}", f.title)));
                self.results.draw(ui, r, url);
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                lines(ui, &name(f), bold(13.5), k.text, 2);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    badge(ui, f.source.label(), k.info);
                    if f.score > 0.0 {
                        ui.label(RichText::new(format!("fits {}", fits(f))).size(12.0).color(k.dim));
                    }
                });
                let say = about(&facts).join(" · ");
                if !say.is_empty() {
                    lines(ui, &say, font(12.0), k.text, 2);
                }
                if !f.overview.is_empty() {
                    lines(ui, &f.overview, font(12.0), k.dim, text);
                }
            });
        });
    }

    /// What a title is about, where its cover stands beside it already.
    pub fn story(&mut self, ui: &mut Ui, f: &Found) {
        self.count(f);
        let k = colors(ui);
        let ctx = ui.ctx().clone();
        // The year stands in the heading.
        let say = about(&Found { year: None, ..self.results.more(&ctx, &self.st, f).unwrap_or(f).clone() }).join(" · ");
        lines(ui, &format!("{say}{}found on {}", if say.is_empty() { "" } else { " · " }, f.source.label()), font(13.0), k.dim, 1);
        if !f.overview.is_empty() {
            ui.scope(|ui| {
                ui.set_max_width(680.0);
                lines(ui, &f.overview, font(14.0), k.text, 3);
            }).response.on_hover_text(f.overview.chars().take(900).collect::<String>());
        }
    }

    /// One of the answers to "which one is it": its cover, its name and what tells it from the others.
    pub fn candidate(&mut self, ui: &mut Ui, b: Rect, of: &str, f: &Found, free: bool, ground: Color32) -> bool {
        let k = colors(ui);
        let ctx = ui.ctx().clone();
        let resp = ui.interact(b, ui.scope_id().with(("candidate", of, f.source, &f.id)), if free { Sense::click() } else { Sense::hover() });
        let said = said(f);
        resp.widget_info(|| egui::WidgetInfo::labeled(Role::Button, free, &said));
        ui.painter().rect_filled(b, 8.0, if free && (resp.hovered() || resp.has_focus()) { k.line } else { ground });
        let pic = Rect::from_min_size(b.min + vec2(8.0, 8.0), vec2((b.height() - 16.0) / 1.5, b.height() - 16.0));
        crate::covers::cover(self, ui, pic, &f.title, if f.thumb.is_empty() { &f.poster } else { &f.thumb });
        let facts = self.results.more(&ctx, &self.st, f).unwrap_or(f);
        let say = about(facts);
        let (year, rest) = say.split_first().filter(|_| facts.year.is_some()).map_or((String::new(), &say[..]), |(y, r)| (y.clone(), r));
        let x = pic.right() + 10.0;
        let room = b.right() - x - 8.0;
        let p = ui.painter();
        let mut y = b.top() + 10.0;
        for (s, f, c, most) in [(name(f), bold(15.0), if free { k.text } else { k.faint }, 2), (year, font(14.0), k.text, 1), (rest.join(" · "), font(12.0), k.dim, 1)] {
            if s.is_empty() {
                continue;
            }
            let mut j = egui::text::LayoutJob::simple(s, f, c, room);
            j.wrap.max_rows = most;
            let g = p.layout_job(j);
            let h = g.size().y;
            p.galley(pos2(x, y), g, c);
            y += h + 2.0;
        }
        resp.on_hover_ui(|ui| self.glimpse(ui, f)).clicked()
    }

    /// The same for one that is pointed at.
    pub fn glimpse(&mut self, ui: &mut Ui, f: &Found) {
        ui.set_width(340.0);
        self.card(ui, f, 132.0, 6);
    }

    /// The seasons of a file's own title, from its episodes where they are here.
    fn count(&mut self, f: &Found) {
        if let Some(o) = self.orders.get(&wmr_core::job::show_key(f)) {
            self.results.count(f, o);
        }
    }

    /// Whether the title a file has is among its results, which show it large.
    pub fn is_listed(&self, i: usize) -> bool {
        let r = &self.rows[i];
        r.item.found.as_ref().is_some_and(|x| r.cands.iter().any(|f| f.id == x.id && f.source == x.source))
    }

    /// The title a file has. False when it has none from a service, so that something else can stand there.
    pub fn chosen_card(&mut self, ui: &mut Ui, i: usize) -> bool {
        let item = self.rows[i].item.clone();
        let Some(f) = item.found.as_ref() else { return false };
        self.count(f);
        let low = ui.clip_rect().height() < 260.0;
        ui.add_space(4.0);
        let r = ui.scope(|ui| if low { self.card(ui, f, 72.0, 2) } else { self.card(ui, f, 108.0, 3) }).response;
        if !f.overview.is_empty() {
            r.on_hover_text(f.overview.chars().take(900).collect::<String>());
        }
        true
    }

    /// The results, service by service: the one with the best result first. Gives the one that was pressed.
    pub fn show_results(&mut self, ui: &mut Ui, i: usize, free: bool) -> Option<Found> {
        let (id, cands, item) = (self.rows[i].id, self.rows[i].cands.clone(), self.rows[i].item.clone());
        let mut groups: Vec<(Source, Vec<&Found>)> = Vec::new();
        for f in cands.iter() {
            match groups.iter_mut().find(|g| g.0 == f.source) {
                Some(g) if g.1.iter().any(|x| x.id == f.id) => {}
                Some(g) => g.1.push(f),
                None => groups.push((f.source, vec![f])),
            }
        }
        // Side by side where there is room, so that two services can be compared.
        let cols = groups.len().min((ui.available_width() / 290.0) as usize).max(1);
        if cols == 1 {
            return groups.into_iter().fold(None, |p, (s, all)| self.service(ui, id, s, &all, item.found.as_ref(), free).or(p));
        }
        let mut pick = None;
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.columns(cols, |uis| {
            for (n, (s, all)) in groups.into_iter().enumerate() {
                if let Some(f) = self.service(&mut uis[n % cols], id, s, &all, item.found.as_ref(), free) {
                    pick = Some(f);
                }
            }
        });
        pick
    }

    fn service(&mut self, ui: &mut Ui, id: Id, source: Source, all: &[&Found], found: Option<&Found>, free: bool) -> Option<Found> {
        let k = colors(ui);
        let is_on = |f: &Found| found.is_some_and(|x| x.id == f.id && x.source == f.source);
        let mut pick = None;
        ui.spacing_mut().item_spacing.y = 1.0;
        let open = self.results.open.contains(&(id, source));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            badge(ui, source.label(), k.info);
            let n = all.len();
            ui.label(RichText::new(format!("{n} result{}", if n == 1 { "" } else { "s" })).size(12.0).color(k.dim));
        });
        // The chosen one is always in sight.
        let shown: Vec<&Found> = all.iter().enumerate().filter(|(n, f)| open || *n < FEW || is_on(f)).map(|x| *x.1).collect();
        let left = all.len() - shown.len();
        for f in shown {
            // What came with choosing it says more than the result did.
            let on = is_on(f);
            let f = found.filter(|x| on && !x.overview.is_empty()).unwrap_or(f);
            if self.result(ui, f, on, free) {
                pick = Some(f.clone());
            }
        }
        if left > 0 || (open && all.len() > FEW) {
            let t = if open { "Show fewer".to_owned() } else { format!("{left} more from {}", source.label()) };
            if ui.add(egui::Button::new(RichText::new(t).size(12.0).color(k.accent_text)).frame(false)).clicked() && !self.results.open.remove(&(id, source)) {
                self.results.open.insert((id, source));
            }
        }
        pick
    }

    fn result(&mut self, ui: &mut Ui, f: &Found, on: bool, free: bool) -> bool {
        if on {
            return self.result_large(ui, f, free);
        }
        let k = colors(ui);
        let url = if f.thumb.is_empty() { &f.poster } else { &f.thumb };
        let facts = self.results.known(f).unwrap_or(f);
        let mut say = about(facts);
        // Without any, the beginning of the description tells most.
        if say.len() < 4 && !f.overview.is_empty() {
            say.push(f.overview.chars().take(120).collect::<String>().replace('\n', " "));
        }
        let say = say.join(" · ");
        let pic = self.results.has(url);
        let high = if pic { SMALL.y + 4.0 } else if say.is_empty() { 22.0 } else { 36.0 };
        let live = free || on;
        let (b, resp) = ui.push_id(("found", f.source, &f.id), |ui| ui.allocate_exact_size(vec2(ui.available_width(), high), if live { Sense::click() } else { Sense::hover() })).inner;
        let said = said(f);
        resp.widget_info(|| egui::WidgetInfo::selected(Role::RadioButton, live, on, &said));
        if ui.is_rect_visible(b) {
            let p = ui.painter();
            if on || resp.hovered() || resp.has_focus() {
                p.rect_filled(b, 3.0, if on { k.accent.gamma_multiply(0.20) } else { k.hover });
            }
            if resp.has_focus() {
                p.rect_stroke(b, 3.0, Stroke::new(1.0, k.accent_text), StrokeKind::Inside);
            }
            let at = b.left_center() + vec2(9.0, 0.0);
            p.circle_stroke(at, 5.5, Stroke::new(1.2, if on { k.accent_text } else { k.faint }));
            if on {
                p.circle_filled(at, 3.0, k.accent_text);
            }
            let mut x = b.left() + 20.0;
            if pic {
                self.results.draw(ui, Rect::from_center_size(pos2(x + SMALL.x / 2.0, b.center().y), SMALL), url);
                x += SMALL.x + 6.0;
            }
            let fit = fits(f);
            p.text(pos2(b.right() - 4.0, if say.is_empty() { b.center().y } else { b.center().y - 8.0 }), Align2::RIGHT_CENTER, &fit, font(12.0), k.dim);
            let room = b.right() - x - 4.0;
            let put = |y: f32, room: f32, s: &str, size: f32, c: Color32| {
                let g = crate::table::text(ui, s, font(size), c, room);
                ui.painter().galley(pos2(x, y - g.size().y / 2.0), g, c);
            };
            let title = if live { k.text } else { k.faint };
            let first = if fit.is_empty() { room } else { room - 36.0 };
            if say.is_empty() {
                put(b.center().y, first, &name(f), 12.5, title);
            } else {
                put(b.center().y - 8.0, first, &name(f), 12.5, title);
                put(b.center().y + 8.0, room, &say, 11.0, k.dim);
            }
        }
        if resp.has_focus() && !resp.hovered() {
            resp.show_tooltip_ui(|ui| self.glimpse(ui, f));
        }
        resp.on_hover_ui(|ui| self.glimpse(ui, f)).clicked() && !on
    }

    /// The chosen one. Never gives true: pressing it again changes nothing.
    fn result_large(&mut self, ui: &mut Ui, f: &Found, free: bool) -> bool {
        const PIC: Vec2 = vec2(60.0, 90.0);
        let k = colors(ui);
        self.count(f);
        let ctx = ui.ctx().clone();
        let say = about(self.results.more(&ctx, &self.st, f).unwrap_or(f)).join(" · ");
        let url = if f.thumb.is_empty() { &f.poster } else { &f.thumb };
        let pic = self.results.has(url);
        let wide = ui.available_width();
        let x = 20.0 + if pic { PIC.x + 8.0 } else { 0.0 };
        let fit = ui.painter().layout_no_wrap(fits(f), font(12.0), k.dim);
        let text = |ui: &Ui, s: &str, f: FontId, c: Color32, room: f32, most: usize| {
            let mut j = egui::text::LayoutJob::simple(s.to_owned(), f, c, room.max(40.0));
            j.wrap.max_rows = most;
            ui.painter().layout_job(j)
        };
        let room = wide - x - 4.0;
        let mut parts = vec![text(ui, &name(f), bold(13.0), k.text, room - fit.size().x - 6.0, 2)];
        if !say.is_empty() {
            parts.push(text(ui, &say, font(12.0), k.text, room, 2));
        }
        if !f.overview.is_empty() {
            // As many lines as stand beside the picture, and two at least.
            let used: f32 = parts.iter().map(|g| g.size().y + 2.0).sum();
            let most = ((PIC.y - used) / 14.0).floor().clamp(2.0, 4.0) as usize;
            parts.push(text(ui, &f.overview, font(12.0), k.dim, room, most));
        }
        let tall = parts.iter().map(|g| g.size().y + 2.0).sum::<f32>() - 2.0;
        let high = if pic { tall.max(PIC.y) } else { tall } + 8.0;
        let (b, resp) = ui.push_id(("found", f.source, &f.id), |ui| ui.allocate_exact_size(vec2(wide, high), Sense::click())).inner;
        let said = said(f);
        resp.widget_info(|| egui::WidgetInfo::selected(Role::RadioButton, true, true, &said));
        if ui.is_rect_visible(b) {
            let p = ui.painter();
            p.rect_filled(b, 3.0, k.accent.gamma_multiply(if free { 0.20 } else { 0.12 }));
            if resp.has_focus() {
                p.rect_stroke(b, 3.0, Stroke::new(1.0, k.accent_text), StrokeKind::Inside);
            }
            let at = pos2(b.left() + 9.0, b.top() + 12.0);
            p.circle_stroke(at, 5.5, Stroke::new(1.2, k.accent_text));
            p.circle_filled(at, 3.0, k.accent_text);
            p.galley(pos2(b.right() - 4.0 - fit.size().x, b.top() + 5.0), fit, k.dim);
            let mut y = b.top() + 4.0;
            for g in parts {
                let h = g.size().y + 2.0;
                p.galley(pos2(b.left() + x, y), g, k.text);
                y += h;
            }
            if pic {
                self.results.draw(ui, Rect::from_min_size(b.min + vec2(20.0, 4.0), PIC), url);
            }
        }
        if !f.overview.is_empty() {
            resp.on_hover_text(f.overview.chars().take(900).collect::<String>());
        }
        false
    }
}
