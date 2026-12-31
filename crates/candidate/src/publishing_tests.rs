//! How a publication is led. The outside and the ledger are played by one world, which outlives a run: a
//! publication that broke off goes on in a second run on what the first one left.

use std::cell::{Cell, RefCell};

use super::*;

/// How long the ledger holds a request for possibly at work.
const REQUEST_LASTS: u64 = 360;
const FOREVER: usize = usize::MAX;
const DENIED: &str = "another process leads";
const SILENT: &str = "no answer";

fn approved() -> Revision {
    Revision::parse("a".repeat(40)).unwrap()
}

fn another() -> Revision {
    Revision::parse("b".repeat(40)).unwrap()
}

fn seen_taken() -> Seen {
    Seen::Taken {
        reference: "request 7".to_owned(),
    }
}

fn seen_begun() -> Seen {
    Seen::Begun {
        reason: "half of it is there".to_owned(),
    }
}

fn seen_live() -> Seen {
    Seen::Live {
        version: "1.4.0".to_owned(),
        commit: Some(approved()),
    }
}

fn seen_failed() -> Seen {
    Seen::Failed {
        reason: "the disk is full".to_owned(),
    }
}

fn unreadable() -> Seen {
    Seen::Unknown {
        why: "not an answer".to_owned(),
    }
}

fn takes() -> Requested {
    Requested::Taken {
        reference: "request 7".to_owned(),
    }
}

fn refuses() -> Requested {
    Requested::Refused {
        reason: "releases are frozen".to_owned(),
    }
}

fn breaks_off() -> Requested {
    Requested::Unknown {
        why: "it was cut off".to_owned(),
    }
}

fn live() -> End {
    End::Live {
        version: "1.4.0".to_owned(),
        names_commit: true,
    }
}

fn failed() -> End {
    End::Failed(Fault::Said {
        reason: "the disk is full".to_owned(),
    })
}

fn refused() -> End {
    End::Refused {
        reason: "releases are frozen".to_owned(),
    }
}

/// When a person asks to stop.
#[derive(Clone, Copy)]
enum Stop {
    Never,
    /// While this call of the run is answered.
    During(&'static str),
    /// At this second.
    At(u64),
}

struct World {
    now: Cell<u64>,
    /// How long a run waits for a version to work.
    time_for: Cell<u64>,
    /// How long the program takes to look.
    look_takes: Cell<u64>,
    stop: Cell<Stop>,
    /// The calls of all runs but those that only read the ledger.
    calls: RefCell<Vec<&'static str>>,
    /// The seconds of each pause of the last run.
    waits: RefCell<Vec<u64>>,
    /// How many calls were made before the last run, and when it began.
    run_from: Cell<(usize, u64)>,
    /// What is seen outside, each from its second on.
    shows: RefCell<Vec<(u64, Seen)>>,
    /// What the program answers to a request, and what is seen so many seconds after it.
    reply: RefCell<(Requested, Vec<(u64, Seen)>)>,
    sameness: RefCell<Sameness>,
    asked_until: Cell<Option<u64>>,
    is_taken: Cell<bool>,
    facts: RefCell<Vec<Fact>>,
    /// The call that the ledger refuses.
    denies: Cell<&'static str>,
    /// The calls that it leaves without an answer, by how their names begin, and how many of them.
    ignores: Cell<(&'static str, usize)>,
    /// Whether the request of an earlier process arrives while the approved is compared.
    is_late_request_coming: Cell<bool>,
}

impl World {
    /// Nothing was asked for yet, and the program will answer so and show this so many seconds later.
    fn new(reply: Requested, shows: &[(u64, Seen)]) -> Self {
        Self {
            now: Cell::new(0),
            time_for: Cell::new(1800),
            look_takes: Cell::new(0),
            stop: Cell::new(Stop::Never),
            calls: RefCell::default(),
            waits: RefCell::default(),
            run_from: Cell::new((0, 0)),
            shows: RefCell::new(vec![(0, Seen::Absent)]),
            reply: RefCell::new((reply, shows.to_vec())),
            sameness: RefCell::new(Sameness::Same),
            asked_until: Cell::new(None),
            is_taken: Cell::new(false),
            facts: RefCell::default(),
            denies: Cell::new(""),
            ignores: Cell::new(("-", 0)),
            is_late_request_coming: Cell::new(false),
        }
    }

    /// The program takes a request, and the version works five seconds later.
    fn quick() -> Self {
        Self::new(takes(), &[(0, seen_taken()), (5, seen_live())])
    }

