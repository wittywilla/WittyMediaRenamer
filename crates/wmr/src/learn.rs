//! "Tell me more": what the app does, for someone who has never done this, each thing with a drawing.

use eframe::egui::{self, Align2, Color32, FontId, Key, Margin, Modifiers, Painter, Rect, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use wmr_ui::theme::{Colors, Icon, bold, colors, icon};

use crate::app::App;
use crate::start::{ferry, harbour};

struct Part {
    head: &'static str,
    text: &'static [&'static str],
    high: f32,
    draw: fn(&Painter, Rect, &Colors),
}

const PARTS: [Part; 9] = [
    Part {
        head: "Three steps, that's all",
        text: &["Choose a folder with your files. The app reads each name and looks up what it is.", "Look over the new names. Then press the button.", "If you don't like the result, press Undo."],
        high: 150.0,
        draw: steps,
    },
    Part {
        head: "How it reads a name",
        text: &["Downloaded files often have names full of technical words. The app picks out the parts that matter: the title, the season and the episode.", "Then it asks free online lists for the rest, such as the year and the episode's own title."],
        high: 150.0,
        draw: reading,
    },
    Part {
        head: "What the marks mean",
        text: &["Files marked Matched are ready. A guess comes only from the old name, so it isn't renamed until you say so.", "When a file needs you, select it and pick the right title from the list."],
        high: 170.0,
        draw: marks,
    },
    Part {
        head: "What is saved with your videos",
        text: &["Your media server shows posters, stories and cast. Those have to be kept somewhere, and you choose how:", "One .wittyinfo file for each video: an archive of all of it, with room for more, such as extras. WittyMediaServer reads it, and your folders stay tidy.", "Or the same things as separate files, which Plex, Jellyfin, Emby and Kodi all read. You can also have both, or leave out any part."],
        high: 232.0,
        draw: saved,
    },
    Part {
        head: "Subtitles",
        text: &["Pick your languages once. The app looks for subtitles that fit your copy of the video.", "You can read them, watch them over the picture, and move them if they come too early or too late."],
        high: 176.0,
        draw: subtitles,
    },
    Part {
        head: "Chapters, and skipping the intro",
        text: &["Chapters let you jump to a scene. The app can also find where the intro and the credits are, so that your player can skip them."],
        high: 120.0,
        draw: chapters,
    },
    Part {
        head: "Smaller files",
        text: &["Convert makes a new copy that takes less room, or that plays on more devices.", "Your original stays. If the new file looks damaged, you are asked first."],
        high: 130.0,
        draw: smaller,
    },
    Part {
        head: "Nothing is lost",
        text: &["Undo gives files their old names back, also days later: open the Undo page and choose what to undo.", "One exception: putting chapters inside a video replaces that video. The app says so before it does it."],
        high: 130.0,
        draw: undone,
    },
    Part {
        head: "What goes online",
        text: &["To find titles, the app sends what the name says: the title and the year, for music also the artist and album, and for a YouTube video its id. To find subtitles, it may also send a short code worked out from the video. Your videos never leave your computer.", "You don't need an account. Some services offer more if you make one."],
        high: 150.0,
        draw: online,
    },
];

const WORDS: [(&str, &str); 7] = [
    ("Media server", "A program that shows your films and shows on your TV, phone or computer, such as WittyMediaServer, Plex or Jellyfin."),
    ("Metadata, or info", "Everything about a film that isn't the film: its story, year, cast and pictures."),
    (".wittyinfo", "One small file with all of that inside, and subtitles and chapters too."),
    (".nfo", "A text file with a film's info. Many media servers read it."),
    (".srt", "A text file with subtitles."),
    ("NAS", "A box with hard disks in your home network. The app can work on it directly."),
    ("Preset", "Ready-made settings, so that you don't have to choose each one."),
];

fn label(p: &Painter, x: f32, y: f32, t: &str, size: f32, c: Color32) -> Rect {
    p.text(pos2(x, y), Align2::LEFT_CENTER, t, FontId::proportional(size), c)
}

fn centered(p: &Painter, x: f32, y: f32, t: &str, c: Color32) {
    p.text(pos2(x, y), Align2::CENTER_CENTER, t, FontId::proportional(12.5), c);
}

/// A file as a sheet with its name beside it.
fn sheet(p: &Painter, x: f32, y: f32, name: &str, c: Color32, k: &Colors) {
    p.rect_filled(Rect::from_center_size(pos2(x + 6.0, y), vec2(12.0, 15.0)), 2.0, c);
    p.text(pos2(x + 20.0, y), Align2::LEFT_CENTER, name, FontId::monospace(11.5), k.text);
}

