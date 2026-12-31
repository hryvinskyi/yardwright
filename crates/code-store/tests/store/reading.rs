//! A kept graph answers every question as a graph in memory does, which looks at every row.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;

use yw_code_model::digest::Digest;
use yw_code_model::evidence::TestResult;
use yw_code_model::facts::{FileFacts, FileModule, ModuleRef};
use yw_code_model::fakes::MemoryGraph;
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::interfaces::{InterfaceFact, Protocol, Side};
use yw_code_model::names::{BuildId, Directory, Ecosystem, RelativePath};
use yw_code_model::packages::Package;
use yw_code_model::place::{Place, Site, Span};
use yw_code_model::publication::FactsEnd;
use yw_code_model::reader::{
    Binding, BindingSource, BindingTarget, FileId, GapScope, GraphReader, Observation,
    OutsideTarget, Page, ReferenceId, SymbolId,
};
use yw_code_store::{BoundPair, ObservedRun, ViewKey};

use crate::support::{Checkout, Kept, Reading, path, revision, working};

const FILES: [(&str, &str); 9] = [
    (
        "src/lib.rs",
        "child src::a if unix\nchild src::b\npub use src::a::send as go\nuse src::a::*\ncall go\n",
    ),
    (
        "src/a.rs",
        "child src::a::x if test\nfn send if big\ntype Store : Base, Shelf\n  fn send\n  field size\nimpl Store\n  fn open\n\
         impl Sender for Store\n  fn send\nlet store\ncall Store.send\ncall send\nword send\nword hidden\nmacro\n",
    ),
    (
        "src/a/x.rs",
        "trait Sender\n  fn send\nbroken\nword hidden\n",
    ),
    (
        "src/b.rs",
        "use mail::queue::push\nuse mail::queue::push as put\nuse chat::send\nfn sender\ncall send\ncall send\nfn Send\n",
    ),
    (
        "src/c.py",
        "module shop\nfn open\nuse mail::send as deliver\ntype Base\nmacro\n",
    ),
    (
        "src/d.py",
        "module shop\nfn відкрити\ncall відкрити\nmacro\n",
    ),
    (
        "src-other/e.rs",
        "macro\nfn send_all\nfull stated\ncall send if test\n",
    ),
    // More references than are kept together, by two declarations in turn.
    (
        "src/z.rs",
        "fn go\nfn sen\n\
         call send\ncall open\ncall send\nback push\nback send\ncall mail::push\ncall send\ncall open\n\
         call send\ncall open\ncall send\nback push\nback send\ncall mail::push\ncall open\ncall go\n\
         call push\ncall open\ncall send\nback push\nback send\ncall mail::push\ncall send\ncall open\n\
         call send\ncall open\ncall send\nback push\nback send\ncall mail::push\ncall open\ncall send\n\
         back deliver\n",
    ),
    ("src/zone.rs", "word hidden\nno words\n"),
];

/// The names that are asked for: those the files hold, and some that they do not.
const NAMES: [&str; 19] = [
    "send",
    "Send",
    "sen",
    "send_all",
    "stated",
    "Store",
    "Base",
    "Shelf",
    "Sender",
    "open",
    "push",
    "go",
    "deliver",
    "hidden",
    "відкрити",
    "від",
    "mail",
    "chat",
    "absent",
];

/// A graph in memory and a kept one that are to answer alike.
pub struct Both {
    pub memory: MemoryGraph,
    pub kept: Kept,
    pub key: ViewKey,
    pub paths: Vec<RelativePath>,
}

impl Both {
    /// Asks both, and says for which question they differ.
    fn ask<T: PartialEq + Debug>(
        &self,
        question: &str,
        answer: impl Fn(&dyn GraphReader) -> T,
    ) -> T {
        let reader = self.kept.store.reader(&self.key).unwrap();
        let expected = answer(&self.memory);
        assert_eq!(answer(&reader), expected, "{question}");
        expected
    }

    fn id(&self, reader: &dyn GraphReader, file: usize) -> FileId {
        reader.file(&self.paths[file]).unwrap().unwrap().file.id
    }

    /// The path of a file by its id, which is another one in each graph.
    fn path(&self, reader: &dyn GraphReader, id: FileId) -> RelativePath {
        let named = |path: &&RelativePath| reader.file(path).unwrap().unwrap().file.id == id;
        self.paths.iter().find(named).unwrap().clone()
    }
}

/// The rows of a page without the ids of the files, which are others in each graph.
fn told<T, U>(page: Page<T>, row: impl Fn(T) -> U) -> (Vec<U>, bool) {
    (page.rows.into_iter().map(row).collect(), page.more)
}

