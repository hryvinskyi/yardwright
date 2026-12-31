//! A run's tree made, committed and removed with real git.

use std::fs;
use std::path::Path;
use std::process::Command;

use tempfile::TempDir;

use yw_domain::radar::BranchName;
use yw_domain::run::setup::BranchPrefix;
use yw_run::{RunKey, Workplace};
use yw_run_local::{NotBeside, TreeError, Trees};

use crate::opened_trees::{IDENTITY, SUBMODULE};

pub(crate) fn git(dir: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(arguments)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {arguments:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// A repository with one commit on `main`.
pub(crate) fn repository(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "user.name", "Alice"]);
    git(dir, &["config", "user.email", "alice@example.com"]);
    fs::write(dir.join("refund.rs"), "fn refund() {}\n").unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", "First"]);
}

/// Gives the repository at `dir` a hook that refuses every commit, in every worktree of it.
fn refuse_commits(dir: &Path) {
    let hook = dir.join(".git/hooks/pre-commit");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    Command::new("chmod").arg("+x").arg(&hook).status().unwrap();
}

pub(crate) struct Bench {
    pub(crate) dir: TempDir,
    pub(crate) remote: std::path::PathBuf,
    pub(crate) checkout: std::path::PathBuf,
    pub(crate) trees: Trees,
}

impl Bench {
    /// A checkout cloned from a remote, whose runs' trees lie beside it, and whose hooks refuse
    /// every commit.
    pub(crate) fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let remote = dir.path().join("remote");
        repository(&remote);
        let checkout = dir.path().join("checkout");
        git(
            dir.path(),
            &["clone", "-q", remote.to_str().unwrap(), "checkout"],
        );
        repository_identity(&checkout);
        refuse_commits(&checkout);
        let trees = Trees::new(&checkout, &dir.path().join("runs"));
        Self {
            dir,
            remote,
            checkout,
            trees,
        }
    }
}

fn repository_identity(dir: &Path) {
    git(dir, &["config", "user.name", "Alice"]);
    git(dir, &["config", "user.email", "alice@example.com"]);
}

pub(crate) fn key(text: &str) -> RunKey {
    RunKey::parse(text).unwrap()
}

pub(crate) fn branch() -> BranchName {
    BranchName::parse("alice/42-refund").unwrap()
}

/// Git's own upkeep clears away the record of a worktree that is still being added, so a run that
/// fetches or commits starts none: here it would do so before the command ends.
#[test]
fn a_run_leaves_a_worktree_somebody_is_still_adding() {
    let bench = Bench::new();
    git(
        &bench.checkout,
        &["config", "maintenance.autoDetach", "false"],
    );
    let half_made = bench.checkout.join(".git/worktrees/somebody");
    fs::create_dir_all(&half_made).unwrap();

    let place = bench
        .trees
        .make(&key("r-1"), &branch(), "origin/main")
        .unwrap();
    assert!(half_made.is_dir(), "after a fetch");
    fs::write(place.tree.join("round.rs"), "fn round() {}\n").unwrap();
    bench.trees.commit(&place.tree, "Round").unwrap();
    assert!(half_made.is_dir(), "after a commit");
}

