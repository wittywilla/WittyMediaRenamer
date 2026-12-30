//! Which flow a file gets, in which words, and what a stranger's flow can't do.
use std::path::PathBuf;

use serde_json::json;
use wmr_flow::decide::{Shelf, decide};
use wmr_flow::facts::{Facts, Hdr, Kind, Track, Video, from_probe};
use wmr_flow::flow::{self, Do, Tool, When, Wrap};
use wmr_flow::health::Depth;
use wmr_flow::recipe::{Hands, How};
use wmr_flow::{Flow, Keep};

const NOW: i64 = 1_800_000_000;

fn shelf() -> Shelf {
    Shelf { now: NOW, ..Shelf::new(Default::default()) }
}

fn film(codec: &str, mbit: f64) -> Facts {
    let track = |index, language: &str, channels| Track {
        index,
        codec: "ac3".into(),
        language: language.into(),
        channels,
        kbps: 448.0,
        ..Track::default()
    };
    Facts {
        path: "/media/Films/Kids/Lantern Hill (2031).mkv".into(),
        size: (mbit * 1e6 / 8.0 * 6000.0) as u64,
        modified: NOW - 40 * 86_400,
        kind: Kind::Video,
        container: "mkv".into(),
        seconds: 6000.0,
        video: Some(Video {
            codec: codec.into(),
            width: 1920,
            height: 800,
            fps: 24.0,
            kbps: mbit * 1000.0 - 900.0,
            ..Video::default()
        }),
        sounds: vec![track(1, "de", 6), track(2, "en", 6)],
        subtitles: vec![
            Track { index: 3, codec: "subrip".into(), language: "en".into(), ..Track::default() },
            Track { index: 4, codec: "hdmv_pgs_subtitle".into(), language: "fr".into(), ..Track::default() },
        ],
        ..Facts::default()
    }
}

fn flow(when: Vec<When>, act: Vec<Do>) -> Flow {
    Flow { when, act, ..Flow::new("Mine") }
}

fn hevc() -> Do {
    Do::Convert { preset: "HEVC, balanced".into(), with: Tool::Ffmpeg }
}

