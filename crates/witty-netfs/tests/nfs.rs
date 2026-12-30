//! NFS against `nfs3_server` on this computer. That server knows neither hard links nor more than one export, so a relay in
//! front of it answers those, and loses answers when a test wants it to.

use std::collections::{BTreeMap, HashMap};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use bytes::Bytes;
use nfs3_server::nfs3_types::nfs3::*;
use nfs3_server::nfs3_types::rpc::auth_unix;
use nfs3_server::tcp::{Builder, NFSTcp};
use nfs3_server::vfs::{
    DirEntryPlus, FileHandleU64, NextResult, NfsFileSystem, NfsReadFileSystem, ReadDirPlusIterator,
};
use witty_netfs::{Scheme, Site, disk, set_sites};

// ---- A disk in memory

enum Kind {
    File(Vec<u8>),
    Dir { names: HashMap<String, u64>, order: BTreeMap<u64, (String, u64)> },
    Link(String),
}

struct Node {
    kind: Kind,
    links: u32,
    time: u32,
}

#[derive(Default)]
struct Disk {
    nodes: HashMap<u64, Node>,
    last: u64,
    /// Capitals make no difference.
    blind: bool,
    /// Names are listed without anything about them.
    terse: bool,
    /// Lists names only.
    old: bool,
    /// Its lists never end.
    endless: bool,
    /// Who may come in, if not everyone.
    only: Option<u32>,
}

type Res<T> = Result<T, nfsstat3>;

impl Disk {
    fn key(&self, n: &str) -> String {
        if self.blind { n.to_lowercase() } else { n.to_owned() }
    }
    fn new_node(&mut self, kind: Kind) -> u64 {
        self.last += 1;
        self.nodes.insert(self.last, Node { kind, links: 1, time: 1_700_000_000 + self.last as u32 });
        self.last
    }
    fn dir() -> Kind {
        Kind::Dir { names: HashMap::new(), order: BTreeMap::new() }
    }
    fn get(&self, d: u64, n: &str) -> Res<u64> {
        let k = self.key(n);
        match &self.nodes.get(&d).ok_or(nfsstat3::NFS3ERR_STALE)?.kind {
            Kind::Dir { names, order } => names.get(&k).map(|s| order[s].1).ok_or(nfsstat3::NFS3ERR_NOENT),
            _ => Err(nfsstat3::NFS3ERR_NOTDIR),
        }
    }
    fn add(&mut self, d: u64, n: &str, id: u64) -> Res<()> {
        let k = self.key(n);
        self.last += 1;
        let seq = self.last;
        let node = self.nodes.get_mut(&d).ok_or(nfsstat3::NFS3ERR_STALE)?;
        node.time += 1;
        let Kind::Dir { names, order } = &mut node.kind else { return Err(nfsstat3::NFS3ERR_NOTDIR) };
        names.insert(k, seq);
        order.insert(seq, (n.to_owned(), id));
        Ok(())
    }
    /// Takes a name away, and the file with its last name.
    fn cut(&mut self, d: u64, n: &str, keep: bool) -> Res<u64> {
        let k = self.key(n);
        let node = self.nodes.get_mut(&d).ok_or(nfsstat3::NFS3ERR_STALE)?;
        node.time += 1;
        let Kind::Dir { names, order } = &mut node.kind else { return Err(nfsstat3::NFS3ERR_NOTDIR) };
        let seq = names.remove(&k).ok_or(nfsstat3::NFS3ERR_NOENT)?;
        let (_, id) = order.remove(&seq).unwrap();
        if !keep {
            let x = self.nodes.get_mut(&id).unwrap();
            x.links -= 1;
            if x.links == 0 {
                self.nodes.remove(&id);
            }
        }
        Ok(id)
    }
    fn attr(&self, id: u64) -> Res<fattr3> {
        let n = self.nodes.get(&id).ok_or(nfsstat3::NFS3ERR_STALE)?;
        let (type_, size) = match &n.kind {
            Kind::File(d) => (ftype3::NF3REG, d.len() as u64),
            Kind::Dir { .. } => (ftype3::NF3DIR, 4096),
            Kind::Link(t) => (ftype3::NF3LNK, t.len() as u64),
        };
        let t = nfstime3 { seconds: n.time, nseconds: 0 };
        Ok(fattr3 {
            type_,
            mode: 0o755,
            nlink: n.links,
            uid: 0,
            gid: 0,
            size,
            used: size,
            rdev: specdata3::default(),
            fsid: 1,
            fileid: id,
            atime: t,
            mtime: t,
            ctime: t,
        })
    }
    fn walk(&self, p: &str) -> Res<u64> {
        p.split('/').filter(|x| !x.is_empty()).try_fold(1, |d, n| self.get(d, n))
    }
    fn is_empty_dir(&self, id: u64) -> bool {
        matches!(&self.nodes[&id].kind, Kind::Dir { names, .. } if names.is_empty())
    }
    fn is_dir(&self, id: u64) -> bool {
        matches!(self.nodes[&id].kind, Kind::Dir { .. })
    }
}

#[derive(Clone)]
struct Mem(Arc<Mutex<Disk>>);

type H = FileHandleU64;

fn text<'a>(n: &'a filename3<'_>) -> Res<&'a str> {
    std::str::from_utf8(n.as_ref()).map_err(|_| nfsstat3::NFS3ERR_INVAL)
}

