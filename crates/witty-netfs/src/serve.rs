//! A file on a server as an address on this computer, for programs that only know files and web addresses.
//!
//! Only this computer can reach it, and only a file that was asked for with [`url`], by an address nobody can guess.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::disk::{self, File};
use crate::err;
use crate::pool::hold;
use crate::webdav::{decode, encode};

struct Server {
    port: u16,
    /// By their secret.
    files: Arc<Mutex<HashMap<String, PathBuf>>>,
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

const MOST_AT_ONCE: usize = 64;
const LONGEST_QUESTION: u64 = 32 << 10;
/// A player that is paused stops reading, and may go on much later.
const PAUSED: Duration = Duration::from_secs(12 * 3600);

/// An `http://127.0.0.1` address that FFmpeg and VLC can read and seek in. The same file has the same one again.
pub fn url(p: &Path) -> io::Result<String> {
    let mut s = hold(&SERVER);
    let server = match &mut *s {
        Some(s) => s,
        none => none.insert(start()?),
    };
    let mut files = hold(&server.files);
    let known = files.iter().find(|(_, f)| *f == p).map(|(k, _)| k.clone());
    let secret = match known {
        Some(k) => k,
        None => {
            let k = secret()?;
            files.insert(k.clone(), p.to_path_buf());
            k
        }
    };
    Ok(format!("http://127.0.0.1:{}/{secret}/{}", server.port, encode(&file_name(p))))
}

fn file_name(p: &Path) -> String {
    // A path on a server has only `/`, on Windows too.
    let n = p.file_name().unwrap_or_default().to_string_lossy();
    if n.is_empty() { "file".into() } else { n.replace(['/', '\\'], "_") }
}

fn secret() -> io::Result<String> {
    let mut b = [0u8; 32];
    // The same as for TLS: see `crate::tls`.
    #[allow(deprecated)]
    let ring = rustls::crypto::ring::default_provider();
    ring.secure_random.fill(&mut b).map_err(|_| err(io::ErrorKind::Other, "This computer gives no random numbers"))?;
    Ok(b.iter().map(|b| format!("{b:02x}")).collect())
}

fn start() -> io::Result<Server> {
    let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = l.local_addr()?.port();
    let files = Arc::new(Mutex::new(HashMap::new()));
    let shared = files.clone();
    std::thread::Builder::new().name("stream".into()).spawn(move || {
        let busy = Arc::new(AtomicUsize::new(0));
        for c in l.incoming() {
            let Ok(c) = c else {
                // Too many files open, most likely.
                std::thread::sleep(Duration::from_millis(50));
                continue;
            };
            if busy.fetch_add(1, Ordering::Relaxed) >= MOST_AT_ONCE {
                busy.fetch_sub(1, Ordering::Relaxed);
                continue;
            }
            let (files, seat) = (shared.clone(), Seat(busy.clone()));
            let _ = std::thread::Builder::new().name("stream".into()).spawn(move || {
                let _seat = seat;
                let _ = talk(c, port, &files);
            });
        }
    })?;
    Ok(Server { port, files })
}

struct Seat(Arc<AtomicUsize>);

impl Drop for Seat {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

struct Question {
    how: String,
    path: String,
    host: String,
    range: Option<String>,
    stay: bool,
}

/// Nothing when the other side is done.
fn hear(r: &mut BufReader<TcpStream>) -> io::Result<Option<Question>> {
    let mut left = r.take(LONGEST_QUESTION);
    let mut line = String::new();
    if left.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    let bad = || err(io::ErrorKind::InvalidData, "not HTTP");
    let mut w = line.split_whitespace();
    let (Some(how), Some(path), Some(v)) = (w.next(), w.next(), w.next()) else { return Err(bad()) };
    let mut q =
        Question { how: how.into(), path: path.into(), host: String::new(), range: None, stay: v != "HTTP/1.0" };
    loop {
        line.clear();
        if left.read_line(&mut line)? == 0 {
            return Err(bad());
        }
        let l = line.trim_end();
        if l.is_empty() {
            return Ok(Some(q));
        }
        let (k, v) = l.split_once(':').ok_or_else(bad)?;
        let v = v.trim();
        match k.to_ascii_lowercase().as_str() {
            "host" => q.host = v.into(),
            "range" => q.range = Some(v.into()),
            "connection" if v.eq_ignore_ascii_case("close") => q.stay = false,
            // What follows would be taken for the next question.
            "content-length" if v != "0" => q.stay = false,
            "transfer-encoding" => q.stay = false,
            _ => {}
        }
    }
}

#[derive(Debug, PartialEq)]
enum Part {
    All,
    Of(u64, u64),
    Outside,
}

/// The first and last byte asked for. What can't be made sense of is as if it weren't there, as HTTP has it.
fn part(range: Option<&str>, len: u64) -> Part {
    let Some((a, b)) = range.and_then(|r| r.strip_prefix("bytes=")).and_then(|r| r.split_once('-')) else {
        return Part::All;
    };
    let (a, b) = (a.trim(), b.trim());
    match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(a), Ok(b)) if b < a => Part::All,
        (Ok(a), _) if a >= len && (b.is_empty() || b.parse::<u64>().is_ok()) => Part::Outside,
        (Ok(a), Ok(b)) => Part::Of(a, b.min(len - 1)),
        (Ok(a), Err(_)) if b.is_empty() => Part::Of(a, len - 1),
        (Err(_), Ok(0)) if a.is_empty() => Part::Outside,
        (Err(_), Ok(_)) if a.is_empty() && len == 0 => Part::Outside,
        (Err(_), Ok(n)) if a.is_empty() => Part::Of(len.saturating_sub(n), len - 1),
        _ => Part::All,
    }
}

