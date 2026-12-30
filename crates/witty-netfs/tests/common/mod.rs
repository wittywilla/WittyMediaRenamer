//! What the tests of several protocols share: sites, a relay that misbehaves on demand, and the checks every protocol
//! has to pass.
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::fs;
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::net::{Shutdown, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use witty_netfs::{Site, disk, set_sites};

/// Tests run side by side and there is one list of sites, so each adds to it.
pub fn add(s: &Site) -> PathBuf {
    static ALL: Mutex<Vec<Site>> = Mutex::new(Vec::new());
    let mut all = ALL.lock().unwrap();
    all.retain(|x| x.base() != s.base());
    all.push(s.clone());
    set_sites(all.clone());
    s.root()
}

/// One no other test gets, and below those the system hands out by itself. Test programs may run side by side, so the
/// same number is held for UDP, which nothing here uses, until this one ends.
pub fn free_port() -> u16 {
    static HELD: Mutex<Vec<UdpSocket>> = Mutex::new(Vec::new());
    let mut held = HELD.lock().unwrap();
    let start = std::process::id() as u16 % 20_000;
    for i in 0..20_000 {
        let p = 20_000 + (start + i) % 20_000;
        if let Ok(u) = UdpSocket::bind(("127.0.0.1", p))
            && TcpListener::bind(("127.0.0.1", p)).is_ok()
        {
            held.push(u);
            return p;
        }
    }
    panic!("no port is free");
}

pub fn wait_for(port: u16) {
    let end = Instant::now() + Duration::from_secs(20);
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(Instant::now() < end, "the server didn't start");
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// Bytes that don't repeat, so that a piece in the wrong place shows.
pub fn noise(n: usize) -> Vec<u8> {
    let mut x = 0x9e37_79b9_7f4a_7c15u64 ^ n as u64;
    let mut v = Vec::with_capacity(n + 8);
    while v.len() < n {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.extend_from_slice(&x.to_le_bytes());
    }
    v.truncate(n);
    v
}

pub enum Lose {
    /// The connection goes instead of this many answers from now, 1 being the next.
    Nth(usize),
    /// It goes instead of the answer to the question with these letters in it.
    To(&'static str),
}

#[derive(Default)]
struct Mood {
    lose: Option<Lose>,
    lost: usize,
    open: Vec<TcpStream>,
}

/// Stands between the two sides.
pub struct Relay {
    pub port: u16,
    to: AtomicU16,
    up: AtomicBool,
    mood: Mutex<Mood>,
    /// Lines that begin so are answered with "500" and not passed on, as by a server that doesn't know them.
    deny: &'static [&'static str],
}

impl Relay {
    pub fn new(to: u16, deny: &'static [&'static str]) -> Arc<Relay> {
        let r = Arc::new(Relay {
            port: free_port(),
            to: AtomicU16::new(to),
            up: AtomicBool::new(false),
            mood: Mutex::default(),
            deny,
        });
        r.start();
        r
    }

    pub fn start(self: &Arc<Self>) {
        let l = TcpListener::bind(("127.0.0.1", self.port)).unwrap();
        l.set_nonblocking(true).unwrap();
        self.up.store(true, Ordering::SeqCst);
        let me = self.clone();
        std::thread::spawn(move || {
            while me.up.load(Ordering::SeqCst) {
                match l.accept() {
                    Ok((c, _)) => me.join(c),
                    Err(_) => std::thread::sleep(Duration::from_millis(2)),
                }
            }
        });
    }

    /// Hangs up on everyone, and takes no new ones.
    pub fn stop(&self) {
        self.up.store(false, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(20));
        self.hang_up();
    }

    pub fn hang_up(&self) {
        for s in self.mood.lock().unwrap().open.drain(..) {
            let _ = s.shutdown(Shutdown::Both);
        }
    }

    pub fn lose(&self, l: Lose) {
        self.mood.lock().unwrap().lose = Some(l);
    }

    pub fn lost(&self) -> usize {
        self.mood.lock().unwrap().lost
    }

    fn join(self: &Arc<Self>, c: TcpStream) {
        c.set_nonblocking(false).unwrap();
        let Ok(s) = TcpStream::connect(("127.0.0.1", self.to.load(Ordering::SeqCst))) else { return };
        let _ = (c.set_nodelay(true), s.set_nodelay(true));
        self.mood.lock().unwrap().open.extend([c.try_clone().unwrap(), s.try_clone().unwrap()]);
        let (mut c2, mut s2) = (c.try_clone().unwrap(), s.try_clone().unwrap());
        let (mut c, mut s) = (c, s);
        let me = self.clone();
        std::thread::spawn(move || {
            let mut b = vec![0; 64 << 10];
            while let Ok(n @ 1..) = c.read(&mut b) {
                if me.deny.iter().any(|d| b[..n].starts_with(d.as_bytes())) {
                    let _ = c.write_all(b"500 What?\r\n");
                    continue;
                }
                let mut m = me.mood.lock().unwrap();
                if let Some(Lose::To(w)) = m.lose
                    && b[..n].windows(w.len()).any(|x| x == w.as_bytes())
                {
                    m.lose = Some(Lose::Nth(1));
                }
                drop(m);
                if s.write_all(&b[..n]).is_err() {
                    break;
                }
            }
            let _ = s.shutdown(Shutdown::Write);
        });
        let me = self.clone();
        std::thread::spawn(move || {
            let mut b = vec![0; 64 << 10];
            while let Ok(n @ 1..) = s2.read(&mut b) {
                let mut m = me.mood.lock().unwrap();
                let now = match &mut m.lose {
                    Some(Lose::Nth(n)) => {
                        *n -= 1;
                        *n == 0
                    }
                    _ => false,
                };
                if now {
                    m.lose = None;
                    m.lost += 1;
                    drop(m);
                    let _ = (c2.shutdown(Shutdown::Both), s2.shutdown(Shutdown::Both));
                    return;
                }
                drop(m);
                if c2.write_all(&b[..n]).is_err() {
                    break;
                }
            }
            let _ = c2.shutdown(Shutdown::Write);
        });
    }
}

pub const ODD: [&str; 11] = [
    "two  spaces and (brackets) [x].mkv",
    "hash # and ? & = .mkv",
    "100% %20 %2F.mkv",
    "semi; colon; type=dir; .mkv",
    "plus + minus - .mkv",
    "日本語のファイル.mkv",
    "emoji 🎬🍿.mkv",
    "quote ' \" ` $HOME *.mkv",
    " begins with a space.mkv",
    "-rf.mkv",
    "Ünïcödé — dash.mkv",
];

pub fn names(d: &Path) -> BTreeSet<String> {
    fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect()
}

fn remote_names(d: &Path) -> BTreeSet<String> {
    disk::read_dir(d).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect()
}

fn kind<T>(r: std::io::Result<T>) -> ErrorKind {
    match r {
        Ok(_) => panic!("that should have been refused"),
        Err(e) => e.kind(),
    }
}

/// Everything that needs no trouble. `far` is the folder as the server shows it, `near` the same one on this computer.
pub fn all_is_well(far: &Path, near: &Path) {
    looks(far, near);
    odd_names(far, near);
    renames(far, near);
    removes(far, near);
    copies(far, near);
    many(far, near);
    while_read(far, near);
}

pub fn looks(far: &Path, near: &Path) {
    let (far, near) = (far.join("looks"), near.join("looks"));
    disk::create_dir_all(far.join("a/b c/d")).unwrap();
    disk::create_dir_all(far.join("a/b c/d")).unwrap();
    assert!(near.join("a/b c/d").is_dir());
    fs::write(near.join("a/film.mkv"), b"12345").unwrap();
    fs::write(near.join("a/empty.srt"), b"").unwrap();
    fs::write(near.join("a/.hidden"), b"1").unwrap();
    assert_eq!(remote_names(&far.join("a")), names(&near.join("a")));
    let m = disk::metadata(far.join("a/film.mkv")).unwrap();
    assert!(m.is_file() && !m.is_dir());
    assert_eq!(m.len(), 5);
    let t = fs::metadata(near.join("a/film.mkv")).unwrap().modified().unwrap();
    let off = |a: std::time::SystemTime| a.duration_since(t).unwrap_or_else(|e| e.duration());
    assert!(off(m.modified().unwrap()) < Duration::from_secs(61));
    for e in disk::read_dir(far.join("a")).unwrap().map(|e| e.unwrap()) {
        let (m, l) = (e.metadata().unwrap(), fs::metadata(near.join("a").join(e.file_name())).unwrap());
        assert_eq!((m.is_dir(), m.is_file()), (l.is_dir(), l.is_file()), "{:?}", e.file_name());
        assert!(m.is_dir() || m.len() == l.len());
    }
    assert!(disk::is_dir(far.join("a/b c")));
    assert_eq!(kind(disk::metadata(far.join("a/no.mkv"))), ErrorKind::NotFound);
    assert_eq!(kind(disk::metadata(far.join("no/no.mkv"))), ErrorKind::NotFound);
    assert!(disk::read_dir(far.join("no")).is_err());
    assert_eq!(disk::read(far.join("a/film.mkv")).unwrap(), b"12345");
    assert_eq!(disk::read(far.join("a/empty.srt")).unwrap(), b"");
    assert_eq!(kind(disk::File::open(far.join("a/b c"))), ErrorKind::IsADirectory);
}

pub fn odd_names(far: &Path, near: &Path) {
    let (far, near) = (far.join("odd # 100% ; ü"), near.join("odd # 100% ; ü"));
    disk::create_dir_all(&far).unwrap();
    // Windows has no such names.
    let odd: Vec<_> = ODD.iter().filter(|n| !cfg!(windows) || !n.contains(['?', '*', '"'])).collect();
    for (i, n) in odd.iter().enumerate() {
        fs::write(near.join(n), n.as_bytes()).unwrap();
        assert_eq!(disk::read(far.join(n)).unwrap_or_else(|e| panic!("{n}: {e}")), n.as_bytes());
        assert_eq!(disk::metadata(far.join(n)).unwrap().len(), n.len() as u64, "{n}");
        let new = format!("{i} {n}");
        disk::rename(far.join(n), far.join(&new)).unwrap_or_else(|e| panic!("{n}: {e}"));
        assert_eq!(fs::read(near.join(&new)).unwrap(), n.as_bytes());
        disk::write_whole(&far.join(n), b"new").unwrap_or_else(|e| panic!("{n}: {e}"));
        assert_eq!(fs::read(near.join(n)).unwrap(), b"new");
    }
    assert_eq!(remote_names(&far), names(&near));
    assert_eq!(names(&near).len(), 2 * odd.len());
}

pub fn renames(far: &Path, near: &Path) {
    let (far, near) = (far.join("names"), near.join("names"));
    disk::create_dir_all(far.join("sub")).unwrap();
    let put = |n: &str, s: &str| fs::write(near.join(n), s).unwrap();
    let get = |n: &str| fs::read_to_string(near.join(n)).unwrap();
    put("a", "A");
    put("b", "B");
    disk::rename(far.join("a"), far.join("sub/c")).unwrap();
    assert!(!near.join("a").exists());
    assert_eq!(get("sub/c"), "A");
    // Never over another.
    assert_eq!(kind(disk::rename(far.join("b"), far.join("sub/c"))), ErrorKind::AlreadyExists);
    assert_eq!((get("b"), get("sub/c")), ("B".into(), "A".into()));
    assert_eq!(kind(disk::rename(far.join("b"), far.join("sub"))), ErrorKind::AlreadyExists);
    assert_eq!(get("b"), "B");
    assert!(disk::rename(far.join("none"), far.join("new")).is_err());
    assert!(!near.join("new").exists());
    // Only capitals.
    put("film é.mkv", "F");
    disk::rename(far.join("film é.mkv"), far.join("Film É.mkv")).unwrap();
    assert!(names(&near).contains("Film É.mkv") && !names(&near).contains("film é.mkv"), "{:?}", names(&near));
    assert_eq!(get("Film É.mkv"), "F");
    fs::create_dir(near.join("season")).unwrap();
    put("season/e1", "E");
    disk::rename(far.join("season"), far.join("Season")).unwrap();
    assert!(names(&near).contains("Season") && !names(&near).contains("season"));
    disk::rename(far.join("Season"), far.join("Season 1")).unwrap();
    assert_eq!(get("Season 1/e1"), "E");
    // On purpose over another.
    disk::replace(far.join("b"), far.join("sub/c")).unwrap();
    assert!(!near.join("b").exists());
    assert_eq!(get("sub/c"), "B");
    disk::replace(far.join("sub/c"), far.join("sub/C")).unwrap();
    assert_eq!(names(&near.join("sub")), BTreeSet::from(["C".to_owned()]));
    put("d", "D");
    assert!(disk::replace(far.join("d"), far.join("Season 1")).is_err());
    assert_eq!((get("d"), get("Season 1/e1")), ("D".into(), "E".into()));
    let _ = disk::replace(far.join("d"), far.join("d"));
    assert_eq!(get("d"), "D");
    assert_eq!(names(&near).len(), 4, "{:?}", names(&near));
}

pub fn removes(far: &Path, near: &Path) {
    let (far, near) = (far.join("removes"), near.join("removes"));
    disk::create_dir_all(far.join("full")).unwrap();
    fs::write(near.join("full/x"), b"x").unwrap();
    assert!(disk::remove_dir(far.join("full")).is_err());
    assert!(disk::remove_file(far.join("full")).is_err());
    assert_eq!(fs::read(near.join("full/x")).unwrap(), b"x");
    assert_eq!(kind(disk::remove_file(far.join("none"))), ErrorKind::NotFound);
    disk::remove_file(far.join("full/x")).unwrap();
    disk::remove_dir(far.join("full")).unwrap();
    assert!(!near.join("full").exists());
}

pub fn copies(far: &Path, near: &Path) {
    let (far, near) = (far.join("copies"), near.join("copies"));
    disk::create_dir_all(&far).unwrap();
    let here = tempfile::tempdir().unwrap();
    let data = noise(20 << 20);
    fs::write(here.path().join("up"), &data).unwrap();
    assert_eq!(disk::copy(here.path().join("up"), far.join("big")).unwrap(), data.len() as u64);
    assert!(fs::read(near.join("big")).unwrap() == data, "it changed on the way up");
    assert_eq!(disk::copy(far.join("big"), here.path().join("down")).unwrap(), data.len() as u64);
    assert!(fs::read(here.path().join("down")).unwrap() == data, "it changed on the way down");
    disk::copy(far.join("big"), far.join("twin")).unwrap();
    assert!(fs::read(near.join("twin")).unwrap() == data, "it changed from server to server");
    // Never over another, in either direction, and the one there stays.
    fs::write(near.join("small"), b"mine").unwrap();
    assert_eq!(kind(disk::copy(here.path().join("up"), far.join("small"))), ErrorKind::AlreadyExists);
    assert_eq!(fs::read(near.join("small")).unwrap(), b"mine");
    assert_eq!(kind(disk::copy(far.join("small"), here.path().join("up"))), ErrorKind::AlreadyExists);
    fs::write(here.path().join("nothing"), b"").unwrap();
    disk::copy(here.path().join("nothing"), far.join("nothing")).unwrap();
    assert_eq!(fs::metadata(near.join("nothing")).unwrap().len(), 0);

    let mut f = disk::File::open(far.join("big")).unwrap();
    let mut b = vec![0; 1000];
    for at in [0, 5, 1_000_000, 1_001_000, 999_999, data.len() - 1000, 64 << 10, 0, 7_000_000, 7_001_000] {
        f.seek(SeekFrom::Start(at as u64)).unwrap();
        f.read_exact(&mut b).unwrap();
        assert!(b == data[at..at + 1000], "wrong bytes at {at}");
    }
    f.seek(SeekFrom::End(-10)).unwrap();
    b.clear();
    f.read_to_end(&mut b).unwrap();
    assert_eq!(b, data[data.len() - 10..]);
    f.seek(SeekFrom::Start(data.len() as u64 + 5)).unwrap();
    assert_eq!(f.read(&mut [0; 9]).unwrap(), 0);
}

pub fn many(far: &Path, near: &Path) {
    let (far, near) = (far.join("many"), near.join("many"));
    disk::create_dir_all(&far).unwrap();
    for i in 0..5000 {
        fs::write(near.join(format!("Some Show - S01E{i:04} - Title.mkv")), b"").unwrap();
    }
    // The best of three: a computer that is busy with something else is no fault here.
    let most = Duration::from_secs(10);
    let mut best = Duration::MAX;
    for _ in 0..3 {
        let t = Instant::now();
        assert_eq!(remote_names(&far), names(&near));
        best = best.min(t.elapsed());
        if best < most {
            break;
        }
    }
    assert!(best < most, "{best:?} for a list");
    assert!(disk::taken(&far.join("Some Show - S01E4999 - Title.mkv")));
    assert!(!disk::taken(&far.join("Some Show - S01E5000 - Title.mkv")));
}

pub fn while_read(far: &Path, near: &Path) {
    let (far, near) = (far.join("read"), near.join("read"));
    disk::create_dir_all(&far).unwrap();
    let data = noise(6 << 20);
    fs::write(near.join("a"), &data).unwrap();
    let mut f = disk::File::open(far.join("a")).unwrap();
    let mut b = vec![0; 300 << 10];
    f.read_exact(&mut b).unwrap();
    disk::rename(far.join("a"), far.join("b")).unwrap();
    assert_eq!(names(&near), BTreeSet::from(["b".to_owned()]));
    assert!(fs::read(near.join("b")).unwrap() == data);
    // It may end with an error, but what it does give is right.
    let _ = f.read_to_end(&mut b);
    assert!(b.len() <= data.len() && b == data[..b.len()]);
    assert!(disk::read(far.join("b")).unwrap() == data);
    // The folder around it.
    fs::create_dir(near.join("in")).unwrap();
    fs::rename(near.join("b"), near.join("in/b")).unwrap();
    let mut f = disk::File::open(far.join("in/b")).unwrap();
    f.read_exact(&mut [0; 1000]).unwrap();
    disk::rename(far.join("in"), far.join("out")).unwrap();
    assert!(disk::read(far.join("out/b")).unwrap() == data);
}

/// A rename that was done while its answer went missing, and one that never got there.
pub fn lost_answers(far: &Path, near: &Path, r: &Arc<Relay>, rename: impl Fn() -> Lose) {
    let (far, near) = (far.join("lost"), near.join("lost"));
    disk::create_dir_all(&far).unwrap();
    fs::write(near.join("a"), b"A").unwrap();
    disk::metadata(far.join("a")).unwrap();
    let was = r.lost();
    r.lose(rename());
    disk::rename(far.join("a"), far.join("b")).unwrap();
    assert_eq!(r.lost(), was + 1, "no answer was lost");
    assert_eq!(names(&near), BTreeSet::from(["b".to_owned()]));
    // The first answer is lost: nothing has been renamed yet.
    r.lose(Lose::Nth(1));
    disk::rename(far.join("b"), far.join("c")).unwrap();
    assert_eq!(r.lost(), was + 2);
    assert_eq!(names(&near), BTreeSet::from(["c".to_owned()]));
    assert_eq!(fs::read(near.join("c")).unwrap(), b"A");
    // A connection that went while nobody looked.
    r.hang_up();
    disk::rename(far.join("c"), far.join("d")).unwrap();
    r.hang_up();
    assert!(disk::exists(far.join("d")));
}

/// The server goes in the middle of things, and comes back.
pub fn gone_and_back(far: &Path, near: &Path, s: &Site, stop: impl FnOnce(), start: impl FnOnce()) {
    let (far, near) = (far.join("gone"), near.join("gone"));
    disk::create_dir_all(&far).unwrap();
    let data = noise(12 << 20);
    fs::write(near.join("a"), &data).unwrap();
    let mut f = disk::File::open(far.join("a")).unwrap();
    let mut b = vec![0; 1 << 20];
    f.read_exact(&mut b).unwrap();

    // In the middle of a copy.
    let here = tempfile::tempdir().unwrap();
    fs::write(here.path().join("up"), &data).unwrap();
    let copying = std::thread::spawn({
        let (up, to) = (here.path().join("up"), far.join("half"));
        move || disk::copy(up, to)
    });
    let end = Instant::now() + Duration::from_secs(5);
    while !near.join("half").exists() && names(&near).len() < 2 && Instant::now() < end && !copying.is_finished() {
        std::thread::yield_now();
    }
    stop();
    // It may just have been done. Never is half a file taken for a whole one.
    if copying.join().unwrap().is_ok() {
        assert!(fs::read(near.join("half")).unwrap() == data);
    }
    assert!(disk::rename(far.join("a"), far.join("b")).is_err());
    assert!(disk::metadata(far.join("a")).is_err());
    assert!(near.join("a").exists() && !near.join("b").exists());
    start();
    // After a few seconds it would be asked again by itself.
    witty_netfs::disconnect(&s.base());
    let mut rest = Vec::new();
    f.read_to_end(&mut rest).unwrap();
    b.extend(rest);
    assert!(b == data, "it went on in the wrong place");
    disk::rename(far.join("a"), far.join("b")).unwrap();
    assert!(fs::read(near.join("b")).unwrap() == data);
}

/// After a pause a connection is looked at before it is used, be it alive or not. `far` goes by the relay, `also` doesn't.
pub fn after_a_pause(far: &Path, also: &Path, near: &Path, r: &Arc<Relay>) {
    for n in ["a", "b", "c"] {
        fs::write(near.join(n), n).unwrap();
    }
    disk::metadata(far.join("a")).unwrap();
    disk::metadata(also.join("b")).unwrap();
    std::thread::sleep(Duration::from_millis(10_500));
    r.hang_up();
    disk::remove_file(far.join("a")).unwrap();
    disk::remove_file(also.join("b")).unwrap();
    disk::rename(also.join("c"), also.join("d")).unwrap();
    assert_eq!(names(near), BTreeSet::from(["d".to_owned()]));
}
