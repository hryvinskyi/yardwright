use std::collections::HashMap;
use std::fs;
use std::process::Command;

use serde_json::{Map, Value, json};
use tempfile::TempDir;

use yw_client::ClientOptions;
use yw_domain::run::machine_project::ProposalChoice;
use yw_domain::run::setup::SealedText;

use super::*;
use crate::context::Context;
use crate::output::Printer;

/// More of a project than an answer holds, with names that take most of the room.
fn too_much() -> Value {
    let names = (0..190).map(|number| format!("test:{number:03}{}", "x".repeat(300)));
    let scripts: Map<_, _> = names.map(|name| (name, json!("true"))).collect();
    json!({ "scripts": scripts })
}

/// A repository of its own with this `package.json`.
fn repository(package: &Value) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(&dir, &["init", "-q"]);
    fs::write(dir.path().join("package.json"), package.to_string()).unwrap();
    dir
}

fn git(dir: &TempDir, args: &[&str]) {
    let done = Command::new("git").args(args).current_dir(dir).status();
    assert!(done.unwrap().success(), "{args:?}");
}

fn setups_in(dir: &TempDir) -> Setups {
    let printer = Printer::new(false, false);
    let cwd = dir.path().to_owned();
    let ctx = Context::new(HashMap::new(), cwd, printer, ClientOptions::default());
    Setups::here(&ctx).unwrap()
}

#[test]
fn a_save_is_told_with_the_runs_that_begin_so_where_nothing_keeps_them_from_beginning() {
    let dir = repository(&json!({ "scripts": { "test": "node --test", "lint": "eslint ." } }));
    let origin = "https://example.com/acme/widgets.git";
    git(&dir, &["remote", "add", "origin", origin]);
    let setups = setups_in(&dir);
    let first = [
        ("test", ProposalChoice::Take),
        ("lint", ProposalChoice::Leave),
    ];
    let later = [("lint", ProposalChoice::Take)];
    let told = [("k-1", &first[..]), ("k-2", &later)].map(|(key, choices)| {
        let ProjectAnswer::Stands(standing) = setups.project(None).answer else {
            panic!("the project is not told");
        };
        let shown = &standing.found.proposals;
        let of = |script| shown.iter().find(|one| one.name == script).unwrap();
        let chosen = choices.iter();
        let draft = ProjectDraft {
            proposals: chosen
                .map(|(script, choice)| (of(*script).id.clone(), choice.clone()))
                .collect(),
            checks: Vec::new(),
        };
        let key = SendingKey::parse(key).unwrap();
        let (seen, none) = (&standing.digest, BTreeSet::new());
        let taken = setups.take_of_project(&key, seen, &draft, &none, None, OpenRuns::default);
        taken.news.unwrap()
    });
    let so = "Every run that starts from now on works so, from this terminal too.";
    assert_eq!(
        told,
        [
            format!(
                "The run settings of this checkout were made in the browser, of what the project proposes: checks. {so}"
            ),
            format!(
                "What runs execute here was changed from the browser, by what the project proposes: checks. {so}"
            ),
        ]
    );
}

#[test]
fn a_project_with_more_than_an_answer_holds_is_told_in_part_and_only_that_part_is_decided() {
    let dir = repository(&too_much());
    let setups = setups_in(&dir);

    let answer = setups.project(None).answer;
    let length = serde_json::to_vec(&answer).unwrap().len();
    // Under the seal it is in Base64.
    assert!(length.div_ceil(3) * 4 < SealedText::MAX_CHARS, "{length}");
    let ProjectAnswer::Stands(standing) = answer else {
        panic!("{answer:?}");
    };
    let shown = &standing.found.proposals;
    assert!(!shown.is_empty());
    assert_eq!(shown.len() + standing.found.not_read.proposals, 190);

    let first = shown.first().unwrap().id.clone();
    let mut proposals: BTreeMap<_, _> = shown
        .iter()
        .map(|one| (one.id.clone(), ProposalChoice::Leave))
        .collect();
    proposals.insert(first, ProposalChoice::Take);
    let draft = ProjectDraft {
        proposals,
        checks: Vec::new(),
    };
    let key = SendingKey::parse("k-1").unwrap();
    let none = BTreeSet::new();
    let taken = setups.take_of_project(
        &key,
        &standing.digest,
        &draft,
        &none,
        None,
        OpenRuns::default,
    );
    assert!(
        matches!(&taken.answer, ProjectAnswer::Stands(standing) if standing.made == [key]),
        "{:?}",
        taken.answer
    );
    let news = taken.news.unwrap();
    assert!(
        news.ends_with(
            "No run can begin until they name the branch that work begins from: base under [run]."
        ),
        "{news}"
    );
    let answers = fs::read_to_string(dir.path().join(".git/yw/init.toml")).unwrap();
    assert_eq!(answers.matches("[[answers]]").count(), shown.len());
}
