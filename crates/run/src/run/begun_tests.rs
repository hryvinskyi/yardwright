//! A run that goes on in a pull request which was open before it, and one that began from other work.

use super::*;

/// The commit that the pull request showed when the run began.
fn theirs() -> CommitSha {
    sha("ffff6666")
}

fn in_a_pull() -> Step {
    Step::AssignedIn {
        place: Box::new(Workplace {
            from: Some(StartCommit::Shown(theirs())),
            ..workplace()
        }),
        pull: pr(),
    }
}

/// The steps after `in_a_pull` to where the run waits for its person.
fn begun_in_a_pull(steps: impl IntoIterator<Item = Step>) -> Run {
    roomy([in_a_pull()].into_iter().chain(steps))
}

/// A run stopped in the pull request it began in before it showed anything there, after `steps`.
pub(super) fn owing(steps: impl IntoIterator<Item = Step>) -> Run {
    begun_in_a_pull([Step::Stopped].into_iter().chain(steps))
}

/// Taken up because its person has it go on, and says nothing.
fn without_words() -> Step {
    taken_up_for(None, None)
}

fn out_of_time() -> Step {
    Step::Failed(Failure::Limit(Limit::Time))
}

#[test]
fn a_run_stopped_or_failed_after_its_claim_leaves_the_pull_request_it_began_in_to_its_person() {
    for (end, why) in [
        (Step::Stopped, Unfinished::Stopped),
        (
            out_of_time(),
            Unfinished::Failed(Failure::Limit(Limit::Time)),
        ),
    ] {
        let run = begun_in_a_pull([end]);
        assert_eq!(*run.state(), State::WaitingForPerson(pr()));
        assert_eq!(run.published(), Some(&pr()));
        assert_eq!(run.unfinished(), Some(&why));
    }
}

#[test]
fn a_run_that_showed_nothing_yet_is_given_its_item_when_it_goes_on_wherever_it_ended() {
    let ways = [
        ("before its tree was ready", vec![Step::Stopped]),
        ("at its first work", vec![prepared(), Step::Stopped]),
        ("at a limit", vec![prepared(), out_of_time()]),
        (
            "while its work was checked",
            vec![prepared(), Step::Implemented, Step::Stopped],
        ),
        (
            "while it mended the work",
            vec![
                prepared(),
                Step::Implemented,
                checked(&[false]),
                Step::Stopped,
            ],
        ),
        (
            "a second time",
            vec![Step::Stopped, without_words(), prepared(), Step::Stopped],
        ),
        (
            "with a review that its person asked for",
            vec![Step::Stopped, look_over(), prepared(), approved()],
        ),
    ];
    for (way, steps) in ways {
        let waits = begun_in_a_pull(steps);
        assert_eq!(*waits.state(), State::WaitingForPerson(pr()), "{way}");
        assert!(waits.owes_its_item(), "{way}");
        let run = waits.after(without_words(), Spent::default());
        let run = walk(
            run.unwrap_or_else(|error| panic!("{way}: {error}")),
            [prepared()],
        );
        assert_eq!(*run.state(), State::Implementing(Assignment::Item), "{way}");

        let words = said("w-1", "Keep the old button.");
        let run = walk(waits, [taken_up_for(Some(words.clone()), None), prepared()]);
        assert_eq!(*run.state(), State::Implementing(Assignment::Item), "{way}");
        assert_eq!(run.told(), [words], "{way}: it hears them with the item");
    }
}

#[test]
fn the_item_is_owed_no_more_once_work_is_shown_nothing_is_to_be_added_or_no_round_is_left() {
    let work = || [prepared(), Step::Implemented];
    let ways = [
        (
            "shown",
            [
                &work()[..],
                &[checked(&[true]), approved(), Step::Published(pr())],
            ]
            .concat(),
        ),
        ("nothing to add", vec![prepared(), Step::LeftAsItWas]),
        (
            "no round left",
            [
                &work()[..],
                &[checked(&[false]), Step::Implemented, checked(&[false])],
            ]
            .concat(),
        ),
    ];
    for (way, steps) in ways {
        let before = begun_in_a_pull(steps[..steps.len() - 1].iter().cloned());
        assert!(before.owes_its_item(), "{way}: not before that");
        let run = begun_in_a_pull(steps);
        assert_eq!(*run.state(), State::WaitingForPerson(pr()), "{way}");
        assert!(!run.owes_its_item(), "{way}");
        assert!(
            run.after(without_words(), Spent::default()).is_err(),
            "{way}: there is nothing to go on with"
        );
    }
}

