//! FTP, plain or with TLS (the kind that begins plain and switches, on the usual port).

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

use suppaftp::list::ListParser;
use suppaftp::{FtpError, Mode, RustlsConnector, RustlsFtpStream, Status, TlsConnector, TransferStream};

use crate::{
    CONNECT, LONGEST_LIST, PATIENCE, Scheme, Site, Stat, Wire, err, exists, fill, listed, name, only_case, step_aside,
    utc,
};

type Data = TransferStream<<RustlsConnector as TlsConnector>::Stream>;

/// A file on its way, kept going while it is read from start to end.
struct Run {
    path: String,
    at: u64,
    data: Data,
}

pub struct Ftp {
    /// Before the connection it runs on, so that it ends first.
    run: Option<Run>,
    ftp: RustlsFtpStream,
    /// Whether the server gives lists meant for programs.
    mlsx: bool,
    /// The next answer may belong to an earlier question.
    muddled: bool,
    /// A transfer began in the middle. Some servers would begin the next one there too.
    moved: bool,
}

fn net(e: io::Error) -> io::Error {
    use io::ErrorKind as I;
    match e.kind() {
        // What a socket says when its time is up.
        I::WouldBlock | I::TimedOut => err(I::TimedOut, "The server stopped answering"),
        I::InvalidData => {
            let s = e.to_string();
            if s.contains("certificate") {
                err(I::PermissionDenied, format!("The server's certificate can't be trusted ({s})"))
            } else {
                err(I::ConnectionReset, format!("The connection was lost ({s})"))
            }
        }
        // Not from the network: see `lines`.
        I::FileTooLarge => e,
        k => err(k, format!("The connection was lost ({e})")),
    }
}

/// Servers have few numbers for many reasons, so the words matter too.
fn refused(code: u32, said: &str) -> io::Error {
    use io::ErrorKind as I;
    let low = said.to_lowercase();
    let has = |all: &[&str]| all.iter().any(|x| low.contains(x));
    let plain = crate::said(said);
    let plain = plain.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches(['-', ' ']);
    match code {
        421 => err(I::ConnectionReset, "The server hung up"),
        425 | 426 => err(I::ConnectionAborted, format!("The server broke off ({plain})")),
        530 | 532 => err(I::PermissionDenied, "The server didn't accept the name or password"),
        452 | 552 => err(I::StorageFull, "The server's disk is full"),
        500..=504 => err(I::Unsupported, format!("The server can't do that ({plain})")),
        _ if has(&["no such", "not found", "not exist", "n't exist", "cannot find", "can't find"]) => {
            I::NotFound.into()
        }
        _ if has(&["permission", "denied", "not permitted", "not allowed", "privilege"]) => {
            err(I::PermissionDenied, "The server says this account may not do that")
        }
        _ if has(&["not empty"]) => I::DirectoryNotEmpty.into(),
        _ if has(&["exist"]) => exists(),
        _ => err(I::Other, format!("The server refused: {plain}")),
    }
}

fn why(e: FtpError) -> io::Error {
    use io::ErrorKind as I;
    match e {
        FtpError::ConnectionError(e) => net(e),
        FtpError::UnexpectedResponse(r) => refused(r.status.code(), &String::from_utf8_lossy(&r.body)),
        FtpError::SecureError(s) => err(I::PermissionDenied, format!("No secure connection could be made ({s})")),
        // Neither side knows any more which answer belongs to what.
        e => err(I::ConnectionReset, crate::said(&e.to_string())),
    }
}

/// A line of its own is all that ends a command, so a name with one in it would be a second command.
fn clean(p: &str) -> io::Result<()> {
    if p.contains(['\r', '\n', '\0']) {
        return Err(err(io::ErrorKind::InvalidInput, "FTP can't handle a line break in a name"));
    }
    Ok(())
}

fn dial(a: SocketAddr) -> io::Result<TcpStream> {
    let t = TcpStream::connect_timeout(&a, CONNECT)?;
    t.set_read_timeout(Some(PATIENCE))?;
    t.set_write_timeout(Some(PATIENCE))?;
    t.set_nodelay(true)?;
    Ok(t)
}

