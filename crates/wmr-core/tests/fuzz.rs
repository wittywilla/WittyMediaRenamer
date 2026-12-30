//! A great many odd names: none may stop the program, take long, or lead out of the folder.
mod common;

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use common::Dice;
use wmr_core::chars::{Chars, ODD, Way};
use wmr_core::detect::detect;
use wmr_core::job::{self, Item};
use wmr_core::model::{Info, Kind};
use wmr_core::rename;
use wmr_core::settings::Settings;
use wmr_core::template::{self, FIELDS, Style};

const SEEDS: &[&str] = &[
    "The.Show.S01E02.1080p.WEB-DL.DDP5.1.H.264-GRP.mkv",
    "Show Name - 1x02 - The Title [720p].mp4",
    "[Group] Anime Title - 05v2 (BD 1080p x265 10-bit) [ABCD1234].mkv",
    "[Group] Anime 2nd Season - 05-06 [1080p].mkv",
    "Movie Title (1999) {imdb-tt0000000} [2160p] {edition-Director's Cut}.mkv",
    "2031.A.Paper.Harbour.1968.REMASTERED.4K.HDR.DV.TrueHD.Atmos.7.1.mkv",
    "Daily.Show.2020.01.31.Guest.Name.720p.mkv",
    "31-01-2020 clip.mp4",
    "20200131 - A video title [aB3-dE_6hIj].webm",
    "01 - Artist - Song (Official Music Video).mp3",
    "1-07. Song Title.flac",
    "Super Game (USA, Europe) (En,Fr,De) (Rev 1) (Beta).sfc",
    "Game (Disc 1 of 2) [SLUS-00000].chd",
    "風の町 第3季 第12話.mkv",
    "Сериал - Сезон 1 - Серия 02.avi",
    "Comic Name v02 #013 (2015).cbz",
    "N.O.V.A.X.S01E01E02E03.mkv",
    "www.site.com - Movie.Name.2010.DVDRip.XviD.CD1.avi",
    "Season 2 Episode 14 - Something.mkv",
    "Show.S01.Special.OVA.3.mkv",
    "VTS_01_1.VOB",
    "a.m4b",
    "Author - Book Title (2003).epub",
];
const BITS: &[&str] = &[
    ".",
    "..",
    "...",
    "/",
    "\\",
    ":",
    "*",
    "?",
    "\"",
    "<",
    ">",
    "|",
    " ",
    "  ",
    "\t",
    "\u{0}",
    "\u{7}",
    "\u{1b}[31m",
    "\n",
    "-",
    "_",
    "--",
    "(",
    ")",
    "[",
    "]",
    "{",
    "}",
    "((((",
    "))))",
    "[[[[",
    "]]]]",
    "{{",
    "}}",
    "S",
    "E",
    "s01",
    "e99999",
    "x",
    "1x1",
    "S9999E9999-E9999",
    "0",
    "00000",
    "4294967296",
    "99999999999999999999",
    "1999",
    "(2020)",
    "2160p",
    "x264",
    "WEB",
    "CON",
    "con",
    "NUL",
    "AUX.txt",
    "COM1",
    "LPT9",
    ".CON",
    "COM¹",
    "é",
    "e\u{301}",
    "ß",
    "İ",
    "ı",
    "ſ",
    "K",
    "👩‍👩‍👧",
    "🏴\u{e0067}\u{e0062}",
    "\u{202e}",
    "\u{200b}",
    "\u{feff}",
    "\u{a0}",
    "\u{3000}",
    "\u{85}",
    "\u{2028}",
    "第",
    "話",
    "第1話",
    "¼",
    "٣",
    "１２",
    "½",
    "&",
    "+",
    "#",
    "%20",
    "%2e%2e%2f",
    "$HOME",
    "`id`",
    ";",
    "~",
    "'",
    "!",
    "=",
    ",",
    "the",
    "The",
    "a",
    "of",
    "part 2",
    "cd1",
    "OVA",
    "season",
    "episode",
    "tt1234567",
    "{tmdb-1}",
    "[tvdbid=5]",
    "mkv",
    ".mkv",
    ".mp3",
    ".srt",
    ".nes",
    "AC3.5.1",
    "h.265",
    "- ",
    " -",
    " .",
    ". ",
    "aaaaaaaaaaaaaaaa",
    "a.b.c.d.e.f.g.",
    "A.B.C.D.",
];
const DIRS: &[&str] = &[
    "Season 1",
    "The Show (2019)",
    "S02",
    "Movies",
    "music",
    "Artist",
    "Album (1999)",
    "roms",
    "snes",
    "psx",
    "Specials",
    "..",
    "Downloads",
    "Show.S03.1080p-GRP",
    "Audiobooks",
    "YouTube",
    "Anime",
    "Books",
    "CON",
    "x ",
    "第2季",
    "Creator Videos",
    "arcade",
    "dc",
    "Subs",
];

