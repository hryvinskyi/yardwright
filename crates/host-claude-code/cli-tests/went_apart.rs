//! A run whose open pull request and it went apart: work that is not shown there, another base, and
//! commits of others.

use std::fs;

use yw_domain::run::drift::ToldDrift;

use super::told_again::{resume, tell};
use super::{Lab, git, kept, published, said, text, watched};

pub(in super::super) const REVISE: &str = r#"{"verdict":"revise","findings":[{"file":"refund.rs","line":1,"problem":"The receipt has no date."}]}"#;

/// What the last report says went apart.
pub(in super::super) fn drift(lab: &Lab, item: &str, key: &str) -> ToldDrift {
    kept(lab, item, key)
        .drift
        .map_or_else(ToldDrift::default, Into::into)
}

/// What a command of `yw run` prints that goes well.
#[track_caller]
fn done(lab: &Lab, args: &[&str]) -> String {
    let ran = lab.yw(&[&["run"], args].concat());
    assert!(ran.status.success(), "{args:?}: {}", text(&ran.stderr));
    text(&ran.stdout)
}

/// What one says that is refused.
#[track_caller]
fn refused(lab: &Lab, args: &[&str]) -> String {
    let ran = lab.yw(&[&["run"], args].concat());
    assert!(!ran.status.success(), "{args:?}: {}", text(&ran.stdout));
    text(&ran.stderr)
}

/// How often the forge was asked for a write of this pull request.
fn changes(lab: &Lab) -> usize {
    let calls = fs::read_to_string(lab.bin.join("forge-calls")).unwrap();
    calls.matches("PATCH repos/acme/api/pulls/7").count()
}

pub(in super::super) fn goes_into(lab: &Lab) -> String {
    fs::read_to_string(lab.bin.join("retargeted")).unwrap_or_else(|_| "main".to_owned())
}

/// Commits `file` to `branch` of the checkout and of the forge.
pub(in super::super) fn branch_gets(lab: &Lab, branch: &str, file: &str) {
    git(&lab.api, &["switch", "-q", branch]);
    fs::write(lab.api.join(file), file).unwrap();
    for args in [
        &["add", file][..],
        &["commit", "-q", "-m", file],
        &["push", "-q", "origin", branch],
        &["switch", "-q", "main"],
    ] {
        git(&lab.api, args);
    }
}

/// Has the forge merge the branch `base` into the pull request of `item`, and answers what that shows then.
pub(in super::super) fn merged_on_the_forge(lab: &Lab, item: &str, base: &str) -> String {
    let branch = lab.branch(item);
    let forge = lab.root.path().join("forge");
    let add = ["worktree", "add", "-q", "--detach", forge.to_str().unwrap()];
    git(&lab.api, &[&add[..], &[&published(lab, item)]].concat());
    let by_the_forge = ["-c", "user.email=noreply@github.com"];
    let merge = ["merge", "-q", "--no-edit", base];
    git(&forge, &[&by_the_forge[..], &merge].concat());
    git(&forge, &["push", "-q", "origin", &format!("HEAD:{branch}")]);
    published(lab, item)
}

/// Has `release/2` begin here, on the forge too.
pub(in super::super) fn release_begins(lab: &Lab) {
    git(&lab.api, &["branch", "release/2"]);
    git(&lab.api, &["push", "-q", "origin", "release/2"]);
}

fn holds(lab: &Lab, commit: &str, file: &str) -> bool {
    let files = git(&lab.remote(), &["ls-tree", "--name-only", commit]);
    files.lines().any(|held| held == file)
}

/// Bob pushes a commit with `file` to the branch of the pull request.
pub(in super::super) fn by_hand(lab: &Lab, item: &str, file: &str) -> String {
    let desk = lab.root.path().join("desk");
    if !desk.exists() {
        let (remote, branch) = (lab.remote(), lab.branch(item));
        let clone = [
            "clone",
            "-q",
            "-b",
            &branch,
            remote.to_str().unwrap(),
            "desk",
        ];
        git(lab.root.path(), &clone);
        for (name, value) in [
            ("user.name", "Bob"),
            ("user.email", "bob@example.com"),
            ("commit.gpgsign", "false"),
        ] {
            git(&desk, &["config", name, value]);
        }
    }
    git(&desk, &["pull", "-q"]);
    fs::write(desk.join(file), file).unwrap();
    git(&desk, &["add", file]);
    git(&desk, &["commit", "-q", "-m", file]);
    git(&desk, &["push", "-q", "origin", "HEAD"]);
    published(lab, item)
}

