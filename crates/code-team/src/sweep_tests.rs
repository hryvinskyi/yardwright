use std::collections::BTreeSet;
use std::sync::Arc;

use async_trait::async_trait;
use time::Duration;

use yw_app::fakes::FixedClock;
use yw_app::ports::{Clock as _, Store, StoreResult, Tx};
use yw_app::records::ProjectRecord;
use yw_code_model::publication::Moment;
use yw_domain::ids::ProjectId;
use yw_domain::project::ProjectSlug;

use crate::testing::{START, Team};
use crate::{Dependencies, SweepSnapshots};

const KEEPING: &str = r#"{"repos":[
    {"id":"gadgets","remote":"example.com/acme/gadgets"},
    {"id":"widgets","remote":"example.com/acme/widgets","code":{"keep":2,"branch":"trunk"}}]}"#;

#[tokio::test]
async fn a_sweep_keeps_the_default_branch_and_the_branches_of_live_claims() {
    let team = Team::with(KEEPING).await;
    team.claim(&team.bob, &[("widgets", "over")]).await;
    team.advance(Duration::hours(25));
    team.claim(&team.bob, &[("widgets", "live")]).await;
    let sweep = SweepSnapshots::new(&team.deps);
    sweep.execute().await.unwrap();
    let (kept, _) = team.archive.sweeps().remove(0);
    let widgets = &kept.shelves[&team.shelf("widgets")];
    assert_eq!((widgets.generations, widgets.main.as_str()), (2, "trunk"));
    assert_eq!(widgets.branches, BTreeSet::from(["live".to_owned()]));
    let gadgets = &kept.shelves[&team.shelf("gadgets")];
    assert_eq!((gadgets.generations, gadgets.main.as_str()), (5, "main"));
    assert!(gadgets.branches.is_empty());
    assert_eq!(kept.branch_seconds, 30 * 24 * 60 * 60);
}

/// A store in which a project appears just before it is read.
struct Late(Arc<dyn Store>, Arc<FixedClock>);

#[async_trait]
impl Store for Late {
    async fn begin(&self) -> StoreResult<Box<dyn Tx>> {
        self.0.begin().await
    }

    async fn read(&self) -> StoreResult<Box<dyn Tx>> {
        self.1.advance(Duration::seconds(5));
        let mut tx = self.0.begin().await?;
        let late = ProjectRecord {
            id: ProjectId(77),
            slug: ProjectSlug::parse("late").unwrap(),
            created_at: self.1.now(),
            moved: None,
        };
        if tx.project(late.id).await?.is_none() {
            tx.insert_project(&late).await?;
        }
        tx.commit().await?;
        self.0.read().await
    }
}

#[tokio::test]
async fn a_project_that_appears_meanwhile_is_kept_and_what_is_younger_than_the_sweep_too() {
    let team = Team::with(KEEPING).await;
    let store = team.deps.store.clone();
    let late = Dependencies {
        store: Arc::new(Late(store, team.fakes.clock.clone())),
        ..team.deps.clone()
    };
    SweepSnapshots::new(&late).execute().await.unwrap();
    let (kept, now) = team.archive.sweeps().remove(0);
    // The archive lets go of nothing that began after this moment.
    assert_eq!(now, Moment(START.unix_timestamp()));
    let projects = kept.shelves.keys().map(|shelf| shelf.project.clone());
    let projects: BTreeSet<String> = projects.collect();
    assert_eq!(projects.len(), 2);
}
