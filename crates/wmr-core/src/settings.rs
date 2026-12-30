//! Settings, kept in a folder beside the app so that the whole of it can be carried on a stick.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::metadata::Mode;
use crate::template::Style;

pub const DATA_FOLDER: &str = "WittyMediaRenamer-data";

/// Which numbers and titles an anime or show is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TitleStyle {
    /// As the source gives it: usually the English one.
    #[default]
    English,
    /// Japanese in Latin letters.
    Romaji,
    /// In its own script.
    Original,
}

impl TitleStyle {
    pub const ALL: [TitleStyle; 3] = [TitleStyle::English, TitleStyle::Romaji, TitleStyle::Original];
    pub fn label(self) -> &'static str {
        match self {
            TitleStyle::English => "English (localized)",
            TitleStyle::Romaji => "Japanese, in Latin letters",
            TitleStyle::Original => "Original script",
        }
    }
}

/// How the window is arranged. Each draws the same list, questions and panels in another place, so words, buttons and what
/// they do are the same in all of them. Names of layouts that are gone lead to the first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Layout {
    /// A row for each title over its files, and what can be changed in a panel at the right.
    #[default]
    #[serde(alias = "titles", alias = "covers", alias = "compact", alias = "workbench", alias = "wide")]
    Side,
    /// The same, and what can be changed unfolds under the file.
    Row,
    /// The titles at the left, and the files of one of them beside it.
    Left,
}

impl Layout {
    pub const ALL: [Layout; 3] = [Layout::Side, Layout::Row, Layout::Left];
    pub fn label(self) -> &'static str {
        match self {
            Layout::Side => "Side panel",
            Layout::Row => "Edit in the list",
            Layout::Left => "Titles on the left",
        }
    }
    pub fn about(self) -> &'static str {
        match self {
            Layout::Side => "Issues and details open on the right",
            Layout::Row => "Issues and details open under the file",
            Layout::Left => "Pick a show or film, then see its files",
        }
    }
}

/// The colors of the window, each for dark and light. In the order of `THEMES` in `wmr-ui`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tint {
    #[default]
    Mint,
    Graphite,
    Teal,
    Indigo,
    Paper,
}

