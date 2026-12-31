//! Which of the fields and the methods of one name is meant, where they share one space of names.

use yw_code_model::evidence::Confidence;
use yw_code_model::facts::{
    DeclarationKind, NameGround, NamePath, ReferenceRole, SupertypeRole, Target,
};
use yw_code_model::fakes::{FactsBuilder, leads_to};
use yw_code_model::gaps::GapReason;
use yw_code_model::terms::{Origin, Term, TermKind};

use super::programs::{explored, links, wide};
use super::support::{
    Graph, Repository, Told, calling, declared, member, named, stands_under, told, tree,
    with_origin,
};
use crate::shadows::Side;

/// Where a field is declared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Body,
    Constructor,
    /// Another method, that may run or not.
    Later,
}

/// What a type declares of `go`.
#[derive(Debug, Clone, Copy)]
enum Go {
    Nothing,
    Method,
    /// A method in whose place its file puts something else.
    Replaced,
    /// A method that only the type itself has.
    TypeMethod,
    /// A field that only the type itself has.
    TypeField,
    /// A method that its values have, and a field that only the type itself has.
    Apart,
    /// A field that holds nothing known.
    Field(Place),
    /// A field that a constructor gives only sometimes.
    Sometimes,
    /// A field that holds the function `other`.
    Other(Place),
}

/// A type `Own` that extends `Base`.
#[derive(Debug, Clone, Copy)]
struct Types {
    language: &'static str,
    own: Go,
    base: Go,
}

/// A place that takes `go`.
#[derive(Debug, Clone, Copy)]
enum Asked {
    /// `own.go()`
    Object,
    /// `Own.go()`
    Class,
    /// `Own::go()`, where the class is what the path leads through.
    Path,
    /// `held.go()`, where `const held = Own`.
    Held,
    /// `handed.go()`, where the type of the parameter is `typeof held`.
    Handed,
    /// `own.go`, taken as a field.
    Read,
    /// `own.go`, taken as whatever it is.
    Value,
    /// `own.go().stop()`
    Behind,
}

fn classes(language: &'static str, own: Go, base: Go) -> Types {
    Types {
        language,
        own,
        base,
    }
}

impl Types {
    fn asked(self, asked: Asked) -> Told {
        self.asked_of("Own", asked)
    }

    /// `Base` extends nothing.
    fn of_base(self, asked: Asked) -> Told {
        self.asked_of("Base", asked)
    }

