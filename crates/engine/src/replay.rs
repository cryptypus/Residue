//! How it was at one moment of a recording.

use std::collections::HashMap;

use serde::Serialize;
use ts_rs::TS;

use crate::{lists::Row, timeline::{PER_SECOND, Participant, SIZE, Slot, Timeline, show}};

const LAST: usize = 30;
/// Steps of the last second that are counted.
const MOST: usize = 1 << 16;

/// A process that runs at that moment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Alive {
    /// "app.exe 77"
    pub name: String,
    pub path: String,
    /// Steps in the last second.
    pub busy: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Moment {
    /// Microseconds from the first to the last step.
    #[ts(type = "number")]
    pub length: u64,
    /// Steps until then.
    pub steps: usize,
    pub alive: Vec<Alive>,
    /// Processes that have ended by then.
    pub ended: usize,
    /// The newest first.
    pub last: Vec<Row>,
}

impl Timeline {
    /// How many steps came until then.
    fn until(&self, time: u64) -> usize {
        let (mut from, mut to) = (0, self.len());
        while from < to {
            let middle = from + (to - from) / 2;
            let bytes = self.read_rows(middle, middle + 1);
            if bytes.len() == SIZE && Slot::read(&bytes).time <= time { from = middle + 1 } else { to = middle }
        }
        from
    }

    /// `time` in microseconds since the start.
    pub fn moment(&self, time: u64) -> Option<Moment> {
        let time = time.saturating_mul(PER_SECOND / 1_000_000);
        let steps = self.until(time);
        let recent = time.checked_sub(PER_SECOND).map_or(0, |time| self.until(time)).max(steps.saturating_sub(MOST));
        let mut busy: HashMap<u16, usize> = HashMap::new();
        for bytes in self.read_rows(recent, steps).chunks_exact(SIZE) {
            *busy.entry(Slot::read(bytes).process).or_default() += 1;
        }
        let mut digest = self.digest.lock().ok()?;
        let names = self.names.read().ok()?;
        digest.update(self, &names);
        let (mut alive, mut ended) = (Vec::new(), 0);
        for (place, process) in names.about.processes.iter().enumerate().filter(|(_, process)| process.id != 0) {
            match digest.span(place) {
                (Some(began), last) if began <= time => {
                    if last.is_some_and(|last| last <= time) {
                        ended += 1;
                    } else {
                        alive.push(Alive { name: Participant::label(process), path: process.path.clone(), busy: busy.get(&(place as u16)).copied().unwrap_or(0) });
                    }
                }
                _ => {}
            }
        }
        let from = steps.saturating_sub(LAST);
        let mut last: Vec<Row> = self.read_rows(from, steps).chunks_exact(SIZE).enumerate().map(|(place, bytes)| Row { index: from + place, data: show(&Slot::read(bytes), &names) }).collect();
        last.reverse();
        Some(Moment { length: self.length(), steps, alive, ended, last })
    }
}
