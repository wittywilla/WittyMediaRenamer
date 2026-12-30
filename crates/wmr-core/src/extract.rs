//! What lies inside a media file besides its picture and first sound, and taking it out into files beside it: subtitles,
//! chapters, covers, fonts and other attachments, more sound tracks, and its tags. The file itself is only read.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};

use crate::text::safe_part;
use crate::{chapters, disk, lang, tools};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum What {
    Subtitle,
    Chapters,
    Cover,
    Font,
    Attachment,
    Audio,
    Tags,
}

impl What {
    pub const ALL: [What; 7] =
        [What::Subtitle, What::Chapters, What::Cover, What::Font, What::Attachment, What::Audio, What::Tags];
    pub fn label(self) -> &'static str {
        match self {
            What::Subtitle => "Subtitles",
            What::Chapters => "Chapters",
            What::Cover => "Cover pictures",
            What::Font => "Fonts",
            What::Attachment => "Other attachments",
            What::Audio => "Sound tracks",
            What::Tags => "Tags",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub what: What,
    /// The stream's number in the file.
    pub index: Option<u64>,
    /// Two letters, or `und`.
    pub language: String,
    /// For a person: "ASS, Signs & Songs", "24 chapters".
    pub about: String,
    pub ext: String,
    /// What it is called, for an attachment.
    pub name: String,
    pub forced: bool,
    pub hearing_impaired: bool,
    /// Text in a form only MP4 has: written anew as SRT.
    convert: bool,
}

/// What a file holds.
pub fn look(path: &Path) -> Result<Vec<Part>, String> {
    tools::find("ffprobe").ok_or("ffprobe wasn't found")?;
    let v = crate::probe::ffprobe(path).ok_or("ffprobe couldn't read this file")?;
    Ok(parts(&v))
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// Without anything that could upset a list or a terminal, and not endless.
fn short(t: &str) -> String {
    crate::vet::harmless(t).chars().take(80).collect()
}

/// Only the last part of a name, made safe: a file can give an attachment any name, also one that is a path.
fn attachment_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let (stem, ext) = last.split_at(last.rfind('.').filter(|i| *i > 0 && last.len() - i <= 12).unwrap_or(last.len()));
    let whole = format!("{}{}", crate::vet::harmless(stem), crate::vet::harmless(ext));
    let n = safe_part(&crate::text::safe(&whole), 0);
    // Windows acts on these by themselves when the folder is opened.
    if ["desktop.ini", "autorun.inf"].contains(&n.to_lowercase().as_str()) { format!("_{n}") } else { n }
}

fn parts(v: &Value) -> Vec<Part> {
    let mut out = Vec::new();
    let mut sounds = 0;
    for t in v["streams"].as_array().into_iter().flatten().take(2000) {
        let codec = s(&t["codec_name"]);
        let tag = |k: &str| {
            t["tags"]
                .as_object()
                .and_then(|o| o.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)))
                .map_or("", |(_, v)| s(v))
        };
        let on = |k: &str| t["disposition"][k] == 1;
        let title = short(tag("title"));
        let named = |what: String| if title.is_empty() { what } else { format!("{what}, {title}") };
        let mut p = Part {
            what: What::Subtitle,
            index: t["index"].as_u64(),
            language: lang::code(tag("language")).unwrap_or("und").to_owned(),
            about: String::new(),
            ext: String::new(),
            name: String::new(),
            forced: on("forced"),
            hearing_impaired: on("hearing_impaired") || title.to_lowercase().contains("sdh"),
            convert: false,
        };
        if p.index.is_none() {
            continue;
        }
        match s(&t["codec_type"]) {
            "subtitle" => {
                let (ext, name) = match codec {
                    "subrip" | "srt" => ("srt", "SRT"),
                    "mov_text" | "text" => ("srt", "Text"),
                    "ass" | "ssa" => ("ass", "ASS"),
                    "webvtt" => ("vtt", "WebVTT"),
                    "hdmv_pgs_subtitle" => ("sup", "Blu-ray pictures"),
                    "dvd_subtitle" => ("mks", "DVD pictures"),
                    "dvb_subtitle" => ("mks", "DVB pictures"),
                    // Lies in the picture or has no file of its own.
                    _ => continue,
                };
                p.convert = matches!(codec, "mov_text" | "text");
                (p.ext, p.about) = (ext.into(), named(name.into()));
            }
            "audio" => {
                sounds += 1;
                // The first is the film's own sound.
                if sounds == 1 {
                    continue;
                }
                p.what = What::Audio;
                p.ext = match codec {
                    "aac" | "alac" => "m4a",
                    "ac3" => "ac3",
                    "eac3" => "eac3",
                    "dts" => "dts",
                    "flac" => "flac",
                    "mp3" => "mp3",
                    "opus" => "opus",
                    "vorbis" => "ogg",
                    "truehd" => "thd",
                    _ => "mka",
                }
                .into();
                let ch = t["channels"].as_u64().map(|c| format!(" {c} channels")).unwrap_or_default();
                p.about = named(format!("{}{ch}", short(codec).to_uppercase()));
            }
            "video" if on("attached_pic") => {
                p.what = What::Cover;
                p.ext = match codec {
                    "mjpeg" => "jpg",
                    "png" => "png",
                    "webp" => "webp",
                    "gif" => "gif",
                    "bmp" => "bmp",
                    _ => continue,
                }
                .into();
                p.language = "und".into();
                p.about = format!("{} × {}", t["width"].as_u64().unwrap_or(0), t["height"].as_u64().unwrap_or(0));
            }
            "attachment" => {
                let name = tag("filename");
                let mime = tag("mimetype").to_lowercase();
                let ext = crate::text::ext_of(name);
                let font = mime.contains("font") || ["ttf", "otf", "ttc", "woff", "woff2"].contains(&ext.as_str());
                p.what = if font { What::Font } else { What::Attachment };
                p.name = attachment_name(name);
                if p.name.is_empty() {
                    p.name = format!("attachment {}", p.index.unwrap_or(0));
                }
                p.language = "und".into();
                p.about = short(&p.name);
            }
            _ => continue,
        }
        out.push(p);
    }
    let whole = |what, about, ext: &str| Part {
        what,
        index: None,
        language: "und".into(),
        about,
        ext: ext.into(),
        name: String::new(),
        forced: false,
        hearing_impaired: false,
        convert: false,
    };
    let n = chapters::embedded(v).len();
    if n > 0 {
        out.push(whole(What::Chapters, format!("{n} chapters"), "chapters.txt"));
    }
    // What every FFmpeg file says of itself isn't worth a file.
    let own = ["encoder", "major_brand", "minor_version", "compatible_brands", "creation_time"];
    let n = v["format"]["tags"]
        .as_object()
        .map_or(0, |o| o.keys().filter(|k| !own.contains(&k.to_lowercase().as_str())).count());
    if n > 0 {
        out.push(whole(What::Tags, format!("{n} tags"), "tags.json"));
    }
    out.sort_by_key(|p| p.what);
    out
}

