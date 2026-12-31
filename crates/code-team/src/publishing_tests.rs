use yw_app::records::Moved;
use yw_app::{Actor, AppError};
use yw_code_model::digest::Digest;
use yw_code_model::publication::{AskedKind, PackKind, SnapshotArchive as _, Target};
use yw_domain::project::Ends;

use crate::testing::{OPEN, START, Team, announced, branch, pack, repo};
use crate::{Abandon, BeginPublication, CodeError, MissingFacts, Publish, PublishState, SendPack};

async fn begin(team: &Team, who: &Actor, target: Target) -> Result<Digest, CodeError> {
    let begin = BeginPublication::new(&team.deps);
    let begun = begin
        .execute(who, &repo("widgets"), announced(target))
        .await;
    begun.map(|begun| begun.id)
}

async fn send(team: &Team, who: &Actor, id: Digest) -> Result<(), CodeError> {
    let send = SendPack::new(&team.deps);
    let (widgets, pack) = (repo("widgets"), pack(PackKind::Files));
    send.execute(who, &widgets, id, pack).await.map(drop)
}

async fn publish(team: &Team, who: &Actor, id: Digest) -> Result<PublishState, CodeError> {
    let publish = Publish::new(&team.deps);
    publish.execute(who, &repo("widgets"), id).await
}

#[tokio::test]
async fn a_member_publishes_their_own_branch_and_no_other() {
    let team = Team::with(OPEN).await;
    let bob = &team.bob.actor;
    team.claim(&team.bob, &[("widgets", "feature")]).await;
    let refused = begin(&team, bob, branch("main")).await.unwrap_err();
    assert_eq!(refused.code(), "forbidden");

    let id = begin(&team, bob, branch("feature")).await.unwrap();
    send(&team, bob, id).await.unwrap();
    let published = publish(&team, bob, id).await.unwrap();
    assert!(matches!(published, PublishState::Published { .. }));
    let targets = team.archive.targets(&team.shelf("widgets")).unwrap();
    let targets: Vec<Target> = targets.into_iter().map(|state| state.target).collect();
    assert_eq!(targets, [branch("feature")]);
}

#[tokio::test]
async fn a_claim_released_between_two_packs_ends_the_right_to_every_further_step() {
    let team = Team::with(OPEN).await;
    let bob = &team.bob.actor;
    let item = team.claim(&team.bob, &[("widgets", "feature")]).await;
    let id = begin(&team, bob, branch("feature")).await.unwrap();
    send(&team, bob, id).await.unwrap();
    team.release(&team.bob, item).await;

    let widgets = repo("widgets");
    let missing = MissingFacts::new(&team.deps);
    let missing = missing.execute(bob, &widgets, id, AskedKind::Facts, None);
    let abandon = Abandon::new(&team.deps);
    for refused in [
        send(&team, bob, id).await,
        missing.await.map(drop),
        publish(&team, bob, id).await.map(drop),
        abandon.execute(bob, &widgets, id).await,
    ] {
        assert_eq!(refused.unwrap_err().code(), "forbidden");
    }
    assert_eq!((team.archive.packs(), team.archive.checked()), (1, 0));
}

#[tokio::test]
async fn a_publication_belongs_to_the_member_who_began_it() {
    let team = Team::with(OPEN).await;
    team.claim(&team.bob, &[("widgets", "feature")]).await;
    let id = begin(&team, &team.bob.actor, branch("feature")).await;
    let id = id.unwrap();
    let other = send(&team, &team.alice.actor, id).await.unwrap_err();
    assert_eq!(other.code(), "not_found");

    team.remove("bob").await;
    let gone = send(&team, &team.bob.actor, id).await.unwrap_err();
    assert_eq!(gone.code(), "unauthorized");
}

#[tokio::test]
async fn whoever_reads_and_publishes_nothing_of_a_repository_is_told_that_there_is_none() {
    let closed = r#"{"repos":[
        {"id":"widgets","remote":"example.com/acme/widgets","code":{"readers":["alice"]}}]}"#;
    let team = Team::with(closed).await;
    let begin = async |who: &Actor, repository: &str, target| {
        let begin = BeginPublication::new(&team.deps);
        let begun = begin
            .execute(who, &repo(repository), announced(target))
            .await;
        begun.map(|begun| begun.id)
    };
    let carol = &team.carol.actor;
    let refused = begin(carol, "widgets", branch("main")).await.unwrap_err();
    let unknown = begin(carol, "gizmos", branch("main")).await.unwrap_err();
    assert_eq!(refused.code(), "not_found");
    assert_eq!(
        (refused.code(), refused.to_string()),
        (unknown.code(), unknown.to_string())
    );

    team.claim(&team.carol, &[("widgets", "feature")]).await;
    let begun = begin(carol, "widgets", branch("feature")).await;
    assert!(begun.is_ok());
}

#[tokio::test]
async fn texts_are_taken_only_while_the_settings_admit_them() {
    let team = Team::with(OPEN).await;
    let (alice, widgets) = (&team.alice.actor, repo("widgets"));
    let mut with_texts = announced(branch("main"));
    with_texts.manifest.texts = true;
    let begin = BeginPublication::new(&team.deps);
    let send = SendPack::new(&team.deps);
    let refused = begin.execute(alice, &widgets, with_texts.clone()).await;
    assert_eq!(refused.unwrap_err().code(), "texts_off");

    team.store_settings(&OPEN.replace("widgets\"}", "widgets\",\"code\":{\"texts\":true}}"))
        .await;
    let id = begin.execute(alice, &widgets, with_texts).await.unwrap().id;
    let texts = async || {
        send.execute(alice, &widgets, id, pack(PackKind::Texts))
            .await
    };
    assert!(texts().await.is_ok());
    team.store_settings(OPEN).await;
    assert_eq!(texts().await.unwrap_err().code(), "texts_off");
}

#[tokio::test]
async fn a_project_that_moved_away_or_is_to_be_deleted_takes_no_publication() {
    let team = Team::with(OPEN).await;
    let ends = Ends {
        at: START,
        by: Some(team.alice.actor.member),
        erasing_since: None,
    };
    let mut tx = team.app.store.begin().await.unwrap();
    tx.set_project_ends(team.project, Some(&ends))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let refused = begin(&team, &team.alice.actor, branch("main")).await;
    assert!(matches!(
        refused.unwrap_err(),
        CodeError::App(AppError::ProjectEnds { by: Some(asked), .. }) if asked.as_str() == "alice"
    ));

    let moved = Moved {
        at: START,
        to: None,
    };
    let mut tx = team.app.store.begin().await.unwrap();
    tx.set_project_moved(team.project, Some(&moved))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let refused = begin(&team, &team.alice.actor, branch("main")).await;
    assert_eq!(refused.unwrap_err().code(), "project_moved");
}
