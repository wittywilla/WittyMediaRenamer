//! WebDAV against the Mac's own Apache with a configuration of its own, over a temporary folder. A few answers no good
//! server gives come from a small one in here.

mod common;

use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use common::*;
use tempfile::TempDir;
use witty_netfs::{Scheme, Site, disk, test};

const HTTPD: &str = "/usr/sbin/httpd";
const MODULES: &str = "/usr/libexec/apache2";

struct Dav {
    dir: TempDir,
    port: u16,
    tls: bool,
    child: Mutex<Option<Child>>,
}

impl Dav {
    fn new(tls: bool) -> Option<Dav> {
        if !cfg!(target_os = "macos") || !Path::new(HTTPD).exists() || !Path::new(MODULES).join("mod_dav.so").exists() {
            eprintln!("SKIPPED: no Apache with WebDAV here");
            return None;
        }
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().to_str().unwrap().to_owned();
        fs::create_dir(dir.path().join("files")).unwrap();
        let port = free_port();
        let hash = Command::new("/usr/sbin/htpasswd").args(["-nbB", "me@home", "p@ss: wörd"]).output().unwrap();
        fs::write(dir.path().join("people"), hash.stdout).unwrap();
        let mut conf = String::new();
        for m in [
            "mpm_event",
            "unixd",
            "authn_core",
            "authn_file",
            "authz_core",
            "authz_user",
            "auth_basic",
            "dav",
            "dav_fs",
            "dir",
            "ssl",
        ] {
            conf += &format!("LoadModule {m}_module {MODULES}/mod_{m}.so\n");
        }
        conf += &format!(
            "ServerRoot \"{at}\"\nServerName 127.0.0.1\nListen 127.0.0.1:{port}\nPidFile \"{at}/pid\"\n\
             DefaultRuntimeDir \"{at}\"\nMutex fcntl\nErrorLog \"{at}/log\"\nDavLockDB \"{at}/locks\"\n\
             StartServers 1\nDocumentRoot \"{at}/files\"\n<Directory \"{at}/files\">\nDav On\nAuthType Basic\n\
             AuthName x\nAuthUserFile \"{at}/people\"\nRequire valid-user\n</Directory>\n"
        );
        if tls {
            let c = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
            fs::write(dir.path().join("cert.pem"), c.cert.pem()).unwrap();
            fs::write(dir.path().join("key.pem"), c.signing_key.serialize_pem()).unwrap();
            conf += &format!(
                "SSLEngine on\nSSLCertificateFile \"{at}/cert.pem\"\nSSLCertificateKeyFile \"{at}/key.pem\"\n"
            );
        }
        fs::write(dir.path().join("conf"), conf).unwrap();
        let d = Dav { dir, port, tls, child: Mutex::default() };
        d.start();
        Some(d)
    }

    fn near(&self) -> PathBuf {
        self.dir.path().join("files")
    }

    fn start(&self) {
        let c = Command::new(HTTPD)
            .args(["-DFOREGROUND", "-f"])
            .arg(self.dir.path().join("conf"))
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        *self.child.lock().unwrap() = Some(c);
        wait_for(self.port);
    }

    fn stop(&self) {
        if let Some(mut c) = self.child.lock().unwrap().take() {
            // Asked to, it takes its helpers with it.
            let _ = Command::new("/bin/kill").args(["-TERM", &c.id().to_string()]).status();
            let _ = c.wait();
        }
    }

    fn site(&self, port: u16) -> Site {
        Site {
            scheme: if self.tls { Scheme::Davs } else { Scheme::Dav },
            host: "127.0.0.1".into(),
            port,
            user: "me@home".into(),
            password: "p@ss: wörd".into(),
            any_certificate: self.tls,
            ..Site::default()
        }
    }
}

impl Drop for Dav {
    fn drop(&mut self) {
        self.stop();
    }
}

#[test]
fn plain() {
    let Some(d) = Dav::new(false) else { return };
    all_is_well(&add(&d.site(d.port)), &d.near());
}

#[test]
fn with_tls() {
    let Some(d) = Dav::new(true) else { return };
    let s = d.site(d.port);
    let far = add(&s);
    looks(&far, &d.near());
    renames(&far, &d.near());
    copies(&far, &d.near());
    let e = test(&Site { any_certificate: false, ..s }).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::PermissionDenied, "{e}");
    assert!(e.to_string().contains("certificate"), "{e}");
}

