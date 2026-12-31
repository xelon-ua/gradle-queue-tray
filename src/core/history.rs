//! The load of the last minutes, for the graph. `gradleq watch` leaves keeping it to its reader.

use super::snapshot::Reading;

/// How far back the graph goes, in seconds.
pub const SPAN: f64 = 600.0;

/// Readings in the order they were taken, in stretches: between two stretches nothing was measured.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct History {
    stretches: Vec<Vec<Reading>>,
}

impl History {
    /// Take the readings of a line. `gap`: readings further apart than this many seconds do not belong
    /// together, the computer slept or the queue was not read.
    pub fn add(&mut self, readings: &[Reading], now: f64, gap: f64) {
        for reading in readings {
            let last = self.stretches.last().and_then(|s| s.last()).map(Reading::time);
            match last {
                // The first line of a restarted `watch` brings again what the queue has.
                Some(last) if reading.time() <= last => continue,
                Some(last) if reading.time() - last <= gap => self.stretches.last_mut().unwrap().push(*reading),
                _ => self.stretches.push(vec![*reading]),
            }
        }
        for stretch in &mut self.stretches {
            stretch.retain(|r| r.time() >= now - SPAN);
        }
        self.stretches.retain(|s| !s.is_empty());
    }

    pub fn stretches(&self) -> &[Vec<Reading>] {
        &self.stretches
    }

    pub fn is_empty(&self) -> bool {
        self.stretches.is_empty()
    }

    /// The reading that was taken nearest to this time.
    pub fn nearest(&self, time: f64) -> Option<Reading> {
        self.stretches.iter().flatten().min_by(|a, b| (a.time() - time).abs().total_cmp(&(b.time() - time).abs())).copied()
    }
}
