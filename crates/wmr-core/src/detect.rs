//! Reads what a file is from its name, its folders and, where that says too little, its first bytes.
//!
//! The name is read in one pass over marks: every quality tag, episode number and year is found with its place, and
//! the title is what stands before the first of them. A word that is also a plain word ("Extended", "Proper") only
//! counts as a tag after something that can't be one.

use crate::disk;
use std::path::Path;

use regex::Regex;

use crate::consoles;
use crate::model::{Info, Kind};
use crate::text::{self, once, rx, spaced, tidy};

pub const VIDEO: &[&str] = &[
    "mkv", "mp4", "m4v", "mov", "avi", "wmv", "ts", "m2ts", "mts", "webm", "flv", "mpg", "mpeg", "vob", "ogv", "ogm",
    "3gp", "divx", "rmvb", "rm", "asf", "f4v", "mk3d", "m2v", "wtv", "dvr-ms",
];
pub const AUDIO: &[&str] = &[
    "mp3", "flac", "m4a", "aac", "ogg", "oga", "opus", "wav", "wma", "aiff", "aif", "alac", "ape", "wv", "mka", "dsf",
    "dff", "tta", "mpc",
];
pub const SUBTITLE: &[&str] = &["srt", "ass", "ssa", "vtt", "sub", "idx", "sup", "smi", "ttml", "mks"];
pub const BOOK: &[&str] = &["epub", "pdf", "cbz", "cbr", "cb7", "cbt", "mobi", "azw3", "azw", "fb2"];
pub const DISC: &[&str] = &["iso", "img", "nrg", "mdf"];
const ARCHIVE: &[&str] = &["zip", "7z"];

rx!(SITE, r"(?i)^\s*(?:\[\s*)?(?:www\.)[\w-]+(?:\.[a-z]{2,6}){1,2}(?:\s*\])?\s*[-_ ]*");
rx!(SITE_TAG, r"(?i)[\[(]\s*(?:www\.)?[\w-]+\.(?:com|net|org|to|tv|me|cc|info|io|se|ag|mx|lol)\s*[\])]");
rx!(ID_TAG, r"(?i)[\[{(]\s*(tmdb|imdb|tvdb|tvmaze|anilist)(?:id)?[-= :]\s*([a-z0-9]{1,16})\s*[\]})]");
rx!(IMDB, r"(?i)\btt\d{7,8}\b");

rx!(
    STRONG,
    r"(?ix)(?:^|[\s._\-\[(+,])(?:
        (?P<res>(?:480|540|576|720|1080|1440|2160|4320)[pi](?:\d{2})?|4k|8k|uhd|\d{3,4}x\d{3,4})
      | (?P<src>uhd[\s._-]?blu-?ray|blu-?ray(?:[\s._-]?rip)?|bd-?rip|br-?rip|bdremux|bdmv|bd(?:25|50|66|100)?|hddvd|dvd-?rip|dvdscr|dvd[59]?|web-?dl|web-?rip|web(?:[\s._-](?:h\.?26[45]|x26[45]))?|hdtv(?:rip)?|pdtv|dsr(?:ip)?|sdtv|tvrip|satrip|hdrip|hdcam|telesync|telecine|vhs-?rip|vhs|laserdisc)
      | (?P<vc>[xh][\s._]?26[456]|hevc|avc|av1|vp9|xvid|divx|mpeg-?2|vc-?1|10-?bit|8-?bit|hi10p?)
      | (?P<ac>dts(?:[\s._-]?(?:hd(?:[\s._-]?ma)?|x|es))?|true-?hd|atmos|e-?ac-?3|ac-?3|ddp?\+?(?:[\s._-]?[1257][._][01])|dd[p+]|aac(?:[\s._-]?[1257][._][01])?|flac|opus|l?pcm|mp3)
      | (?P<st>amzn|nf|dsnp|hmax|atvp|hulu|pcok|pmtp|crav|stan|itunes)
    )(?:$|[\s._\-\])+,])"
);
rx!(
    WEAK,
    r"(?ix)(?:^|[\s._\-\[(+,])(?:
        (?P<hdr>hdr10\+?|hdr|dovi|dv|dolby[\s._-]?vision|hlg|sdr)
      | (?P<ed>extended(?:[\s._-](?:cut|edition))?|unrated|uncut|director'?s[\s._-]?cut|theatrical(?:[\s._-]cut)?|remaster(?:ed)?|final[\s._-]cut|ultimate[\s._-](?:cut|edition)|special[\s._-]edition|anniversary[\s._-]edition|criterion(?:[\s._-]collection)?|imax(?:[\s._-]edition)?|open[\s._-]matte|redux|despecialized)
      | (?P<ch>[1257][._][01])
      | (?P<x>remux|proper|repack|rerip|real|internal|limited|multi(?:[\s._-]?subs?)?|dual(?:[\s._-]?audio)?|dubbed|subbed|dub|sub(?:s|bed)?|complete|hybrid|cam|ts|tc|scr|r5|hc|nordic|retail|readnfo|read\.nfo|vostfr|truefrench|3d|hsbs|h-?sbs|h-?ou|60fps)
    )(?:$|[\s._\-\])+,])"
);
rx!(RES_ONLY, r"(?i)(480|540|576|720|1080|1440|2160|4320)([pi])");

