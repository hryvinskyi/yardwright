//! Notes found through the router while the indexer runs as in a server.

use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use rusqlite::Connection;
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

use yw_app::fakes::KeywordEmbedder;
use yw_app::ports::{Embedder, Meaning, ModelId};
use yw_domain::member::Role;
use yw_knowledge::Cosines;
use yw_search::Indexer;
use yw_server::http::HttpOptions;
use yw_server::indexing::{AfterItems, run_indexer};
use yw_server::knowledge::{KnowledgeSearch, NotesModel};
use yw_server::stream::Shutdown;

use crate::support::{Person, World, assert_error};

const SEARCH: &str = "/v1/knowledge/search";
const RELATED: &str = "/v1/knowledge/document/related";

/// How long the tests wait for what comes at once.
const SOON: Duration = Duration::from_secs(10);

/// alice (admin) in a project whose notes are found. By the model an invoice is a `рахунок`.
struct Base {
    world: World,
    alice: Person,
    shutdown: Shutdown,
    indexer: JoinHandle<()>,
}

impl Base {
    async fn new() -> Self {
        let id = ModelId::new("tiny-model", "1").unwrap();
        let embedder = KeywordEmbedder::new(id, &[&["invoice", "рахунок"]]);
        let model = notes_model(Arc::new(embedder));
        let (world, search) = World::new().await.finding_notes(model);
        let KnowledgeSearch::On(knowledge) = &search else {
            panic!("no notes are found");
        };
        let shutdown = Shutdown::new();
        let indexer = tokio::spawn(run_indexer(
            Arc::new(Indexer::new(world.store.clone(), Meaning::Off)),
            AfterItems {
                notes: Some(knowledge.indexing()),
                ..AfterItems::default()
            },
            Duration::from_secs(3600),
            world.wakeups(),
            shutdown.signal(),
        ));
        let alice = world.project("acme", "alice").await;
        world.settings(&alice, switched_on()).await;
        Self {
            world,
            alice,
            shutdown,
            indexer,
        }
    }

    async fn put(&self, path: &str, content: &str) {
        let key = path.to_lowercase().replace(['/', '.'], "-");
        let path = format!("/v1/knowledge/document?path={path}&key={key}");
        let made = self.world.put_text(&self.alice, &path, content).await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    }

    /// What is answered once the index has every note, with its vectors.
    async fn read(&self, path: &str) -> Value {
        let indexed = async {
            loop {
                let whole = format!("{SEARCH}?q=whole");
                let answer = self.world.get(&self.alice, &whole).await;
                assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
                let coverage = &answer.body["coverage"];
                if coverage["notes_to_come"] == 0 && coverage["sections_without_meaning"] == 0 {
                    return;
                }
                sleep(Duration::from_millis(20)).await;
            }
        };
        timeout(SOON, indexed).await.unwrap();
        let answer = self.world.get(&self.alice, path).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        answer.body
    }
}

/// The model as one that finds notes.
pub fn notes_model(embedder: Arc<dyn Embedder>) -> Arc<NotesModel> {
    let cosines = Cosines {
        answers: 0.5,
        close: 0.5,
    };
    Arc::new(NotesModel::loaded(embedder, cosines))
}

fn switched_on() -> Value {
    json!({"knowledge": {
        "enabled": true,
        "roles": [{"folder": "Decisions", "role": "decision"}],
    }})
}

