//! Pauses between files, by where they are.

use std::time::Duration;

use eframe::egui::{Color32, ComboBox, DragValue, Frame, RichText, Ui};
use wmr_core::pace::{Choice, Pace, Place};
use wmr_ui::theme::{Icon, colors};
use wmr_ui::widgets::{icon_button, named};

use crate::parts::{Cx, card, cell, heading, note, pick_and, section, spot};

/// `about 1 min 20 s`
pub fn say(d: Duration) -> String {
    let s = (d.as_millis() as u64 + 500) / 1000;
    match s {
        0 if d.is_zero() => "none".into(),
        0 => "under 1 s".into(),
        1..60 => format!("about {s} s"),
        60..3600 if s.is_multiple_of(60) => format!("about {} min", s / 60),
        60..3600 => format!("about {} min {} s", s / 60, s % 60),
        _ => format!("about {} h {} min", s / 3600, s % 3600 / 60),
    }
}

pub fn page(ui: &mut Ui, cx: &mut Cx<'_>) {
    heading(
        ui,
        "Pauses between files",
        "A short wait after each file, and a rest now and then, keep a slow disk or a small server from falling behind.",
    );
    spot(ui, "Pauses between files", |ui| card(ui, |ui| choice(ui, cx)));
    section(ui, "By place");
    spot(ui, "Pauses by place", |ui| card(ui, |ui| table(ui, cx)));
}

fn choice(ui: &mut Ui, cx: &mut Cx<'_>) {
    let mut kind = match cx.st.pace {
        Choice::Auto => 0,
        Choice::Off => 1,
        Choice::As(_) => 2,
    };
    let all = [
        (0, "Automatic", "By the kind of drive or server each file is on"),
        (1, "Off", "Never wait"),
        (2, "Always as for", "As if every file were on one kind of place"),
    ];
    let was = cx.st.pace;
    let hit = pick_and(ui, "Pause", &mut kind, &all, |ui, _| {
        if let Choice::As(p) = &mut cx.st.pace {
            let r = ComboBox::from_id_salt("as").width(170.0).selected_text(p.label()).show_ui(ui, |ui| {
                for o in Place::ALL {
                    ui.selectable_value(p, o, o.label());
                }
            });
            named(&r.response, "Kind of place");
        }
    });
    if hit {
        cx.st.pace = [Choice::Auto, Choice::Off, Choice::As(Place::Hdd)][kind];
    }
    if was != cx.st.pace {
        cx.changed();
    }
    let t = match cx.st.pace {
        Choice::Auto => "Each file's drive or server is recognized, and its row below is used.".into(),
        Choice::Off => "No waiting at all. The rows below aren't used.".into(),
        Choice::As(p) => format!("1,000 files: {} of waiting, wherever they are.", say(Pace::of(cx.st, p).total(1000))),
    };
    note(ui, &t);
}

fn table(ui: &mut Ui, cx: &mut Cx<'_>) {
    let k = colors(ui);
    // Wide enough to fill the page, but not so wide that a row is hard to follow.
    let all = ui.available_width().min(1100.0) - 16.0;
    let first = 172.0;
    let w = (all - first - 24.0 - 5.0 * 6.0) / 4.0;
    let edge = eframe::egui::Margin::symmetric(8, 1);
    Frame::new().inner_margin(edge).show(ui, |ui| {
        ui.horizontal(|ui| {
            for (i, t) in
                ["Place", "Wait after a file", "Rest after", "Rest for", "1,000 files"].into_iter().enumerate()
            {
                cell(ui, if i == 0 { first } else { w }, |ui| ui.label(RichText::new(t).size(12.0).color(k.faint)));
            }
        });
    });
    ui.spacing_mut().item_spacing.y = 0.0;
    let on = cx.st.pace != Choice::Off;
    for (i, p) in Place::ALL.into_iter().enumerate() {
        let used = cx.st.pace == Choice::As(p);
        let was = Pace::of(cx.st, p);
        let mut now = was;
        let fill = if used {
            k.accent.gamma_multiply(0.16)
        } else if i % 2 == 0 {
            k.line.gamma_multiply(0.45)
        } else {
            Color32::TRANSPARENT
        };
        Frame::new().fill(fill).corner_radius(4).inner_margin(edge).show(ui, |ui| {
            ui.set_width(all);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(on, |ui| {
                    cell(ui, first, |ui| ui.label(p.label()));
                    cell(ui, w, |ui| {
                        let r = ui.add(DragValue::new(&mut now.between).range(0..=60_000).suffix(" ms"));
                        named(&r, &format!("{}: wait after a file, in milliseconds", p.label()));
                    });
                    cell(ui, w, |ui| {
                        let every = DragValue::new(&mut now.every)
                            .range(0..=100_000)
                            .custom_formatter(|n, _| if n == 0.0 { "never".into() } else { format!("{n} files") });
                        let every = every.custom_parser(|s| {
                            let d: String = s.chars().filter(char::is_ascii_digit).collect();
                            if s.trim() == "never" { Some(0.0) } else { d.parse().ok() }
                        });
                        let r = ui.add(every).on_hover_text("0 for never");
                        named(&r, &format!("{}: files before a rest", p.label()));
                    });
                    cell(ui, w, |ui| {
                        let mut s = f64::from(now.rest) / 1000.0;
                        let d = DragValue::new(&mut s).range(0.0..=600.0).speed(0.05).max_decimals(2).suffix(" s");
                        let r = ui.add_enabled(now.every > 0, d);
                        named(&r, &format!("{}: length of a rest, in seconds", p.label()));
                        if r.changed() {
                            now.rest = (s * 1000.0).round() as u32;
                        }
                    });
                    cell(ui, w, |ui| ui.label(RichText::new(say(now.total(1000))).color(k.dim)));
                    if was != p.preset()
                        && icon_button(ui, Icon::Back, &format!("{}: back to the preset", p.label())).clicked()
                    {
                        now = p.preset();
                    }
                });
            });
        });
        if now != was {
            if now == p.preset() {
                cx.st.paces.remove(&p)
            } else {
                cx.st.paces.insert(p, now)
            };
            cx.changed();
        }
    }
    ui.add_space(6.0);
    if !cx.st.paces.is_empty() && ui.button("All back to the presets").clicked() {
        cx.st.paces.clear();
        cx.changed();
    }
}
