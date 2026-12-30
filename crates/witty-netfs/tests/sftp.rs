//! SFTP against the Mac's own `sshd`, run as the user with a configuration and keys of its own in a temporary folder.
//! It can't check passwords that way, so for those there is a small server in here. That one minds capitals, as Linux
//! does, and can do without the newer way to rename.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use common::*;
use russh::keys::{Algorithm, PrivateKey};
use russh::server::{Auth, ChannelOpenHandle, Msg, Response, Server as _, Session};
use russh::{Channel, ChannelId, MethodKind, MethodSet};
use russh_sftp::protocol::{
    Attrs, Data, File, FileAttributes, Handle, Name, OpenFlags, Packet, SftpHandle, SftpString, Status, StatusCode,
};
use tempfile::TempDir;
use witty_netfs::{Scheme, Site, UNKNOWN_KEY, disk, test};

struct Sshd {
    dir: TempDir,
    port: u16,
    child: Mutex<Option<Child>>,
}

fn keygen(at: &Path, kind: &str, pass: &str) {
    let ok = Command::new("/usr/bin/ssh-keygen")
        .args(["-q", "-t", kind, "-N", pass, "-C", "test", "-f"])
        .arg(at)
        .status()
        .unwrap();
    assert!(ok.success());
}

impl Sshd {
    fn new() -> Option<Sshd> {
        if !cfg!(target_os = "macos") || !Path::new("/usr/sbin/sshd").exists() {
            eprintln!("SKIPPED: no sshd here");
            return None;
        }
        // Without the detour through a link, as the server shows it.
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().canonicalize().unwrap();
        fs::create_dir(at.join("files")).unwrap();
        for (n, kind, pass) in [
            ("host", "ed25519", ""),
            ("host2", "ed25519", ""),
            ("plain", "ed25519", ""),
            ("locked", "ed25519", "open: sesame"),
            ("rsa", "rsa", ""),
            ("ecdsa", "ecdsa", "x"),
            ("stranger", "ed25519", ""),
        ] {
            keygen(&at.join(n), kind, pass);
        }
        let all = ["plain", "locked", "rsa", "ecdsa"].map(|n| fs::read_to_string(at.join(format!("{n}.pub"))).unwrap());
        fs::write(at.join("people"), all.concat()).unwrap();
        let s = Sshd { dir, port: free_port(), child: Mutex::default() };
        s.start("host");
        Some(s)
    }

    fn path(&self, n: &str) -> PathBuf {
        self.dir.path().canonicalize().unwrap().join(n)
    }

    fn start(&self, key: &str) {
        let conf = format!(
            "ListenAddress 127.0.0.1\nPort {}\nHostKey \"{}\"\nAuthorizedKeysFile \"{}\"\nPidFile none\nStrictModes no\n\
             UsePAM no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nSubsystem sftp internal-sftp\n\
             MaxStartups 100\nPerSourcePenalties no\n",
            self.port,
            self.path(key).display(),
            self.path("people").display()
        );
        fs::write(self.path("conf"), conf).unwrap();
        let log = fs::File::create(self.path("log")).unwrap();
        let c = Command::new("/usr/sbin/sshd")
            .args(["-D", "-e", "-f"])
            .arg(self.path("conf"))
            .stdin(Stdio::null())
            .stderr(log)
            .spawn()
            .unwrap();
        *self.child.lock().unwrap() = Some(c);
        wait_for(self.port);
    }

