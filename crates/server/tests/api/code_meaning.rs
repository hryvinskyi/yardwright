//! Questions to published graphs whose words name nothing, answered by likeness too.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use axum::http::StatusCode;
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio::time::{sleep, timeout};

use yw_app::fakes::KeywordEmbedder;
use yw_app::ports::{EmbedError, Embedder, Meaning, ModelId, TextRole, Vector};
use yw_code_model::publication::Pointer;
use yw_code_team::DESCRIBE_BATCH;
use yw_domain::member::Role;
use yw_search::Indexer;
use yw_server::code_graphs::{CodeGraphs, GraphLimits};
use yw_server::indexing::{AfterItems, run_indexer};
use yw_server::knowledge::KnowledgeSearch;
use yw_server::stream::Shutdown;

use crate::knowledge_search::notes_model;
use crate::publisher::{Machine, Publisher};
use crate::support::{Person, World, assert_error, two_repositories};

/// A question of which one word stands in the name `tax_rate`, and one means what `total` does.
const QUESTION: &str = "/v1/code/api/explore?query=the%20rate%20of%20an%20amount";

const RATES: (&str, &str) = ("src/rates.rs", "fn tax_rate");

/// How long the tests wait for what comes at once.
const SOON: Duration = Duration::from_secs(10);

/// A model for which an amount is a total.
fn model() -> KeywordEmbedder {
    let id = ModelId::new("tiny-model", "1").unwrap();
    KeywordEmbedder::new(id, &[&["amount", "total"]])
}

/// A server that keeps graphs, with the admin of its project.
async fn keeping(meaning: Meaning) -> (World, Person) {
    let world = World::with_meaning(meaning).await;
    let world = world.keeping_graphs(GraphLimits::default());
    let alice = world.project("acme", "alice").await;
    world.settings(&alice, two_repositories()).await;
    (world, alice)
}

/// Publishes the graph of a machine on the default branch.
async fn publish(
    world: &World,
    who: &Person,
    machine: &Machine,
    replaces: Option<Pointer>,
) -> Pointer {
    let publisher = Publisher { world, who };
    publisher.publish(machine, replaces).await.pointer()
}

/// Gives the published definitions their vectors.
async fn describe(world: &World) {
    let CodeGraphs::On(graphs) = &world.graphs else {
        panic!("no graphs are kept");
    };
    let mut describing = graphs.describing().unwrap();
    assert!(describing.look().await.unwrap().is_empty());
    while describing.step().await.unwrap() {}
}

/// What the answer to [`QUESTION`] finds and how, and whether meaning was asked.
async fn found(world: &World, who: &Person) -> Value {
    let answer = world.get(who, QUESTION).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    let result = &answer.body["answer"]["result"];
    let roots = result["roots"].as_array().unwrap().iter();
    let roots = roots.map(|root| json!([root["address"]["qualified"], root["found_by"]]));
    let roots: Vec<Value> = roots.collect();
    if roots.len() > 1 {
        assert_eq!(result["links"], json!([]));
    }
    json!([result["meaning"], roots])
}

#[tokio::test]
async fn what_is_close_in_meaning_stands_beside_what_the_words_find_and_is_joined_to_nothing() {
    let (world, alice) = keeping(Meaning::On(Arc::new(model()))).await;
    publish(&world, &alice, &Machine::reads('a', &[RATES]), None).await;
    describe(&world).await;
    let told = found(&world, &alice).await;
    let both = json!([["tax_rate", "words"], ["total", "meaning"]]);
    assert_eq!(told, json!(["used", both]));
}

#[tokio::test]
async fn an_answer_of_a_server_without_a_model_says_that_meaning_is_off() {
    let (world, alice) = keeping(Meaning::Off).await;
    publish(&world, &alice, &Machine::reads('a', &[RATES]), None).await;
    let told = found(&world, &alice).await;
    assert_eq!(told, json!(["off", [["tax_rate", "words"]]]));
}

#[tokio::test]
async fn the_model_sees_a_definition_once_and_no_question_about_a_closed_repository() {
    let model = Arc::new(model());
    let (world, alice) = keeping(Meaning::On(model.clone())).await;
    let first = publish(&world, &alice, &Machine::reads('a', &[RATES]), None).await;
    describe(&world).await;
    let mut seen = model.embedded();
    seen.sort();
    let expected = [
        "function bill",
        "function checkout",
        "function tax rate",
        "function total",
    ];
    assert_eq!(seen, expected);

    let more = ("src/more.rs", "fn refund");
    let second = Machine::reads('b', &[RATES, more]);
    publish(&world, &alice, &second, Some(first)).await;
    describe(&world).await;
    assert_eq!(model.embedded()[expected.len()..], ["function refund"]);
    assert_eq!(found(&world, &alice).await[0], "used");

    let bob = world.member(&alice, "bob", Role::Member).await;
    let mut settings = two_repositories();
    settings["repos"][0]["code"] = json!({"readers": ["alice"]});
    world.settings(&alice, settings).await;
    let seen = model.embedded().len();
    let closed = world.get(&bob, QUESTION).await;
    assert_error(&closed, StatusCode::NOT_FOUND, "not_found");
    assert_eq!(model.embedded().len(), seen);
}

