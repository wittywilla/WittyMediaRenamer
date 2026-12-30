//! What passes between the parts: who asks for work, what is handed out, how it is going, what came of it. All of it is
//! plain data that could go over a network as it is. The one who does a job knows only [`Desk`], so it makes no
//! difference to it whether the desk is in the same program or on another computer.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::facts::Facts;
use crate::health::{Depth, Health};
use crate::recipe::{Hands, Recipe};

/// Changes when these types do. A worker with another one gets no work.
pub const VERSION: u32 = 1;

/// Someone who does jobs.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Worker {
    pub id: String,
    pub name: String,
    pub version: u32,
    /// In this program. Its checks are believed; those of others are done again.
    pub here: bool,
    /// What it can do now, one entry for each job it has room for.
    pub free: Vec<Hands>,
}

/// The right to do one job for a while. Each time a job is handed out the number is a new one, so whoever was thought
/// lost and comes back can't hand in anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Lease {
    pub job: i64,
    pub number: i64,
    /// Seconds since 1970. Each [`Beat`] moves it on.
    pub until: i64,
}

/// The file as it was when it was decided about.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Source {
    pub path: PathBuf,
    pub size: u64,
    pub modified: i64,
    pub print: String,
}

/// A job as it is handed out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ticket {
    pub lease: Lease,
    pub source: Source,
    pub facts: Facts,
    pub recipe: Recipe,
    /// The worker's own folder for this job. It writes nowhere else.
    pub work: PathBuf,
    /// A file that is damaged already isn't converted.
    pub check_first: Depth,
    /// Of the result.
    pub check_after: Depth,
    /// A result that grows past this can't be kept, so the worker may stop.
    pub most_bytes: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stage {
    #[default]
    Starting,
    CheckingFirst,
    Converting,
    Subtitles,
    CheckingResult,
    Placing,
}

impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Stage::Starting => "Starting",
            Stage::CheckingFirst => "Looking at the original",
            Stage::Converting => "Converting",
            Stage::Subtitles => "Taking subtitles out",
            Stage::CheckingResult => "Checking the result",
            Stage::Placing => "Putting it in place",
        }
    }
}

/// "I am still at it."
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Beat {
    pub lease: Lease,
    pub stage: Stage,
    /// 0 to 1, of this stage.
    pub done: f32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "kebab-case")]
pub enum Answer {
    GoOn {
        until: i64,
    },
    /// Stop at once and hand in [`End::Stopped`].
    Stop {
        why: String,
    },
}

/// A subtitle that was taken out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Side {
    pub file: PathBuf,
    /// What follows the video's name, with the ending: `.en.srt`.
    pub tail: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Product {
    /// In the ticket's own folder. Nothing, when the job was only to look.
    pub file: Option<PathBuf>,
    pub size: u64,
    pub sides: Vec<Side>,
    pub before: Option<Health>,
    pub after: Option<Health>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "end", rename_all = "kebab-case")]
pub enum End {
    Made {
        product: Product,
    },
    /// It worked, but the result isn't what the flow wants. Trying again would give the same.
    Refused {
        why: String,
    },
    /// The original is damaged, so it wasn't converted.
    Damaged {
        health: Health,
    },
    /// The original isn't what it was when it was decided about.
    Changed,
    Failed {
        why: String,
    },
    Stopped {
        why: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    pub lease: Lease,
    pub worker: String,
    /// How long it took.
    pub seconds: f64,
    pub end: End,
}

/// Where work comes from and goes to.
pub trait Desk: Sync {
    /// A job, if there is one this worker can do now.
    fn next(&self, w: &Worker) -> Result<Option<Ticket>, String>;
    fn beat(&self, b: &Beat) -> Result<Answer, String>;
    fn hand_in(&self, o: &Outcome) -> Result<(), String>;
}
