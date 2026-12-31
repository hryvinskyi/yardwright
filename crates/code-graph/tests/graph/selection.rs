//! Which files of a checkout are read, and what is told of the others.

use std::collections::BTreeMap;
use std::fs::File;

use yw_code_graph::{Asking, Exclusion, Limits, View};
use yw_code_model::answer::Found;
use yw_code_model::gaps::GapReason;
use yw_code_model::names::Language;

use crate::support::{Checkout, changes, gaps, path, roots};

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
    let checkout = Checkout::of(&[
        ("mail/own.rs", "pub fn send() {}\n"),
        ("mail/below/own.rs", "pub fn seal() {}\n"),
    ]);
    checkout.commit();
    assert_eq!(roots(&checkout.explore("send()")), ["mail/own.rs#send"]);
    assert_eq!(
        roots(&checkout.explore("seal()")),
        ["mail/below/own.rs#seal"]
    );
    let outside = checkout.temp.path().join("outside");
    std::fs::rename(checkout.root.join("mail"), &outside).unwrap();
    std::os::unix::fs::symlink(&outside, checkout.root.join("mail")).unwrap();
    assert_eq!(roots(&checkout.explore("send()")), [""; 0]);
    assert_eq!(roots(&checkout.explore("seal()")), [""; 0]);
}

#[cfg(unix)]
#[test]
fn a_file_that_may_not_be_opened_is_a_gap_and_the_others_are_read() {
    use std::fs::{Permissions, set_permissions};
    use std::os::unix::fs::PermissionsExt;

    let closed = [
        "app.conf",
        "closed",
        "fresh/new",
        "lost.py",
        "package.json",
        "vendor",
    ];
    let checkout = Checkout::of(&[
        ("src/a.py", "def alpha():\n    pass\n"),
        ("app.conf", "listen 80\n"),
        ("closed/own.py", "def lost():\n    pass\n"),
        ("lost.py", "def lost():\n    pass\n"),
        ("package.json", r#"{"name": "acme-web"}"#),
    ]);
    checkout.git(&["add", "."]);
    // Git does not know what stands in these. One of them is left out whatever it holds.
    checkout.write("fresh/new/own.py", "def lost():\n    pass\n");
    checkout.write("vendor/own.py", "def lost():\n    pass\n");
    let set = |mode| {
        for name in closed {
            set_permissions(checkout.root.join(name), Permissions::from_mode(mode)).unwrap();
        }
    };
    set(0o000);
    let asking = Asking::default();
    let ask = |question| checkout.graph.explore(&View::Working, question, &asking);
    let (known, lost) = (ask("alpha()"), ask("lost()"));
    let census = checkout.graph.census(&View::Working);
    // A directory that nobody may open could not be deleted after the test.
    set(0o755);

    assert_eq!(roots(&known.unwrap()), ["src/a.py#alpha"]);
    let lost = lost.unwrap();
    assert_eq!(lost.found(), Found::Incomplete);
    // In a directory with a file that Git knows there may be others.
    let named = [
        "app.conf",
        "closed",
        "closed/own.py",
        "fresh/new",
        "lost.py",
        "package.json",
    ];
    assert_eq!(
        gaps(&lost),
        named.map(|path| format!("GrammarError {path}"))
    );
    let census = census.unwrap();
    let told = census.gaps.iter().filter_map(|gap| gap.path.clone());
    assert_eq!(told.collect::<Vec<_>>(), named.map(path));
    // As soon as they may be opened they are read.
    assert_eq!(
        roots(&checkout.explore("lost()")),
        [
            "closed/own.py#lost",
            "fresh/new/own.py#lost",
            "lost.py#lost"
        ]
    );
}

#[test]
fn what_a_file_holds_that_only_one_state_could_read_is_neither_gone_nor_new() {
    let small = "export function send() {}\n";
    let large = format!("{small}{}", " ".repeat(MANY_BYTES));
    let changed = |before: &str, after: &str| {
        let checkout = Checkout::of(&[("code.ts", before)]);
        checkout.commit();
        checkout.write("code.ts", after);
        let answer = checkout.impact("HEAD", &View::Working, Limits::default());
        (answer.found(), changes(&answer), gaps(&answer))
    };
    let unread = || {
        (
            Found::Incomplete,
            Vec::<String>::new(),
            vec!["FileTooLarge code.ts".to_owned()],
        )
    };
    assert_eq!(changed(small, &large), unread());
    assert_eq!(changed(&large, small), unread());

    // The same file under another name, which Git pairs with the one that it was.
    let renamed = |before: &str, after: &str| {
        let checkout = Checkout::of(&[("code.ts", before)]);
        checkout.commit();
        checkout.git(&["mv", "code.ts", "other.ts"]);
        checkout.write("other.ts", after);
        let answer = checkout.impact("HEAD", &View::Working, Limits::default());
        (changes(&answer), gaps(&answer))
    };
    let unread = |path: &str| (Vec::<String>::new(), vec![format!("FileTooLarge {path}")]);
    assert_eq!(
        [renamed(small, &large), renamed(&large, small)],
        [unread("other.ts"), unread("code.ts")]
    );
}

#[cfg(unix)]
#[test]
fn a_manifest_that_may_not_be_opened_has_not_lost_its_dependencies() {
    use std::fs::{Permissions, set_permissions};
    use std::os::unix::fs::PermissionsExt;

    let manifest = r#"{"name": "acme-web", "dependencies": {"left-pad": "^1.3.0"}}"#;
    let checkout = Checkout::of(&[("package.json", manifest)]);
    checkout.commit();
    let file = checkout.root.join("package.json");
    set_permissions(&file, Permissions::from_mode(0o000)).unwrap();
    let answer = checkout.impact("HEAD", &View::Working, Limits::default());
    assert_eq!(changes(&answer), [""; 0]);
    assert_eq!(gaps(&answer), ["GrammarError package.json"]);
}

#[cfg(unix)]
#[test]
fn a_file_that_git_forgot_in_a_directory_that_may_not_be_opened_is_not_gone() {
    use std::fs::{Permissions, set_permissions};
    use std::os::unix::fs::PermissionsExt;

    use yw_code_graph::{Anchor, Evidence, Part, Verdict};

    let checkout = Checkout::of(&[("closed/own.py", "def lost():\n    pass\n")]);
    checkout.commit();
    checkout.git(&["rm", "-q", "--cached", "closed/own.py"]);
    let closed = checkout.root.join("closed");
    set_permissions(&closed, Permissions::from_mode(0o000)).unwrap();
    let asking = Asking::default();
    let answer = checkout.graph.impact("HEAD", &View::Working, &asking);
    let cited = Anchor {
        id: "Notes.md#lost".into(),
        path: "closed/own.py".into(),
        symbol: "lost".into(),
        part: Part::Definition,
    };
    let checked = checkout
        .graph
        .check_anchors("HEAD", &View::Working, &[cited]);
    // A directory that nobody may open could not be deleted after the test.
    set_permissions(&closed, Permissions::from_mode(0o755)).unwrap();
    let answer = answer.unwrap();
    assert_eq!(changes(&answer), [""; 0]);
    assert_eq!(gaps(&answer), ["GrammarError closed"]);
    let check = &checked.unwrap().checks[0];
    let reason = "closed_file";
    assert_eq!(check.after, Evidence::Uncertain { reason });
    assert_eq!(check.verdict, Verdict::Uncertain);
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
