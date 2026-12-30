//! What a file's own bytes say: disc images, music tags, a zip's one game, length and tracks.

use crate::disk::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::{Accessor, ItemKey};
use serde_json::Value;

use crate::model::Info;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DiscImage {
    /// The volume's label.
    pub label: String,
    /// `dvd` or `bluray` for a video disc.
    pub kind: String,
    /// The console of a game disc.
    pub system: String,
    pub serial: String,
    /// The game's name, where the disc holds one.
    pub title: String,
    /// It could be read, so an empty `kind` means it isn't a video disc.
    pub checked: bool,
}

/// Reads data sectors out of plain (2048) and raw (2352) images.
struct Sectors {
    f: File,
    size: u64,
    skip: u64,
}

impl Sectors {
    fn open(path: &Path) -> Option<Sectors> {
        let mut f = File::open(path).ok()?;
        let mut head = [0u8; 16];
        f.read_exact(&mut head).ok()?;
        let raw = head[0] == 0 && head[1..11].iter().all(|b| *b == 0xFF) && head[11] == 0;
        let (size, skip) = match (raw, head[15]) {
            (true, 2) => (2352, 24),
            (true, _) => (2352, 16),
            _ => (2048, 0),
        };
        Some(Sectors { f, size, skip })
    }

    fn read(&mut self, lba: u64, bytes: usize) -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(bytes);
        let mut n = lba;
        while out.len() < bytes {
            let mut b = vec![0u8; 2048.min(bytes - out.len())];
            self.f.seek(SeekFrom::Start(n * self.size + self.skip)).ok()?;
            self.f.read_exact(&mut b).ok()?;
            out.extend(b);
            n += 1;
        }
        Some(out)
    }

    /// The entries of a folder: name, place, size.
    fn list(&mut self, lba: u64, size: usize) -> Vec<(String, u64, usize)> {
        let Some(d) = self.read(lba, size.min(1 << 18)) else { return Vec::new() };
        let mut out = Vec::new();
        let mut i = 0;
        while i + 33 < d.len() {
            let len = d[i] as usize;
            if len == 0 {
                i = (i / 2048 + 1) * 2048;
                continue;
            }
            let Some(r) = d.get(i..i + len).filter(|r| r.len() > 33) else { break };
            let name_len = r[32] as usize;
            let name = r.get(33..33 + name_len).unwrap_or(&[]);
            let name = String::from_utf8_lossy(name).split(';').next().unwrap_or("").to_uppercase();
            out.push((name, le32(&r[2..6]).into(), le32(&r[10..14]) as usize));
            i += len;
        }
        out
    }
}

/// A whole file that should be small: nothing when it isn't.
pub(crate) fn read_small(path: &Path, most: u64) -> Option<Vec<u8>> {
    let f = File::open(path).ok()?;
    if f.metadata().ok()?.len() > most {
        return None;
    }
    let mut out = Vec::new();
    // A device or a pipe has no size to go by.
    f.take(most + 1).read_to_end(&mut out).ok()?;
    (out.len() as u64 <= most).then_some(out)
}

fn le32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

