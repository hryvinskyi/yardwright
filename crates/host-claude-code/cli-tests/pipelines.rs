//! Runs that follow a pipeline of their own: which one a run follows, and what becomes of its work.

use super::checks::append;
use super::diagnostics::json;
use super::*;
use approvals::succeeded;

#[path = "answered.rs"]
pub(super) mod answered;
#[path = "approvals.rs"]
pub(super) mod approvals;

/// A bug: a failing test first. Its agent leaves the bug in the file with its first work.
const BUG: &str = r#"contract = 1
title = "A bug: a failing test first"
[[steps]]
name = "reproduce"
does = "work"
instructions = "Write one test that fails because of the bug."
[[steps]]
name = "red"
does = "checks"
run = [{ name = "new test", command = "@RED@" }]
expect = "fail"
[[steps]]
name = "fix"
does = "work"
instructions = "Fix the bug so that the test passes."
[[steps]]
name = "checks"
does = "checks"
"#;

const REVIEW: &str = "[[steps]]\nname = \"review\"\ndoes = \"review\"\n";

/// Work that no other agent reads.
pub(super) const QUICK: &str = "contract = 1\ntitle = \"No review\"\n\
    [[steps]]\nname = \"write\"\ndoes = \"work\"\n\
    [[steps]]\nname = \"checks\"\ndoes = \"checks\"\n";

/// The row that leads the items with the label `bug` to the pipeline `quick`.
pub(super) const BUGS_ARE_QUICK: &str = "[[run.pipelines]]\nlabel = 'bug'\nuse = 'quick'\n";

/// Puts `description` where the pipeline `name` of the lab's checkout is described.
pub(super) fn describe(lab: &Lab, name: &str, description: &str) {
    write(
        &lab.api,
        &format!(".git/yw/pipelines/{name}.toml"),
        description,
    );
}

/// Has the run settings say `line` of every run.
pub(super) fn every_run(lab: &Lab, line: &str) {
    let path = lab.api.join(".git/yw/run.toml");
    let settings = fs::read_to_string(&path).unwrap();
    fs::write(
        path,
        settings.replacen("[run]", &format!("[run]\n{line}"), 1),
    )
    .unwrap();
}

/// Gives the issue `number` these labels, a line each.
pub(super) fn labelled(lab: &Lab, number: u32, labels: &str) {
    fs::write(lab.bin.join(format!("labels-{number}")), labels).unwrap();
}

/// The issues whose labels GitHub was asked for.
fn asked_for_labels(lab: &Lab) -> Vec<String> {
    let calls = lab.calls_of("forge").replace("-calls", "");
    let calls = calls.lines().filter(|call| {
        let issue = call.rsplit_once("/issues/").map(|(_, issue)| issue);
        issue.is_some_and(|issue| issue.parse::<u32>().is_ok())
    });
    calls.map(str::to_owned).collect()
}

/// Checks that the run asked for was refused before it took or made anything, and answers why.
fn refused(lab: &Lab, item: &str, asked: &std::process::Output) -> String {
    let why = text(&asked.stderr);
    assert!(!asked.status.success(), "{}", text(&asked.stdout));
    assert_eq!(lab.item_json(item)["claim"], Value::Null, "{why}");
    assert_eq!(run_directories(lab), 0, "{why}");
    why
}

fn run_directories(lab: &Lab) -> usize {
    let projects = fs::read_dir(lab.root.path().join("alice/state/runs"));
    let projects = projects.into_iter().flatten().flatten();
    projects
        .flat_map(|project| fs::read_dir(project.path()).into_iter().flatten())
        .count()
}

/// Checks that the run came to its pull request, which nobody but its checks judged.
fn published_unreviewed(lab: &Lab, ran: &std::process::Output) {
    let out = text(&ran.stdout);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert!(out.contains("waits for you on acme/api#7"), "{out}");
    let body = fs::read_to_string(lab.bin.join("body")).unwrap();
    assert!(body.contains("No independent review was made."), "{body}");
    assert_eq!(lab.calls("review"), 0);
}

