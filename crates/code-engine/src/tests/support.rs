//! Small repositories, the words in which their answers are compared, and budgets.

use std::cell::Cell;
use std::collections::BTreeMap;

use yw_code_model::digest::Digest;
use yw_code_model::evidence::{Confidence, Evidence, Step};
use yw_code_model::facts::{
    Candidate, Condition, Declaration, DeclarationKind, FileFacts, FileModule, ModuleRef,
    NameGround, NamePath, ReferenceRole, Supertype, SupertypeRole, Target,
};
use yw_code_model::fakes::{FactsBuilder, MemoryGraph, leads_to, segments};
use yw_code_model::gaps::{GapReason, StopReason};
use yw_code_model::names::{BuildId, Directory, Ecosystem, Language, RelativePath};
use yw_code_model::packages::{Dependency, Package, Reach, SourceRoot};
use yw_code_model::reader::{
    Binding, BindingSource, BindingTarget, Budget, DeclarationRow, GraphReader, OutsideTarget,
    ReferenceId, Resolution, SymbolId,
};
use yw_code_model::snapshot::Revision;
use yw_code_model::terms::{Call, Callee, Origin, Term, TermKind};

use crate::Engine;

/// A budget that never ends.
pub struct Endless;

impl Budget for Endless {
    fn stop(&self) -> Option<StopReason> {
        None
    }
}

/// A budget that ends after it was asked so many times.
pub struct Ends(pub Cell<u32>);

impl Budget for Ends {
    fn stop(&self) -> Option<StopReason> {
        let left = self.0.get();
        self.0.set(left.saturating_sub(1));
        (left == 0).then_some(StopReason::Time)
    }
}

pub fn path(text: &str) -> RelativePath {
    RelativePath::parse(text).unwrap()
}

pub fn directory(text: &str) -> Directory {
    Directory::try_from(text.to_owned()).unwrap()
}

/// `a::b` as segments; nothing for the empty text.
pub fn parts(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    segments(&text.split("::").collect::<Vec<_>>())
}

pub fn tree(text: &str) -> ModuleRef {
    ModuleRef::Tree(parts(text))
}

pub fn root(text: &str) -> ModuleRef {
    ModuleRef::Root(parts(text))
}

pub fn absolute(text: &str) -> ModuleRef {
    ModuleRef::Absolute(parts(text))
}

pub fn namespace(text: &str) -> ModuleRef {
    ModuleRef::Named(parts(text))
}

pub fn package_module(name: &str, inside: &str) -> ModuleRef {
    ModuleRef::Package {
        name: name.to_owned(),
        path: parts(inside),
    }
}

pub fn imported(module: ModuleRef, name: &str) -> NamePath {
    leads_to(module, name, NameGround::Import)
}

pub fn candidate(module: ModuleRef, name: &str, ground: NameGround, rank: u8) -> Candidate {
    Candidate {
        module,
        name: name.to_owned(),
        ground,
        rank,
        conditions: Vec::new(),
    }
}

pub fn one_of(candidates: Vec<Candidate>) -> NamePath {
    NamePath {
        written: candidates[0].name.clone(),
        candidates,
    }
}

pub fn under(conditions: &[&str]) -> Vec<Condition> {
    conditions.iter().map(|text| Condition::of(text)).collect()
}

pub fn declared(kind: TermKind) -> Term {
    Term::new(kind, None, Origin::Declared)
}

pub fn with_origin(origin: Origin, kind: TermKind) -> Term {
    Term::new(kind, None, origin)
}

pub fn named(path: NamePath) -> Term {
    declared(TermKind::Named {
        path,
        arguments: Vec::new(),
    })
}

pub fn result_of(path: NamePath) -> Term {
    declared(TermKind::ResultOf(Call::of(Callee::Path(path))))
}

pub fn calling(receiver: Term, name: &str) -> Term {
    declared(TermKind::ResultOf(Call::of(Callee::Member {
        receiver: Box::new(receiver),
        name: name.to_owned(),
    })))
}

/// The same call with the types that it writes itself.
pub fn giving(call: Term, arguments: Vec<Term>) -> Term {
    let TermKind::ResultOf(Call { callee, .. }) = call.kind else {
        panic!("only a call gives types");
    };
    declared(TermKind::ResultOf(Call { callee, arguments }))
}

