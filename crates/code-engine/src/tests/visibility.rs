//! What a caller sees of a graph of which a part is closed to them.

use std::collections::BTreeSet;

use yw_code_model::answer::{Answer, ContinuationRefused, Exploration, Found};
use yw_code_model::digest::Digest;
use yw_code_model::evidence::TestResult;
use yw_code_model::facts::FileFacts;
use yw_code_model::fakes::MemoryGraph;
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::interfaces::{InterfaceFact, Protocol, Side};
use yw_code_model::names::{Ecosystem, RelativePath, RepositoryId};
use yw_code_model::packages::{Dependency, Package};
use yw_code_model::place::{Place, Site, Span};
use yw_code_model::reader::{
    Binding, FileId, FileRow, GapScope, GraphReader, Observation, ReferenceId, SymbolId,
};
use yw_code_model::snapshot::{Revision, Version};

use super::generated::{FILES, MEMBERS, Numbers, facts, names_of, program as generated};
use super::programs::{limits, links, program, wide, with_reader};
use super::support::{Endless, Graph, a_dependency, a_package, a_root, build, directory, path};
use crate::{Delta, Engine, EngineError, Likely, Question, Scope, Visible, impact};

/// More rows than a small graph has.
const ALL: usize = 100_000;

fn repository() -> RepositoryId {
    RepositoryId::parse("widgets").unwrap()
}

/// Opens only what lies below `src/open`.
fn a_part() -> Scope {
    Scope::default().open_below(repository(), directory("src/open"))
}

fn explored<R: GraphReader>(reader: &R, scope: &Scope, asked: &str) -> Answer<Exploration> {
    let visible = Visible::of(Some(reader), scope).unwrap();
    let question = Question::parse(asked).unwrap();
    Engine::new(&visible, &Endless)
        .within(scope)
        .explore(&question, Likely::Own, &wide(), None)
        .unwrap()
}

/// Says of two graphs that they are the same snapshot, so that nothing but their rows differs.
fn of_one_snapshot(reader: MemoryGraph) -> MemoryGraph {
    let version = Version {
        snapshot: Digest::of(b"one"),
        ..reader.version().clone()
    };
    reader.with_version(version)
}

#[test]
fn a_way_through_closed_code_is_not_there_and_the_answer_says_only_that_something_is_closed() {
    let graph = program(&[
        ("open/first", "fn start { closed::bridge::between }"),
        ("closed/bridge", "fn between { open::last::finish }"),
        ("open/last", "fn finish"),
    ]);
    let all = Scope::default().open(repository()).whole_project();
    let whole = explored(&graph.reader, &all, "`finish`");
    assert_eq!(
        links(&whole.result),
        [
            "1 closed/bridge#between calls open/last#finish",
            "2 open/first#start calls closed/bridge#between",
        ]
    );
    assert!(!whole.restricted);

    let part = explored(&graph.reader, &a_part(), "`finish`");
    assert_eq!(part.result.nodes.len(), 1);
    assert_eq!(part.found(), Found::Yes);
    assert!(part.result.links.is_empty() && part.gaps().is_empty());
    assert!(part.restricted);
    let told = serde_json::to_string(&part).unwrap();
    assert!(
        !told.contains("closed") && !told.contains("between"),
        "{told}"
    );

    let way = |scope: &Scope| {
        let answer = explored(&graph.reader, scope, "`start` `finish`");
        let told = serde_json::to_string(&answer).unwrap();
        (answer.result.paths[0].found, told.contains("src/closed"))
    };
    assert_eq!(way(&all), (Found::Yes, true));
    // The open file itself says that it calls something, and nothing says what became of it.
    assert_eq!(way(&a_part()), (Found::Incomplete, false));
}

