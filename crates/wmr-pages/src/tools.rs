//! FFmpeg, ffprobe and HandBrake, and FFmpeg's nonfree parts.

use std::path::Path;

use eframe::egui::{Button, RichText, Ui, vec2};
use wmr_ui::theme::{bold, colors};
use wmr_ui::widgets::{callout, cut, named};

use crate::Ask;
use crate::parts::{Cx, at_right, card, cell, dense, heading, note, section, spot, strong, tag};

const GUIDES: [(&str, &str, &str); 3] = [
    ("Mac", "homebrew-ffmpeg", "https://github.com/homebrew-ffmpeg/homebrew-ffmpeg"),
    ("Windows", "media-autobuild_suite", "https://github.com/m-ab-s/media-autobuild_suite"),
    ("Linux and others", "FFmpeg's compilation guide", "https://trac.ffmpeg.org/wiki/CompilationGuide"),
];

pub fn page(ui: &mut Ui, cx: &mut Cx<'_>) {
    heading(ui, "Tools", "The programs that convert, read and play your videos. They are found by themselves.");
    programs(ui, cx);
    nonfree(ui, cx);
}

fn programs(ui: &mut Ui, cx: &mut Cx<'_>) {
    cx.look();
    one(ui, cx, "ffmpeg", "FFmpeg", "Converts, and writes details into videos and music.");
    one(ui, cx, "ffprobe", "ffprobe", "Reads the length, quality and tracks. Comes with FFmpeg.");
    one(
        ui,
        cx,
        "HandBrakeCLI",
        "HandBrake",
        "Converts with HandBrake's presets. Needs its command-line program, HandBrakeCLI.",
    );
    let k = colors(ui);
    spot(ui, "VLC", |ui| {
        card(ui, |ui| {
            let there = cx.held.tools.get("VLC");
            ui.horizontal(|ui| {
                strong(ui, "VLC");
                match there {
                    None => tag(ui, "Looking…", k.faint),
                    Some(None) => tag(ui, "Not found", k.bad),
                    Some(Some(t)) if t.bundled => tag(ui, "Included", k.good),
                    Some(Some(_)) => tag(ui, "Installed", k.good),
                };
            });
            note(ui, "Plays videos inside this window, with their subtitles.");
            if let Some(None) = there {
                note(
                    ui,
                    "Install VLC the usual way from its own site, then start this app again. On Linux, take it from your system's software store.",
                );
                ui.hyperlink_to("Get VLC from videolan.org", "https://www.videolan.org/vlc/");
            }
        });
    });
    if ui.button("Look again").clicked() {
        cx.asks.push(Ask::CheckTools);
    }
}

fn slot<'a>(cx: &'a mut Cx<'_>, name: &str) -> &'a mut String {
    match name {
        "ffmpeg" => &mut cx.st.ffmpeg,
        "ffprobe" => &mut cx.st.ffprobe,
        _ => &mut cx.st.handbrake,
    }
}

fn set(cx: &mut Cx<'_>, name: &str, path: String) {
    *slot(cx, name) = path;
    cx.changed();
    cx.asks.push(Ask::CheckTools);
}

fn choose(cx: &mut Cx<'_>, name: &str) {
    let mut d = rfd::FileDialog::new().set_title(format!("Choose {name}"));
    if let Some(dir) = Path::new(slot(cx, name).trim()).parent().filter(|p| !p.as_os_str().is_empty()) {
        d = d.set_directory(dir);
    }
    if let Some(p) = d.pick_file() {
        set(cx, name, p.to_string_lossy().into_owned());
    }
}

