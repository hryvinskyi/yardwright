use super::agents::{AgentProgramName, AgentWord, ProfileName, RunAgent};
use super::sessions::{PutOff, RunSession, RunSessions, SessionContext, SessionNumber, WhyPutOff};
use super::turns::{AgentTurn, RunTurns, TurnFiles, TurnNumber};
use super::wishes::WishKind;
use crate::item::SendingKey;
use crate::testing::{at, on_the_wire};

fn agent(model: Option<&str>) -> RunAgent {
    RunAgent {
        program: AgentProgramName::parse("Agent One").unwrap(),
        model: model.map(|model| AgentWord::parse(model).unwrap()),
        effort: None,
    }
}

/// The form a run's sessions travel in and are stored in.
#[test]
fn a_session_travels_with_its_agent_and_without_what_nobody_told_of_it() {
    let number = |number| SessionNumber::new(number).unwrap();
    let sessions = RunSessions::new(
        number(2),
        vec![
            RunSession {
                number: number(1),
                agents: Some(ProfileName::parse("fast").unwrap()),
                agent: agent(Some("one-large")),
                began_at: at(0),
                context: Some(SessionContext::new(410_000.into(), 1_000_000.into()).unwrap()),
                shortened: 1,
            },
            RunSession {
                number: number(2),
                agents: None,
                agent: agent(None),
                began_at: at(0),
                context: None,
                shortened: 0,
            },
        ],
    )
    .unwrap();
    let json = serde_json::to_value(&sessions).unwrap();
    let began_at = &json["list"][0]["began_at"];
    assert!(began_at.is_string());
    assert_eq!(
        json,
        serde_json::json!({
            "current": 2,
            "list": [
                {
                    "number": 1,
                    "agents": "fast",
                    "program": "Agent One",
                    "model": "one-large",
                    "began_at": began_at,
                    "context": { "used": 410_000, "window": 1_000_000 },
                    "shortened": 1,
                },
                { "number": 2, "program": "Agent One", "began_at": began_at },
            ],
        })
    );
    assert_eq!(
        serde_json::from_value::<RunSessions>(json).unwrap(),
        sessions
    );
}

#[test]
fn the_next_session_is_numbered_one_higher_and_worked_in_and_the_last_a_run_may_have_is_followed_by_none()
 {
    let mut sessions = RunSessions::begun(None, agent(None), at(0));
    let fast = ProfileName::parse("fast").unwrap();
    let large = agent(Some("one-large"));
    sessions
        .begin_next(Some(fast.clone()), large.clone(), at(60))
        .unwrap();
    let second = RunSession {
        number: SessionNumber::new(2).unwrap(),
        agents: Some(fast),
        agent: large,
        began_at: at(60),
        context: None,
        shortened: 0,
    };
    assert_eq!(sessions.current(), second.number);
    assert_eq!(sessions.all().len(), 2);
    assert_eq!(sessions.all().last(), Some(&second));

    while !sessions.are_full() {
        sessions.begin_next(None, agent(None), at(60)).unwrap();
    }
    let full = sessions.clone();
    assert!(sessions.begin_next(None, agent(None), at(60)).is_err());
    assert_eq!(sessions, full);
}

#[test]
fn another_agent_leads_the_session_a_run_works_in_and_none_before_it() {
    let mut sessions = RunSessions::begun(None, agent(None), at(0));
    sessions.begin_next(None, agent(None), at(60)).unwrap();
    let size = SessionContext::new(410_000.into(), 1_000_000.into()).ok();
    sessions.measure(size, 1);
    let (fast, large) = (
        ProfileName::parse("fast").unwrap(),
        agent(Some("one-large")),
    );
    let before = sessions.clone();
    sessions.led_by(Some(fast.clone()), large.clone());
    let led = RunSession {
        agents: Some(fast),
        agent: large,
        ..before.all()[1].clone()
    };
    assert_eq!(sessions.all(), [before.all()[0].clone(), led]);
    assert_eq!(sessions.current(), before.current());
}

#[test]
fn a_session_an_agent_a_wish_or_a_turn_is_news_of_a_run_and_how_large_a_session_grew_is_not() {
    let before = RunSessions::begun(None, agent(None), at(0));
    let news: [fn(RunSessions) -> RunSessions; 5] = [
        |mut now| {
            now.begin_next(None, agent(None), at(60)).unwrap();
            now
        },
        |mut now| {
            now.led_by(None, agent(Some("one-large")));
            now
        },
        |now| now.taking(std::iter::once(WishKind::NewSession).collect()),
        |now| {
            now.putting_off(Some(PutOff {
                key: SendingKey::parse("w-1").unwrap(),
                why: WhyPutOff::NoAgents,
            }))
        },
        |now| {
            let turn = AgentTurn {
                number: TurnNumber::new(1).unwrap(),
                session: SessionNumber::FIRST,
                at: at(0),
                files: TurnFiles::Can,
                left_talk: false,
                left_work: false,
            };
            now.with_turns(RunTurns::new(vec![turn], Vec::new()).unwrap())
        },
    ];
    for (index, change) in news.into_iter().enumerate() {
        assert!(change(before.clone()).are_news_after(&before), "{index}");
    }
    let mut grown = before.clone();
    grown.measure(
        SessionContext::new(410_000.into(), 1_000_000.into()).ok(),
        1,
    );
    assert_ne!(grown, before);
    assert!(!grown.are_news_after(&before));
}

