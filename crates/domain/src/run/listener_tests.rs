//! When a machine counts as listening, and what of its word is worth writing down.

use std::collections::BTreeSet;

use time::Duration;

use super::agents::{AgentChoice, MachineAgents, Profiles};
use super::listener::{MachineLack, RestingRuns, RestingRunsError, RunListener, RunMachine};
use super::pipeline::{AnswerOnly, MachinePipelines, PipelineChoice, PipelineName, PipelineTitle};
use super::{RunKey, RunReason};
use crate::program::ProgramVersion;
use crate::repo::RepoId;
use crate::report::MachineId;
use crate::session::{CheckoutToken, HostName};
use crate::testing::{ALICE, at};

fn made(numbers: std::ops::Range<u64>) -> BTreeSet<RunKey> {
    numbers
        .map(|n| RunKey::parse(&format!("r-{n:012x}")).unwrap())
        .collect()
}

fn pipeline(name: &str) -> PipelineName {
    PipelineName::parse(name).unwrap()
}

/// A pipeline that a run can follow, `plan`, and one that none can, `broken`.
fn pipelines() -> MachinePipelines {
    let title = PipelineTitle::parse("A plan first").unwrap();
    let named = [
        (pipeline("plan"), PipelineChoice::Fit(title)),
        (pipeline("broken"), PipelineChoice::Unfit),
    ];
    MachinePipelines::new(named.into()).unwrap()
}

fn listener() -> RunListener {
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
        lacks: BTreeSet::new(),
        agents: None,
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

#[test]
fn a_checkout_listens_until_it_is_silent_for_longer_than_45_seconds() {
    let heard = listener();
    assert!(heard.is_listening(at(0) + Duration::seconds(45)));
    assert!(!heard.is_listening(at(0) + Duration::seconds(46)));
}

#[test]
fn what_a_listener_says_is_news_when_it_differs_or_the_last_word_kept_is_old() {
    let kept = listener();
    let said = |seconds: i64, change: fn(&mut RunListener)| {
        let mut now = RunListener {
            seen_at: at(0) + Duration::seconds(seconds),
            ..listener()
        };
        change(&mut now);
        now.is_news(Some(&kept))
    };
    assert!(!said(15, |_| {}));
    assert!(said(16, |_| {}));
    let differs: [fn(&mut RunListener); 15] = [
        |now| now.machine.host = HostName::parse("alice-air").unwrap(),
        |now| now.repository = RepoId::parse("api").unwrap(),
        |now| now.room = 0,
        |now| now.resting = RestingRuns::new(made(0..1)).unwrap(),
        |now| now.lacks = BTreeSet::from([MachineLack::ForgeSignIn]),
        |now| {
            now.agents = Some(MachineAgents {
                usual: AgentChoice::Unready(RunReason::parse("none is installed").unwrap()),
                profiles: Profiles::default(),
            });
        },
        |now| now.pipelines = Some(pipelines()),
        |now| now.answer_only = AnswerOnly::new([pipeline("plan")].into()).unwrap(),
        |now| now.shows_setup = true,
        |now| now.takes_commands = true,
        |now| now.names_files = true,
        |now| now.begins_from = true,
        |now| now.ends_and_checks = true,
        |now| now.keeps_candidates = true,
        |now| now.version = Some(ProgramVersion::parse("0.9.1").unwrap()),
    ];
    for (index, change) in differs.into_iter().enumerate() {
        assert!(said(1, change), "{index}");
    }
    assert!(kept.is_news(None));
}

#[test]
fn a_listener_offers_a_pipeline_that_its_machine_names_and_whose_description_fits() {
    let says = RunListener {
        pipelines: Some(pipelines()),
        ..listener()
    };
    for (name, is_offered) in [("plan", true), ("broken", false), ("bug", false)] {
        assert_eq!(says.offers(&pipeline(name)), is_offered, "{name}");
    }
    assert!(!listener().offers(&pipeline("plan")));
}

#[test]
fn a_listener_names_50_runs_at_most_and_only_by_keys_yw_made() {
    assert!(RestingRuns::new(made(0..50)).is_ok());
    assert_eq!(
        RestingRuns::new(made(0..51)),
        Err(RestingRunsError::TooMany)
    );
    let other = BTreeSet::from([RunKey::parse("capabilities").unwrap()]);
    assert_eq!(RestingRuns::new(other), Err(RestingRunsError::NotMade));
}
