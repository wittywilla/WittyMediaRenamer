//! Titles in other languages: what the sources know, and which of it is kept. They go into the `translations` of the
//! witty files, so a server can show each reader their own.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use witty_format::lang::canonical;

use crate::lookup::{Found, Order, Source, arr, id_part, s, tmdb, tvdb};
use crate::model::Kind;
use crate::net::{self, Ask};
use crate::settings::Settings;
use crate::text;

/// A title in one language.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Title {
    /// A language tag: `de`, `pt-BR`, or `ja-Latn` for Japanese in Latin letters.
    pub lang: String,
    pub text: String,
    pub overview: String,
}

/// What one service calls it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Service {
    /// `tmdb`, `tvdb`, `tvmaze`, `wikidata`, `anilist`, `musicbrainz`, `youtube`, `no-intro`, or a person's own word.
    pub source: String,
    pub id: String,
    /// As the service said it. It is never changed.
    pub title: String,
    pub original: String,
    /// When it was asked.
    pub fetched: String,
    /// The title that is shown was taken from here.
    pub chosen: bool,
    /// What a person says it should be. This goes first.
    pub correction: String,
    /// When they said so.
    pub corrected: String,
}

fn now() -> String {
    jiff::Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

impl Service {
    /// The name to show and to use.
    pub fn shown(&self) -> &str {
        if self.correction.is_empty() { &self.title } else { &self.correction }
    }

    /// Takes a person's words. The service's own, or none, end the correction.
    pub fn correct(&mut self, t: &str) {
        let t = t.trim();
        let t = if t == self.title { "" } else { t };
        if t != self.correction {
            self.correction = t.into();
            self.corrected = if t.is_empty() { String::new() } else { now() };
        }
    }
}

/// Any other name: an alias, a working title, what it is called in one country.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Other {
    pub title: String,
    pub lang: String,
    pub note: String,
}

/// Every name of a film, show, song, game or video.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Names {
    pub titles: Vec<Title>,
    pub services: Vec<Service>,
    pub others: Vec<Other>,
    /// Networks, studios, labels and the like.
    pub companies: Vec<crate::companies::Company>,
    /// A person changed `companies`, so nothing is added to it by itself.
    pub own_companies: bool,
}

pub const SERVICES: &[(&str, &str)] = &[
    ("tmdb", "TMDB"), ("tvdb", "TheTVDB"), ("tvmaze", "TVmaze"), ("wikidata", "Wikidata"), ("anilist", "AniList"),
    ("musicbrainz", "MusicBrainz"), ("youtube", "YouTube"), ("no-intro", "No-Intro / Redump"),
];

pub fn service_name(key: &str) -> &str {
    SERVICES.iter().find(|(k, _)| *k == key).map_or(key, |(_, n)| n)
}

pub fn service_key(s: Source) -> &'static str {
    match s {
        Source::TvMaze => "tvmaze",
        Source::Tmdb => "tmdb",
        Source::Tvdb => "tvdb",
        Source::Wikidata => "wikidata",
        Source::MusicBrainz => "musicbrainz",
        Source::YouTube => "youtube",
        Source::GameList => "no-intro",
    }
}

/// Which titles in other languages are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Others {
    None,
    Chosen,
    #[default]
    All,
}

impl Others {
    pub const ALL: [Others; 3] = [Others::None, Others::Chosen, Others::All];
    pub fn label(self) -> &'static str {
        match self {
            Others::None => "None",
            Others::Chosen => "Chosen",
            Others::All => "All known",
        }
    }
}

/// Of one title. There are not many more languages with films.
const MOST: usize = 150;

fn base(tag: &str) -> &str {
    tag.split('-').next().unwrap_or(tag)
}

/// The language's name, with what sets it apart: "Japanese (Latin letters)", "Portuguese (BR)".
pub fn name(tag: &str) -> String {
    let n = crate::lang::name(base(tag));
    match tag.split_once('-') {
        Some((_, "Latn")) => format!("{n} (Latin letters)"),
        Some((_, x)) => format!("{n} ({x})"),
        None => n,
    }
}

impl Names {
    pub fn is_empty(&self) -> bool {
        self.titles.is_empty() && self.services.is_empty() && self.others.is_empty() && self.companies.is_empty()
    }

