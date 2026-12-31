use super::{
    Attribute, DeclarationKind, FactsError, FileFacts, FileModule, LocalId, MOST_FACTS,
    MOST_NAME_BYTES, MOST_TEXT_BYTES, ModuleRef, NameGround, ReferenceRole, Target,
};
use crate::fakes::{FactsBuilder, leads_to, segments};
use crate::gaps::{Gap, GapReason};
use crate::names::{Language, RelativePath, RepositoryId};
use crate::place::{Place, Span};
use crate::terms::{Call, Callee, MOST_TERM_NODES, Origin, Term, TermKind};

const TEXT: &str =
    "struct Shop;\nimpl Shop { fn open(&self) {} }\nfn run(shop: Shop) { shop.open(); }\n";

/// A type, its implementation, the method in that, and a function that calls the method.
fn facts() -> FileFacts {
    let shop = leads_to(
        ModuleRef::Tree(segments(&["src"])),
        "Shop",
        NameGround::SameFile,
    );
    let mut file = FactsBuilder::new(Language::rust(), FileModule::Tree(segments(&["src"])), TEXT);
    file.declare(DeclarationKind::Type, "struct Shop;", "Shop");
    file.declare(
        DeclarationKind::Implementation,
        "impl Shop { fn open(&self) {} }",
        "Shop",
    )
    .target = Some(shop.clone());
    file.declare(DeclarationKind::Method, "fn open(&self) {}", "open");
    file.declare(
        DeclarationKind::Function,
        "fn run(shop: Shop) { shop.open(); }",
        "run",
    );
    let shop = Term::new(
        TermKind::Named {
            path: shop,
            arguments: Vec::new(),
        },
        None,
        Origin::Declared,
    );
    file.local("shop.open()", "shop", shop.clone());
    file.refer(
        ReferenceRole::Call,
        "shop.open()",
        "open",
        Target::Member {
            receiver: shop,
            name: "open".into(),
        },
    );
    file.word("shop");
    file.build().unwrap()
}

