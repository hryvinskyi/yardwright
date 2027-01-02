//! The turns of a run, and what holds in it once its person had it go back to one of them.

use std::slice;

use serde_json::{Value, json};
use time::OffsetDateTime;

use yw_domain::item::{FileKind, FileName};
use yw_domain::run::sessions::SessionNumber;
use yw_domain::run::turns::{AgentTurn, ReturnNumber, RunTurns};
use yw_domain::run::words::WordPicture;

use super::*;

#[path = "as_it_is_tests.rs"]
mod as_it_is_tests;
#[path = "begun_tests.rs"]
mod begun_tests;

#[path = "../going_back_prompt_tests.rs"]
mod going_back_prompt_tests;

const NEXT: &str = "Try it by hand.";

fn after(turn: u32) -> GoBackTo {
    GoBackTo::After(TurnNumber::new(turn).unwrap())
}

fn before(number: u32) -> GoBackTo {
    GoBackTo::Before(ReturnNumber::new(number).unwrap())
}

fn session(number: u32) -> SessionNumber {
    SessionNumber::new(number).unwrap()
}

fn moment(second: u32) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(i64::from(second)).unwrap()
}

/// The commit that the turn `number` came to.
fn commit(number: usize) -> CommitSha {
    sha(&format!("c{number:07}"))
}

/// The commit a branch stood on when its run went back for the time `number`.
fn stood(number: u32) -> CommitSha {
    sha(&format!("b{number:07}"))
}

/// The run after `steps`, those of an agent in the session `number` as they come to their answer.
fn worked(run: Run, number: u32, steps: impl IntoIterator<Item = Step>) -> Run {
    steps.into_iter().fold(run, |mut run, step| {
        let is_its_agents = matches!(run.state(), State::Implementing(_));
        if is_its_agents && !matches!(step, Step::Told(_)) {
            run.agent_begins_in(session(number));
        }
        let turn = run.turns().all().len() + 1;
        let worked = Worked {
            session: session(number),
            from: commit(turn - 1),
            to: commit(turn),
            account: format!("This was turn {turn}."),
            at: moment(1),
        };
        run.after_agent(step, Spent::default(), worked).unwrap()
    })
}

fn says_key(key: &str) -> Step {
    Step::Told(said(key, key))
}

fn asks_to_go_back(key: &str, to: GoBackTo, files: bool) -> SaidToRun {
    SaidToRun {
        wish: Some(WordsWish::to_go_back(GoBack { to, files })),
        ..said(key, NEXT)
    }
}

/// The words `key` ask that `run` goes back `to` there while its branch stands on `from`.
fn going(run: &Run, key: &str, to: GoBackTo, files: bool, from: CommitSha) -> GoingBack {
    let put_back = files.then(|| match run.files_of(to) {
        Some(FilesOf::Can(to)) => PutBack {
            to,
            message: "Go back".to_owned(),
        },
        gone => panic!("{to:?}: {gone:?}"),
    });
    GoingBack {
        request: BackRequest::try_from(asks_to_go_back(key, to, files)).unwrap(),
        from,
        put_back,
    }
}

fn goes_back(run: &Run, key: &str, to: GoBackTo, files: bool) -> Step {
    let number = u32::try_from(run.turns().returns().len()).unwrap() + 1;
    Step::GoesBack(Box::new(going(run, key, to, files, stood(number))))
}

fn went_back() -> Step {
    Step::WentBack { at: moment(2) }
}

/// `run` once it went back `to` there, and its tree is ready for what the words `key` ask for.
fn back(run: Run, key: &str, to: GoBackTo, files: bool) -> Run {
    let goes_back = goes_back(&run, key, to, files);
    walk(run, [goes_back, went_back(), prepared()])
}

fn keys<'a>(said: impl IntoIterator<Item = &'a SaidToRun>) -> Vec<&'a str> {
    said.into_iter().map(|said| said.key.as_str()).collect()
}