    fn stop(&self) {
        if let Some(mut c) = self.child.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    /// With the key of the server trusted already, as after a person said yes.
    fn site(&self, port: u16) -> Site {
        let user = String::from_utf8(Command::new("/usr/bin/id").arg("-un").output().unwrap().stdout).unwrap();
        let mut s = Site {
            scheme: Scheme::Sftp,
            host: "127.0.0.1".into(),
            port,
            user: user.trim().into(),
            path: self.path("files").to_str().unwrap().into(),
            key_file: self.path("plain").to_str().unwrap().into(),
            ..Site::default()
        };
        s.host_key = unknown(&s);
        s
    }
}

impl Drop for Sshd {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The key that comes with the question.
fn unknown(s: &Site) -> String {
    let e = test(&Site { host_key: String::new(), ..s.clone() }).unwrap_err().to_string();
    let k = e.strip_prefix(UNKNOWN_KEY).unwrap_or_else(|| panic!("{e}"));
    assert!(k.starts_with("SHA256:"), "{k}");
    k.to_owned()
}

#[test]
fn all() {
    let Some(d) = Sshd::new() else { return };
    let far = add(&d.site(d.port));
    all_is_well(&far, &d.path("files"));
}

#[cfg(unix)]
#[test]
fn links() {
    let Some(d) = Sshd::new() else { return };
    let far = add(&d.site(d.port));
    // A link has the length of its own words. Taken for the file, a copy would be cut short.
    let near = d.path("files");
    fs::write(near.join("whole"), noise(1000)).unwrap();
    std::os::unix::fs::symlink("whole", near.join("link")).unwrap();
    assert!(disk::metadata(far.join("link")).unwrap().is_symlink());
    let here = tempfile::tempdir().unwrap();
    assert!(disk::copy(far.join("link"), here.path().join("x")).is_err());
    assert!(!here.path().join("x").exists());
    disk::rename(far.join("link"), far.join("link 2")).unwrap();
    assert_eq!(fs::read_link(near.join("link 2")).unwrap(), Path::new("whole"));
}

#[test]
fn trouble() {
    let Some(d) = Sshd::new() else { return };
    let r = Relay::new(d.port, &[]);
    let s = d.site(r.port);
    let far = add(&s);
    // Is it there, and rename.
    lost_answers(&far, &d.path("files"), &r, || Lose::Nth(2));
    gone_and_back(&far, &d.path("files"), &s, || r.stop(), || r.start());
}

#[test]
fn keys() {
    let Some(d) = Sshd::new() else { return };
    let s = d.site(d.port);
    let with = |key: &str, pass: &str| {
        test(&Site { key_file: d.path(key).to_str().unwrap().into(), password: pass.into(), ..s.clone() })
    };
    assert_eq!(with("plain", "").unwrap(), 0);
    assert_eq!(with("locked", "open: sesame").unwrap(), 0);
    assert_eq!(with("rsa", "").unwrap(), 0);
    assert_eq!(with("ecdsa", "x").unwrap(), 0);
    assert_eq!(with("stranger", "").unwrap_err().kind(), ErrorKind::PermissionDenied);
    for pass in ["", "wrong"] {
        let e = with("locked", pass).unwrap_err();
        assert!(e.kind() == ErrorKind::InvalidInput && e.to_string().contains("key file"), "{e}");
    }
    assert!(with("missing", "").unwrap_err().to_string().contains("key file"));

    let said = Command::new("/usr/bin/ssh-keygen").args(["-l", "-f"]).arg(d.path("host.pub")).output().unwrap();
    assert!(String::from_utf8(said.stdout).unwrap().contains(&s.host_key));
    // The server has another key all at once.
    d.stop();
    d.start("host2");
    let e = test(&s).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::PermissionDenied);
    let e = e.to_string();
    assert!(!e.starts_with(UNKNOWN_KEY) && e.contains("not the one you trusted") && e.contains("SHA256:"), "{e}");
    assert_ne!(unknown(&s), s.host_key);
    assert_eq!(test(&Site { port: free_port(), ..s }).unwrap_err().kind(), ErrorKind::NotConnected);
}

/// Files by path, folders with nothing in them.
type Disk = Arc<Mutex<BTreeMap<String, Option<Vec<u8>>>>>;

#[derive(Clone)]
struct Small {
    disk: Disk,
    how: MethodKind,
    /// Knows `posix-rename`.
    newer: bool,
    /// A name nothing can be renamed to.
    cursed: Arc<Mutex<Option<String>>>,
    channel: Arc<Mutex<Option<Channel<Msg>>>>,
}

impl russh::server::Server for Small {
    type Handler = Small;
    fn new_client(&mut self, _: Option<std::net::SocketAddr>) -> Small {
        Small { channel: Arc::default(), ..self.clone() }
    }
}

impl russh::server::Handler for Small {
    type Error = russh::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, russh::Error> {
        let ok = self.how == MethodKind::Password && user == "me" && password == "secret";
        Ok(if ok { Auth::Accept } else { Auth::reject() })
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        user: &str,
        _: &str,
        said: Option<Response<'a>>,
    ) -> Result<Auth, russh::Error> {
        if self.how != MethodKind::KeyboardInteractive || user != "me" {
            return Ok(Auth::reject());
        }
        Ok(match said {
            None => Auth::Partial {
                name: "".into(),
                instructions: "".into(),
                prompts: vec![("Password: ".into(), false)].into(),
            },
            Some(mut r) => match r.next() {
                Some(w) if &w[..] == b"secret" => Auth::Accept,
                _ => Auth::reject(),
            },
        })
    }