#[test]
fn an_answer_has_the_same_bytes_whether_or_not_closed_code_fits_the_question() {
    let open = ("open/a", "fn ask { closed::b::send }\nfn sending");
    let holding = |lines: &str| {
        let files = [open, ("closed/b", lines)];
        let gap = Gap {
            detail: Some(lines.to_owned()),
            ..Gap::new(GapReason::GrammarError)
        };
        let graph = with_reader(program(&files), |reader| reader.with_gaps(vec![gap]));
        of_one_snapshot(graph.reader)
    };
    let without = of_one_snapshot(program(&[open]).reader);
    let with = holding("fn send { open::a::ask !sending }\ntype Sender : open::a::ask\nend");
    let other = holding("fn unlike { 1 }");
    for asked in [
        "`send`",
        "`send*`",
        "`gone`",
        "who is a sender of widgets",
        "src/closed/b.rs#send",
        "src/closed/b.rs:1:4",
        "src/open/a.rs:1:1 `ask`",
    ] {
        let told = |reader: &MemoryGraph| {
            serde_json::to_string(&explored(reader, &a_part(), asked)).unwrap()
        };
        assert_eq!(told(&with), told(&without), "{asked}");
        assert_eq!(told(&other), told(&without), "{asked}");
    }
    let scope = a_part();
    for offset in [0, 3, 4000] {
        let told = |reader: &MemoryGraph| {
            let visible = Visible::of(Some(reader), &scope).unwrap();
            let engine = Engine::new(&visible, &Endless);
            let at = path("src/closed/b.rs");
            let (types, definition) = (
                engine.type_at(&at, offset).unwrap_err(),
                engine.declaration_at(&at, offset).unwrap_err(),
            );
            (types.to_string(), definition.to_string())
        };
        assert_eq!(told(&with), told(&without));
    }
}

/// A random graph, the same without what is closed, and the scope that closes it.
struct Cut {
    full: MemoryGraph,
    rest: MemoryGraph,
    scope: Scope,
}

fn place_of(own: &str, facts: &FileFacts) -> RelativePath {
    path(&format!("{own}/it.{}", facts.language.as_str()))
}

fn id_of(graph: &MemoryGraph, at: &RelativePath) -> Option<FileId> {
    graph.file(at).unwrap().map(|row| row.file.id)
}

fn all_files<R: GraphReader>(reader: &R) -> Vec<FileRow> {
    reader.files(None, ALL).unwrap().rows
}

impl Cut {
    fn of(numbers: &mut Numbers, files: &[(&str, FileFacts)], closed: &BTreeSet<&str>) -> Self {
        let made = |is_there: &dyn Fn(&str) -> bool| {
            let files = files.iter().filter(|(own, _)| is_there(own));
            let files = files.map(|(own, facts)| (place_of(own, facts), facts.clone()));
            of_one_snapshot(MemoryGraph::of(files.collect()).unwrap())
        };
        let full = made(&|_| true);
        let rest = made(&|own| !closed.contains(own));
        let paths: Vec<RelativePath> = files
            .iter()
            .map(|(own, facts)| place_of(own, facts))
            .collect();
        let is_open = |at: &RelativePath| !closed.contains(at.parts().next().unwrap());

        let (mut bindings, mut fewer) = (Vec::new(), Vec::new());
        for number in 0..6 {
            let (from, to) = (numbers.of(&paths).clone(), numbers.of(&paths).clone());
            let local = |numbers: &mut Numbers, many: usize| {
                let place = numbers.below(u64::try_from(many).unwrap());
                usize::try_from(place).unwrap()
            };
            let of = |at: &RelativePath| {
                let id = id_of(&full, at).unwrap();
                full.facts(id).unwrap().unwrap()
            };
            let reference = of(&from).references[local(numbers, of(&from).references.len())].id;
            let target = of(&to).declarations[local(numbers, of(&to).declarations.len())].id;
            let bound = |graph: &MemoryGraph| -> Option<Binding> {
                let reference = ReferenceId {
                    file: id_of(graph, &from)?,
                    local: reference,
                };
                let target = SymbolId {
                    file: id_of(graph, &to)?,
                    local: target,
                };
                Some(build("one", &number.to_string(), reference, target))
            };
            bindings.extend(bound(&full));
            fewer.extend(bound(&rest));
        }
        let gap = |at: Option<&RelativePath>| Gap {
            path: at.cloned(),
            detail: Some("of no file".to_owned()),
            ..Gap::new(GapReason::FileTooLarge)
        };
        let gaps = paths.iter().map(|at| gap(Some(at)));
        let gaps: Vec<Gap> = [gap(None)].into_iter().chain(gaps).collect();
        let open = |gap: &&Gap| gap.path.as_ref().is_some_and(is_open);
        let open: Vec<Gap> = gaps.iter().filter(open).cloned().collect();
        let scope = FILES
            .iter()
            .filter(|own| !closed.contains(*own))
            .fold(Scope::default(), |scope, own| {
                scope.open_below(repository(), directory(own))
            });
        Self {
            full: full.with_bindings(bindings, []).with_gaps(gaps),
            rest: rest.with_bindings(fewer, []).with_gaps(open),
            scope,
        }
    }

    fn visible(&self) -> Visible<'_, MemoryGraph> {
        Visible::of(Some(&self.full), &self.scope).unwrap()
    }
}

