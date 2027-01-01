//! Converts with FFmpeg or HandBrake, from ready choices.

use crate::disk;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::time::Duration;

use serde_json::Value;

use crate::tools;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Engine {
    FFmpeg,
    HandBrake,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preset {
    pub engine: Engine,
    pub group: String,
    pub name: String,
    pub about: String,
    pub ext: String,
    /// FFmpeg's own words between the input and the output. For HandBrake the preset is found by `name`.
    pub args: Vec<String>,
    /// HandBrake's file that holds it, for one a person made.
    pub file: Option<PathBuf>,
}

fn ff(group: &str, name: &str, about: &str, ext: &str, args: &str) -> Preset {
    Preset {
        engine: Engine::FFmpeg,
        group: group.into(),
        name: name.into(),
        about: about.into(),
        ext: ext.into(),
        args: args.split_whitespace().map(str::to_owned).collect(),
        file: None,
    }
}

fn hb(group: &str, name: &str, about: &str, ext: &str) -> Preset {
    Preset {
        engine: Engine::HandBrake,
        group: group.into(),
        name: name.into(),
        about: about.into(),
        ext: ext.into(),
        args: Vec::new(),
        file: None,
    }
}

const ALL: &str = "-map 0:V:0 -map 0:a? -map 0:s? -map 0:t? -c:t copy -map_chapters 0 -map_metadata 0";
const MP4: &str = "-map 0:V:0 -map 0:a? -map_chapters 0 -map_metadata 0 -movflags +faststart";

/// Every ready choice. Those that need the computer's own video chip are only there where it has one.
pub fn presets() -> Vec<Preset> {
    let mut v = vec![
        ff(
            "No quality loss",
            "To MKV, nothing re-encoded",
            "Takes a few seconds. Looks and sounds the same",
            "mkv",
            "-map 0:V -map 0:a? -map 0:s? -map 0:t? -c copy -map_chapters 0",
        ),
        ff(
            "No quality loss",
            "To MP4, nothing re-encoded",
            "For players that want MP4. Picture subtitles are left out",
            "mp4",
            &format!("{MP4} -c copy -tag:v:0 hvc1? ").replace("-tag:v:0 hvc1? ", ""),
        ),
        ff(
            "No quality loss",
            "MP4 with AAC sound",
            "Keeps the picture and makes the sound play everywhere",
            "mp4",
            &format!("{MP4} -c:v copy -c:a aac -b:a 256k"),
        ),
        ff(
            "Smaller",
            "HEVC, balanced",
            "About half of H.264's size. Plays on most devices since 2016",
            "mkv",
            &format!("{ALL} -c:v libx265 -preset medium -crf 22 -pix_fmt yuv420p10le -c:a copy -c:s copy"),
        ),
        ff(
            "Smaller",
            "HEVC, small",
            "Smaller again, with a little loss",
            "mkv",
            &format!("{ALL} -c:v libx265 -preset medium -crf 26 -pix_fmt yuv420p10le -c:a libopus -b:a 160k -c:s copy"),
        ),
        ff(
            "Smaller",
            "AV1",
            "Smallest for its quality. Needs a recent device",
            "mkv",
            &format!("{ALL} -c:v libsvtav1 -preset 6 -crf 30 -pix_fmt yuv420p10le -c:a libopus -b:a 160k -c:s copy"),
        ),
        ff(
            "Plays everywhere",
            "H.264, 1080p",
            "Any TV, phone or browser",
            "mp4",
            &format!(
                "{MP4} -vf scale=w='min(1920,iw)':h=-2,format=yuv420p -c:v libx264 -preset medium -crf 20 -c:a aac -b:a 192k -ac 2"
            ),
        ),
        ff(
            "Plays everywhere",
            "H.264, 720p",
            "Smaller, for phones and slow networks",
            "mp4",
            &format!(
                "{MP4} -vf scale=w='min(1280,iw)':h=-2,format=yuv420p -c:v libx264 -preset medium -crf 22 -c:a aac -b:a 160k -ac 2"
            ),
        ),
        ff(
            "Sound",
            "FLAC",
            "No loss, about half of WAV's size",
            "flac",
            "-map 0:a:0 -map 0:v? -c:v copy -disposition:v attached_pic -c:a flac -compression_level 8",
        ),
        ff(
            "Sound",
            "MP3, best",
            "Plays on anything",
            "mp3",
            "-map 0:a:0 -map 0:v? -c:v copy -id3v2_version 3 -c:a libmp3lame -q:a 0",
        ),
        ff(
            "Sound",
            "AAC, 256 kbit/s",
            "For Apple devices and most others",
            "m4a",
            "-map 0:a:0 -map 0:v? -c:v copy -disposition:v attached_pic -c:a aac -b:a 256k",
        ),
        ff("Sound", "Opus, 128 kbit/s", "Best quality for its size", "opus", "-map 0:a:0 -c:a libopus -b:a 128k"),
    ];
    if cfg!(target_os = "macos") {
        v.insert(
            6,
            ff(
                "Fast, on this computer's video chip",
                "HEVC, quick",
                "Many times faster, a little larger",
                "mp4",
                &format!("{MP4} -c:v hevc_videotoolbox -q:v 60 -tag:v hvc1 -c:a aac -b:a 192k"),
            ),
        );
    }
    if has_encoder("libfdk_aac") {
        v.push(ff(
            "Sound",
            "AAC with Fraunhofer's encoder",
            "Uses the non-free encoder in the FFmpeg you added",
            "m4a",
            "-map 0:a:0 -map 0:v? -c:v copy -disposition:v attached_pic -c:a libfdk_aac -vbr 5",
        ));
    }
    v.extend([
        hb("General", "Fast 1080p30", "Good quality, quickly", "mp4"),
        hb("General", "HQ 1080p30 Surround", "Better quality, with surround sound", "mp4"),
        hb("General", "Fast 720p30", "Smaller", "mp4"),
        hb("General", "Fast 2160p60 4K HEVC", "4K", "mp4"),
        hb("Web", "Social 25 MB 5 Minutes 360p60", "Fits a chat's file limit", "mp4"),
        hb("Devices", "Apple 1080p60 Surround", "iPhone, iPad and Apple TV", "mp4"),
        hb("Devices", "Android 1080p30", "Phones and tablets", "mp4"),
        hb("Devices", "Chromecast 1080p60 Surround", "Chromecast", "mp4"),
        hb("Matroska", "H.265 MKV 1080p30", "HEVC in MKV", "mkv"),
        hb("Matroska", "AV1 MKV 2160p60 4K", "AV1 in MKV", "mkv"),
    ]);
    v.extend(own_handbrake());
    v
}

/// Where presets brought in from HandBrake on a Mac are kept.
fn brought_in() -> PathBuf {
    crate::settings::data_dir().join("handbrake-mine.json")
}

/// HandBrake's own folder on a Mac is private to it: looking there makes macOS ask, or say that it blocked this app.
/// So that is only done when someone asks for it, and what was found is kept.
pub fn bring_in_handbrake() -> Result<Vec<Preset>, String> {
    let home = directories::BaseDirs::new().ok_or("Your home folder wasn't found")?;
    bring_in_from(&home.home_dir().join("Library/Containers/fr.handbrake.HandBrake/Data/Library/Application Support/HandBrake/UserPresets.json"), &brought_in())
}

fn bring_in_from(theirs: &Path, ours: &Path) -> Result<Vec<Preset>, String> {
    use std::io::ErrorKind::{NotFound, PermissionDenied};
    // Opened first: only that says why it can't be read.
    if let Err(e) = std::fs::File::open(theirs) {
        return Err(match e.kind() {
            NotFound => "HandBrake has no presets of your own on this Mac".into(),
            PermissionDenied => "macOS didn't allow it. Save the preset to a file in HandBrake, then use “Add a HandBrake preset…”".into(),
            _ => format!("HandBrake's presets couldn't be read: {e}"),
        });
    }
    if read_handbrake(theirs).is_empty() {
        return Err("HandBrake has no presets of your own on this Mac".into());
    }
    let b = crate::probe::read_small(theirs, 8 << 20).ok_or("HandBrake's presets couldn't be read")?;
    crate::settings::write_whole(ours, &b, false).map_err(|e| format!("The presets couldn't be kept: {e}"))?;
    Ok(read_handbrake(ours))
}

/// Presets a person made in HandBrake or exported from it.
fn own_handbrake() -> Vec<Preset> {
    let mut files = vec![crate::settings::data_dir().join("handbrake-presets.json"), brought_in()];
    if let Some(h) = directories::BaseDirs::new() {
        files.push(h.config_dir().join("HandBrake/UserPresets.json"));
        files.push(h.config_dir().join("ghb/presets.json"));
    }
    files.iter().flat_map(|f| read_handbrake(f)).collect()
}

/// Encoder options that name a file to read or write. A preset someone passed on has no business with those.
fn touches_files(extra: &str) -> bool {
    const FILES: [&str; 22] = [
        "stats",
        "log",
        "log-file",
        "dump-yuv",
        "qpfile",
        "cqmfile",
        "tcfile-in",
        "tcfile-out",
        "csv",
        "recon",
        "output",
        "input",
        "analysis-save",
        "analysis-load",
        "analysis-reuse-file",
        "multi-pass-opt-analysis",
        "scaling-list",
        "lambda-file",
        "zonefile",
        "dolby-vision-rpu",
        "dhdr10-info",
        "opencl-clbin",
    ];
    extra.split([':', ',', ' ', '\n']).any(|o| {
        let (k, v) = o.split_once('=').unwrap_or((o, ""));
        let k = k.trim().trim_start_matches('-').to_lowercase().replace('_', "-");
        // "zones=0,900,b=2/901,1800,q=20" has a slash and no path.
        FILES.contains(&k.as_str())
            || k.ends_with("file")
            || v.contains('\\')
            || v.starts_with(['/', '~', '.'])
            || v.contains("../")
    })
}

pub fn read_handbrake(file: &Path) -> Vec<Preset> {
    fn walk(v: &Value, file: &Path, out: &mut Vec<Preset>) {
        for p in v.as_array().into_iter().flatten() {
            // Type 0 is one that came with HandBrake.
            if p["Folder"] == true {
                walk(&p["ChildrenArray"], file, out);
            } else if let Some(n) = p["PresetName"].as_str().filter(|_| p["Type"] != 0) {
                let strange =
                    |s: &str| s.is_empty() || s.len() > 200 || s.starts_with('-') || s.chars().any(char::is_control);
                if strange(n) || p["VideoOptionExtra"].as_str().is_some_and(touches_files) {
                    continue;
                }
                let mkv = p["FileFormat"].as_str().is_some_and(|f| f.contains("mkv"));
                out.push(Preset {
                    engine: Engine::HandBrake,
                    group: "Mine".into(),
                    name: n.into(),
                    about: crate::text::printable(p["PresetDescription"].as_str().unwrap_or("Made in HandBrake"))
                        .chars()
                        .take(500)
                        .collect(),
                    ext: if mkv { "mkv" } else { "mp4" }.into(),
                    args: Vec::new(),
                    file: Some(file.into()),
                });
            }
        }
    }
    let mut out = Vec::new();
    if let Some(v) = crate::probe::read_small(file, 8 << 20).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
        walk(if v.is_array() { &v } else { &v["PresetList"] }, file, &mut out);
    }
    out
}