    /// Adds a title if it is fit to be one. A second one in a language is another name.
    fn add(&mut self, tag: &str, title: &str, overview: &str) {
        let (Some(lang), title) = (canonical(tag), title.trim()) else { return self.other(title, "", "") };
        if matches!(lang.as_str(), "mul" | "und" | "zxx" | "mis") || self.titles.len() >= MOST {
            return self.other(title, "", "");
        }
        match self.titles.iter().find(|t| t.lang == lang) {
            Some(t) if t.text == title => {}
            Some(_) => self.other(title, &lang, ""),
            None if title.is_empty() || !crate::vet::is_fine_title(title) => {}
            None => self.titles.push(Title { lang, text: title.into(), overview: text::printable(overview.trim()).chars().take(20_000).collect() }),
        }
    }

    fn other(&mut self, title: &str, tag: &str, note: &str) {
        let title = title.trim();
        if title.is_empty() || self.others.len() >= MOST || !crate::vet::is_fine_title(title) || self.others.iter().any(|o| o.title == title) {
            return;
        }
        let note = if crate::vet::is_fine_title(note) { note.trim() } else { "" };
        self.others.push(Other { title: title.into(), lang: canonical(tag).unwrap_or_default(), note: note.into() });
    }

    fn service(&mut self, x: Service) {
        let fine = |t: String| if crate::vet::is_fine_title(&t) { t } else { String::new() };
        let x = Service { title: fine(x.title), original: fine(x.original), correction: fine(x.correction), ..x };
        if !x.shown().is_empty() && !self.services.iter().any(|y| y.source == x.source) {
            self.services.push(x);
        }
    }
}

fn is_latin(t: &str) -> bool {
    t.chars().filter(|c| c.is_alphabetic()).all(|c| (c as u32) < 0x250 || ('\u{1E00}'..='\u{1EFF}').contains(&c))
}

/// Marks a title that is written in other letters than its language usually is.
fn with_script(lang: &str, title: &str) -> String {
    let other = ["ja", "ko", "zh", "ru", "uk", "bg", "el", "ar", "he", "fa", "hi", "th"].contains(&base(lang));
    let letters = title.chars().any(char::is_alphabetic);
    if other && letters && is_latin(title) && !lang.contains("Latn") { format!("{}-Latn", base(lang)) } else { lang.into() }
}

/// From TMDB's `translations`.
pub(crate) fn of_tmdb(v: &Value, tv: bool) -> Names {
    let mut out = Names::default();
    let key = if tv { "name" } else { "title" };
    let own = s(&v["original_language"]);
    out.add(&own, &s(&v[if tv { "original_name" } else { "original_title" }]), "");
    let all = arr(&v["translations"]["translations"]);
    let all = &all[..all.len().min(500)];
    for t in all {
        let l = s(&t["iso_639_1"]);
        let same = all.iter().filter(|x| x["iso_639_1"] == t["iso_639_1"]).count();
        // The region only where it tells two apart.
        let tag = if same > 1 { format!("{l}-{}", s(&t["iso_3166_1"])) } else { l };
        out.add(&tag, &s(&t["data"][key]), &s(&t["data"]["overview"]));
    }
    for t in arr(&v["alternative_titles"][if tv { "results" } else { "titles" }]).iter().take(500) {
        let note = [s(&t["iso_3166_1"]), s(&t["type"])].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
        out.other(&s(&t["title"]), "", &note);
    }
    out
}

/// TheTVDB's codes have three letters, and two of their own.
fn tvdb_tag(c: &str) -> &str {
    match c {
        "zhtw" => "zh-TW",
        "pt" => "pt-BR",
        c => c,
    }
}

pub(crate) fn of_tvdb(v: &Value) -> Names {
    let mut out = Names::default();
    let about = |l: &Value| {
        arr(&v["translations"]["overviewTranslations"]).iter().find(|o| o["language"] == *l).map(|o| s(&o["overview"])).unwrap_or_default()
    };
    for t in arr(&v["translations"]["nameTranslations"]).iter().take(500) {
        let l = s(&t["language"]);
        if t["isAlias"] == true { out.other(&s(&t["name"]), tvdb_tag(&l), "") } else { out.add(tvdb_tag(&l), &s(&t["name"]), &about(&t["language"])) }
    }
    for a in arr(&v["aliases"]).iter().take(500) {
        out.other(&s(&a["name"]), tvdb_tag(&s(&a["language"])), "");
    }
    out
}

