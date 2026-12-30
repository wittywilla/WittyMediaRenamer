//! libVLC 3, loaded when it is there, and the small program that plays with it.

use std::cell::UnsafeCell;
use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use libloading::{Library, Symbol};

const WIDTH: u32 = 640;

/// With this set in the environment nothing makes a sound, whatever the volume. Tests set it.
pub const MUTE: &str = "WITTYMEDIARENAMER_MUTE";

/// Folders with VLC's libraries: one beside the app first, then where VLC is installed.
pub fn places(tools: &[PathBuf]) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    for t in tools {
        v.push(t.join("vlc/lib"));
        v.push(t.join("vlc"));
        v.push(t.join("VLC.app/Contents/MacOS/lib"));
    }
    if cfg!(target_os = "macos") {
        v.push("/Applications/VLC.app/Contents/MacOS/lib".into());
        if let Some(h) = std::env::var_os("HOME") {
            v.push(PathBuf::from(h).join("Applications/VLC.app/Contents/MacOS/lib"));
        }
    } else if cfg!(windows) {
        for k in ["ProgramFiles", "ProgramFiles(x86)"] {
            v.extend(std::env::var_os(k).map(|p| PathBuf::from(p).join("VideoLAN").join("VLC")));
        }
    } else {
        for d in ["/usr/lib/x86_64-linux-gnu", "/usr/lib/aarch64-linux-gnu", "/usr/lib/i386-linux-gnu", "/usr/lib/arm-linux-gnueabihf", "/usr/lib64", "/usr/lib", "/usr/local/lib"] {
            v.push(d.into());
        }
    }
    v
}

const NAMES: [&str; 2] = if cfg!(target_os = "macos") {
    ["libvlccore.dylib", "libvlc.dylib"]
} else if cfg!(windows) {
    ["libvlccore.dll", "libvlc.dll"]
} else {
    ["libvlccore.so.9", "libvlc.so.5"]
};

pub fn find(tools: &[PathBuf]) -> Option<PathBuf> {
    places(tools).into_iter().find(|d| d.join(NAMES[1]).is_file())
}

/// What VLC's threads write to and the pipe reads from.
#[derive(Default)]
struct Screen {
    /// Only VLC's one picture thread touches this, between `lock` and `display`.
    back: UnsafeCell<Vec<u8>>,
    size: Mutex<(u32, u32)>,
    out: Mutex<Option<(u32, u32, Vec<u8>)>>,
}

unsafe extern "C" fn format(o: *mut *mut c_void, chroma: *mut c_char, w: *mut c_uint, h: *mut c_uint, pitch: *mut c_uint, lines: *mut c_uint) -> c_uint {
    // SAFETY: VLC gives pointers that are good for this call, and our own `Screen`, which outlives the player.
    unsafe {
        let s = &*(*o).cast::<Screen>();
        let (iw, ih) = ((*w).max(1), (*h).max(1));
        let nw = iw.min(WIDTH) & !1;
        let nh = ((u64::from(ih) * u64::from(nw) / u64::from(iw)) as u32).clamp(2, 2160) & !1;
        std::ptr::copy_nonoverlapping(c"RGBA".as_ptr(), chroma, 4);
        (*w, *h, *pitch, *lines) = (nw, nh, nw * 4, nh);
        // VLC may write a little past the last line.
        *s.back.get() = vec![0; nw as usize * 4 * (nh as usize + 32)];
        *s.size.lock().unwrap_or_else(|e| e.into_inner()) = (nw, nh);
    }
    1
}
unsafe extern "C" fn cleanup(_: *mut c_void) {}
unsafe extern "C" fn lock(o: *mut c_void, planes: *mut *mut c_void) -> *mut c_void {
    // SAFETY: as in `format`.
    unsafe {
        *planes = (*(*o.cast::<Screen>()).back.get()).as_mut_ptr().cast();
    }
    std::ptr::null_mut()
}
unsafe extern "C" fn unlock(_: *mut c_void, _: *mut c_void, _: *const *mut c_void) {}
unsafe extern "C" fn display(o: *mut c_void, _: *mut c_void) {
    // SAFETY: as in `format`. VLC doesn't write between `unlock` and the next `lock`, on this same thread.
    unsafe {
        let s = &*o.cast::<Screen>();
        let (w, h) = *s.size.lock().unwrap_or_else(|e| e.into_inner());
        let back = &*s.back.get();
        let n = w as usize * h as usize * 4;
        *s.out.lock().unwrap_or_else(|e| e.into_inner()) = Some((w, h, back[..n].to_vec()));
    }
}

type P = *mut c_void;

struct Vlc {
    lib: Library,
    _core: Library,
    instance: P,
    player: P,
    screen: Box<Screen>,
}