fn text(b: &[u8]) -> String {
    let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).trim().to_owned()
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// Looks into an ISO, IMG or BIN. `None` when it can't be read as a disc.
pub fn disc_image(path: &Path) -> Option<DiscImage> {
    let ext = crate::text::ext_of(&path.to_string_lossy());
    // A cue sheet names its image; the first track is the data.
    if ext == "cue" {
        let cue = read_small(path, 1 << 20)?;
        let cue = String::from_utf8_lossy(&cue).into_owned();
        let bin =
            cue.lines().find_map(|l| l.trim().strip_prefix("FILE ").and_then(|r| r.split('"').nth(1)))?.to_owned();
        if bin.contains(['/', '\\', ':', '\0']) || crate::text::ext_of(&bin) == "cue" {
            return None;
        }
        return disc_image(&path.with_file_name(bin));
    }
    if !matches!(ext.as_str(), "iso" | "img" | "bin" | "gcm" | "mdf" | "nrg") {
        return None;
    }
    let mut s = Sectors::open(path)?;
    let mut d = DiscImage::default();
    let head = s.read(0, 2048)?;
    let game = |d: &mut DiscImage, sys: &str| sys.clone_into(&mut d.system);
    if head[0x1C..0x20] == [0xC2, 0x33, 0x9F, 0x3D] || head[0x18..0x1C] == [0x5D, 0x1C, 0x9E, 0xA3] {
        game(&mut d, if head[0x18] == 0x5D { "wii" } else { "gc" });
        d.serial = text(&head[..6]);
        d.title = text(&head[0x20..0x60]);
        d.checked = true;
        return Some(d);
    }
    if head.starts_with(b"SEGA SEGAKATANA") {
        game(&mut d, "dc");
        d.title = text(&head[0x80..0x100]);
        d.checked = true;
        return Some(d);
    }
    if s.read(32, 20).is_some_and(|b| b.starts_with(b"MICROSOFT*XBOX*MEDIA")) {
        game(&mut d, "xbox");
        d.checked = true;
        return Some(d);
    }
    let vol = s.read(16, 2048)?;
    if &vol[1..6] == b"CD001" {
        d.checked = true;
        d.label = text(&vol[40..72]);
        let system = text(&vol[8..40]);
        let root = s.list(le32(&vol[158..162]).into(), le32(&vol[166..170]) as usize);
        let find = |n: &str| root.iter().find(|e| e.0 == n).cloned();
        if find("VIDEO_TS").is_some() {
            d.kind = "dvd".into();
        } else if find("BDMV").is_some() {
            d.kind = "bluray".into();
        } else if let Some((_, lba, size)) = find("SYSTEM.CNF") {
            let cnf = String::from_utf8_lossy(&s.read(lba, size.min(2048))?).to_uppercase();
            game(&mut d, if cnf.contains("BOOT2") { "ps2" } else { "ps1" });
            crate::text::rx!(SERIAL, r"([A-Z]{4})[_-](\d{3})\.?(\d{2})");
            if let Some(m) = SERIAL.captures(&cnf) {
                d.serial = format!("{}-{}{}", &m[1], &m[2], &m[3]);
            }
        } else if let Some((_, lba, size)) = find("UMD_DATA.BIN") {
            game(&mut d, "psp");
            let u = String::from_utf8_lossy(&s.read(lba, size.min(256))?).into_owned();
            d.serial = u.split('|').next().unwrap_or("").to_owned();
        } else if find("PS3_DISC.SFB").is_some() || find("PS3_GAME").is_some() {
            game(&mut d, "ps3");
        } else if system.starts_with("PLAYSTATION") {
            game(&mut d, "ps1");
        }
        if !d.kind.is_empty() || !d.system.is_empty() {
            return Some(d);
        }
    }
    // A Blu-ray has only the newer file system. Its folder's name is near the front.
    let front = s.read(16, 20 * 2048).unwrap_or_default();
    if contains(&front, b"NSR0") {
        d.checked = true;
        let mut far = vec![0u8; 8 << 20];
        s.f.seek(SeekFrom::Start(0)).ok()?;
        let n = s.f.read(&mut far).ok()?;
        if contains(&far[..n], b"BDMV") {
            d.kind = "bluray".into();
        } else if contains(&far[..n], b"VIDEO_TS") {
            d.kind = "dvd".into();
        }
    }
    d.checked.then_some(d)
}

/// A damaged file must not take the whole job down with it.
fn tagged(path: &Path) -> Option<lofty::file::TaggedFile> {
    std::panic::catch_unwind(|| lofty::read_from_path(path).ok()).ok().flatten()
}

/// A song's tags.
pub fn tags(path: &Path) -> Option<Info> {
    let file = tagged(path)?;
    let tag = file.primary_tag().or_else(|| file.first_tag())?;
    let get = |k: ItemKey| tag.get_string(k).unwrap_or("").trim().to_owned();
    let mut i = Info {
        title: tag.title().unwrap_or_default().trim().to_owned(),
        artist: tag.artist().unwrap_or_default().trim().to_owned(),
        album: tag.album().unwrap_or_default().trim().to_owned(),
        genre: tag.genre().unwrap_or_default().trim().to_owned(),
        album_artist: get(ItemKey::AlbumArtist),
        track: tag.track().filter(|n| *n > 0),
        disc: tag.disk().filter(|n| *n > 0),
        ..Info::default()
    };
    i.year = [ItemKey::RecordingDate, ItemKey::Year, ItemKey::OriginalReleaseDate]
        .into_iter()
        .find_map(|k| get(k).get(..4).and_then(|y| y.parse().ok()))
        .filter(|y| *y > 1000);
    for (k, name) in [
        (ItemKey::MusicBrainzRecordingId, "musicbrainz-recording"),
        (ItemKey::MusicBrainzReleaseId, "musicbrainz-release"),
        (ItemKey::MusicBrainzReleaseGroupId, "musicbrainz-release-group"),
        (ItemKey::Isrc, "isrc"),
    ] {
        let v = get(k);
        if !v.is_empty() {
            i.ids.insert(name.into(), v);
        }
    }
    Some(i)
}