    fn asked_of(self, of: &str, asked: Asked) -> Told {
        let path = |name: &str| -> NamePath {
            // A PHP file is a namespace here, and every other one the module of its path.
            let module = if self.language == "php" {
                super::support::namespace("lib")
            } else {
                tree("lib")
            };
            leads_to(module, name, NameGround::SameFile)
        };
        let text = "\
fn other() { }
class Halt { fn stop() { } }
class Base { fn make() { base_early } fn start() { base_late } base_go base_body }
class Own { fn make() { own_early } fn start() { own_late } own_go own_body }
const held
const handed
use { ask }
";
        let at = format!("lib.{}", self.language);
        let halt = || named(path("Halt"));
        let declare = |file: &mut FactsBuilder, name: &str, go: Go| {
            let line = text
                .lines()
                .find(|line| line.starts_with(&format!("class {name}")))
                .unwrap();
            let word = name.to_lowercase();
            let class = file.declare(DeclarationKind::Type, line, name);
            let id = class.id;
            if name == "Own" {
                stands_under(class, SupertypeRole::Extends, path("Base"));
            }
            let constructor = match self.language {
                "py" => "__init__",
                "php" => "__construct",
                "rs" => "new",
                _ => "constructor",
            };
            let early = format!("fn make() {{ {word}_early }}");
            constructor.clone_into(&mut file.declare(DeclarationKind::Method, &early, "make").name);
            let late = format!("fn start() {{ {word}_late }}");
            file.declare(DeclarationKind::Method, &late, "start");
            let (is_method, field) = match go {
                Go::Nothing => (false, None),
                Go::Method | Go::Replaced | Go::TypeMethod => (true, None),
                Go::TypeField => (false, Some((Place::Body, None))),
                Go::Apart => (true, Some((Place::Body, None))),
                Go::Field(place) => (false, Some((place, None))),
                Go::Sometimes => (false, Some((Place::Constructor, None))),
                Go::Other(place) => (false, Some((place, Some("other")))),
            };
            if is_method {
                let piece = format!("{word}_go");
                let method = file.declare(DeclarationKind::Method, &piece, &piece);
                "go".clone_into(&mut method.name);
                method.result = halt();
                method.on_type = matches!(go, Go::TypeMethod);
                method.rebound = matches!(go, Go::Replaced);
            }
            if let Some((place, value)) = field {
                let piece = match place {
                    Place::Body => format!("{word}_body"),
                    Place::Constructor => format!("{word}_early"),
                    Place::Later => format!("{word}_late"),
                };
                let field = file.declare(DeclarationKind::Field, &piece, &piece);
                field.container = Some(id);
                field.on_type = matches!(go, Go::TypeField | Go::Apart);
                field.rebound = matches!(go, Go::Sometimes);
                "go".clone_into(&mut field.name);
                if let Some(value) = value {
                    field.result = with_origin(Origin::Inferred, TermKind::ValueOf(path(value)));
                }
            }
        };
        let graph = Repository::default()
            .file(&at, "lib", text, |file| {
                let other = file.declare(DeclarationKind::Function, "fn other() { }", "other");
                other.result = halt();
                file.declare(
                    DeclarationKind::Type,
                    "class Halt { fn stop() { } }",
                    "Halt",
                );
                file.declare(DeclarationKind::Method, "fn stop() { }", "stop");
                declare(file, "Base", self.base);
                declare(file, "Own", self.own);
                let held = file.declare(DeclarationKind::Constant, "const held", "held");
                held.result = declared(TermKind::ValueOf(path(of)));
                let handed = file.declare(DeclarationKind::Constant, "const handed", "handed");
                handed.result = declared(TermKind::ValueOf(path("held")));
                let object = named(path(of));
                let class: Term = declared(TermKind::Class(Box::new(object.clone())));
                let (role, target): (_, Target) = match asked {
                    Asked::Object => (ReferenceRole::Call, member(object, "go")),
                    Asked::Class => (ReferenceRole::Call, member(class, "go")),
                    Asked::Path => {
                        let module = if self.language == "php" {
                            super::support::namespace(&format!("lib::{of}"))
                        } else {
                            tree(&format!("lib::{of}"))
                        };
                        let path = leads_to(module, "go", NameGround::Import);
                        (ReferenceRole::Call, Target::Path(path))
                    }
                    Asked::Held | Asked::Handed => {
                        let name = if matches!(asked, Asked::Held) {
                            "held"
                        } else {
                            "handed"
                        };
                        let value = declared(TermKind::ValueOf(path(name)));
                        (ReferenceRole::Call, member(value, "go"))
                    }
                    Asked::Read => (ReferenceRole::Field, member(object, "go")),
                    Asked::Value => (ReferenceRole::Value, member(object, "go")),
                    Asked::Behind => (ReferenceRole::Call, member(calling(object, "go"), "stop")),
                };
                file.refer(role, "ask", "ask", target);
            })
            .graph();
        let (targets, gaps) = graph.told(&at, "ask", "ask");
        let file = format!("{at}#");
        let targets = targets.iter().map(|one| one.replace(&file, "")).collect();
        (targets, gaps)
    }
}

fn proven(name: &str) -> Told {
    told(&[&format!("proven {name}")], &[])
}

fn possible(names: &[&str], gaps: &[GapReason]) -> Told {
    let names: Vec<_> = names
        .iter()
        .map(|name| format!("possible {name}"))
        .collect();
    told(&names.iter().map(String::as_str).collect::<Vec<_>>(), gaps)
}

fn both(names: &[&str]) -> Told {
    possible(names, &[GapReason::SeveralTargets])
}