#[test]
fn a_tree_starts_from_the_base_as_its_remote_has_it_now() {
    let bench = Bench::new();
    fs::write(
        bench.remote.join("refund.rs"),
        "fn refund() { charge(0) }\n",
    )
    .unwrap();
    git(&bench.remote, &["commit", "-q", "-am", "Second"]);
    let newest = git(&bench.remote, &["rev-parse", "HEAD"]);

    let place = bench
        .trees
        .make(&key("r-1"), &branch(), "origin/main")
        .unwrap();
    assert_eq!(place.base.to_string(), newest);
    assert_eq!(place.branch.as_str(), "alice/42-refund");
    assert_eq!(git(&place.tree, &["rev-parse", "HEAD"]), newest);
    assert_eq!(
        git(&bench.checkout, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "main"
    );
}

#[test]
fn a_checkout_that_fetches_only_another_branch_gets_the_base_as_well_and_no_tag_with_it() {
    let bench = Bench::new();
    let of_dev = "+refs/heads/dev:refs/remotes/origin/dev";
    git(&bench.checkout, &["config", "remote.origin.fetch", of_dev]);
    for name in ["refs/remotes/origin/HEAD", "refs/remotes/origin/main"] {
        git(&bench.checkout, &["update-ref", "--no-deref", "-d", name]);
    }
    for (run, branch) in [("r-1", "alice/42-refund"), ("r-2", "alice/43-refund")] {
        git(
            &bench.remote,
            &["commit", "-q", "--allow-empty", "-m", "Next"],
        );
        let tag = format!("refs/tags/{run}");
        git(&bench.remote, &["update-ref", &tag, "HEAD"]);
        let newest = git(&bench.remote, &["rev-parse", "HEAD"]);
        let branch = BranchName::parse(branch).unwrap();
        let place = bench.trees.make(&key(run), &branch, "origin/main").unwrap();
        assert_eq!(place.base.to_string(), newest, "{run}");
    }
    assert_eq!(git(&bench.checkout, &["tag"]), "");
}

/// A run that is to go into one of them is refused a branch that only the remote has where the settings
/// name one of the checkout, and one whose name git takes for a tag there.
#[test]
fn the_bases_to_choose_from_are_what_the_remote_has_now_as_far_as_the_checkout_can_name_them() {
    let bench = Bench::new();
    for branch in ["release/1", "release/2", "v1"] {
        git(&bench.remote, &["branch", branch]);
    }
    for branch in ["release/1", "v1", "alice/42-refund"] {
        git(&bench.checkout, &["branch", branch]);
    }
    git(&bench.checkout, &["tag", "-m", "First", "v1"]);
    let told = |base: &str| {
        let bases = bench.trees.bases_beside(base).unwrap();
        let names = bases.names.iter().map(ToString::to_string);
        (names.collect::<Vec<_>>(), bases.are_all)
    };
    let every = ["main", "release/1", "release/2", "v1"].map(str::to_owned);
    assert_eq!(told("origin/main"), (every.to_vec(), true));
    let both = ["main", "release/1"].map(str::to_owned);
    assert_eq!(told("main"), (both.to_vec(), true));

    fs::rename(&bench.remote, bench.dir.path().join("moved")).unwrap();
    assert_eq!(told("origin/main"), (vec!["main".to_owned()], false));
}

/// A base is on the remote the settings name, or in the checkout alone, whatever a branch is called.
#[test]
fn another_base_is_a_branch_of_where_the_first_one_is() {
    let bench = Bench::new();
    git(&bench.checkout, &["remote", "add", "fork", "../fork"]);
    for name in ["refs/heads/release/2", "refs/heads/v2", "refs/tags/v2"] {
        git(&bench.checkout, &["update-ref", name, "HEAD"]);
    }
    git(
        &bench.checkout,
        &["update-ref", "refs/remotes/fork/main", "HEAD"],
    );
    let alias = ["symbolic-ref", "refs/heads/alias", "refs/heads/main"];
    git(&bench.checkout, &alias);
    let aliased = BranchName::parse("alias").unwrap();
    assert_eq!(bench.trees.beside("main", &aliased).unwrap(), "alias");
    let release = BranchName::parse("release/2").unwrap();
    for (base, other) in [
        ("origin/main", "origin/release/2"),
        ("main", "release/2"),
        ("feature/base", "release/2"),
    ] {
        assert_eq!(bench.trees.beside(base, &release).unwrap(), other, "{base}");
    }
    // Read as a base, the name would send the work to the other remote.
    let elsewhere = BranchName::parse("fork/main").unwrap();
    let refused = bench.trees.beside("main", &elsewhere).unwrap_err();
    let is_elsewhere = matches!(refused, TreeError::NotBeside(NotBeside::OtherRemote { .. }));
    assert!(is_elsewhere, "{refused}");
    // Git takes these for something else than a branch there, and `v2` for a tag too.
    for (base, name) in [
        ("main", "remotes/fork/main"),
        ("main", "heads/release/2"),
        ("main", "HEAD"),
        ("main", "v2"),
        ("main", "nowhere"),
        ("main", "origin/HEAD"),
        ("origin/main", "HEAD"),
        ("origin/main", "refs/heads/release/2"),
        ("origin/main", "origin/release/2"),
    ] {
        let name = BranchName::parse(name).unwrap();
        let refused = bench.trees.beside(base, &name).unwrap_err();
        let is_no_branch = matches!(refused, TreeError::NotBeside(NotBeside::NoBranch(_)));
        assert!(is_no_branch, "{name} for {base}: {refused}");
    }
}

/// Git keeps no branch `agents` beside a branch `agents/2-work`, in the checkout or at the remote.
#[test]
fn a_branch_is_in_the_way_of_a_prefix_where_the_work_is_kept_and_where_it_goes() {
    let bench = Bench::new();
    let of = |name: &str| BranchName::parse(name).unwrap();
    let fetched = |remote: &str, branch: &str| {
        let name = format!("refs/remotes/{remote}/{branch}");
        git(&bench.checkout, &["update-ref", &name, "HEAD"]);
    };
    git(&bench.checkout, &["remote", "add", "fork", "../fork"]);
    git(&bench.checkout, &["branch", "team"]);
    git(&bench.checkout, &["branch", "night/2-work"]);
    fetched("origin", "agents");
    fetched("fork", "robots");
    for (base, prefix, way) in [
        ("origin/main", "team", Some("team")),
        ("origin/main", "team/agents", Some("team")),
        ("origin/main", "night", None),
        ("origin/main", "agents", Some("agents")),
        ("main", "agents", Some("agents")),
        ("origin/main", "robots", None),
        ("fork/main", "robots", Some("robots")),
        ("fork/main~2", "robots", Some("robots")),
        ("fork/main", "agents", None),
    ] {
        let in_the_way = bench
            .trees
            .in_the_way_of(&BranchPrefix::parse(prefix).unwrap(), base);
        assert_eq!(in_the_way.unwrap(), way.map(of), "{prefix} {base}");
    }
}

#[test]
fn a_tree_made_again_is_the_same_and_another_attempt_gets_a_branch_of_its_own() {
    let bench = Bench::new();
    let first = bench.trees.make(&key("r-1"), &branch(), "main").unwrap();
    let again = bench.trees.make(&key("r-1"), &branch(), "main").unwrap();
    assert_eq!(again, first);
    let other = bench.trees.make(&key("r-2"), &branch(), "main").unwrap();
    assert_eq!(other.branch.as_str(), "alice/42-refund-2");
    assert_ne!(other.tree, first.tree);
}

/// A repository may name a directory of the tree for its hooks, and an agent writes there.
#[test]
fn no_hook_among_the_files_of_the_tree_runs_when_its_work_is_committed_or_taken_back() {
    let bench = Bench::new();
    let place = bench
        .trees
        .make(&key("r-1"), &branch(), "origin/main")
        .unwrap();
    git(&bench.checkout, &["config", "core.hooksPath", "hooks"]);
    let ran = bench.dir.path().join("ran");
    let hook = place.tree.join("hooks/post-index-change");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", ran.display())).unwrap();
    Command::new("chmod").arg("+x").arg(&hook).status().unwrap();

    let head = bench.trees.commit(&place.tree, "Skip zero").unwrap();
    fs::write(place.tree.join("refund.rs"), "fn refund() { zero() }\n").unwrap();
    bench.trees.restore(&place.tree, &head).unwrap();
    assert!(!ran.exists());
    fs::write(place.tree.join("refund.rs"), "fn refund() { zero() }\n").unwrap();
    git(&place.tree, &["add", "refund.rs"]);
    assert!(ran.exists(), "git itself runs it");
}

#[test]
fn work_left_in_the_middle_of_a_merge_the_agent_began_is_kept() {
    let bench = Bench::new();
    let place = bench
        .trees
        .make(&key("r-1"), &branch(), "origin/main")
        .unwrap();
    git(&bench.checkout, &["switch", "-q", "-c", "beside"]);
    fs::write(bench.checkout.join("beside.rs"), "fn beside() {}\n").unwrap();
    git(&bench.checkout, &["add", "beside.rs"]);
    git(
        &bench.checkout,
        &["commit", "-q", "--no-verify", "-m", "Beside"],
    );
    let merge = ["merge", "-q", "--no-ff", "--no-commit", "beside"];
    git(&place.tree, &merge);
    fs::write(place.tree.join("round.rs"), "fn round() {}\n").unwrap();

    bench.trees.rescue(&place, "Left").unwrap();
    let held = git(&place.tree, &["ls-tree", "--name-only", "HEAD"]);
    assert!(held.contains("round.rs"), "{held}");
}

#[test]
fn the_work_is_committed_past_the_repositorys_hooks_and_the_tree_tells_when_it_moved() {
    let bench = Bench::new();
    let place = bench.trees.make(&key("r-1"), &branch(), "main").unwrap();
    fs::write(place.tree.join("refund.rs"), "fn refund() { charge(0) }\n").unwrap();
    fs::write(place.tree.join("new.rs"), "fn new() {}\n").unwrap();

    let commit = bench.trees.commit(&place.tree, "Refund nothing").unwrap();
    assert_ne!(commit, place.base);
    assert_eq!(git(&place.tree, &["status", "--porcelain"]), "");
    assert_eq!(
        git(&place.tree, &["log", "-1", "--format=%s"]),
        "Refund nothing"
    );
    assert!(bench.trees.is_at(&place.tree, &commit).unwrap());
    assert_eq!(bench.trees.commit(&place.tree, "Nothing").unwrap(), commit);

    fs::write(place.tree.join("refund.rs"), "fn refund() {}\n").unwrap();
    assert!(!bench.trees.is_at(&place.tree, &commit).unwrap());
}

/// The tree of a run whose commit holds a submodule at `vendor/refunds`, which is checked out there.
fn with_submodule(bench: &Bench) -> Workplace {
    let place = bench.trees.make(&key("r-1"), &branch(), "main").unwrap();
    let remote = bench.remote.to_str().unwrap();
    let add = ["add", remote, "vendor/refunds"];
    git(&place.tree, &[&SUBMODULE[..], &add].concat());
    bench.trees.commit(&place.tree, "Refunds").unwrap();
    place
}

#[test]
fn work_that_no_commit_can_take_out_of_a_submodule_is_not_taken_for_saved() {
    let bench = Bench::new();
    let place = with_submodule(&bench);
    let changed = place.tree.join("vendor/refunds/refund.rs");
    fs::write(&changed, "fn refund() { zero() }\n").unwrap();

    let rescued = bench.trees.rescue(&place, "Left");
    assert!(
        matches!(rescued, Err(TreeError::Refused { .. })),
        "{rescued:?}"
    );
    let held = fs::read_to_string(&changed).unwrap();
    assert_eq!(held, "fn refund() { zero() }\n");
}

#[test]
fn a_staged_move_of_a_submodule_is_committed_though_its_changes_are_to_be_ignored() {
    let bench = Bench::new();
    let tree = with_submodule(&bench).tree;
    let ignore = ["submodule.vendor/refunds.ignore", "all"];
    git(
        &tree,
        &[&["config", "--file", ".gitmodules"][..], &ignore].concat(),
    );
    bench.trees.commit(&tree, "Ignored").unwrap();
    let submodule = tree.join("vendor/refunds");
    let moved = ["commit", "-q", "--allow-empty", "-m", "Moved"];
    git(&submodule, &[&IDENTITY[..], &moved].concat());
    git(&tree, &["add", "--force", "vendor/refunds"]);

    bench.trees.commit(&tree, "Round").unwrap();
    assert_eq!(
        git(&tree, &["rev-parse", "HEAD:vendor/refunds"]),
        git(&submodule, &["rev-parse", "HEAD"])
    );
}

#[test]
fn a_tree_with_work_not_committed_is_not_removed() {
    let bench = Bench::new();
    let place = bench.trees.make(&key("r-1"), &branch(), "main").unwrap();
    fs::write(place.tree.join("new.rs"), "fn new() {}\n").unwrap();
    assert!(bench.trees.remove(&place.tree).is_err());
    assert!(place.tree.join("new.rs").exists());

    bench.trees.commit(&place.tree, "New").unwrap();
    bench.trees.remove(&place.tree).unwrap();
    assert!(!place.tree.exists());
    git(
        &bench.checkout,
        &["rev-parse", "--verify", "refs/heads/alice/42-refund"],
    );
}