/// TVmaze says a country, not a language: only those with one language that nearly everyone there reads.
pub(crate) fn of_tvmaze(v: &Value) -> Names {
    const ONE: &[(&str, &str)] = &[
        ("JP", "ja"), ("KR", "ko"), ("CN", "zh-Hans"), ("TW", "zh-Hant"), ("DE", "de"), ("AT", "de"), ("FR", "fr"), ("ES", "es"),
        ("MX", "es-MX"), ("IT", "it"), ("BR", "pt-BR"), ("PT", "pt-PT"), ("RU", "ru"), ("UA", "uk"), ("PL", "pl"), ("CZ", "cs"),
        ("SK", "sk"), ("HU", "hu"), ("RO", "ro"), ("BG", "bg"), ("GR", "el"), ("TR", "tr"), ("SE", "sv"), ("NO", "nb"),
        ("DK", "da"), ("FI", "fi"), ("NL", "nl"), ("IL", "he"), ("IR", "fa"), ("TH", "th"), ("VN", "vi"), ("ID", "id"),
        ("HR", "hr"), ("RS", "sr"), ("SI", "sl"), ("EE", "et"), ("LV", "lv"), ("LT", "lt"), ("IS", "is"),
    ];
    let mut out = Names::default();
    for a in arr(&v["_embedded"]["akas"]).iter().take(500) {
        let (c, t) = (s(&a["country"]["code"]), s(&a["name"]));
        if let Some((_, l)) = ONE.iter().find(|(k, _)| *k == c) {
            out.add(&with_script(l, &t), &t, "");
        } else {
            out.other(&t, "", &s(&a["country"]["name"]));
        }
    }
    out
}

pub(crate) fn of_wikidata(e: &Value) -> Names {
    let mut out = Names::default();
    for c in arr(&e["claims"]["P1476"]).iter().take(20) {
        let v = &c["mainsnak"]["datavalue"]["value"];
        out.add(&s(&v["language"]), &s(&v["text"]), "");
    }
    for (k, v) in e["labels"].as_object().into_iter().flatten().take(500) {
        out.add(k, &s(&v["value"]), "");
    }
    out
}

fn of_anilist(q: &str) -> Names {
    let mut out = Names::default();
    let ask = "query($q:String){Page(perPage:5){media(search:$q,type:ANIME){id countryOfOrigin title{romaji english native}}}}";
    let body = json!({"query": ask, "variables": {"q": q}});
    let Ok(v) = net::ask_json(&Ask { url: "https://graphql.anilist.co", headers: &[], body: Some(body) }) else { return out };
    let fit = |m: &Value| ["romaji", "english", "native"].iter().map(|k| text::alike(&s(&m["title"][k]), q)).fold(0.0, f64::max);
    let Some(m) = arr(&v["data"]["Page"]["media"]).iter().take(20).max_by(|a, b| fit(a).total_cmp(&fit(b))) else { return out };
    if fit(m) < 0.8 {
        return out;
    }
    let own = match s(&m["countryOfOrigin"]).as_str() {
        "KR" => "ko",
        "CN" => "zh-Hans",
        "TW" => "zh-Hant",
        _ => "ja",
    };
    out.add(own, &s(&m["title"]["native"]), "");
    out.add(&format!("{}-Latn", base(own)), &s(&m["title"]["romaji"]), "");
    out.add("en", &s(&m["title"]["english"]), "");
    let t = &m["title"];
    let shown = [s(&t["english"]), s(&t["romaji"])].into_iter().find(|t| !t.is_empty()).unwrap_or_default();
    out.service(Service { source: "anilist".into(), id: s(&m["id"]), title: shown, original: s(&t["native"]), fetched: now(), ..Service::default() });
    out
}

/// A song's names in other languages. One question for each song, so only when languages were chosen.
fn of_musicbrainz(id: &str) -> Names {
    let mut out = Names::default();
    let Ok(id) = id_part(id) else { return out };
    let Ok(v) = net::json(&format!("https://musicbrainz.org/ws/2/recording/{id}?fmt=json&inc=aliases"), &[]) else { return out };
    let all = arr(&v["aliases"]);
    for first in [true, false] {
        for a in all.iter().take(500).filter(|a| (a["primary"] == true) == first) {
            out.add(&s(&a["locale"]), &s(&a["name"]), "");
        }
    }
    out
}