/// Every way to take `go` of an object.
const OF_OBJECT: [Asked; 3] = [Asked::Object, Asked::Read, Asked::Value];
/// Every way to call it of the class.
const OF_CLASS: [Asked; 2] = [Asked::Class, Asked::Path];

#[test]
fn the_nearest_of_the_fields_and_methods_of_a_name_is_meant() {
    use Place::{Body, Constructor};
    for language in ["ts", "js", "py"] {
        for (own, base, expected) in [
            (Go::Field(Body), Go::Method, "Own::go"),
            (Go::Field(Constructor), Go::Method, "Own::go"),
            (Go::Method, Go::Method, "Own::go()"),
            (Go::Nothing, Go::Method, "Base::go()"),
            (Go::Nothing, Go::Field(Body), "Base::go"),
        ] {
            let types = classes(language, own, base);
            for asked in OF_OBJECT {
                assert_eq!(types.asked(asked), proven(expected), "{types:?} {asked:?}");
            }
        }
    }
    // Elsewhere a call never means a field, and who reads a field never means a method.
    for language in ["php", "rs"] {
        for (own, base, called, read) in [
            (Go::Field(Body), Go::Method, "Base::go()", "Own::go"),
            (Go::Method, Go::Field(Body), "Own::go()", "Base::go"),
        ] {
            let types = classes(language, own, base);
            assert_eq!(types.asked(Asked::Object), proven(called), "{types:?}");
            assert_eq!(types.asked(Asked::Read), proven(read), "{types:?}");
        }
    }
    // A parameter of a constructor may declare a field.
    let types = classes("php", Go::Field(Constructor), Go::Field(Body));
    assert_eq!(types.asked(Asked::Read), proven("Own::go"), "{types:?}");
}

#[test]
fn a_field_that_a_method_makes_is_there_only_when_the_method_ran() {
    for language in ["ts", "js", "py"] {
        let types = classes(language, Go::Field(Place::Later), Go::Method);
        for asked in OF_OBJECT {
            let expected = both(&["Base::go()", "Own::go"]);
            assert_eq!(types.asked(asked), expected, "{types:?} {asked:?}");
        }
        // Nothing else could be meant.
        let types = classes(language, Go::Field(Place::Later), Go::Nothing);
        assert_eq!(types.asked(Asked::Object), proven("Own::go"), "{types:?}");
    }
}

#[test]
fn a_field_that_may_be_bound_anew_leaves_who_calls_it_the_method_behind_it() {
    use GapReason::{DynamicRegistration, SeveralTargets};
    for language in ["ts", "js", "py"] {
        let types = classes(language, Go::Sometimes, Go::Method);
        let expected = possible(
            &["Base::go()", "Own::go"],
            &[DynamicRegistration, SeveralTargets],
        );
        assert_eq!(types.asked(Asked::Object), expected, "{types:?}");
        for asked in [Asked::Read, Asked::Value] {
            let expected = proven("Own::go");
            assert_eq!(types.asked(asked), expected, "{types:?} {asked:?}");
        }
        // What stands in the place of a method hides the one behind it as well.
        let types = classes(language, Go::Replaced, Go::Method);
        let expected = possible(&["Own::go()"], &[DynamicRegistration]);
        assert_eq!(types.asked(Asked::Object), expected, "{types:?}");
    }
}

#[test]
fn what_an_object_was_given_may_stand_before_a_nearer_method() {
    use Place::{Body, Constructor, Later};
    let either = || both(&["Base::go", "Own::go()"]);
    for (language, place, expected) in [
        ("ts", Body, either()),
        ("ts", Constructor, either()),
        ("js", Later, either()),
        ("py", Constructor, either()),
        ("py", Later, either()),
        // Both stand on the classes.
        ("py", Body, proven("Own::go()")),
    ] {
        let types = classes(language, Go::Method, Go::Field(place));
        for asked in OF_OBJECT {
            assert_eq!(types.asked(asked), expected, "{types:?} {asked:?}");
        }
    }
    // What the body of a class has in Python is on the class, a field as well.
    let types = classes("py", Go::Field(Body), Go::Field(Constructor));
    assert_eq!(types.asked(Asked::Object), both(&["Base::go", "Own::go"]));
    let types = classes("ts", Go::Field(Body), Go::Field(Constructor));
    assert_eq!(types.asked(Asked::Object), proven("Own::go"));
    let types = classes("ts", Go::Method, Go::TypeField);
    assert_eq!(types.asked(Asked::Object), proven("Own::go()"));
    assert_eq!(types.asked(Asked::Class), proven("Base::go"));
}

