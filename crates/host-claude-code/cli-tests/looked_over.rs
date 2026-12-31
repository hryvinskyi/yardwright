//! A reviewer looks at the work of a run because its person asked for that, once the pull request waits
//! for them.

use std::fs;

use serde_json::Value;

use yw_domain::run::sessions::WhyPutOff;
use yw_domain::run::step::RunStepBody;

use super::super::profiles::configured;
use super::super::{Lab, git, text, tree};
use super::told_again::{
    cut_short, left_beside_the_forges_merge, prompt, resume, sessions_of, stopped_at,
};
use super::went_apart::branch_gets;
use super::{published, tell_of_the_button, watched};

fn ask_for_a_review(lab: &Lab, key: &str, words: &[&str]) {
    let told = lab.yw(&[&["run", "tell", key, "--review"], words].concat());
    assert!(told.status.success(), "{}", text(&told.stderr));
}

/// What the run `key` has written down of its pull request, of the work beside it and of whom it told.
fn written(lab: &Lab, key: &str) -> Vec<Value> {
    let written = fs::read_to_string(lab.journal(key)).unwrap();
    let written: Value = serde_json::from_str(&written).unwrap();
    let record = written.get("record").unwrap_or(&written);
    let of = ["publication", "standing", "shown", "told", "kept", "ci"];
    of.map(|name| record[name].clone()).to_vec()
}

/// What the run had the forge change, and what the item says to whoever reads it.
fn told_elsewhere(lab: &Lab, item: &str) -> (Vec<String>, Value, Value) {
    let calls = fs::read_to_string(lab.bin.join("forge-calls")).unwrap();
    let changes = calls.lines().filter(|call| !call.starts_with("GET "));
    let item = lab.item_json(item);
    let changes = changes.map(str::to_owned).collect();
    (changes, item["context"].clone(), item["claim"].clone())
}

