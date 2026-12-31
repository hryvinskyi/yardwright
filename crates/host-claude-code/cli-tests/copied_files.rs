//! Files of the checkout that git does not keep, in the trees of runs.

use std::os::unix::fs::PermissionsExt as _;

use super::checks::append;
use super::diagnostics::{prepared_slot, settings};
use super::*;

/// Has every tree get `config/local.toml`, which git ignores, and its preparation tell what is in it.
/// Answers where that is told.
fn copies(lab: &Lab) -> PathBuf {
    let told = lab.bin.join("prepared");
    write(&lab.api, ".git/info/exclude", "config/\n");
    write(&lab.api, "config/local.toml", "key = 1\n");
    settings(lab, "copy = ['config/local.toml']");
    let prepares = format!(
        "[[run.prepare]]\nname = 'dependencies'\ncommand = 'cat config/local.toml > \"{}\"'\n",
        told.display()
    );
    append(lab, &prepares);
    told
}

#[test]
fn a_run_gets_the_files_before_its_tree_is_prepared() {
    let lab = lab(true);
    let told = copies(&lab);
    let ran = lab.yw(&["run", &lab.item(250, "Skip refunds of zero")]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert_eq!(fs::read_to_string(told).unwrap(), "key = 1\n");
    assert_eq!(lab.creates(), 1, "{}", text(&ran.stdout));
}

#[test]
fn a_tree_of_the_pool_gets_them_too() {
    let lab = lab(true);
    let slot = prepared_slot(&lab);
    settings(&lab, "worktree = 'pool'");
    let told = copies(&lab);
    let ran = lab.yw(&["run", &lab.item(251, "Skip refunds of zero")]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    assert_eq!(fs::read_to_string(told).unwrap(), "key = 1\n");
    assert!(slot.join("refund.rs").exists());
    assert!(!lab.root.path().join("api-runs").exists());
}

/// The run that had the tree before was killed, so nobody took the copy away.
#[test]
fn a_run_that_copies_nothing_never_finds_a_copy_in_its_tree_of_the_pool() {
    let lab = lab(true);
    let slot = prepared_slot(&lab);
    settings(&lab, "worktree = 'pool'");
    write(&lab.api, ".git/info/exclude", "config/\n");
    let told = lab.bin.join("prepared");
    let looks = format!(
        "[[run.prepare]]\nname = 'looks'\ncommand = '''if [ -e config ]; then echo private; else echo none; fi >> '{}''''\n",
        told.display()
    );
    append(&lab, &looks);
    let gits_own = git(&slot, &["rev-parse", "--absolute-git-dir"]);
    let is_left_with_a_copy = || {
        write(&slot, "config/local.toml", "key = 1\n");
        write(gits_own.trim().as_ref(), "yw-found-before-copying", "");
    };

    is_left_with_a_copy();
    let ran = lab.yw(&["run", &lab.item(259, "Skip refunds of zero")]);
    assert_eq!(lab.creates(), 1, "{}", text(&ran.stderr));
    is_left_with_a_copy();
    let key = Lab::key(&ran);
    let words = lab.yw(&["run", "tell", &key, "Say how it was done."]);
    assert!(words.status.success(), "{}", text(&words.stderr));
    let resumed = lab.yw(&["run", "resume", &key]);
    let says = format!("{}{}", text(&resumed.stdout), text(&resumed.stderr));
    assert_eq!(fs::read_to_string(told).unwrap(), "none\nnone\n", "{says}");
}

#[test]
fn a_run_that_lacks_one_starts_no_agent_and_names_it() {
    let lab = lab(true);
    let told = copies(&lab);
    fs::remove_file(lab.api.join("config/local.toml")).unwrap();
    let ran = lab.yw(&["run", &lab.item(252, "Skip refunds of zero")]);
    let said = text(&ran.stdout);
    assert!(
        said.contains("config/local.toml: it is not in the checkout"),
        "{said}"
    );
    assert!(!told.exists());
    assert_eq!(lab.calls("implement"), 0);
}

/// An agent that does `also` beside its work.
fn lab_whose_agent(also: &str) -> Lab {
    let works = "  reply=$(cat ";
    assert!(CLAUDE.contains(works));
    let script = CLAUDE.replacen(works, &format!("  {also}\n{works}"), 1);
    let program = Program {
        script: &script,
        ..PROGRAM
    };
    Lab::new(&[program], true)
}

/// Has git ignore `config/` by a file of the project.
fn ignored_by_the_project(lab: &Lab) {
    write(&lab.api, ".git/info/exclude", "");
    write(&lab.api, ".gitignore", "target/\nconfig/\n");
    git(&lab.api, &["add", ".gitignore"]);
    git(&lab.api, &["commit", "-q", "-m", "Ignore them"]);
    let remote = lab.remote();
    git(&lab.api, &["push", remote.to_str().unwrap(), "main:main"]);
}

/// How the lab's only run stands with its tree.
fn cleanup(lab: &Lab) -> String {
    let told = text(&lab.yw(&["run", "status", "--json"]).stdout);
    let told: Value = serde_json::from_str(&told).unwrap();
    told[0]["cleanup"].as_str().unwrap().to_owned()
}

#[test]
fn a_run_whose_agent_offers_a_copied_file_to_git_ends_without_it_and_leaves_it_in_no_tree() {
    for (is_pooled, number) in [(false, 253), (true, 254)] {
        let lab = lab_whose_agent("echo target/ > .gitignore; git add --all");
        copies(&lab);
        ignored_by_the_project(&lab);
        let slot = is_pooled.then(|| {
            let slot = prepared_slot(&lab);
            settings(&lab, "worktree = 'pool'");
            slot
        });
        let item = lab.item(number, "Skip refunds of zero");
        let ran = lab.yw(&["run", &item]);
        let said = text(&ran.stdout);
        let branch = lab.branch(&item);
        assert!(
            said.contains(
                "git does not ignore config/local.toml, and no commit takes what stands where"
            ),
            "{said}"
        );
        assert!(said.contains(&branch), "{said}");
        assert_eq!((lab.calls("implement"), lab.creates()), (1, 0));
        let held = git(&lab.api, &["ls-tree", "-r", "--name-only", &branch]);
        assert_eq!(held.trim(), ".gitignore\n.yw.toml\nrefund.rs");
        assert!(git(&lab.api, &["show", &format!("{branch}:refund.rs")]).contains("skip_zero"));

        let key = Lab::key(&ran);
        if let Some(slot) = slot {
            assert!(slot.join("refund.rs").exists());
            assert!(!slot.join("config/local.toml").exists());
            assert_eq!(lab.server.requests_to("/v1/worktrees/release"), 1);
        } else {
            assert!(!tree(&lab, &key).exists());
        }
        assert_eq!(cleanup(&lab), "none_pending");
    }
}

/// Has git ignore `config/` until it was asked for `command` while the run's file says `sign`.
fn ignored_until(lab: &Lab, command: &str, sign: &str) {
    let runs = lab.root.path().join("alice/state/runs");
    let excluded = lab.api.join(".git/info/exclude");
    let asked = lab.bin.join("asked");
    let lines = format!(
        "if [ -e '{asked}' ]; then : > '{excluded}'; fi\n\
         if [ \"$3\" = {command} ] && grep -qs '{sign}' '{runs}'/*/*/run.json; then touch '{asked}'; fi\n",
        asked = asked.display(),
        excluded = excluded.display(),
        runs = runs.display(),
    );
    before_git(lab, &lines);
}

#[test]
fn a_run_whose_work_is_on_its_way_out_as_git_stops_ignoring_a_copied_file_ends_the_same() {
    let after_the_rounds = ("status", r#""state": "publishing""#);
    let before_the_push = ("ls-remote", r#""phase": "push""#);
    for ((command, sign), number) in [(after_the_rounds, 256), (before_the_push, 257)] {
        let lab = lab(true);
        copies(&lab);
        ignored_until(&lab, command, sign);
        let item = lab.item(number, "Skip refunds of zero");
        let ran = lab.yw(&["run", &item]);
        let said = text(&ran.stdout);
        assert!(
            said.contains(
                "git does not ignore config/local.toml, and no commit takes what stands where"
            ),
            "{sign}: {said}"
        );
        assert_eq!((lab.calls("review"), lab.creates()), (1, 0), "{sign}");
        assert!(git(&lab.remote(), &["branch", "--list", "alice/*"]).is_empty());
        assert!(!tree(&lab, &Lab::key(&ran)).exists(), "{sign}: {said}");
        assert_eq!(cleanup(&lab), "none_pending", "{sign}");
    }
}

/// Has the remote answer nobody from when a push is all that is left to do, while the file it answers is
/// there.
fn unreachable_for_the_push(lab: &Lab) -> PathBuf {
    let runs = lab.root.path().join("alice/state/runs");
    let offline = lab.bin.join("offline");
    fs::write(&offline, "").unwrap();
    let lines = format!(
        "if [ \"$3\" = ls-remote ] && [ -e '{offline}' ] \
         && grep -qs '\"phase\": \"push\"' '{runs}'/*/*/run.json; then exit 128; fi\n",
        offline = offline.display(),
        runs = runs.display(),
    );
    before_git(lab, &lines);
    offline
}

#[test]
fn a_run_whose_unpushed_work_holds_what_a_copied_file_holds_by_now_ends_and_keeps_its_tree() {
    let lab = lab(true);
    copies(&lab);
    let offline = unreachable_for_the_push(&lab);
    let item = lab.item(258, "Skip refunds of zero");
    let ran = lab.yw(&["run", &item]);
    let said = text(&ran.stdout);
    assert!(said.contains("publication pending"), "{said}");

    let branch = lab.branch(&item);
    let work = git(&lab.api, &["show", &format!("{branch}:refund.rs")]);
    write(&lab.api, "config/local.toml", &work);
    fs::remove_file(offline).unwrap();
    let key = Lab::key(&ran);
    let resumed = lab.yw(&["run", "resume", &key]);
    let said = text(&resumed.stdout);
    let commit = git(&lab.api, &["rev-parse", &branch]);
    let why = format!(
        "failed: the commit {} adds or changes refund.rs, with content that run.copy keeps out",
        commit.trim()
    );
    assert!(said.contains(&why), "{said}{}", text(&resumed.stderr));
    assert!(git(&lab.remote(), &["branch", "--list", "alice/*"]).is_empty());
    assert!(tree(&lab, &key).join("refund.rs").exists());
    assert_eq!(cleanup(&lab), "retained");
}

#[test]
fn a_tree_of_the_pool_is_given_back_only_once_the_files_are_gone() {
    let lab = lab_whose_agent("chmod 500 config");
    let slot = prepared_slot(&lab);
    settings(&lab, "worktree = 'pool'");
    copies(&lab);
    let ran = lab.yw(&["run", &lab.item(255, "Skip refunds of zero")]);
    let folder = slot.join("config");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(lab.creates(), 1, "{}", text(&ran.stderr));
    assert!(slot.join("config/local.toml").exists());
    assert_eq!(lab.server.requests_to("/v1/worktrees/release"), 0);
    assert_eq!(cleanup(&lab), "pending");

    let resumed = lab.yw(&["run", "resume", &Lab::key(&ran)]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert!(!slot.join("config/local.toml").exists());
    assert_eq!(lab.server.requests_to("/v1/worktrees/release"), 1);
}
