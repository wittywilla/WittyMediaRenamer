//! Preferences, first-run setup and credits. Nothing here is slow or reaches outside: such things are asked for with
//! [`Ask`], and the answers are given back with [`Prefs::tools`] and [`Prefs::signed_in`].

mod credits;
mod files;
pub mod general;
mod keys;
mod names;
pub mod naming;
mod pace;
mod parts;
mod setup;
mod tools;
pub mod tutorials;

use std::collections::BTreeMap;
use std::path::PathBuf;

use eframe::egui::{self, Align, Button, Key, Layout, Modifiers, RichText, ScrollArea, Ui, vec2};
use wmr_core::convert::Parts;
use wmr_core::settings::Settings;
use wmr_ui::theme::colors;
use wmr_ui::widgets::{edit, named};

pub use names::full as every_value;
pub use setup::Setup;

use parts::{Cx, Held, note, seek};

/// The programs in use, by name (`ffmpeg`, `ffprobe`, `HandBrakeCLI`), each with its path and version.
pub type Versions = BTreeMap<&'static str, Option<(PathBuf, String)>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    General,
    Names,
    Keys,
    Files,
    Tutorials,
    Details,
    Pace,
    Tools,
    Logs,
    Credits,
}

impl Page {
    pub const ALL: [Page; 10] = [
        Page::General,
        Page::Names,
        Page::Keys,
        Page::Files,
        Page::Tutorials,
        Page::Details,
        Page::Pace,
        Page::Tools,
        Page::Logs,
        Page::Credits,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Page::General => "General",
            Page::Keys => "Accounts",
            Page::Files => "History and servers",
            Page::Details => "Details",
            Page::Pace => "Pauses",
            Page::Tools => "Tools",
            Page::Names => "Names",
            Page::Tutorials => "Tutorials",
            Page::Logs => "Logs",
            Page::Credits => "Credits",
        }
    }
}

/// What the pages ask of the app.
#[derive(Clone, PartialEq)]
pub enum Ask {
    /// The settings changed: save and use them. Comes with every key typed, and before anything else asked with it.
    Changed,
    /// Look for the programs again, then call `tools`.
    CheckTools,
    /// Sign in to OpenSubtitles, then call `signed_in`.
    SignIn {
        key: String,
        user: String,
        password: String,
    },
    /// Start the tutorial with this key.
    Tutorial(&'static str),
    /// Open the network servers window.
    OpenNetwork,
    /// Show a folder in the system's file manager.
    OpenFolder(PathBuf),
    /// Add the renames recorded in this folder to the history.
    ImportFolder(PathBuf),
    ClearHistory,
    /// The log folder changed: call `log::start` with the settings.
    RestartLog,
}

impl std::fmt::Debug for Ask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Ask::Changed => f.write_str("Changed"),
            Ask::Tutorial(k) => write!(f, "Tutorial({k})"),
            Ask::CheckTools => f.write_str("CheckTools"),
            // Never the key or the password.
            Ask::SignIn { .. } => f.write_str("SignIn"),
            Ask::OpenNetwork => f.write_str("OpenNetwork"),
            Ask::OpenFolder(p) => f.debug_tuple("OpenFolder").field(p).finish(),
            Ask::ImportFolder(p) => f.debug_tuple("ImportFolder").field(p).finish(),
            Ask::ClearHistory => f.write_str("ClearHistory"),
            Ask::RestartLog => f.write_str("RestartLog"),
        }
    }
}