fn paths(answer: &Value) -> Vec<&str> {
    let notes = answer["notes"].as_array().unwrap().iter();
    notes
        .map(|note| note["document"]["path"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn a_note_is_found_soon_after_it_was_written_by_its_words_and_by_what_it_means() {
    let base = Base::new().await;
    let text = "# Export\n\n## As a table\n\nEach invoice is a row.\n";
    base.put("Billing/Exports.md", text).await;
    base.put("Decisions/Rows.md", "A row has a number.\n").await;

    let found = base.read(&format!("{SEARCH}?q=invoice")).await;
    let note = &found["notes"][0];
    assert_eq!(note["document"]["path"], "Billing/Exports.md");
    assert_eq!(note["role"], "living");
    assert_eq!(note["superseded"], false);
    assert_eq!(note["headings"], json!(["Export", "As a table"]));
    assert_eq!(note["excerpt"], "Each invoice is a row.");
    assert_eq!(note["by"], json!(["words", "meaning"]));
    assert_eq!(found["coverage"]["meaning"], "used");

    let found = base
        .read(&format!(
            "{SEARCH}?q=%D1%80%D0%B0%D1%85%D1%83%D0%BD%D0%BE%D0%BA"
        ))
        .await;
    assert_eq!(paths(&found), ["Billing/Exports.md"]);
    assert_eq!(found["notes"][0]["by"], json!(["meaning"]));

    // Two ways to ask, and then less of what they find.
    for (narrowed, expected) in [
        ("", vec!["Decisions/Rows.md", "Billing/Exports.md"]),
        ("&limit=1", vec!["Decisions/Rows.md"]),
        ("&role=decision", vec!["Decisions/Rows.md"]),
        ("&folder=Billing", vec!["Billing/Exports.md"]),
    ] {
        let path = format!("{SEARCH}?q=number%0Arow{narrowed}");
        assert_eq!(paths(&base.read(&path).await), expected, "{narrowed}");
    }

    base.shutdown.stop();
    timeout(SOON, base.indexer).await.unwrap().unwrap();
}

#[tokio::test]
async fn what_is_around_a_note_is_told_with_the_reasons() {
    let base = Base::new().await;
    base.put("One.md", "See [[Two]].\n").await;
    base.put("Two.md", "An invoice.\n").await;
    base.put("Three.md", "Another invoice, as in [[Two]].\n")
        .await;
    let around = base.read(&format!("{RELATED}?path=Two.md")).await;
    assert_eq!(around["document"]["path"], "Two.md");
    assert_eq!(around["more"], false);
    assert_eq!(around["coverage"]["notes_to_come"], 0);
    let related = around["related"].as_array().unwrap();
    let told = |path: &str| {
        let mut all = related.iter();
        let one = all.find(|one| one["document"]["path"] == path);
        one.map(|one| one["why"].clone()).unwrap_or_default()
    };
    assert!(
        told("One.md")
            .as_array()
            .unwrap()
            .contains(&json!("links_here"))
    );
    assert_eq!(told("Three.md"), json!(["links_here", "close"]));
    let around = base.read(&format!("{RELATED}?path=One.md")).await;
    let why = around["related"][0]["why"].as_array().unwrap();
    assert!(why.contains(&json!("linked_from_here")), "{why:?}");
}

#[tokio::test]
async fn a_search_says_what_is_wrong_with_it_and_answers_the_people_of_the_project_alone() {
    let base = Base::new().await;
    base.put("One.md", "An invoice.\n").await;
    base.read(SEARCH_ALL).await;
    let nine = ["a"; 9].join("%0A");
    for (query, field) in [
        (String::new(), "q"),
        ("?q=".to_owned(), "q"),
        (format!("?q={nine}"), "q"),
        ("?q=a&role=law".to_owned(), "role"),
        ("?q=a&folder=..".to_owned(), "folder"),
        ("?q=a&limit=0".to_owned(), "limit"),
        ("?q=a&limit=51".to_owned(), "limit"),
    ] {
        let path = format!("{SEARCH}{query}");
        let refused = base.world.get(&base.alice, &path).await;
        assert_error(
            &refused,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
        );
        assert_eq!(refused.body["error"]["details"]["field"], field);
    }

    let importer = base.world.member(&base.alice, "sync", Role::Importer).await;
    let erin = base.world.project("globex", "erin").await;
    base.world.settings(&erin, switched_on()).await;
    let around = format!("{RELATED}?path=One.md");
    for path in [SEARCH_ALL, &around] {
        let refused = base.world.get(&importer, path).await;
        assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");
    }
    let elsewhere = base.world.get(&erin, SEARCH_ALL).await;
    assert_eq!(elsewhere.body["notes"], json!([]));
    let elsewhere = base.world.get(&erin, &around).await;
    assert_error(&elsewhere, StatusCode::NOT_FOUND, "not_found");
}

const SEARCH_ALL: &str = "/v1/knowledge/search?q=invoice";

#[tokio::test]
async fn a_server_without_the_search_says_so_to_a_project_that_keeps_notes() {
    let world = World::with_options(HttpOptions {
        trial_knowledge: true,
        ..HttpOptions::default()
    })
    .await;
    let alice = world.project("acme", "alice").await;
    for path in [SEARCH_ALL, "/v1/knowledge/document/related?path=One.md"] {
        world.settings(&alice, json!({})).await;
        let off = world.get(&alice, path).await;
        assert_error(&off, StatusCode::CONFLICT, "knowledge_off");
        world.settings(&alice, switched_on()).await;
        let unavailable = world.get(&alice, path).await;
        assert_error(
            &unavailable,
            StatusCode::SERVICE_UNAVAILABLE,
            "knowledge_search_unavailable",
        );
    }
}

#[tokio::test]
async fn a_note_whose_text_is_damaged_keeps_no_other_from_being_found() {
    let base = Base::new().await;
    base.put("Damaged.md", "An invoice. [[Whole]]").await;
    base.put("Linking.md", "An invoice. [[Whole]]").await;
    base.put("Whole.md", "An invoice.").await;
    base.read(&format!("{SEARCH}?q=invoice")).await;
    let db = Connection::open(base.world.path("yw.db")).unwrap();
    let damage = "UPDATE document_texts SET plain = 'another text' WHERE plain IS NOT NULL
        AND document_id = (SELECT id FROM documents WHERE path = 'Damaged.md')";
    assert_eq!(db.execute(damage, []).unwrap(), 1);

    let found = base.read(&format!("{SEARCH}?q=invoice")).await;
    let mut found = paths(&found);
    found.sort_unstable();
    assert_eq!(found, ["Linking.md", "Whole.md"]);
    let around = base.read(&format!("{RELATED}?path=Whole.md")).await;
    let related = around["related"].as_array().unwrap();
    let linking = related.iter().filter(|one| one["why"][0] == "links_here");
    let linking: Vec<&Value> = linking.map(|one| &one["document"]["path"]).collect();
    assert_eq!(linking, ["Linking.md"]);
    assert_eq!(around["more"], true);
    let damaged = base.read(&format!("{RELATED}?path=Damaged.md")).await;
    assert_eq!(damaged["more"], true);
}
