use yw_client::api::RunOrderWork;
use yw_domain::ids::ItemId;
use yw_domain::run::order::ItemDigest;
use yw_run::{Limits, Questions, Run, Spent, Step as RunStep, Workplace};

use super::*;

const RUN: &str = "r-00000000000a";
const OTHER: &str = "r-00000000000b";

fn key(text: &str) -> RunKey {
    RunKey::parse(text).unwrap()
}

fn start(run: &str) -> Wanted {
    Wanted::Start {
        item: ItemId(42),
        areas: BTreeSet::new(),
        seen: ItemDigest::parse(&"a".repeat(64)).unwrap(),
        base: None,
        profile: None,
        pipeline: None,
        from: None,
        branch: None,
        opens: None,
        run: key(run),
    }
}

fn stop(run: &str) -> Wanted {
    Wanted::Stop { run: key(run) }
}

fn resume(run: &str) -> Wanted {
    Wanted::Resume { run: key(run) }
}

fn publish(run: &str) -> Wanted {
    Wanted::Publish { run: key(run) }
}

fn retarget(run: &str) -> Wanted {
    Wanted::Retarget {
        run: key(run),
        base: "release/2".parse().unwrap(),
    }
}

fn go_on_from(run: &str) -> Wanted {
    Wanted::GoOnFrom {
        run: key(run),
        head: "b".repeat(40).parse().unwrap(),
    }
}

fn bring_in_base(run: &str) -> Wanted {
    Wanted::BringInBase { run: key(run) }
}

/// The order as the server gives it; it names the run of a start only once that was taken.
fn given(id: u64, wanted: &Wanted) -> GivenRunOrder {
    let work = match wanted.clone() {
        Wanted::Start {
            item,
            areas,
            seen,
            base,
            profile,
            pipeline,
            from,
            branch,
            opens,
            run: _,
        } => RunOrderWork::Start {
            item,
            areas,
            seen,
            base,
            profile,
            pipeline,
            from: from.map(|from| *from),
            branch,
            opens,
            run: None,
        },
        Wanted::Stop { run } => RunOrderWork::Stop { run },
        Wanted::Resume { run } => RunOrderWork::Resume { run },
        Wanted::BringInBase { run } => RunOrderWork::BringInBase { run },
        Wanted::Publish { run } => RunOrderWork::Publish { run },
        Wanted::Retarget { run, base } => RunOrderWork::Retarget {
            run,
            base,
            moved: false,
        },
        Wanted::GoOnFrom { run, head } => RunOrderWork::GoOnFrom { run, head },
    };
    GivenRunOrder {
        id: RunOrderId(id),
        work,
    }
}

fn told(waiting: &[GivenRunOrder], taken: &[GivenRunOrder], answered: &[&str]) -> RunOrdersGiven {
    RunOrdersGiven {
        waiting: waiting.to_vec(),
        taken: taken.to_vec(),
        answered: answered.iter().map(|run| key(run)).collect(),
        asks: Vec::new(),
        setup_asks: Vec::new(),
    }
}

/// A machine that has room for `at_once` runs, and nothing else.
fn machine(at_once: u32) -> Here {
    Here {
        at_once,
        ..Here::default()
    }
}

impl Here {
    fn order(mut self, id: u64, wanted: Wanted, stage: Stage) -> Self {
        self.orders
            .insert(RunOrderId(id), OrderHere { wanted, stage });
        self
    }

    fn run(mut self, run: &str, standing: Standing, driven: bool) -> Self {
        self.runs.insert(key(run), RunHere { standing, driven });
        self
    }
}

