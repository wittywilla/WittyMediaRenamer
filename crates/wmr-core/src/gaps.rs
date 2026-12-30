//! What is missing from a show: episodes, specials and whole seasons that a service lists and the folder doesn't have.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{Value, json};

use crate::extras::Set;
use crate::lookup::{Ep, Order};
use crate::metadata::{Written, open, save};
use crate::{detect, disk};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Season {
    /// 0 is the specials.
    pub season: u32,
    /// How many have aired.
    pub listed: usize,
    pub have: usize,
    /// The numbers of those that are there.
    pub had: Vec<u32>,
    pub missing: Vec<Ep>,
    /// Missing, and a person doesn't want them.
    pub unwanted: Vec<Ep>,
    /// Not aired yet: these can't be had.
    pub coming: Vec<Ep>,
}

impl Season {
    pub fn whole(&self) -> bool {
        self.have == 0 && self.listed > 0 && self.unwanted.is_empty()
    }
}

/// The episodes in a show's folder, by season and number.
pub fn have(set: &Set) -> BTreeSet<(u32, u32)> {
    let mut out = BTreeSet::new();
    let mut take = |dir: &Path, season: Option<u32>| {
        for e in disk::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if name.starts_with('.')
                || !detect::VIDEO.contains(&crate::text::ext_of(&name).as_str())
                || set.extras.iter().any(|x| x.file == p)
            {
                continue;
            }
            let i = detect::detect(&p, Some(crate::model::Kind::Episode));
            if let Some(s) = i.season.or(season) {
                out.extend(i.episodes.iter().map(|n| (s, *n)));
            }
        }
    };
    take(&set.dir, None);
    for e in
        disk::read_dir(&set.dir).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
    {
        if let Some(n) = detect::season_of_dir(&e.file_name().to_string_lossy()) {
            take(&e.path(), Some(n));
        }
    }
    out
}

/// What isn't there of what one service lists. `today` is `YYYY-MM-DD`: later episodes are only coming.
pub fn find(set: &Set, have: &BTreeSet<(u32, u32)>, key: &str, list: &Order, today: &str) -> Vec<Season> {
    // A special counts by the number of this very service, whatever number its file has.
    let mut specials: BTreeSet<u32> = BTreeSet::new();
    let mut ids: BTreeSet<&str> = BTreeSet::new();
    for x in set.extras.iter().filter(|x| !x.missing) {
        match (x.numbers.get(key), &x.special) {
            (Some(n), _) => {
                ids.insert(&n.id);
                if n.season == 0 {
                    specials.insert(n.episode);
                }
            }
            (None, Some(s)) if x.numbers.is_empty() => drop(specials.insert(s.episode)),
            _ => {}
        }
    }
    let mut by: BTreeMap<u32, Season> = BTreeMap::new();
    for e in &list.eps {
        let s = by.entry(e.season).or_insert_with(|| Season { season: e.season, ..Season::default() });
        let here = (!e.id.is_empty() && ids.contains(e.id.as_str()))
            || have.contains(&(e.season, e.number))
            || (e.season == 0 && specials.contains(&e.number));
        // One without a day may never have been shown: a season that was only announced.
        let aired = !e.aired.is_empty() && e.aired.as_str() <= today;
        match (here, aired) {
            (true, _) => {
                s.listed += 1;
                s.have += 1;
                s.had.push(e.number);
            }
            (false, true) => {
                s.listed += 1;
                s.missing.push(e.clone());
            }
            (false, false) => s.coming.push(e.clone()),
        }
    }
    let mut out: Vec<Season> = by.into_values().collect();
    for s in &mut out {
        s.had.sort_unstable();
        s.missing.sort_by_key(|e| e.number);
        s.coming.sort_by_key(|e| e.number);
    }
    // The specials last: they are what fewest people look for.
    out.sort_by_key(|s| (s.season == 0, s.season));
    out
}

/// A tool's own data has the tool's name before it.
const UNWANTED: &str = "wittymediarenamer.unwanted";

