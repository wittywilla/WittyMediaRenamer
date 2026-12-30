//! Flows: the list of them, and changing one.

use eframe::egui::{self, RichText, Ui};
use wmr_core::convert::{Engine as Program, Preset};
use wmr_flow::facts::Kind;
use wmr_flow::flow::{self, Details, Tool, Wrap};
use wmr_flow::health::Depth;
use wmr_flow::{Do, Flow, When};
use wmr_ui::theme::{Icon, bold, colors};
use wmr_ui::widgets::{callout, edit, icon_button, icon_text, named, note, section, segmented};

use crate::auto::{Auto, Cell, Place, button, cell, checks_only, keep_row};
use crate::bars::files;
use crate::calm;

fn list(l: &[String]) -> String {
    l.join(", ")
}
fn some(l: &[&str]) -> Vec<String> {
    l.iter().map(|s| (*s).to_owned()).collect()
}

/// The questions that can be asked, each as it is at first.
fn questions() -> Vec<When> {
    vec![
        When::Kind { is: Kind::Video },
        When::Codec { any: some(&["hevc", "av1"]) },
        When::Bitrate { over: Some(8.0), under: None },
        When::Size { over: Some(5.0), under: None },
        When::Resolution { from: Some(1080), to: None },
        When::Hdr { is: true },
        When::Length { over: Some(10.0), under: None },
        When::Age { over: Some(30), under: None },
        When::Container { any: some(&["ts", "avi"]) },
        When::SoundCodec { any: some(&["dts"]) },
        When::Channels { over: 2 },
        When::SoundLanguage { any: some(&["en"]) },
        When::SubtitleLanguage { any: some(&["en"]) },
        When::Folder { is: String::new() },
        When::Name { has: String::new() },
    ]
}

fn asks(w: &When) -> &'static str {
    match w {
        When::Folder { .. } => "Folder",
        When::Kind { .. } => "Kind",
        When::Codec { .. } => "Codec",
        When::SoundCodec { .. } => "Sound codec",
        When::Resolution { .. } => "Lines",
        When::Bitrate { .. } => "Bitrate",
        When::Hdr { .. } => "HDR",
        When::Size { .. } => "Size",
        When::Age { .. } => "Age",
        When::Length { .. } => "Length",
        When::Container { .. } => "Container",
        When::SoundLanguage { .. } => "Sound language",
        When::SubtitleLanguage { .. } => "Subtitle language",
        When::Channels { .. } => "Channels",
        When::Name { .. } => "Name",
        When::Not { .. } => "Not",
        When::AnyOf { .. } => "Any of these",
    }
}

fn between<T: std::fmt::Display>(a: &Option<T>, b: &Option<T>, unit: &str) -> String {
    match (a, b) {
        (Some(a), Some(b)) => format!("from {a} to {b}{unit}"),
        (Some(a), None) => format!("over {a}{unit}"),
        (None, Some(b)) => format!("under {b}{unit}"),
        (None, None) => "any".into(),
    }
}

/// A question in a few words.
pub fn said(w: &When) -> String {
    match w {
        When::Folder { is } => format!("in {is}"),
        When::Kind { is } => match is { Kind::Video => "video", Kind::Sound => "sound", Kind::Other => "other files" }.into(),
        When::Codec { any } => any.iter().map(|c| wmr_flow::facts::codec_name(c)).collect::<Vec<_>>().join(" or "),
        When::SoundCodec { any } => format!("sound in {}", any.iter().map(|c| wmr_flow::facts::codec_name(c)).collect::<Vec<_>>().join(" or ")),
        When::Resolution { from: Some(a), to: None } => format!("{a} lines or more"),
        When::Resolution { from: None, to: Some(b) } => format!("{b} lines or less"),
        When::Resolution { from, to } => format!("lines {}", between(from, to, "")),
        When::Bitrate { over, under } => between(over, under, " Mbit/s"),
        When::Hdr { is } => if *is { "HDR" } else { "no HDR" }.into(),
        When::Size { over, under } => between(over, under, " GB"),
        When::Age { over, under } => format!("changed {} ago", between(over, under, " days")),
        When::Length { over, under } => between(over, under, " min"),
        When::Container { any } => any.iter().map(|c| c.to_uppercase()).collect::<Vec<_>>().join(" or "),
        When::SoundLanguage { any } => format!("sound in {}", any.join(" or ")),
        When::SubtitleLanguage { any } => format!("subtitles in {}", any.join(" or ")),
        When::Channels { over } => format!("more than {over} channels"),
        When::Name { has } => format!("“{has}” in the name"),
        When::Not { what } => format!("not {}", said(what)),
        When::AnyOf { of } => of.iter().map(said).collect::<Vec<_>>().join(", or "),
    }
}

