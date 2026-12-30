//! Characters in names that most systems can't store: `/ \ : * ? " < > |`. A person decides what becomes of them, for
//! all files or for one.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{LazyLock, Mutex};

use serde::{Deserialize, Serialize};

/// What Windows refuses, and with it most sticks, cards and network drives.
pub const ODD: [char; 9] = [':', '?', '/', '"', '*', '<', '>', '|', '\\'];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Way {
    #[default]
    Plain,
    LookAlike,
    Keep,
}

impl Way {
    pub const ALL: [Way; 3] = [Way::Plain, Way::LookAlike, Way::Keep];
    pub fn label(self) -> &'static str {
        match self {
            Way::Plain => "Plain",
            Way::LookAlike => "Look-alike",
            Way::Keep => "Keep",
        }
    }
    pub fn about(self) -> &'static str {
        match self {
            Way::Plain => "“What? Part 1: The Start” becomes “What Part 1 - The Start”. Works everywhere",
            Way::LookAlike => {
                "“What? Part 1: The Start” becomes “What？ Part 1： The Start”, with wide signs every system can store"
            }
            Way::Keep => "The name stays as it is, but for / and \\. Windows and many sticks and network drives can't store or open it",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Chars {
    pub way: Way,
    /// A person's own replacement for a character, whichever way is chosen. It can be empty.
    pub own: BTreeMap<char, String>,
    #[serde(skip)]
    mark: bool,
}

/// Stands for an odd character while a name is only looked at.
const MARK: u32 = 0xF700;

impl Chars {
    pub fn new(way: Way) -> Chars {
        Chars { way, ..Chars::default() }
    }

    pub(crate) fn marking() -> Chars {
        Chars { mark: true, ..Chars::default() }
    }

    fn one(&self, c: char, out: &mut String) {
        if self.mark {
            return out.extend(char::from_u32(MARK + c as u32));
        }
        if let Some(o) = self.own.get(&c) {
            // What someone typed can't bring the trouble back.
            return out.extend(o.chars().filter(|c| !ODD.contains(c) && !c.is_control()));
        }
        match (self.way, c) {
            // A backslash parts folders on Windows, and so on its servers.
            (Way::Keep, c) if c != '/' && c != '\\' => out.push(c),
            (Way::LookAlike, c) => out.push(match c {
                ':' => '：',
                '?' => '？',
                '/' => '／',
                '"' => '＂',
                '*' => '＊',
                '<' => '＜',
                '>' => '＞',
                '|' => '｜',
                _ => '＼',
            }),
            (_, '/' | '\\' | '|' | ':') => out.push('-'),
            (_, '"') => out.push('\''),
            _ => {}
        }
    }

    /// Makes a value fit to be part of one file or folder name.
    pub fn clean(&self, s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        let plain = |c: char| !self.mark && !self.own.contains_key(&c);
        let mut rest = s;
        while let Some(c) = rest.chars().next() {
            if self.way == Way::Plain && plain(':') && rest.starts_with(": ") {
                out.push_str(" - ");
                rest = &rest[2..];
                continue;
            }
            if self.way != Way::LookAlike && plain('/') && rest.starts_with(" / ") {
                out.push_str(" & ");
                rest = &rest[3..];
                continue;
            }
            if ODD.contains(&c) {
                self.one(c, &mut out);
            } else if !c.is_control() {
                out.push(c);
            }
            rest = &rest[c.len_utf8()..];
        }
        crate::text::rx!(SPACES, r"\s+");
        SPACES.replace_all(&out, " ").trim().to_owned()
    }
}

/// The odd characters a name made with [`Chars::marking`] would have had.
pub(crate) fn marked(name: &str) -> Vec<char> {
    ODD.into_iter().filter(|c| char::from_u32(MARK + *c as u32).is_some_and(|m| name.contains(m))).collect()
}

pub fn has_odd(s: &str) -> bool {
    s.contains(ODD)
}

/// Whether the drive or server that holds `path` can't store these characters.
pub fn refuses(path: &Path) -> bool {
    if let Some(s) = witty_netfs::scheme_of(path) {
        return s == witty_netfs::Scheme::Smb;
    }
    if cfg!(windows) {
        return true;
    }
    static KNOWN: LazyLock<Mutex<HashMap<u64, bool>>> = LazyLock::new(Mutex::default);
    let there = path.ancestors().find(|a| a.exists()).and_then(|a| std::fs::canonicalize(a).ok());
    let Some(there) = there else { return false };
    let Some(dev) = device(&there) else { return false };
    if let Some(k) = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get(&dev) {
        return *k;
    }
    let bad = crate::pace::file_system(&there).is_some_and(|k| {
        let k = k.to_lowercase();
        ["msdos", "vfat", "exfat", "ntfs", "fuseblk", "smb", "cifs"].iter().any(|b| k.contains(b))
    });
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).insert(dev, bad);
    bad
}

#[cfg(unix)]
fn device(p: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(p).ok().map(|m| m.dev())
}
#[cfg(not(unix))]
fn device(_: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_way() {
        let s = "What? Part 1: \"A/B\" <C> | D * \\ E\u{7}";
        assert_eq!(Chars::new(Way::Plain).clean(s), "What Part 1 - 'A-B' C - D - E");
        assert_eq!(Chars::new(Way::LookAlike).clean(s), "What？ Part 1： ＂A／B＂ ＜C＞ ｜ D ＊ ＼ E");
        assert_eq!(Chars::new(Way::Keep).clean(s), "What? Part 1: \"A-B\" <C> | D * - E");
        let own = Chars { own: [('?', "!".into()), (':', "/../:~".into())].into(), ..Chars::default() };
        assert_eq!(own.clean("a? b: c"), "a! b..~ c");
        assert_eq!(marked(&Chars::marking().clean("Who: me?")), [':', '?']);
        assert!(!refuses(&std::env::temp_dir()) || cfg!(windows));
    }
}
