//! Looks titles up. TVmaze, Wikidata, MusicBrainz, AniList and YouTube's own card need no key. TMDB and TheTVDB use a
//! person's own.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::model::{Info, Kind};
use crate::net::{self, Ask, enc};
use crate::settings::{Settings, TitleStyle};
use crate::text::{self, rx};
use crate::companies;
use crate::titles::{self, Names, Title};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Source {
    #[default]
    TvMaze,
    Tmdb,
    Tvdb,
    Wikidata,
    MusicBrainz,
    YouTube,
    GameList,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::TvMaze => "TVmaze",
            Source::Tmdb => "TMDB",
            Source::Tvdb => "TheTVDB",
            Source::Wikidata => "Wikidata",
            Source::MusicBrainz => "MusicBrainz",
            Source::YouTube => "YouTube",
            Source::GameList => "No-Intro / Redump",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Person {
    pub name: String,
    /// `actor`, `director`, `writer`, `composer`, `voice`.
    pub role: String,
    pub character: String,
}

/// A title a source knows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Found {
    pub source: Source,
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub original_title: String,
    pub year: Option<i32>,
    pub released: String,
    pub overview: String,
    pub tagline: String,
    pub genres: Vec<String>,
    pub studios: Vec<String>,
    pub countries: Vec<String>,
    pub content_rating: String,
    pub collection: String,
    /// Who first showed it, for a show.
    pub network: String,
    /// Specials aren't counted.
    pub seasons: Option<u32>,
    pub episodes: Option<u32>,
    pub poster: String,
    /// The poster as a small picture, for lists. Never written to a file.
    pub thumb: String,
    pub backdrop: String,
    /// The title drawn as a logo.
    pub logo: String,
    pub ids: BTreeMap<String, String>,
    pub people: Vec<Person>,
    pub artist: String,
    pub album: String,
    pub track: Option<u32>,
    /// 0 to 1, how well it fits what was asked.
    pub score: f64,
    /// Whether `details` was asked.
    pub full: bool,
    /// What was odd about the answer itself, as a sentence and the value: for [`crate::vet::title`].
    pub odd: Vec<(String, String)>,
    /// Its title in other languages, at other services, and what else it is called.
    pub names: Arc<Names>,
    /// By episode id, for a show.
    pub episode_titles: Arc<BTreeMap<String, Vec<Title>>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ep {
    /// The source's id: the same episode has the same one in every order.
    pub id: String,
    pub season: u32,
    pub number: u32,
    pub title: String,
    pub overview: String,
    pub aired: String,
    pub image: String,
}

/// One way to count a show's episodes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Order {
    pub key: String,
    pub label: String,
    /// Country code, for a region's own order.
    pub region: String,
    pub eps: Vec<Ep>,
}

pub const AIRED: &str = "aired";
pub const ABSOLUTE: &str = "absolute";

