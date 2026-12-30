use wmr_core::chapters::*;

#[test]
fn reads_every_kind_of_file() {
    let ogm =
        parse(b"CHAPTER01=00:00:00.000\nCHAPTER01NAME=Start\nCHAPTER02=00:05:01.500\nCHAPTER02NAME=Rain\n", "txt")
            .unwrap();
    assert_eq!((ogm.len(), ogm[1].start, ogm[1].title.as_str()), (2, 301.5, "Rain"));
    let plain = parse(b"Some text\n0:00 Intro\n12:34 - The middle\n1:02:03 End\n", "txt").unwrap();
    assert_eq!(
        (plain.len(), plain[1].start, plain[1].title.as_str(), plain[2].start),
        (3, 754.0, "The middle", 3723.0)
    );
    let yt = parse(br#"{"chapters":[{"start_time":0.0,"end_time":5.0,"title":"One"}]}"#, "json").unwrap();
    assert_eq!(yt[0].title, "One");
    let xml = parse(b"<?xml version=\"1.0\"?><Chapters><EditionEntry><ChapterAtom><ChapterTimeStart>00:00:10.000000000</ChapterTimeStart><ChapterDisplay><ChapterString>Gate</ChapterString></ChapterDisplay></ChapterAtom></EditionEntry></Chapters>", "xml").unwrap();
    assert_eq!((xml[0].start, xml[0].title.as_str()), (10.0, "Gate"));
    assert_eq!(parse(b"10.0 20.0 3\n", "edl").unwrap()[0].segment, "commercial");
    assert!(parse(b"nothing here", "txt").is_err());
    let back = parse(ffmetadata(&plain, 4000.0).as_bytes(), "ffmeta").unwrap();
    assert_eq!(back.len(), 3);
}

#[test]
fn into_the_file_and_beside_it() {
    if wmr_core::tools::find("ffmpeg").is_none() {
        return;
    }
    let t = tempfile::tempdir().unwrap();
    for ext in ["mkv", "mp4"] {
        let v = t.path().join(format!("a.{ext}"));
        let ok = std::process::Command::new(wmr_core::tools::find("ffmpeg").unwrap())
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=d=6:s=64x64:r=10",
                "-f",
                "lavfi",
                "-i",
                "sine=d=6",
                "-c:v",
                "libx264",
                "-c:a",
                "aac",
            ])
            .arg(&v)
            .status()
            .unwrap();
        assert!(ok.success());
        let m = |s: f64, t: &str, seg: &str| Mark {
            start: s,
            title: t.into(),
            segment: seg.into(),
            end: Some(s + 1.0),
            ..Mark::default()
        };
        let sets = [Set {
            source: "x".into(),
            marks: vec![m(0.0, "One", ""), m(3.0, "Two; = #", ""), m(1.0, "", "intro")],
            ..Set::default()
        }];
        embed(&v, &sets).unwrap();
        // Twice: the first list is replaced, not added to.
        embed(&v, &sets).unwrap();
        let p = wmr_core::probe::ffprobe(&v).unwrap();
        let own = embedded(&p);
        assert_eq!((own.len(), own[1].title.as_str(), own[1].start), (2, "Two; = #", 3.0));
        let w = save_witty(&v, &sets, false).unwrap();
        let k = witty_format::Package::load(&std::fs::read(w).unwrap()).unwrap();
        assert_eq!(k.doc.get("/chapters/1/title").unwrap(), "Two; = #");
        assert_eq!(k.doc.get("/segments/0/type").unwrap(), "intro");
        std::fs::remove_file(v.with_extension("wittyinfo")).unwrap();
    }
    assert_eq!(std::fs::read_dir(t.path()).unwrap().count(), 2, "nothing is left behind");
}
