//! The local address, as ffprobe and players use it, for files on an FTP server and on this computer.

mod common;

use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use common::*;
use libunftp::ServerBuilder;
use tempfile::TempDir;
use unftp_sbe_fs::Filesystem;
use witty_netfs::{Scheme, Site, serve::url};

/// A folder on a server that lets everyone in, its place here, and the server itself.
fn far() -> (PathBuf, TempDir, tokio::runtime::Runtime) {
    let dir = tempfile::tempdir().unwrap();
    let (near, port) = (dir.path().to_path_buf(), free_port());
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    rt.spawn(async move {
        let b = ServerBuilder::new(Box::new(move || Filesystem::new(near.clone()).unwrap()));
        b.passive_ports(49152..=65535).build().unwrap().listen(format!("127.0.0.1:{port}")).await.unwrap()
    });
    wait_for(port);
    (add(&Site { scheme: Scheme::Ftp, host: "127.0.0.1".into(), port, ..Site::default() }), dir, rt)
}

struct Answer {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Answer {
    fn has(&self, s: &str) -> bool {
        self.head.lines().any(|l| l.eq_ignore_ascii_case(s))
    }
}

fn parts(url: &str) -> (u16, &str) {
    let (port, path) = url.strip_prefix("http://127.0.0.1:").unwrap().split_once('/').unwrap();
    (port.parse().unwrap(), path)
}

fn ask(c: &mut TcpStream, how: &str, path: &str, host: &str, more: &str) -> Answer {
    write!(c, "{how} {path} HTTP/1.1\r\nHost: {host}\r\n{more}\r\n").unwrap();
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut b = [0];
        c.read_exact(&mut b).unwrap();
        head.push(b[0]);
    }
    let head = String::from_utf8(head).unwrap();
    let n = head.lines().find_map(|l| l.strip_prefix("Content-Length: ")?.parse().ok()).unwrap();
    let mut body = vec![0; if how == "HEAD" { 0 } else { n }];
    c.read_exact(&mut body).unwrap();
    Answer { status: head[9..12].parse().unwrap(), head, body }
}

fn open(port: u16) -> TcpStream {
    let c = TcpStream::connect(("127.0.0.1", port)).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    c
}

fn get(url: &str, more: &str) -> Answer {
    let (port, path) = parts(url);
    ask(&mut open(port), "GET", &format!("/{path}"), &format!("127.0.0.1:{port}"), more)
}

#[test]
fn asks_and_answers() {
    let (far, near, _rt) = far();
    let data = noise(5 << 20);
    fs::write(near.path().join("A film #1 100% 日本 🎬.mkv"), &data).unwrap();
    fs::write(near.path().join("other"), b"secret").unwrap();
    fs::write(near.path().join("empty"), b"").unwrap();
    let u = url(&far.join("A film #1 100% 日本 🎬.mkv")).unwrap();
    assert_eq!(url(&far.join("A film #1 100% 日本 🎬.mkv")).unwrap(), u);
    assert!(u.is_ascii() && !u.contains([' ', '#', '?']) && u.ends_with(".mkv"), "{u}");

    let (port, path) = parts(&u);
    let (path, host) = (format!("/{path}"), format!("127.0.0.1:{port}"));
    // All of these over one connection.
    let mut c = open(port);
    let a = ask(&mut c, "HEAD", &path, &host, "");
    assert_eq!(a.status, 200);
    assert!(a.has(&format!("Content-Length: {}", data.len())) && a.has("Accept-Ranges: bytes"));
    assert!(a.has("Content-Type: video/x-matroska"));
    let a = ask(&mut c, "GET", &path, &host, "");
    assert!(a.status == 200 && a.body == data);
    for (r, from, to) in [
        ("0-", 0, data.len()),
        ("100-199", 100, 200),
        ("3000000-", 3_000_000, data.len()),
        ("-500", data.len() - 500, data.len()),
        ("5000000-999999999", 5_000_000, data.len()),
        ("0-0", 0, 1),
    ] {
        let a = ask(&mut c, "GET", &path, &host, &format!("Range: bytes={r}\r\n"));
        assert_eq!(a.status, 206, "{r}");
        assert!(a.has(&format!("Content-Range: bytes {from}-{}/{}", to - 1, data.len())), "{}", a.head);
        assert!(a.body == data[from..to], "{r}");
    }
    let a = ask(&mut c, "GET", &path, &host, "Range: bytes=99999999-\r\n");
    assert!(a.status == 416 && a.has(&format!("Content-Range: bytes */{}", data.len())));
    assert_eq!(ask(&mut c, "GET", &path, &host, "").status, 200);
    let e = get(&url(&far.join("empty")).unwrap(), "");
    assert!(e.status == 200 && e.body.is_empty());

    // Only what was asked for, by its own address.
    let secret = path.split('/').nth(1).unwrap().to_owned();
    assert_eq!(secret.len(), 64);
    for p in ["/", "/other", &format!("/{secret}"), &format!("/{secret}/other"), &format!("/{secret}/../other")] {
        assert_eq!(ask(&mut open(port), "GET", p, &host, "").status, 404, "{p}");
    }
    let guess = path.replacen(&secret, &"0".repeat(64), 1);
    assert_eq!(ask(&mut open(port), "GET", &guess, &host, "").status, 404);
    // A web page that made its own name lead here.
    for h in ["evil.example", &format!("evil.example:{port}"), "", "127.0.0.1"] {
        assert_eq!(ask(&mut open(port), "GET", &path, h, "").status, 403, "{h}");
    }
    assert_eq!(ask(&mut open(port), "PUT", &path, &host, "").status, 405);
    assert_eq!(ask(&mut open(port), "DELETE", &path, &host, "").status, 405);
    assert_eq!(get(&url(&far.join("missing.mkv")).unwrap(), "").status, 404);
    assert_eq!(get(&url(&far).unwrap(), "").status, 404);
    // Not for others in the house.
    for ip in local_addresses() {
        assert!(TcpStream::connect_timeout(&(ip, port).into(), Duration::from_millis(300)).is_err(), "{ip}");
    }
}

