//! `std::fs`, for paths on servers too.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use crate::pool::{self, Lane, hold, lost, whole};
use crate::{Scheme, Stat, err, is_remote, name, only_case, parent, scheme_of};

#[derive(Debug, Clone)]
pub struct Metadata {
    file: bool,
    dir: bool,
    link: bool,
    len: u64,
    modified: Option<SystemTime>,
}

impl Metadata {
    pub fn is_file(&self) -> bool {
        self.file
    }
    pub fn is_dir(&self) -> bool {
        self.dir
    }
    pub fn is_symlink(&self) -> bool {
        self.link
    }
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> u64 {
        self.len
    }
    pub fn modified(&self) -> io::Result<SystemTime> {
        self.modified.ok_or_else(|| io::ErrorKind::Unsupported.into())
    }
}

impl From<fs::Metadata> for Metadata {
    fn from(m: fs::Metadata) -> Self {
        Metadata { file: m.is_file(), dir: m.is_dir(), link: m.is_symlink(), len: m.len(), modified: m.modified().ok() }
    }
}

impl From<Stat> for Metadata {
    fn from(s: Stat) -> Self {
        Metadata { file: !s.dir && !s.link, dir: s.dir && !s.link, link: s.link, len: s.len, modified: s.modified }
    }
}

#[derive(Debug, Clone)]
pub struct DirEntry {
    path: PathBuf,
    /// Known already for a server; a local one is asked when it matters.
    meta: Option<Metadata>,
}

impl DirEntry {
    pub fn path(&self) -> PathBuf {
        self.path.clone()
    }
    pub fn file_name(&self) -> OsString {
        self.path.file_name().unwrap_or_default().to_owned()
    }
    pub fn file_type(&self) -> io::Result<Metadata> {
        self.metadata()
    }
    /// Of the entry itself: a link isn't followed.
    pub fn metadata(&self) -> io::Result<Metadata> {
        match &self.meta {
            Some(m) => Ok(m.clone()),
            None => symlink_metadata(&self.path),
        }
    }
}

struct Listing {
    when: Instant,
    names: HashMap<String, Stat>,
    lower: HashSet<String>,
}

/// Folders on servers as last listed. For questions asked by the thousand while looking through files, never for what a
/// rename relies on.
static SEEN: Mutex<Option<HashMap<PathBuf, Arc<Listing>>>> = Mutex::new(None);
const FRESH: Duration = Duration::from_secs(180);

pub(crate) fn forget_all() {
    *hold(&SEEN) = None;
}

/// The next question about this folder goes to the server.
pub fn forget(dir: &Path) {
    if is_remote(dir)
        && let Some(s) = hold(&SEEN).as_mut()
    {
        s.remove(dir);
    }
}

fn changed(p: &Path) {
    if let Some(d) = p.parent() {
        forget(d);
    }
}

fn listing(dir: &Path) -> io::Result<Arc<Listing>> {
    if let Some(l) = hold(&SEEN).as_ref().and_then(|s| s.get(dir)).filter(|l| l.when.elapsed() < FRESH) {
        return Ok(l.clone());
    }
    list(dir)
}

fn list(dir: &Path) -> io::Result<Arc<Listing>> {
    let (base, p) = whole(dir)?;
    let all = pool::on(&base, Lane::Names, true, |w| w.list(&p))?;
    let mut names = HashMap::with_capacity(all.len());
    let mut lower = HashSet::with_capacity(all.len());
    for (n, s) in all {
        // A server must not be able to name a file outside its folder.
        if n.is_empty() || n == "." || n == ".." || n.contains(['/', '\0']) || (cfg!(windows) && n.contains('\\')) {
            continue;
        }
        lower.insert(n.to_lowercase());
        names.insert(n, s);
    }
    let l = Arc::new(Listing { when: Instant::now(), names, lower });
    hold(&SEEN).get_or_insert_default().insert(dir.to_path_buf(), l.clone());
    Ok(l)
}

/// Like [`symlink_metadata`], and for a server from one listing of the folder, which may be a few minutes old.
pub fn seen(p: &Path) -> io::Result<Metadata> {
    match (is_remote(p), p.parent(), p.file_name().and_then(|n| n.to_str())) {
        (true, Some(d), Some(n)) if whole(p)?.1 != "/" => {
            let l = listing(d)?;
            l.names.get(n).cloned().map(Into::into).ok_or_else(|| io::ErrorKind::NotFound.into())
        }
        _ => symlink_metadata(p),
    }
}