pub(crate) fn s(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_owned(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}
/// A number, 0 where there is none, and `u32::MAX` for something that isn't one: [`crate::vet`] tells of those, and no
/// file has that number.
fn n(v: &Value) -> u32 {
    match v {
        Value::Null => 0,
        Value::String(s) if s.trim().is_empty() => 0,
        Value::String(s) => s.trim().parse().unwrap_or(u32::MAX),
        v => v.as_u64().and_then(|n| n.try_into().ok()).unwrap_or(u32::MAX),
    }
}
/// The list an answer should be. Something else there means the service changed, or that it isn't the service.
fn list_in<'a>(v: &'a Value, who: &str) -> Result<&'a [Value], String> {
    match v {
        Value::Array(a) => Ok(a),
        _ => Err(format!("{who} answered with something else than a list")),
    }
}
/// An id as part of an address: it can't add to the path or the question.
pub(crate) fn id_part(id: &str) -> Result<&str, String> {
    let ok = (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if ok { Ok(id) } else { Err("The id isn't one of this source's, so it wasn't asked".into()) }
}
/// Notes where an answer has another sort of value than it should.
fn odd(f: &mut Found, v: &Value, keys: &[&str]) {
    for k in keys {
        if !matches!(v[*k], Value::Null | Value::String(_) | Value::Number(_)) {
            let value = v[*k].to_string().chars().take(200).collect();
            f.odd.push((format!("The answer has something else where the “{k}” should be"), value));
        }
    }
}
fn same_id(f: &mut Found, asked: &str) {
    if f.id != asked {
        f.odd.push(("The answer is about another title than was asked for".into(), f.id.clone()));
        asked.clone_into(&mut f.id);
    }
}
/// No show has more; a source that sends more is broken.
const MOST_EPISODES: usize = 60_000;
const MOST_SEASONS: u32 = 1000;
pub(crate) fn arr(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn names(v: &Value) -> Vec<String> {
    arr(v).iter().map(|x| if x.is_string() { s(x) } else { s(&x["name"]) }).filter(|n| !n.is_empty()).collect()
}
/// A count that can be shown: nothing where a service sent none, or nonsense.
fn count(v: u32, most: u32) -> Option<u32> {
    (1..=most).contains(&v).then_some(v)
}
fn year(d: &str) -> Option<i32> {
    d.get(..4)?.parse().ok().filter(|y| (1001..=9999).contains(y))
}
fn plain(html: &str) -> String {
    rx!(TAG, r"<[^>]*>");
    let t = TAG.replace_all(html, "");
    t.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .trim()
        .to_owned()
}
fn put(m: &mut BTreeMap<String, String>, k: &str, v: String) {
    if !v.is_empty() && v != "0" {
        m.insert(k.into(), v);
    }
}

/// How well a title fits: its name most, then the year.
fn score(title: &str, others: &[String], y: Option<i32>, want: &str, want_year: Option<i32>, place: usize) -> f64 {
    let name = std::iter::once(title)
        .chain(others.iter().map(String::as_str))
        .map(|t| text::alike(t, want))
        .fold(0.0, f64::max);
    let when = match (y, want_year) {
        (Some(a), Some(b)) => match (a - b).abs() {
            0 => 0.12,
            1 => 0.06,
            _ => -0.25,
        },
        (None, Some(_)) => -0.05,
        _ => 0.0,
    };
    (name * 0.88 + when - place as f64 * 0.008).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------- TVmaze

fn tvmaze_show(v: &Value) -> Found {
    let mut f = Found {
        source: Source::TvMaze,
        id: s(&v["id"]),
        kind: Kind::Episode,
        title: s(&v["name"]),
        released: s(&v["premiered"]),
        overview: plain(&s(&v["summary"])),
        genres: names(&v["genres"]),
        poster: s(&v["image"]["original"]),
        thumb: s(&v["image"]["medium"]),
        ..Found::default()
    };
    f.year = year(&f.released);
    odd(&mut f, v, &["id", "name", "premiered", "summary"]);
    let net = if v["network"].is_object() { &v["network"] } else { &v["webChannel"] };
    f.network = s(&net["name"]);
    f.studios.extend(Some(f.network.clone()).filter(|n| !n.is_empty()));
    f.countries.extend(Some(s(&net["country"]["name"])).filter(|n| !n.is_empty()));
    put(&mut f.ids, "tvmaze", f.id.clone());
    put(&mut f.ids, "imdb", s(&v["externals"]["imdb"]));
    put(&mut f.ids, "tvdb", s(&v["externals"]["thetvdb"]));
    f
}

fn tvmaze_search(info: &Info, q: &str) -> Result<Vec<Found>, String> {
    let v = net::json(&format!("https://api.tvmaze.com/search/shows?q={}", enc(q)), &[])?;
    Ok(list_in(&v, "TVmaze")?
        .iter()
        .take(50)
        .enumerate()
        .map(|(i, r)| {
            let mut f = tvmaze_show(&r["show"]);
            f.score = score(&f.title, &[], f.year, q, info.year, i);
            // "Tin Compass" is a cartoon and a series with actors.
            if info.kind == Kind::Anime {
                let drawn = s(&r["show"]["type"]) == "Animation" || f.genres.iter().any(|g| g == "Anime");
                f.score = (f.score + if drawn { 0.08 } else { -0.3 }).clamp(0.0, 1.0);
            }
            f
        })
        .collect())
}

fn tvmaze_ep(e: &Value) -> Ep {
    Ep {
        id: s(&e["id"]),
        season: n(&e["season"]),
        number: n(&e["number"]),
        title: s(&e["name"]),
        overview: plain(&s(&e["summary"])),
        aired: s(&e["airdate"]),
        image: s(&e["image"]["original"]),
    }
}

fn tvmaze_orders(id: &str) -> Result<Vec<Order>, String> {
    let id = id_part(id)?;
    let v = net::json(&format!("https://api.tvmaze.com/shows/{id}/episodes?specials=1"), &[])?;
    let mut aired: Vec<Ep> = list_in(&v, "TVmaze")?.iter().take(MOST_EPISODES).map(tvmaze_ep).collect();
    // Specials have no number: they are counted by date.
    let mut k = 0;
    for (e, v) in aired.iter_mut().zip(arr(&v)) {
        if s(&v["type"]) != "regular" {
            k += 1;
            (e.season, e.number) = (0, k);
        }
    }
    let by_id: BTreeMap<String, Ep> = aired.iter().map(|e| (e.id.clone(), e.clone())).collect();
    let mut out = vec![Order { key: AIRED.into(), label: "As first aired".into(), eps: aired, ..Order::default() }];
    let lists = net::json(&format!("https://api.tvmaze.com/shows/{id}/alternatelists"), &[]).unwrap_or_default();
    for l in arr(&lists).iter().take(40) {
        let lid = s(&l["id"]);
        if id_part(&lid).is_err() {
            continue;
        }
        let Ok(eps) =
            net::json(&format!("https://api.tvmaze.com/alternatelists/{lid}/alternateepisodes?embed=episodes"), &[])
        else {
            continue;
        };
        let is = |k: &str| l[k] == true;
        let place = [&l["country"], &l["network"]["country"]].into_iter().find(|c| c.is_object());
        let mut region = place.map(|c| s(&c["code"])).unwrap_or_default();
        let mut country = place.map(|c| s(&c["name"])).unwrap_or_default();
        if country.is_empty() && is("country_premiere") {
            // ".../some-show-australia-country-premiere"
            rx!(SLUG, r"-([a-z]+(?:-[a-z]+)?)-country-premiere$");
            if let Some(m) = SLUG.captures(&s(&l["url"])) {
                country = m[1].rsplit('-').next().map(text::capital).unwrap_or_default();
                region = country_code(&country).into();
            }
        }
        let label = if is("dvd_release") {
            "Disc release".into()
        } else if is("country_premiere") {
            format!("{country} order")
        } else if is("streaming_premiere") {
            "Streaming order".into()
        } else if is("verbatim_order") {
            "As the broadcaster numbers it".into()
        } else if is("language_premiere") {
            format!("{} release", s(&l["language"]))
        } else {
            "Another broadcast order".into()
        };
        let list: Vec<Ep> = arr(&eps)
            .iter()
            .take(MOST_EPISODES)
            .map(|a| {
                let mut e = tvmaze_ep(a);
                if let Some(first) = arr(&a["_embedded"]["episodes"]).first() {
                    e.id = s(&first["id"]);
                    if let Some(o) = by_id.get(&e.id) {
                        e.overview.clone_from(&o.overview);
                        e.image.clone_from(&o.image);
                        if e.aired.is_empty() {
                            e.aired.clone_from(&o.aired);
                        }
                    }
                }
                e
            })
            .collect();
        if !list.is_empty() {
            out.push(Order { key: format!("tvmaze-{lid}"), label, region, eps: list });
        }
    }
    Ok(out)
}

fn country_code(name: &str) -> &'static str {
    match name {
        "Australia" => "AU",
        "States" | "Usa" | "Us" => "US",
        "Kingdom" | "Uk" => "GB",
        "Japan" => "JP",
        "Canada" => "CA",
        "France" => "FR",
        "Germany" => "DE",
        "Spain" => "ES",
        "Italy" => "IT",
        "Brazil" => "BR",
        "Korea" => "KR",
        _ => "",
    }
}

// ---------------------------------------------------------------- TMDB

pub(crate) fn tmdb(st: &Settings, path: &str, query: &str) -> Result<Value, String> {
    let key = st.tmdb_key.trim();
    let url = format!("https://api.themoviedb.org/3{path}?{query}");
    // A v4 token goes in a header; the short v3 key in the address.
    if key.len() > 40 {
        net::json(&url, &[("Authorization", &format!("Bearer {key}")), ("Accept", "application/json")])
    } else {
        net::json(&format!("{url}&api_key={}", enc(key)), &[])
    }
}

fn tmdb_lang(st: &Settings) -> &'static str {
    if st.title_style == TitleStyle::Original { "ja-JP" } else { "en-US" }
}

fn tmdb_found(v: &Value, tv: bool) -> Found {
    let img = |k: &str, size: &str| {
        Some(s(&v[k]))
            .filter(|p| !p.is_empty())
            .map(|p| format!("https://image.tmdb.org/t/p/{size}{p}"))
            .unwrap_or_default()
    };
    let mut f = Found {
        source: Source::Tmdb,
        id: s(&v["id"]),
        kind: if tv { Kind::Episode } else { Kind::Movie },
        title: s(&v[if tv { "name" } else { "title" }]),
        original_title: s(&v[if tv { "original_name" } else { "original_title" }]),
        released: s(&v[if tv { "first_air_date" } else { "release_date" }]),
        overview: s(&v["overview"]),
        tagline: s(&v["tagline"]),
        genres: names(&v["genres"]),
        studios: names(&v["production_companies"]),
        countries: names(&v["production_countries"]),
        collection: s(&v["belongs_to_collection"]["name"]),
        poster: img("poster_path", "w780"),
        thumb: img("poster_path", "w185"),
        network: s(&v["networks"][0]["name"]),
        seasons: count(n(&v["number_of_seasons"]), MOST_SEASONS),
        episodes: count(n(&v["number_of_episodes"]), MOST_EPISODES as u32),
        backdrop: img("backdrop_path", "w1280"),
        ..Found::default()
    };
    f.year = year(&f.released);
    let own =
        if tv { ["name", "original_name", "first_air_date"] } else { ["title", "original_title", "release_date"] };
    odd(&mut f, v, &own);
    odd(&mut f, v, &["id", "overview", "poster_path", "backdrop_path"]);
    put(&mut f.ids, "tmdb", f.id.clone());
    put(&mut f.ids, "imdb", s(&v["external_ids"]["imdb_id"]));
    put(&mut f.ids, "tvdb", s(&v["external_ids"]["tvdb_id"]));
    for c in arr(&v["credits"]["cast"]).iter().take(30) {
        f.people.push(Person { name: s(&c["name"]), role: "actor".into(), character: s(&c["character"]) });
    }
    for c in arr(&v["credits"]["crew"]).iter().take(2000) {
        let role = match s(&c["job"]).as_str() {
            "Director" => "director",
            "Screenplay" | "Writer" | "Story" => "writer",
            "Original Music Composer" => "composer",
            _ => continue,
        };
        f.people.push(Person { name: s(&c["name"]), role: role.into(), character: String::new() });
    }
    for c in arr(&v["created_by"]) {
        f.people.push(Person { name: s(&c["name"]), role: "writer".into(), character: String::new() });
    }
    let rated = |list: &Value, inner: Option<&str>| {
        arr(list).iter().find(|r| r["iso_3166_1"] == "US").map(|r| match inner {
            Some(k) => arr(&r[k]).iter().map(|x| s(&x["certification"])).find(|c| !c.is_empty()).unwrap_or_default(),
            None => s(&r["rating"]),
        })
    };
    f.content_rating = rated(&v["release_dates"]["results"], Some("release_dates"))
        .or_else(|| rated(&v["content_ratings"]["results"], None))
        .unwrap_or_default();
    f
}

fn tmdb_search(st: &Settings, info: &Info, q: &str, tv: bool) -> Result<Vec<Found>, String> {
    let what = if tv { "tv" } else { "movie" };
    let v = tmdb(st, &format!("/search/{what}"), &format!("query={}&language={}", enc(q), tmdb_lang(st)))?;
    Ok(list_in(&v["results"], "TMDB")?
        .iter()
        .take(12)
        .enumerate()
        .map(|(i, r)| {
            let mut f = tmdb_found(r, tv);
            f.score = score(&f.title, &[f.original_title.clone()], f.year, q, info.year, i);
            if info.kind == Kind::Anime {
                let drawn = arr(&r["genre_ids"]).iter().any(|g| g == 16);
                f.score = (f.score + if drawn { 0.08 } else { -0.3 }).clamp(0.0, 1.0);
            }
            f
        })
        .collect())
}

fn tmdb_orders(st: &Settings, id: &str) -> Result<Vec<Order>, String> {
    let lang = tmdb_lang(st);
    let id = id_part(id)?;
    let show = tmdb(st, &format!("/tv/{id}"), &format!("language={lang}"))?;
    let still = |e: &Value| {
        Some(s(&e["still_path"]))
            .filter(|p| !p.is_empty())
            .map(|p| format!("https://image.tmdb.org/t/p/w780{p}"))
            .unwrap_or_default()
    };
    let ep = |e: &Value, season: u32, number: u32| Ep {
        id: s(&e["id"]),
        season,
        number,
        title: s(&e["name"]),
        overview: s(&e["overview"]),
        aired: s(&e["air_date"]),
        image: still(e),
    };
    let mut aired = Vec::new();
    for sn in arr(&show["seasons"]).iter().take(80) {
        let num = n(&sn["season_number"]);
        let v = tmdb(st, &format!("/tv/{id}/season/{num}"), &format!("language={lang}"))?;
        aired.extend(arr(&v["episodes"]).iter().map(|e| ep(e, num, n(&e["episode_number"]))));
    }
    let mut out = vec![Order { key: AIRED.into(), label: "As first aired".into(), eps: aired, ..Order::default() }];
    let groups = tmdb(st, &format!("/tv/{id}/episode_groups"), "").unwrap_or_default();
    for g in arr(&groups["results"]).iter().take(12) {
        let gid = s(&g["id"]);
        if id_part(&gid).is_err() {
            continue;
        }
        let Ok(v) = tmdb(st, &format!("/tv/episode_group/{gid}"), &format!("language={lang}")) else { continue };
        let mut eps = Vec::new();
        for grp in arr(&v["groups"]) {
            let season = n(&grp["order"]);
            eps.extend(arr(&grp["episodes"]).iter().map(|e| ep(e, season, n(&e["order"]).saturating_add(1))));
        }
        let sort = match n(&g["type"]) {
            2 => "absolute",
            3 => "disc",
            4 => "story arcs",
            5 => "digital",
            6 => "production",
            7 => "TV",
            _ => "air date",
        };
        let name = s(&g["name"]);
        if !eps.is_empty() {
            out.push(Order {
                key: format!("tmdb-{gid}"),
                label: format!("{name} ({sort})"),
                region: region_in(&name).into(),
                eps,
            });
        }
    }
    Ok(out)
}

/// A region a list's name speaks of.
fn region_in(name: &str) -> &'static str {
    let k = format!(" {} ", text::key(name));
    for (code, words) in [
        ("US", &[" us ", " usa ", " american ", " united states ", " english "][..]),
        ("JP", &[" jp ", " japan ", " japanese "]),
        ("GB", &[" uk ", " british "]),
        ("AU", &[" australia ", " australian "]),
        ("CA", &[" canada ", " canadian "]),
        ("FR", &[" france ", " french "]),
        ("DE", &[" germany ", " german "]),
        ("ES", &[" spain ", " spanish "]),
        ("IT", &[" italy ", " italian "]),
        ("BR", &[" brazil ", " brazilian "]),
    ] {
        if words.iter().any(|w| k.contains(w)) {
            return code;
        }
    }
    ""
}