#[test]
fn what_only_a_type_has_hides_nothing_from_its_values_and_none_of_theirs_from_it() {
    for language in ["ts", "js"] {
        for own in [Go::TypeMethod, Go::TypeField] {
            let types = classes(language, own, Go::Method);
            for asked in OF_OBJECT {
                let expected = proven("Base::go()");
                assert_eq!(types.asked(asked), expected, "{types:?} {asked:?}");
            }
        }
        for own in [Go::Method, Go::Field(Place::Body)] {
            let types = classes(language, own, Go::TypeMethod);
            for asked in OF_CLASS {
                let expected = proven("Base::go()");
                assert_eq!(types.asked(asked), expected, "{types:?} {asked:?}");
            }
        }
        let types = classes(language, Go::TypeField, Go::TypeMethod);
        assert_eq!(types.asked(Asked::Class), proven("Own::go"), "{types:?}");
        let types = classes(language, Go::TypeMethod, Go::Nothing);
        let absent = told(&[], &[GapReason::MemberNotHere]);
        assert_eq!(types.asked(Asked::Object), absent, "{types:?}");
        // The class does not have what its values have.
        let types = classes(language, Go::Method, Go::Nothing);
        for asked in OF_CLASS {
            assert_eq!(types.asked(asked), absent, "{types:?} {asked:?}");
        }
    }
}

#[test]
fn an_object_that_a_constant_holds_has_its_members_itself() {
    for language in ["ts", "js"] {
        let types = classes(language, Go::Nothing, Go::TypeMethod);
        for asked in [Asked::Class, Asked::Path, Asked::Held, Asked::Handed] {
            assert_eq!(types.of_base(asked), proven("Base::go()"), "{asked:?}");
        }
        // A class does not have what only its values have, whether it extends something or not.
        let types = classes(language, Go::Nothing, Go::Method);
        let absent = told(&[], &[GapReason::MemberNotHere]);
        for asked in [Asked::Class, Asked::Path, Asked::Held, Asked::Handed] {
            assert_eq!(types.of_base(asked), absent, "{asked:?}");
        }
    }
    let types = classes("ts", Go::Nothing, Go::Apart);
    assert_eq!(types.of_base(Asked::Class), proven("Base::go"));
    assert_eq!(types.of_base(Asked::Object), proven("Base::go()"));
}

#[test]
fn a_type_that_lacks_a_name_may_have_the_field_of_a_type_below() {
    let below = Go::Field(Place::Body);
    for (language, reason) in [
        ("ts", GapReason::UnresolvedName),
        ("py", GapReason::UnresolvedName),
        ("php", GapReason::MemberNotHere),
    ] {
        let types = classes(language, below, Go::Nothing);
        assert_eq!(types.of_base(Asked::Object), told(&[], &[reason]));
    }
}

#[test]
fn what_is_given_to_self_is_found_on_no_class() {
    use Place::{Body, Constructor};
    for (place, expected) in [
        (Constructor, proven("Base::go()")),
        (Body, proven("Own::go")),
    ] {
        let types = classes("py", Go::Field(place), Go::Method);
        for asked in OF_CLASS {
            assert_eq!(types.asked(asked), expected, "{types:?} {asked:?}");
        }
    }
    let types = classes("py", Go::Nothing, Go::Field(Constructor));
    let absent = told(&[], &[GapReason::MemberNotHere]);
    assert_eq!(types.of_base(Asked::Class), absent);
}

