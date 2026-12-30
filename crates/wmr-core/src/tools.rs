//! The programs this one runs: FFmpeg, ffprobe and HandBrake. Those in the portable folder come first.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// What an installer leaves beside the program.
const NOTE: &str = "package-info.json";

static CHOSEN: LazyLock<Mutex<HashMap<String, PathBuf>>> = LazyLock::new(Mutex::default);

/// The folder the app is in. On macOS, the one that holds the `.app`.
pub fn home() -> PathBuf {
    let exe = std::env::current_exe().and_then(std::fs::canonicalize).unwrap_or_default();
    let dir = exe.parent().unwrap_or(Path::new(".")).to_path_buf();
    match exe.ancestors().find(|a| a.extension().is_some_and(|e| e == "app")) {
        Some(app) => app.parent().unwrap_or(&dir).to_path_buf(),
        None => dir,
    }
}

/// Whether an installer put this copy here. It leaves a note beside the program, and the portable folder has none.
pub fn installed() -> bool {
    let exe = std::env::current_exe().and_then(std::fs::canonicalize).unwrap_or_default();
    exe.parent().is_some_and(|d| d.join(NOTE).is_file() || d.join("../Resources").join(NOTE).is_file())
}

/// A program chosen in Settings; an empty path goes back to looking for it.
pub fn choose(name: &str, path: &str) {
    let mut m = CHOSEN.lock().unwrap_or_else(|e| e.into_inner());
    if path.trim().is_empty() {
        m.remove(name);
    } else {
        m.insert(name.into(), path.trim().into());
    }
}

/// Finds `ffmpeg`, `ffprobe` or `HandBrakeCLI`: chosen by hand, in the portable folder, then installed.
pub fn find(name: &str) -> Option<PathBuf> {
    if let Some(p) = CHOSEN.lock().unwrap_or_else(|e| e.into_inner()).get(name).filter(|p| p.is_file()) {
        return Some(p.clone());
    }
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let exe_dir = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
    let mut dirs = vec![home().join("tools"), home()];
    if let Some(d) = exe_dir {
        dirs.push(d.join("tools"));
        dirs.push(d.join("../Resources/tools"));
    }
    dirs.extend(std::env::var_os("PATH").iter().flat_map(std::env::split_paths));
    // An app opened from the Finder or a menu gets a short PATH.
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/snap/bin"].map(PathBuf::from));
    dirs.push("C:\\Program Files\\HandBrake".into());
    dirs.into_iter().map(|d| d.join(&file)).find(|p| p.is_file())
}

/// Whether the copy in use is the one in the portable folder.
pub fn is_bundled(p: &Path) -> bool {
    p.starts_with(home())
}

pub fn command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window
    }
    c.stdin(std::process::Stdio::null());
    c
}

/// A path that can't be taken for an option or a protocol. A file on a server gets an address on this computer that
/// reads it from there, so it is only for files to read.
pub fn arg_path(p: &Path) -> PathBuf {
    if witty_netfs::is_remote(p) {
        return witty_netfs::serve::url(p).map_or_else(|_| p.to_path_buf(), PathBuf::from);
    }
    if p.is_absolute() { p.to_path_buf() } else { Path::new(".").join(p) }
}

/// The kinds of file FFmpeg may take an input for. Playlists (`hls`, `dash`, `concat`, `sdp`, `imf`) aren't among them:
/// one named "Film.mkv" would have FFmpeg open other files and addresses, and put them in the result.
const FORMATS: &str = "matroska,webm,mov,mp4,m4a,3gp,3g2,mj2,avi,mpeg,mpegts,mpegtsraw,mpegvideo,m4v,h261,h263,h264,\
hevc,vvc,av1,obu,ivf,vc1,vc1test,flv,live_flv,asf,asf_o,rm,wtv,ogg,mp3,aac,ac3,ac4,eac3,dts,dtshd,truehd,mlp,flac,wav,\
w64,aiff,caf,iff,ape,wv,tta,tak,mpc,mpc8,dsf,au,amr,amrnb,amrwb,voc,oma,aa,aax,nut,mxf,gxf,dv,nsv,nuv,pva,ty,film_cpk,\
bink,smk,roq,psxstr,yuv4mpegpipe,gif,srt,ass,webvtt,microdvd,mpsub,subviewer,subviewer1,sami,sup,dvbsub";

/// What stands before an input of FFmpeg or ffprobe: which kinds of file it may be, and where it may read from.
pub fn input_guard(input: &Path) -> [&'static str; 4] {
    let from = if witty_netfs::is_remote(input) { "http,tcp" } else { "file" };
    ["-protocol_whitelist", from, "-format_whitelist", FORMATS]
}

/// Whether a file is a list of other files or addresses, whatever its name says. HandBrake can't be told to refuse
/// them.
pub fn is_playlist(p: &Path) -> bool {
    let mut head = Vec::new();
    let Ok(f) = crate::disk::File::open(p) else { return false };
    if f.take(4096).read_to_end(&mut head).is_err() {
        return false;
    }
    let text = String::from_utf8_lossy(&head).to_lowercase();
    let t = text.trim_start_matches(|c: char| c == '\u{feff}' || c.is_whitespace());
    ["#extm3u", "ffconcat", "v=0", "[playlist]", "<?xml", "<mpd", "<smil", "<asx", "[reference]"]
        .iter()
        .any(|m| t.starts_with(m))
}

/// Runs a program to its end, but no longer than `most`, and takes no more than `bytes` of what it says.
pub fn run(c: &mut Command, most: Duration, bytes: u64) -> std::io::Result<Output> {
    fn all(from: impl Read + Send + 'static, bytes: u64) -> std::thread::JoinHandle<(Vec<u8>, bool)> {
        std::thread::spawn(move || {
            let mut from = from;
            let mut out = Vec::new();
            let _ = from.by_ref().take(bytes).read_to_end(&mut out);
            // The rest is read and dropped, or the program would wait for ever.
            let more = std::io::copy(&mut from, &mut std::io::sink()).unwrap_or(0);
            (out, more > 0)
        })
    }
    let mut child = c.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let (Some(o), Some(e)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(std::io::Error::other("the program can't be listened to"));
    };
    let (o, e) = (all(o, bytes), all(e, 1 << 20));
    let end = Instant::now() + most;
    let mut nap = 1;
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "the program took too long, so it was ended",
            ));
        }
        std::thread::sleep(Duration::from_millis(nap));
        nap = (nap * 2).min(10);
    };
    let (stdout, more) = o.join().unwrap_or_default();
    let (stderr, _) = e.join().unwrap_or_default();
    if more {
        return Err(std::io::Error::other("the program said far too much"));
    }
    Ok(Output { status, stdout, stderr })
}

/// The last thing a program said, for a message.
pub fn last_line(stderr: &[u8]) -> String {
    let t = String::from_utf8_lossy(stderr);
    let l = t.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("FFmpeg failed");
    crate::text::printable(l).chars().take(400).collect()
}

/// The first line a program says about its version.
pub fn version(name: &str) -> Option<String> {
    let flag = if name == "HandBrakeCLI" { "--version" } else { "-version" };
    let out = run(command(&find(name)?).arg(flag), Duration::from_secs(20), 1 << 20).ok()?;
    let text = [out.stdout, out.stderr].concat();
    String::from_utf8_lossy(&text)
        .lines()
        .find(|l| l.to_lowercase().contains("version") || l.starts_with("HandBrake"))
        .map(|l| l.split(" Copyright").next().unwrap_or(l).trim().to_owned())
}
