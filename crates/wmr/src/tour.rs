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

/// The first page before there are files. The rest follows once there are some.
const START: &[Step] = &[
    s(&["tools"], "Choose your files", "Click “Choose a folder”, or drop files into this window. They are only looked at: nothing is renamed yet."),
    s(&["tools"], "Check, then press", "Each new name is shown beside the old one. You press the button when you like them, and Undo brings the old names back."),
    s(&["pages"], "More for the same files", "Subtitles, chapters and smaller files have pages of their own up here. Once you have added files, you are shown the rest."),
];

const RENAME: &[Step] = &[
    s(&["list"], "Old name, new name", "The current name is on the left, the new one on the right. Every show or film has a line of its own above its files."),
    s(&["list"], "Orange means a question", "Some files need your answer, such as which of two films it is. Click an answer in the orange line, or press its number. One answer can be for many files."),
    s(&["tools"], "See only some of them", "Click “Ready” or “Needs your answer” to see just those. You can also search, sort, and choose between Compact and Comfortable."),
    s(&["do"], "One button for all of it", "The first line says what will happen. “Change settings” has the name style, the folder, and what is saved with each file, such as subtitles."),
    s(&["pages"], "You can always undo", "Click Undo when it is done, or open the Undo page later. Every old name is kept."),
];

const SUBTITLES: &[Step] = &[
    s(&["tools"], "Choose your languages", "Click “Languages” in this line. Only what a video doesn't have yet is searched for."),
    s(&["do"], "Find them", "Click “Find subtitles”. Nothing is saved until you have seen what was found."),
    s(&["list"], "See what was found", "Each language has its own column. An orange line asks about a subtitle that may not fit: is it in sync, too early or too late?"),
    s(&["details"], "Watch before you decide", "Click “Play from the first words” to see a subtitle with the video. You can shift it until it fits."),
    s(&["do"], "Save them", "They are saved inside the .wittyinfo file, or beside the video for other players. This line says which. Subtitles for specials and trailers are found under “Tidy up”."),
];

const CHAPTERS: &[Step] = &[
    s(&["list"], "What chapters are for", "Chapters let you jump to a scene. This page also finds where an intro or the credits are, so a player can skip them."),
    s(&["details"], "Check the times", "A list is made for one copy of a film. One that may not fit yours waits here: check it if it is right, then click “Save for this file”."),
    s(&["do"], "Save them", "Into the .wittyinfo file for WittyMediaServer, or into the video for every other player. “Search first” only looks, and saves nothing."),
];

const CONVERT: &[Step] = &[
    s(&["wants"], "Pick what you want", "Smaller files, files that play everywhere, or only another file type. “More options” has every other preset, HandBrake’s too."),
    s(&["list"], "How much space you save", "The green bar is the new size compared with the old one. It is a careful guess: you usually save more."),
    s(&["list"], "Your originals are safe", "Converting makes a new file. If the result looks damaged or far too small, it is held back and you are asked."),
    s(&["do"], "Take parts out", "“Extract tracks” saves the subtitles, covers, sound tracks and chapters inside a video as files. Nothing is converted."),
];

const HISTORY: &[Step] = &[
    s(&["past"], "Everything that was done", "Day by day, with the newest at the top. Files that were done together belong together."),
    s(&["past-top"], "Get old names back", "Click Undo on an entry. All files renamed with it get their old names again."),
];

const AUTO: &[Step] = &[
    s(&["auto-top"], "Let it work by itself", "This page looks after folders you choose. Nothing happens until you turn on a switch and click “Start”."),
    s(&["auto-top"], "Recipes: what to do", "Each switch says what it does, such as making huge videos smaller. “Edit” changes one, and “Advanced” lets you make your own."),
    s(&["auto-top"], "Watched folders: where to look", "Add a folder to watch. Whatever arrives there goes through the first recipe that fits."),
    s(&["auto-tools"], "What is going on", "This line says if something runs, and if not, why. You can pause at any time."),
    s(&["auto-top"], "Damage and savings", "Health checks finds files that don't play properly. “Details” in the queue shows the space saved, and originals that can still be put back."),
];

const FILES: &[Step] = &[
    s(&["lib-top"], "Choose a folder", "A show, a film, or your whole library. It is only looked at: you see every change before it is made."),
    s(&["lib-list"], "What lies around your videos", "Posters, subtitles and info files are listed under the video they belong to, with what will happen to each."),
    s(&["do"], "Pack, unpack, or both", "“Pack into one file” puts them inside a .wittyinfo file for each video. “Take out as files” is for other media servers. “Keep both” does the two and keeps them the same."),
    s(&["lib-which"], "Find what needs care", "Show only videos without a picture or subtitles, or files that are damaged. After you change files yourself, click “Scan for changes”."),
];

