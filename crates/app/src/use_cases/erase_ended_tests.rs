use yw_domain::project::{Ends, ProjectSlug};

use super::*;
use crate::ports::StoreError;
use crate::use_cases::testing::{Env, new_member, set_ends};
use crate::use_cases::{InitProject, InitProjectInput};

/// Another project of the server, whose time runs out when `Env::ends` of the first one would.
async fn another(env: &Env, slug: &str) -> ProjectId {
    let input = InitProjectInput {
        slug: ProjectSlug::parse(slug).unwrap(),
        admin: new_member("dave"),
    };
    let made = InitProject::new(&env.deps).execute(input).await.unwrap();
    let ends = Ends::begun(env.now(), None);
    set_ends(&*env.deps.store, made.project.id, Some(ends)).await;
    made.project.id
}

#[tokio::test]
async fn projects_whose_time_ran_out_go_one_after_another_part_by_part_with_a_pause_after_each() {
    let env = Env::new().await;
    env.ends(None).await;
    let (first, second) = (env.project, another(&env, "gadgets").await);
    let erase = EraseEnded::new(&env.deps);
    env.advance(Ends::LASTS - Duration::seconds(1));
    let early = erase.execute().await.unwrap();
    assert!(early.erased.is_empty() && early.failed.is_empty());
    assert_eq!(env.fakes.erasing.asked(), []);

    env.advance(Duration::seconds(1));
    let begins = env.now();
    env.fakes
        .erasing
        .answer(first, [Ok(Erased::More), Ok(Erased::More)]);
    let report = erase.execute().await.unwrap();
    assert_eq!(report.erased, [first, second]);
    assert!(report.failed.is_empty());
    let asked = [
        (first, begins),
        (first, begins + PAUSE),
        (first, begins + PAUSE * 2),
        (second, begins + PAUSE * 2),
    ];
    assert_eq!(env.fakes.erasing.asked(), asked);
}

#[tokio::test]
async fn a_project_that_cannot_be_erased_is_reported_and_the_next_one_goes_all_the_same() {
    let env = Env::new().await;
    env.ends(None).await;
    let (first, second) = (env.project, another(&env, "gadgets").await);
    let third = another(&env, "gizmos").await;
    env.advance(Ends::LASTS);
    let (erasing, erase) = (&env.fakes.erasing, EraseEnded::new(&env.deps));
    erasing.answer(first, [Ok(Erased::More), Err(StoreError::Busy)]);
    erasing.answer(second, [Ok(Erased::Kept)]);
    let report = erase.execute().await.unwrap();
    let failed: Vec<(ProjectId, &str)> = report
        .failed
        .iter()
        .map(|(project, error)| (*project, error.code()))
        .collect();
    assert_eq!(failed, [(first, "store_busy")]);
    assert_eq!(
        report.erased,
        [third],
        "nobody erases one that was kept meanwhile"
    );
}

#[tokio::test]
async fn one_project_is_erased_on_its_own_and_one_with_time_left_is_not() {
    let env = Env::new().await;
    let (erasing, erase) = (&env.fakes.erasing, EraseEnded::new(&env.deps));
    erasing.answer(env.project, [Ok(Erased::More)]);
    assert!(erase.erase(env.project).await.unwrap());
    erasing.answer(env.project, [Ok(Erased::Kept)]);
    assert!(!erase.erase(env.project).await.unwrap());
}
