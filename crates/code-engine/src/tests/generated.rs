//! What holds for every graph: an evaluation ends, and an answer that was kept is a true one for as
//! long as nothing changed that it rests on.

use std::cell::Cell;
use std::collections::BTreeSet;

use yw_code_model::answer::Address;
use yw_code_model::evidence::{Confidence, Evidence, StepKind};
use yw_code_model::facts::{
    Declaration, DeclarationKind, FileFacts, ModuleRef, NameGround, NamePath, ReferenceRole,
    SupertypeRole, Target,
};
use yw_code_model::fakes::{FactsBuilder, leads_to};
use yw_code_model::names::Language;
use yw_code_model::reader::{
    GraphReader, ModuleDigest, ReferenceId, Resolution, ResolvedTarget, SymbolAddressDigest, Used,
};
use yw_code_model::terms::{Call, Callee, Origin, Term, TermKind};

use super::renumbered::Renumbered;
use super::support::{
    Ends, Graph, Repository, caller, candidate, imported, namespace, one_of, path, stands_under,
    tree, under,
};
use crate::{Engine, EngineError};

/// Numbers that are the same in every run.
pub struct Numbers(u64);

impl Numbers {
    pub fn below(&mut self, end: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % end
    }

    pub fn one_in(&mut self, many: u64) -> bool {
        self.below(many) == 0
    }

    pub fn of<'a, T>(&mut self, all: &'a [T]) -> &'a T {
        let place = self.below(u64::try_from(all.len()).unwrap());
        &all[usize::try_from(place).unwrap()]
    }
}

pub const FILES: [&str; 8] = ["a", "b", "c", "d", "e", "f", "g", "h"];
pub const MEMBERS: [&str; 4] = ["open", "send", "size", "find"];

/// The names that a file declares most of the time, so that a change of one file leaves others
/// alone.
pub fn names_of(own: &str) -> [String; 3] {
    ["Ash", "Bay", "Cod"].map(|name| format!("{name}_{own}"))
}

/// A module and a name that is likely to be there.
fn place(numbers: &mut Numbers) -> (ModuleRef, String) {
    let own = *numbers.of(&FILES);
    let name = numbers.of(&names_of(own)).clone();
    let at = match numbers.below(12) {
        0 => "gone".to_owned(),
        1 => format!("{own}::inner"),
        2 => (*numbers.of(&FILES)).to_owned(),
        _ => own.to_owned(),
    };
    (tree(&format!("src::{at}")), name)
}

fn name_path(numbers: &mut Numbers) -> NamePath {
    use NameGround::{Ambient, Glob, Import, SameModule};
    let many = 1 + numbers.below(2);
    let candidates = (0..many)
        .map(|_| {
            let ground = *numbers.of(&[Import, SameModule, SameModule, Glob, Ambient]);
            let rank = u8::try_from(numbers.below(3)).unwrap();
            let (module, name) = place(numbers);
            let mut one = candidate(module, &name, ground, rank);
            if numbers.one_in(9) {
                one.conditions = under(&["unix"]);
            }
            one
        })
        .collect();
    one_of(candidates)
}

/// The types that a call writes, which most calls do not.
fn given(numbers: &mut Numbers, depth: u32) -> Vec<Term> {
    let many = if numbers.one_in(3) { 1 } else { 0 };
    (0..many).map(|_| term(numbers, depth + 1)).collect()
}

fn term(numbers: &mut Numbers, depth: u32) -> Term {
    let part = |numbers: &mut Numbers| Box::new(term(numbers, depth + 1));
    let kind = match numbers.below(if depth > 3 { 4 } else { 14 }) {
        0 => TermKind::ValueOf(name_path(numbers)),
        1 => TermKind::Named {
            path: name_path(numbers),
            arguments: Vec::new(),
        },
        2 => TermKind::Null,
        3 => TermKind::This,
        4 => TermKind::Parent,
        5 => TermKind::Class(part(numbers)),
        6 => TermKind::ResultOf(Call {
            callee: Callee::Path(name_path(numbers)),
            arguments: given(numbers, depth),
        }),
        7 | 8 => TermKind::ResultOf(Call {
            callee: Callee::Member {
                receiver: part(numbers),
                name: (*numbers.of(&MEMBERS)).to_owned(),
            },
            arguments: given(numbers, depth),
        }),
        9 => TermKind::Member {
            receiver: part(numbers),
            name: (*numbers.of(&MEMBERS)).to_owned(),
        },
        10 => TermKind::Union((0..numbers.below(4)).map(|_| *part(numbers)).collect()),
        11 => TermKind::Without {
            term: part(numbers),
            removed: part(numbers),
        },
        12 => TermKind::Only {
            term: part(numbers),
            kept: part(numbers),
        },
        _ => TermKind::Parameter {
            name: "T".to_owned(),
            bounds: (0..numbers.below(3)).map(|_| name_path(numbers)).collect(),
        },
    };
    let origin = *numbers.of(&[Origin::Declared, Origin::Declared, Origin::Inferred]);
    Term::new(kind, None, origin)
}

