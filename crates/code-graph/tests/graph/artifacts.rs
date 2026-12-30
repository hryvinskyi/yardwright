//! The index of a build binds names at the commit that it was built from.

use serde_json::json;
use yw_code_graph::{Limits, View};
use yw_code_model::answer::{Answer, Exploration};
use yw_code_model::evidence::Relation;

use crate::builds::{
    Build, DEFINITION, UNSAID, UTF8, UTF16, UTF32, WireDocument, builds_of, digest, document,
    occurrence,
};
use crate::support::{Checkout, gaps, label, links, place, roots, uses, written};

/// How many links rest on the word of a build.
fn bound(answer: &Answer<Exploration>) -> usize {
    let links = answer.result.links.iter();
    links.filter(|link| !builds_of(link).is_empty()).count()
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

    // Every file gives the same facts when it is read anew, and the word of the build is about those.
    let anew = checkout.graph.rebuild(&view).unwrap();
    assert_ne!(anew.did.parsed, 0);
    let answer = checkout.explore_in(&view, "service.ts#deliver");
    assert_eq!(bound(&answer), 1);
}

#[test]
fn a_place_is_counted_once_however_often_the_index_names_it() {
    let send = "<?php\nfunction send() {}\n";
    let client = "<?php\nfunction run() { send(); pack(); lost(); }\n";
    let page = "<button on:press={deliver}>\n";
    let checkout = Checkout::of(&[
        ("one.php", send),
        ("two.php", send),
        ("client.php", client),
        ("page.tmpl", page),
    ]);
    let revision = checkout.commit();
    let declared = |path: &str| {
        let send = occurrence(send, "send", 0, UTF8, "a/send", DEFINITION);
        document(path, UTF8, vec![send])
    };
    let twice = |path: &str, text: &str, of: &[(&str, &str)]| {
        let of = of.iter().chain(of);
        let of = of.map(|(word, symbol)| occurrence(text, word, 0, UTF8, symbol, 0));
        document(path, UTF8, of.collect())
    };
    let of_client = [
        ("send", "a/send"),
        ("pack", "tool cargo core 1.99.1 pack()."),
        ("lost", "of another scheme"),
    ];
    let documents = [
        declared("one.php"),
        declared("two.php"),
        twice("client.php", client, &of_client),
        twice("page.tmpl", page, &[("deliver", "a/send")]),
    ];
    let build = Build::new(&checkout, "debug", &revision, &documents);
    let taken = build.import(&checkout).unwrap();
    // Nothing explains the last call, and nothing the file that no adapter reads.
    assert_eq!(
        (taken.bindings, taken.outside, taken.unexplained),
        (1, 1, 2)
    );
}

#[test]
fn a_document_of_a_file_that_is_left_out_is_passed_over_and_counted() {
    let (send, inside) = ("pub fn send() {}\n", "pub fn inside() { deliver(); }\n");
    let library = "mod coverage;\npub fn run() { deliver(); }\n";
    let checkout = Checkout::of(&[
        ("src/api.rs", send),
        ("src/lib.rs", library),
        ("src/coverage/mod.rs", inside),
    ]);
    let revision = checkout.commit();
    let call = |path: &str, text: &str| {
        let call = occurrence(text, "deliver", 0, UTF8, "a/send", 0);
        document(path, UTF8, vec![call])
    };
    let declared = occurrence(send, "send", 0, UTF8, "a/send", DEFINITION);
    let documents = [
        document("src/api.rs", UTF8, vec![declared]),
        call("src/lib.rs", library),
        call("src/coverage/mod.rs", inside),
    ];
    let build = Build::new(&checkout, "debug", &revision, &documents);
    let taken = build.import(&checkout);
    let taken = taken.unwrap_or_else(|error| panic!("{error}"));
    assert_eq!((taken.documents, taken.bindings), (2, 1));
    let told = serde_json::to_value(&taken).unwrap();
    assert_eq!(told["left_out"], json!(1), "{told}");
    let answer = checkout.explore_in(&View::Revision(revision), "src/api.rs#send");
    assert_eq!(links(&answer), ["src/lib.rs#run calls src/api.rs#send"]);
}

