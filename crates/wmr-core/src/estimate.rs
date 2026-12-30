//! How large a converted file will be, before it is made. A preset that aims at a quality gives each video what it
//! needs, so this is a guess from what such videos usually take: always to be shown as "about".

use std::path::Path;

use serde_json::Value;

use crate::convert::{Engine, Preset};
use crate::disk;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sound {
    pub codec: String,
    pub kbps: f64,
    pub channels: u32,
    /// What it takes unpacked.
    pub pcm: f64,
}

/// What a file holds, as far as its size goes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Measured {
    pub size: u64,
    pub seconds: f64,
    pub codec: String,
    pub kbps: f64,
    pub width: f64,
    pub height: f64,
    pub fps: f64,
    pub sounds: Vec<Sound>,
}

/// Before and after, in bytes. `worst` is a careful guess: hardly any file should come out larger.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sizes {
    pub before: u64,
    pub after: u64,
    pub worst: u64,
}

fn percent(before: u64, after: u64) -> f64 {
    if before == 0 { 0.0 } else { (1.0 - after as f64 / before as f64) * 100.0 }
}

impl Sizes {
    /// The sizes of a file that was made.
    pub fn real(before: u64, after: u64) -> Sizes {
        Sizes { before, after, worst: after }
    }

    /// "at least 25% smaller", or "at worst 10% larger". Rounded to the careful side.
    pub fn said_worst(self) -> String {
        let p = (percent(self.before, self.worst) / 5.0).floor() * 5.0;
        match p {
            p if p > 0.0 => format!("at least {p:.0}% smaller"),
            0.0 => "at worst the same size".into(),
            p => format!("at worst {:.0}% larger", -p),
        }
    }

    /// How much smaller, in percent. Below zero it grows.
    pub fn saves(self) -> f64 {
        percent(self.before, self.after)
    }

    /// "about 45% smaller", "about the same", "about 10% larger". A real figure has no "about" and isn't rounded to
    /// fives.
    pub fn said(self, real: bool) -> String {
        let p = self.saves();
        let p = if real { p.round() } else { (p / 5.0).round() * 5.0 };
        let about = if real { "" } else { "about " };
        match p {
            0.0 => format!("{about}the same size"),
            p if p > 0.0 => format!("{about}{:.0}% smaller", p.min(99.0)),
            p => format!("{about}{:.0}% larger", -p),
        }
    }
}

impl std::iter::Sum for Sizes {
    fn sum<I: Iterator<Item = Sizes>>(i: I) -> Sizes {
        i.fold(Sizes::default(), |a, b| Sizes {
            before: a.before.saturating_add(b.before),
            after: a.after.saturating_add(b.after),
            worst: a.worst.saturating_add(b.worst),
        })
    }
}

fn num(v: &Value) -> f64 {
    let n = v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).unwrap_or(0.0);
    if n.is_finite() && n > 0.0 { n } else { 0.0 }
}

/// Reads what [`of`] has to know. It takes a moment for each file, so not on the window's own thread.
pub fn measure(path: &Path) -> Result<Measured, String> {
    let size = disk::metadata(path).map_err(|e| e.to_string())?.len();
    let v = crate::probe::ffprobe(path).ok_or("FFmpeg can't read this file")?;
    read(&v, size).ok_or_else(|| "Its length isn't known".into())
}

