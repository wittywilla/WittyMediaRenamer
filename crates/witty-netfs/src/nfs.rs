//! NFS version 3, over TCP.

use std::collections::HashMap;
use std::io::{self, Read};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::atomic::{AtomicU16, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use nfs3_client::nfs3_types::mount::{dirpath, mountres3_ok, mountstat3};
use nfs3_client::nfs3_types::nfs3::*;
use nfs3_client::nfs3_types::portmap::IPPROTO_TCP;
use nfs3_client::nfs3_types::rpc::{auth_unix, opaque_auth};
use nfs3_client::nfs3_types::xdr_codec::Opaque;
use nfs3_client::nfs3_types::{mount, nfs3};
use nfs3_client::tokio::TokioIo;
use nfs3_client::{MountClient, MountError, Nfs3Client, PortmapError, PortmapperClient, RpcError};
use tokio::net::{TcpSocket, TcpStream};

use crate::pool::lost;
use crate::{CONNECT, Site, Stat, Wire, count, err, exists, fill, name, only_case, parent, wait};

type Io = TokioIo<TcpStream>;
type Found = (nfs_fh3, fattr3);

/// How long a folder's handle is trusted: someone else may have moved the folder.
const FRESH: Duration = Duration::from_secs(3);
/// How much is written before the server has to put it on its disk. All at the end could take longer than we wait.
const PORTION: u64 = 64 << 20;

/// Counts what other connections here did, so that none keeps a handle to a folder or file that has moved.
static FOLDERS: AtomicU64 = AtomicU64::new(0);
static FILES: AtomicU64 = AtomicU64::new(0);

/// Where a server listens.
#[derive(Clone, Copy)]
struct Ports {
    ip: IpAddr,
    mount: u16,
    nfs: u16,
}

struct Export {
    root: nfs_fh3,
    read: u32,
    write: u32,
    page: u32,
    /// Whether files can have a second name. Yes until the server says no.
    links: bool,
}

pub struct Nfs {
    site: Site,
    nfs: Nfs3Client<Io>,
    ports: Ports,
    /// It comes from a port below 1024.
    low: bool,
    /// As the server spells them, by how they are written here.
    exports: Vec<(String, String)>,
    mounted: HashMap<String, Export>,
    dirs: HashMap<String, (nfs_fh3, Instant)>,
    folders: u64,
    /// The file last read from.
    open: Option<(String, nfs_fh3, Instant, u64)>,
}

fn why(s: nfsstat3) -> io::Error {
    use io::ErrorKind as I;
    use nfsstat3::*;
    let (k, s) = match s {
        NFS3ERR_NOENT => return I::NotFound.into(),
        NFS3ERR_EXIST => return I::AlreadyExists.into(),
        NFS3ERR_XDEV => return I::CrossesDevices.into(),
        NFS3ERR_NOTDIR => return I::NotADirectory.into(),
        NFS3ERR_ISDIR => return I::IsADirectory.into(),
        NFS3ERR_NOTEMPTY => return I::DirectoryNotEmpty.into(),
        NFS3ERR_PERM | NFS3ERR_ACCES => (I::PermissionDenied, "The server says this user number may not do that"),
        NFS3ERR_ROFS => (I::ReadOnlyFilesystem, "The server lets this folder be read only"),
        NFS3ERR_NOSPC => (I::StorageFull, "The server's disk is full"),
        NFS3ERR_DQUOT => (I::QuotaExceeded, "This user's space on the server is used up"),
        NFS3ERR_FBIG => (I::FileTooLarge, "The file is too large for the server's disk"),
        NFS3ERR_NAMETOOLONG => (I::InvalidFilename, "The name is too long for the server"),
        NFS3ERR_INVAL => (I::InvalidInput, "The server doesn't accept that, perhaps because of the name"),
        NFS3ERR_MLINK => (I::TooManyLinks, "The file has too many names already"),
        NFS3ERR_STALE | NFS3ERR_BADHANDLE => {
            (I::StaleNetworkFileHandle, "The file or folder was moved or removed on the server meanwhile")
        }
        NFS3ERR_NOTSUPP => (I::Unsupported, "The server can't do that"),
        NFS3ERR_JUKEBOX => (I::ResourceBusy, "The server is still fetching this file. Try again in a while"),
        NFS3ERR_BAD_COOKIE => (I::ResourceBusy, "The folder kept changing while it was read"),
        NFS3ERR_IO | NFS3ERR_NXIO | NFS3ERR_NODEV => (I::Other, "The server has trouble with its disk"),
        s => return err(I::Other, format!("The server refused ({s})")),
    };
    err(k, s)
}

fn rpc(e: RpcError) -> io::Error {
    use io::ErrorKind as I;
    match e {
        RpcError::Io(e) if lost(&e) => err(e.kind(), format!("The connection was lost ({e})")),
        RpcError::Auth(_) => err(I::PermissionDenied, "The server doesn't accept this user number"),
        RpcError::ProcUnavail => err(I::Unsupported, "The server can't do that"),
        RpcError::ProgUnavail | RpcError::ProgMismatch { .. } => {
            err(I::Unsupported, "The server doesn't offer NFS version 3")
        }
        RpcError::XdrEncode(_) | RpcError::WrongLength => err(I::InvalidInput, "The server can't be asked that"),
        RpcError::GarbageArgs | RpcError::SystemErr | RpcError::RpcMismatch { .. } => {
            err(I::Other, format!("The server refused ({e})"))
        }
        // The library has hung up after any of the others.
        e => err(I::ConnectionReset, format!("The connection was lost ({e})")),
    }
}

/// The server turned this computer away.
fn refused(low: bool) -> io::Error {
    let s = if low {
        "The server doesn't let this computer or user number in. Add this computer's address to the folder's NFS \
         permissions on the server"
    } else {
        "The server doesn't let this computer in. Most likely it only accepts ports below 1024, which this system keeps \
         for administrators: allow other ports on the server (\"insecure\" in /etc/exports, or \"Allow connections from \
         non-privileged ports\" on a NAS). Otherwise add this computer's address to the folder's NFS permissions"
    };
    err(io::ErrorKind::PermissionDenied, s)
}

fn stat(a: &fattr3) -> Stat {
    Stat {
        dir: a.type_ == ftype3::NF3DIR,
        link: a.type_ == ftype3::NF3LNK,
        len: a.size,
        modified: Some((&a.mtime).into()),
    }
}

fn folder() -> Stat {
    Stat { dir: true, ..Stat::default() }
}

fn same(a: &fattr3, b: &fattr3) -> bool {
    (a.fsid, a.fileid) == (b.fsid, b.fileid)
}

fn at<'a>(dir: &nfs_fh3, name: &'a str) -> diropargs3<'a> {
    diropargs3 { dir: dir.clone(), name: name.as_bytes().into() }
}

