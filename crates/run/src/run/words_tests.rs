//! What a person asks for together with their words, and a session of the agent that was told nothing.

use yw_domain::run::agents::ProfileName;
use yw_domain::run::wishes::{ChosenAgents, WordsWish};

use super::*;

fn agents(profile: Option<&str>) -> ChosenAgents {
    ChosenAgents {
        profile: profile.map(|name| ProfileName::parse(name).unwrap()),
    }
}

fn wish(new_session: bool, chosen: Option<ChosenAgents>) -> WordsWish {
    WordsWish::new(new_session, chosen).unwrap()
}

fn a_new_session() -> WordsWish {
    wish(true, None)
}

fn asking_for(key: &str, wish: Option<WordsWish>) -> SaidToRun {
    SaidToRun {
        wish,
        ..said(key, "Begin anew.")
    }
}

fn answer_while_told(text: &str) -> Step {
    Step::Explained {
        text: text.to_owned(),
        outcome: None,
        said: Some(Box::new(asking_for("w-1", Some(a_new_session())))),
    }
}

/// The run once its agent goes on in a new session.
fn begun_anew(mut run: Run) -> Run {
    run.wish_is_done(GoesOnIn::NewSession);
    run
}

fn is_untold(run: &Run) -> bool {
    run.given().handing_over.is_some()
}

#[test]
fn what_is_asked_for_with_words_is_kept_whichever_way_the_words_come() {
    let budget = || limits(Duration::HOUR, 0, Some(money(100)));
    let told = || Step::Told(asking_for("w-1", Some(a_new_session())));
    let up = || taken_up_for(Some(asking_for("w-1", Some(a_new_session()))), None);
    let ways = [
        ("while the agent works", roomy([prepared()]), told(), 0),
        ("while the work is checked", roomy(to_review()), told(), 0),
        ("on an open pull request", roomy(to_waiting()), up(), 0),
        (
            "during an answer that another step follows",
            begun(a_plan_first(), budget()),
            answer_while_told(PLAN),
            0,
        ),
        (
            "during an answer that a person reads next",
            begun(research(), budget()),
            answer_while_told(PLAN),
            0,
        ),
        (
            "during an answer after which no agent can start",
            begun(research(), budget()),
            answer_while_told(PLAN),
            100,
        ),
        (
            "during an answer that says nothing",
            begun(research(), budget()),
            answer_while_told(" \n"),
            0,
        ),
    ];
    for (way, run, step, cost) in ways {
        assert_eq!(run.wish(), None, "{way}");
        let run = run
            .after(step, Spent::agent(NOTHING, Some(money(cost)), None))
            .unwrap();
        assert_eq!(run.wish(), Some(&a_new_session()), "{way}");
        let asked_for = asking_for("w-1", Some(a_new_session()));
        assert_eq!(run.told(), [asked_for], "{way}");
        assert!(!is_untold(&run), "{way}: nobody began a session yet");
    }
}

#[test]
fn words_that_ask_for_more_add_to_what_was_asked_for_and_others_change_none_of_it() {
    let (fast, careful) = (agents(Some("fast")), agents(Some("careful")));
    let usual = agents(None);
    for (first, then, both) in [
        (a_new_session(), None, a_new_session()),
        (
            a_new_session(),
            Some(wish(false, Some(fast.clone()))),
            wish(true, Some(fast.clone())),
        ),
        (
            wish(false, Some(fast.clone())),
            Some(a_new_session()),
            wish(true, Some(fast.clone())),
        ),
        (
            wish(true, Some(fast.clone())),
            Some(wish(false, Some(careful.clone()))),
            wish(true, Some(careful)),
        ),
        (
            wish(false, Some(fast)),
            Some(wish(false, Some(usual.clone()))),
            wish(false, Some(usual)),
        ),
    ] {
        let run = roomy([
            prepared(),
            Step::Told(asking_for("w-1", Some(first))),
            Step::Told(asking_for("w-2", then)),
        ]);
        assert_eq!(run.wish(), Some(&both));
    }
}

#[test]
fn a_wish_that_is_done_leaves_the_run_where_it_stands_and_only_a_new_session_was_told_nothing() {
    let sent_back = roomy([to_review(), vec![sent_back()]].concat());
    let told = Step::Told(asking_for("w-1", Some(a_new_session())));
    let asked_for = walk(sent_back, [told]);
    for (goes_on_in, untold) in [(GoesOnIn::SameSession, false), (GoesOnIn::NewSession, true)] {
        let mut run = asked_for.clone();
        run.wish_is_done(goes_on_in);
        assert_eq!((run.wish(), is_untold(&run)), (None, untold));
        assert_eq!(*run.state(), State::Implementing(Assignment::Findings));
        assert_eq!((run.fixes(), run.told()), (1, asked_for.told()));
    }

    let mut other_agent = begun_anew(asked_for);
    other_agent.wish_is_done(GoesOnIn::SameSession);
    assert!(is_untold(&other_agent), "it still heard nothing");
}

