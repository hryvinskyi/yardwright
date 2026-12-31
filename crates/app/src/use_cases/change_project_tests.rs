use yw_domain::colour::Colour;
use yw_domain::project::{LookChangedMeanwhile, ProjectName};

use super::*;
use crate::use_cases::testing::Env;

fn named(name: &str, colour: Colour) -> ProjectLook {
    ProjectLook {
        name: Some(ProjectName::parse(name).unwrap()),
        colour,
    }
}

#[tokio::test]
async fn an_admin_who_saves_after_another_one_is_shown_the_others_look_and_replaces_nothing() {
    let env = Env::new().await;
    let change = ChangeProject::new(&env.deps);
    let seen = env.stored().await.look;
    let (theirs, mine) = (
        named("Widgets shop", Colour::Teal),
        named("Spare parts", Colour::Red),
    );
    let asked = |to: &ProjectLook| ChangeProjectInput {
        was: seen.clone(),
        to: to.clone(),
    };
    let before = env.events().await.len();
    let first = change.execute(&env.alice.actor, asked(&theirs)).await;
    assert_eq!(first.unwrap(), theirs);
    let operator = env.operator();
    let refused = change.execute(&operator, asked(&mine)).await.unwrap_err();
    assert_eq!(refused.code(), "project_changed_meanwhile");
    let AppError::Project(ProjectRefused::Look(LookChangedMeanwhile { now })) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(now, theirs);
    let again = change.execute(&operator, asked(&theirs)).await;
    assert_eq!(again.unwrap(), theirs, "that look is what it has");
    assert_eq!(env.stored().await.look, theirs);
    let changed = ProjectChanged {
        name: theirs.name,
        colour: Colour::Teal,
        by: Some(env.alice.actor.member),
    };
    assert_eq!(
        env.kinds_after(before).await,
        [EventKind::ProjectChanged(changed)]
    );
}

#[tokio::test]
async fn a_project_that_takes_no_changes_says_so_whatever_look_was_seen() {
    let env = Env::new().await;
    env.ends(None).await;
    let input = ChangeProjectInput {
        was: named("Never seen", Colour::Red),
        to: named("Widgets shop", Colour::Teal),
    };
    let change = ChangeProject::new(&env.deps);
    let refused = change.execute(&env.alice.actor, input).await;
    assert_eq!(refused.unwrap_err().code(), "project_ends");
}
