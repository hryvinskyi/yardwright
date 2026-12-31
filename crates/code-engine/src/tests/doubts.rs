//! Places where a sure answer would be easy and wrong, because something else could be meant.

use yw_code_model::evidence::Confidence;
use yw_code_model::facts::{
    DeclarationKind, NameGround, NamePath, ReferenceRole, SupertypeRole, Target, Visibility,
};
use yw_code_model::fakes::{FactsBuilder, leads_to};
use yw_code_model::gaps::{GapReason, StopReason};
use yw_code_model::names::Ecosystem;
use yw_code_model::terms::{Origin, Term, TermKind};

use super::support::{
    Endless, Ends, Graph, Repository, Told, a_dependency, a_package, build, caller, calling,
    candidate, declared, imported, member, named, namespace, one_of, package_module, path,
    result_of, stands_under, told, tree, under, union, with_origin, word,
};
use crate::Engine;

const TYPES: &str = "\
class Store { fn open() { 1 } fn same() { 2 } }
class Shop { fn open() { 3 } }
class Leaf extends Store { fn again() { 4 } }
class Tower extends Shop { use Gone; }
class Odd extends Gone { }
interface Finder { fn seek() { 5 } }
class Shelf implements Finder { }
class Bare { }
impl Which for Bare { }
fn make() { 7 }
fn mint() { 8 }
const COPY = 9;
";

fn own(name: &str) -> NamePath {
    leads_to(namespace("Acme"), name, NameGround::SameModule)
}

fn of(name: &str) -> Term {
    named(own(name))
}

/// A name that means one of two things of the namespace, and nothing says which.
fn either(one: &str, other: &str) -> NamePath {
    let candidate = |name| candidate(namespace("Acme"), name, NameGround::SameModule, 0);
    one_of(vec![candidate(one), candidate(other)])
}

fn gone() -> NamePath {
    imported(namespace("Far"), "Gone")
}

fn declare_types(file: &mut FactsBuilder) {
    use DeclarationKind::{Constant, Implementation, Interface, Method, Type};
    use SupertypeRole::{Extends, Implements, Mixes};
    let line = |start: &str| TYPES.lines().find(|line| line.starts_with(start)).unwrap();
    file.declare(Type, line("class Store"), "Store");
    file.declare(Method, "fn open() { 1 }", "open");
    file.declare(Method, "fn same() { 2 }", "same").result = declared(TermKind::This);
    file.declare(Type, line("class Shop"), "Shop");
    file.declare(Method, "fn open() { 3 }", "open");
    let leaf = file.declare(Type, line("class Leaf"), "Leaf");
    stands_under(leaf, Extends, own("Store"));
    file.declare(Method, "fn again() { 4 }", "again").result =
        calling(declared(TermKind::Parent), "same");
    let tower = file.declare(Type, line("class Tower"), "Tower");
    stands_under(tower, Extends, own("Shop"));
    stands_under(tower, Mixes, gone());
    let odd = file.declare(Type, line("class Odd"), "Odd");
    stands_under(odd, Extends, gone());
    file.declare(Interface, line("interface Finder"), "Finder");
    file.declare(Method, "fn seek() { 5 }", "seek");
    let shelf = file.declare(Type, line("class Shelf"), "Shelf");
    stands_under(shelf, Implements, own("Finder"));
    file.declare(Type, "class Bare { }", "Bare");
    let block = file.declare(Implementation, "impl Which for Bare { }", "Bare");
    block.target = Some(own("Bare"));
    block.contract = Some(either("Shop", "Finder"));
    let run = |on| {
        declared(TermKind::Member {
            receiver: Box::new(of(on)),
            name: "same".to_owned(),
        })
    };
    file.declare(Constant, "const COPY = 9;", "COPY").result =
        union(vec![run("Leaf"), run("Store")]);
    for (text, name) in [("fn make() { 7 }", "make"), ("fn mint() { 8 }", "mint")] {
        file.declare(DeclarationKind::Function, text, name).result = of("Store");
    }
}

