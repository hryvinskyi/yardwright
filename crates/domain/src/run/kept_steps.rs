//! What the server keeps of a run's steps, and how many it takes.

use super::step::RunStep;

/// How far the steps of a run were taken.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeptSteps {
    /// The number of the last step taken; every one before it was taken too. It stays once the steps
    /// are removed, so that none is taken twice.
    pub through: u64,
    /// How much text they hold together, in bytes.
    pub weight: u64,
    /// The run has as many as are kept of one, and no more are taken.
    pub full: bool,
    /// The run had steps, and none of them is kept here any more.
    pub removed: bool,
}

impl KeptSteps {
    /// The most steps kept of one run.
    pub const MAX_STEPS: u64 = 20_000;

    /// The most text kept of one run's steps, in bytes.
    pub const MAX_WEIGHT: u64 = 32 * 1024 * 1024;

    /// Takes those of `steps` that go on from the last one taken, up to the most kept of a run. A
    /// step already taken is passed over, and none is taken after a number that is missing: whoever
    /// sends them learns from [`Self::through`] where to go on.
    pub fn take(&mut self, steps: Vec<RunStep>) -> Vec<RunStep> {
        let mut taken = Vec::new();
        for step in steps {
            if step.seq <= self.through {
                continue;
            }
            if self.full || step.seq != self.through + 1 {
                break;
            }
            let weight = self.weight.saturating_add(step.weight());
            if step.seq > Self::MAX_STEPS || weight > Self::MAX_WEIGHT {
                self.full = true;
                break;
            }
            self.through = step.seq;
            self.weight = weight;
            self.removed = false;
            taken.push(step);
        }
        taken
    }
}

#[cfg(test)]
mod tests {
    use time::OffsetDateTime;

    use super::*;
    use crate::run::step::{RunStepBody, StepText};

    fn said(seq: u64, text: &str) -> RunStep {
        RunStep {
            seq,
            at: OffsetDateTime::UNIX_EPOCH,
            agent: None,
            session: None,
            turn: None,
            body: RunStepBody::Said {
                text: StepText::of(text),
                review: None,
            },
        }
    }

    fn numbers(steps: &[RunStep]) -> Vec<u64> {
        steps.iter().map(|step| step.seq).collect()
    }

    #[test]
    fn steps_are_taken_once_and_only_as_far_as_none_is_missing() {
        let mut kept = KeptSteps::default();
        for (sent, taken, through) in [
            (vec![2, 3], vec![], 0),
            (vec![1, 2], vec![1, 2], 2),
            (vec![1, 2, 3, 5], vec![3], 3),
            (vec![3], vec![], 3),
        ] {
            let steps = sent.iter().map(|&seq| said(seq, "Hi")).collect();
            assert_eq!(numbers(&kept.take(steps)), taken, "{sent:?}");
            assert_eq!(kept.through, through, "{sent:?}");
        }
    }

    #[test]
    fn a_run_past_the_most_kept_takes_no_more() {
        let last = KeptSteps::MAX_STEPS;
        let many = KeptSteps {
            through: last - 1,
            ..KeptSteps::default()
        };
        let heavy = KeptSteps {
            through: 7,
            weight: KeptSteps::MAX_WEIGHT - said(8, "Hi").weight(),
            ..KeptSteps::default()
        };
        for (mut kept, next) in [(many, last), (heavy, 8)] {
            let taken = kept.take(vec![said(next, "Hi"), said(next + 1, "Hi")]);
            assert_eq!(numbers(&taken), [next]);
            assert!(kept.full);
            assert_eq!(kept.through, next);
            assert_eq!(kept.take(vec![said(next + 1, "")]), []);
        }
    }
}
