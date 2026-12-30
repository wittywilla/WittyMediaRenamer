//! Room on disks, fingerprints, and moves that never replace anything.

use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use wmr_core::{disk, netfs};

/// Knows a file by what is in it, whatever it is called: its size, and pieces from the start, the middle and the end.
pub fn fingerprint(path: &Path) -> io::Result<String> {
    const PIECE: u64 = 64 << 10;
    let mut f = disk::File::open(path)?;
    let size = f.metadata()?.len();
    let mut h = Sha256::new();
    h.update(size.to_le_bytes());
    let mut last = None;
    for part in 0..5u64 {
        // As one number these could pass 2^64 for no real file, but a server can say anything.
        let at = (u128::from(size.saturating_sub(PIECE)) * u128::from(part) / 4) as u64;
        if last == Some(at) {
            continue;
        }
        last = Some(at);
        f.seek(SeekFrom::Start(at))?;
        let mut b = Vec::new();
        (&mut f).take(PIECE).read_to_end(&mut b)?;
        h.update(at.to_le_bytes());
        h.update(&b);
    }
    Ok(crate::flow::hex(&h.finalize()[..16]))
}

/// The nearest folder that is there.
pub fn there(p: &Path) -> Option<&Path> {
    p.ancestors().find(|a| !a.as_os_str().is_empty() && std::fs::metadata(a).is_ok())
}

/// Bytes that can still be written where a path is or will be. `None` when that can't be told, as on a server.
pub fn free(p: &Path) -> Option<u64> {
    if netfs::is_remote(p) {
        return None;
    }
    fs4::available_space(there(p)?).ok()
}

/// A name for the disk a path is on: the same for two paths that share their room.
pub fn disk_of(p: &Path) -> String {
    if netfs::is_remote(p) {
        let s = p.to_string_lossy();
        return s.split('/').take(3).collect::<Vec<_>>().join("/");
    }
    let Some(d) = there(p) else { return String::new() };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(d).map_or_else(|_| String::new(), |m| m.dev().to_string())
    }
    #[cfg(not(unix))]
    {
        let real = std::fs::canonicalize(d).unwrap_or_else(|_| d.to_path_buf());
        real.components().next().map(|c| c.as_os_str().to_string_lossy().to_uppercase()).unwrap_or_default()
    }
}

/// `None` when that can't be told, as on a drive that isn't answering.
pub fn is_there(p: &Path) -> Option<bool> {
    match disk::symlink_metadata(p) {
        Ok(_) => Some(true),
        Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => Some(false),
        Err(_) => None,
    }
}

/// Whether a path really lies in a folder, once all links on the way are followed. Servers don't let links be told.
pub fn within(p: &Path, root: &Path) -> bool {
    if netfs::is_remote(p) || netfs::is_remote(root) {
        return p.starts_with(root) && !p.components().any(|c| c == std::path::Component::ParentDir);
    }
    match (std::fs::canonicalize(p), std::fs::canonicalize(root)) {
        (Ok(p), Ok(r)) => p.starts_with(r),
        _ => false,
    }
}

