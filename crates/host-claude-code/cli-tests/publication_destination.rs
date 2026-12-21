use std::fs;
use std::path::PathBuf;

use serde_json::Value;

use super::{Lab, git, lab, text};

/// Stops the first remote branch lookup after approval and before a publication attempt exists.
fn approved_before_intent(lab: &Lab, item: &str) -> (String, PathBuf) {
    let script = lab.bin.join("git");
    let original = fs::read_to_string(&script).unwrap();
    let lookup = r#"  case "$ref" in refs/heads/alice/*)"#;
    let refused = r#"  case "$ref" in refs/heads/alice/*)
    if [ -f "$here/refuse-approval-lookup" ]; then
      journal=$(find "$(dirname "$here")/alice/state/runs" -name run.json -type f | head -n1)
      if [ -f "$journal" ] && grep -q '"state": "publishing"' "$journal"; then
        rm "$here/refuse-approval-lookup"
        exit 1
      fi
    fi"#;
    assert!(original.contains(lookup));
    fs::write(&script, original.replacen(lookup, refused, 1)).unwrap();
    let fault = lab.bin.join("refuse-approval-lookup");
    fs::write(&fault, "").unwrap();

    let ran = lab.yw(&["run", item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert!(
        text(&ran.stdout).contains("publication pending"),
        "{}",
        text(&ran.stdout)
    );
    assert!(!fault.exists());
    let key = Lab::key(&ran);
    let path = journal_path(lab, &key);
    let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(saved["publication"].is_null());
    assert_eq!(lab.calls("review"), 1);
    (key, path)
}

fn journal_path(lab: &Lab, key: &str) -> PathBuf {
    fs::read_dir(lab.root.path().join("alice/state/runs"))
        .unwrap()
        .flatten()
        .map(|project| project.path().join(key).join("run.json"))
        .find(|path| path.is_file())
        .unwrap()
}

fn add_run_settings(lab: &Lab, extra: &str) {
    let path = lab.api.join(".git/yw/run.toml");
    let settings = fs::read_to_string(&path).unwrap();
    fs::write(
        path,
        settings.replacen("[[run.checks]]", &format!("{extra}\n[[run.checks]]"), 1),
    )
    .unwrap();
}

fn use_mirror(lab: &Lab) -> PathBuf {
    let script = lab.bin.join("git");
    let original = fs::read_to_string(&script).unwrap();
    let script_with_mirror = original.replace(
        r#"    printf 'https://github.com/acme/api.git\n'"#,
        r#"    printf 'https://github.com/acme/api.git\n'
  elif [ "$target" = "$(dirname "$here")/mirror.git" ]; then
    printf 'https://github.com/acme/mirror.git\n'"#,
    );
    fs::write(&script, script_with_mirror).unwrap();
    let mirror = lab.root.path().join("mirror.git");
    git(
        lab.root.path(),
        &[
            "clone",
            "--bare",
            lab.remote().to_str().unwrap(),
            mirror.to_str().unwrap(),
        ],
    );
    let fake_forge = lab.bin.join("gh");
    let script = fs::read_to_string(&fake_forge).unwrap();
    let pulls = r#""GET repos/acme/api/pulls?"*"#;
    assert!(script.contains(pulls));
    fs::write(
        &fake_forge,
        script.replacen(
            pulls,
            r#""GET repos/acme/mirror/pulls?"*|"GET repos/acme/api/pulls?"*"#,
            1,
        ),
    )
    .unwrap();
    git(
        &lab.api,
        &[
            "remote",
            "set-url",
            "--push",
            "origin",
            mirror.to_str().unwrap(),
        ],
    );
    mirror
}

#[test]
fn publication_retry_keeps_its_repository_before_an_attempt_is_saved() {
    let lab = lab(true);
    let item = lab.item(108, "Skip refunds of zero");
    let branch = lab.branch(&item);
    let (key, _) = approved_before_intent(&lab, &item);
    let mirror = use_mirror(&lab);

    let refused = lab.yw(&["run", "resume", &key]);
    assert!(
        git(&mirror, &["branch", "--list", &branch]).is_empty(),
        "{} {}",
        text(&refused.stdout),
        text(&refused.stderr)
    );
    assert!(
        !refused.status.success(),
        "{} {}",
        text(&refused.stdout),
        text(&refused.stderr)
    );
    assert!(text(&refused.stderr).contains("publication destination changed"));
    assert_eq!(lab.creates(), 0);

    git(&lab.api, &["config", "--unset", "remote.origin.pushurl"]);
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(lab.creates(), 1);
    assert_eq!(lab.calls("review"), 1);
}

#[test]
fn a_legacy_approved_retry_without_a_recorded_destination_requires_a_new_run() {
    let lab = lab(true);
    add_run_settings(&lab, "refs = true");
    let item = lab.item(31, "Skip refunds of zero");
    let branch = lab.branch(&item);
    let (key, path) = approved_before_intent(&lab, &item);
    let mut legacy: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    legacy.as_object_mut().unwrap().remove("destination");
    let tree = PathBuf::from(
        legacy["progress"]["run"]["workplace"]["tree"]
            .as_str()
            .unwrap(),
    );
    fs::write(tree.join("rescue.txt"), "Keep this local change.\n").unwrap();
    fs::write(path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    let mirror = use_mirror(&lab);

    let refused = lab.yw(&["run", "resume", &key]);
    assert!(
        git(&lab.remote(), &["branch", "--list", &branch]).is_empty(),
        "{} {}",
        text(&refused.stdout),
        text(&refused.stderr)
    );
    assert!(
        !refused.status.success(),
        "{} {}",
        text(&refused.stdout),
        text(&refused.stderr)
    );
    assert!(text(&refused.stderr).contains("no recorded publication destination"));
    let stopped = lab.yw(&["run", "stop", &key]);
    assert!(stopped.status.success(), "{}", text(&stopped.stderr));
    assert!(lab.item_json(&item)["claim"].is_null());
    assert_eq!(
        git(&lab.api, &["show", &format!("{branch}:rescue.txt")]),
        "Keep this local change.\n"
    );
    assert!(
        git(&lab.api, &["log", "-1", "--format=%B", &branch])
            .lines()
            .any(|line| line == "Refs #31")
    );
    assert!(git(&mirror, &["branch", "--list", &branch]).is_empty());
}

#[test]
fn legacy_preparation_after_acquiring_the_claim_requires_a_recorded_destination() {
    let lab = lab(true);
    let flag = lab.bin.join("interrupt-preparation");
    fs::write(&flag, "").unwrap();
    add_run_settings(
        &lab,
        &format!(
            "refs = true\n[[run.prepare]]\nname = 'setup'\ncommand = \"if test -f '{}'; then rm '{}'; kill -9 $PPID; fi\"",
            flag.display(),
            flag.display()
        ),
    );
    let item = lab.item(31, "Skip refunds of zero");
    let interrupted = lab.yw(&["run", &item]);
    assert!(!interrupted.status.success());
    assert!(!flag.exists());
    let key = Lab::key(&interrupted);
    let path = journal_path(&lab, &key);
    let mut legacy: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(legacy["progress"]["run"]["state"], "preparing");
    assert!(legacy["progress"]["run"]["workplace"].is_object());
    assert!(!lab.item_json(&item)["claim"].is_null());
    legacy.as_object_mut().unwrap().remove("destination");
    fs::write(path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    let mirror = use_mirror(&lab);
    let branch = lab.branch(&item);
    let tree = lab.root.path().join("api-runs").join(&key);
    fs::write(tree.join("setup.txt"), "Local setup work.\n").unwrap();

    let refused = lab.yw(&["run", "resume", &key]);
    assert_eq!(
        lab.calls("implement"),
        0,
        "{} {}",
        text(&refused.stdout),
        text(&refused.stderr)
    );
    assert!(!refused.status.success());
    assert!(text(&refused.stderr).contains("no recorded publication destination"));
    assert!(
        text(&refused.stderr)
            .contains("Save any changes in a still-preparing worktree before stopping")
    );
    assert!(git(&mirror, &["branch", "--list", &lab.branch(&item)]).is_empty());

    let stopped = lab.yw(&["run", "stop", &key]);
    assert!(stopped.status.success(), "{}", text(&stopped.stderr));
    assert!(lab.item_json(&item)["claim"].is_null());
    assert_eq!(
        git(&lab.api, &["show", &format!("{branch}:setup.txt")]),
        "Local setup work.\n"
    );
    let message = git(&lab.api, &["log", "-1", "--format=%B", &branch]);
    assert!(!message.lines().any(|line| line.starts_with("Refs #")));
    assert_eq!(lab.creates(), 0);
}

#[test]
fn publication_retry_requires_the_recorded_base_even_in_the_same_repository() {
    let lab = lab(true);
    let path = lab.api.join(".git/yw/run.toml");
    let settings = fs::read_to_string(&path).unwrap();
    fs::write(
        path,
        settings.replace("base = \"main\"", "base = \"release/main\""),
    )
    .unwrap();
    git(&lab.api, &["branch", "release/main", "main"]);
    git(&lab.remote(), &["branch", "release/main", "main"]);
    let item = lab.item(111, "Skip refunds of zero");
    let (key, _) = approved_before_intent(&lab, &item);
    git(
        &lab.api,
        &["remote", "add", "release", lab.remote().to_str().unwrap()],
    );

    let refused = lab.yw(&["run", "resume", &key]);
    assert!(
        !refused.status.success(),
        "{} {}",
        text(&refused.stdout),
        text(&refused.stderr)
    );
    assert!(text(&refused.stderr).contains("publication destination changed"));
    assert!(git(&lab.remote(), &["branch", "--list", &lab.branch(&item)]).is_empty());

    git(&lab.api, &["remote", "remove", "release"]);
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(lab.creates(), 1);
}

#[test]
fn an_interruption_at_the_next_git_lookup_preserves_the_publication_destination() {
    let lab = lab(true);
    let item = lab.item(111, "Skip refunds of zero");
    let script = lab.bin.join("git");
    let original = fs::read_to_string(&script).unwrap();
    let trigger = r#"  journal=$(find "$(dirname "$here")/alice/state/runs" -name run.json -type f 2>/dev/null | head -n1)
  if [ -f "$journal" ]; then
    kill -9 "$PPID"
    exit 1
  fi
  target=$(/usr/bin/git"#;
    fs::write(
        &script,
        original.replacen("  target=$(/usr/bin/git", trigger, 1),
    )
    .unwrap();
    let interrupted = lab.yw(&["run", &item]);
    fs::write(script, original).unwrap();
    assert!(!interrupted.status.success());
    let key = Lab::key(&interrupted);
    let saved: Value =
        serde_json::from_slice(&fs::read(journal_path(&lab, &key)).unwrap()).unwrap();
    assert_eq!(saved["destination"]["repository"], "acme/api");
    assert_eq!(saved["destination"]["base"], "main");
    assert!(saved["stages"].as_array().unwrap().is_empty());
    assert!(lab.item_json(&item)["claim"].is_null());
    assert_eq!(lab.calls("implement"), 0);
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(lab.creates(), 1);
}