/// An index in which one file declares `send` and `seal`, and another calls them by names that nobody
/// declares, behind letters that no two encodings count alike.
fn renamed_calls(checkout: &Checkout, encoding: i32) -> Vec<WireDocument> {
    let at = |path: &str, of: &[(&str, &str, i32)]| {
        let text = std::fs::read_to_string(checkout.root.join(path)).unwrap();
        let of = of.iter();
        let of =
            of.map(|(word, symbol, roles)| occurrence(&text, word, 0, encoding, symbol, *roles));
        document(path, encoding, of.collect())
    };
    vec![
        at(
            "api.php",
            &[
                ("send", "api/send", DEFINITION),
                ("seal", "api/seal", DEFINITION),
            ],
        ),
        at(
            "client.php",
            &[("deliver", "api/send", 0), ("close", "api/seal", 0)],
        ),
    ]
}

const API: &str = "<?php\r\nfunction send() {}\r\nfunction seal() {}\r\nfunction pack() {}\r\n";
const CLIENT: &str =
    "<?php\r\nfunction run() { pack(); $s = 'Привіт 🌍'; deliver(); close(); }\r\n";

#[test]
fn columns_in_any_unit_bind_the_same_places_behind_letters_of_many_bytes() {
    let checkout = Checkout::of(&[("api.php", API), ("client.php", CLIENT)]);
    let revision = checkout.commit();
    let view = View::Revision(revision.clone());
    for encoding in [UTF8, UTF16, UTF32] {
        let documents = renamed_calls(&checkout, encoding);
        let build = Build::new(&checkout, "debug", &revision, &documents);
        assert_eq!(build.import(&checkout).unwrap().bindings, 2, "{encoding}");
        for (word, target) in [("deliver", "send"), ("close", "seal")] {
            let answer = checkout.explore_in(&view, &place("client.php", CLIENT, 2, word, 0));
            let target = format!("api.php#{target}");
            assert_eq!(roots(&answer), [target.as_str()], "{encoding}");
            assert_eq!(
                uses(&answer),
                [format!("client.php#run calls {target}")],
                "{encoding}"
            );
            assert_eq!(written(&answer, &[("client.php", CLIENT)]), [word]);
        }
    }
}

#[test]
fn an_index_that_does_not_say_what_it_counts_in_is_read_by_its_program_or_not_at_all() {
    let api = "export function send() {}\n";
    let plain = "export function run() { deliver(); const s = 'Привіт 🌍'; }\n";
    let behind = "export function late() { const s = 'Привіт 🌍'; deliver(); }\n";
    let checkout = Checkout::of(&[("api.ts", api), ("plain.ts", plain), ("behind.ts", behind)]);
    let revision = checkout.commit();
    let documents = |counted: i32| {
        let call = |text| vec![occurrence(text, "deliver", 0, counted, "api/send", 0)];
        let send = occurrence(api, "send", 0, counted, "api/send", DEFINITION);
        [
            document("api.ts", UNSAID, vec![send]),
            document("plain.ts", UNSAID, call(plain)),
            document("behind.ts", UNSAID, call(behind)),
        ]
    };
    // What this program counts in is known.
    let known = documents(UTF16);
    let build = Build::by("scip-typescript", &checkout, "known", &revision, &known);
    assert_eq!(build.import(&checkout).unwrap().bindings, 2);

    // Of another one it is not, and it does not matter where everything before a place is ASCII.
    let unknown = documents(UTF8);
    let build = Build::new(&checkout, "plain", &revision, &unknown[..2]);
    assert_eq!(build.import(&checkout).unwrap().bindings, 1);
    let build = Build::new(&checkout, "behind", &revision, &unknown);
    let refused = build.import(&checkout).unwrap_err().to_string();
    assert!(refused.contains("behind.ts"), "{refused}");
    assert!(refused.contains("line 1"), "{refused}");
}

