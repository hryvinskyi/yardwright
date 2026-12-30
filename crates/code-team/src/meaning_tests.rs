use std::sync::Arc;

use async_trait::async_trait;
use time::Duration;

use yw_app::ports::{EmbedError, Embedder, ModelId, TextRole, Vector};
use yw_code_engine::Scope;
use yw_code_model::answer::{Continuation, Exploration, FoundBy, Meaning};
use yw_code_model::gaps::StopReason;
use yw_code_model::names::Directory;
use yw_code_model::publication::SnapshotRef;

use crate::budget::Deadline;
use crate::continuing::Begun;
use crate::meaning::{Compares, Probe};
use crate::testing::graphs::Files;
use crate::testing::programs::path;
use crate::testing::{OPEN, Team, describe, model, repo};
use crate::{
    At, CodeError, Dependencies, DescribeDefinitions, ExploreAsk, ExploreTeam, MOST_BYTES,
    TeamAnswer,
};

const TOTALS: Files = &[
    ("src/bill.rs", "fn bill { src/total#add_sum }"),
    ("src/cart.rs", "fn checkout { src/total#add_sum }"),
    ("src/total.rs", "fn add_sum { 1 }\nfn total { 2 }"),
];

/// A model for which an amount is a total.
fn amounts(version: &str) -> Arc<dyn Embedder> {
    model(version, &["amount", "total"])
}

type Told = Result<TeamAnswer<Exploration>, CodeError>;

/// A question about `widgets`, each part of whose answer holds so many definitions.
fn asking(question: &str, limit: usize) -> ExploreAsk {
    ExploreAsk {
        repository: repo("widgets"),
        at: At::Default,
        question: question.to_owned(),
        across: None,
        depth: 2,
        limit,
        bytes: MOST_BYTES,
        more: None,
    }
}

/// A part of the answer to a question about `widgets`, of one definition.
async fn explore(
    team: &Team,
    deps: &Dependencies,
    question: &str,
    more: Option<&Continuation>,
) -> Told {
    let ask = ExploreAsk {
        more: more.cloned(),
        ..asking(question, 1)
    };
    ExploreTeam::new(deps).execute(&team.bob.actor, ask).await
}

/// The names of the roots, and how each was found.
fn roots(told: &TeamAnswer<Exploration>) -> Vec<(&str, FoundBy)> {
    let roots = told.answer.result.roots.iter();
    roots
        .map(|root| (root.address.qualified.as_str(), root.found_by))
        .collect()
}

#[tokio::test]
async fn what_the_caller_may_not_read_is_passed_over_before_anything_is_compared() {
    let team = Team::with(OPEN).await;
    let deps = team.with_model(amounts("1"));
    // As close as the open one, before it, and more than an answer tells.
    let closed = (0..10).map(|number| format!("fn total{number} {{ }}\n"));
    let closed: &str = closed.collect::<String>().leak();
    let files: Files = vec![
        ("inner/secret.rs", closed),
        ("src/total.rs", "fn total { 1 }\nfn rest { 2 }"),
    ]
    .leak();
    let snapshot = SnapshotRef {
        snapshot: team.put("widgets", "main", 'a', files),
        shelf: team.shelf("widgets"),
    };
    describe(DescribeDefinitions::of_at_most(&deps, 11).unwrap()).await;

    let nothing = Scope::default();
    let repository = &snapshot.shelf.repository;
    let source = Directory::of(path("src"));
    let part = nothing.clone().open_below(repository.clone(), source);
    let budget = Deadline::after(deps.clock.clone(), Duration::seconds(1));
    let probe = Probe::of(&deps, "the amount", Begun::Here).await;
    let found = |scope: &Scope| {
        let compares = Compares {
            vectors: &*deps.vectors,
            snapshot: &snapshot,
            scope,
            budget: &budget,
        };
        let likeness = compares.likeness(&[], &probe, Begun::Here).unwrap();
        let joined = likeness.joined.unwrap().into_iter();
        let files: Vec<u64> = joined.map(|(definition, _)| definition.file.0).collect();
        (files, likeness.state, likeness.left_out)
    };
    // That there is more is not told either.
    assert_eq!(found(&part), (vec![1], Meaning::Used, 0));
    let whole = nothing.open(repository.clone());
    assert_eq!(found(&whole), (vec![0; 10], Meaning::Used, 1));
}

#[tokio::test]
async fn a_sentence_with_a_name_of_several_definitions_is_answered_by_words_and_by_meaning() {
    let team = Team::with(OPEN).await;
    let deps = team.with_model(amounts("1"));
    let files: Files = &[
        ("src/bill.rs", "fn open { 1 }"),
        ("src/cart.rs", "fn open { 2 }"),
        ("src/total.rs", "fn total { 3 }"),
    ];
    team.put("widgets", "main", 'a', files);
    describe(DescribeDefinitions::new(&deps).unwrap()).await;
    let ask = asking("where do we open the amount", 9);
    let team_explore = ExploreTeam::new(&deps);
    let told = team_explore.execute(&team.bob.actor, ask).await.unwrap();
    let found = [
        ("open", FoundBy::Words),
        ("total", FoundBy::Meaning),
        ("open", FoundBy::Words),
    ];
    assert_eq!(roots(&told), found);
    assert_eq!(told.answer.result.meaning, Some(Meaning::Used));
}

