//! The forge's pass while the token it writes under goes.

use yw_domain::commit::CommitSha;
use yw_domain::member::{ExternalLogin, Role};
use yw_domain::tracker::IssueNumber;

use super::*;
use crate::ports::{ForgePull, PullRead};
use crate::use_cases::testing::credentials::MadeUpTokens;
use crate::use_cases::testing::{Env, document, new_member};
use crate::use_cases::{CreateMember, CreateMemberInput, NewMember};

/// A project read by alice, whose one repository wants a commit status on its pull requests.
const WITH_STATUSES: &str = r#"{
    "repos": [{"id": "widgets", "remote": "https://github.com/acme/widgets",
               "pr_status": {"enabled": true}}],
    "tracker": {"kind": "github",
                "board": {"owner": "acme", "number": 3, "owner_type": "organization"},
                "repos": ["acme/widgets"], "default_repo": "acme/widgets",
                "reader": "alice",
                "publish": {"when": "claimed_or_severity", "min_severity": "S3"}}
}"#;

/// Two open pull requests a member opened, each of which wants a status.
async fn two_pulls_to_mark() -> Env {
    let env = Env::new().await;
    let carol = ExternalLogin::parse("carol-gh").unwrap();
    CreateMember::new(&env.deps)
        .execute(
            &env.alice.actor,
            CreateMemberInput {
                member: NewMember {
                    external_login: Some(carol.clone()),
                    ..new_member("carol")
                },
                role: Role::Member,
            },
        )
        .await
        .unwrap();
    let mut tx = env.deps.store.begin().await.unwrap();
    tx.put_settings(env.project, &document(WITH_STATUSES))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let repo = TrackerRepo::parse("acme/widgets").unwrap();
    for (number, sha) in [(7, "a1b2c3d4"), (8, "b2c3d4e5")] {
        env.fakes.forge.put_pull(PullRead {
            pull: ForgePull {
                repo: repo.clone(),
                number: IssueNumber::new(number).unwrap(),
                title: None,
                end: None,
                draft: false,
                merged_at: None,
                updated_at: env.now(),
                author: Some(carol.clone()),
                head_ref: format!("part-{number}"),
                head_sha: CommitSha::parse(sha).unwrap(),
                head_repo: Some(repo.clone()),
                base_ref: "main".to_owned(),
            },
            mergeable: None,
        });
    }
    env
}

#[tokio::test]
async fn a_running_pass_writes_no_more_statuses_under_a_token_its_reader_deleted() {
    let env = two_pulls_to_mark().await;
    let forge = env.fakes.forge.clone();
    let until_a_status = MadeUpTokens(move || Ok(forge.statuses().is_empty().then_some(1)));
    let pass = TrackerForgePass::under(&env.deps, Arc::new(until_a_status));

    let report = pass.execute().await.unwrap();

    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(env.fakes.forge.statuses().len(), 1);
    TrackerForgePass::under(&env.deps, Arc::new(MadeUpTokens(|| Ok(Some(2)))))
        .execute()
        .await
        .unwrap();
    assert_eq!(
        env.fakes.forge.statuses().len(),
        2,
        "the next pass writes it"
    );
}
