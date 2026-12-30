//! A run that is taken up to have the work on its branch judged before anything else.

use super::*;

/// Taken up to have what is there judged, with what `brings` something in first.
fn to_be_judged(way: AsItIs, brings: Option<Bringing>) -> Step {
    Step::TakenUp(Box::new(TakenUp {
        place: workplace(),
        said: None,
        brings,
        goes_back: None,
        as_it_is: Some(way),
    }))
}

/// A run with a published pull request whose person has its branch judged.
fn judged_after(before: Vec<Step>, brings: Option<Bringing>) -> Run {
    let steps = [
        to_waiting(),
        before,
        vec![to_be_judged(AsItIs::OrMended, brings)],
    ];
    roomy(steps.concat())
}

#[test]
fn work_that_is_taken_up_as_it_is_goes_to_its_judges_before_any_agent_but_for_an_owed_item() {
    let cut_short = || vec![taken_up(), prepared(), Step::Stopped];
    let mut both = what_is_shown_and_the_base();
    both.then = None;
    let ways = [
        ("nothing comes in", vec![], None, prepared()),
        ("the base comes in", vec![], Some(base()), Step::BroughtIn),
        (
            "what the pull request shows comes in",
            vec![],
            Some(both),
            Step::BroughtIn,
        ),
        ("words were left", cut_short(), None, prepared()),
        (
            "words were left and the base comes in",
            cut_short(),
            Some(base()),
            Step::BroughtIn,
        ),
    ];
    for (way, before, brings, ready) in ways {
        let left = !before.is_empty();
        let run = walk(judged_after(before, brings), [ready]);
        assert_eq!(*run.state(), State::Rechecking, "{way}");
        assert_eq!(!run.told().is_empty(), left, "{way}: the words wait on");
        assert!(!run.hears_words(), "{way}");

        let shown = walk(run, [checked(&[true]), approved(), Step::Published(pr())]);
        assert_eq!(*shown.state(), State::WaitingForPerson(pr()), "{way}");
        assert!(shown.hears_words(), "{way}: it was judged");
        assert_eq!(shown.has_work_left(), left, "{way}");
    }

    let owes = begun_tests::owing([to_be_judged(AsItIs::OrMended, None), prepared()]);
    assert_eq!(*owes.state(), State::Implementing(Assignment::Item));
    assert!(owes.hears_words(), "an agent works");
}

#[test]
fn work_that_a_judge_refuses_as_it_is_is_mended_or_ends_there_as_was_asked() {
    let refusals = [
        ("the check", vec![checked(&[false])], "the check \"tests\""),
        (
            "the review",
            vec![checked(&[true]), sent_back()],
            "the review",
        ),
    ];
    for (way, refusal, names) in refusals {
        let after = |how| {
            let up = [to_be_judged(how, None), prepared()];
            roomy([to_waiting(), up.to_vec(), refusal.clone()].concat())
        };
        let mended = after(AsItIs::OrMended);
        assert!(
            matches!(mended.state(), State::Implementing(_)),
            "{way}: {mended:?}"
        );
        assert_eq!(mended.fixes(), 1, "{way}");
        assert!(mended.hears_words(), "{way}: an agent works");

        let ended = after(AsItIs::OrNotAtAll);
        assert_eq!(*ended.state(), State::WaitingForPerson(pr()), "{way}");
        assert_eq!(ended.fixes(), 0, "{way}");
        let Some(Unfinished::Failed(Failure::Broken(why))) = ended.unfinished() else {
            panic!("{way}: {ended:?}");
        };
        assert!(why.contains(names), "{way}: {why}");
        assert!(ended.hears_words(), "{way}: it is over");
    }
}

/// A run that was cut off while it was judged goes on from what was written down of it.
#[test]
fn that_work_is_judged_as_it_is_is_written_down_until_it_was_and_no_other_run_says_it() {
    let written = |run: &Run| serde_json::to_value(run).unwrap();
    let judged = judged_after(vec![], None);
    let read: Run = serde_json::from_value(written(&judged)).unwrap();
    let run = walk(read, [prepared()]);
    assert_eq!(*run.state(), State::Rechecking);

    let stopped = walk(run, [Step::Stopped]);
    assert_eq!(*stopped.state(), State::WaitingForPerson(pr()));
    let again = stopped.after(taken_up_for(None, None), Spent::default());
    assert!(again.is_err(), "it is asked for again");
    for run in [stopped, roomy(to_waiting())] {
        assert_eq!(written(&run).get("as_it_is"), None);
    }
}

/// Going back with its files would undo what others did to the branch, by whatever way that came in.
#[test]
fn others_work_that_the_branch_goes_on_from_keeps_a_return_from_undoing_it() {
    let worked = worked(roomy([prepared()]), 1, [Step::Implemented]);
    let waits = walk(
        worked,
        [checked(&[true]), approved(), Step::Published(pr())],
    );
    let back = |from: Option<&str>| {
        let asked = going(&waits, "w-4", after(1), true, stood(1));
        let place = Workplace {
            from: from.map(sha).map(StartCommit::Shown),
            ..workplace()
        };
        let up = TakenUp {
            place,
            said: None,
            brings: None,
            goes_back: Some(asked),
            as_it_is: None,
        };
        waits.after(Step::TakenUp(Box::new(up)), Spent::default())
    };
    assert!(back(None).is_ok());
    assert!(back(Some("ffff6666")).is_err());
}