/// A file that calls a member of a variable of this type, beside the types and one more file.
fn world(term: Term, name: &str, block: Option<NamePath>) -> Graph {
    let text = format!("fn ask(x) {{ x.{name}(); }}");
    let more = "impl Shelf { fn seek() { 6 } }";
    Repository::default()
        .file("types.php", "Acme", TYPES, declare_types)
        .file("block.php", "Acme", more, |file| {
            if block.is_some() {
                file.declare(DeclarationKind::Implementation, more, "Shelf")
                    .target = block;
                file.declare(DeclarationKind::Method, "fn seek() { 6 }", "seek");
            }
        })
        .file("ask.php", "Acme", &text, |file| {
            file.declare(DeclarationKind::Function, &text, "ask");
            file.local("x.", "x", term.clone());
            let piece = format!("x.{name}");
            file.refer(ReferenceRole::Call, &piece, name, member(term, name));
        })
        .graph()
}

fn called(term: Term, name: &str) -> Told {
    world(term, name, None).told("ask.php", &format!("x.{name}"), name)
}

fn types_of(term: Term) -> Vec<String> {
    let graph = world(term, "open", None);
    let answer = graph
        .engine()
        .type_at(&path("ask.php"), graph.offset("ask.php", "x.", "x"))
        .unwrap();
    let variants = answer.result.variants.iter();
    variants
        .map(|one| format!("{} {}", word(one.confidence), one.name))
        .collect()
}

#[test]
fn a_cast_to_several_types_is_as_unsure_as_a_cast_to_one() {
    let cast = with_origin(Origin::Assumed, union(vec![of("Store")]).kind);
    assert_eq!(
        called(cast, "open"),
        told(
            &["possible types.php#Store::open()"],
            &[GapReason::NotStated]
        )
    );
}

#[test]
fn two_ways_to_one_type_are_as_unsure_as_the_weaker_one() {
    let cast = with_origin(Origin::Assumed, of("Store").kind);
    for order in [[of("Store"), cast.clone()], [cast, of("Store")]] {
        assert_eq!(
            called(union(order.to_vec()), "open"),
            told(
                &["possible types.php#Store::open()"],
                &[GapReason::NotStated]
            )
        );
    }
}

#[test]
fn a_way_with_a_choice_on_it_is_not_forgotten_for_a_sure_one() {
    let shaky = result_of(either("make", "mint"));
    let sure = ["same"; 4].into_iter().fold(of("Store"), calling);
    for order in [[sure.clone(), shaky.clone()], [shaky, sure]] {
        assert_eq!(
            called(union(order.to_vec()), "open"),
            told(
                &["possible types.php#Store::open()"],
                &[GapReason::SeveralTargets]
            )
        );
    }
}

#[test]
fn what_two_readings_of_a_name_have_in_common_is_not_proven() {
    for (term, name, target) in [
        (named(either("Leaf", "Store")), "open", "Store::open()"),
        (of("Bare"), "seek", "Finder::seek()"),
    ] {
        let target = format!("possible types.php#{target}");
        let expected = told(&[&target], &[GapReason::SeveralTargets]);
        assert_eq!(called(term, name), expected);
    }
}

#[test]
fn a_member_run_through_the_parent_runs_for_the_same_object() {
    let again = calling(of("Leaf"), "again");
    assert_eq!(
        called(again, "again"),
        told(&["proven types.php#Leaf::again()"], &[])
    );
}

#[test]
fn a_mixed_in_type_that_is_not_here_may_have_what_the_base_has() {
    assert_eq!(
        called(of("Tower"), "open"),
        told(
            &["possible types.php#Shop::open()"],
            &[GapReason::UnresolvedName]
        )
    );
}

