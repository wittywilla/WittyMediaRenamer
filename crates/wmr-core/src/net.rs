//! Requests to the lookup services: one agent, a polite pace for each, and answers kept while the app runs.
//!
//! Every address is checked before it is asked, those a service redirects to as well: https only, a public name, and no
//! key goes to a host it wasn't meant for.

use std::collections::HashMap;
use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

const AGENT: &str = "MediaRenamer/0.1";
const HOPS: usize = 6;
/// Answers kept, by their size as text. In memory they take several times that.
const KEEP: usize = 48 << 20;

fn config() -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        // Followed by hand, so that each one is checked.
        .max_redirects(0)
        .max_redirects_will_error(false)
        .user_agent(AGENT)
}

static HTTP: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::with_parts(config().https_only(true).build(), DefaultConnector::default(), Public::default())
});

#[derive(Default)]
struct Kept {
    answers: HashMap<String, Value>,
    size: usize,
}

static KEPT: LazyLock<Mutex<Kept>> = LazyLock::new(Mutex::default);
/// Pictures that many titles share, and why one couldn't be had.
type Pictures = HashMap<String, Result<Vec<u8>, String>>;
static PICTURES: LazyLock<Mutex<Pictures>> = LazyLock::new(Mutex::default);
static LAST: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Mutex::default);

/// Looks names up, and refuses those that lead into the person's own network.
#[derive(Debug, Default)]
struct Public(DefaultResolver);

impl Resolver for Public {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let found = self.0.resolve(uri, config, timeout)?;
        // With a proxy it is the proxy's own address that is looked up, and that is often this computer.
        if config.proxy().is_none() && found.iter().any(|a| is_local(a.ip())) {
            return Err(ureq::Error::Io(std::io::Error::other("its name leads to an address on the local network")));
        }
        Ok(found)
    }
}

/// Whether an address is on this computer or its own network rather than the internet.
pub fn is_local(ip: IpAddr) -> bool {
    let four = |a: Ipv4Addr| {
        let [x, y, z, _] = a.octets();
        a.is_private()
            || a.is_loopback()
            || a.is_link_local()
            || a.is_multicast()
            || x == 0
            || x >= 240
            || (x == 100 && (64..128).contains(&y))
            || (x, y, z) == (192, 0, 0)
    };
    match ip {
        IpAddr::V4(a) => four(a),
        IpAddr::V6(a) => {
            let s = a.segments();
            let inner = |hi: u16, lo: u16| Ipv4Addr::from((u32::from(hi) << 16) | u32::from(lo));
            a == Ipv6Addr::LOCALHOST
                || a == Ipv6Addr::UNSPECIFIED
                || a.is_multicast()
                || s[0] & 0xfe00 == 0xfc00
                || s[0] & 0xffc0 == 0xfe80
                || s[0] & 0xffc0 == 0xfec0
                // Older addresses inside newer ones.
                || (s[..5] == [0; 5] && (s[5] == 0xffff || s[5] == 0) && four(inner(s[6], s[7])))
                || (s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] && four(inner(s[6], s[7])))
                || (s[0] == 0x2002 && four(inner(s[1], s[2])))
        }
    }
}

/// Whether an address may be asked: https, a public name, no name or password in it. Says why not.
pub fn check_url(url: &str) -> Result<(), String> {
    let rest = match url.get(..8) {
        Some(h) if h.eq_ignore_ascii_case("https://") => &url[8..],
        _ => return Err("only https addresses are fetched".into()),
    };
    if url.len() > 8192 || url.chars().any(|c| c.is_control() || c.is_whitespace() || c == '\\') {
        return Err("it isn't a proper address".into());
    }
    let all = rest.split(['/', '?', '#']).next().unwrap_or("");
    if all.contains('@') {
        return Err("it has a user's name in it".into());
    }
    if all.starts_with('[') {
        return Err("it is a number, not a name".into());
    }
    let name = match all.split_once(':') {
        Some((n, "443")) => n,
        Some(_) => return Err("it asks for an unusual port".into()),
        None => all,
    };
    let name = name.strip_suffix('.').unwrap_or(name).to_ascii_lowercase();
    let label = |l: &str| !l.is_empty() && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if name.len() > 253 || !name.split('.').all(label) {
        return Err("it isn't a proper address".into());
    }
    // 127.0.0.1 can also be written 2130706433, 0x7f.1 or 0177.1.
    let last = name.rsplit('.').next().unwrap_or("");
    if last.starts_with("0x") || last.bytes().all(|b| b.is_ascii_digit()) {
        return Err("it is a number, not a name".into());
    }
    const HOME: [&str; 9] =
        ["localhost", "local", "internal", "intranet", "lan", "home", "corp", "localdomain", "arpa"];
    if !name.contains('.') || HOME.contains(&last) {
        return Err("it leads to the local network".into());
    }
    Ok(())
}

