//! The search indexer as the server runs it: a background task over the real store, woken by the
//! writes members make, that stops when told to.

use std::sync::Arc;
use std::time::Duration;

use time::macros::datetime;

use yw_app::Dependencies;
use yw_app::fakes::FixedClock;
use yw_app::ports::{Meaning, TrackerOff, TrackerTokens};
use yw_app::use_cases::{CreateItemInput, InitProjectInput, NewMember, UseCases};
use yw_domain::handle::Handle;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::item::Title;
use yw_domain::member::DisplayName;
use yw_domain::project::ProjectSlug;
use yw_domain::ref_scheme::RefSchemeRegistry;
use yw_search::{Indexer, SearchItems, StoredSimilarity};
use yw_server::adapters::{
    BlockingThreads, BroadcastNotifier, OsTokens, Sha256Hasher, TimeIds, TimerPacer,
};
use yw_server::indexing::run_indexer;
use yw_server::notify::notify_parts;
use yw_server::stream::Shutdown;
use yw_store_sqlite::SqliteStore;

use crate::support::Place;

#[tokio::test]
async fn a_write_wakes_the_indexer_long_before_its_schedule_and_it_stops_when_told() {
    let place = Place::new();
    let store = Arc::new(SqliteStore::open(&place.database()).await.unwrap());
    let notifier = Arc::new(BroadcastNotifier::new(8));
    let notify = notify_parts(None).unwrap();
    let deps = Dependencies {
        similarity: Arc::new(StoredSimilarity::new(store.clone(), Meaning::Off)),
        store: store.clone(),
        erasing: store.clone(),
        clock: Arc::new(FixedClock::new(datetime!(2026-03-02 09:00 UTC))),
        ids: Arc::new(TimeIds::default()),
        tokens: Arc::new(OsTokens),
        hasher: Arc::new(Sha256Hasher),
        notifier: notifier.clone(),
        hot_rules: Arc::new(HotRuleRegistry::standard()),
        ref_schemes: Arc::new(RefSchemeRegistry::standard()),
        channels: notify.channels,
        link_inbox: notify.link_inbox,
        mailer: None,
        mail_sign_in: true,
        public_url: notify.public_url,
        tracker_tokens: TrackerTokens::Off(TrackerOff::NoKey),
        tracker: None,
        board_catalog: None,
        tracker_ingest: None,
        tracker_forge: None,
        review_reader: None,
        pacer: Arc::new(TimerPacer),
        files_limit: 0,
        offload: Arc::new(BlockingThreads),
        packing: store.clone(),
        trial_knowledge: false,
    };
    let app = UseCases::new(&deps);
    let created = app
        .init_project
        .execute(InitProjectInput {
            slug: ProjectSlug::parse("widgets").unwrap(),
            admin: NewMember {
                handle: Handle::parse("alice").unwrap(),
                display_name: DisplayName::parse("Alice").unwrap(),
                external_login: None,
            },
        })
        .await
        .unwrap();
    let alice = app
        .authenticate
        .execute(created.token.expose())
        .await
        .unwrap();
    let shutdown = Shutdown::new();
    let task = tokio::spawn(run_indexer(
        Arc::new(Indexer::new(store.clone(), Meaning::Off)),
        None,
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
