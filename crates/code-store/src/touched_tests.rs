use std::collections::BTreeSet;

use yw_code_model::facts::{
    Condition, DeclarationKind, FileFacts, FileModule, ModuleRef, NameGround, ReferenceRole,
    Supertype, SupertypeRole, Target,
};
use yw_code_model::fakes::{FactsBuilder, leads_to, segments};
use yw_code_model::gaps::GapReason;
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::reader::{ModuleDigest, SymbolAddressDigest, Used};

use super::touched::{Side, touched};

const TEXT: &str = "use mail::send as go; type Store: Base { size } impl Sender for Store { open } type Last { limit } top hidden";

fn path() -> RelativePath {
    RelativePath::parse("src/a.rs").unwrap()
}

fn module(name: &str) -> FileModule {
    FileModule::Tree(segments(&["src", name]))
}

fn builder(module: FileModule) -> FactsBuilder {
    FactsBuilder::new(Language::rust(), module, TEXT)
}

/// One of everything whose name can be asked for.
fn declare(file: &mut FactsBuilder) {
    let bare = |name: &str| leads_to(ModuleRef::Root(Vec::new()), name, NameGround::SameModule);
    let mail = ModuleRef::Absolute(segments(&["mail"]));
    let import = leads_to(mail, "send", NameGround::Import);
    file.import("use mail::send as go", Some("go"), import);
    let base = file.span("Base");
    let store = file.declare(DeclarationKind::Type, "type Store: Base { size }", "Store");
    store.supertypes.push(Supertype {
        role: SupertypeRole::Extends,
        path: bare("Base"),
        site: yw_code_model::place::Site {
            span: base,
            place: yw_code_model::place::Place {
                line: 1,
                column: base.start + 1,
            },
        },
    });
    file.declare(DeclarationKind::Field, "size", "size");
    let piece = "impl Sender for Store { open }";
    let given = file.declare(DeclarationKind::Implementation, piece, "Store");
    given.target = Some(bare("Store"));
    given.contract = Some(bare("Sender"));
    file.declare(DeclarationKind::Method, "open", "open");
    file.declare(DeclarationKind::Type, "type Last { limit }", "Last");
    file.declare(DeclarationKind::Field, "limit", "limit");
}

fn facts() -> FileFacts {
    let mut file = builder(module("a"));
    declare(&mut file);
    file.build().unwrap()
}

fn names(names: &[&str]) -> impl Iterator<Item = Used> {
    names.iter().map(|name| Used::Name((*name).to_owned()))
}

fn members(qualified: &str) -> Used {
    Used::Members(SymbolAddressDigest::of(&path(), qualified))
}

/// What a whole file touches that comes or goes.
fn everything() -> BTreeSet<Used> {
    let declared = ["Store", "size", "open", "Last", "limit"];
    names(&declared)
        .chain(names(&["Base", "Sender", "send", "go"]))
        .chain(["Base", "Sender"].map(|name| Used::Subtypes(name.to_owned())))
        .chain(["Store", "<Store as Sender>", "Last"].map(members))
        .chain([
            Used::File(path()),
            Used::Module(ModuleDigest::of(&module("a"))),
        ])
        .collect()
}

#[test]
fn a_file_that_comes_or_goes_touches_everything_it_can_be_asked_for() {
    let facts = facts();
    let side = Side {
        facts: &facts,
        conditions: &[],
    };
    assert_eq!(touched(&path(), None, Some(&side)), everything());
    assert_eq!(touched(&path(), Some(&side), None), everything());
}

/// A class may name a variable as its base, and stands under the class that the variable holds then.
#[test]
fn what_may_hold_a_class_of_python_touches_the_name_of_the_class() {
    let text = "Late = far.Store; def typed() -> type[Shelf]: send(); def ask(): Desk(); \
                def pick(): return far.Rack";
    let mut file = FactsBuilder::new(Language::python(), module("a"), text);
    file.declare(DeclarationKind::Constant, "Late = far.Store", "Late");
    let typed = "def typed() -> type[Shelf]: send();";
    file.declare(DeclarationKind::Function, typed, "typed");
    file.declare(DeclarationKind::Function, "def ask(): Desk()", "ask");
    file.declare(
        DeclarationKind::Function,
        "def pick(): return far.Rack",
        "pick",
    );
    for (role, name) in [
        (ReferenceRole::Value, "Store"),
        (ReferenceRole::Type, "Shelf"),
        (ReferenceRole::Call, "send"),
        (ReferenceRole::Call, "Desk"),
        (ReferenceRole::Value, "Rack"),
    ] {
        file.refer(role, name, name, Target::Dynamic);
    }
    let facts = file.build().unwrap();
    let side = Side {
        facts: &facts,
        conditions: &[],
    };
    let used = touched(&path(), None, Some(&side)).into_iter();
    let found: Vec<Used> = used.filter(|used| matches!(used, Used::Name(_))).collect();
    let expected = names(&["Late", "Rack", "Shelf", "Store", "ask", "pick", "typed"]);
    let expected: Vec<Used> = expected.collect();
    assert_eq!(found, expected);
}

#[test]
fn a_condition_from_above_touches_all_that_stands_under_it() {
    let facts = facts();
    let conditions = [Condition::of("unix")];
    let free = Side {
        facts: &facts,
        conditions: &[],
    };
    let bound = Side {
        facts: &facts,
        conditions: &conditions,
    };
    assert_eq!(touched(&path(), Some(&free), Some(&bound)), everything());
}

#[test]
fn a_file_that_becomes_another_module_touches_both() {
    let before = facts();
    let after = FileFacts {
        module: module("b"),
        ..facts()
    };
    let [before, after] = [&before, &after].map(|facts| Side {
        facts,
        conditions: &[],
    });
    let used = touched(&path(), Some(&before), Some(&after));
    for name in ["a", "b"] {
        assert!(used.contains(&Used::Module(ModuleDigest::of(&module(name)))));
    }
}

#[test]
fn a_change_touches_the_module_and_the_members_only_where_they_differ() {
    let before = facts();
    let mut last = facts();
    last.declarations.pop();
    let mut call = builder(module("a"));
    declare(&mut call);
    call.refer(ReferenceRole::Call, "top", "top", Target::Dynamic);
    call.word("hidden");
    let mut gap = builder(module("a"));
    declare(&mut gap);
    gap.gap(GapReason::MacroCall, "top");
    let mut child = builder(module("a"));
    declare(&mut child);
    child.child(ModuleRef::Tree(segments(&["src", "a", "x"])), Vec::new());
    let mut import = facts();
    import.imports.clear();
    let own = Used::Module(ModuleDigest::of(&module("a")));
    for (what, after, of_module, of_members) in [
        ("a member of the last type goes", last, true, vec!["Last"]),
        (
            "a call and a word come",
            call.build().unwrap(),
            false,
            vec![],
        ),
        ("a gap comes", gap.build().unwrap(), true, vec![]),
        ("a child module comes", child.build().unwrap(), true, vec![]),
        ("an import goes", import, true, vec![]),
    ] {
        let [before, after] = [&before, &after].map(|facts| Side {
            facts,
            conditions: &[],
        });
        let used = touched(&path(), Some(&before), Some(&after));
        assert_eq!(used.contains(&own), of_module, "{what}");
        let found: Vec<&Used> = used
            .iter()
            .filter(|used| matches!(used, Used::Members(_)))
            .collect();
        let expected: Vec<Used> = of_members.into_iter().map(members).collect();
        assert_eq!(found, expected.iter().collect::<Vec<_>>(), "{what}");
        assert!(used.contains(&Used::File(path())), "{what}");
    }
}
