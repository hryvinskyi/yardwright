//! How far members are on the way to their first run, and whose steps are noted.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_domain::first_steps::{FirstStep, Unready};
use yw_domain::repo::RepoId;
use yw_domain::report::MachineId;
use yw_domain::run::RunState;
use yw_domain::run::listener::{MachineLack, RestingRuns, RunMachine};
use yw_domain::run::pipeline::AnswerOnly;
use yw_domain::session::HostName;

use super::*;
use crate::asks::{RunAsks, SetupAsks};
use crate::use_cases::testing::{Env, checkout, runs};
use crate::use_cases::{ListenInput, RunListeners};

/// What a machine says that lacks the sign-in to the forge and does not tell its agents.
fn says() -> ListenInput {
    ListenInput {
        checkout: checkout('a'),
        machine: RunMachine {
            id: MachineId::from_bits(1),
            host: HostName::parse("bob-mac").unwrap(),
        },
        repository: RepoId::parse("web").unwrap(),
        room: 3,
        resting: RestingRuns::default(),
        lacks: BTreeSet::from([MachineLack::ForgeSignIn]),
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
    }
}

#[tokio::test]
async fn a_step_taken_stays_taken_once_the_machine_that_showed_it_is_gone() {
    let env = Env::new().await;
    let steps = FirstSteps::new(&env.deps);
    let asks = Arc::new(RunAsks::default());
    let listeners = RunListeners::new(&env.deps, asks, Arc::new(SetupAsks::default()));
    let (alice, bob) = (&env.alice.actor, &env.bob.actor);
    let way = |taken: &[FirstStep], unready| WayToFirstRun {
        taken: taken.iter().copied().collect(),
        unready,
    };
    let listens = [FirstStep::SignedIn, FirstStep::Listens];

    listeners.listen(bob, says()).await.unwrap();
    let host = HostName::parse("bob-mac").unwrap();
    let lack = Unready::Lacks(MachineLack::ForgeSignIn);
    let held_up = way(&listens, Some((host, lack)));
    assert_eq!(steps.read(bob).await.unwrap(), held_up);
    listeners.leave(bob, &checkout('a')).await.unwrap();
    assert_eq!(steps.read(bob).await.unwrap(), way(&listens, None));

    let item = env.item("gh:acme/widgets#7").await;
    runs(&env, &env.bob, "r-0123456789ab", item, RunState::Merged).await;
    let done = steps.read(bob).await.unwrap();
    assert_eq!(done, way(&FirstStep::ALL, None));
    assert!(!done.goes_on());
    assert_eq!(steps.read(alice).await.unwrap(), way(&[], None));
}

#[tokio::test]
async fn a_member_whose_run_had_a_pull_request_is_there_also_without_a_machine_that_listened() {
    let env = Env::new().await;
    let steps = FirstSteps::new(&env.deps);
    let bob = &env.bob.actor;
    let item = env.item("gh:acme/widgets#7").await;
    runs(&env, &env.bob, "r-0123456789ab", item, RunState::Checking).await;
    assert!(steps.read(bob).await.unwrap().goes_on());
    runs(&env, &env.bob, "r-0123456789cd", item, RunState::Merged).await;
    let way = steps.read(bob).await.unwrap();
    assert!(!way.taken.contains(&FirstStep::Listens));
    assert!(!way.goes_on());
}

#[tokio::test]
async fn a_client_that_signs_in_is_noted_for_a_person_in_a_project_that_takes_changes() {
    let env = Env::new().await;
    let steps = FirstSteps::new(&env.deps);
    let taken = async |actor| steps.read(actor).await.unwrap().taken;
    let (alice, bob) = (&env.alice.actor, &env.bob.actor);

    steps.client_signed_in(&env.importer).await.unwrap();
    steps.client_signed_in(bob).await.unwrap();
    assert_eq!(taken(bob).await, BTreeSet::from([FirstStep::SignedIn]));
    let mut tx = env.deps.store.read().await.unwrap();
    let importer = env.importer.member;
    let noted = tx.first_steps(env.project, importer).await.unwrap();
    assert!(noted.is_empty());
    drop(tx);

    env.move_away(None).await;
    steps.client_signed_in(alice).await.unwrap();
    assert!(taken(alice).await.is_empty());
}