#[test]
fn a_call_of_a_field_gives_what_the_function_gives_that_it_holds() {
    let types = classes("ts", Go::Other(Place::Constructor), Go::Method);
    let behind = types.asked(Asked::Behind);
    assert_eq!(behind, possible(&["Halt::stop()"], &[GapReason::NotStated]));
}

/// `Job`, `Own` that stands under it, and `use`, which calls `run` of a `Job`.
fn job(extension: &str, role: SupertypeRole, above: Declared, below: Declared) -> Graph {
    let text = "\
class Job { job_run }
class Own { own_run }
use { ask }
";
    let module = || match extension {
        "php" => super::support::namespace("lib"),
        _ => tree("lib"),
    };
    let of = |name: &str| leads_to(module(), name, NameGround::SameFile);
    Repository::default()
        .file(&format!("lib.{extension}"), "lib", text, |file| {
            let kind = if role == SupertypeRole::Implements {
                DeclarationKind::Interface
            } else {
                DeclarationKind::Type
            };
            file.declare(kind, "class Job { job_run }", "Job");
            let run = file.declare(above.kind, "job_run", "job_run");
            "run".clone_into(&mut run.name);
            run.on_type = above.on_type;
            let own = file.declare(DeclarationKind::Type, "class Own { own_run }", "Own");
            stands_under(own, role, of("Job"));
            let run = file.declare(below.kind, "own_run", "own_run");
            "run".clone_into(&mut run.name);
            run.on_type = below.on_type;
            file.declare(DeclarationKind::Function, "use { ask }", "use");
            let object = named(of("Job"));
            let target = if above.on_type {
                member(declared(TermKind::Class(Box::new(object))), "run")
            } else {
                member(object, "run")
            };
            file.refer(ReferenceRole::Call, "ask", "ask", target).name = "run".to_owned();
        })
        .graph()
}

#[derive(Debug, Clone, Copy)]
struct Declared {
    kind: DeclarationKind,
    on_type: bool,
}

/// A member that every value has.
const fn own(kind: DeclarationKind) -> Declared {
    Declared {
        kind,
        on_type: false,
    }
}

#[test]
fn a_field_and_a_method_of_one_space_fulfil_each_other() {
    use DeclarationKind::{Field, Method};
    // How many stand in the place of the upper member, and whether the walk from the lower one comes
    // to who calls the upper one.
    let reached = |extension: &str, role, above: Declared, below| {
        let graph = job(extension, role, above, below);
        let call = if above.kind == Method { "()" } else { "" };
        let run = graph.symbol(&format!("lib.{extension}#Job::run{call}"));
        let below = graph.engine().implementations_of(run).unwrap();
        let question = format!("lib.{extension}#Own::run");
        let from_below = links(&explored(&graph, &question, wide()).unwrap().result);
        let calls = from_below.iter().any(|link| link.contains("#use calls"));
        (below.len(), calls)
    };
    let of_type = Declared {
        kind: Method,
        on_type: true,
    };
    for role in [SupertypeRole::Implements, SupertypeRole::Extends] {
        for (above, below) in [(Field, Method), (Method, Field), (Field, Field)] {
            for extension in ["ts", "py"] {
                let told = reached(extension, role, own(above), own(below));
                assert_eq!(told, (1, true), "{extension} {role:?} {above:?} {below:?}");
            }
        }
        for (above, below) in [(Field, Method), (Method, Field)] {
            let told = reached("php", role, own(above), own(below));
            assert_eq!(told, (0, false), "{role:?} {above:?} {below:?}");
        }
        assert_eq!(reached("php", role, own(Method), own(Method)), (1, true));
    }
    let told = reached("ts", SupertypeRole::Extends, own(Field), of_type);
    assert_eq!(told, (0, false));
    let told = reached("ts", SupertypeRole::Extends, of_type, of_type);
    assert_eq!(told, (1, true));
}

