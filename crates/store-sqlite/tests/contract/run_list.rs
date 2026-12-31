//! The contract of what members keep of their runs, and of the runs as the list of them reads them.

use super::runs::{key, over, save};
use super::*;

use yw_domain::run::listing::{NamedItem, RunBrief, RunLine};
use yw_domain::run::marks::{RunMarks, RunName, RunNote, SessionNames};
use yw_domain::run::turn::{RunStands, RunTurn};
use yw_domain::run::{KeptRun, RunKey};

contract!(
    what_a_member_keeps_of_a_run_is_replaced_whole_and_outlives_the_reports_of_the_run,
    a_members_notes_and_the_names_of_their_sessions_go_and_nothing_else_of_what_is_kept,
    marks_of_a_run_the_project_does_not_have_fail_the_commit,
    the_runs_of_a_member_or_of_everybody_are_listed_with_what_is_kept_of_them_but_the_notes,
    the_items_of_listed_runs_are_named_in_the_order_of_the_run,
    the_runs_shown_tell_where_they_stand,
);

/// Marks with every field set.
fn marks(name: &str) -> RunMarks {
    RunMarks {
        name: Some(RunName::parse(name).unwrap()),
        session_names: serde_json::from_str(r#"{"1":"The rounding","2":"The fee"}"#).unwrap(),
        note: Some(RunNote::parse("Ask about the fee.\nThen merge.").unwrap()),
        pinned: true,
        archived_seq: Some(5),
        seen_seq: 3,
    }
}

async fn mark(store: &Arc<dyn Store>, run: &str, marks: &RunMarks) {
    let mut tx = store.begin().await.unwrap();
    tx.save_run_marks(A, &key(run), marks).await.unwrap();
    tx.commit().await.unwrap();
}

/// What is kept of these runs.
async fn kept_of(
    store: &Arc<dyn Store>,
    project: ProjectId,
    runs: &[&str],
) -> BTreeMap<RunKey, RunMarks> {
    let runs = runs.iter().map(|run| key(run)).collect();
    let mut tx = store.read().await.unwrap();
    tx.run_marks(project, &runs).await.unwrap()
}

fn of_bob(run: KeptRun) -> KeptRun {
    KeptRun { member: BOB, ..run }
}

async fn what_a_member_keeps_of_a_run_is_replaced_whole_and_outlives_the_reports_of_the_run(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let run = over("r-1", &[FIRST], 10);
    for run in [&run, &over("r-2", &[FIRST], 10)] {
        save(&store, A, run).await;
    }
    assert_eq!(kept_of(&store, A, &["r-1", "r-2"]).await, BTreeMap::new());
    mark(&store, "r-1", &marks("The first try")).await;
    save(&store, A, &run).await;
    let whole = BTreeMap::from([(key("r-1"), marks("The first try"))]);
    assert_eq!(kept_of(&store, A, &["r-1", "r-2"]).await, whole);
    assert_eq!(kept_of(&store, A, &["r-2"]).await, BTreeMap::new());
    assert_eq!(kept_of(&store, B, &["r-1"]).await, BTreeMap::new());
    mark(&store, "r-1", &RunMarks::default()).await;
    let bare = BTreeMap::from([(key("r-1"), RunMarks::default())]);
    assert_eq!(kept_of(&store, A, &["r-1"]).await, bare);
}

async fn a_members_notes_and_the_names_of_their_sessions_go_and_nothing_else_of_what_is_kept(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    save(&store, A, &over("r-1", &[FIRST], 10)).await;
    save(&store, A, &of_bob(over("r-2", &[FIRST], 10))).await;
    save(&store, A, &over("r-3", &[FIRST], 10)).await;
    mark(&store, "r-1", &marks("Alice's")).await;
    mark(&store, "r-2", &marks("Bob's")).await;
    let no_note = RunMarks {
        note: None,
        ..marks("Alice's without a note")
    };
    mark(&store, "r-3", &no_note).await;
    let mut tx = store.begin().await.unwrap();
    tx.delete_run_notes_of(A, ALICE).await.unwrap();
    tx.commit().await.unwrap();
    let without = |name| RunMarks {
        note: None,
        session_names: SessionNames::default(),
        ..marks(name)
    };
    let left = BTreeMap::from([
        (key("r-1"), without("Alice's")),
        (key("r-2"), marks("Bob's")),
        (key("r-3"), without("Alice's without a note")),
    ]);
    assert_eq!(kept_of(&store, A, &["r-1", "r-2", "r-3"]).await, left);
}

async fn marks_of_a_run_the_project_does_not_have_fail_the_commit(store: Arc<dyn Store>) {
    seed(&store).await;
    save(&store, A, &over("r-1", &[FIRST], 10)).await;
    let mut tx = store.begin().await.unwrap();
    tx.save_run_marks(B, &key("r-1"), &marks("Dave's"))
        .await
        .unwrap();
    assert!(tx.commit().await.is_err());
}

async fn the_runs_of_a_member_or_of_everybody_are_listed_with_what_is_kept_of_them_but_the_notes(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let alices = over("r-1", &[FIRST], 10);
    let mut bobs = of_bob(over("r-2", &[FIRST], 20));
    bobs.turned_seq = 7;
    for run in [&alices, &bobs] {
        save(&store, A, run).await;
    }
    mark(&store, "r-1", &marks("The first try")).await;
    let line = |run: &KeptRun, seq, marks| RunLine {
        run: run.run.clone(),
        member: run.member,
        turn: RunTurn {
            stands: RunStands::Over,
            seq,
        },
        started_at: run.started_at,
        reported_at: run.reported_at,
        machine: run.report.machine.clone(),
        marks,
        items: Vec::new(),
    };
    let without_the_note = RunMarks {
        note: None,
        ..marks("The first try")
    };
    let alices = line(&alices, 5, without_the_note);
    let bobs = line(&bobs, 7, RunMarks::default());
    let mut tx = store.read().await.unwrap();
    for (project, member, expected) in [
        (A, Some(ALICE), vec![alices.clone()]),
        (A, Some(BOB), vec![bobs.clone()]),
        (A, None, vec![alices, bobs]),
        (B, None, vec![]),
    ] {
        let mut lines = tx.run_lines(project, member).await.unwrap();
        lines.sort_by(|a, b| a.run.cmp(&b.run));
        assert_eq!(lines, expected, "{project:?} {member:?}");
    }
}

/// An item of the seed, as the list names it.
fn named(id: ItemId, reference: Option<&str>) -> NamedItem {
    NamedItem {
        id,
        title: "Fix the invoice totals".to_owned(),
        reference: reference.map(|text| ExternalRef::parse(text).unwrap()),
    }
}

async fn the_items_of_listed_runs_are_named_in_the_order_of_the_run(store: Arc<dyn Store>) {
    seed(&store).await;
    save(&store, A, &over("r-1", &[SECOND, FIRST], 10)).await;
    save(&store, A, &of_bob(over("r-2", &[THIRD], 10))).await;
    let alices = (
        key("r-1"),
        vec![named(SECOND, None), named(FIRST, Some("gh:acme/widgets#1"))],
    );
    let bobs = (key("r-2"), vec![named(THIRD, Some("gh:acme/widgets#3"))]);
    let mut tx = store.read().await.unwrap();
    let of_alice = tx.items_of_run_lines(A, Some(ALICE)).await.unwrap();
    assert_eq!(of_alice, BTreeMap::from([alices.clone()]));
    let of_all = tx.items_of_run_lines(A, None).await.unwrap();
    assert_eq!(of_all, BTreeMap::from([alices, bobs]));
    assert!(tx.items_of_run_lines(B, None).await.unwrap().is_empty());
}

async fn the_runs_shown_tell_where_they_stand(store: Arc<dyn Store>) {
    seed(&store).await;
    let run = over("r-1", &[SECOND, FIRST], 10);
    save(&store, A, &run).await;
    save(&store, A, &over("r-2", &[FIRST], 10)).await;
    let brief = RunBrief {
        standing: run.report.standing,
        pipeline: run.report.pipeline,
        items: vec![named(SECOND, None), named(FIRST, Some("gh:acme/widgets#1"))],
    };
    let mut tx = store.read().await.unwrap();
    let asked = BTreeSet::from([key("r-1"), key("r-nobodys")]);
    let briefs = tx.run_briefs(A, &asked).await.unwrap();
    assert_eq!(briefs, BTreeMap::from([(key("r-1"), brief)]));
    assert!(tx.run_briefs(B, &asked).await.unwrap().is_empty());
}