/// The text that every file has. Its pieces are found by their numbers.
pub fn text() -> String {
    let types: String = (0..3)
        .map(|n| format!("type{n} {{ first{n} second{n} }} "))
        .collect();
    let calls: String = (0..4).map(|n| format!("call{n} ")).collect();
    format!("{types}make0 make1 take0 take1 ask {{ {calls}}}")
}

fn rename(declaration: &mut Declaration, name: &str) {
    name.clone_into(&mut declaration.name);
}

pub fn facts(numbers: &mut Numbers, language: &Language, own: &str) -> FileFacts {
    use DeclarationKind::{Alias, Field, Function, Implementation, Interface, Method, Trait, Type};
    let text = text();
    let own_names = names_of(own);
    let mut file = FactsBuilder::new(
        language.clone(),
        yw_code_model::facts::FileModule::Tree(vec!["src".to_owned(), own.to_owned()]),
        &text,
    );
    for n in 0..3 {
        let piece = format!("type{n} {{ first{n} second{n} }}");
        let kind = *numbers.of(&[Type, Type, Interface, Trait, Alias, Implementation]);
        let declaration = file.declare(kind, &piece, &format!("type{n}"));
        rename(declaration, numbers.of(&own_names));
        declaration.result = term(numbers, 2);
        declaration.generics = vec!["T".to_owned()];
        declaration.rebound = numbers.one_in(6);
        if kind == Implementation {
            declaration.target = Some(name_path(numbers));
            declaration.contract = (!numbers.one_in(3)).then(|| name_path(numbers));
        } else {
            for _ in 0..numbers.below(3) {
                let role = *numbers.of(&[
                    SupertypeRole::Extends,
                    SupertypeRole::Implements,
                    SupertypeRole::Mixes,
                ]);
                stands_under(declaration, role, name_path(numbers));
            }
        }
        if numbers.one_in(8) {
            declaration.conditions = under(&["unix"]);
        }
        if numbers.one_in(6) {
            declaration.module = vec!["inner".to_owned()];
        }
        for order in ["first", "second"] {
            let kind = *numbers.of(&[Method, Method, Field]);
            let member = file.declare(kind, &format!("{order}{n}"), &format!("{order}{n}"));
            rename(member, numbers.of(&MEMBERS));
            member.result = term(numbers, 0);
            member.rebound = numbers.one_in(6);
            member.on_type = *language == Language::typescript() && numbers.one_in(3);
        }
    }
    for piece in ["make0", "make1"] {
        let function = file.declare(Function, piece, piece);
        rename(function, numbers.of(&own_names));
        function.result = term(numbers, 0);
        function.generics = vec!["T".to_owned()];
        function.rebound = numbers.one_in(6);
    }
    for piece in ["take0", "take1"] {
        let name = numbers.of(&own_names);
        let everything = numbers.one_in(3);
        let path = if everything {
            imported(place(numbers).0, "*")
        } else {
            name_path(numbers)
        };
        let import = file.import(piece, (!everything).then_some(name.as_str()), path);
        import.everything = everything;
        import.exported = !numbers.one_in(3);
    }
    if numbers.one_in(2) {
        let child = format!("src::{}", numbers.of(&FILES));
        file.child(tree(&child), under(&["windows"]));
    }
    let start = text.find("ask").unwrap();
    file.declare(Function, text.split_at(start).1, "ask");
    for n in 0..4 {
        let role = *numbers.of(&[
            ReferenceRole::Call,
            ReferenceRole::Field,
            ReferenceRole::Value,
            ReferenceRole::Type,
        ]);
        let target = if numbers.one_in(3) {
            Target::Path(name_path(numbers))
        } else {
            Target::Member {
                receiver: term(numbers, 0),
                name: (*numbers.of(&MEMBERS)).to_owned(),
            }
        };
        file.refer(role, &format!("call{n}"), &format!("call{n}"), target);
    }
    if numbers.one_in(4) {
        let make = Target::Path(name_path(numbers));
        let piece = *numbers.of(&["make0", "take0", "type0 {"]);
        file.refer(ReferenceRole::Macro, piece, piece, make);
    }
    file.build().unwrap()
}