    async fn channel_open_session(
        &mut self,
        c: Channel<Msg>,
        reply: ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), russh::Error> {
        *self.channel.lock().unwrap() = Some(c);
        reply.accept().await;
        Ok(())
    }

    async fn subsystem_request(&mut self, id: ChannelId, name: &str, s: &mut Session) -> Result<(), russh::Error> {
        let c = self.channel.lock().unwrap().take();
        match c {
            Some(c) if name == "sftp" => {
                s.channel_success(id)?;
                russh_sftp::server::run(c.into_stream(), Files { of: self.clone(), told: false }).await;
            }
            _ => s.channel_failure(id)?,
        }
        Ok(())
    }
}

struct Files {
    of: Small,
    /// The one folder being listed has been told.
    told: bool,
}

fn text(s: &SftpString) -> String {
    String::from_utf8(s.as_bytes().to_vec()).unwrap()
}

fn attrs(f: &Option<Vec<u8>>) -> FileAttributes {
    let mut a = FileAttributes { mtime: Some(1_700_000_000), atime: Some(1_700_000_000), ..FileAttributes::empty() };
    a.size = Some(f.as_ref().map_or(0, |d| d.len() as u64));
    a.permissions = Some(if f.is_some() { 0o100_644 } else { 0o040_755 });
    a
}

fn fine(id: u32) -> Result<Status, StatusCode> {
    Ok(Status { id, status_code: StatusCode::Ok, error_message: String::new(), language_tag: String::new() })
}

impl Files {
    fn mv(&self, from: &str, to: &str, over: bool) -> Result<(), StatusCode> {
        let mut d = self.of.disk.lock().unwrap();
        if !d.contains_key(from) {
            return Err(StatusCode::NoSuchFile);
        }
        let cursed = self.of.cursed.lock().unwrap().take_if(|c| c == to).is_some();
        if cursed || (!over && d.contains_key(to)) {
            return Err(StatusCode::Failure);
        }
        let f = d.remove(from).unwrap();
        d.insert(to.into(), f);
        Ok(())
    }
}

impl russh_sftp::server::Handler for Files {
    type Error = StatusCode;

    fn unimplemented(&self) -> StatusCode {
        StatusCode::OpUnsupported
    }

    async fn lstat(&mut self, id: u32, p: SftpString) -> Result<Attrs, StatusCode> {
        let d = self.of.disk.lock().unwrap();
        Ok(Attrs { id, attrs: attrs(d.get(&text(&p)).ok_or(StatusCode::NoSuchFile)?) })
    }

    async fn opendir(&mut self, id: u32, p: SftpString) -> Result<Handle, StatusCode> {
        self.told = false;
        Ok(Handle { id, handle: p.into() })
    }