/// What came of it.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Took {
    pub made: Vec<PathBuf>,
    /// Files that were there already. They were left as they are.
    pub there: usize,
    pub failed: Vec<String>,
}

/// Where each part goes: no two the same.
fn places(file: &Path, parts: &[Part]) -> Vec<PathBuf> {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let mut used = HashSet::new();
    parts
        .iter()
        .map(|p| {
            let inside = matches!(p.what, What::Font | What::Attachment);
            let (base, ext) = if inside {
                match p.name.rfind('.').filter(|i| *i > 0) {
                    Some(i) => (p.name[..i].to_owned(), p.name[i..].to_owned()),
                    None => (p.name.clone(), String::new()),
                }
            } else {
                let mut b = stem.clone();
                if p.what == What::Cover {
                    b.push_str("-cover");
                }
                if p.language != "und" {
                    b = format!("{b}.{}", p.language);
                }
                if p.forced {
                    b.push_str(".forced");
                }
                if p.hearing_impaired {
                    b.push_str(".sdh");
                }
                (b, format!(".{}", p.ext))
            };
            let dir = if inside {
                file.with_file_name(format!("{stem} - {}", if p.what == What::Font { "fonts" } else { "attachments" }))
            } else {
                file.parent().unwrap_or(Path::new(".")).to_path_buf()
            };
            (1..)
                .map(|n| dir.join(if n == 1 { format!("{base}{ext}") } else { format!("{base}.{n}{ext}") }))
                .find(|q| used.insert(q.to_string_lossy().to_lowercase()))
                .unwrap_or_default()
        })
        .collect()
}

