//! Networks, studios, distributors, labels, publishers and the like: what they are called, what they did, and their
//! logos. In `.wittyinfo` and `.wittyaudio` they are groups among the `people`, each with a picture and a credit. A
//! `.wittyplay` has no such list, so there they are kept under `extensions`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

use serde_json::{Map, Value, json};
use witty_format::Package;

use crate::lookup::{Found, Source, arr, s};
use crate::metadata::Written;
use crate::model::Kind;
use crate::net::{self, enc};
use crate::settings::Settings;
use crate::titles::Names;
use crate::{text, vet};

/// What people have to know before they use or pass on a logo.
pub const RIGHTS: &str = "Logos belong to the companies they stand for. Most are trademarks and many are under copyright, even where Wikimedia Commons calls one \"public domain\". They are meant for your own library. Before you publish, share or sell anything with a logo in it, read its page on Wikimedia Commons and ask its owner if you are unsure. WittyMediaRenamer and the Wikimedia Foundation give you no right to use them.";

/// What a company can have done, and how it is called.
pub const ROLES: &[(&str, &str)] = &[
    ("network", "Network"),
    ("studio", "Studio"),
    ("distributor", "Distributor"),
    ("label", "Label"),
    ("publisher", "Publisher"),
    ("developer", "Developer"),
    ("channel", "Channel"),
];

