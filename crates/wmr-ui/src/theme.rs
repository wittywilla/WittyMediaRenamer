//! Witty's colors, sizes and the few symbols the window draws itself.

use std::sync::atomic::{AtomicUsize, Ordering};

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect, Stroke, Vec2, pos2, vec2,
};

#[derive(Clone, Copy)]
pub struct Colors {
    /// Behind lists.
    pub bg: Color32,
    /// Behind bars and titles, and under the pointer.
    pub hover: Color32,
    pub raised: Color32,
    pub line: Color32,
    /// Around buttons and boxes to tick.
    pub edge: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub faint: Color32,
    /// The main button and the page that is open. Also legible as text.
    pub accent: Color32,
    /// Words on the main button.
    pub on_accent: Color32,
    pub good: Color32,
    /// What waits for an answer, and the ground it is on.
    pub warn: Color32,
    pub ask: Color32,
    pub bad: Color32,
    pub info: Color32,
    /// Behind what is selected.
    pub sel: Color32,
}

const fn c(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// The color themes, each dark and light, in the order of the settings.
const THEMES: [[Colors; 2]; 5] = [
    // Mint.
    [
        Colors {
            bg: c(0x0f, 0x11, 0x14),
            hover: c(0x15, 0x18, 0x1d),
            raised: c(0x1c, 0x20, 0x27),
            line: c(0x26, 0x2b, 0x33),
            edge: c(0x72, 0x79, 0x87),
            text: c(0xec, 0xeb, 0xe6),
            dim: c(0xa9, 0xae, 0xb8),
            faint: c(0x7f, 0x85, 0x91),
            accent: c(0x57, 0xdb, 0xa8),
            on_accent: c(0x06, 0x23, 0x1a),
            good: c(0x57, 0xdb, 0xa8),
            warn: c(0xff, 0xb8, 0x4d),
            ask: c(0x2a, 0x21, 0x10),
            bad: c(0xff, 0x7b, 0x72),
            info: c(0x8f, 0xb8, 0xff),
            sel: c(0x1b, 0x2a, 0x3d),
        },
        Colors {
            bg: c(0xf7, 0xf5, 0xf0),
            hover: c(0xef, 0xec, 0xe5),
            raised: c(0xe6, 0xe2, 0xd9),
            line: c(0xdc, 0xd7, 0xcc),
            edge: c(0x7b, 0x76, 0x68),
            text: c(0x1a, 0x1b, 0x1e),
            dim: c(0x4d, 0x4f, 0x55),
            faint: c(0x6b, 0x6c, 0x70),
            accent: c(0x0a, 0x7d, 0x57),
            on_accent: c(0xff, 0xff, 0xff),
            good: c(0x0a, 0x7d, 0x57),
            warn: c(0x9a, 0x5b, 0x00),
            ask: c(0xfb, 0xec, 0xcb),
            bad: c(0xc2, 0x2d, 0x24),
            info: c(0x1d, 0x56, 0xc4),
            sel: c(0xdb, 0xe6, 0xf7),
        },
    ],
    // Graphite.
    [
        Colors {
            bg: c(0x1c, 0x1e, 0x22),
            hover: c(0x23, 0x26, 0x2b),
            raised: c(0x2b, 0x2f, 0x36),
            line: c(0x32, 0x36, 0x3d),
            edge: c(0x7c, 0x82, 0x8d),
            text: c(0xee, 0xf0, 0xf3),
            dim: c(0xb4, 0xb9, 0xc2),
            faint: c(0x8a, 0x90, 0x9a),
            accent: c(0x62, 0xa6, 0xff),
            on_accent: c(0x06, 0x18, 0x2f),
            good: c(0x7f, 0xd4, 0xa0),
            warn: c(0xf2, 0xb8, 0x4b),
            ask: c(0x2b, 0x25, 0x16),
            bad: c(0xff, 0x80, 0x78),
            info: c(0x9c, 0xc2, 0xff),
            sel: c(0x26, 0x2d, 0x38),
        },
        Colors {
            bg: c(0xfb, 0xfb, 0xfc),
            hover: c(0xf1, 0xf2, 0xf4),
            raised: c(0xe6, 0xe8, 0xec),
            line: c(0xda, 0xdd, 0xe2),
            edge: c(0x76, 0x7b, 0x85),
            text: c(0x19, 0x1b, 0x1f),
            dim: c(0x48, 0x4c, 0x54),
            faint: c(0x66, 0x6b, 0x74),
            accent: c(0x12, 0x60, 0xd3),
            on_accent: c(0xff, 0xff, 0xff),
            good: c(0x17, 0x75, 0x4a),
            warn: c(0x8a, 0x53, 0x00),
            ask: c(0xfd, 0xf1, 0xd6),
            bad: c(0xc2, 0x28, 0x1f),
            info: c(0x12, 0x60, 0xd3),
            sel: c(0xe8, 0xf0, 0xfc),
        },
    ],
    // Teal.
    [
        Colors {
            bg: c(0x0c, 0x12, 0x13),
            hover: c(0x15, 0x1d, 0x1e),
            raised: c(0x1b, 0x25, 0x26),
            line: c(0x28, 0x34, 0x35),
            edge: c(0x7b, 0x8b, 0x8c),
            text: c(0xea, 0xf1, 0xf0),
            dim: c(0xb0, 0xbd, 0xbd),
            faint: c(0x8b, 0x99, 0x99),
            accent: c(0x45, 0xcf, 0xc4),
            on_accent: c(0x03, 0x20, 0x1e),
            good: c(0x45, 0xcf, 0xc4),
            warn: c(0xff, 0xbd, 0x5c),
            ask: c(0x2b, 0x22, 0x11),
            bad: c(0xff, 0x83, 0x79),
            info: c(0x8f, 0xc7, 0xff),
            sel: c(0x17, 0x39, 0x3a),
        },
        Colors {
            bg: c(0xff, 0xff, 0xff),
            hover: c(0xf3, 0xf6, 0xf6),
            raised: c(0xe9, 0xee, 0xee),
            line: c(0xdd, 0xe4, 0xe4),
            edge: c(0x6f, 0x7c, 0x7c),
            text: c(0x14, 0x20, 0x21),
            dim: c(0x46, 0x55, 0x56),
            faint: c(0x61, 0x70, 0x71),
            accent: c(0x0b, 0x77, 0x72),
            on_accent: c(0xff, 0xff, 0xff),
            good: c(0x0b, 0x77, 0x72),
            warn: c(0x8a, 0x52, 0x00),
            ask: c(0xfd, 0xf1, 0xd8),
            bad: c(0xb3, 0x26, 0x1e),
            info: c(0x1f, 0x5f, 0xb0),
            sel: c(0xd7, 0xef, 0xed),
        },
    ],
    // Indigo.
    [
        Colors {
            bg: c(0x17, 0x18, 0x1d),
            hover: c(0x1e, 0x20, 0x27),
            raised: c(0x29, 0x2c, 0x36),
            line: c(0x2d, 0x30, 0x3a),
            edge: c(0x80, 0x85, 0x9a),
            text: c(0xef, 0xf0, 0xf5),
            dim: c(0xb5, 0xb9, 0xc8),
            faint: c(0x8b, 0x90, 0xa2),
            accent: c(0x8f, 0x93, 0xff),
            on_accent: c(0x0c, 0x0d, 0x33),
            good: c(0x6f, 0xd3, 0xa0),
            warn: c(0xf3, 0xb8, 0x4f),
            ask: c(0x2c, 0x25, 0x13),
            bad: c(0xff, 0x82, 0x79),
            info: c(0xa9, 0xac, 0xff),
            sel: c(0x25, 0x28, 0x4a),
        },
        Colors {
            bg: c(0xff, 0xff, 0xff),
            hover: c(0xf5, 0xf6, 0xf9),
            raised: c(0xe9, 0xeb, 0xf1),
            line: c(0xe1, 0xe4, 0xea),
            edge: c(0x7b, 0x80, 0x90),
            text: c(0x17, 0x19, 0x23),
            dim: c(0x47, 0x4b, 0x5a),
            faint: c(0x67, 0x6c, 0x7b),
            accent: c(0x3d, 0x3f, 0xc9),
            on_accent: c(0xff, 0xff, 0xff),
            good: c(0x16, 0x7a, 0x4c),
            warn: c(0x8d, 0x4f, 0x00),
            ask: c(0xff, 0xf4, 0xdc),
            bad: c(0xbf, 0x2a, 0x22),
            info: c(0x3d, 0x3f, 0xc9),
            sel: c(0xec, 0xee, 0xfd),
        },
    ],
    // Paper.
    [
        Colors {
            bg: c(0x15, 0x13, 0x0f),
            hover: c(0x1e, 0x1b, 0x16),
            raised: c(0x28, 0x24, 0x1d),
            line: c(0x32, 0x2d, 0x25),
            edge: c(0x8a, 0x82, 0x72),
            text: c(0xf1, 0xec, 0xe2),
            dim: c(0xbd, 0xb5, 0xa6),
            faint: c(0x94, 0x8c, 0x7d),
            accent: c(0xff, 0x6f, 0x52),
            on_accent: c(0x22, 0x0a, 0x04),
            good: c(0x7f, 0xcf, 0x9b),
            warn: c(0xff, 0xbd, 0x5c),
            ask: c(0x2c, 0x22, 0x10),
            bad: c(0xff, 0x83, 0x79),
            info: c(0xa9, 0xc4, 0xff),
            sel: c(0x3a, 0x25, 0x1c),
        },
        Colors {
            bg: c(0xfb, 0xf9, 0xf4),
            hover: c(0xf1, 0xee, 0xe6),
            raised: c(0xe8, 0xe4, 0xda),
            line: c(0xdd, 0xd8, 0xcc),
            edge: c(0x7a, 0x74, 0x66),
            text: c(0x17, 0x14, 0x0f),
            dim: c(0x4f, 0x4a, 0x41),
            faint: c(0x6b, 0x66, 0x5b),
            accent: c(0xc4, 0x32, 0x1a),
            on_accent: c(0xff, 0xff, 0xff),
            good: c(0x1f, 0x73, 0x47),
            warn: c(0x8a, 0x52, 0x00),
            ask: c(0xfb, 0xef, 0xd2),
            bad: c(0xb3, 0x26, 0x1e),
            info: c(0x1d, 0x56, 0xc4),
            sel: c(0xf3, 0xe3, 0xd6),
        },
    ],
];

/// The one in use, for everything that is drawn.
static THEME: AtomicUsize = AtomicUsize::new(0);

/// The colors of a theme, for a sample of it.
pub fn theme_colors(n: usize, light: bool) -> Colors {
    THEMES[n.min(THEMES.len() - 1)][usize::from(light)]
}

fn now(dark: bool) -> Colors {
    theme_colors(THEME.load(Ordering::Relaxed), !dark)
}

pub fn colors_of(v: &egui::Visuals) -> Colors {
    now(v.dark_mode)
}

/// Uses a color theme from now on. Does nothing when it is in use already.
pub fn use_theme(ctx: &egui::Context, n: usize) {
    if THEME.swap(n, Ordering::Relaxed) != n {
        paint(ctx);
    }
}

/// Words on something filled with this color.
pub fn on(fill: Color32) -> Color32 {
    let l = 0.299 * f32::from(fill.r()) + 0.587 * f32::from(fill.g()) + 0.114 * f32::from(fill.b());
    if l > 140.0 { c(0x14, 0x12, 0x08) } else { Color32::WHITE }
}

/// The sizes text has: facts and states, names and controls, titles, and what a page has to say when it says one thing.
pub const SMALL: f32 = 12.0;
pub const BODY: f32 = 13.0;
pub const TITLE: f32 = 17.0;
pub const HUGE: f32 = 25.0;

pub fn colors(ui: &egui::Ui) -> Colors {
    colors_of(ui.visuals())
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn setup(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    f.font_data.insert(
        "inter".into(),
        FontData::from_static(include_bytes!("../../../assets/fonts/Inter-Regular.ttf")).into(),
    );
    f.font_data.insert(
        "inter-bold".into(),
        FontData::from_static(include_bytes!("../../../assets/fonts/Inter-Bold.ttf")).into(),
    );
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
    paint(ctx);
}

fn paint(ctx: &egui::Context) {
    for (theme, k) in [(egui::Theme::Dark, now(true)), (egui::Theme::Light, now(false))] {
        ctx.style_mut_of(theme, |s| {
            use egui::TextStyle::{Body, Button, Heading, Monospace, Small};
            s.text_styles = [
                (Small, font(SMALL)),
                (Body, font(BODY)),
                (Button, font(BODY)),
                (Heading, bold(TITLE)),
                (Monospace, FontId::monospace(SMALL)),
            ]
            .into();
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
            v.panel_fill = k.bg;
            v.window_fill = k.hover;
            v.extreme_bg_color = k.bg;
            v.faint_bg_color = k.hover;
            v.window_stroke = Stroke::new(1.0, k.line);
            v.override_text_color = None;
            v.weak_text_color = Some(k.faint);
            v.hyperlink_color = k.accent;
            v.warn_fg_color = k.warn;
            v.error_fg_color = k.bad;
            v.selection.bg_fill =
                if theme == egui::Theme::Dark { k.accent.gamma_multiply(0.35) } else { k.accent.gamma_multiply(0.22) };
            v.selection.stroke = Stroke::new(1.0, k.text);
            v.window_corner_radius = CornerRadius::same(8);
            v.menu_corner_radius = CornerRadius::same(6);
            v.slider_trailing_fill = true;
            let w = &mut v.widgets;
            for (x, bg, line, fg) in [
                (&mut w.noninteractive, k.bg, k.line, k.text),
                (&mut w.inactive, k.raised, k.edge, k.text),
                (&mut w.hovered, k.line, k.dim, k.text),
                (&mut w.active, k.accent, k.accent, k.on_accent),
                (&mut w.open, k.line, k.dim, k.text),
            ] {
                // What a tick or a slider lies in has to be seen without its tick.
                x.bg_fill = bg;
                x.weak_bg_fill = bg;
                x.bg_stroke = Stroke::new(1.0, line);
                x.fg_stroke = Stroke::new(1.0, fg);
                x.corner_radius = CornerRadius::same(5);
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
    let over = on(col);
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
            let ring = (0..=32)
                .map(|n| (from + n as f32 / 32.0 * turn).to_radians())
                .map(|a| at(0.5 + a.cos() * 0.4, 0.5 + a.sin() * 0.4))
                .collect();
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
                let w = Stroke::new((s / 8.0).max(1.4), over);
                p.add(egui::Shape::line(vec![at(0.22, 0.52), at(0.42, 0.72), at(0.8, 0.3)], w));
            } else {
                p.rect_stroke(b, 3.0, Stroke::new(1.2, col), egui::StrokeKind::Inside);
            }
        }
    }
}

/// The app's own picture has its own colors, whatever the theme.
const RING: Color32 = c(0x57, 0xdb, 0xa8);
const GROUND: Color32 = c(0x0f, 0x11, 0x14);
const FIRST: Color32 = c(0x7f, 0x85, 0x91);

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
    p.add(egui::Shape::line(ring, Stroke::new(s * 0.09, RING)));
    let a = (-55.0_f32).to_radians();
    p.circle_filled(pos2(c.x + a.cos() * s * 0.42, c.y + a.sin() * s * 0.42), s * 0.075, RING);
    let line = |y: f32, w: f32, col: Color32| {
        p.line_segment(
            [pos2(c.x - s * 0.2, c.y + y * s), pos2(c.x - s * 0.2 + w * s, c.y + y * s)],
            Stroke::new(s * 0.09, col),
        );
    };
    line(-0.09, 0.4, FIRST);
    line(0.1, 0.28, RING);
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
            put(&mut rgba, x, y, GROUND, soft(qx.hypot(qy) - r));
            let (ring, w) = (n * 0.29, n * 0.034);
            let ang = py.atan2(px).to_degrees();
            if !(-92.0..=-18.0).contains(&ang) {
                put(&mut rgba, x, y, RING, soft((px.hypot(py) - ring).abs() - w));
            }
            let a = (-55.0_f32).to_radians();
            put(&mut rgba, x, y, RING, soft((px - a.cos() * ring).hypot(py - a.sin() * ring) - n * 0.048));
            for (cy, len, col) in [(-0.06, 0.27, FIRST), (0.07, 0.19, RING)] {
                let x0 = -n * 0.135;
                let dx = px - px.clamp(x0, x0 + len * n);
                put(&mut rgba, x, y, col, soft(dx.hypot(py - cy * n) - n * 0.031));
            }
        }
    }
    egui::IconData { rgba, width: N as u32, height: N as u32 }
}