/// The start of a run on a branch of its own, from the work that another run left.
fn from_another_run() -> Step {
    Step::Assigned(Workplace {
        from: Some(StartCommit::OnlyHere {
            commit: theirs(),
            shown: None,
        }),
        ..workplace()
    })
}

/// Words may ask for no change, so nothing is missing where they brought none.
#[test]
fn a_run_that_adds_nothing_to_the_work_it_began_from_ends_with_that_reason_and_after_words_alone_with_none()
 {
    let left = || [prepared(), Step::LeftAsItWas];
    let in_a_pull = begun_in_a_pull(left());
    assert_eq!(*in_a_pull.state(), State::WaitingForPerson(pr()));
    let why = Unfinished::Failed(Failure::NothingAdded);
    assert_eq!(in_a_pull.unfinished(), Some(&why));

    let words = taken_up_for(Some(said("w-1", "Why is it round?")), None);
    let asked = walk(in_a_pull, [vec![words], left().to_vec()].concat());
    assert_eq!(*asked.state(), State::WaitingForPerson(pr()));
    assert_eq!(asked.unfinished(), None);

    let from_a_run = roomy([vec![from_another_run()], left().to_vec()].concat());
    assert_eq!(*from_a_run.state(), State::Failed(Failure::NothingAdded));
}

#[test]
fn an_agent_may_leave_work_as_it_is_that_it_was_given_with_the_item() {
    assert!(begun_in_a_pull([prepared()]).may_leave_as_it_is());
    assert!(!roomy([prepared()]).may_leave_as_it_is(), "there is none");
    for begins in [in_a_pull(), from_another_run()] {
        let to_reproduce = [begins, prepared()];
        let to_the_fix = [&to_reproduce[..], &[Step::Implemented, passed()]].concat();
        for (steps, may) in [(&to_reproduce[..], false), (&to_the_fix, true)] {
            let run = following(1, steps.iter().cloned());
            assert_eq!(run.may_leave_as_it_is(), may, "{:?}", stands_on(&run));
            assert_eq!(run.after(Step::LeftAsItWas, Spent::default()).is_ok(), may);
        }
    }
}

/// To bring the base in is no work on the item, whoever settles the conflicts.
#[test]
fn a_base_that_comes_in_first_does_not_stand_for_the_item() {
    let to_the_base = || taken_up_for(None, Some(base()));
    for comes_in in [vec![Step::BroughtIn], vec![conflicts(), Step::BroughtIn]] {
        let run = begun_in_a_pull([vec![Step::Stopped, to_the_base()], comes_in].concat());
        assert_eq!(*run.state(), State::Implementing(Assignment::Item));
        assert_eq!(run.workplace().unwrap().base, base().base);
    }

    // The first step of this one changes no file, and a conflict is settled in the files.
    let plan_first =
        new_run(limits(Duration::HOUR, 1, None)).following(Pipeline::plan_first().clone());
    let comes_in = [in_a_pull(), Step::Stopped, to_the_base(), conflicts()];
    let settling = walk(plan_first, comes_in);
    assert_eq!(
        *settling.state(),
        State::Implementing(Assignment::Conflicts)
    );
    assert!(!settling.answers_in_words());
    let planning = worked(settling, 1, [Step::BroughtIn]);
    assert_eq!(*planning.state(), State::Implementing(Assignment::Item));
    assert_eq!(stands_on(&planning), Some("plan"));
    assert!(planning.answers_in_words());
}

#[test]
fn work_that_was_never_shown_begins_with_the_first_step_of_its_pipeline_again() {
    let to_the_fix = [in_a_pull(), prepared(), Step::Implemented, passed()];
    let run = following(1, to_the_fix);
    assert_eq!(stands_on(&run), Some("fix"));
    let again = walk(run, [Step::Stopped, without_words(), prepared()]);
    assert_eq!(stands_on(&again), Some("reproduce"));
    assert_eq!(*again.state(), State::Implementing(Assignment::Item));
}

