use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::thread;

use yw_domain::commit::CommitSha;
use yw_domain::review::PrRef;
use yw_domain::run::RunReason;

use super::*;

fn merge(own: &str) -> ToMerge {
    ToMerge {
        own: CommitSha::parse(&own.repeat(40)).unwrap(),
        pull: PrRef::parse("acme/widgets#7").unwrap(),
        base: "origin/main".to_owned(),
        moved_to: None,
    }
}

/// Reckonings whose results the test gives, and how many were begun.
struct Reckoned {
    reckonings: Reckonings,
    begun: Vec<Sender<BaseConflicts>>,
}

impl Reckoned {
    fn new() -> Self {
        Self {
            reckonings: Reckonings::default(),
            begun: Vec::new(),
        }
    }

    fn asked(&mut self, own: &str, now: Instant) -> BaseConflicts {
        let run = RunKey::parse("r-0123456789ab").unwrap();
        let (gives, given) = channel();
        let here = Arc::new(());
        let taken = Arc::clone(&here);
        let answer = self.reckonings.of(&run, merge(own), now, move |_| {
            let _taken = &taken;
            given.recv().unwrap()
        });
        // What is not begun is dropped at once.
        if Arc::strong_count(&here) > 1 {
            self.begun.push(gives);
        }
        answer
    }

    /// Ends the last one that was begun with `answer`, and asks until that is told.
    fn ends(&mut self, own: &str, now: Instant, answer: BaseConflicts) {
        self.begun.last().unwrap().send(answer.clone()).unwrap();
        while self.asked(own, now) != answer {
            thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn conflicts_are_reckoned_once_at_a_time_and_anew_for_another_commit_or_after_a_minute() {
    let mut runs = Reckoned::new();
    let now = Instant::now();
    for _ in 0..3 {
        assert_eq!(runs.asked("a", now), BaseConflicts::Reckoning);
    }
    assert_eq!(runs.begun.len(), 1);
    runs.ends("a", now, BaseConflicts::Unnamed);
    let minute = Duration::from_secs(60);
    assert_eq!(runs.asked("a", now + minute / 2), BaseConflicts::Unnamed);
    assert_eq!(runs.begun.len(), 1);

    assert_eq!(runs.asked("a", now + minute * 2), BaseConflicts::Reckoning);
    assert_eq!(runs.begun.len(), 2);
    runs.ends("a", now + minute * 2, BaseConflicts::None);
    assert_eq!(runs.asked("b", now + minute * 2), BaseConflicts::Reckoning);
    assert_eq!(runs.begun.len(), 3);
}

#[test]
fn why_conflicts_are_not_known_is_told_once_and_then_looked_at_again() {
    let mut runs = Reckoned::new();
    let now = Instant::now();
    runs.asked("a", now);
    let unknown = BaseConflicts::Unknown {
        why: RunReason::parse("The remote gave no answer.").unwrap(),
    };
    runs.ends("a", now, unknown);
    assert_eq!(runs.asked("a", now), BaseConflicts::Reckoning);
    assert_eq!(runs.begun.len(), 2);
}
