//! What the big tests share: made-up files with contents of their own, a picture of a folder, and runs of this very
//! program that can be killed.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use wmr_core::rename::Step;

/// Numbers that look random and are the same each time.
pub struct Dice(pub u64);

impl Dice {
    pub fn roll(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.roll() % n.max(1) as u64) as usize
    }
    pub fn pick<'a, T: ?Sized>(&mut self, v: &[&'a T]) -> &'a T {
        v[self.below(v.len())]
    }
}

pub fn put(p: &Path, s: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, s).unwrap();
}

pub fn step(a: impl Into<PathBuf>, b: impl Into<PathBuf>) -> Step {
    Step { from: a.into(), to: b.into(), info: None }
}

/// Every file with what is in it, and every folder with nothing.
pub fn picture(dir: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in fs::read_dir(&d).unwrap() {
            let e = e.unwrap();
            // What a Mac keeps beside a file on another system's disk.
            if e.file_name().to_string_lossy().starts_with("._") {
                continue;
            }
            let name = e.path().strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
            if e.file_type().unwrap().is_dir() {
                out.insert(name + "/", String::new());
                todo.push(e.path());
            } else {
                let held = fs::read(e.path()).unwrap_or_default();
                // Long files by their sum.
                let held = if held.len() > 200 {
                    format!("{} {:08x}", held.len(), crc32fast::hash(&held))
                } else {
                    String::from_utf8_lossy(&held).into_owned()
                };
                out.insert(name, held);
            }
        }
    }
    out
}

/// The files only, without the program's own records.
pub fn media(p: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    p.iter()
        .filter(|(n, _)| !n.ends_with('/') && !n.contains(".wittymediarenamer"))
        .map(|(a, b)| (a.clone(), b.clone()))
        .collect()
}

/// What is in all the files, sorted: the same before and after means nothing was lost, doubled or changed.
pub fn contents(p: &BTreeMap<String, String>) -> Vec<String> {
    let mut v: Vec<String> = media(p).into_values().collect();
    v.sort();
    v
}

/// Says how two pictures differ, shortly.
pub fn same(before: &BTreeMap<String, String>, after: &BTreeMap<String, String>, what: &str) {
    if before == after {
        return;
    }
    let gone: Vec<_> = before.iter().filter(|(k, v)| after.get(*k) != Some(v)).take(6).collect();
    let new: Vec<_> = after.iter().filter(|(k, v)| before.get(*k) != Some(v)).take(6).collect();
    panic!("{what}: {} before, {} after\n  only before: {gone:#?}\n  only after: {new:#?}", before.len(), after.len());
}

/// Memory in use now, in MB.
pub fn memory() -> u64 {
    let o = Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output();
    o.ok().and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<u64>().ok()).unwrap_or(0) / 1024
}

/// This program again, running only the test called `child` with a role to play.
pub fn again(role: &str, data: &Path, more: &[(&str, &Path)]) -> Command {
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args(["--exact", "child", "--nocapture", "--test-threads=1"])
        .env("WMR_ROLE", role)
        .env("WITTYMEDIARENAMER_DATA", data)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    for (k, v) in more {
        c.env(k, v);
    }
    c
}

/// Runs to the end, which must be a good one.
pub fn whole(mut c: Command) {
    let o = c.output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

/// Kills after a while. Gives whether it was still at work.
pub fn cut(mut c: Child, after: Duration) -> bool {
    std::thread::sleep(after);
    let working = c.try_wait().unwrap().is_none();
    let _ = c.kill();
    let _ = c.wait();
    working
}

/// A small disk of its own in a file, taken away at the end.
#[cfg(target_os = "macos")]
pub struct Disk {
    pub at: PathBuf,
}

#[cfg(target_os = "macos")]
impl Disk {
    /// `None` where disks can't be made.
    pub fn new(dir: &Path, at: &Path, kind: &str, size: &str) -> Option<Disk> {
        let image = dir.join(format!("{}.dmg", at.file_name().unwrap().to_string_lossy()));
        let at = at.to_path_buf();
        fs::create_dir_all(&at).unwrap();
        let ok = |c: &mut Command| c.stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
        let made = ok(Command::new("/usr/bin/hdiutil")
            .args(["create", "-quiet", "-size", size, "-fs", kind, "-volname", "WMRTEST"])
            .arg(&image))
            && ok(Command::new("/usr/bin/hdiutil")
                .args(["attach", "-quiet", "-nobrowse", "-noautofsck", "-mountpoint"])
                .arg(&at)
                .arg(&image));
        if !made {
            eprintln!("no {kind} disk could be made: left out");
            return None;
        }
        Some(Disk { at })
    }
}

#[cfg(target_os = "macos")]
impl Drop for Disk {
    fn drop(&mut self) {
        for _ in 0..20 {
            let c = Command::new("/usr/bin/hdiutil").args(["detach", "-quiet", "-force"]).arg(&self.at).status();
            if c.is_ok_and(|s| s.success()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        eprintln!("{} couldn't be detached", self.at.display());
    }
}
