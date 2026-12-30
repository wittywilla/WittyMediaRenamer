//! Whether a file is whole: a quick look at several places, or all of it. Nothing is shown or heard.

use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use wmr_core::{text, tools};

use crate::facts::{self, Facts, Kind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Depth {
    #[default]
    None,
    /// The container, the length, the tracks, and a few seconds at several places.
    Quick,
    /// All of it is decoded.
    Full,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Health {
    pub depth: Depth,
    /// What is wrong, each in a sentence. Empty: nothing was found.
    pub faults: Vec<String>,
    /// How long the look took.
    pub seconds: f64,
}

impl Health {
    pub fn good(&self) -> bool {
        self.faults.is_empty()
    }
}

const PLACES: [f64; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];

pub(crate) fn clock(s: f64) -> String {
    let s = s.max(0.0).round() as u64;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// Looks a file through. `Err` only when no look was possible, as when FFmpeg isn't there or it was stopped.
pub fn look(path: &Path, depth: Depth, stop: &AtomicBool, on: &mut dyn FnMut(f32)) -> Result<Health, String> {
    let begun = Instant::now();
    let mut h = Health { depth, ..Health::default() };
    if depth == Depth::None {
        return Ok(h);
    }
    if tools::find("ffmpeg").is_none() || tools::find("ffprobe").is_none() {
        return Err("FFmpeg wasn't found. Preferences shows where to put it".into());
    }
    facts::stat(path).map_err(|e| e.to_string())?;
    match facts::read(path) {
        Err(_) => h.faults.push("The file can't be read as a video or as music".into()),
        Ok(f) if f.kind == Kind::Other => h.faults.push("There is no picture or sound in it".into()),
        Ok(f) if f.seconds < 0.05 => h.faults.push("Its length isn't known".into()),
        Ok(f) if depth == Depth::Quick => quick(path, &f, stop, on, &mut h.faults)?,
        Ok(f) => full(path, &f, stop, on, &mut h.faults)?,
    }
    h.seconds = begun.elapsed().as_secs_f64();
    Ok(h)
}

fn quick(
    path: &Path,
    f: &Facts,
    stop: &AtomicBool,
    on: &mut dyn FnMut(f32),
    faults: &mut Vec<String>,
) -> Result<(), String> {
    let ff = tools::find("ffmpeg").ok_or("FFmpeg wasn't found")?;
    let mut last = -10.0;
    for (i, p) in PLACES.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            return Err("Stopped".into());
        }
        let at = ((f.seconds - 4.0) * p).max(0.0);
        // A short file has fewer places.
        if at - last < 3.0 && i > 0 {
            continue;
        }
        last = at;
        let mut c = tools::command(&ff);
        c.args(["-v", "error", "-nostdin", "-progress", "pipe:1", "-ss", &format!("{at:.2}"), "-t", "3"])
            .args(tools::input_guard(path))
            .arg("-i")
            .arg(tools::arg_path(path))
            .args(["-map", "0:v:0?", "-map", "0:a?", "-f", "null", "-"]);
        let o = tools::run(&mut c, Duration::from_secs(180), 1 << 20);
        let when = clock(at);
        match o {
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => faults.push(format!("At {when} it can't be played")),
            Err(e) => return Err(e.to_string()),
            Ok(o) => {
                let said = String::from_utf8_lossy(&o.stderr);
                // A jump into the middle of a scene can bring harmless complaints. These aren't.
                const BAD: [&str; 5] =
                    ["prematurely", "invalid data", "corrupt", "partial file", "error while decoding"];
                let bad = said.lines().find(|l| BAD.iter().any(|b| l.to_lowercase().contains(b)));
                // FFmpeg calls it a success when there was nothing to play at all, as after the end of a cut-off file.
                if !o.status.success() || !played(&String::from_utf8_lossy(&o.stdout)) {
                    faults.push(format!("At {when} there is nothing that can be played"));
                } else if let Some(l) = bad {
                    faults.push(format!("At {when}: {}", clip(l)));
                }
            }
        }
        on((i + 1) as f32 / PLACES.len() as f32);
    }
    Ok(())
}

fn played(progress: &str) -> bool {
    progress.lines().any(|l| {
        let n = l.strip_prefix("frame=").or_else(|| l.strip_prefix("out_time_us="));
        n.and_then(|n| n.trim().parse::<i64>().ok()).is_some_and(|n| n > 0)
    })
}

fn clip(l: &str) -> String {
    // "[h264 @ 0x7f8] what is wrong"
    let l = l.rsplit_once("] ").map_or(l, |(_, r)| r);
    text::printable(l).trim().chars().take(160).collect()
}

fn full(
    path: &Path,
    f: &Facts,
    stop: &AtomicBool,
    on: &mut dyn FnMut(f32),
    faults: &mut Vec<String>,
) -> Result<(), String> {
    let ff = tools::find("ffmpeg").ok_or("FFmpeg wasn't found")?;
    let mut child = tools::command(&ff)
        .args(["-v", "error", "-nostdin", "-progress", "pipe:1"])
        .args(tools::input_guard(path))
        .arg("-i")
        .arg(tools::arg_path(path))
        .args(["-map", "0:v?", "-map", "0:a?", "-f", "null", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("FFmpeg didn't start: {e}"))?;
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
        return Err("FFmpeg can't be listened to".into());
    };
    let complaints = std::thread::spawn(move || {
        // About the order of what is thrown away, not about the file.
        const FINE: [&str; 4] = ["non monoton", "non-monoton", "invalid dts", "last message repeated"];
        let (mut n, mut first) = (0u64, Vec::new());
        each_line(err, |l| {
            let low = l.to_lowercase();
            if !l.trim().is_empty() && !FINE.iter().any(|w| low.contains(w)) {
                n += 1;
                let c = clip(l);
                if first.len() < 5 && !first.contains(&c) {
                    first.push(c);
                }
            }
            true
        });
        (n, first)
    });
    let (tell, told) = sync_channel::<f64>(16);
    let reader = std::thread::spawn(move || {
        each_line(out, |l| match l.strip_prefix("out_time_us=").and_then(|v| v.trim().parse::<f64>().ok()) {
            Some(us) => tell.send(us / 1e6).is_ok(),
            None => true,
        });
    });
    let mut at = 0f64;
    let mut stopped = false;
    loop {
        if stop.load(Ordering::Relaxed) {
            stopped = true;
            let _ = child.kill();
            break;
        }
        match told.recv_timeout(Duration::from_millis(200)) {
            Ok(s) => {
                at = at.max(s);
                on((at / f.seconds).clamp(0.0, 0.999) as f32);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    drop(told);
    let status = child.wait().map_err(|e| e.to_string())?;
    let _ = reader.join();
    let (n, first) = complaints.join().unwrap_or_default();
    if stopped {
        return Err("Stopped".into());
    }
    if f.seconds - at > (f.seconds * 0.01).max(2.0) {
        faults.push(format!("Only {} of {} can be played", clock(at), clock(f.seconds)));
    }
    if n > 0 {
        let more = if n == 1 { "1 fault".into() } else { format!("{n} faults") };
        faults.push(format!("{more} while playing it through: {}", first.join("; ")));
    } else if !status.success() {
        faults.push("It can't be played to the end".into());
    }
    on(1.0);
    Ok(())
}

/// Lines of a program, each cut to a sensible length. An endless line doesn't fill the memory.
fn each_line(from: impl Read, mut on: impl FnMut(&str) -> bool) {
    let mut r = BufReader::new(from);
    let mut line = Vec::new();
    loop {
        line.clear();
        match r.by_ref().take(8192).read_until(b'\n', &mut line) {
            Ok(n) if n > 0 => {
                if !on(String::from_utf8_lossy(&line).trim_end()) {
                    break;
                }
            }
            _ => break,
        }
    }
}
