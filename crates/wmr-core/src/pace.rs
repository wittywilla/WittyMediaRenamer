//! Waits between files, so that a slow disk or a small server isn't run over, with a preset for each kind of place.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use witty_netfs::Scheme;

use crate::settings::Settings;

/// Where files are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Place {
    Ssd,
    Hdd,
    /// A stick, a card or a disk on a cable.
    Usb,
    /// A share the system has mounted as a folder.
    Mounted,
    Smb,
    Nfs,
    Sftp,
    Ftp,
    WebDav,
    /// The system didn't say.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Pace {
    /// Milliseconds after each file.
    pub between: u32,
    /// After this many files a longer rest; 0 for never.
    pub every: u32,
    /// How long that rest is, in milliseconds.
    pub rest: u32,
}

/// Which wait is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Choice {
    /// By where each file is.
    #[default]
    Auto,
    Off,
    /// As if everything were on such a place.
    As(Place),
}

impl Place {
    pub const ALL: [Place; 10] = [
        Place::Ssd,
        Place::Hdd,
        Place::Usb,
        Place::Mounted,
        Place::Smb,
        Place::Nfs,
        Place::Sftp,
        Place::Ftp,
        Place::WebDav,
        Place::Unknown,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Place::Ssd => "SSD",
            Place::Hdd => "Hard disk",
            Place::Usb => "USB drive or card",
            Place::Mounted => "Mounted network drive",
            Place::Smb => "SMB",
            Place::Nfs => "NFS",
            Place::Sftp => "SFTP",
            Place::Ftp => "FTP",
            Place::WebDav => "WebDAV",
            Place::Unknown => "Anything else",
        }
    }

    pub fn preset(self) -> Pace {
        let p = |between, every, rest| Pace { between, every, rest };
        match self {
            Place::Ssd => p(0, 0, 0),
            // Lets the disk write its table of names now and then instead of all at the end.
            Place::Hdd => p(15, 500, 1000),
            Place::Usb => p(30, 200, 1000),
            Place::Mounted => p(20, 500, 1000),
            Place::Smb => p(10, 500, 500),
            Place::Nfs => p(5, 500, 500),
            Place::Sftp => p(15, 500, 500),
            // Many FTP servers turn away whoever asks too fast.
            Place::Ftp => p(75, 100, 1500),
            Place::WebDav => p(50, 200, 1000),
            Place::Unknown => p(10, 500, 500),
        }
    }

    /// Asks the system once for each drive.
    pub fn of(path: &Path) -> Place {
        match witty_netfs::scheme_of(path) {
            Some(Scheme::Smb) => return Place::Smb,
            Some(Scheme::Nfs) => return Place::Nfs,
            Some(Scheme::Sftp) => return Place::Sftp,
            Some(Scheme::Ftp | Scheme::Ftps) => return Place::Ftp,
            Some(Scheme::Dav | Scheme::Davs) => return Place::WebDav,
            None => {}
        }
        // The nearest folder that is there.
        let there = path.ancestors().find_map(|a| std::fs::canonicalize(a).ok());
        there.map_or(Place::Unknown, |p| local(&p))
    }
}

impl Pace {
    pub fn of(st: &Settings, p: Place) -> Pace {
        st.paces.get(&p).copied().unwrap_or(p.preset())
    }

    /// All the waiting for this many files.
    pub fn total(self, files: usize) -> Duration {
        let gaps = files.saturating_sub(1) as u64;
        let rests = if self.every == 0 { 0 } else { gaps / u64::from(self.every) };
        Duration::from_millis(gaps * u64::from(self.between) + rests * u64::from(self.rest))
    }
}

/// Does the waiting for one job.
#[derive(Default)]
pub struct Pacer {
    choice: Choice,
    paces: BTreeMap<Place, Pace>,
    places: RefCell<HashMap<PathBuf, Place>>,
}

impl Pacer {
    pub fn new(st: &Settings) -> Pacer {
        Pacer { choice: st.pace, paces: st.paces.clone(), places: RefCell::default() }
    }

    /// Never waits.
    pub fn none() -> Pacer {
        Pacer { choice: Choice::Off, ..Pacer::default() }
    }