/// Takes parts out into files beside the media file. Nothing that exists is replaced.
pub fn take(file: &Path, parts: &[Part], stop: &AtomicBool) -> Result<Took, String> {
    let mut out = Took::default();
    let mut want: Vec<(&Part, PathBuf)> = Vec::new();
    for (p, to) in parts.iter().zip(places(file, parts)) {
        if disk::exists(&to) { out.there += 1 } else { want.push((p, to)) }
    }
    if want.is_empty() {
        return Ok(out);
    }
    let here = file.parent().unwrap_or(Path::new("."));
    // Made apart, so that a broken one never lies among a person's files.
    let far = crate::netfs::is_remote(file);
    let beside = if far { std::env::temp_dir() } else { tools::arg_path(here) };
    let tmp =
        crate::near::fresh_dir(&beside, ".wmr-extract").map_err(|e| format!("Nothing can be written here: {e}"))?;
    let done = fill(file, &want, &tmp, stop);
    if done.is_ok() {
        for (i, (p, to)) in want.iter().enumerate() {
            let made = tmp.join(format!("{i}.part"));
            if !std::fs::metadata(&made).is_ok_and(|m| m.len() > 0) {
                out.failed.push(format!("{} ({}) couldn't be taken out", p.about, p.what.label().to_lowercase()));
                continue;
            }
            let put = || -> std::io::Result<()> {
                if let Some(d) = to.parent()
                    && matches!(p.what, What::Font | What::Attachment)
                {
                    // It may have come with the media file, and lead anywhere.
                    if disk::symlink_metadata(d).is_ok_and(|m| m.is_symlink()) {
                        return Err(std::io::Error::other("its folder is a link to another place"));
                    }
                    disk::create_dir_all(d)?;
                }
                if disk::exists(to) {
                    return Err(std::io::ErrorKind::AlreadyExists.into());
                }
                if far {
                    return disk::copy(&made, to).map(|_| ());
                }
                // A second name can't replace a file that appears just now. Some disks don't have those.
                match std::fs::hard_link(&made, to) {
                    Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => disk::rename(&made, to),
                    r => r,
                }
            };
            match put() {
                Ok(()) => out.made.push(to.clone()),
                Err(e) => out.failed.push(format!("{}: {e}", to.display())),
            }
        }
    }
    // Only this call's own folder.
    let _ = std::fs::remove_dir_all(&tmp);
    done.map(|()| out)
}

/// FFmpeg reads the file once for everything. If one part spoils that, they are taken one by one.
fn fill(file: &Path, want: &[(&Part, PathBuf)], tmp: &Path, stop: &AtomicBool) -> Result<(), String> {
    let at = |i: usize| tmp.join(format!("{i}.part"));
    let streams: Vec<usize> = (0..want.len()).filter(|i| want[*i].0.index.is_some()).collect();
    if streams.len() < want.len() {
        let v = crate::probe::ffprobe(file).ok_or("ffprobe couldn't read this file")?;
        for (i, (p, _)) in want.iter().enumerate().filter(|(_, (p, _))| p.index.is_none()) {
            let text = if p.what == What::Chapters { ogm(&chapters::embedded(&v)) } else { tags(&v)? };
            std::fs::write(at(i), text).map_err(|e| e.to_string())?;
        }
    }
    if streams.is_empty() {
        return Ok(());
    }
    // Some at a time: the words a program is started with have a limit too.
    for some in streams.chunks(50) {
        if !ffmpeg(file, want, some, &at, tmp, stop)? && some.len() > 1 {
            for i in some {
                let _ = std::fs::remove_file(at(*i));
            }
            for i in some {
                if !ffmpeg(file, want, &[*i], &at, tmp, stop)? {
                    let _ = std::fs::remove_file(at(*i));
                }
            }
        }
    }
    Ok(())
}

