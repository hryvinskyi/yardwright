//! The search indexer as the server runs it: a background task over the real store, woken by the
//! writes members make, that stops when told to.

use std::sync::Arc;
use std::time::Duration;

use yw_app::ports::Meaning;
use yw_app::use_cases::{CreateItemInput, UseCases};
use yw_domain::item::Title;
use yw_search::{Indexer, SearchItems};
use yw_server::adapters::BroadcastNotifier;
use yw_server::indexing::{AfterItems, run_indexer};
use yw_server::stream::Shutdown;
use yw_store_sqlite::SqliteStore;

use crate::library::{begun_project, dependencies};
use crate::support::Place;

#[tokio::test]
async fn a_write_wakes_the_indexer_long_before_its_schedule_and_it_stops_when_told() {
    let place = Place::new();
    let store = Arc::new(SqliteStore::open(&place.database()).await.unwrap());
    let notifier = Arc::new(BroadcastNotifier::new(8));
    let deps = dependencies(&store, &notifier);
    let app = UseCases::new(&deps);
    let alice = begun_project(&app).await;
    let shutdown = Shutdown::new();
    let task = tokio::spawn(run_indexer(
        Arc::new(Indexer::new(store.clone(), Meaning::Off)),
        AfterItems::default(),
        Duration::from_secs(3600),
        notifier.subscribe(),
        shutdown.signal(),
    ));

    let item = app
        .create_item
        .execute(
            &alice,
            CreateItemInput::new(None, Title::parse("Export invoices as CSV").unwrap()),
        )
        .await
        .unwrap()
        .item
        .item
        .id;
    let search = SearchItems::new(store.clone(), Meaning::Off);
    let mut found = Vec::new();
    for _ in 0..250 {
        found = search
            .execute(&alice, "invoices", 10)
            .await
            .unwrap()
            .hits
            .into_iter()
            .map(|hit| hit.item)
            .collect();
        if !found.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(found, vec![item], "the write woke the indexer");

    shutdown.stop();
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("the indexer stops when told")
        .unwrap();
    store.close().await;
}
