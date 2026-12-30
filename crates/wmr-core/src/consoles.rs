//! The consoles WittyPlay knows (ids, folder names and file endings are its own), and which game list covers each.

use std::sync::LazyLock;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct Console {
    pub id: String,
    pub name: String,
    pub short: String,
    /// Endings only this console uses.
    pub ext: Vec<String>,
    /// Endings it shares with others.
    pub shared: Vec<String>,
    /// Folder names, without spaces or punctuation.
    pub aliases: Vec<String>,
}

pub static CONSOLES: LazyLock<Vec<Console>> =
    LazyLock::new(|| serde_json::from_str(include_str!("data/consoles.json")).unwrap_or_default());

pub const ARCADE: &str = "arcade";
const ARCADE_FOLDERS: [&str; 8] = ["arcade", "mame", "fbneo", "fba", "finalburnneo", "neogeo", "naomi", "cps2"];

pub fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

pub fn by_id(id: &str) -> Option<&'static Console> {
    CONSOLES.iter().find(|c| c.id == id)
}

pub fn by_ext(ext: &str) -> Option<&'static Console> {
    CONSOLES.iter().find(|c| c.ext.iter().any(|e| e == ext))
}

pub fn is_shared_ext(ext: &str) -> bool {
    CONSOLES.iter().any(|c| c.shared.iter().any(|e| e == ext))
}

/// The console a folder's name means.
pub fn by_folder(name: &str) -> Option<&'static str> {
    let n = squash(name);
    if ARCADE_FOLDERS.contains(&n.as_str()) {
        return Some(ARCADE);
    }
    CONSOLES.iter().find(|c| c.aliases.contains(&n)).map(|c| c.id.as_str())
}

/// The No-Intro and Redump lists for a console, as libretro publishes them.
pub fn game_lists(id: &str) -> &'static [&'static str] {
    match id {
        "nes" => {
            &["no-intro/Nintendo - Nintendo Entertainment System", "no-intro/Nintendo - Family Computer Disk System"]
        }
        "snes" => &["no-intro/Nintendo - Super Nintendo Entertainment System", "no-intro/Nintendo - Satellaview"],
        "gb" => &["no-intro/Nintendo - Game Boy", "no-intro/Nintendo - Game Boy Color"],
        "gba" => &["no-intro/Nintendo - Game Boy Advance"],
        "md" => &["no-intro/Sega - Mega Drive - Genesis"],
        "sms" => &["no-intro/Sega - Master System - Mark III"],
        "gg" => &["no-intro/Sega - Game Gear"],
        "ps1" => &["redump/Sony - PlayStation"],
        "pce" => &["no-intro/NEC - PC Engine - TurboGrafx 16", "redump/NEC - PC Engine CD - TurboGrafx-CD"],
        "a2600" => &["no-intro/Atari - 2600"],
        "a7800" => &["no-intro/Atari - 7800"],
        "lynx" => &["no-intro/Atari - Lynx"],
        "ws" => &["no-intro/Bandai - WonderSwan", "no-intro/Bandai - WonderSwan Color"],
        "ngp" => &["no-intro/SNK - Neo Geo Pocket", "no-intro/SNK - Neo Geo Pocket Color"],
        "vb" => &["no-intro/Nintendo - Virtual Boy"],
        "n64" => &["no-intro/Nintendo - Nintendo 64"],
        "nds" => &["no-intro/Nintendo - Nintendo DS"],
        "3ds" => &["no-intro/Nintendo - Nintendo 3DS"],
        "ps2" => &["redump/Sony - PlayStation 2"],
        "psp" => &["redump/Sony - PlayStation Portable", "no-intro/Sony - PlayStation Portable"],
        "dc" => &["redump/Sega - Dreamcast"],
        "gc" => &["redump/Nintendo - GameCube"],
        "wii" => &["redump/Nintendo - Wii"],
        "ps3" => &["redump/Sony - PlayStation 3"],
        "xbox" => &["redump/Microsoft - Xbox"],
        _ => &[],
    }
}
