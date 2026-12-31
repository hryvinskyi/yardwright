use std::fs;
use std::path::Path;

use time::macros::datetime;
use yw_client::private_file::Principal;
use yw_run::Step;

use super::*;
use crate::commands::run::sample::{asked_for_in_a_pull, clones, record};

/// The later run is of another project on the same machine, which has names of the same form.
#[test]
fn the_branch_of_a_run_is_another_ones_once_a_later_run_of_the_same_clone_has_its_name() {
    let stopped = || record(vec![Step::Stopped], true);
    let mut of_another_name = stopped();
    let mut being_made = of_another_name.place().unwrap().clone();
    being_made.branch = "alice/1-work-2".parse().unwrap();
    of_another_name.preparing_tree = Some(being_made);
    let mut in_its_pull = stopped();
    in_its_pull.beginning = Some(asked_for_in_a_pull());
    // It was cut off before it had a branch, and got one when it went on.
    let mut cut_off = stopped();
    cut_off.named_at = Some(datetime!(2026-01-02 03:07:05 UTC));
    for (case, clone, minute, other, is_passed_on) in [
        ("a later run", "widgets", Some(6), stopped(), true),
        ("an earlier run", "widgets", Some(4), stopped(), false),
        (
            "an earlier run that got its name later",
            "widgets",
            Some(4),
            cut_off,
            true,
        ),
        (
            "a run of nobody knows when",
            "widgets",
            None,
            stopped(),
            true,
        ),
        ("in another clone", "gadgets", Some(6), stopped(), false),
        (
            "on in its pull request",
            "widgets",
            Some(6),
            in_its_pull,
            false,
        ),
    ] {
        let state = tempfile::tempdir().unwrap();
        clones(state.path());
        let first = has(
            state.path(),
            "acme/r-000000000001",
            "widgets",
            Some(5),
            stopped(),
        );
        has(state.path(), "globex/r-000000000002", clone, minute, other);
        let names = BranchNames::of(&first.beside());
        let is_told = names.went_on_from(&first.read().ok().unwrap());
        assert_eq!(is_told, is_passed_on, "{case}");
    }
}

/// Writes down on the machine with the directory `state` the run at this `place` among its runs, which
/// worked in the `clone` and began in this `minute`, if it says when.
fn has(state: &Path, place: &str, clone: &str, minute: Option<u32>, record: Record) -> Journal {
    let (project, run) = place.split_once('/').unwrap();
    let written = serde_json::to_string(&record).unwrap();
    let written = written.replace(record.progress.run.key().as_str(), run);
    let mut record: Record = serde_json::from_str(&written).unwrap();
    record.checkout = state.join(clone);
    let runs = state.join("runs").join(project);
    let journal = Journal::of(&runs, &run.parse().unwrap(), Principal::from_env(&|_| None));
    journal.write(&record).unwrap();
    if let Some(minute) = minute {
        let begun = format!("2026-01-02T03:{minute:02}:05Z started for #1\n");
        fs::write(runs.join(run).join("activity"), begun).unwrap();
    }
    journal
}