fn odd(d: &mut Dice) -> String {
    let mut c: Vec<char> = match d.below(8) {
        0 => Vec::new(),
        1 => d.pick(SEEDS).chars().chain(d.pick(SEEDS).chars()).collect(),
        _ => d.pick(SEEDS).chars().collect(),
    };
    for _ in 0..d.below(9) {
        let at = d.below(c.len() + 1);
        match d.below(7) {
            0..=2 => {
                c.splice(at..at, d.pick(BITS).chars());
            }
            3 if !c.is_empty() => {
                let to = (at + d.below(6)).min(c.len());
                c.drain(at..to);
            }
            4 => {
                let from = d.below(c.len() + 1);
                let piece: Vec<char> = c[from..(from + d.below(12)).min(c.len())].to_vec();
                c.splice(at..at, piece);
            }
            5 => {
                let b: Vec<char> = d.pick(BITS).chars().collect();
                (0..d.below(30)).for_each(|_| {
                    c.splice(at..at, b.iter().copied());
                });
            }
            _ => {
                if let Some(x) = char::from_u32(d.below(0x3000) as u32) {
                    c.insert(at, x);
                }
            }
        }
    }
    c.into_iter().collect()
}

/// What Windows takes as a name, which every other system does as well.
fn fine(part: &str) -> Result<(), &'static str> {
    if part.contains(ODD) {
        return Err("a forbidden sign");
    }
    fine_kept(part)
}

/// The same, but for signs that a person wants to keep.
fn fine_kept(part: &str) -> Result<(), &'static str> {
    if part.is_empty() || part == "." || part == ".." {
        return Err("no name");
    }
    if part.contains(['/', '\\']) || part.chars().any(char::is_control) {
        return Err("a forbidden sign");
    }
    if part.ends_with(['.', ' ']) {
        return Err("a dot or space at the end");
    }
    if part.starts_with(' ') {
        return Err("a space at the start");
    }
    if part.len() > 255 {
        return Err("too long");
    }
    let stem = part.split('.').next().unwrap().trim_end().to_uppercase();
    let port = |p: &str| {
        stem.strip_prefix(p).is_some_and(|n| ["1", "2", "3", "4", "5", "6", "7", "8", "9", "¹", "²", "³"].contains(&n))
    };
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str()) || port("COM") || port("LPT") {
        return Err("a name Windows keeps for itself");
    }
    Ok(())
}

fn check(name: &str, from: &str) {
    check_with(name, from, fine);
}

fn check_with(name: &str, from: &str, fine: fn(&str) -> Result<(), &'static str>) {
    for p in name.split('/') {
        fine(p).unwrap_or_else(|e| panic!("{e}: {name:?} from {from:?}"));
    }
    let root = Path::new("/library/out");
    let to = rename::target(Path::new("/in/a.mkv"), root, name);
    assert!(
        to.starts_with(root) && to.components().all(|c| c != Component::ParentDir) && to != root,
        "{to:?} from {from:?}"
    );
}

/// What becomes of odd signs, in every way a person can choose, and with replacements of their own.
fn check_ways(pattern: &str, info: &Info, from: &str, own: &Chars) {
    let render = |c: &Chars| template::render_with(pattern, info, from, c).ok();
    let all: Vec<_> = Way::ALL.iter().map(|w| render(&Chars::new(*w))).collect();
    for (way, name) in Way::ALL.iter().zip(&all) {
        if let Some(n) = name {
            check_with(n, from, if *way == Way::Keep { fine_kept } else { fine });
        }
    }
    if let Some(n) = render(own) {
        check_with(&n, from, if own.way == Way::Keep { fine_kept } else { fine });
    }
}

const PATTERNS: &[&str] = &[
    "{title}: {episode_title}?/<{year}>|{original}",
    "../../{title}/..\\{artist}/{original}",
    "/{original|upper}/ . /{title|dots}.",
    "C:\\{title}\\{original}",
    "{original}",
    "CON/{original|underscores}/NUL.{title}",
    "{title|initial}/{title|article}/{original:09}",
    ".{original}/. {title}",
    "{group}{flags}{edition}/{video_id}{serial}{sxe} \t*{original}*",
];

