//! Words: spaces for dots, capitals, comparing and safe file names.

use regex::Regex;

pub(crate) fn re(p: &str) -> Regex {
    Regex::new(p).expect("fixed pattern")
}

macro_rules! rx {
    ($name:ident, $p:expr) => {
        static $name: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| $crate::text::re($p));
    };
}
pub(crate) use rx;

/// A pattern used in one place, made ready once.
macro_rules! once {
    ($p:expr) => {{
        static ONCE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| $crate::text::re($p));
        &*ONCE
    }};
}
pub(crate) use once;

rx!(ACRONYM, r"(?:^|[ ._(-])((?:[A-Za-z]\.){2,}(?:[A-Za-z](?:$|[^A-Za-z0-9']))?)");
rx!(SPACES, r"\s+");

/// Dots and underscores to spaces, but `B.R.I.G` and `Mr. Kettle` stay readable.
pub fn spaced(s: &str) -> String {
    let has_spaces = s.trim().contains(' ');
    let mut hold = s.to_owned();
    for m in ACRONYM.captures_iter(s) {
        let a = &m[1];
        // Letters only make an acronym when they are capitals: "a.b.c" in lower case is just words.
        if a.chars().filter(|c| c.is_alphabetic()).all(char::is_uppercase) {
            let kept: String = a.trim_end_matches(|c: char| !c.is_alphanumeric()).replace('.', "\u{1}");
            hold = hold.replacen(a.trim_end_matches(|c: char| !c.is_alphanumeric()), &kept, 1);
        }
    }
    let out: String = hold
        .chars()
        .map(|c| if c == '_' || c == '+' && !has_spaces || (c == '.' && !has_spaces) { ' ' } else { c })
        .collect();
    let out = out.replace('\u{1}', ".");
    SPACES.replace_all(&out, " ").trim().to_owned()
}

const SMALL: [&str; 24] = [
    "a", "an", "and", "as", "at", "but", "by", "for", "from", "in", "into", "nor", "of", "on", "or", "over", "per",
    "the", "to", "vs", "via", "with", "de", "la",
];
const ROMAN: [&str; 14] = ["ii", "iii", "iv", "vi", "vii", "viii", "ix", "xi", "xii", "xiii", "xiv", "xv", "xvi", "xx"];

pub fn capital(w: &str) -> String {
    let mut c = w.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Gives a name in all small or all capital letters its capitals back. Anything else is left alone.
pub fn recase(s: &str) -> String {
    let letters: Vec<char> = s.chars().filter(|c| c.is_alphabetic()).collect();
    let lower = letters.iter().all(|c| !c.is_uppercase());
    let upper = letters.len() > 4 && letters.iter().all(|c| !c.is_lowercase()) && s.contains(' ');
    if letters.is_empty() || !(lower || upper) || s.contains(".") && upper {
        return s.to_owned();
    }
    let words: Vec<String> = s.to_lowercase().split(' ').map(str::to_owned).collect();
    let last = words.len() - 1;
    let mut after_break = true;
    words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let small = SMALL.contains(&w.as_str()) && !after_break && i != last;
            after_break = w.ends_with([':', '-', '.']);
            if ROMAN.contains(&w.as_str()) {
                w.to_uppercase()
            } else if small {
                w.clone()
            } else {
                capital(w)
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Trims separators and empty brackets from both ends.
pub fn tidy(s: &str) -> String {
    rx!(EMPTY, r"\(\s*\)|\[\s*\]|\{\s*\}");
    let s = EMPTY.replace_all(s, " ");
    let mut s = s.trim_matches(|c: char| c.is_whitespace() || "-_.,~|+–—".contains(c)).to_owned();
    // A bracket left without its partner.
    for (a, b) in [('(', ')'), ('[', ']'), ('{', '}')] {
        if s.matches(a).count() > s.matches(b).count()
            && let Some(i) = s.rfind(a)
        {
            s.replace_range(i..=i, " ");
        }
        if s.starts_with(b) || (s.ends_with(b) && !s.contains(a)) {
            s = s.trim_matches(b).to_owned();
        }
    }
    SPACES.replace_all(&s, " ").trim_matches(|c: char| c.is_whitespace() || "-_,~|–—".contains(c)).to_owned()
}

/// Letters and digits in lower case, accents folded, `&` as `and`: for comparing titles.
pub fn key(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().replace('&', " and ").chars() {
        let c = match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => 'a',
            'è' | 'é' | 'ê' | 'ë' | 'ē' => 'e',
            'ì' | 'í' | 'î' | 'ï' | 'ī' => 'i',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => 'o',
            'ù' | 'ú' | 'û' | 'ü' | 'ū' => 'u',
            'ç' | 'č' => 'c',
            'ñ' => 'n',
            'š' => 's',
            'ž' => 'z',
            'ý' => 'y',
            '\'' | '’' | '.' => continue,
            c if c.is_alphanumeric() => c,
            _ => ' ',
        };
        out.push(c);
    }
    let words: Vec<&str> = out.split_whitespace().collect();
    match words.as_slice() {
        ["the" | "a" | "an", rest @ ..] if !rest.is_empty() => rest.join(" "),
        w => w.join(" "),
    }
}

/// How alike two titles are, 0 to 1.
pub fn alike(a: &str, b: &str) -> f64 {
    let (a, b) = (key(a), key(b));
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    // The work grows with both lengths, and no title is this long.
    const LONGEST: usize = 600;
    let (x, y): (Vec<char>, Vec<char>) = (a.chars().take(LONGEST).collect(), b.chars().take(LONGEST).collect());
    let mut row: Vec<usize> = (0..=y.len()).collect();
    for (i, c) in x.iter().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, d) in y.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = if c == d { diag } else { 1 + diag.min(up).min(row[j]) };
            diag = up;
        }
    }
    1.0 - row[y.len()] as f64 / x.len().max(y.len()) as f64
}

