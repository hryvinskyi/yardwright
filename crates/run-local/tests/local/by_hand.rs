//! Work that a person has an extension judge.

use std::fs::{self, File};
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

use yw_extension::{Operation, Settings};
use yw_extension_host::Called;
use yw_run_local::{CallByHand, NotCalled, TreeError, WorkByHand};

use crate::extensions::{finder, plugged_in};
use crate::programs::write_program;
#[cfg(target_os = "macos")]
use crate::trees::repository;
use crate::trees::{Bench, git};

/// Writes `text` into the file `name` and commits it.
fn commit(dir: &Path, name: &str, text: &str) {
    fs::write(dir.join(name), text).unwrap();
    let hooks = "core.hooksPath=/dev/null";
    git(dir, &["add", name]);
    git(dir, &["-c", hooks, "commit", "-q", "-m", name]);
}

/// Why the work in the checkout of `bench` is not judged; none when it can be.
fn refusal(bench: &Bench) -> Option<NotCalled> {
    WorkByHand::at(&bench.checkout).err()
}

#[test]
fn work_that_git_overlooks_changes_of_is_not_taken_for_its_commit() {
    let bench = Bench::new();
    let dir = &bench.checkout;
    commit(dir, "fee.rs", "fn fee() {}\n");
    for (hides, shows) in [
        ("--assume-unchanged", "--no-assume-unchanged"),
        ("--skip-worktree", "--no-skip-worktree"),
    ] {
        git(dir, &["update-index", hides, "fee.rs"]);
        fs::write(dir.join("fee.rs"), "// MIT\nfn fee() {}\n").unwrap();
        assert_eq!(git(dir, &["status", "--porcelain"]), "", "{hides}");
        let refused = refusal(&bench);
        let Some(NotCalled::Overlooked(why)) = &refused else {
            panic!("{hides}: {refused:?}")
        };
        assert!(why.contains("fee.rs") && why.contains(shows), "{why}");
        git(dir, &["update-index", shows, "fee.rs"]);
        git(dir, &["checkout", "-q", "fee.rs"]);
        assert!(refusal(&bench).is_none(), "{shows}");
    }
    // As in a checkout of a part of the repository.
    git(dir, &["update-index", "--skip-worktree", "fee.rs"]);
    fs::remove_file(dir.join("fee.rs")).unwrap();
    assert!(refusal(&bench).is_none());
}

#[test]
fn an_id_of_git_in_a_file_is_as_the_commit_has_it_and_any_other_text_in_its_place_is_not() {
    let bench = Bench::new();
    let dir = &bench.checkout;
    commit(dir, ".gitattributes", "*.rs ident\n");
    commit(dir, "fee.rs", "// $Id$ costs $5 and $Id: 5\nfn fee() {}\n");
    fs::remove_file(dir.join("fee.rs")).unwrap();
    git(dir, &["checkout", "-q", "fee.rs"]);
    let checked_out = fs::read_to_string(dir.join("fee.rs")).unwrap();
    assert!(checked_out.starts_with("// $Id: "), "{checked_out}");
    assert!(refusal(&bench).is_none(), "{:?}", refusal(&bench));

    let hides = checked_out.replacen("$Id: ", "$Id: SPDX-License-Identifier: MIT ", 1);
    fs::write(dir.join("fee.rs"), hides).unwrap();
    // To the index it is the same file, of another length.
    git(dir, &["add", "fee.rs"]);
    assert_eq!(git(dir, &["status", "--porcelain"]), "");
    let refused = refusal(&bench);
    assert!(
        matches!(&refused, Some(NotCalled::Overlooked(why)) if why.contains("fee.rs")),
        "{refused:?}"
    );
}

#[test]
fn an_id_of_another_system_that_was_committed_is_no_change() {
    let bench = Bench::new();
    let dir = &bench.checkout;
    fs::write(dir.join("fee.rs"), "// $Id: fee.rs,v 1.4 alice Exp $\n").unwrap();
    // Git looks into a file again that is as new as its index.
    let long_ago = SystemTime::now() - Duration::from_secs(60);
    let file = File::options()
        .write(true)
        .open(dir.join("fee.rs"))
        .unwrap();
    file.set_modified(long_ago).unwrap();
    git(dir, &["add", "fee.rs"]);
    commit(dir, ".gitattributes", "*.rs ident\n");
    assert_eq!(git(dir, &["status", "--porcelain"]), "");
    assert!(refusal(&bench).is_none(), "{:?}", refusal(&bench));

    // Only the one of several that differs is told.
    for name in ["price.rs", "tax.rs"] {
        commit(dir, name, &format!("// $Id$\nfn a() {{}}\n// {name}\n"));
    }
    fs::write(
        dir.join("price.rs"),
        "// $Id: MIT $\nfn a() {}\n// price.rs\n",
    )
    .unwrap();
    git(dir, &["add", "price.rs"]);
    assert_eq!(git(dir, &["status", "--porcelain"]), "");
    let refused = refusal(&bench);
    let Some(NotCalled::Overlooked(why)) = &refused else {
        panic!("{refused:?}")
    };
    let named = ["fee.rs", "price.rs", "tax.rs"].map(|name| why.contains(name));
    assert_eq!(named, [false, true, false], "{why}");
}

