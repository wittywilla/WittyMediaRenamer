//! Does one job. It knows nothing of the queue: it gets a ticket, says how it is going, and hands in what came of it.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use wmr_core::{convert, disk, estimate, tools};

use crate::facts;
use crate::hand::{Answer, Beat, Desk, End, Outcome, Product, Side, Stage, Ticket};
use crate::health::{self, Depth};
use crate::places;
use crate::recipe::{self, Make};

/// How often the desk hears of a job.
const BEAT: Duration = Duration::from_secs(2);

struct Going {
    stage: Stage,
    done: f32,
    /// Why it has to stop.
    why: String,
    /// It can't come out well any more.
    refused: bool,
}

/// Does a job from its ticket to handing it in. `stop` ends it from outside, as when the program closes.
pub fn do_job(desk: &dyn Desk, worker: &str, t: &Ticket, stop: &AtomicBool) -> Result<(), String> {
    let begun = Instant::now();
    let going = Mutex::new(Going { stage: Stage::Starting, done: 0.0, why: String::new(), refused: false });
    let (halt, over) = (AtomicBool::new(false), AtomicBool::new(false));
    let end = std::thread::scope(|s| {
        s.spawn(|| watch_over(desk, t, stop, &going, &halt, &over));
        // A mistake in here must not take the other jobs down.
        let end = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| carry_out(t, &going, &halt)));
        over.store(true, Ordering::Relaxed);
        end.unwrap_or_else(|_| Err("The program made a mistake with this file".into()))
    });
    let g = going.into_inner().unwrap_or_else(|e| e.into_inner());
    let end = match end {
        Ok(e) => e,
        Err(_) if g.refused => End::Refused { why: g.why },
        Err(_) if halt.load(Ordering::Relaxed) => End::Stopped { why: g.why },
        Err(why) => End::Failed { why },
    };
    desk.hand_in(&Outcome { lease: t.lease, worker: worker.into(), seconds: begun.elapsed().as_secs_f64(), end })
}

fn lock(g: &Mutex<Going>) -> std::sync::MutexGuard<'_, Going> {
    g.lock().unwrap_or_else(|e| e.into_inner())
}

/// Tells the desk that the job goes on, and stops it when the desk, a person or its own size says so.
fn watch_over(
    desk: &dyn Desk,
    t: &Ticket,
    stop: &AtomicBool,
    going: &Mutex<Going>,
    halt: &AtomicBool,
    over: &AtomicBool,
) {
    let mut last: Option<Instant> = None;
    let mut silent = 0u32;
    while !over.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(50));
        if halt.load(Ordering::Relaxed) {
            continue;
        }
        let end = |why: String, refused: bool| {
            let mut g = lock(going);
            (g.why, g.refused) = (why, refused);
            drop(g);
            halt.store(true, Ordering::Relaxed);
        };
        if stop.load(Ordering::Relaxed) {
            end("The program was closed".into(), false);
            continue;
        }
        if last.is_some_and(|l| l.elapsed() < BEAT) {
            continue;
        }
        last = Some(Instant::now());
        let (stage, done) = {
            let g = lock(going);
            (g.stage, g.done)
        };
        if let Some(most) = t.most_bytes.filter(|_| stage == Stage::Converting)
            && places::weight(&t.work) > most
        {
            let why = "It was already larger than it may become, so it was stopped before its end";
            end(why.into(), true);
            continue;
        }
        match desk.beat(&Beat { lease: t.lease, stage, done }) {
            Ok(Answer::GoOn { .. }) => silent = 0,
            Ok(Answer::Stop { why }) => end(why, false),
            Err(e) => {
                // A desk that can't be reached for a moment is no reason to throw hours of work away.
                silent += 1;
                if silent > 40 {
                    end(e, false);
                }
            }
        }
    }
}

fn same(t: &Ticket) -> bool {
    facts::stat(&t.source.path).is_ok_and(|s| s == (t.source.size, t.source.modified))
}

fn carry_out(t: &Ticket, going: &Mutex<Going>, halt: &AtomicBool) -> Result<End, String> {
    let at = |stage: Stage| {
        let mut g = lock(going);
        (g.stage, g.done) = (stage, 0.0);
    };
    let on = |d: f32| lock(going).done = d;
    let src = &t.source.path;
    if !same(t) || places::fingerprint(src).map_err(|e| e.to_string())? != t.source.print {
        return Ok(End::Changed);
    }
    let mut p = Product::default();
    let r = &t.recipe;
    let first = if r.make.is_some() { r.check.max(t.check_first) } else { r.check };
    if first != Depth::None {
        at(Stage::CheckingFirst);
        let h = health::look(src, first, halt, &mut |d| on(d))?;
        if !h.good() && r.make.is_some() {
            return Ok(if same(t) { End::Damaged { health: h } } else { End::Changed });
        }
        p.before = Some(h);
    }
    if r.make.is_some() || !r.take_out.is_empty() {
        if places::is_there(&t.work) != Some(false) {
            return Err("Something else has the name of the folder to work in".into());
        }
        places::make_own(&t.work).map_err(|e| format!("The folder to work in can't be made: {e}"))?;
    }
    if let Some(m) = &r.make {
        at(Stage::Converting);
        let preset = m.preset()?;
        let out = t.work.join(format!("result.{}", m.ext));
        // Its own doubts are about all tracks of the original. Here some may have been left out on purpose, so the same
        // look is taken again below with what should be there.
        let made = convert::run_told(src, &out, &preset, halt, &mut |id| places::note_program(&t.work, id), on)
            .map_err(|e| if same(t) { e } else { "changed".into() });
        let made = match made {
            Err(e) if e == "changed" && !halt.load(Ordering::Relaxed) => return Ok(End::Changed),
            m => m?,
        };
        at(Stage::CheckingResult);
        let file = made.path;
        let mut doubts = Vec::new();
        if t.check_after != Depth::None {
            let kept = recipe::kept(&t.facts, m);
            // How large it should be is only known when nothing that was guessed was left out.
            let was = (kept.sounds.len() == t.facts.sounds.len()).then(|| kept.measured());
            doubts = estimate::damage(was.as_ref(), &file, &preset);
        }
        let mut h = health::look(&file, t.check_after, halt, &mut |d| on(d))?;
        for d in doubts {
            if !h.faults.contains(&d) {
                h.faults.push(d);
            }
        }
        p.size = disk::metadata(&file).map_err(|e| e.to_string())?.len();
        (p.after, p.file) = (Some(h), Some(file));
    }
    if !r.take_out.is_empty() {
        at(Stage::Subtitles);
        for (i, o) in r.take_out.iter().enumerate() {
            let out = t.work.join(format!("subtitle-{i}.{}", o.ext));
            let part = |d: f32| on((i as f32 + d) / r.take_out.len() as f32);
            let made = convert::run(src, &out, &Make::subtitle(o), halt, part)?;
            p.sides.push(Side { file: made.path, tail: format!("{}.{}", o.tail, o.ext) });
        }
    }
    if halt.load(Ordering::Relaxed) {
        return Err("Stopped".into());
    }
    Ok(if same(t) { End::Made { product: p } } else { End::Changed })
}

/// Whether this computer has what jobs need.
pub fn ready() -> Result<(), String> {
    for (tool, name) in [("ffmpeg", "FFmpeg"), ("ffprobe", "ffprobe")] {
        if tools::find(tool).is_none() {
            return Err(format!("{name} wasn't found. Preferences shows where to put it"));
        }
    }
    Ok(())
}
