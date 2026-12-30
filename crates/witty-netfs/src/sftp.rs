//! SFTP, over SSH.

use std::io::{self, Read};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::join_all;
use russh::Disconnect;
use russh::client::{self, AuthResult, Handle, KeyboardInteractiveAuthResponse};
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate, load_secret_key};

use russh_sftp::client::RawSftpSession;
use russh_sftp::client::error::Error as Bad;
use russh_sftp::protocol::{FileAttributes, OpenFlags, SftpHandle, StatusCode};

use crate::pool::UNKNOWN_KEY;
use crate::{CONNECT, LONGEST_LIST, Site, Stat, Wire, err, exists, fill, listed, only_case, step_aside, wait};

struct Check {
    known: String,
    met: Arc<Mutex<String>>,
}

impl client::Handler for Check {
    type Error = russh::Error;

    async fn check_server_key(&mut self, k: &PublicKeyOrCertificate) -> Result<bool, russh::Error> {
        let print = match k {
            PublicKeyOrCertificate::PublicKey { key, .. } => key.fingerprint(HashAlg::Sha256).to_string(),
            PublicKeyOrCertificate::Certificate(c) => c.public_key().fingerprint(HashAlg::Sha256).to_string(),
        };
        let ok = print == self.known;
        *crate::pool::hold(&self.met) = print;
        Ok(ok)
    }
}

pub struct Sftp {
    ssh: Handle<Check>,
    ftp: RawSftpSession,
    /// The file last read from, and its handle.
    open: Option<(String, SftpHandle)>,
}

fn why(e: Bad) -> io::Error {
    use io::ErrorKind as I;
    match e {
        Bad::Status(s) => match s.status_code {
            StatusCode::NoSuchFile => I::NotFound.into(),
            StatusCode::PermissionDenied => err(I::PermissionDenied, "The server says this account may not do that"),
            StatusCode::NoConnection | StatusCode::ConnectionLost => I::ConnectionReset.into(),
            StatusCode::OpUnsupported => err(I::Unsupported, "The server can't do that"),
            _ if s.error_message.is_empty() => err(I::Other, "The server refused, without saying why"),
            _ => err(I::Other, format!("The server refused: {}", crate::said(&s.error_message))),
        },
        Bad::Timeout => err(I::TimedOut, "The server stopped answering"),
        Bad::IO(s) => err(I::ConnectionReset, format!("The connection was lost ({s})")),
        // What the library gives when its other end is gone.
        Bad::UnexpectedBehavior(s) => err(I::ConnectionReset, s),
        e => err(I::Other, e.to_string()),
    }
}

fn stat(a: &FileAttributes) -> Stat {
    let t = a.file_type();
    Stat { dir: t.is_dir(), link: t.is_symlink(), len: a.len(), modified: a.modified().ok() }
}

const PIECE: usize = 32 << 10;
const AT_ONCE: usize = 32;