fn things() -> Vec<Do> {
    vec![
        Do::Convert { preset: "HEVC, balanced".into(), with: Tool::Ffmpeg },
        Do::Container { to: Wrap::Mkv },
        Do::KeepSound { languages: some(&["en"]), unknown: true },
        Do::DropSound { languages: some(&["en"]) },
        Do::OrderSound { languages: some(&["en"]) },
        Do::AddStereo { kbps: 192 },
        Do::KeepSubtitles { languages: some(&["en"]), unknown: true },
        Do::DropSubtitles { languages: some(&["en"]) },
        Do::OrderSubtitles { languages: some(&["en"]) },
        Do::TakeSubtitlesOut { languages: Vec::new() },
        Do::WriteDetails { how: Details::Witty },
        Do::CheckHealth { depth: Depth::Full },
        Do::OwnOptions { options: some(&["-c:v", "libx265", "-crf", "22"]), to: Wrap::Mkv },
    ]
}

fn does(d: &Do) -> &'static str {
    match d {
        Do::Convert { .. } => "Convert",
        Do::KeepSound { .. } => "Keep only sound in",
        Do::DropSound { .. } => "Leave out sound in",
        Do::KeepSubtitles { .. } => "Keep only subtitles in",
        Do::DropSubtitles { .. } => "Leave out subtitles in",
        Do::OrderSound { .. } => "Put sound first in",
        Do::OrderSubtitles { .. } => "Put subtitles first in",
        Do::AddStereo { .. } => "Add a stereo track",
        Do::TakeSubtitlesOut { .. } => "Take subtitles out",
        Do::Container { .. } => "Change the container",
        Do::WriteDetails { .. } => "Write details",
        Do::CheckHealth { .. } => "Look for damage",
        Do::OwnOptions { .. } => "FFmpeg options",
    }
}

fn act(d: &Do) -> String {
    match d {
        Do::Convert { preset, .. } => preset.clone(),
        Do::KeepSound { languages, .. } | Do::DropSound { languages } | Do::KeepSubtitles { languages, .. } | Do::DropSubtitles { languages } | Do::OrderSound { languages } | Do::OrderSubtitles { languages } => {
            format!("{} {}", does(d), list(languages))
        }
        Do::Container { to } => format!("To {}", to.ext().to_uppercase()),
        _ => does(d).into(),
    }
}

fn kept(f: &Flow) -> String {
    match (f.makes_file(), f.keep.smaller_by) {
        (false, _) => "–".into(),
        (_, Some(p)) => format!("{p}% smaller"),
        _ if f.keep.not_larger => "Not larger".into(),
        _ if f.keep.same_length => "Same length".into(),
        _ => "Always".into(),
    }
}

/// Words with commas between them. What is typed stays as it is until the next field.
fn words(ui: &mut Ui, name: &str, hint: &str, all: &mut Vec<String>, sign: char, width: f32) {
    let id = ui.make_persistent_id(name);
    let typed: Option<String> = ui.data(|d| d.get_temp(id));
    let join = if sign == ',' { ", " } else { " " };
    let mut s = typed.unwrap_or_else(|| all.join(join));
    let r = ui.add(edit(&mut s).hint_text(hint).desired_width(width));
    named(&r, name);
    if r.changed() {
        *all = s.split([sign, '\n']).map(str::trim).filter(|x| !x.is_empty()).map(str::to_owned).collect();
    }
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, s));
    } else {
        ui.data_mut(|d| d.remove::<String>(id));
    }
}

/// From and to, each of which can be left out.
fn range<T: egui::emath::Numeric>(ui: &mut Ui, names: [&str; 2], a: &mut Option<T>, b: &mut Option<T>, first: T, unit: &str) {
    for (v, name) in [(a, names[0]), (b, names[1])] {
        let mut on = v.is_some();
        // Not letter under letter at the end of a row.
        if ui.max_rect().right() - ui.cursor().left() < 90.0 {
            ui.end_row();
        }
        if wmr_ui::widgets::check(ui, &mut on, name).changed() {
            *v = on.then_some(first);
        }
        if let Some(n) = v {
            let r = ui.add(egui::DragValue::new(n).clamp_existing_to_range(false).range(0.0..=1_000_000.0).suffix(unit));
            named(&r, name);
        }
    }
}

/// How wide something can be in this row, or in the next one when little is left here.
fn rest(ui: &Ui) -> f32 {
    let all = ui.max_rect();
    let here = all.right() - ui.cursor().left() - 6.0;
    if here > 96.0 { here - 6.0 } else { all.width() - 12.0 }
}

