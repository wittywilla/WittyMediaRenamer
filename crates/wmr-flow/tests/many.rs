//! Fifty thousand files. The times are printed: `cargo test --release -p wmr-flow --test many -- --nocapture`.
mod common;

use std::time::Instant;

use common::*;
use wmr_flow::decide::{Shelf, decide};
use wmr_flow::facts::{self, Facts};
use wmr_flow::flow::{When, ready};
use wmr_flow::office::State;
use wmr_flow::watch::Watch;
use wmr_flow::{Flow, Output};

const MANY: usize = 50_000;

#[test]
fn fifty_thousand() {
    let b = Bench::new();
    let time = |what: &str, since: Instant| {
        let t = since.elapsed().as_secs_f64();
        println!("{what}: {t:.2} s, {:.0} a second", MANY as f64 / t);
        t
    };
    let sample = b.dir.path().join("sample.mkv");
    clip(&sample, 1, &[]);
    let like = facts::read(&sample).unwrap();

    let t = Instant::now();
    for d in 0..500 {
        let dir = b.films().join(format!("Show {d}"));
        std::fs::create_dir(&dir).unwrap();
        for n in 0..MANY / 500 {
            std::fs::write(dir.join(format!("Show {d} S01E{n:02}.mkv")), format!("{d} {n}")).unwrap();
        }
    }
    time("made the files", t);

    let two = |over| Flow {
        when: vec![When::Codec { any: vec!["h264".into()] }, When::Bitrate { over: Some(over), under: None }],
        ..flow(vec![hevc()])
    };
    let o = b.office(Output::Beside, two(8.0));
    // What ffprobe would have said, so that only our own work is measured.
    let facts_of = |n: usize, path: &std::path::Path| {
        let (size, modified) = facts::stat(path).unwrap();
        let mut f = Facts { path: path.into(), size, modified, seconds: 2600.0, ..like.clone() };
        let v = f.video.as_mut().unwrap();
        (v.kbps, v.codec) = ((n % 30) as f64 * 1000.0, if n.is_multiple_of(3) { "hevc" } else { "h264" }.into());
        // As large as such a film would be. The files themselves hold a few bytes.
        f.size = ((n % 30 + 1) as f64 * 1e6 / 8.0 * 2600.0) as u64;
        f
    };
    let mut w = Watch::default();
    w.set(&o.folders().unwrap());
    let t = Instant::now();
    let key = "first";
    let mut found = w.round(&o, key, &false.into());
    let looked = time("looked through the folder", t);
    until(30, "the files to settle", || {
        found.extend(w.round(&o, key, &false.into()));
        found.len() >= MANY
    });
    assert_eq!(found.len(), MANY);

    let all: Vec<Facts> = found.iter().enumerate().map(|(n, (p, _))| facts_of(n, p)).collect();
    let mut flows = ready();
    flows.iter_mut().for_each(|f| f.on = true);
    let shelf = Shelf { now: o.now(), ..Shelf::new(Default::default()) };
    let t = Instant::now();
    let said: usize = all.iter().map(|f| decide(f, &flows, &shelf).why.len()).sum();
    let decided = time("decided by seven flows, with a sentence each", t);
    assert!(said > MANY * 20);

    // As they are remembered after a first look.
    {
        let mut c = rusqlite::Connection::open(b.data().join("conversions.sqlite")).unwrap();
        let t = c.transaction().unwrap();
        for f in &all {
            let (p, j) = (f.path.to_string_lossy(), serde_json::to_string(f).unwrap());
            let print = format!("{:032x}", p.bytes().fold(7u128, |a, b| a.wrapping_mul(1_000_003) ^ u128::from(b)));
            t.execute(
                "INSERT INTO files VALUES(?1,'films',?2,?3,?4,?5,'old',0,'')",
                rusqlite::params![p, std::fs::metadata(&f.path).unwrap().len() as i64, f.modified, print, j],
            )
            .unwrap();
        }
        t.commit().unwrap();
    }
    let t = Instant::now();
    let basis = o.prepare().unwrap();
    let mut queued = 0;
    for lot in found.chunks(200) {
        let l: Vec<_> = lot.iter().map(|(p, f)| o.weigh(&basis, p, f).unwrap()).collect();
        queued += o.record(&l).unwrap();
    }
    let again = time("decided anew after a flow was changed, and queued", t);
    println!("{queued} in the queue");
    assert_eq!(o.counts().unwrap().waiting as usize, queued);
    assert!(queued > MANY / 3);

    // The window and the worker stay quick with so many.
    let t = Instant::now();
    let q = o.queue(Some(State::Waiting), 20_000, 100).unwrap();
    o.counts().unwrap();
    o.idle_because().unwrap();
    println!("a page of the queue and the counts: {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    let t = Instant::now();
    let ticket = next(&o).unwrap();
    println!("the next job: {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
    assert!(q.len() == 100 && ticket.lease.job > 0 && t.elapsed().as_secs() < 5);
    let t = Instant::now();
    let mut w = Watch::default();
    w.set(&o.folders().unwrap());
    let rest = w.round(&o, "other", &false.into());
    let second = time("looked again", t);
    assert_eq!(rest.len(), MANY, "all come again, at once, for other flows");
    for (what, s, most) in
        [("look", looked, 30.0), ("decide", decided, 30.0), ("again", again, 90.0), ("second", second, 30.0)]
    {
        assert!(s < most, "{what} took {s:.1} s");
    }

    // ffprobe and the fingerprint, for a first look: from a few, as each takes the same.
    let t = Instant::now();
    for _ in 0..40 {
        facts::read(&sample).unwrap();
        wmr_flow::places::fingerprint(&sample).unwrap();
    }
    println!("first look at a file with ffprobe: {:.0} ms each, one after another", t.elapsed().as_secs_f64() * 25.0);
}
