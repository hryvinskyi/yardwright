//! Programs outside read files and say where names lead, and an answer tells whose word it rests on.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::sleep;
use std::time::Duration;

use yw_code_graph::ports::{AdapterFault, Program, Sees};
use yw_code_graph::{Asking, Graph, Languages, Limits, View};
use yw_code_model::adapter::{
    AdapterProgram, FetchedFile, Located, Operation, StatedLocation, StatedPlace,
};
use yw_code_model::answer::{Answer, Exploration, Impact, SaidOperation};
use yw_code_model::digest::Digest;
use yw_code_model::evidence::{Confidence, Evidence};
use yw_code_model::gaps::{GapReason, StopReason};
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::place::{Place, Site, Span};
use yw_code_model::reader::Budget;
use yw_code_model::snapshot::Revision;

use crate::builds::{Build, DEFINITION, UTF8, document, occurrence};
use crate::hosts::{Forever, Play, at, faults, hosted, named, program, read, verified};
use crate::support::{Checkout, changes, gaps, roots, uses};

const SEND: &str = "<?php\nfunction send() {}\n";
const CLIENT: &str = "<?php\nfunction run() { send(); }\n";

/// A call that two functions fit, so that the code does not say which one is meant.
fn undecided() -> Checkout {
    Checkout::of(&[("one.php", SEND), ("two.php", SEND), ("client.php", CLIENT)])
}

/// Each use of the definition that was asked for: whether it is proven, and whose word says so. `~`
/// stands behind a word about local files.
fn words(answer: &Answer<Exploration>) -> Vec<(Confidence, Vec<String>)> {
    let links = answer.result.links.iter();
    links
        .map(|link| {
            let words = link.evidence().iter().map(|one| match one {
                Evidence::Adapter {
                    id, version, local, ..
                } => format!("{id} {version}{}", if *local { "~" } else { "" }),
                Evidence::Build { build, .. } => format!("build {build}"),
                _ => "code".to_owned(),
            });
            (link.confidence(), words.collect())
        })
        .collect()
}

/// A program that leads every name to the function of `one.php`.
fn leads_to_one(checkout: &Checkout) -> Play {
    let root = checkout.root.clone();
    Play {
        locates: Arc::new(move |_, _| Ok(at(vec![named(&root, "one.php", "send", 0)]))),
        ..Play::default()
    }
}

fn preferred(id: &str) -> Program {
    Program {
        preferred: true,
        ..program(id, &[Operation::Facts])
    }
}

/// One proven use, and everything that says so. What a program says of a place stands beside how the
/// code leads there.
fn proven_by(words: &[&str]) -> Vec<(Confidence, Vec<String>)> {
    let words = words.iter().map(ToString::to_string);
    vec![(Confidence::Proven, words.collect())]
}

#[test]
fn what_follows_from_the_facts_of_a_program_is_told_as_its_word() {
    let checkout = Checkout::of(&[("one.php", SEND), ("client.php", CLIENT)]);
    let (graph, _) = hosted(&checkout, &[preferred("reader")], &Play::default());
    let asking = Asking::default();
    let answer = graph.explore(&View::Working, "one.php#send", &asking);
    let answer = answer.unwrap();
    assert_eq!(uses(&answer), ["client.php#run calls one.php#send"]);
    assert_eq!(words(&answer), proven_by(&["reader 1.2~"]));
    assert_eq!(faults(&answer), []);
}

#[test]
fn nothing_that_rests_on_the_facts_of_a_program_is_told_as_stated_by_the_code() {
    let port = "<?php
interface Port { function carry(); }
class Desk implements Port { function carry() {} }
function run(Port $port) { $port->carry(); }
";
    let checkout = Checkout::of(&[("port.php", port)]);
    let (graph, _) = hosted(&checkout, &[preferred("reader")], &Play::default());
    for question in ["Port::carry", "port.php#Port"] {
        let answer = graph.explore(&View::Working, question, &Asking::default());
        let result = answer.unwrap().result;
        assert!(!result.links.is_empty(), "{question}");
        assert!(!result.implementations.is_empty(), "{question}");
        let links = result.links.iter().flat_map(|link| link.evidence());
        let fulfil = result.implementations.iter().flat_map(|one| &one.evidence);
        for evidence in links.chain(fulfil) {
            assert!(matches!(evidence, Evidence::Adapter { .. }), "{evidence:?}");
        }
    }
}

#[test]
fn a_program_reads_files_that_nothing_else_reads() {
    let checkout = Checkout::of(&[("app.toy", "send\n")]);
    let toy = Language::parse("toy").unwrap();
    let reader = Program {
        languages: BTreeSet::from([toy.clone()]),
        endings: BTreeSet::from(["toy".to_owned()]),
        ..program("reader", &[Operation::Facts])
    };
    let play = Play {
        reads: Arc::new(move |root, asked| {
            let bytes = fs::read(root.join(asked.path.as_str())).unwrap();
            let php = RelativePath::parse("app.php").unwrap();
            let languages = Languages::standard();
            // The text of the toy language, written in a way that a reader of the test knows.
            let text = b"<?php\nfunction send() {}\n";
            assert_eq!(bytes, b"send\n");
            let mut facts = languages
                .of(&php)
                .unwrap()
                .extract(&php, text, &Forever)
                .unwrap();
            facts.language = toy.clone();
            let mut declared = facts.declarations.remove(0);
            let site = Site {
                span: Span { start: 0, end: 4 },
                place: Place { line: 1, column: 1 },
            };
            (declared.site, declared.extent) = (site, site.span);
            // The text of the file is shorter than the one that this was read of.
            declared.result.at = None;
            facts.declarations = vec![declared];
            facts.references.clear();
            Ok(FetchedFile {
                path: asked.path.to_string(),
                digest: Digest::of(&bytes),
                facts: Some(Box::new(facts)),
                error: None,
            })
        }),
        ..Play::default()
    };
    let (graph, _) = hosted(&checkout, &[reader], &play);
    let answer = graph.explore(&View::Working, "send()", &Asking::default());
    let answer = answer.unwrap();
    assert_eq!(roots(&answer), ["app.toy#send"], "{:?}", answer.gaps());
}