fn question(ui: &mut Ui, w: &mut When) {
    let rest = rest(ui);
    match w {
        When::Folder { is } => drop(ui.add(edit(is).hint_text("Kids, or a whole path").desired_width(rest)).on_hover_text("The name of a folder on the way, or a whole path")),
        When::Name { has } => drop(ui.add(edit(has).hint_text("A part, * for anything").desired_width(rest))),
        When::Kind { is } => drop(segmented(ui, is, &[(Kind::Video, "Video", ""), (Kind::Sound, "Sound", "")])),
        When::Hdr { is } => drop(segmented(ui, is, &[(true, "Yes", ""), (false, "No", "")])),
        When::Codec { any } => words(ui, "Codecs", "hevc, av1", any, ',', rest),
        When::SoundCodec { any } => words(ui, "Sound codecs", "dts, flac", any, ',', rest),
        When::Container { any } => words(ui, "Containers", "ts, avi", any, ',', rest),
        When::SoundLanguage { any } => words(ui, "Languages of the sound", "en, fr", any, ',', rest),
        When::SubtitleLanguage { any } => words(ui, "Languages of subtitles", "en, fr", any, ',', rest),
        When::Resolution { from, to } => range(ui, ["from", "to"], from, to, 1080, ""),
        When::Bitrate { over, under } => range(ui, ["over", "under"], over, under, 8.0, " Mbit/s"),
        When::Size { over, under } => range(ui, ["over", "under"], over, under, 5.0, " GB"),
        When::Age { over, under } => range(ui, ["over", "under"], over, under, 30, " days"),
        When::Length { over, under } => range(ui, ["over", "under"], over, under, 10.0, " min"),
        When::Channels { over } => {
            ui.label("more than");
            let r = ui.add(egui::DragValue::new(over).clamp_existing_to_range(false).range(1..=16));
            named(&r, "Channels");
        }
        When::Not { .. } | When::AnyOf { .. } => {
            let s = said(w);
            wmr_ui::widgets::cut(ui, &s).on_hover_text(&s);
        }
    }
}

fn wrap(ui: &mut Ui, to: &mut Wrap) {
    segmented(ui, to, &[(Wrap::Mkv, "MKV", ""), (Wrap::Mp4, "MP4", "")]);
}

fn thing(ui: &mut Ui, d: &mut Do, presets: &[Preset]) {
    let rest = rest(ui);
    match d {
        Do::Convert { preset, with } => {
            let r = egui::ComboBox::from_id_salt("preset").width(rest).truncate().selected_text(preset.as_str()).show_ui(ui, |ui| {
                for p in presets {
                    let tool = if p.engine == Program::FFmpeg { Tool::Ffmpeg } else { Tool::Handbrake };
                    if ui.selectable_label(*preset == p.name && *with == tool, &p.name).on_hover_text(&p.about).clicked() {
                        (*preset, *with) = (p.name.clone(), tool);
                    }
                }
            });
            named(&r.response, "Preset");
        }
        Do::KeepSound { languages, unknown } | Do::KeepSubtitles { languages, unknown } => {
            words(ui, "Languages to keep", "en, fr", languages, ',', (rest - 112.0).max(60.0));
            wmr_ui::widgets::check(ui, unknown, "Unknown too").on_hover_text("Tracks that don't say their language stay as well");
        }
        Do::DropSound { languages } | Do::DropSubtitles { languages } | Do::OrderSound { languages } | Do::OrderSubtitles { languages } => words(ui, "Languages", "en, fr", languages, ',', rest),
        Do::TakeSubtitlesOut { languages } => words(ui, "Languages to take out", "All", languages, ',', rest),
        Do::AddStereo { kbps } => {
            let r = ui.add(egui::DragValue::new(kbps).clamp_existing_to_range(false).range(48..=512).suffix(" kbit/s"));
            named(&r, "Bitrate of the stereo track");
        }
        Do::Container { to } => wrap(ui, to),
        Do::WriteDetails { how } => drop(segmented(ui, how, &[(Details::Witty, "Witty", "One .wittyinfo file"), (Details::Standard, "Standard", "NFO and pictures"), (Details::Both, "Both", "")])),
        Do::CheckHealth { depth } => drop(segmented(ui, depth, &[(Depth::Quick, "Quickly", "Start, end, tracks and a few places"), (Depth::Full, "All of it", "Plays it through without showing it")])),
        Do::OwnOptions { options, to } => {
            words(ui, "Options for FFmpeg", "-c:v libx265 -crf 22", options, ' ', (rest - 112.0).max(60.0));
            wrap(ui, to);
        }
    }
}

/// A box with one thing in it, its name at the top and a way to take it off.
fn part(ui: &mut Ui, n: usize, gone: &mut Option<usize>, what: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icon_button(ui, Icon::Cross, &format!("Remove: {what}")).clicked() {
                *gone = Some(n);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true), add);
        });
    });
}

/// What a recipe does, in the middle of a sentence about videos.
fn does_it(f: &Flow) -> String {
    match f.id.as_str() {
        "ready-smaller" => "huge ones are made smaller".into(),
        "ready-old" => "old formats are made new".into(),
        "ready-container" => "recordings become MKV".into(),
        "ready-languages" => "languages you don't need are left out".into(),
        "ready-stereo" => "clear sound for small speakers is added".into(),
        "ready-everywhere" => "a copy that plays everywhere is made".into(),
        _ if checks_only(f) => "they are checked for damage".into(),
        _ => format!("“{}” is applied", f.name),
    }
}