const EXTRAS: &[Step] = &[
    s(&["lib-shows", "lib-top"], "Bonus material, by show", "Choose a folder. Specials, trailers and other extras are listed for each show or film."),
    s(&["lib-list"], "Say what each one is", "Select one or more. Then say if it is a trailer, an interview or something else, and which season or episode it belongs to."),
    s(&["lib-parts", "lib-top"], "Specials have numbers", "An official special has a number such as S00E03. Services don't always agree on it, so you can choose whose numbers to use, for all or one by one."),
    s(&["details"], "Subtitles for extras", "With something selected, its subtitles are found here. For specials and extras this is the best place."),
    s(&["do"], "Save or sort", "“Save this list” is for WittyMediaServer. “Sort into folders” moves the videos to where other media servers look for them."),
];

const MISSING: &[Step] = &[
    s(&["do", "lib-top"], "What don't you have?", "Choose a folder with shows, then click the Check button. Your files are compared with the episode lists online."),
    s(&["lib-gaps"], "Read the result", "Each small bar is one episode, and orange means missing. The missing ones are listed below. Click “Ignore” for those you don't want."),
    s(&["do"], "Keep it", "“Save this list” writes the result into the show's .wittyinfo file, so that WittyMediaServer can show it. You can also copy it or save it as a text file."),
];

const PREFS: &[Step] = &[
    s(&["prefs"], "Everything can be changed", "The pages are on the left. Changes are kept at once: there is no save button."),
    s(&["prefs"], "Find a setting", "Type a word at the top left, such as “folder” or “subtitle”, and press the setting to go to it."),
    s(&["prefs"], "Keys are optional", "Most things are found without one. Each key has a link to where you get it."),
];

const NETWORK: &[Step] = &[
    s(&["network"], "Files on another computer", "Type the address of your NAS or server, and your user name and password there. Then click “Connect”."),
    s(&["network"], "Its folders open here", "Check what you want and add it to the list. You work on it as if it were on this computer."),
    s(&["network"], "Something else?", "“More” has the other kinds of servers. A folder that your computer shows already needs none of this: add it like any folder."),
];

const NAMES: &[Step] = &[
    s(&["names"], "The name in your files", "It stands at the top, and you can write your own. Services don't always agree: click “Use” beside the one you like."),
    s(&["names"], "Everything else it is called", "Other languages, studios and their logos are below. Press a line to open it. They are kept in the .wittyinfo file."),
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
    // It fills the window: in the corner that no page has its buttons in.
    pos2(all.right() - size.x - gap, all.top() + gap + 40.0)
}

/// Whether "Tell me more" lies over a page with files.
fn over() -> Id {
    Id::unique("learn-over")
}