struct Page(Box<dyn Iterator<Item = DirEntryPlus<H>> + Send + Sync>);

impl ReadDirPlusIterator<H> for Page {
    async fn next(&mut self) -> NextResult<DirEntryPlus<H>> {
        self.0.next().map_or(NextResult::Eof, NextResult::Ok)
    }
}

impl NfsReadFileSystem for Mem {
    type Handle = H;
    fn root_dir(&self) -> H {
        H::new(1)
    }
    fn authorize(&self, a: Option<&auth_unix>) -> bool {
        self.0.lock().unwrap().only.is_none_or(|u| a.is_some_and(|a| a.uid == u))
    }
    async fn lookup(&self, d: &H, n: &filename3<'_>) -> Res<H> {
        self.0.lock().unwrap().get(d.as_u64(), text(n)?).map(H::new)
    }
    async fn getattr(&self, id: &H) -> Res<fattr3> {
        self.0.lock().unwrap().attr(id.as_u64())
    }
    async fn read(&self, id: &H, at: u64, count: u32) -> Res<(Bytes, bool)> {
        let d = self.0.lock().unwrap();
        match &d.nodes.get(&id.as_u64()).ok_or(nfsstat3::NFS3ERR_STALE)?.kind {
            Kind::File(b) => {
                let from = (at as usize).min(b.len());
                let to = (from + count as usize).min(b.len());
                Ok((b[from..to].to_vec().into(), to == b.len()))
            }
            _ => Err(nfsstat3::NFS3ERR_ISDIR),
        }
    }
    async fn readdirplus(&self, id: &H, cookie: u64) -> Res<impl ReadDirPlusIterator<H>> {
        let d = self.0.lock().unwrap();
        let Kind::Dir { order, .. } = &d.nodes.get(&id.as_u64()).ok_or(nfsstat3::NFS3ERR_STALE)?.kind else {
            return Err(nfsstat3::NFS3ERR_NOTDIR);
        };
        if d.endless {
            let (id, a) = (*id, d.attr(id.as_u64())?);
            return Ok(Page(Box::new((cookie + 1..).map(move |n| DirEntryPlus {
                fileid: n,
                name: format!("film{n}.mkv").into_bytes().into(),
                cookie: n,
                name_attributes: Some(a.clone()),
                name_handle: Some(id),
            }))));
        }
        let all: Vec<_> = order
            .range(cookie + 1..)
            .map(|(seq, (n, id))| DirEntryPlus {
                fileid: *id,
                name: n.clone().into_bytes().into(),
                cookie: *seq,
                name_attributes: (!d.terse).then(|| d.attr(*id).unwrap()),
                name_handle: (!d.terse).then(|| H::new(*id)),
            })
            .collect();
        Ok(Page(Box::new(all.into_iter())))
    }
    async fn readlink(&self, _: &H) -> Res<nfspath3<'_>> {
        Err(nfsstat3::NFS3ERR_NOTSUPP)
    }
}

impl NfsFileSystem for Mem {
    async fn setattr(&self, id: &H, _: sattr3) -> Res<fattr3> {
        self.getattr(id).await
    }
    async fn write(&self, id: &H, at: u64, data: Bytes, _: stable_how) -> Res<(fattr3, stable_how)> {
        let mut d = self.0.lock().unwrap();
        let n = d.nodes.get_mut(&id.as_u64()).ok_or(nfsstat3::NFS3ERR_STALE)?;
        let Kind::File(b) = &mut n.kind else { return Err(nfsstat3::NFS3ERR_INVAL) };
        let end = at as usize + data.len();
        if b.len() < end {
            b.resize(end, 0);
        }
        b[at as usize..end].copy_from_slice(&data);
        Ok((d.attr(id.as_u64())?, stable_how::UNSTABLE))
    }
    async fn create(&self, dir: &H, n: &filename3<'_>, _: sattr3) -> Res<(H, fattr3)> {
        let mut d = self.0.lock().unwrap();
        let id = d.new_node(Kind::File(Vec::new()));
        d.add(dir.as_u64(), text(n)?, id)?;
        Ok((H::new(id), d.attr(id)?))
    }
    async fn create_exclusive(&self, _: &H, _: &filename3<'_>, _: createverf3) -> Res<H> {
        Err(nfsstat3::NFS3ERR_NOTSUPP)
    }
    async fn mkdir(&self, dir: &H, n: &filename3<'_>, _: sattr3) -> Res<(H, fattr3)> {
        let mut d = self.0.lock().unwrap();
        if d.get(dir.as_u64(), text(n)?).is_ok() {
            return Err(nfsstat3::NFS3ERR_EXIST);
        }
        let id = d.new_node(Disk::dir());
        d.add(dir.as_u64(), text(n)?, id)?;
        Ok((H::new(id), d.attr(id)?))
    }
    async fn remove(&self, dir: &H, n: &filename3<'_>) -> Res<()> {
        let mut d = self.0.lock().unwrap();
        let id = d.get(dir.as_u64(), text(n)?)?;
        if d.is_dir(id) && !d.is_empty_dir(id) {
            return Err(nfsstat3::NFS3ERR_NOTEMPTY);
        }
        d.cut(dir.as_u64(), text(n)?, false).map(drop)
    }
    /// Replaces what is there, as NFS says it should.
    async fn rename<'a>(&self, a: &H, from: &filename3<'a>, b: &H, to: &filename3<'a>) -> Res<()> {
        let mut d = self.0.lock().unwrap();
        let (a, b, from, to) = (a.as_u64(), b.as_u64(), text(from)?, text(to)?);
        let id = d.get(a, from)?;
        match d.get(b, to) {
            Ok(t) if t == id && (a, d.key(from)) != (b, d.key(to)) => return Ok(()),
            Ok(t) if t != id => {
                if d.is_dir(id) != d.is_dir(t) || (d.is_dir(t) && !d.is_empty_dir(t)) {
                    return Err(nfsstat3::NFS3ERR_EXIST);
                }
                d.cut(b, to, false)?;
            }
            _ => {}
        }
        d.cut(a, from, true)?;
        d.add(b, to, id)
    }
    async fn symlink<'a>(&self, _: &H, _: &filename3<'a>, _: &nfspath3<'a>, _: &sattr3) -> Res<(H, fattr3)> {
        Err(nfsstat3::NFS3ERR_NOTSUPP)
    }
    async fn commit(&self, _: &H, _: u64, _: u32) -> Res<()> {
        Ok(())
    }
}