/// Every setting, with the words it is found by besides its own.
const INDEX: &[(Page, &str, &str)] = &[
    (Page::General, "Where do you watch?", "plex jellyfin emby kodi wittymediaserver player media server"),
    (Page::General, "Search as files are added", "automatic look up online titles"),
    (Page::General, "Layout", "covers compact posters list window arrange interface"),
    (Page::General, "Text size", "larger bigger font zoom scale accessibility"),
    (Page::General, "Theme", "light dark look color appearance mint graphite teal indigo paper"),
    (Page::General, "Row height", "compact comfortable poster density large small rows"),
    (Page::General, "Titles in", "language english romaji japanese original"),
    (Page::Details, "Titles in other languages", "translation alternative names localized"),
    (Page::Details, "Names at every service", "tmdb tvdb wikidata alternative scraper"),
    (
        Page::General,
        "How it is saved",
        "details files metadata wittyinfo nfo standard kodi jellyfin plex both together none one separate form",
    ),
    (
        Page::General,
        "Save with each video",
        "info pictures subtitles languages opt out story cast ratings poster artwork fanart cover nothing",
    ),
    (Page::Details, "Everything found", "all metadata scrape studio network logo titles complete"),
    (Page::Details, "Logos", "pictures artwork network studio label distributor publisher channel wikimedia"),
    (Page::Details, "Subtitle languages", "subs translation types hearing impaired sdh deaf forced"),
    (Page::General, "Renamed files go to", "output folder destination"),
    (Page::Details, "Converted files go to", "output folder destination convert"),
    (Page::Details, "Read video quality", "resolution codec ffprobe streams"),
    (Page::Keys, "TMDB", "api key movies the movie database"),
    (Page::Keys, "TheTVDB", "api key pin tv shows subscriber"),
    (Page::Keys, "OpenSubtitles", "api key sign in password account login subtitles"),
    (Page::Keys, "SubDL", "api key subtitles"),
    (Page::Keys, "SubSource", "api key subtitles"),
    (Page::Keys, "ChapterDB", "api key chapters"),
    (
        Page::Keys,
        "No key needed",
        "subvault tvmaze wikidata anilist musicbrainz youtube introdb aniskip sponsorblock libretro sources",
    ),
    (Page::Files, "Rename history", "database undo keep privacy"),
    (Page::Files, "Record in each folder", "wittymediarenamer file undo privacy"),
    (Page::Files, "Old name in Witty files", "wittyinfo wittyaudio wittyplay original file name preserve keep privacy"),
    (Page::Files, "Record files that are found", "import ask always never"),
    (Page::Files, "Import a folder", "record history"),
    (Page::Files, "Clear history", "delete remove privacy"),
    (Page::Files, "Network servers", "smb nfs sftp ftp webdav nas"),
    (Page::Pace, "Pauses between files", "wait pace speed slow automatic off drive"),
    (Page::Pace, "Pauses by place", "ssd hard disk usb smb nfs sftp ftp webdav wait rest preset"),
    (Page::Tools, "FFmpeg", "program path version convert"),
    (Page::Tools, "ffprobe", "program path version"),
    (Page::Tools, "HandBrake", "program path version convert"),
    (Page::Tools, "VLC", "preview play watch video player"),
    (Page::Tools, "Nonfree parts", "ffmpeg fdk aac license build"),
    (Page::Names, "Naming style", "plex jellyfin emby kodi pattern folders"),
    (Page::Names, "Video format", "codec x264 x265 h264 h265 hevc av1 keep preserve string"),
    (Page::Names, "Odd characters", "special colon question mark slash quote replace windows plain look-alike keep"),
    (Page::Names, "Patterns", "own custom template preset save edit movie episode music game"),
    (Page::Tutorials, "Tutorials", "help guide how to learn show me around skip first time newcomer"),
    (Page::Logs, "Log folder", "crash report path troubleshooting"),
    (Page::Logs, "Settings folder", "data portable where"),
    (Page::Credits, "License", "agpl source"),
    (Page::Credits, "License texts", "third party open source libraries credits"),
];

fn hits(words: &str) -> Vec<(Page, &'static str)> {
    let w = words.to_lowercase();
    let of = |(p, l, more): &(Page, &'static str, &str)| {
        let all = format!("{} {l} {more}", p.label()).to_lowercase();
        // "subtitles" also finds "subtitle".
        w.split_whitespace().all(|x| all.contains(x.strip_suffix('s').unwrap_or(x))).then_some((*p, *l))
    };
    INDEX.iter().filter_map(of).collect()
}

/// The Preferences: a list of pages, the page, and a search.
pub struct Prefs {
    held: Held,
    find: String,
}

