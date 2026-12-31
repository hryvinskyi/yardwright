//! What a change reaches.

use std::cell::Cell;

use yw_code_model::answer::{
    Answer, ChangeKind, Continuation, Found, Impact, PairGround, RelatedTest,
};
use yw_code_model::digest::Digest;
use yw_code_model::evidence::TestResult;
use yw_code_model::facts::{DeclarationKind, FileModule, ReferenceRole, Target, Visibility};
use yw_code_model::fakes::FactsBuilder;
use yw_code_model::gaps::{Gap, GapReason, StopReason};
use yw_code_model::interfaces::Side;
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::reader::{Budget, Observation};
use yw_code_model::snapshot::Revision;

use super::programs::{
    an_operation, begins, changes, consumers, describing, limits, program, repository, tests, wide,
    with_reader,
};
use super::support::{Endless, Ends, Graph, Repository, caller, imported, path, tree};
use crate::{Delta, Engine, Limits, impact};

fn reached(before: &Graph, after: &Graph, limits: Limits) -> Answer<Impact> {
    let delta = Delta::between(&before.reader, &after.reader).unwrap();
    impact(&before.engine(), &after.engine(), &delta, &limits, None).unwrap()
}

/// The same as whoever asks it has compared the texts of the files that neither state read, and found
/// none that is another one.
fn reached_with_texts_compared(before: &Graph, after: &Graph) -> Answer<Impact> {
    let mut delta = Delta::between(&before.reader, &after.reader).unwrap();
    delta.unread.clear();
    impact(&before.engine(), &after.engine(), &delta, &wide(), None).unwrap()
}

/// Enough tokens to know a body by.
const LONG: &str = "1 2 3 4 5 6 7 8 9 1 2 3 4 5 6 7 8 9 1 2 3 4 5 6 7 8 9";

#[test]
fn a_method_that_was_renamed_and_moved_is_one_change_with_its_ground() {
    let store =
        |name: &str| format!("type Store\n  fn {name} {{ helper {LONG} }}\nend\nfn helper\n");
    let before = program(&[
        ("shop", &store("open")),
        ("stock", "type Stock\nend"),
        (
            "use",
            "fn asks { shop::Store.open }\ntest fn checks { asks }",
        ),
    ]);
    let moved = format!("type Stock\n  fn unlock {{ helper {LONG} }}\nend");
    let after = program(&[
        ("shop", "type Store\nend\nfn helper"),
        ("stock", &moved),
        (
            "use",
            "fn asks { shop::Store.open }\ntest fn checks { asks }",
        ),
    ]);
    let ran = |graph: &Graph, label: &str, test: &str| Observation {
        target: graph.symbol(label),
        report: Digest::of(b"report"),
        test: Some(test.to_owned()),
        result: TestResult::Passed,
        revision: Revision::parse(&"a".repeat(40)).unwrap(),
    };
    let seen = ran(&before, "src/shop.rs#Store::open()", "suite::opens");
    let before = with_reader(before, |reader| reader.with_observations(vec![seen]));

    let answer = reached(&before, &after, wide());
    let result = &answer.result;
    assert_eq!(
        changes(result),
        [
            "renamed shop#Store::open -> stock#Stock::unlock, the body is the same, the signature is the same"
        ]
    );
    // The callers are those of the old name, and what was called is gone.
    assert_eq!(
        consumers(result),
        [
            "broken before 1 use#asks calls shop#Store::open",
            "before 2 use#checks calls use#asks",
        ]
    );
    // What was seen of the old name is told of the old name only.
    let new = result.changes[0].after.as_ref().unwrap().key();
    let of_new = |test: &RelatedTest| test.of == new;
    assert!(!result.tests.iter().any(of_new));
    assert_eq!(
        tests(&result.nodes, &result.tests),
        [
            "suite::opens ran shop#Store::open",
            "use#checks leads to shop#Store::open",
        ]
    );
}