const QUICK: Duration = Duration::from_secs(20);

/// What the FFmpeg in use can do beyond the free parts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parts {
    pub nonfree: bool,
    pub fdk_aac: bool,
}

pub fn ffmpeg_parts() -> Parts {
    let Some(ff) = tools::find("ffmpeg") else { return Parts::default() };
    let say = |a: &str| {
        tools::run(tools::command(&ff).args(["-hide_banner", a]), QUICK, 4 << 20)
            .map(|o| String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).into_owned())
            .unwrap_or_default()
    };
    Parts { nonfree: say("-buildconf").contains("--enable-nonfree"), fdk_aac: say("-encoders").contains("libfdk_aac") }
}

fn has_encoder(name: &str) -> bool {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex};
    static KEPT: LazyLock<Mutex<HashMap<PathBuf, String>>> = LazyLock::new(Mutex::default);
    let Some(ff) = tools::find("ffmpeg") else { return false };
    let mut k = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    k.entry(ff.clone())
        .or_insert_with(|| {
            tools::run(tools::command(&ff).args(["-hide_banner", "-encoders"]), QUICK, 4 << 20)
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                .unwrap_or_default()
        })
        .contains(name)
}

/// Where a converted file goes. Never onto a file that is there, and so never onto the original.
pub fn output(input: &Path, dir: Option<&Path>, p: &Preset) -> PathBuf {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    let dir = dir.map_or_else(|| input.parent().unwrap_or(Path::new(".")).to_path_buf(), Path::to_path_buf);
    // A link that leads nowhere has its name as well.
    let taken = |p: &Path| disk::symlink_metadata(p).is_ok();
    let first = dir.join(format!("{stem}.{}", p.ext));
    if first != input && !taken(&first) {
        return first;
    }
    (1..)
        .map(|n| {
            dir.join(if n == 1 {
                format!("{stem} (converted).{}", p.ext)
            } else {
                format!("{stem} (converted {n}).{}", p.ext)
            })
        })
        .find(|p| !taken(p))
        .unwrap_or(first)
}