#[test]
fn a_program_that_gives_out_is_named_and_its_files_are_read_without_it() {
    for (fault, reason) in [
        (AdapterFault::missing("gone"), GapReason::AdapterMissing),
        (AdapterFault::broken("gone"), GapReason::AdapterFailed),
        (AdapterFault::silent("gone"), GapReason::AdapterSilent),
        // Nobody knows what is in the words of a program, and the graph is published.
        (
            AdapterFault::broken("gone").having_said("at \"a word of the file\""),
            GapReason::AdapterFailed,
        ),
    ] {
        let checkout = Checkout::of(&[("one.php", SEND), ("client.php", CLIENT)]);
        let play = Play {
            starts: Err(fault),
            ..Play::default()
        };
        let (graph, log) = hosted(&checkout, &[preferred("reader")], &play);
        for _ in 0..2 {
            let answer = graph.explore(&View::Working, "one.php#send", &Asking::default());
            let answer = answer.unwrap();
            assert_eq!(uses(&answer), ["client.php#run calls one.php#send"]);
            assert_eq!(words(&answer), [(Confidence::Proven, vec!["code".into()])]);
            assert_eq!(faults(&answer), [(reason, "reader: gone".to_owned())]);
        }
        // It is tried once by a process, and again by the next one.
        assert_eq!(*log.lock().unwrap(), ["start reader"]);
        let (graph, _) = hosted(&checkout, &[preferred("reader")], &Play::default());
        let answer = graph.explore(&View::Working, "one.php#send", &Asking::default());
        assert_eq!(words(&answer.unwrap()), proven_by(&["reader 1.2~"]));
    }
}

#[test]
fn who_asks_a_program_that_gives_out_is_told_what_it_wrote() {
    let checkout = undecided();
    let play = Play {
        starts: Err(AdapterFault::broken("gone").having_said("no index")),
        ..Play::default()
    };
    let asked = [
        program("server", &[Operation::Definition]),
        program("teller", &[Operation::Overview]),
    ];
    let (graph, _) = hosted(&checkout, &asked, &play);
    let told = faults(&verified(&graph, &View::Working, "one.php#send"));
    let told: Vec<&str> = told.iter().map(|(_, detail)| detail.as_str()).collect();
    assert_eq!(
        told,
        [
            "server: gone, and wrote: no index; 1 place stays unverified",
            "teller: gone, and wrote: no index",
        ]
    );
}

#[test]
fn facts_that_are_not_of_the_text_in_question_are_not_taken_and_cost_only_their_file() {
    type Change = fn(&mut FetchedFile);
    let wrong: [(&str, Change); 4] = [
        ("answered for another version", |file| {
            file.digest = Digest::of(b"other");
        }),
        ("answered for another version", |file| {
            file.path = "../one.php".to_owned();
        }),
        ("its facts are wrong", |file| {
            let facts = file.facts.as_mut().unwrap();
            facts.declarations[0].site.span.end = 4_000;
        }),
        ("no such luck", |file| {
            file.facts = None;
            file.error = Some("no such luck".to_owned());
        }),
    ];
    for (told, change) in wrong {
        let checkout = Checkout::of(&[("one.php", SEND), ("client.php", CLIENT)]);
        let play = Play {
            reads: Arc::new(move |root, asked| {
                let mut file = read(root, asked);
                if asked.path.as_str() == "client.php" {
                    change(&mut file);
                }
                Ok(file)
            }),
            ..Play::default()
        };
        let (graph, _) = hosted(&checkout, &[preferred("reader")], &play);
        let answer = graph.explore(&View::Working, "one.php#send", &Asking::default());
        let answer = answer.unwrap();
        assert_eq!(roots(&answer), ["one.php#send"], "{told}");
        assert_eq!(uses(&answer), [""; 0], "{told}");
        assert_eq!(gaps(&answer), ["AdapterFailed client.php"], "{told}");
        let [(_, detail)] = faults(&answer).try_into().unwrap();
        assert!(detail.starts_with("reader: "), "{detail}");
        assert!(detail.contains(told), "{detail}");
    }
}