/// `Own` stands under the contract `Job` and has `run` only itself.
fn under_a_contract(has_run: bool, size: Option<Side>) -> Graph {
    let text = "\
interface Job { job_run }
class Own { own_run own_size }
use { ask }
";
    let of = |name: &str| leads_to(tree("lib"), name, NameGround::SameFile);
    Repository::default()
        .file("lib.ts", "lib", text, |file| {
            file.declare(
                DeclarationKind::Interface,
                "interface Job { job_run }",
                "Job",
            );
            let run = file.declare(DeclarationKind::Method, "job_run", "job_run");
            "run".clone_into(&mut run.name);
            let line = "class Own { own_run own_size }";
            let own = file.declare(DeclarationKind::Type, line, "Own");
            stands_under(own, SupertypeRole::Implements, of("Job"));
            if has_run {
                let run = file.declare(DeclarationKind::Method, "own_run", "own_run");
                "run".clone_into(&mut run.name);
                run.on_type = true;
            }
            if let Some(side) = size {
                let size = file.declare(DeclarationKind::Field, "own_size", "own_size");
                size.on_type = side == Side::Class;
            }
            file.declare(DeclarationKind::Function, "use { ask }", "use");
            let itself = declared(TermKind::ValueOf(of("Own")));
            file.refer(ReferenceRole::Call, "ask", "ask", member(itself, "run"));
        })
        .graph()
}

#[test]
fn an_object_fulfils_a_contract_by_what_it_has_itself() {
    // A type of which only the type has members is such an object, and any other one is a class.
    for (size, expected) in [(Side::Class, 1), (Side::Object, 0)] {
        let graph = under_a_contract(true, Some(size));
        let run = graph.symbol("lib.ts#Job::run()");
        let below = graph.engine().implementations_of(run).unwrap();
        assert_eq!(below.len(), expected);
        let told = links(&explored(&graph, "lib.ts#Own::run", wide()).unwrap().result);
        let link = "1 lib.ts#Own::run implements lib.ts#Job::run".to_owned();
        assert_eq!(told.contains(&link), expected == 1, "{told:?}");
    }
    let promised = |size| under_a_contract(false, size).told("lib.ts", "ask", "ask");
    let by_the_contract = told(&["proven lib.ts#Job::run()"], &[]);
    assert_eq!(promised(Some(Side::Class)), by_the_contract);
    // Nothing says of a type without members that it is an object.
    for size in [Some(Side::Object), None] {
        assert_eq!(promised(size), told(&[], &[GapReason::UnresolvedName]));
    }
}

#[test]
fn a_walk_comes_from_what_a_field_holds_to_who_calls_the_field() {
    let text = "\
fn stand { }
class Own { go = stand }
use { ask }
";
    let of = |name: &str| leads_to(tree("lib"), name, NameGround::SameFile);
    let graph = Repository::default()
        .file("lib.ts", "lib", text, |file| {
            file.declare(DeclarationKind::Function, "fn stand { }", "stand");
            file.declare(DeclarationKind::Type, "class Own { go = stand }", "Own");
            file.declare(DeclarationKind::Field, "go = stand", "go");
            let held = Target::Path(of("stand"));
            file.refer(ReferenceRole::Value, "go = stand", "stand", held);
            file.declare(DeclarationKind::Function, "use { ask }", "use");
            let target = member(named(of("Own")), "go");
            file.refer(ReferenceRole::Call, "ask", "ask", target).name = "go".to_owned();
        })
        .graph();
    let told = links(&explored(&graph, "lib.ts#stand", wide()).unwrap().result);
    assert_eq!(
        told,
        [
            "1 lib.ts#Own::go references lib.ts#stand",
            "2 lib.ts#use calls lib.ts#Own::go",
        ]
    );
}

#[test]
fn who_calls_a_field_is_among_its_uses() {
    use DeclarationKind::{Field, Method};
    for (extension, uses) in [("ts", 1), ("py", 1), ("php", 0)] {
        let graph = job(
            extension,
            SupertypeRole::Implements,
            own(Field),
            own(Method),
        );
        let run = graph.symbol(&format!("lib.{extension}#Job::run"));
        let told = graph.engine().uses_of(run, None, 10).unwrap();
        assert_eq!(told.proven.len(), uses, "{extension}");
        assert!(told.possible.is_empty() && told.unresolved.is_empty());
    }
}