impl Tint {
    pub const ALL: [Tint; 5] = [Tint::Mint, Tint::Graphite, Tint::Teal, Tint::Indigo, Tint::Paper];
    pub fn label(self) -> &'static str {
        match self {
            Tint::Mint => "Mint",
            Tint::Graphite => "Graphite and blue",
            Tint::Teal => "Teal",
            Tint::Indigo => "Indigo",
            Tint::Paper => "Paper and red",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Remember {
    #[default]
    Ask,
    Always,
    Never,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub tmdb_key: String,
    pub tvdb_key: String,
    /// Only a TheTVDB subscriber's key needs one.
    pub tvdb_pin: String,
    /// Whole chapter lists, from chapterdb.net.
    pub chapterdb_key: String,
    pub opensubtitles_key: String,
    /// What OpenSubtitles gave after signing in. The password is never kept.
    pub opensubtitles_token: String,
    pub subdl_key: String,
    pub subsource_key: String,
    pub style: Style,
    /// What becomes of characters in names that most systems can't store.
    pub chars: crate::chars::Chars,
    /// A person's own patterns, by kind.
    pub patterns: BTreeMap<String, String>,
    /// Named presets of one's own, and the one in use when `style` is [`Style::Custom`].
    pub presets: Vec<crate::naming::Preset>,
    pub preset: String,
    /// The video format stays in the name as the old one writes it.
    pub keep_format: bool,
    /// Witty files say what the file was called before.
    pub keep_name: bool,
    pub metadata: Mode,
    pub artwork: bool,
    /// The story, the people and the like are saved. Off: only names, and the pictures if those are wanted.
    pub story: bool,
    /// Look for the logos of titles, networks, studios and labels, and keep them in the witty files.
    pub logos: bool,
    pub title_style: TitleStyle,
    /// Titles in other languages, for the witty files.
    pub other_titles: crate::titles::Others,
    /// Ask the other services too what they call a film.
    pub every_service: bool,
    /// Two-letter codes. Names of episodes are only asked for in these.
    pub title_languages: Vec<String>,
    /// Two-letter codes.
    pub subtitle_languages: Vec<String>,
    pub hearing_impaired: bool,
    /// The types wanted in each of these languages.
    pub subtitle_types: Vec<crate::submatch::Type>,
    /// How the text of saved subtitles looks; none for as the player likes.
    pub subtitle_look: Option<crate::submatch::Look>,
    /// Where renamed files go; empty for where they are.
    pub output: String,
    pub convert_output: String,
    pub ffmpeg: String,
    pub ffprobe: String,
    pub handbrake: String,
    pub read_streams: bool,
    pub light: bool,
    pub tint: Tint,
    pub layout: Layout,
    /// Rows with room for a poster and both names under each other.
    pub comfortable: bool,
    /// How much larger everything is drawn.
    pub text_size: f32,
    /// Keep the rename database.
    pub keep_history: bool,
    /// Write a `.wittymediarenamer` into each folder.
    pub record_files: bool,
    /// What to do with such files that are found.
    pub import_records: Remember,
    /// Where logs and crash reports go. Empty, or a folder that isn't there: beside the app.
    pub log_dir: String,
    /// Servers to reach by SMB, NFS, SFTP, FTP or WebDAV, with their passwords.
    pub sites: Vec<witty_netfs::Site>,
    /// How long to wait between files.
    pub pace: crate::pace::Choice,
    /// A person's own waits, by kind of place; the rest have [`crate::pace::Place::preset`].
    pub paces: BTreeMap<crate::pace::Place, crate::pace::Pace>,
    /// Search for the titles of files as soon as they are added.
    pub search_added: bool,
    /// Subtitles are found and saved in the same run as the names, where a match is sure.
    pub also_subtitles: bool,
    /// The same for chapters.
    pub also_chapters: bool,
    /// Offer a tutorial when a page is opened for the first time.
    pub tutorials: bool,
    /// These start by themselves then: chosen in the first run.
    pub tutorials_wanted: std::collections::BTreeSet<String>,
    /// Seen or passed over: not offered again.
    pub tutorials_seen: std::collections::BTreeSet<String>,
    /// The first-run pages were seen.
    pub set_up: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            tmdb_key: String::new(),
            tvdb_key: String::new(),
            tvdb_pin: String::new(),
            chapterdb_key: String::new(),
            opensubtitles_key: String::new(),
            opensubtitles_token: String::new(),
            subdl_key: String::new(),
            subsource_key: String::new(),
            style: Style::Witty,
            chars: Default::default(),
            patterns: BTreeMap::new(),
            presets: Vec::new(),
            preset: String::new(),
            keep_format: false,
            keep_name: true,
            metadata: Mode::Witty,
            artwork: true,
            story: true,
            logos: true,
            title_style: TitleStyle::English,
            other_titles: Default::default(),
            every_service: true,
            title_languages: Vec::new(),
            subtitle_languages: vec!["en".into()],
            hearing_impaired: false,
            subtitle_types: Vec::new(),
            subtitle_look: None,
            output: String::new(),
            convert_output: String::new(),
            ffmpeg: String::new(),
            ffprobe: String::new(),
            handbrake: String::new(),
            read_streams: true,
            light: false,
            tint: Tint::Mint,
            layout: Layout::Side,
            comfortable: false,
            text_size: 1.0,
            keep_history: true,
            record_files: true,
            import_records: Remember::Ask,
            log_dir: String::new(),
            sites: Vec::new(),
            pace: Default::default(),
            paces: BTreeMap::new(),
            search_added: true,
            also_subtitles: true,
            also_chapters: false,
            tutorials: true,
            tutorials_wanted: Default::default(),
            tutorials_seen: Default::default(),
            set_up: false,
        }
    }
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(".write-test");
    std::fs::create_dir_all(dir).is_ok() && std::fs::write(&probe, b"").is_ok() && {
        let _ = std::fs::remove_file(&probe);
        true
    }
}