#[test]
fn a_block_of_a_type_that_is_not_known_may_have_what_a_contract_promises() {
    let ask = |block| world(of("Shelf"), "seek", block).told("ask.php", "x.seek", "seek");
    let promised = "types.php#Finder::seek()";
    assert_eq!(ask(None), told(&[&format!("proven {promised}")], &[]));
    assert_eq!(
        ask(Some(imported(namespace("Far"), "Shelf"))),
        told(
            &[&format!("possible {promised}")],
            &[GapReason::UnresolvedName]
        )
    );
}

#[test]
fn a_check_takes_away_only_what_surely_is_the_checked_type() {
    let all = named(one_of(vec![candidate(
        namespace("Acme"),
        "Shop",
        NameGround::Glob,
        0,
    )]));
    let without = |removed| {
        declared(TermKind::Without {
            term: Box::new(union(vec![of("Store"), of("Shop")])),
            removed: Box::new(removed),
        })
    };
    let behind_a_gap = named(one_of(vec![
        candidate(namespace("Far"), "Shop", NameGround::Glob, 0),
        candidate(namespace("Acme"), "Shop", NameGround::SameModule, 1),
    ]));
    let one_of_two = named(either("Shop", "Shelf"));
    let both = union(vec![of("Shop"), of("Shelf")]);
    for sure in [of("Shop"), all, both] {
        assert_eq!(types_of(without(sure)), ["proven Store"]);
    }
    let guessed = with_origin(Origin::Assumed, union(vec![of("Shop")]).kind);
    for unsure in [behind_a_gap, one_of_two, guessed] {
        assert_eq!(
            types_of(without(unsure)),
            ["possible Store", "possible Shop"]
        );
    }
}

#[test]
fn a_type_with_an_unknown_base_may_pass_a_check_for_any_type() {
    let only = |before: Vec<Term>| {
        declared(TermKind::Only {
            term: Box::new(union(before)),
            kept: Box::new(of("Store")),
        })
    };
    assert_eq!(types_of(only(vec![of("Leaf")])), ["proven Leaf"]);
    assert_eq!(
        types_of(only(vec![of("Leaf"), of("Odd")])),
        ["possible Leaf", "possible Store"]
    );
}

/// A call of `send` in a file of the namespace `Acme`, beside other files.
fn asked(path: NamePath, others: Repository) -> Told {
    let text = "fn ask() { send() }";
    let graph = others
        .file("src/ask.rs", "src::ask", text, |file| {
            caller(file, text, "ask", "send", Target::Path(path));
        })
        .graph();
    graph.told("src/ask.rs", text, "send")
}

fn sender(file: &mut FactsBuilder) {
    file.declare(DeclarationKind::Function, "fn send() {}", "send");
}

fn everything_of(file: &mut FactsBuilder, piece: &str, module: &str) {
    let import = file.import(piece, None, imported(tree(module), "*"));
    import.exported = true;
    import.everything = true;
}

#[test]
fn a_file_that_could_not_be_read_may_hide_what_a_later_rank_shows() {
    let others = Repository::default()
        .file("src/torn.rs", "src::torn", "fn (", |file| {
            file.gap(GapReason::GrammarError, "fn (");
        })
        .file("src/a.rs", "src::a", "fn send() {}", sender);
    let path = one_of(vec![
        candidate(tree("src::torn"), "send", NameGround::SameModule, 0),
        candidate(tree("src::a"), "send", NameGround::SameModule, 1),
    ]);
    assert_eq!(
        asked(path, others),
        told(&["possible src/a.rs#send()"], &[GapReason::GrammarError])
    );
}

