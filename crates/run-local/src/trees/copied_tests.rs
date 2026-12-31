//! How much is copied at most, that copying ends between two files, and what comes of a file when something
//! else took its place, or a place in the tree, since it was looked at.

use std::collections::BTreeMap;
use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use nix::sys::stat::Mode;
use nix::unistd::mkfifo;
use tempfile::TempDir;

use yw_domain::run::copied::CopiedPaths;

use super::copied::{CopyError, Copying, Limits, Why};
use super::known_to_git::Index;

/// A checkout with three files of four bytes each, and a tree with nothing in it.
fn places() -> (TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let (checkout, tree) = (dir.path().join("checkout"), dir.path().join("tree"));
    fs::create_dir_all(checkout.join("fixtures/deep")).unwrap();
    fs::create_dir(&tree).unwrap();
    for file in ["fixtures/a", "fixtures/b", "fixtures/deep/c"] {
        fs::write(checkout.join(file), "four").unwrap();
    }
    (dir, checkout, tree)
}

fn paths(rows: &[&str]) -> CopiedPaths {
    CopiedPaths::parse(rows.iter().map(|row| (*row).to_owned()).collect()).unwrap()
}

#[test]
fn a_file_counts_once_and_what_goes_beyond_a_limit_names_it() {
    let (_dir, checkout, tree) = places();
    let going = AtomicBool::new(false);
    let copying = Copying::new(&checkout, &tree, Duration::from_secs(60), &going);
    let paths = paths(&["fixtures", "fixtures/a"]);
    let found = |files, bytes| copying.look(&paths, Limits { files, bytes });
    assert_eq!(found(3, 12).unwrap().files.len(), 3);
    let many = found(2, 12).unwrap_err().to_string();
    assert!(many.contains("more than 2 files"), "{many}");
    let large = found(3, 11).unwrap_err().to_string();
    assert!(large.contains("more than 11 bytes"), "{large}");
}

#[test]
fn a_stop_or_the_end_of_the_time_ends_the_look_and_the_copying() {
    let (_dir, checkout, tree) = places();
    let (going, stopped) = (AtomicBool::new(false), AtomicBool::new(true));
    let copying = |time, stop| Copying::new(&checkout, &tree, Duration::from_secs(time), stop);
    let paths = paths(&["fixtures"]);
    let limits = Limits {
        files: 3,
        bytes: 12,
    };
    let files = copying(60, &going).look(&paths, limits).unwrap().files;

    let cut_off = copying(60, &stopped);
    assert!(matches!(
        cut_off.look(&paths, limits),
        Err(CopyError::Stopped)
    ));
    assert!(matches!(cut_off.put_all(&files), Err(CopyError::Stopped)));
    let late = copying(0, &going);
    assert!(matches!(
        late.look(&paths, limits),
        Err(CopyError::OutOfTime)
    ));
    assert!(matches!(late.put_all(&files), Err(CopyError::OutOfTime)));
    assert_eq!(fs::read_dir(&tree).unwrap().count(), 0);
}

/// Something came into the place of a file since it was looked at.
#[test]
fn a_file_that_cannot_be_written_leaves_no_part_of_it_and_the_others_are_there() {
    let (_dir, checkout, tree) = places();
    let going = AtomicBool::new(false);
    let copying = Copying::new(&checkout, &tree, Duration::from_secs(60), &going);
    let limits = Limits {
        files: 3,
        bytes: 12,
    };
    let files = copying.look(&paths(&["fixtures"]), limits).unwrap().files;
    fs::create_dir_all(tree.join("fixtures/a")).unwrap();
    let refused = copying.put_all(&files).unwrap();
    let refused: Vec<String> = refused.iter().map(ToString::to_string).collect();
    assert_eq!(refused.len(), 1);
    assert!(
        refused[0].starts_with("fixtures/a: it could not be written"),
        "{refused:?}"
    );
    let held = fs::read_dir(tree.join("fixtures")).unwrap();
    let mut held: Vec<_> = held.map(|entry| entry.unwrap().file_name()).collect();
    held.sort();
    assert_eq!(held, ["a", "b", "deep"]);
}

/// Copies `fixtures/deep/c` after `change` was made to the checkout that it was found in. It must be
/// refused, for the reason that is answered, and the tree must have nothing at its place.
fn refused_after(change: impl FnOnce(&Path)) -> String {
    let (_dir, checkout, tree) = places();
    let going = AtomicBool::new(false);
    let copying = Copying::new(&checkout, &tree, Duration::from_secs(60), &going);
    let limits = Limits { files: 1, bytes: 4 };
    let found = copying.look(&paths(&["fixtures/deep/c"]), limits).unwrap();
    change(&checkout);
    let refused = copying.put_all(&found.files).unwrap();
    assert!(!tree.join("fixtures/deep/c").exists(), "{refused:?}");
    assert_eq!(refused.len(), 1);
    refused[0].to_string()
}

#[test]
fn a_link_that_came_into_the_place_of_a_file_is_not_followed() {
    let refused = refused_after(|checkout| {
        let file = checkout.join("fixtures/deep/c");
        fs::remove_file(&file).unwrap();
        symlink(checkout.join("fixtures/a"), file).unwrap();
    });
    assert_eq!(refused, "fixtures/deep/c: it is a link");
}

#[test]
fn a_link_that_came_into_the_place_of_a_folder_is_not_followed() {
    let refused = refused_after(|checkout| {
        let (folder, moved) = (checkout.join("fixtures/deep"), checkout.join("moved"));
        fs::rename(&folder, &moved).unwrap();
        symlink(moved, folder).unwrap();
    });
    assert_eq!(refused, "fixtures/deep/c: fixtures/deep is a link");
}

