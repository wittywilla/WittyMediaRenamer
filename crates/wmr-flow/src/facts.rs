//! What is known about a file, as plain data that rules can be asked about.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use wmr_core::estimate::{Measured, Sound};
use wmr_core::{detect, disk, lang, probe, text};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Video,
    Sound,
    /// Nothing this can convert.
    #[default]
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Hdr {
    #[default]
    No,
    Hdr10,
    Hlg,
    DolbyVision,
}

impl Hdr {
    pub fn label(self) -> &'static str {
        match self {
            Hdr::No => "no HDR",
            Hdr::Hdr10 => "HDR10",
            Hdr::Hlg => "HLG",
            Hdr::DolbyVision => "Dolby Vision",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Video {
    pub index: u32,
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub kbps: f64,
    pub hdr: Hdr,
}

/// A sound or subtitle track.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub index: u32,
    pub codec: String,
    /// Two letters. Empty when the file doesn't say.
    pub language: String,
    pub title: String,
    pub channels: u32,
    pub kbps: f64,
    /// What it takes unpacked, in kbit/s.
    pub pcm: f64,
    pub forced: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Facts {
    pub path: PathBuf,
    pub size: u64,
    /// Seconds since 1970; 0 when it isn't known.
    pub modified: i64,
    pub kind: Kind,
    /// `mkv`, `mp4`, `avi` and so on: by what is in the file, not by its name.
    pub container: String,
    pub seconds: f64,
    pub video: Option<Video>,
    /// Further moving pictures, such as another angle.
    pub more_videos: Vec<u32>,
    pub sounds: Vec<Track>,
    pub subtitles: Vec<Track>,
    /// Pictures that aren't video, such as a poster.
    pub covers: Vec<u32>,
    /// Fonts for subtitles, and other attached files.
    pub attached: Vec<u32>,
    pub chapters: u32,
}

/// Whether this engine has any business with a file, by its name alone.
pub fn may_convert(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let e = text::ext_of(&name);
    !name.starts_with('.') && (detect::VIDEO.contains(&e.as_str()) || detect::AUDIO.contains(&e.as_str()) || e == "m4b")
}

fn num(v: &Value) -> f64 {
    let n = v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).unwrap_or(0.0);
    if n.is_finite() && n > 0.0 { n } else { 0.0 }
}

fn words(v: &Value, most: usize) -> String {
    text::printable(v.as_str().unwrap_or("")).chars().take(most).collect()
}

/// The size and age of a file, without looking into it.
pub fn stat(path: &Path) -> std::io::Result<(u64, i64)> {
    let m = disk::metadata(path)?;
    let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    Ok((m.len(), t.map_or(0, |t| t.as_secs() as i64)))
}

/// Reads a file with ffprobe. It takes a moment for each.
pub fn read(path: &Path) -> Result<Facts, String> {
    let (size, modified) = stat(path).map_err(|e| e.to_string())?;
    if wmr_core::tools::find("ffprobe").is_none() {
        return Err("ffprobe wasn't found. Preferences shows where to put it".into());
    }
    let v = probe::ffprobe(path).ok_or("FFmpeg can't read this file")?;
    Ok(from_probe(path, size, modified, &v))
}

/// The same from what ffprobe said.
pub fn from_probe(path: &Path, size: u64, modified: i64, v: &Value) -> Facts {
    let ext = text::ext_of(&path.to_string_lossy());
    let mut f = Facts {
        path: path.into(),
        size,
        modified,
        seconds: num(&v["format"]["duration"]),
        container: container(v["format"]["format_name"].as_str().unwrap_or(""), &ext),
        chapters: v["chapters"].as_array().map_or(0, |c| c.len() as u32),
        ..Facts::default()
    };
    let rate = |s: &Value| {
        let k = [&s["bit_rate"], &s["tags"]["BPS"], &s["tags"]["BPS-eng"]].into_iter().map(num).find(|n| *n > 0.0);
        k.unwrap_or(0.0) / 1000.0
    };
    // More tracks than anyone has.
    for s in v["streams"].as_array().into_iter().flatten().take(500) {
        let index = num(&s["index"]) as u32;
        let codec = words(&s["codec_name"], 40);
        match s["codec_type"].as_str() {
            Some("video") if s["disposition"]["attached_pic"] == 1 => f.covers.push(index),
            // A poster that lost its mark.
            Some("video") if matches!(codec.as_str(), "mjpeg" | "png") && f.video.is_some() => f.covers.push(index),
            Some("video") if f.video.is_some() => f.more_videos.push(index),
            Some("video") => {
                let fps = s["avg_frame_rate"].as_str().and_then(|r| r.split_once('/'));
                let fps = fps.map(|(a, b)| num(&a.into()) / num(&b.into()));
                f.video = Some(Video {
                    index,
                    codec,
                    width: num(&s["width"]) as u32,
                    height: num(&s["height"]) as u32,
                    fps: fps.filter(|f| f.is_finite() && (1.0..=240.0).contains(f)).unwrap_or(24.0),
                    kbps: rate(s),
                    hdr: hdr(s),
                });
            }
            Some("audio") => {
                let channels = (num(&s["channels"]) as u32).clamp(1, 64);
                let hz = Some(num(&s["sample_rate"])).filter(|n| *n > 0.0).unwrap_or(48_000.0);
                let bits = [&s["bits_per_raw_sample"], &s["bits_per_sample"]].into_iter().map(num).find(|n| *n > 0.0);
                let pcm = hz * bits.unwrap_or(16.0).min(24.0) * f64::from(channels) / 1000.0;
                let mut t = track(s, index, codec);
                (t.channels, t.kbps, t.pcm) = (channels, rate(s), pcm);
                if t.kbps == 0.0 {
                    t.kbps = usual_sound(&t);
                }
                f.sounds.push(t);
            }
            Some("subtitle") => f.subtitles.push(track(s, index, codec)),
            Some("attachment") => f.attached.push(index),
            _ => {}
        }
    }
    f.kind = match () {
        () if f.video.is_some() => Kind::Video,
        () if !f.sounds.is_empty() => Kind::Sound,
        () => Kind::Other,
    };
    let all = f.kbps();
    let sound: f64 = f.sounds.iter().map(|s| s.kbps).sum();
    if let Some(v) = f.video.as_mut().filter(|v| v.kbps <= 0.0 || v.kbps > all) {
        // MKV seldom says: what isn't sound is picture.
        v.kbps = (all - sound).max(all * 0.3);
    }
    f
}

fn track(s: &Value, index: u32, codec: String) -> Track {
    let language = s["tags"]["language"].as_str().filter(|l| l.len() < 40).and_then(lang::code).unwrap_or("");
    Track {
        index,
        codec,
        language: language.into(),
        title: words(&s["tags"]["title"], 200),
        forced: s["disposition"]["forced"] == 1,
        ..Track::default()
    }
}

/// What sound of a kind usually takes, for files that don't say.
fn usual_sound(t: &Track) -> f64 {
    let c = f64::from(t.channels);
    match t.codec.as_str() {
        "ac3" | "eac3" => 128.0 * c.min(5.0),
        "dts" => 250.0 * c,
        "truehd" | "mlp" => 600.0 * c,
        "flac" | "alac" => t.pcm * 0.6,
        p if p.starts_with("pcm") => t.pcm,
        _ => 64.0 * c,
    }
}

fn hdr(s: &Value) -> Hdr {
    let side = s["side_data_list"].as_array();
    let has =
        |w: &str| side.is_some_and(|l| l.iter().any(|d| d["side_data_type"].as_str().is_some_and(|t| t.contains(w))));
    match s["color_transfer"].as_str() {
        _ if has("DOVI") => Hdr::DolbyVision,
        Some("smpte2084") => Hdr::Hdr10,
        Some("arib-std-b67") => Hdr::Hlg,
        _ => Hdr::No,
    }
}

fn container(format: &str, ext: &str) -> String {
    let has = |w: &str| format.split(',').any(|f| f == w);
    match () {
        () if has("matroska") || has("webm") => if ext == "webm" { "webm" } else { "mkv" }.into(),
        // They are one family, told apart by name only.
        () if has("mp4") || has("mov") => match ext {
            "mov" | "m4a" | "m4b" | "3gp" => ext.into(),
            _ => "mp4".into(),
        },
        () if has("mpegts") => "ts".into(),
        () if has("mpeg") => "mpg".into(),
        () => format.split(',').next().unwrap_or("").chars().take(20).collect(),
    }
}

impl Facts {
    /// Everything together, in kbit/s.
    pub fn kbps(&self) -> f64 {
        if self.seconds > 0.0 { self.size as f64 * 8.0 / self.seconds / 1000.0 } else { 0.0 }
    }