fn declared(row: yw_code_model::reader::DeclarationRow) -> impl PartialEq + Debug {
    (
        row.file.path.clone(),
        row.file.content,
        row.file.language.clone(),
        row.file.module.clone(),
        row.file.conditions.clone(),
        row.qualified,
        row.declaration,
    )
}

fn referred(row: yw_code_model::reader::ReferenceRow) -> impl PartialEq + Debug {
    (
        row.file.path.clone(),
        row.file.conditions.clone(),
        row.reference,
    )
}

fn imported(row: yw_code_model::reader::ImportRow) -> impl PartialEq + Debug {
    (row.file.path.clone(), row.import)
}

pub fn both() -> Both {
    let packages = vec![Package {
        name: "widgets".into(),
        version: Some("1.2.0".into()),
        ecosystem: Ecosystem::cargo(),
        directory: Directory::root(),
        manifest: path("Cargo.toml"),
        roots: Vec::new(),
        dependencies: Vec::new(),
        features: BTreeMap::new(),
    }];
    let gaps = vec![
        Gap {
            path: Some(path("src/large.rs")),
            ..Gap::new(GapReason::FileTooLarge)
        },
        Gap::new(GapReason::AdapterMissing),
    ];
    let site = Site {
        span: Span { start: 0, end: 4 },
        place: Place { line: 1, column: 1 },
    };
    let interfaces = vec![InterfaceFact {
        side: Side::Provides,
        protocol: Protocol::Http,
        document: path("api.json"),
        title: "Widgets".into(),
        version: None,
        operation: "send".into(),
        method: Some("POST".into()),
        route: Some("/send".into()),
        handler: Some("send".into()),
        content: Digest::of(b"send"),
        site,
    }];
    let checkout = Checkout {
        packages: packages.clone(),
        gaps: gaps.clone(),
        ..Checkout::of(&FILES)
    };
    let kept = Kept::new();
    kept.store
        .synchronise(&working(), None, &checkout, &Reading::default())
        .unwrap();
    kept.store
        .replace_interfaces(&working(), &interfaces)
        .unwrap();

    let mut memory = MemoryGraph::of(checkout.facts()).unwrap();
    for (file, text) in &checkout.files {
        memory = memory.with_content(&path(file), Digest::of(text.as_bytes()));
    }
    let paths: Vec<RelativePath> = checkout.files.keys().map(|file| path(file)).collect();
    let mut bindings = Vec::new();
    let end = |row: (SymbolId, RelativePath)| FactsEnd {
        facts: checkout.digest(row.1.as_str()),
        path: row.1,
        local: row.0.local,
    };
    let calls = memory.references_named("send", None, 99).unwrap().rows;
    let targets = memory.declarations_named("send", 99).unwrap().rows;
    let bound: BTreeSet<_> = calls.iter().map(|call| call.file.path.as_str()).collect();
    let covered: Vec<_> = bound.iter().map(|file| checkout.covered(file)).collect();
    for (build, target) in [
        ("linux", &targets[0]),
        ("macos", &targets[1]),
        ("windows", &targets[0]),
    ] {
        let source = BindingSource::Build {
            build: BuildId::parse(build).unwrap(),
            indexer: "indexer".into(),
            version: "1".into(),
            artifact: Digest::of(build.as_bytes()),
        };
        let mut pairs = Vec::new();
        for call in &calls {
            let reference = SymbolId {
                file: call.file.id,
                local: call.reference.id,
            };
            pairs.push(BoundPair {
                reference: end((reference, call.file.path.clone())),
                target: BindingTarget::Here(end((target.id(), target.file.path.clone()))),
            });
            bindings.push(Binding {
                reference: call.id(),
                target: BindingTarget::Here(target.id()),
                source: source.clone(),
                revision: revision('b'),
            });
        }
        // The same names lead outside too, here with a module and a version and there without.
        for (call, module, versions) in [
            (&calls[0], None, Vec::new()),
            (
                &calls[1],
                Some("mail"),
                vec!["1.0.0".into(), "2.0.0".into()],
            ),
        ] {
            let outside = OutsideTarget {
                ecosystem: Ecosystem::cargo(),
                package: "mail".into(),
                module: module.map(|module| ModuleRef::Absolute(vec![module.into()])),
                name: "send".into(),
                versions,
            };
            let reference = SymbolId {
                file: call.file.id,
                local: call.reference.id,
            };
            pairs.push(BoundPair {
                reference: end((reference, call.file.path.clone())),
                target: BindingTarget::Outside(outside.clone()),
            });
            bindings.push(Binding {
                reference: call.id(),
                target: BindingTarget::Outside(outside),
                source: source.clone(),
                revision: revision('b'),
            });
        }
        let held = kept
            .store
            .replace_bindings(&working(), &source, &revision('b'), &covered, &pairs)
            .unwrap();
        assert_eq!(usize::try_from(held.pairs).unwrap(), pairs.len());
    }
    let mut observations = Vec::new();
    for report in ["first", "second"] {
        let report = Digest::of(report.as_bytes());
        let runs = [
            (Some("fast"), TestResult::Passed),
            (None, TestResult::Unknown),
        ];
        let observed: Vec<ObservedRun> = runs
            .iter()
            .map(|(test, result)| ObservedRun {
                target: end((targets[0].id(), targets[0].file.path.clone())),
                test: test.map(str::to_owned),
                result: *result,
            })
            .collect();
        kept.store
            .replace_observations(&working(), &report, &revision('b'), &observed)
            .unwrap();
        observations.extend(observed.into_iter().map(|run| Observation {
            target: targets[0].id(),
            report,
            test: run.test,
            result: run.result,
            revision: revision('b'),
        }));
    }
    let memory = memory
        .with_packages(packages)
        .with_gaps(gaps)
        .with_interfaces(interfaces)
        .with_bindings(bindings, covered.into_iter().map(|file| file.path))
        .with_observations(observations);
    Both {
        memory,
        kept,
        key: working(),
        paths,
    }
}

