use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;

use yw_app::fakes::KeywordEmbedder;
use yw_app::ports::{EmbedError, Embedder, ModelId, TextRole, Vector};
use yw_code_model::digest::Digest;
use yw_code_model::publication::SnapshotRef;

use crate::testing::graphs::Files;
use crate::testing::{OPEN, Team, describe, model};
use crate::{Dependencies, DescribeDefinitions};

const TOTALS: Files = &[
    ("src/bill.rs", "fn bill { src/total#total }"),
    ("src/total.rs", "fn total { 1 }"),
];

/// Whether every definition of a snapshot of `widgets` has its vector.
fn is_finished(team: &Team, deps: &Dependencies, snapshot: Digest) -> bool {
    let shelf = team.shelf("widgets");
    let snapshot = SnapshotRef { shelf, snapshot };
    let model = deps.meaning.model().unwrap().to_string();
    deps.vectors.set(&snapshot, &model).unwrap().is_some()
}

#[tokio::test]
async fn a_snapshot_that_its_branch_names_no_more_is_left_for_the_one_it_names() {
    let team = Team::with(OPEN).await;
    let deps = team.with_model(model("1", &["total"]));
    let old = team.put("widgets", "main", 'a', TOTALS);
    let mut describing = DescribeDefinitions::new(&deps).unwrap();
    describing.look().await.unwrap();
    assert!(describing.step().await.unwrap());

    let new = team.put("widgets", "main", 'b', TOTALS);
    assert!(!describing.step().await.unwrap());
    describe(describing).await;
    assert!(is_finished(&team, &deps, new));
    assert!(!is_finished(&team, &deps, old));
}

/// Fails once, and is a usual model from then on.
struct FailsOnce {
    model: KeywordEmbedder,
    has_failed: AtomicBool,
}

#[async_trait]
impl Embedder for FailsOnce {
    fn model(&self) -> ModelId {
        self.model.model()
    }

    async fn embed(&self, texts: &[String], role: TextRole) -> Result<Vec<Vector>, EmbedError> {
        if self.has_failed.swap(true, Ordering::Relaxed) {
            self.model.embed(texts, role).await
        } else {
            Err(EmbedError::Failed("no memory".into()))
        }
    }
}

#[tokio::test]
async fn what_the_model_failed_at_is_done_by_the_next_steps() {
    let team = Team::with(OPEN).await;
    let id = ModelId::new("tiny-model", "1").unwrap();
    let deps = team.with_model(Arc::new(FailsOnce {
        model: KeywordEmbedder::new(id, &[&["total"]]),
        has_failed: AtomicBool::new(false),
    }));
    let snapshot = team.put("widgets", "main", 'a', TOTALS);
    let mut describing = DescribeDefinitions::new(&deps).unwrap();
    describing.look().await.unwrap();
    let failed = loop {
        match describing.step().await {
            Ok(there_is_more) => assert!(there_is_more, "the model never failed"),
            Err(error) => break error,
        }
    };
    assert_eq!(failed.code(), "internal");
    assert!(!is_finished(&team, &deps, snapshot));
    while describing.step().await.unwrap() {}
    assert!(is_finished(&team, &deps, snapshot));
}
