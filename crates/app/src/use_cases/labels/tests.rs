use yw_domain::ids::ItemId;
use yw_domain::item::{ChangeReason, ExternalRef, ItemField, Title};

use super::*;
use crate::paging::{Page, PageSize};
use crate::use_cases::testing::Env;
use crate::use_cases::{
    CreateItem, CreateItemInput, EditItem, EditItemInput, EditedItem, ItemListQuery, ListItems,
};

fn name(text: &str) -> LabelName {
    LabelName::parse(text).unwrap()
}

fn names(texts: &[&str]) -> BTreeSet<LabelName> {
    texts.iter().copied().map(name).collect()
}

impl Env {
    async fn save(
        &self,
        called: &str,
        colour: Option<LabelColour>,
        instead_of: Option<&str>,
    ) -> Result<(), AppError> {
        let labels = Labels::new(&self.deps);
        let instead_of = instead_of.map(name);
        let actor = &self.bob.actor;
        labels
            .save(actor, &name(called), colour, instead_of.as_ref())
            .await
    }

    async fn with_labels(called: &[&str]) -> Self {
        let env = Self::new().await;
        for called in called {
            env.save(called, None, None).await.unwrap();
        }
        env
    }

    async fn new_item(&self, labels: &[&str], reference: Option<&str>) -> Result<ItemId, AppError> {
        let title = Title::parse("Round the invoice total").unwrap();
        let reference = reference.map(|text| ExternalRef::parse(text).unwrap());
        let mut input = CreateItemInput::new(reference, title);
        input.labels = names(labels);
        let create = CreateItem::new(&self.deps);
        let made = create.execute(&self.bob.actor, input).await?;
        Ok(made.item.item.id)
    }

    async fn relabel(
        &self,
        item: ItemId,
        add: &[&str],
        remove: &[&str],
    ) -> Result<EditedItem, AppError> {
        let reason = ChangeReason::parse("sorted").unwrap();
        let mut input = EditItemInput::new(item, reason);
        input.title = Some(Title::parse("Round the total of an invoice").unwrap());
        input.labelling = Labelling {
            add: names(add),
            remove: names(remove),
        };
        let edit = EditItem::new(&self.deps);
        edit.execute(&self.alice.actor, input).await
    }

    /// The title and the labels of every item.
    async fn items(&self) -> Vec<(String, BTreeSet<LabelName>)> {
        let list = ListItems::new(&self.deps);
        let every = ItemListQuery::default();
        let page = list.page(&self.bob.actor, every, Page::first(PageSize::default()));
        let items = page.await.unwrap().items;
        let said = items
            .into_iter()
            .map(|item| (item.state.title.to_string(), item.state.labels));
        said.collect()
    }
}

#[tokio::test]
async fn each_change_of_a_label_is_told_once_and_a_repeated_one_not_at_all() {
    let env = Env::new().await;
    let before = env.events().await.len();
    let labels = Labels::new(&env.deps);
    let (bug, defect) = (name("bug"), name("defect"));
    for _ in 0..2 {
        env.save("bug", Some(LabelColour::Red), None).await.unwrap();
    }
    env.new_item(&["bug"], None).await.unwrap();
    for _ in 0..2 {
        env.save("defect", Some(LabelColour::Blue), Some("bug"))
            .await
            .unwrap();
    }
    let mut taken_off = Vec::new();
    for _ in 0..2 {
        taken_off.push(labels.delete(&env.bob.actor, &defect).await.unwrap());
    }
    assert_eq!(taken_off, [1, 0]);
    let told: Vec<LabelChanged> = env
        .kinds_after(before)
        .await
        .into_iter()
        .filter_map(|kind| match kind {
            EventKind::LabelChanged(changed) => Some(changed),
            _ => None,
        })
        .collect();
    let (before, after) = (LabelColour::Red, LabelColour::Blue);
    assert_eq!(
        told,
        [
            (&bug, LabelChange::Created { colour: before }),
            (
                &defect,
                LabelChange::Renamed {
                    before: bug.clone()
                }
            ),
            (&defect, LabelChange::Recoloured { before, after }),
            (&defect, LabelChange::Deleted { items: 1 }),
        ]
        .map(|(label, change)| LabelChanged {
            by: env.bob.actor.member,
            label: label.clone(),
            change,
        })
    );
}

