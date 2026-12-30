//! WebDAV, over HTTP or HTTPS.

use std::io::{self, Read};
use std::time::{Duration, SystemTime};

use roxmltree::{Document, ParsingOptions};
use ureq::http::{Request, Response};
use ureq::tls::TlsConfig;
use ureq::{Agent, Body, BodyReader, SendBody, Timeout};

use crate::{
    CONNECT, LONGEST_LIST, PATIENCE, Scheme, Site, Stat, Wire, beside, err, exists, listed, name, only_case, utc,
};

/// A whole file on its way, from a server that can't send a part of one.
struct Run {
    path: String,
    at: u64,
    body: BodyReader<'static>,
}

pub struct Dav {
    net: Agent,
    /// `https://nas:5006`
    origin: String,
    sign_in: Option<String>,
    run: Option<Run>,
}

/// Tags and texts in one answer. A real list at its longest has fewer; tiny tags alone would take gigabytes.
const MOST_TAGS: u32 = 4_000_000;

const ASK: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<propfind xmlns="DAV:"><prop><resourcetype/><getcontentlength/><getlastmodified/></prop></propfind>"#;

fn why(e: ureq::Error) -> io::Error {
    use io::ErrorKind as I;
    let away = |s: String| err(I::NotConnected, format!("The server can't be reached ({s})"));
    let s = e.to_string();
    if s.contains("certificate") {
        return err(I::PermissionDenied, format!("The server's certificate can't be trusted ({s})"));
    }
    match e {
        ureq::Error::Io(e) => match e.kind() {
            I::WouldBlock | I::TimedOut => err(I::TimedOut, "The server stopped answering"),
            I::ConnectionRefused | I::HostUnreachable | I::NetworkUnreachable => away(s),
            // The file being sent, not the connection.
            I::InvalidInput => e,
            k => err(k, format!("The connection was lost ({e})")),
        },
        ureq::Error::Timeout(Timeout::Connect | Timeout::Resolve) => away(s),
        ureq::Error::Timeout(_) => err(I::TimedOut, "The server stopped answering"),
        ureq::Error::ConnectionFailed | ureq::Error::HostNotFound => away(s),
        ureq::Error::BodyExceedsLimit(_) => crate::too_long(),
        _ => err(I::Other, s),
    }
}

fn refused(code: u16) -> io::Error {
    use io::ErrorKind as I;
    match code {
        401 | 407 => err(I::PermissionDenied, "The server didn't accept the name or password"),
        403 => err(I::PermissionDenied, "The server says this account may not do that"),
        // 409 is a folder missing above it.
        404 | 409 | 410 => I::NotFound.into(),
        405 | 501 => err(I::Unsupported, "The server can't do that, or this address isn't WebDAV"),
        412 => exists(),
        423 => err(I::ResourceBusy, "Another program or person has this file open"),
        507 => err(I::StorageFull, "The server's disk is full"),
        c => err(I::Other, format!("The server refused (HTTP {c})")),
    }
}

/// `/Videos/A b.mkv` as `/Videos/A%20b.mkv`.
pub(crate) fn encode(p: &str) -> String {
    let mut s = String::with_capacity(p.len() + 16);
    for b in p.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => s.push(b as char),
            _ => s.push_str(&format!("%{b:02X}")),
        }
    }
    s
}

