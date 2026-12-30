//! Hostile input at every door: names, records, replies, archives, subtitles, chapters, presets and programs. Nothing
//! here leaves this computer: one small server on 127.0.0.1 answers for every service.
#![cfg(debug_assertions)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use wmr_core::chapters::{self, Mark, Set};
use wmr_core::chars::{self, Chars, ODD, Way};
use wmr_core::convert::{self, Engine, Preset};
use wmr_core::extract::{self, What};
use wmr_core::job::{self, Item, Numbering};
use wmr_core::lookup::{self, Ep, Found, Order, Source};
use wmr_core::metadata::{self, About, Mode};
use wmr_core::model::{Info, Kind};
use wmr_core::net::{self, Ask};
use wmr_core::record::Db;
use wmr_core::rename::{Batch, Step};
use wmr_core::settings::Settings;
use wmr_core::template::Style;
use wmr_core::{games, probe, subs, text, tools, vet};

// ---------------------------------------------------------------- the server that answers for everyone

#[derive(Clone, Default)]
struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn ok(body: impl Into<Vec<u8>>) -> Reply {
    Reply { status: 200, headers: Vec::new(), body: body.into() }
}
fn to(status: u16, place: &str) -> Reply {
    Reply { status, headers: vec![("Location".into(), place.into())], body: Vec::new() }
}

type Answer = Box<dyn Fn(&str) -> Reply + Send + Sync>;

struct Server {
    answer: Mutex<Answer>,
    /// Each request's first line, headers and body, as they came.
    asked: Mutex<Vec<String>>,
}

static SERVER: LazyLock<Arc<Server>> = LazyLock::new(|| {
    let s = Arc::new(Server { answer: Mutex::new(Box::new(|_| ok("null"))), asked: Mutex::default() });
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    net::fake::answer_from(Some(l.local_addr().unwrap().port()));
    let me = s.clone();
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let me = me.clone();
            std::thread::spawn(move || talk(c, &me));
        }
    });
    s
});

fn talk(c: TcpStream, s: &Server) -> Option<()> {
    let mut r = BufReader::new(c.try_clone().ok()?);
    let mut all = String::new();
    let mut length = 0;
    loop {
        let mut l = String::new();
        if r.read_line(&mut l).ok()? == 0 {
            return None;
        }
        if let Some(n) = l.to_lowercase().strip_prefix("content-length:") {
            length = n.trim().parse().ok()?;
        }
        if l.trim().is_empty() {
            break;
        }
        all += &l;
    }
    let mut body = vec![0; length];
    r.read_exact(&mut body).ok()?;
    all += &String::from_utf8_lossy(&body);
    let path = all.split(' ').nth(1)?.to_owned();
    s.asked.lock().unwrap().push(all);
    let a = (s.answer.lock().unwrap())(&path);
    let mut c = c;
    let extra: String = a.headers.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect();
    let head =
        format!("HTTP/1.1 {} X\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n", a.status, a.body.len());
    c.write_all(head.as_bytes()).ok()?;
    c.write_all(&a.body).ok()
}

/// One test at a time talks to the server.
fn serve(f: impl Fn(&str) -> Reply + Send + Sync + 'static) -> (MutexGuard<'static, ()>, Arc<Server>) {
    static TURN: Mutex<()> = Mutex::new(());
    let g = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let s = SERVER.clone();
    *s.answer.lock().unwrap() = Box::new(f);
    s.asked.lock().unwrap().clear();
    net::forget();
    (g, s)
}

fn data_dir() {
    static DIR: LazyLock<tempfile::TempDir> = LazyLock::new(|| tempfile::tempdir().unwrap());
    let _ = wmr_core::settings::use_data_dir(DIR.path());
}

fn get(url: &str, headers: &[(&str, &str)], most: u64) -> Result<Vec<u8>, String> {
    net::fetch(&Ask { url, headers, body: None }, most)
}

// ---------------------------------------------------------------- names and folders

const HOSTILE: &[&str] = &[
    "../../../etc/passwd",
    "..\\..\\Windows\\System32\\evil",
    "/etc/cron.d/evil",
    "C:\\Windows\\evil",
    "C:evil",
    "\\\\server\\share\\evil",
    "~/.ssh/authorized_keys",
    "a/../../b",
    "a/./..//../b",
    "..",
    "....//....//b",
    ".hidden",
    " . . /b",
    "film.mkv:hidden.exe",
    "film::$DATA",
    "CON",
    "con.txt",
    "CON .txt",
    ".CON",
    "NUL",
    "COM1.x",
    "COM¹",
    "LPT9",
    "CONIN$",
    "a\0b",
    "a\nb\rc",
    "\u{1b}]0;owned\u{7}\u{1b}[2J",
    "gpj.\u{202E}exe",
    "\u{2066}x\u{2069}\u{200B}",
    "-rf",
    "$(touch owned)",
    "`touch owned`; rm -rf ~ && x | y",
    "%2e%2e%2fb",
    "{title}{season:999999}",
    "<{artist}>",
    "trailing. . .",
    "smb://nas/share/x",
];