#[test]
fn trouble() {
    let Some(d) = Dav::new(false) else { return };
    // Apache checks that a move stays on its own port, so the relay's has to be the one it knows.
    let r = Relay::new(d.port, &[]);
    let conf = d.dir.path().join("conf");
    let s = fs::read_to_string(&conf).unwrap();
    d.stop();
    fs::write(&conf, s.replace("ServerName 127.0.0.1", &format!("ServerName 127.0.0.1:{}", r.port))).unwrap();
    d.start();
    let s = d.site(r.port);
    let far = add(&s);
    lost_answers(&far, &d.near(), &r, || Lose::To("MOVE /"));
    // By way of another name, with each of the answers lost once.
    for (i, (a, b)) in [("d", "D"), ("D", "d")].into_iter().enumerate() {
        r.lose(Lose::To(if i == 0 { "MOVE /lost/d" } else { "MOVE /lost/renaming" }));
        let was = r.lost();
        disk::rename(far.join("lost").join(a), far.join("lost").join(b)).unwrap();
        assert_eq!(r.lost(), was + 1);
        assert_eq!(names(&d.near().join("lost")).into_iter().collect::<Vec<_>>(), [b]);
    }
    gone_and_back(&far, &d.near(), &s, || r.stop(), || r.start());
}

#[test]
fn sign_in() {
    let Some(d) = Dav::new(false) else { return };
    let s = d.site(d.port);
    assert_eq!(test(&s).unwrap(), 0);
    let bad = Site { password: "wrong".into(), ..s.clone() };
    assert_eq!(test(&bad).unwrap_err().kind(), ErrorKind::PermissionDenied);
    assert_eq!(test(&Site { port: free_port(), ..s }).unwrap_err().kind(), ErrorKind::NotConnected);
}

type Seen = Arc<Mutex<Vec<String>>>;

/// Answers each question with what `say` makes of it: the first line, then the headers. Keeps all it was asked.
fn odd(say: impl Fn(&str) -> String + Send + Sync + 'static) -> (Site, Seen) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let seen = Seen::default();
    let (all, say) = (seen.clone(), Arc::new(say));
    std::thread::spawn(move || {
        for c in l.incoming().map_while(Result::ok) {
            let (all, say) = (all.clone(), say.clone());
            std::thread::spawn(move || {
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut c = c;
                loop {
                    let mut head = String::new();
                    while !head.ends_with("\r\n\r\n") {
                        if r.read_line(&mut head).unwrap_or(0) == 0 {
                            return;
                        }
                    }
                    let n = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length: ")?.parse().ok());
                    all.lock().unwrap().push(head.clone());
                    if head.contains("100-continue") && !say(&head).starts_with("HTTP/1.1 417") {
                        c.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").unwrap();
                    }
                    let mut body = vec![0; if head.contains("100-continue") { 0 } else { n.unwrap_or(0) }];
                    r.read_exact(&mut body).unwrap();
                    if c.write_all(say(&head).as_bytes()).is_err() {
                        return;
                    }
                }
            });
        }
    });
    let s = Site {
        scheme: Scheme::Dav,
        host: "127.0.0.1".into(),
        port,
        user: "me".into(),
        password: "secret".into(),
        ..Site::default()
    };
    (s, seen)
}

fn answer(status: &str, body: &str) -> String {
    format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n{body}", body.len())
}

fn listing(all: &[(&str, Option<usize>)]) -> String {
    let mut s = String::from("<?xml version=\"1.0\"?><multistatus xmlns=\"DAV:\">");
    for (p, len) in all {
        let what = match len {
            Some(n) => format!("<resourcetype/><getcontentlength>{n}</getcontentlength>"),
            None => "<resourcetype><collection/></resourcetype>".into(),
        };
        s += &format!(
            "<response><href>{p}</href><propstat><prop>{what}</prop><status>HTTP/1.1 200 OK</status></propstat></response>"
        );
    }
    answer("207 Multi-Status", &(s + "</multistatus>"))
}