    /// `seen` is what the outside shows already.
    fn showing(self, seen: Seen) -> Self {
        self.shows.replace(vec![(0, seen)]);
        self
    }

    /// A request is recorded, and its time is up at this second.
    fn asked_until(self, second: u64) -> Self {
        self.asked_until.set(Some(second));
        self
    }

    fn taken(self) -> Self {
        self.is_taken.set(true);
        self
    }

    fn denying(self, call: &'static str) -> Self {
        self.denies.set(call);
        self
    }

    fn ignoring(self, calls: &'static str, count: usize) -> Self {
        self.ignores.set((calls, count));
        self
    }

    fn stopping(self, stop: Stop) -> Self {
        self.stop.set(stop);
        self
    }

    fn run(&self) -> Publication<&'static str> {
        self.run_from
            .set((self.calls.borrow().len(), self.now.get()));
        self.waits.borrow_mut().clear();
        let (mut outside, mut same, mut ledger, mut pauses) = (self, self, self, self);
        publish(
            &approved(),
            &mut outside,
            &mut same,
            &mut ledger,
            &mut pauses,
        )
    }

    /// The calls of the last run.
    fn calls(&self) -> Vec<&'static str> {
        self.calls.borrow()[self.run_from.get().0..].to_vec()
    }

    /// How often this was called in all runs.
    fn count(&self, call: &str) -> usize {
        self.calls
            .borrow()
            .iter()
            .filter(|one| **one == call)
            .count()
    }

    fn answer<T>(&self, call: &'static str, given: T) -> Result<T, LedgerError<&'static str>> {
        if self.denies.get() == call {
            return Err(LedgerError::Refused(DENIED));
        }
        let (ignored, left) = self.ignores.get();
        if left > 0 && call.starts_with(ignored) {
            self.ignores.set((ignored, left - 1));
            return Err(LedgerError::Silent(SILENT));
        }
        Ok(given)
    }

    fn seconds_left(&self) -> u64 {
        let until = self.asked_until.get().unwrap_or(0);
        until.saturating_sub(self.now.get())
    }

    fn stands(&self) -> Standing {
        if self.is_taken.get() {
            Standing::Taken
        } else if self.asked_until.get().is_some() {
            Standing::Asked {
                seconds_left: self.seconds_left(),
            }
        } else {
            Standing::Unasked
        }
    }
}

impl Outside for &World {
    fn publish(&mut self) -> Requested {
        self.calls.borrow_mut().push("publish");
        let (reply, shows) = self.reply.borrow().clone();
        let now = self.now.get();
        let shows = shows.into_iter().map(|(after, seen)| (now + after, seen));
        self.shows.borrow_mut().extend(shows);
        reply
    }

    fn published(&mut self) -> Seen {
        self.calls.borrow_mut().push("look");
        let shows = self.shows.borrow();
        let seen = shows.iter().rfind(|(from, _)| *from <= self.now.get());
        self.now.set(self.now.get() + self.look_takes.get());
        seen.unwrap().1.clone()
    }
}

impl Same for &World {
    fn compare(&mut self) -> Sameness {
        self.calls.borrow_mut().push("compare");
        if self.is_late_request_coming.take() {
            self.asked_until.set(Some(self.now.get() + REQUEST_LASTS));
        }
        self.sameness.borrow().clone()
    }
}

impl Ledger for &World {
    type Error = &'static str;

    fn begin(&mut self) -> Result<Standing, LedgerError<Self::Error>> {
        self.calls.borrow_mut().push("begin");
        self.answer("begin", self.stands())
    }

    fn standing(&mut self) -> Result<Standing, LedgerError<Self::Error>> {
        self.answer("standing", self.stands())
    }

    fn ask(&mut self) -> Result<Asking, LedgerError<Self::Error>> {
        self.calls.borrow_mut().push("ask");
        assert!(!self.is_taken.get(), "asked again for what was accepted");
        let seconds_left = self.seconds_left();
        if seconds_left > 0 {
            return Ok(Asking::NotYet { seconds_left });
        }
        if self.denies.get() != "ask" {
            // The request stays recorded when only the answer is lost.
            self.asked_until.set(Some(self.now.get() + REQUEST_LASTS));
        }
        self.answer("ask", Asking::Allowed)
    }