fn joined(v: &[String]) -> String {
    match v {
        [] => String::new(),
        [a] => a.clone(),
        [a @ .., b] => format!("{} and {b}", a.join(", ")),
    }
}

/// What a card was asked: to switch, to change, or to show more.
enum Hit {
    Switch,
    Edit,
}

impl Auto {
    /// The one of the person's own that a ready-made one became.
    fn mine(&self, r: &Flow) -> Option<&Flow> {
        self.seen.flows.iter().find(|f| f.id == r.id || (f.when == r.when && f.act == r.act))
    }

    /// Everything that will happen, in plain sentences.
    pub fn plan(&self) -> String {
        let on: Vec<&Flow> = self.seen.flows.iter().filter(|f| f.on).collect();
        if on.is_empty() && !self.seen.names_on {
            return "Turn on what you want done, then choose the folders it looks after. Everything else is left alone.".into();
        }
        let dirs: Vec<_> = self.seen.folders.iter().filter(|f| f.on).collect();
        if dirs.is_empty() {
            return "Choose the folder where your new videos arrive. Nothing happens before that.".into();
        }
        let places = match &dirs[..] {
            [a] => format!("“{}”", wmr_flow::facts::name_of(&a.path)),
            many => format!("{} folders", many.len()),
        };
        let mut s = String::new();
        if self.seen.names_on {
            s += &format!("New files in {places} get proper names. ");
        }
        if !on.is_empty() {
            s += &format!("Every video in {places}, also those there now: {}. ", joined(&on.iter().map(|f| does_it(f)).collect::<Vec<_>>()));
        }
        if on.iter().any(|f| f.makes_file()) {
            use wmr_flow::Output::{Beside, Into, Replace};
            let first = &dirs[0].output;
            s += match first {
                _ if dirs.iter().any(|d| d.output != *first) => "Where the new ones go is set for each folder.",
                Beside => "The new one goes beside the old one, which stays.",
                Into { .. } => "The new ones go to another folder. The old ones stay.",
                Replace { .. } => "The new one takes the old one's place, and the old one is kept for some days.",
            };
        }
        s.trim().to_owned()
    }

    pub fn recipes(&mut self, ui: &mut Ui) {
        let (_, state, _) = self.state();
        let plan = self.plan();
        let off = !self.recipe_on() && !self.seen.names_on;
        calm::page(ui, "auto-recipes", |ui| {
            calm::heading(ui, if off { "Let it work by itself" } else { &state }, &plan);
            if !off || self.paused() {
                ui.horizontal(|ui| self.levers(ui, true));
                ui.add_space(20.0);
            }
            let ready = flow::ready();
            let (first, rest) = ready.split_at(2);
            calm::sheet(ui, |ui| {
                self.names_card(ui);
                for f in first {
                    calm::between(ui);
                    self.ready_card(ui, f);
                }
                // A person's own, and the rarer ready-made ones that are in use.
                let shown: Vec<Flow> = self.seen.flows.iter().filter(|f| !first.iter().any(|r| self.mine(r).is_some_and(|m| m.id == f.id))).filter(|f| f.on || !ready.iter().any(|r| r.id == f.id)).cloned().collect();
                for f in &shown {
                    calm::between(ui);
                    self.own_card(ui, f);
                }
                if self.more {
                    for f in rest.iter().filter(|r| !self.mine(r).is_some_and(|m| shown.iter().any(|s| s.id == m.id))).collect::<Vec<_>>() {
                        calm::between(ui);
                        self.ready_card(ui, f);
                    }
                }
            });
            ui.add_space(12.0);
            ui.horizontal_wrapped(|ui| {
                if button(ui, true, if self.more { "Fewer recipes" } else { "More recipes" }).clicked() {
                    self.more = !self.more;
                }
                if button(ui, true, "Advanced").on_hover_text("Make your own recipes, change their order, import and export them").clicked() {
                    self.go(Place::Flows);
                }
            });
            if !self.seen.folders.is_empty() {
                ui.add_space(26.0);
                self.where_to(ui);
            }
        });
    }

    fn where_to(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Folders it looks after").font(bold(18.0)));
        ui.add_space(8.0);
        let mut to = None;
        calm::sheet(ui, |ui| {
            for (n, f) in self.seen.folders.iter().enumerate() {
                if n > 0 {
                    calm::between(ui);
                }
                let name = wmr_flow::facts::name_of(&f.path);
                let about = format!("{}{}", if f.on { "" } else { "Off. " }, f.path.display());
                if calm::way(ui, Icon::Dir, &name, &about).on_hover_text("Change what happens in this folder").clicked() {
                    to = Some(f.id.clone());
                }
            }
        });
        if let Some(id) = to {
            self.go(Place::Folders);
            self.choose(id);
        }
        ui.add_space(12.0);
        if button(ui, true, "Add another folder…").clicked() {
            self.ask_watch();
        }
    }