#[test]
fn an_order_begins_no_second_process_wherever_the_last_listener_ended() {
    let order = given(7, &start(RUN));
    let id = order.id;
    let waiting = told(std::slice::from_ref(&order), &[], &[]);
    let taken = told(&[], std::slice::from_ref(&order), &[]);
    let nothing = told(&[], &[], &[]);
    let begins = vec![carry_out(order.clone())];
    for (what, stage, given, steps) in [
        ("nothing written, not taken", None, &waiting, begins.clone()),
        (
            "written, not taken",
            Some(Stage::Left),
            &waiting,
            begins.clone(),
        ),
        (
            "its taking unanswered",
            Some(Stage::Asking),
            &taken,
            begins.clone(),
        ),
        (
            "its taking never heard",
            Some(Stage::Asking),
            &waiting,
            begins,
        ),
        (
            "taken, not marked",
            Some(Stage::Left),
            &taken,
            vec![Step::Disown(id)],
        ),
        (
            "taken, nothing written",
            None,
            &taken,
            vec![Step::Disown(id)],
        ),
        ("its process at work", Some(Stage::Carried), &taken, vec![]),
        (
            "marked, waiting again",
            Some(Stage::Carried),
            &waiting,
            vec![],
        ),
        (
            "its process gone",
            Some(Stage::Unanswered),
            &taken,
            vec![Step::Settle(id)],
        ),
        (
            "its word said",
            Some(Stage::Said),
            &taken,
            vec![Step::Tell(id)],
        ),
        (
            "told, not cleared away",
            Some(Stage::Said),
            &nothing,
            vec![Step::Tell(id)],
        ),
        (
            "taken back",
            Some(Stage::Left),
            &nothing,
            vec![Step::Forget(id)],
        ),
        (
            "taken back while asked for",
            Some(Stage::Asking),
            &nothing,
            vec![Step::Forget(id)],
        ),
    ] {
        let mut here = machine(1);
        if let Some(stage) = stage {
            here = here.order(7, start(RUN), stage);
        }
        assert_eq!(here.next(given), steps, "{what}");
    }
}

#[test]
fn room_is_what_the_runs_and_the_processes_on_their_way_to_one_leave() {
    let here = machine(6)
        .run(RUN, Standing::Works, true)
        // On the forge's checks, or on their way out: a process is a process.
        .run(OTHER, Standing::Over, true)
        .run("r-00000000000c", Standing::Works, false)
        // The run is counted already.
        .order(1, resume(RUN), Stage::Carried)
        .order(2, start("r-00000000000d"), Stage::Carried)
        .order(3, start("r-00000000000e"), Stage::Asking)
        .order(4, stop(OTHER), Stage::Carried)
        .order(5, start("r-00000000000f"), Stage::Left);
    assert_eq!(here.room(), 2);
    let mut here = here;
    here.answering.insert(key("r-0000000000aa"));
    assert_eq!(here.room(), 1);
    here.at_once = 2;
    assert_eq!(here.room(), 0);
}

#[test]
fn a_run_counts_as_driven_from_the_moment_a_process_is_on_its_way_to_it() {
    let rests = || machine(1).run(RUN, Standing::Works, false);
    assert!(!rests().is_driven(&key(RUN)));
    assert!(
        !rests()
            .order(1, resume(RUN), Stage::Asking)
            .is_driven(&key(RUN))
    );
    let carried = rests().order(1, resume(RUN), Stage::Carried);
    assert!(carried.is_driven(&key(RUN)));
    assert!(!carried.is_driven(&key(OTHER)));
    assert!(
        machine(1)
            .run(RUN, Standing::Works, true)
            .is_driven(&key(RUN))
    );
    let begun: [fn(&mut Here) -> &mut BTreeSet<RunKey>; 3] = [
        |here| &mut here.elsewhere,
        |here| &mut here.asking,
        |here| &mut here.answering,
    ];
    for runs in begun {
        let mut here = rests();
        runs(&mut here).insert(key(RUN));
        assert!(here.is_driven(&key(RUN)));
    }
}

#[test]
fn a_full_machine_begins_nothing_but_a_stop_and_answers_go_before_new_runs() {
    let asks = "r-00000000000c";
    let orders = [
        given(1, &start(RUN)),
        given(2, &resume(OTHER)),
        given(3, &stop(asks)),
    ];
    let given = told(&orders, &[], &["r-00000000000d"]);
    let at = |at_once| {
        machine(at_once)
            .run("r-00000000000d", Standing::Asks, false)
            .run(OTHER, Standing::HeldUp, false)
            .next(&given)
    };
    let [first, second, stops] = orders.clone().map(carry_out);
    let answer = Step::Answer(key("r-00000000000d"));
    assert_eq!(at(0), std::slice::from_ref(&stops));
    assert_eq!(at(1), [stops.clone(), answer.clone()]);
    assert_eq!(at(2), [stops.clone(), answer.clone(), first.clone()]);
    assert_eq!(at(3), [stops, answer, first, second]);
}