fn read(v: &Value, size: u64) -> Option<Measured> {
    let seconds = num(&v["format"]["duration"]);
    if seconds < 0.1 || size == 0 {
        return None;
    }
    let mut m = Measured { size, seconds, ..Measured::default() };
    let rate = |s: &Value| {
        [&s["bit_rate"], &s["tags"]["BPS"], &s["tags"]["BPS-eng"]].into_iter().map(num).find(|n| *n > 0.0).unwrap_or(0.0) / 1000.0
    };
    for s in v["streams"].as_array().into_iter().flatten().take(200) {
        let codec = s["codec_name"].as_str().unwrap_or("").to_owned();
        match s["codec_type"].as_str() {
            Some("video") if s["disposition"]["attached_pic"] != 1 && m.codec.is_empty() => {
                (m.width, m.height, m.kbps, m.codec) = (num(&s["width"]), num(&s["height"]), rate(s), codec);
                let f = s["avg_frame_rate"].as_str().and_then(|f| f.split_once('/')).map(|(a, b)| num(&a.into()) / num(&b.into()));
                m.fps = f.filter(|f| f.is_finite() && (1.0..=240.0).contains(f)).unwrap_or(24.0);
            }
            Some("audio") => {
                let channels = (num(&s["channels"]) as u32).clamp(1, 32);
                let hz = Some(num(&s["sample_rate"])).filter(|n| *n > 0.0).unwrap_or(48_000.0);
                let bits = [&s["bits_per_raw_sample"], &s["bits_per_sample"]].into_iter().map(num).find(|n| *n > 0.0).unwrap_or(16.0);
                let c = f64::from(channels);
                let usual = match codec.as_str() {
                    "ac3" | "eac3" => 128.0 * c.min(5.0),
                    "dts" => 250.0 * c,
                    "truehd" | "mlp" => 600.0 * c,
                    "flac" | "alac" => hz * bits * c / 1000.0 * 0.6,
                    p if p.starts_with("pcm") => hz * bits * c / 1000.0,
                    _ => 64.0 * c,
                };
                let kbps = Some(rate(s)).filter(|n| *n > 0.0).unwrap_or(usual);
                m.sounds.push(Sound { codec, kbps, channels, pcm: hz * bits.min(24.0) * c / 1000.0 });
            }
            _ => {}
        }
    }
    let all = size as f64 * 8.0 / seconds / 1000.0;
    let sound: f64 = m.sounds.iter().map(|s| s.kbps).sum();
    if !m.codec.is_empty() && (m.kbps <= 0.0 || m.kbps > all) {
        // MKV seldom says: what isn't sound is picture.
        m.kbps = (all - sound).max(all * 0.3);
    }
    Some(m)
}

/// How much a codec gets out of its bits, with H.264 as 1.
fn thrift(codec: &str) -> f64 {
    match codec {
        "av1" | "libsvtav1" | "vvc" => 2.1,
        "hevc" | "libx265" | "vp9" => 1.65,
        "hevc_videotoolbox" => 1.25,
        "h264" | "libx264" => 1.0,
        "mpeg4" | "vc1" | "wmv3" | "vp8" => 0.7,
        "mpeg2video" | "mpeg1video" | "h263" => 0.45,
        // Made for editing: nearly nothing is squeezed.
        "prores" | "dnxhd" | "rawvideo" | "ffv1" | "huffyuv" | "mjpeg" => 0.12,
        _ => 0.8,
    }
}

/// In kbit/s: the likely one, and one that is hardly ever passed.
#[derive(Debug, Clone, Copy, Default)]
struct Rate(f64, f64);

impl std::ops::Add for Rate {
    type Output = Rate;
    fn add(self, b: Rate) -> Rate {
        Rate(self.0 + b.0, self.1 + b.1)
    }
}

impl std::ops::Mul<f64> for Rate {
    type Output = Rate;
    fn mul(self, n: f64) -> Rate {
        Rate(self.0 * n, self.1 * n)
    }
}

/// A rate that is set, or that is there already.
fn sure(k: f64) -> Rate {
    Rate(k, k * 1.03)
}

/// What the picture usually takes, in kbit/s: `base` is for 1080p at 24 pictures a second.
fn picture(m: &Measured, codec: &str, base: f64, widest: f64, most_fps: f64) -> Rate {
    let (w, h) = if m.width > 0.0 && m.height > 0.0 { (m.width, m.height) } else { (1920.0, 1080.0) };
    let shrink = (widest / w).min(1.0);
    let area = w * h * shrink * shrink / (1920.0 * 1080.0);
    // Larger pictures and more of them need more, though not as much more.
    let want = base * area.powf(0.75) * (m.fps.min(most_fps) / 24.0).powf(0.55);
    // A source that is squeezed already has little left to describe. A rich one is often a busy one.
    let has = m.kbps * thrift(&m.codec) / thrift(codec) * area_left(shrink);
    let likely = if has < want { has * 0.95 } else { want * (has / want).min(6.0).powf(0.25) };
    // Grain and fast movement can take twice as much, but hardly ever more than the source itself did.
    let worst = if has < want { (has * 1.3).max(want * 0.5) } else { (likely * 2.0).min(has * 1.1) };
    Rate(likely, worst.max(likely * 1.15))
}

fn area_left(shrink: f64) -> f64 {
    (shrink * shrink).powf(0.75)
}