/// `type=file;size=5;modify=20240131120000; A; B.mkv`: facts, one space, and the name as it is.
fn facts(line: &str) -> Option<(Stat, &str)> {
    let (facts, name) = match line.strip_prefix(' ') {
        Some(n) => ("", n),
        None => line.split_once("; ").or_else(|| line.split_once(' '))?,
    };
    let mut s = Stat::default();
    for f in facts.split(';') {
        let Some((k, v)) = f.split_once('=') else { continue };
        match k.to_ascii_lowercase().as_str() {
            "type" => match v.to_ascii_lowercase().as_str() {
                // The folder itself, and the one above.
                "cdir" | "pdir" => return None,
                "dir" => s.dir = true,
                v if v.contains("link") => s.link = true,
                _ => {}
            },
            "size" => s.len = v.parse().ok()?,
            "modify" => s.modified = moment(v),
            _ => {}
        }
    }
    Some((s, name))
}

fn moment(v: &str) -> Option<std::time::SystemTime> {
    let n = |a: usize, b: usize| v.get(a..b)?.parse::<i64>().ok();
    utc(n(0, 4)?, n(4, 6)?, n(6, 8)?, n(8, 10)?, n(10, 12)?, n(12, 14)?)
}

/// A line made for people, as `ls -l` or `dir` print it.
fn printed(line: &str) -> Option<(String, Stat)> {
    let f = ListParser::parse_posix(line).or_else(|_| ListParser::parse_dos(line)).ok()?;
    let s = Stat { dir: f.is_directory(), link: f.is_symlink(), len: f.size() as u64, modified: Some(f.modified()) };
    Some((f.name().to_owned(), s))
}

impl Ftp {
    pub fn open(s: &Site) -> io::Result<Ftp> {
        let away = |e: io::Error| err(io::ErrorKind::NotConnected, format!("The server can't be reached ({e})"));
        let host = s.host.trim().trim_matches(['[', ']']);
        clean(&s.user)?;
        clean(&s.password)?;
        let mut tcp = Err(io::ErrorKind::HostUnreachable.into());
        for a in (host, s.port()).to_socket_addrs().map_err(away)? {
            tcp = dial(a);
            if tcp.is_ok() {
                break;
            }
        }
        let tcp = tcp.map_err(away)?;
        let six = tcp.peer_addr()?.is_ipv6();
        let mut ftp = RustlsFtpStream::connect_with_stream(tcp)
            .map_err(why)?
            .passive_stream_builder(|a| dial(a).map_err(FtpError::ConnectionError));
        // The older way has no room for such an address.
        ftp.set_mode(if six { Mode::ExtendedPassive } else { Mode::Passive });
        ftp.set_passive_nat_workaround(true);
        if s.scheme == Scheme::Ftps {
            ftp = ftp.into_secure(RustlsConnector::from(crate::tls(s.any_certificate)), host).map_err(|e| match e {
                FtpError::UnexpectedResponse(_) => {
                    err(io::ErrorKind::Unsupported, "This server doesn't offer FTP with TLS")
                }
                e => why(e),
            })?;
        }
        let user = if s.user.is_empty() { "anonymous" } else { &s.user };
        ftp.login(user, &s.password).map_err(|e| match e {
            FtpError::UnexpectedResponse(r) if r.status.code() != 421 => {
                err(io::ErrorKind::PermissionDenied, "The server didn't accept the name or password")
            }
            e => why(e),
        })?;
        ftp.transfer_type(suppaftp::types::FileType::Binary).map_err(why)?;
        let mut f = Ftp { run: None, ftp, mlsx: true, muddled: false, moved: false };
        // Many use it anyway and don't know the question.
        f.maybe(|c| c.custom_command("OPTS UTF8 ON", &[Status::CommandOk]))?;
        f.mlsx = f.maybe(|c| c.feat())?.is_some_and(|l| l.keys().any(|k| k.to_ascii_uppercase().starts_with("MLST")));
        Ok(f)
    }

    /// Something the server may well not know.
    fn maybe<T>(&mut self, f: impl FnOnce(&mut RustlsFtpStream) -> Result<T, FtpError>) -> io::Result<Option<T>> {
        match f(&mut self.ftp) {
            Ok(t) => Ok(Some(t)),
            Err(FtpError::UnexpectedResponse(r)) if r.status.code() != 421 => Ok(None),
            Err(e) => Err(why(e)),
        }
    }