#[tokio::test]
async fn an_answer_by_words_and_by_meaning_says_that_the_search_for_the_words_was_cut() {
    let team = Team::with(OPEN).await;
    let deps = team.with_model(amounts("1"));
    let checks = |file: u32| -> (&str, &str) {
        let one = |number: u32| format!("test fn rounded_{file}_{number} {{ 1 }}\n");
        let text: String = (0..1001).map(one).collect();
        (format!("src/checks{file}.rs").leak(), text.leak())
    };
    let mut files: Vec<(&str, &str)> = (0..4).map(checks).collect();
    files.push(("src/total.rs", "fn total { 1 }"));
    team.put("widgets", "main", 'a', files.leak());
    describe(DescribeDefinitions::new(&deps).unwrap()).await;
    let ask = asking("where is an amount rounded", 20);
    let team_explore = ExploreTeam::new(&deps);
    let told = team_explore.execute(&team.bob.actor, ask).await.unwrap();
    let told = (told.answer.result.meaning, told.answer.stopped());
    assert_eq!(told, (Some(Meaning::Used), Some(StopReason::Nodes)));
}

#[tokio::test]
async fn the_next_part_uses_meaning_when_the_first_did_and_is_refused_when_it_cannot() {
    let team = Team::with(OPEN).await;
    let deps = team.with_model(amounts("1"));
    let files: Files = &[
        ("src/bill.rs", "fn bill { src/total#total }"),
        ("src/cart.rs", "fn checkout { src/total#total }"),
        ("src/total.rs", "fn total { 1 }"),
    ];
    let snapshot = team.put("widgets", "main", 'a', files);
    describe(DescribeDefinitions::new(&deps).unwrap()).await;
    let first = explore(&team, &deps, "the amount", None).await.unwrap();
    assert_eq!(first.answer.result.roots[0].address.qualified, "total");
    let more = first.answer.more.as_ref();
    assert!(more.is_some());

    let second = explore(&team, &deps, "the amount", more).await.unwrap();
    assert_eq!(second.answer.result.meaning, Some(Meaning::Used));
    assert!(!second.answer.result.links.is_empty());
    let refused = explore(&team, &team.deps, "the amount", more).await;
    assert_eq!(refused.unwrap_err().code(), "view_expired");
    // The question can be asked again as it is when the model only takes long.
    let slow = team.with_model(Arc::new(Troubled::IsSlow));
    let refused = explore(&team, &slow, "the amount", more).await;
    assert_eq!(refused.unwrap_err().code(), "question_stopped");
    team.archive.drop_vectors(snapshot);
    let refused = explore(&team, &deps, "the amount", more).await;
    assert_eq!(refused.unwrap_err().code(), "view_expired");
    // Another model may find others close, also when it finds the same ones here.
    let newer = team.with_model(amounts("2"));
    describe(DescribeDefinitions::new(&newer).unwrap()).await;
    let refused = explore(&team, &newer, "the amount", more).await;
    assert_eq!(refused.unwrap_err().code(), "view_expired");
}

#[tokio::test]
async fn an_answer_that_began_without_meaning_goes_on_without_it() {
    let team = Team::with(OPEN).await;
    let deps = team.with_model(amounts("1"));
    team.put("widgets", "main", 'a', TOTALS);
    let question = "the amount of a sum";
    let first = explore(&team, &deps, question, None).await.unwrap();
    let by_words = [("add_sum", FoundBy::Words)];
    assert_eq!(roots(&first), by_words);
    assert_eq!(first.answer.result.meaning, Some(Meaning::NotReady));
    let more = first.answer.more.as_ref();
    assert!(more.is_some());

    describe(DescribeDefinitions::new(&deps).unwrap()).await;
    let second = explore(&team, &deps, question, more).await.unwrap();
    assert_eq!(second.answer.result.meaning, Some(Meaning::NotReady));
    assert!(!second.answer.result.links.is_empty());
    // Asked anew, the question leads to what is close too.
    let anew = explore(&team, &deps, question, None).await.unwrap();
    assert_eq!(anew.answer.result.meaning, Some(Meaning::Used));
}

/// A model that is of no use for a question.
enum Troubled {
    Fails,
    IsSlow,
}

#[async_trait]
impl Embedder for Troubled {
    fn model(&self) -> ModelId {
        amounts("1").model()
    }

    async fn embed(&self, _: &[String], _: TextRole) -> Result<Vec<Vector>, EmbedError> {
        match self {
            Self::Fails => Err(EmbedError::Failed("no memory".into())),
            Self::IsSlow => std::future::pending().await,
        }
    }
}

#[tokio::test]
async fn a_model_that_fails_or_is_slow_leaves_the_answer_to_the_words() {
    let team = Team::with(OPEN).await;
    team.put("widgets", "main", 'a', TOTALS);
    let deps = team.with_model(amounts("1"));
    describe(DescribeDefinitions::new(&deps).unwrap()).await;
    for troubled in [Troubled::Fails, Troubled::IsSlow] {
        let deps = team.with_model(Arc::new(troubled));
        let question = "the amount of a sum";
        let told = explore(&team, &deps, question, None).await.unwrap();
        assert_eq!(roots(&told), [("add_sum", FoundBy::Words)]);
        assert_eq!(told.answer.result.meaning, Some(Meaning::NotReady));
    }
}