#[test]
fn a_review_that_was_asked_for_tells_its_person_what_it_found_and_nobody_anything_a_second_time() {
    let lab = watched("", "");
    let item = lab.item(120, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let before = (written(&lab, &key), told_elsewhere(&lab, &item));
    let found = r#"{"verdict":"revise","findings":[{"file":"refund.rs","line":1,"problem":"The fee is kept."}]}"#;
    fs::write(lab.bin.join("finds-2"), found).unwrap();

    ask_for_a_review(&lab, &key, &["Look at the rounding."]);
    let out = resume(&lab, &key);
    assert!(out.contains("wants changes: 1 finding"), "{out}");
    assert!(
        out.contains("refund.rs:1") && out.contains("The fee is kept."),
        "{out}"
    );
    assert_eq!((written(&lab, &key), told_elsewhere(&lab, &item)), before);
    assert_eq!((lab.calls("implement"), lab.calls("review")), (1, 2));
    assert!(!tree(&lab, &key).exists());
    let reviewed = |call: u32| {
        let prompt = lab.bin.join(format!("review-prompt-{call}"));
        fs::read_to_string(prompt).unwrap()
    };
    assert!(reviewed(2).contains("Look at the rounding."));
    let steps = lab.server.run_steps(&lab.alice, &key).unwrap();
    let on_request = steps.iter().filter(|step| {
        let RunStepBody::Said { review, .. } = &step.body else {
            return false;
        };
        let review = serde_json::to_value(review).unwrap();
        review["on_request"].is_object()
    });
    assert_eq!(on_request.count(), 1);

    tell_of_the_button(&lab, &key);
    resume(&lab, &key);
    assert!(prompt(&lab, 2).contains("Keep the old button."));
    for heard in [prompt(&lab, 2), reviewed(3)] {
        assert!(!heard.contains("Look at the rounding."), "{heard}");
    }
    assert!(!prompt(&lab, 2).contains("The fee is kept."));
}

#[test]
fn a_review_that_was_stopped_leaves_the_work_beside_the_pull_request_to_go_on_from() {
    let lab = watched("rounds = 1", "");
    fs::write(lab.bin.join("ci-wants"), "receipt").unwrap();
    fs::write(lab.bin.join("writes-2"), "fn refund() { receipt() }\n").unwrap();
    fs::write(
        lab.bin.join("writes-3"),
        "fn refund() { skip_zero(); receipt() }\n",
    )
    .unwrap();
    let item = lab.item(121, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let left = || git(&lab.api, &["rev-parse", &lab.branch(&item)]);
    let (before, shows, work) = (written(&lab, &key), published(&lab, &item), left());
    assert_ne!(work.trim(), shows);
    let resumes = ["run", "resume", &key];

    ask_for_a_review(&lab, &key, &[]);
    let out = stopped_at(&lab, &resumes, "review");
    assert!(
        out.contains("the review you asked for was stopped"),
        "{out}"
    );
    assert_eq!(
        (written(&lab, &key), left()),
        (before.clone(), work.clone())
    );
    assert!(!tree(&lab, &key).exists());

    // A process that ends meanwhile leaves the tree as the reviewer had it.
    ask_for_a_review(&lab, &key, &[]);
    fs::write(lab.bin.join("crash-review"), "").unwrap();
    assert!(!lab.yw(&resumes).status.success());
    fs::write(tree(&lab, &key).join("mine.rs"), "fn mine() {}\n").unwrap();
    let stopped = lab.yw(&["run", "stop", &key]);
    assert!(stopped.status.success(), "{}", text(&stopped.stderr));
    assert_eq!((written(&lab, &key), left()), (before, work.clone()));
    assert!(!tree(&lab, &key).exists());
    assert_eq!(published(&lab, &item), shows);

    let told = lab.yw(&["run", "tell", &key, "Skip zero as well."]);
    assert!(told.status.success(), "{}", text(&told.stderr));
    resume(&lab, &key);
    let head = published(&lab, &item);
    let of = git(&lab.remote(), &["log", "-1", "--format=%P", &head]);
    assert_eq!(of.trim(), work.trim());
}

#[test]
fn a_review_waits_with_the_reason_while_the_work_here_and_the_pull_request_are_apart() {
    let lab = watched("rounds = 1", "");
    let item = lab.item(122, "Skip refunds of zero");
    let (key, _, _) = left_beside_the_forges_merge(&lab, &item);
    // The run waits for the checks of the pull request again, whatever becomes of the request.
    let all_but_the_checks = || written(&lab, &key).split_last().unwrap().1.to_vec();
    let (reviews, before) = (lab.calls("review"), all_but_the_checks());
    ask_for_a_review(&lab, &key, &[]);
    let resumed = lab.yw(&["run", "resume", &key]);
    let why = text(&resumed.stderr);
    assert!(
        !resumed.status.success() && why.contains("went apart"),
        "{why}"
    );
    let (_, _, put_off) = sessions_of(&lab, &item, &key);
    assert_eq!(
        put_off.map(|put_off| put_off.why),
        Some(WhyPutOff::BranchesApart)
    );
    assert_eq!(
        (lab.calls("review"), all_but_the_checks()),
        (reviews, before)
    );
}

#[test]
fn a_review_nobody_here_can_do_does_not_keep_the_run_from_what_it_was_told_before() {
    let lab = watched("", "");
    let item = lab.item(123, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    tell_of_the_button(&lab, &key);
    cut_short(&lab, &key, "review");
    let left = git(&lab.api, &["rev-parse", &lab.branch(&item)]);
    assert_ne!(published(&lab, &item), left.trim());
    fs::rename(lab.bin.join("writes-2"), lab.bin.join("writes-3")).unwrap();
    ask_for_a_review(&lab, &key, &["--profile", "gone"]);
    let out = resume(&lab, &key);
    assert_eq!(published(&lab, &item), left.trim());
    let waits_for = || sessions_of(&lab, &item, &key).2.map(|put_off| put_off.why);
    assert_eq!(waits_for(), Some(WhyPutOff::NoAgents), "{out}");
    assert!(out.contains("name no such profile"), "{out}");

    branch_gets(&lab, "main", "main.rs");
    let brought = lab.yw(&["run", "bring-in-base", &key]);
    assert!(brought.status.success(), "{}", text(&brought.stderr));
    assert_ne!(published(&lab, &item), left.trim());
    assert_eq!(waits_for(), Some(WhyPutOff::NoAgents));
    let again = lab.yw(&["run", "tell", &key, "And the label."]);
    assert!(
        text(&again.stderr).contains("not heard"),
        "the request waits on"
    );
}

#[test]
fn a_review_whose_reviewer_is_gone_once_the_run_goes_on_ends_with_the_reason() {
    let lab = watched("", "");
    let without = fs::read_to_string(lab.api.join(".git/yw/run.toml")).unwrap();
    configured(
        &lab,
        "[run.profiles.careful.reviewer_profile]\nmodel = \"example-careful\"",
    );
    let item = lab.item(124, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let before = written(&lab, &key);
    ask_for_a_review(&lab, &key, &["--profile", "careful"]);
    fs::write(lab.bin.join("crash-review"), "").unwrap();
    assert!(!lab.yw(&["run", "resume", &key]).status.success());
    fs::write(lab.api.join(".git/yw/run.toml"), without).unwrap();
    let out = resume(&lab, &key);
    assert!(
        out.contains("was not done: the reviewer cannot work here any more"),
        "{out}"
    );
    assert_eq!((lab.calls("review"), written(&lab, &key)), (2, before));
}