#[test]
fn a_kept_graph_answers_as_one_in_memory() {
    ask_everything(&both());
}

/// Puts every question to both graphs.
pub fn ask_everything(both: &Both) {
    both.ask("coverage", |graph| graph.coverage().unwrap());
    both.ask("packages", |graph| graph.packages().unwrap());
    both.ask("interfaces", |graph| graph.interfaces().unwrap());
    both.ask("wordless files", |graph| graph.wordless().unwrap());
    for after in [None, Some(&both.paths[2])] {
        for most in [0, 2, 9] {
            both.ask(&format!("files behind {after:?}, {most}"), |graph| {
                told(graph.files(after, most).unwrap(), |row| {
                    (
                        row.file.path.clone(),
                        row.facts,
                        row.lines,
                        row.file.conditions.clone(),
                    )
                })
            });
        }
    }
    for module in [
        FileModule::Tree(vec!["src".into(), "a".into()]),
        FileModule::Named(vec!["shop".into()]),
        FileModule::Tree(vec!["shop".into()]),
    ] {
        both.ask(&format!("files of {module:?}"), |graph| {
            let rows = graph.files_of(&module).unwrap();
            rows.into_iter()
                .map(|row| row.file.path.clone())
                .collect::<Vec<_>>()
        });
    }
    for name in NAMES {
        names(both, name);
    }
    let texts = Checkout::of(&FILES).facts();
    for (file, (path, facts)) in texts.iter().enumerate() {
        ids(both, file, facts);
        offsets(both, path, facts.lines.length());
    }
    scopes(both);
}

/// The questions that take a name.
fn names(both: &Both, name: &str) {
    for most in [0, 1, 3, 99] {
        let question = format!("{name}, at most {most}");
        both.ask(&format!("declarations of {question}"), |graph| {
            told(graph.declarations_named(name, most).unwrap(), declared)
        });
        both.ask(&format!("declarations starting with {question}"), |graph| {
            told(graph.declarations_starting(name, most).unwrap(), declared)
        });
        both.ask(&format!("imports from {question}"), |graph| {
            told(graph.imports_from(name, most).unwrap(), imported)
        });
        both.ask(&format!("mentions of {question}"), |graph| {
            told(graph.mentions(name, most).unwrap(), |path| path)
        });
        both.ask(
            &format!("references to {question}, page by page"),
            |graph| {
                let mut pages = Vec::new();
                let mut after = None;
                while let Ok(page) = graph.references_named(name, after, most) {
                    after = page
                        .rows
                        .last()
                        .map(yw_code_model::reader::ReferenceRow::id);
                    let last = !page.more || after.is_none();
                    pages.push(told(page, referred));
                    assert!(pages.len() < 99, "it comes to no end");
                    if last {
                        break;
                    }
                }
                pages
            },
        );
    }
    both.ask(&format!("implementations of {name}"), |graph| {
        let rows = graph.implementations_of(name).unwrap();
        rows.into_iter().map(declared).collect::<Vec<_>>()
    });
    both.ask(&format!("subtypes of {name}"), |graph| {
        let rows = graph.subtypes_of(name).unwrap();
        rows.into_iter().map(declared).collect::<Vec<_>>()
    });
    both.ask(&format!("aliases of {name}"), |graph| {
        let rows = graph.aliases_of(name).unwrap();
        rows.into_iter().map(imported).collect::<Vec<_>>()
    });
}