#[test]
fn a_module_passes_on_neither_what_is_private_nor_what_one_function_imports() {
    let others = Repository::default()
        .file("src/a.rs", "src::a", "fn send() {}", |file| {
            file.declare(DeclarationKind::Function, "fn send() {}", "send")
                .visibility = Visibility::Private;
        })
        .file("src/b.rs", "src::b", "fn send() {}", sender)
        .file("src/all.rs", "src::all", "use a; use b;", |file| {
            everything_of(file, "use a;", "src::a");
            everything_of(file, "use b;", "src::b");
        });
    assert_eq!(
        asked(imported(tree("src::all"), "send"), others),
        told(&["proven src/b.rs#send()"], &[])
    );
    let others = Repository::default()
        .file("src/b.rs", "src::b", "fn send() {}", sender)
        .file("src/deep.rs", "src::deep", "fn f() { use b; }", |file| {
            file.declare(DeclarationKind::Function, "fn f() { use b; }", "f");
            file.import("use b;", Some("send"), imported(tree("src::b"), "send"));
        });
    assert_eq!(
        asked(imported(tree("src::deep"), "send"), others),
        told(&[], &[GapReason::UnresolvedName])
    );
}

#[test]
fn two_ways_through_modules_to_one_definition_are_one_target() {
    let named = |file: &mut FactsBuilder| {
        file.import("use c;", Some("send"), imported(tree("src::c"), "send"))
            .exported = true;
    };
    let others = Repository::default()
        .file("src/c.rs", "src::c", "fn send() {}", sender)
        .file("src/a.rs", "src::a", "use c;", named)
        .file("src/b.rs", "src::b", "use c;", named)
        .file("src/all.rs", "src::all", "use a; use b;", |file| {
            everything_of(file, "use a;", "src::a");
            everything_of(file, "use b;", "src::b");
        });
    assert_eq!(
        asked(imported(tree("src::all"), "send"), others),
        told(&["proven src/c.rs#send()"], &[])
    );
}

#[test]
fn a_name_that_very_many_modules_pass_on_is_left_open() {
    let ask = |many: u32| {
        let others = (0..many).fold(Repository::default(), |all, number| {
            let next = format!("src::m{}", number + 1);
            let (at, own) = (format!("src/m{number}.rs"), format!("src::m{number}"));
            all.file(&at, &own, "use next;", |file| {
                file.import("use next;", Some("send"), imported(tree(&next), "send"))
                    .exported = true;
            })
        });
        let (at, own) = (format!("src/m{many}.rs"), format!("src::m{many}"));
        let others = others.file(&at, &own, "fn send() {}", sender);
        asked(imported(tree("src::m0"), "send"), others)
    };
    assert_eq!(ask(20), told(&["proven src/m20.rs#send()"], &[]));
    assert_eq!(ask(1000), told(&[], &[GapReason::UnresolvedName]));
}

#[test]
fn a_type_that_only_a_build_knows_or_disputes_is_not_proven_by_the_text() {
    let text = "class Store {} class Shop {} fn store() {} fn shop() {} fn ask() { store(); }";
    let world = |stated: NamePath, bound: &str| {
        let graph = Repository::default()
            .file("a.php", "Acme", text, |file| {
                file.declare(DeclarationKind::Type, "class Store {}", "Store");
                file.declare(DeclarationKind::Type, "class Shop {}", "Shop");
                file.declare(DeclarationKind::Function, "fn store() {}", "store")
                    .result = of("Store");
                file.declare(DeclarationKind::Function, "fn shop() {}", "shop")
                    .result = of("Shop");
                let call = Target::Path(stated);
                file.refer(ReferenceRole::Call, "{ store();", "store", call);
            })
            .graph();
        let reference = graph.reference("a.php", "{ store();", "store");
        let target = graph.symbol(&format!("a.php#{bound}()"));
        let graph = graph.bound(vec![build("one", "1", reference, target)]);
        let offset = graph.offset("a.php", "{ store();", "store");
        let answer = graph.engine().type_at(&path("a.php"), offset).unwrap();
        let mut told: Vec<(String, Confidence)> = answer
            .result
            .variants
            .iter()
            .map(|one| (one.name.clone(), one.confidence))
            .collect();
        told.sort();
        told
    };
    let store = |confidence| ("Store".to_owned(), confidence);
    let shop = ("Shop".to_owned(), Confidence::Possible);
    let far = imported(namespace("Far"), "store");
    assert_eq!(world(own("store"), "store"), [store(Confidence::Proven)]);
    assert_eq!(world(far, "store"), [store(Confidence::Possible)]);
    assert_eq!(
        world(own("store"), "shop"),
        [shop, store(Confidence::Possible)]
    );
}

