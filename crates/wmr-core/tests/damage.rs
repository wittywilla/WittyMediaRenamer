//! A conversion that went wrong is held back, and the original stays as it is. Clips are without sound or silent, and
//! nothing is played.

use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;

use wmr_core::convert::{self, Engine, Preset};
use wmr_core::{estimate, tools};

fn clip(out: &Path, seconds: u32, sound: bool) -> bool {
    let Some(f) = tools::find("ffmpeg") else { return false };
    let mut c = Command::new(f);
    c.args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("testsrc2=s=640x360:r=24:d={seconds}")]);
    if sound {
        c.args(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-shortest", "-c:a", "aac"]);
    }
    c.args(["-c:v", "libx264", "-preset", "ultrafast", "-crf", "12", "-pix_fmt", "yuv420p"]).arg(out).status().unwrap().success()
}

fn preset(args: &str) -> Preset {
    Preset {
        engine: Engine::FFmpeg,
        group: "Smaller".into(),
        name: "Test".into(),
        about: String::new(),
        ext: "mkv".into(),
        args: args.split_whitespace().map(str::to_owned).collect(),
        file: None,
    }
}

#[test]
fn a_ruined_file_is_held_back() {
    let d = tempfile::tempdir().unwrap();
    let film = d.path().join("Lantern Hill (2031).mp4");
    if !clip(&film, 12, true) {
        eprintln!("skipped: no FFmpeg");
        return;
    }
    let before = std::fs::read(&film).unwrap();
    let go = |args: &str| {
        let p = preset(args);
        let out = convert::output(&film, None, &p);
        (convert::run(&film, &out, &p, &AtomicBool::new(false), |_| {}).unwrap(), out)
    };
    const X: &str = "-map 0:v:0 -map 0:a? -c:v libx264 -preset ultrafast -crf 20 -c:a aac -b:a 96k";
    // As it should be.
    let (made, out) = go(X);
    assert!(made.doubts.is_empty(), "{:?}", made.doubts);
    assert_eq!(made.path, out);
    assert!(out.exists() && made.sizes.after > 0 && made.sizes.before == before.len() as u64);
    assert!(convert::discard(&made).is_err() && out.exists(), "only a held file can go");
    std::fs::remove_file(&out).unwrap();
    // Cut short, the sound left out, the picture squeezed to nothing.
    for (args, word) in [
        (format!("{X} -t 4"), "long"),
        (X.replace("-map 0:a?", ""), "no sound"),
        (format!("{X} -vf drawbox=t=fill:c=black"), "too small"),
    ] {
        let (made, out) = go(&args);
        assert!(made.doubts.iter().any(|d| d.contains(word)), "{args}: {:?}", made.doubts);
        assert!(!out.exists() && made.path.exists());
        assert!(made.path.to_string_lossy().contains("(check this"), "{:?}", made.path);
        if word == "long" {
            convert::keep(&made, &out).unwrap();
            assert!(out.exists());
            std::fs::remove_file(&out).unwrap();
        } else {
            convert::discard(&made).unwrap();
        }
        assert!(!made.path.exists());
    }
    assert_eq!(std::fs::read(&film).unwrap(), before, "the original is as it was");
    assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1, "nothing is left behind");
}

#[test]
fn broken_parts_are_found() {
    let d = tempfile::tempdir().unwrap();
    let film = d.path().join("a.mp4");
    if !clip(&film, 12, false) {
        eprintln!("skipped: no FFmpeg");
        return;
    }
    let p = preset("-c copy");
    let was = estimate::measure(&film).unwrap();
    assert!(estimate::damage(Some(&was), &film, &p).is_empty());
    let mut b = std::fs::read(&film).unwrap();
    let (from, to) = (b.len() * 4 / 10, b.len() * 7 / 10);
    b[from..to].fill(0x55);
    let bad = d.path().join("b.mp4");
    std::fs::write(&bad, b).unwrap();
    assert_eq!(estimate::damage(Some(&was), &bad, &p), ["Parts of it can't be played"]);
    // Cut off, though it still says how long it was.
    let mkv = d.path().join("c.mkv");
    let f = tools::find("ffmpeg").unwrap();
    assert!(Command::new(f).args(["-v", "error", "-i"]).arg(&film).args(["-c", "copy"]).arg(&mkv).status().unwrap().success());
    assert!(estimate::damage(Some(&was), &mkv, &p).is_empty());
    let b = std::fs::read(&mkv).unwrap();
    std::fs::write(&mkv, &b[..b.len() * 8 / 10]).unwrap();
    assert!(!estimate::damage(Some(&was), &mkv, &p).is_empty());
    std::fs::write(&bad, "no video").unwrap();
    assert_eq!(estimate::damage(Some(&was), &bad, &p).len(), 1);
}

#[test]
fn tries_again_with_a_better_picture() {
    let p = convert::presets().into_iter().find(|p| p.name == "HEVC, small").unwrap();
    let g = estimate::gentler(&p).unwrap();
    assert!(g.args.windows(2).any(|w| w[0] == "-crf" && w[1] == "22"));
    assert!(estimate::gentler(&preset("-c copy")).is_none());
}
