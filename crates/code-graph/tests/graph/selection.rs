//! Which files of a checkout are read, and what is told of the others.

use std::collections::BTreeMap;
use std::fs::File;

use yw_code_graph::{Exclusion, View};
use yw_code_model::answer::Found;
use yw_code_model::gaps::GapReason;
use yw_code_model::names::Language;

use crate::support::{Checkout, gaps, path, roots};

const MANY_BYTES: usize = 2 * 1024 * 1024 + 1;

#[test]
fn a_census_tells_what_would_be_read_and_writes_nothing() {
    let checkout = Checkout::of(&[
        (".gitignore", "hidden.rs\nlocal/\n"),
        (
            "Cargo.toml",
            "[package]\nname = \"post\"\nversion = \"0.1.0\"\n",
        ),
        ("src/lib.rs", "pub fn send() {}\n"),
        ("client.php", "<?php\nfunction send() {}\n"),
        ("notes.zig", "pub fn send() void {}\n"),
        ("README.md", "How to send.\n"),
        // What Git ignores is of no view, wherever it came from.
        ("hidden.rs", "pub fn excluded() {}\n"),
        ("local/copied.rs", "pub fn excluded() {}\n"),
        // What nobody wrote here, or nobody may read, is left out though Git knows it.
        ("vendor/own.rs", "pub fn excluded() {}\n"),
        ("web/node_modules/own.rs", "pub fn excluded() {}\n"),
        (".github/own.rs", "pub fn excluded() {}\n"),
        (".env", "KEY=made-up\n"),
        ("deploy/server.pem", "made-up\n"),
        // A name of keys is left alone for source code only, and no adapter reads this.
        ("config/credentials.yml", "key: made-up\n"),
    ]);
    checkout.commit();
    #[cfg(unix)]
    {
        let outside = checkout.temp.path().join("outside.rs");
        std::fs::write(&outside, "pub fn excluded() {}\n").unwrap();
        std::os::unix::fs::symlink(outside, checkout.root.join("link.rs")).unwrap();
        checkout.git(&["add", "link.rs"]);
    }
    let links = u64::from(cfg!(unix));
    // Another repository that stands here untracked is on the disk and in no commit.
    checkout.write("nested/own.rs", "pub fn excluded() {}\n");
    checkout.git(&["-C", "nested", "init", "-q"]);
    checkout.git(&["-C", "nested", "add", "."]);
    checkout.git(&["-C", "nested", "commit", "-qm", "nested"]);

    for view in [View::Working, View::Staged] {
        let census = checkout.graph.census(&view).unwrap();
        assert_eq!(census.root, checkout.root);
        assert_eq!(
            census.languages,
            BTreeMap::from([(Language::rust(), 1), (Language::php(), 1)])
        );
        assert_eq!(census.packages.len(), 1);
        assert_eq!(census.packages[0].name, "post");
        let mut excluded = BTreeMap::from([
            // The last of the four is `.gitignore`, which begins with a dot as `.github` does.
            (Exclusion::Directory, 4),
            (Exclusion::Secret, 3),
        ]);
        let others = links + u64::from(view == View::Working);
        if others > 0 {
            excluded.insert(Exclusion::NotAFile, others);
        }
        assert_eq!(census.excluded, excluded, "{view:?}");
        assert_eq!(
            census.unread,
            BTreeMap::from([("md".to_owned(), 1), ("zig".to_owned(), 1)])
        );
    }
    assert!(!checkout.cache().exists());

    // What is kept tells of the files as the census does.
    checkout.graph.synchronise(&View::Working).unwrap();
    let status = checkout.graph.status(&View::Working).unwrap();
    assert!(status.current);
    let coverage = status.kept.unwrap().coverage;
    let languages: Vec<_> = coverage.languages.into_keys().collect();
    assert_eq!(languages, [Language::php(), Language::rust()]);
    assert_eq!(coverage.unread, 2);

    let answer = checkout.explore("excluded()");
    assert_eq!((answer.found(), roots(&answer)), (Found::No, Vec::new()));
}

#[cfg(unix)]
#[test]
fn a_file_is_not_read_through_a_link_that_took_the_place_of_its_directory() {
    let checkout = Checkout::of(&[("mail/own.rs", "pub fn send() {}\n")]);
    checkout.commit();
    assert_eq!(roots(&checkout.explore("send()")), ["mail/own.rs#send"]);
    let outside = checkout.temp.path().join("outside");
    std::fs::rename(checkout.root.join("mail"), &outside).unwrap();
    std::os::unix::fs::symlink(&outside, checkout.root.join("mail")).unwrap();
    assert_eq!(roots(&checkout.explore("send()")), [""; 0]);
}

#[test]
fn a_file_over_the_limit_of_its_kind_is_a_gap_in_every_view() {
    let lock =
        r#"{"lockfileVersion": 3, "packages": {"node_modules/left-pad": {"version": "1.3.0"}}}"#;
    let checkout = Checkout::of(&[
        (
            "package.json",
            r#"{"name": "acme-web", "version": "2.0.0", "dependencies": {"left-pad": "^1.3.0"}}"#,
        ),
        // A lock file is read far beyond the limit of a source file.
        (
            "package-lock.json",
            &format!("{lock}{}", " ".repeat(MANY_BYTES)),
        ),
        ("small.ts", "export function send() {}\n"),
        (
            "large.ts",
            &format!("export function lost() {{}}{}", " ".repeat(MANY_BYTES)),
        ),
        ("large.tmpl", &" ".repeat(MANY_BYTES)),
        // Data hides nothing, however much of it there is.
        ("large.bin", &"\0".repeat(MANY_BYTES)),
    ]);
    let commit = checkout.commit();
    for view in [View::Working, View::Staged, View::Revision(commit)] {
        let answer = checkout.explore_in(&view, "lost()");
        assert_eq!(answer.found(), Found::Incomplete, "{view:?}");
        let too_large = ["FileTooLarge large.tmpl", "FileTooLarge large.ts"];
        assert_eq!(gaps(&answer), too_large, "{view:?}");
        let census = checkout.graph.census(&view).unwrap();
        assert_eq!(census.packages[0].dependencies[0].locked, ["1.3.0"]);
    }

    let lock = File::create(checkout.root.join("package-lock.json")).unwrap();
    lock.set_len(64 * 1024 * 1024 + 1).unwrap();
    let document = File::create(checkout.root.join("openapi.json")).unwrap();
    document.set_len(16 * 1024 * 1024 + 1).unwrap();
    let census = checkout.graph.census(&View::Working).unwrap();
    let of_reason = |reason| -> Vec<_> {
        let gaps = census.gaps.iter().filter(|gap| gap.reason == reason);
        gaps.filter_map(|gap| gap.path.clone()).collect()
    };
    let unread = of_reason(GapReason::OperationsUnread);
    assert_eq!(unread, [path("openapi.json")]);
    assert_eq!(
        of_reason(GapReason::FileTooLarge),
        [
            path("large.tmpl"),
            path("large.ts"),
            path("openapi.json"),
            path("package-lock.json")
        ]
    );
    assert_eq!(census.packages[0].dependencies[0].locked, [""; 0]);
}
