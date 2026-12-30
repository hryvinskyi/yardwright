//! The labelled examples beside this file, read by the adapters and asked of the engine.
//!
//! `README.md` says what the marks mean. Every mark of a directory that fails is told at once.

#![cfg(test)]

mod asking;
mod reading;

use std::path::Path;

use asking::Repository;
use reading::Example;

fn check(directory: &str) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/examples");
    let mut files: Vec<_> = std::fs::read_dir(root.join(directory))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    assert!(!files.is_empty(), "{directory} holds no example");
    let mut failed = Vec::new();
    for file in files {
        let example = Example::read(&file);
        let repository = Repository::of(&example);
        failed.extend(
            repository
                .failures(&example)
                .into_iter()
                .map(|failure| format!("{directory}/{}: {failure}", example.name)),
        );
    }
    assert!(failed.is_empty(), "\n{}", failed.join("\n"));
}

#[test]
fn rust() {
    check("rust");
}

#[test]
fn php() {
    check("php");
}

#[test]
fn typescript() {
    check("typescript");
}

#[test]
fn python() {
    check("python");
}

#[test]
fn mixed() {
    check("mixed");
}
