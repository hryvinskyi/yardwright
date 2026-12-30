//! Where a name leads by the precedence of its candidates, by modules and by what modules pass on.

use yw_code_model::facts::{
    Candidate, DeclarationKind, ModuleRef, NameGround, NamePath, ReferenceRole, Target, Visibility,
};
use yw_code_model::fakes::FactsBuilder;
use yw_code_model::gaps::GapReason;

use super::support::{
    Repository, Told, caller, candidate, imported, namespace, one_of, told, tree, under,
};

fn everything_of(file: &mut FactsBuilder, piece: &str, module: &str) {
    let import = file.import(piece, None, imported(tree(module), "*"));
    import.exported = true;
    import.everything = true;
}

fn sender(file: &mut FactsBuilder) {
    file.declare(DeclarationKind::Function, "fn send() {}", "send");
}

/// Modules that declare `send`, pass it on, lack it or hide whether they have it.
fn modules() -> Repository {
    Repository::default()
        .file("src/a.rs", "src::a", "fn send() {}", sender)
        .file("src/b.rs", "src::b", "fn send() {}", sender)
        .file("src/lacks.rs", "src::lacks", "fn other() {}", |file| {
            file.declare(DeclarationKind::Function, "fn other() {}", "other");
        })
        .file("src/broken.rs", "src::broken", "fn (", |file| {
            file.gap(GapReason::GrammarError, "fn (");
        })
        .file(
            "src/nest.rs",
            "src::nest",
            "mod inner { fn send() {} }",
            |file| {
                file.declare(
                    DeclarationKind::Module,
                    "mod inner { fn send() {} }",
                    "inner",
                );
                file.declare(DeclarationKind::Function, "fn send() {}", "send")
                    .module = vec!["inner".to_owned()];
            },
        )
        .file("src/passes.rs", "src::passes", "use a::send;", |file| {
            file.import(
                "use a::send;",
                Some("send"),
                imported(tree("src::a"), "send"),
            )
            .exported = true;
        })
        .file(
            "src/renames.rs",
            "src::renames",
            "use passes::send;",
            |file| {
                let sends = imported(tree("src::passes"), "send");
                file.import("use passes::send;", Some("deliver"), sends)
                    .exported = true;
            },
        )
        .file("src/star.rs", "src::star", "use lacks; use a;", |file| {
            everything_of(file, "use lacks;", "src::lacks");
            everything_of(file, "use a;", "src::a");
        })
        .file("src/torn.rs", "src::torn", "use gone; use a;", |file| {
            everything_of(file, "use gone;", "src::gone");
            everything_of(file, "use a;", "src::a");
        })
        .file("src/both.rs", "src::both", "use a; use b;", |file| {
            everything_of(file, "use a;", "src::a");
            everything_of(file, "use b;", "src::b");
        })
        .file("src/left.rs", "src::left", "use right;", |file| {
            everything_of(file, "use right;", "src::right");
        })
        .file("src/right.rs", "src::right", "use left;", |file| {
            everything_of(file, "use left;", "src::left");
        })
        .file("src/shut.rs", "src::shut", "fn send() {} use b;", |file| {
            sender_of(file, Visibility::Private);
            file.import("use b;", Some("send"), imported(tree("src::b"), "send"))
                .exported = true;
        })
}

fn sender_of(file: &mut FactsBuilder, visibility: Visibility) {
    file.declare(DeclarationKind::Function, "fn send() {}", "send")
        .visibility = visibility;
}

/// What is told of a call of `send` in `src/ask.rs`, whose name may lead to these places.
fn asked(repository: Repository, path: NamePath) -> Told {
    let text = "fn ask() { send() }";
    let graph = repository
        .file("src/ask.rs", "src::ask", text, |file| {
            caller(file, text, "ask", "send", Target::Path(path));
        })
        .graph();
    graph.told("src/ask.rs", text, "send")
}

fn from(module: &str, ground: NameGround, rank: u8) -> Candidate {
    candidate(tree(module), "send", ground, rank)
}