/// The words that a session which begins now is told as those said before.
fn told_anew(run: &Run) -> Vec<String> {
    let mut run = run.clone();
    run.wish_is_done(GoesOnIn::NewSession);
    let before = run.given().handing_over.unwrap();
    let keys = keys(before.heard.iter().copied());
    keys.into_iter().map(ToOwned::to_owned).collect()
}

/// Which turns the talk goes on without, and which are not in the files.
fn left(run: &Run) -> (Vec<u32>, Vec<u32>) {
    let turns = run.turns();
    let left = |is_left: fn(&AgentTurn) -> bool| {
        let turns = turns.all().iter().filter(|turn| is_left(turn));
        turns.map(|turn| turn.number.get()).collect()
    };
    (left(|turn| turn.left_talk), left(|turn| turn.left_work))
}

/// A run of three turns, each for words of its own, the last after a question.
fn three_turns() -> Run {
    let steps = [
        prepared(),
        says_key("w-1"),
        Step::Implemented,
        says_key("w-2"),
        Step::Implemented,
        says_key("w-3"),
        asked(),
        answered(),
        Step::Implemented,
    ];
    worked(roomy([]), 1, steps)
}

/// That run once its pull request is open, while the checks there run.
fn on_the_forge() -> Run {
    let shown = walk(three_turns(), to_publishing().split_off(2));
    walk(shown, [Step::Published(pr()), Step::AwaitsCi])
}

#[test]
fn a_run_that_goes_back_keeps_its_talk_and_its_work_apart_and_finds_both_again() {
    let words = State::Implementing(Assignment::Words);
    let holds =
        |run: &Run, shown: &[&str], told: &[&str], answered: usize, gone: (&[u32], &[u32])| {
            assert_eq!(keys(run.asked_for().said), shown);
            assert_eq!(told_anew(run), told);
            assert_eq!(run.asked_for().clarifications.len(), answered);
            let (talk, work) = left(run);
            assert_eq!((&talk[..], &work[..]), gone);
            let written = serde_json::to_string(run).unwrap();
            assert_eq!(serde_json::from_str::<Run>(&written).unwrap(), *run);
        };
    let three = walk(three_turns(), [passed()]);
    let all = ["w-1", "w-2", "w-3"];
    holds(&three, &all, &all, 1, (&[], &[]));

    let talked = back(
        walk(three, [sent_back(), Step::CutOff]),
        "w-4",
        after(2),
        false,
    );
    holds(&talked, &all, &["w-1", "w-2"], 1, (&[3], &[]));
    assert_eq!((talked.state(), keys(talked.told())), (&words, vec!["w-4"]));
    assert_eq!((talked.checks(), talked.review()), (None, None));
    assert_eq!((talked.cuts(), talked.fixes()), (0, 1));

    let four = worked(talked, 1, [Step::Implemented]);
    let work = ["w-1", "w-2", "w-3", "w-4"];
    let talk = ["w-1", "w-2", "w-4"];
    holds(&four, &work, &talk, 1, (&[3], &[]));

    let first = back(four, "w-5", after(1), true);
    holds(&first, &["w-1"], &["w-1"], 0, (&[2, 3, 4], &[2, 3, 4]));

    assert_eq!(first.files_of(before(2)), Some(FilesOf::Can(stood(2))));
    let again = back(first, "w-6", before(2), true);
    holds(&again, &work, &talk, 1, (&[3], &[]));
    assert_eq!(keys(again.told()), ["w-6"]);
}

