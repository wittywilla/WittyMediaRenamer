//! Files on SMB, NFS, SFTP, FTP(S) and WebDAV without mounting them, behind the same calls as `std::fs`.
//!
//! A path such as `smb://me@nas/Videos/Film.mkv` is an ordinary [`std::path::PathBuf`]. [`disk`] sends it to its server
//! and everything else to the computer's own disks. A password is never part of a path: [`set_sites`] holds it.

pub mod disk;
mod ftp;
mod nfs;
mod pool;
pub mod serve;
mod sftp;
mod smb;
mod webdav;

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

pub use pool::{UNKNOWN_KEY, disconnect, set_sites, test};

/// How long one question to a server may take.
pub(crate) const PATIENCE: Duration = Duration::from_secs(45);
pub(crate) const CONNECT: Duration = Duration::from_secs(12);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scheme {
    #[default]
    Smb,
    Nfs,
    Sftp,
    Ftp,
    Ftps,
    Dav,
    Davs,
}

impl Scheme {
    pub const ALL: [Scheme; 7] =
        [Scheme::Smb, Scheme::Nfs, Scheme::Sftp, Scheme::Ftps, Scheme::Ftp, Scheme::Davs, Scheme::Dav];

    pub fn key(self) -> &'static str {
        match self {
            Scheme::Smb => "smb",
            Scheme::Nfs => "nfs",
            Scheme::Sftp => "sftp",
            Scheme::Ftp => "ftp",
            Scheme::Ftps => "ftps",
            Scheme::Dav => "dav",
            Scheme::Davs => "davs",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Scheme::Smb => "SMB (Windows share, most NAS)",
            Scheme::Nfs => "NFS (version 3)",
            Scheme::Sftp => "SFTP (over SSH)",
            Scheme::Ftp => "FTP (not encrypted)",
            Scheme::Ftps => "FTP with TLS",
            Scheme::Dav => "WebDAV (not encrypted)",
            Scheme::Davs => "WebDAV over HTTPS",
        }
    }

    pub fn port(self) -> u16 {
        match self {
            Scheme::Smb => 445,
            Scheme::Nfs => 111,
            Scheme::Sftp => 22,
            Scheme::Ftp | Scheme::Ftps => 21,
            Scheme::Dav => 80,
            Scheme::Davs => 443,
        }
    }

    /// Names and the password travel readable by others on the way.
    pub fn is_open(self) -> bool {
        matches!(self, Scheme::Ftp | Scheme::Dav | Scheme::Nfs)
    }

    fn of(s: &str) -> Option<Scheme> {
        Self::ALL.into_iter().find(|k| k.key() == s)
    }
}

/// A server someone added.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Site {
    pub name: String,
    pub scheme: Scheme,
    pub host: String,
    /// 0 for the usual one.
    pub port: u16,
    pub user: String,
    pub password: String,
    /// SMB only, and rarely needed.
    pub domain: String,
    /// The folder to begin in. For SMB its first part is the share, for NFS it begins with the export.
    pub path: String,
    /// SFTP: a private key to sign in with. The password then opens the key.
    pub key_file: String,
    /// SFTP: the server's key a person has said yes to.
    pub host_key: String,
    /// TLS: take a certificate nobody vouches for, as many a NAS has.
    pub any_certificate: bool,
    /// NFS: who to be.
    pub uid: u32,
    pub gid: u32,
}

impl Site {
    pub(crate) fn port(&self) -> u16 {
        if self.port == 0 { self.scheme.port() } else { self.port }
    }

    /// `smb://me@nas`, which is how paths there begin.
    pub fn base(&self) -> String {
        let mut s = format!("{}://", self.scheme.key());
        if !self.user.is_empty() {
            for b in self.user.bytes() {
                match b {
                    b'@' | b'/' | b'\\' | b':' | b'%' => s.push_str(&format!("%{b:02X}")),
                    _ => s.push(b as char),
                }
            }
            s.push('@');
        }
        let host = self.host.trim();
        s.push_str(&if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host.to_owned() });
        if self.port != 0 && self.port != self.scheme.port() {
            s.push_str(&format!(":{}", self.port));
        }
        s
    }

    pub fn root(&self) -> PathBuf {
        let p = self.path.trim().replace('\\', "/");
        let p = p.trim_matches('/');
        PathBuf::from(if p.is_empty() { self.base() } else { format!("{}/{p}", self.base()) })
    }
}

/// Whether a path is on a server.
pub fn is_remote(p: &Path) -> bool {
    scheme_of(p).is_some()
}

pub fn scheme_of(p: &Path) -> Option<Scheme> {
    let b = p.as_os_str().as_encoded_bytes();
    let i = b.iter().take(5).position(|c| *c == b':')?;
    // "C:" is a drive.
    if i < 2 || !matches!(b.get(i + 1), Some(b'/' | b'\\')) {
        return None;
    }
    Scheme::of(std::str::from_utf8(&b[..i]).ok()?)
}