#[test]
fn a_consumer_three_calls_away_is_reached_step_by_step() {
    let program_of = |body: &str| {
        let text = format!(
            "fn root {{ {body} }}\nfn one {{ root three }}\nfn two {{ one }}\nfn three {{ two }}"
        );
        program(&[("a", &text)])
    };
    let (before, after) = (program_of("1"), program_of("2"));
    let answer = reached(&before, &after, wide());
    assert_eq!(changes(&answer.result), ["body changed a#root -> a#root"]);
    let told = consumers(&answer.result);
    assert_eq!(
        told,
        [
            "before 1 a#one calls a#root",
            "before 2 a#two calls a#one",
            "before 3 a#three calls a#two",
            // Where the circle closes, nothing begins anew.
            "before 4 a#one calls a#three",
        ]
    );
    for one in &answer.result.consumers {
        assert_eq!(one.link.path(), &path("src/a.rs"));
        assert!(!one.link.evidence().is_empty());
        assert!(one.link.at().place.line > 0);
    }
    assert_eq!((answer.stopped(), answer.found()), (None, Found::Yes));

    let shallow = reached(&before, &after, limits(2, 200));
    assert_eq!(consumers(&shallow.result), told[..2]);
    assert_eq!(shallow.stopped(), Some(StopReason::Depth));
    let few = reached(&before, &after, limits(8, 1));
    assert_eq!(consumers(&few.result), told[..1]);
    assert_eq!(few.stopped(), Some(StopReason::Nodes));
    let small = reached(&before, &after, Limits::new(8, 200, 4_500).unwrap());
    assert_eq!(small.stopped(), Some(StopReason::Size));

    let delta = Delta::between(&before.reader, &after.reader).unwrap();
    let hasty = |budget: &Ends| {
        let hasty = Engine::new(&before.reader, budget);
        impact(&hasty, &after.engine(), &delta, &wide(), None).unwrap()
    };
    let answer = hasty(&Ends(Cell::new(begins(hasty))));
    assert_eq!(answer.stopped(), Some(StopReason::Time));
    assert_eq!(answer.result.changes.len(), 1);

    // Nobody uses it, and nothing ended the search.
    let alone = |body: &str| program(&[("a", &format!("fn root {{ {body} }}"))]);
    let answer = reached(&alone("1"), &alone("2"), wide());
    assert!(answer.result.consumers.is_empty());
    assert_eq!((answer.stopped(), answer.gaps().len()), (None, 0));
}

#[test]
fn each_change_is_told_as_what_it_is_and_walked_in_the_state_that_knows_it() {
    let before = program(&[
        (
            "a",
            "
            fn gone
            fn header(one)
            fn inside { 1 }
            fn same { 1 }
            ",
        ),
        (
            "b",
            "
            fn b1 { a::gone }
            fn b2 { a::header }
            fn b3 { a::inside }
            fn b4 { a::same }
            fn b5 { a::fresh }
            ",
        ),
    ]);
    let after = program(&[
        (
            "a",
            "
            fn header(one, two)
            fn same { 1 }
            fn inside { 2 }
            fn fresh { 3 }
            ",
        ),
        (
            "b",
            "
            fn b1 { a::gone }
            fn b2 { a::header }
            fn b3 { a::inside }
            fn b4 { a::same }
            fn b5 { a::fresh }
            ",
        ),
    ]);
    let answer = reached(&before, &after, wide());
    let mut told = changes(&answer.result);
    told.sort();
    assert_eq!(
        told,
        [
            "added a#fresh",
            "body changed a#inside -> a#inside",
            "removed a#gone",
            "signature changed a#header -> a#header",
        ]
    );
    assert_eq!(
        consumers(&answer.result),
        [
            "broken before 1 b#b1 calls a#gone",
            "before 1 b#b2 calls a#header",
            "before 1 b#b3 calls a#inside",
            "after 1 b#b5 calls a#fresh",
        ]
    );
}