fn keep(st: &Settings, v: &mut Vec<Title>) {
    match st.other_titles {
        Others::None => v.clear(),
        Others::Chosen => v.retain(|t| st.title_languages.iter().any(|l| base(l) == base(&t.lang))),
        Others::All => {}
    }
}

/// Completes what the source's own answer held, by the settings. `names` is what that source calls it.
pub(crate) fn finish(st: &Settings, f: &mut Found, names: &[String]) {
    let mut v = std::mem::take(Arc::make_mut(&mut f.names));
    if st.other_titles != Others::None {
        if f.kind == Kind::Anime {
            // Two sources can know it by different names.
            let more = names.iter().filter(|n| !n.is_empty()).map(|n| of_anilist(n)).find(|m| !m.titles.is_empty());
            if let Some(m) = more {
                m.titles.iter().for_each(|t| v.add(&t.lang, &t.text, ""));
                m.services.into_iter().for_each(|x| v.service(x));
            }
        }
        if f.source == Source::MusicBrainz && !st.title_languages.is_empty() {
            let m = of_musicbrainz(&f.id);
            v.titles.extend(m.titles);
            v.others.extend(m.others);
        }
    } else {
        v.others.clear();
    }
    keep(st, &mut v.titles);
    f.names = Arc::new(v);
}

/// The same work at another service: they share an id, or both its name and its year fit.
fn is_same(a: &Found, b: &Found) -> bool {
    let shared = |k: &str| a.ids.get(k).zip(b.ids.get(k)).map(|(x, y)| x == y);
    let ids: Vec<bool> = ["imdb", "tmdb", "tvdb", "tvmaze", "wikidata"].iter().filter_map(|k| shared(k)).collect();
    if !ids.is_empty() {
        return ids.contains(&true);
    }
    let near = a.year.zip(b.year).is_some_and(|(x, y)| (x - y).abs() <= 1);
    let names = |f: &Found| [text::key(&f.title), text::key(&f.original_title)];
    near && names(a).iter().any(|x| !x.is_empty() && names(b).contains(x))
}

/// What each service that answered calls `f`: the chosen one first.
pub fn services(all: &[Found], f: &Found) -> Vec<Service> {
    let mut out = Names::default();
    for x in std::iter::once(f).chain(all.iter().filter(|x| x.source != f.source && is_same(x, f))) {
        out.service(Service {
            source: service_key(x.source).into(),
            id: x.id.clone(),
            title: x.title.clone(),
            original: x.original_title.clone(),
            fetched: now(),
            chosen: x.source == f.source,
            ..Service::default()
        });
    }
    out.services
}

const KEY: &str = "wittymediarenamer.names";