/// A run in every state it can be in once it has a turn, and whether it can go back from there.
fn at_every_state() -> Vec<(&'static str, Run, bool)> {
    let checking = || worked(roomy([]), 1, [prepared(), Step::Implemented]);
    let publishing = || walk(checking(), [passed(), approved()]);
    let waiting = || walk(publishing(), [Step::Published(pr())]);
    let ci = || walk(waiting(), [Step::AwaitsCi]);
    let settling = || walk(waiting(), [taken_up_for(None, Some(base())), conflicts()]);
    vec![
        ("before a turn", roomy([prepared()]), false),
        ("implementing", walk(checking(), [failed()]), true),
        ("settling conflicts", settling(), false),
        ("checking", checking(), true),
        ("reviewing", walk(checking(), [passed()]), true),
        ("publishing", publishing(), true),
        ("rechecking", walk(publishing(), [Step::Recheck]), true),
        ("waiting for the forge", ci(), true),
        ("preparing", walk(waiting(), [taken_up()]), false),
        (
            "waiting for an answer",
            walk(checking(), [failed(), asked()]),
            false,
        ),
        ("waiting for its person", waiting(), false),
        (
            "looked over",
            walk(waiting(), [look_over(), prepared()]),
            false,
        ),
        ("merged", walk(ci(), [Step::Merged]), false),
        ("rejected", walk(ci(), [Step::Closed]), false),
        (
            "failed",
            walk(checking(), [Step::Failed(Failure::AgentFailed)]),
            false,
        ),
        ("stopped", walk(checking(), [Step::Stopped]), false),
        (
            "answered",
            worked(
                begun(research(), limits(Duration::HOUR, 1, None)),
                1,
                [explained(PLAN)],
            ),
            false,
        ),
    ]
}

#[test]
fn a_run_goes_back_from_any_work_of_its_own_that_nothing_comes_into() {
    for (name, run, may) in at_every_state() {
        // The first of them has no turn to name yet.
        let request = asks_to_go_back("w-9", after(1), false);
        let step = Step::GoesBack(Box::new(GoingBack {
            request: BackRequest::try_from(request).unwrap(),
            from: stood(1),
            put_back: None,
        }));
        let next = run.after(step, Spent::default());
        let state = next.map(|next| next.state().clone()).ok();
        assert_eq!(state, may.then_some(State::Preparing), "{name}");
        assert!(run.after(went_back(), Spent::default()).is_err(), "{name}");
    }

    let changed = Step::Failed(Failure::WorkChanged("the branch moved".to_owned()));
    let changed = walk(on_the_forge(), [changed, Step::AwaitsCi]);
    let refused = changed.after(
        goes_back(&changed, "w-9", after(1), false),
        Spent::default(),
    );
    assert!(refused.is_err(), "somebody else changed the tree");
}

#[test]
fn until_it_went_back_a_run_does_nothing_else_and_another_wish_to_go_back_takes_the_place() {
    // Nobody worked on the last words, which were for where the run stood then.
    let run = walk(three_turns(), [says_key("w-6")]);
    let first = walk(run.clone(), [goes_back(&run, "w-7", after(1), true)]);
    for step in [
        prepared(),
        says_key("w-8"),
        Step::BroughtIn,
        Step::Implemented,
    ] {
        let named = step.name();
        assert!(first.after(step, Spent::default()).is_err(), "{named}");
    }
    assert!(!first.hears_words());
    let going = first.going_back().unwrap();
    assert_eq!(going.request.said().key.as_str(), "w-7");

    let done = walk(
        first.clone(),
        [goes_back(&first, "w-8", after(2), false), went_back()],
    );
    assert_eq!((done.going_back(), keys(done.told())), (None, vec!["w-8"]));
    assert_eq!(left(&done), (vec![3], vec![]));
    assert!(done.hears_words());
    for key in ["w-3", "w-6", "w-7", "w-8"] {
        let key = SendingKey::parse(key).unwrap();
        assert!(done.knows(&key), "{key:?} is not taken twice");
    }
    let more = goes_back(&done, "w-9", after(1), false);
    assert!(done.after(more, Spent::default()).is_err());
}