/// The words a conversion is run with.
pub fn arguments(input: &Path, out: &Path, p: &Preset) -> Vec<std::ffi::OsString> {
    let mut a: Vec<std::ffi::OsString> = Vec::new();
    let (i, o) = (tools::arg_path(input), tools::arg_path(out));
    match p.engine {
        Engine::FFmpeg => {
            a.extend(["-hide_banner", "-nostdin", "-v", "error", "-n", "-progress", "pipe:1"].map(Into::into));
            a.extend(tools::input_guard(input).map(Into::into));
            a.push("-i".into());
            a.push(i.into());
            a.extend(p.args.iter().map(Into::into));
            a.push(o.into());
        }
        Engine::HandBrake => {
            if let Some(f) = &p.file {
                a.push("--preset-import-file".into());
                a.push(f.into());
            }
            a.extend(["--preset".into(), p.name.clone().into(), "-i".into(), i.into(), "-o".into(), o.into()]);
        }
    }
    a
}

/// A file that was made. One with `doubts` lies under a name of its own, [`held`], until a person says what becomes of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Made {
    pub path: PathBuf,
    pub sizes: crate::estimate::Sizes,
    /// What seems wrong with it, each in a sentence.
    pub doubts: Vec<String>,
}

/// The name of a file that waits to be looked at.
fn held(out: &Path) -> PathBuf {
    let (stem, ext) = (out.file_stem().unwrap_or_default().to_string_lossy(), out.extension().unwrap_or_default().to_string_lossy());
    (1..)
        .map(|n| if n == 1 { String::new() } else { format!(" {n}") })
        .map(|n| out.with_file_name(format!("{stem} (check this{n}).{ext}")))
        .find(|p| !disk::exists(p))
        .unwrap_or_else(|| out.to_path_buf())
}