#[test]
fn a_program_decides_what_the_code_leaves_open_and_only_when_it_is_asked() {
    let checkout = undecided();
    let asks = program("server", &[Operation::Definition]);
    let (graph, log) = hosted(&checkout, &[asks], &leads_to_one(&checkout));
    let answer = graph.explore(&View::Working, "one.php#send", &Asking::default());
    let open = words(&answer.unwrap());
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].0, Confidence::Possible);
    assert_eq!(*log.lock().unwrap(), [""; 0]);

    let answer = verified(&graph, &View::Working, "one.php#send");
    assert_eq!(uses(&answer), ["client.php#run calls one.php#send"]);
    assert_eq!(words(&answer), proven_by(&["code", "server 1.2~"]));
    assert_eq!(faults(&answer), []);
    assert_eq!(
        *log.lock().unwrap(),
        ["start server", "definition client.php:2"]
    );
    let other = graph.explore(&View::Working, "two.php#send", &Asking::default());
    assert_eq!(uses(&other.unwrap()), [""; 0]);
}

#[test]
fn no_program_is_asked_about_a_method_that_the_text_only_implies() {
    // Where the call stands a program speaks of the name that is called: of the one before the bracket,
    // or of the one at the very place, which may be longer than that of the method.
    for (language, file, text, method) in [
        (
            "python",
            "app.py",
            "class Stamp:\n    def __call__(self): pass\n\
             class Seal:\n    def __call__(self): pass\n\
             def run(stamp: Stamp | Seal):\n    stamp()\n",
            "__call__",
        ),
        (
            "php",
            "app.php",
            "<?php\nclass Stamp { public function __invoke() {} }\n\
             /** @param Stamp $stampOfToday */\n\
             function run($stampOfToday) { $stampOfToday(); }\n",
            "__invoke",
        ),
    ] {
        let checkout = Checkout::of(&[(file, text)]);
        let root = checkout.root.clone();
        let play = Play {
            locates: Arc::new(move |_, _| Ok(at(vec![named(&root, file, "run", 0)]))),
            ..Play::default()
        };
        let server = Program {
            languages: BTreeSet::from([Language::parse(language).unwrap()]),
            ..program("server", &[Operation::Definition])
        };
        let (graph, log) = hosted(&checkout, &[server], &play);
        let method = format!("{file}#Stamp::{method}");
        let answer = verified(&graph, &View::Working, &method);
        assert_eq!(uses(&answer), [format!("{file}#run may call {method}")]);
        let log = log.lock().unwrap();
        assert!(!log.iter().any(|line| line.starts_with("definition")));
    }
}

#[test]
fn what_was_said_of_local_files_ends_with_the_first_change_and_of_a_commit_never() {
    let checkout = undecided();
    let asks = program("server", &[Operation::Definition]);
    let (graph, _) = hosted(&checkout, &[asks], &leads_to_one(&checkout));
    let is_proven = |view: &View| {
        let answer = graph.explore(view, "one.php#send", &Asking::default());
        words(&answer.unwrap())[0].0 == Confidence::Proven
    };

    verified(&graph, &View::Working, "one.php#send");
    assert!(is_proven(&View::Working));
    checkout.write("other.php", "<?php\n");
    assert!(!is_proven(&View::Working));

    let revision = checkout.commit();
    let answer = verified(&graph, &View::Working, "one.php#send");
    assert_eq!(words(&answer), proven_by(&["code", "server 1.2"]));
    checkout.write("other.php", "<?php\n// changed\n");
    assert!(is_proven(&View::Revision(revision)));
}

#[test]
fn the_word_of_a_program_counts_only_while_that_very_program_is_allowed() {
    let asks = program("server", &[Operation::Definition]);
    let as_now = |version: &str, mark: &[u8]| Program {
        program: AdapterProgram::new(asks.program.id().clone(), version, Digest::of(mark)).unwrap(),
        ..asks.clone()
    };
    for (what, allowed) in [
        ("other arguments", vec![as_now("1.2", b"other arguments")]),
        ("another version", vec![as_now("1.3", b"server")]),
        ("no entry", vec![]),
    ] {
        let checkout = undecided();
        let commit = View::Revision(checkout.commit());
        let play = leads_to_one(&checkout);
        let (graph, _) = hosted(&checkout, std::slice::from_ref(&asks), &play);
        verified(&graph, &commit, "one.php#send");
        // What was said of a commit is known for the local files on it too, while they say the same.
        checkout.write("two.php", &format!("{SEND}// changed\n"));
        let views = [View::Working, commit];
        for view in &views {
            // What is resolved for the first question is kept for the second.
            for _ in 0..2 {
                let answer = graph.explore(view, "one.php#send", &Asking::default());
                assert_eq!(words(&answer.unwrap()), proven_by(&["code", "server 1.2"]));
            }
            assert!(graph.status(view).unwrap().current, "{what}, {view:?}");
        }

        let (graph, log) = hosted(&checkout, &allowed, &play);
        for view in &views {
            assert!(!graph.status(view).unwrap().current, "{what}, {view:?}");
        }
        for view in &views {
            let answer = graph.explore(view, "one.php#send", &Asking::default());
            let [(confidence, words)] = words(&answer.unwrap()).try_into().unwrap();
            assert_eq!(confidence, Confidence::Possible, "{what}, {view:?}");
            assert!(
                !words.contains(&"server 1.2".to_owned()),
                "{what}, {view:?}"
            );
            assert!(graph.status(view).unwrap().current, "{what}, {view:?}");
        }
        assert_eq!(*log.lock().unwrap(), [""; 0], "{what}");
    }
}

