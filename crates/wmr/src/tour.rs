//! The tutorials: a few short steps for each page, each pointing at the part it is about.

use eframe::egui::{self, Align, Area, Color32, Frame, Id, Key, Layout, Modifiers, Order, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use wmr_pages::tutorials::ALL;
use wmr_ui::theme::{bold, colors};
use wmr_ui::tour::find;
use wmr_ui::widgets::{note, primary};

use crate::app::{App, Tab};
use crate::tools_page::View;

pub struct Step {
    /// The parts it can point at: the first that is on the page.
    at: &'static [&'static str],
    head: &'static str,
    text: &'static str,
}

const fn s(at: &'static [&'static str], head: &'static str, text: &'static str) -> Step {
    Step { at, head, text }
}

const RENAME: &[Step] = &[
    s(&["tools", "pages"], "Add your files", "Drop files or folders anywhere on the window, or use Add files and Add folder. Nothing on your disk changes yet."),
    s(&["guide"], "What to do next", "This line always says where you are and what comes next. Its button does that step for you, such as searching online for the right titles."),
    s(&["list"], "Old name, new name", "Each file is shown with the name it will get. A yellow mark means: look at this one, it may be wrong. Take away the tick to leave a file alone."),
    s(&["details"], "Is it the right one?", "Select a file to see its picture and what it was matched with. Play it here if you aren't sure, or search for another title."),
    s(&["do"], "Choose, then rename", "Pick how names are written and which media server the info is saved for. “What will be saved” lists every file that will be made. Then press Rename."),
    s(&["pages"], "Changed your mind?", "Press Undo after renaming, or open History at any time. Every old name is kept there."),
];

const SUBTITLES: &[Step] = &[
    s(&["do"], "1. Say what you want", "Choose the languages and types every video should have. Then press Find subtitles: each video is checked, and only what is missing is looked for."),
    s(&["list"], "2. See what was found", "Each video shows the subtitles it has and the ones that were found. Nothing is saved yet."),
    s(&["details"], "3. Check one", "Select a video to read a found subtitle, or press “Watch with it” to see it over the picture. If it comes too early or too late, move it here. You can change how the text looks as well."),
    s(&["do"], "4. Save them", "Save puts them inside the .wittyinfo file, or beside the video for other players. This line says which."),
    s(&["pages"], "Specials and trailers", "Their subtitles are best looked for in Library tools: it knows the special's number and what it belongs to."),
];

const CHAPTERS: &[Step] = &[
    s(&["list"], "What chapters are for", "Chapters let you jump to a scene. This page also finds where an intro or the credits are, so a player can skip them."),
    s(&["details"], "Check the times", "Lists are made for one copy of a film. One that doesn't surely fit yours waits here until you say it is right. You can also write your own."),
    s(&["do"], "Save them", "Into the .wittyinfo file for WittyMediaServer, or into the video for every other player. “Search first” only looks, and saves nothing."),
];

const CONVERT: &[Step] = &[
    s(&["do"], "Pick what you want", "A preset is a ready-made choice, such as smaller files or files that play everywhere. Point at one to read what it does."),
    s(&["list"], "How much space it saves", "Each file shows a careful guess of what is saved. The real saving is usually larger."),
    s(&["details"], "Your originals are safe", "Converting makes a new file. If the result looks damaged or far too small, it is held back and you are asked."),
    s(&["do"], "Take parts out", "“Copy parts out” saves subtitles, covers, sound tracks and chapters from inside a video, without converting it."),
];

const HISTORY: &[Step] = &[
    s(&["past"], "Everything that was renamed", "The newest is at the top. Files that were renamed together belong together."),
    s(&["past-top"], "Put names back", "Select a line and press Put back. All files renamed with it get their old names again."),
];

const AUTO: &[Step] = &[
    s(&["auto-top"], "Let it work by itself", "This page converts new files in folders you choose. It is off until you turn on a flow."),
    s(&["auto-top"], "1. Flows: what to do", "A flow says which files it takes and what happens to them. Start with a ready-made one."),
    s(&["auto-top"], "2. Folders: where to look", "Add a folder to watch. Whatever arrives there goes through the first flow that fits."),
    s(&["auto-tools"], "What is going on", "This line says if something runs, and if not, why. You can pause at any time."),
    s(&["auto-top"], "Damage and figures", "Health finds files that don't play properly. Figures shows the space saved, and originals that can still be put back."),
];