    /// A row: what it does, whether it is on, and the way to change it.
    fn card(ui: &mut Ui, name: &str, about: &str, on: bool, more: impl FnOnce(&mut Ui)) -> Option<Hit> {
        let k = colors(ui);
        let mut hit = None;
        ui.add_space(12.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            if calm::switch(ui, on, name).on_hover_text(if on { "On" } else { "Off" }).clicked() {
                hit = Some(Hit::Switch);
            }
            ui.vertical(|ui| {
                ui.set_width(ui.available_width() - 74.0);
                ui.label(RichText::new(name).font(bold(16.0)));
                ui.add_space(2.0);
                ui.add(egui::Label::new(RichText::new(about).size(13.5).color(k.dim)).wrap());
                more(ui);
            });
        });
        ui.add_space(12.0);
        hit
    }

    fn with_edit(ui: &mut Ui, name: &str, about: &str, on: bool) -> Option<Hit> {
        let top = ui.cursor().top();
        let right = ui.max_rect().right();
        let mut hit = Self::card(ui, name, about, on, |_| {});
        let r = egui::Rect::from_min_size(egui::pos2(right - 58.0, top + 12.0), egui::vec2(58.0, 28.0));
        // Drawn over the row, which has its height already.
        let b = ui.new_child(egui::UiBuilder::new().id_salt(("edit", name)).max_rect(r)).add_sized(r.size(), egui::Button::new("Edit"));
        named(&b, &format!("Edit {name}"));
        if b.clicked() {
            hit = Some(Hit::Edit);
        }
        hit
    }

    fn own_card(&mut self, ui: &mut Ui, f: &Flow) {
        let about = if f.about.is_empty() {
            let when = if f.when.is_empty() { "Every file".into() } else { f.when.iter().map(said).collect::<Vec<_>>().join(", ") };
            format!("{when}: {}", f.act.iter().map(act).collect::<Vec<_>>().join(", "))
        } else {
            f.about.clone()
        };
        match Self::with_edit(ui, &f.name, &about, f.on) {
            Some(Hit::Switch) => self.switch_flow(&f.id),
            Some(Hit::Edit) => {
                self.go(Place::Flows);
                self.choose(&f.id);
            }
            None => {}
        }
    }

    /// One that comes with the program. It joins the person's own once it is turned on or changed.
    fn ready_card(&mut self, ui: &mut Ui, r: &Flow) {
        if let Some(f) = self.mine(r).cloned() {
            return self.own_card(ui, &f);
        }
        let Some(hit) = Self::with_edit(ui, &r.name, &r.about, false) else { return };
        let mut all = self.seen.flows.clone();
        // One that takes every file stays last, or nothing would come to those after it.
        let at = if checks_only(r) { all.len() } else { all.iter().position(checks_only).unwrap_or(all.len()) };
        all.insert(at, Flow { on: matches!(hit, Hit::Switch), ..r.clone() });
        if self.keep_flows(all) && matches!(hit, Hit::Edit) {
            self.go(Place::Flows);
            self.choose(&r.id);
        }
    }

    fn names_card(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        let on = self.seen.names_on;
        let (done, left) = (self.seen.named.len(), self.seen.left.len());
        let mut show = self.show_named;
        let mut over = false;
        let hit = Self::card(ui, "Name new files", "Looks new files up online, and names those it is sure of. The others are left for you.", on, |ui| {
            if done + left == 0 {
                return;
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if button(ui, true, &format!("{} named, {left} left for you", files(done))).on_hover_text("Show which").clicked() {
                    show = !show;
                }
                if left > 0 && button(ui, true, "Name the others yourself").on_hover_text("Puts them in the list under Rename").clicked() {
                    over = true;
                }
            });
            if show {
                ui.add_space(6.0);
                for (p, _, why) in self.seen.left.iter().take(50) {
                    let name = wmr_flow::facts::name_of(p);
                    wmr_ui::widgets::cut(ui, RichText::new(format!("{name}: {why}")).color(k.warn)).on_hover_text(p.display().to_string());
                }
                for (p, _, _) in self.seen.named.iter().take(50) {
                    wmr_ui::widgets::cut(ui, RichText::new(wmr_flow::facts::name_of(p)).color(k.dim)).on_hover_text(p.display().to_string());
                }
            }
        });
        self.show_named = show;
        if over {
            self.hand_over = self.seen.left.iter().map(|l| l.0.clone()).collect();
        }
        if hit.is_some() && self.change(|o| o.set_names(!on)).is_some() {
            self.seen.names_on = !on;
        }
    }

    pub fn flow_tools(&mut self, ui: &mut Ui) {
        if icon_text(ui, Icon::File, "New recipe").clicked() {
            self.add_flow(Flow { on: false, when: vec![When::Kind { is: Kind::Video }], act: vec![things().remove(0)], ..Flow::new("New recipe") });
        }
        let r = ui.menu_button("Ready-made", |ui| {
            for f in flow::ready() {
                if ui.button(&f.name).on_hover_text(&f.about).clicked() {
                    ui.close();
                    self.add_flow(Flow { id: flow::new_id(), ..f });
                }
            }
        });
        named(&r.response, "Add a ready-made recipe");
        if button(ui, true, "Import…").clicked() && let Some(p) = rfd::FileDialog::new().add_filter("Recipes", &["json"]).pick_file() {
            self.import(&p);
        }
        if button(ui, !self.seen.flows.is_empty(), "Export…").on_hover_text("All recipes, to pass on").clicked() {
            self.export(false);
        }
    }

    pub fn import(&mut self, p: &std::path::Path) {
        // Far larger than any list of flows: not read at all.
        let big = std::fs::metadata(p).is_ok_and(|m| m.len() > 4 << 20);
        let got = if big { Err("This is far too large for a file of recipes".into()) } else { std::fs::read_to_string(p).map_err(|e| format!("The file can't be read: {e}")).and_then(|s| flow::import(&s)) };
        match got {
            Ok(new) => {
                let n = new.len();
                let first = new.first().map(|f| f.id.clone());
                let mut all = self.seen.flows.clone();
                all.extend(new);
                if self.keep_flows(all) {
                    first.into_iter().for_each(|f| self.choose(f));
                    self.said.push((format!("{n} recipe{} added. Look at {} before you turn {} on", if n == 1 { "" } else { "s" }, if n == 1 { "it" } else { "them" }, if n == 1 { "it" } else { "them" }), true));
                }
            }
            Err(e) => self.said.push((e, false)),
        }
    }

    fn export(&mut self, sure: bool) {
        self.names = if sure { Vec::new() } else { flow::names_paths(&self.seen.flows) };
        if self.names.is_empty() && let Some(p) = rfd::FileDialog::new().set_file_name("recipes.json").save_file() {
            let r = std::fs::write(&p, flow::export(&self.seen.flows));
            self.said.push(r.map_or_else(|e| (format!("The recipes couldn't be saved: {e}"), false), |()| ("The recipes were saved".into(), true)));
        }
    }

    pub fn add_flow(&mut self, f: Flow) {
        let id = f.id.clone();
        let mut all = self.seen.flows.clone();
        all.push(f);
        if self.keep_flows(all) {
            self.choose(id);
        }
    }

    pub fn flow_list(&mut self, ui: &mut Ui) {
        let k = colors(ui);
        if !self.names.is_empty() {
            egui::Frame::new().inner_margin(8).show(ui, |ui| {
                callout(ui, k.warn, |ui| {
                    ui.label("These recipes name folders of this computer, which others would see:");
                    note(ui, &self.names.join("\n"));
                    ui.horizontal(|ui| {
                        if button(ui, true, "Export anyway…").clicked() {
                            self.export(true);
                        }
                        if button(ui, true, "Don't export").clicked() {
                            self.names.clear();
                        }
                    });
                });
            });
        }
        if self.seen.flows.is_empty() {
            return self.first_flows(ui);
        }
        egui::Panel::bottom("auto-order").frame(egui::Frame::new().inner_margin(8)).show_separator_line(false).show(ui, |ui| note(ui, "A file takes the first recipe that fits, from the top."));
        let wide = ui.available_width() > 560.0;
        let w = [-1.1, if wide { -1.3 } else { -1.0 }, if wide { -1.0 } else { 0.0 }, 96.0];
        let ids: Vec<String> = self.seen.flows.iter().map(|f| f.id.clone()).collect();
        let hit = self.list(ui, &w, &["Recipe", "Which files", "What to do", "Kept when"], ids.len(), 0, ids, |a, n, k| {
            let f = &a.seen.flows[n];
            let c = if f.on { k.text } else { k.dim };
            let when = if f.when.is_empty() { "Every file".into() } else { f.when.iter().map(said).collect::<Vec<_>>().join(", ") };
            let what = f.act.iter().map(act).collect::<Vec<_>>().join(", ");
            let name = if a.flows.contains_key(&f.id) { Cell(format!("{} (not saved)", f.name), k.warn, Some(Icon::Warn)) } else { cell(&f.name, c) };
            (f.name.clone(), vec![name, cell(when, k.dim), cell(what, k.dim), cell(kept(f), k.dim)], Some(f.on), None)
        });
        if let Some(id) = hit {
            self.switch_flow(&id);
        }
    }

    /// Nothing is there yet: the ready-made ones, to choose from.
    fn first_flows(&mut self, ui: &mut Ui) {
        calm::page(ui, "auto-first", |ui| {
            calm::heading(ui, "Your own recipes", "Begin with a ready-made one. It is added turned off, so you can change it first.");
            calm::sheet(ui, |ui| {
                for (n, f) in flow::ready().into_iter().enumerate() {
                    if n > 0 {
                        calm::between(ui);
                    }
                    if calm::way(ui, Icon::File, &f.name, &f.about).clicked() {
                        self.add_flow(f);
                    }
                }
            });
        });
    }

    pub fn flow_side(&mut self, ui: &mut Ui, presets: &[Preset]) {
        let k = colors(ui);
        let Some(at) = self.chosen().and_then(|c| self.seen.flows.iter().position(|f| f.id == c)) else { return };
        let was = self.seen.flows[at].clone();
        let mut f = self.flows.get(&was.id).cloned().unwrap_or_else(|| was.clone());
        let mut thrown = false;
        if let Some((key, _)) = f.own_options()
            && !self.seen.agreed.contains(&key)
            && f.problems().is_empty()
        {
            // First of all: it can't be turned on before this is answered.
            callout(ui, k.warn, |ui| drop(note(ui, &f.warnings()[0])));
            ui.push_id("agree", |ui| {
                thrown = wmr_ui::widgets::primary(ui, "Remove it", true).clicked();
                if button(ui, true, "I know these options, use them").clicked() && self.change(|o| o.agree(&f)).is_some() {
                    self.seen.agreed.insert(key);
                }
            });
        }
        ui.push_id(&was.id, |ui| {
            ui.add_space(6.0);
            let r = ui.add(edit(&mut f.name).font(bold(13.0)).desired_width(f32::INFINITY));
            named(&r, "Name of the recipe");
            if !f.about.is_empty() {
                note(ui, &f.about);
            }
            section(ui, "Which files");
            self::which(ui, &mut f.when);
            section(ui, "What to do");
            self::what(ui, &mut f.act, presets);
            if f.makes_file() {
                section(ui, "Keep the new video only when");
                keep(ui, &mut f);
            }
            section(ui, "Turn in the queue");
            segmented(ui, &mut f.priority, &[(10, "High", ""), (0, "Normal", ""), (-10, "Low", "")]);
        });
        let problems = f.problems();
        for p in &problems {
            callout(ui, k.bad, |ui| drop(note(ui, p)));
        }
        // The one about options of its own stands at the top until it is answered.
        let asked = usize::from(f.own_options().is_some_and(|(key, _)| !self.seen.agreed.contains(&key)) && problems.is_empty());
        for w in f.warnings().into_iter().skip(asked) {
            callout(ui, k.warn, |ui| drop(note(ui, &w)));
        }
        let changed = f != was;
        let (save, back) = keep_row(ui, changed, problems.is_empty());
        section(ui, "This recipe");
        let mut all = self.seen.flows.clone();
        let mut moved = false;
        let mut copy = None;
        let mut gone = thrown;
        ui.horizontal_wrapped(|ui| {
            if button(ui, at > 0, "Up").on_hover_text("Asked earlier").clicked() {
                all.swap(at, at - 1);
                moved = true;
            }
            if button(ui, at + 1 < all.len(), "Down").on_hover_text("Asked later").clicked() {
                all.swap(at, at + 1);
                moved = true;
            }
            if button(ui, true, "Copy").clicked() {
                copy = Some(Flow { id: flow::new_id(), name: format!("{} (copy)", f.name), on: false, ..f.clone() });
            }
            if button(ui, true, "Remove…").clicked() {
                self.sure = Some(was.id.clone());
            }
        });
        if self.sure.as_deref() == Some(&*was.id) {
            callout(ui, k.warn, |ui| {
                ui.label(format!("Remove the recipe “{}”? Videos it made stay as they are.", was.name));
                ui.horizontal(|ui| {
                    if button(ui, true, "Keep it").clicked() {
                        self.sure = None;
                    }
                    gone |= button(ui, true, "Remove the recipe").clicked();
                });
            });
        }
        if gone {
            self.sure = None;
            self.flows.remove(&was.id);
            all.remove(at);
            self.keep_flows(all);
            return;
        }
        if moved {
            self.keep_flows(all);
        }
        if let Some(c) = copy {
            self.add_flow(c);
        }
        if save {
            f.on = was.on;
            // Options nobody agreed to yet can't run by a change made to a flow that is on.
            if f.on && f.own_options().is_some_and(|(key, _)| !self.seen.agreed.contains(&key)) {
                f.on = false;
                self.said.push(("The recipe is off until you agree to its options".into(), false));
            }
            let all = self.seen.flows.iter().map(|x| if x.id == f.id { f.clone() } else { x.clone() }).collect();
            if self.keep_flows(all) {
                self.flows.remove(&was.id);
            }
        } else if changed && !back {
            self.flows.insert(was.id, f);
        } else {
            self.flows.remove(&was.id);
        }
    }
}