/// Whether a name is taken, from [`seen`]'s listing. On a Windows share, capitals make no difference.
pub fn taken(p: &Path) -> bool {
    if scheme_of(p) == Some(Scheme::Smb)
        && let (Some(d), Some(n)) = (p.parent(), p.file_name())
        && let Ok(l) = listing(d)
    {
        return l.lower.contains(&n.to_string_lossy().to_lowercase());
    }
    seen(p).is_ok()
}

pub fn symlink_metadata(p: impl AsRef<Path>) -> io::Result<Metadata> {
    let p = p.as_ref();
    if !is_remote(p) {
        return fs::symlink_metadata(p).map(Into::into);
    }
    let (base, q) = whole(p)?;
    pool::on(&base, Lane::Names, true, |w| w.stat(&q)).map(Into::into)
}

pub fn metadata(p: impl AsRef<Path>) -> io::Result<Metadata> {
    let p = p.as_ref();
    if is_remote(p) { symlink_metadata(p) } else { fs::metadata(p).map(Into::into) }
}

pub fn exists(p: impl AsRef<Path>) -> bool {
    metadata(p).is_ok()
}

pub fn is_file(p: impl AsRef<Path>) -> bool {
    metadata(p).is_ok_and(|m| m.is_file())
}

pub fn is_dir(p: impl AsRef<Path>) -> bool {
    metadata(p).is_ok_and(|m| m.is_dir())
}

pub fn canonicalize(p: impl AsRef<Path>) -> io::Result<PathBuf> {
    let p = p.as_ref();
    if is_remote(p) { metadata(p).map(|_| p.to_path_buf()) } else { fs::canonicalize(p) }
}

pub fn read_dir(dir: impl AsRef<Path>) -> io::Result<impl Iterator<Item = io::Result<DirEntry>>> {
    let dir = dir.as_ref();
    let all: Vec<io::Result<DirEntry>> = if is_remote(dir) {
        let l = list(dir)?;
        l.names.iter().map(|(n, s)| Ok(DirEntry { path: dir.join(n), meta: Some(s.clone().into()) })).collect()
    } else {
        fs::read_dir(dir)?.map(|e| e.map(|e| DirEntry { path: e.path(), meta: None })).collect()
    };
    Ok(all.into_iter())
}