impl Vlc {
    fn f<T>(&self, name: &str) -> Result<Symbol<'_, T>, String> {
        // SAFETY: each caller names the signature libVLC 3's headers give.
        unsafe { self.lib.get(name.as_bytes()) }.map_err(|e| e.to_string())
    }

    fn load(dir: &Path) -> Result<Vlc, String> {
        // SAFETY: VLC's own libraries, from the folder a person installed or the app came with.
        unsafe {
            let core = Library::new(dir.join(NAMES[0])).map_err(|e| e.to_string())?;
            let lib = Library::new(dir.join(NAMES[1])).map_err(|e| e.to_string())?;
            let version: Symbol<unsafe extern "C" fn() -> *const c_char> = lib.get(b"libvlc_get_version").map_err(|e| e.to_string())?;
            let v = CStr::from_ptr(version()).to_string_lossy().into_owned();
            if !v.starts_with("3.") {
                return Err(format!("This is VLC {v}. The preview needs VLC 3"));
            }
            let new: Symbol<unsafe extern "C" fn(c_int, *const *const c_char) -> P> = lib.get(b"libvlc_new").map_err(|e| e.to_string())?;
            let mut args = vec![c"--quiet", c"--no-video-title-show", c"--no-osd", c"--no-stats", c"--avcodec-hw=none"];
            if std::env::var_os(MUTE).is_some() {
                // The sound device isn't even opened.
                args.push(c"--no-audio");
            }
            let args: Vec<*const c_char> = args.into_iter().map(CStr::as_ptr).collect();
            let instance = new(args.len() as c_int, args.as_ptr());
            if instance.is_null() {
                return Err("VLC was found but didn't start".into());
            }
            let make: Symbol<unsafe extern "C" fn(P) -> P> = lib.get(b"libvlc_media_player_new").map_err(|e| e.to_string())?;
            let player = make(instance);
            if player.is_null() {
                return Err("VLC couldn't make a player".into());
            }
            let s = Vlc { instance, player, screen: Box::default(), _core: core, lib };
            let o: P = std::ptr::from_ref::<Screen>(&s.screen).cast_mut().cast();
            let callbacks: Symbol<
                unsafe extern "C" fn(P, unsafe extern "C" fn(P, *mut P) -> P, unsafe extern "C" fn(P, P, *const P), unsafe extern "C" fn(P, P), P),
            > = s.f("libvlc_video_set_callbacks")?;
            callbacks(player, lock, unlock, display, o);
            type Format = unsafe extern "C" fn(*mut P, *mut c_char, *mut c_uint, *mut c_uint, *mut c_uint, *mut c_uint) -> c_uint;
            let formats: Symbol<unsafe extern "C" fn(P, Format, unsafe extern "C" fn(P))> = s.f("libvlc_video_set_format_callbacks")?;
            formats(player, format, cleanup);
            Ok(s)
        }
    }

    fn open(&self, path: &str) -> Result<(), String> {
        let web = path.starts_with("http://127.0.0.1:");
        let path = CString::new(path).map_err(|e| e.to_string())?;
        // SAFETY: signatures from libVLC 3's headers; the player keeps its own hold on the media.
        unsafe {
            let new: Symbol<unsafe extern "C" fn(P, *const c_char) -> P> = self.f(if web { "libvlc_media_new_location" } else { "libvlc_media_new_path" })?;
            let m = new(self.instance, path.as_ptr());
            if m.is_null() {
                return Err("VLC can't open this file".into());
            }
            let set: Symbol<unsafe extern "C" fn(P, P)> = self.f("libvlc_media_player_set_media")?;
            set(self.player, m);
            let release: Symbol<unsafe extern "C" fn(P)> = self.f("libvlc_media_release")?;
            release(m);
            let play: Symbol<unsafe extern "C" fn(P) -> c_int> = self.f("libvlc_media_player_play")?;
            if play(self.player) != 0 {
                return Err("VLC can't play this file".into());
            }
        }
        Ok(())
    }

    fn call(&self, name: &str, v: c_int) {
        if let Ok(f) = self.f::<unsafe extern "C" fn(P, c_int) -> c_int>(name) {
            // SAFETY: only used for functions that take the player and an int.
            unsafe { f(self.player, v) };
        }
    }
    fn long(&self, name: &str) -> i64 {
        // SAFETY: only used for functions that take the player and give a time.
        self.f::<unsafe extern "C" fn(P) -> i64>(name).map(|f| unsafe { f(self.player) }).unwrap_or(-1)
    }
    fn int(&self, name: &str) -> c_int {
        // SAFETY: only used for functions that take the player and give an int.
        self.f::<unsafe extern "C" fn(P) -> c_int>(name).map(|f| unsafe { f(self.player) }).unwrap_or(-1)
    }
    fn seek(&self, ms: i64) {
        if let Ok(f) = self.f::<unsafe extern "C" fn(P, i64)>("libvlc_media_player_set_time") {
            // SAFETY: the signature from libVLC 3's headers.
            unsafe { f(self.player, ms) };
        }
    }
}

