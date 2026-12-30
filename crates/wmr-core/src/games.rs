//! Names games by what they are: a checksum looked up in the No-Intro and Redump lists.

use crate::disk::{self, File};
use std::collections::HashMap;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

use crate::lookup::{Found, Source};
use crate::model::{Info, Kind};
use crate::text::{ext_of, rx};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Game {
    pub name: String,
    pub rom: String,
    pub serial: String,
}

#[derive(Debug, Default)]
pub struct List {
    by_crc: HashMap<u32, Game>,
    by_serial: HashMap<String, Game>,
}

impl List {
    pub fn len(&self) -> usize {
        self.by_crc.len()
    }
    pub fn is_empty(&self) -> bool {
        self.by_crc.is_empty()
    }
}

fn serial_key(s: &str) -> String {
    s.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_uppercase()
}

/// Reads a list, in ClrMamePro's form or as Logiqx XML.
pub fn parse(text: &str) -> List {
    let mut l = List::default();
    let mut add = |g: Game, crc: &str| {
        // Each serial gets a copy of the game: a line of a million of them would fill the memory.
        if g.name.len() > 1000 || g.rom.len() > 1000 || g.serial.len() > 400 {
            return;
        }
        for s in g.serial.split(',').map(serial_key).filter(|s| s.len() > 3) {
            l.by_serial.entry(s).or_insert_with(|| g.clone());
        }
        if let Ok(c) = u32::from_str_radix(crc, 16) {
            l.by_crc.entry(c).or_insert(g);
        }
    };
    if text.trim_start().starts_with('<') {
        rx!(GAME, r#"(?s)<(?:game|machine)\s[^>]*?name="([^"]*)".*?</(?:game|machine)>"#);
        rx!(ROM, r#"<rom\s([^>]*)>"#);
        rx!(ATTR, r#"(\w+)="([^"]*)""#);
        let un = |s: &str| {
            s.replace("&apos;", "'")
                .replace("&quot;", "\"")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&amp;", "&")
        };
        for g in GAME.captures_iter(text) {
            for r in ROM.captures_iter(&g[0]) {
                let a: HashMap<String, String> =
                    ATTR.captures_iter(&r[1]).map(|a| (a[1].to_lowercase(), un(&a[2]))).collect();
                let get = |k: &str| a.get(k).cloned().unwrap_or_default();
                add(Game { name: un(&g[1]), rom: get("name"), serial: get("serial") }, &get("crc"));
            }
        }
        return l;
    }
    rx!(NAME, r#"^\s*name\s+"(.*)"\s*$"#);
    rx!(SERIAL, r#"serial\s+"([^"]*)""#);
    rx!(ROM_LINE, r#"^\s*rom\s*\(\s*name\s+"([^"]*)".*?\bcrc\s+"?([0-9A-Fa-f]{1,8})"#);
    let (mut name, mut serial) = (String::new(), String::new());
    for line in text.lines() {
        if line.starts_with("game") || line.starts_with("machine") {
            name.clear();
            serial.clear();
        } else if let Some(m) = NAME.captures(line) {
            name = m[1].to_owned();
        } else if let Some(m) = ROM_LINE.captures(line) {
            let s = SERIAL.captures(line).map_or(serial.clone(), |s| s[1].to_owned());
            add(Game { name: name.clone(), rom: m[1].to_owned(), serial: s }, &m[2]);
        } else if let Some(m) = SERIAL.captures(line) {
            serial = m[1].to_owned();
        }
    }
    l
}

static LISTS: LazyLock<Mutex<HashMap<String, Arc<List>>>> = LazyLock::new(Mutex::default);

pub fn lists_dir() -> PathBuf {
    crate::settings::data_dir().join("game-lists")
}

/// A console's lists: those kept beside the app, fetched when missing, and any a person put in the folder themselves
/// under the console's id (`game-lists/snes/*.dat`).
pub fn list(system: &str) -> Result<Arc<List>, String> {
    if let Some(l) = LISTS.lock().unwrap_or_else(|e| e.into_inner()).get(system) {
        return Ok(l.clone());
    }
    // It becomes a folder's name.
    if system.is_empty() || !system.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Err("There is no such console".into());
    }
    let dir = lists_dir().join(system);
    disk::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut problem = None;
    for name in crate::consoles::game_lists(system) {
        let file = dir.join(format!("{}.dat", name.replace('/', " - ")));
        if disk::exists(&file) {
            continue;
        }
        let url = format!(
            "https://raw.githubusercontent.com/libretro/libretro-database/master/metadat/{}.dat",
            name.split('/').map(crate::net::enc).collect::<Vec<_>>().join("/")
        );
        match crate::net::fetch(&crate::net::Ask { url: &url, headers: &[], body: None }, 128 << 20) {
            Ok(b) => crate::settings::write_whole(&file, &b, false).map_err(|e| e.to_string())?,
            Err(e) => problem = Some(e),
        }
    }
    let mut all = List::default();
    for e in disk::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| ext_of(&e.file_name().to_string_lossy()) == "dat")
    {
        if let Some(b) = crate::probe::read_small(&e.path(), 256 << 20) {
            let l = parse(&String::from_utf8_lossy(&b));
            all.by_crc.extend(l.by_crc);
            all.by_serial.extend(l.by_serial);
        }
    }
    if all.is_empty() {
        return Err(problem.unwrap_or_else(|| "There is no game list for this console".into()));
    }
    let all = Arc::new(all);
    // One that is missing a part is asked for again next time.
    if problem.is_none() {
        LISTS.lock().unwrap_or_else(|e| e.into_inner()).insert(system.to_owned(), all.clone());
    }
    Ok(all)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sum {
    pub crc: u32,
    pub size: u64,
    /// `file`, or `without-header` for a dump with a copier's or emulator's header, which the lists leave out.
    pub of: &'static str,
}

fn crc_from(f: &mut File, skip: u64) -> Option<(u32, u64)> {
    f.seek(SeekFrom::Start(skip)).ok()?;
    let mut r = BufReader::with_capacity(1 << 20, f);
    let mut h = crc32fast::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut size = 0;
    loop {
        let n = r.read(&mut buf).ok()?;
        if n == 0 {
            return Some((h.finalize(), size));
        }
        h.update(&buf[..n]);
        size += n as u64;
    }
}

/// The checksum the lists have for a file. Nothing for a disc image too large to read just for a name.
pub fn sums(path: &Path, system: &str) -> Option<Sum> {
    if ext_of(&path.to_string_lossy()) == "zip" {
        let (_, size, crc) = crate::probe::zip_single(path)?;
        return Some(Sum { crc, size, of: "file" });
    }
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len > 1 << 30 {
        return None;
    }
    let mut head = [0u8; 16];
    let _ = f.read(&mut head).ok()?;
    let skip = match system {
        "nes" if head.starts_with(b"NES\x1a") => 16,
        "nes" if head.starts_with(b"FDS\x1a") => 16,
        "snes" if len % 1024 == 512 => 512,
        "lynx" if head.starts_with(b"LYNX") => 64,
        "a7800" if head[1..].starts_with(b"ATARI7800") => 128,
        _ => 0,
    };
    let (crc, size) = crc_from(&mut f, skip)?;
    Some(Sum { crc, size, of: if skip > 0 { "without-header" } else { "file" } })
}

/// N64 dumps come in three byte orders; the lists have the first.
fn n64_crc(path: &Path) -> Option<u32> {
    let mut b = crate::probe::read_small(path, 80 << 20).filter(|b| b.len() > 4)?;
    match b[..4] {
        [0x37, 0x80, 0x40, 0x12] => b.as_chunks_mut::<2>().0.iter_mut().for_each(|c| c.swap(0, 1)),
        [0x40, 0x12, 0x37, 0x80] => b.as_chunks_mut::<4>().0.iter_mut().for_each(|c| c.reverse()),
        _ => return None,
    }
    Some(crc32fast::hash(&b))
}

/// Finds a game in its console's lists: by serial for a disc, else by checksum.
pub fn identify(path: &Path, info: &Info) -> Result<Vec<Found>, String> {
    if info.system.is_empty() || info.locked {
        return Ok(Vec::new());
    }
    let l = list(&info.system)?;
    identify_in(&l, path, info)
}

pub fn identify_in(l: &List, path: &Path, info: &Info) -> Result<Vec<Found>, String> {
    let by_serial = Some(serial_key(&info.serial)).filter(|s| s.len() > 3).and_then(|s| l.by_serial.get(&s));
    let hit = by_serial.cloned().or_else(|| {
        let sum = sums(path, &info.system)?;
        l.by_crc
            .get(&sum.crc)
            .cloned()
            .or_else(|| (info.system == "n64").then(|| n64_crc(path)).flatten().and_then(|c| l.by_crc.get(&c).cloned()))
    });
    Ok(hit
        .map(|g| Found {
            source: Source::GameList,
            id: g.name.clone(),
            kind: Kind::Game,
            title: g.name,
            score: 1.0,
            full: true,
            ..Found::default()
        })
        .into_iter()
        .collect())
}

/// Takes a list's name for a game apart into its fields.
pub fn take(info: &mut Info, f: &Found) {
    let keep = (info.system.clone(), info.serial.clone(), info.disc);
    for s in [&mut info.region, &mut info.language, &mut info.revision, &mut info.flags] {
        s.clear();
    }
    info.disc = None;
    crate::detect::game_name(&f.title, info);
    (info.system, info.serial) = (keep.0, keep.1);
    // A serial names the first disc of a set; the file's own name says which this is.
    info.disc = info.disc.or(keep.2);
    info.confidence = 100;
    info.note("Its checksum or serial is in the game list");
}
