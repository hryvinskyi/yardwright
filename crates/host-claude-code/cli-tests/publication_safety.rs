use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use super::{Lab, git, lab, text};

fn add_settings(lab: &Lab, text: &str) {
    let path = lab.api.join(".git/yw/run.toml");
    let settings = fs::read_to_string(&path).unwrap();
    fs::write(path, format!("{settings}\n{text}")).unwrap();
}

#[test]
fn restarted_publication_requires_evidence_again_before_the_first_push() {
    let lab = lab(true);
    let evidence = lab.bin.join("approved");
    fs::write(&evidence, "").unwrap();
    add_settings(
        &lab,
        &format!(
            "[[run.before_push]]\nname = 'release evidence'\ncommand = \"test -f '{}'\"\n",
            evidence.display()
        ),
    );
    let item = lab.item(91, "Skip refunds of zero");
    fs::write(lab.bin.join("crash-before-push"), "").unwrap();
    let ran = lab.yw(&["run", &item]);
    assert!(!ran.status.success(), "{}", text(&ran.stdout));
    let key = Lab::key(&ran);
    let branch = lab.branch(&item);
    assert!(git(&lab.remote(), &["branch", "--list", &branch]).is_empty());
    fs::remove_file(evidence).unwrap();

    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert!(
        git(&lab.remote(), &["branch", "--list", &branch]).is_empty(),
        "{}",
        text(&resumed.stdout)
    );
    assert!(text(&resumed.stdout).contains("release evidence"));
    assert_eq!((lab.creates(), lab.calls("review")), (0, 1));
}

#[test]
fn an_already_pushed_commit_cannot_open_its_first_pr_after_the_remote_base_changes() {
    let lab = lab(true);
    let item = lab.item(92, "Skip refunds of zero");
    fs::write(lab.bin.join("block-create-checkpoint"), "").unwrap();
    let ran = lab.yw(&["run", &item]);
    assert!(!ran.status.success(), "{}", text(&ran.stderr));
    let key = Lab::key(&ran);
    let branch = lab.branch(&item);
    let remote = lab.remote();
    let pushed = git(&remote, &["rev-parse", &branch]);
    let base = git(&remote, &["rev-parse", "main"]);
    let tree = git(&remote, &["rev-parse", "main^{tree}"]);
    let advanced = git(
        &remote,
        &[
            "-c",
            "user.name=Bob",
            "-c",
            "user.email=bob@example.com",
            "-c",
            "commit.gpgsign=false",
            "commit-tree",
            tree.trim(),
            "-p",
            base.trim(),
            "-m",
            "Move the base",
        ],
    );
    git(
        &remote,
        &[
            "update-ref",
            "refs/heads/main",
            advanced.trim(),
            base.trim(),
        ],
    );
    let journal = fs::read_to_string(lab.bin.join("blocked-journal")).unwrap();
    fs::remove_dir(&journal).unwrap();
    fs::rename(format!("{journal}.saved"), &journal).unwrap();

    let resumed = lab.yw(&["run", "resume", &key]);
    assert_eq!(lab.creates(), 0, "{}", text(&resumed.stdout));
    assert!(text(&resumed.stdout).contains("fresh checks and review"));
    assert_eq!(git(&remote, &["rev-parse", &branch]), pushed);
    let status = text(&lab.yw(&["run", "status"]).stdout);
    let left = format!(
        "its branch {branch} is at the remote with commit {}",
        pushed.trim()
    );
    assert!(status.contains(&left), "{status}");
}

#[test]
fn resuming_a_finished_handoff_clears_its_old_failure_and_preserves_a_settlement_wait() {
    let lab = lab(true);
    add_settings(&lab, "[run.labels]\npr = 'factory'\n");
    let item = lab.item(93, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let key = Lab::key(&ran);
    assert!(text(&ran.stdout).contains("waits for you on"));
    let path = lab.journal(&key);
    let completed: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(completed["labeled"], true);
    for (code, expected) in [
        ("forge_refused", Value::Null),
        ("merge_report_pending", json!("merge_report_pending")),
    ] {
        let mut interrupted = completed.clone();
        interrupted["pending"] =
            json!({"code": code, "http_status": null, "retry_after_seconds": null});
        fs::write(&path, serde_json::to_vec(&interrupted).unwrap()).unwrap();
        let resumed = lab.yw(&["run", "resume", &key]);
        assert!(resumed.status.success(), "{}", text(&resumed.stderr));
        let record: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            record["pending"]["code"],
            expected,
            "{}",
            text(&resumed.stdout)
        );
    }
}

