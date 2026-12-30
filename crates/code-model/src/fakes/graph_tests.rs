use super::{FactsBuilder, MemoryGraph, leads_to, segments};
use crate::digest::Digest;
use crate::facts::{
    Condition, DeclarationKind, FileFacts, FileModule, ModuleRef, NameGround, ReferenceRole, Target,
};
use crate::names::{BuildId, Language, RelativePath};
use crate::reader::{Binding, BindingSource, BindingTarget, GapScope, GraphReader};
use crate::snapshot::Revision;

fn path(text: &str) -> RelativePath {
    RelativePath::parse(text).unwrap()
}

fn module(names: &[&str]) -> FileModule {
    FileModule::Tree(segments(names))
}

/// A file that declares the modules `children`, each under its condition if it has one.
fn parent(own: &[&str], children: &[(&[&str], Option<&str>)]) -> FileFacts {
    let mut file = FactsBuilder::new(Language::rust(), module(own), "");
    for (child, condition) in children {
        file.child(
            ModuleRef::Tree(segments(child)),
            condition.iter().map(|text| Condition::of(text)).collect(),
        );
    }
    file.build().unwrap()
}

#[test]
fn a_file_stands_under_every_condition_that_the_files_above_it_set() {
    let graph = MemoryGraph::of(vec![
        (
            path("src/lib.rs"),
            parent(
                &["src"],
                &[(&["src", "a"], Some("unix")), (&["src", "c"], None)],
            ),
        ),
        (
            path("src/a.rs"),
            parent(&["src", "a"], &[(&["src", "a", "b"], Some("test"))]),
        ),
        (path("src/a/b.rs"), parent(&["src", "a", "b"], &[])),
        (path("src/c.rs"), parent(&["src", "c"], &[])),
    ])
    .unwrap();
    for (file, conditions) in [
        ("src/a/b.rs", &["test", "unix"][..]),
        ("src/a.rs", &["unix"]),
        ("src/c.rs", &[]),
        ("src/lib.rs", &[]),
    ] {
        let row = graph.file(&path(file)).unwrap().unwrap();
        let told: Vec<&str> = row.file.conditions.iter().map(Condition::as_str).collect();
        assert_eq!(told, conditions, "{file}");
    }
}

#[test]
fn a_page_says_whether_there_is_more_and_the_next_one_goes_on_behind_it() {
    let text = "fn run() { send(); send(); send(); }";
    let mut file = FactsBuilder::new(Language::rust(), module(&["src"]), text);
    file.declare(DeclarationKind::Function, text, "run");
    for call in ["{ send()", "; send()", "; send(); }"] {
        let send = leads_to(ModuleRef::Root(Vec::new()), "send", NameGround::SameFile);
        file.refer(ReferenceRole::Call, call, "send", Target::Path(send));
    }
    let graph = MemoryGraph::of(vec![(path("src/lib.rs"), file.build().unwrap())]).unwrap();
    let first = graph.references_named("send", None, 2).unwrap();
    assert_eq!((first.rows.len(), first.more), (2, true));
    let last = first.rows.last().map(|row| row.id());
    let second = graph.references_named("send", last, 2).unwrap();
    assert_eq!((second.rows.len(), second.more), (1, false));
}

#[test]
fn a_gap_is_told_with_its_file_and_only_in_the_scopes_that_hold_it() {
    let mut file = FactsBuilder::new(
        Language::rust(),
        module(&["src"]),
        "fn a() { m!() } fn b() {}",
    );
    file.declare(DeclarationKind::Function, "fn a() { m!() }", "a");
    file.declare(DeclarationKind::Function, "fn b() {}", "b");
    file.gap(crate::gaps::GapReason::MacroCall, "m!()");
    let graph = MemoryGraph::of(vec![(path("src/lib.rs"), file.build().unwrap())]).unwrap();
    let id = |name| graph.declarations_named(name, 1).unwrap().rows[0].id();
    for (scope, told) in [
        (GapScope::Everything, 1),
        (GapScope::File(path("src/lib.rs")), 1),
        (GapScope::File(path("src/other.rs")), 0),
        (GapScope::Declaration(id("a")), 1),
        (GapScope::Declaration(id("b")), 0),
    ] {
        let gaps = graph.gaps(scope.clone(), 8).unwrap();
        assert_eq!(gaps.len(), told, "{scope:?}");
        assert!(gaps.iter().all(|gap| gap.path == Some(path("src/lib.rs"))));
    }
}

