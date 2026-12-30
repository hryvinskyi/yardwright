//! The index of a build binds names at the commit that it was built from.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use prost::Message;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use yw_code_graph::{Artifact, Error, Limits, View};
use yw_code_model::answer::{Answer, Exploration};
use yw_code_model::evidence::{Evidence, Relation};

use crate::support::{Checkout, gaps, label, links, roots, uses, written};

fn digest(data: &[u8]) -> String {
    let bytes = Sha256::digest(data);
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// An index as the program of a build writes it. Its form stands here once more, apart from that of the
/// importer, with the older field for a range.
#[derive(Message)]
struct WireIndex {
    #[prost(bytes = "vec", tag = "1")]
    metadata: Vec<u8>,
    #[prost(message, repeated, tag = "2")]
    documents: Vec<WireDocument>,
}

#[derive(Clone, Message)]
struct WireDocument {
    #[prost(string, tag = "1")]
    path: String,
    #[prost(message, repeated, tag = "2")]
    occurrences: Vec<WireOccurrence>,
    #[prost(int32, tag = "6")]
    encoding: i32,
}

#[derive(Clone, Message)]
struct WireOccurrence {
    #[prost(int32, repeated, tag = "1")]
    range: Vec<i32>,
    #[prost(string, tag = "2")]
    symbol: String,
    #[prost(int32, tag = "3")]
    roles: i32,
}

const UTF8: i32 = 1;
const UTF16: i32 = 2;
const DEFINITION: i32 = 1;

/// The first line in which a word stands, and the nth place of it there, in the units of an encoding.
fn occurrence(
    text: &str,
    word: &str,
    nth: usize,
    encoding: i32,
    symbol: &str,
    roles: i32,
) -> WireOccurrence {
    let lines = || text.lines().enumerate();
    let (line, content) = lines().find(|(_, line)| line.contains(word)).unwrap();
    let (at, _) = content.match_indices(word).nth(nth).unwrap();
    let before = &content[..at];
    let start = if encoding == UTF16 {
        before.encode_utf16().count()
    } else {
        before.len()
    };
    let count = |number: usize| i32::try_from(number).unwrap();
    WireOccurrence {
        range: vec![count(line), count(start), count(start + word.len())],
        symbol: symbol.into(),
        roles,
    }
}

fn document(path: &str, encoding: i32, occurrences: Vec<WireOccurrence>) -> WireDocument {
    WireDocument {
        path: path.into(),
        occurrences,
        encoding,
    }
}

/// What a build hands over: the index and the manifest beside it.
struct Build {
    index: PathBuf,
    manifest: PathBuf,
    said: Value,
}

impl Build {
    fn new(checkout: &Checkout, name: &str, revision: &str, documents: &[WireDocument]) -> Self {
        let index = WireIndex {
            // The tool `x` of version `1`, and the root `file:///p`.
            metadata: b"\x12\x06\x0a\x01x\x12\x011\x1a\x09file:///p".to_vec(),
            documents: documents.to_vec(),
        }
        .encode_to_vec();
        let files: BTreeMap<_, _> = documents
            .iter()
            .map(|one| {
                let bytes = fs::read(checkout.root.join(&one.path)).unwrap();
                (one.path.clone(), digest(&bytes))
            })
            .collect();
        let said = json!({
            "revision": revision, "project_root": "file:///p", "build": name, "indexer": "x",
            "version": "1", "sha256": digest(&index), "files": files,
        });
        let build = Self {
            index: checkout.temp.path().join(format!("{name}.scip")),
            manifest: checkout.temp.path().join(format!("{name}.json")),
            said,
        };
        fs::write(&build.index, index).unwrap();
        build
    }

    fn import(&self, checkout: &Checkout) -> yw_code_graph::Result<Artifact> {
        fs::write(&self.manifest, self.said.to_string()).unwrap();
        checkout.graph.import_scip(&self.index, &self.manifest)
    }
}

/// How many links rest on the word of a build.
fn bound(answer: &Answer<Exploration>) -> usize {
    let links = answer.result.links.iter();
    links
        .filter(|link| {
            let mut evidence = link.evidence().iter();
            evidence.any(
                |one| matches!(one, Evidence::Build { build, .. } if build.as_str() == "debug"),
            )
        })
        .count()
}

#[test]
fn a_build_joins_two_languages_and_is_seen_from_both_ends() {
    let service = "export function deliver() {}\n";
    let consumer = "function run() { deliver(); }\n";
    let other = "function unrelated() { deliver(); }\n";
    let page = "<button on:press={deliver}>\n";
    let checkout = Checkout::of(&[
        ("service.ts", service),
        ("consumer.js", consumer),
        ("other.js", other),
        ("page.tmpl", page),
    ]);
    let revision = checkout.commit();
    let site = |path, text, symbols: &[&str], roles| {
        let at = |symbol: &&str| occurrence(text, "deliver", 0, UTF8, symbol, roles);
        document(path, UTF8, symbols.iter().map(at).collect())
    };
    let build = Build::new(
        &checkout,
        "debug",
        &revision,
        &[
            site(
                "service.ts",
                service,
                &["service/deliver", "local 1"],
                DEFINITION,
            ),
            site("consumer.js", consumer, &["service/deliver"], 0),
            // The same number in another file is another symbol.
            site("other.js", other, &["local 1"], 0),
            // Nothing reads this file, so the graph has no reference that could be bound.
            site("page.tmpl", page, &["service/deliver"], 0),
        ],
    );
    let imported = build.import(&checkout).unwrap();
    assert_eq!(
        (imported.documents, imported.bindings, imported.unexplained),
        (4, 1, 2)
    );
    let view = View::Revision(revision);
    for question in ["consumer.js#run", "service.ts#deliver"] {
        let answer = checkout.explore_in(&view, question);
        assert_eq!(
            links(&answer),
            ["consumer.js#run calls service.ts#deliver"],
            "{question}"
        );
        assert_eq!(bound(&answer), 1);
    }
}

#[test]
fn a_binding_stands_at_the_place_of_the_text_and_a_refused_artifact_changes_nothing() {
    let api = "<?php\nfunction send() {}\n";
    let client = "<?php\nfunction run() { $s = 'Привіт 🌍'; deliver(); }\n";
    let files = [("api.php", api), ("client.php", client)];
    let checkout = Checkout::of(&files);
    let revision = checkout.commit();
    let view = View::Revision(revision.clone());
    let mut build = Build::new(
        &checkout,
        "debug",
        &revision,
        &[
            document(
                "api.php",
                UTF16,
                vec![occurrence(api, "send", 0, UTF16, "api/send", DEFINITION)],
            ),
            document(
                "client.php",
                UTF16,
                vec![occurrence(client, "deliver", 0, UTF16, "api/send", 0)],
            ),
        ],
    );
    assert_eq!(build.import(&checkout).unwrap().bindings, 1);

    let right = build.said.clone();
    let wrong = json!("0".repeat(64));
    for (what, refused) in [
        (
            "files",
            json!({ "api.php": wrong, "client.php": right["files"]["client.php"] }),
        ),
        (
            "files",
            json!({ "client.php": right["files"]["client.php"] }),
        ),
        // The index says nothing of a file that the manifest names.
        (
            "files",
            json!({
                "api.php": right["files"]["api.php"],
                "client.php": right["files"]["client.php"],
                "gone.php": wrong,
            }),
        ),
        ("sha256", wrong),
        ("version", json!("2")),
        ("project_root", json!("file:///q")),
        ("revision", json!("HEAD")),
    ] {
        build.said[what] = refused;
        let answer = build.import(&checkout);
        assert!(matches!(answer, Err(Error::Artifact)), "{what}: {answer:?}");
        build.said = right.clone();
    }

    let answer = checkout.explore_in(&view, "send()");
    assert_eq!(links(&answer), ["client.php#run calls api.php#send"]);
    assert_eq!(bound(&answer), 1);
    assert_eq!(written(&answer, &files), ["deliver"]);
    let witnesses = checkout
        .graph
        .status(&view)
        .unwrap()
        .kept
        .unwrap()
        .witnesses;
    assert_eq!(
        (witnesses.len(), witnesses[0].files, witnesses[0].pairs),
        (1, 2, 1)
    );

    // The build spoke of the commit and of nothing else.
    assert_eq!(uses(&checkout.explore("send()")), [""; 0]);
    checkout.write("api.php", "<?php\nfunction send() { return 1; }\n");
    let next = View::Revision(checkout.commit());
    let impact = checkout.impact(&revision, &next, Limits::default());
    let consumers = &impact.result.consumers;
    assert_eq!(consumers.len(), 1);
    assert_eq!(label(consumers[0].link.from()), "client.php#run");
    assert_eq!(consumers[0].link.relation(), Relation::Calls);
    assert_eq!(uses(&checkout.explore_in(&next, "send()")), [""; 0]);
}

#[test]
fn a_name_that_a_build_leads_into_another_package_is_no_use_of_the_same_name_here() {
    let text = "pub struct Parcel;
impl Parcel { pub fn unwrap(self) {} }
pub fn open(parcel: Option<u8>) { parcel.unwrap(); }
pub fn guess(parcel: Option<u8>) { parcel.unwrap(); }
";
    let checkout = Checkout::of(&[
        (
            "Cargo.toml",
            "[package]\nname = \"post\"\nversion = \"0.1.0\"\n",
        ),
        ("src/lib.rs", text),
    ]);
    let revision = checkout.commit();
    let at = |word: &str, symbol: &str, roles| {
        let mut found = occurrence(text, word, 0, UTF8, symbol, roles);
        let line = &text.lines().nth(found.range[0] as usize).unwrap();
        let start = i32::try_from(line.find("unwrap").unwrap()).unwrap();
        found.range = vec![found.range[0], start, start + 6];
        found
    };
    let build = Build::new(
        &checkout,
        "debug",
        &revision,
        &[document(
            "src/lib.rs",
            UTF8,
            vec![
                at(
                    "impl Parcel",
                    "tool cargo post 0.1.0 Parcel#unwrap().",
                    DEFINITION,
                ),
                at(
                    "fn open",
                    "tool cargo core 1.99.1 option/Option#unwrap().",
                    0,
                ),
                // The scheme is known to nobody, so nothing can be said of the place.
                at("fn guess", "of another scheme", 0),
            ],
        )],
    );
    let imported = build.import(&checkout).unwrap();
    assert_eq!(
        (imported.bindings, imported.outside, imported.unexplained),
        (0, 1, 1)
    );
    let answer = checkout.explore_in(&View::Revision(revision), "Parcel::unwrap");
    assert_eq!(roots(&answer), ["src/lib.rs#Parcel::unwrap"]);
    assert_eq!(uses(&answer), [""; 0]);
    let told = gaps(&answer);
    assert!(!told.iter().any(|gap| gap.ends_with(":3")), "{told:?}");
}
