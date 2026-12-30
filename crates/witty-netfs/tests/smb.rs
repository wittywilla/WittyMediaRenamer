//! SMB against `smb-server` on this computer, over a folder of its own. A relay in between loses answers when a test wants
//! it to, and can go away and come back at the same port.

use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use smb_server::{Access, LocalFsBackend, Share, SmbServer};
use witty_netfs::{Scheme, Site, disk, set_sites};

fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| tokio::runtime::Builder::new_multi_thread().worker_threads(3).enable_all().build().unwrap())
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Fault {
    /// It is done, but the connection goes before the answer.
    Answer,
    /// The connection goes before it is done.
    Question,
}

const CREATE: u16 = 5;
const SET_INFO: u16 = 17;

struct Front {
    /// What the server shares, `Videos` and `Backup`.
    dir: tempfile::TempDir,
    inner: SocketAddr,
    port: AtomicU16,
    up: AtomicBool,
    open: Mutex<Vec<TcpStream>>,
    fault: Mutex<Option<(u16, Fault)>>,
}

/// The commands in a message, which may be several in one.
fn commands(b: &[u8]) -> Vec<u16> {
    let (mut all, mut i) = (Vec::new(), 0);
    while b.len() >= i + 64 && b[i..i + 4] == *b"\xfeSMB" {
        all.push(u16::from_le_bytes([b[i + 12], b[i + 13]]));
        match u32::from_le_bytes(b[i + 20..i + 24].try_into().unwrap()) {
            0 => break,
            n => i += n as usize,
        }
    }
    all
}

fn message(s: &mut TcpStream) -> io::Result<Vec<u8>> {
    let mut n = [0; 4];
    s.read_exact(&mut n)?;
    let mut b = n.to_vec();
    b.resize(4 + (u32::from_be_bytes(n) & 0xff_ffff) as usize, 0);
    s.read_exact(&mut b[4..])?;
    Ok(b)
}

