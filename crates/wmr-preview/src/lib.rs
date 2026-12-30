//! A small player to see what a file is.
//!
//! The window only knows [`Player`]. What plays now is VLC, in a process of its own: a broken file that takes VLC down
//! doesn't take the app with it. Another player, such as WittyMediaPlayer, takes its place by speaking the same few
//! words on its input and output (see [`remote`]), or by another [`Player`].

pub mod remote;
pub mod vlc;

use std::path::Path;

/// A picture, four bytes a point: red, green, blue, and one that isn't used.
#[derive(Debug, Clone, Default)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub playing: bool,
    /// In milliseconds.
    pub time: i64,
    pub length: i64,
    pub ended: bool,
    /// Why it can't play.
    pub problem: Option<String>,
}

pub trait Player: Send {
    fn name(&self) -> &str;
    fn open(&mut self, path: &Path);
    fn play(&mut self, on: bool);
    fn seek(&mut self, ms: i64);
    /// 0 to 100.
    fn volume(&mut self, percent: u8);
    /// Whether the video's own subtitles show.
    fn own_words(&mut self, on: bool);
    fn stop(&mut self);
    fn state(&self) -> State;
    /// The newest picture, once.
    fn frame(&mut self) -> Option<Frame>;
}