impl Prefs {
    pub fn new(st: &Settings) -> Prefs {
        Prefs { held: Held::new(st), find: String::new() }
    }

    /// The answer to [`Ask::CheckTools`].
    pub fn tools(&mut self, parts: Parts, versions: Versions) {
        self.held.tools(parts, versions);
    }

    /// The answer to [`Ask::SignIn`]: what OpenSubtitles gave, or why not. It is put in the settings at the next `show`.
    pub fn signed_in(&mut self, r: Result<String, String>) {
        self.held.signed_in(r);
    }

    /// Fills what it is given.
    pub fn show(&mut self, ui: &mut Ui, st: &mut Settings, page: &mut Page) -> Vec<Ask> {
        let mut asks = Vec::new();
        self.held.take_token(st, &mut asks);
        let size = ui.available_size();
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 24.0;
            ui.allocate_ui_with_layout(vec2(164.0, size.y), Layout::top_down_justified(Align::Min), |ui| {
                ui.set_width(164.0);
                self.list(ui, page);
            });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.set_height(size.y);
                // Not so wide that a line is hard to follow.
                ui.set_max_width(ui.available_width().min(880.0));
                let mut cx = Cx { st, asks: &mut asks, held: &mut self.held };
                body(ui, &mut cx, *page);
            });
        });
        asks
    }

    fn list(&mut self, ui: &mut Ui, page: &mut Page) {
        let size = ui.available_size();
        let r = ui.add(
            edit(&mut self.find).min_size(vec2(0.0, 32.0)).align(egui::Align2::LEFT_CENTER).hint_text("Find a setting"),
        );
        named(&r, "Find a setting");
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            r.request_focus();
        }
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        let row = vec2(0.0, if size.y < 520.0 { 28.0 } else { 32.0 });
        let small = |ui: &mut Ui, t: &str| {
            let c = colors(ui).faint;
            ui.add_space(8.0);
            ui.label(RichText::new(t).size(12.0).color(c));
        };
        if self.find.trim().is_empty() {
            for p in Page::ALL {
                if p == Page::Details {
                    small(ui, "Advanced");
                }
                let b = Button::selectable(*page == p, (RichText::new(p.label()).size(14.0), egui::Atom::grow()));
                if ui.add(b.stroke(egui::Stroke::NONE).corner_radius(8).min_size(row)).clicked() {
                    *page = p;
                }
            }
            return;
        }
        let all = hits(&self.find);
        if all.is_empty() {
            note(ui, "No setting has these words.");
        }
        let first = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let mut go = all.first().copied().filter(|_| first);
        ScrollArea::vertical().id_salt("hits").auto_shrink(false).show(ui, |ui| {
            let mut last = None;
            for (p, l) in all {
                if last != Some(p) {
                    last = Some(p);
                    small(ui, p.label());
                }
                if ui
                    .add(
                        Button::selectable(false, (l, egui::Atom::grow()))
                            .stroke(egui::Stroke::NONE)
                            .corner_radius(8)
                            .min_size(row)
                            .truncate(),
                    )
                    .clicked()
                {
                    go = Some((p, l));
                }
            }
        });
        if let Some((p, l)) = go {
            *page = p;
            seek(ui, l);
        }
    }
}

fn body(ui: &mut Ui, cx: &mut Cx<'_>, page: Page) {
    // This one scrolls by itself.
    if page == Page::Credits {
        return credits::page(ui, cx);
    }
    ScrollArea::vertical().id_salt(page.label()).auto_shrink(false).show(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin { right: 12, ..Default::default() }).show(ui, |ui| match page {
            Page::General => general::page(ui, cx),
            Page::Details => general::details_page(ui, cx),
            Page::Keys => keys::page(ui, cx),
            Page::Files => files::page(ui, cx),
            Page::Pace => pace::page(ui, cx),
            Page::Tools => tools::page(ui, cx),
            Page::Tutorials => tutorials::page(ui, cx),
            Page::Logs => files::logs(ui, cx),
            Page::Names => names::page(ui, cx),
            Page::Credits => {}
        });
    });
}

#[cfg(test)]
mod tests;