#[test]
fn a_run_goes_back_only_where_it_was_and_with_the_files_of_that_place_alone() {
    let run = back(three_turns(), "w-4", after(2), false);
    let good = || going(&run, "w-9", after(1), true, stood(2));
    let put_back = |to: CommitSha| PutBack {
        to,
        message: "Go back".to_owned(),
    };
    let asked = |to, files| BackRequest::try_from(asks_to_go_back("w-9", to, files)).unwrap();
    let takes = |going: GoingBack| {
        let step = Step::GoesBack(Box::new(going));
        run.after(step, Spent::default()).is_ok()
    };
    assert!(takes(good()));
    for to in [after(4), before(2)] {
        assert_eq!((run.files_of(to), run.session_at(to)), (None, None));
        let going = GoingBack {
            request: asked(to, false),
            put_back: None,
            ..good()
        };
        assert!(!takes(going), "{to:?}");
    }
    for (files, put_back) in [
        (true, None),
        (false, Some(put_back(commit(1)))),
        (true, Some(put_back(commit(2)))),
    ] {
        let going = GoingBack {
            request: asked(after(1), files),
            put_back,
            ..good()
        };
        assert!(!takes(going));
    }
    let words = said("w-9", NEXT);
    assert_eq!(BackRequest::try_from(words), Err(NoBackRequest));
}

#[test]
fn an_approval_holds_after_a_return_only_when_it_was_given_before_that_turn_ended() {
    let within = limits(Duration::HOUR, 1, None);
    let run = new_run(within).following(Pipeline::plan_first().clone());
    let steps = [
        prepared(),
        explained(PLAN),
        says("Approve"),
        Step::Implemented,
    ];
    let built = worked(run, 1, steps);
    let approved_plan = kept("plan", 1, PLAN, Some(Verdict::Approved));

    let build = back(built.clone(), "w-1", after(2), false);
    assert_eq!(stands_on(&build), Some("build"));
    assert_eq!(build.step_answers(), slice::from_ref(&approved_plan));
    assert_eq!(
        *worked(build, 1, [Step::Implemented]).state(),
        State::Checking
    );

    let plan = back(built, "w-1", after(1), true);
    assert_eq!(stands_on(&plan), Some("plan"));
    assert_eq!(plan.step_answers(), [kept("plan", 1, PLAN, None)]);
    let planned = worked(plan, 1, [explained("Skip them earlier.")]);
    assert_eq!(*planned.state(), approval_of("plan"));
    // What is told of an answer goes by its number, so no two have one.
    let second = kept("plan", 2, "Skip them earlier.", None);
    assert_eq!(planned.step_answers(), [second]);

    let undone = walk(planned, [says("Approve")]);
    let undone = back(undone, "w-2", before(1), true);
    assert_eq!(undone.step_answers(), [approved_plan]);
}

#[test]
fn a_decision_holds_after_a_return_only_when_it_was_made_before_that_turn_ended() {
    let pipeline: Pipeline = serde_json::from_value(json!({
        "name": "decided", "title": "You decide", "steps": [
            {"name": "look", "does": "answer", "instructions": "Say what is wrong."},
            {"name": "way", "does": "decision", "question": "Mend it?", "outcomes": ["mend", "tell"]},
            {"name": "fix", "does": "work", "when": {"way": ["mend"]}},
            {"name": "checks", "does": "checks", "when": {"way": ["mend"]}},
        ],
    }))
    .unwrap();
    let run = new_run(limits(Duration::HOUR, 1, None)).following(pipeline);
    let steps = [prepared(), explained(PLAN), says("mend"), Step::Implemented];
    let fixed = worked(run, 1, steps);
    let goes_on = |run: Run| worked(run, 1, [Step::Implemented]);

    let fix = back(fixed.clone(), "w-1", after(2), false);
    assert_eq!(stands_on(&goes_on(fix)), Some("checks"));

    let look = back(fixed, "w-1", after(1), true);
    let looked = worked(look, 1, [explained("It is the other file.")]);
    assert_eq!(stands_on(&looked), Some("way"));
    let told = walk(looked.clone(), [says("tell")]);
    assert_eq!(*told.state(), State::Answered);

    let undone = back(walk(looked, [says("mend")]), "w-2", before(1), true);
    assert_eq!(stands_on(&goes_on(undone)), Some("checks"));
}

