//! Files copied into a run's tree, kept out of its commits and taken away with real git.

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_run::{StartCommit, Workplace};
use yw_run_local::{
    CopyError, PublishError, Publisher, StartBranch, TreeError, TreeStart, Trees, Unfit,
};

use crate::copied_files::{copy, paths};
use crate::opened_trees::SUBMODULE;
use crate::publish::fixture_forge;
use crate::started_trees::{bob_pushes, bring};
use crate::trees::{Bench, branch, git, key};

/// The tree of a run that `rows` are copied into, and what works with it.
fn bench(rows: &[&str]) -> (Bench, Trees, Workplace) {
    let bench = Bench::new();
    let place = bench.trees.make(&key("r-1"), &branch(), "origin/main");
    let trees = bench.trees.clone().with_copied(paths(rows));
    (bench, trees, place.unwrap())
}

fn write(tree: &Path, file: &str, text: &str) {
    let path = tree.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Puts `text` in `config/local.toml` of the checkout and of `tree`, where git ignores it.
fn copied(bench: &Bench, tree: &Path, text: &str) {
    let ignored = bench.checkout.join(".git/info/exclude");
    fs::write(ignored, "config/local.toml\n").unwrap();
    for dir in [&bench.checkout, tree] {
        write(dir, "config/local.toml", text);
    }
}

/// Does in `tree` what an agent may do there.
fn does(tree: &Path, script: &str) {
    let mut sh = Command::new("sh");
    let done = sh.args(["-ec", script]).current_dir(tree).status();
    assert!(done.unwrap().success(), "{script}");
}

/// Commits what is in the index of `tree`, past yw.
fn commit_past_yw(tree: &Path) {
    let no_hooks = "core.hooksPath=/dev/null";
    git(tree, &["-c", no_hooks, "commit", "-q", "-m", "By hand"]);
}

/// Whether the work at `place` may be pushed as it is there now.
fn prepared(bench: &Bench, trees: &Trees, place: &Workplace) -> Result<(), PublishError> {
    let head = CommitSha::parse(&git(&place.tree, &["rev-parse", "HEAD"])).unwrap();
    let forge = fixture_forge(&bench.dir.path().join("gh"), &bench.checkout, "main");
    let publisher = Publisher::new(trees, &forge);
    publisher.prepare(place, "origin/main", &head).map(drop)
}

/// The files that `git` lists, one in a line.
fn listed(tree: &Path, list: &[&str]) -> Vec<String> {
    let listed = git(tree, list);
    listed.lines().map(str::to_owned).collect()
}

const IN_THE_COMMIT: [&str; 4] = ["ls-tree", "-r", "--name-only", "HEAD"];

#[test]
fn a_commit_and_a_rescue_leave_out_what_was_copied_however_the_agent_offers_it_to_git() {
    let rows = [
        "config/local.toml",
        "config/meant.toml",
        "config/ignored.toml",
        "keys/[ab]*.pem",
    ];
    for rescues in [false, true] {
        let (bench, trees, place) = bench(&rows);
        let tree = &place.tree;
        let ignored = "config/ignored.toml\n";
        fs::write(bench.checkout.join(".git/info/exclude"), ignored).unwrap();
        for file in rows.into_iter().chain(["config/.yw-copying"]) {
            write(tree, file, "key = 1\n");
        }
        let forced = ["config/local.toml", "config/.yw-copying"];
        for file in forced.into_iter().chain(["config/ignored.toml"]) {
            git(tree, &["add", "--force", file]);
        }
        git(tree, &["add", "--intent-to-add", "config/meant.toml"]);
        let save = |message| {
            if rescues {
                trees.rescue(&place, message).unwrap()
            } else {
                trees.commit(tree, message).unwrap()
            }
        };

        assert_eq!(save("Nothing"), place.base, "an empty commit");
        assert_eq!(git(tree, &["ls-files"]), "refund.rs");
        // The name of a copied file is no pattern, though it reads as one that fits this file.
        write(tree, "keys/a.pem", "for the tests\n");
        let at = save("Round");
        assert_eq!(at.as_str(), git(tree, &["rev-parse", "HEAD"]));
        assert_eq!(listed(tree, &IN_THE_COMMIT), ["keys/a.pem", "refund.rs"]);
        for file in rows {
            assert!(tree.join(file).exists(), "{file}");
        }
        assert!(!tree.join("config/.yw-copying").exists());
    }
}

#[test]
fn a_commit_leaves_out_a_copied_file_that_the_agent_moved_or_copied_and_names_where_it_is() {
    let cases = [
        ("git mv config settings", "settings/local.toml"),
        (
            "mkdir '\"web\"'; cp config/local.toml '\"web\"/new one.toml'",
            "\"web\"/new one.toml",
        ),
        (
            "mkdir web; cp config/local.toml web; git add --all",
            "web/local.toml",
        ),
    ];
    for (script, copy) in cases {
        let (bench, trees, place) = bench(&["config/local.toml"]);
        let tree = &place.tree;
        write(tree, "config/shared.toml", "theirs\n");
        bench.trees.commit(tree, "Theirs").unwrap();
        copied(&bench, tree, "key = 1\n");
        does(tree, script);
        write(tree, "work.rs", "fn work() {}\n");

        trees.commit(tree, "Round").unwrap();
        let shared = if script.starts_with("git mv") {
            "settings/shared.toml"
        } else {
            "config/shared.toml"
        };
        let mut held = listed(tree, &IN_THE_COMMIT);
        held.sort();
        let mut wanted = ["refund.rs", shared, "work.rs"];
        wanted.sort_unstable();
        assert_eq!(held, wanted, "{script}");
        assert!(tree.join(copy).exists(), "{script}");
        let Err(PublishError::Tree(error)) = prepared(&bench, &trees, &place) else {
            panic!("{script}: it may be pushed");
        };
        let TreeError::NotIgnored { files, .. } = &error else {
            panic!("{script}: {error:?}");
        };
        assert_eq!(files, &[copy], "{script}");
    }
}

/// Git stores a copy in another way than its bytes are where the attributes of its path say so.
#[test]
fn work_is_not_pushed_while_a_commit_holds_what_a_copied_file_holds_under_another_name() {
    for (script, file) in [
        (
            "git mv config settings; git add --all",
            "settings/local.toml",
        ),
        (
            "cp config/local.toml refund.rs; git add refund.rs",
            "refund.rs",
        ),
    ] {
        let (bench, trees, place) = bench(&["config/local.toml"]);
        let tree = &place.tree;
        let attributes = bench.checkout.join(".git/info/attributes");
        fs::write(attributes, "*.toml text\n*.rs -text\n").unwrap();
        write(tree, "config/shared.toml", "theirs\n");
        bench.trees.commit(tree, "Theirs").unwrap();
        copied(&bench, tree, "key = 1\r\n");
        does(tree, script);
        commit_past_yw(tree);
        let at = git(tree, &["rev-parse", "HEAD"]);

        let refused = prepared(&bench, &trees, &place);
        let Err(PublishError::Tree(TreeError::Committed {
            file: named,
            commit,
        })) = refused
        else {
            panic!("{script}: {refused:?}");
        };
        assert_eq!((named.as_str(), commit.as_str()), (file, at.as_str()));
    }
}

#[test]
fn what_the_commit_a_run_began_from_holds_is_no_copy_under_another_name_either() {
    let bench = Bench::new();
    let (name, bobs) = (branch(), BranchName::parse("bob/7-zero").unwrap());
    let shown = bob_pushes(&bench, bobs.as_str(), "zero.toml", "Zero");
    bring(&bench, &bobs, &shown);
    let start = TreeStart {
        base: "origin/main",
        branch: StartBranch::Free {
            name: &name,
            from: Some(&StartCommit::Shown(shown)),
        },
        is_pushed: true,
    };
    let place = bench.trees.reserve(&key("r-1"), &start).unwrap();
    bench.trees.materialize(&place, &start).unwrap();
    let trees = bench.trees.clone();
    let trees = trees.with_copied(paths(&["config/local.toml"]));
    let bobs = fs::read_to_string(place.tree.join("zero.toml")).unwrap();
    copied(&bench, &place.tree, &bobs);
    does(&place.tree, "git mv zero.toml none.toml");
    commit_past_yw(&place.tree);
    prepared(&bench, &trees, &place).unwrap();
}

/// The run that made the commit was kept from pushing it, and another begins from its branch.
#[test]
fn a_copy_in_a_commit_that_a_run_began_from_is_pushed_only_where_others_have_that_commit() {
    let (bench, trees, first) = bench(&["config/local.toml"]);
    copied(&bench, &first.tree, "key = 1\n");
    does(
        &first.tree,
        "cp config/local.toml new.toml; git add new.toml",
    );
    commit_past_yw(&first.tree);
    let holds_it = CommitSha::parse(&git(&first.tree, &["rev-parse", "HEAD"])).unwrap();
    write(&first.tree, "work.rs", "fn work() {}\n");
    let commit = trees.commit(&first.tree, "Round").unwrap();

    let name = branch();
    for (run, shown) in [("r-2", None), ("r-3", Some(holds_it.clone()))] {
        let is_shown = shown.is_some();
        let from = StartCommit::OnlyHere {
            commit: commit.clone(),
            shown: shown.map(Box::new),
        };
        let start = TreeStart {
            base: "origin/main",
            branch: StartBranch::Free {
                name: &name,
                from: Some(&from),
            },
            is_pushed: true,
        };
        let place = bench.trees.reserve(&key(run), &start).unwrap();
        bench.trees.materialize(&place, &start).unwrap();
        // It has the file by its own copy, whatever the run before it left.
        copied(&bench, &place.tree, "key = 1\n");
        let pushed = prepared(&bench, &trees, &place);
        if is_shown {
            pushed.unwrap();
            continue;
        }
        let Err(PublishError::Tree(TreeError::Committed { file, commit })) = pushed else {
            panic!("{pushed:?}");
        };
        assert_eq!((file.as_str(), commit), ("new.toml", holds_it.clone()));
    }
}

/// The last row is where the rule ends: a copy that was changed is known no more.
#[test]
fn a_new_file_is_work_when_it_is_empty_or_holds_what_the_branch_holds_or_other_bytes() {
    let example = "key = \"example\"\n";
    for (copied_text, text) in [("", ""), (example, example), ("key = 1\n", "key = 2\n")] {
        let bench = Bench::new();
        write(&bench.remote, "example.toml", example);
        git(&bench.remote, &["add", "example.toml"]);
        git(&bench.remote, &["commit", "-q", "-m", "Example"]);
        let place = bench.trees.make(&key("r-1"), &branch(), "origin/main");
        let place = place.unwrap();
        let trees = bench.trees.clone();
        let trees = trees.with_copied(paths(&["config/local.toml"]));
        copied(&bench, &place.tree, copied_text);
        write(&place.tree, "web/local.toml", text);

        trees.commit(&place.tree, "Round").unwrap();
        let held = listed(&place.tree, &IN_THE_COMMIT);
        assert_eq!(held, ["example.toml", "refund.rs", "web/local.toml"]);
        prepared(&bench, &trees, &place).unwrap();
    }
}

/// It may be another user's, and nobody can say what it holds.
#[test]
fn work_is_committed_and_pushed_though_something_at_a_copied_path_of_the_checkout_cannot_be_read() {
    let mut stopped = Vec::new();
    for (closed, file) in [
        ("fixtures/closed.pem", "fixtures/closed.pem"),
        ("fixtures/closed", "fixtures/closed/a.pem"),
    ] {
        let (bench, trees, place) = bench(&["fixtures"]);
        let tree = &place.tree;
        write(&bench.checkout, "fixtures/local.toml", "key = 1\n");
        // As long as the work is, so that only what they hold tells the two apart.
        write(&bench.checkout, file, "fn kept() {}\n");
        write(tree, "more.rs", "fn more() {}\n");
        git(tree, &["add", "more.rs"]);
        commit_past_yw(tree);
        let place_of_it = bench.checkout.join(closed);
        let set = |mode| {
            fs::set_permissions(&place_of_it, fs::Permissions::from_mode(mode)).unwrap();
        };

        set(0o000);
        let prepared = prepared(&bench, &trees, &place);
        write(tree, "work.rs", "fn work() {}\n");
        write(tree, "web/local.toml", "key = 1\n");
        let committed = trees.commit(tree, "Round");
        set(0o700);
        stopped.extend(
            prepared
                .err()
                .map(|error| format!("push, {closed}: {error}")),
        );
        stopped.extend(
            committed
                .err()
                .map(|error| format!("commit, {closed}: {error}")),
        );
        if stopped.is_empty() {
            let held = listed(tree, &IN_THE_COMMIT);
            assert_eq!(held, ["more.rs", "refund.rs", "work.rs"], "{closed}");
        }
    }
    assert!(stopped.is_empty(), "{stopped:#?}");
}

/// A service that runs in the checkout deletes files there at any time. The filter does it here while git
/// reads another file of the folder.
#[test]
fn a_file_of_the_checkout_that_goes_away_while_git_reads_it_stops_no_push_and_hides_no_other() {
    let (bench, trees, place) = bench(&["fixtures"]);
    let tree = &place.tree;
    let passing = bench.checkout.join("fixtures/passing.lock");
    let filter = format!("rm -f '{}'; cat", passing.display());
    git(&bench.checkout, &["config", "filter.serves.clean", &filter]);
    let attributes = bench.checkout.join(".git/info/attributes");
    fs::write(attributes, "fixtures/*.toml filter=serves\n").unwrap();
    write(&bench.checkout, "fixtures/local.toml", "key = 1\n");

    write(tree, "work.rs", "fn work() {}\n");
    git(tree, &["add", "work.rs"]);
    commit_past_yw(tree);
    write(&bench.checkout, "fixtures/passing.lock", "17\n");
    prepared(&bench, &trees, &place).unwrap();
    assert!(!passing.exists());

    write(tree, "web/local.toml", "key = 1\n");
    git(tree, &["add", "web/local.toml"]);
    commit_past_yw(tree);
    write(&bench.checkout, "fixtures/passing.lock", "17\n");
    let refused = prepared(&bench, &trees, &place);
    let Err(PublishError::Tree(TreeError::Committed { file, .. })) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(file, "web/local.toml");
}

/// Otherwise the bytes of that file would be in no comparison, and nobody would hear of it.
#[test]
fn work_is_not_pushed_while_git_cannot_say_what_a_copied_file_that_can_be_read_holds() {
    let (bench, trees, place) = bench(&["config/local.toml"]);
    let (checkout, tree) = (&bench.checkout, &place.tree);
    git(checkout, &["config", "filter.refuses.clean", "false"]);
    git(checkout, &["config", "filter.refuses.required", "true"]);
    let attributes = checkout.join(".git/info/attributes");
    fs::write(attributes, "config/local.toml filter=refuses\n").unwrap();
    write(checkout, "config/local.toml", "key = 1\n");
    write(tree, "web/second.toml", "key = 1\n");
    git(tree, &["add", "web/second.toml"]);
    commit_past_yw(tree);

    let refused = prepared(&bench, &trees, &place);
    let Err(PublishError::Tree(TreeError::Refused { .. })) = refused else {
        panic!("{refused:?}");
    };
}

#[test]
fn a_commit_takes_the_deletion_of_a_folder_whose_name_a_copy_took() {
    let (bench, trees, place) = bench(&["config/local.toml"]);
    let tree = &place.tree;
    write(tree, "settings/shared.toml", "theirs\n");
    bench.trees.commit(tree, "Theirs").unwrap();
    copied(&bench, tree, "key = 1\n");
    does(tree, "rm -r settings; cp config/local.toml settings");
    write(tree, "work.rs", "fn work() {}\n");

    trees.commit(tree, "Round").unwrap();
    assert_eq!(listed(tree, &IN_THE_COMMIT), ["refund.rs", "work.rs"]);
}

#[test]
fn what_a_commit_holds_at_a_copied_path_is_work_also_when_a_merge_brings_it() {
    let (bench, trees, place) = bench(&["config"]);
    let tree = &place.tree;
    let commit = |files: &[&str]| {
        for file in files {
            write(tree, file, "theirs\n");
            git(tree, &["add", "--force", file]);
        }
        let no_hooks = "core.hooksPath=/dev/null";
        git(tree, &["-c", no_hooks, "commit", "-q", "-m", "Theirs"]);
    };
    commit(&["config/shared.toml"]);
    git(tree, &["switch", "-q", "-c", "beside"]);
    commit(&["config/beside.toml"]);
    git(tree, &["switch", "-q", branch().as_str()]);
    git(tree, &["merge", "-q", "--no-ff", "--no-commit", "beside"]);
    write(tree, "config/shared.toml", "changed\n");
    write(tree, "config/local.toml", "key = 1\n");
    git(tree, &["add", "--force", "config/local.toml"]);

    trees.commit(tree, "Round").unwrap();
    let held = listed(tree, &IN_THE_COMMIT);
    assert_eq!(
        held,
        ["config/beside.toml", "config/shared.toml", "refund.rs"]
    );
    assert_eq!(git(tree, &["show", "HEAD:config/shared.toml"]), "changed");
    drop(bench);
}

/// Whether the disk of `dir` finds a file by another spelling of its name.
fn folds_case(dir: &Path) -> bool {
    write(dir, "probe/Case", "");
    let folds = dir.join("probe/cASE").exists();
    fs::remove_dir_all(dir.join("probe")).unwrap();
    folds
}

#[test]
fn a_copied_file_is_known_by_another_spelling_where_the_disk_or_git_takes_both_for_one() {
    for (copied, stands_as) in [
        ("config/local.toml", "Config/Local.toml"),
        ("ключі/тест.pem", "Ключі/Тест.pem"),
    ] {
        for git_folds in [true, false] {
            let (_bench, trees, place) = bench(&[copied]);
            let tree = &place.tree;
            let folds = git_folds.to_string();
            git(tree, &["config", "core.ignoreCase", &folds]);
            write(tree, stands_as, "key = 1\n");
            // Git itself folds no other letters than these.
            let is_copied = folds_case(tree) || (git_folds && copied.is_ascii());

            let at = trees.commit(tree, "Round").unwrap();
            assert_eq!(at == place.base, is_copied, "{copied} {git_folds}");
            trees.clear_copied(tree).unwrap();
            assert_eq!(!tree.join(stands_as).exists(), is_copied, "{copied}");
        }
    }
}

#[test]
fn only_what_was_copied_is_cleared_away_and_nothing_that_a_commit_holds() {
    let (bench, trees, place) = bench(&["config/local.toml", "fixtures"]);
    let tree = &place.tree;
    fs::write(bench.checkout.join(".git/info/exclude"), "config\n").unwrap();
    write(tree, "fixtures/shared.toml", "theirs\n");
    bench.trees.commit(tree, "Theirs").unwrap();
    let copied = [
        "config/local.toml",
        "fixtures/deep/key.pem",
        "fixtures/.yw-copying",
        "src/.yw-copying",
    ];
    for file in copied.into_iter().chain(["config/built.toml"]) {
        write(tree, file, "key = 1\n");
    }
    git(tree, &["add", "fixtures/deep/key.pem"]);
    let meant = ["add", "--force", "--intent-to-add", "config/local.toml"];
    git(tree, &meant);

    trees.clear_copied(tree).unwrap();
    for file in copied {
        assert!(!tree.join(file).exists(), "{file}");
    }
    assert!(tree.join("config/built.toml").exists());
    assert!(tree.join("fixtures/shared.toml").exists());
    // Git removes a tree only when nothing in it is unsaved.
    trees.remove(tree).unwrap();
}

#[test]
fn of_a_tree_nothing_was_copied_into_only_copies_that_git_would_take_for_new_are_cleared_away() {
    let (bench, trees, place) = bench(&["config/local.toml"]);
    let tree = &place.tree;
    copied(&bench, tree, "key = 1\n");
    fs::write(bench.checkout.join(".git/info/exclude"), "local.toml\n").unwrap();
    let copies = ["web/second.toml", "offered.toml"];
    for file in copies.into_iter().chain(["web/local.toml"]) {
        write(tree, file, "key = 1\n");
    }
    git(tree, &["add", "offered.toml"]);
    write(tree, "web/other.toml", "key = 2\n");

    trees.clear_copied(tree).unwrap();
    for file in copies.into_iter().chain(["config/local.toml"]) {
        assert!(!tree.join(file).exists(), "{file}");
    }
    assert!(tree.join("web/other.toml").exists());
    assert!(
        tree.join("web/local.toml").exists(),
        "a copy that git ignores may have been there before the run"
    );
}

/// Has yw copy `config/local.toml` into `tree`, as it does before the work.
fn copy_into(bench: &Bench, tree: &Path) {
    copy(bench, tree, &["config/local.toml"], Unfit::StopsAll).unwrap();
}

/// A bench whose checkout holds `config/local.toml`, and where git ignores every `local.toml` and the
/// folders `built` and `cache`.
fn ignoring_bench() -> (Bench, Trees, Workplace) {
    let (bench, trees, place) = bench(&["config/local.toml"]);
    copied(&bench, &bench.checkout, "key = 1\n");
    let ignored = bench.checkout.join(".git/info/exclude");
    fs::write(ignored, "local.toml\nbuilt/\ncache/\n").unwrap();
    (bench, trees, place)
}

/// The name of the note of what stood in a tree, in the directory that git keeps for the tree.
const NOTE: &str = "yw-found-before-copying";

/// The directory that git keeps for `tree`.
fn gits_own_of(tree: &Path) -> PathBuf {
    git(tree, &["rev-parse", "--absolute-git-dir"]).into()
}

/// What is wrong once `tree` was to be cleared: the clearing did not end or did not work, the ignored
/// copy `api/local.toml` is still there, or something stands at the name of the note.
fn wrong_after_clearing(trees: &Trees, tree: &Path) -> Vec<String> {
    let (tell, told) = mpsc::channel();
    let (clearing, cleared) = (trees.clone(), tree.to_owned());
    thread::spawn(move || tell.send(clearing.clear_copied(&cleared)));
    let mut wrong = Vec::new();
    match told.recv_timeout(Duration::from_secs(30)) {
        Ok(Ok(())) => {}
        Ok(Err(error)) => wrong.push(format!("it is not cleared: {error}")),
        Err(error) => wrong.push(format!("the clearing does not end: {error}")),
    }
    if tree.join("api/local.toml").exists() {
        wrong.push("the copy is still there".to_owned());
    }
    if fs::symlink_metadata(gits_own_of(tree).join(NOTE)).is_ok() {
        wrong.push("something stands at the name of the note".to_owned());
    }
    wrong
}

/// Whoever has the tree next may stand on a commit that ignores other files.
#[test]
fn a_copy_at_a_place_that_is_new_since_the_copying_is_cleared_away_and_what_stood_there_before_stays()
 {
    let (bench, trees, place) = ignoring_bench();
    let tree = &place.tree;
    let before = [
        ("web/local.toml", "key = 1\n"),
        ("built/deep/local.toml", "key = 1\n"),
        ("cache/deep/local.toml", "key = 1\n"),
        ("other/local.toml", "key = 2\n"),
        // A disk may keep a letter and its accent as two characters where git names them as one.
        ("web/e\u{301}.toml", "key = 1\n"),
    ];
    for (file, text) in before {
        write(tree, file, text);
    }
    copy_into(&bench, tree);

    let ignored = "moved/\nweb/\n!cache/\n";
    write(tree, ".gitignore", ignored);
    trees.commit(tree, "Round").unwrap();
    let copies = [
        "new.toml",
        "api/local.toml",
        "moved/deep/second.toml",
        // Git takes a folder with this in it for no repository.
        "moved/deep/.git/second.toml",
        "web/second.toml",
    ];
    for file in copies {
        write(tree, file, "key = 1\n");
    }
    git(tree, &["init", "-q", "moved/theirs"]);
    write(tree, "moved/theirs/local.toml", "key = 1\n");
    write(tree, "config/local.toml", "key = 2\n");

    trees.clear_copied(tree).unwrap();
    let stays = before.map(|(file, _)| file);
    let stays = stays.into_iter().chain(["moved/theirs/local.toml"]);
    let gone = copies.into_iter().chain(["config/local.toml"]);
    let mut wrong: Vec<String> = Vec::new();
    wrong.extend(
        stays
            .filter(|file| !tree.join(file).exists())
            .map(|file| format!("{file} is gone")),
    );
    wrong.extend(
        gone.filter(|file| tree.join(file).exists())
            .map(|file| format!("{file} is still there")),
    );
    assert!(wrong.is_empty(), "{wrong:#?}");

    // What stood there before is asked anew for whoever has the tree next.
    write(tree, "api/local.toml", "key = 1\n");
    copy_into(&bench, tree);
    trees.clear_copied(tree).unwrap();
    assert!(tree.join("api/local.toml").exists());
}

/// The pool would commit it to a branch for whoever has the tree next.
#[test]
fn a_copy_that_git_would_take_for_new_is_cleared_away_also_where_something_stood_before() {
    let (bench, trees, place) = ignoring_bench();
    let tree = &place.tree;
    for file in ["cache/built.toml", "own/local.toml"] {
        write(tree, file, "key = 1\n");
    }
    copy_into(&bench, tree);
    write(tree, ".gitignore", "!cache/\n!own/local.toml\n");
    write(tree, "cache/second.toml", "key = 1\n");

    trees.clear_copied(tree).unwrap();
    let mut left = vec!["cache/second.toml", "own/local.toml"];
    left.retain(|file| tree.join(file).exists());
    assert!(left.is_empty(), "{left:?}");
}

/// The commit makes a new file that git takes for work no copy, and says nothing of what git ignores.
#[test]
fn an_ignored_copy_at_a_new_place_is_cleared_away_also_when_the_commit_holds_the_same_bytes() {
    let (bench, trees, place) = ignoring_bench();
    let tree = &place.tree;
    copy_into(&bench, tree);
    write(tree, "refund.rs", "key = 1\n");
    trees.commit(tree, "Round").unwrap();
    for file in ["api/local.toml", "web/second.toml"] {
        write(tree, file, "key = 1\n");
    }

    trees.clear_copied(tree).unwrap();
    assert!(tree.join("web/second.toml").exists());
    assert!(!tree.join("api/local.toml").exists());
}

/// A worktree of the pool keeps git's directory from one run to the next, and an agent can write there.
#[test]
fn what_stood_in_a_tree_is_not_noted_through_a_link_that_was_left_for_the_note() {
    let (bench, trees, place) = ignoring_bench();
    let tree = &place.tree;
    let outside = bench.dir.path().join("outside.toml");
    fs::write(&outside, "theirs\n").unwrap();
    let gits_own = gits_own_of(tree);
    let unfinished = gits_own.join(format!("{NOTE}.unfinished"));
    symlink(&outside, unfinished).unwrap();
    write(tree, "web/local.toml", "key = 1\n");

    copy_into(&bench, tree);
    assert_eq!(fs::read_to_string(&outside).unwrap(), "theirs\n");
    // Only with a note are the two told apart.
    write(tree, "api/local.toml", "key = 1\n");
    trees.clear_copied(tree).unwrap();
    assert!(tree.join("web/local.toml").exists());
    assert!(!tree.join("api/local.toml").exists());
}

/// Nobody can say then what an agent copied on before this copying, so nothing that git ignores counts as
/// having stood in the tree.
#[test]
fn a_copying_notes_nothing_as_there_before_where_something_else_stands_at_the_name_of_the_note() {
    let mut wrong = Vec::new();
    for (left, script, is_copied_before, stays) in [
        (
            "a link that leads nowhere, before the first copying",
            "ln -s nowhere",
            false,
            false,
        ),
        (
            "a folder, between two copyings",
            "mkdir kept; echo 1 > kept/file; mv kept",
            true,
            true,
        ),
    ] {
        let (bench, trees, place) = ignoring_bench();
        let tree = &place.tree;
        let gits_own = gits_own_of(tree);
        if is_copied_before {
            copy_into(&bench, tree);
        }
        does(&gits_own, &format!("rm -f {NOTE}; {script} {NOTE}"));
        write(tree, "web/local.toml", "key = 1\n");

        copy_into(&bench, tree);
        let note = gits_own.join(NOTE);
        let is_noted = fs::symlink_metadata(&note).unwrap().is_file();
        if stays && !note.join("file").exists() {
            wrong.push(format!(
                "{left}: it was taken away, and nothing stood there until the note did"
            ));
        } else if !stays && !is_noted {
            wrong.push(format!("{left}: no file is at the name of the note"));
        }
        write(tree, "api/local.toml", "key = 1\n");
        let after = wrong_after_clearing(&trees, tree);
        wrong.extend(after.iter().map(|what| format!("{left}: {what}")));
        if tree.join("web/local.toml").exists() {
            wrong.push(format!(
                "{left}: the copy from before the copying is still there"
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// What stands there is all that says nobody knows what stood in the tree.
#[test]
fn a_copying_that_cannot_write_its_note_leaves_what_stands_at_the_name_of_the_note() {
    let (bench, trees, place) = ignoring_bench();
    let tree = &place.tree;
    let gits_own = gits_own_of(tree);
    copy_into(&bench, tree);
    let stuck = format!("{NOTE}.unfinished");
    let left = format!("rm {NOTE}; ln -s nowhere {NOTE}; mkdir {stuck}; echo 1 > {stuck}/file");
    does(&gits_own, &format!("{left}; chmod 500 {stuck}"));
    write(tree, "api/local.toml", "key = 1\n");

    let copied = copy(&bench, tree, &["config/local.toml"], Unfit::StopsAll);
    does(&gits_own, &format!("chmod 700 {stuck}"));
    let refused = copied.unwrap_err().to_string();
    assert!(refused.contains("could not be noted"), "{refused}");
    let wrong = wrong_after_clearing(&trees, tree);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Then nobody knows what stood in the tree before, and a private file must not stay for whoever has the
/// tree next.
#[test]
fn an_ignored_copy_is_cleared_away_also_when_something_else_took_the_place_of_the_note() {
    let mut wrong = Vec::new();
    for (left, script) in [
        (
            "a link to a file that names the copy",
            "printf 'api/local.toml\\0' > rows; ln -s rows",
        ),
        ("a pipe", "mkfifo"),
        ("a folder", "mkdir kept; echo 1 > kept/file; mv kept"),
    ] {
        let (bench, trees, place) = ignoring_bench();
        let tree = &place.tree;
        copy_into(&bench, tree);
        does(&gits_own_of(tree), &format!("rm {NOTE}; {script} {NOTE}"));
        write(tree, "api/local.toml", "key = 1\n");

        let after = wrong_after_clearing(&trees, tree);
        wrong.extend(after.iter().map(|what| format!("{left}: {what}")));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The reason of a run goes to the server, and git's own words name paths and commands of this machine.
#[test]
fn what_git_says_when_it_cannot_tell_what_a_tree_holds_is_no_part_of_the_reason() {
    let (bench, _trees, place) = ignoring_bench();
    let checkout = &bench.checkout;
    git(checkout, &["config", "filter.acme-seal.clean", "false"]);
    git(checkout, &["config", "filter.acme-seal.required", "true"]);
    let attributes = checkout.join(".git/info/attributes");
    fs::write(attributes, "refund.rs filter=acme-seal\n").unwrap();
    write(&place.tree, "refund.rs", "fn refund() {}\n");

    let refused = copy(&bench, &place.tree, &["config/local.toml"], Unfit::StopsAll);
    let Err(refused @ CopyError::Unnoted(_)) = refused else {
        panic!("{refused:?}");
    };
    assert!(!refused.to_string().contains("acme-seal"), "{refused}");
    assert!(!place.tree.join("config").exists());
}

#[test]
fn a_copy_made_between_two_copyings_does_not_count_as_there_before() {
    let (bench, trees, place) = ignoring_bench();
    let tree = &place.tree;
    copy_into(&bench, tree);
    write(tree, "api/local.toml", "key = 1\n");
    copy_into(&bench, tree);
    trees.clear_copied(tree).unwrap();
    assert!(!tree.join("api/local.toml").exists());
}

/// The one that had the tree before was killed, so nobody cleared it. The settings of the run that has it
/// now name no file, so what was copied is known by the time it came alone.
#[test]
fn a_tree_that_a_run_which_copies_nothing_gets_holds_nothing_that_came_since_the_first_copying() {
    let (bench, _trees, place) = ignoring_bench();
    let tree = &place.tree;
    write(tree, "built/shared.rs", "fn shared() {}\n");
    git(tree, &["add", "--force", "built/shared.rs"]);
    commit_past_yw(tree);
    let before = [
        "web/local.toml",
        "cache/deep/local.toml",
        "built/local.toml",
        "notes.txt",
    ];
    for file in before {
        write(tree, file, "key = 1\n");
    }
    copy_into(&bench, tree);
    // Another run's commit may ignore more than the one before.
    let ignored = "local.toml\nbuilt/\ncache/\nweb/\nmoved/\n";
    fs::write(bench.checkout.join(".git/info/exclude"), ignored).unwrap();
    let came = [
        "new.toml",
        "web/second.toml",
        "built/second.toml",
        "moved/deep/second.toml",
    ];
    for file in came {
        write(tree, file, "key = 1, on a line of its own\n");
    }
    git(tree, &["init", "-q", "moved/theirs"]);
    write(tree, "moved/theirs/local.toml", "key = 1\n");
    let outside = bench.dir.path().join("outside");
    write(&outside, "local.toml", "theirs\n");
    symlink(&outside, tree.join("moved/link")).unwrap();

    bench.trees.clear_since_copying(tree).unwrap();
    let gone = came
        .into_iter()
        .chain(["config/local.toml", "moved/theirs/local.toml"]);
    let is_there = |file: &&str| tree.join(file).exists();
    assert_eq!(gone.filter(is_there).collect::<Vec<_>>(), [""; 0]);
    let stays = before.into_iter().chain(["built/shared.rs", "refund.rs"]);
    let is_gone = |file: &&str| !tree.join(file).exists();
    assert_eq!(stays.filter(is_gone).collect::<Vec<_>>(), [""; 0]);
    assert!(outside.join("local.toml").exists());
    assert!(fs::symlink_metadata(gits_own_of(tree).join(NOTE)).is_err());

    // Without a note nothing says that anything was copied there.
    write(tree, "api/local.toml", "key = 2\n");
    bench.trees.clear_since_copying(tree).unwrap();
    assert!(tree.join("api/local.toml").exists());
}

/// What the note names as there before covers them: the folder that they were put into, or the file whose
/// place one took.
#[test]
fn the_copies_of_a_killed_run_go_from_a_tree_that_held_their_folder_or_their_file_before() {
    for (ignored, before) in [
        ("config/\n", "config/mine.toml"),
        ("local.toml\n", "config/local.toml"),
    ] {
        let (bench, _trees, place) = ignoring_bench();
        let tree = &place.tree;
        fs::write(bench.checkout.join(".git/info/exclude"), ignored).unwrap();
        write(tree, before, "mine\n");
        copy_into(&bench, tree);
        // The note is taken once, and another copying adds to it.
        copy_into(&bench, tree);

        bench.trees.clear_since_copying(tree).unwrap();
        assert!(!tree.join("config/local.toml").exists(), "{before}");
        assert_eq!(
            tree.join("config/mine.toml").exists(),
            before == "config/mine.toml"
        );
    }
}

/// What the agent of the killed one copied on goes as well, and a file of the same content stays that was there
/// before the first of them.
#[test]
fn a_run_that_copies_other_files_leaves_none_of_those_that_a_killed_one_left_in_its_tree() {
    let (bench, _trees, place) = ignoring_bench();
    let tree = &place.tree;
    let ignored = "config/\nlocal.toml\n";
    fs::write(bench.checkout.join(".git/info/exclude"), ignored).unwrap();
    write(tree, "config/mine.toml", "mine\n");
    write(tree, "web/local.toml", "key = 1\n");
    copy_into(&bench, tree);
    write(tree, "api/local.toml", "key = 1\n");

    write(&bench.checkout, "config/other.toml", "key = 3\n");
    let others = ["config/other.toml"];
    copy(&bench, tree, &others, Unfit::StopsAll).unwrap();
    let next = bench.trees.clone().with_copied(paths(&others));
    next.clear_copied(tree).unwrap();
    let left = [
        "config/local.toml",
        "config/other.toml",
        "api/local.toml",
        "config/mine.toml",
        "web/local.toml",
    ];
    let left = left.into_iter().filter(|file| tree.join(file).exists());
    assert_eq!(
        left.collect::<Vec<_>>(),
        ["config/mine.toml", "web/local.toml"]
    );
}

/// Neither guess is right then: one leaves a private file there, and the other takes one away that is not
/// the run's.
#[test]
fn a_tree_is_not_cleared_while_nobody_can_say_what_was_there_before() {
    let (bench, trees, place) = ignoring_bench();
    let tree = &place.tree;
    let gits_own = gits_own_of(tree);
    let files = || -> BTreeSet<PathBuf> {
        let entries = fs::read_dir(&gits_own).unwrap();
        entries.map(|entry| entry.unwrap().path()).collect()
    };
    write(tree, "web/local.toml", "key = 1\n");
    let before = files();
    copy_into(&bench, tree);
    let after = files();
    let noted: Vec<&PathBuf> = after.difference(&before).collect();
    let [note] = noted[..] else {
        panic!("{noted:?}");
    };

    let set = |mode| fs::set_permissions(note, fs::Permissions::from_mode(mode)).unwrap();
    set(0o000);
    let cleared = trees.clear_copied(tree);
    set(0o600);
    assert!(cleared.is_err());
    for file in ["config/local.toml", "web/local.toml"] {
        assert!(tree.join(file).exists(), "{file}");
    }
}

/// Git skips what lies in a repository within the tree and says that all is well.
#[test]
fn what_was_copied_is_cleared_away_also_when_a_repository_was_made_around_it() {
    let around = [
        ("config/local.toml", "config/local.toml"),
        ("config/keys", "config/keys/deep/a.pem"),
        ("config", "config/.git/HEAD"),
    ];
    let mut left = Vec::new();
    for (row, copied) in around {
        let (bench, trees, place) = bench(&[row]);
        let tree = &place.tree;
        if row == "config" {
            write(tree, "config/shared.toml", "theirs\n");
            bench.trees.commit(tree, "Theirs").unwrap();
        }
        git(tree, &["init", "-q", "config"]);
        for file in ["config/local.toml", "config/keys/deep/a.pem"] {
            write(tree, file, "key = 1\n");
        }
        let outside = bench.dir.path().join("outside");
        write(&outside, "local.toml", "theirs\n");
        symlink(&outside, tree.join("config/keys/link")).unwrap();

        trees.clear_copied(tree).unwrap();
        left.extend(tree.join(copied).exists().then_some(row));
        assert_eq!(tree.join("config/shared.toml").exists(), row == "config");
        assert!(outside.join("local.toml").exists(), "{row}");
    }
    assert!(left.is_empty(), "of {left:?}");
}

#[test]
fn a_file_that_a_link_in_the_tree_leads_to_is_not_cleared_away() {
    let (bench, trees, place) = bench(&["config/local.toml"]);
    let outside = bench.dir.path().join("outside");
    write(&outside, "local.toml", "theirs\n");
    symlink(&outside, place.tree.join("config")).unwrap();
    trees.clear_copied(&place.tree).unwrap();
    assert!(outside.join("local.toml").exists());
}

/// No file is copied into a submodule, so what stands there is the submodule's own.
#[test]
fn a_file_of_a_submodule_that_the_commit_holds_is_not_cleared_away() {
    let (bench, trees, place) = bench(&["config/local.toml"]);
    let tree = &place.tree;
    write(&bench.remote, "local.toml", "theirs\n");
    git(&bench.remote, &["add", "local.toml"]);
    git(&bench.remote, &["commit", "-q", "-m", "Local"]);
    let add = ["add", bench.remote.to_str().unwrap(), "config"];
    git(tree, &[&SUBMODULE[..], &add].concat());
    trees.commit(tree, "Settings").unwrap();
    let held = git(tree, &["ls-tree", "HEAD", "config"]);
    assert!(held.starts_with("160000 commit"), "{held}");

    trees.clear_copied(tree).unwrap();
    assert!(tree.join("config/local.toml").exists());
    let submodule = tree.join("config");
    assert_eq!(git(&submodule, &["status", "--porcelain"]), "");
}

#[test]
fn a_copied_file_that_cannot_be_cleared_away_is_an_error() {
    for in_a_repository in [false, true] {
        let (_bench, trees, place) = bench(&["config/local.toml"]);
        write(&place.tree, "config/local.toml", "key = 1\n");
        if in_a_repository {
            git(&place.tree, &["init", "-q", "config"]);
        }
        let folder = place.tree.join("config");
        let set = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).unwrap();
        set(0o500);
        let cleared = trees.clear_copied(&place.tree);
        set(0o700);
        let Err(TreeError::Refused { said, .. }) = cleared else {
            panic!("{in_a_repository}: {cleared:?}");
        };
        assert!(said.contains("config/local.toml"), "{said}");
        trees.clear_copied(&place.tree).unwrap();
    }
}