/// The words of a value in which each file is named by its path and not by its id.
fn by_path<R: GraphReader>(reader: &R, value: &impl std::fmt::Debug) -> String {
    all_files(reader)
        .iter()
        .fold(format!("{value:?}"), |told, row| {
            told.replace(&format!("{:?}", row.file.id), row.file.path.as_str())
        })
}

/// What every method of a reader gives, for everything that can be asked for.
fn everything<R: GraphReader>(reader: &R) -> Vec<String> {
    let mut told = Vec::new();
    let mut tell = |what: &str, value: &dyn std::fmt::Debug| {
        told.push(format!("{what}: {}", by_path(reader, &value)));
    };
    let mut names: Vec<String> = FILES.iter().flat_map(|own| names_of(own)).collect();
    names.extend(MEMBERS.map(str::to_owned));
    names.extend(["ask", "src", "nobody"].map(str::to_owned));
    let some = [0, 1, 2, 3, ALL];
    tell("coverage", &reader.coverage().unwrap());
    tell("packages", &reader.packages().unwrap());
    tell("interfaces", &reader.interfaces().unwrap());
    for most in some {
        tell("files", &reader.files(None, most).unwrap());
        tell("files", &reader.files(Some(&path("c/it")), most).unwrap());
        for prefix in ["", "A", "se", "Cod_g"] {
            tell(
                "starting",
                &reader.declarations_starting(prefix, most).unwrap(),
            );
        }
        tell("gaps", &reader.gaps(GapScope::Everything, most).unwrap());
        for name in &names {
            tell("named", &reader.declarations_named(name, most).unwrap());
            tell("imports from", &reader.imports_from(name, most).unwrap());
            tell("mentions", &reader.mentions(name, most).unwrap());
            let page = reader.references_named(name, None, most).unwrap();
            let after = page
                .rows
                .last()
                .map(yw_code_model::reader::ReferenceRow::id);
            tell("references", &page);
            tell(
                "references",
                &reader.references_named(name, after, most).unwrap(),
            );
            tell(
                "search",
                &reader
                    .search(&[name.clone(), "ask".to_owned()], most)
                    .unwrap(),
            );
        }
    }
    for name in &names {
        tell("blocks", &reader.implementations_of(name).unwrap());
        tell("subtypes", &reader.subtypes_of(name).unwrap());
        tell("aliases", &reader.aliases_of(name).unwrap());
    }
    for own in FILES {
        let below = GapScope::Directory(directory(own));
        tell("gaps below", &reader.gaps(below, ALL).unwrap());
        for language in ["python", "typescript", "rust"] {
            let at = path(&format!("{own}/it.{language}"));
            tell("file", &reader.file(&at).unwrap());
            tell(
                "gaps of",
                &reader.gaps(GapScope::File(at.clone()), ALL).unwrap(),
            );
            for offset in 0..90 {
                tell("declared", &reader.declaration_at(&at, offset).unwrap());
                tell("referred", &reader.reference_at(&at, offset).unwrap());
                tell("local", &reader.local_at(&at, offset).unwrap());
            }
        }
        let module =
            yw_code_model::facts::FileModule::Tree(super::support::parts(&format!("src::{own}")));
        tell("module", &reader.files_of(&module).unwrap());
    }
    for row in all_files(reader) {
        let file = row.file.id;
        let facts = reader.facts(file).unwrap().unwrap();
        tell("facts", &facts);
        tell("imports", &reader.imports(file).unwrap());
        for one in &facts.references {
            let id = ReferenceId {
                file,
                local: one.id,
            };
            tell("reference", &reader.reference(id).unwrap());
            tell("bound", &reader.bindings_from(id).unwrap());
        }
        for one in &facts.declarations {
            let id = SymbolId {
                file,
                local: one.id,
            };
            tell("declaration", &reader.declaration(id).unwrap());
            tell("members", &reader.members(id).unwrap());
            tell(
                "inside",
                &reader.gaps(GapScope::Declaration(id), ALL).unwrap(),
            );
            for most in some {
                tell("from", &reader.references_from(id, None, most).unwrap());
                tell("bindings", &reader.bindings_to(id, None, most).unwrap());
            }
        }
    }
    told
}