#[test]
fn files_of_a_turn_can_be_had_until_work_of_others_comes_in_after_it() {
    let shown = || walk(three_turns(), to_publishing().split_off(2));
    let waiting = || walk(shown(), [Step::Published(pr())]);
    let one_is_gone = |run: &Run| assert_eq!(run.files_of(after(1)), Some(FilesOf::OthersCameIn));
    assert_eq!(shown().files_of(after(1)), Some(FilesOf::Can(commit(1))));

    let rebased = walk(shown(), [rebased()]);
    one_is_gone(&rebased);
    let step = goes_back(&shown(), "w-9", after(1), true);
    assert!(rebased.after(step, Spent::default()).is_err());

    let went = worked(
        back(on_the_forge(), "w-4", after(1), true),
        1,
        [Step::Implemented],
    );
    let went = walk(went, to_publishing().split_off(2));
    assert_eq!(went.files_of(before(1)), Some(FilesOf::Can(stood(1))));
    let merged = [
        Step::Published(pr()),
        taken_up_for(None, Some(base())),
        Step::BroughtIn,
    ];
    let merged = walk(went, merged);
    one_is_gone(&merged);
    assert_eq!(merged.files_of(before(1)), Some(FilesOf::OthersCameIn));

    let settling = [
        taken_up_for(None, Some(base())),
        conflicts(),
        Step::BroughtIn,
    ];
    let settled = worked(waiting(), 1, settling);
    one_is_gone(&settled);
    assert_eq!(settled.files_of(after(4)), Some(FilesOf::Can(commit(4))));

    // Somebody had the forge merge the base into the pull request.
    let merged_there = |step: Step| match step {
        Step::TakenUp(up) => {
            let place = Workplace {
                base: sha("dddd4444"),
                ..up.place.clone()
            };
            Step::TakenUp(Box::new(TakenUp { place, ..*up }))
        }
        other => panic!("{other:?}"),
    };
    one_is_gone(&walk(waiting(), [merged_there(taken_up())]));
    let looked_at_on = |base: &str| {
        let look = Step::LookOver(Box::new(LookOver {
            place: Workplace {
                base: sha(base),
                ..workplace()
            },
            request: review_request(said("w-8", "Look at the rounding.")),
        }));
        walk(waiting(), [look, prepared(), approved()])
    };
    one_is_gone(&looked_at_on("dddd4444"));
    let as_it_was = looked_at_on("aaaa1111");
    assert_eq!(as_it_was.files_of(after(1)), Some(FilesOf::Can(commit(1))));
    for (files, is_taken) in [(false, true), (true, false)] {
        let goes_back = Some(going(&waiting(), "w-9", after(1), files, stood(1)));
        let Step::TakenUp(up) = taken_up_for(None, None) else {
            unreachable!()
        };
        let up = merged_there(Step::TakenUp(Box::new(TakenUp { goes_back, ..*up })));
        let taken = waiting().after(up, Spent::default());
        assert_eq!(taken.is_ok(), is_taken, "{files}");
    }
    let step = goes_back(&on_the_forge(), "w-9", after(1), true);
    let asked = walk(on_the_forge(), [step, Step::Stopped]);
    let goes_on = asked.after(merged_there(taken_up_for(None, None)), Spent::default());
    assert!(goes_on.is_err(), "the files asked for before are gone too");
}

#[test]
fn a_turn_ends_with_a_finished_answer_of_the_agent_and_with_nothing_else() {
    let working = || roomy([prepared()]);
    let answering = || begun(a_plan_first(), limits(Duration::HOUR, 1, None));
    let coming = || roomy(to_the_base());
    let settling = || roomy([to_the_base(), vec![conflicts()]].concat());
    for (run, step, ends) in [
        (working(), Step::Implemented, true),
        (answering(), explained(PLAN), true),
        (
            roomy([to_ci(), vec![told()]].concat()),
            Step::LeftAsItWas,
            true,
        ),
        (settling(), Step::BroughtIn, true),
        (coming(), Step::BroughtIn, false),
        (settling(), conflicts(), false),
        (answering(), explained(" \n"), false),
        (working(), asked(), false),
        (working(), Step::CutOff, false),
    ] {
        let named = step.name();
        let run = worked(run, 1, [step]);
        assert_eq!(run.turns().all().len(), usize::from(ends), "{named}");
    }
}