pub fn union(variants: Vec<Term>) -> Term {
    declared(TermKind::Union(variants))
}

pub fn null() -> Term {
    declared(TermKind::Null)
}

pub fn member(receiver: Term, name: &str) -> Target {
    Target::Member {
        receiver,
        name: name.to_owned(),
    }
}

/// Makes a declaration stand under a type that its own text names.
pub fn stands_under(declaration: &mut Declaration, role: SupertypeRole, path: NamePath) {
    let site = declaration.site;
    declaration.supertypes.push(Supertype { role, path, site });
}

/// A function that calls `name` once in its body, which is all of the text.
pub fn caller(file: &mut FactsBuilder, piece: &str, own: &str, called: &str, target: Target) {
    file.declare(DeclarationKind::Function, piece, own);
    file.refer(ReferenceRole::Call, piece, called, target);
}

pub fn a_package(name: &str, ecosystem: Ecosystem, at: &str) -> Package {
    let manifest = if at.is_empty() {
        "manifest".to_owned()
    } else {
        format!("{at}/manifest")
    };
    Package {
        name: name.to_owned(),
        version: None,
        ecosystem,
        directory: directory(at),
        manifest: path(&manifest),
        roots: Vec::new(),
        dependencies: Vec::new(),
        features: BTreeMap::new(),
    }
}

pub fn a_root(at: &str, prefix: &str) -> SourceRoot {
    SourceRoot {
        directory: directory(at),
        prefix: parts(prefix),
        each_file_alone: false,
        test: false,
        reach: Reach::default(),
    }
}

pub fn a_dependency(name: &str, imported_as: &[&str]) -> Dependency {
    Dependency {
        name: name.to_owned(),
        imported_as: imported_as.iter().map(|own| parts(own)).collect(),
        requirement: None,
        locked: Vec::new(),
        local: None,
        development: false,
        site: None,
        manifest: path("manifest"),
    }
}

/// The files of a repository before a graph is made of them.
#[derive(Default)]
pub struct Repository {
    files: Vec<(RelativePath, FileFacts)>,
    texts: BTreeMap<String, String>,
    packages: Vec<Package>,
}

impl Repository {
    /// Adds a file. Its language follows from its extension; a PHP file is a namespace, every other
    /// one the module of its path.
    pub fn file(
        self,
        at: &str,
        module: &str,
        text: &str,
        state: impl FnOnce(&mut FactsBuilder),
    ) -> Self {
        let (language, tree) = match at.rsplit_once('.').unwrap().1 {
            "rs" => (Language::rust(), true),
            "php" => (Language::php(), false),
            "ts" => (Language::typescript(), true),
            "js" => (Language::javascript(), true),
            "py" => (Language::python(), true),
            "yaml" => (Language::text(), true),
            other => panic!("no language for {other}"),
        };
        let module = if tree {
            FileModule::Tree(parts(module))
        } else {
            FileModule::Named(parts(module))
        };
        let mut file = FactsBuilder::new(language, module, text);
        state(&mut file);
        self.facts(at, text, file.build().unwrap())
    }

    pub fn facts(mut self, at: &str, text: &str, facts: FileFacts) -> Self {
        self.files.push((path(at), facts));
        self.texts.insert(at.to_owned(), text.to_owned());
        self
    }

    pub fn package(mut self, package: Package) -> Self {
        self.packages.push(package);
        self
    }

    pub fn graph(self) -> Graph {
        Graph {
            reader: MemoryGraph::of(self.files)
                .unwrap()
                .with_packages(self.packages),
            texts: self.texts,
        }
    }
}

/// A graph with the texts it was made of.
pub struct Graph {
    pub reader: MemoryGraph,
    texts: BTreeMap<String, String>,
}

/// What was told of a name: the targets with their confidence, and the reasons of the gaps.
pub type Told = (Vec<String>, Vec<GapReason>);

pub fn told(targets: &[&str], gaps: &[GapReason]) -> Told {
    (
        targets.iter().map(|target| (*target).to_owned()).collect(),
        gaps.to_vec(),
    )
}

impl Graph {
    pub fn bound(mut self, bindings: Vec<Binding>) -> Self {
        self.reader = self.reader.with_bindings(bindings, []);
        self
    }