    fn record(&mut self, fact: &Fact) -> Result<(), LedgerError<Self::Error>> {
        let call = match fact {
            Fact::Absent => "record absent",
            Fact::Begun { .. } => "record begun",
            Fact::Taken { .. } => "record taken",
            Fact::Ended(_) => "record end",
        };
        self.calls.borrow_mut().push(call);
        self.answer(call, ())?;
        match fact {
            Fact::Absent => {
                assert!(!self.is_taken.get() && self.seconds_left() == 0);
                self.asked_until.set(None);
            }
            Fact::Taken { .. } => self.is_taken.set(true),
            Fact::Ended(End::Refused { .. }) => self.asked_until.set(None),
            Fact::Begun { .. } | Fact::Ended(End::Live { .. } | End::Failed(_)) => {}
        }
        self.facts.borrow_mut().push(fact.clone());
        Ok(())
    }
}

impl Pauses for &World {
    fn wait(&mut self, seconds: u64) {
        self.waits.borrow_mut().push(seconds);
        self.now.set(self.now.get() + seconds);
        assert!(self.now.get() < 100_000, "it never ends");
    }

    fn is_stopped(&self) -> bool {
        match self.stop.get() {
            Stop::Never => false,
            Stop::During(call) => self.calls().contains(&call),
            Stop::At(second) => self.now.get() >= second,
        }
    }