fn arrow(p: &Painter, x: f32, y: f32, c: Color32) {
    let s = Stroke::new(2.0, c);
    p.line_segment([pos2(x - 9.0, y), pos2(x + 9.0, y)], s);
    p.line_segment([pos2(x + 3.0, y - 6.0), pos2(x + 9.0, y)], s);
    p.line_segment([pos2(x + 3.0, y + 6.0), pos2(x + 9.0, y)], s);
}

fn steps(p: &Painter, r: Rect, k: &Colors) {
    let w = r.width() / 3.0;
    let y = r.center().y - 12.0;
    for (n, t) in ["Choose", "Check", "Press"].iter().enumerate() {
        let x = r.left() + w * (n as f32 + 0.5);
        match n {
            0 => {
                p.rect_filled(Rect::from_min_size(pos2(x - 32.0, y - 26.0), vec2(28.0, 12.0)), 3.0, k.accent);
                p.rect_filled(Rect::from_min_size(pos2(x - 32.0, y - 19.0), vec2(64.0, 45.0)), 5.0, k.accent);
            }
            1 => {
                for i in 0..3 {
                    let y = y - 20.0 + i as f32 * 20.0;
                    icon(p, Rect::from_center_size(pos2(x - 26.0, y), vec2(14.0, 14.0)), Icon::Check, k.good);
                    p.rect_filled(Rect::from_min_size(pos2(x - 12.0, y - 3.0), vec2([46.0, 34.0, 40.0][i], 6.0)), 3.0, k.dim);
                }
            }
            _ => {
                let b = Rect::from_center_size(pos2(x, y), vec2(78.0, 32.0));
                p.rect_filled(b, 7.0, k.accent);
                p.text(b.center(), Align2::CENTER_CENTER, "Rename", bold(13.0), k.on_accent);
            }
        }
        centered(p, x, r.bottom() - 18.0, &format!("{}. {t}", n + 1), k.text);
        if n > 0 {
            arrow(p, r.left() + w * n as f32, y, k.faint);
        }
    }
}

fn reading(p: &Painter, r: Rect, k: &Colors) {
    let mut x = r.left() + 14.0;
    let y = r.top() + 40.0;
    for (t, what, keep) in [("harbour.lights", "Title", true), (".s01", "Season", true), ("e02", "Episode", true), (".1080p.x264", "Not needed", false)] {
        let c = if keep { k.text } else { k.faint };
        let g = p.layout_no_wrap(t.to_owned(), FontId::monospace(13.0), c);
        let b = Rect::from_min_size(pos2(x, y - 13.0), g.size() + vec2(10.0, 10.0));
        p.rect_filled(b, 4.0, if keep { k.accent.gamma_multiply(0.28) } else { k.line });
        p.galley(b.min + vec2(5.0, 5.0), g, c);
        // Short pieces take turns, so that their words don't touch.
        let low = if what == "Season" { 26.0 } else { 0.0 };
        p.line_segment([b.center_bottom() + vec2(0.0, 2.0), b.center_bottom() + vec2(0.0, 8.0 + low)], Stroke::new(1.0, k.faint));
        centered(p, b.center().x, b.bottom() + 17.0 + low, what, k.dim);
        x = b.right() + 4.0;
    }
    p.text(pos2(r.left() + 14.0, r.bottom() - 20.0), Align2::LEFT_CENTER, "Harbour Lights - S01E02 - Low Water", bold(14.0), k.text);
}

fn marks(p: &Painter, r: Rect, k: &Colors) {
    let all = [(Icon::Matched, "Ready", "found online, ready to rename", k.good), (Icon::Guess, "Guessed", "only read from the old name", k.dim), (Icon::Need, "Needs your answer", "pick the right title", k.warn), (Icon::Same, "Already correct", "nothing to do", k.dim)];
    for (n, (i, t, about, c)) in all.into_iter().enumerate() {
        let y = r.top() + 28.0 + n as f32 * 38.0;
        icon(p, Rect::from_center_size(pos2(r.left() + 26.0, y), vec2(20.0, 20.0)), i, c);
        p.text(pos2(r.left() + 48.0, y), Align2::LEFT_CENTER, t, bold(13.5), k.text);
        label(p, r.left() + 158.0, y, about, 12.5, k.dim);
    }
}