#[test]
fn a_use_is_broken_only_while_it_stands_and_leads_to_nothing() {
    let user = "
        fn stale { shop::send }
        fn updated { shop::send }
        fn mixed { shop::keep shop::send }
        fn dropped { shop::send }
        fn halved { shop::send shop::send }
    ";
    let before = program(&[("shop", "fn send\nfn keep"), ("use", user)]);
    let after = program(&[
        ("shop", "fn deliver { 1 }\nfn keep"),
        (
            "use",
            "
            fn added { shop::keep }
            fn halved { shop::send shop::deliver }
            fn mixed { shop::send shop::keep }
            fn stale { shop::send }
            fn updated { shop::deliver }
            ",
        ),
    ]);
    let answer = reached(&before, &after, wide());
    let of_send = |line: &String| line.ends_with("shop#send");
    let told: Vec<String> = consumers(&answer.result)
        .into_iter()
        .filter(of_send)
        .collect();
    assert_eq!(
        told,
        [
            "broken before 1 use#stale calls shop#send",
            "broken before 1 use#mixed calls shop#send",
            "broken before 1 use#halved calls shop#send",
            "before 1 use#updated calls shop#send",
            "before 1 use#dropped calls shop#send",
            "before 1 use#halved calls shop#send",
        ]
    );
}

#[test]
fn a_changed_implementation_reaches_who_calls_its_contract() {
    let text = |body: &str| {
        format!(
            "
            trait Transport
              fn send
            end
            type Client
            end
            type Other
            end
            block Client : Transport
              fn send {{ {body} }}
            end
            block Other : Transport
              fn send
            end
            fn run {{ Transport.send }}
            "
        )
    };
    let (before, after) = (program(&[("a", &text("1"))]), program(&[("a", &text("2"))]));
    let answer = reached(&before, &after, wide());
    assert_eq!(
        consumers(&answer.result),
        [
            "before 1 a#<Client as Transport>::send implements a#Transport::send",
            "before 2 a#run calls a#Transport::send",
        ]
    );
    assert!(answer.result.implementations.is_empty());

    // What fulfils a contract has to follow it.
    let contract = |header: &str| {
        let text = text("1").replacen("fn send", &format!("fn send({header})"), 1);
        program(&[("a", &text)])
    };
    let answer = reached(&contract("one"), &contract("two"), wide());
    assert_eq!(answer.result.implementations.len(), 2);
}

#[test]
fn a_change_of_no_definition_is_told_by_its_file() {
    let passes = |name: &str| {
        super::support::Repository::default()
            .file("lib/index.ts", "lib", "import", |file| {
                let to = super::support::imported(super::support::tree("lib::send"), name);
                file.import("import", Some("post"), to).exported = true;
            })
            .graph()
    };
    let answer = reached(&passes("send"), &passes("deliver"), wide());
    assert_eq!(
        changes(&answer.result),
        ["configuration changed lib/index.ts"]
    );

    let runs = |word: &str| program(&[("a", &format!("fn send\nfn keep\ntop {word}"))]);
    let answer = reached(&runs("send"), &runs("keep"), wide());
    assert_eq!(changes(&answer.result), ["body changed src/a.rs"]);

    let answer = reached(&runs("send"), &runs("send"), wide());
    assert_eq!((answer.found(), answer.gaps().len()), (Found::No, 0));
}

#[test]
fn a_changed_file_that_was_not_read_whole_leaves_the_answer_open() {
    let broken = |content: &[u8]| {
        let graph = program(&[("a", "fn send")]);
        with_reader(graph, |reader| {
            let at = path("src/a.rs");
            let gap = Gap {
                path: Some(at.clone()),
                ..Gap::new(GapReason::GrammarError)
            };
            reader
                .with_content(&at, Digest::of(content))
                .with_gaps(vec![gap])
        })
    };
    let answer = reached(&broken(b"one"), &broken(b"two"), wide());
    assert_eq!(answer.found(), Found::Incomplete);
    assert_eq!(answer.gaps()[0].reason, GapReason::GrammarError);
}

