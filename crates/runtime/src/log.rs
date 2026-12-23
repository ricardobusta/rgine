//! Bounded diagnostics for one session. Nothing is allocated until a record is written.
use serde::Serialize;
use std::{collections::VecDeque, fmt};

const CAPACITY: usize = 256;
/// Repeats are merged with a match among the newest records, so scripts that
/// print a few lines on every tick do not push older messages out.
const MERGE_WINDOW: usize = 16;
pub(crate) const MAX_MESSAGE: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Debug,
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, Serialize)]
pub struct Record {
    pub level: Level,
    /// Scene and tick of the latest occurrence.
    pub scene: String,
    pub tick: u64,
    /// Script path and line, or the engine system that wrote the record.
    pub source: String,
    pub message: String,
    pub count: u64,
    #[serde(skip)]
    sequence: u64,
}

impl fmt::Display for Record {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let level = match self.level {
            Level::Debug => "DEBUG",
            Level::Info => "INFO",
            Level::Warning => "WARN",
            Level::Error => "ERROR",
        };
        write!(
            out,
            "{level} [{} tick {}] {}: {}",
            self.scene, self.tick, self.source, self.message
        )?;
        if self.count > 1 {
            write!(out, " (x{})", self.count)?;
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct Log {
    records: VecDeque<Record>,
    sequence: u64,
    discarded: u64,
}

impl Log {
    pub fn write(&mut self, level: Level, scene: &str, tick: u64, source: &str, message: &str) {
        let message = shorten(message);
        if let Some(record) = self
            .records
            .iter_mut()
            .rev()
            .take(MERGE_WINDOW)
            .find(|r| r.level == level && r.source == source && r.message == message)
        {
            record.count += 1;
            record.tick = tick;
            if record.scene != scene {
                record.scene = scene.to_owned();
            }
            // Followers see a repeated record again at 10, 100, 1000...
            if is_power_of_ten(record.count) {
                self.sequence += 1;
                record.sequence = self.sequence;
            }
            return;
        }
        if self.records.capacity() == 0 {
            self.records.reserve_exact(CAPACITY);
        }
        if self.records.len() == CAPACITY {
            self.records.pop_front();
            self.discarded += 1;
        }
        self.sequence += 1;
        self.records.push_back(Record {
            level,
            scene: scene.to_owned(),
            tick,
            source: source.to_owned(),
            message: message.to_owned(),
            count: 1,
            sequence: self.sequence,
        });
    }

    pub fn records(&self) -> impl DoubleEndedIterator<Item = &Record> + ExactSizeIterator {
        self.records.iter()
    }

    /// Older records replaced after the buffer filled.
    pub fn discarded(&self) -> u64 {
        self.discarded
    }

    /// Records written after `cursor`, which moves to the newest one.
    pub fn follow(&self, cursor: &mut u64) -> impl Iterator<Item = &Record> {
        let after = std::mem::replace(cursor, self.sequence);
        // Players call this on every frame, and most frames write nothing.
        let search = if after == self.sequence {
            0
        } else {
            self.records.len()
        };
        self.records
            .iter()
            .take(search)
            .filter(move |r| r.sequence > after)
    }
}

/// A failure together with the messages logged before it.
#[derive(Debug)]
pub struct LoggedError {
    pub error: anyhow::Error,
    pub log: String,
}

impl fmt::Display for LoggedError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            out,
            "{:#}\nLog before the failure:\n{}",
            self.error, self.log
        )
    }
}

impl std::error::Error for LoggedError {}

/// Records quoted in a failure, newest last.
const QUOTED: usize = 20;

impl LoggedError {
    pub fn attach(error: anyhow::Error, log: &Log) -> anyhow::Error {
        if log.records.is_empty() || error.is::<Self>() {
            return error;
        }
        let skip = log.records.len().saturating_sub(QUOTED);
        let lines: Vec<_> = log.records().skip(skip).map(Record::to_string).collect();
        Self {
            error,
            log: lines.join("\n"),
        }
        .into()
    }
}

fn is_power_of_ten(mut value: u64) -> bool {
    while value > 1 && value.is_multiple_of(10) {
        value /= 10;
    }
    value == 1
}

/// Cut long text at a character boundary.
pub(crate) fn shorten(text: &str) -> &str {
    if text.len() <= MAX_MESSAGE {
        return text;
    }
    let mut end = MAX_MESSAGE;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_merge_and_old_records_leave_first() {
        let mut log = Log::default();
        for tick in 1..=100 {
            log.write(Level::Info, "room", tick, "a.rhai:1", "left");
            log.write(Level::Debug, "room", tick, "a.rhai:2", "right");
        }
        let counts: Vec<_> = log.records().map(|r| (r.count, r.tick)).collect();
        assert_eq!(counts, [(100, 100), (100, 100)]);
        for n in 0..CAPACITY {
            log.write(Level::Info, "room", 101, "a.rhai:3", &n.to_string());
        }
        assert_eq!((log.records().len(), log.discarded()), (CAPACITY, 2));
        assert_eq!(log.records().next().unwrap().message, "0");
    }

    #[test]
    fn followers_see_each_record_and_sparse_repeats() {
        let mut log = Log::default();
        let mut cursor = 0;
        let mut seen = Vec::new();
        for tick in 1..=150 {
            log.write(Level::Info, "room", tick, "a.rhai:1", "again");
            seen.extend(log.follow(&mut cursor).map(|r| r.count));
        }
        assert_eq!(seen, [1, 10, 100]);
    }

    #[test]
    fn long_text_is_cut_between_characters() {
        let text = "é".repeat(MAX_MESSAGE);
        assert_eq!(shorten(&text).len(), MAX_MESSAGE);
        assert_eq!(shorten(&format!("a{text}")).len(), MAX_MESSAGE - 1);
    }
}