fn after<'a>(args: &'a [String], keys: &[&str]) -> Option<&'a str> {
    args.windows(2).find(|w| keys.contains(&w[0].as_str())).map(|w| w[1].as_str())
}

/// The size after `p`, or why it can't be known.
pub fn of(m: &Measured, p: &Preset) -> Result<Sizes, String> {
    let video = !m.codec.is_empty();
    let rate = match p.engine {
        Engine::FFmpeg => ffmpeg(m, p)?,
        Engine::HandBrake if !video => return Err("HandBrake only converts video".into()),
        Engine::HandBrake => handbrake(m, p)?,
    };
    let bytes = |k: f64| (k * 1000.0 / 8.0 * m.seconds * 1.005).clamp(1000.0, 1e15) as u64;
    Ok(Sizes { before: m.size, after: bytes(rate.0), worst: bytes(rate.1) })
}

fn ffmpeg(m: &Measured, p: &Preset) -> Result<Rate, String> {
    let a = &p.args;
    let video = !m.codec.is_empty();
    let copy = after(a, &["-c"]) == Some("copy");
    if copy {
        return Ok(Rate(m.size as f64 * 8.0 / 1000.0 / m.seconds / 1.005, m.size as f64 * 8.0 / 1000.0 / m.seconds * 1.01));
    }
    let sound_only = p.group == "Sound";
    if !sound_only && !video {
        return Err("There is no video in it".into());
    }
    if sound_only && m.sounds.is_empty() {
        return Err("There is no sound in it".into());
    }
    let mut out = Rate::default();
    if !sound_only {
        let c = after(a, &["-c:v"]).unwrap_or("libx264");
        let crf = after(a, &["-crf"]).and_then(|n| n.parse::<f64>().ok());
        let widest = after(a, &["-vf"])
            .and_then(|f| f.split("min(").nth(1)?.split(',').next()?.parse().ok())
            .unwrap_or(f64::INFINITY);
        // Halved about every six steps of quality.
        let by = |base: f64, at: f64| base * 2f64.powf((at - crf.unwrap_or(at)) / 6.0);
        out = match c {
            "copy" => sure(m.kbps),
            "libx265" => picture(m, c, by(3000.0, 22.0), widest, 240.0),
            "libsvtav1" => picture(m, c, by(2100.0, 30.0), widest, 240.0),
            "hevc_videotoolbox" => picture(m, c, 6000.0, widest, 240.0),
            _ => picture(m, "libx264", by(5500.0, 20.0), widest, 240.0),
        };
    }
    let c = after(a, &["-c:a"]).unwrap_or("copy");
    let set = after(a, &["-b:a"]).and_then(|b| b.trim_end_matches('k').parse::<f64>().ok());
    let sounds = if sound_only { &m.sounds[..1] } else { &m.sounds[..] };
    let sound = sounds
        .iter()
        .map(|s| match c {
            "copy" => sure(s.kbps),
            "flac" => Rate(s.pcm * 0.6, s.pcm * 0.85),
            "libmp3lame" => Rate(245.0, 320.0),
            "libfdk_aac" => Rate(110.0, 140.0) * f64::from(s.channels.min(8)),
            _ => sure(set.unwrap_or(192.0)),
        })
        .fold(Rate::default(), |a, b| a + b);
    Ok(out + sound)
}

fn handbrake(m: &Measured, p: &Preset) -> Result<Rate, String> {
    if p.file.is_some() {
        return Err("This is your own HandBrake preset, so its size can't be estimated".into());
    }
    let sound = |k: f64| if m.sounds.is_empty() { 0.0 } else { k };
    // The codec, what 1080p usually takes with it, the widest picture, the most pictures a second, and the sound.
    let (c, base, widest, fps, s) = match p.name.as_str() {
        "Fast 1080p30" => ("libx264", 4300.0, 1920.0, 30.0, 160.0),
        "HQ 1080p30 Surround" => ("libx264", 5500.0, 1920.0, 30.0, 800.0),
        "Fast 720p30" => ("libx264", 4600.0, 1280.0, 30.0, 160.0),
        "Fast 2160p60 4K HEVC" => ("libx265", 2800.0, 3840.0, 60.0, 160.0),
        "Apple 1080p60 Surround" => ("libx264", 4800.0, 1920.0, 60.0, 800.0),
        "Android 1080p30" => ("libx264", 4300.0, 1920.0, 30.0, 128.0),
        "Chromecast 1080p60 Surround" => ("libx264", 4800.0, 1920.0, 60.0, 800.0),
        "H.265 MKV 1080p30" => ("libx265", 2600.0, 1920.0, 30.0, 160.0),
        "AV1 MKV 2160p60 4K" => ("libsvtav1", 2100.0, 3840.0, 60.0, 160.0),
        // It aims at a size: 25 MB for up to five minutes.
        n if n.starts_with("Social 25 MB") => return Ok(sure(25_000.0 * 8.0 / m.seconds.max(300.0))),
        _ => return Err("This preset's size can't be estimated".into()),
    };
    Ok(picture(m, c, base, widest, fps) + sure(sound(s)))
}