#[test]
fn a_program_that_names_the_uses_finds_those_that_no_name_shows() {
    let client = "<?php\nfunction run() { deliver(); }\n";
    for operations in [
        &[Operation::References][..],
        &[Operation::References, Operation::Definition],
    ] {
        let checkout = Checkout::of(&[("one.php", SEND), ("client.php", client)]);
        let root = checkout.root.clone();
        let play = Play {
            locates: Arc::new(move |operation, _| {
                Ok(at(vec![if operation == Operation::References {
                    named(&root, "client.php", "deliver", 0)
                } else {
                    named(&root, "one.php", "send", 0)
                }]))
            }),
            ..Play::default()
        };
        let (graph, _) = hosted(&checkout, &[program("server", operations)], &play);
        let answer = verified(&graph, &View::Working, "one.php#send");
        assert_eq!(uses(&answer), ["client.php#run calls one.php#send"]);
        assert_eq!(words(&answer), proven_by(&["server 1.2~"]));
    }
}

#[test]
fn a_word_that_is_not_about_exactly_this_code_proves_nothing() {
    type Change = fn(&mut Located);
    let rows: [(&str, Change); 7] = [
        ("answered for another version", |said| {
            said.revision = Some(Revision::parse(&"a".repeat(40)).unwrap());
        }),
        ("answered for another version", |said| {
            said.locations[0].digest = Some(Digest::of(b"other"));
        }),
        ("answered for another version", |said| {
            said.locations[0].digest = None;
        }),
        ("named a file that is not among", |said| {
            said.locations[0].path = "../outside.php".to_owned();
        }),
        ("named a file that is not among", |said| {
            said.locations[0].path = "absent.php".to_owned();
        }),
        // The keyword before the name.
        ("nothing of that kind", |said| {
            let span = Span { start: 6, end: 14 };
            said.locations[0].at = StatedPlace::Bytes { span };
        }),
        // One of two targets cannot be used, so that the other alone would say too much.
        ("named a file that is not among", |said| {
            let outside = StatedLocation {
                path: "absent.php".to_owned(),
                ..said.locations[0].clone()
            };
            said.locations.push(outside);
        }),
    ];
    for (told, change) in rows {
        let checkout = undecided();
        let right = leads_to_one(&checkout).locates;
        let play = Play {
            locates: Arc::new(move |operation, asked| {
                let mut said = right(operation, asked)?;
                change(&mut said);
                Ok(said)
            }),
            ..Play::default()
        };
        let asks = program("server", &[Operation::Definition]);
        let (graph, _) = hosted(&checkout, &[asks], &play);
        let answer = verified(&graph, &View::Working, "one.php#send");
        assert_eq!(words(&answer)[0].0, Confidence::Possible, "{told}");
        let [(reason, detail)] = faults(&answer).try_into().unwrap();
        assert_eq!(reason, GapReason::AdapterFailed);
        assert!(detail.starts_with("server: "), "{detail}");
        assert!(detail.contains(told), "{detail}");
    }
}

#[test]
fn nothing_is_kept_of_an_answer_when_a_file_changed_while_it_was_given() {
    // A new file that no question is about, and the one that holds the place asked about next.
    for changed in ["late.php", "user.php"] {
        let checkout = undecided();
        checkout.write("user.php", "<?php\nfunction ask() { send(); }\n");
        let root = checkout.root.clone();
        let right = leads_to_one(&checkout).locates;
        let play = Play {
            locates: Arc::new(move |operation, asked| {
                fs::write(root.join(changed), "<?php\n").unwrap();
                right(operation, asked)
            }),
            ..Play::default()
        };
        let asks = program("server", &[Operation::Definition]);
        let (graph, _) = hosted(&checkout, &[asks], &play);
        let asking = Asking {
            verify: Some(&Forever),
            ..Asking::default()
        };
        let answer = graph.explore(&View::Working, "one.php#send", &asking);
        let answer = answer.unwrap_or_else(|error| panic!("{changed}: {error}"));
        let told: Vec<_> = words(&answer).into_iter().map(|(sure, _)| sure).collect();
        assert_eq!(told, [Confidence::Possible; 2], "{changed}");
        let [(reason, detail)] = faults(&answer).try_into().unwrap();
        assert_eq!(reason, GapReason::AdapterFailed);
        assert!(detail.contains("changed"), "{detail}");
        let later = graph.explore(&View::Working, "one.php#send", &Asking::default());
        assert_eq!(words(&later.unwrap())[0].0, Confidence::Possible);
    }
}

#[test]
fn what_programs_say_to_two_questions_at_one_time_is_kept_of_both() {
    let two = "<?php\nfunction send() {}\nfunction draw() {}\n";
    let client = "<?php\nfunction run() { send(); }\nfunction show() { draw(); }\n";
    let checkout = Checkout::of(&[("one.php", two), ("two.php", two), ("client.php", client)]);
    let asks = program("server", &[Operation::Definition]);
    let root = checkout.root.clone();
    let draws = Play {
        locates: Arc::new(move |_, _| Ok(at(vec![named(&root, "one.php", "draw", 0)]))),
        ..Play::default()
    };
    let (other, _) = hosted(&checkout, std::slice::from_ref(&asks), &draws);
    let right = leads_to_one(&checkout).locates;
    let sends = Play {
        // The other question is asked and answered while the program works on this one.
        locates: Arc::new(move |operation, asked| {
            verified(&other, &View::Working, "one.php#draw");
            right(operation, asked)
        }),
        ..Play::default()
    };
    let (graph, _) = hosted(&checkout, &[asks], &sends);

    let answer = verified(&graph, &View::Working, "one.php#send");
    assert_eq!(faults(&answer), []);
    assert_eq!(words(&answer), proven_by(&["code", "server 1.2~"]));
    let later = graph.explore(&View::Working, "one.php#draw", &Asking::default());
    assert_eq!(words(&later.unwrap()), proven_by(&["code", "server 1.2~"]));
}