#[test]
fn a_type_is_only_possible_where_several_definitions_that_give_it_may_be_meant() {
    let graph = |modules: &[&str]| {
        let candidates = modules
            .iter()
            .map(|module| candidate(tree(module), "make", NameGround::SameModule, 0));
        let call = Target::Path(one_of(candidates.collect()));
        let text = "class Store {} fn make() {}";
        let makes = |file: &mut FactsBuilder| {
            file.declare(DeclarationKind::Type, "class Store {}", "Store");
            file.declare(DeclarationKind::Function, "fn make() {}", "make")
                .result = named(leads_to(tree("src::a"), "Store", NameGround::Import));
        };
        Repository::default()
            .file("src/a.rs", "src::a", text, makes)
            .file("src/b.rs", "src::b", text, makes)
            .file("src/ask.rs", "src::ask", "make()", |file| {
                file.refer(ReferenceRole::Call, "make()", "make", call);
            })
            .graph()
    };
    let confidence = |modules: &[&str]| {
        let graph = graph(modules);
        let offset = graph.offset("src/ask.rs", "make()", "make");
        let answer = graph.engine().type_at(&path("src/ask.rs"), offset).unwrap();
        let [variant] = answer.result.variants.as_slice() else {
            panic!("one type and not {:?}", answer.result.variants);
        };
        variant.confidence
    };
    assert_eq!(confidence(&["src::a"]), Confidence::Proven);
    assert_eq!(confidence(&["src::a", "src::b"]), Confidence::Possible);
}

#[test]
fn a_field_of_an_unknown_value_is_no_open_question_about_a_method() {
    let text = "class Store { fn open() {} } x.open(); y.open;";
    let graph = Repository::default()
        .file("a.php", "Acme", text, |file| {
            let store = "class Store { fn open() {} }";
            file.declare(DeclarationKind::Type, store, "Store");
            file.declare(DeclarationKind::Method, "fn open() {}", "open");
            let unknown = || member(Term::unknown(GapReason::UnknownReceiver, None), "open");
            file.refer(ReferenceRole::Call, "x.open", "open", unknown());
            file.refer(ReferenceRole::Field, "y.open", "open", unknown());
        })
        .graph();
    let open = graph.symbol("a.php#Store::open()");
    let uses = graph.engine().uses_of(open, None, 10).unwrap();
    let roles: Vec<ReferenceRole> = uses
        .unresolved
        .iter()
        .map(|one| one.reference.reference.role)
        .collect();
    assert_eq!(roles, [ReferenceRole::Call]);
}

#[test]
fn a_place_that_two_builds_bind_hides_no_place_behind_it() {
    let text = "fn open() {} first(); second(); open();";
    let graph = Repository::default()
        .file("a.php", "Acme", text, |file| {
            file.declare(DeclarationKind::Function, "fn open() {}", "open");
            for name in ["first", "second"] {
                let far = Target::Path(imported(namespace("Far"), name));
                file.refer(ReferenceRole::Call, &format!("{name}();"), name, far);
            }
            let call = Target::Path(own("open"));
            file.refer(ReferenceRole::Call, " open();", "open", call);
        })
        .graph();
    let first = graph.reference("a.php", "first();", "first");
    let second = graph.reference("a.php", "second();", "second");
    let open = graph.symbol("a.php#open()");
    let graph = graph.bound(vec![
        build("one", "1", first, open),
        build("two", "2", first, open),
        build("one", "1", second, open),
    ]);
    let mut names = Vec::new();
    let mut after = None;
    loop {
        let part = graph.engine().uses_of(open, after, 2).unwrap();
        let places = part.proven.into_iter();
        names.extend(places.map(|one| one.reference.reference.name));
        after = part.next;
        if after.is_none() {
            break;
        }
    }
    assert_eq!(names, ["first", "second", "open"]);
}