#[test]
fn a_question_is_put_on_its_item_by_a_full_machine_too_and_by_one_process() {
    let nothing = told(&[], &[], &[]);
    let asks = |here: Here| here.next(&nothing) == [Step::Ask(key(RUN))];
    let unasked = || machine(0).run(RUN, Standing::Unasked, false);
    assert!(asks(unasked()));
    assert!(!asks(machine(0).run(RUN, Standing::Asks, false)));
    assert!(!asks(machine(0).run(RUN, Standing::Unasked, true)));
    let mut asking = unasked();
    asking.asking.insert(key(RUN));
    assert!(!asks(asking), "a process puts it there");
    let mut tried = unasked();
    tried.tried.insert(key(RUN));
    assert!(!asks(tried), "it failed a moment ago");
    let stopping = told(&[given(1, &stop(RUN))], &[], &[]);
    assert!(!unasked().next(&stopping).contains(&Step::Ask(key(RUN))));
}

#[test]
fn the_server_is_told_of_a_run_that_nobody_is_at_or_about_to_go_on_with() {
    let tells = |here: Here, given: &RunOrdersGiven| {
        let mut here = here;
        here.unheard.push(key(RUN));
        here.next(given).contains(&Step::Report(key(RUN)))
    };
    let nothing = || told(&[], &[], &[]);
    let over = || machine(0).run(RUN, Standing::Over, false);
    assert!(tells(over(), &nothing()));
    assert!(tells(
        machine(3).run(RUN, Standing::Works, false),
        &nothing()
    ));
    assert!(!tells(
        machine(3).run(RUN, Standing::Works, true),
        &nothing()
    ));
    // The process that puts its question on the item tells of it too.
    assert!(!tells(
        machine(3).run(RUN, Standing::Unasked, false),
        &nothing()
    ));
    let asks = || machine(3).run(RUN, Standing::Asks, false);
    assert!(tells(asks(), &nothing()));
    assert!(!tells(asks(), &told(&[], &[], &[RUN])));
    let stopping = told(&[given(1, &stop(RUN))], &[], &[]);
    assert!(!tells(over(), &stopping));
    let mut two = over().run(OTHER, Standing::Over, false);
    two.unheard = vec![key(OTHER), key(RUN)];
    let told = two.next(&nothing());
    assert_eq!(told, [Step::Report(key(OTHER))], "one at a time, in turn");
}

#[test]
fn an_answer_is_taken_only_for_a_run_that_waits_here_and_nobody_is_at() {
    let given = told(&[], &[], &[RUN]);
    let answered = |here: Here| here.next(&given) == [Step::Answer(key(RUN))];
    let asks = || machine(3).run(RUN, Standing::Asks, false);
    assert!(answered(asks()));
    assert!(!answered(machine(3)), "it is on another machine");
    assert!(
        !answered(machine(3).run(RUN, Standing::Asks, true)),
        "driven"
    );
    assert!(
        !answered(machine(3).run(RUN, Standing::Works, false)),
        "it goes on"
    );
    let mut answering = asks();
    answering.answering.insert(key(RUN));
    assert!(!answered(answering), "a process takes it");
    let mut tried = asks();
    tried.tried.insert(key(RUN));
    assert!(!answered(tried), "it failed a moment ago");
    assert!(
        !answered(asks().order(1, stop(RUN), Stage::Carried)),
        "stopped"
    );
    let stopping = told(&[self::given(1, &stop(RUN))], &[], &[RUN]);
    assert!(!asks().next(&stopping).contains(&Step::Answer(key(RUN))));
}

#[test]
fn a_run_rests_when_it_should_go_on_and_neither_a_process_nor_an_order_is_at_it() {
    let rests = |here: Here| here.resting().all().contains(&key(RUN));
    for (standing, says) in [
        (Standing::Works, true),
        (Standing::HeldUp, false),
        (Standing::Asks, false),
        (Standing::Unasked, false),
        (Standing::Waits, false),
        (Standing::Over, false),
        (Standing::Unreadable, false),
    ] {
        assert_eq!(
            rests(machine(3).run(RUN, standing, false)),
            says,
            "{standing:?}"
        );
    }
    let works = |driven| machine(3).run(RUN, Standing::Works, driven);
    assert!(!rests(works(true)));
    assert!(!rests(works(false).order(1, resume(RUN), Stage::Carried)));
    let mut elsewhere = works(false);
    elsewhere.elsewhere.insert(key(RUN));
    assert!(!rests(elsewhere), "another listener has it go on");
    let many = (0..60).fold(machine(3), |here, n| {
        here.run(&format!("r-{n:012x}"), Standing::Works, false)
    });
    assert_eq!(many.resting().all().len(), RestingRuns::MAX);
}