fn one(ui: &mut Ui, cx: &mut Cx<'_>, name: &'static str, label: &str, what: &str) {
    let k = colors(ui);
    let chosen = slot(cx, name).trim().to_owned();
    let (mut pick, mut auto) = (false, false);
    spot(ui, label, |ui| {
        card(ui, |ui| {
            let tool = cx.held.tools.get(name);
            ui.horizontal(|ui| {
                strong(ui, label);
                match tool {
                    None => tag(ui, "Looking…", k.faint),
                    Some(None) => tag(ui, "Not found", k.bad),
                    Some(Some(t)) if !chosen.is_empty() && t.path == Path::new(&chosen) => {
                        tag(ui, "Chosen by you", k.info)
                    }
                    Some(Some(t)) if t.bundled => tag(ui, "Included", k.good),
                    Some(Some(_)) => tag(ui, "Installed", k.good),
                };
                at_right(ui, |ui| {
                    let b = ui.button("Choose…");
                    named(&b, &format!("Choose {label}"));
                    pick = b.clicked();
                    if !chosen.is_empty() {
                        let b = ui.button("Automatic").on_hover_text("Use the included one, or one that is installed");
                        named(&b, &format!("Find {label} automatically"));
                        auto = b.clicked();
                    }
                });
            });
            note(ui, what);
            if let Some(Some(t)) = tool {
                let p = t.path.display().to_string();
                let v = if t.version.is_empty() { "It didn't say its version" } else { &t.version };
                cut(ui, v);
                cut(ui, RichText::new(&p).monospace().color(k.dim)).on_hover_text(&p);
                if !chosen.is_empty() && t.path != Path::new(&chosen) {
                    ui.label(
                        RichText::new(format!("{chosen} isn't there, so this one is used.")).size(12.0).color(k.warn),
                    );
                }
            }
        });
    });
    if pick {
        choose(cx, name);
    } else if auto {
        set(cx, name, String::new());
    }
}

pub fn nonfree(ui: &mut Ui, cx: &mut Cx<'_>) {
    cx.look();
    let k = colors(ui);
    spot(ui, "Nonfree parts", |ui| {
        section(ui, "FFmpeg's nonfree parts");
        let there = matches!(cx.held.tools.get("ffmpeg"), Some(Some(_)));
        let (c, t) = match &cx.held.parts {
            None => (k.faint, "Looking at the FFmpeg in use…"),
            Some(_) if !there => (k.bad, "No FFmpeg was found."),
            Some(p) if p.nonfree && p.fdk_aac => (
                k.warn,
                "The FFmpeg in use has nonfree parts, with the FDK AAC encoder. Use it yourself, but don't pass it on.",
            ),
            Some(p) if p.nonfree => {
                (k.warn, "The FFmpeg in use has nonfree parts. Use it yourself, but don't pass it on.")
            }
            Some(p) if p.fdk_aac => (k.good, "The FFmpeg in use has the FDK AAC encoder."),
            Some(_) => (k.good, "The FFmpeg in use has no nonfree parts. Everything here works with it."),
        };
        callout(ui, c, |ui| {
            ui.label(t);
        });
        ui.add_space(4.0);
        card(ui, |ui| {
            for (head, text) in [
                ("What they are", "Mainly the Fraunhofer FDK AAC encoder, which makes AAC sound."),
                (
                    "Why they aren't included",
                    "Their license and FFmpeg's (the GPL) ask for things that can't both be kept. Anyone may build such an \
                 FFmpeg for themselves, but nobody may hand it out, so there is no download to offer.",
                ),
                ("What you gain", "Better AAC at low bitrates, and HE-AAC for very small files."),
                ("What you lose", "You build and update it yourself, and may not share it."),
            ] {
                ui.horizontal_top(|ui| {
                    ui.scope(|ui| {
                        ui.spacing_mut().interact_size.y = 14.0;
                        cell(ui, 146.0, |ui| ui.label(RichText::new(head).size(12.0).color(k.text)));
                    });
                    note(ui, text);
                });
            }
        });
        let t = RichText::new("Use a build with nonfree parts").font(bold(14.0));
        let b = Button::selectable(cx.held.guide, t)
            .fill(k.raised)
            .corner_radius(8)
            .min_size(vec2(ui.available_width(), 38.0));
        let hit = ui.add(b).clicked();
        if hit {
            cx.held.guide ^= true;
        }
        if cx.held.guide {
            let r = ui.scope(|ui| guide(ui, cx));
            if hit {
                r.response.scroll_to_me(None);
            }
        }
    });
}

fn guide(ui: &mut Ui, cx: &mut Cx<'_>) {
    card(ui, |ui| {
        ui.label("1.  Build it with a guide for your system. Turn on nonfree parts and libfdk-aac.");
        dense(ui, |ui| {
            for (os, name, url) in GUIDES {
                ui.horizontal(|ui| {
                    ui.add_space(18.0);
                    cell(ui, 110.0, |ui| note(ui, os));
                    ui.hyperlink_to(name, url).on_hover_text(url);
                });
            }
        });
        ui.horizontal(|ui| {
            ui.label("2.  Choose the ffmpeg program you built.");
            let b = ui.button("Choose…");
            named(&b, "Choose the FFmpeg you built");
            if b.clicked() {
                choose(cx, "ffmpeg");
            }
        });
    });
}