fn kind(p: &str) -> &'static str {
    match p.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).as_deref() {
        Some("mkv" | "mk3d") => "video/x-matroska",
        Some("mp4" | "m4v") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mov") => "video/quicktime",
        Some("avi") => "video/x-msvideo",
        Some("ts" | "m2ts" | "mts") => "video/mp2t",
        Some("mpg" | "mpeg") => "video/mpeg",
        Some("mp3") => "audio/mpeg",
        Some("flac") => "audio/flac",
        Some("m4a" | "m4b") => "audio/mp4",
        Some("ogg" | "opus") => "audio/ogg",
        _ => "application/octet-stream",
    }
}

fn say(c: &mut TcpStream, status: &str, more: &str, stay: bool) -> io::Result<()> {
    let stay = if stay { "keep-alive" } else { "close" };
    // A page in a browser has no business here.
    write!(c, "HTTP/1.1 {status}\r\n{more}Connection: {stay}\r\nX-Content-Type-Options: nosniff\r\n\r\n")
}

fn talk(c: TcpStream, port: u16, files: &Mutex<HashMap<String, PathBuf>>) -> io::Result<()> {
    c.set_nodelay(true)?;
    c.set_read_timeout(Some(Duration::from_secs(60)))?;
    c.set_write_timeout(Some(PAUSED))?;
    let mut out = c.try_clone()?;
    let mut r = BufReader::new(c);
    let none = "Content-Length: 0\r\n";
    loop {
        let q = match hear(&mut r) {
            Ok(Some(q)) => q,
            Ok(None) => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::InvalidData => return say(&mut out, "400 Bad Request", none, false),
            Err(e) => return Err(e),
        };
        // Else a web page could get here under a name of its own that leads to this computer.
        if q.host != format!("127.0.0.1:{port}") {
            return say(&mut out, "403 Forbidden", none, false);
        }
        let path = q.path.strip_prefix(&format!("http://127.0.0.1:{port}")).unwrap_or(&q.path);
        let path = path.split(['?', '#']).next().unwrap_or_default();
        let file = path.strip_prefix('/').and_then(|p| p.split_once('/')).and_then(|(secret, name)| {
            let f = hold(files).get(secret).cloned()?;
            (decode(name)? == file_name(&f)).then_some(f)
        });
        let Some(file) = file else {
            say(&mut out, "404 Not Found", none, q.stay)?;
            if q.stay { continue } else { return Ok(()) }
        };
        if q.how != "GET" && q.how != "HEAD" {
            return say(&mut out, "405 Method Not Allowed", "Allow: GET, HEAD\r\nContent-Length: 0\r\n", false);
        }
        let opened = File::open(&file).and_then(|f| {
            if disk::Metadata::is_dir(&f.metadata()?) { Err(io::ErrorKind::IsADirectory.into()) } else { Ok(f) }
        });
        let mut f = match opened {
            Ok(f) => f,
            Err(e) => {
                let s = match e.kind() {
                    io::ErrorKind::NotFound | io::ErrorKind::IsADirectory => "404 Not Found",
                    io::ErrorKind::PermissionDenied => "403 Forbidden",
                    _ => "502 Bad Gateway",
                };
                say(&mut out, s, none, q.stay)?;
                if q.stay { continue } else { return Ok(()) }
            }
        };
        let len = f.len;
        let (status, at, n, range) = match part(q.range.as_deref(), len) {
            Part::All => ("200 OK", 0, len, String::new()),
            Part::Of(a, b) => ("206 Partial Content", a, b - a + 1, format!("Content-Range: bytes {a}-{b}/{len}\r\n")),
            Part::Outside => {
                let more = format!("Content-Range: bytes */{len}\r\n{none}");
                say(&mut out, "416 Range Not Satisfiable", &more, q.stay)?;
                if q.stay { continue } else { return Ok(()) }
            }
        };
        let kind = kind(&file_name(&file));
        let more = format!("Content-Type: {kind}\r\nContent-Length: {n}\r\nAccept-Ranges: bytes\r\n{range}");
        say(&mut out, status, &more, q.stay)?;
        if q.how == "GET" {
            f.seek(SeekFrom::Start(at))?;
            // Closing before the promised length tells the other side that something went wrong.
            let mut buf = vec![0; 256 << 10];
            let mut left = n;
            while left > 0 {
                let k = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
                match f.read(&mut buf[..k])? {
                    0 => return Ok(()),
                    k => {
                        out.write_all(&buf[..k])?;
                        left -= k as u64;
                    }
                }
            }
        }
        if !q.stay {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        use Part::*;
        for (r, want) in [
            ("bytes=0-", Of(0, 9)),
            ("bytes=2-4", Of(2, 4)),
            ("bytes=2-99", Of(2, 9)),
            ("bytes=-3", Of(7, 9)),
            ("bytes=-99", Of(0, 9)),
            ("bytes=10-", Outside),
            ("bytes=-0", Outside),
            ("bytes=4-2", All),
            ("bytes=a-b", All),
            ("bytes=1-2,4-5", All),
            ("lines=1-2", All),
        ] {
            assert_eq!(part(Some(r), 10), want, "{r}");
        }
        assert_eq!(part(Some("bytes=0-"), 0), Outside);
        assert_eq!(part(Some("bytes=-5"), 0), Outside);
        assert_eq!(part(None, 0), All);
    }
}