#[test]
fn a_budget_that_ends_leaves_a_part_of_an_answer_that_says_so() {
    let graph = world(of("Store"), "open", None);
    let place = graph.offset("ask.php", "x.", "x");
    let budget = Ends(5.into());
    let types = Engine::new(&graph.reader, &budget)
        .type_at(&path("ask.php"), place)
        .unwrap();
    assert_eq!(types.stopped(), Some(StopReason::Time));

    let open = graph.symbol("types.php#Store::open()");
    let whole = Engine::new(&graph.reader, &Endless)
        .uses_of(open, None, 10)
        .unwrap();
    assert_eq!((whole.proven.len(), whole.stopped), (1, None));
    let fresh = world(of("Store"), "open", None);
    let budget = Ends(9.into());
    let part = Engine::new(&fresh.reader, &budget)
        .uses_of(open, None, 10)
        .unwrap();
    assert_eq!(part.stopped, Some(StopReason::Time));
    assert!(part.proven.is_empty());
}

#[test]
fn a_module_inside_a_file_passes_on_its_own_conditions() {
    let text = "mod inner { use a; }";
    let others = Repository::default()
        .file("src/a.rs", "src::a", "fn send() {}", sender)
        .file("src/nest.rs", "src::nest", text, |file| {
            file.declare(DeclarationKind::Module, text, "inner")
                .conditions = under(&["unix"]);
            file.import("use a;", Some("send"), imported(tree("src::a"), "send"))
                .exported = true;
        });
    assert_eq!(
        asked(imported(tree("src::nest::inner"), "send"), others),
        told(&["possible src/a.rs#send()"], &[GapReason::Conditional])
    );
}

#[test]
fn two_lists_of_different_things_are_two_types() {
    let list = |held| {
        declared(TermKind::Named {
            path: NamePath {
                written: "list".to_owned(),
                candidates: Vec::new(),
            },
            arguments: vec![held],
        })
    };
    let held = |lists| declared(TermKind::Element(Box::new(union(lists))));
    assert_eq!(types_of(held(vec![list(of("Store"))])), ["proven Store"]);
    assert_eq!(
        types_of(held(vec![list(of("Store")), list(of("Shop"))])),
        ["possible Store", "possible Shop"]
    );
}

#[test]
fn one_method_taken_of_two_objects_is_two_functions() {
    assert_eq!(
        types_of(result_of(own("COPY"))),
        ["possible Leaf", "possible Store"]
    );
}

#[test]
fn types_of_one_name_in_two_packages_are_two_types() {
    let outside = |package| named(imported(package_module(package, ""), "Store"));
    let left = |checked| {
        let term = declared(TermKind::Without {
            term: Box::new(union(vec![outside("far"), of("Shop")])),
            removed: Box::new(outside(checked)),
        });
        let mut package = a_package("own", Ecosystem::composer(), "");
        package.dependencies = vec![
            a_dependency("far", &["far"]),
            a_dependency("near", &["near"]),
        ];
        let graph = Repository::default()
            .package(package)
            .file("types.php", "Acme", TYPES, declare_types)
            .file("ask.php", "Acme", "x", |file| file.local("x", "x", term))
            .graph();
        let answer = graph.engine().type_at(&path("ask.php"), 0).unwrap();
        answer.result.variants.len()
    };
    assert_eq!(left("far"), 1);
    assert_eq!(left("near"), 2);
    assert_eq!(left("unknown"), 2);
}