/// Everything in a folder. FFmpeg's complaints count too.
fn size_of(dir: &Path) -> u64 {
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
}

fn ffmpeg(
    file: &Path,
    want: &[(&Part, PathBuf)],
    which: &[usize],
    at: &dyn Fn(usize) -> PathBuf,
    tmp: &Path,
    stop: &AtomicBool,
) -> Result<bool, String> {
    let ff = tools::find("ffmpeg").ok_or("FFmpeg wasn't found")?;
    let attached = |i: &&usize| matches!(want[**i].0.what, What::Font | What::Attachment);
    let mut a: Vec<OsString> = ["-v", "error", "-nostdin", "-n"].map(OsString::from).to_vec();
    for i in which.iter().filter(attached) {
        a.push(format!("-dump_attachment:{}", want[*i].0.index.unwrap_or(0)).into());
        a.push(at(*i).into());
    }
    a.extend(tools::input_guard(file).map(OsString::from));
    a.push("-i".into());
    a.push(tools::arg_path(file).into());
    let mut any = false;
    for i in which.iter().filter(|i| !attached(i)) {
        any = true;
        let p = want[*i].0;
        a.extend(["-map".into(), format!("0:{}", p.index.unwrap_or(0)).into()]);
        a.extend(["-c", if p.convert { "srt" } else { "copy" }].map(OsString::from));
        let form = match (p.what, p.ext.as_str()) {
            (What::Cover, _) => "image2",
            (_, "vtt") => "webvtt",
            (_, "mks" | "mka") => "matroska",
            (_, "m4a") => "ipod",
            (_, "thd") => "truehd",
            (_, e) => e,
        };
        if p.what == What::Cover {
            a.extend(["-frames:v", "1", "-update", "1"].map(OsString::from));
        }
        a.extend(["-f".into(), form.into(), at(*i).into()]);
    }
    if !any {
        // It wants something to make, or it calls the job failed.
        a.extend(["-map", "0", "-c", "copy", "-t", "0", "-f", "null", "-"].map(OsString::from));
    }
    // Parts can be packed, and half a megabyte can unpack to as many gigabytes as someone likes.
    let most = disk::metadata(file).map_or(0, |m| m.len()).saturating_mul(4).saturating_add(64 << 20);
    // Into a file: a full pipe would hold it up.
    let said = std::fs::File::create(tmp.join("said.txt")).map_err(|e| e.to_string())?;
    let mut child = tools::command(&ff)
        .args(a)
        .stdout(Stdio::null())
        .stderr(said)
        .spawn()
        .map_err(|e| format!("FFmpeg didn't start: {e}"))?;
    loop {
        if stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Stopped".into());
        }
        let ended = child.try_wait().map_err(|e| e.to_string())?;
        if size_of(tmp) > most {
            let _ = child.kill();
            let _ = child.wait();
            return Err("This file unpacks to far more than it can honestly hold, so nothing was taken out".into());
        }
        if let Some(st) = ended {
            let all = which.iter().all(|i| std::fs::metadata(at(*i)).is_ok_and(|m| m.len() > 0));
            // With attachments alone its own verdict says nothing.
            return Ok(all && (st.success() || !any));
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

/// The form mkvmerge, MP4Box and most others read.
fn ogm(marks: &[chapters::Mark]) -> String {
    let mut out = String::new();
    for (i, m) in marks.iter().enumerate() {
        let ms = (m.start.max(0.0) * 1000.0).round() as u64;
        let (h, min, sec, ms) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000);
        let name: String = m.title.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        out +=
            &format!("CHAPTER{:02}={h:02}:{min:02}:{sec:02}.{ms:03}\nCHAPTER{:02}NAME={}\n", i + 1, i + 1, name.trim());
    }
    out
}

fn tags(v: &Value) -> Result<String, String> {
    let streams: Vec<Value> = v["streams"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["tags"].is_object())
        .map(|s| json!({ "stream": s["index"], "type": s["codec_type"], "tags": s["tags"] }))
        .collect();
    serde_json::to_string_pretty(&json!({ "file": v["format"]["tags"], "streams": streams })).map_err(|e| e.to_string())
}