/// Names by service and other names: the format has no place of its own for them yet (see docs/proposals).
pub(crate) fn put_extra(m: &mut Map<String, Value>, n: &Names, shown: &str, by_hand: bool, of_show: bool) {
    let old = m.get("extensions").and_then(|e| e.get(KEY)).cloned().unwrap_or(Value::Null);
    let edited = by_hand || old["edited"] == true;
    let clean = |t: &str| t.chars().filter(|c| !c.is_control()).take(200).collect::<String>().trim().to_owned();
    let line = |v: &[(&str, &str)]| {
        let mut o: Map<String, Value> =
            v.iter().map(|(k, t)| ((*k).to_owned(), clean(t))).filter(|(_, t)| !t.is_empty()).map(|(k, t)| (k, t.into())).collect();
        if of_show {
            o.insert("of".into(), "show".into());
        }
        Value::Object(o)
    };
    let mut services: Vec<Value> = n
        .services
        .iter()
        .filter(|x| !x.shown().trim().is_empty())
        .take(MOST)
        .map(|x| {
            let mut v = line(&[("source", &x.source), ("id", &x.id), ("title", &x.title), ("original", &x.original), ("fetched", &x.fetched)]);
            // Only a hint, and a wrong one once another title is typed.
            if x.chosen && x.shown() == shown {
                v["chosen"] = true.into();
            }
            if !x.correction.is_empty() {
                v["correction"] = json!({"title": clean(&x.correction), "at": x.corrected});
            }
            v
        })
        .collect();
    let mut others: Vec<Value> = n
        .others
        .iter()
        .filter(|x| !x.title.trim().is_empty())
        .take(MOST)
        .map(|x| line(&[("title", &x.title), ("language", &x.lang), ("note", &x.note)]))
        .collect();
    if edited && !by_hand {
        // A person's own work stays: which services there are, and what they corrected. What a service says now
        // about the same work replaces what it said before.
        let had: Vec<Value> = arr(&old["services"]).iter().take(MOST).cloned().collect();
        let mut all = had.clone();
        for y in &mut all {
            let Some(x) = services.iter().find(|x| x["source"] == y["source"] && x["id"] == y["id"]) else { continue };
            let fix = y["correction"].clone();
            *y = x.clone();
            if fix.is_object() && fix["title"] != x["title"] {
                y["correction"] = fix;
            }
        }
        services.retain(|x| !had.iter().any(|y| y["source"] == x["source"]));
        all.append(&mut services);
        services = all;
        others = arr(&old["others"]).iter().take(MOST).cloned().collect();
    } else if !by_hand && services.is_empty() && others.is_empty() {
        return;
    }
    let Some(e) = m.entry("extensions").or_insert_with(|| json!({})).as_object_mut() else { return };
    if services.is_empty() && others.is_empty() {
        e.shift_remove(KEY);
    } else {
        let mut v = json!({"services": services, "others": others});
        if edited {
            v["edited"] = true.into();
        }
        e.insert(KEY.into(), v);
    }
    if e.is_empty() {
        m.shift_remove("extensions");
    }
}

/// The names a witty file holds.
pub(crate) fn read(m: &Value) -> Names {
    let mut out = Names::default();
    for (l, t) in m["translations"].as_object().into_iter().flatten().take(MOST) {
        out.add(l, &s(&t["details"]["title"]), &s(&t["details"]["overview"]));
    }
    let x = &m["extensions"][KEY];
    for v in arr(&x["services"]).iter().take(MOST) {
        let when = |t: &Value| t.as_str().filter(|t| t.parse::<jiff::Timestamp>().is_ok()).unwrap_or_default().to_owned();
        let short = |t: &Value| text::printable(&s(t)).chars().filter(|c| !c.is_control()).take(100).collect::<String>();
        out.service(Service {
            source: short(&v["source"]),
            id: short(&v["id"]),
            title: s(&v["title"]),
            original: s(&v["original"]),
            fetched: when(&v["fetched"]),
            chosen: v["chosen"] == true,
            correction: s(&v["correction"]["title"]),
            corrected: when(&v["correction"]["at"]),
        });
    }
    for v in arr(&x["others"]).iter().take(MOST) {
        out.other(&s(&v["title"]), &s(&v["language"]), &s(&v["note"]));
    }
    (out.companies, out.own_companies) = crate::companies::read(m);
    out
}

/// Adds what `more` has and this one hasn't.
pub fn join(mut a: Names, more: &Names) -> Names {
    more.titles.iter().filter(|t| !a.titles.iter().any(|x| x.lang == t.lang)).cloned().collect::<Vec<_>>().into_iter().for_each(|t| a.titles.push(t));
    more.services.iter().for_each(|x| a.service(x.clone()));
    more.others.iter().for_each(|x| a.other(&x.title, &x.lang, &x.note));
    if !a.own_companies {
        more.companies.iter().for_each(|c| crate::companies::add(&mut a.companies, c.clone()));
    }
    a
}

/// Whether a source only counted: "Episode 5", "Folge 5", "第5話".
fn is_count(t: &str, number: u32) -> bool {
    text::rx!(COUNT, r"^\s*\p{L}*\.?\s*(\d+)\s*\p{L}*\.?\s*$");
    COUNT.captures(t).is_some_and(|c| c[1].parse() == Ok(number)) && t.chars().count() < 24
}