// ---- The relay

#[derive(Clone, Copy, PartialEq, Debug)]
enum Fault {
    /// It is done, but the connection goes before the answer.
    Answer,
    /// The connection goes before it is done.
    Question,
    /// As `Answer`, and the server stays away.
    Gone,
    /// Refused with this status.
    Say(u32),
}

const MOUNT: u32 = 100_005;
const NFS: u32 = 100_003;
const LOOKUP: u32 = 3;
const CREATE: u32 = 8;
const REMOVE: u32 = 12;
const RENAME: u32 = 14;
const LINK: u32 = 15;
const READDIRPLUS: u32 = 17;

struct Front {
    disk: Arc<Mutex<Disk>>,
    exports: Mutex<Vec<String>>,
    inner: SocketAddr,
    port: AtomicU16,
    up: AtomicBool,
    open: Mutex<Vec<TcpStream>>,
    /// What goes wrong the next time something is asked.
    faults: Mutex<Vec<(u32, Fault)>>,
    links: AtomicBool,
    /// Turns everyone away, or those from ordinary ports.
    shut: AtomicBool,
    low_only: AtomicBool,
    asked: Mutex<HashMap<u32, u32>>,
    turned: AtomicU32,
}

fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| tokio::runtime::Builder::new_multi_thread().worker_threads(3).enable_all().build().unwrap())
}

fn record(s: &mut TcpStream) -> io::Result<Vec<u8>> {
    let mut all = Vec::new();
    loop {
        let mut m = [0; 4];
        s.read_exact(&mut m)?;
        let m = u32::from_be_bytes(m);
        let at = all.len();
        all.resize(at + (m & 0x7fff_ffff) as usize, 0);
        s.read_exact(&mut all[at..])?;
        if m >> 31 == 1 {
            return Ok(all);
        }
    }
}

fn send(s: &mut TcpStream, b: &[u8]) -> io::Result<()> {
    let mut all = (b.len() as u32 | 1 << 31).to_be_bytes().to_vec();
    all.extend_from_slice(b);
    s.write_all(&all)
}

fn word(b: &[u8], i: usize) -> u32 {
    u32::from_be_bytes(b[i..i + 4].try_into().unwrap())
}

/// Length, bytes, and zeros up to the next four.
fn opaque<'a>(b: &'a [u8], i: &mut usize) -> &'a [u8] {
    let n = word(b, *i) as usize;
    let r = &b[*i + 4..*i + 4 + n];
    *i += 4 + n.next_multiple_of(4);
    r
}

impl Front {
    fn new(exports: &[&str]) -> Arc<Front> {
        let mut d = Disk::default();
        d.new_node(Disk::dir());
        for e in exports {
            let mut at = 1;
            for n in e.split('/').filter(|x| !x.is_empty()) {
                at = d.get(at, n).unwrap_or_else(|_| {
                    let id = d.new_node(Disk::dir());
                    d.add(at, n, id).unwrap();
                    id
                });
            }
        }
        let disk = Arc::new(Mutex::new(d));
        let fs = Mem(disk.clone());
        let server = runtime().block_on(Builder::new().filesystem(fs).bind("127.0.0.1:0".parse().unwrap())).unwrap();
        let inner = SocketAddr::from(([127, 0, 0, 1], server.get_listen_port()));
        runtime().spawn(async move { server.handle_forever().await });
        let f = Arc::new(Front {
            disk,
            exports: Mutex::new(exports.iter().map(|s| (*s).to_owned()).collect()),
            inner,
            port: AtomicU16::new(0),
            up: AtomicBool::new(false),
            open: Mutex::default(),
            faults: Mutex::default(),
            links: AtomicBool::new(true),
            shut: AtomicBool::new(false),
            low_only: AtomicBool::new(false),
            asked: Mutex::default(),
            turned: AtomicU32::new(0),
        });
        f.start();
        f
    }