fn saved(p: &Painter, r: Rect, k: &Colors) {
    let x = r.left() + 16.0;
    label(p, x, r.top() + 18.0, "One file", 12.5, k.dim);
    sheet(p, x, r.top() + 42.0, "Night Ferry (1987).mkv", k.faint, k);
    let b = Rect::from_min_max(pos2(x - 6.0, r.top() + 56.0), pos2(r.right() - 12.0, r.top() + 110.0));
    p.rect_filled(b, 6.0, k.accent.gamma_multiply(0.2));
    sheet(p, x, r.top() + 72.0, "Night Ferry (1987).wittyinfo", k.accent, k);
    label(p, x + 20.0, r.top() + 94.0, "poster, story, cast, subtitles, chapters", 12.0, k.dim);
    p.hline(r.x_range().shrink(14.0), r.top() + 122.0, Stroke::new(1.0, k.line));
    label(p, x, r.top() + 138.0, "Separate files", 12.5, k.dim);
    for (n, (t, c)) in [("Night Ferry (1987).mkv", k.faint), ("Night Ferry (1987).nfo", k.accent), ("Night Ferry (1987)-poster.jpg", k.accent), ("Night Ferry (1987).en.srt", k.accent)].into_iter().enumerate() {
        sheet(p, x, r.top() + 159.0 + n as f32 * 19.0, t, c, k);
    }
}

fn subtitles(p: &Painter, r: Rect, _: &Colors) {
    let b = r.shrink(12.0);
    let c = Color32::from_rgb;
    p.rect_filled(b, 6.0, c(0x1c, 0x3a, 0x5e));
    p.circle_filled(pos2(b.right() - 96.0, b.top() + 44.0), 24.0, c(0xff, 0xd0, 0x7a));
    let sea = b.top() + b.height() * 0.6;
    p.rect_filled(Rect::from_min_max(pos2(b.left(), sea), b.max), egui::CornerRadius { nw: 0, ne: 0, sw: 6, se: 6 }, c(0x0f, 0x22, 0x3b));
    let x = b.left() + 78.0;
    p.add(Shape::convex_polygon(vec![pos2(x - 14.0, sea), pos2(x - 8.0, b.top() + 26.0), pos2(x + 8.0, b.top() + 26.0), pos2(x + 14.0, sea)], c(0xe9, 0xee, 0xf5), Stroke::NONE));
    p.rect_filled(Rect::from_center_size(pos2(x, b.top() + 21.0), vec2(22.0, 10.0)), 2.0, c(0xc2, 0x4d, 0x3f));
    let t = Rect::from_center_size(pos2(b.center().x, b.bottom() - 22.0), vec2(230.0, 26.0));
    p.rect_filled(t, 4.0, Color32::from_black_alpha(190));
    p.text(t.center(), Align2::CENTER_CENTER, "The tide won't wait for us.", bold(14.0), egui::Color32::WHITE);
}

fn chapters(p: &Painter, r: Rect, k: &Colors) {
    let (y, a, w) = (r.center().y, r.left() + 16.0, r.width() - 32.0);
    let mut at = 0.0;
    for (part, t, on) in [(0.14, "Intro", true), (0.3, "The Quay", false), (0.38, "Lights Out", false), (0.18, "Credits", true)] {
        let b = Rect::from_min_size(pos2(a + w * at, y - 9.0), vec2(w * part - 3.0, 18.0));
        p.rect_filled(b, 4.0, if on { k.accent } else { k.edge });
        centered(p, b.center().x, y + 24.0, t, k.dim);
        if on {
            p.text(pos2(b.center().x, y - 22.0), Align2::CENTER_CENTER, "skip", bold(12.0), k.accent);
        }
        at += part;
    }
}

fn smaller(p: &Painter, r: Rect, k: &Colors) {
    let x = r.left() + 16.0;
    for (n, (t, size, part, c)) in [("Original", "4.7 GB", 1.0, k.edge), ("New copy", "1.9 GB", 0.4, k.accent)].into_iter().enumerate() {
        let y = r.top() + 36.0 + n as f32 * 52.0;
        label(p, x, y - 16.0, t, 12.5, k.dim);
        let b = Rect::from_min_size(pos2(x, y - 4.0), vec2((r.width() - 90.0) * part, 20.0));
        p.rect_filled(b, 4.0, c);
        p.text(pos2(b.right() + 8.0, b.center().y), Align2::LEFT_CENTER, size, bold(13.0), k.text);
    }
}

fn undone(p: &Painter, r: Rect, k: &Colors) {
    let pic = Rect::from_min_size(pos2(r.left() + 16.0, r.center().y - 36.0), vec2(50.0, 72.0));
    ferry(p, pic);
    let x = pic.right() + 16.0;
    p.text(pos2(x, r.center().y - 24.0), Align2::LEFT_CENTER, "Night Ferry (1987).avi", bold(13.5), k.text);
    let b = Rect::from_min_size(pos2(x, r.center().y - 11.0), vec2(58.0, 24.0));
    p.rect_filled(b, 6.0, k.line);
    p.text(b.center(), Align2::CENTER_CENTER, "Undo", bold(12.5), k.text);
    p.text(pos2(x, r.center().y + 28.0), Align2::LEFT_CENTER, "NightFerry_1987_[DVDRip].avi", FontId::monospace(11.5), k.dim);
}