    async fn readdir(&mut self, id: u32, h: SftpHandle) -> Result<Name, StatusCode> {
        if h.as_bytes() == b"/empty" {
            return Ok(Name { id, files: Vec::new() });
        }
        if h.as_bytes() == b"/endless" {
            let files = (0..50).map(|i| File::new(format!("{i:02000}"), attrs(&None))).collect();
            return Ok(Name { id, files });
        }
        if std::mem::replace(&mut self.told, true) {
            return Err(StatusCode::Eof);
        }
        let dir = format!("{}/", String::from_utf8_lossy(h.as_bytes()).trim_end_matches('/'));
        let d = self.of.disk.lock().unwrap();
        let inside = |p: &str| p.strip_prefix(&dir).filter(|n| !n.is_empty() && !n.contains('/')).map(str::to_owned);
        let files = d.iter().filter_map(|(p, f)| Some(File::new(inside(p)?, attrs(f)))).collect();
        Ok(Name { id, files })
    }

    async fn open(&mut self, id: u32, p: SftpString, f: OpenFlags, _: FileAttributes) -> Result<Handle, StatusCode> {
        let mut d = self.of.disk.lock().unwrap();
        match d.contains_key(&text(&p)) {
            true if f.contains(OpenFlags::EXCLUDE) => return Err(StatusCode::Failure),
            false if !f.contains(OpenFlags::CREATE) => return Err(StatusCode::NoSuchFile),
            false => drop(d.insert(text(&p), Some(Vec::new()))),
            _ => {}
        }
        Ok(Handle { id, handle: p.into() })
    }

    async fn read(&mut self, id: u32, h: SftpHandle, at: u64, len: u32) -> Result<Data, StatusCode> {
        let d = self.of.disk.lock().unwrap();
        let p = String::from_utf8_lossy(h.as_bytes()).into_owned();
        let f = d.get(&p).and_then(|f| f.as_ref()).ok_or(StatusCode::NoSuchFile)?;
        let at = at as usize;
        if at >= f.len() {
            return Err(StatusCode::Eof);
        }
        // Less than asked for, as is a server's right.
        let end = f.len().min(at + (len as usize).min(20_000));
        Ok(Data { id, data: f[at..end].to_vec() })
    }

    async fn write(&mut self, id: u32, h: SftpHandle, at: u64, data: Vec<u8>) -> Result<Status, StatusCode> {
        let mut d = self.of.disk.lock().unwrap();
        let p = String::from_utf8_lossy(h.as_bytes()).into_owned();
        let f = d.get_mut(&p).and_then(|f| f.as_mut()).ok_or(StatusCode::NoSuchFile)?;
        let end = at as usize + data.len();
        f.resize(f.len().max(end), 0);
        f[at as usize..end].copy_from_slice(&data);
        fine(id)
    }

    async fn close(&mut self, id: u32, _: SftpHandle) -> Result<Status, StatusCode> {
        fine(id)
    }

    async fn remove(&mut self, id: u32, p: SftpString) -> Result<Status, StatusCode> {
        self.of.disk.lock().unwrap().remove(&text(&p)).ok_or(StatusCode::NoSuchFile)?;
        fine(id)
    }

    async fn rename(&mut self, id: u32, a: SftpString, b: SftpString) -> Result<Status, StatusCode> {
        self.mv(&text(&a), &text(&b), false)?;
        fine(id)
    }

    async fn extended(&mut self, id: u32, what: String, data: Vec<u8>) -> Result<Packet, StatusCode> {
        if !self.of.newer || what != "posix-rename@openssh.com" {
            return Err(StatusCode::OpUnsupported);
        }
        let (n, rest) = data.split_at(4);
        let (a, rest) = rest.split_at(u32::from_be_bytes(n.try_into().unwrap()) as usize);
        self.mv(&String::from_utf8_lossy(a), &String::from_utf8_lossy(&rest[4..]), true)?;
        fine(id).map(Packet::Status)
    }
}

impl Small {
    fn new(how: MethodKind, newer: bool) -> (Small, Site, tokio::runtime::Runtime) {
        let disk = Disk::default();
        disk.lock().unwrap().insert("/".into(), None);
        let s = Small { disk, how, newer, cursed: Arc::default(), channel: Arc::default() };
        let mut conf = russh::server::Config::default();
        conf.methods = MethodSet::from(&[how][..]);
        conf.auth_rejection_time = std::time::Duration::from_millis(50);
        conf.keys = vec![PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap()];
        let conf = Arc::new(conf);
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let port = free_port();
        let mut me = s.clone();
        rt.spawn(async move { me.run_on_address(conf, ("127.0.0.1", port)).await.unwrap() });
        wait_for(port);
        let mut site = Site {
            scheme: Scheme::Sftp,
            host: "127.0.0.1".into(),
            port,
            user: "me".into(),
            password: "secret".into(),
            ..Site::default()
        };
        site.host_key = unknown(&site);
        (s, site, rt)
    }