// ---------------------------------------------------------------- TheTVDB

static TVDB_TOKEN: Mutex<Option<(String, String)>> = Mutex::new(None);

pub(crate) fn tvdb(st: &Settings, path: &str) -> Result<Value, String> {
    let who = format!("{}|{}", st.tvdb_key.trim(), st.tvdb_pin.trim());
    let kept = TVDB_TOKEN.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let token = match kept {
        Some((w, t)) if w == who => t,
        _ => {
            let mut body = json!({"apikey": st.tvdb_key.trim()});
            if !st.tvdb_pin.trim().is_empty() {
                body["pin"] = st.tvdb_pin.trim().into();
            }
            let b =
                net::fetch(&Ask { url: "https://api4.thetvdb.com/v4/login", headers: &[], body: Some(body) }, 1 << 20)?;
            let v: Value = serde_json::from_slice(&b).map_err(|_| "TheTVDB gave an answer that can't be read")?;
            let t = s(&v["data"]["token"]);
            if t.is_empty() {
                return Err("TheTVDB didn't accept the key. Check it in Settings".into());
            }
            *TVDB_TOKEN.lock().unwrap_or_else(|e| e.into_inner()) = Some((who, t.clone()));
            t
        }
    };
    net::json(
        &format!("https://api4.thetvdb.com/v4{path}"),
        &[("Authorization", &format!("Bearer {token}")), ("Accept", "application/json")],
    )
}