    pub fn pace(&self, file: &Path) -> Pace {
        let place = match self.choice {
            Choice::Off => return Pace::default(),
            Choice::As(p) => p,
            Choice::Auto => {
                let dir = file.parent().unwrap_or(file);
                let known = self.places.borrow().get(dir).copied();
                known.unwrap_or_else(|| {
                    let p = Place::of(dir);
                    self.places.borrow_mut().insert(dir.to_path_buf(), p);
                    p
                })
            }
        };
        self.paces.get(&place).copied().unwrap_or(place.preset())
    }

    /// Waits after the `done`th file, asking `on` several times a second whether to go on.
    pub fn wait(&self, file: &Path, done: usize, mut on: impl FnMut() -> bool) -> bool {
        let p = self.pace(file);
        let mut ms = u64::from(p.between);
        if p.every > 0 && done.is_multiple_of(p.every as usize) {
            ms += u64::from(p.rest);
        }
        let end = Instant::now() + Duration::from_millis(ms);
        while let Some(left) = end.checked_duration_since(Instant::now()).filter(|l| !l.is_zero()) {
            std::thread::sleep(left.min(Duration::from_millis(80)));
            if left > Duration::from_millis(80) && !on() {
                return false;
            }
        }
        true
    }
}

fn local(real: &Path) -> Place {
    static KNOWN: LazyLock<Mutex<HashMap<String, Place>>> = LazyLock::new(Mutex::default);
    let Some((mount, network)) = mount_of(real) else { return Place::Unknown };
    if network {
        return Place::Mounted;
    }
    let mut k = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = k.get(&mount) {
        return *p;
    }
    let p = drive(&mount);
    k.insert(mount, p);
    p
}

#[cfg(any(target_os = "macos", target_os = "freebsd", windows))]
fn run(program: &str, args: &[&str]) -> Option<String> {
    let o = crate::tools::command(Path::new(program)).args(args).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// The longest mount point a path is under.
#[cfg(any(unix, test))]
fn longest<'a>(all: impl Iterator<Item = (String, &'a str, bool)>, path: &str) -> Option<(String, String, bool)> {
    all.filter(|(m, ..)| {
        m == "/" || path == m || path.strip_prefix(m.trim_end_matches('/')).is_some_and(|r| r.starts_with('/'))
    })
    // The last of equals: a later mount covers an earlier one.
    .max_by_key(|(m, ..)| m.len())
    .map(|(m, d, n)| (m, d.to_owned(), n))
}

#[cfg(any(unix, test))]
const NETWORK: &[&str] = &[
    "nfs",
    "nfs4",
    "cifs",
    "smb",
    "smb3",
    "smbfs",
    "afpfs",
    "webdav",
    "davfs",
    "davfs2",
    "9p",
    "ceph",
    "glusterfs",
    "ftp",
    "fuse.sshfs",
    "fuse.rclone",
    "fuse.gvfsd-fuse",
    "fuse.curlftpfs",
    "macfuse",
    "osxfuse",
];

/// `/dev/disk3s1 on /System/Volumes/Data (apfs, local, journaled)`
#[cfg(any(target_os = "macos", target_os = "freebsd", test))]
fn bsd_mount(table: &str, path: &str) -> Option<(String, String, bool)> {
    let lines = table.lines().filter_map(|l| {
        let (dev, rest) = l.split_once(" on ")?;
        let (at, how) = rest.rsplit_once(" (")?;
        let kind = how.split([',', ')']).next().unwrap_or("").trim();
        Some((at.to_owned(), dev, NETWORK.contains(&kind)))
    });
    longest(lines, path)
}

/// `36 35 98:0 / /mnt/a\040b rw - ext4 /dev/sda1 rw`
#[cfg(any(target_os = "linux", test))]
fn linux_mount(table: &str, path: &str) -> Option<(String, String, bool)> {
    let lines = table.lines().filter_map(|l| {
        let (a, b) = l.split_once(" - ")?;
        let at = a.split(' ').nth(4)?;
        let at = at.replace("\\040", " ").replace("\\011", "\t").replace("\\134", "\\");
        let mut b = b.split(' ');
        let kind = b.next()?;
        Some((at, b.next()?, NETWORK.contains(&kind)))
    });
    longest(lines, path)
}