fn under(p: &str, dir: &str) -> bool {
    dir == "/" || p.strip_prefix(dir).is_some_and(|r| r.is_empty() || r.starts_with('/'))
}

/// `/` before it and none at its end, as paths here are.
fn tidy(p: &str) -> String {
    let parts: Vec<&str> = p.split(['/', '\\']).filter(|x| !x.is_empty() && *x != ".").collect();
    format!("/{}", parts.join("/"))
}

fn mode(m: u32) -> sattr3 {
    sattr3 { mode: Nfs3Option::Some(m), ..sattr3::default() }
}

/// Connects from a port below 1024 where the system allows it: many servers insist. Says whether it did.
async fn reach(ip: IpAddr, port: u16) -> io::Result<(Io, bool)> {
    static NEXT: AtomicU16 = AtomicU16::new(0);
    // From 665, as Linux does: well-known services are below.
    const FIRST: u16 = 665;
    const COUNT: u16 = 1024 - FIRST;
    let to = SocketAddr::new(ip, port);
    let _ = NEXT.compare_exchange(0, std::process::id() as u16 | 1, Ordering::Relaxed, Ordering::Relaxed);
    let done = |s: TcpStream, low| s.set_nodelay(true).map(|()| (TokioIo::new(s), low));
    for _ in 0..COUNT {
        let (s, any) = match ip {
            IpAddr::V4(_) => (TcpSocket::new_v4()?, IpAddr::V4(Ipv4Addr::UNSPECIFIED)),
            IpAddr::V6(_) => (TcpSocket::new_v6()?, IpAddr::V6(Ipv6Addr::UNSPECIFIED)),
        };
        let from = FIRST + NEXT.fetch_add(1, Ordering::Relaxed) % COUNT;
        match s.bind(SocketAddr::new(any, from)) {
            Err(e) if e.kind() == io::ErrorKind::AddrInUse => continue,
            Err(_) => break,
            Ok(()) => {}
        }
        match tokio::time::timeout(CONNECT / 2, s.connect(to)).await {
            Ok(Ok(s)) => return done(s, true),
            Ok(Err(e)) if matches!(e.kind(), io::ErrorKind::AddrInUse | io::ErrorKind::AddrNotAvailable) => {}
            Ok(Err(e)) if e.kind() == io::ErrorKind::ConnectionRefused => return Err(e),
            _ => break,
        }
    }
    match tokio::time::timeout(CONNECT / 2, TcpStream::connect(to)).await {
        Ok(s) => done(s?, false),
        Err(_) => Err(io::ErrorKind::TimedOut.into()),
    }
}