#[test]
fn where_the_work_began_is_kept_on_its_branch_and_on_no_other() {
    let place = |branch: &str, from: Option<&str>| Workplace {
        branch: BranchName::parse(branch).unwrap(),
        from: from.map(sha).map(StartCommit::Shown),
        ..workplace()
    };
    let same = || place("alice/42-refund", None);
    let taken_up_at = |place: Workplace| {
        Step::TakenUp(Box::new(TakenUp {
            place,
            said: Some(said("w-1", "Keep the old button.")),
            brings: None,
            goes_back: None,
            as_it_is: None,
        }))
    };
    let once = || vec![Step::Stopped, taken_up_at(same())];
    for (way, steps, from) in [
        ("prepared", vec![prepared()], Some("ffff6666")),
        ("taken up", once(), Some("ffff6666")),
        (
            "taken up twice",
            [once(), vec![prepared()], once()].concat(),
            Some("ffff6666"),
        ),
        (
            "looked at",
            vec![Step::Stopped, look_over()],
            Some("ffff6666"),
        ),
        (
            "ready to be looked at",
            vec![Step::Stopped, look_over(), prepared()],
            Some("ffff6666"),
        ),
        (
            "from a commit of its own",
            vec![
                Step::Stopped,
                taken_up_at(place("alice/42-refund", Some("bbbb2222"))),
            ],
            Some("bbbb2222"),
        ),
        (
            "on another branch",
            vec![Step::Stopped, taken_up_at(place("alice/42-again", None))],
            None,
        ),
    ] {
        let run = begun_in_a_pull(steps);
        let from = from.map(sha).map(StartCommit::Shown);
        assert_eq!(run.workplace().unwrap().from, from, "{way}");
    }
}

/// The commit of others that a run goes on from has the run's own work below it.
#[test]
fn work_is_called_that_of_others_only_where_the_run_began_from_it_and_up_to_the_commit_it_began_at()
{
    let goes_on_from_others = || {
        let place = Workplace {
            from: Some(StartCommit::Shown(sha("bbbb2222"))),
            ..workplace()
        };
        Step::TakenUp(Box::new(TakenUp {
            place,
            said: Some(said("w-1", "Keep the old button.")),
            brings: None,
            goes_back: None,
            as_it_is: None,
        }))
    };
    for (begins, began_from) in [
        (Step::Assigned(workplace()), None),
        (in_a_pull(), Some(theirs())),
        (from_another_run(), Some(theirs())),
    ] {
        let shown = [
            begins,
            prepared(),
            Step::Implemented,
            checked(&[true]),
            approved(),
            Step::Published(pr()),
        ];
        let run = roomy(shown.into_iter().chain([goes_on_from_others()]));
        assert_eq!(run.began_from(), began_from.as_ref());
        assert_eq!(run.given().work_there.is_some(), began_from.is_some());
        assert_eq!(run.workplace().unwrap().start(), &sha("bbbb2222"));
    }
}

#[test]
fn going_back_with_its_files_to_the_first_turn_brings_back_what_that_added_to_the_work_of_others() {
    let worked = worked(begun_in_a_pull([prepared()]), 1, [Step::Implemented]);
    let waits = walk(worked, [Step::Stopped]);
    let asked = going(&waits, "w-4", after(1), true, stood(1));
    let up = Step::TakenUp(Box::new(TakenUp {
        place: workplace(),
        said: None,
        brings: None,
        goes_back: Some(asked),
        as_it_is: None,
    }));
    let run = walk(waits, [up, went_back()]);
    assert_eq!(run.files_of(after(1)), Some(FilesOf::Can(commit(1))));
    assert_eq!(run.workplace().unwrap().start(), &theirs());

    let run = walk(run, [prepared()]);
    assert_eq!(*run.state(), State::Implementing(Assignment::Item));
    assert_eq!(keys(run.told()), ["w-4"]);
}

/// A yw that knows no owed item reads the run of every other start as it did.
#[test]
fn only_a_run_that_owes_its_item_writes_that_down() {
    let written = |run: &Run| serde_json::to_value(run).unwrap();
    let owes = begun_in_a_pull([]);
    assert_eq!(written(&owes)["owes_its_item"], json!(true));
    assert_eq!(serde_json::from_value::<Run>(written(&owes)).unwrap(), owes);
    let from_the_base = roomy([Step::Assigned(workplace()), prepared()]);
    assert_eq!(written(&from_the_base).get("owes_its_item"), None);
}
