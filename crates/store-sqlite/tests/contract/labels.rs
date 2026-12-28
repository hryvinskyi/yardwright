//! The contract of a project's labels and of the items that have them, run against both stores like
//! every other case of the contract.

use super::*;

use yw_app::ports::Tx;
use yw_app::records::KeptLabel;
use yw_domain::item::ItemState;
use yw_domain::label::{Label, LabelColour, LabelName};

contract!(
    what_becomes_of_a_label_becomes_of_it_on_every_item_of_its_project_and_of_no_other,
    an_item_with_a_label_its_project_does_not_have_fails_the_commit,
);

const NEEDS_DESIGN: &str = "needs design";

fn name(text: &str) -> LabelName {
    LabelName::parse(text).unwrap()
}

fn names(texts: &[&str]) -> BTreeSet<LabelName> {
    texts.iter().copied().map(name).collect()
}

fn label(text: &str, colour: LabelColour) -> Label {
    Label {
        name: name(text),
        colour,
    }
}

async fn put_on(tx: &mut dyn Tx, project: ProjectId, item: ItemId, labels: &[&str]) {
    let state = tx.item_state(project, item).await.unwrap().unwrap();
    let labels = names(labels);
    let state = ItemState { labels, ..state };
    tx.save_item_state(project, &state).await.unwrap();
}

/// The labels of the items of A, those of the item of B, and what A and B keep of labels, each read in
/// this transaction.
async fn all(tx: &mut dyn Tx) -> (Vec<(ItemId, BTreeSet<LabelName>)>, Vec<(LabelName, u64)>) {
    let mut on_items = Vec::new();
    let mut kept = Vec::new();
    for (project, items) in [(A, vec![FIRST, SECOND, THIRD]), (B, vec![GADGET])] {
        let items: BTreeSet<ItemId> = items.into_iter().collect();
        let of = tx.labels_of(project, &items).await.unwrap();
        for item in items {
            let state = tx.item_state(project, item).await.unwrap().unwrap();
            assert_eq!(of.get(&item).cloned().unwrap_or_default(), state.labels);
            on_items.push((item, state.labels));
        }
        let labels = tx.labels(project).await.unwrap();
        kept.extend(labels.into_iter().map(|kept| (kept.label.name, kept.items)));
    }
    (on_items, kept)
}

async fn what_becomes_of_a_label_becomes_of_it_on_every_item_of_its_project_and_of_no_other(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    for (project, called) in [
        (A, "ui"),
        (A, "bug"),
        (A, NEEDS_DESIGN),
        (B, "bug"),
        (B, "ui"),
    ] {
        let label = label(called, LabelColour::Red);
        tx.put_label(project, &label).await.unwrap();
    }
    put_on(&mut *tx, A, FIRST, &["bug", "ui"]).await;
    put_on(&mut *tx, A, SECOND, &["bug"]).await;
    put_on(&mut *tx, B, GADGET, &["bug", "ui"]).await;
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    tx.put_label(A, &label("bug", LabelColour::Blue))
        .await
        .unwrap();
    assert_eq!(
        tx.labels(A).await.unwrap(),
        [
            ("bug", LabelColour::Blue, 2),
            (NEEDS_DESIGN, LabelColour::Red, 0),
            ("ui", LabelColour::Red, 1),
        ]
        .map(|(called, colour, items)| KeptLabel {
            label: label(called, colour),
            items,
        }),
        "by name, each with the items that go on having it"
    );
    tx.rename_label(A, &name("bug"), &name("defect"))
        .await
        .unwrap();
    let elsewhere = (GADGET, names(&["bug", "ui"]));
    let counted = |kept: &[(&str, u64)]| -> Vec<_> {
        let kept = kept.iter().chain(&[("bug", 1), ("ui", 1)]);
        kept.map(|(called, items)| (name(called), *items)).collect()
    };
    assert_eq!(
        all(&mut *tx).await,
        (
            vec![
                (FIRST, names(&["defect", "ui"])),
                (SECOND, names(&["defect"])),
                (THIRD, names(&[])),
                elsewhere.clone(),
            ],
            counted(&[("defect", 2), (NEEDS_DESIGN, 0), ("ui", 1)]),
        ),
        "in the transaction that renamed it"
    );
    tx.delete_label(A, &name("defect")).await.unwrap();
    let without = (
        vec![
            (FIRST, names(&["ui"])),
            (SECOND, names(&[])),
            (THIRD, names(&[])),
            elsewhere,
        ],
        counted(&[(NEEDS_DESIGN, 0), ("ui", 1)]),
    );
    assert_eq!(all(&mut *tx).await, without);
    tx.commit().await.unwrap();
    let mut tx = store.begin().await.unwrap();
    assert_eq!(all(&mut *tx).await, without, "and after it");
}

async fn an_item_with_a_label_its_project_does_not_have_fails_the_commit(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    let elsewhere = label("bug", LabelColour::Red);
    tx.put_label(B, &elsewhere).await.unwrap();
    put_on(&mut *tx, A, FIRST, &["bug"]).await;
    assert!(
        tx.commit().await.is_err(),
        "the label is of another project"
    );
}