#[test]
fn a_session_goes_on_from_the_last_of_its_turns_unless_an_agent_began_to_work_in_it_after_that() {
    let one = || three_turns();
    let two = worked(one(), 2, [says_key("w-4"), Step::Implemented]);
    let more = || worked(two.clone(), 2, [says_key("w-5")]);
    let cut = worked(more(), 2, [Step::CutOff]);
    let asks = worked(more(), 2, [asked()]);
    for (run, goes_on_after_4) in [
        (&two, Some(session(2))),
        (&more(), Some(session(2))),
        (&cut, None),
        (&asks, None),
    ] {
        assert_eq!(run.session_after(after(2)), None);
        assert_eq!(run.session_after(after(3)), Some(session(1)));
        assert_eq!(run.session_after(after(4)), goes_on_after_4);
        assert_eq!(run.session_at(after(2)), Some(session(1)));
    }
    let answers = worked(asks, 2, [answered(), Step::Implemented]);
    assert_eq!(answers.session_after(after(5)), Some(session(2)));

    let mut written = serde_json::to_value(&cut).unwrap();
    let read = |written: &Value| serde_json::from_value::<Run>(written.clone()).unwrap();
    assert_eq!(read(&written), cut);
    let turns = written["turns"].as_object_mut().unwrap();
    turns.remove("begun_after_their_turns").unwrap();
    let by_an_older_yw = read(&written);
    assert_eq!(by_an_older_yw.session_after(after(4)), Some(session(2)));

    let first = worked(back(two, "w-6", after(3), false), 1, []);
    assert_eq!(first.session_after(before(1)), Some(session(2)));
    let first = worked(first, 1, [Step::Implemented]);
    let away = back(first, "w-7", after(1), false);
    assert_eq!(away.session_after(after(3)), None, "it went on after that");
    assert_eq!(away.session_after(after(5)), Some(session(1)));
}

#[test]
fn a_return_begins_a_session_that_was_told_nothing_unless_the_one_of_that_turn_can_go_on() {
    for (to, begins) in [(after(3), false), (after(2), true)] {
        let mut asked = walk(three_turns(), [says_key("w-4")]);
        asked.wish_is_done(GoesOnIn::NewSession);
        let run = back(asked, "w-5", to, false);
        assert_eq!(run.given().handing_over.is_some(), begins, "{to:?}");
    }
    let asks_anew = SaidToRun {
        wish: WordsWish::new(true, None).ok(),
        ..said("w-4", "Begin anew.")
    };
    let asked = walk(three_turns(), [Step::Told(asks_anew)]);
    assert_eq!(back(asked, "w-5", after(3), false).wish(), None);
}

#[test]
fn words_that_the_pull_request_does_not_show_are_worked_on_again_as_far_as_the_files_hold_them() {
    let four = || worked(on_the_forge(), 1, [says_key("w-4"), Step::Implemented]);
    let five = || worked(four(), 1, [says_key("w-5"), Step::Implemented]);
    let asked_only = || worked(on_the_forge(), 1, [says_key("w-4"), Step::LeftAsItWas]);
    let asked_only = || walk(asked_only(), [Step::AwaitsCi]);
    for (run, to, files, again) in [
        (five(), after(4), true, vec!["w-4", "w-9"]),
        (five(), after(4), false, vec!["w-4", "w-5", "w-9"]),
        (five(), after(2), true, vec!["w-9"]),
        (five(), after(2), false, vec!["w-4", "w-5", "w-9"]),
        (asked_only(), after(4), false, vec!["w-9"]),
    ] {
        let stopped = walk(back(run, "w-9", to, files), [Step::Stopped]);
        assert_eq!(keys(stopped.told()), again, "{to:?} {files}");
    }

    let undone = back(back(five(), "w-6", after(1), true), "w-9", before(1), true);
    let stopped = walk(undone, [Step::Stopped]);
    assert_eq!(keys(stopped.told()), ["w-4", "w-5", "w-9"]);
    let gone_on = [taken_up_for(None, None), prepared(), Step::Implemented];
    let gone_on = worked(stopped, 1, gone_on);
    let words = ["w-1", "w-2", "w-3", "w-4", "w-5", "w-9"];
    assert_eq!(keys(gone_on.heard()), words);
    assert_eq!(told_anew(&gone_on), words, "nothing of it twice");
}