/// The address this computer has for others. Nothing is sent to find it.
fn local_addresses() -> Vec<std::net::IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
    s.connect("192.0.2.1:9")
        .and_then(|()| s.local_addr())
        .map(|a| a.ip())
        .into_iter()
        .filter(|i| !i.is_loopback())
        .collect()
}

#[test]
fn many_at_once() {
    let (far, near, _rt) = far();
    let data = noise(3 << 20);
    let all: Vec<_> = (0..4).map(|i| format!("{i}.mkv")).collect();
    for n in &all {
        fs::write(near.path().join(n), &data).unwrap();
    }
    let urls: Vec<_> = all.iter().map(|n| url(&far.join(n)).unwrap()).collect();
    std::thread::scope(|s| {
        for i in 0..12 {
            let (u, data) = (&urls[i % urls.len()], &data);
            s.spawn(move || {
                let at = i * 200_000;
                assert!(get(u, &format!("Range: bytes={at}-\r\n")).body == data[at..], "{i}");
            });
        }
    });
}

#[test]
fn from_this_computer() {
    let f = tempfile::NamedTempFile::with_suffix(".mp4").unwrap();
    fs::write(f.path(), b"0123456789").unwrap();
    let u = url(f.path()).unwrap();
    assert_eq!(get(&u, "Range: bytes=3-5\r\n").body, b"345");
}

#[test]
fn ffprobe_reads_it() {
    let bin = Path::new("/opt/homebrew/bin");
    if !bin.join("ffprobe").exists() || !bin.join("ffmpeg").exists() {
        eprintln!("SKIPPED: no ffmpeg here");
        return;
    }
    let (far, near, _rt) = far();
    // Without sound, and nothing is ever played. In an MP4 what ffprobe needs is at the end, so it has to seek.
    for n in ["a clip #1.mp4", "a clip.mkv"] {
        let ok = Command::new(bin.join("ffmpeg"))
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=25:d=8"])
            .args(["-c:v", "mpeg4", "-b:v", "4M", "-an"])
            .arg(near.path().join(n))
            .status()
            .unwrap();
        assert!(ok.success());
        let u = url(&far.join(n)).unwrap();
        let what = "format=duration,size:stream=codec_name,width";
        let probe = |p: &str| {
            let o = Command::new(bin.join("ffprobe"))
                .args(["-v", "error", "-show_entries", what, "-of", "default=nw=1", p])
                .output()
                .unwrap();
            assert!(o.stderr.is_empty(), "{}", String::from_utf8_lossy(&o.stderr));
            String::from_utf8(o.stdout).unwrap()
        };
        let there = probe(&u);
        assert!(there.contains("codec_name=mpeg4") && there.contains("width=640"), "{there}");
        assert_eq!(there, probe(near.path().join(n).to_str().unwrap()));
        // Decode it from the middle, as a preview does.
        let o = Command::new(bin.join("ffmpeg"))
            .args(["-v", "error", "-ss", "5", "-i", &u, "-frames:v", "5", "-f", "framemd5", "-"])
            .output()
            .unwrap();
        let s = String::from_utf8(o.stdout).unwrap();
        assert!(
            o.status.success() && o.stderr.is_empty() && s.lines().filter(|l| !l.starts_with('#')).count() >= 5,
            "{s}"
        );
    }
}