#[tokio::test]
async fn a_label_that_is_not_saved_says_what_is_in_the_way() {
    let env = Env::with_labels(&["bug", "ui"]).await;
    let taken = env.save("ui", None, Some("bug")).await.unwrap_err();
    let gone = env.save("defect", None, Some("docs")).await.unwrap_err();
    assert_eq!(
        [taken.to_string(), gone.to_string()],
        [
            "the project has a label 'ui' already; give this one another name, or change that one",
            "the project has no label 'docs'",
        ]
    );
}

#[tokio::test]
async fn an_integration_reads_the_labels_and_changes_none() {
    let env = Env::with_labels(&["bug"]).await;
    let labels = Labels::new(&env.deps);
    let bug = name("bug");
    let saved = labels.save(&env.importer, &name("ui"), None, None).await;
    let deleted = labels.delete(&env.importer, &bug).await;
    assert_eq!(saved.unwrap_err().code(), "forbidden");
    assert_eq!(deleted.unwrap_err().code(), "forbidden");
    let kept = labels.list(&env.importer).await.unwrap();
    let kept: Vec<LabelName> = kept.into_iter().map(|kept| kept.label.name).collect();
    assert_eq!(kept, [bug]);
}

#[tokio::test]
async fn an_item_keeps_the_labels_two_members_put_on_it_one_after_the_other() {
    let env = Env::with_labels(&["bug", "docs", "ui"]).await;
    let item = env.new_item(&["ui"], None).await.unwrap();
    env.relabel(item, &["bug"], &[]).await.unwrap();
    let second = env.relabel(item, &["docs"], &["gone"]).await.unwrap();
    assert_eq!(second.state.labels, names(&["bug", "docs", "ui"]));
    let changed: Vec<_> = second
        .changes
        .iter()
        .map(|change| {
            (
                change.field,
                change.before.as_deref(),
                change.after.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        changed,
        [(ItemField::Labels, Some("bug, ui"), Some("bug, docs, ui"))]
    );
}

#[tokio::test]
async fn labels_an_item_may_not_have_leave_it_as_it_was() {
    let many: Vec<String> = (0..21).map(|n| format!("n{n}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let env = Env::with_labels(&many).await;
    let item = env.new_item(&many[..20], None).await.unwrap();
    let before = env.items().await;
    let refusals = [
        env.new_item(&["bug"], None).await.unwrap_err(),
        env.new_item(&many, None).await.unwrap_err(),
        env.relabel(item, &["bug"], &[]).await.unwrap_err(),
        env.relabel(item, &many[20..], &[]).await.unwrap_err(),
        env.relabel(item, &["n1"], &["n1"]).await.unwrap_err(),
    ];
    assert_eq!(
        refusals.each_ref().map(AppError::code),
        [
            "unknown_label",
            "invalid_request",
            "unknown_label",
            "invalid_request",
            "invalid_request",
        ]
    );
    assert_eq!(env.items().await, before);
}

#[tokio::test]
async fn an_item_that_was_there_keeps_its_labels_whatever_its_creation_asks() {
    let env = Env::with_labels(&["bug"]).await;
    let reference = Some("gh:acme/widgets#42");
    let first = env.new_item(&["bug"], reference).await.unwrap();
    let again = env.new_item(&["gone"], reference).await.unwrap();
    assert_eq!(first, again);
    let title = "Round the invoice total".to_owned();
    assert_eq!(env.items().await, [(title, names(&["bug"]))]);
}
