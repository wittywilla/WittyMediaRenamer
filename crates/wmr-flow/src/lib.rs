//! Automatic conversion for WittyMediaRenamer: which files, what to do with them, and a queue that lasts. No window.
//!
//! - [`flow`] is what a person sets, [`decide`] what follows from it for a file, [`recipe`] what is done to it.
//! - [`office`] keeps the queue. It decides, hands out jobs and accepts results ([`accept`]).
//! - [`work`] does one job. It knows the office only as a [`hand::Desk`], so it could be on another computer.
//! - [`watch`] finds new files, [`engine`] runs all of it, [`figures`] sums it up, [`cli`] is for the command line.

pub mod accept;
pub mod cli;
pub mod decide;
pub mod engine;
pub mod facts;
pub mod figures;
pub mod flow;
pub mod hand;
pub mod health;
pub mod hours;
pub mod names;
pub mod office;
pub mod options;
pub mod places;
pub mod recipe;
mod store;
pub mod watch;
pub mod work;

pub use decide::Decision;
pub use engine::Engine;
pub use flow::{Do, Flow, Keep, When};
pub use office::{Folder, Office, Output, Rules, Running};

/// Seconds since 1970.
pub fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}
