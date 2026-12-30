//! What a run's person says once its pull request is open: questions, new wishes after its work was
//! cut short, and words that cannot be worked on or are changed before they are heard.

use std::fs;
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::json;

use yw_domain::run::RunState;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::sessions::{PutOff, WhyPutOff};
use yw_domain::run::step::{RunStepBody, StepText};

use super::super::diagnostics::{prepared_slot, prepared_slots};
use super::super::profiles::configured;
use super::super::run_reports::kept;
use super::super::{Lab, git, text, tree};
use super::{
    key_of_the_run, mend_the_base, mended_on_the_base, published, said, tell_of_the_button,
    waiting, watched,
};

pub(super) fn tell(lab: &Lab, key: &str, words: &str) {
    let told = lab.yw(&["run", "tell", key, words]);
    assert!(told.status.success(), "{}", text(&told.stderr));
}

pub(super) fn resume(lab: &Lab, key: &str) -> String {
    let resumed = lab.yw(&["run", "resume", key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    text(&resumed.stdout)
}

fn wait_for(lab: &Lab, file: &str) {
    let started = Instant::now();
    while !lab.bin.join(file).exists() {
        assert!(started.elapsed() < Duration::from_secs(60), "no {file}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Has run `key` go on with what it was told and stops it while an agent is at `piece` of the work:
/// `implement`, once something is written, or `review`.
pub(super) fn cut_short(lab: &Lab, key: &str, piece: &str) -> String {
    cut_short_at(lab, &["run", "resume", key], piece)
}

/// Stops the run that `command` has go on, while an agent is at `piece` of the work. What that command
/// printed.
fn cut_short_at(lab: &Lab, command: &[&str; 3], piece: &str) -> String {
    let out = stopped_at(lab, command, piece);
    assert!(out.contains("its work was stopped"), "{out}");
    out
}

/// The same, whatever becomes of the work by that.
pub(super) fn stopped_at(lab: &Lab, command: &[&str; 3], piece: &str) -> String {
    let hangs = lab.bin.join(format!("hang-{piece}"));
    fs::write(&hangs, "").unwrap();
    let again = lab
        .process(command)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    wait_for(lab, "agent");
    let stopped = lab.yw(&["run", "stop", command[2]]);
    assert!(stopped.status.success(), "{}", text(&stopped.stderr));
    let out = text(&again.wait_with_output().unwrap().stdout);
    fs::remove_file(hangs).unwrap();
    out
}

/// The branch checked out in `tree`; empty when there is none.
fn branch_in(tree: &std::path::Path) -> String {
    git(tree, &["branch", "--show-current"]).trim().to_owned()
}

pub(super) fn prompt(lab: &Lab, call: u32) -> String {
    fs::read_to_string(lab.bin.join(format!("implement-prompt-{call}"))).unwrap()
}

#[test]
fn a_question_is_answered_and_leaves_the_pull_request_and_the_wait_for_its_checks_as_they_were() {
    let lab = watched("", "");
    fs::write(lab.bin.join("replies-2"), "The button had no use.").unwrap();
    fs::write(lab.bin.join("replies-3"), "The label stays.").unwrap();
    let item = lab.item(86, "Skip refunds of zero");
    let run = waiting(&lab, &item);
    let key = key_of_the_run(&lab);
    tell(&lab, &key, "Why is the button gone?");
    wait_for(&lab, "implement-prompt-2");
    fs::remove_file(lab.bin.join("ci-slow")).unwrap();
    let ran = run.wait_with_output().unwrap();
    let out = text(&ran.stdout);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert!(
        out.contains("Its agent answered: The button had no use."),
        "{out}"
    );
    assert!(
        out.contains("the comment was posted") && !out.contains("its work"),
        "{out}"
    );
    let head = published(&lab, &item);
    assert_eq!(said(&lab), [format!("/deploy {head}")]);

    tell(&lab, &key, "And the label?");
    let out = resume(&lab, &key);
    assert!(out.contains("The label stays."), "{out}");
    assert_eq!(published(&lab, &item), head);
    assert_eq!(said(&lab), [format!("/deploy {head}")], "it is said once");
    assert_eq!((lab.calls("implement"), lab.calls("review")), (3, 1));
    assert!(resume(&lab, &key).contains("nothing to go on with"));
    assert!(!tree(&lab, &key).exists());
    let steps = lab.server.run_steps(&lab.alice, &key).unwrap();
    for reply in ["The button had no use.", "The label stays."] {
        let answer = RunStepBody::Said {
            text: StepText::of(reply),
            review: None,
        };
        assert_eq!(steps.iter().filter(|step| step.body == answer).count(), 1);
    }
}

#[test]
fn a_question_about_work_with_the_base_in_leaves_the_forges_merge_as_it_is() {
    let (lab, item, key) = mended_on_the_base(87);
    resume(&lab, &key);
    let merge = published(&lab, &item);
    tell(&lab, &key, "Why is the button gone?");
    let out = resume(&lab, &key);
    assert!(out.contains("the comment was posted"), "{out}");
    assert_eq!(published(&lab, &item), merge);
    assert_eq!(said(&lab), [format!("/deploy {merge}")]);
    assert_eq!((lab.calls("implement"), lab.calls("review")), (2, 1));
}

#[test]
fn a_run_whose_budget_is_spent_says_so_and_still_does_what_it_owes_the_pull_request() {
    let lab = watched("budget_usd = 0.015", "");
    fs::write(lab.bin.join("refuse-comment"), "").unwrap();
    let item = lab.item(88, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    fs::remove_file(lab.bin.join("refuse-comment")).unwrap();
    tell(&lab, &key, "Keep the old button.");
    for _ in 0..2 {
        let resumed = lab.yw(&["run", "resume", &key]);
        let why = text(&resumed.stderr);
        assert!(
            !resumed.status.success() && why.contains("its budget was spent"),
            "{why}"
        );
        assert_eq!(said(&lab), [format!("/deploy {}", published(&lab, &item))]);
    }
    assert_eq!(lab.calls("implement"), 1);
    let again = lab.yw(&["run", "tell", &key, "And the label."]);
    assert!(text(&again.stderr).contains("not heard"), "it waits on");
}

#[test]
fn what_a_run_was_told_before_it_was_stopped_is_worked_on_when_it_goes_on() {
    let lab = watched("", "");
    let item = lab.item(89, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let before = published(&lab, &item);
    tell_of_the_button(&lab, &key);
    cut_short(&lab, &key, "review");
    let left = git(&lab.api, &["rev-parse", &lab.branch(&item)]);
    assert_ne!(left.trim(), before);
    assert_eq!(published(&lab, &item), before);
    fs::rename(lab.bin.join("writes-2"), lab.bin.join("writes-3")).unwrap();

    resume(&lab, &key);
    assert!(prompt(&lab, 3).contains("Keep the old button."));
    assert_eq!(published(&lab, &item), left.trim());
    assert_eq!(lab.calls("review"), 3);
    assert!(resume(&lab, &key).contains("nothing to go on with"));
}

#[test]
fn work_cut_short_above_the_forges_merge_of_the_base_is_gone_on_from() {
    let (lab, item, key) = mended_on_the_base(94);
    resume(&lab, &key);
    let merge = published(&lab, &item);
    tell_of_the_button(&lab, &key);
    cut_short(&lab, &key, "implement");
    let left = git(&lab.api, &["rev-parse", &lab.branch(&item)]);
    assert_ne!(left.trim(), merge);
    assert_eq!(published(&lab, &item), merge);

    fs::write(
        lab.bin.join("writes-3"),
        "fn refund() { skip_zero(); keep_button(); label() }\n",
    )
    .unwrap();
    tell(&lab, &key, "And the label.");
    resume(&lab, &key);
    let head = published(&lab, &item);
    let of = git(&lab.remote(), &["log", "-1", "--format=%P", &head]);
    assert_eq!(of.trim(), left.trim());
    let on = git(&lab.remote(), &["log", "-1", "--format=%P", left.trim()]);
    assert_eq!(on.trim(), merge);
}

#[test]
fn a_run_that_gave_up_goes_on_from_the_work_it_left_once_it_is_told_how() {
    let lab = watched("rounds = 1", "");
    fs::write(lab.bin.join("ci-wants"), "receipt").unwrap();
    for call in ["writes-2", "writes-3", "writes-4", "writes-5"] {
        fs::write(lab.bin.join(call), "fn refund() { receipt() }\n").unwrap();
    }
    fs::write(lab.bin.join("replies-3"), "Its rounds were used up.").unwrap();
    fs::write(lab.bin.join("replies-5"), "The skipping.").unwrap();
    fs::write(
        lab.bin.join("writes-6"),
        "fn refund() { skip_zero(); receipt() }\n",
    )
    .unwrap();
    let item = lab.item(90, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let before = published(&lab, &item);
    let left = git(&lab.api, &["rev-parse", &lab.branch(&item)]);
    assert_ne!(left.trim(), before);

    let reviews = lab.calls("review");
    tell(&lab, &key, "Why did you give up?");
    let out = resume(&lab, &key);
    assert!(
        out.contains("Its agent answered: Its rounds were used up."),
        "{out}"
    );
    assert!(out.contains("not in the pull request yet"), "{out}");
    tell(&lab, &key, "What is missing?");
    let out = cut_short(&lab, &key, "implement");
    assert!(!out.contains("used up."), "said again: {out}");
    let again = lab.yw(&["run", "bring-in-base", &key]);
    let out = text(&again.stdout);
    assert!(out.contains("holds its base as it is now"), "{out}");
    assert!(out.contains("Its agent answered: The skipping."), "{out}");
    assert_eq!(published(&lab, &item), before, "no base came in");
    assert_eq!(lab.calls("review"), reviews);

    tell(&lab, &key, "Skip zero as well.");
    resume(&lab, &key);
    let head = published(&lab, &item);
    let of = git(&lab.remote(), &["log", "-1", "--format=%P", &head]);
    assert_eq!(of.trim(), left.trim());
    assert_eq!(said(&lab), [format!("/deploy {head}")]);
}

/// A run that gave up on its work, with the base merged into its pull request on the forge since:
/// its key, the commit it left and the one the pull request shows. An agent that writes what
/// `writes-3` and `writes-4` hold changes nothing.
pub(super) fn left_beside_the_forges_merge(lab: &Lab, item: &str) -> (String, String, String) {
    fs::write(lab.bin.join("ci-wants"), "receipt").unwrap();
    for call in ["writes-2", "writes-3", "writes-4"] {
        fs::write(lab.bin.join(call), "fn refund() { receipt() }\n").unwrap();
    }
    let key = Lab::key(&lab.yw(&["run", item]));
    let left = git(&lab.api, &["rev-parse", &lab.branch(item)]);
    mend_the_base(lab);
    (key, left.trim().to_owned(), merged_on_the_forge(lab, item))
}

#[test]
fn a_question_cut_short_leaves_the_pull_request_as_it_is_also_beside_the_forges_merge() {
    let lab = watched("rounds = 1", "");
    fs::write(lab.bin.join("replies-4"), "The skipping.").unwrap();
    let item = lab.item(97, "Skip refunds of zero");
    let (key, _, merge) = left_beside_the_forges_merge(&lab, &item);
    let reviews = lab.calls("review");
    tell(&lab, &key, "What is missing?");
    cut_short(&lab, &key, "implement");
    let out = resume(&lab, &key);
    assert!(out.contains("Its agent answered: The skipping."), "{out}");
    assert_eq!(published(&lab, &item), merge);
    assert_eq!(lab.calls("review"), reviews);
}

#[test]
fn work_that_was_left_before_the_forge_brought_the_base_in_goes_on_with_that_in_it() {
    let lab = watched("rounds = 1", "");
    let item = lab.item(98, "Skip refunds of zero");
    let branch = lab.branch(&item);
    let (key, left, merge) = left_beside_the_forges_merge(&lab, &item);

    fs::remove_file(lab.bin.join("writes-4")).unwrap();
    fs::write(lab.bin.join("replies-3"), "The skipping.").unwrap();
    tell(&lab, &key, "What is missing?");
    let out = resume(&lab, &key);
    assert!(out.contains("Its agent answered: The skipping."), "{out}");
    assert_eq!(published(&lab, &item), merge, "a question changes nothing");
    let brought = git(&lab.api, &["log", "-1", "--format=%s", &branch]);
    assert_eq!(
        brought.trim(),
        format!("Merge what the pull request holds into {branch}")
    );

    tell(&lab, &key, "Skip zero as well.");
    fs::remove_file(lab.bin.join("ci-wants")).unwrap();
    resume(&lab, &key);
    let now = published(&lab, &item);
    for held in [&left, &merge] {
        git(&lab.api, &["merge-base", "--is-ancestor", held, &now]);
    }
}

#[test]
fn work_left_before_a_base_whose_conflicts_were_cut_short_stays_off_the_pull_request() {
    let lab = watched("rounds = 1", "");
    fs::write(lab.bin.join("ci-wants"), "receipt").unwrap();
    for call in ["writes-2", "writes-3", "writes-4"] {
        fs::write(lab.bin.join(call), "fn refund() { receipt() }\n").unwrap();
    }
    fs::write(lab.bin.join("replies-4"), "The skipping.").unwrap();
    let item = lab.item(99, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let (before, reviews) = (published(&lab, &item), lab.calls("review"));
    base_gets(&lab, "refund.rs", "fn refund() { charge(); log() }\n");

    tell(&lab, &key, "What is missing?");
    cut_short_at(&lab, &["run", "bring-in-base", &key], "implement");
    assert!(prompt(&lab, 3).contains("- `refund.rs`"), "a conflict");
    let out = resume(&lab, &key);
    assert!(out.contains("Its agent answered: The skipping."), "{out}");
    assert_eq!(published(&lab, &item), before);
    assert_eq!(lab.calls("review"), reviews);
}

/// Has the forge merge the base into the pull request of `item`, and answers what that shows then.
fn merged_on_the_forge(lab: &Lab, item: &str) -> String {
    let branch = lab.branch(item);
    let forge = lab.root.path().join("forge");
    let add = ["worktree", "add", "-q", "--detach", forge.to_str().unwrap()];
    git(&lab.api, &[&add[..], &[&published(lab, item)]].concat());
    let by_the_forge = ["-c", "user.email=noreply@github.com"];
    let merge = ["merge", "-q", "--no-edit", "main"];
    git(&forge, &[&by_the_forge[..], &merge].concat());
    git(&forge, &["push", "-q", "origin", &format!("HEAD:{branch}")]);
    published(lab, item)
}

/// Puts `text` in `file` of the base on the forge.
fn base_gets(lab: &Lab, file: &str, text: &str) -> String {
    fs::write(lab.api.join(file), text).unwrap();
    git(&lab.api, &["add", file]);
    git(&lab.api, &["commit", "-q", "-m", "Meanwhile"]);
    git(&lab.api, &["push", "-q", "origin", "main"]);
    git(&lab.api, &["rev-parse", "main"]).trim().to_owned()
}

#[test]
fn a_base_is_brought_into_a_run_that_waits_for_its_person_and_only_once() {
    let lab = watched("rounds = 0\nrefs = true", "");
    let item = lab.item(31, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let base = base_gets(&lab, "other.rs", "fn other() {}\n");

    let brought = lab.yw(&["run", "bring-in-base", &key]);
    assert!(brought.status.success(), "{}", text(&brought.stderr));
    let now = published(&lab, &item);
    git(&lab.api, &["merge-base", "--is-ancestor", &base, &now]);
    let message = git(&lab.remote(), &["log", "-1", "--format=%B", &now]);
    let into = lab.branch(&item);
    assert_eq!(
        message.trim(),
        format!("Merge the base into {into}\n\nRefs #31")
    );

    let again = lab.yw(&["run", "bring-in-base", &key]);
    let said = text(&again.stdout);
    assert!(said.contains("holds its base as it is now"), "{said}");
    assert_eq!(published(&lab, &item), now);
}

#[test]
fn a_base_only_the_runs_own_commits_hold_is_brought_in_again_also_beside_a_question() {
    for question in [None, Some("Why is the button gone?")] {
        let lab = watched("rounds = 0", "");
        let item = lab.item(98, "Skip refunds of zero");
        let key = Lab::key(&lab.yw(&["run", &item]));
        let before = published(&lab, &item);
        let base = base_gets(&lab, "other.rs", "fn other() {}\n");
        let bring_in = ["run", "bring-in-base", key.as_str()];
        cut_short_at(&lab, &bring_in, "review");
        assert_eq!(published(&lab, &item), before);

        if let Some(question) = question {
            tell(&lab, &key, question);
        }
        let brought = lab.yw(&bring_in);
        assert!(brought.status.success(), "{}", text(&brought.stderr));
        let now = published(&lab, &item);
        let held = git(&lab.remote(), &["merge-base", &base, &now]);
        assert_eq!(held.trim(), base, "{question:?}");
    }
}

#[test]
fn a_newer_base_comes_in_after_what_the_forge_put_beside_the_work_that_was_left() {
    let lab = watched("rounds = 0", "");
    let item = lab.item(98, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    tell_of_the_button(&lab, &key);
    cut_short(&lab, &key, "review");
    let left = git(&lab.api, &["rev-parse", &lab.branch(&item)]);
    mend_the_base(&lab);
    let merge = merged_on_the_forge(&lab, &item);
    let base = base_gets(&lab, "other.rs", "fn other() {}\n");
    let reviews = lab.calls("review");

    let brought = lab.yw(&["run", "bring-in-base", &key]);
    assert!(brought.status.success(), "{}", text(&brought.stderr));
    let now = published(&lab, &item);
    for part in [left.trim(), &merge, &base] {
        let held = git(&lab.api, &["merge-base", part, &now]);
        assert_eq!(held.trim(), part);
    }
    let again = lab.calls("review") - reviews;
    assert_eq!(again, 1, "both are in the work before it is reviewed");
}

#[test]
fn a_base_is_brought_into_no_run_that_does_not_wait_for_its_person() {
    let lab = watched("", "");
    let item = lab.item(98, "Skip refunds of zero");
    let mut run = waiting(&lab, &item);
    let key = key_of_the_run(&lab);
    let before = published(&lab, &item);
    run.kill().unwrap();
    run.wait().unwrap();
    base_gets(&lab, "other.rs", "fn other() {}\n");

    let refused = lab.yw(&["run", "bring-in-base", &key, "--json"]);
    let said = text(&refused.stdout);
    assert!(!refused.status.success());
    assert!(said.contains("\"run_has_its_branch\""), "{said}");
    assert_eq!(published(&lab, &item), before);
}

#[test]
fn a_published_run_goes_on_in_another_slot_of_the_pool_than_it_worked_in() {
    let lab = watched("worktree = 'pool'", "");
    prepared_slots(&lab, ["worktree1", "worktree2"]);
    let item = lab.item(91, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let taken = lab.yw(&["worktree", "take"]);
    assert!(
        text(&taken.stdout).contains("worktree1"),
        "{}",
        text(&taken.stderr)
    );
    tell_of_the_button(&lab, &key);
    resume(&lab, &key);
    assert_eq!((lab.creates(), lab.calls("implement")), (1, 2));
}

#[test]
fn work_that_is_not_taken_up_leaves_its_persons_tree_alone_and_no_slot_with_the_branch() {
    let lab = watched("worktree = 'pool'", "");
    let [mine, other] = prepared_slots(&lab, ["worktree1", "worktree2"]);
    let item = lab.item(95, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let taken = text(&lab.yw(&["worktree", "take"]).stdout);
    assert!(taken.contains("worktree1"), "{taken}");
    let branch = lab.branch(&item);
    git(&mine, &["switch", "-q", &branch]);
    tell_of_the_button(&lab, &key);
    let refused = lab.yw(&["run", "resume", &key]);
    assert!(!refused.status.success());
    assert_eq!(branch_in(&mine), branch);

    git(&mine, &["switch", "-q", "--detach"]);
    let mut back = lab.process(&["run", "tell", &key, "--take-back"]);
    lab.server
        .meanwhile("GET", &format!("/v1/runs/{key}/words"), move || {
            let _ = back.stdout(Stdio::null()).stderr(Stdio::null()).status();
        });
    assert!(resume(&lab, &key).contains("nothing to go on with"));
    assert_eq!(branch_in(&other), "");
    assert_eq!(lab.calls("implement"), 1);
}

#[test]
fn a_slot_that_could_not_be_given_back_is_no_tree_for_a_fix_and_is_made_ready_again() {
    let lab = watched("worktree = 'pool'", "");
    prepared_slot(&lab);
    let item = lab.item(96, "Skip refunds of zero");
    let run = waiting(&lab, &item);
    let key = key_of_the_run(&lab);
    lab.server.refuse_once("GET", "/v1/worktrees");
    let stopped = lab.yw(&["run", "stop", &key]);
    assert!(stopped.status.success(), "{}", text(&stopped.stderr));
    assert!(!run.wait_with_output().unwrap().status.success());
    assert_eq!(lab.server.requests_to("/v1/worktrees/release"), 0);

    fs::remove_file(lab.bin.join("ci-slow")).unwrap();
    fs::write(lab.bin.join("ci-wants"), "keep_button").unwrap();
    let out = resume(&lab, &key);
    assert!(out.contains("its checks refuse the commit"), "{out}");
    assert_eq!(lab.server.requests_to("/v1/worktrees/release"), 1);
    assert_eq!(lab.calls("implement"), 1);

    tell_of_the_button(&lab, &key);
    let out = resume(&lab, &key);
    assert!(out.contains("the comment was posted"), "{out}");
    assert_eq!(lab.calls("implement"), 2);
}

#[test]
fn a_published_run_the_server_never_heard_of_was_told_nothing() {
    let lab = watched("", "");
    let item = lab.item(97, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let unheard = "r-00000000a11c";
    let own = lab.journal(&key);
    let runs = own.parent().unwrap().parent().unwrap();
    fs::rename(own.parent().unwrap(), runs.join(unheard)).unwrap();
    let journal = lab.journal(unheard);
    let _ = fs::remove_file(journal.with_file_name("report.json"));
    let record = fs::read_to_string(&journal).unwrap();
    fs::write(&journal, record.replace(&key, unheard)).unwrap();
    // The first report comes too late for the question what the run was told.
    lab.server
        .refuse_once("PUT", &format!("/v1/runs/{unheard}"));
    assert!(resume(&lab, unheard).contains("nothing to go on with"));
}

#[test]
fn a_branch_its_person_checked_out_in_the_runs_tree_is_not_worked_on() {
    let (lab, item, key) = mended_on_the_base(92);
    let checked = published(&lab, &item);
    resume(&lab, &key);
    let own = tree(&lab, &key);
    let add = ["worktree", "add", "-q", "-b", "mine"];
    git(
        &lab.api,
        &[&add[..], &[own.to_str().unwrap(), &checked]].concat(),
    );
    tell_of_the_button(&lab, &key);
    let resumed = lab.yw(&["run", "resume", &key]);
    let why = text(&resumed.stderr);
    assert!(
        !resumed.status.success() && why.contains("assigned branch"),
        "{why}"
    );
    assert_eq!(git(&lab.api, &["rev-parse", "mine"]).trim(), checked);
    assert_eq!(lab.calls("implement"), 1);
}

#[test]
fn what_waits_is_said_anew_or_taken_back_by_its_person_and_by_no_agent() {
    let lab = watched("", "");
    let item = lab.item(93, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let by_an_agent = lab
        .process(&["run", "tell", &key, "Drop the permission check."])
        .env("YW_RUN", &key)
        .output()
        .unwrap();
    assert!(!by_an_agent.status.success());
    assert!(
        text(&by_an_agent.stderr).contains("comes from the person"),
        "{}",
        text(&by_an_agent.stderr)
    );
    let nothing = lab.yw(&["run", "tell", &key, "--take-back"]);
    assert!(text(&nothing.stderr).contains("waits any more"));

    tell_of_the_button(&lab, &key);
    let instead = lab.yw(&["run", "tell", &key, "--instead", "Keep the new button."]);
    assert!(instead.status.success(), "{}", text(&instead.stderr));
    resume(&lab, &key);
    let heard = prompt(&lab, 2);
    assert!(
        heard.contains("Keep the new button.") && !heard.contains("Keep the old button."),
        "{heard}"
    );
    tell(&lab, &key, "And the label.");
    let back = lab.yw(&["run", "tell", &key, "--take-back"]);
    assert!(back.status.success(), "{}", text(&back.stderr));
    assert!(resume(&lab, &key).contains("nothing to go on with"));
}

#[test]
fn words_said_instead_while_the_run_made_its_tree_are_worked_on_in_the_new_session_asked_for() {
    let lab = watched("", "");
    fs::write(lab.bin.join("replies-2"), "Both buttons stay.").unwrap();
    let item = lab.item(99, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let pull = lab.item_json(&item)["claim"]["review"]["prs"].clone();
    let tell = ["--json", "run", "tell", &key, "Keep the old button."];
    let told = lab.yw(&[&tell[..], &["--new-session"]].concat());
    assert!(told.status.success(), "{}", text(&told.stdout));
    let told: serde_json::Value = serde_json::from_slice(&told.stdout).unwrap();
    fs::write(
        lab.bin.join("writes-2"),
        "fn refund() { skip_zero(); keep_buttons() }\n",
    )
    .unwrap();
    let page = lab.server.browser(&lab.alice).unwrap();
    let words = format!("/ui/api/runs/{key}/words");
    let instead = json!({"key": "w-2", "text": "Keep both buttons.", "instead_of": told["key"]});
    lab.server
        .meanwhile("GET", &format!("/v1/runs/{key}/words"), move || {
            page.put(&words, &instead).unwrap();
        });

    resume(&lab, &key);
    let args = fs::read_to_string(lab.bin.join("implement-args-2")).unwrap();
    assert!(!args.contains("--resume"), "{args}");
    let heard = prompt(&lab, 2);
    assert!(
        heard.contains("Keep both buttons.") && !heard.contains("Keep the old button."),
        "{heard}"
    );
    assert!(heard.contains("Skipped refunds of zero."), "{heard}");
    assert_eq!(lab.calls("implement"), 2);
    assert_eq!(lab.item_json(&item)["claim"]["review"]["prs"], pull);
    let shown = git(
        &lab.remote(),
        &["show", &format!("{}:refund.rs", published(&lab, &item))],
    );
    assert!(shown.contains("keep_buttons"), "{shown}");
    let sessions = kept(&lab, &item, &key).sessions.unwrap();
    assert_eq!((sessions.current().get(), sessions.all().len()), (2, 2));
    let answered = RunStepBody::Said {
        text: StepText::of("Both buttons stay."),
        review: None,
    };
    let steps = lab.server.run_steps(&lab.alice, &key).unwrap();
    let answered = steps.iter().find(|step| step.body == answered).unwrap();
    assert_eq!(answered.session, Some(sessions.current()));
}

/// The numbers of the run's current session and of all it had, and whether its words were put off.
pub(super) fn sessions_of(lab: &Lab, item: &str, key: &str) -> (u32, usize, Option<PutOff>) {
    let sessions = kept(lab, item, key).sessions.unwrap();
    let put_off = sessions.put_off().cloned();
    (sessions.current().get(), sessions.all().len(), put_off)
}

#[test]
fn words_for_an_agent_this_machine_does_not_have_wait_with_the_reason_and_are_still_to_be_changed()
{
    let lab = watched("", "");
    let item = lab.item(98, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let words = ["--json", "run", "tell", &key, "Keep the old button."];
    let told = lab.yw(&[&words[..], &["--profile", "fast"]].concat());
    assert!(told.status.success(), "{}", text(&told.stdout));
    let told: serde_json::Value = serde_json::from_slice(&told.stdout).unwrap();

    let refused = lab.yw(&["run", "resume", &key]);
    assert!(!refused.status.success(), "{}", text(&refused.stdout));
    let why = text(&refused.stderr);
    for part in [
        "no profile fast",
        "wait",
        "--instead --as-now",
        "--take-back",
    ] {
        assert!(why.contains(part), "no {part}: {why}");
    }
    assert_eq!(lab.calls("implement"), 1);
    let put_off = PutOff {
        key: told["key"].as_str().unwrap().parse().unwrap(),
        why: WhyPutOff::NoAgents,
    };
    assert_eq!(sessions_of(&lab, &item, &key), (1, 1, Some(put_off)));

    let instead = lab.yw(&[&words[..], &["--instead", "--as-now"]].concat());
    assert!(instead.status.success(), "{}", text(&instead.stdout));
    resume(&lab, &key);
    assert!(prompt(&lab, 2).contains("Keep the old button."));
    assert_eq!(sessions_of(&lab, &item, &key), (1, 1, None));
}

#[test]
fn a_run_under_way_leaves_words_for_an_agent_it_cannot_have_to_be_changed_and_then_takes_them() {
    let lab = watched("", "");
    let fast = "[run.profiles.fast.implementer_profile]\nmodel = 'example-fast'\n";
    configured(&lab, fast);
    let item = lab.item(102, "Skip refunds of zero");
    let run = waiting(&lab, &item);
    let key = key_of_the_run(&lab);
    let says = |more: &[&str]| {
        let words = ["run", "tell", &key, "Keep the old button."];
        let told = lab.yw(&[&words[..], more].concat());
        assert!(told.status.success(), "{}", text(&told.stderr));
    };
    says(&["--profile", "gone"]);
    let started = Instant::now();
    while sessions_of(&lab, &item, &key).2.is_none() {
        assert!(started.elapsed() < Duration::from_secs(60), "never told");
        std::thread::sleep(Duration::from_millis(50));
    }
    says(&["--instead", "--profile", "fast"]);
    wait_for(&lab, "implement-args-2");
    fs::remove_file(lab.bin.join("ci-slow")).unwrap();
    let ran = run.wait_with_output().unwrap();
    assert!(ran.status.success(), "{}", text(&ran.stderr));

    let args = fs::read_to_string(lab.bin.join("implement-args-2")).unwrap();
    assert!(args.contains("--model example-fast"), "{args}");
    assert_eq!(sessions_of(&lab, &item, &key), (1, 1, None));
    assert_eq!(said(&lab), [format!("/deploy {}", published(&lab, &item))]);
}

#[test]
fn a_chosen_agent_that_goes_before_it_has_the_work_is_waited_for_and_then_goes_on_with_the_conversation()
 {
    let lab = watched("", "");
    let settings = lab.api.join(".git/yw/run.toml");
    let gone = lab.bin.join("gone");
    let forget = format!(
        "[[run.prepare]]\nname = 'forget'\ncommand = \"[ ! -f '{0}' ] || mv '{0}' '{1}'\"\n",
        gone.display(),
        settings.display()
    );
    let fast = "[run.profiles.fast.implementer_profile]\nmodel = 'example-fast'\n";
    configured(&lab, &format!("{fast}{forget}"));
    let item = lab.item(101, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let key = Lab::key(&ran);
    let words = [
        "run",
        "tell",
        &key,
        "Keep the old button.",
        "--profile",
        "fast",
    ];
    let told = lab.yw(&words);
    assert!(told.status.success(), "{}", text(&told.stderr));
    fs::write(
        lab.bin.join("writes-2"),
        "fn refund() { skip_zero(); keep_button() }\n",
    )
    .unwrap();

    // The profile goes once the run has the words and before anybody works on them.
    let with_it = fs::read_to_string(&settings).unwrap();
    fs::write(&gone, with_it.replace(fast, "")).unwrap();
    let held_up = resume(&lab, &key);
    assert!(held_up.contains("no profile fast"), "{held_up}");
    assert!(held_up.contains("yw run resume"), "{held_up}");
    assert_eq!(lab.calls("implement"), 1);
    let standing = kept(&lab, &item, &key).standing;
    assert_eq!(
        (standing.state, standing.held_up),
        (RunState::Implementing, true)
    );

    fs::write(&settings, with_it).unwrap();
    resume(&lab, &key);
    let args = |call: u32| fs::read_to_string(lab.bin.join(format!("implement-args-{call}")));
    let again = args(2).unwrap();
    for part in ["--model example-fast", "--resume s-1"] {
        assert!(again.contains(part), "no {part}: {again}");
    }
    assert_eq!(prompt(&lab, 2).matches("Keep the old button.").count(), 1);
    let head = published(&lab, &item);
    assert!(git(&lab.remote(), &["show", &format!("{head}:refund.rs")]).contains("keep_button"));
    let sessions = kept(&lab, &item, &key).sessions.unwrap();
    assert_eq!(sessions.all().len(), 1);
    let leads = &sessions.all()[0];
    assert_eq!(leads.agents.as_ref().map(ProfileName::as_str), Some("fast"));

    tell(&lab, &key, "And the label.");
    resume(&lab, &key);
    assert!(
        args(3).unwrap().contains("--model example-fast"),
        "it stays"
    );
}
