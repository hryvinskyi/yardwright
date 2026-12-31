//! What a run's person can go back to, as its machine tells them.

use serde_json::{Value, json};

use super::agents::{AgentProgramName, RunAgent};
use super::sessions::{RunSessions, SessionNumber};
use super::turns::{AgentTurn, GoBackTo, ReturnNumber, RunReturn, RunTurns, TurnFiles, TurnNumber};
use crate::testing::{at, on_the_wire};

fn turn(number: u32) -> AgentTurn {
    AgentTurn {
        number: TurnNumber::new(number).unwrap(),
        session: SessionNumber::FIRST,
        at: at(0),
        files: TurnFiles::Can,
        left_talk: false,
        left_work: false,
    }
}

fn after(number: u32) -> GoBackTo {
    GoBackTo::After(TurnNumber::new(number).unwrap())
}

fn before(number: u32) -> GoBackTo {
    GoBackTo::Before(ReturnNumber::new(number).unwrap())
}

fn went_back(number: u32, to: GoBackTo) -> RunReturn {
    RunReturn {
        number: ReturnNumber::new(number).unwrap(),
        at: at(0),
        to,
        files: true,
        files_before: TurnFiles::Can,
    }
}

fn sessions() -> RunSessions {
    let agent = RunAgent {
        program: AgentProgramName::parse("some-agent").unwrap(),
        model: None,
        effort: None,
    };
    RunSessions::begun(None, agent, at(0))
}

/// The sessions of a run as a machine tells them that says this of its turns and returns.
fn told(turns: Value, returns: Value) -> Value {
    let mut told = serde_json::to_value(sessions()).unwrap();
    told["turns"] = turns;
    told["returns"] = returns;
    told
}

/// The form they travel in and are stored in.
#[test]
fn turns_and_returns_travel_beside_the_sessions_with_what_was_left_named_only_where_it_was() {
    let turns = vec![
        AgentTurn {
            files: TurnFiles::OthersCameIn,
            ..turn(3)
        },
        turn(4),
        AgentTurn {
            left_talk: true,
            left_work: true,
            ..turn(5)
        },
    ];
    let returns = vec![
        went_back(1, after(4)),
        RunReturn {
            files: false,
            files_before: TurnFiles::OthersCameIn,
            ..went_back(2, before(1))
        },
    ];
    let turns = RunTurns::new(turns, returns).unwrap();
    let when = "1970-01-01T00:00:00Z";
    assert_eq!(
        on_the_wire(&sessions().with_turns(turns)),
        told(
            json!([
                { "number": 3, "session": 1, "at": when, "files": "others_came_in" },
                { "number": 4, "session": 1, "at": when, "files": "can" },
                {
                    "number": 5, "session": 1, "at": when, "files": "can",
                    "left_talk": true, "left_work": true,
                },
            ]),
            json!([
                {
                    "number": 1, "at": when, "to": { "turn": 4 }, "files": true,
                    "files_before": "can",
                },
                {
                    "number": 2, "at": when, "to": { "return": 1 }, "files": false,
                    "files_before": "others_came_in",
                },
            ]),
        )
    );
}

#[test]
fn turns_and_returns_are_numbered_upwards_and_a_return_leads_to_what_was_before_it() {
    for (turns, returns, is_read) in [
        (vec![1, 2, 7], vec![(1, after(7)), (3, before(2))], true),
        (vec![2, 2], vec![], false),
        (vec![2, 1], vec![], false),
        (vec![1], vec![(2, after(1)), (2, after(1))], false),
        (vec![1], vec![(2, after(1)), (1, after(1))], false),
        (vec![1], vec![(1, after(2))], false),
        (vec![], vec![(1, after(1))], false),
        (vec![1], vec![(1, before(1))], false),
    ] {
        let turns: Vec<_> = turns.into_iter().map(turn).collect();
        let returns = returns
            .into_iter()
            .map(|(number, to)| went_back(number, to));
        let returns: Vec<_> = returns.collect();
        let told = RunTurns::new(turns.clone(), returns.clone());
        assert_eq!(told.is_ok(), is_read, "{turns:?} {returns:?}");
    }
}

#[test]
fn only_the_last_50_turns_and_returns_are_kept_and_a_return_may_lead_to_one_before_them() {
    let of = |count: u32| {
        let turns = (1..=count).map(turn).collect();
        let returns = (1..=count).map(|number| went_back(number, after(1)));
        RunTurns::new(turns, returns.collect()).unwrap()
    };
    for (count, first) in [(50, 1), (51, 2)] {
        let turns = of(count);
        let (told, returns) = (turns.all(), turns.returns());
        assert_eq!((told.len(), returns.len()), (50, 50));
        let begins_with = (told[0].number.get(), returns[0].number.get());
        assert_eq!(begins_with, (first, first), "of {count}");
    }
}

#[test]
fn what_a_newer_yw_tells_of_turns_is_read_as_what_nobody_can_go_back_to() {
    let when = "1970-01-01T00:00:00Z";
    let newer = told(
        json!([{ "number": 1, "session": 1, "at": when, "files": "in_part", "mood": "calm" }]),
        json!([
            {
                "number": 1, "at": when, "to": { "bookmark": 3 }, "files": true,
                "files_before": "can",
            },
            {
                "number": 2, "at": when, "to": { "turn": 1 }, "files": true,
                "files_before": "in_part",
            },
        ]),
    );
    let read: RunSessions = serde_json::from_value(newer).unwrap();
    let others_came_in = AgentTurn {
        files: TurnFiles::OthersCameIn,
        ..turn(1)
    };
    let return_2 = RunReturn {
        files_before: TurnFiles::OthersCameIn,
        ..went_back(2, after(1))
    };
    let known = RunTurns::new(vec![others_came_in], vec![return_2]).unwrap();
    assert_eq!(read.turns(), &known);
}