/// The episodes a person said they don't want, by season and number. They are kept in the show's `.wittyinfo`.
pub fn unwanted(witty: &Path) -> BTreeSet<(u32, u32)> {
    let all = || {
        let (p, _) = open(witty, &witty_format::WITTYINFO).ok()?;
        let l = p.doc.get("/extensions")?[UNWANTED].as_array()?;
        let n = |v: &Value| u32::try_from(v.as_u64()?).ok();
        Some(l.iter().filter_map(|x| Some((n(&x["season"])?, n(&x["episode"])?))).collect())
    };
    if disk::exists(witty) { all().unwrap_or_default() } else { BTreeSet::new() }
}

/// Keeps which episodes aren't wanted.
pub fn keep_unwanted(set: &Set, all: &BTreeSet<(u32, u32)>) -> Result<Written, String> {
    let l: Vec<Value> = all.iter().take(5000).map(|(s, e)| json!({"season": s, "episode": e})).collect();
    change(set, |m| {
        let x = m.entry("extensions").or_insert_with(|| json!({}));
        if let Some(x) = x.as_object_mut() {
            if l.is_empty() { drop(x.remove(UNWANTED)) } else { drop(x.insert(UNWANTED.into(), l.into())) }
        }
        if m["extensions"].as_object().is_some_and(|x| x.is_empty()) {
            m.remove("extensions");
        }
    })
}

/// Takes them out of what is missing, and puts back what is wanted again.
pub fn sort_out(all: &mut [Season], unwanted: &BTreeSet<(u32, u32)>) {
    for s in all {
        let mut l: Vec<Ep> = s.missing.drain(..).chain(s.unwanted.drain(..)).collect();
        l.sort_by_key(|e| e.number);
        (s.unwanted, s.missing) = l.into_iter().partition(|e| unwanted.contains(&(s.season, e.number)));
    }
}

fn change(set: &Set, f: impl FnOnce(&mut serde_json::Map<String, Value>)) -> Result<Written, String> {
    let (mut p, _) = open(&set.witty, &witty_format::WITTYINFO)?;
    p.change(|m| {
        m.entry("scope").or_insert_with(|| "show".into());
        m.entry("work").or_insert_with(|| json!({"kind": "show", "title": short(&set.title)}));
        f(m);
    })
    .map_err(|e| e.to_string())?;
    let mut out = Written::default();
    save(&set.witty, p, &mut out)?;
    Ok(out)
}

fn short(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(200).collect::<String>().trim().to_owned()
}

/// Writes it into the show's `.wittyinfo`, in place of what an earlier look found.
pub fn keep(set: &Set, key: &str, all: &[Season]) -> Result<Written, String> {
    let day = |d: &str| d.parse::<jiff::civil::Date>().is_ok();
    let seasons: Vec<Value> = all
        .iter()
        .filter(|s| !s.missing.is_empty())
        .map(|s| {
            let missing: Vec<Value> = s
                .missing
                .iter()
                .take(5000)
                .map(|e| {
                    let mut v = json!({"episode": e.number});
                    for (k, t) in [
                        ("title", short(&e.title)),
                        ("aired", if day(&e.aired) { e.aired.clone() } else { String::new() }),
                        ("itemId", short(&e.id)),
                    ] {
                        if !t.is_empty() {
                            v[k] = t.into();
                        }
                    }
                    v
                })
                .collect();
            json!({"season": s.season, "listed": s.listed, "have": s.have, "missing": missing})
        })
        .collect();
    let now = jiff::Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ").to_string();
    change(set, |m| drop(m.insert("gaps".into(), json!({"checked": now, "system": key, "seasons": seasons}))))
}

/// What an earlier look found: when, at which service, and how many are missing.
pub fn kept(witty: &Path) -> Option<(String, String, usize)> {
    if !disk::exists(witty) {
        return None;
    }
    let (p, _) = open(witty, &witty_format::WITTYINFO).ok()?;
    let g = p.doc.get("/gaps")?;
    let n = g["seasons"].as_array()?.iter().filter_map(|s| s["missing"].as_array()).map(Vec::len).sum();
    Some((g["checked"].as_str()?.to_owned(), g["system"].as_str()?.to_owned(), n))
}
