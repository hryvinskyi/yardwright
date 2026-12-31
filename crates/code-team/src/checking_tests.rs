use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::Notify;

use yw_code_model::digest::Digest;
use yw_code_model::gaps::StopReason;
use yw_code_model::publication::SnapshotArchive as _;
use yw_code_model::publication::{Checked, Fault, Faults, PublicationState, Refusal};

use crate::testing::{OPEN, Person, Team, announced, branch, repo};
use crate::{
    BeginPublication, Blocking, BlockingError, Dependencies, Job, Lane, Publish, PublishState,
    ResumeChecks,
};

async fn begun(team: &Team, who: &Person, name: &str) -> Digest {
    let begin = BeginPublication::new(&team.deps);
    let widgets = repo("widgets");
    let begun = begin.execute(&who.actor, &widgets, announced(branch(name)));
    begun.await.unwrap().id
}

/// Begins every writing job only when it is told to.
#[derive(Default)]
struct Held {
    arrived: Notify,
    go: Notify,
}

#[async_trait]
impl Blocking for Held {
    async fn run(&self, lane: Lane, job: Job) -> Result<(), BlockingError> {
        if lane == Lane::Write {
            self.arrived.notify_one();
            self.go.notified().await;
        }
        job();
        Ok(())
    }
}

#[tokio::test]
async fn a_check_that_takes_long_goes_on_with_every_request() {
    let team = Team::with(OPEN).await;
    let id = begun(&team, &team.alice, "main").await;
    team.archive
        .check_gives(&[Checked::Stopped(StopReason::Time)]);
    let (publish, widgets) = (Publish::new(&team.deps), repo("widgets"));
    let ask = async || {
        let asked = publish.execute(&team.alice.actor, &widgets, id).await;
        asked.unwrap()
    };
    assert_eq!(ask().await, PublishState::Checking);
    assert!(
        team.archive
            .targets(&team.shelf("widgets"))
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        ask().await,
        PublishState::Published { generation: 1, .. }
    ));
    assert_eq!(team.archive.checked(), 2);
}

#[tokio::test]
async fn a_check_that_is_under_way_is_not_begun_twice() {
    let team = Team::with(OPEN).await;
    let id = begun(&team, &team.alice, "main").await;
    let held = Arc::new(Held::default());
    let deps = Dependencies {
        blocking: held.clone(),
        ..team.deps.clone()
    };
    let actor = team.alice.actor.clone();
    let first = Publish::new(&deps);
    let first = tokio::spawn(async move { first.execute(&actor, &repo("widgets"), id).await });
    held.arrived.notified().await;

    let second = Publish::new(&deps);
    let second = second
        .execute(&team.alice.actor, &repo("widgets"), id)
        .await;
    assert_eq!(second.unwrap(), PublishState::Checking);
    assert_eq!(team.archive.checked(), 0);
    held.go.notify_one();
    let first = first.await.unwrap().unwrap();
    assert!(matches!(first, PublishState::Published { .. }));
    assert_eq!(team.archive.checked(), 1);
}

#[tokio::test]
async fn a_snapshot_that_does_not_hold_is_refused_with_its_faults() {
    let team = Team::with(OPEN).await;
    let id = begun(&team, &team.alice, "main").await;
    let mut faults = Faults::default();
    faults.add(Fault::Inputs);
    team.archive.check_gives(&[Checked::Refused {
        reason: Refusal::Damaged,
        faults: faults.clone(),
    }]);
    let publish = Publish::new(&team.deps);
    let refused = publish
        .execute(&team.alice.actor, &repo("widgets"), id)
        .await;
    assert_eq!(
        refused.unwrap(),
        PublishState::Refused {
            reason: Refusal::Damaged,
            faults
        }
    );
    assert!(
        team.archive
            .targets(&team.shelf("widgets"))
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn checks_go_on_without_their_publisher_as_long_as_the_publisher_has_the_right() {
    let team = Team::with(OPEN).await;
    let item = team.claim(&team.bob, &[("widgets", "feature")]).await;
    team.claim(&team.carol, &[("widgets", "other")]).await;
    let kept = begun(&team, &team.carol, "other").await;
    let lost = begun(&team, &team.bob, "feature").await;
    let untouched = begun(&team, &team.alice, "main").await;
    team.archive.check_gives(&[
        Checked::Stopped(StopReason::Time),
        Checked::Stopped(StopReason::Time),
        Checked::Stopped(StopReason::Time),
    ]);
    let publish = Publish::new(&team.deps);
    for (who, id) in [(&team.carol, kept), (&team.bob, lost)] {
        let asked = publish.execute(&who.actor, &repo("widgets"), id).await;
        assert_eq!(asked.unwrap(), PublishState::Checking);
    }
    team.release(&team.bob, item).await;

    let resume = ResumeChecks::new(&team.deps);
    assert_eq!(resume.execute().await.unwrap(), 1);
    assert_eq!(resume.execute().await.unwrap(), 0);
    let states = team.archive.publications(&team.shelf("widgets")).unwrap();
    let state = |id: Digest| states.iter().find(|one| one.id.name == id).unwrap().state;
    assert_eq!(state(kept), PublicationState::Published { generation: 1 });
    assert_eq!(state(lost), PublicationState::Checking);
    assert_eq!(state(untouched), PublicationState::Receiving);
}
