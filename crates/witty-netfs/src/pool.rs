//! Keeps connections open, opens them again when they drop, and asks again where that is safe.

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::{Scheme, Site, Wire, err, split};

/// Work of different kinds has connections of its own, so that a video being played doesn't hold up a rename.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Lane {
    Names,
    Read(u8),
    Write,
}

const READERS: u8 = 3;

#[derive(Default)]
struct Slot {
    wire: Option<Box<dyn Wire>>,
    /// A server that is away isn't asked ten thousand times.
    failed: Option<(Instant, io::ErrorKind, String)>,
    used: Option<Instant>,
}

/// Servers hang up on a quiet connection, often after a few minutes.
const QUIET: Duration = Duration::from_secs(10);

type Slots = HashMap<(String, Lane), Arc<Mutex<Slot>>>;

static SITES: Mutex<Vec<Site>> = Mutex::new(Vec::new());
static SLOTS: Mutex<Option<Slots>> = Mutex::new(None);

pub(crate) fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The servers that can be reached, with their passwords. Connections to a changed one are closed.
pub fn set_sites(new: Vec<Site>) {
    let old = std::mem::replace(&mut *hold(&SITES), new.clone());
    for o in old.iter().filter(|o| !new.contains(o)) {
        disconnect(&o.base());
    }
    if let Some(s) = hold(&SLOTS).as_mut() {
        s.retain(|_, v| v.try_lock().map_or(true, |v| v.failed.is_none()));
    }
}

/// Closes the connections to a server, by [`Site::base`].
pub fn disconnect(base: &str) {
    if let Some(s) = hold(&SLOTS).as_mut() {
        s.retain(|(b, _), _| b != base);
    }
    crate::disk::forget_all();
}

/// Signs in and lists the folder to begin in. For SFTP, an error that begins with [`UNKNOWN_KEY`] carries the server's
/// key, for a person to say yes to.
pub fn test(site: &Site) -> io::Result<usize> {
    let (_, p) = split(&site.root()).ok_or_else(|| err(io::ErrorKind::InvalidInput, "That address can't be read"))?;
    open(site)?.list(&p).map(|l| l.len())
}

/// See [`test`].
pub const UNKNOWN_KEY: &str = "New server key: ";

fn open(s: &Site) -> io::Result<Box<dyn Wire>> {
    if s.host.trim().is_empty() {
        return Err(err(io::ErrorKind::InvalidInput, "The server's name or address is missing"));
    }
    Ok(match s.scheme {
        Scheme::Smb => Box::new(crate::smb::Smb::open(s)?),
        Scheme::Nfs => Box::new(crate::nfs::Nfs::open(s)?),
        Scheme::Sftp => Box::new(crate::sftp::Sftp::open(s)?),
        Scheme::Ftp | Scheme::Ftps => Box::new(crate::ftp::Ftp::open(s)?),
        Scheme::Dav | Scheme::Davs => Box::new(crate::webdav::Dav::open(s)?),
    })
}

fn slot(base: &str, lane: Lane) -> Arc<Mutex<Slot>> {
    hold(&SLOTS).get_or_insert_default().entry((base.to_owned(), lane)).or_default().clone()
}

pub(crate) fn lost(e: &io::Error) -> bool {
    use io::ErrorKind as K;
    matches!(
        e.kind(),
        K::ConnectionReset
            | K::ConnectionAborted
            | K::BrokenPipe
            | K::NotConnected
            | K::UnexpectedEof
            | K::TimedOut
            | K::ConnectionRefused
            | K::HostUnreachable
            | K::NetworkUnreachable
    )
}

pub(crate) fn whole(p: &Path) -> io::Result<(String, String)> {
    split(p).ok_or_else(|| err(io::ErrorKind::InvalidInput, "That address can't be read"))
}

/// Does something on a server. After a dropped connection, `again` says whether to do it once more.
pub(crate) fn on<T>(
    base: &str,
    lane: Lane,
    again: bool,
    mut f: impl FnMut(&mut dyn Wire) -> io::Result<T>,
) -> io::Result<T> {
    let slot = slot(base, lane);
    let mut s = hold(&slot);
    if !again
        && s.used.is_none_or(|t| t.elapsed() > QUIET)
        && let Some(w) = s.wire.as_mut()
        && !w.alive()
    {
        s.wire = None;
    }
    s.used = Some(Instant::now());
    for round in 0.. {
        if s.wire.is_none() {
            if let Some((when, kind, why)) = &s.failed
                && when.elapsed() < Duration::from_secs(6)
            {
                return Err(err(*kind, why.clone()));
            }
            let site = hold(&SITES).iter().find(|x| x.base() == base).cloned();
            let site = site.ok_or_else(|| {
                err(io::ErrorKind::NotConnected, format!("{base} isn't one of your servers. Add it under Network"))
            })?;
            match open(&site) {
                Ok(w) => {
                    s.wire = Some(w);
                    s.failed = None;
                }
                Err(e) => {
                    s.failed = Some((Instant::now(), e.kind(), e.to_string()));
                    return Err(e);
                }
            }
        }
        let Some(w) = s.wire.as_mut() else { break };
        match f(w.as_mut()) {
            Err(e) if lost(&e) => {
                s.wire = None;
                if !again || round > 0 {
                    return Err(e);
                }
            }
            r => return r,
        }
    }
    Err(io::ErrorKind::NotConnected.into())
}

pub(crate) fn reader(p: &str) -> Lane {
    Lane::Read(p.bytes().fold(0u8, |h, b| h.wrapping_mul(31).wrapping_add(b)) % READERS)
}

/// Closes a file that a preview or a check may still have open, so that it can be renamed.
pub(crate) fn release(base: &str, p: &str) {
    // All of them: if it is a folder, what is open lies somewhere within.
    for lane in (0..READERS).map(Lane::Read) {
        let have = hold(&SLOTS).as_ref().and_then(|s| s.get(&(base.to_owned(), lane)).cloned());
        if let Some(s) = have
            && let Some(w) = hold(&s).wire.as_mut()
        {
            w.release(p);
        }
    }
}