/// Random graphs of which a random part is closed, each with a change of one file.
fn cuts(seeds: std::ops::RangeInclusive<u64>) -> impl Iterator<Item = (u64, Cut, Cut)> {
    seeds.map(|seed| {
        let (mut numbers, mut files) = generated(seed);
        let closed: BTreeSet<&str> = FILES.into_iter().filter(|_| numbers.one_in(3)).collect();
        let before = Cut::of(&mut numbers, &files, &closed);
        let changed = usize::try_from(numbers.below(8)).unwrap();
        let (own, old) = files[changed].clone();
        files[changed].1 = facts(&mut numbers, &old.language, own);
        let after = Cut::of(&mut numbers, &files, &closed);
        (seed, before, after)
    })
}

#[test]
fn every_row_of_closed_code_is_as_if_it_were_not_there() {
    let mut differ = 0;
    for (seed, cut, _) in cuts(1..=15) {
        let (seen, rest) = (everything(&cut.visible()), everything(&cut.rest));
        for (seen, rest) in seen.iter().zip(&rest) {
            assert_eq!(seen, rest, "seed {seed}");
        }
        assert_eq!(seen.len(), rest.len(), "seed {seed}");
        differ += usize::from(everything(&cut.full) != rest);

        // An id that somebody else found says nothing either.
        let visible = cut.visible();
        for row in all_files(&cut.full) {
            if cut.rest.file(&row.file.path).unwrap().is_some() {
                continue;
            }
            let file = row.file.id;
            let facts = cut.full.facts(file).unwrap().unwrap();
            assert!(visible.facts(file).unwrap().is_none());
            assert!(visible.imports(file).unwrap().is_empty());
            for one in &facts.declarations {
                let id = SymbolId {
                    file,
                    local: one.id,
                };
                assert!(visible.declaration(id).unwrap().is_none());
                assert!(visible.members(id).unwrap().is_empty());
                assert!(
                    visible
                        .references_from(id, None, 9)
                        .unwrap()
                        .rows
                        .is_empty()
                );
                assert!(visible.bindings_to(id, None, 9).unwrap().rows.is_empty());
                let inside = visible.gaps(GapScope::Declaration(id), 9).unwrap();
                assert!(inside.is_empty());
            }
            for one in &facts.references {
                let id = ReferenceId {
                    file,
                    local: one.id,
                };
                assert!(visible.reference(id).unwrap().is_none());
                assert!(visible.bindings_from(id).unwrap().is_empty());
            }
        }
    }
    assert!(differ > 10, "{differ}");
}

/// The answers to many questions, in words that name no id.
fn answers<R: GraphReader>(before: &R, after: &R, scope: &Scope) -> Vec<String> {
    let mut told = Vec::new();
    let engine = Engine::new(before, &Endless).within(scope);
    for row in all_files(before) {
        let facts = before.facts(row.file.id).unwrap().unwrap();
        for one in &facts.references {
            let id = ReferenceId {
                file: row.file.id,
                local: one.id,
            };
            told.push(by_path(before, &engine.target_of(id).unwrap()));
        }
        for one in &facts.declarations {
            let id = SymbolId {
                file: row.file.id,
                local: one.id,
            };
            told.push(by_path(before, &engine.uses_of(id, None, 3).unwrap()));
            told.push(by_path(before, &engine.implementations_of(id).unwrap()));
            let types = engine.type_at(&row.file.path, one.site.span.start).unwrap();
            told.push(serde_json::to_string(&types).unwrap());
        }
    }
    for asked in [
        "`Ash_a` `Bay_d`",
        "`Ash_*`",
        "`Cod_c::send`",
        "who may open or find it",
        "`nobody`",
    ] {
        let question = Question::parse(asked).unwrap();
        let mut more = None;
        for _ in 0..3 {
            let part = engine.explore(&question, Likely::Own, &limits(4, 6), more.as_ref());
            let part = part.unwrap();
            told.push(serde_json::to_string(&part).unwrap());
            more = part.more;
            if more.is_none() {
                break;
            }
        }
    }
    let delta = Delta::between(before, after).unwrap();
    let after = Engine::new(after, &Endless).within(scope);
    let change = impact(&engine, &after, &delta, &limits(4, 40), None).unwrap();
    told.push(serde_json::to_string(&change).unwrap());
    told
}

