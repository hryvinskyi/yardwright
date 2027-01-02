//! A review of the open pull request that the person of a run asks for.

use serde_json::Value;

use yw_domain::run::agents::ProfileName;
use yw_domain::run::turns::{GoBack, GoBackTo, TurnNumber};
use yw_domain::run::wishes::{ChosenAgents, WordsWish};

use super::*;

const LOOK: &str = "Look at the rounding.";

/// What the person says to a reviewer whom the profile `careful` names.
fn to_a_reviewer(key: &str) -> SaidToRun {
    let profile = ProfileName::parse("careful").ok();
    SaidToRun {
        wish: Some(WordsWish::for_review(Some(ChosenAgents { profile }))),
        ..said(key, LOOK)
    }
}

/// They ask for a review under `key`.
fn asks_for_a_review(key: &str) -> Step {
    Step::LookOver(Box::new(LookOver {
        place: Workplace {
            tree: "/runs/r-1-again".into(),
            ..workplace()
        },
        request: ReviewRequest::try_from(to_a_reviewer(key)).unwrap(),
    }))
}

/// `run`, whose reviewer begins to look at what its person asks for.
fn looking(run: Run) -> Run {
    walk(run, [asks_for_a_review("w-9"), prepared()])
}

/// A run with everything of its pull request left to its person that a later step could lose: a fix round
/// used, words that its agent heard, and others that ask for a new session and were cut short.
fn left_with_words(run: Run, to_the_forge: Vec<Step>) -> Run {
    let anew = SaidToRun {
        wish: WordsWish::new(true, None).ok(),
        ..said("w-2", "Begin anew.")
    };
    let since = [told(), Step::LeftAsItWas, Step::AwaitsCi];
    let since = since.into_iter().chain([Step::Told(anew), Step::Stopped]);
    let run = walk(run, to_the_forge.into_iter().chain(since));
    assert_eq!(
        (run.fixes(), run.told().len(), run.heard().len()),
        (1, 1, 1)
    );
    assert_eq!(run.unfinished(), Some(&Unfinished::Stopped));
    assert!(run.review().is_some() && run.wish().is_some());
    run
}

/// Such a run by the usual pipeline, whose place is told by its state, and one by a pipeline of its own,
/// which writes its place down.
fn left_to_their_person() -> [Run; 2] {
    let mended = || vec![sent_back(), Step::Implemented];
    let usual = [to_review(), mended(), to_publishing().split_off(2)].concat();
    let usual = [usual, vec![Step::Published(pr()), Step::AwaitsCi]].concat();
    let own = [to_the_review(), mended(), vec![passed(), passed()]].concat();
    let own = [own, to_the_forge().split_off(to_the_review().len())].concat();
    [
        left_with_words(roomy([]), usual),
        left_with_words(following(1, []), own),
    ]
}

/// All that is written of `run` but where its tree is, what it took and what became of reviews.
fn rest_of(run: &Run) -> Value {
    let mut written = serde_json::to_value(run).unwrap();
    for own in ["workplace", "spent", "looks"] {
        written.as_object_mut().unwrap().remove(own);
    }
    written
}

#[test]
fn a_review_on_request_ends_with_its_person_whatever_came_of_it_and_everything_else_as_it_was() {
    let failed = |failure: Failure| {
        (
            vec![Step::Failed(failure.clone())],
            LookedOver::Failed(failure),
        )
    };
    let judged = |step: Step| {
        let Step::Reviewed(review) = &step else {
            panic!("{step:?}")
        };
        let judged = LookedOver::Judged(review.clone());
        (vec![step], judged)
    };
    let most = usize::try_from(Run::MOST_CUTS).unwrap();
    for (steps, end) in [
        judged(approved()),
        judged(sent_back()),
        failed(Failure::Limit(Limit::RoleTime)),
        failed(Failure::ReviewerChangedTheWork),
        (
            vec![Step::CutOff; most + 1],
            LookedOver::Failed(Failure::AgentFailed),
        ),
        (vec![Step::Stopped], LookedOver::Stopped),
    ] {
        for before in left_to_their_person() {
            let mut run = looking(before.clone());
            for step in steps.clone() {
                assert_eq!(*run.state(), State::LookingOver, "{end:?}");
                assert_eq!(run.awaits_agents(), None);
                run = walk(run, [step]);
            }
            assert_eq!(*run.state(), State::WaitingForPerson(pr()));
            assert_eq!(rest_of(&run), rest_of(&before), "{end:?}");
            assert_eq!(run.looked_over(), Some(&end));
            let again = walk(run, [asks_for_a_review("w-10")]);
            assert_eq!(
                (again.state(), again.looked_over()),
                (&State::Preparing, None)
            );
        }
    }
}

/// What a reviewer leaves in the tree is undone back to the commit the run remembers for it.
#[test]
fn a_review_does_not_begin_at_the_commit_that_an_agent_cut_short_began_at() {
    for mut before in left_to_their_person() {
        before.record_agent_head(sha("cccc3333"));
        assert_eq!(looking(before).agent_head(), None);
    }
}

#[test]
fn a_tree_that_somebody_else_changed_during_a_review_stays_for_its_person_to_look_at() {
    let changed = || Failure::WorkChanged("the branch moved".to_owned());
    for before in left_to_their_person() {
        let run = walk(looking(before.clone()), [Step::Failed(changed())]);
        assert_eq!(*run.state(), State::WaitingForPerson(pr()));
        assert!(run.tree_changed());
        assert_eq!(run.failure(), Some(&changed()));
        assert_eq!((run.told(), run.heard()), (before.told(), before.heard()));
        assert_eq!(run.review_request(), None);
    }
}