    fn start(self: &Arc<Self>) {
        let l = TcpListener::bind(("127.0.0.1", self.port.load(Ordering::SeqCst))).unwrap();
        self.port.store(l.local_addr().unwrap().port(), Ordering::SeqCst);
        l.set_nonblocking(true).unwrap();
        self.up.store(true, Ordering::SeqCst);
        let me = self.clone();
        std::thread::spawn(move || {
            while me.up.load(Ordering::SeqCst) {
                match l.accept() {
                    Ok((s, peer)) => {
                        s.set_nonblocking(false).unwrap();
                        s.set_nodelay(true).unwrap();
                        me.open.lock().unwrap().push(s.try_clone().unwrap());
                        let me = me.clone();
                        std::thread::spawn(move || {
                            let _ = me.serve(&s, peer);
                            let _ = s.shutdown(Shutdown::Both);
                        });
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(3)),
                }
            }
        });
    }

    fn stop(&self) {
        self.up.store(false, Ordering::SeqCst);
        for s in self.open.lock().unwrap().drain(..) {
            let _ = s.shutdown(Shutdown::Both);
        }
        // The listener notices within moments.
        std::thread::sleep(Duration::from_millis(30));
    }

    fn serve(&self, s: &TcpStream, peer: SocketAddr) -> io::Result<()> {
        let mut client = s.try_clone()?;
        let mut server = TcpStream::connect(self.inner)?;
        server.set_nodelay(true)?;
        loop {
            let q = record(&mut client)?;
            let (prog, proc) = (word(&q, 12), word(&q, 20));
            let mut i = 28;
            opaque(&q, &mut i);
            i += 4;
            opaque(&q, &mut i);
            let fault = if prog == NFS {
                *self.asked.lock().unwrap().entry(proc).or_default() += 1;
                let mut f = self.faults.lock().unwrap();
                f.iter().position(|(p, _)| *p == proc).map(|i| f.remove(i).1)
            } else {
                None
            };
            let done = |body: &[u32]| {
                let mut a = q[..4].to_vec();
                for w in [1, 0, 0, 0, 0].iter().chain(body) {
                    a.extend_from_slice(&w.to_be_bytes());
                }
                a
            };
            let turned =
                self.shut.load(Ordering::SeqCst) || (self.low_only.load(Ordering::SeqCst) && peer.port() >= 1024);
            let answer = match (prog, proc) {
                _ if fault == Some(Fault::Question) => return Ok(()),
                (NFS, _) if matches!(fault, Some(Fault::Say(_))) => {
                    let Some(Fault::Say(n)) = fault else { unreachable!() };
                    // Every one of these ends in at most two empty sets of attributes.
                    let none = match proc {
                        LOOKUP => 1,
                        LINK => 3,
                        RENAME => 4,
                        CREATE | REMOVE => 2,
                        READDIRPLUS => 1,
                        _ => 0,
                    };
                    let mut b = vec![n];
                    b.resize(1 + none, 0);
                    done(&b)
                }
                (100_000, 3) => done(&[u32::from(self.port.load(Ordering::SeqCst))]),
                (MOUNT, 1) if turned => {
                    self.turned.fetch_add(1, Ordering::SeqCst);
                    done(&[13])
                }
                (MOUNT, 5) => {
                    let mut a = done(&[]);
                    for e in self.exports.lock().unwrap().iter() {
                        a.extend_from_slice(&1u32.to_be_bytes());
                        a.extend_from_slice(&(e.len() as u32).to_be_bytes());
                        a.extend_from_slice(e.as_bytes());
                        a.resize(a.len().next_multiple_of(4), 0);
                        a.extend_from_slice(&0u32.to_be_bytes());
                    }
                    a.extend_from_slice(&0u32.to_be_bytes());
                    a
                }
                (NFS, LINK) if self.links.load(Ordering::SeqCst) => {
                    let id = |b: &[u8]| u64::from_ne_bytes(b[8..16].try_into().unwrap());
                    let (file, dir) = (id(opaque(&q, &mut i)), id(opaque(&q, &mut i)));
                    let n = std::str::from_utf8(opaque(&q, &mut i)).unwrap();
                    let mut d = self.disk.lock().unwrap();
                    let r = match d.get(dir, n) {
                        Ok(_) => 17,
                        Err(nfsstat3::NFS3ERR_NOENT) if d.is_dir(file) => 1,
                        Err(nfsstat3::NFS3ERR_NOENT) => {
                            d.add(dir, n, file).unwrap();
                            d.nodes.get_mut(&file).unwrap().links += 1;
                            0
                        }
                        Err(_) => 70,
                    };
                    done(&[r, 0, 0, 0])
                }
                (NFS, READDIRPLUS) if self.disk.lock().unwrap().old => done(&[10004, 0]),
                _ => {
                    send(&mut server, &q)?;
                    record(&mut server)?
                }
            };
            match fault {
                Some(Fault::Answer) => return Ok(()),
                Some(Fault::Gone) => {
                    self.stop();
                    return Ok(());
                }
                _ => send(&mut client, &answer)?,
            }
        }
    }

    fn site(&self, path: &str) -> Site {
        let port = self.port.load(Ordering::SeqCst);
        Site {
            scheme: Scheme::Nfs,
            host: "127.0.0.1".into(),
            port,
            path: path.into(),
            uid: 1000,
            gid: 1000,
            ..Site::default()
        }
    }

    fn fail(&self, proc: u32, f: Fault) {
        self.faults.lock().unwrap().push((proc, f));
    }

    fn count(&self, proc: u32) -> u32 {
        self.asked.lock().unwrap().get(&proc).copied().unwrap_or(0)
    }

