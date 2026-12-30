use time::Duration;

use yw_domain::handle::Handle;
use yw_domain::import::{ImportBatch, Listing, ReportedItem};
use yw_domain::item::{ExternalRef, NoteFiles, NoteText, Priority, SourceId, Summary, Title};

use super::*;
use crate::use_cases::testing::{Env, Person};
use crate::use_cases::{
    AddDependency, AddNote, AddNoteInput, ClaimItem, ClaimItemInput, Complete, CreateItem,
    CreateItemInput, DependencyInput, GetItem, GetItemContext, RotateToken, UpsertItems,
};

async fn create(env: &Env, title: &str, parent: Option<ItemId>) -> ItemId {
    let mut input = CreateItemInput::new(None, Title::parse(title).unwrap());
    input.parent = parent;
    input.summary = Summary::parse("What it is about.").unwrap();
    let create = CreateItem::new(&env.deps);
    let created = create.execute(&env.alice.actor, input).await.unwrap();
    created.item.item.id
}

/// An item whose tracker still has it open, so it can be claimed again once it is done.
async fn tracked(env: &Env) -> ItemId {
    let reported = ReportedItem {
        reference: ExternalRef::parse("gh:acme/widgets#1").unwrap(),
        title: Title::parse("Refund rounding").unwrap(),
        closed: false,
        listing: Some(Listing {
            areas_hint: Vec::new(),
            priority: Priority::default(),
            source_status: None,
            blocked_by: Vec::new(),
        }),
    };
    let source = SourceId::parse("board").unwrap();
    let batch = ImportBatch::new(Some(source), false, vec![reported]).unwrap();
    let import = UpsertItems::new(&env.deps);
    import.execute(&env.importer, batch).await.unwrap();
    env.item("gh:acme/widgets#1").await
}

async fn claim(env: &Env, who: &Person, item: ItemId) {
    let input = ClaimItemInput {
        branches: Default::default(),
        wide: None,
        item,
        session: who.session,
        areas: Vec::new(),
        kind: None,
    };
    let claimed = ClaimItem::new(&env.deps).execute(&who.actor, input).await;
    claimed.unwrap();
}

/// The ids in each part, read one after another as bob.
async fn parts(env: &Env) -> Vec<Vec<ItemId>> {
    let export = ExportItems::new(&env.deps);
    let mut parts = Vec::new();
    let mut after = None;
    loop {
        let part = export.next(&env.bob.actor, after, 0).await.unwrap();
        parts.push(part.items.iter().map(|one| one.item.item.item.id).collect());
        after = part.next;
        if after.is_none() {
            return parts;
        }
    }
}

#[tokio::test]
async fn a_part_holds_two_hundred_items_at_most_and_the_last_one_says_so() {
    let env = Env::new().await;
    assert_eq!(parts(&env).await, [Vec::new()]);
    let mut made = Vec::new();
    for n in 0..200 {
        made.push(create(&env, &format!("Part {n}"), None).await);
    }
    assert_eq!(parts(&env).await, std::slice::from_ref(&made));
    let last = create(&env, "One more", None).await;
    assert_eq!(parts(&env).await, [made, vec![last]]);
}

#[tokio::test]
async fn every_item_is_told_as_it_is_told_alone() {
    let env = Env::new().await;
    let whole = create(&env, "Refunds", None).await;
    let first = create(&env, "Refund rounding", Some(whole)).await;
    let second = create(&env, "Refund mail", Some(whole)).await;
    let edge = DependencyInput {
        item: second,
        blocked_by: first,
    };
    let depend = AddDependency::new(&env.deps);
    depend.execute(&env.alice.actor, edge).await.unwrap();
    claim(&env, &env.bob, first).await;
    let note = AddNoteInput {
        item: first,
        text: NoteText::parse("Seen with two lines of 0.005.").unwrap(),
        publish: false,
        source_key: None,
        files: NoteFiles::default(),
    };
    let noted = AddNote::new(&env.deps).execute(&env.bob.actor, note).await;
    noted.unwrap();

    let export = ExportItems::new(&env.deps);
    for budget in [0, usize::MAX] {
        let part = export.next(&env.bob.actor, None, budget).await.unwrap();
        assert_eq!(part.items.len(), 3);
        for told in part.items {
            let item = told.item.item.item.id;
            let alone = GetItem::new(&env.deps).execute(&env.bob.actor, item).await;
            assert_eq!(told.item, alone.unwrap());
            let asked = ItemContextInput {
                item,
                notes_budget: budget,
            };
            let context = GetItemContext::new(&env.deps);
            let context = context.execute(&env.bob.actor, asked).await;
            assert_eq!(told.context, context.unwrap());
        }
    }
}

#[tokio::test]
async fn an_item_says_when_it_changed_and_when_it_was_done_while_it_is_done() {
    let env = Env::new().await;
    let item = tracked(&env).await;
    let made = env.now();
    let times = async || {
        let export = ExportItems::new(&env.deps);
        let mut part = export.next(&env.bob.actor, None, 0).await.unwrap();
        let told = part.items.remove(0);
        (told.changed_at, told.completed_at)
    };
    assert_eq!(times().await, (Some(made), None));

    claim(&env, &env.bob, item).await;
    env.advance(Duration::minutes(5));
    let done = env.now();
    let complete = Complete::new(&env.deps);
    complete.execute(&env.bob.actor, item).await.unwrap();
    assert_eq!(times().await, (Some(done), Some(done)));

    env.advance(Duration::minutes(5));
    claim(&env, &env.alice, item).await;
    assert_eq!(times().await, (Some(env.now()), None));
}

#[tokio::test]
async fn an_integration_reads_no_file_of_the_items() {
    let env = Env::new().await;
    let export = ExportItems::new(&env.deps);
    let begun = export.begin(&env.importer).await.unwrap_err();
    assert!(matches!(begun, AppError::Forbidden), "{begun:?}");
    let part = export.next(&env.importer, None, 0).await.unwrap_err();
    assert!(matches!(part, AppError::Forbidden), "{part:?}");
}

#[tokio::test]
async fn a_project_that_moved_or_is_to_be_deleted_is_read_to_its_end() {
    let env = Env::new().await;
    let item = env.item("gh:acme/widgets#1").await;
    let ends = env.ends(Some(env.alice.actor.member)).await;
    env.move_away(None).await;
    let begun = ExportItems::new(&env.deps).begin(&env.bob.actor).await;
    let begun = begun.unwrap();
    assert_eq!(
        (begun.slug, begun.started_at),
        (env.stored().await.slug, env.now())
    );
    assert_eq!(parts(&env).await, [vec![item]]);

    env.advance(ends.at - env.now());
    let export = ExportItems::new(&env.deps);
    let refused = export.next(&env.bob.actor, None, 0).await.unwrap_err();
    assert!(matches!(refused, AppError::Unauthorized), "{refused:?}");
}

#[tokio::test]
async fn whoever_loses_their_token_between_two_parts_gets_no_more_of_them() {
    let env = Env::new().await;
    create(&env, "Refund rounding", None).await;
    let export = ExportItems::new(&env.deps);
    let bob = &env.bob.actor;
    export.next(bob, None, 0).await.unwrap();
    let rotate = RotateToken::new(&env.deps);
    let who = Handle::parse("bob").unwrap();
    rotate.execute(&env.alice.actor, &who).await.unwrap();
    let refused = export.next(bob, None, 0).await.unwrap_err();
    assert_eq!(refused.code(), "unauthorized");
}
