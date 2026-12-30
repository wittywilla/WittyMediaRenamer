//! SMB 2 and 3: Windows shares, Samba, most NAS. SMB 1 is left out: it is unsafe and switched off nearly everywhere.

use std::collections::HashMap;
use std::io::{self, Read};
use std::time::{Duration, Instant};

use smb2::client::stream::FileReader;
use smb2::types::status::NtStatus;
use smb2::{ClientConfig, DirectoryEntry, ErrorKind as K, RenameOptions, SmbClient, Tree};

use crate::{CONNECT, Site, Stat, Wire, count, err, fill, wait};

pub struct Smb {
    client: SmbClient,
    trees: HashMap<String, Tree>,
    /// The file last read from, and when.
    open: Option<(String, FileReader, Instant)>,
}

/// An open file shows what it was when it was opened, so one that lay unused this long is opened anew.
const FRESH: Duration = Duration::from_secs(3);
/// How much is written before the server has to put it on its disk. All at the end could take longer than we wait.
const PORTION: u64 = 64 << 20;

const NOT_SAME_DEVICE: u32 = 0xC000_00D4;
const QUOTA_EXCEEDED: u32 = 0xC000_0044;
const WRITE_PROTECTED: u32 = 0xC000_00A2;

fn why(e: smb2::Error) -> io::Error {
    use io::ErrorKind as I;
    match e.status() {
        Some(NtStatus::DIRECTORY_NOT_EMPTY) => return I::DirectoryNotEmpty.into(),
        Some(NtStatus::DELETE_PENDING) => return err(I::ResourceBusy, "The server is just removing this file"),
        Some(NtStatus(NOT_SAME_DEVICE)) => return I::CrossesDevices.into(),
        Some(NtStatus(QUOTA_EXCEEDED)) => {
            return err(I::QuotaExceeded, "This account's space on the server is used up");
        }
        Some(NtStatus(WRITE_PROTECTED)) => {
            return err(I::ReadOnlyFilesystem, "The server lets this folder be read only");
        }
        _ => {}
    }
    let (k, s) = match e.kind() {
        K::NotFound => return I::NotFound.into(),
        K::AlreadyExists => return I::AlreadyExists.into(),
        K::AccessDenied => (I::PermissionDenied, "The server says this account may not do that".to_owned()),
        K::AuthRequired | K::GuestSessionRefused => {
            (I::PermissionDenied, "The server didn't accept the name or password".to_owned())
        }
        K::SharingViolation => (I::ResourceBusy, "Another program or person has this file open".to_owned()),
        K::DiskFull => (I::StorageFull, "The server's disk is full".to_owned()),
        K::IsADirectory => return I::IsADirectory.into(),
        K::NotADirectory => return I::NotADirectory.into(),
        K::InvalidName => (I::InvalidFilename, "The server doesn't accept this name".to_owned()),
        K::Unsupported => (I::Unsupported, format!("The server can't do that ({e})")),
        // A server that forgot who we are answers without a signature.
        K::ConnectionLost | K::SessionExpired | K::Io | K::SignatureInvalid => {
            (I::ConnectionReset, format!("The connection was lost ({e})"))
        }
        K::TimedOut => (I::TimedOut, "The server stopped answering".to_owned()),
        _ => (I::Other, e.to_string()),
    };
    err(k, s)
}

fn stat(dir: bool, link: bool, len: u64, modified: smb2::pack::FileTime) -> Stat {
    Stat { dir, link, len, modified: modified.to_system_time() }
}

/// "/Videos/TV/a.mkv" is `TV/a.mkv` on the share `Videos`.
fn cut(p: &str) -> (&str, &str) {
    p.trim_start_matches('/').split_once('/').unwrap_or((p.trim_start_matches('/'), ""))
}

impl Smb {
    pub fn open(s: &Site) -> io::Result<Smb> {
        let host = s.host.trim().trim_matches(['[', ']']);
        let addr = if host.contains(':') { format!("[{host}]:{}", s.port()) } else { format!("{host}:{}", s.port()) };
        let c = ClientConfig {
            addr,
            timeout: CONNECT,
            username: s.user.clone(),
            password: s.password.clone(),
            domain: s.domain.clone(),
            ..ClientConfig::default()
        };
        let client = wait(SmbClient::connect(c), |e| match e.kind() {
            K::Io | K::ConnectionLost | K::TimedOut | K::HostLookupFailed => {
                err(io::ErrorKind::NotConnected, format!("The server can't be reached ({e})"))
            }
            _ => why(e),
        })?;
        Ok(Smb { client, trees: HashMap::new(), open: None })
    }

    fn tree(&mut self, share: &str) -> io::Result<Tree> {
        if let Some(t) = self.trees.get(share) {
            return Ok(t.clone());
        }
        let t = wait(self.client.connect_share(share), |e| match e.kind() {
            K::NotFound => err(io::ErrorKind::NotFound, format!("The server has no share called {share}")),
            _ => why(e),
        })?;
        self.trees.insert(share.to_owned(), t.clone());
        Ok(t)
    }