    /// Straight from the disk, past everything that is tested.
    fn has(&self, p: &str) -> Option<Vec<u8>> {
        let d = self.disk.lock().unwrap();
        match &d.nodes[&d.walk(p).ok()?].kind {
            Kind::File(b) => Some(b.clone()),
            _ => None,
        }
    }

    fn lay(&self, p: &str, data: &[u8]) {
        let (dir, n) = p.rsplit_once('/').unwrap();
        let mut d = self.disk.lock().unwrap();
        let at = d.walk(dir).unwrap();
        let id = d.new_node(Kind::File(data.to_vec()));
        d.add(at, n, id).unwrap();
    }

    fn names(&self, p: &str) -> Vec<String> {
        let d = self.disk.lock().unwrap();
        let Kind::Dir { order, .. } = &d.nodes[&d.walk(p).unwrap()].kind else { panic!("{p}") };
        let mut v: Vec<String> = order.values().map(|x| x.0.clone()).collect();
        v.sort();
        v
    }
}

/// Tests run side by side, and the servers are one list for all.
fn add(s: &Site) -> PathBuf {
    static ALL: Mutex<Vec<Site>> = Mutex::new(Vec::new());
    let mut all = ALL.lock().unwrap();
    all.retain(|x| x.base() != s.base());
    all.push(s.clone());
    set_sites(all.clone());
    PathBuf::from(s.base())
}

fn server() -> (Arc<Front>, PathBuf) {
    let f = Front::new(&["/srv/media"]);
    let root = add(&f.site("/srv/media")).join("srv/media");
    (f, root)
}

fn listed(p: &Path) -> Vec<String> {
    let mut v: Vec<String> =
        disk::read_dir(p).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    v.sort();
    v
}

fn kind<T>(r: io::Result<T>) -> ErrorKind {
    r.map(drop).unwrap_err().kind()
}

fn noise(n: usize) -> Vec<u8> {
    let mut x = 0x9e37_79b9_u32;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x as u8
    };
    (0..n).map(|_| next()).collect()
}

// ---- The tests

#[test]
fn lists_stats_and_makes_folders() {
    let (f, root) = server();
    f.lay("/srv/media/a.mkv", b"12345");
    disk::create_dir_all(root.join("TV/Show/Season 01")).unwrap();
    disk::create_dir_all(root.join("TV/Show/Season 01")).unwrap();
    assert_eq!(listed(&root), ["TV", "a.mkv"]);
    assert_eq!(f.names("/srv/media/TV/Show"), ["Season 01"]);
    let m = disk::metadata(root.join("a.mkv")).unwrap();
    assert!(m.is_file() && m.len() == 5 && m.modified().is_ok());
    assert!(disk::is_dir(root.join("TV")) && disk::is_dir(&root));
    assert_eq!(kind(disk::metadata(root.join("none"))), ErrorKind::NotFound);
    assert_eq!(kind(disk::create_dir_all(root.join("a.mkv/x"))), ErrorKind::NotADirectory);
    assert_eq!(kind(disk::remove_dir(root.join("TV/Show"))), ErrorKind::DirectoryNotEmpty);
    assert_eq!(kind(disk::remove_dir(root.join("a.mkv"))), ErrorKind::NotADirectory);
    assert!(disk::remove_file(root.join("TV/Show/Season 01")).is_err());
    disk::remove_dir(root.join("TV/Show/Season 01")).unwrap();
    disk::remove_file(root.join("a.mkv")).unwrap();
    assert_eq!(listed(&root), ["TV"]);
    assert_eq!(witty_netfs::test(&f.site("/srv/media")).unwrap(), 1);
}

#[test]
fn lists_five_thousand_files() {
    let (f, root) = server();
    for i in 0..5000 {
        f.lay(&format!("/srv/media/Episode {i:04} with a name of an ordinary length.mkv"), b"x");
    }
    let all = listed(&root);
    assert_eq!(all.len(), 5000);
    assert!(all.windows(2).all(|w| w[0] < w[1]));
    assert!(f.count(READDIRPLUS) > 3, "it should have taken several pages");
}

#[test]
fn lists_from_servers_that_say_little() {
    let (f, root) = server();
    for i in 0..300 {
        f.lay(&format!("/srv/media/{i:03}.mkv"), b"four");
    }
    for old in [false, true] {
        f.disk.lock().unwrap().terse = true;
        f.disk.lock().unwrap().old = old;
        let all: Vec<_> = disk::read_dir(&root).unwrap().map(Result::unwrap).collect();
        assert_eq!(all.len(), 300);
        assert!(all.iter().all(|e| e.metadata().unwrap().len() == 4));
    }
}

#[test]
fn gives_up_on_a_list_without_end() {
    let (f, root) = server();
    f.disk.lock().unwrap().endless = true;
    let e = disk::read_dir(&root).map(|_| ()).unwrap_err();
    assert!(e.to_string().contains("too long"), "{e}");
    // The connection is still good.
    f.disk.lock().unwrap().endless = false;
    f.lay("/srv/media/a.mkv", b"a");
    assert_eq!(listed(&root), ["a.mkv"]);
}