/// Asks the server's port mapper. Where `port` is NFS itself, mounting may be elsewhere.
async fn ports(ip: IpAddr, port: u16) -> Result<Ports, PortmapError> {
    let ask = async |port| -> Result<Ports, PortmapError> {
        let (io, _) = reach(ip, port).await.map_err(RpcError::Io)?;
        let mut p = PortmapperClient::new(io);
        let mount = p.getport(mount::PROGRAM, mount::VERSION, IPPROTO_TCP).await?;
        let nfs = p.getport(nfs3::PROGRAM, nfs3::VERSION, IPPROTO_TCP).await?;
        Ok(Ports { ip, mount, nfs })
    };
    match ask(port).await {
        Err(PortmapError::Rpc(RpcError::ProgUnavail)) => {
            let usual = ask(crate::Scheme::Nfs.port()).await.map_or(port, |p| p.mount);
            Ok(Ports { ip, mount: usual, nfs: port })
        }
        r => r,
    }
}

fn away(e: impl std::fmt::Display) -> io::Error {
    err(io::ErrorKind::NotConnected, format!("The server can't be reached ({e})"))
}

fn auth(s: &Site) -> io::Result<opaque_auth<'static>> {
    auth_unix::new(0, b"witty-netfs", s.uid, s.gid, vec![s.gid])
        .and_then(|a| opaque_auth::auth_unix(&a))
        .map_err(|e| err(io::ErrorKind::InvalidInput, e.to_string()))
}

/// One question to the server. A file it has to fetch from slow storage first is asked for again.
macro_rules! ask {
    ($me:ident.$what:ident($args:expr)) => {{
        let args = $args;
        let mut tries = 0;
        loop {
            match wait($me.nfs.$what(&args), rpc) {
                Ok(Nfs3Result::Ok(v)) => break Ok(v),
                Ok(Nfs3Result::Err((nfsstat3::NFS3ERR_JUKEBOX, _))) if tries < 6 => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(250 * tries));
                }
                Ok(Nfs3Result::Err((s, _))) => break Err(why(s)),
                Err(e) => break Err(e),
            }
        }
    }};
}

impl Nfs {
    pub fn open(s: &Site) -> io::Result<Nfs> {
        let host = s.host.trim().trim_matches(['[', ']']).to_owned();
        let port = s.port();
        let ports = wait(
            async {
                let all = tokio::net::lookup_host((host, port)).await.map_err(|e| PortmapError::Rpc(e.into()))?;
                let mut last = Err(PortmapError::ProgramUnavailable);
                for a in all {
                    last = ports(a.ip(), port).await;
                    if last.is_ok() {
                        break;
                    }
                }
                last
            },
            |e| match e {
                PortmapError::ProgramUnavailable => err(
                    io::ErrorKind::Unsupported,
                    "The server doesn't offer NFS version 3. It may have to be switched on there",
                ),
                e => away(e),
            },
        )?;
        let (io, low) = wait(reach(ports.ip, ports.nfs), away)?;
        let mut n = Nfs {
            nfs: Nfs3Client::new_with_auth(io, auth(s)?, opaque_auth::default()),
            site: s.clone(),
            ports,
            low,
            exports: Vec::new(),
            mounted: HashMap::new(),
            dirs: HashMap::new(),
            folders: FOLDERS.load(Ordering::SeqCst),
            open: None,
        };
        n.look_for_exports()?;
        Ok(n)
    }

    fn mounter(&self) -> io::Result<(MountClient<Io>, bool)> {
        let (io, low) = wait(reach(self.ports.ip, self.ports.mount), away)?;
        Ok((MountClient::new_with_auth(io, auth(&self.site)?, opaque_auth::default()), low))
    }