    /// 2160, 1080, 720 and so on. A wide film of 1920 by 800 is 1080.
    pub fn lines(&self) -> Option<u32> {
        let v = self.video.as_ref().filter(|v| v.width > 0 && v.height > 0)?;
        // Held upright, a phone's video has them the other way round.
        let (w, h) = (v.width.max(v.height), v.width.min(v.height));
        Some(match (w, h) {
            (7000.., _) => 4320,
            (3000.., _) | (_, 1700..) => 2160,
            (2300.., _) | (_, 1300..) => 1440,
            (1800.., _) | (_, 1000..) => 1080,
            (1200.., _) | (_, 700..) => 720,
            (_, 570..) => 576,
            (_, 470..) => 480,
            _ => h,
        })
    }

    /// As the estimates want it.
    pub fn measured(&self) -> Measured {
        let sounds = self.sounds.iter();
        let sounds = sounds.map(|s| Sound { codec: s.codec.clone(), kbps: s.kbps, channels: s.channels, pcm: s.pcm });
        let v = self.video.clone().unwrap_or_default();
        Measured {
            size: self.size,
            seconds: self.seconds,
            codec: v.codec,
            kbps: v.kbps,
            width: v.width.into(),
            height: v.height.into(),
            fps: v.fps,
            sounds: sounds.collect(),
        }
    }