rx!(
    SXE,
    r"(?i)(?:^|[^a-z0-9])s(\d{1,4})[\s._\-\[(]*(?:x|ep?|episode)[\s._-]*(\d{1,4})((?:[\s._]*(?:-|&|\+)?[\s._]*(?:s\d{1,2})?(?:ep?|x)[\s._]*\d{1,4}|-\d{1,3})*)"
);
rx!(NXN, r"(?i)(?:^|[^a-z0-9])(\d{1,2})x(\d{2,3})((?:[-x]\d{2,3})*)(?:[^0-9a-z]|$)");
rx!(
    WORDS,
    r"(?i)(?:^|[^\p{L}0-9])(?:season|series|staffel|saison|temporada|stagione|sezon|seizoen)[\s._-]*(\d{1,3})[\s._,\-]*(?:episode|ep|folge|épisode|episodio|capitulo|capítulo|cap|odcinek|aflevering|e)\.?[\s._-]*(\d{1,4})"
);
rx!(
    EP_WORD,
    r"(?i)(?:^|[^\p{L}0-9])(?:episode|ep|e|folge|épisode|episodio|capitulo|capítulo|cap|odcinek)\.?[\s._-]*(\d{1,4})(?:[\s._]*(?:-|&)[\s._]*(?:e|ep)?(\d{1,4}))?(?:v\d)?(?:[^0-9a-z]|$)"
);
rx!(CJK, r"第\s*(\d{1,4})\s*[話话集回]");
rx!(CJK_SEASON, r"第\s*(\d{1,2})\s*[季期]");
rx!(
    PART,
    r"(?i)(?:^|[\s._\-(\[])(?:cd|disc|disk|dvd|part|pt)[\s._-]*(\d{1,2}|one|two|three|four|five|six|i{1,3}|iv|v)(?:$|[\s._\-)\]])"
);
rx!(DATE_YMD, r"(?:^|[^0-9])((?:19|20)\d{2})[\s._-](0[1-9]|1[0-2])[\s._-](0[1-9]|[12]\d|3[01])(?:[^0-9]|$)");
rx!(DATE_DMY, r"(?:^|[^0-9])(0[1-9]|[12]\d|3[01])[\s._-](0[1-9]|1[0-2])[\s._-]((?:19|20)\d{2})(?:[^0-9]|$)");
rx!(DATE_PACKED, r"^((?:19|20)\d{2})(0[1-9]|1[0-2])(0[1-9]|[12]\d|3[01])(?:[^0-9]|$)");
rx!(YEAR, r"(?:19|20)\d{2}");
rx!(YEAR_RANGE, r"\(?((?:19|20)\d{2})\s*[-–]\s*(?:(?:19|20)\d{2})?\)");
rx!(LEAD_GROUP, r"^\s*[\[【]([^\]】]{1,40})[\]】][\s._-]*");
rx!(CRC, r"(?i)[\[(]([0-9A-F]{8})[\])]");
rx!(
    ABS,
    r"^(.*?[^\s._-])[\s._]+(?:-[\s._]+)?(?:#|no\.?\s?)?(\d{1,4})(?:v\d)?(?:[\s._]*$|[\s._]*[\[(].*$|[\s._]+-[\s._]+(.*)$)"
);
// "Mob Psycho 100 - 05": the last number is the episode.
rx!(ABS_LAST, r"^(.*[^\s._-])[\s._]+-[\s._]+(?:#|no\.?\s?)?(\d{1,4})(?:v\d)?()[\s._]*$");
rx!(ANIME_SEASON, r"(?i)[\s._-]+(?:s(\d{1,2})|season[\s._]*(\d{1,2})|(\d)(?:st|nd|rd|th)[\s._]season)\s*$");
rx!(SPECIAL, r"(?i)(?:^|[\s._\-\[])(ova|oad|ona|sp|special|ncop|nced)[\s._-]*(\d{0,3})(?:$|[\s._\-\](v])");
rx!(LEAD_NUM, r"^\s*(\d{1,3})(?:[\s._-]+|$)(.*)$");
rx!(THREE, r"^(.*?[a-zA-Z].*?)[\s._-]+([1-9]|1\d)(\d{2})(?:[\s._-]+(.*))?$");
rx!(
    SEASON_DIR,
    r"(?i)^(?:.*[\s._-])?(?:season|series|staffel|saison|temporada|stagione|sezon|seizoen|s)[\s._-]*(\d{1,4})(?:\s*[\[(].*)?$"
);
rx!(SPECIALS_DIR, r"(?i)^(?:specials?|season[\s._-]*0+|s0+|ovas?)$");
rx!(
    PASS_DIR,
    r"(?i)^(?:tv|tv[\s_-]?shows?|series|shows|movies?|films?|anime|video|videos|media|downloads?|complete|completed|incoming|torrents?|usenet|subs?|music|roms?|games?|new folder.*|video_ts|bdmv|stream|disc[\s._-]?\d+|cd[\s._-]?\d+|youtube|creator videos|audiobooks?|books?|library|desktop|documents|tmp)$"
);
rx!(
    GENERIC,
    r"(?i)^(?:title[\s_]?t?\d+|video|movie|film|main|feature|\d{5}|vts_\d+_\d+|playlist|index|untitled|new|output|file|disc[\s_]?\d*|cd\d|track\s?\d+)$"
);
rx!(YT_ID, r"[\s._-]*[\[(]([A-Za-z0-9_-]{11})[\])]\s*$");
rx!(YT_OLD, r"-([A-Za-z0-9_-]{11})$");
rx!(ROM_TAG, r"\(([^()]*)\)|\[([^\[\]]*)\]");
rx!(
    REGION,
    r"(?i)^(?:(?:usa|europe|japan|world|asia|korea|china|taiwan|brazil|australia|france|germany|spain|italy|netherlands|sweden|canada|uk|russia|scandinavia|hong kong|unknown|u|e|j|w|ue|ju|je|jue|uk|f|g|s|i|k|a|b|c|1|4)(?:\s*,\s*|$))+$"
);
rx!(ROM_LANGS, r"^(?:[A-Z][a-z](?:-[A-Z][A-Za-z]+)?)(?:[,+][A-Z][a-z](?:-[A-Z][A-Za-z]+)?)*$");
rx!(ROM_REV, r"(?i)^(?:rev\s*([0-9a-z.]+)|v([0-9][0-9a-z.]*)|prg?\s?([0-9]))$");
rx!(ROM_DISC, r"(?i)^(?:disc|disk|cd|side)\s*([0-9a-d]+)(?:\s*of\s*\d+)?$");
rx!(MUSIC_FILE, r"^\s*(?:(\d)[-.])?(\d{1,3})(?:\s*[-._)]\s*|\s+)(.+)$");
rx!(
    ALBUM_DIR,
    r"^(?:(?:[\[(]?((?:19|20)\d{2})[\])]?)\s*[-._ ]\s*)?(.+?)(?:\s*[\[(]((?:19|20)\d{2})[\])])?(?:\s*[\[({].*)?$"
);
rx!(COMIC, r"(?i)^(.+?)[\s._]+(?:#|v(?:ol(?:ume)?)?\.?\s*|c(?:h(?:apter)?)?\.?\s*)?(\d{1,4})(?:[\s._]*\(.*)?$");
rx!(
    MV_TAG,
    r"(?i)[\[(\s-]+(?:official\s+)?(?:(?:hd|4k|lyrics?)\s+)?(?:music\s+)?(?:video|audio|visualizer)(?:\s+(?:hd|4k))?[\])]*\s*$"
);
rx!(EXTRA, r"(?i)(?:^|[\s._-])(?:sample|trailer|teaser|featurette|behindthescenes|deleted|interview|scene|short)$");

fn num(s: &str) -> Option<u32> {
    s.parse().ok()
}

/// Whether a file is something this program can rename.
pub fn is_media(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if name.starts_with('.') {
        return false;
    }
    let ext = text::ext_of(&name);
    let e = ext.as_str();
    VIDEO.contains(&e)
        || AUDIO.contains(&e)
        || BOOK.contains(&e)
        || DISC.contains(&e)
        || e == "m4b"
        || e == "aax"
        || (e != "md" && consoles::by_ext(e).is_some())
        || (matches!(e, "md" | "bin" | "chd" | "cue" | "zip" | "7z") && folder_console(path).is_some())
        || (e == "chd" || e == "cue")
}

/// Folders of the Mac itself and of other apps in someone's home. There is nothing to rename in them, and macOS warns
/// of a program that looks.
pub fn is_apps_own(dir: &Path) -> bool {
    cfg!(target_os = "macos") && std::env::home_dir().is_some_and(|h| dir == h.join("Library"))
}

/// Whether a video is a sample or a bonus that belongs to another.
pub fn is_extra(path: &Path) -> bool {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let dir = path.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().to_lowercase();
    let e = text::ext_of(&path.to_string_lossy());
    VIDEO.contains(&e.as_str())
        && (EXTRA.is_match(&stem) && (stem.contains("-") || stem.to_lowercase().starts_with("sample"))
            || matches!(
                dir.as_str(),
                "sample" | "samples" | "extras" | "featurettes" | "trailers" | "behind the scenes"
            ))
}

fn dirs_of(path: &Path) -> Vec<String> {
    let mut v: Vec<String> = path
        .parent()
        .into_iter()
        .flat_map(Path::ancestors)
        .filter_map(|a| a.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .take(4)
        .collect();
    // The nearest folder first; a home folder is never a title.
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
        && let Ok(rest) = path.strip_prefix(&home)
    {
        v.truncate(rest.components().count().saturating_sub(1));
    }
    v
}

fn folder_console(path: &Path) -> Option<&'static str> {
    dirs_of(path).iter().find_map(|d| consoles::by_folder(d))
}

pub fn season_of_dir(name: &str) -> Option<u32> {
    if SPECIALS_DIR.is_match(name.trim()) {
        return Some(0);
    }
    // A folder such as "The.Show.S02.1080p" is a season too.
    rx!(PACKED, r"(?i)[\s._-]s(\d{1,2})(?:[\s._-]|$)");
    SEASON_DIR.captures(name.trim()).or_else(|| PACKED.captures(name)).and_then(|m| num(&m[1]))
}

fn wordish(s: &str) -> bool {
    s.chars().filter(|c| c.is_alphabetic()).count() >= 1
}

/// Whether a stem says nothing: a random name a downloader or a disc ripper left.
pub fn is_meaningless(stem: &str) -> bool {
    let s = stem.trim();
    let hexish = s.len() >= 16 && s.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    let mixed = s.len() >= 18
        && s.chars().all(|c| c.is_ascii_alphanumeric())
        && s.chars().any(|c| c.is_ascii_digit())
        && s.chars().filter(|c| c.is_ascii_digit()).count() >= 3
        && !s.contains([' ', '.', '_', '-']);
    GENERIC.is_match(s) || hexish || mixed
}