    pub fn engine(&self) -> Engine<'_, MemoryGraph> {
        Engine::new(&self.reader, &Endless)
    }

    /// The offset of a name in a piece of a file's text.
    pub fn offset(&self, at: &str, piece: &str, name: &str) -> u32 {
        let start = self.texts[at].find(piece).unwrap() + piece.find(name).unwrap();
        u32::try_from(start).unwrap()
    }

    pub fn reference(&self, at: &str, piece: &str, name: &str) -> ReferenceId {
        self.reader
            .reference_at(&path(at), self.offset(at, piece, name))
            .unwrap()
            .unwrap()
            .id()
    }

    /// The declaration that an answer calls so.
    pub fn symbol(&self, label: &str) -> SymbolId {
        let (at, _) = label.split_once('#').unwrap();
        let file = self.reader.file(&path(at)).unwrap().unwrap().file.id;
        let facts = self.reader.facts(file).unwrap().unwrap();
        facts
            .declarations
            .iter()
            .map(|declaration| SymbolId {
                file,
                local: declaration.id,
            })
            .find(|id| self.label(*id) == label)
            .unwrap()
    }

    pub fn label(&self, id: SymbolId) -> String {
        label_of(&self.reader.declaration(id).unwrap().unwrap())
    }

    pub fn resolution(&self, at: &str, piece: &str, name: &str) -> Resolution {
        self.engine()
            .target_of(self.reference(at, piece, name))
            .unwrap()
    }

    /// Where a name leads, in words.
    pub fn told(&self, at: &str, piece: &str, name: &str) -> Told {
        self.words(&self.resolution(at, piece, name))
    }

    pub fn words(&self, resolution: &Resolution) -> Told {
        let mut targets: Vec<String> = resolution
            .targets
            .iter()
            .map(|target| format!("{} {}", word(target.confidence), self.label(target.symbol)))
            .collect();
        targets.sort();
        let mut gaps: Vec<GapReason> = resolution.gaps.iter().map(|gap| gap.reason).collect();
        gaps.sort();
        gaps.dedup();
        (targets, gaps)
    }
}

pub fn word(confidence: Confidence) -> &'static str {
    confidence.words()
}

/// A declaration as `path#qualified`, with `()` behind a function.
pub fn label_of(row: &DeclarationRow) -> String {
    let call = match row.declaration.kind {
        DeclarationKind::Function | DeclarationKind::Method => "()",
        _ => "",
    };
    format!("{}#{}{call}", row.file.path, row.qualified)
}

/// The word of a build. Builds of one index give the same text for it.
pub fn build(name: &str, index: &str, reference: ReferenceId, target: SymbolId) -> Binding {
    word_of(name, index, reference, BindingTarget::Here(target))
}

/// The word of a build that a name leads into another package.
pub fn build_outside(
    name: &str,
    index: &str,
    reference: ReferenceId,
    target: OutsideTarget,
) -> Binding {
    word_of(name, index, reference, BindingTarget::Outside(target))
}

/// `send` of a package that is not here, as a build names it.
pub fn far_send(package: &str, version: &str) -> OutsideTarget {
    OutsideTarget {
        ecosystem: Ecosystem::cargo(),
        package: package.to_owned(),
        module: None,
        name: "send".to_owned(),
        versions: vec![version.to_owned()],
    }
}

fn word_of(
    name: &str,
    index: &str,
    reference: ReferenceId,
    target: BindingTarget<SymbolId>,
) -> Binding {
    Binding {
        reference,
        target,
        source: BindingSource::Build {
            build: BuildId::parse(name).unwrap(),
            indexer: "indexer".to_owned(),
            version: "1".to_owned(),
            artifact: Digest::of(index.as_bytes()),
        },
        revision: Revision::parse(&"a".repeat(40)).unwrap(),
    }
}

/// The steps of the only target.
pub fn steps_of(resolution: &Resolution) -> Vec<Step> {
    let [target] = resolution.targets.as_slice() else {
        panic!("one target and not {:?}", resolution.targets);
    };
    let [Evidence::Declared { steps }] = target.evidence.as_slice() else {
        panic!("one chain and not {:?}", target.evidence);
    };
    steps.clone()
}
