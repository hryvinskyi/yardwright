//! A member's new item and the open items similar to it: each must be answered before the item is
//! created, and the answers are stored as its links.

use yw_domain::event::EventKind;
use yw_domain::ids::ItemId;
use yw_domain::item::{
    ChangeReason, ExternalRef, ItemRepository, ItemStatus, LinkKind, SendingKey, SimilarAnswer,
    Stage, Summary, Title,
};
use yw_domain::repo::RepoId;

use super::*;
use crate::ports::{ItemScope, SimilarItem, SimilarTo};
use crate::records::SourceKey;
use crate::use_cases::testing::Env;
use crate::use_cases::{GetItemContext, ItemContextInput};

fn local(title: &str) -> CreateItemInput {
    CreateItemInput::new(None, Title::parse(title).unwrap())
}

fn answered(item: ItemId, answer: SimilarAnswer) -> Answered {
    Answered { item, answer }
}

/// An open item alice created, with a summary.
async fn open_item(env: &Env, title: &str, summary: &str) -> ItemId {
    let mut input = local(title);
    input.summary = Summary::parse(summary).unwrap();
    CreateItem::new(&env.deps)
        .execute(&env.alice.actor, input)
        .await
        .unwrap()
        .item
        .item
        .id
}

/// The similarity port answers `items` with these scores to every question about open items.
fn similar(env: &Env, items: &[(ItemId, f64)]) {
    for (item, score) in items {
        env.fakes.similarity.answer(
            ItemScope::Open,
            SimilarItem {
                item: *item,
                score: *score,
            },
        );
    }
}

async fn links(env: &Env, item: ItemId) -> Vec<(ItemId, ItemId, LinkKind)> {
    GetItemContext::new(&env.deps)
        .execute(
            &env.bob.actor,
            ItemContextInput {
                item,
                notes_budget: 0,
            },
        )
        .await
        .unwrap()
        .links
        .into_iter()
        .map(|link| (link.from, link.to, link.kind))
        .collect()
}

#[tokio::test]
async fn a_members_new_item_with_an_unanswered_similar_item_is_refused_naming_it_and_nothing_is_created()
 {
    let env = Env::new().await;
    let rounding = open_item(&env, "Invoice totals round down", "Half-cents are lost").await;
    similar(&env, &[(rounding, 0.03)]);
    let before = env.events().await.len();

    let refused = CreateItem::new(&env.deps)
        .execute(&env.bob.actor, local("Totals lose half-cents"))
        .await
        .unwrap_err();

    assert_eq!(refused.code(), "similar_items_need_answers");
    let AppError::SimilarItems { similar } = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(
        similar,
        vec![SimilarCandidate {
            item: rounding,
            external_ref: None,
            title: Title::parse("Invoice totals round down").unwrap(),
            summary: Summary::parse("Half-cents are lost").unwrap(),
            status: ItemStatus::Open,
            stage: Stage::Open,
            score: 0.03,
        }]
    );
    assert_eq!(env.events().await.len(), before);
    let asked = env.fakes.similarity.asked();
    let last = asked.last().unwrap();
    assert_eq!(
        last.to,
        SimilarTo::Text("Totals lose half-cents".to_owned())
    );
    assert_eq!((last.scope, last.limit), (ItemScope::Open, 5));
}

#[tokio::test]
async fn every_similar_item_answered_creates_the_item_with_each_answer_stored_as_its_link() {
    let env = Env::new().await;
    let rounding = open_item(&env, "Invoice totals round down", "").await;
    let export = open_item(&env, "Invoice export", "").await;
    similar(&env, &[(rounding, 0.03), (export, 0.02)]);
    let mut input = local("Totals lose half-cents");
    input.answers = vec![
        answered(rounding, SimilarAnswer::FollowUp),
        answered(export, SimilarAnswer::Differs),
    ];

    let created = CreateItem::new(&env.deps)
        .execute(&env.bob.actor, input)
        .await
        .unwrap();

    assert_eq!(created.outcome, CreateOutcome::Created);
    let new = created.item.item.id;
    assert_eq!(
        links(&env, new).await,
        [
            (new, rounding, LinkKind::FollowUp),
            (new, export, LinkKind::Differs)
        ]
    );
}