#[test]
fn facts_that_do_not_hold_together_are_refused() {
    type Edit = fn(&mut FileFacts);
    let far = Span {
        start: 0,
        end: 9_999,
    };
    let cases: [(&str, Edit, FactsError); 25] = [
        (
            "a declaration under the id of another",
            |it| it.declarations[2].id = LocalId(1),
            FactsError::DeclarationId(2),
        ),
        (
            "a reference under an id that is not its position",
            |it| it.references[0].id = LocalId(4),
            FactsError::ReferenceId(0),
        ),
        (
            "a container that is not there",
            |it| it.declarations[2].container = Some(LocalId(9)),
            FactsError::Container(2),
        ),
        (
            "a container that holds itself",
            |it| it.declarations[1].container = Some(LocalId(1)),
            FactsError::Container(1),
        ),
        (
            "a module as a container",
            |it| {
                it.declarations[1].kind = DeclarationKind::Module;
                it.declarations[1].target = None;
            },
            FactsError::Container(2),
        ),
        (
            "a reference in a declaration that is not there",
            |it| it.references[0].source = Some(LocalId(4)),
            FactsError::Source(0),
        ),
        (
            "an implementation of nothing",
            |it| it.declarations[1].target = None,
            FactsError::Implementation(1),
        ),
        (
            "a contract of something that is no implementation",
            |it| it.declarations[3].contract = it.declarations[1].target.clone(),
            FactsError::Implementation(3),
        ),
        (
            "a name outside its declaration",
            |it| it.declarations[3].site = it.declarations[0].site,
            FactsError::Extent(3),
        ),
        (
            "bytes behind the end of the text",
            |it| it.declarations[3].extent.end = 9_999,
            FactsError::Span(Span {
                start: 45,
                end: 9_999,
            }),
        ),
        (
            "bytes that end before they start",
            |it| it.references[0].site.span = Span { start: 5, end: 4 },
            FactsError::Span(Span { start: 5, end: 4 }),
        ),
        (
            "a term stated behind the end of the text",
            |it| {
                it.locals[0].term.at = Some(Span {
                    start: 0,
                    end: 9_999,
                })
            },
            FactsError::Span(far),
        ),
        (
            "a place that the line starts do not give",
            |it| it.references[0].site.place = Place { line: 1, column: 1 },
            FactsError::Place(Place { line: 1, column: 1 }),
        ),
        (
            "a term of too many parts",
            |it| {
                let part = it.locals[0].term.clone();
                it.locals[0].term.kind = TermKind::Union(vec![part; MOST_TERM_NODES]);
            },
            FactsError::Term,
        ),
        (
            "a name that is too long",
            |it| it.references[0].name = "a".repeat(MOST_NAME_BYTES + 1),
            FactsError::Name,
        ),
        (
            "a type parameter without a name",
            |it| it.declarations[0].generics = vec![String::new()],
            FactsError::Name,
        ),
        (
            "a declaration without a name",
            |it| it.declarations[0].name.clear(),
            FactsError::Name,
        ),
        (
            "an attribute without a name",
            |it| {
                it.declarations[0].attributes = vec![Attribute {
                    name: String::new(),
                    only_fulfils: false,
                }];
            },
            FactsError::Name,
        ),
        (
            "a text that is too long",
            |it| {
                it.gaps.push(Gap {
                    detail: Some("a".repeat(MOST_TEXT_BYTES + 1)),
                    ..Gap::new(GapReason::MacroCall)
                });
            },
            FactsError::Text,
        ),
        (
            "a gap of another file",
            |it| {
                it.gaps.push(Gap {
                    path: Some(RelativePath::parse("src/other.rs").unwrap()),
                    ..Gap::new(GapReason::MacroCall)
                });
            },
            FactsError::Elsewhere,
        ),
        (
            "a gap of another repository",
            |it| {
                it.gaps.push(Gap {
                    repository: Some(RepositoryId::parse("gadgets").unwrap()),
                    ..Gap::new(GapReason::MacroCall)
                });
            },
            FactsError::Elsewhere,
        ),
        (
            "a word that stands there twice",
            |it| it.words.push("shop".into()),
            FactsError::Word(1),
        ),
        (
            "words of a plain text that is not named",
            |it| it.language = Language::text(),
            FactsError::WordsOfText,
        ),
        (
            "words of a source text that a program failed on, which is not named",
            |it| it.gaps.push(Gap::new(GapReason::AdapterFailed)),
            FactsError::WordsOfText,
        ),
        (
            "more facts than are kept of a file",
            |it| it.locals = vec![it.locals[0].clone(); MOST_FACTS],
            FactsError::TooMany(MOST_FACTS + 5),
        ),
    ];
    assert_eq!(facts().check(), Ok(()));
    let mut wrong = Vec::new();
    for (what, edit, expected) in cases {
        let mut broken = facts();
        edit(&mut broken);
        let found = broken.check();
        if found != Err(expected) {
            wrong.push(format!("{what}: {found:?}"));
        }
        // What is wrong is told to people who may not see the words of the file.
        if let Err(error) = found
            && error.to_string().contains("shop")
        {
            wrong.push(format!("{what} quotes the file: {error}"));
        }
    }
    assert_eq!(wrong, [""; 0]);
}

#[test]
fn a_name_inside_a_type_is_held_to_the_same_length() {
    let far = || {
        let module = ModuleRef::Named(vec!["a".repeat(MOST_NAME_BYTES + 1)]);
        leads_to(module, "Shop", NameGround::Import)
    };
    let named = TermKind::Named {
        path: far(),
        arguments: Vec::new(),
    };
    for kind in [
        named,
        TermKind::ResultOf(Call::of(Callee::Path(far()))),
        TermKind::ValueOf(far()),
    ] {
        let mut broken = facts();
        let inner = Term::new(kind.clone(), None, Origin::Declared);
        let outer = TermKind::Awaited(Box::new(inner));
        broken.locals[0].term = Term::new(outer, None, Origin::Declared);
        assert_eq!(broken.check(), Err(FactsError::Name), "{kind:?}");
    }
}
