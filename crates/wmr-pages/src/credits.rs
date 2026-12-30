//! The license, and everyone whose work is in the program.

use eframe::egui::{self, Align, Button, Layout, RichText, ScrollArea, Ui, vec2};
use wmr_ui::theme::{bold, colors};

use crate::parts::{Cx, card, heading, note, spot, strong};

include!(concat!(env!("OUT_DIR"), "/texts.rs"));

pub fn page(ui: &mut Ui, cx: &mut Cx<'_>) {
    heading(ui, "Credits", "");
    spot(ui, "License", |ui| {
        ui.horizontal(|ui| {
            strong(ui, concat!("WittyMediaRenamer ", env!("CARGO_PKG_VERSION")));
            ui.hyperlink_to("Source code", env!("CARGO_PKG_REPOSITORY"));
            ui.hyperlink_to("AGPL 3.0", "https://www.gnu.org/licenses/agpl-3.0.html");
        });
        note(
            ui,
            "Free software under the GNU Affero General Public License 3.0 or later: use, share and change it, and pass \
             changes on under the same license. It comes without any warranty.",
        );
        note(
            ui,
            "This product uses the TMDB API but is not endorsed or certified by TMDB. Show details also come from TheTVDB \
             and TVmaze. The other sources are on the Accounts page.",
        );
    });
    ui.add_space(4.0);
    let size = ui.available_size();
    if cx.held.text >= TEXTS.len() {
        open(cx, 0);
    }
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(176.0, size.y), Layout::top_down_justified(Align::Min), |ui| {
            ui.set_width(176.0);
            spot(ui, "License texts", |ui| {
                ScrollArea::vertical().id_salt("texts").auto_shrink(false).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for (i, (name, _)) in TEXTS.iter().enumerate() {
                        let b = Button::selectable(cx.held.text == i, (*name, egui::Atom::grow()));
                        if ui
                            .add(b.stroke(egui::Stroke::NONE).corner_radius(8).min_size(vec2(0.0, 28.0)).truncate())
                            .clicked()
                        {
                            open(cx, i);
                        }
                    }
                });
            });
        });
        ui.vertical(|ui| {
            card(ui, |ui| {
                let h = size.y - 30.0;
                ui.set_height(h);
                let Some((name, text)) = TEXTS.get(cx.held.text) else { return };
                if *name == "Credits" {
                    ScrollArea::vertical().id_salt(name).auto_shrink(false).show(ui, |ui| markdown(ui, text));
                    return;
                }
                let row = ui.text_style_height(&egui::TextStyle::Monospace);
                ui.spacing_mut().item_spacing.y = 1.0;
                let lines = &cx.held.lines;
                ScrollArea::both().id_salt(name).auto_shrink(false).show_rows(ui, row, lines.len(), |ui, r| {
                    for l in &lines[r] {
                        ui.add(egui::Label::new(RichText::new(*l).monospace()).extend());
                    }
                });
            });
        });
    });
}

fn open(cx: &mut Cx<'_>, i: usize) {
    cx.held.text = i;
    cx.held.lines = TEXTS.get(i).map(|t| t.1.lines().collect()).unwrap_or_default();
}

/// Headings, lists and links: what the credits use.
fn markdown(ui: &mut Ui, text: &str) {
    let k = colors(ui);
    ui.spacing_mut().interact_size.y = 15.0;
    let mut para = String::new();
    let flush = |ui: &mut Ui, para: &mut String| {
        if !para.is_empty() {
            line(ui, para);
            para.clear();
        }
    };
    for l in text.lines() {
        let t = l.trim();
        let head = t.trim_start_matches('#');
        if head.len() < t.len() && head.starts_with(' ') {
            flush(ui, &mut para);
            ui.add_space(6.0);
            let big = t.len() - head.len() == 1;
            ui.label(RichText::new(head.trim()).font(bold(if big { 15.0 } else { 13.0 })).color(k.text));
        } else if t.is_empty() {
            flush(ui, &mut para);
        } else if let Some(row) = t.strip_prefix('|') {
            flush(ui, &mut para);
            let cells: Vec<&str> = row.trim_end_matches('|').split('|').map(str::trim).collect();
            // Not the line under a table's head, or an empty head.
            if cells.iter().any(|c| c.chars().any(char::is_alphanumeric)) {
                let w = (ui.available_width() / cells.len() as f32 - 6.0).max(80.0);
                ui.horizontal_top(|ui| {
                    for c in cells {
                        ui.vertical(|ui| {
                            ui.set_width(w);
                            line(ui, c);
                        });
                    }
                });
            }
        } else {
            if t.starts_with("- ") || t.starts_with("* ") {
                flush(ui, &mut para);
            }
            if !para.is_empty() {
                para.push(' ');
            }
            para.push_str(t);
        }
    }
    flush(ui, &mut para);
}

/// Pieces of text, each with its address when it is a link.
pub fn pieces(t: &str) -> Vec<(String, Option<String>)> {
    let mut out: Vec<(String, Option<String>)> = Vec::new();
    let mut rest = t;
    while !rest.is_empty() {
        let link = rest.find('[').and_then(|a| {
            let b = a + rest[a..].find("](")?;
            let c = b + rest[b..].find(')')?;
            Some((a, rest[a + 1..b].to_owned(), rest[b + 2..c].to_owned(), c + 1))
        });
        let (plain, next) = link.as_ref().map_or((rest, rest.len()), |l| (&rest[..l.0], l.3));
        // Bare addresses are links too.
        for w in plain.split_inclusive(' ') {
            let bare = w.trim().trim_matches(['<', '>', ',', '(', ')']).trim_end_matches('.');
            if bare.starts_with("https://") {
                out.push((w.replace(['<', '>'], ""), Some(bare.to_owned())));
            } else if let Some((s, None)) = out.last_mut() {
                s.push_str(w);
            } else {
                out.push((w.to_owned(), None));
            }
        }
        if let Some((_, label, url, _)) = link {
            out.push((label, Some(url).filter(|u| u.starts_with("https://"))));
        }
        rest = &rest[next..];
    }
    for (s, _) in &mut out {
        *s = s.replace("**", "").replace('`', "");
    }
    out
}

fn line(ui: &mut Ui, t: &str) {
    let (t, item) = match t.strip_prefix("- ").or(t.strip_prefix("* ")) {
        Some(t) => (t, true),
        None => (t, false),
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
        if item {
            ui.label("•  ");
        }
        for (s, url) in pieces(t) {
            match url {
                Some(u) => ui.hyperlink_to(s, u),
                None => ui.label(s),
            };
        }
    });
}