/// The questions that take an id, for every id of a file and for one that it does not have.
fn ids(both: &Both, file: usize, facts: &FileFacts) {
    both.ask(&format!("facts of file {file}"), |graph| {
        let mut facts = FileFacts::clone(&graph.facts(both.id(graph, file)).unwrap().unwrap());
        // The order of these says nothing.
        facts.imports.sort();
        facts.words.sort();
        facts.gaps.sort();
        facts.children.sort();
        facts
    });
    both.ask(&format!("what stands where in file {file}"), |graph| {
        graph.skeleton(both.id(graph, file)).unwrap()
    });
    both.ask(&format!("imports of file {file}"), |graph| {
        let mut imports = graph.imports(both.id(graph, file)).unwrap().to_vec();
        imports.sort();
        imports
    });
    let count = |rows: usize| u32::try_from(rows).unwrap();
    for local in (0..=count(facts.declarations.len())).map(yw_code_model::facts::LocalId) {
        let question = format!("declaration {} of file {file}", local.0);
        let symbol = |graph: &dyn GraphReader| SymbolId {
            file: both.id(graph, file),
            local,
        };
        both.ask(&question, |graph| {
            graph.declaration(symbol(graph)).unwrap().map(declared)
        });
        both.ask(&format!("members of {question}"), |graph| {
            let rows = graph.members(symbol(graph)).unwrap();
            rows.into_iter().map(declared).collect::<Vec<_>>()
        });
        both.ask(&format!("references from {question}"), |graph| {
            let after = ReferenceId {
                file: both.id(graph, file),
                local: yw_code_model::facts::LocalId(0),
            };
            [(None, 1), (None, 9), (Some(after), 9)].map(|(after, most)| {
                told(
                    graph.references_from(symbol(graph), after, most).unwrap(),
                    referred,
                )
            })
        });
        both.ask(&format!("gaps in {question}"), |graph| {
            graph.gaps(GapScope::Declaration(symbol(graph)), 9).unwrap()
        });
        both.ask(&format!("bindings to {question}, page by page"), |graph| {
            let mut pages = Vec::new();
            let mut after = None;
            loop {
                let page = graph.bindings_to(symbol(graph), after, 1).unwrap();
                after = page.rows.last().map(|binding| binding.reference);
                let last = !page.more;
                pages.push(told(page, |binding| {
                    let reference = binding.reference;
                    (
                        both.path(graph, reference.file),
                        reference.local,
                        binding.source,
                    )
                }));
                assert!(pages.len() < 99, "it comes to no end");
                if last {
                    break pages;
                }
            }
        });
        both.ask(&format!("observations of {question}"), |graph| {
            let rows = graph.observations(symbol(graph), 3).unwrap();
            let told = |row: Observation| (row.report, row.test, row.result, row.revision);
            rows.into_iter().map(told).collect::<Vec<_>>()
        });
    }
    for local in (0..=count(facts.references.len())).map(yw_code_model::facts::LocalId) {
        let question = format!("reference {} of file {file}", local.0);
        let reference = |graph: &dyn GraphReader| ReferenceId {
            file: both.id(graph, file),
            local,
        };
        both.ask(&question, |graph| {
            graph.reference(reference(graph)).unwrap().map(referred)
        });
        both.ask(&format!("bindings from {question}"), |graph| {
            let rows = graph.bindings_from(reference(graph)).unwrap();
            let told = |row: Binding| {
                // The ids of files are others in each graph.
                let target = match row.target {
                    BindingTarget::Here(target) => {
                        Ok((both.path(graph, target.file), target.local))
                    }
                    BindingTarget::Outside(target) => Err(target),
                };
                (target, row.source, row.revision)
            };
            rows.into_iter().map(told).collect::<Vec<_>>()
        });
    }
}

/// The questions that take a place, for every byte of a file and one behind it.
fn offsets(both: &Both, path: &RelativePath, length: u32) {
    for offset in 0..=length {
        both.ask(&format!("what stands at {path}:{offset}"), |graph| {
            (
                graph.declaration_at(path, offset).unwrap().map(declared),
                graph.reference_at(path, offset).unwrap().map(referred),
                graph.local_at(path, offset).unwrap(),
            )
        });
    }
}

fn scopes(both: &Both) {
    let directory = |text| Directory::of(path(text));
    for (scope, all) in [
        (GapScope::Everything, 7),
        (GapScope::Listed, 2),
        (GapScope::Directory(Directory::root()), 6),
        (GapScope::Directory(directory("src")), 5),
        (GapScope::Directory(directory("src/a")), 1),
        (GapScope::File(path("src/a.rs")), 1),
        (GapScope::File(path("src/large.rs")), 1),
        (GapScope::File(path("src/absent.rs")), 0),
    ] {
        for most in [2, 9] {
            let gaps = both.ask(&format!("gaps in {scope:?}"), |graph| {
                graph.gaps(scope.clone(), most).unwrap()
            });
            assert_eq!(gaps.len(), all.min(most), "{scope:?}");
        }
    }
}
