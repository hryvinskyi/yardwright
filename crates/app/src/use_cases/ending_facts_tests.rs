use yw_domain::handle::Handle;
use yw_domain::project::ProjectSlug;
use yw_domain::run::RunState;
use yw_domain::tracker::ActionState;

use super::*;
use crate::use_cases::testing::{Env, new_member, runs, writes_in};
use crate::use_cases::{InitProject, InitProjectInput, RemoveMember};

#[tokio::test]
async fn an_admin_is_told_in_numbers_what_goes_with_the_project() {
    let env = Env::new().await;
    let gadgets = InitProjectInput {
        slug: ProjectSlug::parse("gadgets").unwrap(),
        admin: new_member("dave"),
    };
    InitProject::new(&env.deps).execute(gadgets).await.unwrap();
    let (first, second) = (
        env.item("gh:acme/widgets#1").await,
        env.item("gh:acme/widgets#2").await,
    );
    let at_work = RunState::Implementing;
    runs(&env, &env.alice, "r-0123456789ab", first, at_work).await;
    runs(&env, &env.bob, "r-0123456789ac", second, at_work).await;
    let waits = RunState::WaitingForPerson;
    runs(&env, &env.bob, "r-0123456789ad", first, waits).await;
    let states = [ActionState::Queued, ActionState::Unknown, ActionState::Done];
    writes_in(&env, &states).await;
    let facts = EndingFacts::new(&env.deps);
    let expected = AtStake {
        people: 2,
        items: 3,
        runs_at_work: 2,
        unsent_writes: 2,
    };
    assert_eq!(facts.execute(&env.alice.actor).await.unwrap(), expected);
    let bob = Handle::parse("bob").unwrap();
    let remove = RemoveMember::new(&env.deps);
    remove.execute(&env.alice.actor, &bob).await.unwrap();
    let left = facts.execute(&env.operator()).await.unwrap();
    assert_eq!((left.people, left.runs_at_work), (1, 1));
    let member = facts.execute(&env.bob.actor).await.unwrap_err();
    assert_eq!(member.code(), "forbidden");
}
