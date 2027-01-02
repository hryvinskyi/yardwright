//! The project's commands that clean up after a tree, run for real.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tempfile::TempDir;

use yw_run::RunKey;
use yw_run::output::OutputStage;
use yw_run_local::{CheckCommand, Checker, Environment, Owner, Place, StageRecords};

/// What is told of the commands that did not clean up after `tree` within `time`.
fn told(tree: &Path, time: Duration, commands: [(&str, &str); 2]) -> Vec<String> {
    let records = TempDir::new().unwrap();
    let kept = "cleaning".to_owned();
    let kept = StageRecords::make(records.path(), kept, OutputStage::Preparing, 1).unwrap();
    let own = |name: &str| std::env::var_os(name);
    let environment = Environment::new(&own, &[]);
    let run = RunKey::parse("r-1").unwrap();
    let place = Place {
        owner: Owner::run(&run),
        tree,
        records: &kept,
    };
    let commands = commands.map(|(name, command)| CheckCommand {
        name: name.to_owned(),
        command: command.to_owned(),
        on: None,
    });
    Checker::new(environment, Duration::from_millis(300), Arc::default())
        .clean_up(&commands, place, time)
        .iter()
        .map(ToString::to_string)
        .collect()
}

/// The status says elsewhere that a command is worth another try, for which nobody waits here.
#[test]
fn a_command_that_fails_is_named_and_the_one_after_it_runs() {
    let tree = TempDir::new().unwrap();
    let commands = [("stack", "exit 75"), ("cache", "touch cleaned")];
    let told = told(tree.path(), Duration::from_secs(60), commands);
    assert_eq!(
        told,
        ["the clean-up command 'stack' failed (exit status: 75)"]
    );
    assert!(tree.path().join("cleaned").exists());
}

#[test]
fn the_commands_share_one_time_and_are_told_of_when_it_is_over() {
    let tree = TempDir::new().unwrap();
    let commands = [
        ("stack", "touch begun; sleep 600"),
        ("cache", "touch cleaned"),
    ];
    let told = told(tree.path(), Duration::from_secs(2), commands);
    let late = |name| {
        format!("the clean-up command '{name}' was not done when the time for cleaning up was over")
    };
    assert_eq!(told, [late("stack"), late("cache")]);
    let is_there = ["begun", "cleaned"].map(|file| tree.path().join(file).exists());
    assert_eq!(is_there, [true, false]);
}
