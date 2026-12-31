use std::collections::HashMap;
use std::fs;
use std::process::Command;

use serde_json::{Map, Value, json};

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

#[test]
fn a_project_with_more_than_an_answer_holds_is_told_in_part_and_only_that_part_is_decided() {
    let dir = tempfile::tempdir().unwrap();
    let mut git = Command::new("git");
    let made = git.args(["init", "-q"]).arg(dir.path()).status();
    assert!(made.unwrap().success());
    fs::write(dir.path().join("package.json"), too_much().to_string()).unwrap();
    let printer = Printer::new(false, false);
    let cwd = dir.path().to_owned();
    let ctx = Context::new(HashMap::new(), cwd, printer, ClientOptions::default());
    let setups = Setups::here(&ctx).unwrap();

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
