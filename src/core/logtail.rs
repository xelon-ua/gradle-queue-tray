//! The output of a job, read piece by piece while it grows. Only the end of a long one.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

/// How much of the end of a long log is read.
pub const LIMIT: u64 = 1 << 20;

/// The log is not there any more: finished jobs are removed after a week.
#[derive(Debug, PartialEq, Eq)]
pub struct Gone;

pub struct LogTail {
    path: PathBuf,
    limit: u64,
    offset: Option<u64>,
    /// The start of a line, or of a character, whose end is still to come.
    rest: Vec<u8>,
    /// The beginning of the log was left out.
    pub skipped: bool,
}

impl LogTail {
    pub fn new(path: PathBuf) -> LogTail {
        LogTail::with_limit(path, LIMIT)
    }

    pub fn with_limit(path: PathBuf, limit: u64) -> LogTail {
        LogTail { path, limit, offset: None, rest: Vec::new(), skipped: false }
    }

    /// What is new, without the colours of a terminal. `at_end`: nothing will follow, so the last line is
    /// given as it is.
    pub fn read(&mut self, at_end: bool) -> Result<String, Gone> {
        let mut file = File::open(&self.path).map_err(|_| Gone)?;
        let size = file.metadata().map_err(|_| Gone)?.len();
        // A log that got shorter is another log.
        if self.offset.is_some_and(|offset| offset > size) {
            self.offset = None;
            self.rest.clear();
        }
        let mut from = self.offset.unwrap_or(0);
        let mut cut = false;
        if size - from > self.limit {
            from = size - self.limit;
            self.rest.clear();
            self.skipped = true;
            cut = true;
        }
        let mut data = Vec::new();
        file.seek(SeekFrom::Start(from)).map_err(|_| Gone)?;
        file.take(self.limit).read_to_end(&mut data).map_err(|_| Gone)?;
        self.offset = Some(from + data.len() as u64);
        if cut {
            if let Some(end) = data.iter().position(|b| *b == b'\n') {
                data.drain(..=end);
            }
        }
        self.rest.extend_from_slice(&data);
        // A line is shown when it is whole; one without an end, a progress bar for example, after a while.
        let end = if at_end || self.rest.len() > 1 << 16 {
            self.rest.len()
        } else {
            match self.rest.iter().rposition(|b| *b == b'\n') {
                Some(end) => end + 1,
                None => return Ok(String::new()),
            }
        };
        let text = String::from_utf8_lossy(&self.rest[..end]).into_owned();
        self.rest.drain(..end);
        Ok(plain(&text))
    }
}

/// Without the escape sequences of a terminal, and with the line ends of a text box of Windows.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.peek() {
                // CSI: parameters, then one letter.
                Some('[') => {
                    chars.next();
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                // OSC: up to a bell or ESC \.
                Some(']') => {
                    chars.next();
                    while let Some(c) = chars.next() {
                        if c == '\u{7}' {
                            break;
                        }
                        if c == '\u{1b}' {
                            chars.next_if_eq(&'\\');
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\r' => {
                chars.next_if_eq(&'\n');
                out.push('\n');
            }
            c => out.push(c),
        }
    }
    out
}