#[test]
fn a_program_that_sees_the_disk_is_asked_only_about_what_is_there() {
    let checkout = undecided();
    let first = checkout.commit();
    checkout.write("other.php", "<?php\n");
    checkout.git(&["add", "."]);
    let server = Program {
        sees: Sees::TheDisk,
        ..program("server", &[Operation::Definition])
    };
    let (graph, log) = hosted(&checkout, &[server], &leads_to_one(&checkout));
    // The disk is ahead of the commit.
    for view in [View::Staged, View::Revision(first)] {
        let answer = verified(&graph, &view, "one.php#send");
        assert_eq!(words(&answer)[0].0, Confidence::Possible);
        let [(reason, detail)] = faults(&answer).try_into().unwrap();
        assert_eq!(reason, GapReason::NoSemanticIndex);
        assert!(detail.contains("sees the files on the disk"), "{detail}");
        assert!(detail.contains("1 place stays unverified"), "{detail}");
    }
    assert_eq!(*log.lock().unwrap(), [""; 0]);

    let second = checkout.commit();
    let answer = verified(&graph, &View::Revision(second), "one.php#send");
    assert_eq!(words(&answer), proven_by(&["code", "server 1.2"]));
}

#[test]
fn what_nobody_can_verify_is_told_with_the_language_and_the_operation() {
    let checkout = undecided();
    let answer = verified(&checkout.graph, &View::Working, "one.php#send");
    let told = faults(&answer);
    assert_eq!(told.len(), 2, "{told:?}");
    for (operation, (reason, detail)) in ["definition", "references"].iter().zip(&told) {
        assert_eq!(*reason, GapReason::AdapterMissing);
        assert!(
            detail.contains(&format!("gives {operation} for php")),
            "{detail}"
        );
    }
}

#[test]
fn a_program_and_a_build_that_name_different_targets_are_told_as_a_conflict() {
    let checkout = undecided();
    let revision = checkout.commit();
    let site = |path: &str, text: &str, symbol: &str, roles| {
        document(
            path,
            UTF8,
            vec![occurrence(text, "send", 0, UTF8, symbol, roles)],
        )
    };
    let documents = [
        site("one.php", SEND, "a/one", DEFINITION),
        site("two.php", SEND, "a/two", DEFINITION),
        site("client.php", CLIENT, "a/two", 0),
    ];
    let build = Build::new(&checkout, "debug", &revision, &documents);
    build.import(&checkout).unwrap();
    let asks = program("server", &[Operation::Definition, Operation::References]);
    let root = checkout.root.clone();
    let play = Play {
        locates: Arc::new(move |operation, _| {
            Ok(at(vec![if operation == Operation::References {
                named(&root, "client.php", "send", 0)
            } else {
                named(&root, "one.php", "send", 0)
            }]))
        }),
        ..Play::default()
    };
    let (graph, _) = hosted(&checkout, &[asks], &play);
    let view = View::Revision(revision);
    let mut told = BTreeMap::new();
    for question in ["one.php#send", "two.php#send"] {
        let answer = verified(&graph, &view, question);
        let conflict = GapReason::ConflictingEvidence;
        assert!(answer.gaps().iter().any(|gap| gap.reason == conflict));
        told.insert(question, words(&answer));
    }
    let possible = |word: &str| vec![(Confidence::Possible, vec!["code".into(), word.to_owned()])];
    assert_eq!(told["one.php#send"], possible("server 1.2"));
    assert_eq!(told["two.php#send"], possible("build debug"));

    // The word of the build stays when nobody allows the program any more, and nothing contradicts it.
    let (graph, _) = hosted(&checkout, &[], &play);
    let answer = graph.explore(&view, "two.php#send", &Asking::default());
    assert_eq!(words(&answer.unwrap()), proven_by(&["code", "build debug"]));
}

#[test]
fn programs_are_asked_about_two_hundred_places_and_the_rest_is_counted() {
    let mut client = "<?php\nfunction run() {\n".to_owned();
    for _ in 0..205 {
        writeln!(client, "deliver();").unwrap();
    }
    client.push_str("}\n");
    let checkout = Checkout::of(&[("one.php", SEND), ("client.php", &client)]);
    let root = checkout.root.clone();
    let play = Play {
        locates: Arc::new(move |operation, _| {
            Ok(at(if operation == Operation::References {
                let all = 0..205;
                all.map(|nth| named(&root, "client.php", "deliver", nth))
                    .collect()
            } else {
                vec![named(&root, "one.php", "send", 0)]
            }))
        }),
        ..Play::default()
    };
    let asks = program("server", &[Operation::Definition, Operation::References]);
    let (graph, log) = hosted(&checkout, &[asks], &play);
    let answer = verified(&graph, &View::Working, "one.php#send");
    assert_eq!(log.lock().unwrap().len(), 1 + 200);
    let [(reason, detail)] = faults(&answer).try_into().unwrap();
    assert_eq!(reason, GapReason::NoSemanticIndex);
    assert!(detail.contains("200 of 206 places"), "{detail}");
    assert!(detail.contains("no more are asked about"), "{detail}");
}

