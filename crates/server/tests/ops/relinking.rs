//! The rewriting of links as the server runs it: a background task over the real store, woken by the move of a
//! document, that stops when told to.

use std::sync::Arc;
use std::time::Duration;

use yw_app::records::DocumentAt;
use yw_app::use_cases::{MoveDocumentInput, UseCases, WriteDocumentInput};
use yw_domain::document::DocumentPath;
use yw_domain::item::SendingKey;
use yw_domain::settings::SettingsDocument;
use yw_server::adapters::BroadcastNotifier;
use yw_server::relinking::run_relinking;
use yw_server::stream::Shutdown;
use yw_store_sqlite::SqliteStore;

use crate::library::{begun_project, dependencies};
use crate::support::Place;

#[tokio::test]
async fn a_move_has_the_links_rewritten_long_before_the_schedule_and_the_task_stops_when_told() {
    let place = Place::new();
    let store = Arc::new(SqliteStore::open(&place.database()).await.unwrap());
    let notifier = Arc::new(BroadcastNotifier::new(8));
    let mut deps = dependencies(&store, &notifier);
    deps.trial_knowledge = true;
    let app = Arc::new(UseCases::new(&deps));
    let alice = begun_project(&app).await;
    let on: SettingsDocument = serde_json::from_str(r#"{"knowledge":{"enabled":true}}"#).unwrap();
    app.apply_settings.execute(&alice, on).await.unwrap();
    let path = |text: &str| DocumentPath::parse(text).unwrap();
    let write = async |name: &str, key: &str, text: &str| {
        let input = WriteDocumentInput {
            document: DocumentAt::Path(path(name)),
            from: None,
            key: SendingKey::parse(key).unwrap(),
            accepts_loss: false,
            run: None,
        };
        let written = app.write_document.execute(&alice, input, text.into());
        written.await.unwrap()
    };
    let fees = write("Fees.md", "fees", "One\n").await;
    let index = write("Index.md", "index", "[[Fees]]\n").await.document.id;
    let shutdown = Shutdown::new();
    let task = tokio::spawn(run_relinking(
        app.clone(),
        Duration::from_secs(3600),
        notifier.subscribe(),
        shutdown.signal(),
    ));

    let input = MoveDocumentInput {
        document: DocumentAt::Id(fees.document.id),
        to: path("Money/Charges.md"),
        from: fees.version,
        run: None,
    };
    app.move_document.execute(&alice, input).await.unwrap();

    let mut text = None;
    for _ in 0..250 {
        let mut tx = deps.store.read().await.unwrap();
        let head = tx.document(alice.project, index).await.unwrap().unwrap();
        text = tx.version_text(alice.project, head.head).await.unwrap();
        drop(tx);
        if text.as_deref() != Some("[[Fees]]\n") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(text.as_deref(), Some("[[Charges]]\n"));

    shutdown.stop();
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("the task stops when told")
        .unwrap();
    store.close().await;
}