#[test]
fn an_existing_checked_head_still_needs_evidence_for_the_first_pull() {
    let lab = lab(true);
    add_settings(
        &lab,
        "[[run.before_push]]\nname = 'required proof'\ncommand = 'false'",
    );
    let item = lab.item(94, "Skip refunds of zero");
    fs::write(lab.bin.join("crash-before-push"), "").unwrap();
    let interrupted = lab.yw(&["run", &item]);
    assert!(!interrupted.status.success());
    let key = Lab::key(&interrupted);
    let branch = lab.branch(&item);
    git(&lab.api, &["push", "origin", &branch]);
    let resumed = lab.yw(&["run", "resume", &key]);
    let told = text(&resumed.stdout);
    assert_eq!(lab.creates(), 0, "{told}");
    let left = format!("its branch {branch} is at the remote with commit ");
    for part in ["required proof", &left] {
        assert!(told.contains(part), "{told}");
    }
}

#[test]
fn losing_a_related_claim_during_evidence_collection_stops_the_push() {
    let lab = lab(true);
    let waiting = lab.bin.join("waiting");
    let ready = lab.bin.join("ready");
    add_settings(
        &lab,
        &format!(
            "[[run.before_push]]\nname = 'evidence'\ncommand = \"touch '{}'; for i in $(seq 1 200); do test -e '{}' && exit 0; sleep 0.1; done; exit 1\"",
            waiting.display(),
            ready.display()
        ),
    );
    let primary = lab.item(95, "Skip refunds of zero");
    let related = lab.item(96, "Related work");
    assert!(lab.yw(&["claim", &related]).status.success());
    let mut driver = lab
        .process(&["run", &primary, "--related", &related])
        .spawn()
        .unwrap();
    let started = std::time::Instant::now();
    while !waiting.exists() && started.elapsed() < std::time::Duration::from_secs(30) {
        assert!(driver.try_wait().unwrap().is_none());
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(waiting.exists());
    assert!(lab.yw(&["release", &related]).status.success());
    fs::write(ready, "").unwrap();
    assert!(driver.wait().unwrap().success());
    assert!(git(&lab.remote(), &["branch", "--list", &lab.branch(&primary)]).is_empty());
    assert_eq!(lab.creates(), 0);
}

#[test]
fn a_pending_dispatch_charges_time_spent_confirming_the_push() {
    let lab = lab(true);
    let git_script = lab.bin.join("git");
    let original = fs::read_to_string(&git_script).unwrap();
    fs::write(
        &git_script,
        original.replacen(
            "case \"$ref\" in refs/heads/alice/*)",
            r#"case "$ref" in refs/heads/alice/*)
      if [ -n "$result" ]; then
        journal=$(find "$(dirname "$here")/alice/state/runs" -name run.json -type f | head -n1)
        cp "$journal" "$here/dispatch-start" || exit 2
        sleep 1
        touch "$here/paused"
        exit 1
      fi"#,
            1,
        ),
    )
    .unwrap();
    let item = lab.item(97, "Skip refunds of zero");
    let out = lab.yw(&["run", &item]);
    let path = lab.journal(&Lab::key(&out));
    let state: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(lab.bin.join("paused").exists());
    assert_eq!(lab.creates(), 0);
    let spent: time::Duration =
        serde_json::from_value(state["progress"]["run"]["spent"]["time"].clone()).unwrap();
    let before: Value =
        serde_json::from_slice(&fs::read(lab.bin.join("dispatch-start")).unwrap()).unwrap();
    let prior: time::Duration =
        serde_json::from_value(before["progress"]["run"]["spent"]["time"].clone()).unwrap();
    assert!(
        spent - prior >= time::Duration::SECOND,
        "dispatch charged {}",
        spent - prior
    );
    assert!(text(&out.stdout).contains("publication pending"));
    assert!(state["publication"].is_object());
    assert!(state["pending"].is_object());
    fs::write(git_script, original).unwrap();
    let resumed = lab.yw(&["run", "resume", &Lab::key(&out)]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert!(text(&resumed.stdout).contains("waits for you on"));
    assert_eq!((lab.creates(), lab.calls("review")), (1, 1));
}

#[test]
fn an_existing_branch_that_moves_during_evidence_collection_cannot_open_a_pull() {
    let lab = lab(true);
    let item = lab.item(98, "Skip refunds of zero");
    let branch = lab.branch(&item);
    add_settings(
        &lab,
        &format!(
            "[[run.before_push]]\nname = 'proof'\ncommand = \"git -C '{}' update-ref 'refs/heads/{}' refs/heads/main\"",
            lab.remote().display(),
            branch
        ),
    );
    fs::write(lab.bin.join("crash-before-push"), "").unwrap();
    let interrupted = lab.yw(&["run", &item]);
    assert!(!interrupted.status.success());
    let key = Lab::key(&interrupted);
    git(&lab.api, &["push", "origin", &branch]);
    let resumed = lab.yw(&["run", "resume", &key]);
    assert_eq!(
        git(&lab.remote(), &["rev-parse", &branch]),
        git(&lab.remote(), &["rev-parse", "main"])
    );
    assert_eq!(lab.creates(), 0, "{}", text(&resumed.stdout));
    assert!(text(&resumed.stdout).contains("publication pending"));
}

#[test]
fn the_create_checkpoint_includes_time_spent_confirming_the_push() {
    let lab = lab(true);
    let script = lab.bin.join("git");
    let git = fs::read_to_string(&script).unwrap();
    fs::write(
        &script,
        git.replacen(
            "case \"$ref\" in refs/heads/alice/*)",
            r#"case "$ref" in refs/heads/alice/*)
      if [ -n "$result" ] && [ ! -e "$here/before-confirmation" ]; then
        journal=$(find "$(dirname "$here")/alice/state/runs" -name run.json -type f | head -n1)
        cp "$journal" "$here/before-confirmation" || exit 2
        sleep 1
      fi"#,
            1,
        ),
    )
    .unwrap();
    fs::write(lab.bin.join("crash-before-create-reply"), "").unwrap();
    let item = lab.item(99, "Skip refunds of zero");
    let out = lab.yw(&["run", &item]);
    assert!(!out.status.success());
    let read = |path: PathBuf| -> time::Duration {
        let v: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        serde_json::from_value(v["progress"]["run"]["spent"]["time"].clone()).unwrap()
    };
    let charged = read(lab.journal(&Lab::key(&out))) - read(lab.bin.join("before-confirmation"));
    assert!(charged >= time::Duration::SECOND, "charged {charged}");
}

#[test]
fn the_final_base_and_branch_are_confirmed_in_one_remote_read() {
    let lab = lab(true);
    let item = lab.item(100, "Skip refunds of zero");
    let out = lab.yw(&["run", &item]);
    assert!(text(&out.stdout).contains("waits for you on"));
    let expected = format!("refs/heads/main refs/heads/{}", lab.branch(&item));
    assert_eq!(
        fs::read_to_string(lab.bin.join("paired-refs"))
            .unwrap()
            .trim(),
        expected
    );
}

#[test]
fn an_unreadable_destination_charges_the_initial_lookup_before_retry() {
    let lab = lab(true);
    let script = lab.bin.join("git");
    let original = fs::read_to_string(&script).unwrap();
    fs::write(
        &script,
        original.replacen(
            "case \"$ref\" in refs/heads/alice/*)",
            r#"case "$ref" in refs/heads/alice/*)
      journal=$(find "$(dirname "$here")/alice/state/runs" -name run.json -type f | head -n1)
      if [ -f "$journal" ] && grep -q '"state": "publishing"' "$journal"; then
        cp "$journal" "$here/initial-lookup" || exit 2
        sleep 1
        exit 1
      fi"#,
            1,
        ),
    )
    .unwrap();
    let item = lab.item(101, "Skip refunds of zero");
    let out = lab.yw(&["run", &item]);
    let key = Lab::key(&out);
    let read =
        |path: PathBuf| -> Value { serde_json::from_slice(&fs::read(path).unwrap()).unwrap() };
    let charged = |v: &Value| -> time::Duration {
        serde_json::from_value(v["progress"]["run"]["spent"]["time"].clone()).unwrap()
    };
    let before = read(lab.bin.join("initial-lookup"));
    let after = read(lab.journal(&key));
    assert!(after["publication"].is_null());
    assert!(after["pending"].is_object());
    assert!(charged(&after) - charged(&before) >= time::Duration::SECOND);
    assert_eq!(lab.creates(), 0);
    fs::write(script, original).unwrap();
    lab.server
        .delay_answers(std::time::Duration::from_millis(650));
    lab.server.refuse_response_once("GET", "/v1/status");
    let refused = lab.yw(&["run", "resume", &key]);
    assert!(
        text(&refused.stdout).contains("publication pending"),
        "{}",
        text(&refused.stdout)
    );
    let refused_state = read(lab.journal(&key));
    assert!(refused_state["publication"].is_null());
    assert!(refused_state["pending"].is_object());
    assert!(charged(&refused_state) - charged(&after) >= time::Duration::milliseconds(650));
    assert_eq!(lab.creates(), 0);
    lab.server
        .delay_answers(std::time::Duration::from_millis(650));
    fs::write(lab.bin.join("crash-before-push"), "").unwrap();
    let interrupted = lab.yw(&["run", "resume", &key]);
    assert!(!interrupted.status.success());
    lab.server.delay_answers(std::time::Duration::ZERO);
    let intent = read(lab.journal(&key));
    assert!(intent["publication"].is_object());
    assert!(charged(&intent) - charged(&refused_state) >= time::Duration::milliseconds(650));
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(text(&resumed.stdout).contains("waits for you on"));
    assert_eq!(lab.creates(), 1);
}

#[test]
fn a_changed_push_repository_during_evidence_blocks_publication() {
    for already_pushed in [false, true] {
        let lab = lab(true);
        let item = lab.item(102, "Skip refunds of zero");
        let branch = lab.branch(&item);
        let script = lab.bin.join("git");
        let original = fs::read_to_string(&script).unwrap();
        let original = original.replace(
            "  checkout=$2",
            r#"  if [ -e "$here/moved" ]; then touch "$here/read-wrong-destination"; fi
  checkout=$2"#,
        );
        fs::write(&script, original.replacen(
            "printf 'https://github.com/acme/api.git",
            "if [ -f \"$here/moved\" ]; then echo https://github.com/acme/mirror.git; exit 0; fi\n    printf 'https://github.com/acme/api.git",
            1,
        )).unwrap();
        add_settings(
            &lab,
            &format!(
                "[[run.before_push]]\nname = 'proof'\ncommand = \"touch '{}'\"",
                lab.bin.join("moved").display()
            ),
        );
        fs::write(lab.bin.join("crash-before-push"), "").unwrap();
        let interrupted = lab.yw(&["run", &item]);
        assert!(!interrupted.status.success());
        if already_pushed {
            git(&lab.api, &["push", "origin", &branch]);
        }
        let resumed = lab.yw(&["run", "resume", &Lab::key(&interrupted)]);
        assert!(!lab.bin.join("read-wrong-destination").exists());
        assert!(lab.bin.join("moved").exists());
        assert_eq!(lab.creates(), 0, "{}", text(&resumed.stdout));
        assert_eq!(
            !git(&lab.remote(), &["branch", "--list", &branch]).is_empty(),
            already_pushed
        );
        assert!(text(&resumed.stdout).contains("publication pending"));
        let retry = lab.yw(&["run", "resume", &Lab::key(&interrupted)]);
        assert!(!lab.bin.join("read-wrong-destination").exists());
        assert_eq!(lab.creates(), 0, "{}", text(&retry.stdout));
        assert_eq!(
            !git(&lab.remote(), &["branch", "--list", &branch]).is_empty(),
            already_pushed
        );
    }
}

#[test]
fn a_linked_tree_with_a_different_push_destination_cannot_publish() {
    let lab = lab(true);
    let item = lab.item(103, "Skip refunds of zero");
    let branch = lab.branch(&item);
    let other = lab.root.path().join("other.git");
    git(
        lab.root.path(),
        &["init", "--bare", other.to_str().unwrap()],
    );
    git(&lab.api, &["config", "extensions.worktreeConfig", "true"]);
    fs::write(lab.bin.join("crash-before-push"), "").unwrap();
    let interrupted = lab.yw(&["run", &item]);
    assert!(!interrupted.status.success());
    let key = Lab::key(&interrupted);
    let trees = git(&lab.api, &["worktree", "list", "--porcelain"]);
    let entry = trees
        .split("\n\n")
        .find(|s| s.contains(&format!("branch refs/heads/{branch}")))
        .unwrap();
    let tree = PathBuf::from(
        entry
            .lines()
            .next()
            .unwrap()
            .strip_prefix("worktree ")
            .unwrap(),
    );
    assert_ne!(tree, lab.api);
    git(
        &tree,
        &[
            "config",
            "--worktree",
            "remote.origin.pushurl",
            other.to_str().unwrap(),
        ],
    );
    let script = lab.bin.join("git");
    let original = fs::read_to_string(&script).unwrap();
    fs::write(
        &script,
        original.replacen(
            "  target=$(/usr/bin/git \"$@\") || exit \"$?\"",
            r#"  target=$(/usr/bin/git "$@") || exit "$?"
  if [ "$target" = "$(dirname "$here")/other.git" ]; then
    touch "$here/linked-other"
    echo https://github.com/acme/other.git
    exit 0
  fi"#,
            1,
        ),
    )
    .unwrap();
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(lab.bin.join("linked-other").exists());
    assert!(
        git(&other, &["branch", "--list", &branch]).is_empty(),
        "{}",
        text(&resumed.stdout)
    );
    assert!(git(&lab.remote(), &["branch", "--list", &branch]).is_empty());
    assert_eq!(lab.creates(), 0);
    assert!(text(&resumed.stdout).contains("publication pending"));
}

#[test]
fn interruption_during_claim_revalidation_keeps_the_whole_evidence_charge() {
    use std::time::{Duration, Instant};
    let lab = lab(true);
    let item = lab.item(104, "Skip refunds of zero");
    let script = lab.bin.join("git");
    let original = fs::read_to_string(&script).unwrap();
    let delay = r#"
here=$(cd "$(dirname "$0")" && pwd)
if [ -e "$here/test-setup" ] && [ ! -e "$here/setup-delayed" ] && [ ! -e "$here/waiting-proof" ]; then
  journal=$(find "$(dirname "$here")/alice/state/runs" -name run.json -type f | head -n1)
  if grep -q '"stage": "before_push"' "$journal"; then
    touch "$here/setup-delayed"
    sleep 1
  fi
fi
"#;
    fs::write(
        &script,
        original.replacen("#!/bin/sh", &format!("#!/bin/sh{delay}"), 1),
    )
    .unwrap();
    let waiting = lab.bin.join("waiting-proof");
    let ready = lab.bin.join("finish-proof");
    add_settings(
        &lab,
        &format!(
            "[[run.before_push]]\nname='proof'\ncommand = \"touch '{}'; for i in $(seq 1 200); do test -e '{}' && exit 0; sleep 0.1; done; exit 1\"",
            waiting.display(),
            ready.display()
        ),
    );
    fs::write(lab.bin.join("crash-before-push"), "").unwrap();
    let key = Lab::key(&lab.yw(&["run", &item]));
    let path = lab.journal(&key);
    fs::write(lab.bin.join("test-setup"), "").unwrap();
    let mut child = lab.process(&["run", "resume", &key]).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while !waiting.exists() {
        assert!(Instant::now() < deadline && child.try_wait().unwrap().is_none());
        std::thread::sleep(Duration::from_millis(20));
    }
    let read = || -> Value { serde_json::from_slice(&fs::read(&path).unwrap()).unwrap() };
    let before = read();
    let count = lab.server.requests_to("/v1/status");
    lab.server.delay_answers(Duration::from_secs(4));
    std::thread::sleep(Duration::from_millis(300));
    fs::write(ready, "").unwrap();
    while lab.server.requests_to("/v1/status") == count {
        assert!(Instant::now() < deadline && child.try_wait().unwrap().is_none());
        std::thread::sleep(Duration::from_millis(20));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    let after = read();
    let last = after["stages"].as_array().unwrap().last().unwrap();
    assert_eq!(last["stage"], "before_push");
    let millis = last["duration_ms"].as_u64().unwrap();
    let spent = |v: &Value| -> time::Duration {
        serde_json::from_value(v["progress"]["run"]["spent"]["time"].clone()).unwrap()
    };
    assert!(lab.bin.join("setup-delayed").exists());
    assert!(millis >= 1300);
    assert!((spent(&after) - spent(&before)).whole_milliseconds() >= i128::from(millis));
    assert_eq!(lab.creates(), 0);
    lab.server.delay_answers(Duration::ZERO);
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(text(&resumed.stdout).contains("waits for you on"));
    assert_eq!(lab.creates(), 1);
}

#[test]
fn the_checked_push_keeps_the_configured_remote_name_for_project_hooks() {
    use std::os::unix::fs::PermissionsExt;
    let lab = lab(true);
    let hook = lab.api.join(".git/hooks/pre-push");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    let received = lab.bin.join("hook-remote");
    fs::write(
        &hook,
        format!("#!/bin/sh\nprintf '%s' \"$1\" > '{}'\n", received.display()),
    )
    .unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o700)).unwrap();
    let item = lab.item(105, "Skip refunds of zero");
    let out = lab.yw(&["run", &item]);
    assert_eq!(lab.creates(), 1, "{}", text(&out.stdout));
    assert_eq!(fs::read_to_string(received).unwrap(), "origin");
}

#[test]
fn the_same_repository_without_the_git_suffix_can_receive_the_checked_push() {
    let lab = lab(true);
    let script = lab.bin.join("git");
    let original = fs::read_to_string(&script).unwrap();
    fs::write(
        &script,
        original.replacen(
            "printf 'https://github.com/acme/api.git",
            r#"if [ -f "$2/.git" ]; then
        touch "$here/suffixless"
        echo https://github.com/acme/api
        exit 0
    fi
    printf 'https://github.com/acme/api.git"#,
            1,
        ),
    )
    .unwrap();
    let item = lab.item(106, "Skip refunds of zero");
    let out = lab.yw(&["run", &item]);
    assert!(lab.bin.join("suffixless").exists());
    assert_eq!(lab.creates(), 1, "{}", text(&out.stdout));
    assert!(!git(&lab.remote(), &["branch", "--list", &lab.branch(&item)]).is_empty());
}

#[test]
fn the_initial_base_and_branch_lookups_use_the_original_repository() {
    for move_after_base in [false, true] {
        let lab = lab(true);
        let item = lab.item(107, "Skip refunds of zero");
        let branch = lab.branch(&item);
        let script = lab.bin.join("git");
        let original = fs::read_to_string(&script).unwrap();
        let scripted=original.replacen("  target=$(/usr/bin/git",r#"  if [ -e "$here/switched" ]; then
    echo https://github.com/acme/mirror.git
    exit 0
  fi
  target=$(/usr/bin/git"#,1).replacen("  checkout=$2",r#"  if [ -e "$here/switched" ]; then touch "$here/read-wrong-destination"; fi
  checkout=$2"#,1).replacen("  case \"$ref\" in refs/heads/alice/*)",r#"  if [ "$ref" = refs/heads/main ] && [ -f "$here/armed" ]; then touch "$here/switched"; fi
  case "$ref" in refs/heads/alice/*)"#,1);
        fs::write(script, scripted).unwrap();
        let agent = lab.bin.join("claude");
        let original = fs::read_to_string(&agent).unwrap();
        let trigger = if move_after_base { "armed" } else { "switched" };
        fs::write(
            &agent,
            original.replacen(
                "echo $what >>",
                &format!(
                    r#"if [ "$what" = review ]; then
  git rev-parse HEAD > "$here/approved"
  touch "$here/{trigger}"
fi
echo $what >>"#
                ),
                1,
            ),
        )
        .unwrap();
        let out = lab.yw(&["run", &item]);
        assert!(lab.bin.join("switched").exists(), "{}", text(&out.stdout));
        assert!(!lab.bin.join("read-wrong-destination").exists());
        assert_eq!(lab.creates(), 0);
        assert!(git(&lab.remote(), &["branch", "--list", &branch]).is_empty());
        assert_eq!(
            git(&lab.api, &["rev-parse", &branch]).trim(),
            fs::read_to_string(lab.bin.join("approved")).unwrap().trim()
        );
    }
}

#[test]
fn a_second_git_url_rewrite_must_not_select_a_different_read_repository() {
    let lab = lab(true);
    let item = lab.item(108, "Skip refunds of zero");
    let script = lab.bin.join("git");
    let original = fs::read_to_string(&script).unwrap();
    fs::write(
        &script,
        original.replacen(
            "  checkout=$2",
            r#"  if [ -e "$here/rewrite" ]; then touch "$here/remote-read"; fi
  checkout=$2"#,
            1,
        ),
    )
    .unwrap();
    fs::write(lab.bin.join("crash-before-push"), "").unwrap();
    let interrupted = lab.yw(&["run", &item]);
    assert!(!interrupted.status.success());
    let key = Lab::key(&interrupted);
    git(
        &lab.api,
        &[
            "config",
            "remote.origin.pushurl",
            lab.remote().to_str().unwrap(),
        ],
    );
    git(
        &lab.api,
        &[
            "config",
            "url.https://github.com/acme/mirror.git.insteadOf",
            "https://github.com/acme/api.git",
        ],
    );
    fs::write(lab.bin.join("rewrite"), "").unwrap();
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(
        !lab.bin.join("remote-read").exists(),
        "{}",
        text(&resumed.stdout)
    );
    assert_eq!(lab.creates(), 0);
    assert!(git(&lab.remote(), &["branch", "--list", &lab.branch(&item)]).is_empty());
}

#[path = "stale_publication.rs"]
mod stale_publication;
