use std::fs;
use std::path::{Path, PathBuf};

use super::*;

/// A directory with one file in it.
fn kept(above: &Path, name: &str) -> PathBuf {
    let directory = above.join(name);
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("graph.sqlite3"), "facts").unwrap();
    directory
}

fn names(directory: &Path) -> Vec<String> {
    let entries = fs::read_dir(directory).unwrap();
    let mut names: Vec<_> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn all_that_was_kept_goes_but_for_the_hold_that_stands_and_what_yw_did_not_make() {
    let home = tempfile::tempdir().unwrap();
    let tree = home.path().join("tree");
    let [standing, earlier, linked] = ["a", "b", "c"].map(|digit| digit.repeat(64));
    for name in [&standing, &earlier, "own", "notes"] {
        kept(&tree, name);
    }
    for file in ["graph.sqlite3", "graph-v3.sqlite3", "graph-v3.sqlite3-wal"] {
        fs::write(tree.join(file), "facts").unwrap();
    }
    fs::write(tree.join("notes.txt"), "mine").unwrap();
    let mut left = vec![standing.as_str(), "notes", "notes.txt"];
    let elsewhere = kept(home.path(), "elsewhere");
    if cfg!(unix) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(&elsewhere, tree.join(&linked)).unwrap();
        left.insert(1, &linked);
    }
    Caches::new(tree.clone())
        .clear(|| Some(standing.clone()))
        .unwrap();
    assert_eq!(names(&tree), left);
    assert_eq!(names(&tree.join(&standing)), ["graph.sqlite3"]);
    assert_eq!(names(&elsewhere), ["graph.sqlite3"]);

    fs::remove_dir_all(&tree).unwrap();
    let nothing_kept = Caches::new(tree.clone()).clear(|| Some(standing));
    assert_eq!(nothing_kept, Ok(()));
    assert!(!tree.exists());
}

#[test]
fn a_hold_that_begins_while_earlier_ones_are_deleted_keeps_its_directory() {
    let home = tempfile::tempdir().unwrap();
    let [earlier, begun] = ["a", "b"].map(|digit| digit.repeat(64));
    kept(home.path(), &earlier);
    let nobody_yet = || {
        kept(home.path(), &begun);
        None
    };
    Caches::new(home.path().to_owned())
        .clear(nobody_yet)
        .unwrap();
    assert_eq!(names(home.path()), [begun]);
}
