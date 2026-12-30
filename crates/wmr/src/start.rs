//! The page before there are files: what this does, shown on three, and the way in.

use eframe::egui::{self, Align, Color32, CornerRadius, CursorIcon, FontId, Layout, Margin, Painter, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use wmr_ui::theme::{bold, colors};

use crate::app::{App, Tab};

/// One example: its picture, the old name, the new one, the files saved with it, and what they are.
type Shown = (fn(&Painter, Rect), &'static str, &'static str, &'static [&'static str], &'static str);

const NAMES: [Shown; 4] = [
    (harbour, "harbour.lights.s01e02.1080p.web.x264.mkv", "Harbour Lights (2019) - S01E02 - Low Water.mkv", &["Harbour Lights (2019) - S01E02 - Low Water.wittyinfo"], "Poster, story, subtitles and chapters in one file"),
    (ferry, "NightFerry_1987_REMASTERED[DVDRip].avi", "Night Ferry (1987).avi", &["Night Ferry (1987).nfo", "Night Ferry (1987)-poster.jpg", "Night Ferry (1987).en.srt"], "Separate files"),
    (record, "07-paper_boats-master-final.flac", "07 - Paper Boats.flac", &["07 - Paper Boats.wittyaudio", "cover.jpg", "album.nfo"], "One file and separate files, together"),
    (star, "STARCOURIER_(U)_[!].sfc", "Star Courier (USA).sfc", &["Star Courier (USA).wittyplay"], "Everything about the game in one file"),
];
const SUBS: [Shown; 2] = [
    (harbour, "", "Harbour Lights (2019) - S01E02 - Low Water.mkv", &["Harbour Lights (2019) - S01E02 - Low Water.wittyinfo"], "English and Japanese inside"),
    (ferry, "", "Night Ferry (1987).avi", &["Night Ferry (1987).en.srt", "Night Ferry (1987).ja.srt"], "Beside the video"),
];
const MARKS: [Shown; 2] = [
    (harbour, "", "Harbour Lights (2019) - S01E02 - Low Water.mkv", &["Skip intro 0:42", "Skip credits 41:10"], ""),
    (ferry, "", "Night Ferry (1987).avi", &["1 The Quay", "2 Fog", "3 Lights Out", "4 Landfall"], "Chapters with names"),
];
const SMALLER: [Shown; 2] = [
    (ferry, "", "Night Ferry (1987).avi, 4.7 GB", &["Night Ferry (1987).mkv, 1.9 GB"], "Your original stays"),
    (harbour, "", "Harbour Lights (2019) - S01E02 - Low Water.mkv", &["Harbour Lights (2019) - S01E02 - Low Water.mp4"], "Plays on more devices"),
];

fn part(r: Rect, x: f32, y: f32) -> Pos2 {
    pos2(r.left() + r.width() * x, r.top() + r.height() * y)
}

pub fn harbour(p: &Painter, r: Rect) {
    let c = Color32::from_rgb;
    p.rect_filled(r, 4.0, c(0x1c, 0x3a, 0x5e));
    p.circle_filled(part(r, 0.66, 0.3), r.width() * 0.17, c(0xff, 0xd0, 0x7a));
    let low = Rect::from_min_max(part(r, 0.0, 0.62), r.max);
    p.rect_filled(low, CornerRadius { nw: 0, ne: 0, sw: 4, se: 4 }, c(0x0f, 0x22, 0x3b));
    for (y, a, b) in [(0.7, 0.42, 0.9), (0.78, 0.52, 0.82), (0.86, 0.58, 0.76)] {
        p.line_segment([part(r, a, y), part(r, b, y)], Stroke::new(1.5, c(0xff, 0xd0, 0x7a)));
    }
    p.add(Shape::convex_polygon(vec![part(r, 0.16, 0.62), part(r, 0.21, 0.24), part(r, 0.31, 0.24), part(r, 0.36, 0.62)], c(0xe9, 0xee, 0xf5), Stroke::NONE));
}

pub fn ferry(p: &Painter, r: Rect) {
    let c = Color32::from_rgb;
    p.rect_filled(r, 4.0, c(0xc2, 0x4d, 0x3f));
    let hull = vec![part(r, 0.12, 0.6), part(r, 0.88, 0.6), part(r, 0.76, 0.76), part(r, 0.24, 0.76)];
    p.add(Shape::convex_polygon(hull, c(0x2a, 0x12, 0x1c), Stroke::NONE));
    p.rect_filled(Rect::from_min_max(part(r, 0.28, 0.46), part(r, 0.72, 0.6)), 0.0, c(0xf7, 0xe3, 0xc8));
    p.rect_filled(Rect::from_min_max(part(r, 0.44, 0.28), part(r, 0.55, 0.46)), 0.0, c(0x2a, 0x12, 0x1c));
}

fn record(p: &Painter, r: Rect) {
    let c = Color32::from_rgb;
    let r = Rect::from_center_size(r.center(), vec2(r.width(), r.width()));
    p.rect_filled(r, 4.0, c(0x2f, 0x7d, 0x6b));
    p.circle_filled(r.center(), r.width() * 0.36, c(0x10, 0x1e, 0x1b));
    p.circle_stroke(r.center(), r.width() * 0.25, Stroke::new(1.0, c(0x3c, 0x55, 0x4e)));
    p.circle_filled(r.center(), r.width() * 0.12, c(0xf3, 0xc7, 0x5b));
}

fn star(p: &Painter, r: Rect) {
    let c = Color32::from_rgb;
    p.rect_filled(r, 4.0, c(0x4a, 0x2f, 0x8f));
    for (x, y, s) in [(0.2, 0.16, 1.2), (0.78, 0.26, 1.6), (0.3, 0.8, 1.6), (0.7, 0.86, 1.2), (0.12, 0.5, 1.2)] {
        p.circle_filled(part(r, x, y), s, Color32::WHITE);
    }
    p.add(Shape::convex_polygon(vec![part(r, 0.5, 0.24), part(r, 0.66, 0.62), part(r, 0.34, 0.62)], c(0xf4, 0xf0, 0xff), Stroke::NONE));
    p.add(Shape::convex_polygon(vec![part(r, 0.42, 0.62), part(r, 0.58, 0.62), part(r, 0.5, 0.76)], c(0xff, 0x9d, 0x4d), Stroke::NONE));
}

impl App {
    pub fn starts(&self) -> bool {
        self.rows.is_empty() && matches!(self.tab, Tab::Rename | Tab::Subtitles | Tab::Chapters | Tab::Convert)
    }

    pub fn start_page(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let all = ui.max_rect();
        ui.painter().rect_filled(all, 0.0, k.bg);
        let (head, about, rows): (_, _, &[Shown]) = match self.tab {
            Tab::Subtitles => ("Subtitles that fit", "Found in your languages, checked against each video, and saved with it.", &SUBS),
            Tab::Chapters => ("Skip straight to the scene", "Finds chapters, intros and credits for your videos.", &MARKS),
            Tab::Convert => ("Smaller files, same films", "Makes new copies that take less room or play everywhere.", &SMALLER),
            _ => ("Messy names in, proper names out", "Films, shows, music, games and more. You see every new name before anything changes.", &NAMES),
        };
        let short = all.height() < 620.0;
        let (row, gap) = if short { (78.0, 12.0) } else { (92.0, 22.0) };
        let w = (all.width() - 64.0).min(860.0);
        // As many as there is room for.
        let room = ((all.height() - 44.0 - 24.0 - 3.0 * gap - 12.0 - 76.0 - 24.0) / row).max(1.0) as usize;
        let rows = &rows[..rows.len().min(room)];
        let tall = 44.0 + 24.0 + gap + row * rows.len() as f32 + 12.0 + gap + 52.0 + gap + 24.0;
        let at = pos2(all.center().x - w / 2.0, all.top() + ((all.height() - tall) * 0.42).max(12.0));
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(at, vec2(w, all.bottom() - at.y))));
        let ui = &mut inner;
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.label(RichText::new(head).font(bold(if short { 28.0 } else { 34.0 })).color(k.text));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(about).size(15.0).color(k.dim));
            if ui.link(RichText::new("Tell me more").font(bold(15.0))).clicked() {
                self.learn = true;
            }
        });
        ui.add_space(gap);
        egui::Frame::new().fill(k.raised).corner_radius(10).inner_margin(Margin::symmetric(18, 6)).show(ui, |ui| {
            ui.set_width(w - 36.0);
            for (n, (draw, was, now, made, more)) in rows.iter().enumerate() {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::hover());
                let p = ui.painter().with_clip_rect(r);
                if n > 0 {
                    p.hline(r.x_range(), r.top(), Stroke::new(1.0, k.line));
                }
                let high = row - 20.0;
                let pic = Rect::from_min_size(pos2(r.left(), r.top() + 10.0), vec2(high * 0.7, high));
                draw(&p, pic);
                let x = pic.right() + 18.0;
                let c = r.center().y;
                let mut y = if was.is_empty() { c - 23.0 } else { c - 33.0 };
                if !was.is_empty() {
                    let f = egui::text::TextFormat { font_id: FontId::monospace(12.5), color: k.faint, strikethrough: Stroke::new(1.0, k.faint), ..Default::default() };
                    p.galley(pos2(x, y), p.layout_job(egui::text::LayoutJob::single_section((*was).to_owned(), f)), k.faint);
                    y += 18.0;
                }
                p.text(pos2(x, y), egui::Align2::LEFT_TOP, now, bold(if short { 15.0 } else { 17.0 }), k.text);
                y += if short { 23.0 } else { 26.0 };
                let mut at = x;
                for f in *made {
                    let g = p.layout_no_wrap((*f).to_owned(), FontId::monospace(11.5), k.accent_text);
                    let b = Rect::from_min_size(pos2(at, y), g.size() + vec2(14.0, 6.0));
                    p.rect_filled(b, 4.0, k.accent.gamma_multiply(0.16));
                    p.galley(b.min + vec2(7.0, 3.0), g, k.accent_text);
                    at = b.right() + 6.0;
                }
                let g = p.layout_no_wrap((*more).to_owned(), FontId::proportional(12.5), k.dim);
                // Only where it fits whole.
                if at + 6.0 + g.size().x <= r.right() {
                    p.galley(pos2(at + 6.0, y + 3.0), g, k.dim);
                }
            }
        });
        ui.add_space(gap);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let high = 48.0;
            let b = egui::Button::new(RichText::new("Choose a folder").font(bold(16.0)).color(Color32::WHITE)).fill(k.accent).stroke(Stroke::NONE).corner_radius(8).min_size(vec2(196.0, high));
            if ui.add(b).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.ask_folder();
            }
            let quiet = |t: &str| egui::Button::new(RichText::new(t.to_owned()).size(15.0).color(k.text)).fill(k.raised).stroke(Stroke::NONE).corner_radius(8).min_size(vec2(0.0, high));
            ui.spacing_mut().button_padding.x = 16.0;
            if ui.add(quiet("Choose files")).clicked() {
                self.ask_files();
            }
            if ui.add(quiet("From a server or NAS")).clicked() {
                self.network.open = true;
            }
            ui.label(RichText::new("or drop them here").size(15.0).color(k.dim));
        });
        ui.add_space(gap);
        // What is set already, so that it is no surprise later.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(RichText::new(self.set_words()).size(13.0).color(k.dim));
            if ui.link(RichText::new("Change").size(13.0)).clicked() {
                self.page = wmr_pages::Page::General;
                self.go_to(Tab::Prefs);
                self.check_tools();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = self.hint.map_or("Detect it for me", wmr_core::model::Kind::label);
                self.hint_box(ui, label);
                ui.label(RichText::new("What are you adding?").size(13.0).color(k.dim));
            });
        });
        if ui.ctx().input(|i| !i.raw.hovered_files.is_empty()) {
            ui.painter().rect_stroke(all.shrink(8.0), 10.0, Stroke::new(2.0, k.accent), StrokeKind::Inside);
        }
    }

    /// "Named for Plex, with info, pictures and English subtitles."
    fn set_words(&self) -> String {
        let mut v: Vec<String> = Vec::new();
        if self.st.metadata != wmr_core::metadata::Mode::None {
            v.extend(self.st.story.then(|| "info".to_owned()));
            v.extend(self.st.artwork.then(|| "pictures".to_owned()));
        }
        let more = self.extras_said();
        if !more.is_empty() {
            v.push(more);
        }
        let with = match &v[..] {
            [] => "only the names change".to_owned(),
            [a] => format!("with {a}"),
            [a @ .., b] => format!("with {} and {b}", a.join(", ")),
        };
        format!("Named for {}, {with}.", self.st.naming())
    }
}
