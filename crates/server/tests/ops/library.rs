//! The server's library over a real store, as its background tasks use it.

use std::sync::Arc;

use time::macros::datetime;

use yw_app::fakes::FixedClock;
use yw_app::ports::{Meaning, TrackerOff, TrackerTokens};
use yw_app::use_cases::{InitProjectInput, NewMember, UseCases};
use yw_app::{Actor, Dependencies};
use yw_domain::handle::Handle;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::member::DisplayName;
use yw_domain::project::ProjectSlug;
use yw_domain::ref_scheme::RefSchemeRegistry;
use yw_search::StoredSimilarity;
use yw_server::adapters::{
    BlockingThreads, BroadcastNotifier, OsTokens, Sha256Hasher, TimeIds, TimerPacer,
};
use yw_server::joint_texts::YjsTexts;
use yw_server::notify::notify_parts;
use yw_store_sqlite::SqliteStore;

/// What the use cases need over `store`, with a clock that stands still and nothing outside.
pub fn dependencies(store: &Arc<SqliteStore>, notifier: &Arc<BroadcastNotifier>) -> Dependencies {
    let notify = notify_parts(None).unwrap();
    Dependencies {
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
        joint_texts: Arc::new(YjsTexts),
        trial_knowledge: false,
    }
}

/// A new project `widgets`, and alice, who is its admin.
pub async fn begun_project(app: &UseCases) -> Actor {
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
    let token = created.token.expose();
    app.authenticate.execute(token).await.unwrap()
}
