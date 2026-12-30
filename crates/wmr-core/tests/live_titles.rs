//! Asks the real services that need no key. The titles come from outside: no real ones are named here.
//! `WMR_FILM="Title|2001" WMR_ANIME="Title|2013" cargo test --test live_titles -- --ignored --nocapture`

use wmr_core::model::{Info, Kind};
use wmr_core::settings::Settings;

#[test]
#[ignore = "goes online, and needs titles"]
fn names_from_the_services() {
    let st = Settings { title_languages: vec!["de".into()], ..Settings::default() };
    for (kind, key) in [(Kind::Movie, "WMR_FILM"), (Kind::Anime, "WMR_ANIME"), (Kind::Episode, "WMR_SHOW")] {
        let Ok(v) = std::env::var(key) else { continue };
        let (title, year) = v.split_once('|').expect("Title|year");
        let info = Info { kind, title: title.into(), year: year.parse().ok(), ..Info::default() };
        let (_, best) = wmr_core::job::find(&st, std::path::Path::new(""), &info).unwrap();
        let n = best.expect("a sure match").names;
        println!("{title}: {} languages, {} other names", n.titles.len(), n.others.len());
        for s in &n.services {
            println!("  {}: {} / {}", s.source, s.title, s.original);
        }
        for t in n.titles.iter().filter(|t| ["de", "ja", "ja-Latn", "fr"].contains(&t.lang.as_str())) {
            println!("  {}: {}", t.lang, t.text);
        }
        assert!(!n.services.is_empty());
    }
}