#[test]
fn a_bug_is_shown_by_a_failing_test_before_it_is_fixed_and_the_pull_request_has_both_commits() {
    let lab = lab(true);
    let calls = lab.bin.join("claude-calls");
    let red = format!(
        "echo red >> '{}'; grep -q skip_zero refund.rs",
        calls.display()
    );
    let bug = BUG.replace("@RED@", &red);
    describe(&lab, "bug", &format!("{bug}{REVIEW}"));
    let still_there = "fn refund() { charge() } // a refund of zero is charged\n";
    fs::write(lab.bin.join("writes-1"), still_there).unwrap();
    let item = lab.item(301, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item, "--pipeline", "bug"]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let out = text(&ran.stdout);
    assert!(out.contains("waits for you on acme/api#7"), "{out}");

    assert_eq!(
        lab.calls_of("claude"),
        "implement\nred\nimplement\nreview\n"
    );
    let told = |call: u32| {
        let prompt = lab.bin.join(format!("implement-prompt-{call}"));
        let prompt = fs::read_to_string(prompt).unwrap();
        let says = |words: &str| prompt.contains(words);
        (says("Write one test"), says("Fix the bug"))
    };
    assert_eq!((told(1), told(2)), ((true, false), (false, true)));
    let commits = format!("main..{}", lab.branch(&item));
    let commits = git(&lab.remote(), &["rev-list", "--count", &commits]);
    assert_eq!(commits.trim(), "2");
}

#[test]
fn a_pipeline_without_a_review_needs_no_reviewer_and_says_that_nobody_reviewed_its_work() {
    let lab = lab(true);
    every_run(&lab, "reviewer = 'nobody'");
    let checked = lab.bin.join("checked");
    append(
        &lab,
        &format!(
            "[[run.checks]]\nname = 'count'\ncommand = 'echo checked >> \"{}\"'\n",
            checked.display()
        ),
    );
    describe(&lab, "quick", QUICK);
    let item = lab.item(302, "Skip refunds of zero");
    let usual = lab.yw(&["run", &item]);
    let why = refused(&lab, &item, &usual);
    assert!(why.contains("name the program nobody"), "{why}");

    let ran = lab.yw(&["run", &item, "--pipeline", "quick"]);
    published_unreviewed(&lab, &ran);
    assert_eq!(fs::read_to_string(checked).unwrap(), "checked\n");

    fs::write(lab.bin.join("state"), "MERGED").unwrap();
    report_merge(&lab);
    let settled = lab.yw(&["run", "status"]);
    assert!(settled.status.success(), "{}", text(&settled.stderr));
    let done = lab.item_json(&item).to_string();
    assert!(
        done.contains("2 required checks passed. No independent review was made."),
        "{done}"
    );
}

#[test]
fn a_description_no_run_can_follow_starts_none_and_is_told_by_its_file_its_step_and_the_rule() {
    let lab = lab(true);
    let unjudged = QUICK.replace("does = \"checks\"", "does = \"review\"");
    describe(&lab, "unjudged", &unjudged);
    let item = lab.item(303, "Skip refunds of zero");
    let asked = lab.yw(&["run", &item, "--pipeline", "unjudged"]);
    let why = refused(&lab, &item, &asked);
    assert!(why.contains("pipelines/unjudged.toml"), "{why}");
    assert!(
        why.contains("step 'write': a step of checks comes right after each step that does work"),
        "{why}"
    );
}

#[test]
fn a_run_goes_on_by_the_pipeline_it_began_with_whatever_became_of_its_file_and_the_settings() {
    let lab = lab(true);
    let crash = lab.bin.join("crash-red");
    fs::write(&crash, "").unwrap();
    let red = format!(
        "if [ -f '{0}' ]; then rm '{0}'; kill -9 $PPID; fi; grep -q skip_zero refund.rs",
        crash.display()
    );
    describe(&lab, "bug", &BUG.replace("@RED@", &red));
    every_run(&lab, "reviewer = 'nobody'");
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    fs::write(lab.bin.join("writes-2"), "fn refund() { charge(0) }\n").unwrap();
    let item = lab.item(304, "Skip refunds of zero");
    let asked = lab.yw(&["run", &item, "--pipeline", "bug"]);
    assert!(asked.status.success(), "{}", text(&asked.stderr));
    let key = Lab::key(&asked);

    describe(&lab, "bug", &BUG.replace("@RED@", "true"));
    let changed = text(&lab.yw(&["run", "pipelines", "diff", "bug"]).stdout);
    assert!(
        changed.contains("+ run = [{ name = \"new test\", command = \"true\" }]"),
        "{changed}"
    );
    fs::remove_file(lab.api.join(".git/yw/pipelines/bug.toml")).unwrap();
    let began_with = text(&lab.yw(&["run", "pipelines", "versions", "bug", "1"]).stdout);
    assert_eq!(began_with, BUG.replace("@RED@", &red));
    every_run(&lab, "pipeline = 'gone'");
    append(&lab, BUGS_ARE_QUICK);
    append(&lab, "[[run.pipelines]]\nlabel = 'BUG'\nuse = 'gone'\n");
    let refused = text(&lab.yw(&["run", &item]).stderr);
    let preflight = text(&lab.yw(&["run", "preflight"]).stdout);
    assert!(
        preflight.contains("Run settings blocked (invalid_run_settings)"),
        "{preflight}"
    );
    for told in [refused, preflight] {
        assert!(
            told.contains("another row has a label that reads the same as 'BUG'"),
            "{told}"
        );
    }
    let cut_short = lab.yw(&["run", "answer", &key, "No fee: skip it."]);
    assert!(!cut_short.status.success());
    assert!(!crash.exists(), "{}", text(&cut_short.stderr));
    published_unreviewed(&lab, &lab.yw(&["run", "resume", &key]));

    fs::write(
        lab.bin.join("writes-4"),
        "fn refund() { skip_zero(); log() }\n",
    )
    .unwrap();
    let told = lab.yw(&["run", "tell", &key, "Log it too."]);
    assert!(told.status.success(), "{}", text(&told.stderr));
    published_unreviewed(&lab, &lab.yw(&["run", "resume", &key]));
    let pushed = format!("{}:refund.rs", lab.branch(&item));
    assert!(git(&lab.remote(), &["show", &pushed]).contains("log()"));

    let fix = |call: u32| {
        let prompt = lab.bin.join(format!("implement-prompt-{call}"));
        let prompt = fs::read_to_string(prompt).unwrap();
        prompt.contains("Fix the bug")
    };
    assert_eq!([1, 2, 3, 4].map(fix), [false, false, true, true]);
    assert_eq!(asked_for_labels(&lab), [""; 0]);
}