#[test]
fn a_changed_file_that_nothing_reads_leaves_the_answer_open() {
    let with = |word: &str| {
        let files = repository(&[("a", "fn send")]);
        files
            .file("conf/app.yaml", "conf::app", word, |file| file.word(word))
            .graph()
    };
    let answer = reached(&with("one"), &with("two"), wide());
    assert_eq!(answer.found(), Found::Incomplete);
    let told: Vec<_> = answer.gaps().iter().map(|gap| gap.reason).collect();
    assert_eq!(told, [GapReason::UnknownLanguage]);
    assert_eq!(answer.gaps()[0].path, Some(path("conf/app.yaml")));
    let detail = answer.gaps()[0].detail.as_deref();
    assert_eq!(detail, Some("nothing reads the file"));

    let document = |word: &str| {
        let facts = vec![an_operation(Side::Unstated, "conf/app.yaml", None)];
        describing(with(word), facts)
    };
    let answer = reached(&document("one"), &document("two"), wide());
    let detail = answer.gaps()[0].detail.as_deref();
    assert_eq!(
        detail,
        Some("of this document only the operations are read")
    );
}

#[test]
fn a_file_that_moved_unchanged_takes_its_definitions_along() {
    let text = "type Store\n  fn open\nend\nfn helper";
    let holding = |name: &str| {
        let graph = program(&[(name, text), ("b", "fn asks { a::helper }")]);
        let at = path(&format!("src/{name}.rs"));
        with_reader(graph, |reader| reader.with_content(&at, Digest::of(b"one")))
    };
    let (before, after) = (holding("a"), holding("c"));
    let answer = reached(&before, &after, wide());
    // A member goes with its type and is no change of its own.
    assert_eq!(answer.result.changes.len(), 2);
    for change in &answer.result.changes {
        assert_eq!(change.kind, ChangeKind::Moved);
        assert!(change.grounds.contains(&PairGround::FileRenamed));
    }
    assert_eq!(
        consumers(&answer.result),
        ["broken before 1 b#asks calls a#helper"]
    );
}

/// What is not known, each with the file that it is said of.
fn doubts(answer: &Answer<Impact>) -> Vec<(GapReason, Option<RelativePath>)> {
    let gaps = answer.gaps().iter();
    gaps.map(|gap| (gap.reason, gap.path.clone())).collect()
}

#[test]
fn a_definition_that_others_may_name_now_or_not_any_more_is_another_one_for_them() {
    use Visibility::{Package, Private, Public};

    let start = || Target::Path(imported(tree("src::queue"), "start"));
    let state = |visibility: Visibility, header: &str| {
        let queue = "fn start() {} fn own() { start() }";
        let relay = "fn relay() { start() }";
        Repository::default()
            .file("src/queue.rs", "src::queue", queue, |file| {
                let one = file.declare(DeclarationKind::Function, "fn start() {}", "start");
                one.visibility = visibility;
                one.signature = Digest::of(header.as_bytes());
                caller(file, "fn own() { start() }", "own", "start", start());
            })
            .file("src/relay.rs", "src::relay", relay, |file| {
                caller(file, relay, "relay", "start", start());
            })
            .graph()
    };
    let told = [
        ((Public, "one"), (Private, "one")),
        // Where the header says it too, the use is broken all the same.
        ((Package, "one"), (Private, "two")),
        ((Public, "one"), (Package, "one")),
        ((Private, "one"), (Public, "one")),
    ]
    .map(|(before, after)| {
        let answer = reached(&state(before.0, before.1), &state(after.0, after.1), wide());
        (changes(&answer.result), consumers(&answer.result))
    });
    let expected = [
        vec![
            "broken before 1 relay#relay calls queue#start",
            "before 1 queue#own calls queue#start",
        ],
        vec![
            "broken before 1 relay#relay calls queue#start",
            "before 1 queue#own calls queue#start",
        ],
        vec![
            "before 1 queue#own calls queue#start",
            "before 1 relay#relay calls queue#start",
        ],
        vec!["before 1 queue#own calls queue#start"],
    ]
    .map(|consumers| {
        let change = "signature changed queue#start -> queue#start".to_owned();
        let consumers = consumers.into_iter().map(str::to_owned);
        (vec![change], consumers.collect::<Vec<_>>())
    });
    assert_eq!(told, expected);
}