#[test]
fn a_reviewer_on_request_works_to_others_and_begins_nothing_that_a_limit_forbids() {
    let run = looking(roomy(to_waiting()));
    assert_eq!(run.state().plain(), RunState::Reviewing);

    let spends = |time, cost| Spent::agent(time, Some(money(cost)), None);
    for (took, limit) in [
        (spends(NOTHING, 5), Limit::Budget),
        (spends(Duration::HOUR, 0), Limit::Time),
    ] {
        let run = new_run(limits(Duration::HOUR, 1, Some(money(5))));
        let asked = walk(run, [to_waiting(), vec![asks_for_a_review("w-9")]].concat());
        let run = asked.after(prepared(), took).unwrap();
        assert_eq!(*run.state(), State::WaitingForPerson(pr()));
        let end = LookedOver::Failed(Failure::Limit(limit));
        assert_eq!((run.looked_over(), run.unfinished()), (Some(&end), None));
    }
}

#[test]
fn a_tree_that_cannot_be_made_ready_for_a_review_holds_the_run_up_until_its_person_has_it_go_on() {
    let asked = walk(roomy(to_waiting()), [asks_for_a_review("w-9")]);
    let mut run = walk(asked, [Step::HeldUp("the disk is full".to_owned())]);
    assert_eq!(
        (run.held_up(), run.goes_on()),
        (Some("the disk is full"), false)
    );
    run.go_on();
    assert_eq!(*walk(run, [prepared()]).state(), State::LookingOver);
}

#[test]
fn words_wait_while_a_review_is_under_way_and_are_worked_on_after_it_without_what_the_reviewer_heard()
 {
    let before = roomy(to_waiting());
    assert!(before.hears_words());
    let preparing = walk(before, [asks_for_a_review("w-9")]);
    let looking = walk(preparing.clone(), [prepared()]);
    for run in [&preparing, &looking] {
        assert!(!run.hears_words());
        assert!(run.after(told(), Spent::default()).is_err());
        assert_eq!(run.step_now(), None, "no step of the pipeline does it");
        let request = run.review_request().map(ReviewRequest::said);
        assert_eq!(request, Some(&to_a_reviewer("w-9")));
    }

    let over = walk(looking, [sent_back()]);
    assert!(over.hears_words());
    let work = [taken_up(), prepared(), Step::Implemented];
    let run = walk(over, work);
    assert_eq!(run.asked_for().said, [said("w-1", "Keep the old button.")]);
    assert_eq!(run.review(), None);
    assert_eq!(run.looked_over(), None, "it was of the work before");
    let asked_for = to_a_reviewer("w-9").key;
    assert!(run.knows(&asked_for), "they are not taken twice");
}

/// Whoever heard them as words would do them where the run stands.
#[test]
fn a_request_for_a_review_and_one_to_go_back_never_go_to_the_agent_as_words() {
    let to = GoBackTo::After(TurnNumber::new(1).unwrap());
    let to_go_back = SaidToRun {
        wish: Some(WordsWish::to_go_back(GoBack { to, files: false })),
        ..said("w-9", "Try it by hand.")
    };
    let answering = pipeline(vec![
        ("look", answers()),
        ("work", work("Do it.")),
        ("checks", required()),
    ]);
    let answering = new_run(limits(Duration::HOUR, 0, None)).following(answering);
    for request in [to_a_reviewer("w-9"), to_go_back] {
        let explained = Step::Explained {
            text: "Read.".to_owned(),
            outcome: None,
            said: Some(Box::new(request.clone())),
        };
        for (run, step) in [
            (roomy([prepared()]), Step::Told(request.clone())),
            (
                roomy(to_waiting()),
                taken_up_for(Some(request.clone()), None),
            ),
            (walk(answering.clone(), [prepared()]), explained),
        ] {
            let named = step.name();
            assert!(run.after(step, Spent::default()).is_err(), "{named}");
        }
    }
    let words = said("w-1", "Keep the old button.");
    assert_eq!(ReviewRequest::try_from(words), Err(NoReviewRequest));
}

fn answers() -> Does {
    Does::Answer {
        instructions: "Say how.".to_owned(),
        outcomes: Vec::new(),
    }
}

#[test]
fn a_review_on_request_is_read_back_as_it_was_and_never_without_its_state_nor_that_without_it() {
    let asked = walk(roomy(to_waiting()), [asks_for_a_review("w-9")]);
    let looking = walk(asked.clone(), [prepared()]);
    let over = walk(looking.clone(), [sent_back()]);
    for run in [&asked, &looking, &over] {
        let written = serde_json::to_string(run).unwrap();
        assert_eq!(serde_json::from_str::<Run>(&written).unwrap(), *run);
    }

    let with_state_of = |run: &Run, other: &Run| {
        let mut written = serde_json::to_value(run).unwrap();
        written["state"] = serde_json::to_value(other.state()).unwrap();
        serde_json::from_value::<Run>(written)
    };
    for (run, other) in [
        (&asked, &over),
        (&looking, &roomy([prepared()])),
        (&over, &looking),
    ] {
        let read = with_state_of(run, other);
        assert!(read.is_err(), "{:?} as {:?}", run.state(), other.state());
    }
}