#[tokio::test]
async fn a_same_answer_creates_nothing_and_answers_the_most_similar_item_answered_same_at_once() {
    let env = Env::new().await;
    let rounding = open_item(&env, "Invoice totals round down", "").await;
    let export = open_item(&env, "Invoice export", "").await;
    let unanswered = open_item(&env, "Invoice layout", "").await;
    similar(
        &env,
        &[(rounding, 0.03), (export, 0.02), (unanswered, 0.01)],
    );
    let mut input = local("Totals lose half-cents");
    input.answers = vec![
        answered(export, SimilarAnswer::Same),
        answered(rounding, SimilarAnswer::Same),
    ];
    let before = env.events().await.len();

    let answer = CreateItem::new(&env.deps)
        .execute(&env.bob.actor, input)
        .await
        .unwrap();

    assert_eq!(answer.outcome, CreateOutcome::Same);
    assert_eq!(answer.item.item.id, rounding);
    assert_eq!(env.events().await.len(), before);
}

#[tokio::test]
async fn an_answer_about_an_item_no_longer_found_similar_is_ignored() {
    let env = Env::new().await;
    let rounding = open_item(&env, "Invoice totals round down", "").await;
    let gone = open_item(&env, "Invoice export", "").await;
    similar(&env, &[(rounding, 0.03)]);
    let mut input = local("Totals lose half-cents");
    input.answers = vec![
        answered(rounding, SimilarAnswer::Differs),
        answered(gone, SimilarAnswer::Same),
    ];

    let created = CreateItem::new(&env.deps)
        .execute(&env.bob.actor, input)
        .await
        .unwrap();

    assert_eq!(created.outcome, CreateOutcome::Created);
    let new = created.item.item.id;
    assert_eq!(links(&env, new).await, [(new, rounding, LinkKind::Differs)]);
}

#[tokio::test]
async fn a_retried_creation_whose_import_key_exists_answers_its_item_without_asking_for_similar_items()
 {
    let env = Env::new().await;
    let key = SourceKey::parse("board:row-12").unwrap();
    let mut first = local("Totals lose half-cents");
    first.import_key = Some(key.clone());
    let created = CreateItem::new(&env.deps)
        .execute(&env.alice.actor, first)
        .await
        .unwrap();
    let rounding = open_item(&env, "Invoice totals round down", "").await;
    similar(&env, &[(rounding, 0.03)]);
    let asked = env.fakes.similarity.asked().len();
    let mut again = local("Totals lose half-cents");
    again.import_key = Some(key);

    let answer = CreateItem::new(&env.deps)
        .execute(&env.alice.actor, again)
        .await
        .unwrap();

    assert_eq!(answer.outcome, CreateOutcome::Existing);
    assert_eq!(answer.item.item.id, created.item.item.id);
    assert_eq!(env.fakes.similarity.asked().len(), asked);
}

#[tokio::test]
async fn a_members_new_item_under_a_key_asks_as_any_other_and_sent_again_is_the_one_created() {
    let env = Env::new().await;
    let rounding = open_item(&env, "Invoice totals round down", "").await;
    similar(&env, &[(rounding, 0.03)]);
    let creation = CreateItem::new(&env.deps);
    let key = SendingKey::parse("a-1").unwrap();
    let bob = &env.bob.actor;
    let mut input = local("Totals lose half-cents");
    let refused = creation.execute_sent(bob, input.clone(), &key).await;
    assert_eq!(refused.unwrap_err().code(), "similar_items_need_answers");
    input.answers = vec![answered(rounding, SimilarAnswer::Differs)];
    let created = creation.execute_sent(bob, input, &key).await.unwrap();
    assert_eq!(created.outcome, CreateOutcome::Created);
    let new = created.item.item.id;
    let asked = ItemContextInput {
        item: new,
        notes_budget: 0,
    };
    let read = GetItemContext::new(&env.deps).execute(bob, asked).await;
    assert!(
        read.unwrap().following,
        "whoever creates an item follows it"
    );
    let before = env.events().await.len();

    let again = local("Totals lose half-cents");
    let answer = creation.execute_sent(bob, again, &key).await.unwrap();
    assert_eq!(answer.outcome, CreateOutcome::Existing);
    assert_eq!(answer.item.item.id, new);
    assert_eq!(env.events().await.len(), before);
}