struct Marks {
    /// Where the first sure tag begins.
    at: Option<usize>,
}

/// Fills in quality tags, and says where the first one stands.
fn quality(s: &str, after: usize, info: &mut Info) -> Marks {
    let at: std::cell::Cell<Option<usize>> = std::cell::Cell::new(None);
    let early = |i: usize| at.set(Some(at.get().map_or(i, |a: usize| a.min(i))));
    let mut pos = 0;
    while let Some(m) = STRONG.captures_at(s, pos) {
        let whole = m.get(0).expect("group 0");
        // Neighbours share their separator.
        pos = whole.end().saturating_sub(1).max(whole.start() + 1);
        while !s.is_char_boundary(pos) {
            pos += 1;
        }
        let set = |slot: &mut String, v: String| {
            if slot.is_empty() {
                *slot = v;
            }
        };
        if let Some(g) = m.name("res") {
            early(g.start());
            let v = g.as_str().to_lowercase();
            let v = match v.as_str() {
                "4k" | "uhd" => "2160p".to_owned(),
                "8k" => "4320p".to_owned(),
                v if v.contains('x') => {
                    let h = v.split('x').nth(1).and_then(num).unwrap_or(0);
                    let w = v.split('x').next().and_then(num).unwrap_or(0);
                    match (w, h) {
                        (3000.., _) => "2160p".into(),
                        (1900.., _) => "1080p".into(),
                        (1200.., _) => "720p".into(),
                        _ => format!("{h}p"),
                    }
                }
                v => RES_ONLY.captures(v).map_or_else(|| v.to_owned(), |c| format!("{}{}", &c[1], &c[2])),
            };
            set(&mut info.resolution, v);
        } else if let Some(g) = m.name("src") {
            // "web" and "dvd" are words too: they count only after a number or another tag.
            let low = g.as_str().to_lowercase().replace([' ', '.', '_', '-'], "");
            if matches!(low.as_str(), "web" | "bd" | "dvd" | "vhs")
                && g.start() < after
                && !m[0].starts_with(['[', '('])
            {
                continue;
            }
            early(g.start());
            let v = match low.as_str() {
                l if l.contains("remux") => "BluRay",
                l if l.starts_with("uhdblu") || l.starts_with("blu") || l.starts_with("bd") || l.starts_with("br") => {
                    "BluRay"
                }
                "webrip" => "WEBRip",
                l if l.starts_with("web") => "WEB-DL",
                l if l.starts_with("dvd") => "DVD",
                l if l.contains("tv") || l.starts_with("dsr") || l.starts_with("sat") => "HDTV",
                "hdcam" | "telesync" | "telecine" => "CAM",
                "hddvd" => "HD-DVD",
                "hdrip" => "HDRip",
                "laserdisc" => "LaserDisc",
                _ => "VHS",
            };
            set(&mut info.source, v.to_owned());
            if low.contains("26") {
                set(&mut info.video_codec, if low.ends_with('5') { "x265" } else { "x264" }.into());
                let s = g.as_str();
                set(&mut info.video_format, s.rfind(['x', 'X', 'h', 'H']).map_or("", |i| &s[i..]).to_owned());
            }
        } else if let Some(g) = m.name("vc") {
            early(g.start());
            let low = g.as_str().to_lowercase().replace([' ', '.', '_', '-'], "");
            let v = match low.as_str() {
                "x264" | "h264" | "avc" => "x264",
                "x265" | "h265" | "hevc" => "x265",
                "x266" | "h266" => "x266",
                "av1" => "AV1",
                "vp9" => "VP9",
                "xvid" => "XviD",
                "divx" => "DivX",
                "mpeg2" => "MPEG2",
                "vc1" => "VC-1",
                _ => continue,
            };
            set(&mut info.video_codec, v.into());
            set(&mut info.video_format, g.as_str().to_owned());
        } else if let Some(g) = m.name("ac") {
            let low = g.as_str().to_lowercase();
            if matches!(low.as_str(), "opus" | "flac" | "mp3") && g.start() < after {
                continue;
            }
            early(g.start());
            rx!(CH, r"([1257])[._]([01])");
            if let Some(c) = CH.captures(&low) {
                set(&mut info.channels, format!("{}.{}", &c[1], &c[2]));
            }
            let l = low.replace([' ', '.', '_', '-'], "");
            let v = match l.as_str() {
                l if l.starts_with("dtshd") => "DTS-HD MA",
                "dtsx" => "DTS-X",
                l if l.starts_with("dts") => "DTS",
                "truehd" => "TrueHD",
                "atmos" => "Atmos",
                l if l.starts_with("eac3") || l.starts_with("ddp") || l.starts_with("dd+") => "EAC3",
                l if l.starts_with("ac3") || l.starts_with("dd") => "AC3",
                l if l.starts_with("aac") => "AAC",
                "flac" => "FLAC",
                "opus" => "Opus",
                "mp3" => "MP3",
                _ => "PCM",
            };
            if info.audio_codec == "TrueHD" && v == "Atmos" {
                info.audio_codec = "TrueHD Atmos".into();
            } else {
                set(&mut info.audio_codec, v.into());
            }
        } else if let Some(g) = m.name("st") {
            // A service's short name, only beside another tag.
            if g.start() >= after && g.as_str().chars().all(|c| !c.is_lowercase()) {
                early(g.start());
            }
        }
    }
    let sure = at.get().map_or(after, |a| a.min(after.max(1)));
    let mut pos = 0;
    while let Some(m) = WEAK.captures_at(s, pos) {
        let whole = m.get(0).expect("group 0");
        pos = whole.end().saturating_sub(1).max(whole.start() + 1);
        while !s.is_char_boundary(pos) {
            pos += 1;
        }
        let bracketed = m[0].starts_with(['[', '(']) && m[0].ends_with([']', ')']);
        if whole.start() < sure && !bracketed {
            // "Star.Wars.Extended.Cut.1080p": an edition right before the tags still is one.
            let edition_before = m.name("ed").is_some() && at.get().is_some_and(|a| a <= whole.end() + 1);
            if !edition_before {
                continue;
            }
        }
        early(whole.start());
        if let Some(g) = m.name("hdr") {
            let v = match g.as_str().to_lowercase().as_str() {
                "dv" | "dovi" => "DV",
                l if l.starts_with("dolby") => "DV",
                "hdr10+" => "HDR10+",
                "hlg" => "HLG",
                "sdr" => "",
                _ => "HDR",
            };
            if !v.is_empty() && !info.hdr.contains(v) {
                info.hdr = if info.hdr.is_empty() { v.into() } else { format!("{} {v}", info.hdr) };
            }
        } else if let Some(g) = m.name("ed") {
            if info.edition.is_empty() {
                info.edition = text::recase(&spaced(&g.as_str().to_lowercase()));
            }
        } else if let Some(g) = m.name("ch")
            && info.channels.is_empty()
        {
            info.channels = g.as_str().replace('_', ".");
        }
    }
    Marks { at: at.get() }
}

fn release_group(s: &str, info: &mut Info) {
    rx!(TAIL, r"-([A-Za-z0-9]{2,20})(?:\[[^\]]*\])?$");
    if info.group.is_empty()
        && (!info.resolution.is_empty() || !info.video_codec.is_empty() || !info.source.is_empty())
        && let Some(m) = TAIL.captures(s)
        && !matches!(m[1].to_lowercase().as_str(), "dl" | "rip" | "ray" | "hd" | "ma" | "x" | "264" | "265")
    {
        info.group = m[1].to_owned();
    }
}

fn this_year() -> i32 {
    i32::from(jiff::ZonedDateTime::now().year())
}

