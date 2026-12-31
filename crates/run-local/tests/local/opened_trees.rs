//! A tree opened for a person at the commit of a run's work, beside the run's own.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use yw_domain::commit::CommitSha;

use yw_run_local::Closed;

use crate::copied_files::paths;
use crate::trees::{Bench, branch, git, key};

/// A run's work of one commit whose own tree is gone, and a tree opened at it.
struct Opened {
    bench: Bench,
    path: PathBuf,
    at: CommitSha,
}

impl Opened {
    fn new() -> Self {
        let bench = Bench::new();
        let trees = &bench.trees;
        let place = trees.make(&key("r-1"), &branch(), "origin/main").unwrap();
        fs::write(place.tree.join("round.rs"), "fn round() {}\n").unwrap();
        let at = trees.commit(&place.tree, "Round").unwrap();
        trees.remove(&place.tree).unwrap();
        let path = bench.dir.path().join("runs/r-1-open");
        trees.open(&path, &at).unwrap();
        Self { bench, path, at }
    }

    fn holds_changes(&self) -> bool {
        let trees = &self.bench.trees;
        trees.holds_changes(&self.path, &self.at).unwrap()
    }

    fn close(&self) -> Closed {
        self.bench.trees.close(&self.path, &self.at).unwrap()
    }

    /// Has a branch hold what was committed in the tree, and opens the tree anew at it, with every
    /// submodule there.
    fn anew(&mut self) {
        self.git(&["branch", "--force", "alice/refunds"]);
        let trees = &self.bench.trees;
        trees.discard(&self.path).unwrap();
        let at = git(&self.bench.checkout, &["rev-parse", "alice/refunds"]);
        self.at = CommitSha::parse(&at).unwrap();
        trees.open(&self.path, &self.at).unwrap();
        self.git(&[&SUBMODULE[..], &["update", "--init", "--recursive"]].concat());
    }

    fn git(&self, arguments: &[&str]) {
        git(
            &self.path,
            &[&["-c", "core.hooksPath="], arguments].concat(),
        );
    }
}

#[test]
fn an_opened_tree_has_the_work_and_leaves_its_branch_to_the_run() {
    let opened = Opened::new();
    assert!(opened.path.join("round.rs").exists());
    let own = opened.bench.dir.path().join("runs/r-1");
    let taken_back = ["worktree", "add", "-q", own.to_str().unwrap()];
    let branch = branch();
    git(
        &opened.bench.checkout,
        &[&taken_back[..], &[branch.as_str()]].concat(),
    );
    assert!(own.join("round.rs").exists());
}

#[test]
fn what_would_be_gone_with_an_opened_tree_counts_as_its_changes() {
    let opened = Opened::new();
    assert!(!opened.holds_changes());
    let new = opened.path.join("tried.rs");
    fs::write(&new, "fn tried() {}\n").unwrap();
    assert!(opened.holds_changes(), "a new file");
    opened.git(&["add", "."]);
    opened.git(&["commit", "-q", "-m", "Tried"]);
    assert!(opened.holds_changes(), "a commit on no branch");
    opened.git(&["branch", "alice/tried"]);
    assert!(!opened.holds_changes(), "a commit a branch has");
    fs::write(opened.path.join("round.rs"), "").unwrap();
    assert!(opened.holds_changes(), "a changed file");
}

pub(crate) const IDENTITY: [&str; 4] = [
    "-c",
    "user.name=Alice",
    "-c",
    "user.email=alice@example.com",
];

pub(crate) const SUBMODULE: [&str; 4] =
    ["-c", "protocol.file.allow=always", "submodule", "--quiet"];

/// Has the work of the run hold a submodule, and opens a tree at it in which the submodule is there.
fn with_submodule() -> Opened {
    let mut opened = Opened::new();
    let remote = opened.bench.remote.to_str().unwrap().to_owned();
    opened.git(&[&SUBMODULE[..], &["add", &remote, "vendor/refunds"]].concat());
    opened.git(&["commit", "-q", "-m", "Refunds of others"]);
    opened.anew();
    opened
}