fn s(l: &[&str]) -> Vec<String> {
    l.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn says_why_in_one_sentence() {
    let f = film("h264", 25.0);
    let over = |n| When::Bitrate { over: Some(n), under: None };
    let mine = flow(vec![When::Codec { any: s(&["x264"]) }, over(8.0)], vec![hevc()]);
    let d = decide(&f, std::slice::from_ref(&mine), &shelf());
    assert!(
        d.why.starts_with(
            "Would convert with “HEVC, balanced”: H.264 at 25 Mbit/s, over your limit of 8. Expected about"
        ),
        "{}",
        d.why
    );
    assert!(d.acts() && d.expected.unwrap().after < f.size / 2);

    let d = decide(&film("h264", 3.0), std::slice::from_ref(&mine), &shelf());
    assert_eq!(d.why, "Left alone: “Mine” doesn't fit, as its bitrate of 3 Mbit/s isn't over 8");
    let d = decide(&film("hevc", 30.0), std::slice::from_ref(&mine), &shelf());
    assert_eq!(d.why, "Left alone: “Mine” doesn't fit, as it is HEVC, not H.264");
    assert_eq!(decide(&f, &[], &shelf()).why, "Left alone: no recipe is turned on");
    let off = Flow { on: false, ..mine };
    assert!(!decide(&f, &[off], &shelf()).acts());
}

#[test]
fn the_first_that_fits_is_used() {
    let f = film("h264", 25.0);
    let a = Flow { name: "A".into(), ..flow(vec![When::Hdr { is: true }], vec![hevc()]) };
    let b = Flow { name: "B".into(), ..flow(vec![When::Name { has: "lantern*2031".into() }], vec![hevc()]) };
    let c = Flow { name: "C".into(), ..flow(vec![], vec![hevc()]) };
    let d = decide(&f, &[a.clone(), b, c.clone()], &shelf());
    assert_eq!(d.flow.unwrap().1, "B");
    assert_eq!(d.passed.len(), 1);
    assert_eq!(d.passed[0].why, "it has no HDR");
    // One that fits but can't be used doesn't hand the file on to the next.
    let gone = Do::Convert { preset: "No such thing".into(), with: Tool::Ffmpeg };
    let d = decide(&f, &[Flow { name: "D".into(), ..flow(vec![], vec![gone]) }, c], &shelf());
    assert_eq!(d.why, "Left alone: “D” fits, but there is no preset “No such thing” on this computer");
}

#[test]
fn every_question() {
    let f = film("h264", 25.0);
    let yes = |w: When| wmr_flow::decide::ask(&f, &w, NOW).0;
    let some = Some(true);
    for w in [
        When::Folder { is: "kids".into() },
        When::Folder { is: "Films/Kids".into() },
        When::Folder { is: "/media/films".into() },
        When::Resolution { from: Some(1080), to: Some(1080) },
        When::Size { over: Some(10.0), under: Some(20.0) },
        When::Age { over: Some(30), under: None },
        When::Length { over: Some(90.0), under: Some(120.0) },
        When::Container { any: s(&["MKV"]) },
        When::SoundLanguage { any: s(&["ja", "en"]) },
        When::SubtitleLanguage { any: s(&["fr"]) },
        When::SoundCodec { any: s(&["AC-3"]) },
        When::Channels { over: 2 },
        When::Hdr { is: false },
        When::Kind { is: Kind::Video },
        When::AnyOf { of: vec![When::Hdr { is: true }, When::Channels { over: 5 }] },
        When::Not { what: Box::new(When::Codec { any: s(&["hevc", "av1"]) }) },
    ] {
        assert_eq!(yes(w.clone()), some, "{w:?}");
        let not = When::Not { what: Box::new(w.clone()) };
        assert_eq!(yes(not), Some(false), "not {w:?}");
    }
    for w in [
        When::Folder { is: "id".into() },
        When::Folder { is: "/media/Fil".into() },
        When::Folder { is: "Lantern Hill (2031).mkv".into() },
        When::Age { over: None, under: Some(40) },
        When::Name { has: "2031*lantern".into() },
        When::SoundLanguage { any: s(&["fr"]) },
    ] {
        assert_eq!(yes(w.clone()), Some(false), "{w:?}");
    }
    // What isn't known is never a yes, whichever way it is asked.
    let mut odd = f.clone();
    odd.sounds[0].language.clear();
    odd.modified = 0;
    let not = |w: When| When::Not { what: Box::new(w) };
    let lang = When::SoundLanguage { any: s(&["fr"]) };
    let age = When::Age { over: Some(1), under: None };
    for w in [lang.clone(), not(lang), age.clone(), not(age)] {
        assert_eq!(wmr_flow::decide::ask(&odd, &w, NOW).0, None, "{w:?}");
    }
}

#[test]
fn works_out_the_tracks() {
    let f = film("h264", 25.0);
    let keep = |l: &[&str]| Do::KeepSound { languages: s(l), unknown: true };
    let get = |act: Vec<Do>| decide(&f, &[flow(vec![], act)], &shelf());
    let make = |act: Vec<Do>| get(act).recipe.unwrap().make.unwrap();

    let m = make(vec![keep(&["en"]), Do::DropSubtitles { languages: s(&["fr"]) }]);
    assert_eq!((m.sounds.clone(), m.subtitles.len(), m.how.clone()), (vec![2], 1, How::Copy));
    let args = m.preset().unwrap().args.join(" ");
    assert!(args.starts_with("-map 0:0 -map 0:2 -map 0:3 ") && args.contains("-c copy"), "{args}");

    // Silence isn't what anyone wants from "only my languages".
    let d = get(vec![keep(&["ja"]), Do::Container { to: Wrap::Mkv }]);
    assert!(!d.acts(), "{}", d.why);
    assert!(d.why.ends_with("and the file is that way already"));

    let m = make(vec![Do::OrderSound { languages: s(&["en"]) }, Do::AddStereo { kbps: 192 }]);
    assert_eq!(m.sounds, [2, 1]);
    assert_eq!(m.stereo.as_ref().unwrap().from, 2);
    let args = m.preset().unwrap().args.join(" ");
    assert!(args.contains("-c:a:2 aac -ac:a:2 2 -b:a:2 192k") && args.contains("-disposition:a:0 +default"), "{args}");

    let d = get(vec![Do::Container { to: Wrap::Mp4 }]);
    assert_eq!(d.notes, ["1 subtitle track can't be kept in MP4"]);
    assert_eq!(d.recipe.unwrap().make.unwrap().subtitles[0].becomes, "mov_text");
    let mut hd = f.clone();
    hd.sounds[0].codec = "truehd".into();
    let d = decide(&hd, &[flow(vec![], vec![Do::Container { to: Wrap::Mp4 }])], &shelf());
    assert!(d.why.ends_with("MP4 can't hold TrueHD sound"), "{}", d.why);

    let r = get(vec![Do::TakeSubtitlesOut { languages: vec![] }]).recipe.unwrap();
    assert!(r.make.is_none());
    assert_eq!(r.take_out.iter().map(|o| format!("{}.{}", o.tail, o.ext)).collect::<Vec<_>>(), [".en.srt"]);
    if cfg!(target_os = "macos") {
        let quick = Do::Convert { preset: "HEVC, quick".into(), with: Tool::Ffmpeg };
        assert_eq!(get(vec![quick]).recipe.unwrap().hands, Hands::VideoChip);
    }
    assert_eq!(get(vec![hevc()]).recipe.unwrap().hands, Hands::Processor);
}

#[test]
fn hdr_is_never_lost_by_itself() {
    let mut f = film("hevc", 60.0);
    let h264 = Do::Convert { preset: "H.264, 1080p".into(), with: Tool::Ffmpeg };
    let set = |f: &mut Facts, h| f.video.as_mut().unwrap().hdr = h;
    set(&mut f, Hdr::Hdr10);
    let d = decide(&f, &[flow(vec![], vec![h264.clone()])], &shelf());
    assert_eq!(d.why, "Left alone: “Mine” fits, but it has HDR10, which would be lost");
    assert!(decide(&f, &[flow(vec![], vec![hevc()])], &shelf()).acts());
    let mut careless = flow(vec![], vec![h264]);
    careless.keep.same_hdr = false;
    assert!(decide(&f, &[careless], &shelf()).acts());
    set(&mut f, Hdr::DolbyVision);
    assert!(!decide(&f, &[flow(vec![], vec![hevc()])], &shelf()).acts());
    // Copied as it is, nothing is lost.
    assert!(decide(&f, &[flow(vec![], vec![Do::Container { to: Wrap::Mp4 }])], &shelf()).acts());
}

#[test]
fn ready_flows_are_sound_and_travel() {
    let all = flow::ready();
    assert!(all.len() >= 6 && all.iter().all(|f| !f.on));
    for f in &all {
        assert_eq!(f.problems(), Vec::<String>::new(), "{}", f.name);
        // Each names presets that are really there.
        let on = Flow { on: true, when: vec![], ..f.clone() };
        let d = decide(&film("h264", 25.0), &[on], &shelf());
        assert!(!d.why.contains("no preset"), "{}: {}", f.name, d.why);
    }
    let text = flow::export(&all);
    let back = flow::import(&text).unwrap();
    for (a, b) in all.iter().zip(&back) {
        assert_ne!(a.id, b.id);
        assert_eq!(Flow { id: String::new(), ..a.clone() }, Flow { id: String::new(), ..b.clone() });
    }
}

/// A flow in JSON with some of it exchanged.
fn stranger(change: serde_json::Value) -> Result<Vec<Flow>, String> {
    let mut f = json!({"name": "Nice", "on": true, "when": [], "then": [{"do": "container", "to": "mkv"}]});
    for (k, v) in change.as_object().unwrap() {
        f[k] = v.clone();
    }
    flow::import(&json!({"format": "wittymediarenamer-flows", "version": 1, "flows": [f]}).to_string())
}

#[test]
fn a_strangers_flow_can_do_little() {
    let ok = stranger(json!({})).unwrap();
    assert!(!ok[0].on, "an imported flow must be off");
    for bad in [
        json!({"then": [{"do": "run", "command": "rm -rf /"}]}),
        json!({"then": [{"do": "container", "to": "mkv", "command": "x"}]}),
        json!({"then": [{"do": "container", "to": "../../x"}]}),
        json!({"output": "/etc"}),
        json!({"replace": true}),
        json!({"into": "../up"}),
        json!({"into": "/etc"}),
        json!({"into": "a/../../b"}),
        json!({"into": "C:\\Windows"}),
        json!({"into": ".ssh"}),
        json!({"into": "a\u{0}b"}),
        json!({"then": [{"do": "own-options", "to": "mkv", "options": ["-i", "/etc/passwd"]}]}),
        json!({"then": [{"do": "own-options", "to": "mkv", "options": ["-c:v", "libx264", "/tmp/out.mkv", "-y"]}]}),
        json!({"then": [{"do": "convert", "preset": "-i"}]}),
        json!({"then": [{"do": "keep-sound", "languages": ["en; rm"]}]}),
        json!({"when": [{"if": "bitrate"}]}),
        json!({"when": [{"if": "size", "over": -4}]}),
        json!({"when": [{"if": "not", "what": {"if": "not", "what": {"if": "not", "what": {"if": "not", "what": {"if": "not", "what": {"if": "not", "what": {"if": "hdr", "is": true}}}}}}}]}),
        json!({"then": []}),
        json!({"name": ""}),
    ] {
        assert!(stranger(bad.clone()).is_err(), "{bad} was let in");
    }
    assert!(flow::import("[]").is_err() && flow::import("").is_err() && flow::import(&"[".repeat(5000)).is_err());

    // Harmless encoder options come in, but with a warning, and are used only once someone here agreed.
    let own = json!({"then": [{"do": "own-options", "to": "mkv", "options": ["-c:v", "libx265", "-crf", "24"]}]});
    let mut f = stranger(own).unwrap();
    assert!(f[0].warnings()[0].contains("-c:v libx265 -crf 24"));
    f[0].on = true;
    let d = decide(&film("h264", 25.0), &f, &shelf());
    assert!(!d.acts() && d.why.contains("haven't agreed"), "{}", d.why);
    let (key, _) = f[0].own_options().unwrap();
    let agreed = Shelf { now: NOW, ..Shelf::new([key].into()) };
    let d = decide(&film("h264", 25.0), &f, &agreed);
    let args = d.recipe.unwrap().make.unwrap().preset().unwrap().args.join(" ");
    assert!(args.contains("-c:v libx265 -crf 24") && args.contains("-c:a copy"), "{args}");
    // Other options need another yes.
    f[0].act = vec![Do::OwnOptions { options: s(&["-crf", "50"]), to: Wrap::Mkv }];
    assert!(!decide(&film("h264", 25.0), &f, &agreed).acts());
}

#[test]
fn odd_files_do_no_harm() {
    let p = PathBuf::from("/media/a.mkv");
    for v in [
        json!({}),
        json!({"format": {"duration": "-1", "format_name": 7}, "streams": "none"}),
        json!({"format": {"duration": "1e308"}, "streams": [{"index": -4, "codec_type": "video", "width": 1e30, "avg_frame_rate": "0/0"}]}),
        json!({"format": {"duration": "10"}, "streams": [{"codec_type": "audio", "channels": 1e18, "sample_rate": "x", "tags": {"language": "\u{202e}xx"}}]}),
    ] {
        let f = from_probe(&p, 1000, 0, &v);
        for r in flow::ready() {
            let _ = decide(&f, &[Flow { on: true, when: vec![], ..r }], &shelf());
        }
    }
    let music = Facts { video: None, kind: Kind::Sound, ..film("", 1.0) };
    let d = decide(&music, &[flow(vec![], vec![hevc()])], &shelf());
    assert!(d.why.contains("it is music"), "{}", d.why);
    let flac = Do::Convert { preset: "FLAC".into(), with: Tool::Ffmpeg };
    let d = decide(&film("h264", 9.0), &[flow(vec![], vec![flac])], &shelf());
    assert!(d.why.contains("the picture would be lost"), "{}", d.why);
    // Only looking for damage is fine for anything.
    let look = Flow { keep: Keep::default(), ..flow(vec![], vec![Do::CheckHealth { depth: Depth::Full }]) };
    assert!(decide(&music, &[look], &shelf()).acts());
}
