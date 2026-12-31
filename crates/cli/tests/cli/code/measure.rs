//! What the answers over a commit are worth, as the binary measures it.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use serde_json::{Value, json};

use super::evidence::{API, CLIENT, index};
use super::{AGENTS, Checkout, MANIFEST, git, section, status, text, write};

/// Every file below a directory with its bytes.
fn files(directory: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut all = BTreeMap::new();
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            all.extend(files(&path));
        } else {
            all.insert(path.clone(), fs::read(path).unwrap());
        }
    }
    all
}

/// Writes labelled questions to the commit at HEAD beside the checkout, and gives the path of
/// the file.
fn examples(checkout: &Checkout, questions: &Value) -> String {
    let head = git(&checkout.repo(), &["rev-parse", "HEAD"]);
    let file = checkout.root.path().join("examples.json");
    let examples = json!({ "revision": head.trim(), "questions": questions });
    fs::write(&file, examples.to_string()).unwrap();
    file.to_str().unwrap().to_owned()
}

/// Who calls the method, and the definition whose label says so.
fn callers(id: &str, query: &str, caller: &str) -> Value {
    json!({
        "id": id, "query": query, "asks": "used_by", "relation": "calls",
        "expected": [{ "definition": caller, "proven": true }],
        "why": "It is called once.",
    })
}

#[test]
fn a_label_that_the_answer_contradicts_is_named_by_the_id_of_its_question() {
    let checkout = Checkout::of(&[
        ("Cargo.toml", MANIFEST),
        ("src/lib.rs", "pub fn old() {}\n"),
    ]);
    checkout.commit();
    write(&checkout.repo(), "src/lib.rs", AGENTS);
    checkout.commit();
    let examples = examples(
        &checkout,
        &json!([
            callers("who-carries-out", "src/lib.rs#Program::invocation", "src/lib.rs#carry_out"),
            callers("labelled-wrongly", "src/lib.rs#carry_out", "src/lib.rs#guess"),
            {
                "id": "find-it", "query": "carry it out", "asks": "search",
                "expected": [{ "definition": "src/lib.rs#carry_out", "proven": true }],
            },
        ]),
    );
    let measure = ["code", "measure", &examples, "--runs", "1"];
    let report: Value = checkout.json(&measure);
    let [group] = report["scores"]["around"].as_array().unwrap().as_slice() else {
        panic!("one relation: {report}");
    };
    assert_eq!(
        (&group["asks"], &group["relation"], &group["right"]),
        (&json!("used_by"), &json!("calls"), &json!(1))
    );
    let caller = "src/lib.rs#tests::it_is_carried_out";
    for (list, definition) in [("proven_wrong", caller), ("missed", "src/lib.rs#guess")] {
        assert_eq!(
            report["scores"][list],
            json!([{ "id": "labelled-wrongly", "definition": definition }]),
            "{list}"
        );
    }
    assert_eq!(report["scores"]["searches"]["found"], 1);
    assert_eq!(report["builds"]["from_parent"]["parsed"], 1);

    let told = checkout.told(&measure);
    assert!(
        section(&told, "Proven and wrong").contains(&format!("labelled-wrongly  {caller}")),
        "{told}"
    );
    assert_eq!(told.contains("debug build"), cfg!(debug_assertions));
}

#[test]
fn a_measurement_is_of_the_commit_and_leaves_the_checkout_and_its_cache_as_they_were() {
    let checkout = Checkout::of(&[("Cargo.toml", MANIFEST), ("src/lib.rs", AGENTS)]);
    checkout.commit();
    let question = callers(
        "who-carries-out",
        "src/lib.rs#Program::invocation",
        "src/lib.rs#carry_out",
    );
    let examples = examples(&checkout, &json!([question]));
    write(&checkout.repo(), "src/lib.rs", "pub fn new() {}\n");
    checkout.told(&["code", "sync"]);
    let before = (files(&checkout.repo()), files(&checkout.state()));
    let report: Value = checkout.json(&["code", "measure", &examples, "--runs", "1"]);
    assert_eq!(report["scores"]["around"][0]["right"], 1);
    let after = (files(&checkout.repo()), files(&checkout.state()));
    assert!(before == after, "the checkout or its cache was changed");
}

#[test]
fn a_question_that_is_written_wrongly_ends_the_measurement_by_its_id() {
    let checkout = Checkout::of(&[("Cargo.toml", MANIFEST)]);
    checkout.commit();
    let questions = json!([{ "id": "half", "query": "send", "asks": "uses", "expected": [] }]);
    let refused = checkout.yw(&["code", "measure", &examples(&checkout, &questions)]);
    assert_eq!(status(&refused), 2);
    assert!(text(&refused.stderr).contains("The question half"));
}

/// Measures who calls `send` in the commit at HEAD, with an index that a build made of the first
/// commit.
fn measured_with_an_index(is_moved_on: bool) -> Output {
    let checkout = Checkout::of(&[("api.php", API), ("client.php", CLIENT)]);
    checkout.commit();
    let args = index(&checkout, &["api.php", "client.php"]);
    let [_, _, artifact, _, manifest] = &args;
    if is_moved_on {
        write(&checkout.repo(), "other.php", "<?php\n");
        checkout.commit();
    }
    let questions = json!([callers("bound", "api.php#send", "client.php#run")]);
    let examples = examples(&checkout, &questions);
    let mut args = vec!["--json", "code", "measure", &examples, "--runs", "1"];
    args.extend(["--scip", artifact, "--manifest", manifest]);
    checkout.yw(&args)
}

#[test]
fn what_only_a_build_knows_counts_when_its_index_is_given() {
    let done = measured_with_an_index(false);
    assert_eq!(status(&done), 0, "{}", text(&done.stderr));
    let report: Value = serde_json::from_slice(&done.stdout).unwrap();
    assert_eq!(report["scores"]["around"][0]["right"], 1);
    assert_eq!(report["what"]["index"]["build"], "debug");
    // Nothing comes before this commit.
    assert_eq!(report["builds"]["from_parent"], Value::Null);
}

#[test]
fn an_index_of_another_commit_is_refused() {
    let refused = measured_with_an_index(true);
    assert_eq!(status(&refused), 2);
    assert!(text(&refused.stderr).contains("another commit"));
}