fn which(ui: &mut Ui, all: &mut Vec<When>) {
    let mut gone = None;
    if all.is_empty() {
        note(ui, "Every file.");
    }
    for (n, w) in all.iter_mut().enumerate() {
        ui.push_id(("when", n), |ui| {
            // “Isn't” is a question around another one.
            let (mut not, mut inner) = match std::mem::replace(w, When::Hdr { is: true }) {
                When::Not { what } => (true, *what),
                x => (false, x),
            };
            part(ui, n, &mut gone, asks(&inner), |ui| {
                if matches!(inner, When::AnyOf { .. } | When::Not { .. }) {
                    ui.label(asks(&inner));
                } else {
                    let r = egui::ComboBox::from_id_salt("asks").width(96.0).truncate().selected_text(asks(&inner)).show_ui(ui, |ui| {
                        for q in questions() {
                            let on = asks(&q) == asks(&inner);
                            if ui.selectable_label(on, asks(&q)).clicked() && !on {
                                inner = q;
                            }
                        }
                    });
                    named(&r.response, "What is asked about the file");
                }
                let r = egui::ComboBox::from_id_salt("not").width(50.0).selected_text(if not { "Isn't" } else { "Is" }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut not, false, "Is");
                    ui.selectable_value(&mut not, true, "Isn't");
                });
                named(&r.response, "Is or isn't");
                question(ui, &mut inner);
            });
            *w = if not { When::Not { what: Box::new(inner) } } else { inner };
        });
    }
    if let Some(n) = gone {
        all.remove(n);
    }
    let r = ui.menu_button("Add a condition", |ui| {
        for q in questions() {
            if ui.button(asks(&q)).clicked() {
                ui.close();
                all.push(q);
            }
        }
    });
    named(&r.response, "Add a condition about the file");
}