    pub fn name(&self) -> String {
        name_of(&self.path)
    }
}

pub fn name_of(p: &Path) -> String {
    text::printable(&p.file_name().unwrap_or_default().to_string_lossy())
}

/// The many ways to write a codec, as FFmpeg has it.
pub fn codec_key(said: &str) -> String {
    let k: String = said.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    match k.as_str() {
        "h264" | "x264" | "avc" => "h264",
        "h265" | "x265" | "hevc" => "hevc",
        "mpeg2" | "mpeg2video" => "mpeg2video",
        "mpeg1" | "mpeg1video" => "mpeg1video",
        "xvid" | "divx" | "mpeg4" => "mpeg4",
        "vc1" => "vc1",
        "wmv" | "wmv3" => "wmv3",
        _ => return if k.is_empty() { said.to_owned() } else { k },
    }
    .into()
}

pub fn codec_name(key: &str) -> String {
    match key {
        "h264" => "H.264",
        "hevc" => "HEVC",
        "av1" => "AV1",
        "vp9" => "VP9",
        "vp8" => "VP8",
        "mpeg2video" => "MPEG-2",
        "mpeg1video" => "MPEG-1",
        "mpeg4" => "MPEG-4",
        "vc1" => "VC-1",
        "wmv3" => "WMV",
        "eac3" => "E-AC-3",
        "ac3" => "AC-3",
        "truehd" => "TrueHD",
        "opus" => "Opus",
        "vorbis" => "Vorbis",
        k => return k.to_uppercase(),
    }
    .into()
}

/// "8", "2.5": no more figures than help.
pub(crate) fn figure(n: f64) -> String {
    let s = if n >= 100.0 {
        format!("{n:.0}")
    } else if n >= 1.0 {
        format!("{n:.1}")
    } else {
        format!("{n:.2}")
    };
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_owned() } else { s }
}