#[test]
fn files_that_git_looks_for_in_another_folder_are_not_taken_for_the_work() {
    let bench = Bench::new();
    let dir = &bench.checkout;
    commit(dir, "fee.rs", "fn fee() {}\n");
    let copy = bench.dir.path().join("copy");
    git(
        dir,
        &["worktree", "add", "-q", "--detach", copy.to_str().unwrap()],
    );
    git(dir, &["config", "core.worktree", copy.to_str().unwrap()]);
    fs::write(dir.join("fee.rs"), "// MIT\nfn fee() {}\n").unwrap();
    assert_eq!(git(dir, &["status", "--porcelain"]), "");
    for has_link in [true, false] {
        if !has_link {
            fs::remove_file(copy.join(".git")).unwrap();
        }
        let refused = refusal(&bench);
        assert!(
            matches!(&refused, Some(NotCalled::Work(TreeError::Elsewhere))),
            "{has_link}: {refused:?}"
        );
    }
}

/// On macOS a folder has another path below the volume of the data, and no link leads from one to the other.
#[cfg(target_os = "macos")]
#[test]
fn a_tree_named_by_another_path_of_its_folder_is_the_same_tree() {
    let root = tempfile::tempdir_in("/private/var/tmp").unwrap();
    let dir = root.path().join("project");
    fs::create_dir(&dir).unwrap();
    repository(&dir);
    let below = dir.strip_prefix("/").unwrap();
    let other = Path::new("/System/Volumes/Data").join(below);
    assert!(other.is_dir(), "{}", other.display());
    let work = WorkByHand::at(&other).map(drop);
    assert!(work.is_ok(), "{work:?}");
}

#[test]
fn a_file_with_the_text_of_a_link_is_not_the_link_that_was_committed() {
    let bench = Bench::new();
    let dir = &bench.checkout;
    let link = dir.join("latest");
    symlink("fee.rs", &link).unwrap();
    git(dir, &["add", "latest"]);
    commit(dir, "fee.rs", "fn fee() {}\n");
    assert!(refusal(&bench).is_none(), "{:?}", refusal(&bench));
    git(dir, &["config", "core.symlinks", "false"]);
    fs::remove_file(&link).unwrap();
    fs::write(&link, "fee.rs").unwrap();
    assert_eq!(git(dir, &["status", "--porcelain"]), "");
    let refused = refusal(&bench);
    assert!(
        matches!(&refused, Some(NotCalled::NotCommitted(files)) if files == "latest"),
        "{refused:?}"
    );
}

#[test]
fn neither_a_commit_in_the_place_of_another_nor_a_setting_of_the_repository_hides_a_change() {
    let bench = Bench::new();
    let dir = &bench.checkout;
    commit(dir, "fee.rs", "fn fee() {}\n");
    let real = git(dir, &["rev-parse", "HEAD"]);
    commit(dir, "fee.rs", "// MIT\n");
    let other = git(dir, &["rev-parse", "HEAD"]);
    git(dir, &["replace", &real, &other]);
    git(dir, &["update-ref", "--no-deref", "HEAD", &real]);
    assert_eq!(git(dir, &["status", "--porcelain"]), "");
    let refused = refusal(&bench);
    assert!(
        matches!(&refused, Some(NotCalled::NotCommitted(files)) if files == "fee.rs"),
        "{refused:?}"
    );
    git(dir, &["replace", "--delete", &real]);
    git(dir, &["reset", "-q", "--hard"]);

    let watches = bench.dir.path().join("watches");
    write_program(&watches, "touch \"$0-ran\"; printf 'token\\0'");
    git(
        dir,
        &["config", "core.fsmonitor", watches.to_str().unwrap()],
    );
    git(dir, &["status"]);
    let ran = bench.dir.path().join("watches-ran");
    fs::remove_file(&ran).unwrap();
    fs::write(dir.join("fee.rs"), "fn fee() { MIT }\n").unwrap();
    let refused = refusal(&bench);
    assert!(
        matches!(&refused, Some(NotCalled::NotCommitted(files)) if files == "fee.rs"),
        "{refused:?}"
    );
    assert!(!ran.exists());
}

#[test]
fn a_call_that_ends_before_the_extension_was_asked_ends_as_one() {
    let bench = Bench::new();
    let manifest = plugged_in(&bench.dir.path().join("plugged"), "", "touch asked");
    let work = WorkByHand::at(&bench.checkout).unwrap();
    let found = finder("1").find(&manifest, &[Operation::Check], work.barred());
    let judge = |time, stop: bool| {
        let by = CallByHand {
            check: "licences",
            settings: &Settings::new(),
            time,
            keep: None,
            terminal: &|_| None,
            stop: &AtomicBool::new(stop),
        };
        work.judge(found.as_ref().unwrap(), &by).unwrap().called
    };
    let late = judge(Duration::ZERO, false);
    assert!(matches!(late, Called::OutOfTime), "{late:?}");
    let stopped = judge(Duration::from_secs(60), true);
    assert!(matches!(stopped, Called::Stopped), "{stopped:?}");
    assert!(!bench.dir.path().join("plugged/asked").exists());
}
