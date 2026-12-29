//! What a member asks of a run together with their words, and whether the run's machine can do it.

use super::RunState;
use super::agents::{AgentProgramName, ProfileName, RunAgent};
use super::sessions::{RunSession, RunSessions, SessionNumber};
use super::wishes::{ChosenAgents, WishKind, WishKinds, WishRefused, WordsWish, decide_wish};
use crate::testing::at;

fn chosen(profile: Option<&str>) -> ChosenAgents {
    ChosenAgents {
        profile: profile.map(|name| ProfileName::parse(name).unwrap()),
    }
}

fn wish(new_session: bool, agents: Option<ChosenAgents>) -> WordsWish {
    WordsWish::new(new_session, agents).unwrap()
}

fn kinds(kinds: &[WishKind]) -> WishKinds {
    kinds.iter().copied().collect()
}

/// As many sessions of a run whose machine can do what `takes` names.
fn sessions(count: u32, takes: WishKinds) -> RunSessions {
    let session = |number| RunSession {
        number: SessionNumber::new(number).unwrap(),
        agents: None,
        agent: RunAgent {
            program: AgentProgramName::parse("some-agent").unwrap(),
            model: None,
            effort: None,
        },
        began_at: at(0),
        context: None,
        shortened: 0,
    };
    let list = (1..=count).map(session).collect();
    let sessions = RunSessions::new(SessionNumber::FIRST, list).unwrap();
    sessions.taking(takes)
}

#[test]
fn a_wish_travels_as_what_it_asks_for_and_nothing_else() {
    for (json, expected) in [
        (r#"{"new_session":true}"#, wish(true, None)),
        (
            r#"{"agents":{"profile":"fast"}}"#,
            wish(false, Some(chosen(Some("fast")))),
        ),
        (
            r#"{"agents":{"profile":null}}"#,
            wish(false, Some(chosen(None))),
        ),
        (
            r#"{"new_session":true,"agents":{"profile":"careful"}}"#,
            wish(true, Some(chosen(Some("careful")))),
        ),
        (r#"{"to":"reviewer"}"#, WordsWish::for_review(None)),
        (
            r#"{"to":"reviewer","agents":{"profile":"careful"}}"#,
            WordsWish::for_review(Some(chosen(Some("careful")))),
        ),
    ] {
        let read: WordsWish = serde_json::from_str(json).unwrap();
        assert_eq!(read, expected, "{json}");
        assert_eq!(serde_json::to_string(&read).unwrap(), json);
    }
    let same_session = r#"{"new_session":false,"agents":{"profile":"fast"}}"#;
    assert_eq!(
        serde_json::from_str::<WordsWish>(same_session).unwrap(),
        wish(false, Some(chosen(Some("fast"))))
    );
}

#[test]
fn a_wish_for_nothing_and_one_not_understood_whole_are_refused() {
    for json in [
        "{}",
        r#"{"new_session":false}"#,
        r#"{"new_session":true,"color":"red"}"#,
        r#"{"agents":{"profile":"fast","color":"red"}}"#,
        // Which agent is meant has to be said: `null` names the usual one.
        r#"{"agents":{}}"#,
        r#"{"to":"somebody"}"#,
        // A review changes nothing of the session.
        r#"{"to":"reviewer","new_session":true}"#,
    ] {
        assert!(serde_json::from_str::<WordsWish>(json).is_err(), "{json}");
    }
}

#[test]
fn a_review_is_asked_for_alone_and_whoever_does_it_does_not_go_on_with_the_work() {
    for agents in [None, Some(chosen(Some("careful")))] {
        let wish = WordsWish::for_review(agents.clone());
        assert_eq!(wish.kinds(), kinds(&[WishKind::Review]));
        assert_eq!(wish.agents(), None);
        let review = wish.review().unwrap();
        assert_eq!(review.agents, agents);
    }
    assert_eq!(wish(true, Some(chosen(None))).review(), None);
}

#[test]
fn the_kinds_a_yw_does_not_know_are_passed_over_in_a_list_and_in_a_line() {
    let both = kinds(&[WishKind::NewSession, WishKind::Agents]);
    let read: WishKinds = serde_json::from_str(r#"["agents","fly","new_session"]"#).unwrap();
    assert_eq!(read, both);
    assert_eq!(
        serde_json::to_string(&read).unwrap(),
        r#"["new_session","agents"]"#
    );
    for (line, expected, written) in [
        ("agents,fly,new_session", &both, "new_session,agents"),
        ("", &WishKinds::default(), ""),
    ] {
        let read = WishKinds::named_in(line);
        assert_eq!(&read, expected, "{line:?}");
        assert_eq!(read.to_string(), written);
    }
}

#[test]
fn a_wish_is_taken_when_the_machine_can_do_all_of_it_and_there_is_room_for_the_session() {
    use WishKind::{Agents, NewSession};
    let new = wish(true, None);
    let fast = wish(false, Some(chosen(Some("fast"))));
    let both = wish(true, Some(chosen(None)));
    let most = SessionNumber::MAX;
    for (wish, told, expected) in [
        (&new, None, Err(WishRefused::NotUnderstood)),
        (
            &new,
            Some((1, &[Agents][..])),
            Err(WishRefused::NotUnderstood),
        ),
        (
            &fast,
            Some((1, &[NewSession])),
            Err(WishRefused::NotUnderstood),
        ),
        (
            &both,
            Some((1, &[NewSession])),
            Err(WishRefused::NotUnderstood),
        ),
        (&new, Some((1, &[NewSession])), Ok(())),
        (&both, Some((most - 1, &[NewSession, Agents])), Ok(())),
        (
            &both,
            Some((most, &[NewSession, Agents])),
            Err(WishRefused::TooManySessions),
        ),
        (&fast, Some((most, &[NewSession, Agents])), Ok(())),
        (&new, Some((most, &[])), Err(WishRefused::NotUnderstood)),
    ] {
        let sessions = told.map(|(count, takes)| sessions(count, kinds(takes)));
        let decided = decide_wish(wish, RunState::Implementing, sessions.as_ref());
        assert_eq!(decided, expected, "{wish:?} for {told:?}");
    }
}

#[test]
fn a_review_is_asked_for_while_the_pull_request_waits_for_its_person_and_only_of_a_yw_that_does_it()
{
    let review = WordsWish::for_review(Some(chosen(Some("careful"))));
    let full = sessions(SessionNumber::MAX, kinds(&[WishKind::Review]));
    for state in RunState::ALL {
        let expected = if state == RunState::WaitingForPerson {
            Ok(())
        } else {
            Err(WishRefused::NotWaiting)
        };
        assert_eq!(
            decide_wish(&review, state, Some(&full)),
            expected,
            "{state}"
        );
    }
    let changes_agents = sessions(1, kinds(&[WishKind::NewSession, WishKind::Agents]));
    let decided = decide_wish(&review, RunState::Implementing, Some(&changes_agents));
    assert_eq!(decided, Err(WishRefused::NotUnderstood), "it comes first");
}
