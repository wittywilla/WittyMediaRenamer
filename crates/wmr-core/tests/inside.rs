//! Subtitles go into the `.wittyinfo`, so that few other files lie beside a video.
use wmr_core::metadata::{self, About, Mode};
use wmr_core::model::{Info, Kind};
use wmr_core::subs::{Kept, Sub, have, keep};

const SRT: &[u8] = b"1\n00:00:01,000 --> 00:00:02,000\nHello\n";

#[allow(clippy::field_reassign_with_default)]
fn sub(language: &str, format: &str) -> Sub {
    let mut s = Sub::default();
    s.language = language.into();
    s.format = format.into();
    s
}

#[test]
fn inside_or_beside_as_chosen() {
    let t = tempfile::tempdir().unwrap();
    let there = || {
        let mut v: Vec<_> =
            std::fs::read_dir(t.path()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    };
    let video = t.path().join("Rain (2001).mkv");
    std::fs::write(&video, vec![7; 200_000]).unwrap();
    assert_eq!(keep(&video, &sub("en", "srt"), SRT, Mode::Witty), Ok(Kept::Inside));
    let mut forced = sub("es", "srt");
    forced.forced = true;
    assert_eq!(keep(&video, &forced, SRT, Mode::Witty), Ok(Kept::Inside));
    assert_eq!(there(), ["Rain (2001).mkv", "Rain (2001).wittyinfo"]);
    assert_eq!(have(&video), ["en", "es"]);
    // One of the same kind is never replaced.
    assert!(keep(&video, &sub("en", "srt"), b"other", Mode::Witty).is_err());

    // The details that are written afterwards leave them in.
    let info = Info { kind: Kind::Movie, title: "Rain".into(), year: Some(2001), ..Info::default() };
    let a = About { info: &info, found: None, ep: None, names: None, titles: None, orders: &[] };
    assert!(metadata::write(&video, &a, Mode::Witty, false).problems.is_empty());
    let b = std::fs::read(video.with_extension("wittyinfo")).unwrap();
    let p = witty_format::Package::load(&b).unwrap();
    assert_eq!(p.files.get("subtitles/en.srt").map(|b| b.to_vec()), Some(SRT.to_vec()));
    assert_eq!(p.doc.get("/subtitles/1/kind").unwrap(), "forced");
    assert_eq!(p.doc.get("/details/title").unwrap(), "Rain");

    // For other servers it has to lie beside the video.
    assert_eq!(keep(&video, &sub("de", "srt"), SRT, Mode::Standard), Ok(Kept::Beside));
    assert_eq!(keep(&video, &sub("fr", "srt"), SRT, Mode::Both), Ok(Kept::Both));
    // The format has no place for this one.
    assert_eq!(keep(&video, &sub("it", "sub"), b"{1}{50}Ciao\n{60}{90}Rain\n", Mode::Witty), Ok(Kept::Beside));
    assert_eq!(there().len(), 5);
    assert_eq!(have(&video), ["de", "en", "es", "fr", "it"]);
}