    fn is_time_up(&self) -> bool {
        self.now.get() - self.run_from.get().1 >= self.time_for.get()
    }
}

#[test]
fn the_program_is_asked_once_after_a_look_a_comparison_and_leave() {
    let world = World::quick();
    assert_eq!(world.run(), Publication::Ended(live()));
    assert_eq!(
        world.calls(),
        [
            "begin",
            "look",
            "compare",
            "ask",
            "publish",
            "record taken",
            "look",
            "record end"
        ]
    );
}

#[test]
fn without_proof_that_the_approved_is_still_the_same_nothing_is_asked_for() {
    let changed = vec!["change 12 has a new revision".to_owned()];
    let why = "the list of changes did not come".to_owned();
    let rows = [
        (
            Sameness::Changed {
                what: changed.clone(),
            },
            Publication::Outdated { what: changed },
        ),
        (
            Sameness::Unknown { why: why.clone() },
            Publication::NotCompared { why },
        ),
    ];
    for (sameness, outcome) in rows {
        let world = World::quick();
        world.sameness.replace(sameness);
        assert_eq!(world.run(), outcome);
        assert_eq!(world.calls(), ["begin", "look", "compare"]);
    }
}

#[test]
fn an_accepted_request_is_not_called_published_and_a_later_run_waits_for_its_version() {
    let world = World::new(takes(), &[(0, seen_taken()), (300, seen_live())]);
    world.time_for.set(250);
    let not_live = Publication::NotLive {
        reference: "request 7".to_owned(),
        is_recorded: true,
    };
    assert_eq!(world.run(), not_live);
    assert_eq!(*world.waits.borrow(), [10, 20, 40, 60, 60, 60]);
    assert_eq!(world.run(), Publication::Ended(live()));
    assert_eq!(world.count("publish"), 1);
}

#[test]
fn an_accepted_request_is_waited_for_while_the_program_gives_no_answer() {
    let shows = [(0, seen_taken()), (15, unreadable()), (600, seen_live())];
    let world = World::new(takes(), &shows);
    assert_eq!(world.run(), Publication::Ended(live()));
}

#[test]
fn how_it_ended_outside_is_recorded_and_told() {
    let version = "1.4.0".to_owned();
    let rows = [
        (
            Seen::Live {
                version: version.clone(),
                commit: Some(another()),
            },
            End::Failed(Fault::OtherCommit {
                version: version.clone(),
                commit: another(),
            }),
        ),
        (
            Seen::Live {
                version: version.clone(),
                commit: None,
            },
            End::Live {
                version,
                names_commit: false,
            },
        ),
        (seen_failed(), failed()),
    ];
    for (seen, end) in rows {
        let world = World::quick().showing(seen);
        assert_eq!(world.run(), Publication::Ended(end.clone()));
        assert_eq!(*world.facts.borrow(), [Fact::Ended(end)]);
    }
}

#[test]
fn a_refusal_of_the_program_is_kept_in_its_words_and_leaves_the_way_free() {
    let world = World::new(refuses(), &[]);
    assert_eq!(world.run(), Publication::Ended(refused()));
    assert_eq!(*world.facts.borrow(), [Fact::Ended(refused())]);
    world.reply.replace((takes(), vec![(0, seen_live())]));
    assert_eq!(world.run(), Publication::Ended(live()));
    assert_eq!(
        world.calls()[..5],
        ["begin", "look", "compare", "ask", "publish"]
    );
}

#[test]
fn a_run_that_broke_off_before_the_request_is_begun_anew() {
    let world = World::quick().stopping(Stop::During("compare"));
    assert_eq!(world.run(), Publication::Stopped);
    world.stop.set(Stop::Never);
    assert_eq!(world.run(), Publication::Ended(live()));
    assert_eq!(world.count("ask"), 1);
}

#[test]
fn a_request_that_never_reached_the_program_is_made_anew_once_its_time_is_up() {
    let world = World::quick().stopping(Stop::During("ask"));
    assert_eq!(world.run(), Publication::Stopped);
    assert_eq!(world.count("publish"), 0);
    world.stop.set(Stop::Never);
    assert_eq!(world.run(), Publication::Ended(live()));
    let mut calls = world.calls();
    calls.dedup();
    assert_eq!(
        calls,
        [
            "begin",
            "look",
            "record absent",
            "compare",
            "ask",
            "publish",
            "record taken",
            "look",
            "record end"
        ]
    );
    assert_eq!(world.waits.borrow().iter().sum::<u64>(), REQUEST_LASTS + 10);
}

#[test]
fn a_program_that_went_on_by_itself_is_not_asked_again() {
    let shows = [(200, seen_taken()), (400, seen_live())];
    let world = World::new(breaks_off(), &shows).stopping(Stop::During("publish"));
    assert_eq!(world.run(), Publication::Stopped);
    world.stop.set(Stop::Never);
    assert_eq!(world.run(), Publication::Ended(live()));
    assert_eq!(world.count("publish"), 1);
}

#[test]
fn what_was_begun_is_finished_without_a_comparison_once_the_time_of_the_request_is_up() {
    let world = World::quick().showing(seen_begun()).asked_until(100);
    assert_eq!(world.run(), Publication::Ended(live()));
    assert_eq!(world.count("compare"), 0);
    assert_eq!(*world.waits.borrow(), [10, 20, 40, 30, 10]);
}

#[test]
fn what_was_begun_is_finished_at_once_when_no_request_has_time_left() {
    let late = World::quick().showing(seen_begun()).asked_until(0);
    assert_eq!(late.run(), Publication::Ended(live()));
    assert_eq!(late.calls()[..4], ["begin", "look", "ask", "publish"]);
    // Nobody recorded that anything was asked for, so it is recorded that something is there.
    let unasked = World::quick().showing(seen_begun());
    assert_eq!(unasked.run(), Publication::Ended(live()));
    assert_eq!(
        unasked.calls()[..5],
        ["begin", "look", "record begun", "ask", "publish"]
    );
}

#[test]
fn a_look_that_began_while_the_request_had_time_left_proves_nothing() {
    let world = World::quick().asked_until(20);
    world.look_takes.set(30);
    assert_eq!(world.run(), Publication::Ended(live()));
    assert_eq!(
        world.calls()[..6],
        ["begin", "look", "look", "record absent", "compare", "ask"]
    );
}

#[test]
fn a_request_recorded_meanwhile_is_waited_for() {
    let world = World::quick();
    world.is_late_request_coming.set(true);
    world.shows.borrow_mut().push((200, seen_live()));
    assert_eq!(world.run(), Publication::Ended(live()));
    assert_eq!(world.count("publish"), 0);
}

#[test]
fn what_was_accepted_and_is_not_seen_any_more_is_not_known_and_never_asked_for_again() {
    let begun = Doubt::Begun {
        reason: "half of it is there".to_owned(),
    };
    let lost = [(0, seen_taken()), (15, Seen::Absent)];
    let rows = [
        (World::quick().asked_until(0).taken(), Doubt::Absent, 0),
        (
            World::quick().showing(seen_begun()).asked_until(0).taken(),
            begun,
            0,
        ),
        // Accepted in this run, which the ledger does not know.
        (
            World::new(takes(), &lost).ignoring("record", FOREVER),
            Doubt::Absent,
            1,
        ),
    ];
    for (world, doubt, requests) in rows {
        assert_eq!(world.run(), Publication::NotKnown(doubt));
        assert_eq!(world.count("publish"), requests);
    }
}

#[test]
fn a_request_without_an_answer_is_looked_for_three_times_within_a_minute() {
    let rows = [
        (Seen::Absent, Doubt::Absent),
        (
            seen_begun(),
            Doubt::Begun {
                reason: "half of it is there".to_owned(),
            },
        ),
        (
            unreadable(),
            Doubt::NoAnswer {
                why: "not an answer".to_owned(),
            },
        ),
    ];
    for (seen, doubt) in rows {
        let world = World::new(breaks_off(), &[(0, seen)]);
        assert_eq!(world.run(), Publication::NotKnown(doubt));
        assert_eq!(
            world.calls()[3..],
            ["ask", "publish", "look", "look", "look"]
        );
        assert!(world.waits.borrow().iter().sum::<u64>() <= 60);
    }
}

#[test]
fn a_request_without_an_answer_that_is_seen_accepted_goes_on() {
    let world = World::new(breaks_off(), &[(25, seen_taken()), (500, seen_live())]);
    assert_eq!(world.run(), Publication::Ended(live()));
    assert_eq!(world.count("publish"), 1);
}

#[test]
fn nothing_is_asked_for_while_it_is_not_known_what_is_there() {
    let world = World::quick().showing(unreadable());
    let why = "not an answer".to_owned();
    assert_eq!(world.run(), Publication::NotKnown(Doubt::NoAnswer { why }));
    assert_eq!(world.calls(), ["begin", "look", "look", "look", "look"]);
}

#[test]
fn without_leave_of_the_ledger_the_program_is_not_asked() {
    let denied = Publication::Denied(DENIED);
    let silent = Publication::NoAnswer(SILENT);
    let rows = [
        (World::quick().denying("begin"), &denied),
        (World::quick().denying("ask"), &denied),
        (World::quick().showing(seen_begun()).denying("ask"), &denied),
        (World::quick().ignoring("ask", FOREVER), &silent),
        (
            World::quick()
                .asked_until(100)
                .ignoring("standing", FOREVER),
            &silent,
        ),
    ];
    for (world, outcome) in rows {
        assert_eq!(world.run(), *outcome);
        assert_eq!(world.count("publish"), 0);
    }
}

#[test]
fn a_run_whose_facts_are_refused_ends_with_that_refusal() {
    for call in ["record taken", "record end"] {
        let world = World::quick().denying(call);
        assert_eq!(world.run(), Publication::Denied(DENIED));
        assert_eq!(world.calls().last(), Some(&call));
    }
}

#[test]
fn an_end_that_is_not_recorded_is_told_apart_and_a_later_run_records_it() {
    for (seen, end) in [(seen_live(), live()), (seen_failed(), failed())] {
        let world = World::new(takes(), &[(0, seen)]).ignoring("record end", FOREVER);
        let unrecorded = Publication::Unrecorded {
            end: end.clone(),
            error: SILENT,
        };
        assert_eq!(world.run(), unrecorded);
        world.ignores.set(("-", 0));
        assert_eq!(world.run(), Publication::Ended(end));
        assert_eq!(world.calls(), ["begin", "look", "record end"]);
    }
}

#[test]
fn a_fact_is_recorded_once_the_ledger_answers_again() {
    let end = World::quick().showing(seen_live()).ignoring("record", 2);
    assert_eq!(end.run(), Publication::Ended(live()));
    let shows = [(0, seen_taken()), (100, seen_live())];
    let taken = World::new(takes(), &shows).ignoring("record", 2);
    assert_eq!(taken.run(), Publication::Ended(live()));
    assert!(taken.is_taken.get());
}

#[test]
fn a_run_that_is_to_stop_makes_no_further_call() {
    let rows = [
        (Stop::At(0), None),
        (Stop::During("begin"), Some("begin")),
        (Stop::During("look"), Some("look")),
        (Stop::During("compare"), Some("compare")),
        (Stop::During("ask"), Some("ask")),
        // In the pause after the request was accepted.
        (Stop::At(5), Some("record taken")),
    ];
    for (stop, last) in rows {
        let world = World::quick().stopping(stop);
        assert_eq!(world.run(), Publication::Stopped);
        assert_eq!(world.calls().last().copied(), last);
    }
}

#[test]
fn what_the_program_answered_is_recorded_before_a_run_stops() {
    let rows = [
        (takes(), Publication::Stopped, "record taken"),
        (refuses(), Publication::Ended(refused()), "record end"),
    ];
    for (reply, outcome, last) in rows {
        let world = World::new(reply, &[]).stopping(Stop::During("publish"));
        assert_eq!(world.run(), outcome);
        assert_eq!(world.calls().last(), Some(&last));
        assert_eq!(world.facts.borrow().len(), 1);
    }
}
