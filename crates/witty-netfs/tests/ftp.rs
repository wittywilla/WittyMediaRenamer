//! FTP and FTPS against `libunftp` on this computer, over a folder of its own.

mod common;

use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use common::*;
use libunftp::ServerBuilder;
use tempfile::TempDir;
use tokio::runtime::Runtime;
use unftp_core::auth::{AuthenticationError, Authenticator, Credentials, Principal};
use unftp_sbe_fs::Filesystem;
use witty_netfs::{Scheme, Site, disk, test};

#[derive(Debug)]
struct Door;

#[async_trait::async_trait]
impl Authenticator for Door {
    async fn authenticate(&self, user: &str, c: &Credentials) -> Result<Principal, AuthenticationError> {
        if user == "me@home" && c.password.as_deref() == Some("p@ss: word") {
            Ok(Principal { username: user.into() })
        } else {
            Err(AuthenticationError::BadPassword)
        }
    }
}

struct Ftp {
    dir: TempDir,
    port: u16,
    tls: Option<(PathBuf, PathBuf)>,
    /// All of the server runs in here, so with it goes every connection.
    rt: Mutex<Option<Runtime>>,
}

impl Ftp {
    fn new(tls: bool) -> Arc<Ftp> {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("files")).unwrap();
        let tls = tls.then(|| {
            let c = rcgen::generate_simple_self_signed(vec!["localhost".into(), "127.0.0.1".into()]).unwrap();
            let (cert, key) = (dir.path().join("cert.pem"), dir.path().join("key.pem"));
            fs::write(&cert, c.cert.pem()).unwrap();
            fs::write(&key, c.signing_key.serialize_pem()).unwrap();
            (cert, key)
        });
        let f = Arc::new(Ftp { dir, port: free_port(), tls, rt: Mutex::default() });
        f.start();
        f
    }

    fn near(&self) -> PathBuf {
        self.dir.path().join("files")
    }

    fn start(&self) {
        let near = self.near();
        let mut b = ServerBuilder::new(Box::new(move || Filesystem::new(near.clone()).unwrap()))
            .authenticator(Arc::new(Door))
            .passive_ports(49152..=65535);
        if let Some((c, k)) = &self.tls {
            b = b.ftps(c, k).ftps_required(true, true);
        }
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(3).enable_all().build().unwrap();
        // Building it needs a runtime around it.
        let at = format!("127.0.0.1:{}", self.port);
        rt.spawn(async move { b.build().unwrap().listen(at).await.unwrap() });
        wait_for(self.port);
        *self.rt.lock().unwrap() = Some(rt);
    }

    fn stop(&self) {
        if let Some(rt) = self.rt.lock().unwrap().take() {
            rt.shutdown_background();
        }
    }

    fn site(&self, port: u16) -> Site {
        Site {
            scheme: if self.tls.is_some() { Scheme::Ftps } else { Scheme::Ftp },
            host: "127.0.0.1".into(),
            port,
            user: "me@home".into(),
            password: "p@ss: word".into(),
            any_certificate: self.tls.is_some(),
            ..Site::default()
        }
    }
}

impl Drop for Ftp {
    fn drop(&mut self) {
        self.stop();
    }
}

#[test]
fn plain() {
    let f = Ftp::new(false);
    let far = add(&f.site(f.port));
    all_is_well(&far, &f.near());
}

/// This server demands that every transfer goes on with the TLS session of the connection, as many do.
#[test]
fn with_tls() {
    let f = Ftp::new(true);
    let far = add(&f.site(f.port));
    all_is_well(&far, &f.near());
}

/// As with vsftpd, which has only the old lists.
#[test]
fn old_lists() {
    let f = Ftp::new(false);
    let r = Relay::new(f.port, &["FEAT", "MLST", "MLSD", "OPTS"]);
    let far = add(&f.site(r.port));
    looks(&far, &f.near());
    renames(&far, &f.near());
    removes(&far, &f.near());
    many(&far, &f.near());
}

#[test]
fn no_way_into_the_middle() {
    let f = Ftp::new(false);
    let r = Relay::new(f.port, &["REST"]);
    copies(&add(&f.site(r.port)), &f.near());
}