#[test]
fn a_use_is_not_broken_where_a_macro_may_declare_what_it_names() {
    let relay = ("relay", "fn relay { queue::start }");
    let deep = ("deep", "fn start");
    let with_macro = |files: &[(&str, &str)]| {
        let queue = "make!()";
        repository(files)
            .file("src/queue.rs", "src::queue", queue, |file| {
                let make = Target::Path(imported(tree("src::macros"), "make"));
                file.refer(ReferenceRole::Macro, queue, "make", make);
            })
            .graph()
    };
    let told = [
        (
            program(&[relay, ("queue", "fn start")]),
            with_macro(&[relay]),
        ),
        // Nobody passes the name on any more, and the definition is as it was.
        (
            program(&[relay, deep, ("queue", "pass start = deep::start")]),
            with_macro(&[relay, deep]),
        ),
    ]
    .map(|(before, after)| {
        let answer = reached(&before, &after, wide());
        let at_the_use = (GapReason::MacroCall, Some(path("src/relay.rs")));
        let is_said = doubts(&answer).contains(&at_the_use);
        (consumers(&answer.result), is_said)
    });
    let expected = ["queue", "deep"].map(|holder| {
        let used = format!("before 1 relay#relay calls {holder}#start");
        (vec![used], true)
    });
    assert_eq!(told, expected);
}

/// The graph of a state that does not hold a file, because it is too large to be read.
fn without(graph: Graph, unread: &str) -> Graph {
    let gap = Gap {
        path: Some(path(unread)),
        ..Gap::new(GapReason::FileTooLarge)
    };
    with_reader(graph, |reader| reader.with_gaps(vec![gap]))
}

#[test]
fn a_use_is_broken_only_when_no_file_that_changed_may_hold_what_it_names_unread() {
    /// What else a state has beside the use and the file that it led to.
    type Beside = fn(Repository) -> Graph;

    // The text is not read to its end, and of what stands there only a word is known.
    fn partly(all: Repository, at: &str, word: &str) -> Repository {
        all.file(at, "src::other", "???", |file| {
            file.gap(GapReason::GrammarError, "???");
            file.word(word);
        })
    }
    // Nothing reads the language of the file.
    fn text(all: Repository, at: &str, state: fn(&mut FactsBuilder)) -> Repository {
        let module = FileModule::Tree(vec!["other".to_owned()]);
        let mut file = FactsBuilder::new(Language::text(), module, "text");
        state(&mut file);
        all.facts(at, "text", file.build().unwrap())
    }
    fn known(all: Repository, at: &str) -> Repository {
        all.file(at, "src::known", "", |_| {})
    }

    let nothing: Beside = Repository::graph;
    let unread: Beside = |all| without(all.graph(), "src/other.rs");
    let rows: [(&str, Beside, Beside, bool); 13] = [
        ("nothing", nothing, nothing, true),
        ("a new file that is not read", nothing, unread, false),
        ("one that neither state read", unread, unread, false),
        (
            "a file with another text",
            |all| all.file("src/other.rs", "src::other", "", |_| {}).graph(),
            |all| partly(all, "src/other.rs", "start").graph(),
            false,
        ),
        (
            "one with the same text",
            |all| partly(all, "src/other.rs", "start").graph(),
            |all| partly(all, "src/other.rs", "start").graph(),
            true,
        ),
        (
            "one of a language that cannot hold it",
            nothing,
            |all| partly(all, "src/other.php", "start").graph(),
            true,
        ),
        (
            "one of no language, with the name",
            nothing,
            |all| text(all, "tasks", |file| file.word("start")).graph(),
            false,
        ),
        (
            "one of no language, without the name",
            nothing,
            |all| text(all, "tasks", |file| file.word("stop")).graph(),
            true,
        ),
        (
            "one of no language, of which the words are not known",
            nothing,
            |all| text(all, "tasks", FactsBuilder::without_words).graph(),
            false,
        ),
        (
            "one of a format without code, with the name",
            nothing,
            |all| text(all, "CHANGELOG.md", |file| file.word("start")).graph(),
            true,
        ),
        (
            "one of such a format that neither state read",
            |all| without(all.graph(), "data/rows.sql"),
            |all| without(all.graph(), "data/rows.sql"),
            true,
        ),
        (
            "one that is called like those of another language",
            |all| without(known(all, "src/known.php").graph(), "src/other.php"),
            |all| without(known(all, "src/known.php").graph(), "src/other.php"),
            true,
        ),
        (
            "one that is called like those of no language",
            |all| without(text(all, "known.tpl", |_| {}).graph(), "other.tpl"),
            |all| without(text(all, "known.tpl", |_| {}).graph(), "other.tpl"),
            false,
        ),
    ];
    let relay = ("relay", "fn relay { queue::start }");
    let told = rows.map(|(what, before, after, _)| {
        let before = before(repository(&[relay, ("queue", "fn start")]));
        let after = after(repository(&[relay, ("queue", "")]));
        let answer = reached(&before, &after, wide());
        (what, consumers(&answer.result))
    });
    let expected = rows.map(|(what, _, _, is_broken)| {
        let broken = if is_broken { "broken " } else { "" };
        let used = format!("{broken}before 1 relay#relay calls queue#start");
        (what, vec![used])
    });
    assert_eq!(told, expected);
}