fn tvdb_search(st: &Settings, info: &Info, q: &str, movie: bool) -> Result<Vec<Found>, String> {
    let v = tvdb(st, &format!("/search?query={}&type={}&limit=12", enc(q), if movie { "movie" } else { "series" }))?;
    let none = Vec::new();
    let data = if v["data"].is_null() { &none[..] } else { list_in(&v["data"], "TheTVDB")? };
    Ok(data
        .iter()
        .take(50)
        .enumerate()
        .map(|(i, d)| {
            let english = s(&d["translations"]["eng"]);
            let own = s(&d["name"]);
            let mut f = Found {
                source: Source::Tvdb,
                id: s(&d["tvdb_id"]),
                kind: if movie { Kind::Movie } else { Kind::Episode },
                title: if st.title_style == TitleStyle::Original || english.is_empty() { own.clone() } else { english },
                original_title: own,
                year: year(&s(&d["year"])),
                overview: Some(s(&d["overviews"]["eng"]))
                    .filter(|o| !o.is_empty())
                    .unwrap_or_else(|| s(&d["overview"])),
                poster: tvdb_picture(&d["image_url"]),
                thumb: Some(tvdb_picture(&d["thumbnail"])).filter(|t| !t.is_empty()).unwrap_or_else(|| tvdb_picture(&d["image_url"])),
                network: s(&d["network"]),
                studios: Some(s(&d["network"])).filter(|n| !n.is_empty()).into_iter().collect(),
                ..Found::default()
            };
            odd(&mut f, d, &["tvdb_id", "name", "year", "overview", "image_url"]);
            let y = s(&d["year"]);
            if !y.is_empty() && f.year.is_none() {
                f.odd.push(("The year isn't possible".into(), y));
            }
            put(&mut f.ids, "tvdb", f.id.clone());
            for r in arr(&d["remote_ids"]) {
                match s(&r["sourceName"]).as_str() {
                    "IMDB" => put(&mut f.ids, "imdb", s(&r["id"])),
                    "TheMovieDB.com" => put(&mut f.ids, "tmdb", s(&r["id"])),
                    _ => {}
                }
            }
            let mut others: Vec<String> = names(&d["aliases"]);
            others.push(f.original_title.clone());
            f.score = score(&f.title, &others, f.year, q, info.year, i);
            f
        })
        .collect())
}

/// Older pictures there are named from the top of their picture server.
fn tvdb_picture(v: &Value) -> String {
    let p = s(v);
    if p.starts_with("/banners/") { format!("https://artworks.thetvdb.com{p}") } else { p }
}

fn tvdb_counts(f: &mut Found, d: &Value) {
    let real = |x: &&Value| x["type"]["type"] == "official" && count(n(&x["number"]), u32::MAX - 1).is_some();
    let all = arr(&d["seasons"]).iter().filter(real).count();
    f.seasons = u32::try_from(all).ok().and_then(|a| count(a, MOST_SEASONS));
    if f.network.is_empty() {
        f.network = s(&d["originalNetwork"]["name"]);
    }
}

fn tvdb_details(st: &Settings, f: &mut Found) -> Result<(), String> {
    let what = if f.kind == Kind::Movie { "movies" } else { "series" };
    let v = tvdb(st, &format!("/{what}/{}/extended?meta=translations", enc(&f.id)))?;
    let d = &v["data"];
    let (got, asked) = (s(&d["id"]), f.id.clone());
    if !got.is_empty() && got != asked {
        f.odd.push(("The answer is about another title than was asked for".into(), got));
    }
    f.names = Arc::new(Names { companies: companies::of_tvdb(d), ..titles::of_tvdb(d) });
    tvdb_counts(f, d);
    if f.studios.is_empty() {
        f.studios = f.names.companies.iter().filter(|c| c.role == "studio").map(|c| c.name.clone()).collect();
    }
    f.genres = names(&d["genres"]);
    if f.released.is_empty() {
        f.released = s(&d["firstAired"]);
    }
    for a in arr(&d["artworks"]) {
        // 3 is a show's background, 15 a movie's.
        if matches!(n(&a["type"]), 3 | 15) && f.backdrop.is_empty() {
            f.backdrop = tvdb_picture(&a["image"]);
        }
        // 23 is a show's logo, 25 a movie's.
        if matches!(n(&a["type"]), 23 | 25) && f.logo.is_empty() && matches!(a["language"].as_str(), None | Some("eng")) {
            f.logo = tvdb_picture(&a["image"]);
        }
    }
    f.content_rating =
        arr(&d["contentRatings"]).iter().find(|r| r["country"] == "usa").map(|r| s(&r["name"])).unwrap_or_default();
    for c in arr(&d["characters"]).iter().take(60) {
        let role = match s(&c["peopleType"]).as_str() {
            "Actor" => "actor",
            "Director" => "director",
            "Writer" => "writer",
            _ => continue,
        };
        f.people.push(Person { name: s(&c["personName"]), role: role.into(), character: s(&c["name"]) });
    }
    Ok(())
}

