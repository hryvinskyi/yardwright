use std::sync::mpsc::{Sender, channel};
use std::thread;

use yw_domain::run::RunReason;
use yw_domain::run::starts::OfferedPulls;

use super::*;

/// What is found when the test says so, told apart by the reason in it.
fn found(why: &str) -> Starts {
    Starts {
        pulls: OfferedPulls::Unread {
            why: RunReason::parse(why).unwrap(),
        },
        branches: Vec::new(),
        all_branches: true,
        runs: Vec::new(),
        all_runs: true,
    }
}

/// Looks whose results the test gives.
#[derive(Default)]
struct Asked {
    looks: StartsLooks,
    begun: Vec<Sender<Starts>>,
}

impl Asked {
    fn asks(&mut self, sought: &str, now: Instant) -> Option<Starts> {
        let sought = (!sought.is_empty()).then(|| SoughtPull::parse(sought).unwrap());
        let begun = &mut self.begun;
        self.looks.of(sought.as_ref(), now, || {
            let (gives, given) = channel();
            begun.push(gives);
            move || given.recv().ok()
        })
    }

    /// Ends the look that was begun as the `nth` with this result.
    fn ends(&mut self, nth: usize, result: &Starts) {
        self.begun[nth].send(result.clone()).unwrap();
    }

    fn answer(&mut self, sought: &str, now: Instant) -> Starts {
        for _ in 0..1000 {
            if let Some(told) = self.asks(sought, now) {
                return told;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("{sought:?} has no answer");
    }
}

#[test]
fn each_thing_that_is_sought_is_looked_for_once_until_it_is_told() {
    let mut asked = Asked::default();
    let now = Instant::now();
    for _ in 0..3 {
        assert_eq!(asked.asks("", now), None);
        assert_eq!(asked.asks("12", now), None);
    }
    assert_eq!(asked.begun.len(), 2);
    asked.ends(1, &found("The one."));
    assert_eq!(asked.answer("12", now), found("The one."));
    asked.ends(0, &found("All."));
    assert_eq!(asked.answer("", now), found("All."));
    assert_eq!(asked.asks("", now), None);
    assert_eq!(asked.begun.len(), 3, "it is looked for anew");
}

/// Whoever asked for it does not wait any more, and who asks now is to have what is there now.
#[test]
fn what_nobody_was_told_in_time_is_looked_for_again() {
    let mut asked = Asked::default();
    let now = Instant::now();
    asked.asks("", now);
    asked.ends(0, &found("Old."));
    let later = now + Duration::from_secs(61);
    for _ in 0..1000 {
        assert_eq!(asked.asks("", later), None);
        if asked.begun.len() == 2 {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    asked.ends(1, &found("New."));
    assert_eq!(asked.answer("", later), found("New."));
}

#[test]
fn no_more_than_a_few_looks_are_under_way_and_the_others_have_their_turn_after_them() {
    let mut asked = Asked::default();
    let now = Instant::now();
    for sought in ["1", "2", "3", "4", "5"] {
        asked.asks(sought, now);
    }
    assert_eq!(asked.begun.len(), 4);
    asked.ends(0, &found("First."));
    asked.answer("1", now);
    asked.asks("5", now);
    assert_eq!(asked.begun.len(), 5);
}