const FILES: &[Step] = &[
    s(&["lib-top"], "Choose a folder", "A show, a film, or your whole library. It is only looked at: you see every change before it is made."),
    s(&["lib-list"], "What lies around your videos", "Posters, subtitles and info files are listed under the video they belong to, with what will happen to each."),
    s(&["do"], "Pack, unpack, or both", "Pack puts them inside one .wittyinfo file for each video. Unpack takes them out for another media server. Keep both brings the two up to date with each other."),
    s(&["lib-which"], "Find what needs care", "Show only videos without a picture or subtitles, or files that are damaged. After you change files yourself, press Scan for changes."),
];

const EXTRAS: &[Step] = &[
    s(&["lib-shows", "lib-top"], "Bonus material, by show", "Choose a folder. Specials, trailers and other extras are listed for each show or film."),
    s(&["lib-list"], "Say what each one is", "Select one or more. Then say if it is a trailer, an interview or something else, and which season or episode it belongs to."),
    s(&["lib-parts", "lib-top"], "Specials have numbers", "An official special has a number such as S00E03. Services don't always agree on it, so you can choose whose numbers to use, for all or one by one."),
    s(&["details"], "Subtitles for extras", "With something selected, its subtitles are found here. For specials and extras this is the best place."),
    s(&["do"], "Save or sort", "Save the list for WittyMediaServer. Sort into folders also moves the videos to where other media servers look for them."),
];

const MISSING: &[Step] = &[
    s(&["do", "lib-top"], "What don't you have?", "Choose a folder with shows, then press Check. Your files are compared with the episode lists online."),
    s(&["lib-gaps"], "Read the result", "Missing episodes are listed by season. A whole season that isn't there is said as such. What hasn't aired yet doesn't count."),
    s(&["do"], "Keep it", "Save writes the result, with today's date, into the show's .wittyinfo file, so WittyMediaServer can show it."),
];

const PREFS: &[Step] = &[
    s(&["prefs"], "Everything can be changed", "The pages are on the left. Changes are kept at once: there is no save button."),
    s(&["prefs"], "Find a setting", "Type a word at the top left, such as “folder” or “subtitle”, and press the setting to go to it."),
    s(&["prefs"], "Keys are optional", "Most things are found without one. Each key has a link to where you get it."),
];

const NETWORK: &[Step] = &[
    s(&["network"], "Files on another computer", "Add your NAS or server once. Then open its folders here and add files to the list, as if they were on this computer."),
    s(&["network"], "Which kind is it?", "Most home servers use SMB. If a folder is already connected to your computer, you don't need this: just add it as a folder."),
];

const NAMES: &[Step] = &[
    s(&["names"], "One title, many names", "Services don't always use the same name. Press the one you want in the file name, or write your own."),
    s(&["names"], "Other languages and logos", "Titles in other languages, networks and studios are further down. They are kept in the .wittyinfo file, and all of it can be changed."),
];

pub fn steps(key: &str) -> &'static [Step] {
    match key {
        "rename" => RENAME,
        "subtitles" => SUBTITLES,
        "chapters" => CHAPTERS,
        "convert" => CONVERT,
        "history" => HISTORY,
        "auto" => AUTO,
        "files" => FILES,
        "extras" => EXTRAS,
        "missing" => MISSING,
        "prefs" => PREFS,
        "network" => NETWORK,
        "names" => NAMES,
        _ => &[],
    }
}

fn label(key: &str) -> &'static str {
    ALL.iter().find(|t| t.0 == key).map_or("", |t| t.1)
}

/// Where the card goes: beside the part, never over it when there is room.
fn beside(all: Rect, at: Rect, size: Vec2) -> Pos2 {
    let gap = 12.0;
    let x = (at.center().x - size.x / 2.0).clamp(all.left() + gap, (all.right() - gap - size.x).max(all.left() + gap));
    let y = (at.center().y - size.y / 2.0).clamp(all.top() + gap, (all.bottom() - gap - size.y).max(all.top() + gap));
    for p in [pos2(x, at.bottom() + gap), pos2(x, at.top() - gap - size.y), pos2(at.left() - gap - size.x, y), pos2(at.right() + gap, y)] {
        if all.shrink(4.0).contains_rect(Rect::from_min_size(p, size)) {
            return p;
        }
    }
    // It fills the window: in its lower part.
    pos2(x, (at.bottom() - size.y - 24.0).clamp(all.top() + gap, (all.bottom() - gap - size.y).max(all.top() + gap)))
}