impl Sftp {
    pub fn open(s: &Site) -> io::Result<Sftp> {
        let met = Arc::new(Mutex::new(String::new()));
        let check = Check { known: s.host_key.trim().to_owned(), met: met.clone() };
        let mut conf = client::Config::default();
        conf.keepalive_interval = Some(Duration::from_secs(20));
        conf.nodelay = true;
        let conf = Arc::new(conf);
        let host = s.host.trim().trim_matches(['[', ']']).to_owned();
        let port = s.port();
        let to = async {
            tokio::time::timeout(CONNECT, client::connect(conf, (host, port), check))
                .await
                .unwrap_or(Err(russh::Error::ConnectionTimeout))
        };
        let mut ssh = wait(to, |e| {
            let k = crate::pool::hold(&met).clone();
            if k.is_empty() {
                err(io::ErrorKind::NotConnected, format!("The server can't be reached ({e})"))
            } else if s.host_key.trim().is_empty() {
                err(io::ErrorKind::PermissionDenied, format!("{UNKNOWN_KEY}{k}"))
            } else {
                err(
                    io::ErrorKind::PermissionDenied,
                    format!(
                        "The server's key is not the one you trusted. If the server wasn't set up again, someone may be \
                         posing as it. Its key now is {k}"
                    ),
                )
            }
        })?;
        let user = s.user.clone();
        let auth = |e: russh::Error| err(io::ErrorKind::PermissionDenied, format!("Signing in failed ({e})"));
        let ok = if s.key_file.trim().is_empty() {
            match wait(ssh.authenticate_password(user.clone(), s.password.clone()), auth)? {
                AuthResult::Success => true,
                // Many servers ask for the same password as a question.
                AuthResult::Failure { .. } => wait(ask(&mut ssh, user, &s.password), auth)?,
            }
        } else {
            let pass = Some(s.password.as_str()).filter(|p| !p.is_empty());
            let key = load_secret_key(s.key_file.trim(), pass)
                .map_err(|e| err(io::ErrorKind::InvalidInput, format!("The key file can't be used ({e})")))?;
            let hash = wait(ssh.best_supported_rsa_hash(), auth)?.flatten();
            wait(ssh.authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), hash)), auth)?.success()
        };
        if !ok {
            return Err(err(io::ErrorKind::PermissionDenied, "The server didn't accept the name, password or key"));
        }
        let lost = |e: russh::Error| err(io::ErrorKind::ConnectionReset, e.to_string());
        let ch = wait(ssh.channel_open_session(), lost)?;
        wait(ch.request_subsystem(true, "sftp"), lost)?;
        // It starts a task of its own, so it has to be made where those run.
        let ftp = wait(async { Ok::<_, Bad>(RawSftpSession::new(ch.into_stream())) }, why)?;
        ftp.set_timeout(40);
        wait(ftp.init(), |_| err(io::ErrorKind::Unsupported, "This server allows SSH, but not SFTP"))?;
        Ok(Sftp { ssh, ftp, open: None })
    }

    fn there(&self, p: &str) -> io::Result<bool> {
        match wait(self.ftp.lstat(p), why) {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    fn mv(&mut self, from: &str, to: &str) -> io::Result<()> {
        wait(self.ftp.rename(from, to), why).map(drop)
    }
}

async fn ask(ssh: &mut Handle<Check>, user: String, password: &str) -> Result<bool, russh::Error> {
    let mut r = ssh.authenticate_keyboard_interactive_start(user, None).await?;
    for _ in 0..4 {
        match r {
            KeyboardInteractiveAuthResponse::Success => return Ok(true),
            KeyboardInteractiveAuthResponse::Failure { .. } => return Ok(false),
            KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => {
                let a = prompts.iter().map(|_| password.to_owned()).collect();
                r = ssh.authenticate_keyboard_interactive_respond(a).await?;
            }
        }
    }
    Ok(false)
}

impl Drop for Sftp {
    fn drop(&mut self) {
        let _ = self.ftp.close_session();
        let _ = wait(self.ssh.disconnect(Disconnect::ByApplication, "", ""), |e| io::Error::other(e.to_string()));
    }
}

impl Wire for Sftp {
    fn list(&mut self, dir: &str) -> io::Result<Vec<(String, Stat)>> {
        let h = wait(self.ftp.opendir(dir), why)?.handle;
        let mut out = Vec::new();
        let mut size = 0;
        let r = loop {
            // Pages count too, empty ones the most, or a server could send those for ever.
            if size > LONGEST_LIST {
                break Err(crate::too_long());
            }
            let page = wait(async { Ok::<_, Bad>(self.ftp.readdir(h.clone()).await) }, why);
            match page {
                Ok(Ok(n)) => {
                    size += if n.files.is_empty() { 1 << 20 } else { 1000 };
                    size += n.files.iter().map(|f| f.filename.len() as u64 + 64).sum::<u64>();
                    out.extend(
                        n.files
                            .iter()
                            // A name that isn't UTF-8 can't be written back as it was, so it isn't offered.
                            .filter_map(|f| {
                                Some((std::str::from_utf8(f.filename.as_bytes()).ok()?.to_owned(), stat(&f.attrs)))
                            }),
                    )
                }
                Ok(Err(Bad::Status(s))) if s.status_code == StatusCode::Eof => break Ok(out),
                Ok(Err(e)) => break Err(why(e)),
                Err(e) => break Err(e),
            }
        };
        let _ = wait(self.ftp.close(h), why);
        r.map(|mut l: Vec<(String, Stat)>| {
            l.retain(|(n, _)| n != "." && n != "..");
            l
        })
    }

    fn stat(&mut self, p: &str) -> io::Result<Stat> {
        Ok(stat(&wait(self.ftp.lstat(p), why)?.attrs))
    }

    fn mkdir(&mut self, p: &str) -> io::Result<()> {
        match wait(self.ftp.mkdir(p, FileAttributes::empty()), why) {
            Err(e) if e.kind() == io::ErrorKind::Other && self.there(p)? => Err(exists()),
            r => r.map(drop),
        }
    }

    fn remove_file(&mut self, p: &str) -> io::Result<()> {
        wait(self.ftp.remove(p), why).map(drop)
    }

    fn remove_dir(&mut self, p: &str) -> io::Result<()> {
        wait(self.ftp.rmdir(p), why).map(drop)
    }

    fn rename(&mut self, from: &str, to: &str, replace: bool) -> io::Result<()> {
        let taken = self.there(to)?;
        // On a server that ignores capitals, the file itself answers to the new name.
        let same = taken && only_case(from, to) && !listed(self, to)?;
        if taken && !replace && !same {
            // Servers should refuse by themselves, and not all do.
            return Err(exists());
        }
        if taken {
            match wait(self.ftp.posix_rename(from, to), why) {
                Err(e) if e.kind() == io::ErrorKind::Unsupported => {}
                r => return r.map(drop),
            }
            if !same {
                if stat(&wait(self.ftp.lstat(to), why)?.attrs).dir {
                    return Err(io::ErrorKind::IsADirectory.into());
                }
                return step_aside(self, from, to, Sftp::mv);
            }
        }
        match self.mv(from, to) {
            Err(e) if e.kind() == io::ErrorKind::Other => {
                if !same && self.there(to)? && self.there(from)? {
                    return Err(exists());
                }
                Err(err(e.kind(), format!("{e}. The two folders may be on different disks there")))
            }
            r => r,
        }
    }

    fn read_at(&mut self, p: &str, at: u64, len: usize) -> io::Result<Vec<u8>> {
        if self.open.as_ref().is_none_or(|(o, _)| o != p) {
            if let Some((o, _)) = self.open.clone() {
                self.release(&o);
            }
            let h = wait(self.ftp.open(p, OpenFlags::READ, FileAttributes::empty()), why)?.handle;
            self.open = Some((p.to_owned(), h));
        }
        let Some((_, h)) = &self.open else { return Ok(Vec::new()) };
        let mut out = Vec::with_capacity(len);
        while out.len() < len {
            // Many small questions under way at once: one at a time would crawl over a long distance.
            let left = len - out.len();
            let begin = at + out.len() as u64;
            let asks = (0..left.div_ceil(PIECE).min(AT_ONCE)).map(|i| {
                let off = i * PIECE;
                self.ftp.read(h.clone(), begin + off as u64, PIECE.min(left - off) as u32)
            });
            for r in wait(async { Ok::<_, Bad>(join_all(asks).await) }, why)? {
                match r {
                    Ok(d) => {
                        let want = PIECE.min(len - out.len());
                        let short = d.data.len() < want;
                        out.extend_from_slice(&d.data[..d.data.len().min(want)]);
                        if short {
                            return Ok(out);
                        }
                    }
                    Err(Bad::Status(s)) if s.status_code == StatusCode::Eof => return Ok(out),
                    Err(e) => return Err(why(e)),
                }
            }
        }
        Ok(out)
    }

    fn put(&mut self, p: &str, from: &mut dyn Read, _: Option<u64>) -> io::Result<u64> {
        let how = OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE;
        let h = match wait(self.ftp.open(p, how, FileAttributes::empty()), why) {
            Err(e) if e.kind() == io::ErrorKind::Other && self.there(p)? => return Err(exists()),
            r => r?.handle,
        };
        let mut n = 0u64;
        let mut buf = vec![0; PIECE * AT_ONCE];
        let done = loop {
            let k = match fill(from, &mut buf) {
                Ok(0) => break Ok(n),
                Ok(k) => k,
                Err(e) => break Err(e),
            };
            let all = buf[..k]
                .chunks(PIECE)
                .enumerate()
                .map(|(i, c)| self.ftp.write(h.clone(), n + (i * PIECE) as u64, c.to_vec()));
            let r = wait(async { join_all(all).await.into_iter().collect::<Result<Vec<_>, _>>() }, why);
            if let Err(e) = r {
                break Err(e);
            }
            n += k as u64;
        };
        let closed = wait(self.ftp.close(h), why);
        done.and_then(|n| closed.map(|_| n))
    }

    fn release(&mut self, p: &str) {
        if self.open.as_ref().is_some_and(|(o, _)| crate::within(o, p))
            && let Some((_, h)) = self.open.take()
        {
            let _ = wait(self.ftp.close(h), why);
        }
    }

    fn alive(&mut self) -> bool {
        // Any answer will do.
        let quick = tokio::time::Duration::from_secs(5);
        let ask = async { tokio::time::timeout(quick, self.ftp.realpath(".")).await };
        matches!(wait(ask, |_| io::ErrorKind::TimedOut.into()), Ok(Ok(_) | Err(Bad::Status(_))))
    }
}