    fn put(&self, p: &str, s: &str) {
        self.disk.lock().unwrap().insert(p.into(), Some(s.into()));
    }

    /// All files and what is in them.
    fn all(&self) -> Vec<(String, String)> {
        let d = self.disk.lock().unwrap();
        d.iter().filter_map(|(p, f)| Some((p.clone(), String::from_utf8(f.clone()?).unwrap()))).collect()
    }
}

fn is(s: &Small, all: &[(&str, &str)]) {
    let all: Vec<_> = all.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    assert_eq!(s.all(), all);
}

#[test]
fn passwords() {
    for how in [MethodKind::Password, MethodKind::KeyboardInteractive] {
        let (_s, site, _rt) = Small::new(how, true);
        assert_eq!(test(&site).unwrap(), 0, "{how:?}");
        let e = test(&Site { password: "wrong".into(), ..site.clone() }).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::PermissionDenied, "{how:?}: {e}");
        assert!(test(&Site { user: "you".into(), ..site }).is_err());
    }
}

/// Where `a` and `A` are two files, a change of capitals may meet another one.
#[test]
fn capitals_are_two_files() {
    for newer in [true, false] {
        let (s, site, _rt) = Small::new(MethodKind::Password, newer);
        let far = add(&site);
        s.put("/film", "1");
        s.put("/Film", "2");
        assert_eq!(disk::rename(far.join("film"), far.join("Film")).unwrap_err().kind(), ErrorKind::AlreadyExists);
        is(&s, &[("/Film", "2"), ("/film", "1")]);
        disk::rename(far.join("film"), far.join("FILM")).unwrap();
        is(&s, &[("/FILM", "1"), ("/Film", "2")]);
        disk::replace(far.join("FILM"), far.join("Film")).unwrap();
        is(&s, &[("/Film", "1")]);
    }
}

/// Without the newer way, the old file is moved aside first. When it goes wrong then, it has to come back.
#[test]
fn replacing_goes_wrong() {
    let (s, site, _rt) = Small::new(MethodKind::Password, false);
    let far = add(&site);
    s.put("/new", "new");
    s.put("/old", "old");
    *s.cursed.lock().unwrap() = Some("/old".into());
    assert!(disk::replace(far.join("new"), far.join("old")).is_err());
    is(&s, &[("/new", "new"), ("/old", "old")]);
    disk::replace(far.join("new"), far.join("old")).unwrap();
    is(&s, &[("/old", "new")]);
}

/// A server may give less than asked for at any time, which isn't the end.
#[test]
fn short_answers() {
    let (s, site, _rt) = Small::new(MethodKind::Password, true);
    let far = add(&site);
    let here = tempfile::tempdir().unwrap();
    let data = noise(3_000_001);
    fs::write(here.path().join("a"), &data).unwrap();
    disk::copy(here.path().join("a"), far.join("a")).unwrap();
    assert!(s.disk.lock().unwrap()["/a"].as_ref().unwrap() == &data);
    disk::copy(far.join("a"), here.path().join("b")).unwrap();
    assert!(fs::read(here.path().join("b")).unwrap() == data);
}

#[test]
fn pause() {
    let Some(d) = Sshd::new() else { return };
    let r = Relay::new(d.port, &[]);
    after_a_pause(&add(&d.site(r.port)), &add(&d.site(d.port)), &d.path("files"), &r);
}

#[test]
fn endless_list() {
    let (_s, site, _rt) = Small::new(MethodKind::Password, true);
    for path in ["endless", "empty"] {
        let e = test(&Site { path: path.into(), ..site.clone() }).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::FileTooLarge, "{path}: {e}");
    }
}
