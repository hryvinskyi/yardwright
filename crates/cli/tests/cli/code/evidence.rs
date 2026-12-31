//! What a build and its tests hand over, as the binary takes it in and tells of it.

use std::path::Path;

use serde_json::{Value, json};
use yw_code_model::digest::Digest;

use super::{Checkout, git, section, status, text};

pub const API: &str = "<?php\nfunction send() {}\n";
pub const CLIENT: &str = "<?php\nfunction run() { deliver(); }\n";

/// A field of the wire format that holds bytes.
fn field(number: u8, bytes: &[u8]) -> Vec<u8> {
    let mut all = vec![number << 3 | 2, u8::try_from(bytes.len()).unwrap()];
    all.extend(bytes);
    all
}

/// What an index says of one place: the line, the columns, the symbol, and whether it is defined there.
fn document(path: &str, range: [u8; 3], is_definition: bool) -> Vec<u8> {
    let mut occurrence = field(1, &range);
    occurrence.extend(field(2, b"api/send"));
    occurrence.extend([3 << 3, u8::from(is_definition)]);
    let mut document = field(1, path.as_bytes());
    document.extend(field(2, &occurrence));
    document.extend([6 << 3, 1]);
    field(2, &document)
}

fn put(checkout: &Checkout, name: &str, bytes: &[u8]) -> String {
    let file = checkout.root.path().join(name);
    std::fs::write(&file, bytes).unwrap();
    file.to_str().unwrap().to_owned()
}

/// Writes an index of these files, and gives the arguments that take it in.
pub fn index(checkout: &Checkout, files: &[&str]) -> [String; 5] {
    let mut index = field(1, b"\x12\x06\x0a\x01x\x12\x011\x1a\x09file:///p");
    let mut texts = serde_json::Map::new();
    for path in files {
        index.extend(match *path {
            "api.php" => document(path, [1, 9, 13], true),
            _ => document(path, [1, 17, 24], false),
        });
        let bytes = std::fs::read(checkout.repo().join(path)).unwrap();
        texts.insert((*path).to_owned(), json!(Digest::of(&bytes)));
    }
    let manifest = json!({
        "revision": head(&checkout.repo()), "project_root": "file:///p", "build": "debug",
        "indexer": "x", "version": "1", "sha256": Digest::of(&index), "files": texts,
    });
    [
        "code".into(),
        "import-scip".into(),
        put(checkout, "index.scip", &index),
        "--manifest".into(),
        put(checkout, "index.json", manifest.to_string().as_bytes()),
    ]
}

fn head(repo: &Path) -> String {
    git(repo, &["rev-parse", "HEAD"]).trim().to_owned()
}

fn as_args(args: &[String]) -> Vec<&str> {
    args.iter().map(String::as_str).collect()
}

#[test]
fn a_status_names_the_files_that_a_new_index_of_a_build_no_longer_covers() {
    let installed = "vendor/client.php";
    let files = [
        ("api.php", API),
        ("client.php", CLIENT),
        (installed, CLIENT),
    ];
    let checkout = Checkout::of(&files);
    checkout.commit();
    let status = || checkout.told(&["code", "status", "--rev", "HEAD"]);
    let taken = checkout.told(&as_args(&index(&checkout, &["api.php", "client.php"])));
    let counted = "2 files · 2 occurrences · 1 bound reference · ";
    assert!(taken.contains(counted), "{taken}");
    let whole = status();
    let builds = section(&whole, "Builds");
    assert!(builds.contains("debug"), "{whole}");
    assert!(builds.trim_end().ends_with("· 1 bound name"), "{whole}");
    assert!(!whole.contains("client.php"), "{whole}");

    let taken = checkout.told(&as_args(&index(&checkout, &["api.php", installed])));
    let counted = "1 file · 1 occurrence · 0 bound references · ";
    assert!(taken.contains(counted), "{taken}");
    assert!(taken.contains("1 file is not read as code"), "{taken}");
    assert!(taken.contains("client.php"), "{taken}");
    let told = status();
    let lost = section(&told, "No longer covered by a build");
    assert!(
        lost.contains("client.php") && lost.contains("debug"),
        "{told}"
    );
    assert!(!lost.contains("api.php"), "{told}");
}

#[test]
fn a_required_level_that_does_not_hold_ends_with_one_and_names_the_files() {
    let checkout = Checkout::of(&[("api.php", API), ("client.php", CLIENT)]);
    checkout.commit();
    let sync = |level: &str| {
        let args = ["code", "sync", "--rev", "HEAD", "--require", level];
        checkout.yw(&args)
    };
    assert_eq!(status(&sync("php=declared")), 0);
    checkout.told(&as_args(&index(&checkout, &["api.php"])));
    let short = sync("php=semantic");
    assert_eq!(status(&short), 1, "{}", text(&short.stderr));
    let told = text(&short.stdout);
    let below = section(&told, "Covered below what is required");
    assert!(below.contains("client.php"), "{told}");
    assert!(!below.contains("api.php"), "{told}");
    assert!(
        text(&short.stderr).contains("1 file"),
        "{}",
        text(&short.stderr)
    );

    let args = [
        "--json",
        "code",
        "sync",
        "--rev",
        "HEAD",
        "--require",
        "php=semantic",
    ];
    let short: Value = serde_json::from_slice(&checkout.yw(&args).stdout).unwrap();
    assert_eq!(
        short["below"],
        json!([{ "path": "client.php", "language": "php", "level": "declared" }])
    );
    checkout.told(&as_args(&index(&checkout, &["api.php", "client.php"])));
    assert_eq!(status(&sync("php=semantic")), 0);
    // What nobody can meet is no requirement.
    for wrong in ["php=everything", "php", "gopher=semantic"] {
        assert_eq!(status(&sync(wrong)), 2, "{wrong}");
    }
}

#[test]
fn a_report_of_coverage_is_taken_in_and_its_tests_are_told_with_their_results() {
    let source = "<?php\nfunction send() {\n    return 1;\n}\n";
    let checkout = Checkout::of(&[("api.php", source)]);
    checkout.commit();
    let report = "TN:sends_once\nSF:api.php\nDA:3,1\nend_of_record\n";
    let manifest = json!({
        "revision": head(&checkout.repo()), "build": "debug", "tool": "counter", "version": "1",
        "sha256": Digest::of(report.as_bytes()), "tests": { "sends_once": "passed" },
    });
    let report = put(&checkout, "report.info", report.as_bytes());
    let import = |manifest: &Value| {
        let manifest = put(&checkout, "report.json", manifest.to_string().as_bytes());
        checkout.yw(&["code", "import-coverage", &report, "--manifest", &manifest])
    };
    let taken = import(&manifest);
    assert_eq!(status(&taken), 0, "{}", text(&taken.stderr));
    assert!(
        text(&taken.stdout).contains("1 run"),
        "{}",
        text(&taken.stdout)
    );
    let told = checkout.told(&["explore", "send()", "--rev", "HEAD"]);
    let tests = section(&told, "Tests");
    assert!(tests.contains("sends_once  ran send: passed"), "{told}");
    let kept = checkout.told(&["code", "status", "--rev", "HEAD"]);
    assert!(
        section(&kept, "Reports of coverage").contains("1 run"),
        "{kept}"
    );

    let mut other = manifest;
    other["sha256"] = json!("0".repeat(64));
    let refused = import(&other);
    assert_eq!(status(&refused), 2);
    assert!(
        text(&refused.stderr).contains("digest"),
        "{}",
        text(&refused.stderr)
    );
}