    fn hurry(&self, t: Duration) {
        let _ = self.ftp.get_ref().set_read_timeout(Some(t));
    }

    /// Breaks off what is being read. Servers differ in how they answer that, so it is checked that all is in step.
    fn end(&mut self) {
        let Some(r) = self.run.take() else { return };
        self.hurry(Duration::from_secs(5));
        let ended = matches!(r.data.finish(), Ok(()) | Err(FtpError::UnexpectedResponse(_)));
        self.muddled = !ended || self.ftp.noop().is_err();
        self.hurry(PATIENCE);
    }

    /// Before every question.
    fn ready(&mut self, p: &str) -> io::Result<()> {
        clean(p)?;
        self.end();
        if self.muddled {
            return Err(err(io::ErrorKind::ConnectionReset, "The connection has to be made anew"));
        }
        Ok(())
    }

    /// The lines a server sends for a list.
    fn lines(&mut self, ask: String) -> Result<Vec<String>, FtpError> {
        let (_, mut data) = self.ftp.custom_data_command(ask, &[Status::AboutToSend, Status::AlreadyOpen])?;
        let mut all = Vec::new();
        let got = Read::by_ref(&mut data).take(LONGEST_LIST + 1).read_to_end(&mut all);
        if all.len() as u64 > LONGEST_LIST {
            // It need not answer in time either.
            self.muddled = true;
            self.hurry(Duration::from_secs(1));
            return Err(FtpError::ConnectionError(crate::too_long()));
        }
        match got {
            // Some leave out TLS's goodbye. The answer below says whether that was all.
            Err(e) if e.kind() != io::ErrorKind::UnexpectedEof => return Err(FtpError::ConnectionError(e)),
            _ => data.finish()?,
        }
        // A name that isn't UTF-8 can't be asked for again, so it isn't offered.
        Ok(all
            .split(|b| *b == b'\n')
            .filter_map(|l| std::str::from_utf8(l.strip_suffix(b"\r").unwrap_or(l)).ok())
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect())
    }

    /// For servers without `MLSD`. From inside the folder: in a path, `[` or `*` would be a pattern.
    fn list_printed(&mut self, dir: &str) -> io::Result<Vec<(String, Stat)>> {
        self.ftp.cwd(dir).map_err(why)?;
        let mut all = match self.lines("LIST -a".into()) {
            Ok(l) => l,
            Err(FtpError::UnexpectedResponse(_)) => Vec::new(),
            Err(e) => return Err(why(e)),
        };
        // To some, "-a" is the name of a file.
        if all.is_empty() {
            all = self.lines("LIST".into()).map_err(why)?;
        }
        all.retain(|l| !l.starts_with("total "));
        let out: Vec<_> = all.iter().filter_map(|l| printed(l)).collect();
        if out.is_empty() && !all.is_empty() {
            return Err(err(io::ErrorKind::InvalidData, "The server's list of files can't be read"));
        }
        Ok(out.into_iter().filter(|(n, _)| n != "." && n != "..").collect())
    }