static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Keeps everything in this folder instead. Only before anything else has asked.
pub fn use_data_dir(dir: &Path) -> bool {
    std::fs::create_dir_all(dir).is_ok() && DIR.set(dir.to_path_buf()).is_ok()
}

/// Where everything is kept: beside the app, or in the system's own place when an installer put the app there or its
/// folder can't be written.
pub fn data_dir() -> &'static Path {
    DIR.get_or_init(|| {
        if let Some(d) = std::env::var_os("WITTYMEDIARENAMER_DATA") {
            let d = PathBuf::from(d);
            let _ = std::fs::create_dir_all(&d);
            return d;
        }
        let beside = crate::tools::home().join(DATA_FOLDER);
        if !crate::tools::installed() && writable(&beside) {
            return beside;
        }
        let own = directories::ProjectDirs::from("com", "WittyWilla", "WittyMediaRenamer")
            .map_or_else(|| std::env::temp_dir().join(DATA_FOLDER), |d| d.data_dir().to_path_buf());
        let _ = std::fs::create_dir_all(&own);
        own
    })
}

pub fn is_portable() -> bool {
    data_dir().starts_with(crate::tools::home())
}

/// Writes a file whole or not at all. With `private`, only its owner can read it.
pub fn write_whole(path: &Path, data: &[u8], private: bool) -> std::io::Result<()> {
    write_file(path, data, private, true)
}

/// The same, for a file that can be made again: the disk may take its time. [`flush`] sees that it is there.
pub(crate) fn write_soon(path: &Path, data: &[u8], private: bool) -> std::io::Result<()> {
    write_file(path, data, private, false)
}

/// Writes many files, each whole or not at all, and waits for the disk only once for each lot of them. Gives those that
/// couldn't be written.
pub(crate) fn write_many(files: impl Iterator<Item = (PathBuf, Vec<u8>)>) -> Vec<(PathBuf, std::io::Error)> {
    let mut bad = Vec::new();
    let mut lot: Vec<(PathBuf, PathBuf)> = Vec::new();
    let close = |lot: &mut Vec<(PathBuf, PathBuf)>, bad: &mut Vec<(PathBuf, std::io::Error)>| {
        flush(&lot.iter().map(|(t, _)| t.clone()).collect::<Vec<_>>());
        for (tmp, path) in lot.drain(..) {
            if let Err(e) = std::fs::rename(&tmp, &path) {
                let _ = std::fs::remove_file(&tmp);
                bad.push((path, e));
            }
        }
    };
    for (path, data) in files {
        if witty_netfs::is_remote(&path) {
            bad.extend(crate::disk::write_whole(&path, &data).err().map(|e| (path, e)));
            continue;
        }
        let tmp = half_name(&path);
        match std::fs::write(&tmp, &data) {
            Ok(()) => lot.push((tmp, path)),
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                bad.push((path, e));
            }
        }
        if lot.len() >= 256 {
            close(&mut lot, &mut bad);
        }
    }
    close(&mut lot, &mut bad);
    bad
}

/// Waits until files are on the disk itself. Each has to wait its turn there, so several are asked for at once.
pub(crate) fn flush(files: &[PathBuf]) {
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..files.len().min(8) {
            s.spawn(|| {
                while let Some(p) = files.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    if !witty_netfs::is_remote(p) {
                        let f = std::fs::File::options().read(true).write(cfg!(windows)).open(p);
                        let _ = f.and_then(|f| crate::disk::to_disk(&f));
                    }
                }
            });
        }
    });
}

const HALF: &str = ".wmr-half-";