#[test]
fn a_use_is_not_broken_where_a_macro_elsewhere_is_given_the_name_of_its_target_or_of_the_type() {
    let relay = ("relay", "fn relay { queue::Queue.run }");
    let before = |more: fn(Repository) -> Repository| {
        let queue = "type Queue\n  fn run\nend";
        more(repository(&[relay, ("queue", queue)])).graph()
    };
    let after = |more: fn(Repository) -> Repository| {
        let queue = "type Queue\nend";
        more(repository(&[relay, ("queue", queue)])).graph()
    };
    // What a macro is given stands in the file as words that no reference covers.
    fn calling(all: Repository, given: &str) -> Repository {
        let text = format!("make!({given})");
        all.file("src/ways.rs", "src::ways", &text, |file| {
            let make = Target::Path(imported(tree("src::macros"), "make"));
            file.refer(ReferenceRole::Macro, &text, "make", make);
            file.word(given);
        })
    }
    fn calling_inside(all: Repository) -> Repository {
        let text = "fn all() { make!(Queue) }";
        all.file("src/ways.rs", "src::ways", text, |file| {
            let make = Target::Path(imported(tree("src::macros"), "make"));
            file.declare(DeclarationKind::Function, text, "all");
            file.refer(ReferenceRole::Macro, text, "make", make);
            file.word("Queue");
        })
    }
    let told = [
        (before(|all| all), after(|all| calling(all, "Queue"))),
        (before(|all| all), after(|all| calling(all, "run"))),
        (before(|all| all), after(|all| calling(all, "Other"))),
        // Inside a function it stands for what that function does.
        (before(|all| all), after(calling_inside)),
        // It is as it was, and so is what it declares.
        (
            before(|all| calling(all, "Queue")),
            after(|all| calling(all, "Queue")),
        ),
    ]
    .map(|(before, after)| {
        let answer = reached(&before, &after, wide());
        let the_macro = (GapReason::MacroCall, Some(path("src/ways.rs")));
        let is_said = doubts(&answer).contains(&the_macro);
        let mut used = consumers(&answer.result);
        used.retain(|one| one.ends_with("Queue::run"));
        (used, is_said)
    });
    let used = "before 1 relay#relay calls queue#Queue::run".to_owned();
    let open = (vec![used.clone()], true);
    let broken = (vec![format!("broken {used}")], false);
    assert_eq!(
        told,
        [open.clone(), open, broken.clone(), broken.clone(), broken]
    );
}

