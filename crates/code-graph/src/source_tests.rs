use std::fs;
use std::path::Path;
use std::process::Command;

use yw_code_languages::Languages;
use yw_code_model::names::RelativePath;

use super::Files;
use crate::error::Error;
use crate::git::Repo;
use crate::view::Fixed;

fn git(directory: &Path, args: &[&str]) {
    let done = Command::new("git")
        .current_dir(directory)
        .args(args)
        .status()
        .unwrap();
    assert!(done.success(), "{args:?}");
}

#[test]
fn a_file_that_changes_after_the_files_were_listed_is_never_read_as_the_listed_one() {
    let temp = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| fs::write(temp.path().join(name), text).unwrap();
    git(temp.path(), &["init", "-q"]);
    write("a.rs", "fn a() {}\n");
    write("b.rs", "fn b() {}\n");
    git(temp.path(), &["add", "."]);
    let repo = Repo::discover(temp.path()).unwrap();
    let languages = Languages::standard();
    let list = |view| Files::of(&repo, &languages, view).unwrap();
    let a = RelativePath::parse("a.rs").unwrap();

    let (working, staged) = (list(&Fixed::Working), list(&Fixed::Staged));
    assert_eq!(working.text(&a).unwrap(), b"fn a() {}\n");
    assert!(working.are_still().unwrap() && staged.are_still().unwrap());

    // As long as the text before it.
    write("a.rs", "fn c() {}\n");
    assert!(matches!(working.text(&a), Err(Error::Moved)));
    assert!(!working.are_still().unwrap());
    // The staging area still has the text that was put there.
    assert_eq!(staged.text(&a).unwrap(), b"fn a() {}\n");
    assert!(staged.are_still().unwrap());

    let working = list(&Fixed::Working);
    write("new.rs", "fn new() {}\n");
    assert!(!working.are_still().unwrap());
    git(temp.path(), &["add", "."]);
    assert!(!staged.are_still().unwrap());
}