impl App {
    /// The tutorial that belongs to what is open.
    pub fn tour_here(&self) -> Option<&'static str> {
        if self.names.is_some() {
            return Some("names");
        }
        if self.network.open {
            return Some("network");
        }
        if self.modal_open() {
            return None;
        }
        Some(match self.tab {
            Tab::Rename => "rename",
            Tab::Subtitles => "subtitles",
            Tab::Chapters => "chapters",
            Tab::Convert => "convert",
            Tab::History => "history",
            Tab::Auto => "auto",
            Tab::Prefs => "prefs",
            Tab::Tools => match self.tools.view {
                View::Files => "files",
                View::Extras => "extras",
                View::Missing => "missing",
            },
        })
    }

    /// Opens the page and starts its tutorial. The two that belong to a window start when that opens.
    pub fn tour_start(&mut self, key: &'static str) {
        let tab = match key {
            "subtitles" => Tab::Subtitles,
            "chapters" => Tab::Chapters,
            "convert" => Tab::Convert,
            "history" => Tab::History,
            "auto" => Tab::Auto,
            "prefs" => Tab::Prefs,
            "files" | "extras" | "missing" => Tab::Tools,
            _ => Tab::Rename,
        };
        match key {
            "files" => self.tools.view = View::Files,
            "extras" => self.tools.view = View::Extras,
            "missing" => self.tools.view = View::Missing,
            "network" => self.network.open = true,
            "names" => {
                self.st.tutorials_seen.remove(key);
                self.st.tutorials_wanted.insert(key.into());
                self.changed();
                self.toast("It starts when you open Names, in the details of a file on the Rename page", true);
                return;
            }
            _ => {}
        }
        if key != "network" {
            self.go_to(tab);
        }
        self.tour = Some((key, 0));
    }

    fn tour_end(&mut self, key: &str) {
        self.tour = None;
        self.st.tutorials_wanted.remove(key);
        self.st.tutorials_seen.insert(key.to_owned());
        self.changed();
    }

    fn tours_off(&mut self) {
        self.tour = None;
        self.st.tutorials = false;
        self.st.tutorials_wanted.clear();
        self.changed();
        self.toast("Tutorials are off. The ? button starts one whenever you like", true);
    }

    /// Before the page sees them: Escape ends the tutorial and nothing else.
    pub fn tour_keys(&mut self, ctx: &egui::Context) {
        if let Some((key, _)) = self.tour
            && self.tour_here() == Some(key)
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.tour_end(key);
        }
    }

    /// Starts the tutorial of this page.
    pub fn tour_button(&mut self, ui: &mut Ui) {
        let r = ui.add(egui::Button::new(RichText::new("?").font(bold(13.0))).min_size(vec2(24.0, 24.0))).on_hover_text("Tutorial for this page");
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Tutorial for this page"));
        if r.clicked() && let Some(k) = self.tour_here() {
            self.tour = Some((k, 0));
        }
    }

    pub fn tour_show(&mut self, ctx: &egui::Context) {
        let Some(here) = self.tour_here() else { return };
        // Another page was opened in the middle of one: that was enough of it.
        if let Some((key, _)) = self.tour
            && key != here
        {
            self.tour_end(key);
        }
        if self.tour.is_none() {
            if self.st.tutorials_seen.contains(here) {
                return;
            }
            if self.st.tutorials_wanted.contains(here) {
                self.tour = Some((here, 0));
            } else {
                if self.st.tutorials {
                    self.tour_offer(ctx, here);
                }
                return;
            }
        }
        let Some((key, n)) = self.tour else { return };
        let all = steps(key);
        let Some(step) = all.get(n) else { return self.tour_end(key) };
        let window = ctx.content_rect();
        let at = step.at.iter().find_map(|a| find(ctx, a)).map(|r| r.intersect(window)).filter(|r| r.is_positive());
        // Something has to be selected for the details to show.
        if at.is_some() && step.at.contains(&"details") && self.sel.is_empty() && !self.view.is_empty() && !matches!(self.tab, Tab::Tools | Tab::Auto) {
            self.pick(0, false, false);
        }
        let id = Id::unique(("tour-card", key));
        let size = ctx.data(|d| d.get_temp::<Vec2>(id)).unwrap_or(vec2(372.0, 150.0));
        let pos = at.map_or_else(|| window.center() - size / 2.0, |r| beside(window, r, size));
        let (mut go, mut skip, mut off) = (n, false, false);
        let r = Area::new(id).order(Order::Tooltip).fixed_pos(pos).constrain(true).show(ctx, |ui| {
            let k = colors(ui);
            // In the same layer as the card, so that the card is never under it.
            let paint = ui.painter().with_clip_rect(window);
            let shade = Color32::from_black_alpha(130);
            match at {
                Some(r) => {
                    for part in [
                        Rect::from_min_max(window.min, pos2(window.right(), r.top())),
                        Rect::from_min_max(pos2(window.left(), r.bottom()), window.max),
                        Rect::from_min_max(pos2(window.left(), r.top()), r.left_bottom()),
                        Rect::from_min_max(r.right_top(), pos2(window.right(), r.bottom())),
                    ] {
                        paint.rect_filled(part, 0.0, shade);
                    }
                    paint.rect_stroke(r.shrink(1.0), 6.0, Stroke::new(2.0, k.accent), StrokeKind::Inside);
                }
                None => drop(paint.rect_filled(window, 0.0, shade)),
            }
            Frame::popup(ui.style()).stroke(Stroke::new(1.0, k.accent)).inner_margin(12).show(ui, |ui| {
                ui.set_width(348.0);
                ui.label(RichText::new(format!("{} · {} of {}", label(key), n + 1, all.len())).size(11.0).color(k.accent_text));
                ui.label(RichText::new(step.head).font(bold(15.0)));
                ui.add(egui::Label::new(RichText::new(step.text).size(13.0)).wrap());
                if at.is_none() {
                    note(ui, "You will see this part once there are files here.");
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    skip = ui.button("Skip").on_hover_text("Ends this tutorial (Esc)").clicked();
                    off = ui.button("Skip all").on_hover_text("No tutorials on other pages either").clicked();
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let last = n + 1 == all.len();
                        if primary(ui, if last { "Got it" } else { "Next" }, true).clicked() {
                            go = n + 1;
                        }
                        if n > 0 && ui.add(egui::Button::new("Back").min_size(vec2(0.0, 26.0))).clicked() {
                            go = n - 1;
                        }
                    });
                });
            });
        });
        ctx.move_to_top(r.response.layer_id);
        if r.response.rect.size() != size {
            ctx.data_mut(|d| d.insert_temp(id, r.response.rect.size()));
            ctx.request_repaint();
        }
        if off {
            self.tours_off();
        } else if skip || go >= all.len() {
            self.tour_end(key);
        } else if go != n {
            self.tour = Some((key, go));
            ctx.request_repaint();
        }
    }

    /// Asks on the first visit, in a corner: the page can be used all the same.
    fn tour_offer(&mut self, ctx: &egui::Context, key: &'static str) {
        let (mut yes, mut no, mut never) = (false, false, false);
        Area::new(Id::unique("tour-offer")).order(Order::Tooltip).anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -96.0)).show(ctx, |ui| {
            let k = colors(ui);
            Frame::popup(ui.style()).stroke(Stroke::new(1.0, k.accent)).inner_margin(10).show(ui, |ui| {
                ui.interact(ui.max_rect(), Id::unique("tour-offer-in"), Sense::hover());
                ui.label(RichText::new(format!("New here? See how “{}” works", label(key))).font(bold(13.5)));
                note(ui, &format!("{} short steps. You can stop at any of them.", steps(key).len()));
                ui.horizontal(|ui| {
                    yes = primary(ui, "Show me", true).clicked();
                    no = ui.add(egui::Button::new("No, thanks").min_size(vec2(0.0, 26.0))).clicked();
                    never = ui.add(egui::Button::new("Don't offer tutorials").min_size(vec2(0.0, 26.0))).clicked();
                });
            });
        });
        if yes {
            self.tour = Some((key, 0));
        } else if no {
            self.tour_end(key);
        } else if never {
            self.tours_off();
        }
    }
}