#[test]
fn a_tree_with_a_submodule_is_closed_unless_the_submodule_has_work_of_its_own() {
    let opened = with_submodule();
    let trees = &opened.bench.trees;
    assert!(!opened.holds_changes());
    let submodule = opened.path.join("vendor/refunds");
    let in_submodule = |arguments: &[&str]| git(&submodule, &[&IDENTITY[..], arguments].concat());
    in_submodule(&["checkout", "-q", "-b", "tried"]);
    in_submodule(&["commit", "-q", "--allow-empty", "-m", "Tried"]);
    in_submodule(&["checkout", "-q", "--detach", "origin/main"]);
    assert_eq!(git(&opened.path, &["status", "--porcelain"]), "");
    assert!(opened.holds_changes(), "a commit its remote does not have");
    in_submodule(&["branch", "-q", "-D", "tried"]);
    assert!(!opened.holds_changes());

    assert_eq!(opened.close(), Closed::Gone(Vec::new()));
    assert!(!opened.path.exists());
    trees.open(&opened.path, &opened.at).unwrap();
}

#[test]
fn work_in_a_submodule_that_is_not_checked_out_any_more_counts_as_a_change() {
    let opened = with_submodule();
    let put_away = ["submodule", "--quiet", "deinit", "--force", "--all"];
    opened.git(&put_away);
    assert!(!opened.holds_changes());
    let modules = git(&opened.path, &["rev-parse", "--git-path", "modules"]);
    let cut_off = Path::new(&modules).join("cut-off");
    git(
        &opened.path,
        &["init", "-q", "--bare", cut_off.to_str().unwrap()],
    );
    assert!(!opened.holds_changes(), "a repository without a commit");

    opened.git(&["submodule", "--quiet", "update", "--init"]);
    let tried = ["commit", "-q", "--allow-empty", "-m", "Tried"];
    let submodule = opened.path.join("vendor/refunds");
    git(&submodule, &[&IDENTITY[..], &tried].concat());
    opened.git(&put_away);
    assert_eq!(git(&opened.path, &["status", "--porcelain"]), "");
    assert!(opened.holds_changes(), "a commit on no branch");
}

#[test]
fn what_was_copied_into_the_tree_of_a_run_is_none_of_its_work_and_all_else_that_would_be_gone_is() {
    let opened = with_submodule();
    let trees = opened.bench.trees.clone();
    let trees = trees.with_copied(paths(&["local.toml"]));
    let holds_work = || trees.holds_work(&opened.path, &opened.at).unwrap();
    for file in ["local.toml", "second.toml"] {
        fs::write(opened.path.join(file), "key = 1\n").unwrap();
    }
    assert!(!holds_work());

    let new = opened.path.join("tried.rs");
    fs::write(&new, "fn tried() {}\n").unwrap();
    assert!(holds_work(), "a new file");
    fs::remove_file(new).unwrap();
    opened.git(&["submodule", "--quiet", "deinit", "--force", "--all"]);
    assert!(!holds_work());
    opened.git(&["submodule", "--quiet", "update", "--init"]);
    let tried = ["commit", "-q", "--allow-empty", "-m", "Tried"];
    let submodule = opened.path.join("vendor/refunds");
    git(&submodule, &[&IDENTITY[..], &tried].concat());
    opened.git(&["submodule", "--quiet", "deinit", "--force", "--all"]);
    assert!(
        holds_work(),
        "a commit of a submodule that its remote does not have"
    );
}

/// The same with a submodule of its own in that submodule. Their remotes have the commits that the two
/// are at under a tag alone.
fn with_submodules() -> Opened {
    let mut opened = with_submodule();
    let submodule = opened.path.join("vendor/refunds");
    let remote = opened.bench.remote.to_str().unwrap();
    let of_its_own = ["add", remote, "vendor/rounding"];
    git(&submodule, &[&SUBMODULE[..], &of_its_own].concat());
    for (submodule, tag) in [
        (submodule.join("vendor/rounding"), "rounding"),
        (submodule, "refunds"),
    ] {
        let commit = ["commit", "-q", "-a", "--allow-empty", "-m", tag];
        git(&submodule, &[&IDENTITY[..], &commit].concat());
        let tagged = format!("HEAD:refs/tags/{tag}");
        git(&submodule, &["push", "-q", "origin", &tagged]);
    }
    opened.git(&["commit", "-q", "-a", "-m", "Refunds that round"]);
    opened.anew();
    opened
}