#[test]
fn a_wish_that_is_done_does_not_come_back_with_its_words_and_one_that_is_not_outlives_the_work() {
    let asked_for = || {
        let told = Step::Told(asking_for("w-1", Some(a_new_session())));
        roomy([to_ci(), vec![told]].concat())
    };
    let worked_on = || walk(begun_anew(asked_for()), [Step::Implemented]);
    for (run, left) in [
        (begun_anew(asked_for()), None),
        (worked_on(), None),
        (asked_for(), Some(a_new_session())),
    ] {
        for end in [Step::Stopped, Step::Failed(Failure::AgentFailed)] {
            let again = walk(run.clone(), [end, taken_up_for(None, None), prepared()]);
            assert_eq!(*again.state(), State::Implementing(Assignment::Words));
            assert_eq!(
                again.told(),
                [asking_for("w-1", Some(a_new_session()))],
                "the words themselves say what was asked for"
            );
            assert_eq!(again.wish(), left.as_ref());
        }
    }
}

#[test]
fn a_session_is_told_once_the_agent_at_work_came_to_its_answer_and_by_nothing_else() {
    let settling = || roomy([to_the_base(), vec![conflicts()]].concat());
    let at_words = || roomy([to_ci(), vec![told()]].concat());
    let answering = || begun(a_plan_first(), limits(Duration::HOUR, 0, None));
    for (run, step) in [
        (roomy([prepared()]), Step::Implemented),
        (roomy([prepared()]), asked()),
        (at_words(), Step::LeftAsItWas),
        (answering(), explained(PLAN)),
        (settling(), Step::BroughtIn),
        (settling(), conflicts()),
    ] {
        let named = step.name();
        let run = walk(begun_anew(run), [step]);
        assert!(!is_untold(&run), "{named}");
    }

    for (run, steps) in [
        (roomy([prepared()]), vec![Step::CutOff, told()]),
        (answering(), vec![explained(" \n")]),
        (
            at_words(),
            vec![Step::Stopped, taken_up_for(None, None), prepared()],
        ),
        (
            roomy([prepared()]),
            vec![Step::Failed(Failure::AgentFailed)],
        ),
        // Everything here is the work of the machine, of a reviewer and of the forge.
        (
            roomy(to_waiting()),
            vec![
                taken_up_for(None, Some(base())),
                Step::BroughtIn,
                checked(&[true]),
                Step::CutOff,
                approved(),
                Step::Recheck,
                checked(&[true]),
                sent_back(),
            ],
        ),
        (
            roomy(to_publishing()),
            vec![
                rebased(),
                checked(&[true]),
                approved(),
                Step::Published(pr()),
                Step::AwaitsCi,
                checked(&[false]),
            ],
        ),
        (
            roomy([to_waiting(), vec![taken_up_for(None, Some(base()))]].concat()),
            vec![conflicts()],
        ),
    ] {
        let mut run = begun_anew(run);
        for step in steps {
            let named = step.name();
            run = walk(run, [step]);
            assert!(is_untold(&run), "{named}");
        }
    }
}

#[test]
fn a_new_session_has_not_broken_off_yet_whatever_the_one_before_it_did() {
    let most = usize::try_from(Run::MOST_CUTS).unwrap();
    let cuts = || vec![Step::CutOff; most];
    let mut tired = roomy([vec![prepared()], cuts()].concat());
    tired.wish_is_done(GoesOnIn::SameSession);
    assert_eq!(tired.cuts(), Run::MOST_CUTS);

    let anew = begun_anew(tired);
    assert!(!anew.was_cut_off());
    let again = walk(anew, cuts());
    assert_eq!(*again.state(), State::Implementing(Assignment::Item));
}

#[test]
fn chosen_agents_are_waited_for_once_an_agent_is_to_do_the_work_and_until_they_took_it_over() {
    let fast = || agents(Some("fast"));
    let told = |wish| Step::Told(asking_for("w-1", Some(wish)));
    let asked = wish(false, Some(fast()));
    let preparing = walk(
        new_run(limits(Duration::HOUR, 0, None)),
        [told(asked.clone())],
    );
    assert_eq!(
        preparing.awaits_agents(),
        None,
        "its tree is made by nobody"
    );

    let mut at_work = walk(preparing, [prepared()]);
    assert_eq!(at_work.awaits_agents(), Some(&fast()));
    at_work.wish_is_done(GoesOnIn::SameSession);
    assert_eq!(at_work.awaits_agents(), None);

    let anew = roomy([prepared(), told(a_new_session())]);
    assert_eq!(anew.awaits_agents(), None, "the same agent begins it");
}

#[test]
fn a_run_whose_chosen_agents_cannot_work_is_held_up_with_its_work_still_to_do() {
    let gone = || Step::HeldUp("no profile fast".to_owned());
    let asked = Step::Told(asking_for(
        "w-1",
        Some(wish(false, Some(agents(Some("fast"))))),
    ));
    let mut run = roomy([prepared(), asked, gone()]);
    assert_eq!(
        (run.held_up(), run.goes_on()),
        (Some("no profile fast"), false)
    );
    assert_eq!(*run.state(), State::Implementing(Assignment::Item));
    run.go_on();
    assert_eq!(run.awaits_agents(), Some(&agents(Some("fast"))));

    let theirs = roomy([prepared()]);
    let refused = theirs.after(gone(), Spent::default());
    assert!(refused.is_err(), "work that nobody else was chosen for");
}

#[test]
fn a_run_with_a_wish_and_a_session_that_was_told_nothing_is_read_back_as_it_was_written() {
    let both = wish(true, Some(agents(None)));
    let asks = roomy([prepared(), Step::Told(asking_for("w-1", Some(both)))]);
    for run in [asks.clone(), begun_anew(asks)] {
        let written = serde_json::to_string(&run).unwrap();
        assert_eq!(serde_json::from_str::<Run>(&written).unwrap(), run);
    }
}