/// The names of a show's episodes in the chosen languages. A problem here is no reason to hold anything up.
pub fn episodes(st: &Settings, f: &mut Found, orders: &[Order]) {
    let Some(aired) = orders.first().filter(|_| st.other_titles != Others::None) else { return };
    let mut out: BTreeMap<String, Names> = BTreeMap::new();
    for l in st.title_languages.iter().take(10) {
        let r = match f.source {
            Source::Tmdb => tmdb_episodes(st, &f.id, l, aired),
            Source::Tvdb => tvdb_episodes(st, &f.id, l),
            _ => return,
        };
        match r {
            Ok(v) => {
                for (id, number, name, overview) in v {
                    if !is_count(&name, number) {
                        out.entry(id).or_default().add(l, &name, &overview);
                    }
                }
            }
            Err(e) => crate::log::failure(&format!("The names of the episodes of {} in {}", f.title, name(l)), &e),
        }
    }
    f.episode_titles = Arc::new(out.into_iter().map(|(k, v)| (k, v.titles)).collect());
}

type Row = (String, u32, String, String);

fn row(e: &Value, number: &str) -> Row {
    (s(&e["id"]), e[number].as_u64().unwrap_or(0) as u32, s(&e["name"]), s(&e["overview"]))
}

fn tmdb_episodes(st: &Settings, id: &str, lang: &str, aired: &Order) -> Result<Vec<Row>, String> {
    let mut seasons: Vec<u32> = aired.eps.iter().map(|e| e.season).collect();
    seasons.sort_unstable();
    seasons.dedup();
    let mut out = Vec::new();
    // As many as it gives in one answer.
    for some in seasons.chunks(20).take(10) {
        let want: Vec<String> = some.iter().map(|n| format!("season/{n}")).collect();
        let v = tmdb(st, &format!("/tv/{}", id_part(id)?), &format!("language={}&append_to_response={}", net::enc(lang), want.join(",")))?;
        for w in &want {
            out.extend(arr(&v[w.as_str()]["episodes"]).iter().take(5000).map(|e| row(e, "episode_number")));
        }
    }
    Ok(out)
}