#[test]
fn a_page_of_bindings_holds_every_witness_of_its_last_reference() {
    let text = "fn send() { send(); send() }";
    let mut file = FactsBuilder::new(Language::rust(), module(&["src"]), text);
    file.declare(DeclarationKind::Function, text, "send");
    for call in ["{ send()", "; send()"] {
        file.refer(ReferenceRole::Call, call, "send", Target::Dynamic);
    }
    let graph = MemoryGraph::of(vec![(path("src/lib.rs"), file.build().unwrap())]).unwrap();
    let target = graph.declarations_named("send", 1).unwrap().rows[0].id();
    let calls = graph.references_named("send", None, 2).unwrap().rows;
    let bound = |call: usize, build: &str| Binding {
        reference: calls[call].id(),
        target: BindingTarget::Here(target),
        source: BindingSource::Build {
            build: BuildId::parse(build).unwrap(),
            indexer: "indexer".into(),
            version: "1".into(),
            artifact: Digest::of(build.as_bytes()),
        },
        revision: Revision::zero(),
    };
    let graph = graph.with_bindings(
        vec![bound(1, "linux"), bound(0, "linux"), bound(0, "macos")],
        [],
    );
    let first = graph.bindings_to(target, None, 1).unwrap();
    assert_eq!((first.rows.len(), first.more), (2, true));
    let second = graph.bindings_to(target, Some(calls[0].id()), 1).unwrap();
    assert_eq!((second.rows.len(), second.more), (1, false));
}

#[test]
fn a_file_is_bound_when_a_build_saw_its_facts_and_not_because_a_name_in_it_is() {
    let text = "fn send() { send() }";
    let facts = |module_name: &str| {
        let mut file = FactsBuilder::new(Language::rust(), module(&[module_name]), text);
        file.declare(DeclarationKind::Function, text, "send");
        file.refer(ReferenceRole::Call, "{ send()", "send", Target::Dynamic);
        file.build().unwrap()
    };
    let graph = MemoryGraph::of(vec![
        (path("src/a.rs"), facts("a")),
        (path("src/b.rs"), facts("b")),
        (path("src/c.rs"), facts("c")),
    ])
    .unwrap();
    let target = graph.declarations_named("send", 1).unwrap().rows[0].id();
    let call = graph.references_named("send", None, 1).unwrap().rows[0].id();
    let binding = Binding {
        reference: call,
        target: BindingTarget::Here(target),
        source: BindingSource::Build {
            build: BuildId::parse("linux").unwrap(),
            indexer: "indexer".into(),
            version: "1".into(),
            artifact: Digest::of(b"index"),
        },
        revision: Revision::zero(),
    };
    // The build names a target in the first file, and saw the facts of the two others.
    let covered = [path("src/b.rs"), path("src/c.rs")];
    let coverage = graph.with_bindings(vec![binding], covered).coverage();
    let rust = coverage.unwrap().languages[&Language::rust()];
    assert_eq!((rust.semantic, rust.declared, rust.syntax), (2, 1, 0));
}

#[test]
fn the_importers_of_a_package_are_found_by_how_their_imports_begin() {
    let text = "one two three four five six";
    let import = |file: &mut FactsBuilder, piece, module, name| {
        file.import(piece, None, leads_to(module, name, NameGround::Import));
    };
    let mut file = FactsBuilder::new(Language::rust(), module(&["src"]), text);
    // The order of the places is not that in which the imports were gathered.
    import(
        &mut file,
        "two",
        ModuleRef::Named(segments(&["mail", "queue"])),
        "push",
    );
    import(
        &mut file,
        "one",
        ModuleRef::Absolute(segments(&["mail"])),
        "send",
    );
    import(&mut file, "three", ModuleRef::Absolute(Vec::new()), "mail");
    import(
        &mut file,
        "four",
        ModuleRef::Tree(segments(&["mail"])),
        "send",
    );
    import(
        &mut file,
        "five",
        ModuleRef::Package {
            name: "mail".into(),
            path: segments(&["queue"]),
        },
        "push",
    );
    import(
        &mut file,
        "six",
        ModuleRef::Root(segments(&["chat", "mail"])),
        "mail",
    );
    let graph = MemoryGraph::of(vec![(path("src/lib.rs"), file.build().unwrap())]).unwrap();
    let columns = |first, most| {
        let page = graph.imports_from(first, most).unwrap();
        let columns: Vec<u32> = page
            .rows
            .iter()
            .map(|row| row.import.site.place.column)
            .collect();
        (columns, page.more)
    };
    assert_eq!(columns("mail", 8), (vec![1, 5, 9, 20], false));
    assert_eq!(columns("mail", 3), (vec![1, 5, 9], true));
    assert_eq!(columns("chat", 8), (vec![25], false));
    assert_eq!(columns("queue", 8), (vec![], false));
}