#[test]
fn a_label_of_the_issue_leads_its_run_to_a_pipeline_in_place_of_the_one_for_every_run() {
    let lab = lab(true);
    describe(&lab, "quick", QUICK);
    every_run(&lab, "pipeline = 'gone'");
    append(&lab, BUGS_ARE_QUICK);
    let elsewhere = "gh:acme/web#305";
    let created = lab.yw(&["new", elsewhere, "--title", "Skip refunds of zero"]);
    assert!(created.status.success(), "{}", text(&created.stderr));
    labelled(&lab, 305, "help wanted\nBug\n");
    published_unreviewed(&lab, &lab.yw(&["run", elsewhere]));
    assert_eq!(asked_for_labels(&lab), ["GET repos/acme/web/issues/305"]);
}

#[test]
fn the_labels_of_the_items_beside_it_lead_a_run_nowhere() {
    let lab = lab(true);
    describe(&lab, "quick", QUICK);
    every_run(&lab, "pipeline = 'quick'");
    append(&lab, "[[run.pipelines]]\nlabel = 'bug'\nuse = 'gone'\n");
    let beside = lab.item(306, "Show the fee");
    labelled(&lab, 306, "bug\n");
    let claimed = lab.yw(&["claim", &beside]);
    assert!(claimed.status.success(), "{}", text(&claimed.stderr));
    let created = lab.yw(&["new", "Skip refunds of zero", "--json"]);
    let created: Value = serde_json::from_slice(&created.stdout).unwrap();
    let local = created["item"]["id"].to_string();
    published_unreviewed(&lab, &lab.yw(&["run", &local, "--related", &beside]));
    assert_eq!(asked_for_labels(&lab), [""; 0]);
}

#[test]
fn a_label_in_yw_leads_a_run_too_and_github_is_asked_only_while_its_answer_can_change_the_pipeline()
{
    let lab = lab(true);
    describe(&lab, "quick", QUICK);
    append(&lab, "[[run.pipelines]]\nlabel = 'bug'\nuse = 'gone'\n");
    append(&lab, "[[run.pipelines]]\nlabel = 'docs'\nuse = 'quick'\n");
    for label in ["bug", "docs"] {
        let made = lab.yw(&["label", label]);
        assert!(made.status.success(), "{}", text(&made.stderr));
    }
    let mark = |item: &str, label: &str| {
        let marked = lab.yw(&["edit", item, "--label", label, "--reason", "triage"]);
        assert!(marked.status.success(), "{}", text(&marked.stderr));
    };

    let second = lab.item(310, "Say what a refund is");
    mark(&second, "docs");
    let why = refused(&lab, &second, &lab.yw(&["run", &second]));
    assert!(why.contains("gh:acme/api#310 can choose"), "{why}");
    labelled(&lab, 310, "bug\n");
    let why = refused(&lab, &second, &lab.yw(&["run", &second]));
    assert!(why.contains("no pipeline gone"), "{why}");
    assert_eq!(asked_for_labels(&lab).len(), 2);

    let first = lab.item(311, "Skip refunds of zero");
    mark(&first, "bug");
    let why = refused(&lab, &first, &lab.yw(&["run", &first]));
    assert!(why.contains("no pipeline gone"), "{why}");
    let created = lab.yw(&["new", "Say what a fee is", "--label", "docs", "--json"]);
    let created: Value = serde_json::from_slice(&created.stdout).unwrap();
    let local = created["item"]["id"].to_string();
    published_unreviewed(&lab, &lab.yw(&["run", &local]));
    assert_eq!(asked_for_labels(&lab).len(), 2, "neither had to be asked");
}