#[test]
fn the_lowest_rank_at_which_a_name_exists_wins_and_its_equals_stand_beside_each_other() {
    use NameGround::{Glob, SameModule};
    for (candidates, expected) in [
        (
            vec![from("src::b", SameModule, 1), from("src::a", SameModule, 0)],
            told(&["proven src/a.rs#send()"], &[]),
        ),
        (
            vec![
                from("src::lacks", SameModule, 0),
                from("src::b", SameModule, 1),
            ],
            told(&["proven src/b.rs#send()"], &[]),
        ),
        (
            vec![from("src::a", SameModule, 0), from("src::b", SameModule, 0)],
            told(
                &["possible src/a.rs#send()", "possible src/b.rs#send()"],
                &[GapReason::SeveralTargets],
            ),
        ),
        (
            vec![from("src::a", Glob, 0), from("src::b", SameModule, 1)],
            told(&["proven src/a.rs#send()"], &[]),
        ),
        (
            vec![from("src::lacks", SameModule, 0)],
            told(&[], &[GapReason::UnresolvedName]),
        ),
    ] {
        let words = format!("{candidates:?}");
        assert_eq!(asked(modules(), one_of(candidates)), expected, "{words}");
    }
}

#[test]
fn an_import_that_leads_nowhere_ends_the_search_before_a_namesake() {
    for (module, reason) in [
        ("src::gone", GapReason::UnresolvedName),
        ("src::lacks", GapReason::UnresolvedName),
        ("src::broken", GapReason::GrammarError),
        ("src::left", GapReason::UnresolvedName),
    ] {
        let path = one_of(vec![
            from(module, NameGround::Import, 0),
            from("src::b", NameGround::SameModule, 1),
        ]);
        assert_eq!(asked(modules(), path), told(&[], &[reason]), "{module}");
    }
}

#[test]
fn a_glob_beside_one_that_may_hold_the_name_as_well_is_told_with_what_is_not_known() {
    let a = &["possible src/a.rs#send()"][..];
    let proven = &["proven src/a.rs#send()"][..];
    for (beside, expected) in [
        ("src::lacks", told(proven, &[])),
        ("src::gone", told(a, &[GapReason::UnresolvedName])),
        ("src::broken", told(a, &[GapReason::GrammarError])),
    ] {
        let path = one_of(vec![
            from("src::a", NameGround::Glob, 0),
            from(beside, NameGround::Glob, 0),
        ]);
        assert_eq!(asked(modules(), path), expected, "{beside}");
    }
}

#[test]
fn a_module_is_a_file_or_stands_inside_one() {
    for (module, expected) in [
        ("src::a", "proven src/a.rs#send()"),
        ("src::nest::inner", "proven src/nest.rs#inner::send()"),
    ] {
        let path = imported(tree(module), "send");
        assert_eq!(asked(modules(), path), told(&[expected], &[]), "{module}");
    }
    let outside_it = imported(tree("src::nest"), "send");
    assert_eq!(
        asked(modules(), outside_it),
        told(&[], &[GapReason::UnresolvedName])
    );
}

#[test]
fn a_name_that_a_module_passes_on_leads_to_where_it_is_declared() {
    let (a, b) = ("proven src/a.rs#send()", "proven src/b.rs#send()");
    let both = &["possible src/a.rs#send()", "possible src/b.rs#send()"];
    for (module, name, expected) in [
        ("src::passes", "send", told(&[a], &[])),
        ("src::renames", "deliver", told(&[a], &[])),
        (
            "src::renames",
            "send",
            told(&[], &[GapReason::UnresolvedName]),
        ),
        ("src::star", "send", told(&[a], &[])),
        (
            "src::torn",
            "send",
            told(&["possible src/a.rs#send()"], &[GapReason::UnresolvedName]),
        ),
        (
            "src::both",
            "send",
            told(both, &[GapReason::SeveralTargets]),
        ),
        ("src::shut", "send", told(&[b], &[])),
    ] {
        let path = imported(tree(module), name);
        assert_eq!(asked(modules(), path), expected, "{module} {name}");
    }
}

#[test]
fn an_import_of_one_file_gives_its_name_to_no_other_file_of_the_namespace() {
    let text = "function ask() { send(); }";
    let graph = Repository::default()
        .file("src/a.php", "Acme::Post", "function send() {}", |file| {
            file.declare(DeclarationKind::Function, "function send() {}", "send");
        })
        .file("src/uses.php", "Acme", "use Acme\\Post\\send;", |file| {
            let sends = imported(namespace("Acme::Post"), "send");
            file.import("use Acme\\Post\\send;", Some("send"), sends);
        })
        .file("src/ask.php", "Acme", text, |file| {
            let own = one_of(vec![candidate(
                namespace("Acme"),
                "send",
                NameGround::SameModule,
                0,
            )]);
            caller(file, text, "ask", "send", Target::Path(own));
        })
        .graph();
    assert_eq!(
        graph.told("src/ask.php", text, "send"),
        told(&[], &[GapReason::UnresolvedName])
    );
}