#[test]
fn renames_without_replacing() {
    for links in [true, false] {
        let (f, root) = server();
        f.links.store(links, Ordering::SeqCst);
        disk::create_dir_all(root.join("new")).unwrap();
        f.lay("/srv/media/a", b"first");
        f.lay("/srv/media/b", b"second");
        assert_eq!(kind(disk::rename(root.join("a"), root.join("b"))), ErrorKind::AlreadyExists);
        assert_eq!(
            (f.has("/srv/media/a").unwrap(), f.has("/srv/media/b").unwrap()),
            (b"first".into(), b"second".into())
        );
        disk::rename(root.join("a"), root.join("new/c")).unwrap();
        assert_eq!(f.has("/srv/media/new/c").unwrap(), b"first");
        assert_eq!(f.names("/srv/media"), ["b", "new"]);
        assert_eq!(f.count(LINK), if links { 2 } else { 1 }, "a server without links is asked once");
    }
}

#[test]
fn renames_folders() {
    let (f, root) = server();
    disk::create_dir_all(root.join("Old/In")).unwrap();
    disk::create_dir_all(root.join("Taken")).unwrap();
    f.lay("/srv/media/Old/In/x", b"x");
    // The handles of these folders are known now, and must not be used once they moved.
    assert_eq!(listed(&root.join("Old/In")), ["x"]);
    assert_eq!(kind(disk::rename(root.join("Old"), root.join("Taken"))), ErrorKind::AlreadyExists);
    disk::rename(root.join("Old"), root.join("New")).unwrap();
    assert_eq!(kind(disk::read(root.join("Old/In/x"))), ErrorKind::NotFound);
    assert_eq!(disk::read(root.join("New/In/x")).unwrap(), b"x");
    disk::create_dir_all(root.join("Old/In")).unwrap();
    let here = tempfile::NamedTempFile::new().unwrap();
    disk::copy(here.path(), root.join("Old/In/y")).unwrap();
    assert_eq!(f.names("/srv/media/Old/In"), ["y"]);
    assert_eq!(f.names("/srv/media/New/In"), ["x"]);
}

#[test]
fn renames_capitals_only() {
    for blind in [false, true] {
        let (f, root) = server();
        f.disk.lock().unwrap().blind = blind;
        f.lay("/srv/media/film.mkv", b"film");
        disk::rename(root.join("film.mkv"), root.join("Film.mkv")).unwrap();
        assert_eq!(f.names("/srv/media"), ["Film.mkv"]);
        assert_eq!(f.has("/srv/media/Film.mkv").unwrap(), b"film");
        disk::create_dir_all(root.join("show")).unwrap();
        disk::rename(root.join("show"), root.join("Show")).unwrap();
        assert_eq!(f.names("/srv/media"), ["Film.mkv", "Show"]);
    }
    // Where capitals matter, the other file is another file.
    let (f, root) = server();
    f.lay("/srv/media/a", b"small");
    f.lay("/srv/media/A", b"large");
    assert_eq!(kind(disk::rename(root.join("a"), root.join("A"))), ErrorKind::AlreadyExists);
    assert_eq!((f.has("/srv/media/a").unwrap(), f.has("/srv/media/A").unwrap()), (b"small".into(), b"large".into()));
}

#[test]
fn replaces_when_asked() {
    let (f, root) = server();
    f.lay("/srv/media/new", b"new");
    f.lay("/srv/media/old", b"old");
    assert_eq!(disk::read(root.join("old")).unwrap(), b"old");
    disk::replace(root.join("new"), root.join("old")).unwrap();
    assert_eq!(f.names("/srv/media"), ["old"]);
    assert_eq!(disk::read(root.join("old")).unwrap(), b"new");
    for text in ["one", "two two"] {
        disk::write_whole(&root.join("a.nfo"), text.as_bytes()).unwrap();
        assert_eq!(disk::read_to_string(root.join("a.nfo")).unwrap(), text);
    }
    assert_eq!(f.names("/srv/media"), ["a.nfo", "old"]);
}

#[test]
fn several_exports() {
    let f = Front::new(&["/srv/media", "/srv/media/inner", "/backup"]);
    let top = add(&f.site(""));
    assert_eq!(listed(&top), ["backup", "srv"]);
    assert_eq!(listed(&top.join("srv")), ["media"]);
    assert!(disk::is_dir(top.join("srv")));
    f.lay("/srv/media/a", b"a");
    f.lay("/srv/media/inner/b", b"b");
    let kinds =
        [(top.join("srv/media/a"), top.join("backup/a")), (top.join("srv/media/inner/b"), top.join("srv/media/b"))];
    for (from, to) in &kinds {
        assert_eq!(kind(disk::rename(from, to)), ErrorKind::CrossesDevices);
        disk::copy(from, to).unwrap();
        assert_eq!(disk::read(from).unwrap(), disk::read(to).unwrap());
    }
    assert_eq!(kind(disk::create_dir_all(top.join("srv/other"))), ErrorKind::PermissionDenied);
    assert_eq!(kind(disk::rename(top.join("backup"), top.join("srv/media/backup"))), ErrorKind::CrossesDevices);
    // One the server doesn't mention can still be opened, and one it lacks is explained.
    f.exports.lock().unwrap().clear();
    let hidden = Site { user: "second".into(), ..f.site("/backup") };
    assert_eq!(listed(&add(&hidden).join("backup")), ["a"]);
    let lacking = Site { user: "third".into(), ..f.site("/nowhere") };
    let e = witty_netfs::test(&lacking).unwrap_err();
    assert!(e.kind() == ErrorKind::NotFound && e.to_string().contains("/nowhere"), "{e}");
}