#[test]
fn a_return_cut_short_waits_for_its_person_and_goes_on_alone() {
    let forge = on_the_forge();
    let asked = walk(forge.clone(), [goes_back(&forge, "w-9", after(1), true)]);
    let most = Spent::time(Duration::HOUR);
    let held_up = Step::HeldUp("the disk is full".to_owned());
    for (cut_short, spent) in [
        (Step::Stopped, Spent::default()),
        (Step::Failed(Failure::AgentFailed), Spent::default()),
        (held_up, most),
    ] {
        let waits = asked.after(cut_short, spent).unwrap();
        assert_eq!(*waits.state(), State::WaitingForPerson(pr()));
        assert_eq!(waits.going_back(), asked.going_back());
        assert_eq!(
            (keys(waits.told()), waits.turns().returns()),
            (vec![], &[][..])
        );
    }

    let waits = walk(asked.clone(), [Step::Stopped]);
    let up = |said, brings, goes_back| {
        let Step::TakenUp(up) = taken_up_for(said, brings) else {
            unreachable!()
        };
        Step::TakenUp(Box::new(TakenUp { goes_back, ..*up }))
    };
    let other = || Some(going(&forge, "w-8", after(2), false, stood(1)));
    let more = || Some(said("w-7", NEXT));
    for (name, step) in [
        ("words", up(more(), None, None)),
        ("the base", up(None, Some(base()), None)),
        ("words beside another", up(more(), None, other())),
        ("the base beside another", up(None, Some(base()), other())),
        ("a review", look_over()),
        ("the forge", Step::AwaitsCi),
    ] {
        assert!(waits.after(step, Spent::default()).is_err(), "{name}");
    }
    for (step, key) in [
        (up(None, None, None), "w-9"),
        (up(None, None, other()), "w-8"),
    ] {
        let goes_on = walk(waits.clone(), [step]);
        assert_eq!(
            (goes_on.state(), goes_on.unfinished()),
            (&State::Preparing, None)
        );
        let goes_on = walk(goes_on, [went_back(), prepared()]);
        assert_eq!(keys(goes_on.told()), [key]);
    }

    let theirs = walk(forge.clone(), [checked(&[true])]);
    assert!(theirs.going_back().is_none());
    let goes_on = walk(theirs, [up(None, None, other()), went_back()]);
    assert_eq!(goes_on.published(), Some(&pr()));
    assert_eq!(keys(goes_on.told()), ["w-8"]);

    let unpublished = three_turns();
    let step = goes_back(&unpublished, "w-9", after(1), true);
    let over = walk(unpublished, [step, Step::Stopped]);
    assert_eq!((over.state(), over.going_back()), (&State::Stopped, None));
}

#[test]
fn the_first_turn_of_a_run_that_an_older_yw_began_holds_all_that_was_said_and_answered_before_it() {
    let run = begun(
        Pipeline::plan_first().clone(),
        limits(Duration::HOUR, 1, None),
    );
    let steps = [
        asked(),
        answered(),
        explained(PLAN),
        says("Approve"),
        says_key("w-1"),
        Step::Implemented,
        passed(),
        approved(),
        Step::Published(pr()),
        Step::AwaitsCi,
    ];
    let older = walk(run, steps);
    assert_eq!(older.turns(), RunTurns::default());
    let written = serde_json::to_value(&older).unwrap();
    assert_eq!(written.get("turns"), None, "it is written as it was");

    let since = [
        says_key("w-2"),
        Step::Implemented,
        says_key("w-3"),
        Step::Implemented,
    ];
    let run = back(worked(older, 1, since), "w-4", after(1), true);
    assert_eq!(keys(run.heard()), ["w-1", "w-2"]);
    assert_eq!(run.clarifications().len(), 1);
    let approved = kept("plan", 1, PLAN, Some(Verdict::Approved));
    assert_eq!(run.step_answers(), [approved]);
    assert_eq!(stands_on(&run), Some("build"));
    let stopped = walk(run, [Step::Stopped]);
    assert_eq!(keys(stopped.told()), ["w-2", "w-4"], "w-1 was shown before");
}