/// Whether two paths lead to the very same place, links followed.
pub fn same_place(a: &Path, b: &Path) -> bool {
    a == b || matches!((disk::canonicalize(a), disk::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

/// Makes a folder of this program's own. A link that somebody put there under its name would lead elsewhere.
pub fn make_own(d: &Path) -> io::Result<()> {
    let link = |p: &Path| disk::symlink_metadata(p).is_ok_and(|m| m.is_symlink());
    if link(d) || d.parent().is_some_and(|p| p.file_name().is_some_and(|n| n == HELD) && link(p)) {
        return Err(io::Error::other("a link has its name"));
    }
    disk::create_dir_all(d)
}

/// Waits until a file is on the disk itself.
pub fn settle(p: &Path) -> io::Result<()> {
    if netfs::is_remote(p) {
        return Ok(());
    }
    wmr_core::disk::to_disk(&std::fs::File::options().read(true).write(cfg!(windows)).open(p)?)
}

fn settle_dir(p: &Path) {
    #[cfg(unix)]
    if let Some(d) = p.parent().filter(|d| !netfs::is_remote(d)) {
        let _ = std::fs::File::open(d).and_then(|f| f.sync_all());
    }
    #[cfg(not(unix))]
    let _ = p;
}

/// Gives a file a new name on the same disk. Refuses when something has that name.
pub fn place(from: &Path, to: &Path) -> io::Result<()> {
    if netfs::is_remote(from) || netfs::is_remote(to) {
        if disk::taken(to) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        // A server's rename refuses by itself as well.
        return disk::rename(from, to);
    }
    // Asked first, as the claim below would otherwise be left on another disk.
    std::fs::symlink_metadata(from)?;
    // An empty file claims the name, which only one can do, and only that is replaced.
    drop(std::fs::File::create_new(to)?);
    let done = if std::fs::symlink_metadata(to)?.len() == 0 {
        std::fs::rename(from, to)
    } else {
        return Err(io::ErrorKind::AlreadyExists.into());
    };
    if done.is_err() && std::fs::symlink_metadata(to).is_ok_and(|m| m.len() == 0) {
        let _ = std::fs::remove_file(to);
    }
    settle_dir(to);
    settle_dir(from);
    done
}

/// The same, also to another disk: then it is copied under a hidden name, compared, and only then named. The first one
/// goes last.
pub fn carry(from: &Path, to: &Path) -> io::Result<()> {
    match place(from, to) {
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {}
        r => return r,
    }
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    let half = to.with_file_name(format!(".wmr-{:08x}.tmp", short(&name)));
    let _ = disk::remove_file(&half);
    let done = disk::copy_watched(from, &half, &mut |_| true)
        .and_then(|_| {
            if whole(from)? == whole(&half)? { Ok(()) } else { Err(io::Error::other("the copy came out different")) }
        })
        .and_then(|()| place(&half, to));
    if done.is_err() {
        let _ = disk::remove_file(&half);
        return done;
    }
    // It is in its place, whatever becomes of the first one.
    let _ = disk::remove_file(from);
    Ok(())
}

fn short(s: &str) -> u32 {
    let d = Sha256::digest(s.as_bytes());
    u32::from_le_bytes([d[0], d[1], d[2], d[3]])
}

/// Of every byte.
fn whole(p: &Path) -> io::Result<Vec<u8>> {
    let mut f = disk::File::open(p)?;
    let mut h = Sha256::new();
    let mut b = vec![0u8; 1 << 20];
    loop {
        match f.read(&mut b)? {
            0 => return Ok(h.finalize().to_vec()),
            n => h.update(&b[..n]),
        }
    }
}

const PROGRAM: &str = ".program";

/// Writes down which converter works in a job's folder: it goes on by itself when this program is ended by force.
pub fn note_program(work: &Path, id: u32) {
    if !netfs::is_remote(work) {
        let _ = std::fs::write(work.join(PROGRAM), id.to_string());
    }
}

/// Ends the converter that was left working in a job's folder. The number may be another program's by now, so its
/// command line must name that very folder.
pub fn end_program(work: &Path) {
    let Some(id) = std::fs::read_to_string(work.join(PROGRAM)).ok().and_then(|s| s.parse::<u32>().ok()) else { return };
    let Some(name) = work.file_name().map(|n| n.to_string_lossy()).filter(|n| n.starts_with(WORK)) else { return };
    let id = id.to_string();
    let ask = |program: &str, args: &[&str]| {
        let o = wmr_core::tools::command(Path::new(program)).args(args).output().ok()?;
        Some(String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let line = if cfg!(windows) {
        let q = format!("(Get-CimInstance Win32_Process -Filter 'ProcessId={id}').CommandLine");
        ask("powershell", &["-NoProfile", "-NonInteractive", "-Command", &q])
    } else {
        ask("/bin/ps", &["-ww", "-o", "command=", "-p", &id])
    };
    // With the sign that ends the folder's name, or job 1-1 would be taken for 1-12.
    if !line.is_some_and(|l| [format!("{name}/"), format!("{name}\\")].iter().any(|n| l.contains(n.as_str()))) {
        return;
    }
    let _ = if cfg!(windows) { ask("taskkill", &["/F", "/PID", &id]) } else { ask("/bin/kill", &["-9", &id]) };
}

/// Takes a folder of this program's own away, with what is in it. Only one with such a name.
pub fn drop_work(d: &Path) {
    let ours = d.file_name().is_some_and(|n| n.to_string_lossy().starts_with(WORK));
    if !ours || is_there(d) != Some(true) || disk::symlink_metadata(d).is_ok_and(|m| m.is_symlink()) {
        return;
    }
    if !netfs::is_remote(d) {
        let _ = std::fs::remove_dir_all(d);
        return;
    }
    for e in disk::read_dir(d).into_iter().flatten().flatten() {
        let _ = disk::remove_file(e.path());
    }
    let _ = disk::remove_dir(d);
}

/// What the folder for one job's unfinished files is called.
pub const WORK: &str = ".wmr-work-";
/// The folder for originals that made room.
pub const HELD: &str = ".wmr-held";

pub fn work_dir(within: &Path, job: &str) -> PathBuf {
    within.join(format!("{WORK}{job}"))
}

/// What the folders of one job are called. Numbers begin again with a new queue, and another computer has its own, so
/// the part of the program that gave the job out is in it.
pub fn job_name(job: i64, lease: i64, office: &str) -> String {
    format!("{job}-{lease}-{:08x}", short(office))
}

/// Bytes in a folder of this program's own, which has no folders in it.
pub fn weight(d: &Path) -> u64 {
    disk::read_dir(d)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| disk::metadata(e.path()).ok())
        .map(|m| m.len())
        .sum()
}