    fn stat_printed(&mut self, p: &str) -> io::Result<Stat> {
        if p == "/" {
            return Ok(Stat { dir: true, ..Stat::default() });
        }
        if let Some(n) = self.maybe(|c| c.size(p))? {
            let t = self.maybe(|c| c.mdtm(p))?.and_then(|t| {
                let n = i64::from;
                utc(t.year().into(), n(t.month()), n(t.day()), n(t.hour()), n(t.minute()), n(t.second()))
            });
            return Ok(Stat { len: n as u64, modified: t, ..Stat::default() });
        }
        if self.maybe(|c| c.cwd(p))?.is_some() {
            return Ok(Stat { dir: true, ..Stat::default() });
        }
        // Neither may mean "not there", so look.
        let all = self.list_printed(crate::parent(p))?;
        all.into_iter().find(|(n, _)| n == name(p)).map(|(_, s)| s).ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    fn there(&mut self, p: &str) -> io::Result<Option<Stat>> {
        match self.stat(p) {
            Ok(s) => Ok(Some(s)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn mv(&mut self, from: &str, to: &str) -> io::Result<()> {
        self.ftp.rename(from, to).map_err(why)
    }

    fn rewind(&mut self) -> io::Result<()> {
        if self.moved {
            self.maybe(|c| c.custom_command("REST 0", &[Status::RequestFilePending]))?;
            self.moved = false;
        }
        Ok(())
    }

    fn start(&mut self, p: &str, at: u64) -> io::Result<()> {
        let far = usize::try_from(at).map_err(|_| err(io::ErrorKind::Unsupported, "The file is too long"))?;
        self.rewind()?;
        self.ftp.resume_transfer(far).map_err(why)?;
        self.moved = at > 0;
        let (data, mut skip) = match self.ftp.retr_as_stream(p) {
            Ok(d) => (d, 0),
            // It can't begin in the middle, so what comes before is read and dropped.
            Err(FtpError::UnexpectedResponse(r)) if at > 0 && matches!(r.status.code(), 500..=504) => {
                (self.ftp.retr_as_stream(p).map_err(why)?, at)
            }
            Err(e) => return Err(why(e)),
        };
        let mut run = Run { path: p.to_owned(), at, data };
        let mut b = vec![0; 64 << 10];
        while skip > 0 {
            let k = b.len().min(usize::try_from(skip).unwrap_or(usize::MAX));
            match run.data.read(&mut b[..k]).map_err(net)? {
                0 => break,
                n => skip -= n as u64,
            }
        }
        self.run = Some(run);
        Ok(())
    }
}

impl Drop for Ftp {
    fn drop(&mut self) {
        // A server that is gone must not hold anyone up.
        self.hurry(Duration::from_secs(1));
        self.run = None;
        if !self.muddled {
            let _ = self.ftp.quit();
        }
    }
}

impl Wire for Ftp {
    fn list(&mut self, dir: &str) -> io::Result<Vec<(String, Stat)>> {
        self.ready(dir)?;
        if self.mlsx {
            match self.lines(format!("MLSD {dir}")) {
                Ok(all) => {
                    let one = |l: &String| facts(l).map(|(s, n)| (name(n).to_owned(), s));
                    return Ok(all.iter().filter_map(one).collect());
                }
                Err(FtpError::UnexpectedResponse(r)) if matches!(r.status.code(), 500 | 502 | 504) => self.mlsx = false,
                Err(e) => return Err(why(e)),
            }
        }
        self.list_printed(dir)
    }

    fn stat(&mut self, p: &str) -> io::Result<Stat> {
        self.ready(p)?;
        if self.mlsx {
            match self.ftp.mlst(Some(p)) {
                // Here the folder itself is what was asked for.
                Ok(l) => {
                    let l = l.replacen("type=cdir", "type=dir", 1).replacen("Type=cdir", "Type=dir", 1);
                    let bad = || err(io::ErrorKind::InvalidData, "The server's answer about a file can't be read");
                    return facts(&l).map(|(s, _)| s).ok_or_else(bad);
                }
                Err(FtpError::UnexpectedResponse(r)) if matches!(r.status.code(), 500 | 502 | 504) => self.mlsx = false,
                Err(e) => {
                    let e = why(e);
                    // Refused, but not in words that say it isn't there.
                    let unclear = e.kind() == io::ErrorKind::Other;
                    return if unclear { self.stat_printed(p) } else { Err(e) };
                }
            }
        }
        self.stat_printed(p)
    }

    fn mkdir(&mut self, p: &str) -> io::Result<()> {
        self.ready(p)?;
        match self.ftp.mkdir(p).map_err(why) {
            Err(e) if !crate::pool::lost(&e) && self.there(p)?.is_some() => Err(exists()),
            r => r,
        }
    }

    fn remove_file(&mut self, p: &str) -> io::Result<()> {
        self.ready(p)?;
        self.ftp.rm(p).map_err(why)
    }

    fn remove_dir(&mut self, p: &str) -> io::Result<()> {
        self.ready(p)?;
        self.ftp.rmdir(p).map_err(why)
    }

    fn rename(&mut self, from: &str, to: &str, replace: bool) -> io::Result<()> {
        self.ready(from)?;
        clean(to)?;
        // Many servers replace without a word, so it has to be known before.
        let Some(t) = self.there(to)? else { return self.mv(from, to) };
        if only_case(from, to) && !listed(self, to)? {
            // The same file, which answers to both.
            return self.mv(from, to);
        }
        if !replace {
            return Err(exists());
        }
        if t.dir {
            return Err(io::ErrorKind::IsADirectory.into());
        }
        match self.mv(from, to) {
            Err(e) if !crate::pool::lost(&e) && self.there(from)?.is_some() && self.there(to)?.is_some() => {
                step_aside(self, from, to, Ftp::mv)
            }
            r => r,
        }
    }

    fn read_at(&mut self, p: &str, at: u64, len: usize) -> io::Result<Vec<u8>> {
        if self.run.as_ref().is_none_or(|r| r.path != p || r.at != at) {
            self.ready(p)?;
            self.start(p, at)?;
        }
        let Some(run) = self.run.as_mut() else { return Ok(Vec::new()) };
        let mut out = vec![0; len];
        let mut n = 0;
        while n < len {
            match run.data.read(&mut out[n..]) {
                Ok(0) => break,
                Ok(k) => n += k,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => break,
                Err(e) => {
                    self.hurry(Duration::from_secs(1));
                    self.run = None;
                    self.muddled = true;
                    return Err(err(io::ErrorKind::ConnectionReset, net(e).to_string()));
                }
            }
        }
        run.at += n as u64;
        // The end, or a line that broke: the server's answer tells.
        if n < len
            && let Some(r) = self.run.take()
        {
            r.data.finish().map_err(why)?;
        }
        out.truncate(n);
        Ok(out)
    }

    fn put(&mut self, p: &str, from: &mut dyn Read, _: Option<u64>) -> io::Result<u64> {
        self.ready(p)?;
        if self.there(p)?.is_some() {
            return Err(exists());
        }
        self.rewind()?;
        let mut data = self.ftp.put_with_stream(p).map_err(why)?;
        let mut buf = vec![0; 256 << 10];
        let mut n = 0u64;
        loop {
            let k = fill(from, &mut buf)?;
            if k == 0 {
                break;
            }
            if let Err(e) = data.write_all(&buf[..k]) {
                // The server may have said why.
                return Err(match data.finish() {
                    Err(e @ FtpError::UnexpectedResponse(_)) => why(e),
                    _ => net(e),
                });
            }
            n += k as u64;
        }
        data.flush().map_err(net)?;
        data.finish().map_err(why)?;
        match self.maybe(|c| c.size(p))? {
            Some(k) if k as u64 != n => Err(err(io::ErrorKind::Other, "The file didn't arrive whole")),
            _ => Ok(n),
        }
    }

    fn release(&mut self, p: &str) {
        if self.run.as_ref().is_some_and(|r| crate::within(&r.path, p)) {
            self.end();
        }
    }

    fn alive(&mut self) -> bool {
        self.end();
        self.hurry(Duration::from_secs(5));
        let ok = !self.muddled && self.ftp.noop().is_ok();
        self.hurry(PATIENCE);
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists() {
        let (s, n) = facts("type=file;size=5;modify=19941106084937.123; A; B  c.mkv ").unwrap();
        assert_eq!((n, s.len, s.dir), ("A; B  c.mkv ", 5, false));
        assert_eq!(s.modified, utc(1994, 11, 6, 8, 49, 37));
        let (s, n) = facts("Size=0;Type=dir;  two spaces").unwrap();
        assert_eq!((n, s.dir), (" two spaces", true));
        assert!(facts("Type=OS.unix=symlink;Size=3; l").unwrap().0.link);
        assert!(facts("type=cdir; .").is_none());
        assert_eq!(facts(" bare").unwrap().1, "bare");
        let (n, s) = printed("-rw-r--r--   1 me  staff  1234 Nov  5  2018 A; B.mkv").unwrap();
        assert_eq!((n.as_str(), s.len), ("A; B.mkv", 1234));
        assert!(printed("drwxr-xr-x   2 me  staff  64 Nov  5  2018 Some folder").unwrap().1.dir);
    }

    #[test]
    fn words() {
        use io::ErrorKind as I;
        assert_eq!(refused(550, "550 No such file or directory").kind(), I::NotFound);
        assert_eq!(refused(550, "550 File doesn't exist").kind(), I::NotFound);
        assert_eq!(refused(550, "550 Permission denied").kind(), I::PermissionDenied);
        assert_eq!(refused(553, "553 File exists").kind(), I::AlreadyExists);
        assert_eq!(refused(550, "550 Failed").kind(), I::Other);
        assert!(clean("/a\r\nDELE b").is_err());
    }
}
