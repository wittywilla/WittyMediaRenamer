//! Taking subtitles, chapters, covers, fonts, sound tracks and tags out of a made-up video. Nothing is played.

use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;

use wmr_core::extract::{self, What};
use wmr_core::tools;

/// A second of picture and silence, with one of everything.
fn make(dir: &Path) -> Option<std::path::PathBuf> {
    let ff = tools::find("ffmpeg")?;
    let w = |n: &str, t: &[u8]| std::fs::write(dir.join(n), t).unwrap();
    w("a.srt", b"1\n00:00:00,100 --> 00:00:00,900\nHello\n");
    w("b.ass", b"[Script Info]\nScriptType: v4.00+\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize\nStyle: Default,Arial,20\n[Events]\nFormat: Layer, Start, End, Style, Text\nDialogue: 0,0:00:00.10,0:00:00.90,Default,Sign\n");
    w("font.ttf", b"not really a font");
    w("m.txt", b";FFMETADATA1\ntitle=A film\nartist=Nobody\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=500\ntitle=One\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=500\nEND=1000\ntitle=Two\n");
    let run = |a: &[&str]| assert!(Command::new(&ff).current_dir(dir).args(["-v", "error", "-y"]).args(a).status().unwrap().success(), "{a:?}");
    run(&["-f", "lavfi", "-i", "color=red:s=64x64:d=1", "-frames:v", "1", "cover.jpg"]);
    let args = "-f lavfi -i testsrc=s=128x72:d=1 -f lavfi -i anullsrc=d=1 -i a.srt -i b.ass -i m.txt -map 0 -map 1 -map 1 -map 2 -map 3 -map 2 \
                -map_metadata 4 -map_chapters 4 -c:v mpeg4 -c:a ac3 -c:s copy -attach font.ttf -metadata:s:t:0 mimetype=font/ttf \
                -metadata:s:t:0 filename=../../evil.ttf -attach cover.jpg -metadata:s:t:1 mimetype=image/jpeg -metadata:s:t:1 filename=cover.jpg \
                -metadata:s:a:1 language=jpn -metadata:s:s:0 language=eng -metadata:s:s:1 language=eng -metadata:s:s:2 language=ger \
                -disposition:s:1 forced -t 1";
    let mut a: Vec<&str> = args.split_whitespace().collect();
    a.push("-- 50% film (2020).mkv");
    a.insert(a.len() - 1, "-f");
    a.insert(a.len() - 1, "matroska");
    let last = format!("./{}", a.pop().unwrap());
    a.push(&last);
    run(&a);
    Some(dir.join("-- 50% film (2020).mkv"))
}

#[test]
fn takes_everything_and_replaces_nothing() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("deep/er");
    std::fs::create_dir_all(&dir).unwrap();
    let Some(film) = make(&dir) else { return };
    let before = std::fs::read(&film).unwrap();
    let parts = extract::look(&film).unwrap();
    let count = |w| parts.iter().filter(|p| p.what == w).count();
    let all: Vec<usize> = What::ALL.map(count).to_vec();
    assert_eq!(all, [3, 1, 1, 1, 0, 1, 1], "{parts:#?}");
    let stop = AtomicBool::new(false);
    let took = extract::take(&film, &parts, &stop).unwrap();
    assert!(took.failed.is_empty(), "{took:?}");
    let has = |n: &str| std::fs::read(dir.join(n)).unwrap_or_else(|_| panic!("no {n} in {:?}", took.made));
    let stem = "-- 50% film (2020)";
    assert!(String::from_utf8(has(&format!("{stem}.en.srt"))).unwrap().contains("Hello"));
    assert!(String::from_utf8(has(&format!("{stem}.en.forced.ass"))).unwrap().contains("Sign"));
    has(&format!("{stem}.de.srt"));
    has(&format!("{stem}.ja.ac3"));
    assert!(has(&format!("{stem}-cover.jpg")).starts_with(&[0xff, 0xd8]));
    assert_eq!(has(&format!("{stem} - fonts/evil.ttf")), b"not really a font");
    assert!(String::from_utf8(has(&format!("{stem}.chapters.txt"))).unwrap().contains("CHAPTER02=00:00:00.500\nCHAPTER02NAME=Two"));
    assert!(String::from_utf8(has(&format!("{stem}.tags.json"))).unwrap().contains("A film"));
    assert!(!d.path().join("evil.ttf").exists());
    // Again: all is there, and a file someone changed stays theirs.
    let mine = dir.join(format!("{stem}.en.srt"));
    std::fs::write(&mine, "mine").unwrap();
    let again = extract::take(&film, &parts, &stop).unwrap();
    assert_eq!((again.there, again.made.len()), (parts.len(), 0));
    assert_eq!(std::fs::read(&mine).unwrap(), b"mine");
    assert_eq!(std::fs::read(&film).unwrap(), before);
    assert!(!std::fs::read_dir(&dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with(".wmr")));
    // The chapters come back in as they went out.
    let sets = wmr_core::chapters::local(&film, None);
    assert_eq!(sets[0].marks.len(), 2);
}

#[test]
fn stops_and_says_what_is_broken() {
    let d = tempfile::tempdir().unwrap();
    let Some(film) = make(d.path()) else { return };
    let parts = extract::look(&film).unwrap();
    assert_eq!(extract::take(&film, &parts, &AtomicBool::new(true)), Err("Stopped".into()));
    let junk = d.path().join("junk.mkv");
    std::fs::write(&junk, vec![7u8; 5000]).unwrap();
    assert!(extract::look(&junk).is_err());
}