fn tvdb_episodes(st: &Settings, id: &str, lang: &str) -> Result<Vec<Row>, String> {
    let code = match lang {
        "de" => "deu", "fr" => "fra", "nl" => "nld", "cs" => "ces", "sk" => "slk", "ro" => "ron", "el" => "ell", "fa" => "fas",
        "zh" => "zho", "is" => "isl", "ms" => "msa",
        l => crate::lang::three(l),
    };
    let mut out = Vec::new();
    for page in 0..40 {
        let v = tvdb(st, &format!("/series/{}/episodes/default/{code}?page={page}", id_part(id)?))?;
        let eps = if v["data"]["episodes"].is_array() { &v["data"]["episodes"] } else { &v["data"]["series"]["episodes"] };
        out.extend(arr(eps).iter().take(5000).map(|e| row(e, "number")));
        if arr(eps).is_empty() || s(&v["links"]["next"]).is_empty() {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(v: &[Title]) -> Vec<(&str, &str)> {
        v.iter().map(|t| (t.lang.as_str(), t.text.as_str())).collect()
    }

    #[test]
    fn reads_every_source() {
        let v = json!({"original_language": "ja", "original_name": "風の町", "translations": {"translations": [
            {"iso_639_1": "pt", "iso_3166_1": "BR", "data": {"name": "Cidade do Vento", "overview": "Um."}},
            {"iso_639_1": "pt", "iso_3166_1": "PT", "data": {"name": "Vila do Vento"}},
            {"iso_639_1": "de", "iso_3166_1": "DE", "data": {"name": "Windstadt"}},
            {"iso_639_1": "fr", "iso_3166_1": "FR", "data": {"name": ""}},
            {"iso_639_1": "it", "iso_3166_1": "IT", "data": {"name": "<script>alert(1)</script>"}},
            {"iso_639_1": 7, "data": []}]}});
        assert_eq!(pairs(&of_tmdb(&v, true).titles), [("ja", "風の町"), ("pt-BR", "Cidade do Vento"), ("pt-PT", "Vila do Vento"), ("de", "Windstadt")]);
        let v = json!({"translations": {"nameTranslations": [
            {"language": "deu", "name": "Windstadt"}, {"language": "deu", "name": "WS", "isAlias": true}, {"language": "zhtw", "name": "風城"}],
            "overviewTranslations": [{"language": "deu", "overview": "Eine Stadt."}]}});
        let n = of_tvdb(&v);
        assert_eq!(n.others[0].title, "WS");
        let t = n.titles;
        assert_eq!(pairs(&t), [("de", "Windstadt"), ("zh-TW", "風城")]);
        assert_eq!(t[0].overview, "Eine Stadt.");
        let v = json!({"_embedded": {"akas": [
            {"name": "Kaze no Machi", "country": {"code": "JP"}}, {"name": "風の町", "country": {"code": "JP"}},
            {"name": "Windstadt", "country": {"code": "DE"}}, {"name": "Wind", "country": null}, {"name": "Vent", "country": {"code": "CH"}}]}});
        assert_eq!(pairs(&of_tvmaze(&v).titles), [("ja-Latn", "Kaze no Machi"), ("ja", "風の町"), ("de", "Windstadt")]);
        let v = json!({"labels": {"mul": {"value": "X"}, "zh-hant": {"value": "風城"}, "pt-br": {"value": "Vento"}},
            "claims": {"P1476": [{"mainsnak": {"datavalue": {"value": {"language": "ja", "text": "風の町"}}}}]}});
        let t = of_wikidata(&v).titles;
        assert!(t.len() == 3 && pairs(&t).contains(&("zh-Hant", "風城")) && pairs(&t).contains(&("pt-BR", "Vento")), "{t:?}");
    }

    #[test]
    fn keeps_what_is_asked_for() {
        let all = || vec![("de", "A"), ("pt-BR", "B"), ("ja-Latn", "C")].into_iter().map(|(l, t)| Title { lang: l.into(), text: t.into(), ..Title::default() }).collect::<Vec<_>>();
        let mut st = Settings { title_languages: vec!["pt".into(), "ja".into()], ..Settings::default() };
        let mut v = all();
        keep(&st, &mut v);
        assert_eq!(v.len(), 3);
        st.other_titles = Others::Chosen;
        keep(&st, &mut v);
        assert_eq!(pairs(&v), [("pt-BR", "B"), ("ja-Latn", "C")]);
        st.other_titles = Others::None;
        keep(&st, &mut v);
        assert!(v.is_empty());
        assert!(is_count("Folge 5", 5) && is_count("第5話", 5) && is_count("Episode 5", 5));
        assert!(!is_count("Harbor 13", 5) && !is_count("Der fünfte Tag", 5));
        assert_eq!(name("ja-Latn"), "Japanese (Latin letters)");
    }

    #[test]
    fn one_work_at_several_services() {
        let f = |source, title: &str, year, ids: &[(&str, &str)]| Found {
            source, title: title.into(), year: Some(year), id: "1".into(),
            ids: ids.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(), ..Found::default()
        };
        let best = f(Source::Tvdb, "Wind Town", 2019, &[("imdb", "tt1")]);
        let all = [
            best.clone(),
            f(Source::Tmdb, "Kaze no Machi", 2019, &[("imdb", "tt1")]),
            f(Source::Tmdb, "Second", 2019, &[("imdb", "tt1")]),
            f(Source::TvMaze, "Wind Town", 2019, &[("imdb", "tt9")]),
            f(Source::Wikidata, "Wind Town", 2020, &[]),
        ];
        let v = services(&all, &best);
        let got: Vec<_> = v.iter().map(|x| (x.source.as_str(), x.title.as_str())).collect();
        assert_eq!(got, [("tvdb", "Wind Town"), ("tmdb", "Kaze no Machi"), ("wikidata", "Wind Town")]);
        // A person's edit stays when a service is asked again.
        let mut m = Map::new();
        let mut n = Names { services: v, others: vec![Other { title: "WT".into(), ..Other::default() }], ..Names::default() };
        put_extra(&mut m, &n, "", false, true);
        n.services.truncate(1);
        n.services[0].correct("Mine");
        put_extra(&mut m, &n, "", true, true);
        let asked = Names { services: services(&all, &best), ..Names::default() };
        put_extra(&mut m, &asked, "", false, true);
        let back = read(&Value::Object(m));
        let got: Vec<_> = back.services.iter().map(Service::shown).collect();
        assert_eq!((got, back.others.len()), (vec!["Mine", "Kaze no Machi", "Wind Town"], 1));
    }
}
