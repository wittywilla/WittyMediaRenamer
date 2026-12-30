//! Everything WittyMediaRenamer does, without a window: what a file is, what it should be called, and what goes with it.

pub mod chapters;
pub mod chars;
pub mod consoles;
pub mod convert;
pub mod detect;
pub mod companies;
pub mod estimate;
pub mod extract;
pub mod extras;
pub mod folder;
pub mod gaps;
pub mod games;
pub mod job;
pub mod lang;
pub mod log;
pub mod lookup;
pub mod metadata;
pub mod model;
pub mod naming;
pub mod near;
pub mod net;
pub mod pace;
pub mod probe;
pub mod record;
pub mod rename;
pub mod settings;
pub mod submatch;
pub mod subs;
pub mod template;
pub mod text;
pub mod titles;
pub mod tools;
pub mod vet;

/// `std::fs` for files on servers too.
pub use witty_netfs::disk;
pub use witty_netfs as netfs;