pub(crate) fn decode(p: &str) -> Option<String> {
    let b = p.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let d = |c: u8| (c as char).to_digit(16);
            out.push((d(*b.get(i + 1)?)? * 16 + d(*b.get(i + 2)?)?) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = c.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - c.len()));
        for i in 0..4 {
            s.push(if i <= c.len() { A[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    s
}

/// `Sun, 06 Nov 1994 08:49:37 GMT`
fn moment(s: &str) -> Option<SystemTime> {
    let mut w = s.split([' ', ':', '-', ',']).filter(|x| !x.is_empty()).skip(1);
    let d = w.next()?.parse().ok()?;
    let m = w.next()?;
    let m = "JanFebMarAprMayJunJulAugSepOctNovDec".find(m.get(..3)?)? as i64 / 3 + 1;
    let mut n = || w.next()?.parse::<i64>().ok();
    utc(n()?, m, d, n()?, n()?, n()?)
}

/// "HTTP/1.1 404 Not Found"
fn code(s: &str) -> u16 {
    s.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(500)
}

struct Entry {
    /// Decoded, without a slash at its end.
    path: String,
    stat: Stat,
    /// A file whose length the server left out.
    unsure: bool,
}

type Node<'a, 'b> = roxmltree::Node<'a, 'b>;

fn is(n: Node, s: &str) -> bool {
    n.tag_name().name() == s && n.tag_name().namespace() == Some("DAV:")
}

fn text<'a>(n: Node<'a, '_>, s: &str) -> Option<&'a str> {
    n.children().find(|c| is(*c, s)).and_then(|c| c.text()).map(str::trim)
}

fn xml(s: &str) -> io::Result<Document<'_>> {
    Document::parse_with_options(s, ParsingOptions { nodes_limit: MOST_TAGS, ..Default::default() }).map_err(
        |e| match e {
            roxmltree::Error::NodesLimitReached => crate::too_long(),
            _ => err(
                io::ErrorKind::InvalidData,
                format!("The server's answer can't be read ({})", crate::said(&e.to_string())),
            ),
        },
    )
}

fn entries(s: &str) -> io::Result<Vec<Entry>> {
    let doc = xml(s)?;
    let mut out = Vec::new();
    for r in doc.root_element().children().filter(|n| is(*n, "response")) {
        if text(r, "status").is_some_and(|s| code(s) >= 400) {
            continue;
        }
        let href = text(r, "href").unwrap_or_default();
        // It may be a whole address.
        let href = match href.split_once("://") {
            Some((_, h)) if !href.starts_with('/') => h.find('/').map_or("/", |i| &h[i..]),
            _ => href,
        };
        let href = href.split(['?', '#']).next().unwrap_or_default().trim_end_matches('/');
        let Some(path) = decode(if href.is_empty() { "/" } else { href }) else { continue };
        let mut e = Entry { path, stat: Stat::default(), unsure: true };
        for p in r.children().filter(|n| is(*n, "propstat")) {
            if text(p, "status").is_some_and(|s| code(s) >= 300) {
                continue;
            }
            for p in p.children().filter(|n| is(*n, "prop")) {
                if p.children().filter(|n| is(*n, "resourcetype")).any(|n| n.children().any(|c| is(c, "collection"))) {
                    e.stat.dir = true;
                }
                if let Some(n) = text(p, "getcontentlength").and_then(|n| n.parse().ok()) {
                    e.stat.len = n;
                    e.unsure = false;
                }
                e.stat.modified = e.stat.modified.or(text(p, "getlastmodified").and_then(moment));
            }
        }
        if e.stat.dir {
            e.stat.len = 0;
            e.unsure = false;
        }
        out.push(e);
    }
    Ok(out)
}

/// A finished answer. One with several inside is an error when any of them is.
fn done(mut r: Response<Body>) -> io::Result<()> {
    let c = r.status().as_u16();
    if c == 207 {
        let s = r.body_mut().with_config().limit(LONGEST_LIST).read_to_string().map_err(why)?;
        let doc = xml(&s)?;
        let bad: Vec<u16> = doc
            .descendants()
            .filter(|n| is(*n, "status"))
            .map(|n| code(n.text().unwrap_or_default()))
            .filter(|c| *c >= 300)
            .collect();
        // 424 only says that another one failed.
        return match bad.iter().find(|c| **c != 424).or(bad.first()) {
            Some(c) => Err(refused(*c)),
            None => Ok(()),
        };
    }
    // Read to its end, or the connection can't be used again.
    let _ = io::copy(&mut r.body_mut().as_reader().take(64 << 10), &mut io::sink());
    match c {
        200..=299 => Ok(()),
        300..=399 => Err(err(io::ErrorKind::Other, "The server points to another address for this")),
        c => Err(refused(c)),
    }
}

/// Gives exactly as many bytes as were promised, or fails.
struct Exact<'a> {
    from: &'a mut dyn Read,
    len: Option<u64>,
    n: u64,
}

impl Read for Exact<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let k = self.from.read(b)?;
        self.n += k as u64;
        if self.len.is_some_and(|l| self.n > l || (k == 0 && !b.is_empty() && self.n < l)) {
            return Err(err(io::ErrorKind::InvalidInput, "The file changed while it was being copied"));
        }
        Ok(k)
    }
}