#[test]
fn a_refused_artifact_names_what_does_not_match_and_changes_nothing() {
    let lock = "version = 4\n";
    let checkout = Checkout::of(&[
        ("api.php", API),
        ("client.php", CLIENT),
        ("Cargo.lock", lock),
    ]);
    let revision = checkout.commit();
    let view = View::Revision(revision.clone());
    let documents = renamed_calls(&checkout, UTF16);
    let mut build = Build::new(&checkout, "debug", &revision, &documents);
    // Neither the checkout nor the manifest has to know the repository.
    build.said["repository"] = json!("example.com/acme/widgets");
    build.said["inputs"] = json!({ "Cargo.lock": digest(lock.as_bytes()) });
    assert_eq!(build.import(&checkout).unwrap().bindings, 2);
    let remote = "ssh://git@example.com:22/acme/widgets.git";
    checkout.git(&["remote", "add", "origin", remote]);
    assert_eq!(build.import(&checkout).unwrap().bindings, 2);

    let right = build.said.clone();
    let wrong = json!("0".repeat(64));
    let files = |change: &dyn Fn(&mut serde_json::Value)| {
        let mut files = right["files"].clone();
        change(&mut files);
        files
    };
    let without = |files: &mut serde_json::Value| {
        files.as_object_mut().unwrap().remove("api.php");
    };
    let other = "f".repeat(40);
    for (what, refused, named) in [
        ("revision", json!("HEAD"), &["HEAD"][..]),
        ("revision", json!(other), &[&other]),
        (
            "repository",
            json!("example.com/acme/gadgets"),
            &["example.com/acme/gadgets", "example.com/acme/widgets"],
        ),
        ("inputs", json!({ "Cargo.lock": wrong }), &["Cargo.lock"]),
        ("inputs", json!({ "yarn.lock": wrong }), &["yarn.lock"]),
        ("indexer", json!("y"), &["y 1", "x 1"]),
        ("version", json!("2"), &["x 2", "x 1"]),
        (
            "project_root",
            json!("file:///q"),
            &["file:///q", "file:///p"],
        ),
        (
            "files",
            files(&|files| files["api.php"] = wrong.clone()),
            &["api.php"],
        ),
        ("files", files(&without), &["api.php"]),
        (
            "files",
            files(&|files| files["gone.php"] = wrong.clone()),
            &["gone.php"],
        ),
        (
            "files",
            files(&|files| files["../out.php"] = wrong.clone()),
            &["../out.php"],
        ),
        ("sha256", wrong.clone(), &["digest"]),
        ("other", json!(1), &["manifest"]),
    ] {
        build.said[what] = refused;
        let told = build.import(&checkout).unwrap_err().to_string();
        assert!(
            named.iter().all(|name| told.contains(name)),
            "{what}: {told}"
        );
        build.said = right.clone();
    }
    // What the index itself says is held to the same.
    let mut twice = documents.clone();
    twice.push(documents[0].clone());
    let mut elsewhere = documents.clone();
    elsewhere[1].occurrences[0].range = vec![40, 0, 7];
    let mut in_another_case = documents;
    in_another_case[0].path = "API.php".into();
    for (documents, named) in [
        (twice, "api.php"),
        (elsewhere, "client.php"),
        (in_another_case, "API.php"),
    ] {
        let mut build = Build::new(&checkout, "debug", &revision, &documents);
        if named == "API.php" {
            build.said["files"]["API.php"] = json!(digest(API.as_bytes()));
        }
        let told = build.import(&checkout).unwrap_err().to_string();
        assert!(told.contains(named), "{told}");
    }

    let answer = checkout.explore_in(&view, "send()");
    assert_eq!(links(&answer), ["client.php#run calls api.php#send"]);
    assert_eq!(bound(&answer), 1);
    let by_the_text = checkout.explore_in(&view, "pack()");
    assert_eq!(uses(&by_the_text), ["client.php#run calls api.php#pack"]);
    assert_eq!(bound(&by_the_text), 0);
}

#[test]
fn a_use_that_only_a_build_states_depends_on_a_definition_that_changed() {
    let checkout = Checkout::of(&[("api.php", API), ("client.php", CLIENT)]);
    let revision = checkout.commit();
    let documents = renamed_calls(&checkout, UTF8);
    let build = Build::new(&checkout, "debug", &revision, &documents);
    build.import(&checkout).unwrap();
    checkout.write("api.php", "<?php\nfunction send() { return 1; }\n");
    let next = View::Revision(checkout.commit());
    let impact = checkout.impact(&revision, &next, Limits::default());
    let consumers = impact.result.consumers.iter();
    let of_send = consumers.filter(|one| label(one.link.to()) == "api.php#send");
    let of_send: Vec<_> = of_send
        .map(|one| (label(one.link.from()), one.link.relation()))
        .collect();
    assert_eq!(of_send, [("client.php#run", Relation::Calls)]);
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