#[test]
fn copies_up_and_down() {
    let (f, root) = server();
    let dir = tempfile::tempdir().unwrap();
    let data = noise(20 << 20);
    std::fs::write(dir.path().join("up"), &data).unwrap();
    assert_eq!(disk::copy(dir.path().join("up"), root.join("film")).unwrap(), data.len() as u64);
    assert!(f.has("/srv/media/film").unwrap() == data);
    disk::copy(root.join("film"), dir.path().join("down")).unwrap();
    assert!(std::fs::read(dir.path().join("down")).unwrap() == data);
    // Never over another file, whatever goes wrong.
    f.lay("/srv/media/other", b"other");
    assert_eq!(kind(disk::copy(dir.path().join("up"), root.join("other"))), ErrorKind::AlreadyExists);
    f.fail(CREATE, Fault::Answer);
    assert!(disk::copy(dir.path().join("up"), root.join("other")).is_err());
    assert_eq!(f.has("/srv/media/other").unwrap(), b"other");

    let mut r = disk::File::open(root.join("film")).unwrap();
    let mut b = vec![0; 1000];
    for at in [0, 5_000_000, 5_000_500, 123, data.len() - 1000] {
        r.seek(SeekFrom::Start(at as u64)).unwrap();
        r.read_exact(&mut b).unwrap();
        assert!(b == data[at..at + 1000], "at {at}");
    }
    r.seek(SeekFrom::End(-10)).unwrap();
    let mut rest = Vec::new();
    r.read_to_end(&mut rest).unwrap();
    assert_eq!(rest, data[data.len() - 10..]);
    r.seek(SeekFrom::End(5)).unwrap();
    assert_eq!(r.read(&mut b).unwrap(), 0);
}

#[test]
fn odd_names() {
    let (f, root) = server();
    let mut want: Vec<String> = [
        "with spaces ",
        "#1 100% %20.mkv",
        "日本語のタイトル.mkv",
        "🎬🍿.mkv",
        "dots...",
        "A: B?.mkv",
        "back\\slash",
        "q\"uote*<|>",
        "e\u{301} apart",
    ]
    .map(String::from)
    .into();
    for (i, n) in want.iter().enumerate() {
        disk::write_whole(&root.join("plain"), &[i as u8]).unwrap();
        disk::rename(root.join("plain"), root.join(n)).unwrap();
        assert_eq!(disk::read(root.join(n)).unwrap(), [i as u8], "{n}");
        disk::create_dir_all(root.join("dir").join(n)).unwrap();
    }
    want.sort();
    assert_eq!(listed(&root.join("dir")), want);
    assert_eq!(f.names("/srv/media/dir"), want);
}

#[test]
fn explains_a_refusal() {
    // Another user number.
    let f = Front::new(&["/srv/media"]);
    f.disk.lock().unwrap().only = Some(1000);
    assert_eq!(witty_netfs::test(&f.site("/srv/media")).unwrap(), 0);
    let other = Site { uid: 5, ..f.site("/srv/media") };
    assert_eq!(kind(witty_netfs::test(&other)), ErrorKind::PermissionDenied);
    // Only ports below 1024: either this system gives us one, or we say what to do.
    f.low_only.store(true, Ordering::SeqCst);
    match witty_netfs::test(&f.site("/srv/media")) {
        Ok(_) => assert_eq!(f.turned.load(Ordering::SeqCst), 0),
        Err(e) => assert!(e.to_string().contains("below 1024"), "{e}"),
    }
    f.shut.store(true, Ordering::SeqCst);
    let e = witty_netfs::test(&f.site("/srv/media")).unwrap_err();
    assert!(e.kind() == ErrorKind::PermissionDenied && e.to_string().contains("NFS permissions"), "{e}");
}

#[test]
fn server_goes_and_comes_back() {
    let (f, root) = server();
    f.lay("/srv/media/a", b"a");
    let data = noise(3 << 20);
    f.lay("/srv/media/film", &data);
    assert_eq!(listed(&root), ["a", "film"]);
    let mut r = disk::File::open(root.join("film")).unwrap();
    let mut b = vec![0; 100_000];
    r.read_exact(&mut b).unwrap();
    // A moment's break isn't noticed, not even by a rename.
    f.stop();
    f.start();
    let mut rest = Vec::new();
    r.read_to_end(&mut rest).unwrap();
    assert!([b, rest].concat() == data);
    f.stop();
    f.start();
    disk::rename(root.join("a"), root.join("b")).unwrap();
    assert_eq!(f.names("/srv/media"), ["b", "film"]);
    // Away for longer: an error, soon, and nothing changed.
    f.stop();
    let t = Instant::now();
    assert!(disk::rename(root.join("b"), root.join("c")).is_err());
    assert!(disk::metadata(root.join("b")).is_err());
    assert!(t.elapsed() < Duration::from_secs(15));
    f.start();
    assert_eq!(f.names("/srv/media"), ["b", "film"]);
    // The pool waits six seconds before it asks a server again that was away.
    std::thread::sleep(Duration::from_millis(6200));
    disk::rename(root.join("b"), root.join("c")).unwrap();
    assert_eq!(f.names("/srv/media"), ["c", "film"]);
}