pub fn create_dir_all(p: impl AsRef<Path>) -> io::Result<()> {
    let p = p.as_ref();
    if !is_remote(p) {
        return fs::create_dir_all(p);
    }
    let (base, q) = whole(p)?;
    if q == "/" {
        return Ok(());
    }
    // From the deepest that is there: the folders above may not be ours to look at.
    let mut missing = Vec::new();
    let mut at = q.as_str();
    while at != "/" {
        match pool::on(&base, Lane::Names, true, |w| w.stat(at)) {
            Ok(s) if s.dir || s.link => break,
            Ok(_) => return Err(err(io::ErrorKind::NotADirectory, format!("{at} is a file, not a folder"))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => missing.push(at),
            Err(e) => return Err(e),
        }
        at = parent(at);
    }
    for d in missing.into_iter().rev() {
        match pool::on(&base, Lane::Names, true, |w| w.mkdir(d)) {
            // Someone else was quicker.
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        changed(Path::new(&format!("{base}{d}")));
    }
    Ok(())
}

pub fn remove_file(p: impl AsRef<Path>) -> io::Result<()> {
    let p = p.as_ref();
    if !is_remote(p) {
        return fs::remove_file(p);
    }
    let (base, q) = whole(p)?;
    pool::release(&base, &q);
    changed(p);
    remove(p, || pool::on(&base, Lane::Names, false, |w| w.remove_file(&q)))
}

/// If the connection goes while something is removed, looks whether it was, and otherwise asks again.
fn remove(p: &Path, ask: impl Fn() -> io::Result<()>) -> io::Result<()> {
    match ask() {
        Err(e) if lost(&e) => match symlink_metadata(p) {
            Ok(_) => ask(),
            Err(x) if x.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(e),
        },
        r => r,
    }
}

pub fn remove_dir(p: impl AsRef<Path>) -> io::Result<()> {
    let p = p.as_ref();
    if !is_remote(p) {
        return fs::remove_dir(p);
    }
    let (base, q) = whole(p)?;
    changed(p);
    forget(p);
    remove(p, || pool::on(&base, Lane::Names, false, |w| w.remove_dir(&q)))
}

/// Renames without ever replacing on a server. On this computer it is `std::fs::rename`, which replaces.
pub fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    move_to(from.as_ref(), to.as_ref(), false)
}

/// Renames over what is there.
pub fn replace(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    move_to(from.as_ref(), to.as_ref(), true)
}

fn move_to(from: &Path, to: &Path, over: bool) -> io::Result<()> {
    if !is_remote(from) && !is_remote(to) {
        return fs::rename(from, to);
    }
    if is_remote(from) != is_remote(to) {
        return Err(io::ErrorKind::CrossesDevices.into());
    }
    let ((a, p), (b, q)) = (whole(from)?, whole(to)?);
    if a != b {
        return Err(io::ErrorKind::CrossesDevices.into());
    }
    pool::release(&a, &p);
    if over {
        pool::release(&a, &q);
    }
    let moved = || {
        changed(from);
        changed(to);
        // What was listed within a folder is no longer where it was.
        if let Some(s) = hold(&SEEN).as_mut() {
            s.retain(|d, _| !d.starts_with(from) && !d.starts_with(to));
        }
    };
    moved();
    let r = pool::on(&a, Lane::Names, false, |w| w.rename(&p, &q, over));
    moved();
    let Err(e) = r else { return Ok(()) };
    if !lost(&e) {
        return Err(e);
    }
    // The connection went while it was asked. Look at what became of it rather than guess.
    let there = |p: &Path| match symlink_metadata(p) {
        // Where capitals make no difference, only the list tells which name it has.
        Ok(_) if only_case(&from.to_string_lossy(), &to.to_string_lossy()) => {
            let l = list(p.parent().unwrap_or(p))?;
            Ok(p.file_name().and_then(|n| n.to_str()).is_some_and(|n| l.names.contains_key(n)))
        }
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    };
    match (there(from), there(to)) {
        (Ok(false), Ok(true)) => Ok(()),
        (Ok(true), Ok(false)) => pool::on(&a, Lane::Names, false, |w| w.rename(&p, &q, over)),
        _ => Err(e),
    }
}

/// Copies the contents. Never over a file on a server. A copy that breaks off is taken away again.
pub fn copy(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<u64> {
    let (from, to) = (from.as_ref(), to.as_ref());
    if !is_remote(from) && !is_remote(to) {
        return fs::copy(from, to);
    }
    let mut r = File::open(from)?;
    if is_remote(to) {
        let len = r.len;
        return put(to, &mut r, Some(len));
    }
    let mut w = fs::File::create_new(to)?;
    let done = io::copy(&mut r, &mut w).and_then(|n| to_disk(&w).map(|()| n));
    if done.is_err() {
        let _ = fs::remove_file(to);
    }
    done
}

/// Waits until a file is on the disk itself. macOS asks a drive for more than a network share can promise, and a share
/// then refuses: there, the usual request has to do.
pub fn to_disk(f: &fs::File) -> io::Result<()> {
    let r = f.sync_all();
    #[cfg(unix)]
    if r.is_err() {
        return match rustix::fs::fsync(f) {
            // Some network folders know neither. What they were given is theirs to keep.
            Err(rustix::io::Errno::NOTSUP | rustix::io::Errno::INVAL | rustix::io::Errno::NOSYS) => Ok(()),
            r => r.map_err(Into::into),
        };
    }
    r
}

struct Watched<'a> {
    from: File,
    done: u64,
    on: &'a mut dyn FnMut(u64) -> bool,
}

impl Read for Watched<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if !(self.on)(self.done) {
            return Err(io::Error::other("Stopped"));
        }
        let n = self.from.read(b)?;
        self.done += n as u64;
        Ok(n)
    }
}

/// A copy to a new file that tells how many bytes went, and stops when told `false`. What was begun is taken away.
pub fn copy_watched(from: &Path, to: &Path, on: &mut dyn FnMut(u64) -> bool) -> io::Result<u64> {
    let mut r = Watched { from: File::open(from)?, done: 0, on };
    if is_remote(to) {
        let len = r.from.len;
        return put(to, &mut r, Some(len));
    }
    let mut w = fs::File::create_new(to)?;
    let done = io::copy(&mut r, &mut w).and_then(|n| to_disk(&w).map(|()| n));
    if done.is_err() {
        let _ = fs::remove_file(to);
    }
    done
}

/// Contents are asked for once the new file is made. Until then, one with its name is someone else's, and stays.
struct Begun<'a> {
    from: &'a mut dyn Read,
    begun: bool,
}

impl Read for Begun<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.begun = true;
        self.from.read(b)
    }
}

fn put(to: &Path, r: &mut dyn Read, len: Option<u64>) -> io::Result<u64> {
    let (base, q) = whole(to)?;
    changed(to);
    let mut r = Begun { from: r, begun: false };
    let mut done = pool::on(&base, Lane::Write, false, |w| w.put(&q, &mut r, len));
    // Often the server had only closed a connection that lay idle. If it did make the file, this is refused.
    if !r.begun && done.as_ref().is_err_and(lost) {
        done = pool::on(&base, Lane::Write, false, |w| w.put(&q, &mut r, len));
    }
    changed(to);
    match &done {
        Err(e) if r.begun && e.kind() != io::ErrorKind::AlreadyExists => {
            let _ = remove_file(to);
        }
        _ => {}
    }
    done
}

