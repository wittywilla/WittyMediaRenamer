//! The history, records in folders, servers, and logs.

use std::path::Path;

use eframe::egui::{RichText, Ui};
use wmr_core::settings::{Remember, data_dir};
use wmr_core::{log, record};
use wmr_ui::theme::{Icon, colors};
use wmr_ui::widgets::{callout, icon_text};

use crate::Ask;
use crate::parts::{Cx, card, heading, note, pick, pick_folder, section, split, spot, switch};

pub fn page(ui: &mut Ui, cx: &mut Cx<'_>) {
    heading(ui, "History and servers", "What is remembered about your renames, and files on other computers.");
    section(ui, "What is remembered");
    card(ui, |ui| {
        keeping(ui, cx);
        split(ui);
        found(ui, cx);
    });
    section(ui, "The history now");
    clear(ui, cx);
    servers(ui, cx);
}

pub fn keeping(ui: &mut Ui, cx: &mut Cx<'_>) {
    let a = switch(
        ui,
        &mut cx.st.keep_history,
        "Rename history",
        "A list on this computer of every rename, with old and new names. It lets you search and undo them later. When off, \
         earlier renames aren't listed here.",
    );
    split(ui);
    let b = switch(
        ui,
        &mut cx.st.record_files,
        "Record in each folder",
        &format!(
            "A small {} file beside the renamed files, with their old names. It goes along when the folder is moved or \
             shared, so another computer can undo too. Whoever gets the folder can read it.",
            record::FILE
        ),
    );
    split(ui);
    let c = switch(
        ui,
        &mut cx.st.keep_name,
        "Old name in Witty files",
        "The .wittyinfo, .wittyaudio or .wittyplay file says what its file was called at first, however often it is renamed.",
    );
    if a || b || c {
        cx.changed();
    }
}

pub fn found(ui: &mut Ui, cx: &mut Cx<'_>) {
    spot(ui, "Record files that are found", |ui| {
        let all = [
            (Remember::Ask, "Ask", "Ask before adding them to the history"),
            (Remember::Always, "Always import", "Add them to the history at once"),
            (Remember::Never, "Never", "Leave them alone"),
        ];
        if pick(ui, "Record files found", &mut cx.st.import_records, &all) {
            cx.changed();
        }
        note(ui, "What to do when an added folder has a record that isn't in the history.");
    });
}

fn clear(ui: &mut Ui, cx: &mut Cx<'_>) {
    ui.horizontal(|ui| {
        spot(ui, "Import a folder", |ui| {
            let b = ui.add_enabled_ui(cx.st.keep_history, |ui| icon_text(ui, Icon::Folder, "Import a folder…")).inner;
            if b.on_hover_text("Adds the renames in its record file to the history").clicked()
                && let Some(p) = pick_folder("")
            {
                cx.asks.push(Ask::ImportFolder(p));
            }
        });
        spot(ui, "Clear history", |ui| {
            ui.add_enabled_ui(!cx.held.clearing, |ui| {
                if icon_text(ui, Icon::Cross, "Clear history…").clicked() {
                    cx.held.clearing = true;
                }
            });
        });
    });
    if cx.held.clearing {
        let k = colors(ui);
        callout(ui, k.bad, |ui| {
            ui.label("Clear the whole history? Your files stay as they are, but earlier renames can't be undone from here. This can't be taken back.");
            ui.horizontal(|ui| {
                if ui.button("Keep it").clicked() {
                    cx.held.clearing = false;
                }
                if ui.button(RichText::new("Clear it").color(k.bad)).clicked() {
                    cx.held.clearing = false;
                    cx.asks.push(Ask::ClearHistory);
                }
            });
        });
    }
}

fn servers(ui: &mut Ui, cx: &mut Cx<'_>) {
    spot(ui, "Network servers", |ui| {
        section(ui, "Network servers");
        note(ui, "Files on SMB, NFS, SFTP, FTP and WebDAV servers can be renamed where they are.");
        ui.horizontal(|ui| {
            if icon_text(ui, Icon::Gear, "Servers…").clicked() {
                cx.asks.push(Ask::OpenNetwork);
            }
            let n = cx.st.sites.len();
            note(ui, &if n == 1 { "1 server is set up".into() } else { format!("{n} servers are set up") });
        });
    });
}

fn path_card(ui: &mut Ui, p: &Path) {
    let t = RichText::new(p.display().to_string()).monospace();
    card(ui, |ui| ui.add(eframe::egui::Label::new(t).wrap()));
}

pub fn logs(ui: &mut Ui, cx: &mut Cx<'_>) {
    heading(ui, "Logs", "What happened, for when something goes wrong.");
    log_folder(ui, cx);
    data(ui, cx);
    log_about(ui);
}

fn log_folder(ui: &mut Ui, cx: &mut Cx<'_>) {
    let k = colors(ui);
    let now = log::dir();
    let chosen = cx.st.log_dir.trim().to_owned();
    spot(ui, "Log folder", |ui| {
        section(ui, "Logs and crash reports");
        if !chosen.is_empty() && now != Path::new(&chosen) {
            callout(ui, k.warn, |ui| {
                ui.label(RichText::new("The chosen log folder isn't there").color(k.warn));
                note(
                    ui,
                    &format!(
                        "{chosen} can't be found or written to. Until it can, logs go to the folder below. Connect its drive and try again, or choose another."
                    ),
                );
                if ui.button("Try again").clicked() {
                    cx.asks.push(Ask::RestartLog);
                }
            });
        }
        path_card(ui, &now);
        ui.horizontal(|ui| {
            if icon_text(ui, Icon::Folder, "Open").clicked() {
                cx.asks.push(Ask::OpenFolder(now.clone()));
            }
            if ui.button("Choose another…").clicked()
                && let Some(p) = pick_folder(&chosen)
            {
                cx.st.log_dir = p.to_string_lossy().into_owned();
                cx.changed();
                cx.asks.push(Ask::RestartLog);
            }
            if ui.add_enabled(!chosen.is_empty(), eframe::egui::Button::new("Back to the default")).clicked() {
                cx.st.log_dir.clear();
                cx.changed();
                cx.asks.push(Ask::RestartLog);
            }
        });
    });
}

fn log_about(ui: &mut Ui) {
    section(ui, "What the logs hold");
    for t in [
        "WittyMediaRenamer.log says what was done and what went wrong: first in plain words with what to do, then the technical part.",
        "crash-(date).txt is written when the program makes a mistake of its own.",
        "The newest 10 of each are kept, and a log is at most 5 MB.",
        "Your keys are left out. File names are not, so read a log before you pass it on. Nothing is sent anywhere.",
    ] {
        note(ui, t);
    }
}

fn data(ui: &mut Ui, cx: &mut Cx<'_>) {
    spot(ui, "Settings folder", |ui| {
        section(ui, "Settings and history");
        path_card(ui, data_dir());
        ui.horizontal(|ui| {
            if icon_text(ui, Icon::Folder, "Open").clicked() {
                cx.asks.push(Ask::OpenFolder(data_dir().to_path_buf()));
            }
            note(ui, whereabouts(cx.held.portable));
        });
    });
}

pub fn whereabouts(portable: bool) -> &'static str {
    if portable {
        "Beside the program: move both together and everything comes along."
    } else {
        "In the system's own place for app data. Updating or removing the program leaves it there."
    }
}