/// Finds the year that says when it came out: in brackets first, else the last one that isn't the title itself.
fn find_year(s: &str, end: usize) -> Option<(i32, usize)> {
    let head = &s[..end];
    let ok = |y: i32| (1900..=this_year() + 1).contains(&y);
    if let Some(m) = YEAR_RANGE.captures(head)
        && let Some(y) = m[1].parse().ok().filter(|y| ok(*y))
    {
        return Some((y, m.get(0)?.start()));
    }
    let mut found = None;
    for m in YEAR.find_iter(head) {
        let before = head[..m.start()].chars().next_back();
        let after = s[m.end()..].chars().next();
        let bounded = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        let y: i32 = m.as_str().parse().unwrap_or(0);
        if !bounded(before) || !bounded(after) || !ok(y) {
            continue;
        }
        let bracketed = matches!(before, Some('(' | '['));
        if bracketed && wordish_or_digit(&head[..m.start()]) {
            return Some((y, m.start() - 1));
        }
        if wordish_or_digit(&head[..m.start()]) {
            found = Some((y, m.start()));
        }
    }
    found
}

fn wordish_or_digit(s: &str) -> bool {
    s.chars().any(char::is_alphanumeric)
}

fn title_from(s: &str) -> String {
    text::recase(&tidy(&spaced(&tidy(s))))
}

/// A folder's name as a title, with its year.
pub(crate) fn dir_title(name: &str) -> (String, Option<i32>, Info) {
    let mut info = Info::default();
    let bare = ID_TAG.replace_all(name, " ").into_owned();
    let bare = SITE.replace(&bare, "").into_owned();
    let bare = LEAD_GROUP.replace(&bare, "").into_owned();
    let season_at = {
        rx!(S, r"(?i)[\s._-]+(?:s\d{1,2}(?:[\s._-]*-?[\s._-]*s?\d{1,2})?|season[\s._-]*\d+|complete)(?:[\s._-]|$)");
        S.find(&bare).map(|m| m.start())
    };
    let y = find_year(&bare, bare.len());
    let marks = quality(&bare, y.map_or(bare.len(), |(_, i)| i), &mut info);
    let y = find_year(&bare, marks.at.unwrap_or(bare.len())).or(y);
    let end = [marks.at, y.map(|(_, i)| i), season_at].into_iter().flatten().min().unwrap_or(bare.len());
    let t = title_from(&bare[..end]);
    (if t.is_empty() { title_from(&bare) } else { t }, y.map(|(y, _)| y), info)
}

/// The folder that names the show or movie: the nearest one that isn't a season, a collection or a download folder.
fn naming_dir(dirs: &[String]) -> Option<&String> {
    dirs.iter().find(|d| {
        let pure_season = SPECIALS_DIR.is_match(d.trim())
            || once!(r"(?i)^(?:season|series|staffel|saison|temporada|stagione|s)[\s._-]*\d{1,4}(?:\s*[\[(].*)?$")
                .is_match(d.trim());
        !pure_season && !PASS_DIR.is_match(d.trim()) && wordish_or_digit(d)
    })
}

/// Reads a file. `hint` fixes the kind.
pub fn detect(path: &Path, hint: Option<Kind>) -> Info {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = text::ext_of(&name);
    let stem = if ext.is_empty() { name.clone() } else { name[..name.len() - ext.len() - 1].to_owned() };
    let dirs = dirs_of(path);

    let mut ids = std::collections::BTreeMap::new();
    for part in std::iter::once(&stem).chain(dirs.iter().take(2)) {
        for m in ID_TAG.captures_iter(part) {
            ids.entry(m[1].to_lowercase()).or_insert_with(|| m[2].to_lowercase());
        }
    }
    if let Some(m) = IMDB.find(&stem) {
        ids.entry("imdb".into()).or_insert_with(|| m.as_str().to_lowercase());
    }

    let kind = hint.unwrap_or_else(|| guess_kind(path, &stem, &ext, &dirs));
    let mut info = match kind {
        Kind::Music => music(path, &stem, &dirs),
        Kind::Audiobook => audiobook(path, &stem, &dirs),
        Kind::Game => game(path, &stem, &ext),
        Kind::Disc => disc(path, &stem, &dirs),
        Kind::Creator => creator(path, &stem, &dirs),
        Kind::Book => book(&stem),
        Kind::MusicVideo => music_video(&stem, &dirs),
        Kind::Episode | Kind::Anime => video(path, &stem, &dirs, Some(kind)),
        Kind::Movie => video(path, &stem, &dirs, Some(kind)),
        Kind::Other => {
            let mut i = Info { title: spaced(&stem), confidence: 30, ..Info::default() };
            i.note("Not recognized: choose what it is");
            i
        }
    };
    if hint.is_some() || info.kind == Kind::Other {
        info.kind = kind;
    }
    for (k, v) in ids {
        info.ids.entry(k).or_insert(v);
        info.confidence = info.confidence.max(95);
        info.note("The name holds an id");
    }
    info
}

fn guess_kind(path: &Path, stem: &str, ext: &str, dirs: &[String]) -> Kind {
    let in_dir = |words: &[&str]| dirs.iter().any(|d| words.contains(&text::key(d).as_str()));
    if ext == "m4b" || ext == "aax" {
        return Kind::Audiobook;
    }
    if AUDIO.contains(&ext) {
        return if in_dir(&["audiobook", "audiobooks"]) { Kind::Audiobook } else { Kind::Music };
    }
    if BOOK.contains(&ext) {
        return Kind::Book;
    }
    if consoles::by_ext(ext).is_some() && ext != "md" {
        return Kind::Game;
    }
    if folder_console(path).is_some() && (consoles::is_shared_ext(ext) || ARCHIVE.contains(&ext) || ext == "md") {
        return Kind::Game;
    }
    if DISC.contains(&ext) || ext == "bin" || ext == "chd" || ext == "cue" {
        return match crate::probe::disc_image(path) {
            Some(d) if !d.system.is_empty() => Kind::Game,
            _ if ext == "chd" || ext == "cue" || ext == "bin" => Kind::Game,
            _ => Kind::Disc,
        };
    }
    if VIDEO.contains(&ext) {
        if disk::seen(&path.with_extension("info.json")).is_ok() {
            return Kind::Creator;
        }
        let ep = SXE.is_match(stem) || NXN.is_match(stem) || WORDS.is_match(stem);
        if let Some(m) = YT_ID.captures(stem)
            && !ep
            && looks_like_video_id(&m[1])
            && !STRONG.is_match(stem)
            && !(LEAD_GROUP.is_match(stem) && CRC.is_match(stem))
        {
            return Kind::Creator;
        }
        if let Some(m) = YT_OLD.captures(stem)
            && !ep
            && looks_like_video_id(&m[1])
            && m[1].chars().any(|c| c.is_ascii_digit())
            && m[1].chars().any(|c| c.is_ascii_lowercase())
            && !STRONG.is_match(stem)
        {
            return Kind::Creator;
        }
        if in_dir(&["youtube", "creator videos", "creators", "youtube channels"]) {
            return Kind::Creator;
        }
        if in_dir(&["music videos", "music video", "concerts"])
            || (MV_TAG.is_match(stem) && stem.contains(" - ") && !ep)
        {
            return Kind::MusicVideo;
        }
        return video(path, stem, dirs, None).kind;
    }
    Kind::Other
}

fn looks_like_video_id(s: &str) -> bool {
    let digit = s.chars().any(|c| c.is_ascii_digit() || c == '-' || c == '_');
    let upper = s.chars().skip(1).any(|c| c.is_ascii_uppercase());
    let lower = s.chars().any(|c| c.is_ascii_lowercase());
    // "[HorribleSub]" and "[Remastered]" have eleven letters too.
    (digit && (upper || lower) && !s.chars().all(|c| c.is_ascii_digit() || c == '-')) || {
        let ups = s.chars().filter(|c| c.is_ascii_uppercase()).count();
        lower && ups >= 4
    }
}