#[test]
fn every_answer_is_the_one_that_a_graph_without_the_closed_code_gives() {
    let mut differ = 0;
    for (seed, before, after) in cuts(1..=40) {
        // What was found with all of the code in sight is kept, and is no answer for others.
        let everybody = Engine::new(&before.full, &Endless);
        let mut kept = Vec::new();
        for row in all_files(&before.full) {
            for one in &before.full.facts(row.file.id).unwrap().unwrap().references {
                let id = ReferenceId {
                    file: row.file.id,
                    local: one.id,
                };
                kept.push(everybody.target_of(id).unwrap());
            }
        }
        let seen = answers(&before.visible(), &after.visible(), &before.scope);
        let rest = answers(&before.rest, &after.rest, &before.scope);
        for (seen, rest) in seen.iter().zip(&rest) {
            assert_eq!(seen, rest, "seed {seed}");
        }
        assert_eq!(seen.len(), rest.len(), "seed {seed}");
        let whole = answers(&before.full, &after.full, &before.scope);
        differ += usize::from(whole.iter().collect::<BTreeSet<_>>() != seen.iter().collect());
        // And what was found with less in sight is no answer for those who see all of it.
        for one in kept {
            let id = one.reference;
            assert_eq!(before.full.resolved(id).unwrap(), Some(one), "seed {seed}");
        }
    }
    assert!(differ > 30, "{differ}");
}

fn site() -> Site {
    Site {
        span: Span::default(),
        place: Place { line: 1, column: 1 },
    }
}

#[test]
fn what_is_known_of_runs_of_open_code_does_not_tell_of_closed_tests() {
    let graph = program(&[
        ("open/a", "fn send"),
        ("closed/tests", "test fn sends_all { open::a::send }"),
    ]);
    let send = graph.symbol("src/open/a.rs#send()");
    let run = |test: &str, result: TestResult| Observation {
        target: send,
        report: Digest::of(b"report"),
        test: Some(test.to_owned()),
        result,
        revision: Revision::parse(&"a".repeat(40)).unwrap(),
    };
    let graph = with_reader(graph, |reader| {
        reader.with_observations(vec![
            run("sends_all", TestResult::Passed),
            run("sends_more", TestResult::Passed),
            run("sends_none", TestResult::Failed),
        ])
    });
    let scope = a_part();
    let visible = Visible::of(Some(&graph.reader), &scope).unwrap();
    let nameless = |result| Observation {
        test: None,
        ..run("", result)
    };
    let expected = [nameless(TestResult::Passed), nameless(TestResult::Failed)];
    assert_eq!(visible.observations(send, 9).unwrap(), expected);
    assert_eq!(visible.observations(send, 1).unwrap(), expected[..1]);
}

#[test]
fn a_document_of_an_open_file_does_not_tell_whether_closed_code_serves_it() {
    let graph = program(&[("open/a", "fn ask"), ("closed/b", "fn send")]);
    let fact = |document: &str, side, protocol, handler: Option<&str>| InterfaceFact {
        side,
        protocol,
        document: path(document),
        title: "Widgets".to_owned(),
        version: Some("1".to_owned()),
        operation: "send".to_owned(),
        method: Some("POST".to_owned()),
        route: Some("/widgets".to_owned()),
        handler: handler.map(str::to_owned),
        content: Digest::of(b"as it is"),
        site: site(),
    };
    use {Protocol::Events, Protocol::Http, Side::Provides, Side::Unstated, Side::Uses};
    let served = fact("src/open/api.json", Provides, Http, Some("send"));
    let unserved = fact("src/open/api.json", Unstated, Http, None);
    let graph = with_reader(graph, |reader| {
        reader.with_interfaces(vec![
            served.clone(),
            unserved.clone(),
            fact("src/open/api.json", Uses, Http, Some("send")),
            fact("src/open/events.json", Provides, Events, Some("send")),
            fact("src/closed/api.json", Uses, Http, None),
        ])
    });
    let facts = |scope: &Scope| {
        let visible = Visible::of(Some(&graph.reader), scope).unwrap();
        visible.interfaces().unwrap().to_vec()
    };
    assert_eq!(
        facts(&a_part()),
        [
            unserved.clone(),
            unserved,
            fact("src/open/api.json", Uses, Http, None),
            // A document of events says itself on which side it stands.
            fact("src/open/events.json", Provides, Events, None),
        ]
    );
    assert_eq!(facts(&Scope::default().open(repository()))[0], served);
}

