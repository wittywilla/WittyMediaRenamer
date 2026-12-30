#![allow(dead_code)]
//! Clips made here: moving test patterns without sound or with silence. None is ever played.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use wmr_flow::flow::{Do, Tool, Wrap};
use wmr_flow::hand::{Desk, Ticket, VERSION, Worker};
use wmr_flow::recipe::Hands;
use wmr_flow::{Flow, Folder, Keep, Office, Output, Rules};

pub struct Bench {
    pub dir: tempfile::TempDir,
}

impl Bench {
    pub fn new() -> Bench {
        let dir = tempfile::tempdir().unwrap();
        // Logs of all tests of a run go to the first one's folder.
        wmr_core::settings::use_data_dir(&dir.path().join("logs"));
        std::fs::create_dir_all(dir.path().join("films")).unwrap();
        Bench { dir }
    }
    pub fn films(&self) -> PathBuf {
        std::fs::canonicalize(self.dir.path()).unwrap().join("films")
    }
    pub fn data(&self) -> PathBuf {
        self.dir.path().join("data")
    }
    /// An office with one folder, one flow, and no room kept free.
    pub fn office(&self, output: Output, flow: Flow) -> Office {
        let o = Office::at(&self.data()).unwrap();
        o.set_rules(&Rules { keep_free: 0.0, ..Rules::default() }).unwrap();
        o.set_flows(&[flow]).unwrap();
        o.set_folders(&[Folder { id: "films".into(), output, settle: 1, ..Folder::new(&self.films()) }]).unwrap();
        o
    }
}

pub fn ffmpeg(args: &[&str], out: &Path) {
    let s = Command::new(wmr_core::tools::find("ffmpeg").expect("these tests need FFmpeg"))
        .args(["-v", "error", "-nostdin", "-y"])
        .args(args)
        .arg(out)
        .status()
        .unwrap();
    assert!(s.success(), "{args:?}");
}

/// A moving picture in H.264, `seconds` long.
pub fn clip(out: &Path, seconds: u32, more: &[&str]) {
    let src = format!("testsrc2=s=320x180:r=24:d={seconds}");
    let mut a = vec!["-f", "lavfi", "-i", &src, "-c:v", "libx264", "-preset", "ultrafast", "-crf", "10"];
    a.extend(more);
    ffmpeg(&a, out);
}

/// With silence in surround, a second language, and subtitles in two.
pub fn rich(out: &Path, seconds: u32) {
    let dir = out.parent().unwrap();
    let srt = dir.join(".s.srt");
    std::fs::write(&srt, "1\n00:00:01,000 --> 00:00:03,000\nA quiet line\n").unwrap();
    let src = format!("testsrc2=s=320x180:r=24:d={seconds}");
    let (six, two) = (format!("anullsrc=cl=5.1:r=48000:d={seconds}"), format!("anullsrc=cl=5.1:r=48000:d={seconds}"));
    let s = srt.to_string_lossy().into_owned();
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            &src,
            "-f",
            "lavfi",
            "-i",
            &six,
            "-f",
            "lavfi",
            "-i",
            &two,
            "-i",
            &s,
            "-i",
            &s,
            "-map",
            "0",
            "-map",
            "1",
            "-map",
            "2",
            "-map",
            "3",
            "-map",
            "4",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-crf",
            "10",
            "-c:a",
            "ac3",
            "-c:s",
            "srt",
            "-metadata:s:a:0",
            "language=ger",
            "-metadata:s:a:1",
            "language=eng",
            "-metadata:s:s:0",
            "language=eng",
            "-metadata:s:s:1",
            "language=fre",
        ],
        out,
    );
    std::fs::remove_file(srt).unwrap();
}

pub fn hevc() -> Do {
    Do::Convert { preset: "HEVC, balanced".into(), with: Tool::Ffmpeg }
}

pub fn flow(act: Vec<Do>) -> Flow {
    Flow { id: "f".into(), act, ..Flow::new("Test") }
}

pub fn to_mkv() -> Flow {
    flow(vec![Do::Container { to: Wrap::Mkv }])
}

pub fn smaller(p: f64) -> Keep {
    Keep { smaller_by: Some(p), ..Keep::default() }
}

pub fn me(o: &Office) -> Worker {
    Worker {
        id: o.id.clone(),
        name: "test".into(),
        version: VERSION,
        here: true,
        free: vec![Hands::Processor, Hands::VideoChip],
    }
}

/// Looks at every file in the folder and queues what fits.
pub fn look(o: &Office) -> usize {
    let b = o.prepare().unwrap();
    let f = o.folders().unwrap().remove(0);
    let mut all = Vec::new();
    wmr_core::job::scan(std::slice::from_ref(&f.path), &false.into(), |p| all.push(o.weigh(&b, &p, &f).unwrap()));
    o.record(&all).unwrap()
}

pub fn next(o: &Office) -> Option<Ticket> {
    o.next(&me(o)).unwrap()
}

pub fn work(o: &Office, t: &Ticket) {
    wmr_flow::work::do_job(o, &o.id, t, &false.into()).unwrap();
}

/// Does all there is to do now.
pub fn work_all(o: &Office) -> usize {
    let mut n = 0;
    while let Some(t) = next(o) {
        work(o, &t);
        n += 1;
    }
    n
}

/// Every file under a folder, hidden ones too, with its fingerprint.
pub fn everything(root: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    let mut todo = vec![root.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            match e.file_type() {
                Ok(t) if t.is_dir() => todo.push(p),
                Ok(_) => {
                    if let Ok(f) = wmr_flow::places::fingerprint(&p) {
                        out.push((p, f));
                    }
                }
                Err(_) => {}
            }
        }
    }
    out.sort();
    out
}

pub fn until(most: u64, what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(most);
    while !done() {
        assert!(Instant::now() < end, "gave up waiting: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}