/// The server's part of a path, and the path on it, which begins with `/` and has none at its end.
pub(crate) fn split(p: &Path) -> Option<(String, String)> {
    let scheme = scheme_of(p)?;
    let s = p.to_str()?;
    #[cfg(windows)]
    let s = &s.replace('\\', "/");
    let rest = s[scheme.key().len() + 1..].trim_start_matches('/');
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let path: Vec<&str> = path.split('/').filter(|x| !x.is_empty() && *x != ".").collect();
    if host.is_empty() || path.contains(&"..") {
        return None;
    }
    Some((format!("{}://{host}", scheme.key()), format!("/{}", path.join("/"))))
}

pub(crate) fn parent(p: &str) -> &str {
    match p.rfind('/') {
        Some(0) | None => "/",
        Some(i) => &p[..i],
    }
}

pub(crate) fn name(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

/// Whether `p` is `dir` or somewhere in it.
pub(crate) fn within(p: &str, dir: &str) -> bool {
    p.strip_prefix(dir).is_some_and(|r| dir == "/" || r.is_empty() || r.starts_with('/'))
}

/// Same but for capitals: on many servers that is the same file.
pub(crate) fn only_case(a: &str, b: &str) -> bool {
    a != b && a.to_lowercase() == b.to_lowercase()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Stat {
    pub dir: bool,
    pub link: bool,
    pub len: u64,
    pub modified: Option<SystemTime>,
}

/// What each protocol can do. Paths begin with `/`.
pub(crate) trait Wire: Send {
    fn list(&mut self, dir: &str) -> io::Result<Vec<(String, Stat)>>;
    fn stat(&mut self, p: &str) -> io::Result<Stat>;
    fn mkdir(&mut self, p: &str) -> io::Result<()>;
    fn remove_file(&mut self, p: &str) -> io::Result<()>;
    fn remove_dir(&mut self, p: &str) -> io::Result<()>;
    /// Without `replace`, a file that is there is an `AlreadyExists` and is left alone.
    fn rename(&mut self, from: &str, to: &str, replace: bool) -> io::Result<()>;
    /// May give less than asked for; nothing at the end.
    fn read_at(&mut self, p: &str, at: u64, len: usize) -> io::Result<Vec<u8>>;
    /// Makes a new file, never over another.
    fn put(&mut self, p: &str, from: &mut dyn Read, len: Option<u64>) -> io::Result<u64>;
    /// Lets go of a file it still has open.
    fn release(&mut self, _p: &str) {}
    /// Asked after a pause, before something that can't simply be asked twice.
    fn alive(&mut self) -> bool {
        true
    }
}

/// Whether a folder has exactly this name in it. On a server that ignores capitals, asking for a file isn't enough.
pub(crate) fn listed(w: &mut dyn Wire, p: &str) -> io::Result<bool> {
    let n = name(p);
    Ok(w.list(parent(p))?.iter().any(|(x, _)| x == n))
}

/// A name nothing has, beside `p`.
pub(crate) fn beside(p: &str) -> String {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let t = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis();
    format!("{}/renaming-{t}-{}-{n}.tmp", parent(p).trim_end_matches('/'), std::process::id())
}

/// Renames over a file where the server won't: the old one steps aside, and comes back if that fails.
pub(crate) fn step_aside<W: Wire>(
    w: &mut W,
    from: &str,
    to: &str,
    ren: impl Fn(&mut W, &str, &str) -> io::Result<()>,
) -> io::Result<()> {
    let old = beside(to);
    ren(w, to, &old)?;
    let Err(e) = ren(w, from, to) else {
        // The new one is in place. An old one left over is no reason to say it isn't.
        let _ = w.remove_file(&old);
        return Ok(());
    };
    match ren(w, &old, to) {
        Ok(()) => Err(e),
        Err(_) => Err(err(e.kind(), format!("{e}. The file that was there is now called {}", name(&old)))),
    }
}

/// A moment in UTC.
pub(crate) fn utc(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64) -> Option<SystemTime> {
    if !(1601..=9999).contains(&y) || !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 60 {
        return None;
    }
    // Years that begin in March have their odd day at the end.
    let (y, m) = if mo > 2 { (y, mo - 3) } else { (y - 1, mo + 9) };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + d - 1 - 719_468;
    let t = days * 86_400 + h * 3600 + mi * 60 + s;
    let gap = Duration::from_secs(t.unsigned_abs());
    if t < 0 { SystemTime::UNIX_EPOCH.checked_sub(gap) } else { SystemTime::UNIX_EPOCH.checked_add(gap) }
}

pub(crate) fn exists() -> io::Error {
    io::ErrorKind::AlreadyExists.into()
}

/// The most a server may send as the list of one folder. Enough for some hundred thousand files.
pub(crate) const LONGEST_LIST: u64 = 64 << 20;

pub(crate) fn too_long() -> io::Error {
    err(io::ErrorKind::FileTooLarge, "The server's list of files is too long, or has no end")
}

/// What is shown may be a server's words, so nothing in it may steer a terminal or turn the text around.
pub(crate) fn err(kind: io::ErrorKind, s: impl Into<String>) -> io::Error {
    let mut s = s.into();
    s.retain(|c| {
        !c.is_control() && !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    });
    io::Error::new(kind, s)
}

/// A server's own words, cut to a length that can be read.
pub(crate) fn said(s: &str) -> String {
    let mut c = s.trim().chars();
    let mut out: String = c.by_ref().take(300).collect();
    if c.next().is_some() {
        out.push('…');
    }
    out
}

/// Runs a network question to its end, within [`PATIENCE`].
pub(crate) fn wait<T, E>(f: impl Future<Output = Result<T, E>>, or: impl FnOnce(E) -> io::Error) -> io::Result<T> {
    static RT: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    let rt = match RT.get() {
        Some(r) => r,
        None => {
            let made = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("network")
                .enable_all()
                .build()?;
            RT.get_or_init(|| made)
        }
    };
    match rt.block_on(async { tokio::time::timeout(PATIENCE, f).await }) {
        Ok(r) => r.map_err(or),
        Err(_) => Err(err(io::ErrorKind::TimedOut, "The server stopped answering")),
    }
}

/// The most names one folder may have. A server that never stops listing would otherwise fill the memory.
const NAMES: usize = 1_000_000;

/// Counts a listed name, a very long one as several, and gives up when there are too many.
pub(crate) fn count(seen: &mut usize, name: usize) -> io::Result<()> {
    *seen += 1 + name / 256;
    if *seen > NAMES {
        return Err(err(io::ErrorKind::Other, "The server's list of this folder is too long to be real"));
    }
    Ok(())
}

/// Fills a buffer as far as there is something to fill it with.
pub(crate) fn fill(from: &mut dyn Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match from.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

/// How TLS servers are checked.
pub(crate) fn tls(any: bool) -> std::sync::Arc<rustls::ClientConfig> {
    // The newer one needs a C compiler and CMake on every system it is built for.
    #[allow(deprecated)]
    let ring = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let b = rustls::ClientConfig::builder_with_provider(ring.clone())
        .with_safe_default_protocol_versions()
        .expect("ring speaks TLS 1.2 and 1.3");
    let c = if any {
        b.dangerous().with_custom_certificate_verifier(std::sync::Arc::new(Any(ring))).with_no_client_auth()
    } else {
        let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        b.with_root_certificates(roots).with_no_client_auth()
    };
    std::sync::Arc::new(c)
}

/// Only for a server someone chose to trust without a certificate authority. Encrypted, but not proven to be it.
#[derive(Debug)]
struct Any(std::sync::Arc<rustls::crypto::CryptoProvider>);

impl rustls::client::danger::ServerCertVerifier for Any {
    fn verify_server_cert(
        &self,
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &[rustls::pki_types::CertificateDer<'_>],
        _: &rustls::pki_types::ServerName<'_>,
        _: &[u8],
        _: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &rustls::pki_types::CertificateDer<'_>,
        d: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &rustls::pki_types::CertificateDer<'_>,
        d: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(m, c, d, &self.0.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        let s = Site { host: "nas".into(), user: "me@home".into(), path: "\\Videos\\TV".into(), ..Site::default() };
        assert_eq!(s.root(), Path::new("smb://me%40home@nas/Videos/TV"));
        let f = s.root().join("Film: B.mkv");
        assert_eq!(split(&f), Some(("smb://me%40home@nas".into(), "/Videos/TV/Film: B.mkv".into())));
        assert_eq!(split(f.parent().unwrap()).unwrap().1, "/Videos/TV");
        assert_eq!(split(Path::new("sftp://nas:2222")), Some(("sftp://nas:2222".into(), "/".into())));
        for local in ["/home/smb:/x", "C:\\Videos", "C:/Videos", "smb", "smb:x", "Film: 2.mkv", "ftp.mkv"] {
            assert!(!is_remote(Path::new(local)), "{local}");
        }
        assert_eq!(split(Path::new("smb://nas/a/../../b")), None);
    }

    #[test]
    fn words() {
        let e = err(io::ErrorKind::Other, "a\x1b]0;x\x07\u{202e}b\r\n\u{9b}2J日本 é");
        assert_eq!(e.to_string(), "a]0;xb2J日本 é");
        assert_eq!(said(&"é".repeat(301)).chars().count(), 301);
        assert_eq!(said(" short\r\n"), "short");
    }

    #[test]
    fn folders() {
        assert!(within("/a/b", "/a") && within("/a", "/a") && within("/a", "/"));
        assert!(!within("/ab", "/a") && !within("/a", "/a/b"));
    }

    #[test]
    fn times() {
        let at = |t: SystemTime| t.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
        assert_eq!(at(utc(1970, 1, 1, 0, 0, 0).unwrap()), 0);
        assert_eq!(at(utc(1994, 11, 6, 8, 49, 37).unwrap()), 784_111_777);
        assert_eq!(at(utc(2000, 2, 29, 12, 0, 0).unwrap()), 951_825_600);
        assert_eq!(utc(2000, 13, 1, 0, 0, 0), None);
    }
}