#[test]
fn work_that_a_run_left_gets_into_its_pull_request_once_it_is_accepted_and_not_when_it_is_refused()
{
    let lab = watched("rounds = 1", "");
    fs::write(lab.bin.join("ci-wants"), "receipt").unwrap();
    let mended = "fn refund() { skip_zero(); receipt() }\n";
    fs::write(lab.bin.join("writes-2"), mended).unwrap();
    for refuses in ["finds-2", "finds-3"] {
        fs::write(lab.bin.join(refuses), REVISE).unwrap();
    }
    let item = lab.item(201, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let shown = published(&lab, &item);
    let left = git(&lab.api, &["rev-parse", &lab.branch(&item)]);
    assert_ne!(left.trim(), shown);
    assert!(drift(&lab, &item, &key).unpublished);

    let out = done(&lab, &["publish", &key]);
    assert!(out.contains("the review"), "{out}");
    assert_eq!(published(&lab, &item), shown);
    assert!(drift(&lab, &item, &key).unpublished);

    done(&lab, &["publish", &key]);
    assert_eq!(published(&lab, &item), left.trim());
    assert_eq!(said(&lab), [format!("/deploy {}", left.trim())]);
    assert_eq!(drift(&lab, &item, &key), ToldDrift::default());
    assert_eq!((lab.calls("implement"), lab.calls("review")), (2, 4));
    let nothing = refused(&lab, &["publish", &key]);
    assert!(nothing.contains("nothing to publish"), "{nothing}");
}

#[test]
fn a_pull_request_gets_another_base_with_its_content_checked_but_none_that_it_would_flood() {
    let lab = watched("", "");
    release_begins(&lab);
    for number in 1..=7 {
        branch_gets(&lab, "main", &format!("main-{number}.rs"));
    }
    let item = lab.item(202, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let before = published(&lab, &item);
    let to_release = ["retarget", &key, "--base", "release/2"];

    let why = refused(&lab, &to_release);
    assert!(why.contains("7 commits of main"), "{why}");
    let id = lab.item_json(&item)["item"]["id"].clone();
    let release = format!("yw release {id} and yw run {id} --base 'release/2'");
    assert!(why.contains(&release), "{why}");
    assert_eq!((published(&lab, &item), changes(&lab)), (before, 0));

    git(&lab.api, &["branch", "-f", "release/2", "main"]);
    branch_gets(&lab, "release/2", "release.rs");
    done(&lab, &to_release);
    let now = published(&lab, &item);
    assert!(holds(&lab, &now, "release.rs"));
    assert_eq!(goes_into(&lab), "release/2");
    assert_eq!((lab.calls("implement"), lab.calls("review")), (1, 2));
    assert_eq!(said(&lab).last(), Some(&format!("/deploy {now}")));
    let report = kept(&lab, &item, &key);
    assert_eq!(report.drift, None);
    let base = report.began.and_then(|began| began.base);
    assert_eq!(
        base.map(|base| base.to_string()).as_deref(),
        Some("release/2")
    );

    fs::write(
        lab.bin.join("writes-2"),
        "fn refund() { skip_zero(); keep_button() }\n",
    )
    .unwrap();
    tell(&lab, &key, "Keep the old button.");
    resume(&lab, &key);
    assert_ne!(published(&lab, &item), now, "it goes on in it");
}

#[test]
fn a_pull_request_goes_where_it_went_when_the_work_is_refused_with_the_new_base_in_it() {
    let lab = watched("rounds = 0", "");
    release_begins(&lab);
    branch_gets(&lab, "release/2", "release.rs");
    fs::write(lab.bin.join("finds-2"), REVISE).unwrap();
    let item = lab.item(203, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let before = published(&lab, &item);
    let changed = changes(&lab);

    let out = done(&lab, &["retarget", &key, "--base", "release/2"]);
    assert!(out.contains("fix rounds were spent"), "{out}");
    assert_eq!(
        (goes_into(&lab), changes(&lab)),
        ("main".to_owned(), changed)
    );
    assert_eq!(published(&lab, &item), before);
    let here = git(&lab.api, &["rev-parse", &lab.branch(&item)]);
    assert_eq!(here.trim(), before, "nothing of the new base stays");
    assert_eq!(drift(&lab, &item, &key), ToldDrift::default());
}

#[test]
fn a_run_cut_off_between_its_push_and_the_change_of_the_base_only_changes_the_base() {
    let lab = watched("", "");
    release_begins(&lab);
    branch_gets(&lab, "release/2", "release.rs");
    let item = lab.item(204, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let hook = lab.remote().join("hooks/post-receive");
    let pushes = lab.root.path().join("pushes");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(
        &hook,
        format!("#!/bin/sh\necho >> '{}'\n", pushes.display()),
    )
    .unwrap();
    super::make_runnable(&hook);
    fs::write(lab.bin.join("crash-before-retarget"), "").unwrap();
    let cut = lab.yw(&["run", "retarget", &key, "--base", "release/2"]);
    assert!(!cut.status.success(), "{}", text(&cut.stdout));
    let pushed = published(&lab, &item);
    assert!(holds(&lab, &pushed, "release.rs"));
    assert_eq!(goes_into(&lab), "main");

    resume(&lab, &key);
    assert_eq!(goes_into(&lab), "release/2");
    assert_eq!(published(&lab, &item), pushed);
    let pushes = fs::read_to_string(&pushes).unwrap();
    assert_eq!(pushes.lines().count(), 1, "it was pushed once");
    assert_eq!(lab.calls("review"), 2);
    let report = kept(&lab, &item, &key);
    assert_eq!(report.drift, None);
    let base = report.began.and_then(|began| began.base);
    assert_eq!(
        base.map(|base| base.to_string()).as_deref(),
        Some("release/2")
    );
}

#[test]
fn a_pull_request_whose_new_base_the_forge_refused_is_not_to_be_merged_until_it_is_given_by_hand() {
    let lab = watched("", "");
    release_begins(&lab);
    branch_gets(&lab, "release/2", "release.rs");
    let item = lab.item(207, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    fs::write(lab.bin.join("refuse-retarget"), "").unwrap();
    let to_release = ["retarget", &key, "--base", "release/2"];

    let out = done(&lab, &to_release);
    let pushed = published(&lab, &item);
    assert!(holds(&lab, &pushed, "release.rs"));
    assert_eq!(goes_into(&lab), "main");
    let command = format!("yw run retarget {key} --base 'release/2'");
    assert!(
        out.contains("Do not merge acme/api#7") && out.contains(&command),
        "{out}"
    );

    fs::write(lab.bin.join("retargeted"), "release/2").unwrap();
    done(&lab, &to_release);
    assert_eq!(published(&lab, &item), pushed);
    let report = kept(&lab, &item, &key);
    assert_eq!(report.drift, None);
    let base = report.began.and_then(|began| began.base);
    assert_eq!(
        base.map(|base| base.to_string()).as_deref(),
        Some("release/2")
    );
}

#[test]
fn what_is_asked_of_a_pull_request_and_refused_is_told_before_any_wait_for_its_checks() {
    let lab = watched("", "timeout = \"1s\"");
    fs::write(lab.bin.join("ci-slow"), "").unwrap();
    let item = lab.item(208, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let looks = || {
        let calls = fs::read_to_string(lab.bin.join("forge-calls")).unwrap();
        calls.matches("/check-runs?").count()
    };
    let before = looks();
    assert!(before > 0);

    let why = refused(&lab, &["retarget", &key, "--base", "nowhere"]);
    assert!(why.contains("nowhere"), "{why}");
    assert_eq!(looks(), before);

    fs::remove_file(lab.bin.join("ci-slow")).unwrap();
    let path = lab.api.join(".git/yw/run.toml");
    let settings = fs::read_to_string(&path).unwrap();
    fs::write(&path, settings.replace("timeout = \"1s\"", "")).unwrap();
    resume(&lab, &key);
    let head = published(&lab, &item);
    assert_eq!(said(&lab), [format!("/deploy {head}")]);
}

/// As happens to a pull request on the branch of another one that was merged as one commit.
#[test]
fn a_base_that_was_changed_on_the_forge_is_told_and_kept_to_once_that_is_agreed_to() {
    let lab = watched("", "");
    release_begins(&lab);
    branch_gets(&lab, "release/2", "release.rs");
    for number in 1..=2 {
        branch_gets(&lab, "main", &format!("main-{number}.rs"));
    }
    let item = lab.item(205, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    branch_gets(&lab, "main", "main-3.rs");
    merged_on_the_forge(&lab, &item, "main");
    fs::write(lab.bin.join("retargeted"), "release/2").unwrap();

    let out = done(&lab, &["status"]);
    let command = format!("yw run retarget {key} --base 'release/2'");
    assert!(out.contains(&command), "{out}");
    let elsewhere = ToldDrift {
        target: Some("release/2".parse().unwrap()),
        ..ToldDrift::default()
    };
    assert_eq!(
        drift(&lab, &item, &key),
        elsewhere,
        "the forge merged what it went into before, and nobody else did anything"
    );
    fs::write(
        lab.bin.join("writes-2"),
        "fn refund() { skip_zero(); keep_button() }\n",
    )
    .unwrap();
    tell(&lab, &key, "Keep the old button.");
    let why = refused(&lab, &["resume", &key]);
    assert!(why.contains(&command), "{why}");

    let changed = changes(&lab);
    let out = done(&lab, &["retarget", &key, "--base", "release/2"]);
    assert!(out.contains("3 commits of main"), "{out}");
    let log = done(&lab, &["log", &key]);
    assert!(log.contains("3 commits of main"), "{log}");
    let now = published(&lab, &item);
    assert!(holds(&lab, &now, "release.rs"));
    assert_eq!(drift(&lab, &item, &key), ToldDrift::default());
    let calls = fs::read_to_string(lab.bin.join("forge-calls")).unwrap();
    assert!(calls.contains("PATCH"), "its text is renewed: {calls}");
    let shown = git(&lab.remote(), &["show", &format!("{now}:refund.rs")]);
    assert!(shown.contains("keep_button"), "it goes on in it: {shown}");
    assert_eq!(
        changes(&lab),
        changed + 2,
        "both commits renew its text, and its base is left as it is"
    );
}

#[test]
fn a_run_goes_on_from_the_commit_of_others_that_its_person_agreed_to_and_from_no_later_one() {
    let lab = watched("", "");
    let item = lab.item(206, "Skip refunds of zero");
    let key = Lab::key(&lab.yw(&["run", &item]));
    let first = by_hand(&lab, &item, "one.rs");
    fs::write(
        lab.bin.join("writes-2"),
        "fn refund() { skip_zero(); keep_button() }\n",
    )
    .unwrap();
    tell(&lab, &key, "Keep the old button.");
    let why = refused(&lab, &["resume", &key]);
    let agree = format!("yw run go-on-from {key} {first}");
    assert!(why.contains(&agree), "{why}");
    let seen = drift(&lab, &item, &key).head;
    assert_eq!(seen.map(|head| head.to_string()), Some(first.clone()));

    let second = by_hand(&lab, &item, "two.rs");
    let why = refused(&lab, &["go-on-from", &key, &first]);
    assert!(why.contains(&second), "{why}");
    assert_eq!(lab.calls("review"), 1);

    let short: String = second.chars().take(12).collect();
    let why = refused(&lab, &["go-on-from", &key, &short]);
    assert!(why.contains("in full"), "{why}");
    done(&lab, &["go-on-from", &key, &second]);
    assert_eq!(
        (lab.calls("implement"), lab.calls("review")),
        (2, 3),
        "it looked at the commit first, and then worked on what waited"
    );
    assert_eq!(drift(&lab, &item, &key), ToldDrift::default());
    let body = || fs::read_to_string(lab.bin.join("body")).unwrap();
    let now = published(&lab, &item);
    assert_ne!(now, second);
    git(
        &lab.remote(),
        &["merge-base", "--is-ancestor", &second, &now],
    );
    assert!(
        body().contains(&format!("Checked commit `{now}`")),
        "{}",
        body()
    );

    let third = by_hand(&lab, &item, "three.rs");
    tell(&lab, &key, "And the label.");
    let why = refused(&lab, &["resume", &key]);
    assert!(why.contains(&third), "{why}");
}