#[test]
fn a_manifest_of_an_open_package_does_not_tell_what_lies_beside_it() {
    let needs = |name: &str, manifest: &str, local: Option<&str>| Dependency {
        requirement: Some("1".to_owned()),
        locked: vec!["1.2.0".to_owned()],
        manifest: path(manifest),
        local: local.map(directory),
        ..a_dependency(name, &[])
    };
    let own = "src/open/app/manifest";
    let mut app = a_package("app", Ecosystem::cargo(), "src/open/app");
    app.version = Some("2.0.0".to_owned());
    app.roots = vec![
        a_root("src/open/app/src", "app"),
        a_root("src/closed/made", ""),
    ];
    app.dependencies = vec![
        needs("secret", own, Some("src/closed/secret")),
        needs("near", own, Some("src/open/near")),
        needs("shared", "manifest", None),
    ];
    let secret = a_package("secret", Ecosystem::cargo(), "src/closed/secret");
    let near = a_package("near", Ecosystem::cargo(), "src/open/near");
    let graph = with_reader(program(&[("open/a", "fn ask")]), |reader| {
        reader.with_packages(vec![app.clone(), secret, near.clone()])
    });
    let scope = a_part();
    let visible = Visible::of(Some(&graph.reader), &scope).unwrap();
    // A lock file, and a manifest above the package, may lie where nobody may look.
    let seen = |dependency: Dependency| Dependency {
        locked: Vec::new(),
        ..dependency
    };
    let expected = [
        Package {
            version: None,
            roots: vec![a_root("src/open/app/src", "app")],
            dependencies: vec![
                seen(needs("secret", own, None)),
                seen(needs("near", own, Some("src/open/near"))),
            ],
            ..app
        },
        near,
    ];
    assert_eq!(*visible.packages().unwrap(), expected);
}

#[test]
fn a_closed_repository_and_one_that_is_not_there_cannot_be_told_apart() {
    let graph = program(&[("open/a", "fn ask")]);
    let elsewhere = Scope::default().open(RepositoryId::parse("gadgets").unwrap());
    let refused = |reader: Option<&MemoryGraph>| {
        let Err(error) = Visible::of(reader, &elsewhere) else {
            panic!("a closed repository was opened");
        };
        assert!(matches!(error, EngineError::NoSuchRepository));
        error.to_string()
    };
    assert_eq!(refused(Some(&graph.reader)), refused(None));
    let open = Scope::default().open(repository());
    assert!(Visible::of(Some(&graph.reader), &open).is_ok());
}

#[test]
fn a_scope_is_told_apart_by_all_that_it_opens_and_by_nothing_else() {
    let gadgets = || RepositoryId::parse("gadgets").unwrap();
    let below = |at: &str| Scope::default().open_below(repository(), directory(at));
    let scopes = [
        Scope::default(),
        Scope::default().open(repository()),
        Scope::default().open(gadgets()),
        Scope::default().open(repository()).open(gadgets()),
        Scope::default().open(repository()).with_texts(),
        below("src"),
        below("src/a"),
        below("src/a").open_below(repository(), directory("b")),
    ];
    let digests: BTreeSet<Digest> = scopes.iter().map(Scope::digest).collect();
    assert_eq!(digests.len(), scopes.len());
    for (one, other) in [
        (
            Scope::default().open(gadgets()).open(repository()),
            Scope::default().open(repository()).open(gadgets()),
        ),
        (
            below("src/a").open_below(repository(), directory("src")),
            below("src"),
        ),
        (
            below("src").open_below(repository(), directory("src/a")),
            below("src"),
        ),
        (below("src").open(repository()), below("")),
        (Scope::default().open(repository()), below("")),
    ] {
        assert_eq!(one.digest(), other.digest());
    }
}

#[test]
fn a_scope_is_restricted_unless_all_of_the_project_is_open() {
    let open = || Scope::default().open(repository());
    let part = || Scope::default().open_below(repository(), directory("src"));
    assert!(open().is_restricted());
    assert!(!open().whole_project().is_restricted());
    assert!(part().whole_project().is_restricted());
}

#[test]
fn an_answer_does_not_go_on_under_other_rights() {
    let graph: Graph = program(&[("open/a", "fn ask { answer }\nfn answer { more }\nfn more")]);
    let open = Scope::default().open(repository());
    let ask = |scope: &Scope, more| {
        let visible = Visible::of(Some(&graph.reader), scope).unwrap();
        Engine::new(&visible, &Endless).within(scope).explore(
            &Question::parse("`ask`").unwrap(),
            Likely::Own,
            &limits(8, 1),
            more,
        )
    };
    let first = ask(&open, None).unwrap();
    let more = first.more.as_ref();
    assert!(more.is_some());
    assert!(ask(&open, more).is_ok());
    let refused = ask(&a_part(), more).unwrap_err();
    assert!(matches!(
        refused,
        EngineError::Continuation(ContinuationRefused::ScopeChanged)
    ));
}
