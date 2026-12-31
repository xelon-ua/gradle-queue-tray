//! `gradleq watch`, kept running: its lines as snapshots, and what became of it when it ended.

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use super::gradleq::Gradleq;
use super::snapshot::{parse, ParseError, Snapshot};

/// How long after `gradleq watch` has ended it is started again.
pub const RESTART: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Connection {
    /// No line yet.
    Starting,
    Live,
    /// There is no `gradleq`.
    NotFound,
    /// This `gradleq` has no `watch`.
    TooOld,
    /// Its lines are of a version this app does not know.
    TooNew,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Snapshot(Box<Snapshot>),
    /// `gradleq watch` has ended, or there is none. It is tried again.
    Ended(Connection),
}

/// After this many seconds without a line `gradleq watch` counts as stuck.
pub fn silence(every: u32) -> Duration {
    Duration::from_secs(3 * u64::from(every) + 10)
}

pub struct Watch {
    stop: Arc<AtomicBool>,
}

impl Watch {
    /// `find` is asked before every start: `gradleq` may be installed while the app runs.
    pub fn start(find: impl Fn() -> Option<Gradleq> + Send + 'static, every: u32, on: impl Fn(Event) + Send + 'static) -> Watch {
        Watch::start_with(find, every, RESTART, silence(every), on)
    }

    pub fn start_with(
        find: impl Fn() -> Option<Gradleq> + Send + 'static,
        every: u32,
        restart: Duration,
        silence: Duration,
        on: impl Fn(Event) + Send + 'static,
    ) -> Watch {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        thread::spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                let ended = match find() {
                    Some(gradleq) => run(&gradleq, every, silence, &stopped, &on),
                    None => Connection::NotFound,
                };
                if stopped.load(Ordering::Relaxed) {
                    break;
                }
                on(Event::Ended(ended));
                let mut waited = Duration::ZERO;
                while waited < restart && !stopped.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(50));
                    waited += Duration::from_millis(50);
                }
            }
        });
        Watch { stop }
    }

    /// No event comes after this. `gradleq watch` ends by itself when it finds its reader gone.
    pub fn stop(self) {}
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// One `gradleq watch` from its start to its end.
fn run(gradleq: &Gradleq, every: u32, silence: Duration, stop: &AtomicBool, on: &impl Fn(Event)) -> Connection {
    let spawned = gradleq.command(&["watch", "--every", &every.to_string()]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Connection::NotFound,
        Err(e) => return Connection::Failed(e.to_string()),
    };
    let (send, lines) = mpsc::channel();
    let stdout = child.stdout.take().expect("piped");
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            if line.map(|line| send.send(line).is_err()).unwrap_or(true) {
                break;
            }
        }
    });
    let mut errors = child.stderr.take().expect("piped");
    let said = thread::spawn(move || {
        let mut said = String::new();
        let _ = errors.read_to_string(&mut said);
        said
    });
    let mut waited = Duration::ZERO;
    let step = Duration::from_millis(100);
    let ended = loop {
        if stop.load(Ordering::Relaxed) {
            end(&mut child);
            return Connection::Starting;
        }
        match lines.recv_timeout(step) {
            Ok(line) if line.trim().is_empty() => {}
            Ok(line) => {
                waited = Duration::ZERO;
                match parse(&line) {
                    Ok(snapshot) => on(Event::Snapshot(Box::new(snapshot))),
                    Err(ParseError::UnknownVersion(_)) => break Some(Connection::TooNew),
                    Err(ParseError::Bad(why)) => {
                        break Some(Connection::Failed(format!("gradleq watch printed what is not a line of the queue: {why}")))
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                waited += step;
                if waited >= silence {
                    break Some(Connection::Failed(format!("gradleq watch printed nothing for {} seconds", silence.as_secs())));
                }
            }
            Err(RecvTimeoutError::Disconnected) => break None,
        }
    };
    if let Some(ended) = ended {
        end(&mut child);
        return ended;
    }
    let status = child.wait();
    let said = said.join().unwrap_or_default();
    if said.contains("invalid choice: 'watch'") {
        return Connection::TooOld;
    }
    let last = said.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or("").trim().trim_start_matches("gradleq: ");
    Connection::Failed(match (last.is_empty(), status) {
        (false, _) => last.to_string(),
        (true, Ok(status)) => format!("gradleq watch ended with {status}"),
        (true, Err(e)) => e.to_string(),
    })
}

/// With what it started: `gradleq` is a launcher, and the Python behind it would go on to its next line.
fn end(child: &mut Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}
