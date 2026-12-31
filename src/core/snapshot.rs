//! A line of `gradleq watch`: the whole queue at one moment.

use serde::Deserialize;

/// The version of the lines this app reads. A newer one may have changed the meaning of a field.
pub const VERSION: u64 = 1;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Snapshot {
    pub time: f64,
    pub load: Option<Load>,
    #[serde(default)]
    pub readings: Vec<Reading>,
    pub limits: Limits,
    pub budget: Budget,
    #[serde(default)]
    pub on_battery: bool,
    #[serde(default)]
    pub jobs: Vec<Job>,
    #[serde(default)]
    pub finished: Vec<Job>,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Load {
    pub cpu: f64,
    pub mem: f64,
}

/// The time in seconds since 1970, then CPU and memory in percent.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Reading(pub f64, pub f64, pub f64);

impl Reading {
    pub fn time(&self) -> f64 {
        self.0
    }
    pub fn cpu(&self) -> f64 {
        self.1
    }
    pub fn mem(&self) -> f64 {
        self.2
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Limits {
    pub start_percent: f64,
    pub pause_percent: f64,
    #[serde(default)]
    pub settle_seconds: f64,
    /// How many builds may run now.
    pub budget: u32,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Budget {
    /// What was learned; `Limits::budget` may be lower, on battery for one.
    pub budget: u32,
    #[serde(default)]
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Job {
    pub id: u32,
    pub state: String,
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub dir: String,
    #[serde(default)]
    pub serving: bool,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub created: f64,
    #[serde(default)]
    pub started: Option<f64>,
    #[serde(default)]
    pub finished: Option<f64>,
    #[serde(default)]
    pub waiting: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub pauses: u32,
    /// The path of its log.
    #[serde(default)]
    pub output: String,
    /// Its queue process has died: nothing will change until somebody cancels it.
    #[serde(default)]
    pub lost: bool,
}

impl Job {
    pub fn is_finished(&self) -> bool {
        matches!(self.state.as_str(), "succeeded" | "failed" | "cancelled")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ParseError {
    /// The line is of a version this app does not know.
    UnknownVersion(u64),
    Bad(String),
}

#[derive(Deserialize)]
struct Head {
    version: u64,
}

pub fn parse(line: &str) -> Result<Snapshot, ParseError> {
    let head: Head = serde_json::from_str(line).map_err(|e| ParseError::Bad(e.to_string()))?;
    if head.version != VERSION {
        return Err(ParseError::UnknownVersion(head.version));
    }
    serde_json::from_str(line).map_err(|e| ParseError::Bad(e.to_string()))
}

/// Whether the output of a job may still grow, as far as the last line of the queue tells. With no line,
/// while `gradleq watch` is started again, it may.
pub fn may_grow(snapshot: Option<&Snapshot>, job: u32) -> bool {
    snapshot.is_none_or(|snapshot| snapshot.jobs.iter().any(|j| j.id == job))
}
