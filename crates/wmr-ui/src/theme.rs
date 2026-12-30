//! Witty's colors, sizes and the few symbols the window draws itself.

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect, Stroke, Vec2, pos2, vec2};

#[derive(Clone, Copy)]
pub struct Colors {
    pub tile: Color32,
    pub bg: Color32,
    pub raised: Color32,
    pub line: Color32,
    /// Around buttons.
    pub edge: Color32,
    pub hover: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub good: Color32,
    pub warn: Color32,
    pub bad: Color32,
    pub info: Color32,
    /// Behind old names, and behind new ones. The same for selected rows.
    pub was: Color32,
    pub will: Color32,
    pub was_on: Color32,
    pub will_on: Color32,
    /// Between panels that stand apart.
    pub ground: Color32,
}

const fn c(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub const DARK: Colors = Colors {
    tile: c(0x10, 0x0e, 0x16),
    bg: c(0x10, 0x0e, 0x16),
    raised: c(0x1f, 0x1c, 0x2a),
    line: c(0x2a, 0x26, 0x38),
    edge: c(0x5a, 0x54, 0x69),
    hover: c(0x19, 0x16, 0x22),
    text: c(0xf3, 0xf0, 0xfa),
    dim: c(0xa5, 0x9f, 0xb8),
    faint: c(0x93, 0x8d, 0xa6),
    accent: c(0x79, 0x55, 0xff),
    accent_text: c(0xb9, 0xa6, 0xff),
    good: c(0x7f, 0xd6, 0xb4),
    warn: c(0xf5, 0xb9, 0x42),
    bad: c(0xff, 0x7f, 0x8b),
    info: c(0x9d, 0xb8, 0xff),
    was: c(0x10, 0x0e, 0x16),
    will: c(0x10, 0x0e, 0x16),
    was_on: c(0x2a, 0x26, 0x38),
    will_on: c(0x2a, 0x26, 0x38),
    ground: c(0x10, 0x0e, 0x16),
};

pub const LIGHT: Colors = Colors {
    tile: c(0xfb, 0xfa, 0xfd),
    bg: c(0xfb, 0xfa, 0xfd),
    raised: c(0xec, 0xe9, 0xf4),
    line: c(0xda, 0xd5, 0xe6),
    edge: c(0x9b, 0x95, 0xad),
    hover: c(0xf3, 0xf1, 0xf8),
    text: c(0x1a, 0x17, 0x24),
    dim: c(0x5f, 0x59, 0x72),
    faint: c(0x6a, 0x64, 0x7d),
    accent: c(0x69, 0x46, 0xee),
    accent_text: c(0x57, 0x31, 0xd6),
    good: c(0x1d, 0x6b, 0x4e),
    warn: c(0x8a, 0x52, 0x00),
    bad: c(0xb0, 0x1c, 0x31),
    info: c(0x2c, 0x55, 0xb8),
    was: c(0xfb, 0xfa, 0xfd),
    will: c(0xfb, 0xfa, 0xfd),
    was_on: c(0xe2, 0xdc, 0xf3),
    will_on: c(0xe2, 0xdc, 0xf3),
    ground: c(0xfb, 0xfa, 0xfd),
};

/// The sizes text has: facts and states, names and controls, titles, and what a page has to say when it says one thing.
pub const SMALL: f32 = 12.0;
pub const BODY: f32 = 13.0;
pub const TITLE: f32 = 17.0;
pub const HUGE: f32 = 25.0;

pub fn colors(ui: &egui::Ui) -> Colors {
    if ui.visuals().dark_mode { DARK } else { LIGHT }
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn setup(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    f.font_data.insert("inter".into(), FontData::from_static(include_bytes!("../../../assets/fonts/Inter-Regular.ttf")).into());
    f.font_data.insert("inter-bold".into(), FontData::from_static(include_bytes!("../../../assets/fonts/Inter-Bold.ttf")).into());
    let rest = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    f.families.entry(FontFamily::Proportional).or_default().insert(0, "inter".into());
    f.families.insert(FontFamily::Name("bold".into()), std::iter::once("inter-bold".to_owned()).chain(rest).collect());
    // Japanese, Chinese and Korean names need the system's own fonts: they are too large to carry.
    for p in [
        "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/System/Library/Fonts/AppleSDGothicNeo.ttc",
        "C:\\Windows\\Fonts\\YuGothM.ttc",
        "C:\\Windows\\Fonts\\msyh.ttc",
        "C:\\Windows\\Fonts\\malgun.ttf",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
    ] {
        if let Ok(b) = std::fs::read(p) {
            f.font_data.insert(p.into(), FontData::from_owned(b).into());
            for fam in [FontFamily::Proportional, FontFamily::Name("bold".into()), FontFamily::Monospace] {
                f.families.entry(fam).or_default().push(p.into());
            }
        }
    }
    ctx.set_fonts(f);
    for (theme, k) in [(egui::Theme::Dark, DARK), (egui::Theme::Light, LIGHT)] {
        ctx.style_mut_of(theme, |s| {
            use egui::TextStyle::{Body, Button, Heading, Monospace, Small};
            s.text_styles = [(Small, font(SMALL)), (Body, font(BODY)), (Button, font(BODY)), (Heading, bold(TITLE)), (Monospace, FontId::monospace(SMALL))].into();
            s.spacing.item_spacing = vec2(6.0, 4.0);
            s.spacing.button_padding = vec2(11.0, 3.0);
            s.spacing.interact_size = vec2(26.0, 26.0);
            s.spacing.combo_width = 60.0;
            s.spacing.icon_width = 15.0;
            s.spacing.icon_width_inner = 9.0;
            s.spacing.menu_margin = 5.into();
            s.spacing.window_margin = 14.into();
            // Whatever goes on past its edge shows a bar, not only under the pointer.
            s.spacing.scroll = egui::style::ScrollStyle {
                floating_width: 5.0,
                floating_allocated_width: 8.0,
                dormant_background_opacity: 0.35,
                dormant_handle_opacity: 0.75,
                active_background_opacity: 0.5,
                active_handle_opacity: 0.9,
                ..egui::style::ScrollStyle::floating()
            };
            let v = &mut s.visuals;
            v.panel_fill = k.tile;
            v.window_fill = k.tile;
            v.extreme_bg_color = k.bg;
            v.faint_bg_color = k.hover;
            v.window_stroke = Stroke::new(1.0, k.line);
            v.override_text_color = None;
            v.weak_text_color = Some(k.faint);
            v.hyperlink_color = k.accent_text;
            v.warn_fg_color = k.warn;
            v.error_fg_color = k.bad;
            v.selection.bg_fill = k.accent.gamma_multiply(if theme == egui::Theme::Dark { 0.45 } else { 0.25 });
            v.selection.stroke = Stroke::new(1.0, k.text);
            v.window_corner_radius = CornerRadius::same(8);
            v.menu_corner_radius = CornerRadius::same(6);
            v.slider_trailing_fill = true;
            let w = &mut v.widgets;
            for (x, bg, line, fg) in [
                (&mut w.noninteractive, k.tile, k.line, k.text),
                // Filled, and without an outline: a page full of outlines has no order. A text field, which is empty
                // inside, keeps its edge this way.
                (&mut w.inactive, k.line, k.line, k.text),
                (&mut w.hovered, k.edge.gamma_multiply(0.75), k.edge, k.text),
                (&mut w.active, k.accent, k.accent, Color32::WHITE),
                (&mut w.open, k.line, k.line, k.text),
            ] {
                // What a tick or a slider lies in has to be seen without its tick.
                x.bg_fill = bg;
                x.weak_bg_fill = bg;
                x.bg_stroke = Stroke::new(1.0, line);
                x.fg_stroke = Stroke::new(1.0, fg);
                x.corner_radius = CornerRadius::same(6);
                x.expansion = 0.0;
            }
        });
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    File,
    Folder,
    /// A folder that is there, not one to add.
    Dir,
    Check,
    Warn,
    Cross,
    Dot,
    Ring,
    Play,
    Pause,
    Back,
    Ahead,
    Gear,
    Sound,
    /// Computers joined.
    Net,
    /// Opens somewhere else.
    Out,
    /// From one name to another.
    To,
    /// Lines of text.
    Text,
    /// Marks along a line.
    Marks,
    Film,
    /// Hands of a clock.
    Past,
    /// Closed, and open.
    Shut,
    Open,
    Tick(bool),
    /// From the logo: its ring closed around a tick, open, open with its dot, and its two lines alike.
    Matched,
    Guess,
    Need,
    Same,
}

pub fn icon(p: &egui::Painter, r: Rect, i: Icon, col: Color32) {
    let s = r.width().min(r.height());
    let o = r.center() - Vec2::splat(s / 2.0);
    let at = |x: f32, y: f32| -> Pos2 { pos2(o.x + x * s, o.y + y * s) };
    let st = Stroke::new((s / 11.0).max(1.2), col);
    let path = |pts: &[(f32, f32)], closed: bool| {
        let v: Vec<Pos2> = pts.iter().map(|(x, y)| at(*x, *y)).collect();
        p.add(if closed { egui::Shape::closed_line(v, st) } else { egui::Shape::line(v, st) });
    };
    let fill = |pts: &[(f32, f32)]| {
        p.add(egui::Shape::convex_polygon(pts.iter().map(|(x, y)| at(*x, *y)).collect(), col, Stroke::NONE));
    };
    match i {
        Icon::File => {
            path(&[(0.22, 0.1), (0.6, 0.1), (0.8, 0.3), (0.8, 0.9), (0.22, 0.9)], true);
            path(&[(0.51, 0.42), (0.51, 0.74)], false);
            path(&[(0.35, 0.58), (0.67, 0.58)], false);
        }
        Icon::Folder => {
            path(&[(0.1, 0.2), (0.4, 0.2), (0.5, 0.32), (0.9, 0.32), (0.9, 0.82), (0.1, 0.82)], true);
            path(&[(0.5, 0.43), (0.5, 0.71)], false);
            path(&[(0.36, 0.57), (0.64, 0.57)], false);
        }
        Icon::Dir => path(&[(0.1, 0.2), (0.4, 0.2), (0.5, 0.32), (0.9, 0.32), (0.9, 0.82), (0.1, 0.82)], true),
        Icon::Check => path(&[(0.15, 0.52), (0.4, 0.77), (0.85, 0.25)], false),
        Icon::Warn => {
            path(&[(0.5, 0.12), (0.93, 0.86), (0.07, 0.86)], true);
            path(&[(0.5, 0.4), (0.5, 0.62)], false);
            p.circle_filled(at(0.5, 0.74), s * 0.055, col);
        }
        Icon::Cross => {
            path(&[(0.22, 0.22), (0.78, 0.78)], false);
            path(&[(0.78, 0.22), (0.22, 0.78)], false);
        }
        Icon::Matched | Icon::Guess | Icon::Need => {
            let whole = i == Icon::Matched;
            let (from, turn) = if whole { (0.0, 360.0) } else { (-10.0, 270.0_f32) };
            let ring = (0..=32).map(|n| (from + n as f32 / 32.0 * turn).to_radians()).map(|a| at(0.5 + a.cos() * 0.4, 0.5 + a.sin() * 0.4)).collect();
            p.add(egui::Shape::line(ring, st));
            if whole {
                path(&[(0.32, 0.52), (0.45, 0.65), (0.69, 0.38)], false);
            }
            if i == Icon::Need {
                p.circle_filled(at(0.8, 0.2), s * 0.15, col);
                path(&[(0.5, 0.3), (0.5, 0.55)], false);
                p.circle_filled(at(0.5, 0.7), s * 0.06, col);
            }
        }
        Icon::Same => {
            path(&[(0.18, 0.36), (0.82, 0.36)], false);
            path(&[(0.18, 0.64), (0.82, 0.64)], false);
        }
        Icon::Dot => {
            p.circle_filled(at(0.5, 0.5), s * 0.2, col);
        }
        Icon::Ring => {
            p.circle_stroke(at(0.5, 0.5), s * 0.28, st);
        }
        Icon::Play => fill(&[(0.25, 0.12), (0.88, 0.5), (0.25, 0.88)]),
        Icon::Pause => {
            fill(&[(0.2, 0.14), (0.42, 0.14), (0.42, 0.86), (0.2, 0.86)]);
            fill(&[(0.58, 0.14), (0.8, 0.14), (0.8, 0.86), (0.58, 0.86)]);
        }
        Icon::Back => {
            fill(&[(0.5, 0.2), (0.5, 0.8), (0.08, 0.5)]);
            fill(&[(0.92, 0.2), (0.92, 0.8), (0.5, 0.5)]);
        }
        Icon::Ahead => {
            fill(&[(0.5, 0.2), (0.92, 0.5), (0.5, 0.8)]);
            fill(&[(0.08, 0.2), (0.5, 0.5), (0.08, 0.8)]);
        }
        Icon::Gear => {
            for (y, x) in [(0.22, 0.65), (0.5, 0.3), (0.78, 0.7)] {
                path(&[(0.1, y), (0.9, y)], false);
                p.circle_filled(at(x, y), s * 0.12, col);
            }
        }
        Icon::Sound => {
            fill(&[(0.1, 0.36), (0.28, 0.36), (0.5, 0.15), (0.5, 0.85), (0.28, 0.64), (0.1, 0.64)]);
            path(&[(0.65, 0.33), (0.73, 0.5), (0.65, 0.67)], false);
            path(&[(0.79, 0.2), (0.91, 0.5), (0.79, 0.8)], false);
        }
        Icon::Net => {
            path(&[(0.32, 0.1), (0.68, 0.1), (0.68, 0.38), (0.32, 0.38)], true);
            path(&[(0.06, 0.66), (0.38, 0.66), (0.38, 0.9), (0.06, 0.9)], true);
            path(&[(0.62, 0.66), (0.94, 0.66), (0.94, 0.9), (0.62, 0.9)], true);
            path(&[(0.22, 0.66), (0.22, 0.52), (0.78, 0.52), (0.78, 0.66)], false);
            path(&[(0.5, 0.38), (0.5, 0.52)], false);
        }
        Icon::Out => {
            path(&[(0.42, 0.18), (0.14, 0.18), (0.14, 0.86), (0.82, 0.86), (0.82, 0.58)], false);
            path(&[(0.58, 0.12), (0.88, 0.12), (0.88, 0.42)], false);
            path(&[(0.88, 0.12), (0.46, 0.54)], false);
        }
        Icon::To => {
            path(&[(0.08, 0.5), (0.9, 0.5)], false);
            path(&[(0.6, 0.2), (0.9, 0.5), (0.6, 0.8)], false);
        }
        Icon::Text => {
            path(&[(0.08, 0.16), (0.92, 0.16), (0.92, 0.84), (0.08, 0.84)], true);
            path(&[(0.24, 0.5), (0.52, 0.5)], false);
            path(&[(0.64, 0.5), (0.76, 0.5)], false);
            path(&[(0.24, 0.68), (0.66, 0.68)], false);
        }
        Icon::Marks => {
            path(&[(0.05, 0.5), (0.95, 0.5)], false);
            for x in [0.22, 0.5, 0.78] {
                path(&[(x, 0.26), (x, 0.74)], false);
            }
        }
        Icon::Film => {
            path(&[(0.08, 0.14), (0.92, 0.14), (0.92, 0.86), (0.08, 0.86)], true);
            path(&[(0.3, 0.14), (0.3, 0.86)], false);
            path(&[(0.7, 0.14), (0.7, 0.86)], false);
            path(&[(0.3, 0.5), (0.7, 0.5)], false);
        }
        Icon::Past => {
            p.circle_stroke(at(0.5, 0.5), s * 0.42, st);
            path(&[(0.5, 0.24), (0.5, 0.52), (0.7, 0.62)], false);
        }
        Icon::Shut => path(&[(0.36, 0.2), (0.68, 0.5), (0.36, 0.8)], false),
        Icon::Open => path(&[(0.2, 0.36), (0.5, 0.68), (0.8, 0.36)], false),
        Icon::Tick(on) => {
            let b = Rect::from_center_size(r.center(), Vec2::splat(s));
            if on {
                p.rect_filled(b, 3.0, col);
                let w = Stroke::new((s / 8.0).max(1.4), Color32::WHITE);
                p.add(egui::Shape::line(vec![at(0.22, 0.52), at(0.42, 0.72), at(0.8, 0.3)], w));
            } else {
                p.rect_stroke(b, 3.0, Stroke::new(1.2, col), egui::StrokeKind::Inside);
            }
        }
    }
}

/// Witty's ring, open at the top right with a dot in the gap, around two lines of which one is being renamed.
pub fn logo(p: &egui::Painter, r: Rect) {
    let s = r.width();
    let c = r.center();
    let ring: Vec<Pos2> = (0..=40)
        .map(|i| {
            let a = (-20.0 + i as f32 / 40.0 * 290.0_f32).to_radians();
            pos2(c.x + a.cos() * s * 0.42, c.y + a.sin() * s * 0.42)
        })
        .collect();
    p.add(egui::Shape::line(ring, Stroke::new(s * 0.09, DARK.accent)));
    let a = (-55.0_f32).to_radians();
    p.circle_filled(pos2(c.x + a.cos() * s * 0.42, c.y + a.sin() * s * 0.42), s * 0.075, DARK.accent_text);
    let line = |y: f32, w: f32, col: Color32| {
        p.line_segment([pos2(c.x - s * 0.2, c.y + y * s), pos2(c.x - s * 0.2 + w * s, c.y + y * s)], Stroke::new(s * 0.09, col));
    };
    line(-0.09, 0.4, DARK.faint);
    line(0.1, 0.28, DARK.accent_text);
}

/// The app's picture for the window and the dock.
pub fn app_icon() -> egui::IconData {
    const N: usize = 256;
    let mut rgba = vec![0u8; N * N * 4];
    let put = |rgba: &mut Vec<u8>, x: usize, y: usize, col: Color32, a: f32| {
        let i = (y * N + x) * 4;
        for (k, v) in [col.r(), col.g(), col.b()].into_iter().enumerate() {
            rgba[i + k] = (f32::from(rgba[i + k]) * (1.0 - a) + f32::from(v) * a) as u8;
        }
        rgba[i + 3] = rgba[i + 3].max((a * 255.0) as u8);
    };
    let soft = |d: f32| (0.5 - d).clamp(0.0, 1.0);
    let n = N as f32;
    for y in 0..N {
        for x in 0..N {
            let (px, py) = (x as f32 + 0.5 - n / 2.0, y as f32 + 0.5 - n / 2.0);
            let (h, r) = (n * 0.46, n * 0.21);
            let (qx, qy) = ((px.abs() - h + r).max(0.0), (py.abs() - h + r).max(0.0));
            put(&mut rgba, x, y, DARK.tile, soft(qx.hypot(qy) - r));
            let (ring, w) = (n * 0.29, n * 0.034);
            let ang = py.atan2(px).to_degrees();
            if !(-92.0..=-18.0).contains(&ang) {
                put(&mut rgba, x, y, DARK.accent, soft((px.hypot(py) - ring).abs() - w));
            }
            let a = (-55.0_f32).to_radians();
            put(&mut rgba, x, y, DARK.accent_text, soft((px - a.cos() * ring).hypot(py - a.sin() * ring) - n * 0.048));
            for (cy, len, col) in [(-0.06, 0.27, DARK.dim), (0.07, 0.19, DARK.accent_text)] {
                let x0 = -n * 0.135;
                let dx = px - px.clamp(x0, x0 + len * n);
                put(&mut rgba, x, y, col, soft(dx.hypot(py - cy * n) - n * 0.031));
            }
        }
    }
    egui::IconData { rgba, width: N as u32, height: N as u32 }
}