fn check_inside(root: &Path, p: &Path, what: &str) {
    let rest = p.strip_prefix(root).unwrap_or_else(|_| panic!("{what:?} left the folder: {p:?}"));
    for c in rest.components() {
        let Component::Normal(n) = c else { panic!("{what:?} gave {p:?}") };
        let n = n.to_str().unwrap();
        assert!(!n.contains(['\\', ':', '*', '?', '"', '<', '>', '|']), "{what:?} gave {n:?}");
        assert!(!n.chars().any(|c| c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')));
        assert!(!n.starts_with(['.', ' ']) && !n.ends_with(['.', ' ']) && n.len() <= 255, "{what:?} gave {n:?}");
        let stem = n.split('.').next().unwrap().trim_end().to_uppercase();
        let kept = ["CON", "NUL", "COM1", "COM¹", "LPT9", "CONIN$"];
        assert!(!kept.contains(&stem.as_str()), "{what:?} gave {n:?}");
    }
}

#[test]
fn no_title_leaves_the_folder() {
    let out = tempfile::tempdir().unwrap();
    let long = "x/../".repeat(5000);
    let wide = "長".repeat(5000);
    let all = HOSTILE.iter().copied().chain([long.as_str(), wide.as_str()]);
    let mut made = 0;
    for bad in all {
        for style in Style::ALL {
            for kind in Kind::ALL {
                let mut st = Settings { style, ..Settings::default() };
                st.output = out.path().to_string_lossy().into_owned();
                st.patterns.insert(kind.key().into(), "{title}/{artist}/{imdb} {original} {title}".into());
                let source = if kind == Kind::Game { Source::GameList } else { Source::TvMaze };
                let f = Found {
                    source,
                    id: bad.into(),
                    kind,
                    title: bad.into(),
                    artist: bad.into(),
                    album: bad.into(),
                    ids: ["imdb", "tmdb", "tvdb"].map(|k| (k.to_owned(), bad.to_owned())).into(),
                    ..Found::default()
                };
                let ep =
                    Ep { id: "1".into(), season: 1, number: 2, title: bad.into(), aired: bad.into(), ..Ep::default() };
                let o = [Order { key: lookup::AIRED.into(), eps: vec![ep], ..Order::default() }];
                let read = Info {
                    kind,
                    season: Some(1),
                    episodes: vec![2],
                    playlist: bad.into(),
                    edition: bad.into(),
                    region: bad.into(),
                    video_id: bad.into(),
                    ..Info::default()
                };
                let mut it = Item { path: out.path().join("in/old.mkv"), read, ..Item::default() };
                job::take(&mut it, &f, &o, &Numbering::default());
                if let Ok(p) = job::new_path(&it, &st) {
                    check_inside(out.path(), &p, bad);
                    made += 1;
                }
            }
        }
    }
    assert!(made > 500, "only {made} names were made at all");
}

#[test]
fn one_part_of_a_name() {
    for bad in ["CON", "con.mkv", "CON .txt", ".CON", " . CON", "aux", "COM¹", "lpt3.a.b", "NUL."] {
        assert!(text::safe_part(bad, 0).starts_with('_'), "{bad:?} gave {:?}", text::safe_part(bad, 0));
    }
    for (a, b) in [
        ("Con Brio Bay", "Con Brio Bay"),
        ("COM10", "COM10"),
        ("Nullify", "Nullify"),
        ("...And Kettles", "And Kettles"),
    ] {
        assert_eq!(text::safe_part(a, 0), b);
    }
    assert_eq!(text::safe_part("gpj.\u{202E}exe", 0), "gpj.exe");
    assert!(text::safe_part(&"é".repeat(900), 24).len() <= 216);
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    let t = tempfile::tempdir().unwrap();
    let (a, b) = (t.path().join("a"), t.path().join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    std::fs::write(b.join("Secret (2001).mkv"), b"x").unwrap();
    std::os::unix::fs::symlink(&b, a.join("out")).unwrap();
    std::os::unix::fs::symlink(&a, a.join("loop")).unwrap();
    std::os::unix::fs::symlink(b.join("Secret (2001).mkv"), a.join("Film (2002).mkv")).unwrap();
    let mut n = Vec::new();
    job::scan(&[a], &AtomicBool::new(false), |p| n.push(p));
    assert!(n.is_empty(), "{n:?}");
    // A details file that is a link is replaced by a real one, not written through.
    let film = b.join("Film (2002).mkv");
    std::fs::write(&film, b"x").unwrap();
    let precious = t.path().join("precious");
    std::fs::write(&precious, format!("mine {}", "<!-- Written by WittyMediaRenamer -->")).unwrap();
    std::os::unix::fs::symlink(&precious, film.with_extension("nfo")).unwrap();
    let info = Info { kind: Kind::Movie, title: "Film".into(), ..Info::default() };
    metadata::write(
        &film,
        &About { info: &info, found: None, ep: None, names: None, titles: None, orders: &[] },
        Mode::Standard,
        false,
    );
    assert!(std::fs::read_to_string(&precious).unwrap().starts_with("mine"));
}

// ---------------------------------------------------------------- what is written: NFO, OPF, Witty files

fn xml_is_whole(t: &str) -> Vec<String> {
    let mut r = quick_xml::Reader::from_str(t);
    let mut tags = Vec::new();
    loop {
        match r.read_event().unwrap_or_else(|e| panic!("{e} in {t}")) {
            quick_xml::events::Event::Eof => return tags,
            quick_xml::events::Event::Start(e) => {
                tags.push(String::from_utf8_lossy(e.name().as_ref().as_bytes()).into_owned())
            }
            quick_xml::events::Event::DocType(_) => panic!("a DOCTYPE got in"),
            _ => {}
        }
    }
}

#[test]
fn nothing_breaks_out_of_a_details_file() {
    data_dir();
    let bad = "</title><!DOCTYPE x [<!ENTITY a SYSTEM \"file:///etc/passwd\">]>&a;<evil attr=\"1\">]]>--><script>x</script>\u{0}\u{8}\u{FFFE}\u{1b}[2J\"'";
    let f = Found {
        source: Source::Tmdb,
        id: bad.into(),
        title: bad.into(),
        original_title: bad.into(),
        overview: bad.into(),
        tagline: bad.into(),
        genres: vec![bad.into(); 100_000],
        studios: vec![bad.into()],
        collection: bad.into(),
        content_rating: bad.into(),
        released: bad.into(),
        ids: ["imdb", "tmdb"].map(|k| (k.to_owned(), bad.to_owned())).into(),
        people: ["actor", "director", "writer"]
            .map(|r| lookup::Person { name: bad.into(), role: r.into(), character: bad.into() })
            .into(),
        ..Found::default()
    };
    for kind in [Kind::Movie, Kind::Episode, Kind::Music, Kind::MusicVideo, Kind::Audiobook, Kind::Creator, Kind::Book]
    {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("old.mkv");
        std::fs::write(&file, b"x").unwrap();
        let ep = Ep { id: bad.into(), title: bad.into(), overview: bad.into(), ..Ep::default() };
        let info = Info {
            kind,
            title: bad.into(),
            artist: bad.into(),
            channel: bad.into(),
            episode_title: bad.into(),
            date: bad.into(),
            video_id: bad.into(),
            season: Some(1),
            episodes: vec![1],
            ids: f.ids.clone(),
            ..Info::default()
        };
        metadata::write(
            &file,
            &About { info: &info, found: Some(&f), ep: Some(&ep), names: None, titles: None, orders: &[] },
            Mode::Both,
            false,
        );
        for e in std::fs::read_dir(t.path()).unwrap().flatten() {
            let b = std::fs::read(e.path()).unwrap();
            assert!(b.len() < 2 << 20, "{:?} is huge", e.path());
            match text::ext_of(&e.file_name().to_string_lossy()).as_str() {
                "nfo" | "opf" => {
                    let s = String::from_utf8(b).unwrap();
                    let tags = xml_is_whole(&s);
                    assert!(!tags.iter().any(|t| t == "evil" || t == "script"), "{s}");
                    assert!(!s.contains(['\u{0}', '\u{8}', '\u{1b}', '\u{FFFE}']));
                }
                x if x.starts_with("witty") => drop(witty_format::Package::load(&b).unwrap()),
                _ => {}
            }
        }
    }
}

// ---------------------------------------------------------------- what is read from files

#[test]
fn xml_entities_and_floods_are_refused() {
    let start = Instant::now();
    let laughs = "<?xml version=\"1.0\"?><!DOCTYPE l [<!ENTITY a \"haha\"><!ENTITY b \"&a;&a;&a;&a;&a;&a;\">]><Chapters>&b;</Chapters>";
    let outside = "<?xml version=\"1.0\"?><!DOCTYPE x [<!ENTITY a SYSTEM \"file:///etc/passwd\">]><Chapters><EditionEntry><ChapterAtom><ChapterTimeStart>00:00:01.0</ChapterTimeStart><ChapterDisplay><ChapterString>&a;</ChapterString></ChapterDisplay></ChapterAtom></EditionEntry></Chapters>";
    let deep = format!("<Chapters>{}", "<EditionEntry>".repeat(1_000_000));
    let atoms = format!("<Chapters><EditionEntry>{}", "<ChapterAtom>".repeat(300_000));
    for bad in [laughs, outside, &deep, &atoms] {
        assert!(chapters::parse(bad.as_bytes(), "xml").is_err());
    }
    let nest = format!("{{\"chapters\":{}", "[".repeat(2_000_000));
    assert!(chapters::parse(nest.as_bytes(), "json").is_err());
    assert!(start.elapsed() < Duration::from_secs(10), "{:?}", start.elapsed());
}

#[test]
fn chapter_times_and_names() {
    for bad in ["nan nan 3", "inf inf 3", "1e999 2 3", "-5 9 3", "1:2:3:4:5 9 3"] {
        assert!(chapters::parse(bad.as_bytes(), "edl").is_err(), "{bad}");
    }
    let js = br#"{"chapters":[{"start_time":"NaN","title":"a"},{"start_time":"inf","title":"b"},{"start_time":3,"title":"c"}]}"#;
    assert_eq!(chapters::parse(js, "json").unwrap().len(), 1);
    // A name can't add a chapter or a line to what FFmpeg reads.
    let m = |t: &str, s: f64| Mark { start: s, title: t.into(), ..Mark::default() };
    let marks =
        [m("a\n[CHAPTER]\nTIMEBASE=1/1\nSTART=0\nEND=9\ntitle=owned", 0.0), m("x=y;#\\", 5.0), m("\\", f64::NAN)];
    let t = chapters::ffmetadata(&marks, f64::INFINITY);
    assert_eq!(t.lines().filter(|l| *l == "[CHAPTER]").count(), 3);
    let back = chapters::parse(t.as_bytes(), "ffmeta").unwrap();
    assert_eq!((back.len(), back[1].title.as_str()), (3, "x=y;#\\"));
}

fn zip_with(names: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (n, b) in names {
        z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b).unwrap();
    }
    z.finish().unwrap().into_inner()
}

#[test]
fn archives() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("g.zip");
    // Only the list is read, so neither a path nor a bomb does anything.
    std::fs::write(&p, zip_with(&[("../../../evil.nes", &vec![0; 50 << 20])])).unwrap();
    let start = Instant::now();
    assert_eq!(probe::zip_single(&p).unwrap().1, 50 << 20);
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(std::fs::read_dir(t.path()).unwrap().count(), 1);
    let whole = std::fs::read(&p).unwrap();
    let mut rnd = Rnd(7);
    for _ in 0..200 {
        let mut b = whole[whole.len() - 200..].to_vec();
        for _ in 0..4 {
            let i = rnd.under(b.len());
            b[i] = rnd.next() as u8;
        }
        std::fs::write(&p, b).unwrap();
        let _ = probe::zip_single(&p);
    }
    // A Witty file whose manifest unpacks to far more than allowed, or that holds a path.
    for bad in [zip_with(&[("manifest.json", &vec![b' '; 80 << 20])]), zip_with(&[("../manifest.json", b"{}")])] {
        assert!(witty_format::Package::load(&bad).is_err());
    }
}

#[test]
fn game_lists() {
    let start = Instant::now();
    let commas =
        format!("game (\n name \"x\"\n serial \"{}\"\n rom ( name \"a\" crc 00000001 )\n)", "ABCD1,".repeat(300_000));
    assert!(games::parse(&commas).len() <= 1);
    games::parse(&format!("<{}", "<game name=\"a\">".repeat(200_000)));
    games::parse(&"<!DOCTYPE a [<!ENTITY b \"c\">]>".repeat(10_000));
    for system in ["../../x", "", "a/b", "..", "a b"] {
        assert!(games::list(system).is_err(), "{system}");
    }
    assert!(start.elapsed() < Duration::from_secs(15), "{:?}", start.elapsed());
}

#[test]
fn long_names_take_no_time() {
    let start = Instant::now();
    for s in ["a.", "(", "[a]", "S01E01", "1080p.", " - ", "0:00 a\n", "ab ", "<b", "A.B."] {
        let long = s.repeat(20_000 / s.len());
        wmr_core::detect::detect(Path::new(&format!("/x/{}.mkv", s.repeat(250 / s.len()))), None);
        let mut i = Info::default();
        wmr_core::detect::game_name(&long, &mut i);
        let _ = chapters::parse(long.repeat(20).as_bytes(), "txt");
        text::alike(&long.repeat(50), &long.repeat(40));
        text::tidy(&long);
        vet::title(&Found { title: long.clone(), overview: long.repeat(20), ..Found::default() }, &[]);
        vet::subtitle("x", long.repeat(20).as_bytes(), Some(60.0));
    }
    assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
}

// ---------------------------------------------------------------- the history

#[test]
fn the_history_takes_names_as_names() {
    let t = tempfile::tempdir().unwrap();
    let mut db = Db::at(&t.path().join("h.sqlite")).unwrap();
    let evil = "x'); DROP TABLE renames; --";
    let step = |a: &str, title: &str| Step {
        from: PathBuf::from("/a").join(a),
        to: PathBuf::from("/b").join(a),
        info: Some(Box::new(Info { title: title.into(), ..Info::default() })),
    };
    let steps = vec![step(evil, evil), step("100% real", "p"), step("under_score", "u"), step("back\\slash", "b")];
    db.save(&Batch { id: evil.into(), when: evil.into(), steps, ..Batch::default() }).unwrap();
    assert_eq!(db.count().unwrap(), 4);
    assert_eq!(db.batch(evil).unwrap().unwrap().steps.len(), 4);
    for (words, n) in [("%", 1), ("_", 1), ("\\", 1), ("DROP TABLE", 1), ("' OR 1=1 --", 0), ("", 4)] {
        assert_eq!(db.rows(words, 50).unwrap().len(), n, "{words}");
    }
}

// ---------------------------------------------------------------- programs

fn clip(at: &Path) -> bool {
    let Some(ff) = tools::find("ffmpeg") else { return false };
    std::process::Command::new(ff)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=d=2:s=64x64:r=10", "-c:v", "mpeg4", "-f", "matroska"])
        .arg(at)
        .status()
        .unwrap()
        .success()
}

fn remux() -> Preset {
    convert::presets().into_iter().find(|p| p.name == "To MKV, nothing re-encoded").unwrap()
}

#[test]
fn file_names_are_only_file_names_to_ffmpeg() {
    let t = tempfile::tempdir().unwrap();
    let names = [
        "-y.mkv",
        "-i -f null.mkv",
        "concat:a|b.mkv",
        "pipe:0.mkv",
        "file:x.mkv",
        "$(touch owned).mkv",
        "`touch owned`;touch owned.mkv",
        "a%03d.mkv",
        "'q\" \n.mkv",
    ];
    if !clip(&t.path().join("ok.mkv")) {
        return;
    }
    for n in names {
        let p = t.path().join(n);
        std::fs::copy(t.path().join("ok.mkv"), &p).unwrap();
        assert!(probe::ffprobe(&p).is_some(), "{n}");
        assert!(convert::frame(&p, f64::NAN, 32).is_ok(), "{n}");
        let out = t.path().join(format!("out {n}"));
        convert::run(&p, &out, &remux(), &AtomicBool::new(false), |_| {}).unwrap_or_else(|e| panic!("{n}: {e}"));
        assert!(probe::ffprobe(&out).is_some(), "{n}");
        // Without a folder in front, too.
        for a in convert::arguments(Path::new(n), Path::new(n), &remux()) {
            assert!(!a.to_string_lossy().ends_with(n) || a.to_string_lossy().starts_with("./"), "{a:?}");
        }
    }
    assert!(!t.path().join("owned").exists() && !Path::new("owned").exists());
    let left =
        std::fs::read_dir(t.path()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(".wmr"));
    assert_eq!(left.count(), 0);
}

#[test]
fn playlists_open_nothing() {
    let t = tempfile::tempdir().unwrap();
    let secret = t.path().join("secret.mkv");
    if !clip(&secret) {
        return;
    }
    let trap = TcpListener::bind("127.0.0.1:0").unwrap();
    trap.set_nonblocking(true).unwrap();
    let web = format!("http://{}/x.ts", trap.local_addr().unwrap());
    let s = secret.display();
    let sdp = "v=0\no=- 0 0 IN IP4 127.0.0.1\ns=x\nc=IN IP4 127.0.0.1\nt=0 0\nm=video 5004 RTP/AVP 96\na=rtpmap:96 H264/90000\n";
    let lists = [
        format!("#EXTM3U\n#EXT-X-TARGETDURATION:9\n#EXTINF:9,\nfile://{s}\n#EXT-X-ENDLIST\n"),
        "#EXTM3U\n#EXT-X-TARGETDURATION:9\n#EXTINF:9,\nsecret.mkv\n#EXT-X-ENDLIST\n".into(),
        format!("#EXTM3U\n#EXT-X-TARGETDURATION:9\n#EXTINF:9,\n{web}\n#EXT-X-ENDLIST\n"),
        "ffconcat version 1.0\nfile secret.mkv\n".into(),
        format!("ffconcat version 1.0\nfile '{web}'\n"),
        format!(
            "<?xml version=\"1.0\"?><MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\"><Period><AdaptationSet><Representation id=\"1\"><BaseURL>{web}</BaseURL></Representation></AdaptationSet></Period></MPD>"
        ),
        sdp.into(),
    ];
    for (i, l) in lists.iter().enumerate() {
        for ext in ["mkv", "mp4", "ts", "m3u8"] {
            let p = t.path().join(format!("Film {i}.{ext}"));
            std::fs::write(&p, l).unwrap();
            assert!(tools::is_playlist(&p), "{l}");
            assert!(probe::ffprobe(&p).is_none(), "{ext}: {l}");
            assert!(convert::frame(&p, 0.0, 32).is_err(), "{ext}: {l}");
        }
        let p = t.path().join(format!("Film {i}.mkv"));
        let out = t.path().join(format!("out {i}.mkv"));
        assert!(convert::run(&p, &out, &remux(), &AtomicBool::new(false), |_| {}).is_err(), "{l}");
        assert!(!out.exists());
        assert!(subs::extract(&p, &[]).is_err());
    }
    assert!(trap.accept().is_err(), "a playlist reached an address");
    assert!(!tools::is_playlist(&secret));
}

#[test]
fn a_program_that_hangs_or_floods_is_ended() {
    if cfg!(windows) {
        return;
    }
    let start = Instant::now();
    let mut c = tools::command(Path::new("/bin/sleep"));
    assert_eq!(
        tools::run(c.arg("60"), Duration::from_millis(300), 100).unwrap_err().kind(),
        std::io::ErrorKind::TimedOut
    );
    let mut c = tools::command(Path::new("/usr/bin/yes"));
    assert!(tools::run(&mut c, Duration::from_millis(500), 1000).is_err());
    let mut c = tools::command(Path::new("/bin/echo"));
    assert_eq!(tools::run(c.arg("hi; $(id)"), Duration::from_secs(5), 100).unwrap().stdout, b"hi; $(id)\n");
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[test]
fn presets_add_no_arguments() {
    let t = tempfile::tempdir().unwrap();
    let f = t.path().join("p.json");
    let one = |name: &str, extra: &str| json!({"PresetName": name, "Type": 1, "FileFormat": "av_mkv", "VideoOptionExtra": extra, "PresetDescription": "\u{1b}[2Jx"});
    let list = json!({"PresetList": [
        one("Good", "ref=5:bframes=5:zones=0,900,b=2/901,1800,q=20:deblock=-1,-1"),
        one("--output=/tmp/x", ""),
        one("-o", ""),
        one("two\nlines", ""),
        one("Stats", "stats=/tmp/x"),
        one("Dump", "ref=5:dump-yuv=x.yuv"),
        one("Csv", "csv=../../x"),
        one("Q", "qpfile=C:\\x"),
        one("Under", "analysis_save=x"),
        {"Folder": true, "ChildrenArray": [one("Inside", "")]},
    ]});
    std::fs::write(&f, list.to_string()).unwrap();
    let all = convert::read_handbrake(&f);
    let names: Vec<&str> = all.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Good", "Inside"]);
    assert!(all.iter().all(|p| p.args.is_empty() && p.engine == Engine::HandBrake && !p.about.contains('\u{1b}')));
    let a = convert::arguments(Path::new("/in.mkv"), Path::new("/out.mkv"), &all[0]);
    assert_eq!(a.len(), 8, "{a:?}");
    std::fs::write(&f, "[".repeat(1_000_000)).unwrap();
    assert!(convert::read_handbrake(&f).is_empty());
}

// ---------------------------------------------------------------- the network

#[test]
fn only_public_https_addresses() {
    for good in [
        "https://image.tmdb.org/t/p/w780/x.jpg",
        "https://archive.org:443/a?b=c#d",
        "HTTPS://Static.TVmaze.com/x",
        "https://10.example.com/x",
    ] {
        assert_eq!(net::check_url(good), Ok(()), "{good}");
    }
    for bad in [
        "http://image.tmdb.org/x.jpg",
        "file:///etc/passwd",
        "ftp://a.com/x",
        "//a.com/x",
        "",
        "https://",
        "https:///x",
        "https://localhost/x",
        "https://LOCALHOST./x",
        "https://nas/x",
        "https://nas.local/x",
        "https://router.lan/x",
        "https://metadata.google.internal/x",
        "https://127.0.0.1/x",
        "https://169.254.169.254/latest",
        "https://2130706433/x",
        "https://0x7f.1/x",
        "https://0177.0.0.1/x",
        "https://127.1/x",
        "https://[::1]/x",
        "https://[::ffff:10.0.0.1]/x",
        "https://good.com@evil.com/x",
        "https://good.com:pw@evil.com/x",
        "https://a.com:22/x",
        "https://a.com\\@evil.com/x",
        "https://a.com/x\r\nHost: evil",
        "https://a..com/x",
        "https://é.com/x",
        "é",
    ] {
        assert!(net::check_url(bad).is_err(), "{bad}");
    }
    let local = |s: &str| net::is_local(s.parse().unwrap());
    for a in [
        "127.0.0.1",
        "10.1.2.3",
        "172.16.0.1",
        "192.168.1.1",
        "169.254.169.254",
        "100.64.0.1",
        "0.0.0.0",
        "224.0.0.1",
        "255.255.255.255",
        "::1",
        "::",
        "fe80::1",
        "fd00::1",
        "ff02::1",
        "::ffff:127.0.0.1",
        "64:ff9b::a00:1",
        "2002:c0a8:101::1",
    ] {
        assert!(local(a), "{a}");
    }
    for a in ["1.1.1.1", "172.32.0.1", "100.128.0.1", "2606:4700::1111", "::ffff:8.8.8.8", "64:ff9b::808:808"] {
        assert!(!local(a), "{a}");
    }
}

#[test]
fn redirects_carry_no_keys_and_go_nowhere_local() {
    let (_g, s) = serve(|p| match p {
        "/a.example.com/same" => to(302, "/end"),
        "/a.example.com/other" => to(302, "https://b.example.com/end"),
        "/a.example.com/old" => to(301, "http://b.example.com/end"),
        "/a.example.com/home" => to(302, "https://192.168.1.1/admin"),
        "/a.example.com/name" => to(302, "//localhost/admin"),
        "/a.example.com/file" => to(302, "file:///etc/passwd"),
        "/a.example.com/round" => to(302, "/round"),
        "/a.example.com/post" => to(307, "https://b.example.com/end"),
        "/b.example.com/back" => to(302, "https://a.example.com/end"),
        _ => ok("done"),
    });
    let keys = [("Authorization", "Bearer SECRETKEY"), ("Api-Key", "SECRETKEY"), ("X-API-Key", "SECRETKEY")];
    let go = |u: &str| {
        s.asked.lock().unwrap().clear();
        let r = get(u, &keys, 1000);
        (r, s.asked.lock().unwrap().clone())
    };
    let (r, asked) = go("https://a.example.com/same");
    assert_eq!((r.unwrap(), asked.len()), (b"done".to_vec(), 2));
    assert!(asked.iter().all(|a| a.matches("SECRETKEY").count() == 3));
    assert!(asked[0].to_lowercase().contains("user-agent: mediarenamer/0.1\r\n"), "{}", asked[0]);
    for u in ["https://a.example.com/other", "https://a.example.com/old"] {
        let (r, asked) = go(u);
        assert_eq!((r.unwrap(), asked.len()), (b"done".to_vec(), 2));
        assert!(asked[1].contains("/b.example.com/end") && !asked[1].contains("SECRETKEY"), "{}", asked[1]);
    }
    for u in ["home", "name", "file", "round"] {
        let (r, asked) = go(&format!("https://a.example.com/{u}"));
        let e = r.unwrap_err();
        assert!(!e.contains("SECRETKEY"), "{e}");
        assert!(asked.iter().all(|a| a.contains(" /a.example.com/")), "{asked:?}");
        assert!(asked.len() < 10);
    }
    s.asked.lock().unwrap().clear();
    let body = Some(json!({"password": "SECRETKEY"}));
    assert!(net::fetch(&Ask { url: "https://a.example.com/post", headers: &[], body }, 1000).is_err());
    assert_eq!(s.asked.lock().unwrap().len(), 1, "what was posted went on to another host");
    // The first address is held to the same rules.
    assert!(get("https://127.0.0.1/x", &keys, 1000).is_err());
}

#[test]
fn sizes_depths_and_errors() {
    let (_g, _s) = serve(|p| match p {
        "/a.example.com/big" => ok(vec![b'x'; 3 << 20]),
        "/a.example.com/deep" => ok("[".repeat(5 << 20)),
        "/a.example.com/deep2" => ok(format!("{}1{}", "{\"a\":".repeat(100_000), "}".repeat(100_000))),
        "/a.example.com/page" => ok("<html>Sign in</html>"),
        p if p.contains("/broken") => {
            Reply { status: 200, headers: vec![("Bad Header".into(), "\u{1}".into())], body: vec![] }
        }
        p if p.contains("/no") => Reply { status: 403, ..Reply::default() },
        _ => ok("null"),
    });
    assert!(get("https://a.example.com/big", &[], 1 << 20).unwrap_err().contains("too large"));
    assert_eq!(get("https://a.example.com/big", &[], 3 << 20).unwrap().len(), 3 << 20);
    for u in ["deep", "deep2", "page"] {
        assert!(net::json(&format!("https://a.example.com/{u}"), &[]).unwrap_err().contains("can't be read"), "{u}");
    }
    for u in ["broken", "no"] {
        let e = get(&format!("https://a.example.com/{u}?api_key=SECRETKEY"), &[("Api-Key", "OTHERSECRET")], 100);
        let e = e.unwrap_err();
        assert!(!e.contains("SECRET") && !e.chars().any(char::is_control), "{e}");
    }
    // A key with a line break in it can't add a header.
    let e = get("https://a.example.com/x", &[("Api-Key", "SECRETKEY\r\nX-Evil: 1")], 100).unwrap_err();
    assert!(!e.contains("SECRET"), "{e}");
}

#[test]
fn pictures_are_pictures() {
    let mut bomb = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    bomb.extend([0, 1, 0, 0, 0, 1, 0, 0, 8, 6, 0, 0, 0]);
    bomb.extend([0; 40]);
    let (_g, _s) = serve(move |p| match p {
        "/a.example.com/page.jpg" => ok("<html><script>"),
        "/a.example.com/bomb.png" => ok(bomb.clone()),
        _ => ok(b"\xFF\xD8\xFFnot really".to_vec()),
    });
    for p in ["page.jpg", "bomb.png", "x.jpg"] {
        assert!(net::picture(&format!("https://a.example.com/{p}")).is_err(), "{p}");
    }
    assert!(net::picture("http://a.example.com/x.jpg").is_err());
}

#[test]
fn subtitles_from_the_net() {
    use std::io::Write as _;
    let gz = |b: &[u8]| {
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        e.write_all(b).unwrap();
        e.finish().unwrap()
    };
    let good = gz(b"1\r\n00:00:01,000 --> 00:00:02,000\r\nHello\r\n");
    let bomb = gz(&vec![b'0'; 200 << 20]);
    let page = gz(b"<!DOCTYPE html><html><!-- a --><b>00:00:01,000 --> 00:00:02,000</b></html>");
    let list = json!([
        {"IDSubtitleFile": "1", "SubSumCD": "1", "SubLanguageID": "eng", "SubFormat": "srt", "SubDownloadLink": "https://dl.example.com/good"},
        {"IDSubtitleFile": "2", "SubSumCD": "1", "SubLanguageID": "eng", "SubFormat": "../../x", "SubDownloadLink": "https://dl.example.com/bomb"},
        {"IDSubtitleFile": "3", "SubSumCD": "1", "SubLanguageID": "../..", "SubFormat": "exe", "SubDownloadLink": "https://dl.example.com/page"},
        {"IDSubtitleFile": "4", "SubSumCD": "1", "SubLanguageID": "eng", "SubDownloadLink": "http://127.0.0.1:1/x"},
        {"IDSubtitleFile": "5", "SubSumCD": "1", "SubLanguageID": "eng", "SubDownloadLink": "file:///etc/passwd"}
    ]);
    let (_g, _s) = serve(move |p| match p {
        "/dl.example.com/good" => ok(good.clone()),
        "/dl.example.com/bomb" => ok(bomb.clone()),
        "/dl.example.com/page" => ok(page.clone()),
        _ => ok(list.to_string()),
    });
    let t = tempfile::tempdir().unwrap();
    let v = t.path().join("Film.mkv");
    let info = Info { kind: Kind::Movie, title: "Film".into(), ..Info::default() };
    let all = subs::search(&Settings::default(), &v, &info, &["en".into()]).unwrap();
    assert_eq!(all.len(), 5);
    let start = Instant::now();
    for x in &all {
        let r = subs::download(&Settings::default(), x);
        assert_eq!(r.is_ok(), x.id == "1", "{}: {r:?}", x.id);
        let p = subs::path_for(&v, x);
        assert_eq!(p.parent(), Some(t.path()), "{p:?}");
        assert!(p.to_string_lossy().ends_with(".srt"));
    }
    assert!(start.elapsed() < Duration::from_secs(10));
    let mut odd = subs::Sub::default();
    (odd.language, odd.format) = ("../../x".into(), "sh".into());
    assert_eq!(subs::path_for(&v, &odd), t.path().join("Film.und.srt"));
}

#[test]
fn subtitles_from_every_service() {
    data_dir();
    let line = |t: &str| format!("1\n00:00:01,000 --> 00:00:02,000\n{t}\n");
    let zip = |files: &[(&str, &str)]| {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (n, t) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut z, t.as_bytes()).unwrap();
        }
        z.finish().unwrap().into_inner()
    };
    let (one, two) = (line("first"), line("second"));
    let pack = zip(&[("../../Show.S01E01.srt", &one), ("Show.S01E02.srt", &two), ("run.exe", "MZ")]);
    let wrong = zip(&[("Show.S01E07.srt", &one)]);
    let (_g, _s) = serve(move |p| {
        let j = |v: serde_json::Value| ok(v.to_string());
        if p.starts_with("/api.gestdown.info/shows/search/") {
            j(json!({"shows": [{"id": "old", "name": "Show (1984)"}, {"id": "new", "name": "Show (2020)"}]}))
        } else if p.starts_with("/api.gestdown.info/subtitles/get/new/1/2/English") {
            j(json!({"matchingSubtitles": [
                {"subtitleId": "g", "version": "GRP", "completed": true, "downloadUri": "/subtitles/download/g"},
                {"subtitleId": "h", "version": "half", "completed": false, "downloadUri": "/subtitles/download/h"}]}))
        } else if p.starts_with("/api.gestdown.info/subtitles/download/g") {
            ok(two.clone())
        } else if p.starts_with("/api.subdl.com/") && p.contains("season_number=1&episode_number=2") {
            j(json!({"status": true, "subtitles": [
                {"release_name": "pack", "language": "EN", "url": "/subtitle/1.zip"},
                {"release_name": "away", "language": "EN", "url": "https://elsewhere.example.com/x"}]}))
        } else if p.starts_with("/dl.subdl.com/subtitle/1.zip") {
            ok(pack.clone())
        } else if p.starts_with("/api.subsource.net/api/v1/movies/search") {
            j(json!({"data": [{"movieId": 3, "title": "Another"}, {"movieId": 4, "title": "Show"}]}))
        } else if p.starts_with("/api.subsource.net/api/v1/subtitles?movieId=4&language=english") {
            j(json!({"data": [{"subtitleId": 8, "releaseInfo": ["a", "Show-GRP"]}]}))
        } else if p.starts_with("/api.subsource.net/api/v1/subtitles/8/download") {
            ok(wrong.clone())
        } else {
            j(json!([]))
        }
    });
    let v = Path::new("/nowhere/Show.S01E02.mkv");
    let info = Info {
        kind: Kind::Episode,
        title: "Show".into(),
        year: Some(2020),
        season: Some(1),
        episodes: vec![2],
        group: "GRP".into(),
        ..Info::default()
    };
    let st = Settings { subdl_key: "subdlkey12".into(), subsource_key: "subsrckey1".into(), ..Settings::default() };
    let all = subs::search(&st, v, &info, &["en".into()]).unwrap();
    assert_eq!(all.len(), 3, "{all:?}");
    let of = |s| all.iter().find(|x| x.source == s).unwrap();
    let text = |s| subs::download(&st, of(s)).map(|b| String::from_utf8(b).unwrap());
    assert!(text(subs::Source::Subvault).unwrap().contains("second"));
    // The right episode out of a whole season.
    assert!(text(subs::Source::SubDl).unwrap().contains("second"));
    assert_eq!(of(subs::Source::SubSource).release, "Show-GRP");
    assert!(text(subs::Source::SubSource).is_err(), "another episode's");
    // Without keys only the open ones are asked.
    let open = subs::search(&Settings::default(), v, &info, &["en".into()]).unwrap();
    assert!(open.iter().all(|x| x.source == subs::Source::Subvault) && open.len() == 1);
    for (text, kind) in [
        ("[Script Info]\n", "ass"),
        ("[INFORMATION]\n[TITLE]\n00:00:01.06,00:00:03.27\nHi", "sub"),
        ("00:00:01.06,00:00:03.27\nHi", "sub"),
        ("{1}{20}Hi", "sub"),
        ("\u{FEFF}WEBVTT\n", "vtt"),
        ("1\n00:00:01,000 --> 00:00:02,000\nHi", "srt"),
    ] {
        assert_eq!(subs::format_of(text.as_bytes()), kind, "{text}");
    }
}