// ---------------------------------------------------------------- damage control

fn long(s: f64) -> String {
    let s = s.round() as u64;
    if s < 60 { format!("{s} s") } else { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) }
}

/// What is wrong with a file that was just made from `was`, each in a sentence. Empty when nothing is. Most of all it
/// finds one that is far smaller than these settings give: something was left out, or the picture is ruined.
pub fn damage(was: Option<&Measured>, made: &Path, p: &Preset) -> Vec<String> {
    let mut out = Vec::new();
    let m = match measure(made) {
        Ok(m) => m,
        Err(_) => return vec!["The new file can't be read back".into()],
    };
    let sound_only = p.engine == Engine::FFmpeg && p.group == "Sound";
    if let Some(was) = was {
        if (was.seconds - m.seconds).abs() > (was.seconds * 0.01).max(2.0) {
            out.push(format!("It is {} long, and the original is {}", long(m.seconds), long(was.seconds)));
        }
        if !sound_only && !was.codec.is_empty() && m.codec.is_empty() {
            out.push("It has no picture".into());
        }
        let (a, b) = (was.sounds.len(), m.sounds.len());
        if a > 0 && b == 0 {
            out.push("It has no sound".into());
        } else if p.engine == Engine::FFmpeg && !sound_only && b < a {
            out.push(format!("{} of {a} sound tracks {} missing", a - b, if a - b == 1 { "is" } else { "are" }));
        }
        if let Ok(s) = of(was, p) {
            // Drawings and still pictures take little, so a quality has much room. What is copied has none.
            let least = match p.engine {
                Engine::FFmpeg if after(&p.args, &["-c"]) == Some("copy") => 0.7,
                _ if sound_only => 0.3,
                _ => 0.12,
            };
            if (m.size as f64) < s.after as f64 * least {
                out.push(format!(
                    "It came out much too small: {}, not about {}. Something is probably missing",
                    crate::text::size(m.size),
                    crate::text::size(s.after)
                ));
            }
        }
    }
    if out.is_empty() && !plays(made, m.seconds) {
        out.push("Parts of it can't be played".into());
    }
    out
}

/// Whether a few seconds at the start, in the middle and at the end can be decoded. Nothing is shown or heard.
fn plays(path: &Path, seconds: f64) -> bool {
    let Some(program) = crate::tools::find("ffmpeg") else { return true };
    [0.0, seconds / 2.0, (seconds - 4.0).max(0.0)].iter().all(|at| {
        let mut c = crate::tools::command(&program);
        c.args(["-v", "error", "-nostdin", "-xerror", "-progress", "pipe:1", "-ss", &format!("{at:.2}")])
            .args(crate::tools::input_guard(path))
            .arg("-i")
            .arg(crate::tools::arg_path(path))
            .args(["-t", "3", "-map", "0:v:0?", "-map", "0:a:0?", "-f", "null", "-"]);
        crate::tools::run(&mut c, std::time::Duration::from_secs(120), 1 << 20).is_ok_and(|o| {
            // One that was cut off ends well there, with nothing played.
            let said = String::from_utf8_lossy(&o.stdout);
            let some = |k: &str| said.lines().filter_map(|l| l.strip_prefix(k)?.trim().parse::<i64>().ok()).any(|n| n > 0);
            let cut = String::from_utf8_lossy(&o.stderr).contains("prematurely");
            o.status.success() && !cut && (some("frame=") || some("out_time_us="))
        })
    })
}