/// Puts whole contents in place in one go: a reader sees the old or the new, and a failure leaves the old.
pub fn write_whole(p: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = p.with_file_name(format!(".{}.{}.tmp", name(&p.to_string_lossy()), std::process::id()));
    let _ = remove_file(&tmp);
    let done = put(&tmp, &mut &data[..], Some(data.len() as u64)).and_then(|_| replace(&tmp, p));
    if done.is_err() {
        let _ = remove_file(&tmp);
    }
    done
}

pub fn read(p: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    let p = p.as_ref();
    if !is_remote(p) {
        return fs::read(p);
    }
    let mut b = Vec::new();
    File::open(p)?.read_to_end(&mut b)?;
    Ok(b)
}

pub fn read_to_string(p: impl AsRef<Path>) -> io::Result<String> {
    String::from_utf8(read(p)?).map_err(|_| err(io::ErrorKind::InvalidData, "it isn't text"))
}

/// A file open for reading.
pub struct File {
    local: Option<fs::File>,
    base: String,
    path: String,
    pub(crate) len: u64,
    at: u64,
    buf: Vec<u8>,
    /// Where in the file `buf` begins.
    from: u64,
    /// How much to ask for next: more while it is read from start to end.
    ask: usize,
    modified: Option<SystemTime>,
}

const LEAST: usize = 64 << 10;
const MOST: usize = 4 << 20;

impl File {
    pub fn open(p: impl AsRef<Path>) -> io::Result<File> {
        let p = p.as_ref();
        let mut f = File {
            local: None,
            base: String::new(),
            path: String::new(),
            len: 0,
            at: 0,
            buf: Vec::new(),
            from: 0,
            ask: LEAST,
            modified: None,
        };
        if is_remote(p) {
            (f.base, f.path) = whole(p)?;
            let s = pool::on(&f.base, Lane::Names, true, |w| w.stat(&f.path))?;
            if s.dir {
                return Err(io::ErrorKind::IsADirectory.into());
            }
            // Its length is that of the link, so a copy would be cut short.
            if s.link {
                return Err(err(io::ErrorKind::Unsupported, "It is a link on the server, not a file"));
            }
            f.len = s.len;
            f.modified = s.modified;
        } else {
            let l = fs::File::open(p)?;
            f.len = l.metadata()?.len();
            f.local = Some(l);
        }
        Ok(f)
    }

    pub fn metadata(&self) -> io::Result<Metadata> {
        match &self.local {
            Some(l) => l.metadata().map(Into::into),
            None => Ok(Stat { len: self.len, modified: self.modified, ..Stat::default() }.into()),
        }
    }
}

impl Drop for File {
    /// An open file can't be renamed or removed by others on many servers.
    fn drop(&mut self) {
        if self.local.is_none() && !self.buf.is_empty() {
            pool::release(&self.base, &self.path);
        }
    }
}

impl Read for File {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if let Some(l) = &mut self.local {
            return l.read(out);
        }
        if out.is_empty() || self.at >= self.len {
            return Ok(0);
        }
        let end = self.from + self.buf.len() as u64;
        if !(self.from..end).contains(&self.at) {
            self.ask = if self.at == end && !self.buf.is_empty() { (self.ask * 2).min(MOST) } else { LEAST };
            let want = self.ask.max(out.len().min(MOST)).min(usize::try_from(self.len - self.at).unwrap_or(MOST));
            let (at, path) = (self.at, &self.path);
            self.buf = pool::on(&self.base, pool::reader(path), true, |w| w.read_at(path, at, want))?;
            self.from = at;
            if self.buf.is_empty() {
                return Err(err(io::ErrorKind::UnexpectedEof, "The file ended early: it may have changed meanwhile"));
            }
        }
        let i = (self.at - self.from) as usize;
        let n = out.len().min(self.buf.len() - i);
        out[..n].copy_from_slice(&self.buf[i..i + n]);
        self.at += n as u64;
        Ok(n)
    }
}

impl Seek for File {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        if let Some(l) = &mut self.local {
            return l.seek(to);
        }
        let new = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(d) => self.len.checked_add_signed(d),
            SeekFrom::Current(d) => self.at.checked_add_signed(d),
        };
        self.at = new.ok_or_else(|| err(io::ErrorKind::InvalidInput, "a place before the start"))?;
        Ok(self.at)
    }
}
