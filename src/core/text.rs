//! How things are written, the same as in `gradleq status` and in gradle-queue-bar.

use super::snapshot::{Job, Snapshot};
use super::watch::Connection;

pub fn duration(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    if seconds < 60 {
        return format!("{seconds}s");
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        format!("{minutes}m{:02}s", seconds % 60)
    } else {
        format!("{}h{:02}m", minutes / 60, minutes % 60)
    }
}

/// With `~` for the home directory.
pub fn path(path: &str, home: &str) -> String {
    if home.is_empty() {
        return path.to_string();
    }
    let same = |a: &str, b: &str| if cfg!(windows) { a.eq_ignore_ascii_case(b) } else { a == b };
    if same(path, home) {
        return "~".to_string();
    }
    match path.get(..home.len()).zip(path.get(home.len()..)) {
        Some((start, rest)) if same(start, home) && rest.starts_with(['\\', '/']) => format!("~{rest}"),
        _ => path.to_string(),
    }
}

pub fn percent(value: f64) -> String {
    format!("{}%", value.round() as i64)
}

pub fn state(job: &Job) -> &str {
    if job.lost {
        "lost"
    } else if job.serving && job.state == "running" {
        "serving"
    } else {
        &job.state
    }
}

/// What there is to say about a job besides its state: why it waits, or how it ended.
pub fn note(job: &Job) -> String {
    if job.lost {
        return "its queue process died; cancel it to clean up".to_string();
    }
    if !job.is_finished() {
        return job.waiting.clone();
    }
    let how = match job.exit_code {
        Some(code) if job.reason.is_empty() => format!("exit code {code}"),
        // "cancelled" under the state "cancelled" says nothing.
        _ if job.reason == job.state => String::new(),
        _ => job.reason.clone(),
    };
    [how, pauses(job.pauses)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ")
}

pub fn pauses(count: u32) -> String {
    match count {
        0 => String::new(),
        1 => "paused once".to_string(),
        n => format!("paused {n} times"),
    }
}

/// The command of a job in a line.
pub fn command(job: &Job) -> String {
    job.command.join(" ")
}

/// The one state the icon has room for, with how many builds are in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    Trouble,
    Paused(u32),
    Queued(u32),
    Running(u32),
    Idle,
}

/// What the icon next to the clock tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Badge {
    pub running: u32,
    pub paused: u32,
    pub queued: u32,
    pub trouble: bool,
}

impl Badge {
    pub fn new(connection: &Connection, snapshot: Option<&Snapshot>) -> Badge {
        let mut badge = Badge { trouble: !matches!(connection, Connection::Live | Connection::Starting), ..Badge::default() };
        if badge.trouble {
            return badge;
        }
        for job in snapshot.map(|s| s.jobs.as_slice()).unwrap_or_default() {
            match job.state.as_str() {
                "running" => badge.running += 1,
                "paused" => badge.paused += 1,
                _ => badge.queued += 1,
            }
        }
        badge
    }

    /// What asks for a look comes first: a pause, then a build that waits. Builds that just run come last.
    pub fn shown(&self) -> Shown {
        match (self.trouble, self.paused, self.queued, self.running) {
            (true, ..) => Shown::Trouble,
            (_, 1.., ..) => Shown::Paused(self.paused),
            (_, _, 1.., _) => Shown::Queued(self.queued),
            (_, _, _, 1..) => Shown::Running(self.running),
            _ => Shown::Idle,
        }
    }

    /// For the tooltip.
    pub fn text(&self) -> String {
        if self.trouble {
            return "Gradle queue: no connection".to_string();
        }
        let counts: Vec<String> = [(self.running, "running"), (self.paused, "paused"), (self.queued, "queued")]
            .iter()
            .filter(|(count, _)| *count > 0)
            .map(|(count, what)| format!("{count} {what}"))
            .collect();
        format!("Gradle queue: {}", if counts.is_empty() { "no builds".to_string() } else { counts.join(", ") })
    }
}
