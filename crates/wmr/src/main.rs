// Opened from a menu, no black window comes along. For the command line, package.py makes a second copy.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod auto;
mod auto_edit;
#[cfg(test)]
mod auto_tests;
mod bars;
mod calm;
mod covers;
mod cli;
mod foot;
mod gaps_page;
mod groups;
mod guide;
#[cfg(test)]
mod guide_tests;
mod inside;
mod issues;
mod keys;
mod layout;
mod learn;
mod ledger;
mod logos;
mod saves;
mod names;
mod results;
mod run;
#[cfg(all(test, debug_assertions))]
mod results_tests;
mod side;
mod splice;
mod start;
mod subs_page;
#[cfg(test)]
mod layout_tests;
#[cfg(test)]
mod tests;
#[cfg(all(test, debug_assertions))]
mod tools_tests;
#[cfg(test)]
mod tour_tests;
mod table;
mod tools_page;
mod tour;
mod work;

use clap::Parser;
use wmr_core::{log, rename, settings::Settings};

const HELPER: &str = "--preview-helper";

/// Where VLC may lie in the portable folder.
fn tools() -> Vec<std::path::PathBuf> {
    let home = wmr_core::tools::home();
    vec![home.join("tools"), home]
}

fn player(ctx: &eframe::egui::Context) -> Option<Box<dyn wmr_preview::Player>> {
    wmr_preview::vlc::find(&tools())?;
    let wake = ctx.clone();
    let make = || {
        let mut c = wmr_core::tools::command(&std::env::current_exe().unwrap_or_default());
        c.arg(HELPER);
        c
    };
    Some(Box::new(wmr_preview::remote::Remote::new("VLC", make, move || wake.request_repaint())))
}

fn window(st: Settings, open: Vec<std::path::PathBuf>) -> Result<(), String> {
    let icon = wmr_ui::theme::app_icon();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("WittyMediaRenamer")
            // The name of the menu entry, so that Linux shows the app's icon.
            .with_app_id("com.wittywilla.WittyMediaRenamer")
            .with_inner_size([1240.0, 760.0])
            .with_min_inner_size([900.0, 560.0])
            .with_icon(icon),
        ..Default::default()
    };
    let make = move |cc: &eframe::CreationContext<'_>| -> Result<Box<dyn eframe::App>, Box<dyn std::error::Error + Send + Sync>> {
        let preview = wmr_panes::Preview::new(player(&cc.egui_ctx));
        Ok(Box::new(app::App::new(&cc.egui_ctx, st, open, preview)))
    };
    eframe::run_native("WittyMediaRenamer", options, Box::new(make)).map_err(|e| e.to_string())
}

fn main() -> std::process::ExitCode {
    // This program again, only to play: a broken video can't take the window with it.
    if std::env::args().nth(1).as_deref() == Some(HELPER) {
        wmr_preview::vlc::helper(wmr_preview::vlc::find(&tools()));
        return 0.into();
    }
    let args = cli::Args::parse();
    args.use_data();
    let st = Settings::load();
    st.use_tools();
    log::start(&st);
    log::catch_crashes();
    for b in rename::recover() {
        if let Some(mut db) = cli::history(&st)
            && db.save(&b).is_ok()
        {
            rename::settle(&b);
        }
    }
    match args.command {
        Some(c) => match cli::run(c, st) {
            Ok(()) => 0.into(),
            Err(e) => {
                log::failure("The command didn't finish", &e);
                eprintln!("{e}");
                1.into()
            }
        },
        None => {
            log::begin();
            match window(st, args.open) {
                Ok(()) => 0.into(),
                Err(e) => {
                    log::failure("The window couldn't be opened", &e);
                    eprintln!("The window couldn't be opened: {e}");
                    1.into()
                }
            }
        }
    }
}