fn many(seed: u64, n: usize) -> (Duration, String) {
    let mut d = Dice(seed);
    let mut worst = (Duration::ZERO, String::new());
    let patterns: Vec<BTreeMap<String, String>> =
        PATTERNS.iter().map(|p| Kind::ALL.iter().map(|k| (k.key().to_owned(), (*p).to_owned())).collect()).collect();
    for i in 0..n {
        let name = odd(&mut d);
        let mut path = PathBuf::from("/library/in");
        (0..d.below(4)).for_each(|_| path.push(d.pick(DIRS)));
        // As a listing gives it: one name.
        path.push(name.replace(['/', '\0'], "_"));
        let hint = (d.below(3) == 0).then(|| Kind::ALL[d.below(Kind::ALL.len())]);
        let at = Instant::now();
        let info = detect(&path, hint);
        let took = at.elapsed();
        if took > worst.0 {
            worst = (took, name.clone());
        }
        for s in Style::ALL {
            if let Ok(r) = template::render(s.pattern(info.kind), &info, &name) {
                check(&r, &name);
            }
        }
        if let Ok(r) = template::render(PATTERNS[i % PATTERNS.len()], &info, &name) {
            check(&r, &name);
        }
        let mut own = Chars::new(Way::ALL[d.below(3)]);
        (0..d.below(4)).for_each(|_| {
            own.own.insert(ODD[d.below(ODD.len())], (*d.pick(BITS)).to_owned());
        });
        check_ways(PATTERNS[i % PATTERNS.len()], &info, &name, &own);
        check_ways(Style::Witty.pattern(info.kind), &info, &name, &own);
        let st = Settings {
            style: Style::Custom,
            patterns: patterns[i % patterns.len()].clone(),
            chars: own,
            output: "/library/out".into(),
            ..Settings::default()
        };
        let mut item = Item { path: path.clone(), info: Info { locked: false, ..info }, ..Item::default() };
        // Without an odd sign, all ways give one name.
        if job::odd(&item, &st).is_empty() && job::new_path(&item, &st).is_ok_and(|p| p.as_os_str().len() < 120) {
            let of = |w| job::new_path(&Item { chars: Some(Chars::new(w)), ..item.clone() }, &st).ok();
            assert!(of(Way::Plain) == of(Way::Keep) && of(Way::Plain) == of(Way::LookAlike), "{path:?}");
        }
        item.chars = (i % 2 == 0).then(|| Chars::new(Way::ALL[i / 2 % 3]));
        if let Ok(to) = job::new_path(&item, &st) {
            assert!(
                to.starts_with("/library/out") && !to.components().any(|c| c == Component::ParentDir),
                "{to:?} from {path:?}"
            );
        }
    }
    worst
}

#[test]
fn two_hundred_thousand_odd_names() {
    let n = std::env::var("WMR_NAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(200_000) / 4;
    let all: Vec<_> = (1..=4).map(|t| std::thread::spawn(move || many(0x1234_5678_9abc ^ (t * 7919), n))).collect();
    let worst = all.into_iter().map(|t| t.join().expect("no panic")).max().unwrap();
    eprintln!("the slowest of {} names took {:?}: {:?}", n * 4, worst.0, worst.1);
    assert!(worst.0 < Duration::from_millis(500), "{worst:?}");
}

/// Values from a lookup or typed by hand can hold anything.
#[test]
fn odd_values() {
    let mut d = Dice(99);
    for _ in 0..30_000 {
        let mut i = Info { kind: Kind::ALL[d.below(Kind::ALL.len())], ..Info::default() };
        for f in [
            &mut i.title,
            &mut i.episode_title,
            &mut i.date,
            &mut i.edition,
            &mut i.resolution,
            &mut i.group,
            &mut i.language,
            &mut i.artist,
            &mut i.album,
            &mut i.album_artist,
            &mut i.system,
            &mut i.region,
            &mut i.revision,
            &mut i.flags,
            &mut i.serial,
            &mut i.channel,
            &mut i.video_id,
            &mut i.playlist,
        ] {
            if d.below(2) == 0 {
                *f = odd(&mut d);
            }
        }
        i.season = (d.below(2) == 0).then(|| d.roll() as u32);
        i.episodes = (0..d.below(4)).map(|_| d.roll() as u32).collect();
        i.year = (d.below(2) == 0).then(|| d.roll() as i32);
        i.ids.insert("imdb".into(), odd(&mut d));
        for s in Style::ALL {
            if let Ok(r) = template::render(s.pattern(i.kind), &i, "old") {
                check(&r, &format!("{i:?}"));
            }
        }
        let field = format!("{{{}}}", FIELDS[d.below(FIELDS.len())].0);
        for p in [
            field.clone(),
            format!("{}{field}", d.pick(BITS)),
            format!("{field}{}", d.pick(BITS)),
            format!("a/{field}/{field}"),
        ] {
            check_ways(&p, &i, "old", &Chars::default());
            if let Ok(r) = template::render(&p, &i, "old") {
                check(&r, &format!("{p:?} {i:?}"));
            }
        }
    }
}

/// Names made to keep a careless regular expression busy.
#[test]
fn long_and_repeating_names() {
    let mut worst = (Duration::ZERO, String::new());
    for b in BITS
        .iter()
        .chain(&["S01E01-", "E01", "1x01-02-", "[a]", "(a", "a ", "a.", "1 ", "19", "2020 ", "a1", "-1", "x264.", "A."])
    {
        for len in [250, 4_000] {
            for (head, tail) in [("", ""), ("Show ", ".mkv"), ("[", "] 1.mkv"), ("a", " - 01.mkv")] {
                let name = format!("{head}{}{tail}", b.repeat(len / b.len())).replace('/', "_");
                let at = Instant::now();
                let i = detect(Path::new("/x/Season 1").join(&name).as_path(), None);
                let _ = template::render(Style::Witty.pattern(i.kind), &i, &name).map(|r| check(&r, &name));
                let t = at.elapsed();
                if t > worst.0 {
                    worst = (t, format!("{b:?} to {len}"));
                }
            }
        }
    }
    eprintln!("slowest: {worst:?}");
    assert!(worst.0 < Duration::from_secs(2), "{worst:?}");
}