#[test]
fn a_process_gone_without_a_word_did_what_its_run_shows_and_is_doubted_otherwise() {
    let run = |standing, driven| Some(RunHere { standing, driven });
    for (wanted, run, done) in [
        (start(RUN), None, false),
        (start(RUN), run(Standing::Works, false), true),
        (start(RUN), run(Standing::Unreadable, false), true),
        (stop(RUN), None, false),
        (stop(RUN), run(Standing::Works, true), false),
        (stop(RUN), run(Standing::HeldUp, false), false),
        (stop(RUN), run(Standing::Asks, false), false),
        (stop(RUN), run(Standing::Unasked, false), false),
        (stop(RUN), run(Standing::Unreadable, false), false),
        (stop(RUN), run(Standing::Waits, false), true),
        (stop(RUN), run(Standing::Over, false), true),
        (resume(RUN), None, false),
        (resume(RUN), run(Standing::Works, false), false),
        (resume(RUN), run(Standing::HeldUp, false), false),
        (resume(RUN), run(Standing::Unreadable, false), false),
        (resume(RUN), run(Standing::Works, true), true),
        (resume(RUN), run(Standing::Asks, false), true),
        (resume(RUN), run(Standing::Unasked, false), true),
        (resume(RUN), run(Standing::Waits, false), true),
        (resume(RUN), run(Standing::Over, false), true),
        (publish(RUN), run(Standing::Waits, false), false),
        (retarget(RUN), run(Standing::Waits, false), false),
        (go_on_from(RUN), run(Standing::Waits, false), false),
        (bring_in_base(RUN), None, false),
        (bring_in_base(RUN), run(Standing::Works, false), false),
        (bring_in_base(RUN), run(Standing::HeldUp, false), false),
        (bring_in_base(RUN), run(Standing::Unreadable, false), false),
        (bring_in_base(RUN), run(Standing::Waits, false), false),
        (bring_in_base(RUN), run(Standing::Works, true), true),
        (bring_in_base(RUN), run(Standing::Asks, false), true),
        (bring_in_base(RUN), run(Standing::Unasked, false), true),
        (bring_in_base(RUN), run(Standing::Over, false), true),
    ] {
        assert_eq!(is_done(&wanted, run.as_ref()), done, "{wanted:?} {run:?}");
    }
}

#[test]
fn nothing_begins_on_an_answer_that_the_machine_may_have_slept_through() {
    let asked = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
    let after = |seconds| is_fresh(asked, asked + Duration::from_secs(seconds));
    assert!(after(60));
    assert!(!after(61));
    // The clock was set back: nobody knows how long it took.
    assert!(!is_fresh(asked, SystemTime::UNIX_EPOCH));
}

#[test]
fn how_a_run_stands_follows_from_its_state_and_from_what_holds_it_up() {
    let limits = Limits::new(time::Duration::minutes(1), 0, None).unwrap();
    let new = Run::new(key(RUN), ItemId(1), limits);
    let next = |run: &Run, step| run.after(step, Spent::default()).unwrap();
    let place = Workplace {
        tree: "worktree".into(),
        branch: yw_domain::radar::BranchName::parse("alice/work").unwrap(),
        base: yw_domain::commit::CommitSha::parse(&"0".repeat(40)).unwrap(),
        from: None,
    };
    let works = next(&new, RunStep::Prepared(place));
    assert_eq!(Standing::of(&new), Standing::Works);
    assert_eq!(Standing::of(&works), Standing::Works);
    let held = next(&new, RunStep::HeldUp("The database is down.".to_owned()));
    assert_eq!(Standing::of(&held), Standing::HeldUp);
    let asked = Questions::new(vec!["Which rate?".to_owned()]).unwrap();
    assert_eq!(
        Standing::of(&next(&works, RunStep::Asked(asked))),
        Standing::Asks
    );
    assert_eq!(
        Standing::of(&next(&works, RunStep::Stopped)),
        Standing::Over
    );
}
