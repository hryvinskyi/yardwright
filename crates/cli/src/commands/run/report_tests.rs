use std::cell::{Cell, RefCell};
use std::path::Path;

use yw_run_local::{RunFile, Stage, StageMetric, StageResult};

use super::pictures::tests::{journal_in, showing, taken};
use super::*;
use crate::commands::run::journal::record::Policy;
use crate::commands::run::sample::record;

#[test]
fn a_run_whose_pictures_the_server_waits_for_is_given_longer_and_is_waited_for_as_much_longer() {
    let dir = tempfile::tempdir().unwrap();
    let journal = journal_in(dir.path());
    let story = showing(record(vec![], true), "before", "after");
    let seconds = |wanted: &[&str]| {
        journal.write_report(&taken(&story, wanted)).unwrap();
        let word = LastWord::USUAL.of(&journal);
        let waits = [settling(&journal), stopping(&journal)];
        (word.as_secs(), waits.map(|wait| wait.as_secs()))
    };
    assert_eq!(seconds(&[]), (10, [15, 40]));
    assert_eq!(seconds(&["after"]), (60, [65, 90]));
}

/// The journal in `dir` of a run whose clean-up came to `result`, by a run file with these `rows`.
pub(in crate::commands::run) fn at_its_clean_up(
    dir: &Path,
    rows: &str,
    result: StageResult,
) -> Journal {
    let checks = "[[run.checks]]\nname = 'tests'\ncommand = 'true'";
    let file = RunFile::parse(&format!("{checks}\n{rows}")).unwrap();
    let mut record = record(vec![], true);
    record.policy = Some(Policy {
        settings: file.settings,
        base_chosen: false,
        implementer: "worker".into(),
        reviewer: "reviewer".into(),
        isolations: Default::default(),
        extensions: Vec::new(),
    });
    let mut stage = StageMetric::started(Stage::Cleanup, 0, None);
    stage.result = result;
    record.stages.push(stage);
    let journal = journal_in(dir);
    journal.write(&record).unwrap();
    journal
}

#[test]
fn a_run_that_cleans_up_is_waited_for_until_its_commands_are_done() {
    let dir = tempfile::tempdir().unwrap();
    let waits = |rows: &str, result: StageResult| {
        stopping(&at_its_clean_up(dir.path(), rows, result)).as_secs()
    };
    let rows = "[[run.clean_up]]\nname = 'stack'\ncommand = 'true'";
    assert_eq!(waits(rows, StageResult::Running), 350);
    assert_eq!(waits(rows, StageResult::Passed), 40);
    assert_eq!(waits("", StageResult::Running), 40);
    let lent = "[[run.extensions]]\nmanifest = '/opt/places/extension.toml'\n\
        [[run.executors]]\nname = 'php'\nextension = 'example.places'";
    assert_eq!(waits(lent, StageResult::Running), 170);
}

#[test]
fn a_run_has_all_the_time_that_those_before_it_left() {
    let mut given = Vec::new();
    LastWord::PICTURES.one_by_one(vec!["slow", "next", "late"], |run, patience| {
        given.push((run, patience.pictures.as_secs()));
        patience.after(Duration::from_secs(40))
    });
    assert_eq!(given, [("slow", 60), ("next", 20)]);
}

#[tokio::test]
async fn a_run_that_turns_out_to_send_pictures_is_waited_for_until_it_is_let_go() {
    let dir = tempfile::tempdir().unwrap();
    let holder = journal_in(dir.path()).settle().unwrap();
    assert!(holder.is_some());
    let holder = RefCell::new(holder);
    let asked = Cell::new(0);
    let journal = journal_in(dir.path());
    // The first look finds no pictures wanted. By the second they are, and the holder is soon done.
    let held_for = || {
        asked.set(asked.get() + 1);
        if asked.get() == 1 {
            return Duration::ZERO;
        }
        holder.borrow_mut().take();
        Duration::from_secs(60)
    };
    let driving = in_turn(&journal, held_for, async |patience| {
        journal.drive_within(patience).await
    });
    assert!(driving.await.unwrap().is_some());
}