fn episode_list(first: u32, rest: &str) -> Vec<u32> {
    let mut eps = vec![first];
    // The season may be said again: "S01E01-S01E03".
    let rest = once!(r"(?i)s\d{1,2}(e)").replace_all(rest, "$1");
    let nums: Vec<u32> = once!(r"\d+").find_iter(&rest).filter_map(|m| num(m.as_str())).collect();
    let dashed = rest.contains('-');
    for n in nums {
        let last = *eps.last().expect("never empty");
        if n <= last || n - last > 60 {
            continue;
        }
        if dashed && n - last > 1 {
            eps.extend(last + 1..=n);
        } else {
            eps.push(n);
        }
    }
    eps
}

fn clean_ep_title(s: &str) -> String {
    let t = tidy(s);
    let t = CRC.replace_all(&t, "").into_owned();
    let t = title_from(&t);
    if wordish_or_digit(&t) { t } else { String::new() }
}

/// Movies and episodes.
fn video(path: &Path, stem: &str, dirs: &[String], want: Option<Kind>) -> Info {
    let mut info = Info::default();
    let mut s = stem.replace("%20", " ");
    s = ID_TAG.replace_all(&s, " ").into_owned();
    s = IMDB.replace_all(&s, " ").into_owned();
    s = SITE.replace(&s, "").into_owned();
    s = SITE_TAG.replace_all(&s, " ").trim().to_owned();
    let mut s = s.trim().to_owned();

    let season_dir = dirs.first().and_then(|d| season_of_dir(d));
    let anime_dir = dirs.iter().any(|d| text::key(d) == "anime");
    let meaningless = is_meaningless(&s);
    if meaningless && let Some(dir) = naming_dir(dirs) {
        info.note(format!("The file's own name says nothing, so its folder was read: {dir}"));
        s = dir.clone();
    }

    let crc = CRC.is_match(&s);
    if let Some(m) = LEAD_GROUP.captures(&s) {
        let rest = s[m.get(0).expect("group 0").end()..].to_owned();
        if wordish_or_digit(&rest) {
            info.group = m[1].trim().to_owned();
            s = rest;
        }
    }
    let grouped = !info.group.is_empty();

    // 1. The plain forms of season and episode.
    let mut mark: Option<(usize, usize)> = None;
    let clean = s.clone();
    if let Some(m) = SXE.captures(&clean) {
        let g = m.get(0).expect("group 0");
        let first = m.get(1).expect("group 1").start() - 1;
        let mut rest = m.get(3).map_or("", |g| g.as_str());
        let mut end = g.end();
        // "S01E05-80's": the number begins the title.
        let next = clean[end..].chars().next();
        if !rest.to_lowercase().contains(['e', 'x']) && next.is_some_and(|c| c == '\'' || c.is_alphabetic() || c == '’')
        {
            rest = "";
            end = m.get(2).expect("group 2").end();
        }
        // "S01E01-720p"
        if rest.starts_with('-') && next == Some('p') {
            rest = "";
            end = m.get(2).expect("group 2").end();
        }
        info.season = num(&m[1]);
        info.episodes = num(&m[2]).map(|e| episode_list(e, rest)).unwrap_or_default();
        mark = Some((first, end));
        info.confidence = 95;
    } else if let Some(m) = WORDS.captures(&clean) {
        info.season = num(&m[1]);
        info.episodes = num(&m[2]).into_iter().collect();
        let g = m.get(0).expect("group 0");
        mark = Some((g.start(), g.end()));
        info.confidence = 93;
    } else if let Some(m) = NXN.captures(&clean).filter(|m| !matches!(&m[2], "264" | "265" | "266")) {
        info.season = num(&m[1]);
        info.episodes = num(&m[2]).map(|e| episode_list(e, &m[3].replace('x', "-"))).unwrap_or_default();
        let end = m.get(3).filter(|g| !g.is_empty()).or(m.get(2)).expect("group 2").end();
        mark = Some((m.get(1).expect("group 1").start(), end));
        info.confidence = 90;
    } else if let Some(m) = CJK.captures(&clean) {
        info.absolute = num(&m[1]);
        info.season = CJK_SEASON.captures(&clean).and_then(|c| num(&c[1])).or(season_dir);
        info.kind = Kind::Anime;
        let g = m.get(0).expect("group 0");
        mark = Some((CJK_SEASON.find(&clean).map_or(g.start(), |c| c.start().min(g.start())), g.end()));
        info.confidence = 85;
    }

    // 2. A date: a daily show.
    if mark.is_none() && want != Some(Kind::Movie) {
        let date = DATE_YMD
            .captures(&clean)
            .map(|m| {
                (format!("{}-{}-{}", &m[1], &m[2], &m[3]), m.get(1).expect("1").start(), m.get(3).expect("3").end())
            })
            .or_else(|| {
                DATE_DMY.captures(&clean).map(|m| {
                    (format!("{}-{}-{}", &m[3], &m[2], &m[1]), m.get(1).expect("1").start(), m.get(3).expect("3").end())
                })
            });
        if let Some((d, a, b)) = date {
            info.date = d;
            mark = Some((a, b));
            info.confidence = 85;
        }
    }

    // 3. Numbers that need a season folder, a group in brackets or the word "episode" to be believed.
    if mark.is_none() && want != Some(Kind::Movie) {
        let year_inside = find_year(&clean, clean.len()).is_some();
        let mut found = false;
        if let Some(m) =
            EP_WORD.captures(&clean).filter(|_| season_dir.is_some() || want.is_some() || grouped || !year_inside)
        {
            let e = num(&m[1]);
            let to = m.get(2).and_then(|g| num(g.as_str()));
            let span = m.get(0).expect("group 0");
            let end = m.get(2).or(m.get(1)).expect("1").end();
            let before = &clean[..span.start()];
            let sm = ANIME_SEASON
                .captures(before)
                .and_then(|c| (1..=3).find_map(|i| c.get(i)).and_then(|g| num(g.as_str())));
            info.season = season_dir.or(sm);
            if info.season.is_none() && (grouped || anime_dir || want == Some(Kind::Anime)) {
                info.absolute = e;
            } else {
                info.season = info.season.or(Some(1));
                info.episodes =
                    e.map(|e| episode_list(e, &to.map(|t| format!("-{t}")).unwrap_or_default())).unwrap_or_default();
            }
            mark = Some((span.start(), end));
            info.confidence = if season_dir.is_some() { 88 } else { 75 };
            found = true;
        }
        if !found && season_dir.is_some() {
            // "05 - Title" in a season folder. "102 - Title" in "Season 1" is episode 2.
            if let Some(m) = LEAD_NUM.captures(&clean)
                && let (Some(n), Some(sd)) = (num(&m[1]), season_dir)
            {
                let e = if n > 100 && n / 100 == sd && n % 100 > 0 { n % 100 } else { n };
                info.season = Some(sd);
                info.episodes = vec![e];
                mark = Some((0, m.get(1).expect("1").end()));
                info.confidence = 85;
                found = true;
            }
        }
        if !found {
            let bare = once!(r"[\[【][^\]】]*[\]】]").replace_all(&clean, " ").trim_end().to_owned();
            let bare = once!(r"\((?:[^()]*(?:\d{3,4}p|bd|web|dvd|x26|hevc|aac|flac)[^()]*)\)")
                .replace_all(&bare, " ")
                .trim_end()
                .to_owned();
            let bare = STRONG.find(&bare).map_or(bare.clone(), |m| bare[..m.start()].to_owned());
            let believable = grouped || crc || anime_dir || season_dir.is_some() || want.is_some();
            if let Some(m) = SPECIAL.captures(&bare).filter(|m| believable && m.get(0).expect("0").start() > 0) {
                info.kind = Kind::Anime;
                info.season = Some(0);
                info.episodes = vec![num(&m[2]).unwrap_or(1)];
                let at = m.get(1).expect("1").start();
                mark = clean.find(&bare[..at]).map(|i| (i + at, (i + m.get(0).expect("0").end()).min(clean.len())));
                info.note("A special: check its number");
                info.confidence = 60;
            } else if let Some(m) = ABS_LAST.captures(&bare).or_else(|| ABS.captures(&bare))
                && let Some(n) = num(&m[2])
                && !(1900..=2099).contains(&n)
                && (believable || bare.contains(" - "))
            {
                let show = &m[1];
                let sm = ANIME_SEASON.captures(show);
                let sn = sm.as_ref().and_then(|c| (1..=3).find_map(|i| c.get(i)).and_then(|g| num(g.as_str())));
                // "Rocky - 2" isn't an episode unless something else says so.
                if believable || m[2].len() >= 2 {
                    match sn.or(season_dir) {
                        Some(sn) => {
                            info.season = Some(sn);
                            info.episodes = vec![n];
                        }
                        None => info.absolute = Some(n),
                    }
                    if grouped || crc || anime_dir {
                        info.kind = Kind::Anime;
                    }
                    let end_show = sm.map_or(show.len(), |c| c.get(0).expect("0").start());
                    info.title = title_from(&show[..end_show]);
                    info.episode_title = m.get(3).map(|g| clean_ep_title(g.as_str())).unwrap_or_default();
                    info.confidence = if grouped || crc { 88 } else { 60 };
                    mark = Some((end_show, clean.len()));
                }
            } else if let Some(m) = THREE.captures(&bare)
                && season_dir.is_some_and(|d| num(&m[2]) == Some(d))
            {
                info.season = season_dir;
                info.episodes = num(&m[3]).into_iter().collect();
                info.title = title_from(&m[1]);
                info.confidence = 70;
                mark = Some((m.get(2).expect("2").start(), m.get(3).expect("3").end()));
            }
        }
    }

    // Some marks were found in a shortened name: they may point into the middle of a letter here, or past the end.
    let mark = mark.map(|(a, b)| (s.floor_char_boundary(a), s.floor_char_boundary(b.max(a))));

    // 4. Quality tags, then the year before them.
    let after = mark.map_or_else(|| find_year(&s, s.len()).map_or(s.len(), |(_, i)| i), |(a, _)| a);
    let marks = quality(&s, after, &mut info);
    if info.resolution.is_empty()
        && let Some(d) = dirs.first()
    {
        // The folder often says what the file leaves out.
        let mut from_dir = Info::default();
        quality(d, 1, &mut from_dir);
        info.resolution = from_dir.resolution;
        if info.source.is_empty() {
            info.source = from_dir.source;
        }
    }
    release_group(&s, &mut info);
    let is_episode = mark.is_some();

    if is_episode {
        let (a, b) = mark.expect("just checked");
        let head = &s[..a.min(s.len())];
        let year = find_year(head, head.len());
        if info.title.is_empty() {
            info.title = title_from(&head[..year.map_or(head.len(), |(_, i)| i)]);
        }
        info.year = year.map(|(y, _)| y);
        if info.episode_title.is_empty() && b <= s.len() {
            let end = marks.at.filter(|e| *e >= b).unwrap_or(s.len());
            info.episode_title = clean_ep_title(&s[b..end]);
        }
        if info.season.is_none() {
            info.season = season_dir.filter(|_| info.absolute.is_none());
        }
        // The show's folder names it better than a file that says little, and gives the year.
        if let Some(dir) = naming_dir(dirs) {
            let (t, y, _) = dir_title(dir);
            let near = text::alike(&t, &info.title) > 0.6 || text::key(&t).starts_with(&text::key(&info.title));
            if !wordish_or_digit(&info.title) {
                info.title = t;
                info.year = info.year.or(y);
                info.note("The show's name is from its folder");
            } else if near && y.is_some() {
                info.year = info.year.or(y);
            }
        }
        if info.kind == Kind::default() {
            info.kind = if want == Some(Kind::Anime) || anime_dir { Kind::Anime } else { Kind::Episode };
        }
        if want == Some(Kind::Episode) {
            info.kind = Kind::Episode;
        }
        if info.title.is_empty() {
            info.confidence = info.confidence.min(35);
            info.note("The show's name wasn't found");
        }
        return info;
    }

    // A movie.
    info.kind = want.unwrap_or(Kind::Movie);
    let limit = marks.at.unwrap_or(s.len());
    let year = find_year(&s, limit).or_else(|| find_year(&s, s.len()).filter(|(_, i)| *i <= limit));
    let end = year.map_or(limit, |(_, i)| i.min(limit));
    let mut head = s[..end].to_owned();
    if let Some(m) = PART.captures(&s) {
        let g = m.get(0).expect("group 0");
        let word = g.as_str().to_lowercase();
        let n = roman_or_word(&m[1]);
        // "Part II" belongs to the title. "CD1" doesn't.
        if word.contains("cd") || word.contains("disc") || word.contains("disk") {
            info.part = n;
            if g.start() < head.len() {
                head.truncate(g.start());
            }
        }
    }
    rx!(AKA, r"(?i)[\s._]+a\.?k\.?a\.?[\s._]+");
    if let Some(m) = AKA.find(&head) {
        info.alt_title = title_from(&head[m.end()..]);
        head.truncate(m.start());
    }
    info.title = title_from(&head);
    info.year = year.map(|(y, _)| y);
    info.confidence = match (info.year.is_some(), marks.at.is_some()) {
        (true, _) => 90,
        (false, true) => 65,
        (false, false) => 45,
    };
    // "Winter Woman 1984" with nothing after it: the year may be part of the name.
    if let Some((y, i)) = year
        && !s[..i].ends_with(['(', '['])
        && !s[i..].starts_with(['(', '['])
        && marks.at.is_none()
        && s[i + 4..].trim().is_empty()
    {
        info.alt_title = format!("{} {y}", info.title);
        info.confidence = 70;
    }
    if let Some(dir) = naming_dir(dirs) {
        let (t, y, _) = dir_title(dir);
        // "Comet (1979)/Comet.Directors.Cut": what the folder's title leaves over is the edition.
        if info.year.is_none()
            && y.is_some()
            && let Some(rest) = text::key(&info.title).strip_prefix(&format!("{} ", text::key(&t)))
            && let Some(m) = WEAK.captures(rest)
            && let Some(ed) = m.name("ed").filter(|e| e.as_str().len() == rest.trim().len())
        {
            info.edition = text::recase(ed.as_str());
            info.title.clone_from(&t);
        }
        if !wordish_or_digit(&info.title) {
            info.title = t;
            info.year = info.year.or(y);
        } else if info.year.is_none()
            && y.is_some()
            && (text::alike(&t, &info.title) > 0.6 || text::key(&t).starts_with(&text::key(&info.title)))
        {
            info.year = y;
            info.title = t;
            info.confidence = 85;
            info.note("The year is from the folder");
        }
    }
    if want.is_none() && season_dir.is_some() && dirs.first().is_some_and(|d| SEASON_DIR.is_match(d)) {
        info.kind = Kind::Episode;
        info.season = season_dir;
        info.episode_title = std::mem::take(&mut info.title);
        info.title = naming_dir(dirs).map(|d| dir_title(d).0).unwrap_or_default();
        info.confidence = 40;
        info.note("In a season folder, but no episode number was found");
    }
    let _ = path;
    info
}