#[test]
fn a_slow_program_is_left_when_all_its_answers_took_too_long_and_the_rest_is_counted() {
    let calls = "send(); ".repeat(10);
    let client = format!("<?php\nfunction run() {{ {calls}}}\n");
    let checkout = Checkout::of(&[
        ("one.php", SEND),
        ("two.php", SEND),
        ("client.php", &client),
    ]);
    let right = leads_to_one(&checkout).locates;
    let play = Play {
        // That it begins slowly takes nothing of the time for its answers.
        begins_in: Duration::from_millis(400),
        locates: Arc::new(move |operation, asked| {
            sleep(Duration::from_millis(100));
            right(operation, asked)
        }),
        ..Play::default()
    };
    let asks = program("server", &[Operation::Definition]);
    let (graph, log) = hosted(&checkout, &[asks], &play);
    let asking = Asking {
        verify: Some(&Forever),
        answers_within: Duration::from_millis(250),
        ..Asking::default()
    };
    let answer = graph.explore(&View::Working, "one.php#send", &asking);
    let answer = answer.unwrap();
    // The first line says that it was started.
    let asked = log.lock().unwrap().len() - 1;
    assert!((1..=3).contains(&asked), "{asked}");
    let [(reason, detail)] = faults(&answer).try_into().unwrap();
    assert_eq!(reason, GapReason::NoSemanticIndex);
    assert!(
        detail.contains(&format!("{asked} of 10 places")),
        "{detail}"
    );
    assert!(detail.contains("250ms"), "{detail}");
}

#[test]
fn what_programs_know_beside_the_graph_makes_no_use_of_it() {
    let checkout = Checkout::of(&[("one.php", SEND), ("client.php", "<?php\nclass Desk {}\n")]);
    let root = checkout.root.clone();
    let play = Play {
        locates: Arc::new(move |_, _| Ok(at(vec![named(&root, "client.php", "Desk", 0)]))),
        overview: "Letters are sent here.",
        ..Play::default()
    };
    let operations = [
        Operation::Implementations,
        Operation::Consumers,
        Operation::Overview,
    ];
    let (graph, _) = hosted(&checkout, &[program("server", &operations)], &play);
    let answer = verified(&graph, &View::Working, "one.php#send");
    assert_eq!(uses(&answer), [""; 0]);
    assert!(answer.result.implementations.is_empty());
    let said = answer.said.iter().map(|one| {
        assert_eq!((one.program.as_str(), &*one.version), ("server", "1.2"));
        let places = one.places.iter();
        let places = places.map(|at| format!("{}:{}", at.path, at.site.place.line));
        (
            one.operation,
            places.collect::<Vec<_>>(),
            one.text.as_deref(),
        )
    });
    let place = vec!["client.php:2".to_owned()];
    assert_eq!(
        said.collect::<Vec<_>>(),
        [
            (SaidOperation::Implementations, place.clone(), None),
            (SaidOperation::Consumers, place, None),
            (
                SaidOperation::Overview,
                Vec::new(),
                Some("Letters are sent here.")
            ),
        ]
    );
}

#[test]
fn a_program_verifies_who_uses_what_changed() {
    let checkout = undecided();
    checkout.commit();
    checkout.write("one.php", "<?php\nfunction send() { return 1; }\n");
    // Each state is asked about by itself: the use is one of the state before the change.
    let play = Play {
        locates: Arc::new(|_, _| {
            Ok(at(vec![StatedLocation {
                path: "one.php".to_owned(),
                digest: Some(Digest::of(SEND.as_bytes())),
                at: StatedPlace::Bytes {
                    span: Span { start: 15, end: 19 },
                },
            }]))
        }),
        ..Play::default()
    };
    let asks = program("server", &[Operation::Definition]);
    let (graph, log) = hosted(&checkout, &[asks], &play);
    let asking = Asking {
        verify: Some(&Forever),
        ..Asking::default()
    };
    let answer = graph.impact("HEAD", &View::Working, &asking).unwrap();
    let [consumer] = answer.result.consumers.as_slice() else {
        panic!("{:?}", answer.result.consumers);
    };
    assert_eq!(
        consumer.link.confidence(),
        Confidence::Proven,
        "{:?}",
        answer.gaps()
    );
    let starts = ["start server", "definition client.php:2"].repeat(2);
    assert_eq!(*log.lock().unwrap(), starts);
}

/// What a change reaches, once a program was asked about both states of it. While it answers about one of
/// them, others ask about eight commits, and as many are kept. Either all are later ones, so that both states
/// go, or the first is the state before the change, so that only the one after it goes.
struct Interrupted {
    graph: Graph,
    answer: Answer<Impact>,
    states: [View; 2],
    // The graph reads the checkout.
    _checkout: Checkout,
}

