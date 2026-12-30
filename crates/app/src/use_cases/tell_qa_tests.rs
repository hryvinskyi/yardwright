//! The outcome of a check over the in-memory store: what counts as one check told twice, and when an
//! outcome stops speaking of the work.

use time::Duration;

use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::item::{ChangeReason, HoldText, QaReport, QaResult, QaStanding, QaSummary, Stage};
use yw_domain::review::PrRef;
use yw_domain::tracker::{IssueNumber, PullEnd, TrackerRepo};

use super::testing::{Env, Person};
use super::{
    ClaimItem, ClaimItemInput, Complete, LiftHold, LiftHoldInput, QaOutcomes, QaRecorded, SetStage,
    SetStageInput, StartReview, StartReviewInput, TellQa, TellQaInput,
};
use crate::ports::{ForgePull, SeenPull};

/// An item bob holds.
async fn held(env: &Env) -> ItemId {
    let item = env.item("gh:acme/widgets#42").await;
    let input = ClaimItemInput {
        branches: Default::default(),
        wide: None,
        item,
        session: env.bob.session,
        areas: Default::default(),
        kind: None,
    };
    let claim = ClaimItem::new(&env.deps);
    let claimed = claim.execute(&env.bob.actor, input).await;
    claimed.unwrap();
    item
}

async fn moved(env: &Env, item: ItemId, stage: Stage) {
    let input = SetStageInput {
        item,
        stage,
        only_from: None,
        reason: ChangeReason::parse("as agreed").unwrap(),
    };
    let set_stage = SetStage::new(&env.deps);
    let set = set_stage.execute(&env.bob.actor, input).await;
    assert_eq!(set.unwrap().to, stage);
}

async fn tell(env: &Env, who: &Person, item: ItemId, needs_person: Option<&str>) -> QaRecorded {
    let report = QaReport {
        result: QaResult::Blocked,
        commit: Some(CommitSha::parse("3f2a91c").unwrap()),
        summary: QaSummary::parse("The invoice shows two addresses").unwrap(),
        needs_person: needs_person.map(|text| HoldText::parse(text).unwrap()),
    };
    let tell = TellQa::new(&env.deps);
    let told = tell.execute(&who.actor, TellQaInput { item, report }).await;
    told.unwrap()
}

#[tokio::test]
async fn an_outcome_sent_twice_is_one_check_until_it_is_answered_or_the_work_goes_back() {
    let env = Env::new().await;
    let item = held(&env).await;
    moved(&env, item, Stage::ReadyForQa).await;
    let told = async || tell(&env, &env.alice, item, Some("Which address?")).await;
    let recorded = async || {
        let events = env.events().await;
        let kinds = events.iter().filter(|event| event.kind.name() == "qa_told");
        kinds.count()
    };

    let first = told().await;
    assert!(!first.existing);
    assert_eq!(first.outcome.by.as_str(), "alice");
    let hold = first.outcome.waits.clone().unwrap();
    let again = told().await;
    assert!(again.existing);
    assert_eq!(again.outcome, first.outcome);
    assert_eq!(recorded().await, 1);

    let lifted = LiftHoldInput {
        item,
        hold: hold.id,
        reason: ChangeReason::parse("the billing address").unwrap(),
    };
    let lift = LiftHold::new(&env.deps);
    let lift = lift.execute(&env.bob.actor, lifted).await;
    lift.unwrap();
    assert!(!told().await.existing, "somebody answered the first one");
    assert!(told().await.existing);

    moved(&env, item, Stage::Claimed).await;
    let on_new_work = told().await;
    assert!(!on_new_work.existing, "the work went on since");
    assert_eq!(on_new_work.outcome.standing, QaStanding::Current);
    assert_eq!(recorded().await, 3);
}

/// An item whose pull request 7 bob recorded, checked by alice at `3f2a91c`.
async fn checked_in_review(env: &Env) -> ItemId {
    let item = held(env).await;
    let input = StartReviewInput {
        head: None,
        item,
        pr: PrRef::parse("acme/widgets#7").unwrap(),
        more: false,
    };
    let review = StartReview::new(&env.deps);
    let review = review.execute(&env.bob.actor, input).await;
    review.unwrap();
    let told = tell(env, &env.alice, item, None).await;
    assert_eq!(told.outcome.standing, QaStanding::Current, "no head known");
    env.advance(Duration::minutes(5));
    item
}

/// Whether the outcome of `item` speaks of its work.
async fn standing(env: &Env, item: ItemId) -> QaStanding {
    let read = QaOutcomes::new(&env.deps);
    let read = read.on_items(&env.alice.actor, &[item].into()).await;
    read.unwrap()[&item].standing
}

#[tokio::test]
async fn an_outcome_stops_speaking_of_the_work_at_a_new_commit_and_when_the_work_goes_back() {
    let env = Env::new().await;
    let item = checked_in_review(&env).await;
    for (head, end, expected) in [
        ("3f2a91c04be7d18f", None, QaStanding::Current),
        ("b0b0b0b04be7d18f", None, QaStanding::OtherCommit),
        (
            "b0b0b0b04be7d18f",
            Some(PullEnd::Closed),
            QaStanding::Current,
        ),
    ] {
        read_from_tracker(&env, head, end).await;
        assert_eq!(standing(&env, item).await, expected, "{head} {end:?}");
    }
    moved(&env, item, Stage::Claimed).await;
    assert_eq!(standing(&env, item).await, QaStanding::WentBack);
}

#[tokio::test]
async fn work_that_was_merged_or_completed_at_another_commit_is_not_the_work_that_was_checked() {
    let env = Env::new().await;
    let item = checked_in_review(&env).await;
    read_from_tracker(&env, "b0b0b0b04be7d18f", None).await;
    let complete = Complete::new(&env.deps);
    let completed = complete.execute(&env.bob.actor, item).await;
    completed.unwrap();
    assert_eq!(standing(&env, item).await, QaStanding::OtherCommit);
    for (head, expected) in [
        ("b0b0b0b04be7d18f", QaStanding::OtherCommit),
        ("3f2a91c04be7d18f", QaStanding::Current),
    ] {
        read_from_tracker(&env, head, Some(PullEnd::Merged)).await;
        assert_eq!(standing(&env, item).await, expected, "{head}");
    }
}

/// Keeps pull request 7 of `acme/widgets` as the tracker was last read: at `head`, open or ended.
async fn read_from_tracker(env: &Env, head: &str, end: Option<PullEnd>) {
    let repo = TrackerRepo::parse("acme/widgets").unwrap();
    let seen = SeenPull {
        pull: ForgePull {
            repo: repo.clone(),
            number: IssueNumber::new(7).unwrap(),
            title: None,
            end,
            draft: false,
            merged_at: None,
            updated_at: env.now(),
            author: None,
            head_ref: "bob/invoices".to_owned(),
            head_sha: CommitSha::parse(head).unwrap(),
            head_repo: Some(repo),
            base_ref: "main".to_owned(),
        },
        etag: None,
        reported: end,
        mergeable_told: None,
        recorded: false,
    };
    let mut tx = env.deps.store.begin().await.unwrap();
    tx.put_forge_pull(env.project, &seen).await.unwrap();
    tx.commit().await.unwrap();
}