/// Takes away what a write that was cut short left in a folder.
pub(crate) fn clear_halves(dir: &Path) {
    if witty_netfs::is_remote(dir) {
        return;
    }
    let own = format!("{HALF}{}-", std::process::id());
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.starts_with(HALF) && n.ends_with(".tmp") && !n.starts_with(&own) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Short, however long the file's own name is, and another one for each write.
fn half_name(path: &Path) -> PathBuf {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    path.with_file_name(format!("{HALF}{}-{n}.tmp", std::process::id()))
}

fn write_file(path: &Path, data: &[u8], private: bool, sure: bool) -> std::io::Result<()> {
    use std::io::Write;
    if witty_netfs::is_remote(path) {
        return crate::disk::write_whole(path, data);
    }
    let mut o = std::fs::OpenOptions::new();
    // Always a new file: a link that someone left under the name would lead elsewhere.
    o.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let _ = private;
    let mut tmp = half_name(path);
    let mut made = o.open(&tmp);
    for _ in 0..100 {
        if !made.as_ref().is_err_and(|e| e.kind() == std::io::ErrorKind::AlreadyExists) {
            break;
        }
        // Left by an earlier run that had the same number.
        tmp = half_name(path);
        made = o.open(&tmp);
    }
    let mut f = made?;
    let done = f
        .write_all(data)
        .and_then(|()| if sure { crate::disk::to_disk(&f) } else { Ok(()) })
        .map(|()| drop(f))
        .and_then(|()| std::fs::rename(&tmp, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

impl Settings {
    /// Every subtitle each video should have.
    pub fn subtitle_wants(&self) -> Vec<crate::submatch::Want> {
        use crate::submatch::Type;
        // Before types could be chosen there was one tick for those with sounds.
        let old = [if self.hearing_impaired { Type::Sdh } else { Type::Full }];
        let types = if self.subtitle_types.is_empty() { &old[..] } else { &self.subtitle_types };
        crate::submatch::wants(&self.subtitle_languages, types)
    }

    pub fn load() -> Settings {
        let path = data_dir().join("settings.json");
        let mut s: Settings = match std::fs::read(&path) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|_| {
                // Kept, so nothing typed is lost.
                let _ = std::fs::rename(&path, path.with_extension("unreadable.json"));
                Settings::default()
            }),
            Err(_) => Settings::default(),
        };
        for (slot, var) in [
            (&mut s.tmdb_key, "TMDB_API_KEY"),
            (&mut s.tvdb_key, "TVDB_API_KEY"),
            (&mut s.opensubtitles_key, "OPENSUBTITLES_API_KEY"),
            (&mut s.subdl_key, "SUBDL_API_KEY"),
            (&mut s.subsource_key, "SUBSOURCE_API_KEY"),
        ] {
            if slot.is_empty()
                && let Ok(v) = std::env::var(var)
            {
                *slot = v;
            }
        }
        s.old_patterns();
        s.use_tools();
        s
    }

    /// What of the things found is saved.
    pub fn want(&self) -> crate::metadata::Want {
        crate::metadata::Want { info: self.story, pictures: self.artwork }
    }

    /// Whether the files get all that the services know.
    pub fn everything(&self) -> bool {
        self.artwork && self.logos && self.every_service && self.other_titles == crate::titles::Others::All
    }

    /// All that the services know, or only the usual details. Pictures have a choice of their own, and stay.
    pub fn set_everything(&mut self, on: bool) {
        self.artwork |= on;
        self.logos = on;
        self.every_service = on;
        self.other_titles = if on { crate::titles::Others::All } else { crate::titles::Others::None };
    }

    pub fn use_tools(&self) {
        crate::tools::choose("ffmpeg", &self.ffmpeg);
        crate::tools::choose("ffprobe", &self.ffprobe);
        crate::tools::choose("HandBrakeCLI", &self.handbrake);
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.use_tools();
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        write_whole(&data_dir().join("settings.json"), &json, true)
    }
}