fn tvdb_orders(st: &Settings, id: &str) -> Result<Vec<Order>, String> {
    let v = tvdb(st, &format!("/series/{}/extended", enc(id)))?;
    let mut types: Vec<(String, String)> = Vec::new();
    for t in arr(&v["data"]["seasonTypes"]).iter().chain(arr(&v["data"]["seasons"]).iter().map(|s| &s["type"])) {
        let (key, name) = (s(&t["type"]), s(&t["name"]));
        if id_part(&key).is_ok() && types.len() < 20 && !types.iter().any(|(k, _)| *k == key) {
            types.push((key, name));
        }
    }
    types.sort_by_key(|(k, _)| k != "official");
    if types.first().is_none_or(|(k, _)| k != "official") {
        types.insert(0, ("official".into(), "Aired Order".into()));
    }
    let lang = if st.title_style == TitleStyle::Original { "jpn" } else { "eng" };
    let mut out = Vec::new();
    for (key, name) in types {
        let mut eps = Vec::new();
        for page in 0..50 {
            let r = match tvdb(st, &format!("/series/{}/episodes/{key}/{lang}?page={page}", enc(id))) {
                Ok(r) => r,
                Err(e) if page == 0 && key == "official" => return Err(e),
                Err(_) => break,
            };
            let list = arr(&r["data"]["episodes"]);
            eps.extend(list.iter().map(|e| Ep {
                id: s(&e["id"]),
                season: n(&e["seasonNumber"]),
                number: n(&e["number"]),
                title: s(&e["name"]),
                overview: s(&e["overview"]),
                aired: s(&e["aired"]),
                image: tvdb_picture(&e["image"]),
            }));
            if list.is_empty() || eps.len() > MOST_EPISODES || s(&r["links"]["next"]).is_empty() {
                break;
            }
        }
        if eps.is_empty() {
            continue;
        }
        let label = match key.as_str() {
            "official" => "As first aired".to_owned(),
            "dvd" => "Disc release".to_owned(),
            "absolute" => "One count across all seasons".to_owned(),
            "regional" => {
                format!("Regional order{}", if name.is_empty() { String::new() } else { format!(" ({name})") })
            }
            _ if !name.is_empty() => name.clone(),
            k => text::capital(k),
        };
        let key2 = match key.as_str() {
            "official" => AIRED.to_owned(),
            "absolute" => ABSOLUTE.to_owned(),
            k => format!("tvdb-{k}"),
        };
        out.push(Order { key: key2, label, region: region_in(&name).into(), eps });
    }
    Ok(out)
}

// ---------------------------------------------------------------- Wikidata: movies without a key

const WD: &str = "https://www.wikidata.org/w/api.php?format=json&action=";

fn wd_claims<'a>(e: &'a Value, p: &str) -> impl Iterator<Item = &'a Value> {
    arr(&e["claims"][p]).iter().filter(|c| c["rank"] != "deprecated").map(|c| &c["mainsnak"]["datavalue"]["value"])
}

fn wd_label(e: &Value) -> String {
    ["en", "mul"].iter().map(|l| s(&e["labels"][l]["value"])).find(|t| !t.is_empty()).unwrap_or_default()
}

/// A small copy of a picture there.
fn commons(name: &str) -> Option<String> {
    let fits = !name.is_empty() && name.len() < 250 && !name.contains(['/', '\\', '|', '#']);
    fits.then(|| format!("https://commons.wikimedia.org/wiki/Special:FilePath/{}?width=250", enc(name)))
}

fn wikidata_search(info: &Info, q: &str) -> Result<Vec<Found>, String> {
    // Films, and the kinds of film Wikidata tells apart: animated, television, anime, short.
    let kinds = "haswbstatement:P31=Q11424|P31=Q202866|P31=Q506240|P31=Q20650540|P31=Q24862|P31=Q29168811";
    let v = net::json(&format!("{WD}query&list=search&srlimit=12&srsearch={}", enc(&format!("{q} {kinds}"))), &[])?;
    let ids: Vec<String> = arr(&v["query"]["search"])
        .iter()
        .map(|r| s(&r["title"]))
        .filter(|t| crate::vet::id_fits("wikidata", t))
        .take(50)
        .collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let v = net::json(
        &format!(
            "{WD}wbgetentities&props=labels|descriptions|claims|sitelinks|aliases&languages=en|mul&ids={}",
            enc(&ids.join("|"))
        ),
        &[],
    )?;
    let mut out = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        let e = &v["entities"][id];
        let mut f = Found {
            source: Source::Wikidata,
            id: id.clone(),
            kind: Kind::Movie,
            title: wd_label(e),
            overview: s(&e["descriptions"]["en"]["value"]),
            ..Found::default()
        };
        if f.title.is_empty() {
            continue;
        }
        // A few have a film poster of their own, mostly those that belong to everyone.
        f.thumb = wd_claims(e, "P3383").find_map(|v| commons(&s(v))).unwrap_or_default();
        f.original_title = wd_claims(e, "P1476").map(|v| s(&v["text"])).next().unwrap_or_default();
        let years: Vec<i32> =
            wd_claims(e, "P577").filter_map(|v| year(s(&v["time"]).trim_start_matches('+'))).collect();
        // A festival a year early and a release: whichever the file's name says is right.
        f.year = years.iter().copied().find(|y| Some(*y) == info.year).or_else(|| years.iter().copied().min());
        put(&mut f.ids, "wikidata", id.clone());
        put(&mut f.ids, "imdb", wd_claims(e, "P345").map(s).next().unwrap_or_default());
        put(&mut f.ids, "tmdb", wd_claims(e, "P4947").map(s).next().unwrap_or_default());
        let mut others: Vec<String> = arr(&e["aliases"]["en"]).iter().map(|a| s(&a["value"])).collect();
        others.push(f.original_title.clone());
        f.score = score(&f.title, &others, f.year, q, info.year, i);
        out.push(f);
    }
    Ok(out)
}

fn wikidata_details(f: &mut Found) -> Result<(), String> {
    let v = net::json(&format!("{WD}wbgetentities&props=claims|sitelinks|labels&ids={}", id_part(&f.id)?), &[])?;
    let e = &v["entities"][&f.id];
    f.names = Arc::new(Names { companies: companies::of_wikidata(e), ..titles::of_wikidata(e) });
    f.logo = companies::title_logo(e);
    let ids_of = |p: &str, most: usize| {
        wd_claims(e, p).map(|v| s(&v["id"])).filter(|i| !i.is_empty()).take(most).collect::<Vec<_>>()
    };
    let groups = [
        ("director", ids_of("P57", 4)),
        ("writer", ids_of("P58", 6)),
        ("composer", ids_of("P86", 3)),
        ("actor", ids_of("P161", 15)),
        ("genre", ids_of("P136", 5)),
        ("studio", ids_of("P272", 3)),
        ("country", ids_of("P495", 3)),
    ];
    let mut all: Vec<String> = groups.iter().flat_map(|(_, i)| i.clone()).collect();
    all.sort();
    all.dedup();
    let mut names = BTreeMap::new();
    for chunk in all.chunks(50) {
        let v =
            net::json(&format!("{WD}wbgetentities&props=labels&languages=en|mul&ids={}", enc(&chunk.join("|"))), &[])?;
        for id in chunk {
            names.insert(id.clone(), wd_label(&v["entities"][id]));
        }
    }
    for (role, ids) in groups {
        for name in ids.iter().filter_map(|i| names.get(i)).filter(|n| !n.is_empty()) {
            match role {
                "genre" => f.genres.push(text::capital(name.trim_end_matches(" film"))),
                "studio" => f.studios.push(name.clone()),
                "country" => f.countries.push(name.clone()),
                _ => f.people.push(Person { name: name.clone(), role: role.into(), character: String::new() }),
            }
        }
    }
    let page = s(&e["sitelinks"]["enwiki"]["title"]);
    if !page.is_empty()
        && let Ok(w) = net::json(
            &format!("https://en.wikipedia.org/api/rest_v1/page/summary/{}", enc(&page.replace(' ', "_"))),
            &[],
        )
        && !s(&w["extract"]).is_empty()
    {
        f.overview = s(&w["extract"]);
    }
    Ok(())
}