impl Interrupted {
    fn at(state: usize, is_first_asked: bool) -> Self {
        const CHANGED: &str = "<?php\nfunction send() { return 1; }\n";
        let checkout = undecided();
        let before = checkout.commit();
        checkout.write("one.php", CHANGED);
        let after = View::Revision(checkout.commit());
        let first = View::Revision(before.clone());
        let mut asked_by_others: Vec<_> = (0..8)
            .map(|round| {
                checkout.write("round.txt", &round.to_string());
                View::Revision(checkout.commit())
            })
            .collect();
        if is_first_asked {
            asked_by_others[0] = first.clone();
        }
        // Nobody asks about the commit at `HEAD`, which stays whatever happens.
        checkout.write("round.txt", "last");
        checkout.commit();

        let programs = [program("server", &[Operation::Definition])];
        let (others, _) = hosted(&checkout, &programs, &Play::default());
        let asked = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&asked);
        let play = Play {
            // Each state has one place that is asked about, and that before the change comes first.
            locates: Arc::new(move |_, _| {
                let now = count.fetch_add(1, Ordering::SeqCst);
                if now == state {
                    for view in &asked_by_others {
                        others.synchronise(view).unwrap();
                    }
                }
                Ok(at(vec![StatedLocation {
                    path: "one.php".to_owned(),
                    digest: Some(Digest::of([SEND, CHANGED][now].as_bytes())),
                    at: StatedPlace::Bytes {
                        span: Span { start: 15, end: 19 },
                    },
                }]))
            }),
            ..Play::default()
        };
        let (graph, _) = hosted(&checkout, &programs, &play);
        let asking = Asking {
            verify: Some(&Forever),
            ..Asking::default()
        };
        let answer = graph.impact(&before, &after, &asking).unwrap();
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        Self {
            graph,
            answer,
            states: [first, after],
            _checkout: checkout,
        }
    }
}

#[test]
fn what_programs_said_of_one_state_stays_when_the_other_one_is_brought_in_again() {
    let names = ["the state before", "the state after"];
    let mut lost = Vec::new();
    for (moment, asked_meanwhile) in names.iter().enumerate() {
        let done = Interrupted::at(moment, true);
        assert_eq!(faults(&done.answer), []);
        for (view, state) in done.states.iter().zip(names) {
            let kept = done.graph.explore(view, "one.php#send", &Asking::default());
            if words(&kept.unwrap()) != proven_by(&["code", "server 1.2"]) {
                lost.push(format!(
                    "of {state}, given up while asked about {asked_meanwhile}"
                ));
            }
        }
    }
    assert_eq!(lost, [""; 0]);
}

#[test]
fn what_programs_said_of_one_state_is_a_gap_when_others_gave_it_up_before_the_answer() {
    let done = Interrupted::at(1, false);
    let told = faults(&done.answer);
    let [(GapReason::AdapterFailed, detail)] = told.as_slice() else {
        panic!("{told:?}");
    };
    assert!(detail.contains("another process gave up"), "{detail}");
}

#[test]
fn what_a_build_said_of_the_commit_under_local_files_is_a_gap_once_others_gave_it_up() {
    let checkout = undecided();
    // The build does not know this file, so that its call is what the program is asked about.
    checkout.write("user.php", "<?php\nfunction ask(): void { send(); }\n");
    let revision = checkout.commit();
    let site = |path: &str, text: &str, symbol: &str, roles| {
        let send = occurrence(text, "send", 0, UTF8, symbol, roles);
        document(path, UTF8, vec![send])
    };
    let documents = [
        site("one.php", SEND, "a/one", DEFINITION),
        site("two.php", SEND, "a/two", DEFINITION),
        site("client.php", CLIENT, "a/one", 0),
    ];
    let build = Build::new(&checkout, "debug", &revision, &documents);
    build.import(&checkout).unwrap();
    // The body of a function that states its result, on which nothing outside it rests.
    checkout.write(
        "user.php",
        "<?php\nfunction ask(): void { $a = 1; send(); }\n",
    );

    let programs = [program("server", &[Operation::Definition])];
    let (others, _) = hosted(&checkout, &programs, &Play::default());
    let right = leads_to_one(&checkout).locates;
    let play = Play {
        locates: Arc::new(move |operation, asked| {
            others.prune(&View::Working).unwrap();
            right(operation, asked)
        }),
        ..Play::default()
    };
    let (graph, _) = hosted(&checkout, &programs, &play);
    let before = graph.explore(&View::Working, "one.php#send", &Asking::default());
    let mut sure = words(&before.unwrap());
    sure.retain(|(confidence, _)| *confidence == Confidence::Proven);
    assert_eq!(sure, proven_by(&["code", "build debug"]));

    let told = faults(&verified(&graph, &View::Working, "one.php#send"));
    let is_told = |(_, detail): &(_, String)| detail.contains("another process gave up");
    assert!(told.iter().any(is_told), "{told:?}");
}