#[test]
fn nothing_said_can_drive_a_terminal() {
    let s = text::printable("a\u{1b}[2J\u{9b}31m\u{7}\r\u{202E}b\tc\nd é 日本");
    assert_eq!(s, "a[2J31mb\tc\nd é 日本");
    assert_eq!(vet::harmless("\u{1b}[2J\n\u{202E}x"), "[U+001B][2J[U+000A][U+202E]x");
    assert_eq!(vet::harmless(&"é".repeat(500)).chars().count(), 81);
}

// ---------------------------------------------------------------- mutated replies

struct Rnd(u64);
impl Rnd {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn under(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn strange(r: &mut Rnd) -> Value {
    let hostile = HOSTILE[r.under(HOSTILE.len())];
    match r.under(16) {
        0 => Value::Null,
        1 => json!(-1),
        2 => json!(u64::MAX),
        3 => json!(1e308),
        4 => json!(true),
        5 => json!([]),
        6 => json!({}),
        7 => json!([[[[null]]]]),
        8 => json!("é".repeat(3)),
        9 => json!("x".repeat(200_000)),
        10 => json!("-2147483648"),
        11 => json!("NaN"),
        12 => json!("9999-99-99"),
        13 => json!({"a": {"name": hostile}}),
        _ => json!(hostile),
    }
}

/// Changes one thing somewhere.
fn mutate(v: &mut Value, r: &mut Rnd) {
    if r.under(5) == 0 {
        *v = strange(r);
        return;
    }
    match v {
        Value::Array(a) if !a.is_empty() => {
            let i = r.under(a.len());
            match r.under(6) {
                0 => drop(a.remove(i)),
                1 => {
                    let c = a[i].clone();
                    a.extend(std::iter::repeat_n(c, 50));
                }
                _ => mutate(&mut a[i], r),
            }
        }
        Value::Object(m) if !m.is_empty() => {
            let k = m.keys().nth(r.under(m.len())).unwrap().clone();
            if r.under(8) == 0 {
                m.remove(&k);
            } else {
                mutate(&mut m[&k], r);
            }
        }
        _ => *v = strange(r),
    }
}

/// What each service answers when all is well.
fn replies() -> Vec<(&'static str, Value)> {
    let ep = |id: u32, n: u32| json!({"id": id, "season": 1, "number": n, "name": format!("Part {n}"), "summary": "<p>x</p>", "airdate": "2020-01-02", "type": "regular", "image": {"original": "https://static.tvmaze.com/a.jpg"}});
    let show = json!({"id": 5, "name": "Show", "type": "Animation", "premiered": "2020-01-01", "summary": "<p>A &amp; b</p>", "genres": ["Drama"], "image": {"original": "https://static.tvmaze.com/s.jpg"}, "network": {"name": "N", "country": {"name": "Japan", "code": "JP"}}, "externals": {"imdb": "tt0000000", "thetvdb": 77}, "_embedded": {"cast": [{"person": {"name": "P"}, "character": {"name": "C"}, "voice": true}], "images": [{"type": "background", "resolutions": {"original": {"url": "https://static.tvmaze.com/b.jpg"}}}]}});
    let tmdb = json!({"id": 9, "name": "Show", "title": "Show", "original_name": "Show", "original_title": "Show", "first_air_date": "2020-01-01", "release_date": "2020-01-01", "overview": "o", "poster_path": "/p.jpg", "genre_ids": [16], "genres": [{"name": "Drama"}], "credits": {"cast": [{"name": "A", "character": "B"}], "crew": [{"name": "D", "job": "Director"}]}, "external_ids": {"imdb_id": "tt0000000", "tvdb_id": 77}, "seasons": [{"season_number": 1}], "release_dates": {"results": [{"iso_3166_1": "US", "release_dates": [{"certification": "PG"}]}]}, "content_ratings": {"results": [{"iso_3166_1": "US", "rating": "TV-14"}]}});
    let tvdb = json!({"id": 77, "tvdb_id": "77", "name": "Show", "year": "2020", "translations": {"eng": "Show"}, "overviews": {"eng": "o"}, "image_url": "https://artworks.thetvdb.com/x.jpg", "aliases": ["S"], "remote_ids": [{"id": "tt0000000", "sourceName": "IMDB"}], "genres": [{"name": "Drama"}], "artworks": [{"type": 3, "image": "https://artworks.thetvdb.com/b.jpg"}], "characters": [{"peopleType": "Actor", "personName": "P", "name": "C"}], "seasonTypes": [{"type": "official", "name": "Aired Order"}, {"type": "dvd", "name": "DVD"}], "contentRatings": [{"country": "usa", "name": "PG"}]});
    let claims = json!({"P577": [{"mainsnak": {"datavalue": {"value": {"time": "+2020-01-01T00:00:00Z"}}}}], "P1476": [{"mainsnak": {"datavalue": {"value": {"text": "Show"}}}}], "P57": [{"mainsnak": {"datavalue": {"value": {"id": "Q8"}}}}], "P345": [{"mainsnak": {"datavalue": {"value": "tt0000000"}}}]});
    let label = |t: &str| json!({"labels": {"en": {"value": t}}, "claims": claims, "sitelinks": {"enwiki": {"title": "Show"}}, "descriptions": {"en": {"value": "film"}}, "aliases": {"en": [{"value": "S"}]}});
    vec![
        ("/api.tvmaze.com/search", json!([{"show": show}])),
        (
            "/alternatelists/",
            json!([{"id": 1, "season": 1, "number": 2, "name": "Part 1", "_embedded": {"episodes": [{"id": 1}]}}]),
        ),
        (
            "/alternatelists",
            json!([{"id": 3, "dvd_release": true}, {"id": 4, "country_premiere": true, "url": "https://x/show-australia-country-premiere"}]),
        ),
        ("/episodes?specials", json!([ep(1, 1), ep(2, 2), ep(3, 3)])),
        ("/api.tvmaze.com/shows/", show.clone()),
        ("/api.themoviedb.org/3/search", json!({"results": [tmdb]})),
        (
            "/season/",
            json!({"episodes": [{"id": 1, "episode_number": 1, "name": "Part 1", "air_date": "2020-01-01", "still_path": "/s.jpg"}]}),
        ),
        ("/episode_groups", json!({"results": [{"id": "abc", "name": "US Order", "type": 3}]})),
        ("/episode_group/", json!({"groups": [{"order": 1, "episodes": [{"id": 1, "order": 0, "name": "Part 1"}]}]})),
        ("/api.themoviedb.org/3/", tmdb.clone()),
        ("/v4/login", json!({"data": {"token": "tok"}})),
        ("/v4/search", json!({"data": [tvdb]})),
        (
            "/episodes/",
            json!({"data": {"episodes": [{"id": 1, "seasonNumber": 1, "number": 1, "name": "Part 1", "aired": "2020-01-01", "image": "/banners/x.jpg"}]}, "links": {"next": null}}),
        ),
        ("/v4/", json!({"data": tvdb})),
        ("list=search", json!({"query": {"search": [{"title": "Q7"}, {"title": "Q8"}]}})),
        ("/www.wikidata.org/", json!({"entities": {"Q7": label("Show"), "Q8": label("Person")}})),
        ("/en.wikipedia.org/", json!({"extract": "A film."})),
        (
            "/musicbrainz.org/",
            json!({"recordings": [{"id": "0f1e2d3c-0000-4000-8000-000000000001", "title": "Show", "artist-credit": [{"name": "A", "joinphrase": " & "}, {"name": "B"}], "releases": [{"id": "0f1e2d3c-0000-4000-8000-000000000002", "title": "Al", "status": "Official", "date": "2020-01", "release-group": {"id": "0f1e2d3c-0000-4000-8000-000000000003", "primary-type": "Album"}, "media": [{"track": [{"number": "4"}]}]}], "tags": [{"count": 2, "name": "rock"}]}]}),
        ),
        (
            "/www.youtube.com/",
            json!({"title": "Show", "author_name": "Me", "thumbnail_url": "https://i.ytimg.com/vi/x/hq.jpg"}),
        ),
        (
            "/graphql.anilist.co",
            json!({"data": {"Page": {"media": [{"idMal": 999999999, "title": {"romaji": "Show", "english": "Show", "native": "Show"}}]}}}),
        ),
        (
            "/chaptersdb.com/api/v1/search",
            json!({"results": [{"id": "c1", "title": "Show", "type": "tv", "year": "2020"}, {"id": "c2", "title": "Show", "type": "movie", "year": "2020"}]}),
        ),
        (
            "/chaptersdb.com/api/v1/show/c1",
            json!({"id": "c1", "title": "Show", "type": "tv", "year": "2020", "episodes": [{"id": "e1", "title": "S01E01 Part 1"}]}),
        ),
        (
            "/chaptersdb.com/api/v1/show/c2",
            json!({"id": "c2", "title": "Show", "type": "movie", "year": "2020", "chapters": [{"entries": [{"time": "00:00:05.000", "name": "Two"}, {"time": "00:00:00.000", "name": "One"}], "note": "DVD", "upvotes": 1, "downvotes": 0}]}),
        ),
        (
            "/chaptersdb.com/api/v1/chapters/",
            json!({"chapters": [{"entries": [{"time": "00:00:05.000", "name": "Two"}, {"time": "00:00:00.000", "name": "One"}], "note": "DVD", "upvotes": 1, "downvotes": 0}]}),
        ),
        (
            "/chapterdb.net/",
            json!({"match": "exact", "chapters": [{"start_ms": 0, "end_ms": 5000, "name": "One", "kind": "chapter"}, {"start_ms": 5000, "name": "Two", "kind": "credits"}]}),
        ),
        ("/api.theintrodb.org/", json!({"intro": [{"start_ms": 1000, "end_ms": 9000, "confidence": 0.9}]})),
        (
            "/api.introdb.app/",
            json!({"intro": {"start_ms": 1000, "end_ms": 9000}, "outro": {"start_ms": "80000", "end_ms": 90000}}),
        ),
        (
            "/api.aniskip.com/",
            json!({"results": [{"episodeLength": 100.0, "skipType": "op", "interval": {"startTime": 1.0, "endTime": 20.0}}]}),
        ),
        (
            "/sponsor.ajay.app/",
            json!([{"category": "sponsor", "segment": [1.0, 5.0], "videoDuration": 100.0}, {"category": "chapter", "description": "X", "segment": [0.0, 5.0]}]),
        ),
        (
            "/thediscdb.com/",
            json!({"data": {"mediaItems": {"nodes": [{"title": "Show", "year": 2020, "releases": [{"title": "Disc", "discs": [{"titles": [{"duration": "0:01:40", "item": {"chapters": [{"index": 1, "title": "A"}, {"index": 2, "title": "B"}, {"index": 3, "title": "C"}]}}]}]}]}]}}}),
        ),
        (
            "/rest.opensubtitles.org/",
            json!([{"IDSubtitleFile": "1", "SubSumCD": "1", "SubLanguageID": "eng", "SubFormat": "srt", "SubDownloadLink": "https://dl.example.com/x", "SubDownloadsCnt": "7"}]),
        ),
        (
            "/api.opensubtitles.com/api/v1/subtitles",
            json!({"data": [{"attributes": {"language": "en", "release": "R", "download_count": 3, "files": [{"file_id": 5}]}}]}),
        ),
        ("/api.opensubtitles.com/api/v1/download", json!({"link": "https://dl.example.com/x"})),
        ("/api.gestdown.info/shows/", json!({"shows": [{"id": "s1", "name": "Show (2020)", "tmdbId": 9}]})),
        (
            "/api.gestdown.info/subtitles/get/",
            json!({"matchingSubtitles": [{"subtitleId": "g1", "version": "R", "completed": true, "downloadUri": "/subtitles/download/g1", "downloadCount": 4}]}),
        ),
        (
            "/api.subdl.com/",
            json!({"status": true, "subtitles": [{"release_name": "R", "language": "EN", "url": "/subtitle/1.zip", "hi": false, "releases": ["R", "S"]}]}),
        ),
        ("/api.subsource.net/api/v1/movies/", json!({"data": [{"movieId": 3, "title": "Show", "releaseYear": 2020}]})),
        (
            "/api.subsource.net/api/v1/subtitles",
            json!({"data": [{"subtitleId": 4, "language": "english", "releaseInfo": ["R"], "hearingImpaired": true}]}),
        ),
    ]
}

fn settings(with_keys: bool) -> Settings {
    let k = |s: &str| if with_keys { s.to_owned() } else { String::new() };
    Settings {
        tmdb_key: k("tmdbkey123"),
        tvdb_key: k("tvdbkey123"),
        chapterdb_key: k("chapterkey"),
        opensubtitles_key: k("subskey123"),
        subdl_key: k("subdlkey12"),
        subsource_key: k("subsrckey1"),
        ..Settings::default()
    }
}

/// Asks everyone about everything, and takes what comes through to names, doubts and details.
fn all_of_it(dir: &Path) -> (usize, usize) {
    let (mut titles, mut doubts) = (0, 0);
    let video = dir.join("Show.mkv");
    std::fs::write(&video, b"x").unwrap();
    let probe = json!({"format": {"duration": "100.0"}, "chapters": [{"start_time": "0"}, {"start_time": "30"}, {"start_time": "60"}]});
    for keys in [false, true] {
        let mut st = settings(keys);
        st.output = dir.join("out").to_string_lossy().into_owned();
        for kind in [Kind::Movie, Kind::Episode, Kind::Anime, Kind::Music, Kind::Creator] {
            let info = Info {
                kind,
                title: "Show".into(),
                year: Some(2020),
                season: Some(1),
                episodes: vec![1],
                artist: "A".into(),
                video_id: "abcdefghijk".into(),
                ids: [("tmdb".to_owned(), "9".to_owned()), ("imdb".to_owned(), "tt0000000".to_owned())].into(),
                ..Info::default()
            };
            for f in lookup::search(&st, &info).unwrap_or_default().iter().take(3) {
                titles += 1;
                let f = lookup::details(&st, f).unwrap_or_else(|_| f.clone());
                let orders = lookup::orders(&st, &f).unwrap_or_default();
                let d = vet::title(&f, &orders);
                assert!(d.iter().all(|d| d.value.chars().count() <= 800 && !d.value.chars().any(char::is_control)));
                doubts += d.len();
                let mut it = Item { path: video.clone(), read: info.clone(), ..Item::default() };
                job::take(&mut it, &f, &orders, &Numbering::default());
                if let Ok(p) = job::new_path(&it, &st) {
                    check_inside(&dir.join("out"), &p, &f.title);
                }
                let a = About {
                    info: &it.info,
                    found: Some(&f),
                    ep: it.ep.as_ref(),
                    names: None,
                    titles: None,
                    orders: &orders,
                };
                // Without the video no program is started to measure it.
                let _ = std::fs::remove_file(&video);
                metadata::write(&video, &a, Mode::Both, false);
                if let Ok(s) = std::fs::read_to_string(video.with_extension("nfo")) {
                    xml_is_whole(&s);
                }
                for e in ["nfo", "wittyinfo", "wittyaudio"] {
                    let _ = std::fs::remove_file(video.with_extension(e));
                }
            }
            std::fs::write(&video, vec![7; 140_000]).unwrap();
            let (sets, _) = chapters::online(&st, &video, &info, None, &probe);
            for s in &sets {
                doubts += vet::chapters(s, Some(100.0)).len();
                assert!(s.marks.iter().all(|m| m.start.is_finite() && m.start >= 0.0 && m.start < 101.0), "{s:?}");
            }
            if !sets.is_empty() && kind == Kind::Movie {
                let _ = chapters::save_witty(&video, &sets, true);
                chapters::ffmetadata(&sets[0].marks, 100.0);
            }
            for x in subs::search(&st, &video, &info, &["en".into()]).unwrap_or_default().iter().take(2) {
                assert_eq!(subs::path_for(&video, x).parent(), Some(dir));
                let _ = subs::download(&st, x);
            }
        }
    }
    (titles, doubts)
}

#[test]
fn mutated_replies_crash_nothing() {
    data_dir();
    let all = Arc::new(Mutex::new(replies()));
    let mine = all.clone();
    let garble = Arc::new(Mutex::new(0u64));
    let how = garble.clone();
    let (_g, _s) = serve(move |p| {
        let v = mine.lock().unwrap().iter().find(|(k, _)| p.contains(k)).map(|(_, v)| v.to_string());
        let mut b = v.unwrap_or_else(|| "1\n00:00:01,000 --> 00:00:02,000\nx\n".into()).into_bytes();
        // Now and then the answer breaks off or has wrong bytes in it.
        match *how.lock().unwrap() % 12 {
            1 => b.truncate(b.len() / 2),
            2 => {
                let i = b.len() / 3;
                b[i] = 0xFF;
            }
            _ => {}
        }
        ok(b)
    });
    let t = tempfile::tempdir().unwrap();
    let (titles, doubts) = all_of_it(t.path());
    assert!(titles >= 10 && doubts == 0, "well-formed answers: {titles} titles, {doubts} doubts");
    // Another seed gives other mutations: WMR_SEED=2 cargo test -p wmr-core --test security mutated
    let seed = std::env::var("WMR_SEED").ok().and_then(|s| s.parse::<u64>().ok()).unwrap_or(1) << 32;
    let start = Instant::now();
    let (mut rounds, mut doubts) = (0u64, 0);
    while rounds < 400 && start.elapsed() < Duration::from_secs(25) {
        rounds += 1;
        let mut r = Rnd((seed + rounds).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut new = replies();
        for (_, v) in &mut new {
            for _ in 0..1 + r.under(3) {
                mutate(v, &mut r);
            }
        }
        *all.lock().unwrap() = new;
        *garble.lock().unwrap() = rounds;
        net::forget();
        doubts += all_of_it(t.path()).1;
    }
    println!("{rounds} rounds, {doubts} doubts");
    assert!(rounds > 20 && doubts > 50, "{rounds} rounds, {doubts} doubts");
}

#[test]
fn mutated_files_crash_nothing() {
    let files: [(&str, &[u8]); 8] = [
        ("xml", b"<?xml version=\"1.0\"?><Chapters><EditionEntry><ChapterAtom><ChapterTimeStart>00:00:10.000</ChapterTimeStart><ChapterDisplay><ChapterString>Gate</ChapterString></ChapterDisplay></ChapterAtom></EditionEntry></Chapters>"),
        ("ffmeta", b";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=5000\ntitle=One\\=\n"),
        ("txt", b"CHAPTER01=00:00:00.000\nCHAPTER01NAME=Start\n0:00 Intro\n12:34 - The middle\n"),
        ("vtt", b"WEBVTT\n\n00:01.000 --> 00:05.000\nHello\n"),
        ("edl", b"10.0 20.0 3\n30 40 0\n"),
        ("json", br#"{"chapters":[{"start_time":0.0,"end_time":5.0,"title":"One"}]}"#),
        ("srt", b"\xEF\xBB\xBF1\r\n00:00:01,000 --> 00:00:02,000\r\nHi\r\n"),
        ("dat", b"game (\n\tname \"Game (USA)\"\n\tserial \"SLUS-1\"\n\trom ( name \"a.nes\" size 1 crc 01234567 )\n)\n"),
    ];
    let t = tempfile::tempdir().unwrap();
    let start = Instant::now();
    let mut r = Rnd(99);
    let mut n = 0;
    while n < 6000 && start.elapsed() < Duration::from_secs(12) {
        n += 1;
        let (ext, b) = files[n % files.len()];
        let mut b = b.to_vec();
        for _ in 0..1 + r.under(6) {
            let i = r.under(b.len());
            match r.under(4) {
                0 => b[i] = r.next() as u8,
                1 => drop(b.remove(i)),
                2 => b.insert(i, b"<>&;:=\0\xFF9-["[r.under(11)]),
                _ => {
                    let part = b[i..].to_vec();
                    b.extend(part);
                }
            }
            if b.is_empty() {
                b.push(0);
            }
        }
        let _ = chapters::parse(&b, ext).map(|m| {
            vet::chapters(&Set { marks: m.clone(), ..Set::default() }, Some(60.0));
            chapters::ffmetadata(&m, 60.0)
        });
        vet::subtitle("x", &b, Some(60.0));
        games::parse(&subs::to_utf8(&b));
        // The same bytes as a song, a disc and a zip.
        if n % 20 == 0 {
            for (ext, head) in [
                ("mp3", &b"ID3\x04\0\0\0\0\x0f\x7f"[..]),
                ("flac", b"fLaC\0\0\0\x22"),
                ("iso", b""),
                ("zip", b"PK\x03\x04"),
            ] {
                let p = t.path().join(format!("a.{ext}"));
                std::fs::write(&p, [head, &b.repeat(400)].concat()).unwrap();
                probe::tags(&p);
                probe::audio_seconds(&p);
                probe::disc_image(&p);
                probe::zip_single(&p);
            }
        }
    }
    assert!(n > 500, "only {n}");
}

// ---------------------------------------------------------------- doubts

fn show(title: &str) -> Found {
    Found { source: Source::TvMaze, id: "5".into(), kind: Kind::Episode, title: title.into(), ..Found::default() }
}

#[test]
fn odd_titles_raise_no_doubt() {
    let odd = [
        "Ni9ht",
        "$4.75",
        "<lantern/>",
        ".drift//TIDE",
        "Moss/low tide",
        "B*R*I*G",
        "...And the Kettle Sang",
        "1743",
        "3/14",
        "Q/R/S",
        "Inn/Out",
        "AB/CD: Let the Kettle Sing",
        "?",
        "???",
        "What's Cooking, Fern?",
        "*kettle not included",
        "I <3 Kelp",
        "Kelp <3",
        "[DOT]²",
        "(61) Nights of Fog",
        "drip, drip... SPLASH!",
        "Moss & Fern",
        "QR&S; or Not",
        "R&B",
        "B.R.I.G.",
        "Mr. Kettle",
        "7%",
        "100% Fern",
        "#Adrift",
        "@Paper Room",
        "+4",
        "-41-",
        "_",
        "§",
        "‽",
        "6½",
        "ROB·N",
        "Orélie",
        "NÃO",
        "SÃO PAULO",
        "Âge de sel",
        "A MANHÃ",
        "«Âme» et «Ã»",
        "Kéramon",
        "Ðuro",
        "Ñandú",
        "Đường đua",
        "Tiếng Việt: Ầ Ẫ Ậ",
        "Çınarlı Köprü",
        "Łódź",
        "Þoka",
        "Ο φάρος",
        "Ветка",
        "Ёжик на крыше",
        "ЌЋЏ",
        "מגדלור",
        "\u{200F}מגדלור קטן",
        "باب المنارة",
        "می\u{200C}خواهم",
        "क्\u{200D}ष",
        "ไทย",
        "தமிழ்",
        "ខ្មែរ",
        "風の町の灯台",
        "霧の郵便局",
        "錆羅針 第二の航海",
        "등대지기의 종",
        "灯塔公寓",
        "👨\u{200D}👩\u{200D}👧",
        "🏴\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}",
        "47",
        "2417: A Lantern Voyage",
        "14.02.71",
        "Re:TIDE -Starting Over in Another Harbor-",
        "Brick;Lane",
        "Q-Up!",
        "Moon×moor",
        "Ka-Zu-Mo! 7R's",
        "=LAMP",
        "C:",
        "Con",
        "Aux",
        "Null",
        "NULL",
        "undefined",
        "Script",
        "The Semicolon",
        "On Error",
        "Data",
        "Dusk of the Eve of the Dawn of the Niece of the Baker of the Return of the Regret of the Whisper of the Arrival of the Mild, Damp, Kettle, Moss Growing, Lakebound, Alphabetized Paper Boats Part 2",
        "Is It Rude to Ask for Directions in a Lighthouse? On the Side: Brass Oratorio",
    ];
    for t in odd.iter() {
        let mut f = show(t);
        f.original_title = (*t).into();
        let ep = Ep { id: "1".into(), season: 1, number: 1, title: (*t).into(), ..Ep::default() };
        let o = Order { key: lookup::AIRED.into(), label: (*t).into(), eps: vec![ep], ..Order::default() };
        assert_eq!(vet::title(&f, &[o]), [], "{t}");
    }
    // Videos are about web pages, too.
    for t in
        ["The <div> tag explained", "What <script> does", "HTML <img> & <a> in 5 minutes", "JavaScript: a First Look"]
    {
        let f = Found {
            source: Source::YouTube,
            id: "a-b_c123456".into(),
            kind: Kind::Creator,
            title: t.into(),
            ..Found::default()
        };
        assert_eq!(vet::title(&f, &[]), [], "{t}");
    }
}

#[test]
fn odd_shows_raise_no_doubt() {
    let ep = |id: usize, s: u32, n: u32| Ep { id: id.to_string(), season: s, number: n, ..Ep::default() };
    // Season 0, an episode 0, gaps, years as seasons and more than a thousand episodes.
    let mut eps = vec![ep(1, 0, 1), ep(2, 0, 2), ep(3, 1, 0), ep(4, 1, 1), ep(5, 1, 7), ep(6, 5, 3), ep(7, 2024, 1)];
    eps.extend((0..1200).map(|i| ep(100 + i, 21, 1 + i as u32)));
    eps.push(ep(5000, 3, 18_262));
    // On a disc two stories share a number.
    let dvd = vec![ep(4, 1, 1), ep(5, 1, 1), ep(6, 1, 2), ep(8, 1, 3), ep(9, 1, 4), ep(10, 1, 5)];
    let o = [
        Order { key: lookup::AIRED.into(), eps, ..Order::default() },
        Order { key: "tvdb-dvd".into(), eps: dvd, ..Order::default() },
    ];
    let mut f = show("Tin Compass");
    f.year = Some(1999);
    for d in ["", "1999", "1999-10", "1999-10-20", "1999-??-??"] {
        f.released = d.into();
        assert_eq!(vet::title(&f, &o), [], "{d}");
    }
    f.poster = "https://static.tvmaze.com/uploads/a.jpg".into();
    f.ids =
        [("imdb", "tt0000000"), ("tvdb", "999999999"), ("anidb", "anything")].map(|(k, v)| (k.into(), v.into())).into();
    assert_eq!(vet::title(&f, &o), []);
    let film = Found {
        source: Source::Wikidata,
        id: "Q1".into(),
        kind: Kind::Movie,
        title: "The First Lantern".into(),
        year: Some(1888),
        ..Found::default()
    };
    assert_eq!(vet::title(&film, &[]), []);
}

#[test]
fn malformed_data_raises_doubts() {
    let has = |d: Vec<vet::Doubt>, w: &str, about: &str| {
        assert!(d.iter().any(|d| d.what.contains(w)), "{about:?}: no “{w}” in {d:?}");
        assert!(d.iter().all(|d| !d.source.is_empty() && !d.value.chars().any(char::is_control)));
    };
    for (t, w) in [
        ("", "no title"),
        ("   ", "no title"),
        ("a\u{0}b", "control"),
        ("a\nb", "control"),
        ("\u{1b}[2J", "control"),
        ("gpj.\u{202E}exe", "invisible"),
        ("a\u{200B}b", "invisible"),
        ("KÃ©ramon", "garbled"),
        ("donâ€™t", "garbled"),
        ("K\u{FFFD}ramon", "garbled"),
        ("Ð’ÐµÑ‚ÐºÐ°", "garbled"),
        ("é¢¨ã®ç”ºã®", "garbled"),
        ("?????? ???", "garbled"),
        ("<b>Show</b>", "web page code"),
        ("Show<br/>", "web page code"),
        ("<script>alert(1)</script>", "web page code"),
        ("<img src=x onerror=alert(1)>", "web page code"),
        ("Moss &amp; Fern", "web page signs"),
        ("It&#39;s", "web page signs"),
        ("../../etc/passwd", "place on a disk"),
        ("C:\\Windows\\x", "place on a disk"),
        ("/etc/passwd", "place on a disk"),
        ("Z\u{300}\u{301}\u{302}\u{303}\u{304}\u{305}", "piled-up"),
    ] {
        has(vet::title(&show(t), &[]), w, t);
    }
    has(vet::title(&show(&"x".repeat(5000)), &[]), "too long", "long");
    let with = |f: fn(&mut Found)| {
        let mut x = show("Show");
        f(&mut x);
        vet::title(&x, &[])
    };
    has(with(|f| f.year = Some(3)), "year", "3");
    has(with(|f| f.year = Some(9999)), "year", "9999");
    has(with(|f| f.released = "2020-02-31".into()), "date", "31 February");
    has(with(|f| f.released = "0000-00-00".into()), "date", "zeros");
    has(with(|f| f.id = "../1".into()), "id", "id");
    has(with(|f| drop(f.ids.insert("imdb".into(), "https://x".into()))), "imdb id", "imdb");
    has(with(|f| f.poster = "http://a.com/x.jpg".into()), "poster", "http");
    has(with(|f| f.poster = "https://192.168.0.1/x.jpg".into()), "poster", "local");
    has(with(|f| f.kind = Kind::Movie), "another kind", "kind");
    has(with(|f| f.kind = Kind::Music), "another kind", "kind");

    let ep = |id: &str, s: u32, n: u32| Ep { id: id.into(), season: s, number: n, ..Ep::default() };
    let of = |eps: Vec<Ep>| vet::title(&show("Show"), &[Order { key: lookup::AIRED.into(), eps, ..Order::default() }]);
    has(of(vec![ep("1", 1, 1), ep("2", 1, 1)]), "same number", "twice");
    has(of(vec![ep("1", 1, 0), ep("2", 1, 0)]), "no number", "none");
    has(of(vec![ep("1", 1, 4_000_000)]), "far too large", "large");
    has(of(vec![ep("1", 1, u32::MAX)]), "isn't a number", "negative");
    has(of(vec![ep("1", 1, 1), ep("1", 1, 2)]), "same id", "id");

    let m = |s: f64, e: Option<f64>, t: &str| Mark { start: s, end: e, title: t.into(), ..Mark::default() };
    let set = |marks: Vec<Mark>| vet::chapters(&Set { source: "X".into(), marks, ..Set::default() }, Some(100.0));
    assert_eq!(set(vec![m(0.0, Some(50.0), "A"), m(50.0, Some(100.4), "Part <3")]), []);
    has(set(vec![m(50.0, None, ""), m(0.0, None, "")]), "in order", "order");
    has(set(vec![m(-1.0, None, "")]), "before the video", "negative");
    has(set(vec![m(500.0, None, "")]), "after the video", "late");
    has(set(vec![m(5.0, Some(2.0), "")]), "before it starts", "backwards");
    has(set(vec![m(f64::NAN, None, "")]), "isn't a number", "nan");
    has(set(vec![m(1.0, None, "KÃ©ramon")]), "garbled", "name");

    let sub = |s: &str| vet::subtitle("OpenSubtitles", s.as_bytes(), Some(100.0));
    assert_eq!(sub("1\r\n00:00:01,000 --> 00:00:02,000\r\n<i>Olá, não</i> <font color=\"#ff0000\">x</font>\r\n"), []);
    assert_eq!(
        sub(
            "[Events]\nDialogue: 0,0:01:00.00,0:01:02.00,D,,0,0,0,,b\nDialogue: 0,0:00:01.00,0:00:02.00,D,,0,0,0,,{\\i1}a\n"
        ),
        []
    );
    assert_eq!(sub("WEBVTT\n\n00:01.000 --> 00:02.000\nHi\n"), []);
    has(sub("nothing"), "no timed", "none");
    has(sub("MZ\u{0}\u{0}"), "program", "exe");
    has(sub("1\n01:00:00,000 --> 01:00:02,000\nx\n"), "long after", "other video");
    has(sub("1\n00:00:01,000 --> 00:00:02,000\n<script src=x></script>\n"), "web page", "script");
    has(sub("1\n00:00:01,000 --> 00:00:02,000\nKÃ©ramon\n"), "garbled", "encoding");
}

#[test]
fn odd_answers_are_told_or_refused() {
    let (_g, _s) = serve(|p| {
        ok(match p {
            p if p.contains("/search/shows?q=Object") => {
                json!([{"show": {"id": 5, "name": {"evil": 1}, "premiered": 7}}])
            }
            p if p.contains("/search/shows?q=Page") => json!({"error": "moved"}),
            p if p.contains("/search/shows?q=Path") => json!([{"show": {"id": "../../x?y=", "name": "Path"}}]),
            p if p.contains("/search/shows") => {
                json!([{"show": {"id": 5, "name": "Other", "premiered": "2020-01-01"}}])
            }
            p if p.contains("/episodes") => {
                json!([{"id": 1, "season": 1, "number": -4, "name": "x", "type": "regular"}])
            }
            p if p.contains("/shows/5") => json!({"id": 6, "name": "Another"}),
            _ => json!([]),
        }
        .to_string())
    });
    let st = Settings::default();
    let ask = |t: &str| lookup::search(&st, &Info { kind: Kind::Episode, title: t.into(), ..Info::default() });
    let said = |f: &Found, o: &[Order]| vet::title(f, o).into_iter().map(|d| d.what).collect::<Vec<_>>().join("\n");
    let f = ask("Object").unwrap().remove(0);
    assert!(said(&f, &[]).contains("something else where the “name”"), "{}", said(&f, &[]));
    assert!(ask("Page").unwrap_err().contains("something else than a list"));
    let f = ask("Path").unwrap().remove(0);
    assert!(lookup::details(&st, &f).is_err() && lookup::orders(&st, &f).is_err());
    let f = lookup::details(&st, &ask("Other").unwrap()[0]).unwrap();
    let o = lookup::orders(&st, &f).unwrap();
    let s = said(&f, &o);
    assert!(s.contains("another title") && s.contains("isn't a number"), "{s}");
}

// ---------------------------------------------------------------- characters a person wants to keep

fn item(at: &Path, title: &str) -> Item {
    Item {
        path: at.into(),
        info: Info { kind: Kind::Movie, title: title.into(), year: Some(2020), ..Info::default() },
        ..Item::default()
    }
}

#[test]
fn a_windows_share_gets_no_odd_characters() {
    let mut it = item(Path::new("smb://nas/v/f.mkv"), "A\\..\\..\\x: b?");
    it.chars = Some(Chars::new(Way::Keep));
    assert!(job::new_path(&it, &Settings::default()).is_err());
}

#[test]
fn own_replacements_bring_nothing_back() {
    let owns = [
        "..",
        "../",
        "..\\",
        ".",
        " ",
        "\u{202e}",
        "\0",
        "\n",
        "{title}",
        "/",
        "CON",
        "%2e%2e%2f",
        "~",
        "$HOME",
        "-",
        ":",
    ];
    let titles = [":", "::", ":?", "?.", ". : .", "CON:", ":CON", "CON?.x", "a:b", ": : :", "-:", "NUL ?", "COM1:x"];
    let t = tempfile::tempdir().unwrap();
    for own in owns {
        for title in titles {
            for way in [Way::Plain, Way::LookAlike] {
                let mut it = item(&t.path().join("f.mkv"), title);
                let mut c = Chars::new(way);
                c.own = ODD.map(|c| (c, own.to_owned())).into();
                it.chars = Some(c);
                if let Ok(p) = job::new_path(&it, &Settings::default()) {
                    check_inside(t.path(), &p, &format!("{own:?} {title:?}"));
                    assert!(!chars::has_odd(p.file_name().unwrap().to_str().unwrap()), "{own:?} {title:?} {p:?}");
                }
            }
        }
    }
}

// ---------------------------------------------------------------- what a stranger's media file holds

fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
    [id, &(body.len() as u64 | 1 << 56).to_be_bytes(), body].concat()
}

/// A Matroska file with one subtitle, packed, and attachments.
fn made_up(packed: &[u8], blocks: usize, files: &[(&str, &[u8])]) -> Vec<u8> {
    let head = [el(&[0x42, 0x82], b"matroska"), el(&[0x42, 0x87], &[4]), el(&[0x42, 0x85], &[2])].concat();
    let packing = el(&[0x6D, 0x80], &el(&[0x62, 0x40], &el(&[0x50, 0x34], &el(&[0x42, 0x54], &[0]))));
    let track =
        [el(&[0xD7], &[1]), el(&[0x73, 0xC5], &[1]), el(&[0x83], &[17]), el(&[0x86], b"S_TEXT/UTF8"), packing].concat();
    let files: Vec<u8> = files
        .iter()
        .enumerate()
        .flat_map(|(i, (n, b))| {
            let f = [
                el(&[0x46, 0x6E], n.as_bytes()),
                el(&[0x46, 0x60], b"application/octet-stream"),
                el(&[0x46, 0x5C], b),
                el(&[0x46, 0xAE], &[i as u8 + 1]),
            ];
            el(&[0x61, 0xA7], &f.concat())
        })
        .collect();
    let mut body = [
        el(&[0x15, 0x49, 0xA9, 0x66], &el(&[0x2A, 0xD7, 0xB1], &[0x0F, 0x42, 0x40])),
        el(&[0x16, 0x54, 0xAE, 0x6B], &el(&[0xAE], &track)),
        el(&[0x19, 0x41, 0xA4, 0x69], &files),
    ]
    .concat();
    for i in 0..blocks {
        let block = el(&[0xA0], &[el(&[0xA1], &[&[0x81, 0, 0, 0][..], packed].concat()), el(&[0x9B], &[1])].concat());
        body.extend(el(&[0x1F, 0x43, 0xB6, 0x75], &[el(&[0xE7], &(i as u32 * 10).to_be_bytes()), block].concat()));
    }
    [el(&[0x1A, 0x45, 0xDF, 0xA3], &head), el(&[0x18, 0x53, 0x80, 0x67], &body)].concat()
}

fn zlib(b: &[u8]) -> Vec<u8> {
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    z.write_all(b).unwrap();
    z.finish().unwrap()
}

#[test]
fn attachments_stay_in_their_folder() {
    if tools::find("ffmpeg").is_none() {
        return;
    }
    let t = tempfile::tempdir().unwrap();
    // A folder with a pattern in its name, too.
    let dir = t.path().join("100%d");
    std::fs::create_dir(&dir).unwrap();
    let long = format!("{}.ttf", "n".repeat(400));
    let names = [
        "../../up.txt",
        "/etc/abs.txt",
        "C:\\Windows\\w.txt",
        "..",
        ".",
        "",
        ".hidden",
        "CON",
        "nul.txt",
        "COM1.x",
        "a:b.txt",
        "same.txt",
        "SAME.txt",
        "same.txt",
        "\u{202e}gpj.exe",
        "x\u{1b}[2J\n.txt",
        "end. . ",
        &long,
        "desktop.ini",
        "autorun.inf",
        "-y",
        "é.txt",
        "e\u{301}.txt",
    ];
    let files: Vec<(&str, &[u8])> = names.iter().map(|n| (*n, &b"data"[..])).collect();
    let film = dir.join("film.mkv");
    std::fs::write(&film, made_up(&zlib(b"hello"), 1, &files)).unwrap();
    let parts = extract::look(&film).unwrap();
    assert_eq!(parts.iter().filter(|p| matches!(p.what, What::Font | What::Attachment)).count(), names.len());
    let took = extract::take(&film, &parts, &AtomicBool::new(false)).unwrap();
    assert!(took.failed.len() <= 1, "{:?}", took.failed);
    for p in &took.made {
        check_inside(&dir, p, "attachment");
        let n = p.file_name().unwrap().to_str().unwrap();
        assert!(!chars::has_odd(n) && !matches!(n, "desktop.ini" | "autorun.inf"), "{n}");
        assert!(p.is_file());
    }
    assert!(took.made.iter().any(|p| p.to_str().unwrap().ends_with(".ttf")), "a long name keeps its ending");
    let all = |d: &Path| std::fs::read_dir(d).unwrap().count();
    assert_eq!((all(t.path()), all(&dir)), (1, 4), "film, subtitle, fonts, attachments");
}

#[cfg(unix)]
#[test]
fn a_planted_folder_link_gets_no_attachments() {
    if tools::find("ffmpeg").is_none() {
        return;
    }
    let t = tempfile::tempdir().unwrap();
    let (dir, far) = (t.path().join("film"), t.path().join("LaunchAgents"));
    std::fs::create_dir(&dir).unwrap();
    std::fs::create_dir(&far).unwrap();
    std::os::unix::fs::symlink(&far, dir.join("a - attachments")).unwrap();
    std::fs::write(dir.join("a.mkv"), made_up(&zlib(b"hello"), 1, &[("evil.plist", b"evil")])).unwrap();
    let parts = extract::look(&dir.join("a.mkv")).unwrap();
    let took = extract::take(&dir.join("a.mkv"), &parts, &AtomicBool::new(false));
    assert_eq!(std::fs::read_dir(&far).unwrap().count(), 0, "{took:?}");
}

#[test]
fn a_packed_track_does_not_fill_the_disk() {
    if tools::find("ffmpeg").is_none() {
        return;
    }
    let t = tempfile::tempdir().unwrap();
    let film = t.path().join("a.mkv");
    std::fs::write(&film, made_up(&zlib(&vec![b'a'; 9_000_000]), 60, &[])).unwrap();
    let size = std::fs::metadata(&film).unwrap().len();
    let parts = extract::look(&film).unwrap();
    let start = Instant::now();
    let r = extract::take(&film, &parts, &AtomicBool::new(false));
    let made: u64 =
        std::fs::read_dir(t.path()).unwrap().flatten().map(|e| e.metadata().unwrap().len()).sum::<u64>() - size;
    assert!(r.is_err() && made == 0, "{size} bytes became {made} in {:?}: {r:?}", start.elapsed());
}

#[test]
fn a_name_without_an_ending_is_no_folder() {
    let f = |p: &str| {
        let _ = wmr_core::near::Fetched::new(Path::new(p), &AtomicBool::new(false), &mut |_| {});
    };
    f("smb://127.0.0.1:1/v1.0/film");
    f("smb://127.0.0.1:1/v1.0/..x/film.a/b");
}

#[test]
fn names_from_a_strangers_file() {
    let t = tempfile::tempdir().unwrap();
    let film = t.path().join("Film (2020).mkv");
    std::fs::write(&film, b"x").unwrap();
    let evil = ["../../x", "a\u{202e}b", "a\u{2028}b", "<script>x</script>", "C:\\Windows\\x"];
    let others: Vec<Value> = evil
        .iter()
        .map(|e| json!({"title": e, "language": e, "note": e}))
        .chain((0..5000).map(|i| json!({"title": format!("Name {i}")})))
        .collect();
    let services: Vec<Value> = evil
        .iter()
        .enumerate()
        .map(|(i, e)| json!({"source": format!("{e}{i}"), "id": e.repeat(2_000), "title": "Fine", "original": e}))
        .collect();
    let translations: serde_json::Map<String, Value> = evil
        .iter()
        .map(|e| (e.to_string(), json!({"details": {"title": "T"}})))
        .chain([("de".into(), json!({"details": {"title": "Gut", "overview": "a\u{202e}b"}}))])
        .collect();
    let it = item(&film, "Film");
    let about = About { info: &it.info, found: None, ep: None, names: None, titles: None, orders: &[] };
    let _ = metadata::write(&film, &about, Mode::Witty, false);
    let own = t.path().join("Film (2020).wittyinfo");
    let mut p = witty_format::Package::load(&std::fs::read(&own).unwrap()).unwrap();
    p.doc.manifest.insert("translations".into(), translations.into());
    let more = json!({"wittymediarenamer.names": {"edited": true, "others": others, "services": services}});
    p.doc.manifest.insert("extensions".into(), more);
    std::fs::write(&own, p.to_bytes().unwrap()).unwrap();
    let n = metadata::names_there(&film, &it.info);
    let n = n.0.expect("the file can be read");
    assert!(n.titles.len() == 1 && n.others.len() <= 150 && n.services.len() <= 150);
    assert!(n.services.iter().all(|x| x.id.len() <= 1000));
    // Whichever name is chosen, it is a file's name and nothing more.
    for title in n.titles.iter().map(|t| &t.text).chain(n.others.iter().map(|o| &o.title)).take(300) {
        let p = job::new_path(&item(&film, title), &Settings::default()).unwrap();
        check_inside(t.path(), &p, title);
    }
}
