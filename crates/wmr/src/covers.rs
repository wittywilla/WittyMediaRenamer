//! The cover of a title, or a plain sleeve where there is none.

use eframe::egui::{self, Color32, Rect, Ui, vec2};
use wmr_ui::theme::{bold, colors};

use crate::app::App;

/// A cover, or a plain sleeve with the title written on it.
pub fn cover(app: &mut App, ui: &Ui, r: Rect, title: &str, url: &str) {
    if app.results.has(url) {
        return app.results.draw(ui, r, url);
    }
    let k = colors(ui);
    let p = ui.painter();
    let own = crate::table::color_of(title);
    p.rect_filled(r, 4.0, own.lerp_to_gamma(Color32::BLACK, 0.55));
    // The fold at the back of a sleeve.
    p.rect_filled(Rect::from_min_size(r.min, vec2(4.0, r.height())), egui::CornerRadius { nw: 4, sw: 4, ne: 0, se: 0 }, own.lerp_to_gamma(Color32::BLACK, 0.25));
    let room = r.width() - 16.0;
    let longest = title.split_whitespace().map(|w| p.layout_no_wrap(w.to_owned(), bold(10.0), k.dim).size().x).fold(1.0, f32::max);
    let size = 9.4 * room / longest;
    // On the smallest nothing could be read, and the title stands beside it.
    if r.width() < 40.0 || size < 6.0 {
        return;
    }
    let size = size.clamp(9.0, if r.width() > 90.0 { 15.0 } else { 13.0 });
    // Broken by hand: the toolkit takes the space along to the next line.
    let mut s = String::new();
    for w in title.split_whitespace() {
        let line = s.rsplit('\n').next().unwrap_or("");
        if !line.is_empty() {
            let fits = p.layout_no_wrap(format!("{line} {w}"), bold(size), k.text).size().x <= room;
            s.push(if fits { ' ' } else { '\n' });
        }
        s.push_str(w);
    }
    let mut j = egui::text::LayoutJob::simple(s, bold(size), Color32::WHITE, room + 2.0);
    j.wrap.max_rows = ((r.height() - if r.height() < 70.0 { 12.0 } else { 26.0 }) / (size * 1.25)).max(1.0) as usize;
    p.galley(r.min + vec2(11.0, 8.0), p.layout_job(j), Color32::WHITE);
}