/// Where an answer sends us, as a whole address.
fn join(base: &str, to: &str) -> String {
    let to = to.trim().split('#').next().unwrap_or("");
    let low = to.to_ascii_lowercase();
    // An old link to a host that has https as well.
    if low.starts_with("http://") {
        return format!("https://{}", &to[7..]);
    }
    // Whole already, or of another sort (`file:`), which the check then refuses.
    if to.split(['/', '?']).next().is_some_and(|s| s.contains(':')) {
        return to.to_owned();
    }
    let root = format!("https://{}", host(base));
    if let Some(r) = to.strip_prefix("//") {
        return format!("https://{r}");
    }
    if to.starts_with('/') {
        return format!("{root}{to}");
    }
    let path = base.split(['?', '#']).next().unwrap_or(base);
    match path.rfind('/').filter(|i| *i > 8) {
        Some(i) => format!("{}{to}", &path[..=i]),
        None => format!("{root}/{to}"),
    }
}

pub fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char)
        } else {
            out.push_str(&format!("%{b:02X}"))
        }
    }
    out
}

fn host(url: &str) -> &str {
    url.split(['/', '?', '#']).nth(2).unwrap_or("")
}

/// Waits its turn: some services take one request a second.
fn pace(url: &str) {
    let gap = match host(url) {
        "musicbrainz.org" | "coverartarchive.org" => 1100,
        "api.tvmaze.com" => 520,
        "rest.opensubtitles.org" | "api.opensubtitles.com" | "api.gestdown.info" | "chaptersdb.com" => 400,
        "api.subdl.com" | "dl.subdl.com" | "api.subsource.net" => 1000,
        "graphql.anilist.co" => 2100,
        // They answer "too many" after a quick burst.
        "www.wikidata.org" | "commons.wikimedia.org" | "upload.wikimedia.org" | "thumb.wikimedia.org" => 500,
        _ => 50,
    };
    let gap = Duration::from_millis(gap);
    let wait = {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let at = last.get(host(url)).map_or(now, |t| (*t + gap).max(now));
        last.insert(host(url).to_owned(), at);
        at - now
    };
    std::thread::sleep(wait);
}

fn said(url: &str, status: u16) -> String {
    let who = host(url);
    match status {
        401 | 403 => format!("{who} didn't accept the key. Check it in Settings"),
        404 => format!("{who} has nothing there"),
        406 | 429 => format!("{who} says that's enough requests for now. Try again later"),
        s if s >= 500 => format!("{who} is having trouble ({s})"),
        s => format!("{who} answered with {s}"),
    }
}

pub struct Ask<'a> {
    pub url: &'a str,
    pub headers: &'a [(&'a str, &'a str)],
    pub body: Option<Value>,
}

/// A problem's text without the address and the keys that were sent: some errors repeat them.
fn hide(ask: &Ask<'_>, url: &str, text: &str) -> String {
    let mut t = text.replace(ask.url, "[address]").replace(url, "[address]");
    let query = [ask.url, url].into_iter().filter_map(|u| u.split_once('?')).flat_map(|(_, q)| q.split('&'));
    let values = query.filter_map(|kv| kv.split_once('=')).filter(|(k, _)| k.contains("key")).map(|(_, v)| v);
    let headers = ask.headers.iter().flat_map(|(_, v)| v.split(' '));
    for v in values.chain(headers).filter(|v| v.len() > 5 && *v != "Bearer" && *v != "application/json") {
        t = t.replace(v, "[key hidden]");
    }
    crate::text::printable(&t)
}

fn send(ask: &Ask<'_>, url: &str, post: bool, keys: bool) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    let headers = if keys { ask.headers } else { &[] };
    #[cfg(debug_assertions)]
    let (http, url) = match fake::instead_of(url) {
        Some((a, u)) => (a, u),
        None => (HTTP.clone(), url.to_owned()),
    };
    #[cfg(not(debug_assertions))]
    let http = &*HTTP;
    if post && let Some(b) = &ask.body {
        headers.iter().fold(http.post(url), |r, (k, v)| r.header(*k, *v)).send_json(b)
    } else {
        headers.iter().fold(http.get(url), |r, (k, v)| r.header(*k, *v)).call()
    }
}