/// A person looked at a held file and finds it good: it gets the name it was made for.
pub fn keep(made: &Made, out: &Path) -> Result<(), String> {
    if disk::exists(out) {
        return Err("There is a file with this name already".into());
    }
    disk::rename(&made.path, out).map_err(|e| e.to_string())
}

/// Or they don't: it goes. Only ever a file that is held, never one of theirs.
pub fn discard(made: &Made) -> Result<(), String> {
    let name = made.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    if made.doubts.is_empty() || !name.contains(" (check this") {
        return Err("This isn't a file that was held back".into());
    }
    disk::remove_file(&made.path).map_err(|e| e.to_string())
}

/// Converts and checks. See [`run_told`].
pub fn run(input: &Path, out: &Path, p: &Preset, stop: &AtomicBool, on: impl FnMut(f32)) -> Result<Made, String> {
    run_told(input, out, p, stop, &mut |_| {}, on)
}

/// `started` is given the converter's process id: it goes on by itself when this program is ended by force.
///
/// Converts into a hidden file, checks it, and gives it its name when it is whole. `on` is told how far it is, 0 to 1.
pub fn run_told(
    input: &Path,
    out: &Path,
    p: &Preset,
    stop: &AtomicBool,
    started: &mut dyn FnMut(u32),
    mut on: impl FnMut(f32),
) -> Result<Made, String> {
    let (tool, name) = match p.engine {
        Engine::FFmpeg => ("ffmpeg", "FFmpeg"),
        Engine::HandBrake => ("HandBrakeCLI", "HandBrakeCLI"),
    };
    let program = tools::find(tool).ok_or_else(|| format!("{name} wasn't found. Settings shows where to put it"))?;
    if p.engine == Engine::HandBrake {
        if tools::is_playlist(input) {
            return Err("This is a list of other files, not a video".into());
        }
        // The file may have been changed since it was listed.
        if let Some(f) = &p.file
            && !read_handbrake(f).iter().any(|q| q.name == p.name)
        {
            return Err("This preset is gone, or it now asks for other files to be read or written".into());
        }
    }
    if let Some(d) = out.parent() {
        disk::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = out.with_file_name(format!(
        ".wmr-{}-{}",
        std::process::id(),
        out.file_name().unwrap_or_default().to_string_lossy()
    ));
    let near = crate::near::Near::new(tmp)?;
    let tmp = near.path.clone();
    let was = crate::estimate::measure(input).ok();
    let length = was.as_ref().map(|m| m.seconds).or_else(|| crate::probe::duration(input)).unwrap_or(0.0);
    let before = disk::metadata(input).map_or(0, |m| m.len());
    // HandBrake can't read from a server, FFmpeg can. What goes over the network has its own part of the progress.
    let far_in = p.engine == Engine::HandBrake && crate::netfs::is_remote(input);
    let (a, b) = (if far_in { 0.2 } else { 0.0 }, if crate::netfs::is_remote(out) { 0.9 } else { 1.0 });
    let got = far_in.then(|| crate::near::Fetched::new(input, stop, &mut |d| on(d * a))).transpose()?;
    let fetched = got.as_ref().map(|g| g.path(input));
    let input = fetched.as_deref().unwrap_or(input);
    let mut child = tools::command(&program)
        .args(arguments(input, &tmp, p))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{name} didn't start: {e}"))?;
    started(child.id());
    let (Some(said), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(format!("{name} can't be listened to"));
    };
    // Read apart, or a full pipe would hold the program up.
    let errors = std::thread::spawn(move || {
        let mut tail: std::collections::VecDeque<String> = std::collections::VecDeque::new();
        lines(err, |l| {
            tail.push_back(tools::last_line(l));
            if tail.len() > 30 {
                tail.pop_front();
            }
            true
        });
        tail
    });
    // Also apart, so that a program that says nothing any more can still be stopped.
    let (tell, told) = sync_channel::<String>(64);
    let progress_lines =
        std::thread::spawn(move || lines(said, |l| tell.send(String::from_utf8_lossy(l).into_owned()).is_ok()));
    let mut stopped = false;
    loop {
        if stop.load(Ordering::Relaxed) {
            stopped = true;
            let _ = child.kill();
            break;
        }
        match told.recv_timeout(Duration::from_millis(200)) {
            Ok(l) => {
                if let Some(done) = progress(&l, length) {
                    on(a + done * (b - a));
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    drop(told);
    let status = child.wait().map_err(|e| e.to_string())?;
    let _ = progress_lines.join();
    let tail = errors.join().unwrap_or_default();
    let whole = disk::metadata(&tmp).is_ok_and(|m| m.len() > 0);
    if stopped || !status.success() || !whole {
        let _ = disk::remove_file(&tmp);
        if stopped {
            return Err("Stopped".into());
        }
        let why = tail
            .iter()
            .rev()
            .find(|l| !l.is_empty() && *l != "FFmpeg failed" && !l.contains("Conversion failed"))
            .cloned()
            .unwrap_or_else(|| "it made no file".into());
        return Err(format!("{name}: {why}"));
    }
    let doubts = crate::estimate::damage(was.as_ref(), &tmp, p);
    let after = disk::metadata(&tmp).map_or(0, |m| m.len());
    let name = if doubts.is_empty() { out.to_path_buf() } else { held(out) };
    let out = name.as_path();
    if disk::symlink_metadata(out).is_ok() {
        let _ = disk::remove_file(&tmp);
        return Err("A file with this name appeared meanwhile, so nothing was replaced".into());
    }
    let whole = near.bring(stop, &mut |d| on(b + d * (1.0 - b)))?;
    if disk::exists(out) {
        return Err("A file with this name appeared meanwhile, so nothing was replaced".into());
    }
    disk::rename(whole, out).map_err(|e| e.to_string())?;
    on(1.0);
    Ok(Made { path: name, sizes: crate::estimate::Sizes::real(before, after), doubts })
}

/// Gives each line a program says, ended by a new line or, as HandBrake's progress is, by a carriage return. Of an endless
/// one only the start is kept.
fn lines(from: impl Read, mut on: impl FnMut(&[u8]) -> bool) {
    let mut line = Vec::new();
    for b in BufReader::new(from).bytes().map_while(Result::ok) {
        if b == b'\n' || b == b'\r' {
            if !on(&line) {
                return;
            }
            line.clear();
        } else if line.len() < 4096 {
            line.push(b);
        }
    }
    on(&line);
}

/// How far a program's line says it is.
pub fn progress(line: &str, length: f64) -> Option<f32> {
    if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.trim().parse::<f64>().ok()) {
        return (length > 0.0).then(|| (us / 1e6 / length).clamp(0.0, 0.999) as f32);
    }
    crate::text::rx!(PERCENT, r"Encoding: task (\d+) of (\d+), (\d+(?:\.\d+)?) %");
    let m = PERCENT.captures(line)?;
    let (n, of, pc): (f32, f32, f32) = (m[1].parse().ok()?, m[2].parse().ok()?, m[3].parse().ok()?);
    Some((((n - 1.0) + pc / 100.0) / of.max(1.0)).clamp(0.0, 0.999))
}

/// One frame of a video as a JPEG, for a look without VLC.
pub fn frame(input: &Path, at: f64, width: u32) -> Result<Vec<u8>, String> {
    let ff = tools::find("ffmpeg").ok_or("FFmpeg wasn't found")?;
    let at = if at.is_finite() { at.max(0.0) } else { 0.0 };
    let mut c = tools::command(&ff);
    c.args(["-v", "error", "-nostdin", "-ss", &format!("{at:.3}")])
        .args(tools::input_guard(input))
        .arg("-i")
        .arg(tools::arg_path(input))
        .args([
            "-frames:v",
            "1",
            "-vf",
            &format!("scale={width}:-2"),
            "-f",
            "image2",
            "-c:v",
            "mjpeg",
            "-q:v",
            "4",
            "pipe:1",
        ]);
    let out = tools::run(&mut c, Duration::from_secs(60), 64 << 20).map_err(|e| e.to_string())?;
    if out.stdout.is_empty() { Err("This moment can't be shown".into()) } else { Ok(out.stdout) }
}

#[cfg(test)]
mod own_tests {
    use super::*;

    #[test]
    fn handbrakes_presets_are_kept_when_asked_for() {
        let d = tempfile::tempdir().unwrap();
        let (theirs, ours) = (d.path().join("UserPresets.json"), d.path().join("ours.json"));
        assert!(bring_in_from(&theirs, &ours).unwrap_err().contains("no presets of your own"));
        std::fs::write(&theirs, r#"{"PresetList":[{"PresetName":"Porch projector","Type":1,"FileFormat":"av_mkv"}]}"#).unwrap();
        let got = bring_in_from(&theirs, &ours).unwrap();
        assert_eq!((got.len(), got[0].name.as_str(), got[0].file.as_deref()), (1, "Porch projector", Some(ours.as_path())));
    }

    #[cfg(unix)]
    #[test]
    fn says_what_to_do_when_it_isnt_allowed() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let theirs = d.path().join("UserPresets.json");
        std::fs::write(&theirs, "{}").unwrap();
        std::fs::set_permissions(&theirs, std::fs::Permissions::from_mode(0o0)).unwrap();
        if std::fs::File::open(&theirs).is_err() {
            assert!(bring_in_from(&theirs, &d.path().join("x")).unwrap_err().contains("Add a HandBrake preset"));
        }
    }

    /// Nothing in another app's folder is opened unless someone asks.
    #[test]
    fn the_list_leaves_other_apps_alone() {
        assert!(presets().iter().filter_map(|p| p.file.as_ref()).all(|f| !f.to_string_lossy().contains("/Containers/")));
    }
}
