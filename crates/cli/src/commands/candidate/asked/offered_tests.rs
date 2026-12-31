use std::fs;

use serde_json::{Value, json};

use super::testing::{Bench, answer};

/// The one scenario of a file that is valid.
const LEAST: &str = "[[candidates]]\nname = \"release\"\nbase = \"main\"\nrecipient = \"production\"\n\
                     [[candidates.checks]]\nname = \"tests\"\ncommand = \"make test\"\n";

/// What is told of the scenarios where the file holds `text`.
fn told_of(text: &str) -> Value {
    let bench = Bench::new();
    fs::write(bench.release_file(), text).unwrap();
    bench.look()["scenarios"].take()
}

#[test]
fn an_invalid_file_is_told_without_what_stands_where_a_command_can_stand() {
    let with = |old: &str, new: &str| {
        assert!(LEAST.contains(old), "{old}");
        LEAST.replacen(old, new, 1)
    };
    let asks_there = |what: &str| {
        format!(
            "{what} of release.toml is not as yw expects it. yw candidate show says more in the terminal."
        )
    };
    let whole =
        "release.toml is not as yw expects it. yw candidate show says more in the terminal.";
    let deploy = "\"deploy --token example\"";
    for (text, told) in [
        (
            with("recipient", &format!("variables = {deploy}\nrecipient")),
            asks_there("Line 4"),
        ),
        (format!("{LEAST}run = {deploy}\n"), asks_there("Line 8")),
        (
            with("\"make test\"", "\"deploy --token example"),
            asks_there("Line 7"),
        ),
        (with("\"release\"", "\"-deploy --token\""), whole.to_owned()),
        (with("\"main\"", deploy), whole.to_owned()),
        (
            with("\"production\"", "\" deploy --token\""),
            whole.to_owned(),
        ),
        (
            with("recipient", &format!("timeout = {deploy}\nrecipient")),
            whole.to_owned(),
        ),
        (
            with(
                "recipient",
                "variables = [\"SHOP_TOKEN=example\"]\nrecipient",
            ),
            whole.to_owned(),
        ),
        (
            format!(
                "{LEAST}[candidates.publication]\nmanifest = \"/opt/deploy.toml\"\n\
                 [[candidates.publication.by_hand]]\nfiles = [\"/deploy --token\"]\nwhat = \"Restore.\"\n"
            ),
            whole.to_owned(),
        ),
        (
            with("recipient", "trials = 0\nrecipient"),
            "release.toml is not valid: the candidate 'release': trials is 1 at least".to_owned(),
        ),
    ] {
        assert_eq!(told_of(&text), json!({"unusable": told}), "{text}");
    }
}

#[test]
fn a_file_that_is_not_there_is_told_apart_from_one_that_cannot_be_read() {
    let bench = Bench::new();
    assert_eq!(bench.look()["scenarios"], "no_file");
    fs::create_dir(bench.release_file()).unwrap();
    let told = bench.look()["scenarios"]["unusable"].take();
    let told = told.as_str().unwrap();
    assert!(
        told.starts_with("release.toml cannot be read: Is a directory"),
        "{told}"
    );
}

#[test]
fn a_scenario_is_offered_with_the_names_of_the_variables_that_the_listener_lacks() {
    let bench = Bench::new();
    let file = "\
        [[candidates]]\nname = \"test\"\nbase_tag = \"v*\"\nrecipient = \"staging\"\ntrials = 3\n\
        timeout = \"61s\"\nvariables = [\"CACHE_DIR\", \"SET\"]\n\
        [candidates.changes]\ncommand = \"./approved\"\nvariables = [\"SET\", \"LIST_TOKEN\"]\n\
        [[candidates.prepare]]\nname = \"install\"\ncommand = \"make deps\"\n\
        [[candidates.checks]]\nname = \"tests\"\ncommand = \"make test\"\n\
        [candidates.publication]\nmanifest = \"/opt/deploy.toml\"\n\
        variables = [\"SHOP_TOKEN\", \"SET\"]\nfrom_browser = false\n";
    // Nobody could see in the browser which of two it is.
    let hides = LEAST.replacen("\"release\"", "\"rel\u{200b}ease\"", 1);
    let published = format!(
        "{}[candidates.publication]\nmanifest = \"/opt/deploy.toml\"\n",
        LEAST.replacen("\"release\"", "\"hotfix\"", 1)
    );
    let whole = format!("{file}{hides}{LEAST}{published}");
    fs::write(bench.release_file(), whole).unwrap();
    let ctx = bench.listener(bench.checkout(), &[("SET", "example-value")]);
    let told = answer(json!({"do": "look"}), &ctx);
    let list = |names: &[&str]| json!({"first": names, "more": 0});
    let lacks = |changes: &[&str], checks: &[&str], publication: &[&str]| {
        json!({
            "changes": list(changes), "checks": list(checks), "publication": list(publication),
        })
    };
    let test = json!({
        "name": "test", "base": {"tag": "v*"}, "recipient": "staging", "lists_changes": true,
        "checks": list(&["tests"]), "trials": 3, "minutes": 2, "publication": "terminal",
        "lacks": lacks(&["LIST_TOKEN"], &["CACHE_DIR"], &["SHOP_TOKEN"]),
    });
    let release = json!({
        "name": "release", "base": {"ref": "main"}, "recipient": "production",
        "lists_changes": false, "checks": list(&["tests"]), "trials": 25, "minutes": 120,
        "publication": "none", "lacks": lacks(&[], &[], &[]),
    });
    let mut hotfix = release.clone();
    hotfix["name"] = json!("hotfix");
    hotfix["publication"] = json!("browser");
    let all = json!({"told": {"first": [test, release, hotfix], "more": 0}});
    assert_eq!(told["here"]["scenarios"], all);
}