    fn at<'a>(&mut self, p: &'a str) -> io::Result<(Tree, &'a str)> {
        let (share, path) = cut(p);
        if path.is_empty() {
            return Err(err(io::ErrorKind::PermissionDenied, "Shares are made and removed on the server itself"));
        }
        Ok((self.tree(share)?, path))
    }
}

impl Wire for Smb {
    fn list(&mut self, dir: &str) -> io::Result<Vec<(String, Stat)>> {
        let (share, path) = cut(dir);
        if share.is_empty() {
            let all = wait(self.client.list_shares(), why)?;
            // Kind 0 is a disk; a name ending in $ is hidden on purpose.
            let disks = all.into_iter().filter(|s| s.share_type & 0xff == 0 && !s.name.ends_with('$'));
            return Ok(disks.map(|s| (s.name, Stat { dir: true, ..Stat::default() })).collect());
        }
        let mut t = self.tree(share)?;
        let client = &mut self.client;
        let all = async {
            let mut r = client.open_directory_reader(&mut t, path).await.map_err(why)?;
            let (mut all, mut seen) = (Vec::<DirectoryEntry>::new(), 0);
            while let Some(some) = r.next_batch().await.map_err(why)? {
                some.iter().try_for_each(|e| count(&mut seen, e.name.len()))?;
                all.extend(some);
            }
            Ok(all)
        };
        let all = wait(all, |e| e)?;
        Ok(all
            .into_iter()
            .filter(|e| e.name != "." && e.name != "..")
            .map(|e| (e.name.clone(), stat(e.is_directory, e.is_link(), e.size, e.modified)))
            .collect())
    }

    fn stat(&mut self, p: &str) -> io::Result<Stat> {
        let (share, path) = cut(p);
        if share.is_empty() {
            return Ok(Stat { dir: true, ..Stat::default() });
        }
        let mut t = self.tree(share)?;
        if path.is_empty() {
            return Ok(Stat { dir: true, ..Stat::default() });
        }
        let i = wait(self.client.stat(&mut t, path), why)?;
        Ok(stat(i.is_directory, i.is_link(), i.size, i.modified))
    }

    fn mkdir(&mut self, p: &str) -> io::Result<()> {
        let (t, p) = self.at(p)?;
        wait(self.client.create_directory(&t, p), why)
    }

    fn remove_file(&mut self, p: &str) -> io::Result<()> {
        let (t, p) = self.at(p)?;
        wait(self.client.delete_file(&t, p), why)
    }

    fn remove_dir(&mut self, p: &str) -> io::Result<()> {
        let (t, p) = self.at(p)?;
        wait(self.client.delete_directory(&t, p), why)
    }

    fn rename(&mut self, from: &str, to: &str, replace: bool) -> io::Result<()> {
        if cut(from).0 != cut(to).0 {
            return Err(io::ErrorKind::CrossesDevices.into());
        }
        let (t, a) = self.at(from)?;
        let b = cut(to).1;
        wait(self.client.rename_with(&t, a, b, RenameOptions::new().replace_if_exists(replace)), why)
    }

    fn read_at(&mut self, p: &str, at: u64, len: usize) -> io::Result<Vec<u8>> {
        if self.open.as_ref().is_none_or(|(o, _, when)| o != p || when.elapsed() > FRESH) {
            self.release("/");
            let (t, q) = self.at(p)?;
            self.open = Some((p.to_owned(), wait(self.client.open_file_reader(&t, q), why)?, Instant::now()));
        }
        let Some((_, r, when)) = &mut self.open else { return Ok(Vec::new()) };
        let got = wait(r.read_at(at, len as u64), why);
        *when = Instant::now();
        got
    }

    fn put(&mut self, p: &str, from: &mut dyn Read, _: Option<u64>) -> io::Result<u64> {
        let (t, p) = self.at(p)?;
        let mut w = wait(self.client.create_file_writer_exclusive(&t, p), why)?;
        let mut buf = vec![0; 1 << 20];
        let mut loose = 0;
        loop {
            match fill(from, &mut buf) {
                Ok(0) => return wait(w.finish(), why),
                Ok(n) => {
                    let mut r = wait(w.write_chunk(&buf[..n]), why);
                    loose += n as u64;
                    if r.is_ok() && loose >= PORTION {
                        r = wait(w.flush_checkpoint(), why).map(drop);
                        loose = 0;
                    }
                    if let Err(e) = r {
                        let _ = wait(w.abort(), why);
                        return Err(e);
                    }
                }
                Err(e) => {
                    let _ = wait(w.abort(), why);
                    return Err(e);
                }
            }
        }
    }

    /// Of a folder: whatever is open within. Windows moves no folder with an open file in it.
    fn release(&mut self, p: &str) {
        let within = |o: &str| o.strip_prefix(p).is_some_and(|r| p == "/" || r.is_empty() || r.starts_with('/'));
        if let Some((_, r, _)) = self.open.take_if(|(o, _, _)| within(o)) {
            let _ = wait(r.close(), why);
        }
    }
}