/// A model that is held at the first batch of definitions until it may go on.
struct Held {
    model: KeywordEmbedder,
    was_held: AtomicBool,
    is_held: Notify,
    may_go_on: Notify,
}

#[async_trait]
impl Embedder for Held {
    fn model(&self) -> ModelId {
        self.model.model()
    }

    async fn embed(&self, texts: &[String], role: TextRole) -> Result<Vec<Vector>, EmbedError> {
        let are_definitions = texts.iter().any(|text| is_definition(text));
        if are_definitions && !self.was_held.swap(true, Ordering::Relaxed) {
            self.is_held.notify_one();
            self.may_go_on.notified().await;
        }
        self.model.embed(texts, role).await
    }
}

fn is_definition(text: &str) -> bool {
    text.starts_with("function ")
}

#[tokio::test]
async fn an_item_that_comes_while_definitions_wait_goes_before_the_next_batch_of_them() {
    let held = Arc::new(Held {
        model: model(),
        was_held: AtomicBool::new(false),
        is_held: Notify::new(),
        may_go_on: Notify::new(),
    });
    let (world, alice) = keeping(Meaning::On(held.clone())).await;
    let steps = (0..DESCRIBE_BATCH).map(|number| format!("fn step{number}\n"));
    let steps: String = steps.collect();
    let machine = Machine::reads('a', &[("src/steps.rs", &steps)]);
    publish(&world, &alice, &machine, None).await;
    let CodeGraphs::On(graphs) = &world.graphs else {
        panic!("no graphs are kept");
    };
    let shutdown = Shutdown::new();
    let task = tokio::spawn(run_indexer(
        Arc::new(Indexer::new(world.store.clone(), world.meaning.clone())),
        AfterItems {
            definitions: graphs.describing(),
            ..AfterItems::default()
        },
        Duration::from_secs(3600),
        world.wakeups(),
        shutdown.signal(),
    ));

    world.item(&alice, None, "Export invoices").await;
    timeout(SOON, held.is_held.notified()).await.unwrap();
    world.item(&alice, None, "Refund the deposit").await;
    // The title of a new item is embedded at once, to look for similar ones. The index comes later.
    let so_far = held.model.embedded().len();
    held.may_go_on.notify_one();
    // The three functions of the usual files stand beside the steps.
    let all = DESCRIBE_BATCH + 3;
    let seen = async {
        loop {
            let seen = held.model.embedded();
            let definitions = seen.iter().filter(|text| is_definition(text));
            if definitions.count() == all {
                return seen;
            }
            sleep(Duration::from_millis(20)).await;
        }
    };
    let seen = timeout(SOON, seen).await.unwrap();
    let mut later = seen.iter().skip(so_far);
    let place = later.position(|text| text.contains("Refund"));
    assert_eq!(place, Some(DESCRIBE_BATCH));

    shutdown.stop();
    timeout(SOON, task).await.unwrap().unwrap();
}

#[tokio::test]
async fn notes_and_definitions_get_their_vectors_in_turn() {
    /// The first portions are small, so these are not done when the definitions have been looked through.
    const NOTES: usize = 40;
    let model = Arc::new(model());
    let (world, alice) = keeping(Meaning::On(model.clone())).await;
    let steps = (0..3 * DESCRIBE_BATCH).map(|number| format!("fn step{number}\n"));
    let steps: String = steps.collect();
    let machine = Machine::reads('a', &[("src/steps.rs", &steps)]);
    publish(&world, &alice, &machine, None).await;
    let describing = match &world.graphs {
        CodeGraphs::On(graphs) => graphs.describing(),
        CodeGraphs::Off | CodeGraphs::Unusable => panic!("no graphs are kept"),
    };
    let (world, search) = world.finding_notes(notes_model(model.clone()));
    let KnowledgeSearch::On(knowledge) = &search else {
        panic!("no notes are found");
    };
    let mut settings = two_repositories();
    settings["knowledge"] = json!({"enabled": true});
    world.settings(&alice, settings).await;
    for number in 0..NOTES {
        let path = format!("/v1/knowledge/document?path=Note{number}.md&key=note-{number}");
        let made = world.put_text(&alice, &path, "A note.").await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    }
    let shutdown = Shutdown::new();
    let task = tokio::spawn(run_indexer(
        Arc::new(Indexer::new(world.store.clone(), Meaning::Off)),
        AfterItems {
            notes: Some(knowledge.indexing()),
            links: Some(knowledge.link_checks()),
            definitions: describing,
        },
        Duration::from_millis(50),
        world.wakeups(),
        shutdown.signal(),
    ));
    let is_note = |text: &String| text.starts_with("Note");
    let all = async {
        loop {
            let seen = model.embedded();
            let notes = seen.iter().filter(|text| is_note(text)).count();
            let definitions = seen.iter().filter(|text| is_definition(text)).count();
            if notes == NOTES && definitions >= 3 * DESCRIBE_BATCH {
                return seen;
            }
            sleep(Duration::from_millis(20)).await;
        }
    };
    let seen = timeout(SOON, all).await.unwrap();
    let last_definition = seen.iter().rposition(|text| is_definition(text));
    let last_note = seen.iter().rposition(is_note);
    assert!(seen.iter().position(is_note) < last_definition);
    assert!(seen.iter().position(|text| is_definition(text)) < last_note);

    shutdown.stop();
    timeout(SOON, task).await.unwrap().unwrap();
}