    fn look_for_exports(&mut self) -> io::Result<()> {
        let (mut m, _) = self.mounter()?;
        let mut all: Vec<(String, String)> = match wait(m.export(), rpc) {
            Ok(l) => l
                .into_inner()
                .into_iter()
                .filter_map(|e| std::str::from_utf8(&e.ex_dir.0).ok().map(|s| (tidy(s), s.to_owned())))
                .collect(),
            Err(e) if lost(&e) => return Err(e),
            // Some servers keep the list to themselves.
            Err(_) => Vec::new(),
        };
        let own = tidy(&self.site.path);
        let known = |(e, _): &(String, String)| under(&own, e) || under(e, &own);
        if own != "/" && !all.iter().any(known) {
            all.push((own.clone(), own));
        }
        all.sort();
        all.dedup_by(|a, b| a.0 == b.0);
        self.exports = all;
        Ok(())
    }

    /// The export a path is on: the longest, as one may lie within another.
    fn export(&self, p: &str) -> Option<String> {
        let on = self.exports.iter().filter(|(e, _)| under(p, e)).max_by_key(|(e, _)| e.len());
        on.map(|(e, _)| e.clone())
    }

    /// The names a folder has only because exports lie below it. None for a real one.
    fn above(&self, p: &str) -> Option<Vec<String>> {
        if self.export(p).is_some() {
            return None;
        }
        let below = self.exports.iter().filter(|(e, _)| under(e, p));
        let mut names: Vec<String> = below
            .filter_map(|(e, _)| e[p.len()..].trim_start_matches('/').split('/').next())
            .map(str::to_owned)
            .collect();
        names.dedup();
        (p == "/" || !names.is_empty()).then_some(names)
    }