#[test]
fn pictures_stay_with_a_run_as_long_as_it_can_go_back_to_their_words() {
    let picture = |key: &str| WordPicture {
        key: SendingKey::parse(key).unwrap(),
        name: FileName::parse("cart.png").unwrap(),
        kind: FileKind::Png,
        size: 3,
    };
    let shows = |words: SaidToRun, key: &str| SaidToRun {
        pictures: WordPictures::new(vec![picture(key)]).unwrap(),
        ..words
    };
    let shown = Step::Told(shows(said("w-4", "Like this."), "p-1"));
    let run = worked(three_turns(), 1, [shown, Step::Implemented]);
    let asked = shows(asks_to_go_back("w-5", after(1), false), "p-2");
    let going = GoingBack {
        request: BackRequest::try_from(asked).unwrap(),
        from: stood(1),
        put_back: None,
    };
    let asked = walk(run, [Step::GoesBack(Box::new(going))]);
    let went = walk(asked.clone(), [went_back()]);
    let went = back(walk(went, [prepared()]), "w-6", after(1), true);
    for (run, pictures) in [(&asked, &["p-1", "p-2"][..]), (&went, &["p-1"])] {
        let kept: Vec<_> = run.word_pictures().map(|one| one.key.as_str()).collect();
        assert_eq!(kept, pictures);
    }
}

#[test]
fn a_run_whose_turns_contradict_each_other_is_not_read() {
    let run = three_turns();
    let returned = worked(back(run, "w-4", after(2), false), 1, [Step::Implemented]);
    let goes_back = goes_back(&returned, "w-5", before(1), true);
    let asked = walk(returned, [goes_back]);
    let written = serde_json::to_value(&asked).unwrap();
    assert_eq!(
        serde_json::from_value::<Run>(written.clone()).unwrap(),
        asked
    );

    for (rule, at, value) in [
        (
            "a turn goes on from one before it",
            "/turns/all/1/after/talk",
            json!(2),
        ),
        ("and so does its work", "/turns/all/1/after/work", json!(3)),
        (
            "a turn is at a step of the pipeline",
            "/turns/all/1/place",
            json!(9),
        ),
        ("the talk ends with a turn", "/turns/now/talk", json!(9)),
        ("the work ends with a turn", "/turns/now/work", json!(9)),
        (
            "a return leads to a turn",
            "/turns/returns/0/back/turn",
            json!(9),
        ),
        (
            "or to where the run was before an earlier one",
            "/turns/returns/0/back",
            json!({ "return": 1, "files": false }),
        ),
        (
            "a return was made from a turn",
            "/turns/returns/0/before/talk",
            json!(9),
        ),
        (
            "a run goes back only before it works",
            "/state",
            json!("checking"),
        ),
        (
            "a run goes back to what it has",
            "/turns/intent/request/wish/back/return",
            json!(2),
        ),
        (
            "nothing comes in while it goes back",
            "/bringing",
            json!({ "commit": "dddd4444", "base": "dddd4444" }),
        ),
        (
            "nor does a reviewer look at the work",
            "/looks",
            json!({ "now": {
                "request": review_request(said("w-8", NEXT)),
                "pull_request": "acme/widgets#7",
            } }),
        ),
        ("the pull request shows a turn", "/turns/shown", json!(9)),
    ] {
        let mut broken = written.clone();
        set(&mut broken, at, value);
        let read = serde_json::from_value::<Run>(broken);
        let why = read.unwrap_err().to_string();
        assert!(
            why.contains("the turns of its agent do not"),
            "{rule}: {why}"
        );
    }
}

/// Puts `value` at the pointer `at`, whose last part may be new.
fn set(written: &mut Value, at: &str, value: Value) {
    let (parent, name) = at.rsplit_once('/').unwrap();
    let parent = written.pointer_mut(parent).unwrap();
    parent[name] = value;
}
