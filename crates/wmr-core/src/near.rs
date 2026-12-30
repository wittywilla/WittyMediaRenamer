//! Programs such as FFmpeg can only write to this computer. What they make for a server is made here first, sent there
//! under a hidden name, and counted before it may take its own name.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::disk;

pub struct Near {
    /// Where the program writes.
    pub path: PathBuf,
    /// Beside where it will belong, hidden. The same as `path` on this computer.
    hidden: PathBuf,
    /// A folder of this one's own, for what goes to a server.
    dir: Option<PathBuf>,
}

/// Makes a folder that wasn't there, so never one that someone else prepared. Only this person can look into it.
pub(crate) fn fresh_dir(within: &Path, start: &str) -> std::io::Result<PathBuf> {
    static N: AtomicU32 = AtomicU32::new(0);
    let mut how = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut how, 0o700);
    #[cfg(not(unix))]
    let _ = &mut how;
    // One may be left from an earlier run that had the same number.
    for _ in 0..1000 {
        let d = within.join(format!("{start}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        match how.create(&d) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            r => return r.map(|()| d),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

fn own_dir() -> Result<PathBuf, String> {
    fresh_dir(&std::env::temp_dir(), "wmr")
        .map_err(|e| format!("The system's folder for temporary files can't be used: {e}"))
}

fn copy(from: &Path, to: &Path, stop: &AtomicBool, on: &mut dyn FnMut(f32)) -> Result<(), String> {
    let len = disk::metadata(from).map_err(|e| e.to_string())?.len();
    let n = disk::copy_watched(from, to, &mut |n| {
        on(n as f32 / len.max(1) as f32);
        // A server that sends more than it said would fill the disk.
        n <= len && !stop.load(Ordering::Relaxed)
    });
    let there = n.and_then(|_| disk::metadata(to)).map(|m| m.len());
    match there {
        Ok(n) if n == len => Ok(()),
        r => {
            let _ = disk::remove_file(to);
            Err(match r {
                _ if stop.load(Ordering::Relaxed) => "Stopped".into(),
                Ok(n) => format!("Only {n} of {len} bytes arrived, so it was taken away again"),
                Err(e) => e.to_string(),
            })
        }
    }
}

impl Near {
    /// A place for something that will lie at `hidden`.
    pub fn new(hidden: PathBuf) -> Result<Near, String> {
        let _ = disk::remove_file(&hidden);
        if !crate::netfs::is_remote(&hidden) {
            return Ok(Near { path: hidden.clone(), hidden, dir: None });
        }
        let dir = own_dir()?;
        let ext = hidden.extension().unwrap_or_default().to_string_lossy().into_owned();
        Ok(Near { path: dir.join("made").with_extension(ext), hidden, dir: Some(dir) })
    }

    /// Sends it to its server, if it is for one, and gives the hidden path to rename.
    pub fn bring(&self, stop: &AtomicBool, on: &mut dyn FnMut(f32)) -> Result<&Path, String> {
        if self.dir.is_some() {
            copy(&self.path, &self.hidden, stop, on)?;
        }
        Ok(&self.hidden)
    }
}

impl Drop for Near {
    fn drop(&mut self) {
        // When all went well, both have moved on already.
        match &self.dir {
            Some(d) => drop(std::fs::remove_dir_all(d)),
            None => drop(disk::remove_file(&self.path)),
        }
    }
}

/// A copy on this computer of a file on a server, for a program that can't read from one. It goes when this is dropped.
pub struct Fetched(PathBuf);

impl Fetched {
    pub fn new(from: &Path, stop: &AtomicBool, on: &mut dyn FnMut(f32)) -> Result<Fetched, String> {
        let f = Fetched(own_dir()?);
        copy(from, &f.path(from), stop, on)?;
        Ok(f)
    }

    pub fn path(&self, from: &Path) -> PathBuf {
        // From the name alone: a dot in a folder's name is no ending.
        let name = from.file_name().unwrap_or_default().to_string_lossy();
        self.0.join("from").with_extension(crate::text::ext_of(&name))
    }
}

impl Drop for Fetched {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