fn roman_or_word(s: &str) -> Option<u32> {
    let l = s.to_lowercase();
    num(&l).or(match l.as_str() {
        "one" | "i" => Some(1),
        "two" | "ii" => Some(2),
        "three" | "iii" => Some(3),
        "four" | "iv" => Some(4),
        "five" | "v" => Some(5),
        "six" => Some(6),
        _ => None,
    })
}

fn music(path: &Path, stem: &str, dirs: &[String]) -> Info {
    let mut info = Info { kind: Kind::Music, ..Info::default() };
    if let Some(t) = crate::probe::tags(path) {
        info = Info { kind: Kind::Music, ..t };
        if !info.title.is_empty() && !info.artist.is_empty() {
            info.confidence = 95;
            info.note("Read from the file's tags");
            return info;
        }
    }
    let s = if stem.contains(' ') { stem.replace('_', " ") } else { spaced(stem) };
    let mut rest = s.clone();
    if let Some(m) = MUSIC_FILE.captures(&s)
        && wordish(&m[3])
        // "99 Luftballons" and "7 Rings": a number and a word with nothing between is a track only with a leading zero.
        && (s.trim_start().starts_with('0') || once!(r"^\s*(?:\d[-.])?\d{1,3}\s*[-._)]").is_match(&s) || info.track.is_some())
    {
        info.disc = info.disc.or_else(|| m.get(1).and_then(|g| num(g.as_str())));
        info.track = info.track.or_else(|| num(&m[2]));
        rest = m[3].to_owned();
    }
    let parts: Vec<&str> = rest.split(" - ").map(str::trim).filter(|p| !p.is_empty()).collect();
    let (artist, title) = match parts.as_slice() {
        [t] => (String::new(), (*t).to_owned()),
        // "Artist - Album - 03 - Title"
        [a, al, n, t] if num(n).is_some() => {
            info.album = if info.album.is_empty() { (*al).to_owned() } else { info.album };
            info.track = info.track.or_else(|| num(n));
            ((*a).to_owned(), (*t).to_owned())
        }
        [a, n, t] if num(n).is_some() => {
            info.track = info.track.or_else(|| num(n));
            ((*a).to_owned(), (*t).to_owned())
        }
        [a, rest @ ..] => ((*a).to_owned(), rest.join(" - ")),
        [] => (String::new(), rest.clone()),
    };
    if info.title.is_empty() {
        info.title = text::recase(&tidy(&MV_TAG.replace(&title, "")));
    }
    if info.artist.is_empty() {
        info.artist = text::recase(&artist);
    }
    // Artist/Album (Year)/file, or "Artist - Album" in one folder.
    let mut up = dirs.iter().filter(|d| !once!(r"(?i)^(?:cd|disc|disk)\s*\d+$").is_match(d));
    if let Some(d) = dirs.first()
        && let Some(m) = once!(r"(?i)^(?:cd|disc|disk)\s*(\d+)$").captures(d)
    {
        info.disc = info.disc.or_else(|| num(&m[1]));
    }
    if let Some(al) = up.next().filter(|d| !PASS_DIR.is_match(d))
        && let Some(m) = ALBUM_DIR.captures(al)
    {
        let year = m.get(1).or(m.get(3)).and_then(|g| g.as_str().parse().ok());
        let mut album = m[2].trim().to_owned();
        let mut from = None;
        if let Some((a, b)) = album.clone().split_once(" - ") {
            from = Some(a.trim().to_owned());
            album = b.trim().to_owned();
            if let Some((y, b)) = b.split_once(" - ").filter(|(y, _)| YEAR.is_match(y) && y.trim().len() == 4) {
                info.year = info.year.or(y.trim().parse().ok());
                album = b.trim().to_owned();
            }
        }
        let artist_dir = from.or_else(|| up.next().filter(|d| !PASS_DIR.is_match(d)).cloned());
        if artist_dir.is_some() || info.track.is_some() {
            info.year = info.year.or(year);
            if info.album.is_empty() {
                info.album = text::recase(&spaced(&album));
            }
            if let Some(a) = artist_dir {
                if info.artist.is_empty() {
                    info.artist = a.clone();
                }
                if info.album_artist.is_empty() {
                    info.album_artist = a;
                }
            }
        } else if info.artist.is_empty() {
            info.artist = album;
        }
    }
    info.confidence = if info.artist.is_empty() { 40 } else { 70 };
    info
}