impl App {
    /// The first page has two parts, before there are files and after.
    fn tour_steps(&self, key: &str) -> &'static [Step] {
        if key == "rename" && self.starts() { START } else { steps(key) }
    }

    fn tour_seen(&self, key: &str) -> bool {
        self.st.tutorials_seen.contains(key) || key == "rename" && self.starts() && self.st.tutorials_seen.contains("start")
    }

    pub fn learn_over(&self) -> bool {
        self.learn && !self.starts()
    }

    /// "Tell me more" over a page that shows something else.
    fn learn_show(&mut self, ctx: &egui::Context) {
        let mine = ctx.data(|d| d.get_temp::<bool>(over())).unwrap_or(false);
        if !self.learn || self.starts() || !mine {
            // It was left for another page, or files came while it was read.
            self.learn &= self.starts();
            ctx.data_mut(|d| d.insert_temp(over(), false));
            return;
        }
        let all = ctx.content_rect().size();
        egui::Modal::new(Id::unique("learn-page")).frame(Frame::NONE).show(ctx, |ui| {
            ui.set_min_size(all);
            ui.set_max_size(all);
            self.learn_page(ui);
        });
    }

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

    /// `whole`: it was seen to its end.
    fn tour_end(&mut self, key: &str, whole: bool) {
        self.tour = None;
        if key == "rename" && self.starts() {
            self.st.tutorials_seen.insert("start".into());
            if whole {
                return self.changed();
            }
        }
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
            && !self.learn
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.tour_end(key, false);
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
        self.learn_show(ctx);
        if self.learn {
            return;
        }
        let Some(here) = self.tour_here() else { return };
        // Files came in the middle of the first part: on with the second.
        let part = Id::unique("tour-part");
        let begins = self.starts();
        if ctx.data(|d| d.get_temp::<bool>(part)) == Some(true) && !begins && self.tour.is_some_and(|t| t.0 == "rename") {
            self.tour = Some(("rename", 0));
        }
        ctx.data_mut(|d| d.insert_temp(part, begins && here == "rename"));
        // Another page was opened in the middle of one: that was enough of it.
        if let Some((key, _)) = self.tour
            && key != here
        {
            self.tour_end(key, false);
        }
        if self.tour.is_none() {
            // Without files most pages have nothing to point at yet.
            if self.tour_seen(here) || (begins && here != "rename") {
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
        let all = self.tour_steps(key);
        let Some(step) = all.get(n) else { return self.tour_end(key, true) };
        let window = ctx.content_rect();
        let at = step.at.iter().find_map(|a| find(ctx, a)).map(|r| r.intersect(window)).filter(|r| r.is_positive());
        // Something has to be selected for the details to show.
        if at.is_some() && step.at.contains(&"details") && self.sel.is_empty() && !self.view.is_empty() && !matches!(self.tab, Tab::Tools | Tab::Auto) {
            self.pick(0, false, false);
        }
        let id = Id::unique(("tour-card", key));
        let size = ctx.data(|d| d.get_temp::<Vec2>(id)).unwrap_or(vec2(372.0, 150.0));
        let pos = at.map_or_else(|| window.center() - size / 2.0, |r| beside(window, r, size));
        let (mut go, mut skip, mut off, mut more) = (n, false, false, false);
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
            Frame::popup(ui.style()).fill(k.raised).stroke(Stroke::NONE).corner_radius(12).inner_margin(16).show(ui, |ui| {
                ui.set_width(348.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{} of {}", n + 1, all.len())).size(12.0).color(k.dim)).on_hover_text(label(key));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        more = ui.link(RichText::new("Tell me more").size(12.0)).on_hover_text("What the whole app does, with drawings").clicked();
                    });
                });
                ui.label(RichText::new(step.head).font(bold(18.0)));
                ui.add(egui::Label::new(RichText::new(step.text).size(14.0)).wrap());
                if at.is_none() {
                    note(ui, "You will see this part once there are files here.");
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    skip = ui.button("End").on_hover_text("Ends this tutorial (Esc)").clicked();
                    off = ui.button("No more tutorials").on_hover_text("The ? at the top starts one whenever you like").clicked();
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
        if more {
            // The tutorial goes on after it.
            self.learn = true;
            ctx.data_mut(|d| d.insert_temp(over(), !self.starts()));
        } else if off {
            self.tours_off();
        } else if skip || go >= all.len() {
            self.tour_end(key, !skip);
        } else if go != n {
            self.tour = Some((key, go));
            ctx.request_repaint();
        }
    }

    /// Asks on the first visit, in one line where no button of the page is.
    fn tour_offer(&mut self, ctx: &egui::Context, key: &'static str) {
        let (mut yes, mut no, mut never) = (false, false, false);
        let window = ctx.content_rect();
        let id = Id::unique("tour-offer");
        let size = ctx.data(|d| d.get_temp::<Vec2>(id)).unwrap_or(vec2(560.0, 42.0));
        // Under a window that is open, or in the space over it. On a page: over its foot, where the list ends.
        let y = match (find(ctx, "network").or(find(ctx, "names")).filter(|_| matches!(key, "network" | "names")), find(ctx, "do")) {
            (Some(r), _) if window.bottom() - r.bottom() > size.y + 16.0 => r.bottom() + 8.0,
            (Some(r), _) => (r.top() - size.y - 8.0).max(window.top() + 4.0),
            (None, Some(r)) if r.top() > window.center().y => r.top() - size.y - 8.0,
            _ => window.bottom() - size.y - 12.0,
        };
        let x = match find(ctx, "list") {
            Some(r) if !self.modal_open() => r.left() + 8.0,
            _ => window.center().x - size.x / 2.0,
        };
        let r = Area::new(id).order(Order::Tooltip).fixed_pos(pos2(x, y)).constrain(true).show(ctx, |ui| {
            let k = colors(ui);
            Frame::popup(ui.style()).fill(k.raised).stroke(Stroke::NONE).corner_radius(10).inner_margin(egui::Margin::symmetric(12, 7)).show(ui, |ui| {
                ui.interact(ui.max_rect(), Id::unique("tour-offer-in"), Sense::hover());
                ui.horizontal(|ui| {
                    ui.label(format!("New here? See it in {} short steps", self.tour_steps(key).len()));
                    ui.add_space(4.0);
                    yes = primary(ui, "Show me", true).clicked();
                    no = ui.button("No, thanks").clicked();
                    never = ui.button("No more tutorials").on_hover_text("The ? at the top starts one whenever you like").clicked();
                });
            });
        });
        if r.response.rect.size() != size {
            ctx.data_mut(|d| d.insert_temp(id, r.response.rect.size()));
            ctx.request_repaint();
        }
        if yes {
            self.tour = Some((key, 0));
        } else if no {
            self.tour_end(key, false);
        } else if never {
            self.tours_off();
        }
    }
}