#[test]
fn a_module_is_looked_into_again_by_who_may_see_more_of_it() {
    let others = Repository::default()
        .file("src/a.rs", "src::a", "fn send() {}", |file| {
            file.declare(DeclarationKind::Function, "fn send() {}", "send")
                .visibility = Visibility::Private;
        })
        .file("src/b.rs", "src::b", "fn send() {}", sender)
        .file("src/all.rs", "src::all", "use a;", |file| {
            everything_of(file, "use a;", "src::a");
        });
    let path = one_of(vec![
        candidate(tree("src::all"), "send", NameGround::Glob, 0),
        candidate(tree("src::a"), "send", NameGround::Import, 0),
        candidate(tree("src::b"), "send", NameGround::SameModule, 1),
    ]);
    let ask = "fn ask() { send() }";
    let graph = others
        .file("src/a/ask.rs", "src::a::ask", ask, |file| {
            caller(file, ask, "ask", "send", Target::Path(path));
        })
        .graph();
    assert_eq!(
        graph.told("src/a/ask.rs", ask, "send"),
        told(&["proven src/a.rs#send()"], &[])
    );
}

#[test]
fn what_was_cut_off_may_hide_what_a_later_rank_shows() {
    let inner = "mod types { use c; }";
    let first = |module: &str| {
        one_of(vec![
            candidate(tree(module), "send", NameGround::SameModule, 0),
            candidate(tree("src::b"), "send", NameGround::SameModule, 1),
        ])
    };
    let many_modules = |many: u32| {
        let start = Repository::default().file("src/b.rs", "src::b", "fn send() {}", sender);
        let filled = (0..many).fold(start, |all, number| {
            let (at, own) = (format!("src/m{number}.rs"), format!("src::m{number}"));
            all.file(&at, &own, "mod types {}", |file| {
                file.declare(DeclarationKind::Module, "mod types {}", "types");
            })
        });
        filled
            .file("src/c.rs", "src::c", "fn send() {}", sender)
            .file("src/z.rs", "src::z", inner, |file| {
                file.declare(DeclarationKind::Module, inner, "types");
                file.import("use c;", Some("send"), imported(tree("src::c"), "send"))
                    .exported = true;
            })
    };
    let ask = |many| asked(first("src::z::types"), many_modules(many));
    assert_eq!(ask(1), told(&["proven src/c.rs#send()"], &[]));
    assert_eq!(ask(600), told(&[], &[GapReason::SeveralTargets]));

    let torn = Repository::default()
        .file("src/b.rs", "src::b", "fn send() {}", sender)
        .file("src/torn.rs", "src::torn", "x", |file| {
            for _ in 0..1000 {
                file.gap(GapReason::DynamicName, "x");
            }
            file.gap(GapReason::GrammarError, "x");
        });
    assert_eq!(
        asked(first("src::torn"), torn),
        told(&["possible src/b.rs#send()"], &[GapReason::TooManyFacts])
    );
}

#[test]
fn a_type_that_a_block_may_mean_is_no_proven_one_of_its_contract() {
    let text = "trait T {} struct A; struct B; impl T for A {}";
    let fulfil = |target: NamePath| {
        let graph = Repository::default()
            .file("src/a.rs", "src::a", text, |file| {
                file.declare(DeclarationKind::Trait, "trait T {}", "T");
                file.declare(DeclarationKind::Type, "struct A;", "A");
                file.declare(DeclarationKind::Type, "struct B;", "B");
                let block = file.declare(DeclarationKind::Implementation, "impl T for A {}", "A");
                block.target = Some(target);
                block.contract = Some(leads_to(tree("src::a"), "T", NameGround::SameModule));
            })
            .graph();
        let all = graph
            .engine()
            .implementations_of(graph.symbol("src/a.rs#T"));
        let all = all.unwrap().into_iter();
        all.map(|one| format!("{} {}", word(one.confidence), one.declaration.qualified))
            .collect::<Vec<_>>()
    };
    let at = |name| candidate(tree("src::a"), name, NameGround::SameModule, 0);
    assert_eq!(fulfil(one_of(vec![at("A")])), ["proven A"]);
    assert_eq!(
        fulfil(one_of(vec![at("A"), at("B")])),
        ["possible A", "possible B"]
    );
}