impl Front {
    fn new(encrypt: bool) -> Arc<Front> {
        let dir = tempfile::tempdir().unwrap();
        let mut b =
            SmbServer::builder().listen("127.0.0.1:0".parse().unwrap()).user("me", "secret").encrypt_data(encrypt);
        for n in ["Videos", "Backup"] {
            std::fs::create_dir(dir.path().join(n)).unwrap();
            let at = LocalFsBackend::new(dir.path().join(n)).unwrap();
            b = b.share(Share::new(n, at).user("me", Access::ReadWrite));
        }
        let server = b.build().unwrap();
        let inner = runtime().block_on(server.bind()).unwrap();
        runtime().spawn(server.serve());
        let f = Arc::new(Front {
            dir,
            inner,
            port: AtomicU16::new(0),
            up: AtomicBool::new(false),
            open: Mutex::default(),
            fault: Mutex::default(),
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
                    Ok((s, _)) => me.serve(s).unwrap(),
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

    fn serve(self: &Arc<Self>, client: TcpStream) -> io::Result<()> {
        client.set_nonblocking(false)?;
        client.set_nodelay(true)?;
        let server = TcpStream::connect(self.inner)?;
        server.set_nodelay(true)?;
        self.open.lock().unwrap().extend([client.try_clone()?, server.try_clone()?]);
        let cut = Arc::new(AtomicBool::new(false));
        for asks in [true, false] {
            let (mut from, mut to) = if asks {
                (client.try_clone()?, server.try_clone()?)
            } else {
                (server.try_clone()?, client.try_clone()?)
            };
            let (me, cut) = (self.clone(), cut.clone());
            std::thread::spawn(move || {
                while let Ok(m) = message(&mut from) {
                    if asks {
                        let c = commands(&m[4..]);
                        let hit = me.fault.lock().unwrap().take_if(|(f, _)| c.contains(f));
                        match hit {
                            Some((_, Fault::Question)) => break,
                            Some((_, Fault::Answer)) => cut.store(true, Ordering::SeqCst),
                            None => {}
                        }
                    } else if cut.load(Ordering::SeqCst) {
                        break;
                    }
                    if to.write_all(&m).is_err() {
                        break;
                    }
                }
                let _ = from.shutdown(Shutdown::Both);
                let _ = to.shutdown(Shutdown::Both);
            });
        }
        Ok(())
    }

    fn site(&self) -> Site {
        let port = self.port.load(Ordering::SeqCst);
        Site {
            scheme: Scheme::Smb,
            host: "127.0.0.1".into(),
            port,
            user: "me".into(),
            password: "secret".into(),
            path: "Videos".into(),
            ..Site::default()
        }
    }

    fn fail(&self, command: u16, f: Fault) {
        *self.fault.lock().unwrap() = Some((command, f));
    }

    /// Where the server keeps it, past everything that is tested.
    fn real(&self, p: &str) -> PathBuf {
        self.dir.path().join("Videos").join(p)
    }

    fn lay(&self, p: &str, data: &[u8]) {
        std::fs::write(self.real(p), data).unwrap();
    }

    fn has(&self, p: &str) -> Vec<u8> {
        std::fs::read(self.real(p)).unwrap()
    }

    fn names(&self, p: &str) -> Vec<String> {
        let all = std::fs::read_dir(self.real(p)).unwrap();
        let mut v: Vec<String> = all.map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        // The practice server keeps its own notes there on Linux.
        v.retain(|n| n != ".smb-streams");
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
    let f = Front::new(false);
    let root = add(&f.site()).join("Videos");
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

#[test]
fn lists_stats_and_makes_folders() {
    let (f, root) = server();
    f.lay("a.mkv", b"12345");
    assert_eq!(listed(root.parent().unwrap()), ["Backup", "Videos"]);
    disk::create_dir_all(root.join("TV/Show/Season 01")).unwrap();
    disk::create_dir_all(root.join("TV/Show/Season 01")).unwrap();
    assert_eq!(listed(&root), ["TV", "a.mkv"]);
    assert!(f.real("TV/Show/Season 01").is_dir());
    let m = disk::metadata(root.join("a.mkv")).unwrap();
    let real = std::fs::metadata(f.real("a.mkv")).unwrap().modified().unwrap();
    assert!(m.is_file() && m.len() == 5);
    let apart = m.modified().unwrap().duration_since(real).unwrap_or_else(|e| e.duration());
    assert!(apart < Duration::from_millis(1), "{apart:?}");
    assert!(disk::is_dir(root.join("TV")) && disk::is_dir(&root));
    assert_eq!(kind(disk::metadata(root.join("none"))), ErrorKind::NotFound);
    assert_eq!(kind(disk::metadata(root.join("none/deeper"))), ErrorKind::NotFound);
    assert_eq!(kind(disk::create_dir_all(root.join("a.mkv/x"))), ErrorKind::NotADirectory);
    assert_eq!(kind(disk::remove_dir(root.join("TV/Show"))), ErrorKind::DirectoryNotEmpty);
    assert_eq!(kind(disk::remove_dir(root.join("a.mkv"))), ErrorKind::NotADirectory);
    assert_eq!(kind(disk::remove_file(root.join("TV/Show/Season 01"))), ErrorKind::IsADirectory);
    disk::remove_dir(root.join("TV/Show/Season 01")).unwrap();
    disk::remove_file(root.join("a.mkv")).unwrap();
    assert_eq!(f.names(""), ["TV"]);
    assert_eq!(witty_netfs::test(&f.site()).unwrap(), 1);
    let e = witty_netfs::test(&Site { path: "Nowhere".into(), ..f.site() }).unwrap_err();
    assert!(e.kind() == ErrorKind::NotFound && e.to_string().contains("Nowhere"), "{e}");
}

#[test]
fn lists_five_thousand_files() {
    let (f, root) = server();
    for i in 0..5000 {
        f.lay(&format!("Episode {i:04} with a name of an ordinary length.mkv"), b"");
    }
    let all = listed(&root);
    assert_eq!(all.len(), 5000);
    assert_eq!(all, f.names(""));
}

#[test]
fn renames_without_replacing() {
    let (f, root) = server();
    disk::create_dir_all(root.join("new")).unwrap();
    disk::create_dir_all(root.join("taken")).unwrap();
    f.lay("a", b"first");
    f.lay("b", b"second");
    assert_eq!(kind(disk::rename(root.join("a"), root.join("b"))), ErrorKind::AlreadyExists);
    assert_eq!((f.has("a"), f.has("b")), (b"first".into(), b"second".into()));
    assert_eq!(kind(disk::rename(root.join("new"), root.join("taken"))), ErrorKind::AlreadyExists);
    assert_eq!(kind(disk::rename(root.join("none"), root.join("c"))), ErrorKind::NotFound);
    assert_eq!(kind(disk::rename(root.join("a"), root.join("none/c"))), ErrorKind::NotFound);
    disk::rename(root.join("a"), root.join("new/c")).unwrap();
    assert_eq!(f.has("new/c"), b"first");
    // A folder with a file in it that was just read.
    assert_eq!(disk::read(root.join("new/c")).unwrap(), b"first");
    disk::rename(root.join("new"), root.join("newer")).unwrap();
    assert_eq!(f.names(""), ["b", "newer", "taken"]);
    assert_eq!(kind(disk::read(root.join("new/c"))), ErrorKind::NotFound);
    assert_eq!(disk::read(root.join("newer/c")).unwrap(), b"first");
}

#[test]
fn renames_capitals_only() {
    let (f, root) = server();
    f.lay("film.mkv", b"film");
    disk::create_dir_all(root.join("show")).unwrap();
    disk::rename(root.join("film.mkv"), root.join("Film.mkv")).unwrap();
    disk::rename(root.join("show"), root.join("Show")).unwrap();
    assert_eq!(f.names(""), ["Film.mkv", "Show"]);
    assert_eq!(f.has("Film.mkv"), b"film");
    for fault in [Fault::Answer, Fault::Question] {
        f.fail(SET_INFO, fault);
        disk::rename(root.join("Film.mkv"), root.join("FILM.mkv")).unwrap();
        assert_eq!(f.names(""), ["FILM.mkv", "Show"], "{fault:?}");
        disk::rename(root.join("FILM.mkv"), root.join("Film.mkv")).unwrap();
    }
    assert_eq!(f.has("Film.mkv"), b"film");
}

#[test]
fn replaces_when_asked() {
    let (f, root) = server();
    f.lay("new", b"new");
    f.lay("old", b"old");
    // Read a moment ago, so that the server may still have it open.
    assert_eq!(disk::read(root.join("old")).unwrap(), b"old");
    disk::replace(root.join("new"), root.join("old")).unwrap();
    assert_eq!(f.names(""), ["old"]);
    assert_eq!(disk::read(root.join("old")).unwrap(), b"new");
    for text in ["one", "two two"] {
        disk::write_whole(&root.join("a.nfo"), text.as_bytes()).unwrap();
        assert_eq!(disk::read_to_string(root.join("a.nfo")).unwrap(), text);
    }
    assert_eq!(f.names(""), ["a.nfo", "old"]);
}

#[test]
fn moves_between_shares() {
    let (f, root) = server();
    f.lay("a", b"a");
    let there = root.parent().unwrap().join("Backup/a");
    assert_eq!(kind(disk::rename(root.join("a"), &there)), ErrorKind::CrossesDevices);
    assert_eq!(kind(disk::rename(&root, root.parent().unwrap().join("Films"))), ErrorKind::CrossesDevices);
    disk::copy(root.join("a"), &there).unwrap();
    disk::remove_file(root.join("a")).unwrap();
    assert_eq!(std::fs::read(f.dir.path().join("Backup/a")).unwrap(), b"a");
    assert_eq!(kind(disk::create_dir_all(root.parent().unwrap().join("Films"))), ErrorKind::PermissionDenied);
}

fn copies(f: &Front, root: &Path) {
    let dir = tempfile::tempdir().unwrap();
    let data = noise(20 << 20);
    std::fs::write(dir.path().join("up"), &data).unwrap();
    assert_eq!(disk::copy(dir.path().join("up"), root.join("film")).unwrap(), data.len() as u64);
    assert!(f.has("film") == data);
    disk::copy(root.join("film"), dir.path().join("down")).unwrap();
    assert!(std::fs::read(dir.path().join("down")).unwrap() == data);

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
fn copies_up_and_down() {
    let (f, root) = server();
    copies(&f, &root);
    // Never over another file, whatever goes wrong.
    f.lay("other", b"other");
    let up = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(up.path(), b"mine").unwrap();
    assert_eq!(kind(disk::copy(up.path(), root.join("other"))), ErrorKind::AlreadyExists);
    for fault in [Fault::Answer, Fault::Question] {
        f.fail(CREATE, fault);
        assert!(disk::copy(up.path(), root.join("other")).is_err());
        assert_eq!(f.has("other"), b"other");
    }
    // A break before anything was made isn't noticed.
    f.fail(CREATE, Fault::Question);
    disk::copy(up.path(), root.join("fine")).unwrap();
    assert_eq!(f.has("fine"), b"mine");
}

#[test]
fn copies_encrypted() {
    let f = Front::new(true);
    let root = add(&f.site()).join("Videos");
    copies(&f, &root);
    disk::rename(root.join("film"), root.join("Film 2")).unwrap();
    assert_eq!(listed(&root), ["Film 2"]);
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
    assert_eq!(f.names("dir").len(), want.len());
}

#[test]
fn wrong_password() {
    let f = Front::new(false);
    for s in [Site { password: "wrong".into(), ..f.site() }, Site { user: "nobody".into(), ..f.site() }] {
        let e = witty_netfs::test(&s).unwrap_err();
        assert!(e.kind() == ErrorKind::PermissionDenied && e.to_string().contains("password"), "{e}");
    }
    assert_eq!(witty_netfs::test(&f.site()).unwrap(), 0);
}

#[test]
fn server_goes_and_comes_back() {
    let (f, root) = server();
    let data = noise(3 << 20);
    f.lay("a", b"a");
    f.lay("film", &data);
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
    assert_eq!(f.names(""), ["b", "film"]);
    // Away for longer: an error, soon, and nothing changed.
    f.stop();
    let t = Instant::now();
    assert!(disk::rename(root.join("b"), root.join("c")).is_err());
    assert!(disk::metadata(root.join("b")).is_err());
    assert!(t.elapsed() < Duration::from_secs(15));
    f.start();
    assert_eq!(f.names(""), ["b", "film"]);
    // The pool waits six seconds before it asks a server again that was away.
    std::thread::sleep(Duration::from_millis(6200));
    disk::rename(root.join("b"), root.join("c")).unwrap();
    assert_eq!(f.names(""), ["c", "film"]);
}

#[test]
fn answers_that_are_lost() {
    for fault in [Fault::Answer, Fault::Question] {
        let (f, root) = server();
        f.lay("a", b"a");
        f.lay("taken", b"taken");
        assert_eq!(listed(&root).len(), 2);
        f.fail(SET_INFO, fault);
        disk::rename(root.join("a"), root.join("b")).unwrap_or_else(|e| panic!("{fault:?}: {e}"));
        assert_eq!(f.names(""), ["b", "taken"], "{fault:?}");
        f.fail(SET_INFO, fault);
        assert!(disk::rename(root.join("b"), root.join("taken")).is_err());
        assert_eq!((f.has("b"), f.has("taken")), (b"a".into(), b"taken".into()));
        f.fail(SET_INFO, fault);
        disk::remove_file(root.join("b")).unwrap();
        assert_eq!(f.names(""), ["taken"], "{fault:?}");
    }
}

#[test]
fn renames_while_reading() {
    let (f, root) = server();
    let data = noise(3 << 20);
    f.lay("a", &data);
    let mut r = disk::File::open(root.join("a")).unwrap();
    let mut b = vec![0; 1000];
    r.read_exact(&mut b).unwrap();
    disk::rename(root.join("a"), root.join("b")).unwrap();
    assert!(disk::read(root.join("b")).unwrap() == data);
    // The old name is gone, and says so rather than give anything else.
    r.seek(SeekFrom::Start(2 << 20)).unwrap();
    assert_eq!(kind(r.read_exact(&mut b)), ErrorKind::NotFound);
    // Changed by someone else a while after it was read.
    f.lay("c", b"before");
    let mut c = disk::File::open(root.join("c")).unwrap();
    assert_eq!(c.read(&mut b).unwrap(), 6);
    std::fs::rename(f.real("b"), f.real("c")).unwrap();
    std::thread::sleep(Duration::from_millis(3100));
    assert!(disk::read(root.join("c")).unwrap() == data);
}

#[test]
fn files_others_hold_open() {
    let (f, root) = server();
    f.lay("fine", b"fine");
    // Another computer is still writing this one.
    let (_client, writer) = runtime().block_on(async {
        let mut c = smb2::connect(&f.inner.to_string(), "me", "secret").await.unwrap();
        let t = c.connect_share("Videos").await.unwrap();
        let mut w = c.create_file_writer_exclusive(&t, "busy").await.unwrap();
        w.write_chunk(b"half").await.unwrap();
        (c, w)
    });
    let e = disk::rename(root.join("busy"), root.join("new")).unwrap_err();
    assert!(e.kind() == ErrorKind::ResourceBusy && e.to_string().contains("open"), "{e}");
    assert!(disk::replace(root.join("fine"), root.join("busy")).is_err());
    assert_eq!(f.names(""), ["busy", "fine"]);
    runtime().block_on(writer.finish()).unwrap();
    disk::rename(root.join("busy"), root.join("new")).unwrap();
    assert_eq!((f.has("new"), f.has("fine")), (b"half".into(), b"fine".into()));
}