// ---------------------------------------------------------------- music and video

fn lucene(s: &str) -> String {
    format!("\"{}\"", s.replace(['"', '\\'], " "))
}

fn musicbrainz_search(info: &Info) -> Result<Vec<Found>, String> {
    let mut q = format!("recording:{}", lucene(&info.title));
    if !info.artist.is_empty() {
        q += &format!(" AND artist:{}", lucene(&info.artist));
    }
    if !info.album.is_empty() {
        q += &format!(" AND release:{}", lucene(&info.album));
    }
    let v = net::json(&format!("https://musicbrainz.org/ws/2/recording?fmt=json&limit=15&query={}", enc(&q)), &[])?;
    let mut out = Vec::new();
    for (i, r) in list_in(&v["recordings"], "MusicBrainz")?.iter().take(50).enumerate() {
        let artist = arr(&r["artist-credit"])
            .iter()
            .map(|a| s(&a["name"]) + a["joinphrase"].as_str().unwrap_or(""))
            .collect::<String>();
        // The studio album first: a song is on many collections too.
        let releases = arr(&r["releases"]);
        let rank = |x: &&Value| {
            let g = &x["release-group"];
            let named = !info.album.is_empty() && text::alike(&s(&x["title"]), &info.album) > 0.85;
            (
                !named,
                s(&x["status"]) != "Official",
                !arr(&g["secondary-types"]).is_empty(),
                s(&g["primary-type"]) != "Album",
                s(&x["date"]),
            )
        };
        let rel = releases.iter().min_by_key(rank).unwrap_or(&Value::Null);
        let medium = &rel["media"][0];
        let mut f = Found {
            source: Source::MusicBrainz,
            id: s(&r["id"]),
            kind: info.kind,
            title: s(&r["title"]),
            released: s(&rel["date"]),
            artist: artist.trim().to_owned(),
            album: s(&rel["title"]),
            track: s(&medium["track"][0]["number"]).parse().ok(),
            genres: arr(&r["tags"])
                .iter()
                .filter(|t| t["count"].as_i64() > Some(0))
                .map(|t| s(&t["name"]))
                .take(4)
                .collect(),
            ..Found::default()
        };
        f.year = year(&f.released);
        odd(&mut f, r, &["id", "title"]);
        put(&mut f.ids, "musicbrainz-recording", f.id.clone());
        put(&mut f.ids, "musicbrainz-release", s(&rel["id"]));
        put(&mut f.ids, "musicbrainz-release-group", s(&rel["release-group"]["id"]));
        let artist_fit = if info.artist.is_empty() { 0.5 } else { text::alike(&f.artist, &info.artist) };
        let album_fit = if info.album.is_empty() { 0.5 } else { text::alike(&f.album, &info.album) };
        f.score = (text::alike(&f.title, &info.title) * 0.5 + artist_fit * 0.35 + album_fit * 0.15 - i as f64 * 0.004)
            .clamp(0.0, 1.0);
        if let Some(g) = f.ids.get("musicbrainz-release-group") {
            f.poster = format!("https://coverartarchive.org/release-group/{}/front-500", enc(g));
            f.thumb = format!("https://coverartarchive.org/release-group/{}/front-250", enc(g));
        }
        out.push(f);
    }
    Ok(out)
}

fn youtube(info: &Info) -> Result<Vec<Found>, String> {
    if info.video_id.is_empty() {
        return Ok(Vec::new());
    }
    let watch = format!("https://www.youtube.com/watch?v={}", info.video_id);
    let v = net::json(&format!("https://www.youtube.com/oembed?format=json&url={}", enc(&watch)), &[])?;
    let mut f = Found {
        source: Source::YouTube,
        id: info.video_id.clone(),
        kind: Kind::Creator,
        title: s(&v["title"]),
        artist: s(&v["author_name"]),
        poster: s(&v["thumbnail_url"]),
        thumb: s(&v["thumbnail_url"]),
        score: 1.0,
        full: true,
        ..Found::default()
    };
    odd(&mut f, &v, &["title", "author_name", "thumbnail_url"]);
    put(&mut f.ids, "youtube", f.id.clone());
    Ok(vec![f])
}

/// The Japanese names of a show, for the title style that asks for them.
fn anilist_title(q: &str, style: TitleStyle) -> Option<String> {
    let body = json!({"query": "query($q:String){Page(perPage:5){media(search:$q,type:ANIME){title{romaji english native}}}}", "variables": {"q": q}});
    let v = net::ask_json(&Ask { url: "https://graphql.anilist.co", headers: &[], body: Some(body) }).ok()?;
    let best = arr(&v["data"]["Page"]["media"]).iter().max_by(|a, b| {
        let fit = |m: &Value| {
            ["romaji", "english", "native"].iter().map(|k| text::alike(&s(&m["title"][k]), q)).fold(0.0, f64::max)
        };
        fit(a).total_cmp(&fit(b))
    })?;
    let fits = ["romaji", "english", "native"].iter().any(|k| text::alike(&s(&best["title"][k]), q) > 0.75);
    let t = s(&best["title"][if style == TitleStyle::Romaji { "romaji" } else { "native" }]);
    (fits && !t.is_empty()).then_some(t)
}

// ---------------------------------------------------------------- what the rest uses

