//! Shows what a file is: plays a video, or says why it can't.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Align2, Color32, Layout, RichText, Sense, Ui, pos2, vec2};
use wmr_preview::Player;
use wmr_ui::theme::{Icon, colors, font, icon};
use wmr_ui::widgets::icon_button;

pub struct Preview {
    player: Option<Box<dyn Player>>,
    path: PathBuf,
    /// Open in the player, not only shown as a still.
    playing: bool,
    tex: Option<egui::TextureHandle>,
    pub volume: u8,
    /// Where it was let go of while dragging.
    drag: Option<f32>,
    asked: Option<Instant>,
}

/// What the app is asked to do.
#[derive(Debug, PartialEq, Eq)]
pub enum Ask {
    /// A still of this file, answered with [`Preview::still`].
    Still(PathBuf),
    /// In the system's own player.
    Outside(PathBuf),
}

fn clock(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

impl Preview {
    /// Without a player, only stills are shown.
    pub fn new(player: Option<Box<dyn Player>>) -> Preview {
        Preview { player, path: PathBuf::new(), playing: false, tex: None, volume: 60, drag: None, asked: None }
    }

    /// Whether a moving picture is on the screen.
    pub fn is_showing(&self) -> bool {
        self.playing && self.tex.is_some() && self.player.as_ref().is_some_and(|p| p.state().time > 0)
    }

    pub fn has_player(&self) -> bool {
        self.player.is_some()
    }

    /// Lets go of the file, so that it can be renamed.
    pub fn stop(&mut self) {
        if self.playing && let Some(p) = &mut self.player {
            p.stop();
        }
        self.playing = false;
    }

    /// The file has a new name.
    pub fn moved(&mut self, from: &Path, to: &Path) {
        if self.path == from {
            self.path = to.to_path_buf();
        }
    }

    pub fn still(&mut self, ctx: &egui::Context, path: &Path, rgba: Option<(u32, u32, Vec<u8>)>) {
        if path == self.path && !self.playing && let Some((w, h, d)) = rgba {
            self.put(ctx, w, h, &d);
        }
    }

    fn put(&mut self, ctx: &egui::Context, w: u32, h: u32, rgba: &[u8]) {
        let size = [w as usize, h as usize];
        if size[0] * size[1] * 4 != rgba.len() || rgba.is_empty() {
            return;
        }
        let img = egui::ColorImage::from_rgba_unmultiplied(size, rgba);
        match &mut self.tex {
            Some(t) => t.set(img, egui::TextureOptions::LINEAR),
            None => self.tex = Some(ctx.load_texture("preview", img, egui::TextureOptions::LINEAR)),
        }
    }

    pub fn toggle(&mut self) {
        let Some(p) = &mut self.player else { return };
        let s = p.state();
        if !self.playing || s.ended || s.problem.is_some() {
            // A file on a server is read through an address on this computer.
            p.open(&wmr_core::tools::arg_path(&self.path));
            p.volume(self.volume);
            self.playing = true;
        } else {
            p.play(!s.playing);
        }
    }

    pub fn show(&mut self, ui: &mut Ui, path: &Path, video: bool) -> Vec<Ask> {
        let k = colors(ui);
        let mut out = Vec::new();
        if self.path != path {
            self.stop();
            self.path = path.to_path_buf();
            self.tex = None;
            self.drag = None;
            self.asked = video.then(Instant::now);
        }
        // Not for every row someone runs past with the arrow keys.
        if let Some(t) = self.asked {
            let wait = Duration::from_millis(180);
            if t.elapsed() >= wait {
                self.asked = None;
                out.push(Ask::Still(path.to_path_buf()));
            } else {
                ui.ctx().request_repaint_after(wait - t.elapsed());
            }
        }
        if self.playing && let Some(f) = self.player.as_mut().and_then(|p| p.frame()) {
            let mut d = f.data;
            d.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
            self.put(ui.ctx(), f.width, f.height, &d);
        }
        let s = self.player.as_ref().filter(|_| self.playing).map(|p| p.state()).unwrap_or_default();
        let w = ui.available_width();
        let (r, resp) = ui.allocate_exact_size(vec2(w, (w * 9.0 / 16.0).round()), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, video, "Play or pause the preview"));
        ui.painter().rect_filled(r, 6.0, Color32::BLACK);
        if let Some(t) = &self.tex {
            let [tw, th] = t.resolution().map(|x| x as f32);
            let z = (r.width() / tw).min(r.height() / th);
            let at = egui::Rect::from_center_size(r.center(), vec2(tw, th) * z);
            ui.painter().image(t.id(), at, egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        let say = |t: &str| {
            let g = ui.painter().layout(t.to_owned(), font(12.0), Color32::from_gray(210), r.width() - 30.0);
            let at = r.center() - g.size() / 2.0;
            ui.painter().rect_filled(egui::Rect::from_min_size(at, g.size()).expand(7.0), 5.0, Color32::from_black_alpha(190));
            ui.painter().galley(at, g, Color32::WHITE);
        };
        let broken = s.ended && s.length == 0;
        if !video {
            say("No preview for this kind of file");
        } else if let Some(p) = &s.problem {
            say(p);
        } else if broken {
            say("This file can't be played. It may be damaged or unfinished.");
        } else if self.player.is_none() && self.tex.is_some() {
            // The picture is what there is.
        } else if self.player.is_none() {
            say("VLC wasn't found, so this can't be played here. Preferences → Tools says how to add it.");
        } else if !self.playing || (!s.playing && resp.hovered()) || s.ended {
            ui.painter().circle_filled(r.center(), 21.0, Color32::from_black_alpha(150));
            let at = egui::Rect::from_center_size(r.center() + vec2(2.0, 0.0), vec2(20.0, 20.0));
            icon(ui.painter(), at, Icon::Play, Color32::WHITE);
        }
        if video && resp.clicked() {
            self.toggle();
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let can = video && self.player.is_some();
            ui.add_enabled_ui(can, |ui| {
                let (i, n) = if s.playing { (Icon::Pause, "Pause") } else { (Icon::Play, "Play") };
                if icon_button(ui, i, n).clicked() {
                    self.toggle();
                }
                let live = self.playing && s.length > 0;
                for (i, n, by) in [(Icon::Back, "Back 10 seconds", -10_000), (Icon::Ahead, "Ahead 30 seconds", 30_000)] {
                    if ui.add_enabled_ui(live, |ui| icon_button(ui, i, n)).inner.clicked() && let Some(p) = &mut self.player {
                        p.seek((s.time + by).clamp(0, s.length));
                    }
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, Icon::Out, "Open in your own player").clicked() {
                    out.push(Ask::Outside(path.to_path_buf()));
                }
                if can {
                    let before = self.volume;
                    let resp = icon_button(ui, Icon::Sound, &format!("Volume {}%: press to change", self.volume));
                    egui::Popup::menu(&resp).show(|ui| {
                        ui.add(egui::Slider::new(&mut self.volume, 0..=100).show_value(false).text("Volume"));
                    });
                    if before != self.volume && let Some(p) = &mut self.player {
                        p.volume(self.volume);
                    }
                }
                let times = if s.length > 0 { format!("{} / {}", clock(s.time), clock(s.length)) } else { String::new() };
                ui.label(RichText::new(&times).size(11.0).color(k.dim));
                let (b, bar) = ui.allocate_exact_size(vec2(ui.available_width().max(20.0) - 4.0, 20.0), Sense::click_and_drag());
                let done = if s.length > 0 { (s.time as f32 / s.length as f32).clamp(0.0, 1.0) } else { 0.0 };
                bar.widget_info(|| egui::WidgetInfo::slider(s.length > 0, f64::from(done), "Place in the video"));
                if let Some(p) = bar.interact_pointer_pos() {
                    self.drag = Some(((p.x - b.left()) / b.width()).clamp(0.0, 1.0));
                }
                let shown = self.drag.unwrap_or(done);
                let y = b.center().y;
                let line = |to: f32, c| ui.painter().line_segment([pos2(b.left(), y), pos2(b.left() + b.width() * to, y)], egui::Stroke::new(3.0, c));
                line(1.0, k.line);
                line(shown, k.accent);
                if s.length > 0 {
                    ui.painter().circle_filled(pos2(b.left() + b.width() * shown, y), 5.0, k.text);
                    if let (Some(at), Some(h)) = (self.drag, bar.interact_pointer_pos()) {
                        ui.painter().text(h - vec2(0.0, 14.0), Align2::CENTER_BOTTOM, clock((at * s.length as f32) as i64), font(11.0), k.text);
                    }
                }
                if (bar.clicked() || bar.drag_stopped()) && let Some(at) = self.drag.take() && let Some(p) = &mut self.player {
                    p.seek((f64::from(at) * s.length as f64) as i64);
                }
            });
        });
        if self.playing && s.playing {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
        out
    }
}