/// Up to `most` bytes of an answer.
pub fn fetch(ask: &Ask<'_>, most: u64) -> Result<Vec<u8>, String> {
    let mut problem = String::new();
    for attempt in 0..4u32 {
        if attempt > 0 && !is_faked() {
            std::thread::sleep(Duration::from_millis(900 * 2u64.pow(attempt - 1)));
        }
        let mut url = ask.url.to_owned();
        let mut post = ask.body.is_some();
        let mut hops = 0;
        let res = loop {
            check_url(&url).map_err(|e| {
                if hops == 0 { e } else { format!("{} sent us to an address that isn't used: {e}", host(ask.url)) }
            })?;
            if !is_faked() {
                pace(&url);
            }
            let res = match send(ask, &url, post, host(&url).eq_ignore_ascii_case(host(ask.url))) {
                Ok(r) => r,
                Err(e) => break Err(e),
            };
            let status = res.status().as_u16();
            let to = res.headers().get("location").and_then(|l| l.to_str().ok());
            let (301 | 302 | 303 | 307 | 308, Some(to)) = (status, to) else { break Ok(res) };
            hops += 1;
            if hops > HOPS {
                return Err(format!("{} keeps sending us on", host(ask.url)));
            }
            let next = join(&url, to);
            if status < 307 {
                post = false;
            } else if post && !host(&next).eq_ignore_ascii_case(host(ask.url)) {
                // What is posted can hold a key or a password.
                return Err(format!("{} wanted what was sent to go to another host", host(ask.url)));
            }
            url = next;
        };
        let mut res = match res {
            Ok(r) => r,
            Err(e) => {
                problem = format!("{} can't be reached ({})", host(ask.url), hide(ask, &url, &e.to_string()));
                continue;
            }
        };
        let status = res.status().as_u16();
        if status == 429 || status >= 500 {
            problem = said(&url, status);
            continue;
        }
        if status >= 300 {
            return Err(said(&url, status));
        }
        let mut out = Vec::new();
        res.body_mut().with_config().limit(most + 1).reader().take(most + 1).read_to_end(&mut out).map_err(
            |e| match e.to_string() {
                s if s.contains("limit") => "the answer is too large".into(),
                s => hide(ask, &url, &s),
            },
        )?;
        if out.len() as u64 > most {
            return Err("the answer is too large".into());
        }
        return Ok(out);
    }
    Err(problem)
}

/// JSON, asked for once while the app runs.
pub fn json(url: &str, headers: &[(&str, &str)]) -> Result<Value, String> {
    ask_json(&Ask { url, headers, body: None })
}

pub fn ask_json(ask: &Ask<'_>) -> Result<Value, String> {
    let key = format!("{}\n{}", ask.url, ask.body.as_ref().map(Value::to_string).unwrap_or_default());
    if let Some(v) = KEPT.lock().unwrap_or_else(|e| e.into_inner()).answers.get(&key) {
        return Ok(v.clone());
    }
    let b = fetch(ask, 32 << 20)?;
    // serde_json goes no deeper than 128 levels, so nesting can't use up the stack.
    let v: Value =
        serde_json::from_slice(&b).map_err(|_| format!("{} gave an answer that can't be read", host(ask.url)))?;
    let mut k = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if k.size + b.len() > KEEP {
        *k = Kept::default();
    }
    k.size += b.len();
    k.answers.insert(key, v.clone());
    Ok(v)
}

/// A picture, checked to be one, of a size that can be opened safely.
pub fn picture(url: &str) -> Result<Vec<u8>, String> {
    let b = fetch(&Ask { url, headers: &[], body: None }, 15 << 20)?;
    let Some(ext) = witty_format::edit::picture_ext(&b) else {
        return Err("that isn't a JPEG, PNG or WebP picture".into());
    };
    witty_format::archive::check_member(&format!("images/picture{ext}"), &b).map_err(|e| e.to_string())?;
    Ok(b)
}

/// The same, kept while the app runs: every show of a network has its logo.
pub fn kept_picture(url: &str) -> Result<Vec<u8>, String> {
    if let Some(b) = PICTURES.lock().unwrap_or_else(|e| e.into_inner()).get(url) {
        return b.clone();
    }
    let b = picture(url);
    let mut all = PICTURES.lock().unwrap_or_else(|e| e.into_inner());
    let size = |b: &Result<Vec<u8>, String>| b.as_ref().map_or(100, Vec::len);
    if all.values().map(size).sum::<usize>() + size(&b) > 48 << 20 {
        all.clear();
    }
    all.insert(url.to_owned(), b.clone());
    b
}

/// Forgets what was asked, for "try again" and for a changed key.
pub fn forget() {
    *KEPT.lock().unwrap_or_else(|e| e.into_inner()) = Kept::default();
    PICTURES.lock().unwrap_or_else(|e| e.into_inner()).clear();
    crate::companies::forget();
}

fn is_faked() -> bool {
    #[cfg(debug_assertions)]
    return fake::on();
    #[cfg(not(debug_assertions))]
    false
}

/// For tests, and only in debug builds: a server on this computer that answers for every service. All checks are made
/// on the real address first; then `https://host/path` is asked as `/host/path` there.
#[cfg(debug_assertions)]
#[doc(hidden)]
pub mod fake {
    use std::sync::{LazyLock, Mutex};

    static PORT: Mutex<Option<u16>> = Mutex::new(None);
    static HERE: LazyLock<ureq::Agent> = LazyLock::new(|| super::config().proxy(None).build().into());

    pub fn answer_from(port: Option<u16>) {
        *PORT.lock().unwrap_or_else(|e| e.into_inner()) = port;
        super::forget();
    }
    pub(super) fn on() -> bool {
        PORT.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }
    pub(super) fn instead_of(url: &str) -> Option<(ureq::Agent, String)> {
        let port = (*PORT.lock().unwrap_or_else(|e| e.into_inner()))?;
        Some((HERE.clone(), format!("http://127.0.0.1:{port}/{}", &url[8..])))
    }
}
