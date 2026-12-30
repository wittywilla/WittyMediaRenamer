//! Tells when what a source sent looks malformed, so a person can be asked before it is used.
//!
//! These are doubts, not dangers: "use it anyway" accepts odd data and nothing more. What keeps files safe (names,
//! paths, programs, addresses) is done where the data is used, and doesn't look at what was decided here.

use std::collections::{HashMap, HashSet};

use crate::chapters::Set;
use crate::lookup::{ABSOLUTE, AIRED, Found, Order, Source};
use crate::model::Kind;
use crate::text::rx;

/// Something in a source's data that doesn't look right.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Doubt {
    /// Who sent it.
    pub source: String,
    /// What is wrong, as a plain sentence.
    pub what: String,
    /// The data itself: short, on one line, and with nothing in it that could act on a screen.
    pub value: String,
}

/// More than this helps nobody.
const MOST: usize = 12;
const LONG_TITLE: usize = 300;
const LONG_TEXT: usize = 20_000;
/// The longest-running shows are near 20,000.
const LAST_EPISODE: u32 = 50_000;
const FIRST_YEAR: i32 = 1870;

struct Doubts {
    source: String,
    list: Vec<Doubt>,
}

impl Doubts {
    fn new(source: &str) -> Doubts {
        Doubts { source: harmless(source), list: Vec::new() }
    }
    fn add(&mut self, what: impl Into<String>, value: &str) {
        let what = what.into();
        // One line for each sort of problem, with the first case of it.
        if self.list.len() < MOST && !self.list.iter().any(|d| d.what == what) {
            self.list.push(Doubt { source: self.source.clone(), what, value: harmless(value) });
        }
    }
    /// Checks one text that can end up in a file's name.
    fn name(&mut self, what: &str, s: &str, longest: usize, code_is_fine: bool) {
        if s.chars().any(char::is_control) {
            self.add(format!("The {what} has control characters in it"), s);
        }
        if s.chars().any(turns) || hidden_tag(s) {
            self.add(format!("The {what} has invisible characters that change how it reads"), s);
        }
        if s.chars().count() > longest {
            self.add(format!("The {what} is far too long"), s);
        }
        if marks_flood(s) {
            self.add(format!("The {what} has piled-up accents"), s);
        }
        if has_code(s) || !code_is_fine && TAG.is_match(s) {
            self.add(format!("The {what} has web page code in it"), s);
        }
        if ENTITY.is_match(s) {
            self.add(format!("The {what} has web page signs that weren't turned back into letters"), s);
        }
        if is_garbled(s) {
            self.add(format!("The {what} has garbled letters"), s);
        }
        if is_path(s) {
            self.add(format!("The {what} looks like a place on a disk, not a name"), s);
        }
    }
    /// Checks a longer text, which never becomes a name.
    fn text(&mut self, what: &str, s: &str) {
        if s.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
            self.add(format!("The {what} has control characters in it"), s);
        }
        if s.chars().nth(LONG_TEXT).is_some() {
            self.add(format!("The {what} is far too long"), s);
        }
        if has_code(s) {
            self.add(format!("The {what} has web page code in it"), s);
        }
        if is_garbled(s) {
            self.add(format!("The {what} has garbled letters"), s);
        }
    }
    fn date(&mut self, what: &str, d: &str) {
        if !d.is_empty() && !is_date(d) {
            self.add(format!("The {what} isn't a possible date"), d);
        }
    }
    fn picture(&mut self, what: &str, url: &str) {
        if !url.is_empty()
            && let Err(why) = crate::net::check_url(url)
        {
            self.add(format!("The link to the {what} can't be used: {why}"), url);
        }
    }
}

/// Whether nothing is wrong with a title that is only one of many: such a one is left out, and nobody is asked.
pub(crate) fn is_fine_title(s: &str) -> bool {
    let mut d = Doubts::new("");
    d.name("title", s, 200, false);
    d.list.is_empty()
}

