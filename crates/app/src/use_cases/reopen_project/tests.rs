use super::*;
use crate::use_cases::testing::{Env, set_ends};

fn slug(text: &str) -> ProjectSlug {
    ProjectSlug::parse(text).unwrap()
}

#[tokio::test]
async fn members_write_again_in_a_project_reopened_after_it_moved() {
    let env = Env::new().await;
    env.move_away(Some("https://yw.example.com")).await;
    assert!(env.bob_writes("Round the totals").await.is_err());

    let ends = ReopenProject::new(env.deps.store.clone())
        .execute(&slug("widgets"))
        .await
        .unwrap();

    assert_eq!(ends, None);
    env.bob_writes("Round the totals").await.unwrap();
}

#[tokio::test]
async fn a_project_that_was_to_be_deleted_as_it_moved_still_is_once_it_is_reopened() {
    let env = Env::new().await;
    let asked = env.ends(None).await;
    env.move_away(None).await;
    let reopen = ReopenProject::new(env.deps.store.clone());
    let ends = reopen.execute(&slug("widgets")).await.unwrap();
    assert_eq!(ends, Some(asked));
    let refused = env.bob_writes("Round the totals").await.unwrap_err();
    assert_eq!(refused.code(), "project_ends");
}

#[tokio::test]
async fn a_project_whose_erasing_began_is_not_reopened() {
    let env = Env::new().await;
    env.move_away(None).await;
    let erasing = Ends {
        erasing_since: Some(env.now()),
        ..Ends::begun(env.now(), None)
    };
    set_ends(&*env.deps.store, env.project, Some(erasing)).await;
    let reopen = ReopenProject::new(env.deps.store.clone());
    let refused = reopen.execute(&slug("widgets")).await.unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the project 'widgets' is being erased, so it cannot be served here again"
    );
    assert!(env.moved().await.is_some(), "nothing of it changed");
}

#[tokio::test]
async fn a_project_that_did_not_move_or_does_not_exist_is_not_reopened() {
    let env = Env::new().await;
    let reopen = ReopenProject::new(env.deps.store.clone());
    for (named, sentence) in [
        (
            "widgets",
            "the project 'widgets' did not move, so there is nothing to reopen",
        ),
        ("gadgets", "there is no project 'gadgets'"),
    ] {
        let refused = reopen.execute(&slug(named)).await.unwrap_err();
        assert_eq!(refused.to_string(), sentence);
    }
}