pub fn role_name(role: &str) -> &str {
    ROLES.iter().find(|(k, _)| *k == role).map_or(role, |(_, n)| n)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Logo {
    #[default]
    None,
    /// At a service.
    Url(String),
    /// One a person chose on this computer.
    File(PathBuf),
    /// In the witty file already, under this name.
    Inside(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Company {
    pub name: String,
    /// One of [`ROLES`].
    pub role: String,
    /// By service: `wikidata`, `tmdb-company`, `tmdb-network`, `tvdb-company`, `musicbrainz-label`.
    pub ids: BTreeMap<String, String>,
    pub logo: Logo,
}

/// Of one title.
const MOST: usize = 40;
/// The largest logo that is stored. A picture of a word needs no more.
const LARGEST: usize = 2 << 20;
const KEY: &str = "wittymediarenamer.companies";
/// The format's own `logo` is the title's, so these have another word.
const PICTURE: &str = "x-company";

/// Adds one if it is fit to be, or completes the one that is there.
pub fn add(list: &mut Vec<Company>, c: Company) {
    let c = Company { name: c.name.trim().to_owned(), ..c };
    if c.name.is_empty() || !vet::is_fine_title(&c.name) || !ROLES.iter().any(|(r, _)| *r == c.role) {
        return;
    }
    let key = text::key(&c.name);
    // The same company can be studio and distributor: what is known of one helps the other.
    for x in list.iter_mut().filter(|x| text::key(&x.name) == key) {
        if x.logo == Logo::None {
            x.logo = c.logo.clone();
        }
        for (k, v) in &c.ids {
            x.ids.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
    if list.len() < MOST && !list.iter().any(|x| x.role == c.role && text::key(&x.name) == key) {
        list.push(c);
    }
}

fn one(role: &str, name: String, id: (&str, String), logo: Logo) -> Company {
    let ids = Some(id).filter(|(_, v)| !v.is_empty() && v != "0").map(|(k, v)| (k.to_owned(), v)).into_iter().collect();
    Company { name, role: role.into(), ids, logo }
}

// ---------------------------------------------------------------- what each service says

fn tmdb_logo(v: &Value, size: &str) -> Logo {
    let p = s(v);
    if !p.starts_with('/') || p.contains("..") {
        return Logo::None;
    }
    // Drawings are there as PNG too.
    let p = p.strip_suffix(".svg").map_or(p.clone(), |x| format!("{x}.png"));
    Logo::Url(format!("https://image.tmdb.org/t/p/{size}{p}"))
}

pub(crate) fn of_tmdb(v: &Value) -> Vec<Company> {
    let mut out = Vec::new();
    for (list, role, id) in [("networks", "network", "tmdb-network"), ("production_companies", "studio", "tmdb-company")] {
        for c in arr(&v[list]).iter().take(20) {
            add(&mut out, one(role, s(&c["name"]), (id, s(&c["id"])), tmdb_logo(&c["logo_path"], "w300")));
        }
    }
    out
}

/// The title's own logo: the best liked in English, or one without words.
pub(crate) fn tmdb_title_logo(v: &Value) -> String {
    let all = arr(&v["images"]["logos"]);
    let best = all.iter().take(500).max_by(|a, b| {
        let rank = |x: &Value| (x["iso_639_1"] == "en", x["vote_average"].as_f64().unwrap_or(0.0));
        rank(a).partial_cmp(&rank(b)).unwrap_or(std::cmp::Ordering::Equal)
    });
    match best.map(|b| tmdb_logo(&b["file_path"], "w500")) {
        Some(Logo::Url(u)) => u,
        _ => String::new(),
    }
}

pub(crate) fn of_tvdb(v: &Value) -> Vec<Company> {
    let mut out = Vec::new();
    let role = |t: &str| match t.to_lowercase().as_str() {
        "network" => Some("network"),
        "studio" | "production company" | "production" => Some("studio"),
        "distributor" => Some("distributor"),
        _ => None,
    };
    let mut put = |c: &Value, t: &str| {
        if let Some(r) = role(t) {
            add(&mut out, one(r, s(&c["name"]), ("tvdb-company", s(&c["id"])), Logo::None));
        }
    };
    for k in ["originalNetwork", "latestNetwork"] {
        put(&v[k], "network");
    }
    // A show has one list, a film has one for each sort.
    for c in arr(&v["companies"]).iter().take(40) {
        put(c, &s(&c["companyType"]["companyTypeName"]));
    }
    for (t, list) in v["companies"].as_object().into_iter().flatten().take(20) {
        arr(list).iter().take(20).for_each(|c| put(c, t));
    }
    out
}

pub(crate) fn of_tvmaze(v: &Value) -> Vec<Company> {
    let mut out = Vec::new();
    for k in ["network", "webChannel"] {
        add(&mut out, one("network", s(&v[k]["name"]), ("tvmaze-network", s(&v[k]["id"])), Logo::None));
    }
    out
}

// ---------------------------------------------------------------- Wikidata, which knows most logos and asks for no key

const WD: &str = "https://www.wikidata.org/w/api.php?format=json&action=";
const CLAIMS: &[(&str, &str)] =
    &[("P449", "network"), ("P272", "studio"), ("P750", "distributor"), ("P264", "label"), ("P123", "publisher"), ("P178", "developer")];

/// A company's name and logo, by its number there. Many titles share them.
static KNOWN: LazyLock<Mutex<HashMap<String, (String, Logo)>>> = LazyLock::new(Mutex::default);

fn claims<'a>(e: &'a Value, p: &str) -> impl Iterator<Item = &'a Value> {
    arr(&e["claims"][p]).iter().filter(|c| c["rank"] != "deprecated")
}

fn value(c: &Value) -> &Value {
    &c["mainsnak"]["datavalue"]["value"]
}

/// The logo in use: the preferred one, or one without an end.
fn logo_of(e: &Value) -> Logo {
    let all: Vec<&Value> = claims(e, "P154").take(50).collect();
    let best = all
        .iter()
        .find(|c| c["rank"] == "preferred")
        .or_else(|| all.iter().find(|c| c["qualifiers"]["P582"].is_null()))
        .or(all.last());
    let name = best.map(|c| s(value(c))).unwrap_or_default();
    // Drawings come back as a PNG of this width.
    let fits = !name.is_empty() && name.len() < 250 && !name.contains(['/', '\\', '|', '#']);
    if fits { Logo::Url(format!("https://commons.wikimedia.org/wiki/Special:FilePath/{}?width=500", enc(&name))) } else { Logo::None }
}

const COMMONS: &str = "https://commons.wikimedia.org/";

/// The file's name out of an address of Wikimedia Commons, or a name as it stands there. For the logo a person picks.
pub fn commons_logo(typed: &str) -> Option<Logo> {
    let t = typed.trim();
    let name = if let Some(rest) = t.strip_prefix(COMMONS) {
        // Of a gallery's address too: `...#/media/File:Name.svg`.
        let i = rest.rfind("File:")?;
        decoded(rest[i + 5..].split(['?', '#', '&']).next()?)
    } else {
        t.strip_prefix("File:")?.to_owned()
    };
    let name = name.replace('_', " ").trim().to_owned();
    let kind = [".svg", ".png", ".jpg", ".jpeg", ".webp", ".gif"].iter().any(|e| name.to_lowercase().ends_with(e));
    let fits = kind && name.len() < 250 && !name.contains(['/', '\\', '|', '#']) && !name.chars().any(char::is_control);
    fits.then(|| Logo::Url(format!("{COMMONS}wiki/Special:FilePath/{}?width=500", enc(&name))))
}

/// `%20` and the like as what they stand for.
fn decoded(t: &str) -> String {
    let b = t.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let two = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match two.filter(|_| b[i] == b'%') {
            Some(c) => {
                out.push(c);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Where a logo of Wikimedia Commons is described, and what is said there of its rights.
fn commons_rights(url: &str) -> Option<(String, String)> {
    static SAID: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);
    let name = url.strip_prefix(COMMONS)?.strip_prefix("wiki/Special:FilePath/")?.split('?').next()?.to_owned();
    let page = format!("{COMMONS}wiki/File:{name}");
    if let Some(t) = SAID.lock().unwrap_or_else(|e| e.into_inner()).get(&name) {
        return Some((page, t.clone()));
    }
    let ask = format!("{COMMONS}w/api.php?format=json&action=query&prop=imageinfo&iiprop=extmetadata&iiextmetadatafilter=LicenseShortName|Restrictions&titles=File:{name}");
    let v = net::json(&ask, &[]).unwrap_or_default();
    let info = v["query"]["pages"].as_object().and_then(|p| p.values().next()).map(|p| p["imageinfo"][0]["extmetadata"].clone()).unwrap_or_default();
    let said = |k: &str| cut(&s(&info[k]["value"]));
    let license = said("LicenseShortName");
    let mut t = if license.is_empty() { "Its rights couldn't be read".to_owned() } else { format!("{license}, says Wikimedia Commons") };
    if said("Restrictions").contains("trademark") {
        t.push_str(". Marked there as a trademark");
    }
    t.push_str(". The logo belongs to its owner: read its page before you pass it on");
    if !license.is_empty() {
        SAID.lock().unwrap_or_else(|e| e.into_inner()).insert(name, t.clone());
    }
    Some((page, t))
}

/// Notes at a picture where it is from and whose it is, so that it is known wherever the file goes.
pub(crate) fn credit(p: &mut Package, file: &str, url: &str) {
    let Some((page, rights)) = commons_rights(url) else { return };
    let _ = p.change(|m| {
        let Some(list) = m.entry("record").or_insert_with(|| json!({})).as_object_mut().map(|r| r.entry("sources").or_insert_with(|| json!([]))).and_then(Value::as_array_mut) else { return };
        let there = list.iter().find(|x| x["link"]["url"] == page.as_str()).map(|x| s(&x["id"]));
        let id = there.unwrap_or_else(|| {
            let id = (1..).map(|n| format!("source{n}")).find(|id| !list.iter().any(|x| x["id"] == id.as_str())).expect("endless");
            list.push(json!({"id": id, "kind": "service", "label": "Wikimedia Commons", "link": {"label": "Wikimedia Commons", "url": page}, "license": rights}));
            id
        });
        let all = m.get_mut("pictures").and_then(Value::as_array_mut).into_iter().flatten();
        for x in all.filter(|x| x["file"] == file) {
            x["source"] = id.clone().into();
            x["license"] = rights.clone().into();
        }
    });
}

fn ask(ids: &[String]) -> Option<Value> {
    net::json(&format!("{WD}wbgetentities&props=labels|claims&languages=en|mul&ids={}", enc(&ids.join("|"))), &[]).ok()
}

fn label(e: &Value) -> String {
    ["en", "mul"].iter().map(|l| s(&e["labels"][l]["value"])).find(|t| !t.is_empty()).unwrap_or_default()
}

pub(crate) fn title_logo(e: &Value) -> String {
    if let Logo::Url(u) = logo_of(e) { u } else { String::new() }
}

pub(crate) fn forget() {
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// The studios among them, for places that have only a list of names.
pub(crate) fn studios(list: &[Company]) -> Vec<String> {
    let of = |r: &str| list.iter().filter(|c| c.role == r).map(|c| c.name.clone()).collect::<Vec<_>>();
    let s = of("studio");
    if s.is_empty() { of("network") } else { s }
}

/// The companies an entry names. At most three of a kind: a film has a distributor in every country.
pub(crate) fn of_wikidata(e: &Value) -> Vec<Company> {
    let named: Vec<(&str, String)> = CLAIMS
        .iter()
        .flat_map(|(p, role)| claims(e, p).map(|c| s(&value(c)["id"])).filter(|i| vet::id_fits("wikidata", i)).take(3).map(|i| (*role, i)))
        .collect();
    let mut want: Vec<String> = {
        let known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        named.iter().map(|(_, i)| i.clone()).filter(|i| !known.contains_key(i)).collect()
    };
    want.sort();
    want.dedup();
    if !want.is_empty()
        && let Some(v) = ask(&want)
    {
        let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        if known.len() > 20_000 {
            known.clear();
        }
        for i in &want {
            let e = &v["entities"][i];
            known.insert(i.clone(), (label(e), logo_of(e)));
        }
    }
    let known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let mut out = Vec::new();
    for (role, i) in named {
        if let Some((n, l)) = known.get(&i) {
            add(&mut out, one(role, n.clone(), ("wikidata", i), l.clone()));
        }
    }
    out
}

fn search(what: &str) -> Vec<String> {
    let v = net::json(&format!("{WD}query&list=search&srlimit=5&srsearch={}", enc(what)), &[]).unwrap_or_default();
    arr(&v["query"]["search"]).iter().map(|r| s(&r["title"])).filter(|t| vet::id_fits("wikidata", t)).take(5).collect()
}

/// The entry of a title, by an id it has at another service, or of a game by its name.
fn entry(f: &Found, title: &str) -> Option<Value> {
    let get = |id: String| {
        let v = ask(std::slice::from_ref(&id))?;
        Some(v["entities"][&id].clone())
    };
    let id = |k: &str| f.ids.get(k).filter(|v| vet::id_fits(k, v));
    if let Some(i) = id("wikidata") {
        return get(i.clone());
    }
    let tv = f.kind.is_series();
    let by = [("imdb", "P345"), ("tvdb", if tv { "P4835" } else { "P12196" }), ("tmdb", if tv { "P4983" } else { "P4947" })];
    if f.kind != Kind::Game {
        return by.iter().filter_map(|(k, p)| Some(format!("haswbstatement:{p}={}", id(k)?))).find_map(|q| search(&q).into_iter().next()).and_then(get);
    }
    let ids = search(&format!("{title} haswbstatement:P31=Q7889"));
    if ids.is_empty() {
        return None;
    }
    let v = ask(&ids)?;
    // Nothing else tells whether it is this one, so the name has to be the same.
    ids.iter().map(|i| &v["entities"][i]).find(|e| text::key(&label(e)) == text::key(title)).cloned()
}

/// Completes what the title's own service said: record labels, the companies behind a game, and logos.
pub fn fill(st: &Settings, title: &str, f: &mut Found) {
    let mut list = std::mem::take(&mut std::sync::Arc::make_mut(&mut f.names).companies);
    if f.source == Source::YouTube {
        add(&mut list, one("channel", f.artist.clone(), ("", String::new()), Logo::None));
    }
    if !st.logos {
        f.logo.clear();
        list.iter_mut().for_each(|c| c.logo = Logo::None);
        std::sync::Arc::make_mut(&mut f.names).companies = list;
        return;
    }
    match f.source {
        Source::MusicBrainz => labels(f, &mut list),
        // Its details have asked already.
        Source::YouTube | Source::Wikidata => {}
        _ if list.iter().any(|c| c.logo != Logo::None) => {}
        _ => {
            if let Some(e) = entry(f, title) {
                let roles: Vec<String> = list.iter().map(|c| c.role.clone()).collect();
                for c in of_wikidata(&e) {
                    // Where the service itself named some, only their logos are taken.
                    let same = list.iter().any(|x| text::key(&x.name) == text::key(&c.name));
                    if same || !roles.contains(&c.role) {
                        add(&mut list, c);
                    }
                }
                if f.logo.is_empty() {
                    f.logo = title_logo(&e);
                }
            }
        }
    }
    // Few: each is a question or two, and the service takes only so many.
    for role in ["network", "studio"] {
        for c in list.iter_mut().filter(|c| c.role == role && c.logo == Logo::None).take(2) {
            c.logo = logo_by_name(&c.name, role);
        }
    }
    std::sync::Arc::make_mut(&mut f.names).companies = list;
}

/// The logo of a channel, a streaming service or a studio, by its exact name: a service that names one often gives no more.
fn logo_by_name(name: &str, role: &str) -> Logo {
    let key = format!("{role} {}", text::key(name));
    if let Some((_, l)) = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return l.clone();
    }
    let plain: String = name.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    // Station, channel, network, specialty channel, streaming service.
    let channels = &["Q1616075", "Q2001305", "Q1254874", "Q561068", "Q59152282", "Q63789565"][..];
    // Film production company, television production company, film studio, animation studio, film distributor.
    let studios = &["Q1762059", "Q10689397", "Q375336", "Q1107679", "Q368290"][..];
    let kinds = if role == "studio" { studios } else { channels };
    let kinds = kinds.iter().map(|k| format!("P31={k}")).collect::<Vec<_>>().join("|");
    let ids = search(&format!("{plain} haswbstatement:P154 haswbstatement:{kinds}"));
    let Some(v) = (if ids.is_empty() { Some(Value::Null) } else { ask(&ids) }) else { return Logo::None };
    let e = ids.iter().map(|i| &v["entities"][i]).find(|e| text::key(&label(e)) == text::key(name));
    let l = e.map_or(Logo::None, logo_of);
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).insert(key, (name.to_owned(), l.clone()));
    l
}

fn labels(f: &Found, list: &mut Vec<Company>) {
    let Some(id) = f.ids.get("musicbrainz-release").filter(|i| vet::id_fits("musicbrainz-release", i)) else { return };
    let Ok(v) = net::json(&format!("https://musicbrainz.org/ws/2/release/{id}?fmt=json&inc=labels"), &[]) else { return };
    for l in arr(&v["label-info"]).iter().take(3) {
        let (name, id) = (s(&l["label"]["name"]), s(&l["label"]["id"]));
        if name.is_empty() || name == "[no label]" || !vet::id_fits("musicbrainz-label", &id) {
            continue;
        }
        let there = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get(&id).cloned();
        let logo = match there {
            Some((_, l)) => l,
            None => {
                let q = search(&format!("haswbstatement:P966={id}"));
                let e = q.first().and_then(|q| Some(ask(std::slice::from_ref(q))?["entities"][q].clone()));
                let l = e.map_or(Logo::None, |e| logo_of(&e));
                KNOWN.lock().unwrap_or_else(|e| e.into_inner()).insert(id.clone(), (name.clone(), l.clone()));
                l
            }
        };
        add(list, one("label", name, ("musicbrainz-label", id), logo));
    }
}

// ---------------------------------------------------------------- in the witty files

/// The companies a witty file holds, and whether a person changed them. It may be a stranger's: nothing in it names a file outside itself.
pub(crate) fn read(m: &Value) -> (Vec<Company>, bool) {
    let file = |id: &Value| {
        let p = arr(&m["pictures"]).iter().find(|p| !id.is_null() && p["id"] == *id)?;
        Some(Logo::Inside(p["file"].as_str()?.to_owned()))
    };
    let ids = |v: &Value| -> BTreeMap<String, String> {
        let all = v.as_object().into_iter().flatten().take(20);
        all.map(|(k, v)| (k.clone(), s(v))).filter(|(_, v)| !v.is_empty() && v.len() <= 200).collect()
    };
    let mut out = Vec::new();
    let mut put = |who: &Value, role: &str| {
        let role = role.strip_prefix("x-").unwrap_or(role).to_owned();
        add(&mut out, Company { name: s(&who["name"]), role, ids: ids(&who["ids"]), logo: file(&who["picture"]).unwrap_or_default() });
    };
    let people: HashMap<&str, &Value> = arr(&m["people"]).iter().filter_map(|p| Some((p["id"].as_str()?, p))).collect();
    for c in arr(&m["credits"]) {
        if let (Some(p), Some(role)) = (c["person"].as_str().and_then(|p| people.get(p)), c["role"].as_str()) {
            put(p, role);
        }
    }
    for c in arr(&m["extensions"][KEY]["list"]).iter().take(MOST) {
        put(c, c["role"].as_str().unwrap_or(""));
    }
    (out, m["extensions"][KEY]["edited"] == true)
}

pub(crate) fn is_role(v: &Value) -> bool {
    let r = v.as_str().unwrap_or("");
    let r = r.strip_prefix("x-").unwrap_or(r);
    ROLES.iter().any(|(k, _)| *k == r)
}

/// The bytes of a logo, for the window and for a file.
pub fn picture(logo: &Logo, inside: Option<&Package>) -> Result<Vec<u8>, String> {
    let b = match logo {
        Logo::None => return Err("There is no logo".into()),
        Logo::Url(u) => net::kept_picture(u)?,
        Logo::File(p) => {
            let b = crate::metadata::read_there(p, LARGEST as u64).map_err(|e| e.to_string())?;
            witty_format::edit::picture_ext(&b).ok_or("That isn't a JPEG, PNG or WebP picture")?;
            b
        }
        Logo::Inside(n) => inside.and_then(|p| p.files.get(n)).cloned().ok_or("The logo isn't in the file any more")?,
    };
    if b.len() > LARGEST { Err("The logo is larger than 2 MB".into()) } else { Ok(b) }
}

fn slug(name: &str) -> String {
    let t: String = text::key(name).chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).take(40).collect();
    let t = t.trim_matches('-').to_owned();
    if t.is_empty() { "company".into() } else { t }
}

/// Puts the companies in. `by_hand`: the list is a person's, so what isn't in it goes, and later answers change nothing.
pub(crate) fn store(p: &mut Package, n: &Names, by_hand: bool, logos: bool, out: &mut Written) {
    let kind = p.doc.format.name;
    let (old, edited) = read(&Value::Object(p.doc.manifest.clone()));
    let mut list = if by_hand { n.companies.clone() } else { old.clone() };
    if !by_hand && !edited {
        n.companies.iter().for_each(|c| add(&mut list, c.clone()));
    }
    list.retain(|c| ROLES.iter().any(|(r, _)| *r == c.role) && !cut(&c.name).is_empty());
    list.truncate(MOST);
    if list == old && by_hand == edited {
        // Nothing new. What the details say of it can still be missing, or be a service's again.
        if edited && let Err(e) = p.change(|m| in_details(m, &list, kind, true)) {
            out.problems.push(e.to_string());
        }
        return;
    }
    // A logo for each company, not for each thing it did.
    let mut members: BTreeMap<String, String> = BTreeMap::new();
    let mut added = Vec::new();
    let mut credits: Vec<(String, String)> = Vec::new();
    for c in &list {
        let key = text::key(&c.name);
        if members.contains_key(&key) {
            continue;
        }
        match &c.logo {
            Logo::None => continue,
            Logo::Inside(f) => {
                if p.files.contains_key(f) {
                    members.insert(key, f.clone());
                }
                continue;
            }
            Logo::Url(_) if !logos => continue,
            Logo::Url(_) | Logo::File(_) => {}
        }
        let put = picture(&c.logo, None).and_then(|b| {
            let ext = witty_format::edit::picture_ext(&b).ok_or("that isn't a picture")?;
            let base = format!("images/companies/{}", slug(&c.name));
            let free = |f: &String| !p.files.keys().any(|k| k.eq_ignore_ascii_case(f));
            let file = std::iter::once(format!("{base}{ext}")).chain((2..100).map(|n| format!("{base}-{n}{ext}"))).find(free);
            let file = file.ok_or("there are too many of this name")?;
            p.add_file(&file, b).map_err(|e| e.to_string())?;
            Ok(file)
        });
        match put {
            Ok(f) => {
                added.push(f.clone());
                if let Logo::Url(u) = &c.logo {
                    credits.push((f.clone(), u.clone()));
                }
                members.insert(key, f);
            }
            Err(e) => out.problems.push(format!("The logo of {} was left out: {e}", text::printable(&c.name))),
        }
    }
    let done = p.change(|m| {
        let had = take_out(m);
        put_in(m, &list, &members, had, kind);
        in_details(m, &list, kind, by_hand || edited);
        let mut own = Map::new();
        if by_hand || edited {
            own.insert("edited".into(), true.into());
        }
        if kind == PLAY && !list.is_empty() {
            let pictures = pictures_by_file(m);
            own.insert("list".into(), for_a_game(&list, &members, &pictures).into());
        }
        let Some(e) = m.entry("extensions").or_insert_with(|| json!({})).as_object_mut() else { return };
        if own.is_empty() {
            e.shift_remove(KEY);
        } else {
            e.insert(KEY.into(), own.into());
        }
        if e.is_empty() {
            m.shift_remove("extensions");
        }
    });
    if done.is_ok() {
        credits.iter().for_each(|(f, u)| credit(p, f, u));
    }
    let mut maybe_gone = added;
    match done {
        Err(e) => out.problems.push(format!("Networks, studios and labels were left out: {e}")),
        Ok(()) => maybe_gone.extend(old.into_iter().filter_map(|c| if let Logo::Inside(f) = c.logo { Some(f) } else { None })),
    }
    // Pictures nothing shows, any more or after all.
    let text = Value::Object(p.doc.manifest.clone()).to_string();
    for f in maybe_gone.iter().filter(|f| !text.contains(&Value::from(f.as_str()).to_string())) {
        p.files.remove(f);
    }
}

/// The format whose files list no people.
const PLAY: &str = "wittyplay";

fn cut(t: &str) -> String {
    t.chars().filter(|c| !c.is_control()).take(200).collect::<String>().trim().to_owned()
}

/// The places the details have for some of them. What is there stays, unless a person said otherwise.
fn in_details(m: &mut Map<String, Value>, list: &[Company], kind: &str, by_hand: bool) {
    let first = |r: &str| list.iter().find(|c| c.role == r).map(|c| Value::from(cut(&c.name)));
    let places: Vec<(&str, Option<Value>)> = match kind {
        PLAY => vec![("publisher", first("publisher")), ("developer", first("developer"))],
        "wittyaudio" => vec![("publisher", first("label").or_else(|| first("publisher")))],
        _ if by_hand => vec![("studios", Some(studios(list)).filter(|s| !s.is_empty()).map(|s| s.iter().map(|n| cut(n)).collect::<Vec<_>>().into()))],
        _ => Vec::new(),
    };
    let Some(d) = m.entry("details").or_insert_with(|| json!({})).as_object_mut() else { return };
    for (k, v) in places {
        match v {
            Some(v) if by_hand || !d.contains_key(k) => drop(d.insert(k.into(), v)),
            None if by_hand => drop(d.shift_remove(k)),
            _ => {}
        }
    }
}

/// Takes out the companies, and leaves every person and everything else. Gives what was said about them, by name.
fn take_out(m: &mut Map<String, Value>) -> HashMap<String, Value> {
    let mut gone: Vec<String> = Vec::new();
    if let Some(c) = m.get_mut("credits").and_then(Value::as_array_mut) {
        c.retain(|c| {
            let ours = is_role(&c["role"]);
            if ours && let Some(p) = c["person"].as_str() {
                gone.push(p.to_owned());
            }
            !ours
        });
        // Someone can be a studio and act in it too.
        gone.retain(|g| !c.iter().any(|c| c["person"] == g.as_str()));
    }
    let mut had = HashMap::new();
    if let Some(p) = m.get_mut("people").and_then(Value::as_array_mut) {
        p.retain(|p| {
            let goes = gone.iter().any(|g| p["id"] == g.as_str());
            if goes {
                had.insert(text::key(&s(&p["name"])), p.clone());
            }
            !goes
        });
    }
    if let Some(p) = m.get_mut("pictures").and_then(Value::as_array_mut) {
        p.retain(|p| p["role"] != PICTURE);
    }
    for k in ["credits", "people", "pictures"] {
        if m.get(k).and_then(Value::as_array).is_some_and(Vec::is_empty) {
            m.shift_remove(k);
        }
    }
    had
}

/// Every id in the file, to find free ones.
struct Ids(HashSet<String>);

impl Ids {
    fn of(m: &Map<String, Value>) -> Ids {
        fn all(v: &Value, out: &mut HashSet<String>) {
            match v {
                Value::Object(o) => {
                    if let Some(id) = o.get("id").and_then(Value::as_str) {
                        out.insert(id.to_owned());
                    }
                    o.values().for_each(|v| all(v, out));
                }
                Value::Array(a) => a.iter().for_each(|v| all(v, out)),
                _ => {}
            }
        }
        let mut out = HashSet::new();
        m.values().for_each(|v| all(v, &mut out));
        Ids(out)
    }

    fn free(&mut self, base: &str) -> String {
        let id = (1..).map(|n| format!("{base}{n}")).find(|id| !self.0.contains(id)).unwrap_or_default();
        self.0.insert(id.clone());
        id
    }
}

fn push(m: &mut Map<String, Value>, list: &str, v: Value) {
    if let Some(a) = m.entry(list).or_insert_with(|| json!([])).as_array_mut() {
        a.push(v);
    }
}

/// The ids of the pictures, by the file they show.
fn pictures_by_file(m: &Map<String, Value>) -> HashMap<String, String> {
    let all = m.get("pictures").map_or(&[][..], |p| arr(p));
    all.iter().filter_map(|p| Some((p["file"].as_str()?.to_owned(), p["id"].as_str()?.to_owned()))).collect()
}

fn put_in(m: &mut Map<String, Value>, list: &[Company], members: &BTreeMap<String, String>, mut had: HashMap<String, Value>, kind: &str) {
    let mut free = Ids::of(m);
    // Those that were taken out come back with their own.
    free.0.extend(had.values().map(|w| s(&w["id"])));
    for file in members.values() {
        if !pictures_by_file(m).contains_key(file) {
            let id = free.free("company-logo");
            push(m, "pictures", json!({"id": id, "role": PICTURE, "file": file}));
        }
    }
    if kind == PLAY {
        return;
    }
    let pictures = pictures_by_file(m);
    let mut ids: HashMap<String, String> = HashMap::new();
    for c in list {
        let key = text::key(&c.name);
        if !ids.contains_key(&key) {
            // What another program wrote about it stays with it.
            let mut who = had.remove(&key).unwrap_or_else(|| json!({"id": free.free("company")}));
            who["name"] = cut(&c.name).into();
            if !c.ids.is_empty() {
                who["ids"] = json!(c.ids);
            }
            if let Some(o) = who.as_object_mut() {
                o.shift_remove("picture");
                if let Some(id) = members.get(&key).and_then(|f| pictures.get(f)) {
                    o.insert("picture".into(), id.clone().into());
                }
            }
            ids.insert(key.clone(), s(&who["id"]));
            push(m, "people", who);
        }
        // The format's words for roles don't have these yet, so they carry the mark of a tool's own word.
        let id = free.free("company-credit");
        push(m, "credits", json!({"id": id, "person": ids[&key], "role": format!("x-{}", c.role)}));
    }
}

fn for_a_game(list: &[Company], members: &BTreeMap<String, String>, pictures: &HashMap<String, String>) -> Vec<Value> {
    list.iter()
        .map(|c| {
            let mut v = json!({"name": cut(&c.name), "role": c.role});
            if !c.ids.is_empty() {
                v["ids"] = json!(c.ids);
            }
            if let Some(id) = members.get(&text::key(&c.name)).and_then(|f| pictures.get(f)) {
                v["picture"] = id.clone().into();
            }
            v
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_logo_by_the_address_of_its_page() {
        let want = Some(Logo::Url("https://commons.wikimedia.org/wiki/Special:FilePath/Lantern%20Works%20logo.svg?width=500".into()));
        for t in [
            "https://commons.wikimedia.org/wiki/File:Lantern_Works_logo.svg",
            " https://commons.wikimedia.org/wiki/Category:Logos#/media/File:Lantern%20Works%20logo.svg?x=1 ",
            "File:Lantern Works logo.svg",
        ] {
            assert_eq!(commons_logo(t), want, "{t}");
        }
        for t in ["", "https://example.com/wiki/File:A.svg", "https://commons.wikimedia.org/wiki/Main_Page", "File:../../a.svg", "File:A.exe", "File:A%2Fb.svg|x.png"] {
            assert_eq!(commons_logo(t), None, "{t}");
        }
    }

    #[test]
    fn what_services_say() {
        let v = json!({
            "networks": [{"id": 3, "name": "Harbor TV", "logo_path": "/n.png"}],
            "production_companies": [{"id": 4, "name": "Lantern Works", "logo_path": "/s.svg"}, {"id": 5, "name": "Harbor TV", "logo_path": null}, {"id": 6, "name": "Bad", "logo_path": "/../x"}],
            "images": {"logos": [{"iso_639_1": null, "vote_average": 9, "file_path": "/a.png"}, {"iso_639_1": "en", "vote_average": 1, "file_path": "/b.png"}, {"iso_639_1": "en", "vote_average": 5, "file_path": "/c.png"}]}
        });
        let c = of_tmdb(&v);
        let got: Vec<_> = c.iter().map(|c| (c.name.as_str(), c.role.as_str(), c.logo != Logo::None)).collect();
        assert_eq!(got, [("Harbor TV", "network", true), ("Lantern Works", "studio", true), ("Harbor TV", "studio", false), ("Bad", "studio", false)]);
        assert_eq!(c[1].logo, Logo::Url("https://image.tmdb.org/t/p/w300/s.png".into()));
        assert!(tmdb_title_logo(&v).ends_with("/w500/c.png"));
        let v = json!({"originalNetwork": {"id": 1, "name": "Harbor TV"}, "companies": [
            {"id": 1, "name": "Harbor TV", "companyType": {"companyTypeName": "Network"}}, {"id": 2, "name": "Lantern Works", "companyType": {"companyTypeName": "Studio"}},
            {"id": 7, "name": "Effects", "companyType": {"companyTypeName": "Special Effects"}}]});
        assert_eq!(of_tvdb(&v).len(), 2);
        let v = json!({"companies": {"studio": [{"id": 2, "name": "Lantern Works"}], "distributor": [{"id": 3, "name": "Far Films"}], "network": null}});
        assert_eq!(of_tvdb(&v).len(), 2);
    }

    #[test]
    fn the_logo_in_use() {
        let c = |f: &str, rank: &str, ended: bool| {
            let mut v = json!({"rank": rank, "mainsnak": {"datavalue": {"value": f}}});
            if ended {
                v["qualifiers"] = json!({"P582": [{}]});
            }
            v
        };
        let of = |v: Vec<Value>| title_logo(&json!({"claims": {"P154": v}}));
        assert!(of(vec![c("Old.svg", "normal", true), c("New one.svg", "normal", false)]).contains("New%20one.svg?width=500"));
        assert!(of(vec![c("A.svg", "normal", false), c("B.svg", "preferred", false)]).contains("B.svg"));
        assert_eq!(of(vec![c("../../x", "normal", false)]), "");
        assert_eq!(of(vec![c("Gone.svg", "deprecated", false)]), "");
    }
}