/// A short excerpt that can be shown anywhere: one line, and what can't be seen is written out.
pub fn harmless(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i == 80 {
            out.push('…');
            break;
        }
        if c.is_control() || turns(c) || ('\u{E0000}'..='\u{E007F}').contains(&c) {
            out.push_str(&format!("[U+{:04X}]", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

/// Characters that turn text around or can't be seen. The plain marks of Hebrew and Arabic (U+200E, U+200F) and the
/// joiners of Persian, Hindi and emoji belong to real titles.
pub(crate) fn turns(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200B}' | '\u{2028}' | '\u{2029}' | '\u{2060}' | '\u{FEFF}')
}

/// Invisible letters are only right in the flags of England, Scotland and Wales.
fn hidden_tag(s: &str) -> bool {
    s.chars().any(|c| ('\u{E0000}'..='\u{E007F}').contains(&c)) && !s.contains('\u{1F3F4}')
}

fn marks_flood(s: &str) -> bool {
    let mut run = 0;
    s.chars().any(|c| {
        run = if ('\u{300}'..='\u{36F}').contains(&c) { run + 1 } else { 0 };
        run > 4
    })
}

// Only what is really HTML: `<lantern/>` can be a show, and "I <3 Kelp" a song.
rx!(
    TAG,
    r"(?i)<\s*/?\s*(?:a|b|i|u|em|strong|p|br|hr|div|span|script|style|img|iframe|svg|object|embed|link|meta|form|input|button|h[1-6]|html|head|body|table|t[dr]|ul|ol|li|font|video|audio|textarea|select|base|template)(?:\s[^<>]*)?/?\s*>"
);
rx!(ENTITY, r"(?i)&(?:amp|quot|apos|lt|gt|nbsp|#\d{2,6}|#x[0-9a-f]{2,5});");

/// Code that does something, as opposed to a video about `<div>`.
fn has_code(s: &str) -> bool {
    rx!(
        ACTS,
        r#"(?i)<\s*(?:script|iframe|object|embed|svg|img|link|meta|style|base|form)\s[^<>]*=|<\s*script[^<>]*>.*<\s*/\s*script|<!--|<!\[CDATA\[|<!DOCTYPE|<!ENTITY|<\?(?:xml|php)|\bon(?:error|load|click|mouseover|focus|toggle)\s*=\s*\S|\b(?:java|vb)script:\s*[\w.]+\s*\(|\bdata:text/html"#
    );
    ACTS.is_match(s)
}

/// Letters that were read in the wrong encoding: "KÃ©ramon", "donâ€™t", or U+FFFD. "NÃO" and "Âge" are words.
fn is_garbled(s: &str) -> bool {
    rx!(LATIN, r"[ÃÂ][\u{80}-\u{9F}¡-ª¬-º¼-¿€‚ƒ„†‡ˆ‰Š‹ŒŽ•˜™š›œžŸ]|â€|ï»¿|ðŸ");
    rx!(OTHERS, r"(?:[ÐÑ][\u{80}-\u{BF}€‚ƒ„…†‡ˆ‰Š‹ŒŽ‘’“”•–—˜™š›œžŸ]){3}");
    rx!(EAST, r"(?:[ã-é][\u{80}-\u{BF}€‚ƒ„…†‡ˆ‰Š‹ŒŽ‘’“”•–—˜™š›œžŸ]{1,2}){3}");
    // Every letter lost: "????? ???". "?" and "???" are films.
    let lost = s.matches('?').count() > 3 && s.chars().all(|c| c == '?' || c.is_whitespace());
    s.contains('\u{FFFD}') || lost || LATIN.is_match(s) || OTHERS.is_match(s) || EAST.is_match(s)
}

/// Parts of a path. "Moss/low tide", "3/14", "Q/R/S" and "...And the Kettle Sang" can be titles.
fn is_path(s: &str) -> bool {
    rx!(
        PATH,
        r"(?i)(?:^|[/\\])\.\.(?:[/\\]|$)|^[a-z]:[\\/]|^\\\\|^~[/\\]|^/(?:etc|usr|var|home|root|users|tmp|bin|dev|proc|system|library|volumes|private|opt)/|^file:/|::\$data|%2e%2e(?:%2f|%5c|/)|\.\.%(?:2f|5c)"
    );
    PATH.is_match(s)
}

fn this_year() -> i32 {
    jiff::ZonedDateTime::now().year().into()
}

fn year_fits(y: i32) -> bool {
    // Films are announced years ahead.
    (FIRST_YEAR..=this_year() + 15).contains(&y)
}

/// A day, a month or a year alone. MusicBrainz writes `????` for what it doesn't know.
fn is_date(d: &str) -> bool {
    let parts: Vec<&str> = d.split('-').collect();
    let known = |p: &str| !p.contains('?');
    let ok = match parts[..] {
        [y] | [y, _] | [y, _, _] if y.len() == 4 => !known(y) || y.parse().is_ok_and(year_fits),
        _ => return false,
    };
    ok && match parts[1..] {
        [] => true,
        [m] | [m, _] if !known(m) => m == "??",
        [m] => m.len() == 2 && m.parse::<u8>().is_ok_and(|m| (1..=12).contains(&m)),
        [m, day] if !known(day) => day == "??" && m.parse::<u8>().is_ok_and(|m| (1..=12).contains(&m)),
        [m, day] if !known(parts[0]) => {
            m.parse::<u8>().is_ok_and(|m| (1..=12).contains(&m))
                && day.parse::<u8>().is_ok_and(|d| (1..=31).contains(&d))
        }
        _ => d.parse::<jiff::civil::Date>().is_ok(),
    }
}

/// Whether an id has the shape its service gives them. Services not known here pass.
pub fn id_fits(service: &str, id: &str) -> bool {
    let digits =
        |s: &str, least: usize, most: usize| (least..=most).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    match service {
        "imdb" => id.strip_prefix("tt").is_some_and(|n| digits(n, 5, 12)),
        "tmdb" | "tvdb" | "tvmaze" => digits(id, 1, 12),
        "wikidata" => id.strip_prefix('Q').is_some_and(|n| digits(n, 1, 12)),
        "youtube" => id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        s if s.starts_with("musicbrainz") => {
            id.len() == 36
                && id
                    .bytes()
                    .enumerate()
                    .all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
        }
        _ => true,
    }
}

fn service(s: Source) -> &'static str {
    match s {
        Source::TvMaze => "tvmaze",
        Source::Tmdb => "tmdb",
        Source::Tvdb => "tvdb",
        Source::Wikidata => "wikidata",
        Source::MusicBrainz => "musicbrainz-recording",
        Source::YouTube => "youtube",
        Source::GameList => "",
    }
}

/// What is doubtful about a title, and about the episodes a source gave for it.
pub fn title(f: &Found, orders: &[Order]) -> Vec<Doubt> {
    let mut d = Doubts::new(f.source.label());
    // What was seen while the answer was read, and can't be seen in the result.
    for (what, value) in &f.odd {
        d.add(what.clone(), value);
    }
    // Videos are about anything, web pages too.
    let code = f.kind == Kind::Creator;
    let longest = if matches!(f.kind, Kind::Music | Kind::MusicVideo) { 1000 } else { LONG_TITLE };
    if f.title.trim().is_empty() {
        d.add("There is no title", "");
    }
    for (what, s) in [
        ("title", &f.title),
        ("original title", &f.original_title),
        ("artist", &f.artist),
        ("album", &f.album),
        ("collection", &f.collection),
    ] {
        d.name(what, s, longest, code);
    }
    d.text("description", &f.overview);
    d.text("tagline", &f.tagline);
    for s in f.genres.iter().chain(&f.studios).chain(&f.countries) {
        d.text("list of genres, studios and countries", s);
    }
    for p in &f.people {
        d.text("list of people", &p.name);
        d.text("list of people", &p.character);
    }
    if let Some(y) = f.year.filter(|y| !year_fits(*y)) {
        d.add("The year isn't possible", &y.to_string());
    }
    d.date("release date", &f.released);
    if f.track.is_some_and(|t| t > 9999) {
        d.add("The track number isn't possible", &f.track.unwrap_or(0).to_string());
    }
    if f.source != Source::GameList && !id_fits(service(f.source), &f.id) {
        d.add("The id doesn't look like one of this source's", &f.id);
    }
    for (k, v) in &f.ids {
        if !id_fits(k, v) {
            d.add(format!("The {} id has the wrong shape", harmless(k)), v);
        }
    }
    d.picture("poster", &f.poster);
    d.picture("background picture", &f.backdrop);
    d.picture("logo", &f.logo);
    for c in &f.names.companies {
        if let crate::companies::Logo::Url(u) = &c.logo {
            d.picture("logo of a company", u);
        }
    }
    let fits = match f.source {
        Source::TvMaze => f.kind.is_series(),
        Source::Tmdb | Source::Tvdb => f.kind.is_series() || matches!(f.kind, Kind::Movie | Kind::Disc),
        Source::Wikidata => matches!(f.kind, Kind::Movie | Kind::Disc),
        Source::MusicBrainz => matches!(f.kind, Kind::Music | Kind::MusicVideo),
        Source::YouTube => f.kind == Kind::Creator,
        Source::GameList => f.kind == Kind::Game,
    };
    if !fits {
        d.add("The answer is about another kind of thing than was asked for", f.kind.label());
    }
    for o in orders {
        order(&mut d, o);
    }
    d.list
}

fn order(d: &mut Doubts, o: &Order) {
    d.name("name of an episode order", &o.label, LONG_TITLE, false);
    let mut numbers: HashMap<(u32, u32), usize> = HashMap::new();
    let mut ids = HashSet::new();
    let (mut twice, mut unnamed) = (0, 0);
    let mut first = String::new();
    let seasons = u32::try_from(this_year() + 15).unwrap_or(3000);
    for e in &o.eps {
        let at = format!("S{:02}E{:02}", e.season, e.number);
        // `u32::MAX` stands for a number that was there but wasn't one.
        if e.season == u32::MAX || e.number == u32::MAX {
            d.add("An episode's number isn't a number", &e.title);
        } else if e.number > LAST_EPISODE || e.season > seasons {
            d.add("An episode's number is far too large", &at);
        }
        let n = numbers.entry((e.season, e.number)).or_default();
        *n += 1;
        if *n > 1 {
            // Episode 0 is real, once a season; several are episodes without a number.
            if e.number == 0 {
                unnamed += 1
            } else {
                twice += 1
            }
            if first.is_empty() {
                first.clone_from(&at);
            }
        }
        if o.key == AIRED {
            if e.id.is_empty() {
                d.add("An episode has no id", &at);
            } else if !ids.insert(e.id.as_str()) {
                d.add("Two episodes have the same id", &at);
            }
        }
        d.name("title of an episode", &e.title, LONG_TITLE, false);
        d.text("description of an episode", &e.overview);
        d.date("date of an episode", &e.aired);
        d.picture("picture of an episode", &e.image);
    }
    // Discs and regions do put two stories under one number. As aired, each has its own.
    let strict = o.key == AIRED || o.key == ABSOLUTE;
    let many = |n: usize| if strict { n > 0 } else { n * 4 > o.eps.len() };
    if many(twice) {
        d.add("Several episodes have the same number", &first);
    }
    if many(unnamed) {
        d.add("Several episodes have no number", &first);
    }
}

/// What is doubtful about a list of chapters. `length` is the video's, in seconds.
pub fn chapters(s: &Set, length: Option<f64>) -> Vec<Doubt> {
    let mut d = Doubts::new(&s.source);
    for (what, value) in &s.odd {
        d.add(what.clone(), value);
    }
    if s.marks.len() > 2000 {
        d.add("There are far too many chapters", &s.marks.len().to_string());
    }
    let mut last = f64::NEG_INFINITY;
    for m in &s.marks {
        let at = clock(m.start);
        if !m.start.is_finite() || m.end.is_some_and(|e| !e.is_finite()) {
            d.add("A chapter's time isn't a number", &m.title);
            continue;
        }
        if m.start < 0.0 {
            d.add("A chapter starts before the video does", &at);
        }
        if m.end.is_some_and(|e| e < m.start) {
            d.add("A chapter ends before it starts", &at);
        }
        if length.is_some_and(|l| m.start > l + 1.0 || m.end.is_some_and(|e| e > l + 5.0)) {
            d.add("A chapter goes on after the video's end", &at);
        }
        // Parts to skip may lie inside chapters.
        if m.segment.is_empty() {
            if m.start < last {
                d.add("The chapters aren't in order", &at);
            }
            last = m.start;
        }
        if m.certainty.is_some_and(|c| !(0.0..=1.0).contains(&c)) {
            d.add("How sure the source is makes no sense", &m.certainty.unwrap_or(0.0).to_string());
        }
        d.name("name of a chapter", &m.title, LONG_TITLE, false);
    }
    d.list
}

fn clock(t: f64) -> String {
    if !t.is_finite() {
        return "no time".into();
    }
    let s = t.abs().min(1e9) as u64;
    format!("{}{}:{:02}:{:02}", if t < 0.0 { "-" } else { "" }, s / 3600, s / 60 % 60, s % 60)
}

/// What is doubtful about a subtitle file, as [`crate::subs::download`] gives it. `length` is the video's, in seconds.
pub fn subtitle(source: &str, data: &[u8], length: Option<f64>) -> Vec<Doubt> {
    let mut d = Doubts::new(source);
    let text = crate::subs::to_utf8(data);
    if data.starts_with(b"MZ") || data.starts_with(b"\x7fELF") || data.starts_with(b"PK\x03\x04") || text.contains('\0')
    {
        d.add("This is a program or an archive, not a subtitle", "");
        return d.list;
    }
    if text.contains('\u{FFFD}') || is_garbled(&text) {
        let line = text.lines().find(|l| is_garbled(l)).unwrap_or("");
        d.add("The subtitle has garbled letters", line);
    }
    if let Some(l) = text.lines().find(|l| has_code(l)) {
        d.add("The subtitle has web page code in it", l);
    }
    if let Some(l) = text.lines().find(|l| l.chars().any(|c| c.is_control() && c != '\t' && c != '\r')) {
        d.add("The subtitle has control characters in it", l);
    }
    // A line of an embedded font can be long; a spoken one can't.
    if let Some(l) = text.lines().find(|l| l.len() > 20_000) {
        d.add("The subtitle has a line that is far too long", l);
    }
    rx!(CUE, r"(\d{1,3}):(\d\d):(\d\d)[.,]\d{1,3}\s*-->\s*(\d{1,3}):(\d\d):(\d\d)");
    rx!(DIALOGUE, r"(?m)^Dialogue:[^,]*,\s*(\d{1,3}):(\d\d):(\d\d)[.,]\d+,\s*(\d{1,3}):(\d\d):(\d\d)");
    rx!(SHORT, r"(?m)^\s*(?:\d+:)?\d\d:\d\d\.\d{3}\s*-->|^\{\d+\}\{\d+\}");
    let num = |c: &regex::Captures<'_>, i: usize| c[i].parse::<f64>().unwrap_or(0.0);
    let (mut count, mut backwards, mut end) = (0usize, 0usize, 0.0f64);
    let mut before = 0.0;
    for c in CUE.captures_iter(&text).chain(DIALOGUE.captures_iter(&text)) {
        let a = num(&c, 1) * 3600.0 + num(&c, 2) * 60.0 + num(&c, 3);
        let b = num(&c, 4) * 3600.0 + num(&c, 5) * 60.0 + num(&c, 6);
        count += 1;
        backwards += usize::from(a + 60.0 < before && !text.contains("[Events]") || b < a);
        before = a;
        end = end.max(a);
    }
    if count == 0 && !SHORT.is_match(&text) {
        d.add("There are no timed lines in this subtitle", text.lines().next().unwrap_or(""));
    }
    if count > 100_000 {
        d.add("The subtitle has far too many lines", &count.to_string());
    }
    if backwards > 0 {
        d.add("The subtitle's times go backwards", &backwards.to_string());
    }
    // Credits of a longer cut are common; a subtitle for another video isn't this one's.
    if let Some(l) = length.filter(|l| *l > 0.0 && end > l + 120.0) {
        d.add("The subtitle goes on long after the video's end", &format!("{} of {}", clock(end), clock(l)));
    }
    d.list
}
