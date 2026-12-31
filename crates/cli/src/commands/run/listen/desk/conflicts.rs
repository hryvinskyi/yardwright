//! Whether the work of a run conflicts with its base, reckoned aside for as long as that takes: the base
//! may have to be fetched first, and the listener has others to answer meanwhile.

use std::collections::BTreeMap;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use yw_domain::run::RunReason;
use yw_domain::run::conflicts::BaseConflicts;
use yw_run::RunKey;

use super::super::super::work::conflicts::{ToMerge, reckoned, to_merge, trees_to_reckon};
use super::Desk;

/// How long the result of a reckoning is told. The base may have moved since.
const TOLD_FOR: Duration = Duration::from_secs(60);

impl Desk {
    /// Whether the work of `run` conflicts with its base.
    pub(super) fn conflicts_of(&mut self, run: &RunKey) -> BaseConflicts {
        let Some(record) = self.runs.record(run) else {
            return unknown("What its machine wrote down of the run cannot be read there.");
        };
        let merge = match to_merge(&record) {
            Ok(merge) => merge,
            Err(failure) => return unknown(&failure.message),
        };
        let trees = trees_to_reckon(&record);
        self.reckonings
            .of(run, merge, Instant::now(), move |merge| {
                reckoned(&trees, merge).unwrap_or_else(|failure| unknown(&failure.message))
            })
    }
}

/// The latest reckoning of each run.
#[derive(Debug, Default)]
pub(super) struct Reckonings(BTreeMap<RunKey, Reckoning>);

#[derive(Debug)]
struct Reckoning {
    of: ToMerge,
    stands: Stands,
}

#[derive(Debug)]
enum Stands {
    /// It is under way since then, and answers with how long it took.
    UnderWay(JoinHandle<(BaseConflicts, Duration)>, Instant),
    Ended(BaseConflicts, Instant),
}

impl Reckonings {
    /// What is known `now` of what `run` is to merge. When that is nothing, or old, it is reckoned, one
    /// reckoning of a run at a time. Why it could not be is told once.
    fn of(
        &mut self,
        run: &RunKey,
        merge: ToMerge,
        now: Instant,
        reckon: impl FnOnce(&ToMerge) -> BaseConflicts + Send + 'static,
    ) -> BaseConflicts {
        if let Some(latest) = self.0.remove(run) {
            let of = latest.of;
            let (told, at) = match latest.stands {
                Stands::UnderWay(under_way, since) if !under_way.is_finished() => {
                    let stands = Stands::UnderWay(under_way, since);
                    self.0.insert(run.clone(), Reckoning { of, stands });
                    return BaseConflicts::Reckoning;
                }
                Stands::UnderWay(ended, since) => match ended.join() {
                    Ok((told, took)) => (told, since + took),
                    Err(_) => {
                        let why = "Whether the work conflicts with its base could not be reckoned.";
                        (unknown(why), now)
                    }
                },
                Stands::Ended(told, at) => (told, at),
            };
            if of == merge && now.saturating_duration_since(at) < TOLD_FOR {
                if !matches!(told, BaseConflicts::Unknown { .. }) {
                    let stands = Stands::Ended(told.clone(), at);
                    self.0.insert(run.clone(), Reckoning { of, stands });
                }
                return told;
            }
        }
        let of = merge.clone();
        let under_way = thread::spawn(move || {
            let began = Instant::now();
            let told = reckon(&merge);
            (told, began.elapsed())
        });
        let stands = Stands::UnderWay(under_way, now);
        self.0.insert(run.clone(), Reckoning { of, stands });
        BaseConflicts::Reckoning
    }
}

fn unknown(why: &str) -> BaseConflicts {
    RunReason::of(why).map_or(BaseConflicts::Reckoning, |why| BaseConflicts::Unknown {
        why,
    })
}

#[cfg(test)]
#[path = "conflicts_tests.rs"]
mod tests;
