//! How far a machine is while it is made. What nobody can measure is guessed from the time it usually takes.

use std::time::Instant;

use serde::Serialize;
use ts_rs::TS;

/// A step, and how many seconds it usually takes.
pub type Plan = &'static [(&'static str, u32)];

pub const OPENING: &str = "Opening the Windows image";
pub const DISK: &str = "Creating the disk";
pub const UNPACKING: &str = "Unpacking Windows";
pub const BOOT: &str = "Making the disk start and adding Residue";
pub const MACHINE: &str = "Creating the machine";
pub const FIRST: &str = "First start: Windows finds its devices";
pub const SETUP: &str = "Windows sets itself up";
pub const AGAIN: &str = "Restarting and signing in";
pub const UPDATING: &str = "Replacing the programs inside";
pub const STARTING: &str = "Starting Windows";
pub const QUIET: &str = "Waiting until Windows is quiet";
pub const READING: &str = "Reading the clean state";
pub const KEEPING: &str = "Saving the clean state";

pub const MAKE: Plan = &[(OPENING, 15), (DISK, 8), (UNPACKING, 310), (BOOT, 6), (MACHINE, 6), (FIRST, 190), (SETUP, 100), (AGAIN, 50), (QUIET, 180), (READING, 30), (KEEPING, 40)];
pub const UPDATE: Plan = &[(UPDATING, 60), (STARTING, 90), (QUIET, 180), (READING, 60), (KEEPING, 60)];
pub const REMOVE: Plan = &[("Deleting the machine", 30)];

/// What is being made, and how far it is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Making {
    pub is_busy: bool,
    pub step: String,
    /// What exactly happens in it now.
    pub detail: String,
    /// Of everything, from 0 to 99.
    pub percent: u8,
    /// Since it began.
    pub seconds: u32,
    pub steps: Vec<MakingStep>,
    /// The one it is at.
    pub at: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct MakingStep {
    pub name: String,
    /// How long it took, or takes so far.
    pub seconds: u32,
}

#[derive(Debug)]
pub struct Work {
    plan: Plan,
    /// When each step began, up to the one it is at.
    begun: Vec<Instant>,
    /// From 0 to 1, if somebody knows.
    share: Option<f64>,
    detail: String,
    /// Shown in place of the step, for what is not in the plan.
    instead: Option<String>,
}

impl Work {
    pub fn new(plan: Plan) -> Self {
        Self { plan, begun: vec![Instant::now()], share: None, detail: String::new(), instead: None }
    }

    /// Goes on to a step. It never goes back.
    pub fn turn_to(&mut self, step: &str) {
        self.instead = None;
        let Some(to) = self.plan.iter().position(|(name, _)| *name == step).filter(|to| *to >= self.begun.len()) else { return };
        self.begun.resize(to + 1, Instant::now());
        (self.share, self.detail) = (None, String::new());
    }

    pub fn say(&mut self, detail: String) {
        self.detail = detail;
    }

    pub fn measured(&mut self, share: f64) {
        self.share = Some(share.clamp(0.0, 1.0));
    }

    pub fn instead(&mut self, text: &str) {
        self.instead = Some(text.into());
        self.detail.clear();
    }

    /// Nothing is in the way any more.
    pub fn goes_on(&mut self) {
        self.instead = None;
    }

    /// Whether it is at a step in which only Windows itself does something.
    pub fn is_waiting(&self) -> bool {
        [FIRST, SETUP, AGAIN, STARTING].contains(&self.plan[self.begun.len() - 1].0)
    }

    pub fn now(&self) -> Making {
        let at = self.begun.len() - 1;
        let (name, usual) = self.plan[at];
        let since = self.begun[at].elapsed().as_secs_f64();
        // A guess gets slower and slower instead of reaching the end too early.
        let share = self.share.unwrap_or_else(|| (1.0 - (-1.2 * since / f64::from(usual)).exp()).min(0.95));
        let before: u32 = self.plan[..at].iter().map(|(_, usual)| usual).sum();
        let all: u32 = self.plan.iter().map(|(_, usual)| usual).sum();
        let steps = self.plan.iter().enumerate().map(|(place, (name, _))| {
            let seconds = self.begun.get(place).map_or(0, |begun| self.begun.get(place + 1).map_or_else(|| begun.elapsed(), |next| next.duration_since(*begun)).as_secs() as u32);
            MakingStep { name: (*name).into(), seconds }
        }).collect();
        Making {
            is_busy: true,
            step: self.instead.clone().unwrap_or_else(|| name.into()),
            detail: self.detail.clone(),
            percent: ((f64::from(before) + share * f64::from(usual)) / f64::from(all) * 100.0).min(99.0) as u8,
            seconds: self.begun[0].elapsed().as_secs() as u32,
            steps,
            at,
            error: None,
        }
    }
}

/// "7.1 of 16.4 GB".
pub fn gigabytes(share: f64, all: u64) -> String {
    let all = all as f64 / (1u64 << 30) as f64;
    format!("{:.1} of {all:.1} GB", share * all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_forward_and_never_says_it_is_done() {
        let mut work = Work::new(MAKE);
        let mut last = work.now().percent;
        assert_eq!(last, 0);
        work.turn_to(UNPACKING);
        for share in [0.0, 0.5, 1.0, 7.0] {
            work.measured(share);
            work.say(gigabytes(share.min(1.0), 16 << 30));
            let now = work.now();
            assert!(now.percent >= last && now.step == UNPACKING, "{now:?}");
            last = now.percent;
        }
        assert_eq!(work.now().detail, "16.0 of 16.0 GB");
        for (step, _) in &MAKE[3..] {
            work.turn_to(step);
            let now = work.now();
            assert!(now.percent >= last && now.detail.is_empty() && now.steps[now.at].name == *step, "{now:?}");
            last = now.percent;
        }
        work.measured(1.0);
        assert_eq!(work.now().percent, 99);
        // An old message does not lead back, and what is not planned changes nothing.
        work.turn_to(DISK);
        work.turn_to("something else");
        assert_eq!(work.now().step, KEEPING);
        work.instead("Cleaning up");
        assert_eq!((work.now().step.as_str(), work.now().at), ("Cleaning up", MAKE.len() - 1));
    }
}
