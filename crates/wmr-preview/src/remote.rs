//! A player in another process.
//!
//! It is told, a line each: `open <path>`, `play`, `pause`, `seek <ms>`, `volume <0-100>`, `words on`, `words off`, `stop`,
//! `quit`. It answers
//! with `S` + playing, ended (a byte each), time, length (8 bytes each, little end first); `F` + width, height (4 bytes
//! each) + the picture; or `E` + length (4 bytes) + words.

use std::io::{BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};

use crate::{Frame, Player, State};

#[derive(Default)]
struct Shared {
    state: State,
    frame: Option<Frame>,
    gone: bool,
}

pub struct Remote {
    name: String,
    make: Box<dyn Fn() -> Command + Send>,
    wake: Arc<dyn Fn() + Send + Sync>,
    child: Option<(Child, ChildStdin)>,
    shared: Arc<Mutex<Shared>>,
    volume: u8,
    own_words: bool,
}

impl Remote {
    /// `make` gives the program to run. `wake` is called when there is something new to show.
    pub fn new(name: &str, make: impl Fn() -> Command + Send + 'static, wake: impl Fn() + Send + Sync + 'static) -> Remote {
        Remote { name: name.into(), make: Box::new(make), wake: Arc::new(wake), child: None, shared: Arc::default(), volume: 60, own_words: true }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn start(&mut self) {
        self.end();
        self.shared = Arc::default();
        let mut c = (self.make)();
        match c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
            Ok(mut child) => {
                let (Some(input), Some(out)) = (child.stdin.take(), child.stdout.take()) else { return };
                let (shared, wake) = (self.shared.clone(), self.wake.clone());
                std::thread::spawn(move || {
                    let mut r = BufReader::with_capacity(1 << 20, out);
                    while let Some(()) = read(&mut r, &shared) {
                        wake();
                    }
                    let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                    s.gone = true;
                    s.state.playing = false;
                    drop(s);
                    wake();
                });
                self.child = Some((child, input));
            }
            Err(e) => self.lock().state.problem = Some(format!("The player didn't start: {e}")),
        }
    }

    fn say(&mut self, line: &str) {
        if let Some((_, i)) = &mut self.child {
            let _ = i.write_all(line.as_bytes()).and_then(|()| i.write_all(b"\n")).and_then(|()| i.flush());
        }
    }

    fn end(&mut self) {
        if let Some((mut c, mut i)) = self.child.take() {
            let _ = i.write_all(b"quit\n");
            drop(i);
            // Not waited for here: a stuck player mustn't hold the window up.
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(600));
                let _ = c.kill();
                let _ = c.wait();
            });
        }
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        if let Some((mut c, _)) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn read(r: &mut impl Read, shared: &Mutex<Shared>) -> Option<()> {
    let mut tag = [0u8; 1];
    r.read_exact(&mut tag).ok()?;
    let int = |r: &mut dyn Read| -> Option<u32> {
        let mut b = [0u8; 4];
        r.read_exact(&mut b).ok()?;
        Some(u32::from_le_bytes(b))
    };
    match tag[0] {
        b'S' => {
            let mut b = [0u8; 18];
            r.read_exact(&mut b).ok()?;
            let long = |at: usize| i64::from_le_bytes(b[at..at + 8].try_into().unwrap_or_default());
            let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
            s.state = State { playing: b[0] == 1, ended: b[1] == 1, time: long(2), length: long(10), problem: s.state.problem.take() };
        }
        b'F' => {
            let (w, h) = (int(r)?, int(r)?);
            if w == 0 || h == 0 || w > 4096 || h > 4096 {
                return None;
            }
            let mut data = vec![0u8; w as usize * h as usize * 4];
            r.read_exact(&mut data).ok()?;
            shared.lock().unwrap_or_else(|e| e.into_inner()).frame = Some(Frame { width: w, height: h, data });
        }
        b'E' => {
            let n = int(r)?.min(10_000);
            let mut b = vec![0u8; n as usize];
            r.read_exact(&mut b).ok()?;
            shared.lock().unwrap_or_else(|e| e.into_inner()).state.problem = Some(String::from_utf8_lossy(&b).into_owned());
        }
        _ => return None,
    }
    Some(())
}

impl Player for Remote {
    fn name(&self) -> &str {
        &self.name
    }
    fn open(&mut self, path: &Path) {
        if self.child.is_none() || self.lock().gone {
            self.start();
        }
        {
            let mut s = self.lock();
            s.state = State { problem: s.state.problem.take(), ..State::default() };
            s.frame = None;
        }
        let v = self.volume;
        self.say(&format!("volume {v}"));
        self.say(if self.own_words { "words on" } else { "words off" });
        match path.to_str().filter(|p| !p.contains(['\n', '\r'])) {
            Some(p) => self.say(&format!("open {p}")),
            None => self.lock().state.problem = Some("This file's name has characters the player can't be given".into()),
        }
    }
    fn play(&mut self, on: bool) {
        self.say(if on { "play" } else { "pause" });
    }
    fn seek(&mut self, ms: i64) {
        self.lock().state.time = ms;
        self.say(&format!("seek {ms}"));
    }
    fn volume(&mut self, percent: u8) {
        self.volume = percent.min(100);
        self.say(&format!("volume {}", percent.min(100)));
    }
    fn own_words(&mut self, on: bool) {
        if self.own_words != on {
            self.own_words = on;
            self.say(if on { "words on" } else { "words off" });
        }
    }
    fn stop(&mut self) {
        self.end();
        *self.lock() = Shared::default();
    }
    fn state(&self) -> State {
        let s = self.lock();
        let mut st = s.state.clone();
        if s.gone && st.problem.is_none() && self.child.is_some() {
            st.problem = Some("The player stopped by itself. The file may be damaged. Nothing else was affected".into());
        }
        st
    }
    fn frame(&mut self) -> Option<Frame> {
        self.lock().frame.take()
    }
}