/// Titles that may be this, the likeliest first. An answer from any source is an answer; only when none gave one is
/// there a problem to tell.
pub fn search(st: &Settings, info: &Info) -> Result<Vec<Found>, String> {
    let mut out = Vec::new();
    let mut problem = None;
    let mut take = |r: Result<Vec<Found>, String>| match r {
        Ok(v) => out.extend(v),
        Err(e) => problem = Some(e),
    };
    let mut queries = vec![info.title.clone()];
    if !info.alt_title.is_empty() {
        queries.push(info.alt_title.clone());
    }
    for q in queries.iter().filter(|q| !q.trim().is_empty()) {
        // The other reading has the year in its name, so it isn't asked for.
        let mut asked = info.clone();
        if *q == info.alt_title && q.ends_with(|c: char| c.is_ascii_digit()) {
            asked.year = asked.year.filter(|y| !q.ends_with(&y.to_string()));
        }
        match info.kind {
            Kind::Movie | Kind::Disc => {
                if !st.tmdb_key.trim().is_empty() {
                    take(tmdb_search(st, &asked, q, false));
                } else if !st.tvdb_key.trim().is_empty() {
                    take(tvdb_search(st, &asked, q, true));
                }
                if st.tmdb_key.trim().is_empty() {
                    take(wikidata_search(&asked, q));
                }
            }
            Kind::Episode | Kind::Anime => {
                if !st.tvdb_key.trim().is_empty() {
                    take(tvdb_search(st, &asked, q, false));
                }
                if !st.tmdb_key.trim().is_empty() {
                    take(tmdb_search(st, &asked, q, true));
                }
                take(tvmaze_search(&asked, q));
            }
            Kind::Music | Kind::MusicVideo => {
                take(musicbrainz_search(info));
                break;
            }
            Kind::Creator => {
                take(youtube(info));
                break;
            }
            _ => {}
        }
    }
    // An id in the name settles it.
    for f in &mut out {
        if info.ids.iter().any(|(k, v)| f.ids.get(k) == Some(v)) {
            f.score = 1.0;
        }
        if info.kind == Kind::Anime && f.kind == Kind::Episode {
            f.kind = Kind::Anime;
        }
        if info.kind == Kind::Disc {
            f.kind = Kind::Disc;
        }
    }
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    match problem {
        Some(e) if out.is_empty() => Err(e),
        _ => Ok(out),
    }
}

/// What the services that `search` didn't ask call a film, when a person has a key for them or they need none. One that
/// doesn't answer is left out.
pub fn elsewhere(st: &Settings, info: &Info, all: &[Found], f: &Found) -> Vec<Found> {
    if f.kind != Kind::Movie || !st.every_service {
        return Vec::new();
    }
    let asked = Info { title: f.title.clone(), year: f.year.or(info.year), ..info.clone() };
    let missing = |s: Source| !all.iter().any(|x| x.source == s);
    let mut out = Vec::new();
    if missing(Source::Tmdb) && !st.tmdb_key.trim().is_empty() {
        out.extend(tmdb_search(st, &asked, &f.title, false).unwrap_or_default());
    }
    if missing(Source::Tvdb) && !st.tvdb_key.trim().is_empty() {
        out.extend(tvdb_search(st, &asked, &f.title, true).unwrap_or_default());
    }
    if missing(Source::Wikidata) {
        out.extend(wikidata_search(&asked, &f.title).unwrap_or_default());
    }
    out
}

/// Whether [`glance`] could tell more.
pub fn has_glance(f: &Found) -> bool {
    f.kind.is_series() && f.seasons.is_none() && matches!(f.source, Source::TvMaze | Source::Tmdb | Source::Tvdb)
}

/// What tells a show from another of the same name and isn't in the results of a search: how many seasons it has, and
/// who showed it. One question at most, which `details` or `orders` asks again anyway for two of the three.
pub fn glance(st: &Settings, f: &Found) -> Result<Found, String> {
    let mut d = f.clone();
    if !has_glance(f) {
        return Ok(d);
    }
    let id = id_part(&f.id)?;
    match f.source {
        Source::TvMaze => {
            let v = net::json(&format!("https://api.tvmaze.com/shows/{id}/seasons"), &[])?;
            let all: Vec<&Value> = list_in(&v, "TVmaze")?.iter().filter(|x| n(&x["number"]) > 0).collect();
            d.seasons = u32::try_from(all.len()).ok().and_then(|a| count(a, MOST_SEASONS));
            // One season without a number, and the sum would be wrong.
            let each: Option<Vec<u32>> = all.iter().map(|x| count(n(&x["episodeOrder"]), 10_000)).collect();
            d.episodes = each.and_then(|e| count(e.iter().sum(), MOST_EPISODES as u32));
        }
        Source::Tmdb => {
            let v = tmdb(st, &format!("/tv/{id}"), &format!("language={}", tmdb_lang(st)))?;
            let g = tmdb_found(&v, true);
            (d.seasons, d.episodes, d.network) = (g.seasons, g.episodes, g.network);
            if d.genres.is_empty() {
                d.genres = g.genres;
            }
        }
        _ => {
            let v = tvdb(st, &format!("/series/{id}/extended?meta=translations"))?;
            tvdb_counts(&mut d, &v["data"]);
            if d.genres.is_empty() {
                d.genres = names(&v["data"]["genres"]);
            }
        }
    }
    Ok(d)
}

/// The rest of what a source knows about a title.
pub fn details(st: &Settings, f: &Found) -> Result<Found, String> {
    if f.full {
        return Ok(f.clone());
    }
    let mut d = f.clone();
    match f.source {
        Source::Tmdb => {
            let tv = f.kind.is_series();
            let extra = if tv {
                "credits,external_ids,content_ratings,translations,alternative_titles,images"
            } else {
                "credits,external_ids,release_dates,translations,alternative_titles,images"
            };
            let v = tmdb(
                st,
                &format!("/{}/{}", if tv { "tv" } else { "movie" }, id_part(&f.id)?),
                &format!("language={}&append_to_response={extra}&include_image_language=en,null", tmdb_lang(st)),
            )?;
            d = Found { score: f.score, kind: f.kind, ..tmdb_found(&v, tv) };
            d.names = Arc::new(Names { companies: companies::of_tmdb(&v), ..titles::of_tmdb(&v, tv) });
            d.logo = companies::tmdb_title_logo(&v);
            same_id(&mut d, &f.id);
        }
        Source::Tvdb => tvdb_details(st, &mut d)?,
        Source::TvMaze => {
            let v = net::json(
                &format!("https://api.tvmaze.com/shows/{}?embed[]=cast&embed[]=images&embed[]=akas", id_part(&f.id)?),
                &[],
            )?;
            if s(&v["id"]) != f.id {
                d.odd.push(("The answer is about another title than was asked for".into(), s(&v["id"])));
            }
            d.names = Arc::new(Names { companies: companies::of_tvmaze(&v), ..titles::of_tvmaze(&v) });
            for c in arr(&v["_embedded"]["cast"]).iter().take(30) {
                let role = if c["voice"] == true { "voice" } else { "actor" };
                d.people.push(Person {
                    name: s(&c["person"]["name"]),
                    role: role.into(),
                    character: s(&c["character"]["name"]),
                });
            }
            d.backdrop = arr(&v["_embedded"]["images"])
                .iter()
                .find(|i| i["type"] == "background")
                .map(|i| s(&i["resolutions"]["original"]["url"]))
                .unwrap_or_default();
        }
        Source::Wikidata => wikidata_details(&mut d)?,
        _ => {}
    }
    let known = [d.title.clone(), d.original_title.clone()];
    Arc::make_mut(&mut d.names).services.clone_from(&f.names.services);
    titles::finish(st, &mut d, &known);
    let title = d.title.clone();
    companies::fill(st, &title, &mut d);
    if d.kind == Kind::Anime
        && st.title_style != TitleStyle::English
        && let Some(t) = anilist_title(&d.title, st.title_style)
    {
        if d.original_title.is_empty() {
            d.original_title.clone_from(&d.title);
        }
        d.title = t;
    }
    d.full = true;
    Ok(d)
}