fn audiobook(path: &Path, stem: &str, dirs: &[String]) -> Info {
    let tags = crate::probe::tags(path).unwrap_or_default();
    let mut info = Info { kind: Kind::Audiobook, year: tags.year, ids: tags.ids, ..Info::default() };
    let s = spaced(stem);
    if let Some(m) = MUSIC_FILE.captures(&s) {
        info.track = num(&m[2]);
        info.episode_title = tidy(&m[3]);
    }
    info.track = tags.track.or(info.track);
    let useful: Vec<&String> = dirs
        .iter()
        .filter(|d| !PASS_DIR.is_match(d) && !matches!(text::key(d).as_str(), "audiobooks" | "audiobook"))
        .collect();
    info.title = if !tags.album.is_empty() {
        tags.album
    } else if info.track.is_some() && !useful.is_empty() {
        useful[0].clone()
    } else {
        tags.title.clone()
    };
    info.artist = if tags.album_artist.is_empty() { tags.artist } else { tags.album_artist };
    if info.title.is_empty() {
        info.title = s.clone();
    }
    if info.artist.is_empty() {
        if let Some((a, t)) = info.title.clone().split_once(" - ") {
            info.artist = a.trim().to_owned();
            info.title = t.trim().to_owned();
        } else {
            let at = usize::from(info.track.is_some());
            info.artist = useful.get(at).map(|d| (*d).clone()).unwrap_or_default();
        }
    }
    info.confidence = if info.artist.is_empty() { 50 } else { 80 };
    info
}

fn music_video(stem: &str, dirs: &[String]) -> Info {
    let mut info = Info { kind: Kind::MusicVideo, ..Info::default() };
    let end = find_year(stem, stem.len());
    quality(stem, end.map_or(stem.len(), |(_, i)| i), &mut info);
    let mut s = stem.replace('_', " ");
    s = YT_ID.replace(&s, "").into_owned();
    s = MV_TAG.replace(&s, "").into_owned();
    if let Some(m) = STRONG.find(&s) {
        s.truncate(m.start());
    }
    let s = if s.contains(' ') { s } else { spaced(&s) };
    match s.split_once(" - ").or_else(|| s.split_once(" – ")) {
        Some((a, t)) => {
            info.artist = text::recase(a.trim());
            info.title = text::recase(&tidy(t));
            info.confidence = 85;
        }
        None => {
            info.title = text::recase(&tidy(&s));
            info.artist =
                naming_dir(dirs).filter(|d| !text::key(d).contains("music video")).cloned().unwrap_or_default();
            info.confidence = 50;
        }
    }
    info.year = end.map(|(y, _)| y);
    info
}

fn creator(path: &Path, stem: &str, dirs: &[String]) -> Info {
    let mut info = Info { kind: Kind::Creator, confidence: 60, ..Info::default() };
    let mut s = stem.to_owned();
    for r in [&*YT_ID, &*YT_OLD] as [&Regex; 2] {
        if let Some(m) = r.captures(&s)
            && looks_like_video_id(&m[1])
        {
            info.video_id = m[1].to_owned();
            let at = m.get(0).expect("group 0").start();
            s.truncate(at);
            info.confidence = 80;
            break;
        }
    }
    if let Some(m) = DATE_PACKED.captures(&s) {
        info.date = format!("{}-{}-{}", &m[1], &m[2], &m[3]);
        s = s[8..].to_owned();
    } else if let Some(m) = DATE_YMD.captures(&s) {
        info.date = format!("{}-{}-{}", &m[1], &m[2], &m[3]);
        let (a, b) = (m.get(1).expect("1").start(), m.get(3).expect("3").end());
        s.replace_range(a..b, " ");
        s = once!(r"[\[(]\s*[\])]").replace_all(&s, " ").into_owned();
    }
    let s = if s.trim().contains(' ') { s.replace('_', " ") } else { spaced(&s) };
    info.title = tidy(&s);
    let up: Vec<&String> = dirs
        .iter()
        .filter(|d| {
            !PASS_DIR.is_match(d) && !matches!(text::key(d).as_str(), "youtube" | "creator videos" | "creators")
        })
        .collect();
    let under_root = dirs
        .iter()
        .position(|d| matches!(text::key(d).as_str(), "youtube" | "creator videos" | "creators" | "youtube channels"));
    match (under_root, up.as_slice()) {
        // Creator videos/Channel/Playlist/file
        (Some(n), _) if n >= 2 => {
            info.channel = dirs[n - 1].clone();
            info.playlist = dirs[0].clone();
        }
        (_, [c, ..]) => info.channel = (*c).clone(),
        _ => {}
    }
    if let Some((a, t)) = info.title.clone().split_once(" - ")
        && info.channel.is_empty()
    {
        info.channel = a.trim().to_owned();
        info.title = t.trim().to_owned();
    }
    if let Some(j) = Some(path.with_extension("info.json"))
        .filter(|p| disk::seen(p).is_ok())
        .and_then(|p| disk::read(p).ok())
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
    {
        let get = |k: &str| j.get(k).and_then(|v| v.as_str()).unwrap_or("").to_owned();
        let take = |slot: &mut String, v: String| {
            if !v.is_empty() {
                *slot = v;
            }
        };
        take(&mut info.title, get("title"));
        take(&mut info.channel, if get("channel").is_empty() { get("uploader") } else { get("channel") });
        take(&mut info.video_id, get("id"));
        take(&mut info.playlist, get("playlist_title"));
        let d = get("upload_date");
        if d.len() == 8 && d.chars().all(|c| c.is_ascii_digit()) {
            info.date = format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..]);
        }
        info.confidence = 98;
        info.note("Read from the .info.json beside it");
    }
    info.year = info.date.get(..4).and_then(|y| y.parse().ok());
    info
}