#[test]
fn where_nothing_can_be_published_a_run_begins_only_to_answer_and_from_a_base_that_is_there() {
    let lab = answered::without_a_remote();
    describe(&lab, "quick", QUICK);
    append(&lab, BUGS_ARE_QUICK);
    append(
        &lab,
        "[[run.pipelines]]\nlabel = 'question'\nuse = 'research'\n",
    );
    let new = |label: &str| {
        succeeded(&lab.yw(&["label", label]));
        let title = "Why is the bill a cent off?";
        let created = succeeded(&lab.yw(&["new", title, "--label", label, "--json"]));
        let created: Value = serde_json::from_str(&created).unwrap();
        created["item"]["id"].to_string()
    };
    let (bug, question) = (new("bug"), new("question"));
    for asked in [
        &["run", &bug][..],
        &["run", &question, "--pipeline", "quick"],
    ] {
        let why = refused(&lab, asked[1], &lab.yw(asked));
        assert!(why.contains("one GitHub push URL"), "{asked:?}: {why}");
    }

    let path = lab.api.join(".git/yw/run.toml");
    let settings = fs::read_to_string(&path).unwrap();
    let has_no = |base: &str| {
        let named = format!("base = \"{base}\"");
        fs::write(&path, settings.replacen("base = \"main\"", &named, 1)).unwrap();
        let why = refused(&lab, &question, &lab.yw(&["run", &question]));
        for part in [
            &format!("name {base} as the base"),
            "add --base <BRANCH> to the command",
        ] {
            assert!(why.contains(part), "{why}");
        }
    };
    for base in ["origin/main", "HEAD", "refs/heads/main", "main~0"] {
        has_no(base);
    }
    let preflight = json(&lab.yw(&["run", "preflight", "--json"]));
    assert_eq!(preflight["base"]["code"], "base_is_no_branch");
    let why = preflight["base"]["why"].as_str().unwrap();
    assert!(why.contains("name main~0 as the base"), "{why}");
    let remote = lab.remote();
    git(
        &lab.api,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    has_no("origin/HEAD");
    git(&lab.api, &["remote", "remove", "origin"]);
    let ran = succeeded(&lab.yw(&["run", &question, "--base", "main"]));
    assert!(ran.contains("answered in a note on its item"), "{ran}");
}

#[test]
fn labels_that_cannot_be_read_start_no_run_and_a_pipeline_named_by_hand_asks_for_none() {
    let lab = lab(true);
    describe(&lab, "quick", QUICK);
    append(&lab, BUGS_ARE_QUICK);
    let item = lab.item(307, "Skip refunds of zero");
    let why = refused(&lab, &item, &lab.yw(&["run", &item]));
    for part in ["gh:acme/api#307", "HTTP 404", "--pipeline"] {
        assert!(why.contains(part), "{why}");
    }
    assert_eq!(asked_for_labels(&lab).len(), 1);

    published_unreviewed(&lab, &lab.yw(&["run", &item, "--pipeline", "quick"]));
    assert_eq!(asked_for_labels(&lab).len(), 1);
}

#[test]
fn a_label_that_leads_to_no_description_stops_the_runs_of_its_issues_alone() {
    let lab = lab(true);
    append(&lab, BUGS_ARE_QUICK);
    let bug = lab.item(308, "Skip refunds of zero");
    labelled(&lab, 308, "bug\n");
    let why = refused(&lab, &bug, &lab.yw(&["run", &bug]));
    assert!(why.contains("no pipeline quick"), "{why}");
    assert!(why.contains("quick.toml does not exist"), "{why}");

    let other = lab.item(309, "Skip refunds of zero");
    labelled(&lab, 309, "");
    let ran = lab.yw(&["run", &other]);
    let out = text(&ran.stdout);
    assert!(out.contains("waits for you on acme/api#7"), "{out}");
    assert_eq!(lab.calls("review"), 1);
}