#[test]
fn sessions_are_numbered_from_1_to_100_with_none_missing_and_the_current_one_among_them() {
    let read = |current: u32, numbers: &[u32]| {
        let session = |number| serde_json::json!({ "number": number, "program": "Agent One", "began_at": "2026-03-01T10:00:00Z" });
        let list: Vec<_> = numbers.iter().map(session).collect();
        serde_json::from_value::<RunSessions>(
            serde_json::json!({ "current": current, "list": list }),
        )
    };
    let up_to = |last: u32| (1..=last).collect::<Vec<_>>();
    for (current, numbers, is_read) in [
        (1, up_to(1), true),
        (100, up_to(100), true),
        (1, up_to(101), false),
        (1, Vec::new(), false),
        (1, vec![1, 3], false),
        (3, up_to(2), false),
    ] {
        let sessions = read(current, &numbers);
        assert_eq!(sessions.is_ok(), is_read, "{current} of {numbers:?}");
    }
    assert!(SessionNumber::new(0).is_err());
}

#[test]
fn a_context_has_a_window_and_may_be_told_to_hold_more_than_that() {
    let read = |json| serde_json::from_str::<SessionContext>(json);
    assert!(read(r#"{"used":2,"window":1}"#).is_ok());
    assert!(read(r#"{"used":0,"window":0}"#).is_err());
}

#[test]
fn a_session_is_as_large_as_its_program_told_last_until_it_is_shortened_without_a_new_size() {
    let size = |used: u64| SessionContext::new(used.into(), 1_000.into()).unwrap();
    let number = |number| SessionNumber::new(number).unwrap();
    let session = |of| RunSession {
        number: number(of),
        agents: None,
        agent: agent(None),
        began_at: at(0),
        context: Some(size(400)),
        shortened: 1,
    };
    for (told, shortened, large, times) in [
        (Some(100), 2, Some(100), 3),
        (None, 0, Some(400), 1),
        (None, 1, None, 2),
    ] {
        let mut sessions = RunSessions::new(number(1), vec![session(1), session(2)]).unwrap();
        sessions.measure(told.map(size), shortened);
        let now = RunSession {
            context: large.map(size),
            shortened: times,
            ..session(1)
        };
        assert_eq!(sessions.all(), [now, session(2)], "{told:?} {shortened}");
    }
}

#[test]
fn a_machine_tells_what_it_can_do_with_words_and_which_ones_it_put_off() {
    let bare = RunSessions::begun(None, agent(None), at(0));
    let alone = serde_json::to_value(&bare).unwrap();
    for (name, why) in [
        ("no_agents", WhyPutOff::NoAgents),
        ("not_ready", WhyPutOff::NotReady),
        ("too_many_sessions", WhyPutOff::TooManySessions),
        ("branches_apart", WhyPutOff::BranchesApart),
        ("file_in_the_way", WhyPutOff::FileInTheWay),
        ("submodule_moved", WhyPutOff::SubmoduleMoved),
        ("tree_locked", WhyPutOff::TreeLocked),
        ("commit_gone", WhyPutOff::CommitGone),
        ("others_came_in", WhyPutOff::OthersCameIn),
        ("other", WhyPutOff::Other),
    ] {
        let put_off = PutOff {
            key: SendingKey::parse("w-1").unwrap(),
            why,
        };
        let takes = [WishKind::NewSession].into_iter().collect();
        let sessions = bare.clone().taking(takes).putting_off(Some(put_off));
        let mut expected = alone.clone();
        expected["takes"] = serde_json::json!(["new_session"]);
        expected["put_off"] = serde_json::json!({ "key": "w-1", "why": name });
        assert_eq!(on_the_wire(&sessions), expected);
    }
}

#[test]
fn what_a_newer_machine_can_do_and_why_it_put_words_off_leave_the_sessions_readable() {
    let bare = RunSessions::begun(None, agent(None), at(0));
    let mut told = serde_json::to_value(&bare).unwrap();
    told["takes"] = serde_json::json!(["fly", "agents"]);
    told["put_off"] = serde_json::json!({ "key": "w-1", "why": "full_moon" });
    let read: RunSessions = serde_json::from_value(told).unwrap();
    let put_off = PutOff {
        key: SendingKey::parse("w-1").unwrap(),
        why: WhyPutOff::Other,
    };
    let takes = [WishKind::Agents].into_iter().collect();
    assert_eq!(read, bare.taking(takes).putting_off(Some(put_off)));
}