/// A song's length without FFmpeg.
pub fn audio_seconds(path: &Path) -> Option<f64> {
    let d = tagged(path)?.properties().duration().as_secs_f64();
    (d > 0.0).then_some(d)
}

/// The one file in a zip: its name, size and CRC-32, straight from the zip's own list.
pub fn zip_single(path: &Path) -> Option<(String, u64, u32)> {
    let mut z = zip::ZipArchive::new(File::open(path).ok()?).ok()?;
    let mut files = Vec::new();
    if z.len() > 64 {
        return None;
    }
    for i in 0..z.len() {
        let e = z.by_index_raw(i).ok()?;
        if e.is_file() {
            files.push((e.name().ok()?.into_owned(), e.size(), e.crc32()));
        }
    }
    (files.len() == 1).then(|| files.remove(0))
}

/// Everything ffprobe says about a file.
pub fn ffprobe(path: &Path) -> Option<Value> {
    let mut c = crate::tools::command(&crate::tools::find("ffprobe")?);
    c.args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams", "-show_chapters"])
        .args(crate::tools::input_guard(path))
        .arg("-i")
        .arg(crate::tools::arg_path(path));
    let out = crate::tools::run(&mut c, std::time::Duration::from_secs(90), 32 << 20).ok()?;
    serde_json::from_slice(&out.stdout).ok().filter(|v: &Value| v.get("format").is_some())
}

pub fn duration(path: &Path) -> Option<f64> {
    audio_seconds(path)
        .or_else(|| ffprobe(path)?.pointer("/format/duration")?.as_str()?.parse().ok())
        .filter(|d| *d > 0.0 && d.is_finite())
}

/// Fills in what the name left out with what the video really is.
pub fn fill_from_streams(info: &mut Info, v: &Value) {
    let streams = v["streams"].as_array().cloned().unwrap_or_default();
    let of = |t: &str| streams.iter().find(|s| s["codec_type"] == t && s["disposition"]["attached_pic"] != 1).cloned();
    if let Some(s) = of("video") {
        let (w, h) = (s["width"].as_u64().unwrap_or(0), s["height"].as_u64().unwrap_or(0));
        info.resolution = match (w, h) {
            (0, 0) => info.resolution.clone(),
            (7000.., _) => "4320p".into(),
            (3000.., _) | (_, 1700..) => "2160p".into(),
            (1800.., _) | (_, 1000..) => "1080p".into(),
            (1200.., _) | (_, 700..) => "720p".into(),
            (_, 570..) => "576p".into(),
            _ => "480p".into(),
        };
        info.video_codec = match s["codec_name"].as_str().unwrap_or("") {
            "h264" => "x264".into(),
            "hevc" => "x265".into(),
            "av1" => "AV1".into(),
            "vp9" => "VP9".into(),
            "mpeg2video" => "MPEG2".into(),
            "mpeg4" => "XviD".into(),
            "" => info.video_codec.clone(),
            c => c.to_uppercase(),
        };
        let trc = s["color_transfer"].as_str().unwrap_or("");
        if info.hdr.is_empty() {
            info.hdr = match trc {
                "smpte2084" => "HDR".into(),
                "arib-std-b67" => "HLG".into(),
                _ => String::new(),
            };
        }
    }
    if let Some(s) = of("audio") {
        info.channels = match s["channels"].as_u64().unwrap_or(0) {
            0 => info.channels.clone(),
            n @ (1 | 2) => format!("{n}.0"),
            n => format!("{}.1", n - 1),
        };
        if info.audio_codec.is_empty() {
            info.audio_codec = s["codec_name"].as_str().unwrap_or("").to_uppercase();
        }
    }
}