#[test]
fn the_commit_a_project_has_a_submodule_at_is_nobodys_work_and_one_made_there_is() {
    let opened = with_submodules();
    assert!(!opened.holds_changes(), "as it was opened");
    let tried = |message: &str| {
        let tried = ["commit", "-q", "-a", "--allow-empty", "-m", message];
        opened.git(&tried);
        opened.git(&["branch", "--force", "alice/tried"]);
    };
    tried("Tried");
    assert!(!opened.holds_changes(), "a commit of the tree's own");
    let put_away = ["submodule", "--quiet", "deinit", "--force", "--all"];
    opened.git(&put_away);
    assert!(!opened.holds_changes(), "without the files of either");

    opened.git(&[&SUBMODULE[..], &["update", "--init", "--recursive"]].concat());
    let made = ["commit", "-q", "--allow-empty", "-m", "Round halves"];
    let submodule = opened.path.join("vendor/refunds/vendor/rounding");
    git(&submodule, &[&IDENTITY[..], &made].concat());
    let made = ["commit", "-q", "-a", "-m", "Refunds that round halves"];
    let submodule = opened.path.join("vendor/refunds");
    git(&submodule, &[&IDENTITY[..], &made].concat());
    git(
        &submodule,
        &["push", "-q", "origin", "HEAD:refs/heads/halves"],
    );
    tried("Refunds of others that round halves");
    assert_eq!(git(&opened.path, &["status", "--porcelain"]), "");
    assert!(opened.holds_changes(), "a commit its remote does not have");
}

#[test]
fn what_is_saved_after_the_look_at_a_tree_keeps_it_where_it_was() {
    let opened = with_submodules();
    for file in [
        "tried.rs",
        "vendor/refunds/tried.rs",
        "vendor/refunds/vendor/rounding/tried.rs",
    ] {
        let file = opened.path.join(file);
        assert!(!opened.holds_changes());
        fs::write(&file, "fn tried() {}\n").unwrap();
        assert_eq!(opened.close(), Closed::Stays);
        assert!(file.exists());
        assert!(opened.holds_changes());
        fs::remove_file(file).unwrap();
    }
    assert_eq!(opened.close(), Closed::Gone(Vec::new()));
}

#[test]
fn a_tree_that_git_keeps_is_whole_where_it_was() {
    let opened = Opened::new();
    let path = opened.path.to_str().unwrap();
    git(&opened.bench.checkout, &["worktree", "lock", path]);
    let closed = opened.bench.trees.close(&opened.path, &opened.at);
    assert!(closed.is_err());
    assert!(opened.path.join("round.rs").exists());
    assert!(!opened.holds_changes());
    let runs = fs::read_dir(opened.path.parent().unwrap()).unwrap();
    assert_eq!(runs.count(), 1);
}

#[test]
fn a_closed_tree_is_gone_from_its_place_also_when_some_of_its_files_cannot_be_deleted() {
    let opened = Opened::new();
    let trees = &opened.bench.trees;
    let cache = |tree: &Path| tree.join("cache");
    let allow = |dir: &Path, mode| {
        fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();
    };
    fs::write(opened.bench.checkout.join(".git/info/exclude"), "cache\n").unwrap();
    fs::create_dir(cache(&opened.path)).unwrap();
    fs::write(cache(&opened.path).join("kept"), "").unwrap();
    allow(&cache(&opened.path), 0o500);

    let closed = opened.close();
    assert!(!opened.path.exists());
    let Closed::Gone(left) = &closed else {
        panic!("{closed:?}");
    };
    assert_eq!(left, &trees.left_of(&opened.path));
    let [left] = &left[..] else {
        panic!("{left:?}");
    };
    assert!(cache(left).join("kept").exists());
    trees.open(&opened.path, &opened.at).unwrap();
    assert!(!opened.holds_changes());

    allow(&cache(left), 0o700);
    trees.clear_away(&opened.path);
    assert_eq!(trees.left_of(&opened.path), Vec::<PathBuf>::new());
    assert!(!left.exists());
    assert!(opened.path.exists());
}

#[test]
fn a_tree_whose_making_was_cut_off_or_that_somebody_deleted_can_be_made_again() {
    let opened = Opened::new();
    let trees = &opened.bench.trees;
    // Git locks a tree while it makes it, and what is there of it is no work of anybody's.
    let reason = ["worktree", "lock", "--reason", "initializing"];
    let path = opened.path.to_str().unwrap();
    git(&opened.bench.checkout, &[&reason[..], &[path]].concat());
    fs::remove_file(opened.path.join("round.rs")).unwrap();
    trees.discard(&opened.path).unwrap();
    trees.open(&opened.path, &opened.at).unwrap();
    assert!(!opened.holds_changes());

    fs::remove_dir_all(&opened.path).unwrap();
    trees.discard(&opened.path).unwrap();
    trees.open(&opened.path, &opened.at).unwrap();
    assert!(!opened.holds_changes());
}