#[test]
fn the_password_goes_nowhere_else() {
    let (evil, evil_saw) = odd(|_| answer("200 OK", ""));
    let to = format!("http://127.0.0.1:{}/x/", evil.port);
    let (s, seen) = odd(move |_| format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n"));
    let e = test(&s).unwrap_err();
    assert!(e.to_string().contains("another address"), "{e}");
    assert!(seen.lock().unwrap()[0].contains("Basic bWU6c2VjcmV0"));
    assert!(seen.lock().unwrap()[0].contains("MediaRenamer/0.1"));
    assert!(evil_saw.lock().unwrap().is_empty());
}

#[test]
fn careless_servers() {
    // It takes no notice of `Range`, `Overwrite` or `If-None-Match`, and says yes to everything.
    let data: String = noise(3 << 20).iter().map(|b| (b'a' + b % 26) as char).collect();
    let body = data.clone();
    let (s, seen) = odd(move |h| {
        let (how, rest) = h.split_once(' ').unwrap();
        let path = rest.split(' ').next().unwrap();
        match how {
            "PROPFIND" if path == "/" && h.to_lowercase().contains("depth: 0") => listing(&[("/", None)]),
            "PROPFIND" if path == "/" => listing(&[("/", None), ("/a", Some(body.len())), ("/b", Some(1))]),
            "PROPFIND" if path == "/a" => listing(&[("/a", Some(body.len()))]),
            "PROPFIND" if path == "/b" => listing(&[("/b", Some(1))]),
            "PROPFIND" => answer("404 Not Found", ""),
            "GET" => answer("200 OK", &body),
            // The file is in use, which only shows inside.
            "MOVE" => answer(
                "207 Multi-Status",
                "<multistatus xmlns=\"DAV:\"><response><href>/a</href><status>HTTP/1.1 423 Locked</status></response>\
                 </multistatus>",
            ),
            "PUT" if h.contains("100-continue") => answer("417 Expectation Failed", ""),
            _ => answer("201 Created", ""),
        }
    });
    let far = add(&s);
    let asked = |w: &str| seen.lock().unwrap().iter().filter(|h| h.starts_with(w)).count();
    let mut f = disk::File::open(far.join("a")).unwrap();
    let mut all = String::new();
    f.read_to_string(&mut all).unwrap();
    assert!(all == data);
    assert_eq!(asked("GET"), 1, "it was fetched again and again");
    std::io::Seek::seek(&mut f, std::io::SeekFrom::Start(2_000_000)).unwrap();
    let mut b = [0; 100];
    f.read_exact(&mut b).unwrap();
    assert_eq!(b, data.as_bytes()[2_000_000..2_000_100]);

    assert_eq!(disk::rename(far.join("a"), far.join("b")).unwrap_err().kind(), ErrorKind::AlreadyExists);
    assert_eq!(asked("MOVE"), 0);
    assert_eq!(disk::rename(far.join("a"), far.join("c")).unwrap_err().kind(), ErrorKind::ResourceBusy);
    let here = tempfile::NamedTempFile::new().unwrap();
    assert_eq!(disk::copy(here.path(), far.join("b")).unwrap_err().kind(), ErrorKind::AlreadyExists);
    assert_eq!(asked("PUT"), 0);
    // It says it made the file, and there is none.
    assert!(disk::copy(here.path(), far.join("c")).is_err());
    assert_eq!(asked("PUT"), 2);
    assert!(disk::remove_dir(&far).is_err());
    assert_eq!(asked("DELETE"), 0);
}

#[test]
fn not_webdav() {
    let (s, _) = odd(|_| answer("200 OK", "<html>Hello"));
    assert!(test(&s).unwrap_err().to_string().contains("not as WebDAV"));
}

#[test]
fn servers_out_to_harm() {
    for body in [" ".repeat((64 << 20) + 1), format!("<a>{}</a>", "<b/>".repeat(4_000_000))] {
        let (site, _) = odd(move |_| answer("207 Multi-Status", &body));
        let e = test(&site).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::FileTooLarge, "{e}");
    }

    let (site, _) = odd(|_| answer("207 Multi-Status", &format!("<a></{}>", "x".repeat(5000))));
    let e = test(&site).unwrap_err().to_string();
    assert!(e.contains("can't be read") && e.len() < 500, "{e}");

    let (site, _) = odd(|_| {
        let to = "x".repeat(5000);
        format!("HTTP/1.1 302 Found\r\nLocation: http://elsewhere/{to}\r\nContent-Length: 0\r\n\r\n")
    });
    let e = test(&site).unwrap_err().to_string();
    assert!(e.contains("http://elsewhere/x") && e.len() < 500, "{e}");
}