#[cfg(any(target_os = "macos", target_os = "freebsd"))]
fn mount_of(p: &Path) -> Option<(String, bool)> {
    // Asked again only now and then: with thousands of folders that would take longer than the renames.
    static TABLE: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    let mut t = TABLE.lock().unwrap_or_else(|e| e.into_inner());
    if t.as_ref().is_none_or(|(when, _)| when.elapsed() > Duration::from_secs(10)) {
        *t = Some((Instant::now(), run("/sbin/mount", &[])?));
    }
    let (at, dev, net) = bsd_mount(&t.as_ref()?.1, &p.to_string_lossy())?;
    Some((if dev.starts_with("/dev/") { dev } else { at }, net))
}

#[cfg(target_os = "linux")]
fn mount_of(p: &Path) -> Option<(String, bool)> {
    let table = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    linux_mount(&table, &p.to_string_lossy()).map(|(_, dev, net)| (dev, net))
}

#[cfg(windows)]
fn mount_of(p: &Path) -> Option<(String, bool)> {
    let s = p.to_string_lossy();
    let s = s.trim_start_matches(r"\\?\");
    if s.starts_with("UNC\\") || s.starts_with(r"\\") {
        return Some((s.to_owned(), true));
    }
    let c = s.chars().next().filter(char::is_ascii_alphabetic)?;
    s[1..].starts_with(':').then(|| (c.to_ascii_uppercase().to_string(), false))
}

/// What a drive is formatted with, such as `apfs` or `exfat`.
#[cfg(any(target_os = "macos", target_os = "freebsd"))]
pub(crate) fn file_system(p: &Path) -> Option<String> {
    let table = run("/sbin/mount", &[])?;
    let lines = table.lines().filter_map(|l| {
        let (at, how) = l.split_once(" on ")?.1.rsplit_once(" (")?;
        Some((at.to_owned(), how.split([',', ')']).next()?, false))
    });
    longest(lines, &p.to_string_lossy()).map(|(_, kind, _)| kind)
}

#[cfg(target_os = "linux")]
pub(crate) fn file_system(p: &Path) -> Option<String> {
    let table = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    let lines = table.lines().filter_map(|l| {
        let (a, b) = l.split_once(" - ")?;
        let at = a.split(' ').nth(4)?.replace("\\040", " ").replace("\\011", "\t").replace("\\134", "\\");
        Some((at, b.split(' ').next()?, false))
    });
    longest(lines, &p.to_string_lossy()).map(|(_, kind, _)| kind)
}

#[cfg(not(any(target_os = "macos", target_os = "freebsd", target_os = "linux")))]
pub(crate) fn file_system(_: &Path) -> Option<String> {
    None
}

#[cfg(not(any(target_os = "macos", target_os = "freebsd", target_os = "linux", windows)))]
fn mount_of(_: &Path) -> Option<(String, bool)> {
    None
}

#[cfg(target_os = "macos")]
fn drive(dev: &str) -> Place {
    run("/usr/sbin/diskutil", &["info", "-plist", dev]).map_or(Place::Unknown, |t| mac_drive(&t))
}

#[cfg(any(target_os = "macos", test))]
fn mac_drive(plist: &str) -> Place {
    let after = |k: &str| plist.split_once(&format!("<key>{k}</key>")).map(|(_, r)| r.trim_start());
    let yes = |k: &str| after(k).is_some_and(|r| r.starts_with("<true/>"));
    let bus = after("BusProtocol").and_then(|r| r.strip_prefix("<string>")).unwrap_or("");
    if yes("SolidState") {
        Place::Ssd
    } else if bus.starts_with("USB") || bus.starts_with("Secure Digital") {
        Place::Usb
    } else if after("SolidState").is_some_and(|r| r.starts_with("<false/>")) {
        Place::Hdd
    } else {
        Place::Unknown
    }
}

#[cfg(target_os = "linux")]
fn drive(dev: &str) -> Place {
    // `sda1` lies inside `sda`; a mapped device names what it is made of under `slaves`.
    let Ok(real) = std::fs::canonicalize(dev) else { return Place::Unknown };
    let mut at = match std::fs::canonicalize(Path::new("/sys/class/block").join(real.file_name().unwrap_or_default())) {
        Ok(p) => p,
        Err(_) => return Place::Unknown,
    };
    for _ in 0..6 {
        let below = std::fs::read_dir(at.join("slaves")).ok().and_then(|mut d| d.next()?.ok());
        match below.and_then(|b| std::fs::canonicalize(b.path()).ok()) {
            Some(b) => at = b,
            None if at.join("queue").exists() => break,
            None if !at.pop() => return Place::Unknown,
            None => {}
        }
    }
    match std::fs::read_to_string(at.join("queue/rotational")).as_deref().map(str::trim) {
        _ if at.to_string_lossy().contains("/usb") => Place::Usb,
        Ok("0") => Place::Ssd,
        Ok("1") => Place::Hdd,
        _ => Place::Unknown,
    }
}

#[cfg(windows)]
fn drive(letter: &str) -> Place {
    // Only the letter, checked above, goes into the script.
    let s = format!(
        "$l='{letter}'; if ((New-Object IO.DriveInfo $l).DriveType -eq 'Network') {{'net'}} else {{ $d=Get-Partition \
         -DriveLetter $l | Get-Disk; \"$($d.BusType) $(($d | Get-PhysicalDisk).MediaType)\" }}"
    );
    match run("powershell", &["-NoProfile", "-NonInteractive", "-Command", &s]).as_deref().map(str::trim) {
        Some("net") => Place::Mounted,
        Some(t) if t.starts_with("USB") || t.starts_with("SD") => Place::Usb,
        Some(t) if t.contains("SSD") || t.starts_with("NVMe") => Place::Ssd,
        Some(t) if t.contains("HDD") => Place::Hdd,
        _ => Place::Unknown,
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn drive(_: &str) -> Place {
    Place::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_mount() {
        let t = "/dev/disk3s1s1 on / (apfs, sealed, local)\n/dev/disk3s5 on /System/Volumes/Data (apfs, local)\n\
                 //me@nas/v on /Volumes/v (smbfs, nodev)\n/dev/disk5s1 on /Volumes/My (Disk) (exfat, local)\n";
        assert_eq!(bsd_mount(t, "/Volumes/v/TV").unwrap().2, true);
        assert_eq!(bsd_mount(t, "/Volumes/vv/TV").unwrap().0, "/");
        assert_eq!(bsd_mount(t, "/Volumes/My (Disk)/a").unwrap().1, "/dev/disk5s1");
        let l = "22 1 8:1 / / rw - ext4 /dev/sda1 rw\n30 22 0:27 / /mnt/a\\040b rw shared:5 - nfs4 nas:/v rw\n";
        assert_eq!(linux_mount(l, "/mnt/a b/x").unwrap(), ("/mnt/a b".into(), "nas:/v".into(), true));
        assert_eq!(linux_mount(l, "/mnt/a").unwrap().1, "/dev/sda1");
    }

    #[test]
    fn reads_the_drive() {
        assert_eq!(mac_drive("<key>SolidState</key>\n\t<true/>"), Place::Ssd);
        assert_eq!(mac_drive("<key>BusProtocol</key><string>USB</string><key>SolidState</key><false/>"), Place::Usb);
        assert_eq!(mac_drive("<key>BusProtocol</key><string>SATA</string><key>SolidState</key><false/>"), Place::Hdd);
        assert_eq!(mac_drive(""), Place::Unknown);
    }

    #[test]
    fn waits_and_stops() {
        let st = Settings { pace: Choice::As(Place::Ftp), ..Settings::default() };
        let p = Pacer::new(&st);
        let t = Instant::now();
        assert!(p.wait(Path::new("/a"), 1, || true));
        assert!(t.elapsed() >= Duration::from_millis(75));
        // The long rest ends soon after someone says stop.
        assert!(!p.wait(Path::new("/a"), 100, || false));
        assert!(t.elapsed() < Duration::from_millis(900));
        assert_eq!(Place::Ftp.preset().total(201), Duration::from_millis(200 * 75 + 2 * 1500));
        assert!(Pacer::none().wait(Path::new("/a"), 100, || panic!()));
    }
}