impl Dav {
    pub fn open(s: &Site) -> io::Result<Dav> {
        let safe = s.scheme == Scheme::Davs;
        let host = s.host.trim();
        let host = if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host.to_owned() };
        let mut origin = format!("{}://{host}", if safe { "https" } else { "http" });
        if s.port() != s.scheme.port() {
            origin.push_str(&format!(":{}", s.port()));
        }
        let conf = Agent::config_builder()
            .user_agent("MediaRenamer/0.1")
            // With a part of a file, packed contents would be no use.
            .accept_encoding("identity")
            .http_status_as_error(false)
            .allow_non_standard_methods(true)
            // Followed by hand, so that a password never goes elsewhere.
            .max_redirects(0)
            .timeout_resolve(Some(CONNECT))
            .timeout_connect(Some(CONNECT))
            .timeout_recv_response(Some(PATIENCE))
            .timeout_per_read(Some(PATIENCE))
            .timeout_per_write(Some(PATIENCE))
            .tls_config(TlsConfig::builder().disable_verification(s.any_certificate).build())
            .build();
        let sign_in = (!s.user.is_empty() || !s.password.is_empty())
            .then(|| format!("Basic {}", base64(format!("{}:{}", s.user, s.password).as_bytes())));
        let mut d = Dav { net: Agent::new_with_config(conf), origin, sign_in, run: None };
        let (_, p) =
            crate::split(&s.root()).ok_or_else(|| err(io::ErrorKind::InvalidInput, "That address can't be read"))?;
        match d.stat(&p) {
            // That folder may be missing. The server and the password are fine.
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(d),
        }
    }

    fn url(&self, p: &str, dir: bool) -> String {
        format!("{}{}{}", self.origin, encode(p), if dir && p != "/" { "/" } else { "" })
    }

    fn request(&self, how: &str, url: &str, heads: &[(&str, &str)]) -> ureq::http::request::Builder {
        let mut b = Request::builder().method(how).uri(url);
        if let Some(s) = &self.sign_in {
            b = b.header("Authorization", s);
        }
        for (k, v) in heads {
            b = b.header(*k, *v);
        }
        b
    }

    fn send(&self, how: &str, url: &str, heads: &[(&str, &str)], body: &str) -> io::Result<Response<Body>> {
        let b = self.request(how, url, heads);
        let bad = |e: ureq::http::Error| err(io::ErrorKind::InvalidInput, e.to_string());
        if body.is_empty() {
            self.net.run(b.body(()).map_err(bad)?).map_err(why)
        } else {
            self.net.run(b.body(body).map_err(bad)?).map_err(why)
        }
    }

    /// For questions only. Goes along when the server points elsewhere on itself, as many do for a missing slash.
    fn ask(&self, how: &str, url: String, heads: &[(&str, &str)], body: &str) -> io::Result<Response<Body>> {
        let mut url = url;
        for _ in 0..4 {
            let r = self.send(how, &url, heads, body)?;
            if !matches!(r.status().as_u16(), 301 | 302 | 307 | 308) {
                return Ok(r);
            }
            let to = r.headers().get("location").and_then(|l| l.to_str().ok()).unwrap_or_default().to_owned();
            url = self.here(&to).ok_or_else(|| {
                err(
                    io::ErrorKind::Other,
                    format!("The server points to another address: {}. Use that one instead", crate::said(&to)),
                )
            })?;
        }
        Err(err(io::ErrorKind::Other, "The server sends us in circles"))
    }

    /// An address on this very server, or nothing.
    fn here(&self, to: &str) -> Option<String> {
        if to.starts_with('/') && !to.starts_with("//") {
            return Some(format!("{}{to}", self.origin));
        }
        let usual = if self.origin.starts_with("https") { ":443" } else { ":80" };
        let i = to.find("://")? + 3;
        let end = to[i..].find(['/', '?', '#']).map_or(to.len(), |j| i + j);
        let (o, rest) = to.split_at(end);
        let o = o.strip_suffix(usual).unwrap_or(o);
        o.eq_ignore_ascii_case(&self.origin)
            .then(|| format!("{}{}", self.origin, if rest.is_empty() { "/" } else { rest }))
    }

    fn look(&self, p: &str, deep: bool) -> io::Result<Vec<Entry>> {
        let heads = [("Depth", if deep { "1" } else { "0" }), ("Content-Type", "application/xml; charset=utf-8")];
        let mut r = self.ask("PROPFIND", self.url(p, deep), &heads, ASK)?;
        match r.status().as_u16() {
            207 => {}
            200..=299 => return Err(err(io::ErrorKind::Unsupported, "This address answers, but not as WebDAV")),
            c => return Err(refused(c)),
        }
        let s = r.body_mut().with_config().limit(LONGEST_LIST).read_to_string().map_err(why)?;
        entries(&s)
    }

    fn send_file(&self, p: &str, heads: &[(&str, &str)], from: &mut Exact) -> io::Result<Response<Body>> {
        let mut b = self.request("PUT", &self.url(p, false), heads);
        if let Some(n) = from.len {
            b = b.header("Content-Length", n.to_string());
        }
        let r = b.body(SendBody::from_reader(from)).map_err(|e| err(io::ErrorKind::InvalidInput, e.to_string()))?;
        self.net.run(r).map_err(why)
    }

    fn there(&mut self, p: &str) -> io::Result<Option<Stat>> {
        match self.stat(p) {
            Ok(s) => Ok(Some(s)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn mv(&mut self, from: &str, to: &str, dir: bool, over: bool) -> io::Result<()> {
        let dest = self.url(to, dir);
        let heads = [("Destination", dest.as_str()), ("Overwrite", if over { "T" } else { "F" })];
        done(self.send("MOVE", &self.url(from, dir), &heads, "")?)
    }

    /// Like `mv`, and when the answer is lost it looks at what became of it.
    fn mv_sure(&mut self, from: &str, to: &str, dir: bool) -> io::Result<()> {
        match self.mv(from, to, dir, false) {
            Err(e) if crate::pool::lost(&e) => match (self.there(from)?.is_some(), self.there(to)?.is_some()) {
                (false, true) => Ok(()),
                (true, false) => self.mv(from, to, dir, false),
                _ => Err(e),
            },
            r => r,
        }
    }

    /// To such a server the new name is taken, by the very file. So it goes by way of another name.
    fn change_case(&mut self, from: &str, to: &str, dir: bool) -> io::Result<()> {
        let mid = beside(to);
        self.mv_sure(from, &mid, dir)?;
        let Err(e) = self.mv_sure(&mid, to, dir) else { return Ok(()) };
        for _ in 0..3 {
            if self.mv_sure(&mid, from, dir).is_ok() {
                return Err(e);
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        Err(err(io::ErrorKind::Other, format!("{e}. The file is now called {}", name(&mid))))
    }
}

impl Wire for Dav {
    fn list(&mut self, dir: &str) -> io::Result<Vec<(String, Stat)>> {
        let mut all = self.look(dir, true)?;
        // The folder itself is among them. Behind a proxy its path may be another, but it is the shortest.
        let me = all.iter().position(|e| e.path == dir).or_else(|| {
            let parts = |e: &Entry| e.path.split('/').filter(|x| !x.is_empty()).count();
            (0..all.len()).min_by_key(|i| parts(&all[*i]))
        });
        if let Some(i) = me
            && !all.swap_remove(i).stat.dir
        {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        Ok(all.into_iter().map(|e| (name(&e.path).to_owned(), e.stat)).collect())
    }

    fn stat(&mut self, p: &str) -> io::Result<Stat> {
        let mut e = self.look(p, false)?.into_iter().next().ok_or(io::ErrorKind::NotFound)?;
        if e.unsure {
            let r = self.ask("HEAD", self.url(p, false), &[], "")?;
            let n = r.headers().get("content-length").and_then(|n| n.to_str().ok()?.parse().ok());
            e.stat.len = n
                .filter(|_| r.status().is_success())
                .ok_or_else(|| err(io::ErrorKind::Unsupported, "The server doesn't say how long this file is"))?;
        }
        Ok(e.stat)
    }

    fn mkdir(&mut self, p: &str) -> io::Result<()> {
        match done(self.send("MKCOL", &self.url(p, true), &[], "")?) {
            Err(e) if e.kind() == io::ErrorKind::Unsupported && self.there(p)?.is_some() => Err(exists()),
            r => r,
        }
    }

    fn remove_file(&mut self, p: &str) -> io::Result<()> {
        // Here a folder would go with everything in it.
        if self.stat(p)?.dir {
            return Err(io::ErrorKind::IsADirectory.into());
        }
        done(self.send("DELETE", &self.url(p, false), &[], "")?)
    }

    fn remove_dir(&mut self, p: &str) -> io::Result<()> {
        // And here too, so it has to be seen to be empty.
        if p == "/" || !self.list(p)?.is_empty() {
            return Err(io::ErrorKind::DirectoryNotEmpty.into());
        }
        done(self.send("DELETE", &self.url(p, true), &[], "")?)
    }

    fn rename(&mut self, from: &str, to: &str, replace: bool) -> io::Result<()> {
        let s = self.stat(from)?;
        if from == to {
            return Ok(());
        }
        // Asked first, for servers that don't heed `Overwrite`.
        let t = self.there(to)?;
        if t.is_some() && only_case(from, to) && !listed(self, to)? {
            // With `Overwrite: T`, a server would delete the file to make room for itself.
            return self.change_case(from, to, s.dir);
        }
        match t {
            Some(_) if !replace => Err(exists()),
            // It would go with everything in it.
            Some(t) if t.dir => Err(io::ErrorKind::IsADirectory.into()),
            t => self.mv(from, to, s.dir, replace && t.is_some()),
        }
    }

    fn read_at(&mut self, p: &str, at: u64, len: usize) -> io::Result<Vec<u8>> {
        let mut out = Vec::with_capacity(len);
        if len == 0 {
            return Ok(out);
        }
        let lost = |e: io::Error| why(ureq::Error::from(e));
        if self.run.as_ref().is_none_or(|r| r.path != p || r.at != at) {
            self.run = None;
            let range = format!("bytes={at}-{}", at + len as u64 - 1);
            let r = self.ask("GET", self.url(p, false), &[("Range", &range)], "")?;
            match r.status().as_u16() {
                206 => {
                    let from = r.headers().get("content-range").and_then(|v| v.to_str().ok()).unwrap_or_default();
                    if !from.starts_with(&format!("bytes {at}-")) {
                        return Err(err(io::ErrorKind::InvalidData, "The server sent another part of the file"));
                    }
                    let mut b = r.into_body().into_reader();
                    b.by_ref().take(len as u64).read_to_end(&mut out).map_err(lost)?;
                    // Read to its end, or the connection can't be used again.
                    let _ = b.read(&mut [0; 1]);
                    return Ok(out);
                }
                // The whole file. Drop what comes before, and keep it going for the next question.
                200 => {
                    let mut body = r.into_body().into_reader();
                    io::copy(&mut body.by_ref().take(at), &mut io::sink()).map_err(lost)?;
                    self.run = Some(Run { path: p.to_owned(), at, body });
                }
                416 => return Ok(out),
                c => return Err(refused(c)),
            }
        }
        let Some(run) = self.run.as_mut() else { return Ok(out) };
        let got = run.body.by_ref().take(len as u64).read_to_end(&mut out);
        run.at += out.len() as u64;
        if got.is_err() || out.len() < len {
            self.run = None;
        }
        got.map_err(lost)?;
        Ok(out)
    }

    fn put(&mut self, p: &str, from: &mut dyn Read, len: Option<u64>) -> io::Result<u64> {
        // Asked first, for servers that don't heed `If-None-Match`.
        if self.there(p)?.is_some() {
            return Err(exists());
        }
        let mut from = Exact { from, len, n: 0 };
        // The server gets to refuse before anything is sent. A few don't know that way of asking.
        let heads = [("If-None-Match", "*"), ("Expect", "100-continue")];
        let mut r = self.send_file(p, &heads, &mut from)?;
        if r.status().as_u16() == 417 && from.n == 0 {
            r = self.send_file(p, &heads[..1], &mut from)?;
        }
        done(r)?;
        let n = from.n;
        if len.is_some_and(|l| l != n) || self.stat(p)?.len != n {
            return Err(err(io::ErrorKind::Other, "The file didn't arrive whole"));
        }
        Ok(n)
    }

    fn release(&mut self, p: &str) {
        if self.run.as_ref().is_some_and(|r| crate::within(&r.path, p)) {
            self.run = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let odd = "/A b#c%d;e+f/日本 🎬?.mkv";
        assert_eq!(encode("/A b;+%"), "/A%20b%3B%2B%25");
        assert_eq!(decode(&encode(odd)).as_deref(), Some(odd));
        assert_eq!(decode("%zz"), None);
        assert_eq!(decode("%4"), None);
        assert_eq!(decode("%FF"), None);
        for (a, b) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg==")] {
            assert_eq!(base64(a.as_bytes()), b);
        }
        assert_eq!(moment("Sun, 06 Nov 1994 08:49:37 GMT"), utc(1994, 11, 6, 8, 49, 37));
    }

    #[test]
    fn stays_here() {
        let d = Dav { net: Agent::new_with_defaults(), origin: "http://nas".into(), sign_in: None, run: None };
        assert_eq!(d.here("/a/").as_deref(), Some("http://nas/a/"));
        assert_eq!(d.here("http://NAS:80/a/").as_deref(), Some("http://nas/a/"));
        for other in ["//evil/a", "http://nas.evil/a", "https://nas/a", "http://nas:81/a", "http://nas@evil/a", "a"] {
            assert_eq!(d.here(other), None, "{other}");
        }
    }

    #[test]
    fn answers() {
        let s = r#"<?xml version="1.0"?><D:multistatus xmlns:D="DAV:" xmlns:x="other">
            <D:response><D:href>http://nas/v/</D:href><D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype>
            </D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>
            <D:response><D:href>/v/A%20%23.mkv</D:href><D:propstat><D:prop><D:resourcetype/><x:getcontentlength>9
            </x:getcontentlength><D:getcontentlength>5</D:getcontentlength></D:prop><D:status>HTTP/1.1 200 OK</D:status>
            </D:propstat><D:propstat><D:prop><D:getlastmodified/></D:prop><D:status>HTTP/1.1 404 Not Found</D:status>
            </D:propstat></D:response></D:multistatus>"#;
        let e = entries(s).unwrap();
        assert_eq!((e[0].path.as_str(), e[0].stat.dir), ("/v", true));
        assert_eq!((e[1].path.as_str(), e[1].stat.dir, e[1].stat.len, e[1].unsure), ("/v/A #.mkv", false, 5, false));
    }
}