/// The program that plays: reads what to do on its input and writes what there is to see on its output.
pub fn helper(dir: Option<PathBuf>) {
    let mut out = std::io::stdout().lock();
    let fail = |out: &mut dyn Write, e: &str| {
        let _ = out.write_all(b"E").and_then(|()| out.write_all(&(e.len() as u32).to_le_bytes())).and_then(|()| out.write_all(e.as_bytes())).and_then(|()| out.flush());
    };
    if let Some(p) = dir.iter().flat_map(|d| [d.join("../plugins"), d.join("plugins"), d.join("vlc/plugins")]).find(|p| p.is_dir()) {
        // SAFETY: nothing else runs in this process yet.
        unsafe { std::env::set_var("VLC_PLUGIN_PATH", p) };
    }
    let vlc = match dir.ok_or_else(|| "VLC wasn't found".to_owned()).and_then(|d| Vlc::load(&d)) {
        Ok(v) => v,
        Err(e) => return fail(&mut out, &e),
    };
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for l in std::io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(l).is_err() {
                break;
            }
        }
    });
    let mut volume = 60;
    let mut want: Option<i64> = None;
    let mut own_words = true;
    // The video's own subtitle that was put away.
    let mut away = None;
    let mut last = (false, false, -2, -2);
    loop {
        match rx.recv_timeout(Duration::from_millis(15)) {
            Ok(l) => {
                let (word, rest) = l.split_once(' ').unwrap_or((&l, ""));
                match word {
                    "open" => {
                        (want, away) = (None, None);
                        if let Err(e) = vlc.open(rest) {
                            fail(&mut out, &e);
                        }
                    }
                    "play" => {
                        // 6 is "ended": it starts again.
                        if vlc.int("libvlc_media_player_get_state") == 6 {
                            vlc.int("libvlc_media_player_stop");
                            vlc.int("libvlc_media_player_play");
                        } else {
                            vlc.call("libvlc_media_player_set_pause", 0);
                        }
                    }
                    "pause" => vlc.call("libvlc_media_player_set_pause", 1),
                    "seek" => want = rest.parse().ok(),
                    "volume" => volume = rest.parse().unwrap_or(volume),
                    "words" => own_words = rest != "off",
                    "stop" => {
                        vlc.int("libvlc_media_player_stop");
                    }
                    // Leaving at once is the one sure way out of a stuck decoder.
                    "quit" => std::process::exit(0),
                    _ => {}
                }
                continue;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            // The app is gone.
            Err(_) => std::process::exit(0),
        }
        // Playing or paused: before that a place in the video is forgotten.
        let open = matches!(vlc.int("libvlc_media_player_get_state"), 3 | 4);
        if open && let Some(t) = want.take() {
            vlc.seek(t);
        }
        if open {
            let shows = vlc.int("libvlc_video_get_spu");
            if !own_words && shows >= 0 {
                away = Some(shows);
                vlc.call("libvlc_video_set_spu", -1);
            } else if own_words && let Some(n) = away.take() {
                vlc.call("libvlc_video_set_spu", n);
            }
        }
        if vlc.int("libvlc_audio_get_volume") != volume {
            vlc.call("libvlc_audio_set_volume", volume);
        }
        let state = vlc.int("libvlc_media_player_get_state");
        let now = (state == 3, state == 6, vlc.long("libvlc_media_player_get_time"), vlc.long("libvlc_media_player_get_length"));
        if state == 7 {
            fail(&mut out, "VLC can't play this file");
            std::thread::sleep(Duration::from_millis(300));
        }
        let mut ok = Ok(());
        if now != last {
            last = now;
            let mut b = vec![b'S', u8::from(now.0), u8::from(now.1)];
            b.extend(now.2.max(0).to_le_bytes());
            b.extend(now.3.max(0).to_le_bytes());
            ok = out.write_all(&b);
        }
        let frame = vlc.screen.out.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some((w, h, data)) = frame {
            ok = ok.and_then(|()| out.write_all(b"F")).and_then(|()| out.write_all(&w.to_le_bytes())).and_then(|()| out.write_all(&h.to_le_bytes())).and_then(|()| out.write_all(&data));
        }
        if ok.and_then(|()| out.flush()).is_err() {
            std::process::exit(0);
        }
    }
}