/// Makes a value safe as part of one file or folder name on Windows, macOS and Linux.
pub fn safe(s: &str) -> String {
    crate::chars::Chars::default().clean(s)
}

/// "4.7 GB". Counted in thousands, as systems and drive makers do.
pub fn size(bytes: u64) -> String {
    let mut n = bytes as f64;
    for unit in ["bytes", "KB", "MB", "GB"] {
        if n < 999.5 {
            return if unit == "bytes" || n >= 99.5 { format!("{n:.0} {unit}") } else { format!("{n:.1} {unit}") };
        }
        n /= 1000.0;
    }
    format!("{n:.1} TB")
}

/// Text that is safe to print: nothing in it can move the cursor, colour the screen or turn the line around. Lines and
/// tabs stay. For everything a file, a server or a service said.
pub fn printable(s: &str) -> String {
    s.chars().filter(|c| matches!(c, '\n' | '\t') || !c.is_control() && !crate::vet::turns(*c)).collect()
}

/// Finishes one path part: no trailing dot or space, no name Windows keeps for itself, not too long, and nothing
/// invisible that makes "exe.mkv" read as something else. `room` is kept free for an ending.
pub fn safe_part(s: &str, room: usize) -> String {
    let s: String = s.chars().filter(|c| !c.is_control() && !crate::vet::turns(*c)).collect();
    // A name that starts with a dot is hidden, and the server skips it.
    let mut s = s.trim_start_matches(|c: char| c == '.' || c.is_whitespace()).to_owned();
    s.truncate(s.trim_end_matches(|c: char| c == '.' || c.is_whitespace()).len());
    let most = 240usize.saturating_sub(room);
    if s.len() > most {
        let mut i = most;
        while !s.is_char_boundary(i) {
            i -= 1;
        }
        s.truncate(i);
        s.truncate(s.trim_end_matches(|c: char| c == '.' || c == '-' || c.is_whitespace()).len());
    }
    // Windows looks only at what stands before the first dot, and there a space at the end doesn't count.
    let stem = s.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let numbered = |p: &str| {
        stem.strip_prefix(p).is_some_and(|n| {
            let mut c = n.chars();
            matches!((c.next(), c.next()), (Some('1'..='9' | '¹' | '²' | '³'), None))
        })
    };
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || numbered("COM")
        || numbered("LPT")
    {
        s.insert(0, '_');
    }
    s
}

/// The ending in lower case. Always as long as it is in the name: some letters aren't in both cases.
pub fn ext_of(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 && name.len() - i <= 12 => name[i + 1..].to_ascii_lowercase(),
        _ => String::new(),
    }
}