fn online(p: &Painter, r: Rect, k: &Colors) {
    let y = r.center().y - 6.0;
    let (a, b) = (r.left() + 70.0, r.right() - 70.0);
    let screen = Rect::from_center_size(pos2(a, y), vec2(76.0, 48.0));
    p.rect_stroke(screen, 5.0, Stroke::new(2.5, k.accent), StrokeKind::Inside);
    p.rect_filled(Rect::from_center_size(pos2(a, y + 31.0), vec2(36.0, 4.0)), 2.0, k.accent);
    harbour(p, Rect::from_center_size(pos2(a, y), vec2(22.0, 32.0)));
    for (x, y, s) in [(b - 20.0, y + 6.0, 15.0), (b, y - 6.0, 21.0), (b + 21.0, y + 6.0, 15.0)] {
        p.add(Shape::circle_filled(pos2(x, y), s, k.edge));
    }
    p.rect_filled(Rect::from_min_max(pos2(b - 22.0, y + 2.0), pos2(b + 23.0, y + 21.0)), 6.0, k.edge);
    let m = (a + b) / 2.0;
    arrow(p, m, y + 4.0, k.faint);
    p.text(pos2(m, y - 18.0), Align2::CENTER_CENTER, "Night Ferry, 1987", bold(12.5), k.text);
    centered(p, a, r.bottom() - 13.0, "Your videos stay", k.dim);
    centered(p, b, r.bottom() - 13.0, "Free lists", k.dim);
}

impl App {
    pub fn learn_page(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        ui.painter().rect_filled(ui.max_rect(), 0.0, k.bg);
        let mut back = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let mut folder = false;
        ScrollArea::vertical().id_salt("learn").auto_shrink(false).show(ui, |ui| {
            let w = (ui.available_width() - 64.0).min(860.0);
            let side = ((ui.available_width() - w) / 2.0).max(0.0);
            ui.horizontal_top(|ui| {
                ui.add_space(side);
                egui::Frame::new().inner_margin(Margin { left: 0, right: 0, top: 22, bottom: 36 }).show(ui, |ui| ui.vertical(|ui| {
                ui.set_width(w);
                back |= ui.button("Back").clicked();
                ui.add_space(12.0);
                ui.label(RichText::new("What this app does for you").font(bold(34.0)));
                ui.label(RichText::new("It gives your films, shows, music and games proper names, and adds what belongs with them.").size(15.0).color(k.dim));
                for part in &PARTS {
                    ui.add_space(30.0);
                    ui.horizontal_top(|ui| {
                        let pic = vec2(380.0, part.high);
                        let (r, _) = ui.allocate_exact_size(pic, Sense::hover());
                        ui.painter().rect_filled(r, 10.0, k.raised);
                        (part.draw)(&ui.painter().with_clip_rect(r), r, &k);
                        ui.add_space(22.0);
                        ui.vertical(|ui| {
                            ui.set_width(w - pic.x - 34.0);
                            ui.label(RichText::new(part.head).font(bold(20.0)));
                            for t in part.text {
                                ui.add_space(4.0);
                                ui.add(egui::Label::new(RichText::new(*t).size(14.5)).wrap());
                            }
                        });
                    });
                }
                ui.add_space(34.0);
                ui.label(RichText::new("More it can do").font(bold(20.0)));
                for (t, about) in [
                    ("Tidy up", "Tidy up a folder you already have: pack loose files together, take them out again, sort bonus material, and see which episodes are missing."),
                    ("Automatic", "Looks after folders you choose: new files get proper names, huge or old videos become smaller, and damage is found. It is off until you turn it on."),
                    ("From a server or NAS", "Works on files on another computer as if they were on this one."),
                    ("The ? button", "Shows you around the page you are on, in a few short steps."),
                ] {
                    ui.add_space(6.0);
                    ui.label(RichText::new(t).font(bold(14.5)));
                    ui.add(egui::Label::new(RichText::new(about).size(14.5).color(k.dim)).wrap());
                }
                ui.add_space(34.0);
                ui.label(RichText::new("Words you may meet").font(bold(20.0)));
                for (t, about) in WORDS {
                    ui.add_space(6.0);
                    ui.label(RichText::new(t).font(bold(14.5)));
                    ui.add(egui::Label::new(RichText::new(about).size(14.5).color(k.dim)).wrap());
                }
                ui.add_space(30.0);
                let b = egui::Button::new(RichText::new("Choose a folder").font(bold(16.0)).color(k.on_accent)).fill(k.accent).stroke(Stroke::NONE).corner_radius(8).min_size(vec2(196.0, 48.0));
                folder = ui.add_sized(vec2(196.0, 48.0), b).clicked();
                }));
            });
        });
        if back || folder {
            self.learn = false;
        }
        if folder {
            self.ask_folder();
        }
    }
}