    fn mounted(&mut self, e: &str) -> io::Result<&mut Export> {
        if !self.mounted.contains_key(e) {
            let x = self.mount(e)?;
            self.mounted.insert(e.to_owned(), x);
        }
        self.mounted.get_mut(e).ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    fn mount(&mut self, e: &str) -> io::Result<Export> {
        let raw = self.exports.iter().find(|(x, _)| x == e).map_or(e, |(_, raw)| raw).to_owned();
        let path = dirpath::from_slice(raw.as_bytes())
            .map_err(|_| err(io::ErrorKind::InvalidInput, "The export's path is too long"))?;
        let (mut m, low) = self.mounter()?;
        let ok: mountres3_ok = wait(m.mnt(path), |x| match x {
            MountError::Denied(mountstat3::MNT3ERR_ACCES | mountstat3::MNT3ERR_PERM)
            | MountError::Rpc(RpcError::Auth(_)) => refused(low),
            MountError::Denied(mountstat3::MNT3ERR_NOENT | mountstat3::MNT3ERR_NOTDIR) => {
                err(io::ErrorKind::NotFound, format!("The server has no folder {e} to offer over NFS"))
            }
            MountError::Denied(s) => err(io::ErrorKind::Other, format!("The server didn't open {e} ({s})")),
            MountError::Rpc(x) => rpc(x),
        })?;
        // 0 is nobody in particular, 1 is a user number. Anything else is Kerberos.
        if !ok.auth_flavors.is_empty() && !ok.auth_flavors.iter().any(|f| *f < 2) {
            return Err(err(
                io::ErrorKind::Unsupported,
                "The server wants Kerberos for this folder, which isn't supported",
            ));
        }
        let root = nfs_fh3 { data: ok.fhandle.0.into_owned() };
        let low = self.low;
        let i = ask!(self.fsinfo(FSINFO3args { fsroot: root.clone() }))
            .map_err(|x| if x.kind() == io::ErrorKind::PermissionDenied { refused(low) } else { x })?;
        let size = |most: u32, best: u32| if best == 0 { most } else { best.min(most) }.clamp(4 << 10, 1 << 20);
        Ok(Export {
            root,
            read: size(i.rtmax, i.rtpref),
            write: size(i.wtmax, i.wtpref),
            page: i.dtpref.clamp(32 << 10, 256 << 10),
            links: true,
        })
    }

    fn forget(&mut self) {
        self.dirs.clear();
        self.mounted.clear();
        self.open = None;
    }

    /// Asks once more with new handles if the server no longer knows an old one. Only for what does nothing before that.
    fn fresh<T>(&mut self, mut f: impl FnMut(&mut Self) -> io::Result<T>) -> io::Result<T> {
        match f(self) {
            Err(e) if e.kind() == io::ErrorKind::StaleNetworkFileHandle => {
                self.forget();
                f(self)
            }
            r => r,
        }
    }

    fn look(&mut self, dir: &nfs_fh3, name: &str) -> io::Result<Found> {
        let r = ask!(self.lookup(LOOKUP3args { what: at(dir, name) }))?;
        let a = match r.obj_attributes {
            Nfs3Option::Some(a) => a,
            Nfs3Option::None => self.attributes(&r.object)?,
        };
        Ok((r.object, a))
    }

    fn attributes(&mut self, h: &nfs_fh3) -> io::Result<fattr3> {
        Ok(ask!(self.getattr(GETATTR3args { object: h.clone() }))?.obj_attributes)
    }

    /// A folder's handle.
    fn dir(&mut self, p: &str) -> io::Result<nfs_fh3> {
        let now = FOLDERS.load(Ordering::SeqCst);
        if self.folders != now {
            self.dirs.clear();
            self.folders = now;
        }
        let Some(e) = self.export(p) else {
            return Err(match self.above(p) {
                Some(_) => err(io::ErrorKind::PermissionDenied, "Exports are made and removed on the server itself"),
                None => io::ErrorKind::NotFound.into(),
            });
        };
        if self.dirs.len() > 2000 {
            self.dirs.clear();
        }
        let mut begin = p;
        let mut h = loop {
            if begin == e {
                break self.mounted(&e)?.root.clone();
            }
            if let Some((h, when)) = self.dirs.get(begin)
                && when.elapsed() < FRESH
            {
                break h.clone();
            }
            begin = parent(begin);
        };
        let mut upto = begin.len();
        for part in p[upto..].split('/').filter(|x| !x.is_empty()) {
            let (next, a) = self.look(&h, part)?;
            if a.type_ != ftype3::NF3DIR {
                return Err(io::ErrorKind::NotADirectory.into());
            }
            h = next;
            upto = p.len().min(upto + part.len() + usize::from(!p[..upto].ends_with('/')));
            self.dirs.insert(p[..upto].to_owned(), (h.clone(), Instant::now()));
        }
        Ok(h)
    }

    fn find(&mut self, p: &str) -> io::Result<Found> {
        if self.export(p).as_deref() == Some(p) {
            let h = self.dir(p)?;
            let a = self.attributes(&h)?;
            return Ok((h, a));
        }
        let d = self.dir(parent(p))?;
        self.look(&d, name(p))
    }

    fn maybe(&mut self, p: &str) -> io::Result<Option<fattr3>> {
        match self.find(p) {
            Ok((_, a)) => Ok(Some(a)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The folder something lies in. Not for exports, which can't be changed from here.
    fn inside(&mut self, p: &str) -> io::Result<nfs_fh3> {
        if self.above(p).is_some() || self.export(p).as_deref() == Some(p) {
            return Err(err(io::ErrorKind::PermissionDenied, "Exports are made and removed on the server itself"));
        }
        self.dir(parent(p))
    }

    fn page(&mut self, h: &nfs_fh3, size: u32) -> io::Result<Vec<(String, Stat)>> {
        let (mut out, mut seen) = (Vec::new(), 0);
        let (mut cookie, mut verf) = (0, cookieverf3::default());
        loop {
            let r = ask!(self.readdirplus(READDIRPLUS3args {
                dir: h.clone(),
                cookie,
                cookieverf: verf,
                dircount: size,
                maxcount: size,
            }))?;
            let before = cookie;
            for e in r.reply.entries.into_inner() {
                cookie = e.cookie;
                count(&mut seen, e.name.as_ref().len())?;
                let have = match e.name_attributes {
                    Nfs3Option::Some(a) => Some(a),
                    Nfs3Option::None => None,
                };
                self.entry(h, &e.name, have, &mut out)?;
            }
            if r.reply.eof {
                return Ok(out);
            }
            if cookie == before {
                return Err(err(io::ErrorKind::Other, "The server's list of this folder never ends"));
            }
            verf = r.cookieverf;
        }
    }

    /// For servers that give names only.
    fn names(&mut self, h: &nfs_fh3, size: u32) -> io::Result<Vec<(String, Stat)>> {
        let (mut out, mut seen) = (Vec::new(), 0);
        let (mut cookie, mut verf) = (0, cookieverf3::default());
        loop {
            let r = ask!(self.readdir(READDIR3args { dir: h.clone(), cookie, cookieverf: verf, count: size }))?;
            let before = cookie;
            for e in r.reply.entries.into_inner() {
                cookie = e.cookie;
                count(&mut seen, e.name.as_ref().len())?;
                self.entry(h, &e.name, None, &mut out)?;
            }
            if r.reply.eof {
                return Ok(out);
            }
            if cookie == before {
                return Err(err(io::ErrorKind::Other, "The server's list of this folder never ends"));
            }
            verf = r.cookieverf;
        }
    }

    fn entry(
        &mut self,
        dir: &nfs_fh3,
        name: &filename3<'_>,
        have: Option<fattr3>,
        out: &mut Vec<(String, Stat)>,
    ) -> io::Result<()> {
        // A name that isn't UTF-8 can't be written back as it was, so it isn't offered.
        let Ok(n) = std::str::from_utf8(name.as_ref()) else { return Ok(()) };
        if n == "." || n == ".." {
            return Ok(());
        }
        let a = match have {
            Some(a) => a,
            None => match self.look(dir, n) {
                Ok((_, a)) => a,
                // Gone since, or not ours to look at.
                Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied) => {
                    return Ok(());
                }
                Err(e) => return Err(e),
            },
        };
        // Pipes and devices are nobody's media.
        if matches!(a.type_, ftype3::NF3REG | ftype3::NF3DIR | ftype3::NF3LNK) {
            out.push((n.to_owned(), stat(&a)));
        }
        Ok(())
    }

    fn move_to(&mut self, from: &str, to: &str, replace: bool, on: &str) -> io::Result<()> {
        let a = self.inside(from)?;
        let (h, was) = self.look(&a, name(from))?;
        let b = self.inside(to)?;
        let dir = was.type_ == ftype3::NF3DIR;
        if !replace {
            // RENAME replaces what is there. A second name can only be given where none is, so that comes first, and
            // then the old name goes.
            if !dir && !only_case(from, to) && self.mounted(on)?.links {
                match ask!(self.link(LINK3args { file: h, link: at(&b, name(to)) })) {
                    Ok(_) => return self.drop_old(from, to, &was, 0),
                    Err(e) if lost(&e) => return self.settle(from, to, &was, e, 0),
                    Err(e) => match e.kind() {
                        io::ErrorKind::Unsupported => self.mounted(on)?.links = false,
                        // Some disks and some rights allow a rename but no links. The rename itself will tell.
                        io::ErrorKind::AlreadyExists
                        | io::ErrorKind::PermissionDenied
                        | io::ErrorKind::TooManyLinks
                        | io::ErrorKind::InvalidInput
                        | io::ErrorKind::Other => {}
                        _ => return Err(e),
                    },
                }
            }
            match self.look(&b, name(to)) {
                // Where capitals or accents make no difference, the new name finds the old file.
                Ok((_, t)) if same(&t, &was) && (dir || t.nlink < 2 || only_case(from, to)) => {}
                Ok(_) => return Err(exists()),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        if dir {
            FOLDERS.fetch_add(1, Ordering::SeqCst);
        }
        let r = ask!(self.rename(RENAME3args { from: at(&a, name(from)), to: at(&b, name(to)) })).map(drop);
        if dir {
            FOLDERS.fetch_add(1, Ordering::SeqCst);
        }
        r
    }

    /// Takes the old name away from a file that has its new one.
    fn drop_old(&mut self, from: &str, to: &str, was: &fattr3, round: u8) -> io::Result<()> {
        let r = self.inside(from).and_then(|d| ask!(self.remove(REMOVE3args { object: at(&d, name(from)) })).map(drop));
        match r {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) if lost(&e) || e.kind() == io::ErrorKind::StaleNetworkFileHandle => {
                self.settle(from, to, was, e, round + 1)
            }
            Err(e) => {
                // The old name has to stay, so the new one goes, if both are still the same file.
                if let (Ok(Some(a)), Ok(Some(b))) = (self.maybe(from), self.maybe(to))
                    && same(&a, was)
                    && same(&b, was)
                    && b.nlink > 1
                    && let Ok(d) = self.inside(to)
                {
                    let _ = ask!(self.remove(REMOVE3args { object: at(&d, name(to)) }));
                }
                Err(e)
            }
            Ok(()) => Ok(()),
        }
    }

    /// The connection went between giving the new name and taking the old one. Looks how far it came and goes on.
    fn settle(&mut self, from: &str, to: &str, was: &fattr3, e: io::Error, round: u8) -> io::Result<()> {
        if round > 2 {
            return Err(e);
        }
        let Ok(new) = Nfs::open(&self.site.clone()) else { return Err(e) };
        *self = new;
        let (Ok(old), Ok(new)) = (self.maybe(from), self.maybe(to)) else { return Err(e) };
        match (old, new) {
            (None, Some(n)) if same(&n, was) => Ok(()),
            // One name more than before: ours. Otherwise it was there already.
            (Some(o), Some(n)) if same(&o, was) && same(&n, was) && n.nlink > was.nlink => {
                self.drop_old(from, to, was, round)
            }
            (Some(_), Some(_)) => Err(exists()),
            _ => Err(e),
        }
    }

    fn create(&mut self, p: &str) -> io::Result<nfs_fh3> {
        let d = self.inside(p)?;
        let how = createhow3::GUARDED(mode(0o644));
        match ask!(self.create(CREATE3args { where_: at(&d, name(p)), how }))?.obj {
            Nfs3Option::Some(h) => Ok(h),
            Nfs3Option::None => Ok(self.look(&d, name(p))?.0),
        }
    }

    fn fill_file(&mut self, h: &nfs_fh3, from: &mut dyn Read, size: u32) -> io::Result<u64> {
        let mut buf = vec![0; size as usize];
        let mut n = 0u64;
        // A server that restarts forgets what it had not put on its disk, and shows it by changing this.
        let mut boot: Option<writeverf3> = None;
        let mut loose = 0;
        let mut check = |v: writeverf3| match boot.replace(v) {
            Some(b) if b != v => Err(err(io::ErrorKind::Other, "The server restarted while the file was being copied")),
            _ => Ok(()),
        };
        loop {
            let k = fill(from, &mut buf)?;
            if k == 0 {
                break;
            }
            let mut done = 0;
            while done < k {
                let r = ask!(self.write(WRITE3args {
                    file: h.clone(),
                    offset: n,
                    count: (k - done) as u32,
                    stable: stable_how::UNSTABLE,
                    data: Opaque::borrowed(&buf[done..k]),
                }))?;
                let took = (r.count as usize).min(k - done);
                if took == 0 {
                    return Err(err(io::ErrorKind::WriteZero, "The server takes no more of the file"));
                }
                check(r.verf)?;
                if r.committed != stable_how::FILE_SYNC {
                    loose += u64::from(r.count);
                }
                done += took;
                n += took as u64;
            }
            if loose >= PORTION {
                check(ask!(self.commit(COMMIT3args { file: h.clone(), offset: 0, count: 0 }))?.verf)?;
                loose = 0;
            }
        }
        if loose > 0 {
            check(ask!(self.commit(COMMIT3args { file: h.clone(), offset: 0, count: 0 }))?.verf)?;
        }
        if self.attributes(h)?.size != n {
            return Err(err(io::ErrorKind::Other, "The server didn't keep the whole file"));
        }
        Ok(n)
    }
}

impl Wire for Nfs {
    fn list(&mut self, dir: &str) -> io::Result<Vec<(String, Stat)>> {
        if dir == "/" && self.above(dir).is_some() {
            self.look_for_exports()?;
        }
        if let Some(names) = self.above(dir) {
            return Ok(names.into_iter().map(|n| (n, folder())).collect());
        }
        let mut tries = 0;
        loop {
            let r = self.fresh(|n| {
                let h = n.dir(dir)?;
                let e = n.export(dir).unwrap_or_default();
                let size = n.mounted(&e)?.page;
                match n.page(&h, size) {
                    Err(e) if e.kind() == io::ErrorKind::Unsupported => n.names(&h, size),
                    r => r,
                }
            });
            match r {
                // The folder changed while it was read, so its pages no longer fit together.
                Err(e) if tries < 3 && e.kind() == io::ErrorKind::ResourceBusy => tries += 1,
                r => return r,
            }
        }
    }

    fn stat(&mut self, p: &str) -> io::Result<Stat> {
        if self.above(p).is_some() {
            return Ok(folder());
        }
        self.fresh(|n| n.find(p)).map(|(_, a)| stat(&a))
    }

    fn mkdir(&mut self, p: &str) -> io::Result<()> {
        self.fresh(|n| {
            let d = n.inside(p)?;
            ask!(n.mkdir(MKDIR3args { where_: at(&d, name(p)), attributes: mode(0o755) })).map(drop)
        })
    }

    fn remove_file(&mut self, p: &str) -> io::Result<()> {
        let r = self.fresh(|n| {
            let d = n.inside(p)?;
            // Some servers would take an empty folder away too.
            if n.look(&d, name(p))?.1.type_ == ftype3::NF3DIR {
                return Err(io::ErrorKind::IsADirectory.into());
            }
            ask!(n.remove(REMOVE3args { object: at(&d, name(p)) })).map(drop)
        });
        FILES.fetch_add(1, Ordering::SeqCst);
        r
    }

    fn remove_dir(&mut self, p: &str) -> io::Result<()> {
        let r = self.fresh(|n| {
            let d = n.inside(p)?;
            if n.look(&d, name(p))?.1.type_ != ftype3::NF3DIR {
                return Err(io::ErrorKind::NotADirectory.into());
            }
            ask!(n.rmdir(RMDIR3args { object: at(&d, name(p)) })).map(drop)
        });
        FOLDERS.fetch_add(1, Ordering::SeqCst);
        r
    }

    fn rename(&mut self, from: &str, to: &str, replace: bool) -> io::Result<()> {
        if from == to {
            return self.stat(from).map(drop);
        }
        let on = match (self.export(from), self.export(to)) {
            (Some(a), Some(b)) if a == b => a,
            (Some(_), Some(_)) => return Err(io::ErrorKind::CrossesDevices.into()),
            _ => return Err(err(io::ErrorKind::PermissionDenied, "That is outside the folders the server offers")),
        };
        let r = self.fresh(|n| n.move_to(from, to, replace, &on));
        FILES.fetch_add(1, Ordering::SeqCst);
        r
    }

    fn read_at(&mut self, p: &str, at: u64, len: usize) -> io::Result<Vec<u8>> {
        self.fresh(|n| {
            let now = FILES.load(Ordering::SeqCst).wrapping_add(FOLDERS.load(Ordering::SeqCst));
            let h = match n.open.take() {
                Some((o, h, when, then)) if o == p && then == now && when.elapsed() < FRESH => h,
                _ => {
                    let (h, a) = n.find(p)?;
                    if a.type_ == ftype3::NF3DIR {
                        return Err(io::ErrorKind::IsADirectory.into());
                    }
                    h
                }
            };
            let e = n.export(p).unwrap_or_default();
            let most = n.mounted(&e)?.read as usize;
            let mut out = Vec::with_capacity(len);
            while out.len() < len {
                let count = most.min(len - out.len());
                let r =
                    ask!(n.read(READ3args { file: h.clone(), offset: at + out.len() as u64, count: count as u32 }))?;
                out.extend_from_slice(&r.data[..r.data.len().min(count)]);
                if r.eof || r.data.is_empty() {
                    break;
                }
            }
            n.open = Some((p.to_owned(), h, Instant::now(), now));
            Ok(out)
        })
    }

    fn put(&mut self, p: &str, from: &mut dyn Read, _: Option<u64>) -> io::Result<u64> {
        let h = self.fresh(|n| n.create(p))?;
        let e = self.export(p).unwrap_or_default();
        let size = self.mounted(&e)?.write;
        self.fill_file(&h, from, size)
    }

    fn release(&mut self, p: &str) {
        self.open.take_if(|o| o.0 == p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        assert!(under("/srv/media", "/srv/media") && under("/srv/media/a", "/srv/media") && under("/x", "/"));
        assert!(!under("/srv/media2", "/srv/media") && !under("/srv", "/srv/media"));
        assert_eq!(tidy("srv//media/"), "/srv/media");
        assert_eq!(tidy(""), "/");
    }

    #[test]
    fn ordinary_ports_are_explained() {
        assert!(refused(false).to_string().contains("below 1024"));
        assert!(!refused(true).to_string().contains("1024"));
    }
}
