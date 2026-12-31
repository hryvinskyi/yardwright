//! What a machine that listens and a report of a run show of their member's way to a first run.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::{FirstStep, Unready};
use crate::repo::RepoId;
use crate::report::MachineId;
use crate::run::listener::{MachineLack, RestingRuns, RunListener, RunMachine};
use crate::run::pipeline::AnswerOnly;
use crate::run::{RunReason, RunReport, RunState};
use crate::session::{CheckoutToken, HostName};
use crate::testing::{ALICE, at};

/// A machine that says this of its agents, and lacks `lacks`.
fn machine(lacks: &[MachineLack], agents: Value) -> RunListener {
    RunListener {
        member: ALICE,
        checkout: CheckoutToken::parse(&"a".repeat(32)).unwrap(),
        machine: RunMachine {
            id: MachineId::from_bits(1),
            host: HostName::parse("alice-mac").unwrap(),
        },
        repository: RepoId::parse("web").unwrap(),
        room: 3,
        resting: RestingRuns::default(),
        lacks: lacks.iter().copied().collect(),
        agents: serde_json::from_value(agents).unwrap(),
        pipelines: None,
        answer_only: AnswerOnly::default(),
        shows_setup: false,
        takes_commands: false,
        names_files: false,
        begins_from: false,
        ends_and_checks: false,
        keeps_candidates: false,
        version: None,
        seen_at: at(0),
    }
}

fn report(state: RunState, story: &Value) -> RunReport {
    let told = json!({
        "seq": 1, "items": [{"item": 7}], "state": state.name(), "held_up": false, "round": 1,
        "checks": null, "reason": null, "story": story,
    });
    serde_json::from_value(told).unwrap()
}

#[test]
fn an_agent_is_ready_on_a_machine_that_lacks_nothing_and_has_agents_for_some_run() {
    let ready =
        json!({"ready": {"implementer": {"program": "Some Agent"}, "reviewer": "unneeded"}});
    let away = |why: &str| json!({"unready": why});
    let sign_in = MachineLack::ForgeSignIn;
    let cases = [
        (&[][..], json!({"usual": ready}), None),
        (
            &[],
            json!({"usual": away("none"), "profiles": {"quick": ready}}),
            None,
        ),
        (
            &[],
            json!({"usual": away("none"), "profiles": {"quick": away("too old")}}),
            Some(Unready::NoAgent(RunReason::parse("none").unwrap())),
        ),
        (&[], Value::Null, Some(Unready::Untold)),
        (
            &[sign_in],
            json!({"usual": ready}),
            Some(Unready::Lacks(sign_in)),
        ),
    ];
    for (lacks, agents, stands_in_the_way) in cases {
        let listener = machine(lacks, agents.clone());
        assert_eq!(Unready::of(&listener), stands_in_the_way, "{agents}");
        let mut taken = BTreeSet::from([FirstStep::SignedIn, FirstStep::Listens]);
        if stands_in_the_way.is_none() {
            taken.insert(FirstStep::AgentReady);
        }
        assert_eq!(FirstStep::shown_by_listener(&listener), taken, "{agents}");
    }
}

#[test]
fn a_run_shows_its_pull_request_by_the_states_that_need_one_and_in_any_other_by_its_story() {
    let with_one = [
        RunState::WaitingForCi,
        RunState::WaitingForPerson,
        RunState::Merged,
        RunState::Rejected,
    ];
    let story = json!({
        "title": "Skip refunds", "why": "They cost a fee.", "changes": [], "checks": [],
        "pull": "acme/widgets#7",
    });
    let signed_in = BTreeSet::from([FirstStep::SignedIn]);
    let came_through = BTreeSet::from([
        FirstStep::SignedIn,
        FirstStep::AgentReady,
        FirstStep::PullRequest,
    ]);
    for state in RunState::ALL {
        let alone = FirstStep::shown_by_report(&report(state, &Value::Null));
        let needs_one = with_one.contains(&state);
        let shown = if needs_one { &came_through } else { &signed_in };
        assert_eq!(&alone, shown, "{state:?}");
        let told = FirstStep::shown_by_report(&report(state, &story));
        assert_eq!(told, came_through, "{state:?}");
    }
}