/// Every order a source knows for a show. The first is as it aired; one count across all seasons is always there.
pub fn orders(st: &Settings, f: &Found) -> Result<Vec<Order>, String> {
    let mut out = match f.source {
        Source::TvMaze => tvmaze_orders(&f.id)?,
        Source::Tmdb => tmdb_orders(st, &f.id)?,
        Source::Tvdb => tvdb_orders(st, &f.id)?,
        _ => Vec::new(),
    };
    if !out.is_empty() && !out.iter().any(|o| o.key == ABSOLUTE) {
        let mut eps: Vec<Ep> = out[0].eps.iter().filter(|e| e.season > 0).cloned().collect();
        eps.sort_by_key(|e| (e.season, e.number));
        for (i, e) in eps.iter_mut().enumerate() {
            (e.season, e.number) = (1, i as u32 + 1);
        }
        out.insert(
            1,
            Order { key: ABSOLUTE.into(), label: "One count across all seasons".into(), region: String::new(), eps },
        );
    }
    Ok(out)
}

/// A person's own order, from a CSV with a line for each episode:
/// `season,episode,new season,new episode,title`. The first two are as first aired; the title may be left out.
pub fn own_order(csv: &str, name: &str, aired: &Order) -> Result<Order, String> {
    let mut eps = Vec::new();
    for (i, line) in csv.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
        let f: Vec<&str> = line.splitn(5, [',', ';', '\t']).map(|x| x.trim().trim_matches('"')).collect();
        let nums: Vec<u32> = f.iter().take(4).filter_map(|x| x.parse().ok()).collect();
        let [a, b, c, d] = nums[..] else {
            if i == 0 {
                continue; // the headings
            }
            return Err(format!("Line {} needs four numbers: season, episode, new season, new episode", i + 1));
        };
        let old = aired.eps.iter().find(|e| (e.season, e.number) == (a, b));
        let mut e = old.cloned().unwrap_or_else(|| Ep { id: format!("own-{a}-{b}"), ..Ep::default() });
        (e.season, e.number) = (c, d);
        if let Some(t) = f.get(4).filter(|t| !t.is_empty()) {
            e.title = (*t).to_owned();
        }
        eps.push(e);
    }
    if eps.is_empty() {
        Err("There are no episodes in this file".into())
    } else {
        Ok(Order { key: format!("own-{name}"), label: format!("My order: {name}"), region: String::new(), eps })
    }
}

/// The episode with this number in one order, as another counts it.
pub fn across<'a>(from: &Order, to: &'a Order, season: u32, number: u32) -> Option<&'a Ep> {
    let e = from.eps.iter().find(|e| (e.season, e.number) == (season, number))?;
    to.eps.iter().find(|t| t.id == e.id)
}

/// Takes what a source says about a title into what is known of the file.
pub fn take(info: &mut Info, f: &Found) {
    let set = |slot: &mut String, v: &str| {
        if !v.is_empty() {
            v.clone_into(slot);
        }
    };
    set(&mut info.title, &f.title);
    match f.kind {
        Kind::Music | Kind::MusicVideo => {
            set(&mut info.artist, &f.artist);
            if f.kind == Kind::Music {
                set(&mut info.album, &f.album);
                info.track = info.track.or(f.track);
                info.year = info.year.or(f.year);
            } else {
                info.year = f.year.or(info.year);
            }
        }
        Kind::Creator => set(&mut info.channel, &f.artist),
        _ => info.year = f.year.or(info.year),
    }
    for (k, v) in &f.ids {
        info.ids.insert(k.clone(), v.clone());
    }
    info.confidence = info.confidence.max((f.score * 100.0) as u8);
    info.note(format!("Matched on {}", f.source.label()));
}

/// Numbers and names a file's episodes: they are read as `from` counts and written as `to` does. Gives the first one.
pub fn number(info: &mut Info, from: &Order, to: &Order) -> Option<Ep> {
    let mut found: Vec<&Ep> = Vec::new();
    if !info.date.is_empty() && info.episodes.is_empty() {
        found.extend(to.eps.iter().find(|e| e.aired == info.date));
    } else if let Some(a) = info.absolute.filter(|_| info.episodes.is_empty()) {
        // A number across the whole show, unless the order it is read by is one count already.
        let mut all: Vec<&Ep> = from.eps.iter().filter(|e| e.season > 0).collect();
        all.sort_by_key(|e| (e.season, e.number));
        let id = all.get(a.checked_sub(1)? as usize).map(|e| e.id.clone())?;
        found.extend(to.eps.iter().find(|e| e.id == id));
    } else {
        let s = info.season?;
        found.extend(info.episodes.iter().filter_map(|n| across(from, to, s, *n)));
        if found.len() != info.episodes.len() {
            found.clear();
        }
    }
    let first = (*found.first()?).clone();
    // An order can part what one file holds.
    if found.iter().any(|e| e.season != first.season) {
        info.note("This file's episodes are in different seasons in that order");
        return None;
    }
    info.season = Some(first.season);
    info.episodes = found.iter().map(|e| e.number).collect();
    let titles: Vec<&str> = found.iter().map(|e| e.title.as_str()).filter(|t| !t.is_empty()).collect();
    if !titles.is_empty() {
        info.episode_title = joined(&titles);
    }
    if info.date.is_empty() {
        info.date.clone_from(&first.aired);
    }
    Some(first)
}

/// "The Storm (1)" and "The Storm (2)" are "The Storm".
fn joined(titles: &[&str]) -> String {
    rx!(PART, r"(?i)[\s,:-]*(?:\(\d+\)|part\s+(?:\d+|[ivx]+|one|two|three))$");
    let bare: Vec<String> = titles.iter().map(|t| PART.replace(t, "").into_owned()).collect();
    if titles.len() > 1 && bare.iter().all(|b| *b == bare[0] && !b.is_empty()) {
        return bare[0].clone();
    }
    titles.join(" + ")
}