/// To open a pipe is to wait for somebody who writes into it.
#[test]
fn a_pipe_that_came_into_the_place_of_a_file_is_refused_at_once() {
    let refused = refused_after(|checkout| {
        let file = checkout.join("fixtures/deep/c");
        fs::remove_file(&file).unwrap();
        mkfifo(&file, Mode::S_IRWXU).unwrap();
    });
    assert_eq!(
        refused,
        "fixtures/deep/c: it is neither a file nor a folder"
    );
}

#[test]
fn nothing_is_written_where_a_link_leads_that_came_into_the_place_of_a_folder_of_the_tree() {
    let (dir, checkout, tree) = places();
    let going = AtomicBool::new(false);
    let copying = Copying::new(&checkout, &tree, Duration::from_secs(60), &going);
    let outside = dir.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::create_dir(tree.join("fixtures")).unwrap();
    symlink(&outside, tree.join("fixtures/deep")).unwrap();
    let files = BTreeMap::from([("fixtures/deep/c".into(), 0o600)]);
    let refused = copying.put_all(&files).unwrap();
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0, "{refused:?}");
    let refused: Vec<String> = refused.iter().map(ToString::to_string).collect();
    assert_eq!(
        refused,
        ["fixtures/deep/c: fixtures/deep is a link in the tree"]
    );
}

#[test]
fn a_link_in_the_place_of_a_file_of_the_tree_is_replaced_and_not_written_through() {
    let (dir, checkout, tree) = places();
    let going = AtomicBool::new(false);
    let copying = Copying::new(&checkout, &tree, Duration::from_secs(60), &going);
    let (outside, place) = (dir.path().join("outside"), tree.join("fixtures/a"));
    fs::write(&outside, "theirs").unwrap();
    fs::create_dir(tree.join("fixtures")).unwrap();
    symlink(&outside, &place).unwrap();
    let files = BTreeMap::from([("fixtures/a".into(), 0o600)]);
    let refused = copying.put_all(&files).unwrap();
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!(fs::read_to_string(outside).unwrap(), "theirs");
    assert!(!place.is_symlink());
    assert_eq!(fs::read_to_string(place).unwrap(), "four");
}

#[test]
fn a_copy_has_no_right_that_was_taken_from_the_file_since_it_was_looked_at() {
    let (_dir, checkout, tree) = places();
    let going = AtomicBool::new(false);
    let copying = Copying::new(&checkout, &tree, Duration::from_secs(60), &going);
    fs::set_permissions(checkout.join("fixtures/a"), Permissions::from_mode(0o600)).unwrap();
    let files = BTreeMap::from([("fixtures/a".into(), 0o644)]);
    let refused = copying.put_all(&files).unwrap();
    assert!(refused.is_empty(), "{refused:?}");
    let copied = fs::metadata(tree.join("fixtures/a")).unwrap();
    assert_eq!(copied.permissions().mode() & 0o777, 0o600);
}

/// One name in two forms, which some disks take for one file.
const COMPOSED: &str = "fixtures/cl\u{e9}";
const DECOMPOSED: &str = "fixtures/cle\u{301}";

/// The index of `tree` with one entry, of this kind and at this path.
fn index_with<'a>(tree: &'a Path, kind: &str, path: &str) -> Index<'a> {
    let listed = format!("{kind} {} 0\t{path}\0", "0".repeat(40));
    Index::read(tree, listed.as_bytes())
}

#[test]
fn the_disk_says_whether_a_file_is_the_one_that_git_tracks_under_another_form_of_its_name() {
    let (_dir, _, tree) = places();
    let index = index_with(&tree, "100644", COMPOSED);
    fs::create_dir(tree.join("fixtures")).unwrap();
    fs::write(tree.join(COMPOSED), "kept").unwrap();
    let is_one_file = tree.join(DECOMPOSED).exists();
    let is_tracked = || {
        let why = index.forbids(Path::new(DECOMPOSED));
        assert!(matches!(why, None | Some(Why::Tracked)), "{why:?}");
        why.is_some()
    };
    assert_eq!(is_tracked(), is_one_file, "nothing else at the place");
    fs::write(tree.join(DECOMPOSED), "other").unwrap();
    assert_eq!(is_tracked(), is_one_file, "a file at the place");
}

/// Nobody can tell then whether the disk takes the two names for one.
#[test]
fn a_place_is_gits_under_another_form_of_its_name_when_the_disk_shows_nothing_at_the_name_git_has()
{
    let (_dir, _, tree) = places();
    let place = Path::new(DECOMPOSED);
    let tracked = index_with(&tree, "100644", COMPOSED);
    assert!(matches!(tracked.forbids(place), Some(Why::Tracked)));

    let submodule = index_with(&tree, "160000", COMPOSED).forbids(&place.join("key.pem"));
    assert!(
        matches!(&submodule, Some(Why::InSubmodule(at)) if at == Path::new(COMPOSED)),
        "{submodule:?}"
    );

    let folder = tree.join("fixtures");
    fs::create_dir(&folder).unwrap();
    fs::write(tree.join(COMPOSED), "kept").unwrap();
    let set = |mode| fs::set_permissions(&folder, Permissions::from_mode(mode)).unwrap();
    set(0o000);
    let unseen = tracked.forbids(place);
    set(0o700);
    assert!(matches!(unseen, Some(Why::Tracked)), "{unseen:?}");
}