fn book(stem: &str) -> Info {
    let mut info = Info { kind: Kind::Book, confidence: 55, ..Info::default() };
    let y = find_year(stem, stem.len());
    info.year = y.map(|(y, _)| y);
    let head = y.map_or(stem, |(_, i)| &stem[..i]);
    let s = spaced(&tidy(head));
    if let Some((a, t)) = s.split_once(" - ") {
        info.artist = a.trim().to_owned();
        info.title = tidy(t);
        info.confidence = 65;
        return info;
    }
    if let Some(m) = COMIC.captures(&s).filter(|m| wordish(&m[1])) {
        info.title = text::recase(&tidy(&m[1]));
        info.track = num(&m[2]);
        info.confidence = 75;
        return info;
    }
    info.title = text::recase(&tidy(&s));
    info
}

fn disc(path: &Path, stem: &str, dirs: &[String]) -> Info {
    let probed = crate::probe::disc_image(path).unwrap_or_default();
    let mut info = video(path, stem, dirs, None);
    if info.title.is_empty() || is_meaningless(stem) {
        // "LANTERN_HILL_D1": the label the disc was given.
        let label = once!(r"(?i)[\s_.-]+(?:d|disc|disk|cd)[\s_.-]*(\d{1,2})$").replace(&probed.label, "").into_owned();
        let label = once!(r"(?i)[\s_](?:16x9|4x3|ws|ntsc|pal|r[1-6]|na|us|uk)$").replace(&label, "").into_owned();
        if wordish(&label)
            && !GENERIC.is_match(&label)
            && !once!(r"(?i)^(?:dvd[\s_]?video|dvdvolume|logical.*|cdrom|new)$").is_match(&label)
        {
            info.title = text::recase(&spaced(&label));
            info.confidence = 60;
            info.note(format!("The title is from the disc's label, {}", probed.label));
        }
    }
    if let Some(m) = once!(r"(?i)[\s_.\-(\[]+(?:d|disc|disk)[\s_.-]*(\d{1,2})[\])]?$").captures(stem) {
        info.disc = num(&m[1]);
        let cut = title_from(&stem[..m.get(0).expect("0").start()]);
        if info.kind == Kind::Movie && info.year.is_none() && !cut.is_empty() {
            info.title = cut;
        }
    }
    info.disc_kind = probed.kind;
    if !info.kind.is_series() {
        info.kind = Kind::Disc;
        if probed.checked && info.disc_kind.is_empty() {
            info.confidence = info.confidence.min(40);
            info.note("Not a DVD, Blu-ray or game disc: maybe software");
        }
    } else {
        info.note("A disc of a series");
    }
    info
}

/// Region, languages, revision and the rest from a dump's name, as No-Intro, Redump, TOSEC and GoodTools write them.
pub fn game_name(stem: &str, info: &mut Info) {
    let mut s = stem.to_owned();
    if !s.contains(' ') && !s.contains('(') {
        s = spaced(&s);
    }
    let first = ROM_TAG.find(&s).map_or(s.len(), |m| m.start());
    let mut flags = Vec::new();
    for m in ROM_TAG.captures_iter(&s) {
        let round = m.get(1).is_some();
        let t = m.get(1).or(m.get(2)).map_or("", |g| g.as_str()).trim();
        if t.is_empty() {
            continue;
        }
        if round && REGION.is_match(t) && info.region.is_empty() {
            info.region = match t.to_uppercase().as_str() {
                "U" | "1" => "USA".into(),
                "E" => "Europe".into(),
                "J" => "Japan".into(),
                "W" | "JUE" => "World".into(),
                "JU" => "Japan, USA".into(),
                "UE" => "USA, Europe".into(),
                "JE" => "Japan, Europe".into(),
                "F" => "France".into(),
                "G" => "Germany".into(),
                "S" => "Spain".into(),
                "I" => "Italy".into(),
                "K" => "Korea".into(),
                "UK" => "UK".into(),
                "A" => "Australia".into(),
                "B" => "Brazil".into(),
                "C" => "China".into(),
                _ => t.to_owned(),
            };
        } else if let Some(r) = ROM_REV.captures(t) {
            info.revision = if r.get(1).is_some() { format!("Rev {}", r[1].to_uppercase()) } else { t.to_owned() };
        } else if let Some(d) = ROM_DISC.captures(t) {
            // "Side B" is the second. A number too long to be one is none.
            let letter = d[1].bytes().next().filter(u8::is_ascii_alphabetic);
            info.disc = num(&d[1]).or_else(|| letter.map(|c| u32::from(c.to_ascii_lowercase() - b'a') + 1));
        } else if round && ROM_LANGS.is_match(t) {
            info.language = t.to_owned();
        } else if t == "!" {
            info.note("Marked as a good dump");
        } else if YEAR.is_match(t) && t.len() == 4 {
            info.year = t.parse().ok();
        } else {
            flags.push(if round { format!("({t})") } else { format!("[{t}]") });
        }
    }
    info.flags = flags.join(" ");
    info.title = text::recase(&tidy(&s[..first].replace('_', " ")));
    if info.title.is_empty() {
        info.title = stem.to_owned();
    }
}

fn game(path: &Path, stem: &str, ext: &str) -> Info {
    let mut info = Info { kind: Kind::Game, confidence: 60, ..Info::default() };
    game_name(stem, &mut info);
    if !info.region.is_empty() {
        info.confidence = 80;
    }
    let folder = folder_console(path);
    let inner = if ext == "zip" { crate::probe::zip_single(path) } else { None };
    let real_ext = inner.as_ref().map_or(ext.to_owned(), |(n, ..)| text::ext_of(n));
    if let Some(d) = crate::probe::disc_image(path).filter(|d| !d.system.is_empty()) {
        info.system = d.system;
        info.serial = d.serial;
        if !d.title.is_empty() && (is_meaningless(stem) || info.title == info.serial) {
            info.title = text::recase(&spaced(&d.title));
        }
        info.confidence = info.confidence.max(75);
    }
    if info.system.is_empty() {
        info.system = consoles::by_ext(&real_ext)
            .filter(|_| real_ext != "md" || folder.is_some())
            .map(|c| c.id.clone())
            .or_else(|| folder.map(str::to_owned))
            .unwrap_or_default();
    }
    if folder == Some(consoles::ARCADE) {
        info.system = consoles::ARCADE.into();
        info.locked = true;
        info.note("Arcade sets are found by their short file name, so this one keeps it");
    }
    if info.system.is_empty() {
        info.confidence = info.confidence.min(45);
        info.note("The console wasn't recognized: choose it");
    }
    info
}