#[tokio::test]
async fn an_item_naming_a_reference_an_importers_and_an_admins_unchecked_one_are_created_without_asking()
 {
    let env = Env::new().await;
    let rounding = open_item(&env, "Invoice totals round down", "").await;
    similar(&env, &[(rounding, 0.03)]);
    let reason = ChangeReason::parse("imported from the old board").unwrap();
    let mut referenced = local("Totals lose half-cents");
    referenced.external_ref = Some(ExternalRef::parse("gh:acme/widgets#42").unwrap());
    let mut unchecked = local("Totals lose half-cents again");
    unchecked.similarity = SimilarityCheck::Skip(reason.clone());
    let cases = [
        (&env.bob.actor, referenced, None),
        (
            &env.importer,
            local("Totals lose half-cents, imported"),
            None,
        ),
        (&env.alice.actor, unchecked, Some(reason)),
    ];
    for (actor, input, recorded) in cases {
        let asked = env.fakes.similarity.asked().len();
        let before = env.events().await.len();

        let created = CreateItem::new(&env.deps)
            .execute(actor, input)
            .await
            .unwrap();

        assert_eq!(created.outcome, CreateOutcome::Created, "{:?}", actor.role);
        assert_eq!(
            env.fakes.similarity.asked().len(),
            asked,
            "{:?}",
            actor.role
        );
        let kinds = env.kinds_after(before).await;
        let Some(EventKind::ItemCreated(event)) = kinds.first() else {
            panic!("{kinds:?}");
        };
        assert_eq!(event.similar_unchecked, recorded, "{:?}", actor.role);
    }
}

#[tokio::test]
async fn a_member_who_asks_to_skip_the_similarity_check_is_refused_and_nothing_is_created() {
    let env = Env::new().await;
    let before = env.events().await.len();
    let mut input = local("Totals lose half-cents");
    input.similarity =
        SimilarityCheck::Skip(ChangeReason::parse("imported from the old board").unwrap());

    let refused = CreateItem::new(&env.deps)
        .execute(&env.bob.actor, input)
        .await
        .unwrap_err();

    assert_eq!(refused.code(), "forbidden");
    assert_eq!(env.events().await.len(), before);
}

#[tokio::test]
async fn the_repository_asked_for_is_one_the_project_lists() {
    let env = Env::with_settings(
        r#"{"repos":[
            {"id":"api","remote":"https://github.com/acme/api.git"},
            {"id":"web","remote":"git@github.com:acme/web.git"}]}"#,
    )
    .await;
    let create = CreateItem::new(&env.deps);
    let mut listed = local("Checkout button");
    listed.repo = Some("acme/web".to_owned());
    let mut unlisted = local("Checkout button");
    unlisted.repo = Some("shop".to_owned());

    let created = create.execute(&env.bob.actor, listed).await.unwrap();
    let refused = create.execute(&env.bob.actor, unlisted).await.unwrap_err();

    assert_eq!(
        created.item.item.repository,
        ItemRepository::Listed(RepoId::parse("web").unwrap())
    );
    assert_eq!(refused.code(), "unlisted_repository");
}

#[tokio::test]
async fn a_similar_item_the_request_already_answered_is_not_asked_about_again() {
    let env = Env::new().await;
    let rounding = open_item(&env, "Invoice totals round down", "").await;
    let export = open_item(&env, "Invoice export", "").await;
    similar(&env, &[(rounding, 0.03), (export, 0.02)]);
    let mut input = local("Totals lose half-cents");
    input.answers = vec![answered(rounding, SimilarAnswer::Differs)];

    let refused = CreateItem::new(&env.deps)
        .execute(&env.bob.actor, input)
        .await
        .unwrap_err();

    let AppError::SimilarItems { similar } = refused else {
        panic!("{refused:?}");
    };
    let asked: Vec<ItemId> = similar.iter().map(|candidate| candidate.item).collect();
    assert_eq!(asked, vec![export]);
}