#[test]
fn answers_that_are_lost() {
    for (links, proc) in [(true, LINK), (true, REMOVE), (true, LOOKUP), (false, RENAME)] {
        for fault in [Fault::Answer, Fault::Question] {
            let (f, root) = server();
            f.links.store(links, Ordering::SeqCst);
            f.lay("/srv/media/a", b"a");
            f.lay("/srv/media/taken", b"taken");
            assert_eq!(listed(&root).len(), 2);
            f.fail(proc, fault);
            disk::rename(root.join("a"), root.join("b")).unwrap_or_else(|e| panic!("{proc} {fault:?}: {e}"));
            assert_eq!(f.names("/srv/media"), ["b", "taken"], "{proc} {fault:?}");
            assert_eq!(f.has("/srv/media/b").unwrap(), b"a");
            // And onto a file that is there.
            f.faults.lock().unwrap().clear();
            f.fail(proc, fault);
            assert!(disk::rename(root.join("b"), root.join("taken")).is_err());
            assert_eq!(f.has("/srv/media/b").unwrap(), b"a");
            assert_eq!(f.has("/srv/media/taken").unwrap(), b"taken");
        }
    }
    // The server stays away after it gave the new name: two names, one file, nothing lost.
    let (f, root) = server();
    f.lay("/srv/media/a", b"a");
    f.fail(LINK, Fault::Gone);
    assert!(disk::rename(root.join("a"), root.join("b")).is_err());
    assert_eq!(f.has("/srv/media/a").unwrap(), b"a");
    // Removing, where the answer is lost.
    let (f, root) = server();
    f.lay("/srv/media/a", b"a");
    f.fail(REMOVE, Fault::Answer);
    disk::remove_file(root.join("a")).unwrap();
    assert!(f.names("/srv/media").is_empty());
}

#[test]
fn old_name_that_cannot_go() {
    let (f, root) = server();
    f.lay("/srv/media/a", b"a");
    f.fail(REMOVE, Fault::Say(13));
    assert_eq!(kind(disk::rename(root.join("a"), root.join("b"))), ErrorKind::PermissionDenied);
    assert_eq!(f.names("/srv/media"), ["a"]);
    // A second name someone gave on purpose is not ours to take away.
    f.lay("/srv/media/x", b"x");
    {
        let mut d = f.disk.lock().unwrap();
        let (dir, x) = (d.walk("/srv/media").unwrap(), d.walk("/srv/media/x").unwrap());
        d.add(dir, "y", x).unwrap();
        d.nodes.get_mut(&x).unwrap().links = 2;
    }
    assert_eq!(kind(disk::rename(root.join("x"), root.join("y"))), ErrorKind::AlreadyExists);
    f.fail(LINK, Fault::Answer);
    assert!(disk::rename(root.join("x"), root.join("y")).is_err());
    assert_eq!(f.names("/srv/media"), ["a", "x", "y"]);
    // No links for this file, though the server knows them; and a file still on its way from slow storage.
    f.fail(LINK, Fault::Say(1));
    f.fail(RENAME, Fault::Say(10008));
    disk::rename(root.join("a"), root.join("c")).unwrap();
    assert_eq!(f.names("/srv/media"), ["c", "x", "y"]);
}

#[test]
fn handles_that_went_stale() {
    let (f, root) = server();
    disk::create_dir_all(root.join("dir")).unwrap();
    f.lay("/srv/media/dir/a", b"old");
    assert_eq!(disk::read(root.join("dir/a")).unwrap(), b"old");
    // Someone else makes the folder anew.
    {
        let mut d = f.disk.lock().unwrap();
        let top = d.walk("/srv/media").unwrap();
        let dir = d.walk("/srv/media/dir").unwrap();
        d.cut(dir, "a", false).unwrap();
        d.cut(top, "dir", false).unwrap();
        let id = d.new_node(Disk::dir());
        d.add(top, "dir", id).unwrap();
    }
    f.lay("/srv/media/dir/a", b"new");
    assert_eq!(disk::read(root.join("dir/a")).unwrap(), b"new");
    disk::rename(root.join("dir/a"), root.join("dir/b")).unwrap();
    assert_eq!(f.names("/srv/media/dir"), ["b"]);
}

#[test]
fn renames_while_reading() {
    let (f, root) = server();
    let data = noise(3 << 20);
    f.lay("/srv/media/a", &data);
    let mut r = disk::File::open(root.join("a")).unwrap();
    let mut b = vec![0; 1000];
    r.read_exact(&mut b).unwrap();
    disk::rename(root.join("a"), root.join("b")).unwrap();
    assert!(disk::read(root.join("b")).unwrap() == data);
    // The old name is gone, and says so rather than give anything else.
    r.seek(SeekFrom::Start(2 << 20)).unwrap();
    assert_eq!(kind(r.read_exact(&mut b)), ErrorKind::NotFound);
}

#[test]
fn links_are_not_followed() {
    let (f, root) = server();
    {
        let mut d = f.disk.lock().unwrap();
        let top = d.walk("/srv/media").unwrap();
        let id = d.new_node(Kind::Link("/etc".into()));
        d.add(top, "link", id).unwrap();
    }
    let m = disk::symlink_metadata(root.join("link")).unwrap();
    assert!(m.is_symlink() && !m.is_dir() && !m.is_file());
    assert_eq!(kind(disk::metadata(root.join("link/passwd"))), ErrorKind::NotADirectory);
    disk::rename(root.join("link"), root.join("other")).unwrap();
    assert_eq!(f.names("/srv/media"), ["other"]);
}