#[test]
fn a_method_is_not_proven_where_too_many_types_may_hide_it() {
    let many = 300;
    let line = |number: usize| format!("class C{number} {{ go{number} }}\n");
    let text: String = (0..many).map(line).collect::<String>() + "ask";
    let of = |number: usize| leads_to(tree("lib"), &format!("C{number}"), NameGround::SameFile);
    let graph = Repository::default()
        .file("lib.ts", "lib", &text, |file| {
            for number in 0..many {
                let class = line(number);
                let name = format!("C{number}");
                let class = file.declare(DeclarationKind::Type, class.trim_end(), &name);
                if number + 1 < many {
                    stands_under(class, SupertypeRole::Extends, of(number + 1));
                }
                let kind = if number == 0 {
                    DeclarationKind::Method
                } else if number + 1 == many {
                    DeclarationKind::Field
                } else {
                    continue;
                };
                let piece = format!("go{number} ");
                let member = file.declare(kind, &piece, piece.trim_end());
                "go".clone_into(&mut member.name);
            }
            let target = member(named(of(0)), "go");
            file.refer(ReferenceRole::Call, "ask", "ask", target);
        })
        .graph();
    let expected = told(&["possible lib.ts#C0::go()"], &[GapReason::TermTooLarge]);
    assert_eq!(graph.told("lib.ts", "ask", "ask"), expected);
}

#[test]
fn only_what_an_object_has_fulfils_a_contract() {
    let text = "\
interface Port { go(): void }
class Base { go() { 1 } }
class Own extends Base { constructor() { this.go } }
class Fine extends Base {}
class Anew { go() { 2 } }
class Near extends Own { go() { 3 } }
";
    let of = |name: &str| leads_to(tree("lib"), name, NameGround::SameFile);
    let graph = Repository::default()
        .file("lib.ts", "lib", text, |file| {
            use DeclarationKind::{Field, Interface, Method, Type};
            let line = |start: &str| text.lines().find(|line| line.starts_with(start)).unwrap();
            file.declare(Interface, line("interface"), "Port");
            file.declare(Method, "go(): void", "go");
            file.declare(Type, line("class Base"), "Base");
            file.declare(Method, "go() { 1 }", "go");
            for name in ["Own", "Fine", "Anew"] {
                let class = file.declare(Type, line(&format!("class {name}")), name);
                stands_under(class, SupertypeRole::Implements, of("Port"));
                if name != "Anew" {
                    stands_under(class, SupertypeRole::Extends, of("Base"));
                }
                let own = class.id;
                if name == "Own" {
                    file.declare(Method, "constructor() { this.go }", "constructor");
                    file.declare(Field, "this.go", "go").container = Some(own);
                }
            }
            file.declare(Method, "go() { 2 }", "go").rebound = true;
            let near = file.declare(Type, line("class Near"), "Near");
            stands_under(near, SupertypeRole::Extends, of("Own"));
            file.declare(Method, "go() { 3 }", "go");
        })
        .graph();
    let port = graph.symbol("lib.ts#Port::go()");
    let mut fulfils: Vec<_> = graph
        .engine()
        .implementations_of(port)
        .unwrap()
        .into_iter()
        .map(|one| (one.declaration.qualified, one.confidence, one.chosen_by))
        .collect();
    fulfils.sort();
    let of_type = |name: &str| format!("a value of type {name}");
    assert_eq!(
        fulfils,
        [
            ("Anew::go".to_owned(), Confidence::Possible, of_type("Anew")),
            ("Base::go".to_owned(), Confidence::Proven, of_type("Fine")),
            // What `Own` gives an object stands before what the class of the object has.
            ("Near::go".to_owned(), Confidence::Possible, of_type("Near")),
            (
                "Own::go".to_owned(),
                Confidence::Proven,
                of_type("Near or Own")
            ),
        ]
    );
}