/// Some files of one language, others for every seed.
pub fn program(seed: u64) -> (Numbers, Vec<(&'static str, FileFacts)>) {
    let mut numbers = Numbers(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let language = match seed % 3 {
        0 => Language::python(),
        1 => Language::typescript(),
        _ => Language::rust(),
    };
    let files = FILES.iter();
    let files = files.map(|own| (*own, facts(&mut numbers, &language, own)));
    let files = files.collect();
    (numbers, files)
}

fn at(own: &str, facts: &FileFacts) -> String {
    format!("src/{own}.{}", facts.language.as_str())
}

fn graph(files: &[(&str, FileFacts)]) -> Graph {
    files
        .iter()
        .fold(Repository::default(), |all, (own, facts)| {
            all.facts(&at(own, facts), &text(), facts.clone())
        })
        .graph()
}

fn references(graph: &Graph) -> Vec<ReferenceId> {
    references_of(&graph.reader)
}

fn references_of(reader: &impl GraphReader) -> Vec<ReferenceId> {
    let files = reader.files(None, 100).unwrap().rows;
    files
        .iter()
        .flat_map(|row| {
            let facts = reader.facts(row.file.id).unwrap().unwrap();
            facts
                .references
                .iter()
                .map(|reference| ReferenceId {
                    file: row.file.id,
                    local: reference.id,
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn names_in(path: &NamePath) -> impl Iterator<Item = String> {
    path.candidates
        .iter()
        .map(|candidate| candidate.name.clone())
        .chain([path.written.clone()])
}

/// Everything that a file is asked for by, as it was or as it is.
fn touched_by(at: &str, facts: &FileFacts) -> BTreeSet<Used> {
    let mut touched = BTreeSet::from([
        Used::File(path(at)),
        Used::Module(ModuleDigest::of(&facts.module)),
    ]);
    for declaration in &facts.declarations {
        touched.insert(Used::Name(declaration.name.clone()));
        let above = declaration.supertypes.iter().map(|above| &above.path);
        for name in above.chain(&declaration.contract).flat_map(names_in) {
            touched.insert(Used::Name(name.clone()));
            touched.insert(Used::Subtypes(name));
        }
        let implemented = declaration.target.iter().chain(&declaration.contract);
        touched.extend(implemented.flat_map(names_in).map(Used::Name));
        let qualified = facts.qualified(declaration.id).unwrap();
        let address = SymbolAddressDigest::of(&path(at), &qualified);
        touched.insert(Used::Members(address));
    }
    for import in &facts.imports {
        touched.extend(names_in(&import.path).map(Used::Name));
        touched.extend(import.name.clone().map(Used::Name));
    }
    touched
}

/// The modules of files whose conditions the change of another file has changed.
fn conditions_changed(before: &Graph, after: &Graph) -> BTreeSet<Used> {
    let rows = |graph: &Graph| graph.reader.files(None, 100).unwrap().rows;
    rows(before)
        .iter()
        .zip(rows(after))
        .filter(|(one, other)| one.file.conditions != other.file.conditions)
        .map(|(one, _)| Used::Module(ModuleDigest::of(&one.file.module)))
        .collect()
}

#[test]
fn a_target_is_proven_or_something_says_why_it_is_not() {
    let (mut proven, mut possible) = (0, 0);
    for seed in 1..=500_u64 {
        let (_, files) = program(seed);
        let graph = graph(&files);
        for id in references(&graph) {
            let told = graph.engine().target_of(id).unwrap();
            let is_proven = |target: &ResolvedTarget| target.confidence == Confidence::Proven;
            let all_proven = told.targets.iter().all(is_proven);
            if told.targets.is_empty() {
                continue;
            }
            assert_eq!(all_proven, told.gaps.is_empty(), "seed {seed}: {told:?}");
            assert!(
                !all_proven || told.targets.len() == 1,
                "seed {seed}: {told:?}"
            );
            proven += usize::from(all_proven);
            possible += usize::from(!all_proven);
        }
    }
    assert!(proven > 500 && possible > 500, "{proven} {possible}");
}

#[test]
fn nothing_that_rests_on_a_name_that_may_be_bound_anew_is_proven() {
    let mut met = 0;
    for seed in 1..=500_u64 {
        let (_, files) = program(seed);
        let graph = graph(&files);
        // Two declarations of one file never begin at one place.
        let anew: BTreeSet<_> = files
            .iter()
            .flat_map(|(own, facts)| {
                let rebound = facts.declarations.iter().filter(|one| one.rebound);
                rebound.map(move |one| (path(&at(own, facts)), one.site))
            })
            .collect();
        let is_anew = |address: &Address| anew.contains(&(address.path.clone(), address.site));
        for id in references(&graph) {
            let row = graph.reader.reference(id).unwrap().unwrap();
            let is_call = row.reference.role == ReferenceRole::Call;
            for target in graph.engine().target_of(id).unwrap().targets {
                let called = graph.reader.declaration(target.symbol).unwrap().unwrap();
                let mut rests_on_it = is_call && called.declaration.rebound;
                for evidence in &target.evidence {
                    let Evidence::Declared { steps } = evidence else {
                        continue;
                    };
                    rests_on_it |= steps.iter().any(|step| {
                        matches!(step.what, StepKind::Result | StepKind::Supertype)
                            && step.address.as_ref().is_some_and(is_anew)
                    });
                }
                if rests_on_it {
                    met += 1;
                    assert_eq!(target.confidence, Confidence::Possible, "seed {seed}");
                }
            }
        }
    }
    assert!(met > 200, "{met}");
}

#[test]
fn a_kept_answer_holds_until_something_changes_that_it_rests_on() {
    let mut kept_and_true = 0;
    for seed in 1..=500_u64 {
        let (mut numbers, mut files) = program(seed);
        let before = graph(&files);
        let answer = |graph: &Graph, id| graph.engine().target_of(id).unwrap();
        let first: Vec<Resolution> = references(&before)
            .into_iter()
            .map(|id| answer(&before, id))
            .collect();
        for one in &first {
            assert_eq!(&answer(&before, one.reference), one, "seed {seed}");
        }

        let changed = usize::try_from(numbers.below(8)).unwrap();
        let (own, old) = files[changed].clone();
        let new = facts(&mut numbers, &old.language, own);
        let at = at(own, &new);
        let mut touched = touched_by(&at, &old);
        touched.extend(touched_by(&at, &new));
        files[changed].1 = new;
        let after = graph(&files);
        touched.extend(conditions_changed(&before, &after));
        for one in first.iter().filter(|one| one.used.is_disjoint(&touched)) {
            assert_eq!(&answer(&after, one.reference), one, "seed {seed}");
            kept_and_true += usize::from(!one.targets.is_empty());
        }
    }
    // Were everything touched by every change, or nothing ever found, nothing would be shown.
    assert!(kept_and_true > 500, "{kept_and_true}");
}

/// What one question read is there for the next one. That must not be seen in an answer, in what the
/// answer rests on, or in how often the question looks whether it has to end.
#[test]
fn a_question_says_the_same_whatever_was_asked_before_it() {
    let mut told = 0;
    for seed in 1..=300_u64 {
        let (_, files) = program(seed);
        // It keeps no answers, so that each question is asked.
        let reader = Renumbered(graph(&files).reader);
        let time = Ends(Cell::new(u32::MAX));
        let asked = |engine: &Engine<'_, Renumbered>, id| {
            let before = time.0.get();
            let answer = engine.target_of(id).unwrap();
            (answer, before - time.0.get())
        };
        let one_for_all = Engine::new(&reader, &time);
        for id in references_of(&reader) {
            let alone = asked(&Engine::new(&reader, &time), id);
            assert_eq!(asked(&one_for_all, id), alone, "seed {seed}");
            told += usize::from(!alone.0.targets.is_empty());
        }
    }
    assert!(told > 500, "{told}");
}

#[test]
fn a_question_rests_on_the_names_the_modules_and_the_members_it_did_not_find() {
    let text = "function ask() { send(); x.open(); }";
    let store = "class Store {}";
    let graph = Repository::default()
        .file("store.php", "Acme", store, |file| {
            file.declare(DeclarationKind::Type, store, "Store");
        })
        .file("ask.php", "Acme", text, |file| {
            let far = leads_to(namespace("Far"), "send", NameGround::Import);
            caller(file, text, "ask", "send", Target::Path(far));
            let store = leads_to(namespace("Acme"), "Store", NameGround::SameModule);
            let receiver = super::support::named(store);
            let open = super::support::member(receiver, "open");
            file.refer(ReferenceRole::Call, "x.open", "open", open);
        })
        .graph();
    let far = yw_code_model::facts::FileModule::Named(vec!["Far".to_owned()]);
    let send = graph.resolution("ask.php", "send()", "send").used;
    for used in [
        Used::Name("send".to_owned()),
        Used::Module(ModuleDigest::of(&far)),
        Used::File(path("ask.php")),
        Used::Packages,
        Used::Bindings(path("ask.php")),
    ] {
        assert!(send.contains(&used), "{used:?}");
    }
    let open = graph.resolution("ask.php", "x.open", "open").used;
    let members = SymbolAddressDigest::of(&path("store.php"), "Store");
    // An implementation that would give the type its member is looked for by the type's name.
    for used in [Used::Name("Store".to_owned()), Used::Members(members)] {
        assert!(open.contains(&used), "{used:?}");
    }
}

#[test]
fn an_evaluation_that_the_budget_stopped_is_not_kept() {
    let (_, files) = program(77);
    let graph = graph(&files);
    let mut stopped = 0;
    for id in references(&graph) {
        let budget = Ends(Cell::new(1));
        let hasty = Engine::new(&graph.reader, &budget).target_of(id);
        if let Err(EngineError::Stopped(_)) = hasty {
            stopped += 1;
            assert_eq!(graph.reader.resolved(id).unwrap(), None);
        }
    }
    assert!(stopped > 0);
}