#[test]
fn a_file_too_large_to_be_read_that_is_written_while_programs_are_asked_costs_no_answer() {
    let large = |letter: &str| format!("<?php\n//{}\n", letter.repeat(2 * 1024 * 1024));
    let mut ended = Vec::new();
    // The state before the change is the commit under the local files, or an earlier one.
    for is_earlier in [false, true] {
        let checkout = undecided();
        checkout.write("large.php", &large("a"));
        let before = checkout.commit();
        if is_earlier {
            checkout.write("later.php", "<?php\n");
            checkout.commit();
        }
        checkout.write("one.php", "<?php\nfunction send() { return 1; }\n");
        let (root, written) = (checkout.root.clone(), large("b"));
        let play = Play {
            locates: Arc::new(move |_, _| {
                fs::write(root.join("large.php"), &written).unwrap();
                Ok(at(vec![StatedLocation {
                    path: "one.php".to_owned(),
                    digest: Some(Digest::of(SEND.as_bytes())),
                    at: StatedPlace::Bytes {
                        span: Span { start: 15, end: 19 },
                    },
                }]))
            }),
            ..Play::default()
        };
        let asks = program("server", &[Operation::Definition]);
        let (graph, _) = hosted(&checkout, &[asks], &play);
        let asking = Asking {
            verify: Some(&Forever),
            ..Asking::default()
        };
        match graph.impact(&before, &View::Working, &asking) {
            Ok(answer) => {
                assert_eq!(changes(&answer).len(), 1);
                let told = faults(&answer);
                let is_told = |(_, detail): &(_, String)| {
                    detail.contains("changed while programs were asked")
                };
                assert!(told.iter().any(is_told), "{told:?}");
            }
            Err(error) => ended.push(format!("from an earlier commit {is_earlier}: {error:?}")),
        }
    }
    assert_eq!(ended, [""; 0]);
}

#[test]
fn that_a_program_was_asked_about_one_state_only_is_no_change() {
    let checkout = undecided();
    let documents =
        ["one.php", "two.php", "client.php"].map(|path| document(path, UTF8, Vec::new()));
    let cover = |build: &str| {
        let revision = checkout.commit();
        let build = Build::new(&checkout, build, &revision, &documents);
        build.import(&checkout).unwrap();
        revision
    };
    let first = cover("debug");
    checkout.write("later.php", "<?php\n");
    let second = View::Revision(cover("debug"));
    let asks = program("server", &[Operation::Definition]);
    let (graph, _) = hosted(&checkout, &[asks], &leads_to_one(&checkout));
    let answer = verified(&graph, &second, "one.php#send");
    assert_eq!(words(&answer), proven_by(&["code", "server 1.2"]));
    let impact = graph.impact(&first, &second, &Asking::default()).unwrap();
    assert_eq!(changes(&impact), [""; 0]);
}

/// A budget that is used up as soon as somebody says so.
struct Until(Arc<AtomicBool>);

impl Budget for Until {
    fn stop(&self) -> Option<StopReason> {
        self.0.load(Ordering::SeqCst).then_some(StopReason::Time)
    }
}

#[test]
fn waiting_for_a_program_takes_nothing_of_the_time_of_a_question() {
    let checkout = undecided();
    let used_up = Arc::new(AtomicBool::new(false));
    let right = leads_to_one(&checkout).locates;
    let waited = Arc::clone(&used_up);
    let play = Play {
        locates: Arc::new(move |operation, asked| {
            waited.store(true, Ordering::SeqCst);
            right(operation, asked)
        }),
        ..Play::default()
    };
    let asks = program("server", &[Operation::Definition]);
    let (graph, _) = hosted(&checkout, &[asks], &play);
    let asking = Asking {
        limits: Limits::default(),
        budget: &Until(used_up),
        verify: Some(&Forever),
        ..Asking::default()
    };
    let answer = graph.explore(&View::Working, "one.php#send", &asking);
    let answer = answer.unwrap();
    assert_eq!(answer.stopped(), None);
    assert_eq!(words(&answer), proven_by(&["code", "server 1.2~"]));
}

#[test]
fn programs_are_asked_no_further_once_the_caller_ends_the_question() {
    let calls = "send(); ".repeat(3);
    let client = format!("<?php\nfunction run() {{ {calls}}}\n");
    let checkout = Checkout::of(&[
        ("one.php", SEND),
        ("two.php", SEND),
        ("client.php", &client),
    ]);
    let is_over = Arc::new(AtomicBool::new(false));
    let right = leads_to_one(&checkout).locates;
    let ends = Arc::clone(&is_over);
    let play = Play {
        locates: Arc::new(move |operation, asked| {
            ends.store(true, Ordering::SeqCst);
            right(operation, asked)
        }),
        ..Play::default()
    };
    let asks = program("server", &[Operation::Definition]);
    let (graph, _) = hosted(&checkout, &[asks], &play);
    let asking = Asking {
        verify: Some(&Forever),
        asks_until: &Until(is_over),
        ..Asking::default()
    };
    let answer = graph.explore(&View::Working, "one.php#send", &asking);
    let [(reason, detail)] = faults(&answer.unwrap()).try_into().unwrap();
    assert_eq!(reason, GapReason::NoSemanticIndex);
    assert!(detail.contains("1 of 3 places"), "{detail}");
}

#[test]
fn the_state_of_a_checkout_with_programs_says_what_none_of_them_can_be_asked() {
    let checkout = undecided();
    checkout.write("letter.tpl", "Dear {name}\n");
    let status = |graph: &Graph| graph.status(&View::Working).unwrap().unasked;
    assert_eq!(status(&checkout.graph), BTreeMap::new());
    let asks = program("server", &[Operation::Definition, Operation::Overview]);
    let (graph, _) = hosted(&checkout, &[asks], &Play::default());
    let left = vec![
        Operation::References,
        Operation::Implementations,
        Operation::Consumers,
    ];
    let php = Language::parse("php").unwrap();
    assert_eq!(status(&graph), BTreeMap::from([(php, left)]));
}