fn what(ui: &mut Ui, all: &mut Vec<Do>, presets: &[Preset]) {
    let mut gone = None;
    for (n, d) in all.iter_mut().enumerate() {
        ui.push_id(("do", n), |ui| {
            let name = does(d);
            part(ui, n, &mut gone, name, |ui| {
                ui.label(name);
                thing(ui, d, presets);
            });
        });
    }
    if let Some(n) = gone {
        all.remove(n);
    }
    let r = ui.menu_button("Add something to do", |ui| {
        for t in things() {
            if !all.iter().any(|a| does(a) == does(&t)) && ui.button(does(&t)).clicked() {
                ui.close();
                all.push(t);
            }
        }
    });
    named(&r.response, "Add something to do");
    if all.len() > 1 {
        note(ui, "All of it becomes one conversion, so the picture is encoded only once.");
    }
}

fn keep(ui: &mut Ui, f: &mut Flow) {
    ui.horizontal(|ui| {
        let mut on = f.keep.smaller_by.is_some();
        if wmr_ui::widgets::check(ui, &mut on, "Smaller by at least").changed() {
            f.keep.smaller_by = on.then_some(20.0);
        }
        if let Some(p) = &mut f.keep.smaller_by {
            let r = ui.add(egui::DragValue::new(p).clamp_existing_to_range(false).range(0.0..=99.0).suffix("%"));
            named(&r, "Percent smaller");
        }
    });
    if f.keep.smaller_by.is_none() {
        wmr_ui::widgets::check(ui, &mut f.keep.not_larger, "Not larger than the original");
    }
    wmr_ui::widgets::check(ui, &mut f.keep.same_length, "As long as the original");
    wmr_ui::widgets::check(ui, &mut f.keep.same_hdr, "HDR and Dolby Vision stay");
    ui.horizontal(|ui| {
        ui.label("Check the new video plays");
        segmented(ui, &mut f.keep.check, &[(Depth::None, "No", ""), (Depth::Quick, "Quickly", "Start, end, tracks and a few places"), (Depth::Full, "All of it", "Plays it through without showing it")]);
    });
    note(ui, "If it isn't so, the new video is thrown away and the old one stays.");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything that can be chosen makes a flow that can be used, and can be told in words.
    #[test]
    fn what_can_be_chosen_can_be_used() {
        for q in questions() {
            let typed = matches!(q, When::Folder { .. } | When::Name { .. });
            assert!(!said(&q).is_empty());
            let f = Flow { when: vec![q.clone()], act: vec![things().remove(0)], ..Flow::new("One") };
            assert_eq!(f.problems().is_empty(), !typed, "{q:?}: {:?}", f.problems());
        }
        for t in things() {
            let f = Flow { act: vec![t.clone()], ..Flow::new("One") };
            assert!(f.problems().is_empty(), "{t:?}: {:?}", f.problems());
        }
    }
}
