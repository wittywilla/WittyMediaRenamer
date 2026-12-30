//! What a service tells of a show in a list of results, from answers as each of them gives. Debug builds only: a
//! server on this computer stands for all of them.
#![cfg(debug_assertions)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;

use wmr_core::lookup::{self, Source};
use wmr_core::model::{Info, Kind};
use wmr_core::settings::Settings;

fn answer(path: &str) -> &'static str {
    match path.split('?').next().unwrap_or_default() {
        "/api.tvmaze.com/search/shows" => {
            r#"[{"score":1,"show":{"id":1,"name":"Sherlock Holmes","premiered":"1954-10-18","network":{"name":"Syndicated","country":{"name":"United States"}},"image":{"medium":"https://static.example.org/m.jpg","original":"https://static.example.org/o.jpg"}}},
                {"score":0.5,"show":{"id":2,"name":"Sherlock Holmes","premiered":null,"network":null,"webChannel":null,"image":null}}]"#
        }
        "/api.tvmaze.com/shows/1/seasons" => r#"[{"number":1,"episodeOrder":20},{"number":2,"episodeOrder":19}]"#,
        // One isn't known yet, and one has a number that isn't one.
        "/api.tvmaze.com/shows/2/seasons" => r#"[{"number":1,"episodeOrder":null},{"number":0,"episodeOrder":3}]"#,
        "/api.themoviedb.org/3/search/tv" => r#"{"results":[{"id":5,"name":"Sherlock Holmes","first_air_date":"1954-10-18","poster_path":"/p.jpg","overview":"Cases."}]}"#,
        "/api.themoviedb.org/3/tv/5" => r#"{"id":5,"name":"Sherlock Holmes","number_of_seasons":1,"number_of_episodes":39,"networks":[{"name":"Syndicated"}],"genres":[{"name":"Crime"}]}"#,
        "/api4.thetvdb.com/v4/login" => r#"{"data":{"token":"t"}}"#,
        "/api4.thetvdb.com/v4/search" => r#"{"data":[{"tvdb_id":"7","name":"Sherlock Holmes","year":"1954","network":"Syndicated","image_url":"https://artworks.example.org/o.jpg","thumbnail":"https://artworks.example.org/t.jpg"}]}"#,
        "/api4.thetvdb.com/v4/series/7/extended" => {
            r#"{"data":{"id":7,"seasons":[{"number":0,"type":{"type":"official"}},{"number":1,"type":{"type":"official"}},{"number":1,"type":{"type":"dvd"}},{"number":2,"type":{"type":"official"}}]}}"#
        }
        _ => "null",
    }
}

fn serve() {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    wmr_core::net::fake::answer_from(Some(l.local_addr().unwrap().port()));
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let mut r = BufReader::new(c.try_clone().unwrap());
            let (mut first, mut long) = (String::new(), 0);
            r.read_line(&mut first).unwrap();
            loop {
                let mut l = String::new();
                r.read_line(&mut l).unwrap();
                if let Some(n) = l.to_lowercase().strip_prefix("content-length:") {
                    long = n.trim().parse().unwrap();
                }
                if l.trim().is_empty() {
                    break;
                }
            }
            r.read_exact(&mut vec![0; long]).unwrap();
            let b = answer(first.split(' ').nth(1).unwrap());
            write!(c, "HTTP/1.1 200 X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", b.len()).unwrap();
        }
    });
}

#[test]
fn seasons_networks_and_small_pictures() {
    serve();
    let st = Settings { tmdb_key: "k".into(), tvdb_key: "k".into(), ..Settings::default() };
    let info = Info { kind: Kind::Episode, title: "Sherlock Holmes".into(), ..Info::default() };
    let all = lookup::search(&st, &info).unwrap();
    let of = |s: Source, id: &str| lookup::glance(&st, all.iter().find(|f| f.source == s && f.id == id).unwrap()).unwrap();
    let f = of(Source::TvMaze, "1");
    assert_eq!((f.network.as_str(), f.seasons, f.episodes, f.thumb.as_str()), ("Syndicated", Some(2), Some(39), "https://static.example.org/m.jpg"));
    let f = of(Source::TvMaze, "2");
    assert_eq!((f.network.as_str(), f.seasons, f.episodes, f.thumb.as_str()), ("", Some(1), None, ""));
    let f = of(Source::Tmdb, "5");
    assert_eq!((f.network.as_str(), f.seasons, f.episodes, f.thumb.as_str()), ("Syndicated", Some(1), Some(39), "https://image.tmdb.org/t/p/w185/p.jpg"));
    assert_eq!((f.overview.as_str(), f.genres.len()), ("Cases.", 1));
    let f = of(Source::Tvdb, "7");
    assert_eq!((f.network.as_str(), f.seasons, f.thumb.as_str()), ("Syndicated", Some(2), "https://artworks.example.org/t.jpg"));
    // A film has none, and nothing is asked.
    assert!(!lookup::has_glance(&lookup::Found { kind: Kind::Movie, ..f }));
}