/// The same preset with a better picture, to try again with. `None` where the quality can't be set from here.
pub fn gentler(p: &Preset) -> Option<Preset> {
    let i = p.args.iter().position(|a| a == "-crf")? + 1;
    let q: f64 = p.args.get(i)?.parse().ok()?;
    let mut n = p.clone();
    n.args[i] = format!("{}", (q - 4.0).max(10.0));
    n.name += ", better quality";
    Some(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::presets;
    use serde_json::json;

    fn film(codec: &str, w: u32, h: u32, kbps: u64) -> Measured {
        let v = json!({"format": {"duration": "6000.0"}, "streams": [
            {"codec_type": "video", "codec_name": codec, "width": w, "height": h, "avg_frame_rate": "24000/1001", "disposition": {}},
            {"codec_type": "audio", "codec_name": "ac3", "channels": 6, "sample_rate": "48000", "bit_rate": "640000"}]});
        read(&v, (kbps + 640) * 1000 / 8 * 6000).unwrap()
    }

    fn saves(m: &Measured, name: &str) -> f64 {
        of(m, presets().iter().find(|p| p.name == name).unwrap()).unwrap().saves()
    }

    #[test]
    fn sizes_are_likely() {
        let disc = film("h264", 1920, 1080, 25_000);
        assert!((70.0..92.0).contains(&saves(&disc, "HEVC, balanced")), "{}", saves(&disc, "HEVC, balanced"));
        assert!(saves(&disc, "AV1") > saves(&disc, "HEVC, balanced"));
        assert!(saves(&disc, "HEVC, small") > saves(&disc, "HEVC, balanced"));
        assert!(saves(&disc, "H.264, 720p") > saves(&disc, "H.264, 1080p"));
        assert!(saves(&disc, "To MKV, nothing re-encoded").abs() < 0.5);
        // What is small already gets no smaller by going to an older codec.
        let small = film("hevc", 1920, 1080, 2_000);
        assert!(saves(&small, "H.264, 1080p") < 0.0, "{}", saves(&small, "H.264, 1080p"));
        assert!(saves(&small, "HEVC, balanced").abs() < 15.0);
        let dvd = film("mpeg2video", 720, 480, 6_000);
        assert!((50.0..90.0).contains(&saves(&dvd, "HEVC, balanced")), "{}", saves(&dvd, "HEVC, balanced"));
        // Every ready choice says something, and nothing silly.
        for p in presets().iter().filter(|p| p.file.is_none()) {
            for m in [&disc, &small, &dvd] {
                let s = of(m, p).unwrap();
                assert!(s.after > 1_000_000 && s.after < m.size * 4 && s.worst >= s.after, "{}: {s:?}", p.name);
            }
        }
    }

    #[test]
    fn sound_and_words() {
        let v = json!({"format": {"duration": 240}, "streams": [{"codec_type": "audio", "codec_name": "pcm_s16le", "channels": 2, "sample_rate": "44100", "bits_per_sample": 16}]});
        let wav = read(&v, 1_411_200 / 8 * 240).unwrap();
        assert!((35.0..45.0).contains(&saves(&wav, "FLAC")));
        assert!(saves(&wav, "Opus, 128 kbit/s") > 85.0);
        assert!(of(&wav, &presets()[3]).is_err());
        let s = Sizes::real;
        let w = |worst| Sizes { before: 100, after: 50, worst }.said_worst();
        assert_eq!((w(71), w(97), w(108)), ("at least 25% smaller".into(), "at worst the same size".into(), "at worst 10% larger".into()));
        assert_eq!(s(100, 56).said(false), "about 45% smaller");
        assert_eq!(s(100, 56).said(true), "44% smaller");
        assert_eq!(s(100, 111).said(false), "about 10% larger");
        assert_eq!(s(100, 101).said(false), "about the same size");
        assert_eq!([s(100, 50), s(300, 150)].into_iter().sum::<Sizes>().saves(), 50.0);
        // Nonsense in a file gives no nonsense here.
        for bad in [json!({}), json!({"format": {"duration": "NaN"}}), json!({"format": {"duration": -4}})] {
            assert!(read(&bad, 10).is_none());
        }
        let odd = json!({"format": {"duration": 1e300}, "streams": [{"codec_type": "video", "codec_name": "h264", "width": 1e18, "height": 1e18, "avg_frame_rate": "0/0"}]});
        let _ = of(&read(&odd, u64::MAX).unwrap(), &presets()[3]).unwrap().said(false);
    }
}
