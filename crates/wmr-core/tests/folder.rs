//! Files around videos go into the `.wittyinfo` and come out of it again, whole.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use wmr_core::folder::{Go, Owner, State, What, carry_out, scan};

fn png(shade: u8) -> Vec<u8> {
    let mut b = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(8, 12, image::Rgb([shade, 40, 90])).write_to(&mut b, image::ImageFormat::Png).unwrap();
    b.into_inner()
}

const SRT: &str = "1\n00:00:01,000 --> 00:00:02,000\nHello\n";
const NFO: &str = "<movie>\n  <title>Rain &amp; Fog</title>\n  <year>2001</year>\n  <plot>It rains.</plot>\n</movie>\n";

fn go(d: &Path) -> Vec<Owner> {
    scan(d, |_| true).unwrap()
}

fn states(o: &Owner) -> Vec<(String, State)> {
    o.things.iter().map(|t| (t.what.label(), t.state)).collect()
}

#[test]
fn packed_unpacked_and_compared() {
    let t = tempfile::tempdir().unwrap();
    let film = t.path().join("Rain (2001)");
    let show = t.path().join("Harbor");
    std::fs::create_dir_all(show.join("Season 01")).unwrap();
    std::fs::create_dir_all(&film).unwrap();
    let put = |p: PathBuf, b: &[u8]| std::fs::write(p, b).unwrap();
    let video = vec![7; 200_000];
    put(film.join("Rain (2001).mkv"), &video);
    put(film.join("Rain (2001).en.srt"), SRT.as_bytes());
    put(film.join("Rain (2001).ja.forced.srt"), SRT.replace("Hello", "こんにちは").as_bytes());
    put(film.join("Rain (2001).nfo"), NFO.as_bytes());
    put(film.join("poster.png"), &png(1));
    put(film.join("Rain (2001)-fanart.png"), &png(2));
    put(film.join("notes.txt"), b"mine");
    put(show.join("tvshow.nfo"), b"<tvshow><title>Harbor</title></tvshow>");
    put(show.join("poster.png"), &png(3));
    put(show.join("Season 01/Harbor S01E01.mkv"), &video);
    put(show.join("Season 01/Harbor S01E01-thumb.png"), &png(4));

    let all = go(t.path());
    assert_eq!(all.iter().map(Owner::name).collect::<Vec<_>>(), ["Harbor", "Harbor S01E01.mkv", "Rain (2001).mkv"]);
    assert!(all.iter().flat_map(|o| &o.things).all(|t| t.state == State::Loose));
    assert_eq!(all[2].things.len(), 5, "{:?}", states(&all[2]));

    // All in, and the files go into the bin only after they were read back.
    let binned = RefCell::new(Vec::new());
    let bin = |p: &Path| {
        binned.borrow_mut().push(p.to_path_buf());
        std::fs::remove_file(p).map_err(|e| e.to_string())
    };
    for o in &all {
        let (n, bad) = carry_out(o, &vec![Go::Pack; o.things.len()], true, &bin);
        assert_eq!((n, bad), (o.things.len(), Vec::new()));
    }
    assert_eq!(binned.borrow().len(), 8);
    let mut left: Vec<String> = std::fs::read_dir(&film).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    left.sort();
    assert_eq!(left, ["Rain (2001).mkv", "Rain (2001).wittyinfo", "notes.txt"]);
    let p = witty_format::Package::load(&std::fs::read(film.join("Rain (2001).wittyinfo")).unwrap()).unwrap();
    assert_eq!(p.doc.get("/details/title").unwrap(), "Rain & Fog");
    assert!(p.doc.report.problems.is_empty(), "{:?}", p.doc.report.problems);

    // Out again: the same bytes, under names other servers know.
    let all = go(t.path());
    assert!(all.iter().flat_map(|o| &o.things).all(|t| t.state == State::Inside));
    for o in &all {
        assert_eq!(carry_out(o, &vec![Go::Unpack; o.things.len()], false, &bin).1, Vec::<String>::new());
    }
    assert_eq!(std::fs::read(film.join("Rain (2001)-poster.png")).unwrap(), png(1));
    assert_eq!(std::fs::read_to_string(film.join("Rain (2001).nfo")).unwrap(), NFO);
    assert_eq!(std::fs::read(show.join("Season 01/Harbor S01E01-thumb.png")).unwrap(), png(4));
    assert!(go(t.path()).iter().flat_map(|o| &o.things).all(|t| t.state == State::Same));

    // One changed, one new, one gone from the folder. Gone isn't deleted.
    put(film.join("Rain (2001).en.srt"), SRT.replace("Hello", "Good day").as_bytes());
    put(film.join("Rain (2001).de.srt"), SRT.as_bytes());
    std::fs::remove_file(film.join("Rain (2001)-fanart.png")).unwrap();
    let o = go(&film).remove(0);
    let of = |w: &str| o.things.iter().find(|t| matches!(&t.what, What::Subtitle(s) if s == w)).unwrap().state;
    assert_eq!((of("en.srt"), of("de.srt"), of("ja.forced.srt")), (State::Differs, State::Loose, State::Same));
    assert_eq!(o.things.iter().find(|t| t.what == What::Picture("backdrop", 1)).unwrap().state, State::Inside);
    let news: Vec<Go> = o.things.iter().map(|t| if matches!(t.state, State::Differs | State::Loose) { Go::Pack } else { Go::Leave }).collect();
    assert_eq!(carry_out(&o, &news, false, &bin), (2, Vec::new()));
    let o = go(&film).remove(0);
    assert!(o.things.iter().all(|t| t.state == State::Same || t.what == What::Picture("backdrop", 1)), "{:?}", states(&o));

    // The other way a changed file is replaced, and the old one is in the bin.
    put(film.join("Rain (2001).en.srt"), b"mine again");
    let o = go(&film).remove(0);
    let back: Vec<Go> = o.things.iter().map(|t| if t.state == State::Differs { Go::Unpack } else { Go::Leave }).collect();
    let before = binned.borrow().len();
    assert_eq!(carry_out(&o, &back, false, &bin), (1, Vec::new()));
    assert_eq!(binned.borrow().len(), before + 1);
    assert!(std::fs::read_to_string(film.join("Rain (2001).en.srt")).unwrap().contains("Good day"));
}

#[test]
fn a_damaged_file_is_left_alone() {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("Rain.mkv"), b"x").unwrap();
    std::fs::write(t.path().join("Rain.wittyinfo"), b"PK\x03\x04 broken").unwrap();
    std::fs::write(t.path().join("Rain.en.srt"), SRT).unwrap();
    let o = go(t.path()).remove(0);
    assert!(o.problem.is_some() && o.things.is_empty());
    assert_eq!(std::fs::read(t.path().join("Rain.wittyinfo")).unwrap(), b"PK\x03\x04 broken");
}