#[test]
fn a_namespace_is_joined_from_its_files_and_from_the_parts_of_others() {
    let text = "function ask() { send(); }";
    let graph = Repository::default()
        .file(
            "src/all.php",
            "",
            "namespace Acme { function send() {} }",
            |file| {
                file.declare(DeclarationKind::Function, "function send() {}", "send")
                    .module = vec!["Acme".to_owned()];
            },
        )
        .file("src/ask.php", "Acme", text, |file| {
            let own = imported(namespace("Acme"), "send");
            caller(file, text, "ask", "send", Target::Path(own));
        })
        .graph();
    assert_eq!(
        graph.told("src/ask.php", text, "send"),
        told(&["proven src/all.php#Acme::send()"], &[])
    );
}

#[test]
fn a_name_that_leads_to_a_file_leaves_no_gap_and_names_no_definition() {
    let graph = modules()
        .file("src/ask.rs", "src::ask", "use a; use z;", |file| {
            for (piece, name) in [("use a;", "a"), ("use z;", "z")] {
                let module = Target::Path(imported(tree("src"), name));
                file.refer(ReferenceRole::Import, piece, name, module);
            }
        })
        .graph();
    assert_eq!(graph.told("src/ask.rs", "use a;", "a"), told(&[], &[]));
    assert_eq!(
        graph.told("src/ask.rs", "use z;", "z"),
        told(&[], &[GapReason::UnresolvedName])
    );
}

#[test]
fn a_page_of_names_that_was_cut_never_gives_the_only_one() {
    let crowd = (0..600).fold(modules(), |all, number| {
        let (at, module) = (format!("web/m{number}.rs"), format!("web::m{number}"));
        all.file(&at, &module, "fn send() {}", sender)
    });
    let (targets, gaps) = asked(crowd, imported(tree("src::a"), "send"));
    assert!(targets.iter().all(|target| target.starts_with("possible")));
    assert_eq!(gaps, [GapReason::SeveralTargets]);
}

#[test]
fn a_name_joins_two_languages_only_where_a_file_is_imported_and_both_share_their_modules() {
    use NameGround::{Import, SameModule};
    let gap = || told(&[], &[GapReason::UnresolvedName]);
    let world = |others: &[&str]| {
        others.iter().fold(Repository::default(), |all, at| {
            all.file(at, "lib::post", "fn send() {}", sender)
        })
    };
    let js = &["lib/post.js", "lib/post.py"][..];
    let all = &["lib/post.js", "lib/post.py", "lib/post.ts"][..];
    for (files, ground, expected) in [
        (js, Import, told(&["proven lib/post.js#send()"], &[])),
        (js, SameModule, gap()),
        (&["lib/post.py"][..], Import, gap()),
        (all, Import, told(&["proven lib/post.ts#send()"], &[])),
    ] {
        let text = "fn ask() { send() }";
        let module: ModuleRef = tree("lib::post");
        let graph = world(files)
            .file("lib/ask.ts", "lib::ask", text, |file| {
                let path = one_of(vec![candidate(module, "send", ground, 0)]);
                caller(file, text, "ask", "send", Target::Path(path));
            })
            .graph();
        assert_eq!(
            graph.told("lib/ask.ts", text, "send"),
            expected,
            "{files:?}"
        );
    }
}

#[test]
fn two_of_one_place_that_differ_by_their_conditions_are_told_as_conditional() {
    let text = "fn stamp() { 1 } fn stamp() { 2 } fn ask() { stamp() }";
    let ask = |second: &[&str]| {
        let graph = Repository::default()
            .file("src/a.rs", "src::a", text, |file| {
                file.declare(DeclarationKind::Function, "fn stamp() { 1 }", "stamp")
                    .conditions = under(&["unix"]);
                file.declare(DeclarationKind::Function, "fn stamp() { 2 }", "stamp")
                    .conditions = under(second);
                let own = candidate(tree("src::a"), "stamp", NameGround::SameFile, 0);
                let target = Target::Path(one_of(vec![own]));
                caller(file, "fn ask() { stamp() }", "ask", "stamp", target);
            })
            .graph();
        graph.told("src/a.rs", "{ stamp() }", "stamp")
    };
    let both = &["possible src/a.rs#stamp()", "possible src/a.rs#stamp()"];
    assert_eq!(ask(&["not(unix)"]), told(both, &[GapReason::Conditional]));
    assert_eq!(
        ask(&["unix"]),
        told(both, &[GapReason::Conditional, GapReason::SeveralTargets])
    );
}