#[test]
fn a_use_is_broken_unless_the_file_that_it_is_led_to_now_was_not_read() {
    let relay = ("relay", "fn relay { queue::start }");
    let told = |files: &[(&str, &str)], unread: &str| {
        // It has the text that it had, so that only the way of the name leads to it.
        let before = without(program(&[relay, ("queue", "fn start")]), unread);
        let after = without(program(files), unread);
        let answer = reached_with_texts_compared(&before, &after);
        let is_said = doubts(&answer).contains(&(GapReason::FileTooLarge, Some(path(unread))));
        let mut used = consumers(&answer.result);
        used.retain(|one| one.ends_with("relay#relay calls queue#start"));
        (used, is_said)
    };
    let to_deep = [("relay", "fn relay { deep::start }"), ("queue", "")];
    let used = "before 1 relay#relay calls queue#start".to_owned();
    let open = (vec![used.clone()], true);
    assert_eq!(
        [
            told(&to_deep, "src/deep.rs"),
            told(
                &[relay, ("queue", "pass start = deep::start")],
                "src/deep.rs"
            ),
            told(&[relay, ("queue", "pass * = deep")], "src/deep.rs"),
            // Nothing leads to this one, and it is as it was.
            told(&to_deep, "src/other.rs"),
        ],
        [
            open.clone(),
            open.clone(),
            open,
            (vec![format!("broken {used}")], false),
        ]
    );
}

#[test]
fn a_definition_of_a_file_that_one_state_did_not_read_is_neither_surely_gone_nor_surely_new() {
    let relay = ("relay", "fn relay { queue::start }");
    let at = path("src/queue.rs");
    let read = program(&[relay, ("queue", "fn start")]);
    let unread = |files: &[(&str, &str)], reason| {
        let gap = Gap {
            path: Some(at.clone()),
            ..Gap::new(reason)
        };
        with_reader(program(files), |reader| reader.with_gaps(vec![gap]))
    };
    for (unread, reason) in [
        // The state does not list a file that is too large.
        (
            unread(&[relay], GapReason::FileTooLarge),
            GapReason::FileTooLarge,
        ),
        (
            unread(&[relay, ("queue", "")], GapReason::GrammarError),
            GapReason::GrammarError,
        ),
    ] {
        let told = [(&read, &unread), (&unread, &read)].map(|(before, after)| {
            let answer = reached(before, after, wide());
            let is_said = doubts(&answer).contains(&(reason, Some(at.clone())));
            (changes(&answer.result), consumers(&answer.result), is_said)
        });
        let one = |change: &str, side: &str| {
            (
                vec![change.to_owned()],
                vec![format!("{side} 1 relay#relay calls queue#start")],
                true,
            )
        };
        let expected = [
            one(
                "removed queue#start; it is not known whether the file still has it",
                "before",
            ),
            one(
                "added queue#start; it is not known whether the file had it before",
                "after",
            ),
        ];
        assert_eq!(told, expected, "{reason:?}");
    }
}

#[test]
fn a_part_whose_time_ends_before_the_states_are_compared_can_be_asked_for_again() {
    let state = |body: &str| {
        let text = format!("fn root {{ {body} }}\nfn one {{ root }}\nfn two {{ root }}");
        program(&[("a", &text)])
    };
    let (before, after) = (state("1"), state("2"));
    let delta = Delta::between(&before.reader, &after.reader).unwrap();
    let ask = |budget: &dyn Budget, more: Option<&Continuation>| {
        let old = Engine::new(&before.reader, budget);
        impact(&old, &after.engine(), &delta, &limits(8, 1), more).unwrap()
    };
    let first = ask(&Endless, None);
    assert!(first.more.is_some());
    let early = ask(&Ends(Cell::new(0)), first.more.as_ref());
    assert_eq!(early.stopped(), Some(StopReason::Time));
    assert_eq!(early.more, first.more);
}
