//! `yw run --from`: a run that begins from the work another run of its member left.

use std::path::Path;

use super::super::run_reports;
use super::*;

/// Has the n-th work of the agent add `more.rs`, on top of whatever is there.
fn adds_more(lab: &Lab, n: u32) {
    let does = "echo 'fn more() {}' > more.rs\n";
    fs::write(lab.bin.join(format!("does-{n}")), does).unwrap();
}

/// The commit at the tip of `branch` in the repository at `dir`.
fn tip(dir: &Path, branch: &str) -> String {
    let name = format!("refs/heads/{branch}");
    git(dir, &["rev-parse", &name]).trim().to_owned()
}

/// A run stopped before it published anything, whose agent had written the fix: its key.
fn stopped(lab: &Lab, item: &str) -> String {
    let key = at_work(lab, item);
    let stop = lab.yw(&["run", "stop", &key]);
    assert!(stop.status.success(), "{}", text(&stop.stderr));
    fs::remove_file(lab.bin.join("hang-implement")).unwrap();
    key
}

#[test]
fn a_run_from_one_whose_pull_request_is_open_proposes_only_its_own_work_to_that_branch() {
    let lab = lab(true);
    // The remote of the address that the checkout names is the one of the lab.
    let fetched = format!(
        "if [ \"$3 $5\" = 'fetch origin' ]; then exec /usr/bin/git -C \"$2\" fetch --quiet '{}' \"+refs/heads/$6:refs/remotes/origin/$6\"; fi\n",
        lab.remote().display()
    );
    before_git(&lab, &fetched);
    let (first, _) = new_item(&lab, 261);
    let (second, _) = new_item(&lab, 262);
    let ran = lab.yw(&["run", &first]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let key = Lab::key(&ran);
    let theirs = lab.branch(&first);
    // Work that its pull request does not show stands on the same branch here.
    let files = format!("{theirs}^{{tree}}");
    let unshown = git(
        &lab.api,
        &["commit-tree", "-p", &theirs, "-m", "not shown", &files],
    );
    let name = format!("refs/heads/{theirs}");
    git(&lab.api, &["update-ref", &name, unshown.trim()]);

    adds_more(&lab, 2);
    let ran = lab.yw(&["run", &second, "--from", &key]);
    let said = format!("{}{}", text(&ran.stdout), text(&ran.stderr));
    assert!(said.contains("waits for you on acme/api#8"), "{said}");
    let opened = fs::read_to_string(lab.bin.join("opened")).unwrap();
    assert_eq!(opened, format!("{theirs} ready"));
    let only = format!("{theirs}..{}", lab.branch(&second));
    let new = git(
        &lab.remote(),
        &["log", "--name-only", "--format=tformat:commit", &only],
    );
    let new: Vec<_> = new.split_whitespace().collect();
    assert_eq!(new, ["commit", "more.rs"]);

    let report = run_reports::kept(&lab, &second, &Lab::key(&ran));
    let began = serde_json::to_value(report.began).unwrap();
    assert_eq!(began, json!({"from": {"run": key}}));
}

#[test]
fn a_run_from_one_that_ended_without_a_pull_request_goes_on_from_its_commits_on_a_new_branch() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (reference, _) = new_item(&lab, 263);
    let key = stopped(&lab, &reference);
    let theirs = lab.branch(&reference);
    let left = tip(&lab.api, &theirs);

    fs::write(lab.bin.join("does-2"), "true\n").unwrap();
    let ran = lab.yw(&["run", &reference, "--from", &key]);
    let said = text(&ran.stdout);
    assert!(said.contains("it added no commit to the work"), "{said}");
    assert_eq!(lab.creates(), 0);
    let shown = git(&lab.remote(), &["for-each-ref", "refs/heads/alice"]);
    assert_eq!(shown, "");
    assert_eq!(lab.item_json(&reference)["claim"], Value::Null);

    adds_more(&lab, 3);
    let ran = lab.yw(&["run", &reference, "--from", &key, "--branch", "alice/again"]);
    let said = format!("{}{}", text(&ran.stdout), text(&ran.stderr));
    assert!(said.contains("waits for you on acme/api#7"), "{said}");
    let opened = fs::read_to_string(lab.bin.join("opened")).unwrap();
    assert_eq!(opened, "main ready");
    let new = git(
        &lab.remote(),
        &["rev-list", "alice/again", &format!("^{left}")],
    );
    assert_eq!(new.lines().count(), 1);
    let fix = git(&lab.remote(), &["show", "alice/again:refund.rs"]);
    assert!(fix.contains("skip_zero"), "{fix}");
    assert_eq!(tip(&lab.api, &theirs), left);
}

#[test]
fn work_of_another_run_that_cannot_be_had_is_refused_by_its_reason_and_leaves_nothing_of_the_start()
{
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (first, item) = new_item(&lab, 264);
    let (second, _) = new_item(&lab, 265);
    let refused = |key: &str, why: &str| {
        let (kept, trees) = (runs(&lab), git(&lab.api, &["worktree", "list"]));
        let ran = lab.yw(&["run", &second, "--from", key]);
        assert!(!ran.status.success(), "{}", text(&ran.stdout));
        let says = text(&ran.stderr);
        assert!(says.contains(key) && says.contains(why), "{says}");
        assert_eq!(runs(&lab), kept, "{why}");
        assert_eq!(git(&lab.api, &["worktree", "list"]), trees, "{why}");
        assert_eq!(lab.item_json(&second)["claim"], Value::Null, "{why}");
    };
    refused("r-0123456789ab", "There is no run");

    let key = at_work(&lab, &first);
    refused(&key, "has not ended and shows nothing yet");

    let stop = lab.yw(&["run", "stop", &key]);
    assert!(stop.status.success(), "{}", text(&stop.stderr));
    // What another clone has by that name need not be the work of this run.
    let clone = lab.root.path().join("again");
    let copied = Command::new("cp")
        .arg("-R")
        .args([&lab.api, &clone])
        .status();
    assert!(copied.unwrap().success());
    let mut there = lab.process(&["run", &second, "--from", &key]);
    let there = there.current_dir(&clone).output().unwrap();
    let says = text(&there.stderr);
    assert!(!there.status.success(), "{}", text(&there.stdout));
    let api = fs::canonicalize(&lab.api).unwrap();
    assert!(says.contains(api.to_str().unwrap()), "{says}");

    let theirs = lab.branch(&first);
    git(&lab.api, &["branch", "-f", &theirs, "main"]);
    refused(&key, "holds no commit that its base does not have");
    git(&lab.api, &["branch", "-D", &theirs]);
    refused(&key, "is not in this checkout");

    let newer = json!({
        "contract": 4, "run": key, "item": item, "state": "stopped", "pipeline": "bug",
    });
    fs::write(lab.journal(&key), newer.to_string()).unwrap();
    refused(&key, "needs a newer yw");
    assert_eq!(lab.calls("implement"), 1);
}
