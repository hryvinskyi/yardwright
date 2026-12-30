//! The contract of the steps members took to their first run, run against both stores like every other
//! case of the contract.

use std::collections::BTreeSet;

use super::*;

use yw_domain::first_steps::FirstStep;

contract!(
    the_steps_of_a_member_add_up_and_are_nobody_elses,
    the_steps_of_one_member_go_and_those_of_others_stay,
    a_step_of_a_missing_member_fails_the_commit,
);

async fn the_steps_of_a_member_add_up_and_are_nobody_elses(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    let first = BTreeSet::from([FirstStep::SignedIn, FirstStep::Listens]);
    let every = BTreeSet::from(FirstStep::ALL);
    for (project, member, steps) in [(A, ALICE, &first), (A, ALICE, &every), (B, DAVE, &first)] {
        tx.save_first_steps(project, member, steps).await.unwrap();
    }
    tx.commit().await.unwrap();

    let mut tx = store.read().await.unwrap();
    let taken = [
        (A, ALICE, every),
        (A, BOB, BTreeSet::new()),
        (B, DAVE, first),
    ];
    for (project, member, steps) in taken {
        let kept = tx.first_steps(project, member).await.unwrap();
        assert_eq!(kept, steps, "{member:?}");
    }
}

async fn the_steps_of_one_member_go_and_those_of_others_stay(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    let steps = BTreeSet::from([FirstStep::SignedIn, FirstStep::Listens]);
    for (project, member) in [(A, ALICE), (A, BOB), (B, DAVE)] {
        tx.save_first_steps(project, member, &steps).await.unwrap();
    }
    tx.delete_first_steps_of(A, ALICE).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.read().await.unwrap();
    assert!(tx.first_steps(A, ALICE).await.unwrap().is_empty());
    for (project, member) in [(A, BOB), (B, DAVE)] {
        let kept = tx.first_steps(project, member).await.unwrap();
        assert_eq!(kept, steps, "{member:?}");
    }
}

async fn a_step_of_a_missing_member_fails_the_commit(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    let step = BTreeSet::from([FirstStep::SignedIn]);
    tx.save_first_steps(A, DAVE, &step).await.unwrap();
    assert!(tx.commit().await.is_err(), "dave is of another project");
}