#[test]
fn trouble() {
    let f = Ftp::new(false);
    let r = Relay::new(f.port, &[]);
    let far = add(&f.site(r.port));
    lost_answers(&far, &f.near(), &r, || Lose::To("RNTO"));
    let s = f.site(f.port);
    let far = add(&s);
    gone_and_back(&far, &f.near(), &s, || f.stop(), || f.start());
}

#[test]
fn trouble_with_tls() {
    let f = Ftp::new(true);
    let r = Relay::new(f.port, &[]);
    let far = add(&f.site(r.port));
    // Is it there, rename this, to that.
    lost_answers(&far, &f.near(), &r, || Lose::Nth(3));
}

#[test]
fn sign_in() {
    let f = Ftp::new(false);
    let s = f.site(f.port);
    assert_eq!(test(&s).unwrap(), 0);
    let bad = Site { password: "wrong".into(), ..s.clone() };
    assert_eq!(test(&bad).unwrap_err().kind(), ErrorKind::PermissionDenied);
    assert_eq!(test(&Site { port: free_port(), ..s.clone() }).unwrap_err().kind(), ErrorKind::NotConnected);
    // No falling back to an open connection.
    assert!(test(&Site { scheme: Scheme::Ftps, ..s.clone() }).unwrap_err().to_string().contains("TLS"));
    let far = add(&s);
    assert_eq!(disk::remove_file(far.join("a\r\nDELE b")).unwrap_err().kind(), ErrorKind::InvalidInput);

    let f = Ftp::new(true);
    let s = f.site(f.port);
    assert_eq!(test(&s).unwrap(), 0);
    let e = test(&Site { any_certificate: false, ..s }).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::PermissionDenied, "{e}");
    assert!(e.to_string().contains("certificate"), "{e}");
}

#[test]
fn pause() {
    let f = Ftp::new(false);
    let r = Relay::new(f.port, &[]);
    after_a_pause(&add(&f.site(r.port)), &add(&f.site(f.port)), &f.near(), &r);
}

/// A server out to do harm: its lists never end, and its words steer a terminal.
fn evil(endless: bool) -> Site {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            std::thread::spawn(move || {
                let r = BufReader::new(c.try_clone().unwrap());
                let _ = c.write_all(b"220 hi\r\n");
                let mut data = None;
                for l in r.lines().map_while(Result::ok) {
                    let a = match l.split(' ').next().unwrap() {
                        "USER" => "331 ok\r\n".into(),
                        "PASS" => "230 ok\r\n".into(),
                        "TYPE" | "OPTS" | "NOOP" => "200 ok\r\n".into(),
                        "FEAT" => "211-F\r\n MLST type*;size*;\r\n211 End\r\n".into(),
                        "PASV" => {
                            let d = TcpListener::bind("127.0.0.1:0").unwrap();
                            let p = d.local_addr().unwrap().port();
                            data = Some(d);
                            format!("227 ok (127,0,0,1,{},{})\r\n", p >> 8, p & 255)
                        }
                        "MLSD" if endless => {
                            let _ = c.write_all(b"150 go\r\n");
                            let mut d = data.take().unwrap().accept().unwrap().0;
                            let some = "type=file;size=1; film.mkv\r\n".repeat(2000);
                            while d.write_all(some.as_bytes()).is_ok() {}
                            "226 ok\r\n".into()
                        }
                        _ => "550 \x1b]0;owned\x07\x1b[2J\u{202e}bad\r\n".into(),
                    };
                    if c.write_all(a.as_bytes()).is_err() {
                        return;
                    }
                }
            });
        }
    });
    Site { scheme: Scheme::Ftp, host: "127.0.0.1".into(), port, ..Site::default() }
}

#[test]
fn servers_out_to_harm() {
    assert_eq!(test(&evil(true)).unwrap_err().kind(), ErrorKind::FileTooLarge);
    let e = test(&evil(false)).unwrap_err().to_string();
    assert!(e.contains("bad") && !e.contains(|c: char| c.is_control() || c == '\u{202e}'), "{e:?}");
}
