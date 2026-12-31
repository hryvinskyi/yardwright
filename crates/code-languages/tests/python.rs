//! What the adapter of Python states of a file.
#![cfg(test)]

#[path = "support/facts.rs"]
mod support;

use support::{declared, facts_of, gaps, leads, offset, path, references_at, target, term};
use yw_code_languages::Languages;
use yw_code_model::facts::DeclarationKind::{self, Alias, Constant, Field, Function, Method, Type};
use yw_code_model::facts::Visibility::{Private, Public};
use yw_code_model::facts::{FileFacts, FileModule, ReferenceRole, SupertypeRole};
use yw_code_model::names::Language;

const FILE: &str = "app.py";

fn facts(text: &str) -> FileFacts {
    facts_of(FILE, text.as_bytes())
}

/// Where the first reference at a name leads.
fn leads_from(file: &str, text: &str, mark: &str) -> String {
    let facts = facts_of(file, text.as_bytes());
    let found = references_at(&facts, text, mark);
    let first = found
        .first()
        .unwrap_or_else(|| panic!("no reference at {mark} in {text}"));
    target(&first.target)
}

/// Fails with every row whose answer is not the one that is expected.
fn assert_rows(rows: Vec<(&str, String, &str)>) {
    let wrong: Vec<String> = rows
        .iter()
        .filter(|(_, told, expected)| told != expected)
        .map(|(text, told, expected)| format!("{text}\n  told: {told}\n  expected: {expected}"))
        .collect();
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn a_file_of_python_is_the_module_of_its_path() {
    for (file, expected) in [
        ("src/acme/post.py", "src/acme/post"),
        ("src/acme/__init__.py", "src/acme"),
        ("tools/run.pyw", "tools/run"),
    ] {
        let facts = facts_of(file, b"x = 1\n");
        assert_eq!(facts.language, Language::python());
        let FileModule::Tree(segments) = &facts.module else {
            panic!("{file} is not told by its path");
        };
        assert_eq!(segments.join("/"), expected, "{file}");
    }
    // A stub says again what the file beside it says.
    assert!(
        Languages::standard()
            .of(&path("src/acme/post.pyi"))
            .is_none()
    );
}

#[test]
fn a_declaration_says_what_it_is_who_may_name_it_and_whether_it_can_be_replaced() {
    let text = "\
from typing import TypeAlias, TypeVar

LIMIT = 10
_cache: dict = {}
Alias: TypeAlias = int
type Other = str
T = TypeVar('T')

def send(): pass
async def _fetch(): pass

class Store:
    size = 1
    _secret: int

    def __init__(self):
        self.name = 'a'
        self._own = 1

    def open(self): pass
    def _shut(self): pass
    def __lock(self): pass
    def __len__(self): pass

    class Inner: pass

def outer():
    def inner(): pass
";
    let facts = facts(text);
    let mut told: Vec<_> = facts
        .declarations
        .iter()
        .map(|one| {
            let name = facts.qualified(one.id).unwrap();
            (name, one.kind, one.visibility, one.replaceable)
        })
        .collect();
    let mut expected: Vec<_> = [
        ("LIMIT", Constant, Public, false),
        ("_cache", Constant, Private, false),
        ("Alias", Alias, Public, false),
        ("Other", Alias, Public, false),
        ("T", Constant, Public, false),
        ("send", Function, Public, false),
        ("_fetch", Function, Private, false),
        ("Store", Type, Public, false),
        ("Store::size", Field, Public, true),
        ("Store::_secret", Field, Private, true),
        ("Store::name", Field, Public, true),
        ("Store::_own", Field, Private, true),
        ("Store::__init__", Method, Public, false),
        ("Store::open", Method, Public, true),
        ("Store::_shut", Method, Private, true),
        ("Store::__lock", Method, Private, false),
        ("Store::__len__", Method, Public, true),
        ("Store::Inner", Type, Public, false),
        ("outer", Function, Public, false),
        ("outer::inner", Function, Public, false),
    ]
    .into_iter()
    .map(|(name, kind, visibility, replaceable)| (name.to_owned(), kind, visibility, replaceable))
    .collect();
    told.sort_by(|one, other| one.0.cmp(&other.0));
    expected.sort_by(|one, other| one.0.cmp(&other.0));
    assert_eq!(told, expected);
}

#[test]
fn a_declaration_of_a_file_of_tests_is_marked_as_one() {
    for (file, expected) in [
        ("tests/helpers.py", true),
        ("app/test_post.py", true),
        ("app/post_test.py", true),
        ("app/conftest.py", true),
        ("app/post.py", false),
    ] {
        let facts = facts_of(file, b"def check(): pass\n");
        assert_eq!(declared(&facts, "check").test, expected, "{file}");
    }
}

#[test]
fn all_that_lists_the_names_of_a_module_keeps_the_others_from_a_star() {
    let text = "\
from a import send, shut
from b import *
import c.d as e
__all__ = ['send', 'run', '_kept']

def run(): pass
def other(): pass
def _kept(): pass
def inside():
    from f import g
def swap():
    global shut
    shut = other
";
    let facts = facts(text);
    let visibility = |name| declared(&facts, name).visibility;
    assert_eq!(visibility("run"), Public);
    assert_eq!(visibility("_kept"), Public);
    assert_eq!(visibility("other"), Private);
    let told: Vec<_> = facts
        .imports
        .iter()
        .map(|one| {
            (
                one.name.as_deref(),
                one.exported,
                one.everything,
                leads(&one.path),
            )
        })
        .collect();
    let expected = [
        (Some("send"), true, false, "import abs:a#send"),
        (Some("shut"), false, false, "import abs:a#shut"),
        (None, false, true, "import abs:#b"),
        (Some("e"), false, false, "import abs:c#d"),
        (Some("g"), false, false, "import abs:f#g"),
        // What a function puts in the place of a name is listed no more than the name is.
        (Some("shut"), false, false, "file app#other"),
    ]
    .map(|(name, exported, everything, path)| (name, exported, everything, path.to_owned()));
    assert_eq!(told, expected);
}

#[test]
fn a_module_without_a_list_of_its_names_passes_on_what_does_not_begin_with_an_underscore() {
    let facts = facts(
        "from a import send, _shut, __level__\nimport b.c\ndef run(): pass\ndef __helper__(): pass\n",
    );
    let told: Vec<_> = facts
        .imports
        .iter()
        .map(|one| (one.name.as_deref(), one.exported, leads(&one.path)))
        .collect();
    let expected = [
        (Some("send"), true, "import abs:a#send".to_owned()),
        (Some("_shut"), false, "import abs:a#_shut".to_owned()),
        (
            Some("__level__"),
            false,
            "import abs:a#__level__".to_owned(),
        ),
        (Some("b"), true, "import abs:#b".to_owned()),
    ];
    let visibility = |name| declared(&facts, name).visibility;
    assert_eq!(
        (told, visibility("run"), visibility("__helper__")),
        (expected.into(), Public, Private)
    );
}

#[test]
fn an_import_leads_to_the_module_that_python_would_load() {
    let cases = [
        ("app.py", "import a\na.send()", "send", "import abs:a#send"),
        (
            "app.py",
            "import a.b\na.b.send()",
            "send",
            "import abs:a/b#send",
        ),
        (
            "app.py",
            "import a.b as x\nx.send()",
            "send",
            "import abs:a/b#send",
        ),
        // Only the module that was imported is known to be one.
        (
            "app.py",
            "import a\na.b.send()",
            "send",
            "value abs:a#b . send",
        ),
        (
            "app.py",
            "from a.b import send as deliver\ndeliver()",
            "deliver@2",
            "import abs:a/b#send",
        ),
        (
            "src/acme/app.py",
            "from . import send\nsend()",
            "send@2",
            "import src/acme#send",
        ),
        (
            "src/acme/app.py",
            "from .db import send\nsend()",
            "send@2",
            "import src/acme/db#send",
        ),
        (
            "src/acme/__init__.py",
            "from .db import send\nsend()",
            "send@2",
            "import src/acme/db#send",
        ),
        (
            "src/acme/app.py",
            "from .. import send\nsend()",
            "send@2",
            "import src#send",
        ),
        (
            "app.py",
            "from .. import send\nsend()",
            "send@2",
            "nowhere (send)",
        ),
        (
            "app.py",
            "from a import *\nsend()",
            "send",
            "glob abs:a#send",
        ),
        // What comes later takes the name over, when it has one.
        (
            "app.py",
            "def send(): pass\nfrom a import *\nsend()",
            "send@2",
            "glob abs:a#send or 1:file app#send",
        ),
        (
            "app.py",
            "from a import *\ndef send(): pass\nsend()",
            "send@2",
            "file app#send",
        ),
        (
            "app.py",
            "from a import *\nfrom b import *\nsend()",
            "send",
            "glob abs:b#send or 1:glob abs:a#send",
        ),
        // What runs only sometimes takes over nothing for sure, but where it has run.
        (
            "app.py",
            "try:\n    from fast import *\nexcept ImportError:\n    from slow import *\nsend()",
            "send",
            "glob abs:slow#send if except ImportError or glob abs:fast#send if try",
        ),
        (
            "app.py",
            "def send(): pass\nif FAST:\n    from a import *\nsend()",
            "send@2",
            "glob abs:a#send if if FAST or file app#send",
        ),
        (
            "app.py",
            "from a import *\nif FAST:\n    def send(): pass\nsend()",
            "send@2",
            "glob abs:a#send or file app#send",
        ),
        (
            "app.py",
            "from a import *\nif FAST:\n    def send(): pass\n    send()",
            "send@2",
            "file app#send",
        ),
        (
            "app.py",
            "try:\n    from fast import send\nexcept ImportError:\n    from slow import send\nsend()",
            "send@3",
            "import abs:fast#send or import abs:slow#send",
        ),
        (
            "app.py",
            "def run():\n    from a import send\n    send()",
            "send@2",
            "import abs:a#send",
        ),
    ];
    for (file, text, mark, expected) in cases {
        assert_eq!(leads_from(file, text, mark), expected, "{mark} in {text}");
    }
}

#[test]
fn what_a_module_binds_only_sometimes_says_under_which_condition() {
    let mut wrong = Vec::new();
    for (text, expected) in [
        ("from a import *", vec![]),
        (
            "try:\n    from a import *\nexcept E:\n    pass",
            vec!["try"],
        ),
        (
            "try:\n    pass\nexcept ImportError:\n    from a import *",
            vec!["except ImportError"],
        ),
        ("try:\n    pass\nfinally:\n    from a import *", vec![]),
        (
            "if FAST:\n    pass\nelse:\n    from a import *",
            vec!["else of if FAST"],
        ),
        (
            "if FAST:\n    for one in names:\n        from a import *",
            vec!["if FAST", "for one in names"],
        ),
        (
            "match FAST:\n    case 1:\n        from a import *",
            vec!["case 1"],
        ),
        // A name that is taken in alone is there no more surely than all of them.
        ("if FAST:\n    from a import send", vec!["if FAST"]),
        ("from a import send", vec![]),
        // The value that takes the place of what was imported stands behind it.
        (
            "from a import send\nif FAST:\n    send = make()",
            vec!["if FAST"],
        ),
    ] {
        let facts = facts(&format!("{text}\n"));
        let last = facts.imports.last().unwrap();
        let told: Vec<_> = last.conditions.iter().map(|one| one.as_str()).collect();
        if told != expected {
            wrong.push(format!(
                "{text}\n  told: {told:?}\n  expected: {expected:?}"
            ));
        }
    }
    for (text, expected) in [
        ("def send(): pass", vec![]),
        ("if FAST:\n    def send(): pass", vec!["if FAST"]),
        ("if FAST:\n    class send: pass", vec!["if FAST"]),
        ("if FAST:\n    send = 1", vec!["if FAST"]),
    ] {
        let facts = facts(&format!("{text}\n"));
        let own = &declared(&facts, "send").conditions;
        let told: Vec<_> = own.iter().map(|one| one.as_str()).collect();
        if told != expected {
            wrong.push(format!(
                "{text}\n  told: {told:?}\n  expected: {expected:?}"
            ));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn a_name_that_nothing_binds_leads_nowhere_and_one_of_the_language_is_not_told() {
    let text = "print(len(x))\nthing()\n";
    assert_eq!(leads_from(FILE, text, "thing"), "nowhere (thing)");
    let facts = facts(text);
    assert!(references_at(&facts, text, "print").is_empty());
    assert!(references_at(&facts, text, "len").is_empty());
    let own = "def print(): pass\nprint()\n";
    assert_eq!(leads_from(FILE, own, "print@2"), "file app#print");
}

#[test]
fn a_name_that_a_function_binds_is_its_own_in_all_of_it() {
    // Where the call of each text leads. What a variable holds is not known here.
    let variable = "?UnknownReceiver . __call__";
    let cases = [
        (
            "def send(): pass\ndef run():\n    send()\n    send = None",
            "send@2",
            variable,
        ),
        (
            "def send(): pass\ndef run():\n    global send\n    send()",
            "send@3",
            "file app#send",
        ),
        (
            "def send(): pass\ndef run(send):\n    send()",
            "send@3",
            variable,
        ),
        // The names of a class are not seen by its methods.
        (
            "def send(): pass\nclass C:\n    send = 1\n    def run(self):\n        send()",
            "send@3",
            "file app#send",
        ),
        (
            "def send(): pass\nrows = [send() for send in items]",
            "send@2",
            variable,
        ),
        (
            "def send(): pass\ncall = lambda send: send()",
            "send@3",
            variable,
        ),
        (
            "def run():\n    def send(): pass\n    def go():\n        send()",
            "send@2",
            "file app#send",
        ),
        (
            "def send(): pass\ndef run():\n    def send(): pass\n    send()",
            "send@3",
            "nowhere (send)",
        ),
    ];
    for (text, mark, expected) in cases {
        let facts = facts(text);
        // The use of `__call__` stands at the bracket, right behind the name.
        let name = offset(text, mark);
        let bracket = name + u32::try_from("send".len()).unwrap();
        let told: Vec<_> = facts
            .references
            .iter()
            .filter(|one| [name, bracket].contains(&one.site.span.start))
            .map(|one| target(&one.target))
            .collect();
        assert_eq!(told, [expected], "{text}");
    }
}

/// What every declaration of a qualified name is, and whether its name may stand for something
/// else.
fn all_declared(facts: &FileFacts, qualified: &str) -> Vec<(DeclarationKind, bool)> {
    facts
        .declarations
        .iter()
        .filter(|own| facts.qualified(own.id).as_deref() == Some(qualified))
        .map(|own| (own.kind, own.rebound))
        .collect()
}

#[test]
fn a_function_or_a_class_whose_name_its_file_binds_again_keeps_its_kind_and_is_rebound() {
    for (text, name, kind, rebound) in [
        ("def send(): pass", "send", Function, false),
        (
            "def send(): pass\nsend = wrap(send)",
            "send",
            Function,
            true,
        ),
        ("class Shop: pass\nShop = other", "Shop", Type, true),
        ("def send(): pass\ndel send", "send", Function, true),
        (
            "def send(): pass\ndef swap():\n    global send\n    send = other",
            "send",
            Function,
            true,
        ),
        (
            "def run():\n    def send(): pass\n    def swap():\n        nonlocal send\n        send = other",
            "run::send",
            Function,
            true,
        ),
        // What is imported behind a definition takes the name over, and not what stands before it.
        (
            "def send(): pass\nfrom fast import send",
            "send",
            Function,
            true,
        ),
        (
            "from fast import send\ndef send(): pass",
            "send",
            Function,
            false,
        ),
    ] {
        let facts = facts(&format!("{text}\n"));
        assert_eq!(all_declared(&facts, name), [(kind, rebound)], "{text}");
    }
    // The name still means the declaration, of which the engine knows that it may stand for
    // something else. What is only imported has none here.
    for (text, mark, expected) in [
        (
            "def send(): pass\nsend = wrap(send)\nsend()",
            "send@4",
            "file app#send",
        ),
        (
            "class Shop: pass\nShop = other\nShop()",
            "Shop@3",
            "file app#Shop",
        ),
        (
            "def run():\n    def send(): pass\n    send = wrap(send)\n    send()",
            "send@4",
            "file app#send",
        ),
        (
            "from a import send\nsend = fake\nsend()",
            "send@3",
            "nowhere (send)",
        ),
    ] {
        assert_eq!(leads_from(FILE, text, mark), expected, "{text}");
    }
    let text = "def send() -> int: pass\nsend = wrap(send)\n";
    assert_eq!(term(&declared(&facts(text), "send").result), "int");
}

#[test]
fn a_member_of_a_class_that_is_given_another_value_in_or_through_it_is_rebound() {
    let store = "class Store:\n    def open(self) -> int: pass\n    class Part: pass\n";
    for (more, name, kind, rebound) in [
        ("Store.open = fake", "Store::open", Method, true),
        ("del Store.open", "Store::open", Method, true),
        ("delattr(Store, 'open')", "Store::open", Method, true),
        ("setattr(Store, 'open', fake)", "Store::open", Method, true),
        ("    open = fake", "Store::open", Method, true),
        (
            "    def swap(self):\n        self.open = fake",
            "Store::open",
            Method,
            true,
        ),
        (
            "def swap(store: Store):\n    store.open = fake",
            "Store::open",
            Method,
            true,
        ),
        (
            "def swap():\n    store = Store()\n    store.open = fake",
            "Store::open",
            Method,
            true,
        ),
        ("Store.Part = fake", "Store::Part", Type, true),
        (
            "    def swap(self):\n        type(self).open: Callable = fake",
            "Store::open",
            Method,
            true,
        ),
        (
            "    def swap(self):\n        type(self).open = fake",
            "Store::open",
            Method,
            true,
        ),
        (
            "    def swap(self):\n        self.__class__.open = fake",
            "Store::open",
            Method,
            true,
        ),
        (
            "    def swap(self):\n        setattr(type(self), 'open', fake)",
            "Store::open",
            Method,
            true,
        ),
        (
            "    @classmethod\n    def swap(cls):\n        cls.open = fake",
            "Store::open",
            Method,
            true,
        ),
        // Nothing says that this is a store.
        (
            "def swap(other):\n    other.open = fake",
            "Store::open",
            Method,
            false,
        ),
    ] {
        let facts = facts(&format!("{store}{more}\n"));
        assert_eq!(all_declared(&facts, name), [(kind, rebound)], "{more}");
    }
    let text = format!("{store}Store.open = fake\n");
    assert_eq!(term(&declared(&facts(&text), "Store::open").result), "int");
    // The grammar takes this line for an alias of a type, which Python does not.
    let text = format!("{store}    def swap(self):\n        type(self).open = fake\n");
    let through_the_class = facts(&text);
    let mut declarations = through_the_class.declarations.iter();
    assert!(declarations.all(|own| own.kind != Alias));
    let read = references_at(&through_the_class, &text, "fake");
    assert_eq!(read[0].role, ReferenceRole::Value);
}

#[test]
fn a_property_is_rebound_by_what_is_written_through_its_class() {
    let store = "class Store:\n    @property\n    def size(self): pass\n";
    for (more, rebound) in [
        ("Store.size = 5", true),
        ("    def grow(self):\n        type(self).size = 5", true),
        // Its own function takes what an object is given.
        ("    def grow(self):\n        self.size = 5", false),
        ("def grow(store: Store):\n    store.size = 5", false),
    ] {
        let facts = facts(&format!("{store}{more}\n"));
        assert_eq!(
            all_declared(&facts, "Store::size"),
            [(Field, rebound)],
            "{more}"
        );
    }
}

#[test]
fn an_attribute_that_an_object_may_not_be_given_stands_for_what_a_class_above_may_have() {
    let constructor = |body: &str| format!("    def __init__(self):\n        {body}");
    let sometimes = constructor("if fast:\n            self.go = one");
    for (bases, body, rebound) in [
        ("Base", sometimes.clone(), true),
        // Nothing above has a member of any name.
        ("", sometimes.clone(), false),
        ("ABC, Protocol, Generic[T], object", sometimes, false),
        ("Base", constructor("self.go = one"), false),
        ("Base", constructor("self.stop, self.go = one, two"), false),
        (
            "Base",
            constructor(
                "if a:\n            self.go = one\n        elif b:\n            self.go = two\n        else:\n            self.go = three",
            ),
            false,
        ),
        (
            "Base",
            constructor(
                "if a:\n            self.go = one\n        elif b:\n            self.go = two",
            ),
            true,
        ),
        (
            "Base",
            constructor("with lock:\n            self.go = one"),
            false,
        ),
        (
            "Base",
            constructor(
                "try:\n            self.go = one\n        except Error:\n            self.go = two",
            ),
            false,
        ),
        (
            "Base",
            constructor("try:\n            self.go = one\n        except Error:\n            pass"),
            true,
        ),
        (
            "Base",
            constructor("try:\n            run()\n        finally:\n            self.go = one"),
            false,
        ),
        // What it passes over is left behind where an error is put down.
        (
            "Base",
            constructor("with suppress(Error):\n            self.go = one"),
            true,
        ),
        (
            "Base",
            constructor("for one in rows:\n            self.go = one"),
            true,
        ),
        (
            "Base",
            constructor("if done:\n            return\n        self.go = one"),
            true,
        ),
        ("Base", "    go = stand".to_owned(), false),
        // An annotation alone gives no value.
        ("Base", "    go: Callable".to_owned(), true),
    ] {
        let text = format!(
            "from abc import ABC\nfrom typing import Generic, Protocol\nclass Own({bases}):\n{body}\n"
        );
        assert_eq!(
            all_declared(&facts(&text), "Own::go"),
            [(Field, rebound)],
            "{text}"
        );
    }
}

#[test]
fn what_another_method_gives_an_object_stands_before_what_a_class_above_may_have() {
    let mute = |body: &str| format!("    def mute(self, other):\n        {body}");
    let declared_and_rebound = [(Field, true)];
    let none: [(DeclarationKind, bool); 0] = [];
    for (bases, body, expected) in [
        (
            "Base",
            mute("self.send = noop"),
            declared_and_rebound.as_slice(),
        ),
        (
            "Base",
            mute("setattr(self, 'send', noop)"),
            declared_and_rebound.as_slice(),
        ),
        (
            "Base",
            mute("for self.send in rows: pass"),
            declared_and_rebound.as_slice(),
        ),
        // A function inside the method writes into the same object.
        (
            "Base",
            mute("def later():\n            self.send = noop"),
            declared_and_rebound.as_slice(),
        ),
        (
            "Base",
            "    def __init__(self):\n        setattr(self, 'send', noop)".to_owned(),
            declared_and_rebound.as_slice(),
        ),
        // Nothing above has a member of any name.
        ("", mute("self.send = noop"), none.as_slice()),
        // Nothing is given to the object.
        ("Base", mute("del self.send"), none.as_slice()),
        ("Base", mute("self.send += 1"), none.as_slice()),
        ("Base", mute("other.send = noop"), none.as_slice()),
        (
            "Base",
            mute("def later(self):\n            self.send = noop"),
            none.as_slice(),
        ),
        // The class has a method or an attribute of the name itself.
        (
            "Base",
            format!("    def send(self): pass\n{}", mute("self.send = noop")),
            [(Method, true)].as_slice(),
        ),
        (
            "Base",
            format!(
                "    def __init__(self):\n        self.send = one\n{}",
                mute("self.send = noop")
            ),
            [(Field, false)].as_slice(),
        ),
    ] {
        let text = format!("class Own({bases}):\n{body}\n");
        assert_eq!(all_declared(&facts(&text), "Own::send"), expected, "{text}");
    }
    // Its type is what the file gives it, and no annotation of one method states it firmly.
    let text = "class Own(Base):\n    def grow(self):\n        self.size: int = 1\n";
    assert_eq!(term(&declared(&facts(text), "Own::size").result), "int^");
}

#[test]
fn what_the_constructor_gives_an_object_stands_beside_the_method_of_that_name() {
    let held = [(Field, false), (Method, false)];
    let lost = [(Method, true)];
    for (constructor, expected) in [
        ("self.go = other", held.as_slice()),
        ("self.stop = self.go = other", held.as_slice()),
        (
            "if fast:\n            self.go = one\n        else:\n            self.go = two",
            held.as_slice(),
        ),
        // The method is what runs on the ways that pass the assignment by.
        ("if fast:\n            self.go = other", lost.as_slice()),
        (
            "if done:\n            return\n        self.go = other",
            lost.as_slice(),
        ),
        // No attribute of the object comes of these.
        ("del self.go", lost.as_slice()),
        ("setattr(self, 'go', other)", lost.as_slice()),
        ("for self.go in rows: pass", lost.as_slice()),
    ] {
        let text = format!(
            "class Store:\n    def __init__(self):\n        {constructor}\n    def go(self): pass\n"
        );
        assert_eq!(
            all_declared(&facts(&text), "Store::go"),
            expected,
            "{constructor}"
        );
    }
    // A method of a class above is hidden by the attribute, and stands for what it stood for.
    let text = "class Base:\n    def go(self): pass\nclass Own(Base):\n    def __init__(self):\n        self.go = other\n";
    let facts_of_both = facts(text);
    assert_eq!(all_declared(&facts_of_both, "Base::go"), [(Method, false)]);
    assert_eq!(all_declared(&facts_of_both, "Own::go"), [(Field, false)]);
    // A property is written to by its own function, which makes no second attribute.
    let text = "class C:\n    def __init__(self):\n        self.size = 1\n    @property\n    def size(self): pass\n";
    assert_eq!(all_declared(&facts(text), "C::size"), [(Field, false)]);
}

#[test]
fn a_decorator_that_is_not_known_to_keep_what_it_is_given_rebinds_it() {
    for (text, name, kind, rebound) in [
        ("@task\ndef send() -> int: pass", "send", Function, true),
        ("@task\nclass Shop: pass", "Shop", Type, true),
        (
            "class C:\n    @task\n    def go(self): pass",
            "C::go",
            Method,
            true,
        ),
        (
            "class C:\n    @property\n    def size(self): pass\n    @size.setter\n    @task\n    def size(self, value): pass",
            "C::size",
            Field,
            true,
        ),
        (
            "import functools\n@functools.lru_cache\ndef keep(): pass",
            "keep",
            Function,
            false,
        ),
    ] {
        let facts = facts(&format!("{text}\n"));
        assert_eq!(all_declared(&facts, name), [(kind, rebound)], "{text}");
    }
    let text = "@task\ndef send() -> int: pass\n";
    assert_eq!(term(&declared(&facts(text), "send").result), "int");
}

#[test]
fn a_check_against_a_class_whose_name_is_bound_again_says_nothing_of_the_value() {
    let shop = "class Shop:\n    def open(self): pass\nShop = other\n";
    for body in [
        "if isinstance(x, Shop):\n        x.open()",
        "try:\n        run()\n    except Shop as x:\n        x.open()",
    ] {
        let text = format!("{shop}def f(x):\n    {body}\n");
        assert_eq!(
            leads_from(FILE, &text, "open@2"),
            "?UnknownReceiver . open",
            "{body}"
        );
    }
}

#[test]
fn a_patched_module_leaves_a_gap_and_its_name_leads_nowhere() {
    let text = "import db\ndb.connect = fake\ndb.connect()\n";
    let facts = facts(text);
    assert_eq!(gaps(&facts, text), ["DynamicRegistration db.connect"]);
    let called = references_at(&facts, text, "connect@2");
    assert_eq!(target(&called[0].target), "?DynamicRegistration . connect");
    for read in ["x.go", "getattr(x, 'go')"] {
        let class = format!("from a import C\nC.go = fake\ndef f():\n    x = C()\n    {read}()\n");
        let to = leads_from(FILE, &class, "go@2");
        assert_eq!(to, "?DynamicRegistration . go", "{read}");
    }
    // A search for what the class is given still finds this file.
    let given = facts_of(FILE, b"from a import C\nC.go = fake\n");
    assert_eq!(given.words, ["go"]);
}

#[test]
fn a_property_is_a_field_of_what_its_function_gives() {
    for decorator in ["property", "cached_property"] {
        let text = format!(
            "from functools import cached_property\nclass C:\n    @{decorator}\n    def size(self) -> int:\n        return 1\n"
        );
        let facts = facts(&text);
        let own = declared(&facts, "C::size");
        assert_eq!(own.kind, Field, "{decorator}");
        assert_eq!(term(&own.result), "int", "{decorator}");
    }
    let text = "\
class C:
    @property
    def size(self) -> int:
        return self._size

    @size.setter
    def size(self, value):
        self.check(value)
";
    let facts = facts(text);
    let sizes: Vec<_> = facts
        .declarations
        .iter()
        .filter(|one| one.name == "size")
        .collect();
    assert_eq!(sizes.len(), 1);
    let used = references_at(&facts, text, "check");
    assert_eq!(used[0].source, Some(sizes[0].id));
    // What is written through the property is not what it is read as.
    let written = format!("{text}\n    def __init__(self):\n        self.size = 'a'\n");
    let facts = facts_of(FILE, written.as_bytes());
    assert_eq!(term(&declared(&facts, "C::size").result), "int");
}

#[test]
fn overload_signatures_and_their_implementation_are_one_declaration() {
    let text = "\
from typing import overload

@overload
def get(x: int) -> str: ...
@overload
def get(x: str) -> bytes: ...
def get(x) -> int:
    return make(x)
";
    let facts = facts(text);
    let own: Vec<_> = facts
        .declarations
        .iter()
        .filter(|one| one.name == "get")
        .collect();
    assert_eq!(own.len(), 1);
    assert_eq!(term(&own[0].result), "int");
    assert!(gaps(&facts, text).is_empty());
}

#[test]
fn an_annotation_states_the_type_of_what_it_stands_at() {
    let start = "\
from typing import Annotated, Any, Callable, Optional, TypeVar, Union, cast
from .db import Db
import a.b
class Store: pass
T = TypeVar('T', bound=Store)
";
    for (written, expected) in [
        ("Store", "app#Store"),
        ("'Store'", "app#Store"),
        ("\"list[Store] | None\"", "(list<app#Store> | null)"),
        ("Store | None", "(app#Store | null)"),
        ("Optional[Store]", "(app#Store | null)"),
        ("Union[Store, Db]", "(app#Store | db#Db)"),
        ("list[Store]", "list<app#Store>"),
        ("dict[str, Store]", "dict<str, app#Store>"),
        ("int", "int"),
        ("None", "null"),
        ("Any", "?UnknownReceiver"),
        ("Callable[[int], Store]", "fn -> app#Store"),
        ("T", "(T: app#Store)"),
        ("a.b.C", "abs:a/b#C"),
        ("Annotated[Store, 'x']", "app#Store"),
        ("type[Store]", "class app#Store"),
    ] {
        let text = format!("{start}def run(x: {written}): pass\n");
        let facts = facts(&text);
        let own = declared(&facts, "run");
        assert_eq!(term(&own.parameters[0].term), expected, "{written}");
    }
}

#[test]
fn the_name_of_a_class_in_a_quoted_annotation_is_a_use_of_it() {
    let text = "class Store: pass\ndef run(x: 'list[Store]'): pass\n";
    let facts = facts(text);
    let used = references_at(&facts, text, "Store@2");
    assert_eq!(used[0].role, ReferenceRole::Type);
    assert_eq!(target(&used[0].target), "file app#Store");
}

/// The uses that a file states behind an offset, in the order of the text, each as what is named and how.
fn uses_behind(facts: &FileFacts, offset: usize) -> String {
    let behind = facts.references.iter();
    let behind = behind.filter(|one| one.site.span.start as usize >= offset);
    let told: Vec<_> = behind
        .map(|one| format!("{} {:?}", one.name, one.role))
        .collect();
    told.join(", ")
}

#[test]
fn every_name_in_an_annotation_is_a_use_once_also_where_no_type_is_known() {
    let start = "\
from typing import Annotated, Any, Callable, Concatenate, Deque, Literal, ParamSpec, TypeVar
import limits
from .db import Db, Kind, field, session
class Store: pass
P = ParamSpec('P')
T = TypeVar('T')
";
    let rows = [
        // A type of the library of which no more is known than its name.
        ("Deque[Store]", "Store Type"),
        (
            "Callable[Concatenate[Store, P], Any]",
            "Store Type, P Value",
        ),
        ("Db[[Store], int]", "Db Type, Store Type"),
        ("list[T]", "T Value"),
        ("Db.Row", "Db Value, Row Type"),
        // What stands behind the type is no type, and is read as the value of a parameter is.
        (
            "Annotated[Store, field(session)]",
            "Store Type, field Call, session Value",
        ),
        (
            "Annotated[int, field(gt=limits.LOWEST)]",
            "field Call, limits Value, LOWEST Value",
        ),
        (
            "Annotated[int, lambda field: field(session)]",
            "__call__ Call, session Value",
        ),
        (
            "Annotated[int, [field(session) for session in Kind]]",
            "field Call, Kind Value",
        ),
        // A text there names nothing.
        ("Literal[Kind.SMALL, 'Store']", "Kind Value, SMALL Value"),
    ];
    let told = rows.iter().flat_map(|(written, expected)| {
        // In a string it says the same.
        [(*written).to_owned(), format!("\"{written}\"")].map(|written| {
            let whole = format!("{start}def run(x: {written}): pass\n");
            let facts = facts(&whole);
            assert_eq!(gaps(&facts, &whole), [""; 0], "{written}");
            (written, uses_behind(&facts, start.len()), *expected)
        })
    });
    let told: Vec<_> = told.collect();
    let told = told.iter();
    let told = told.map(|(written, told, expected)| (written.as_str(), told.clone(), *expected));
    assert_rows(told.collect());

    let rows = [
        ("def run[U: Store](x: U): pass", "Store Type"),
        ("type Some[U: Store] = list[U]", "Store Type"),
        ("class Shelf(Generic[T]): pass", "T Value"),
        ("class Shelf(Db.Row): pass", "Db Value, Row Supertype"),
        ("cast('Store', 1)", "cast Call, Store Type"),
    ];
    let start = format!("from typing import Generic, cast\n{start}");
    let told = rows.map(|(text, expected)| {
        let facts = facts(&format!("{start}{text}\n"));
        (text, uses_behind(&facts, start.len()), expected)
    });
    assert_rows(told.into());
}

#[test]
fn an_annotation_that_cannot_be_read_leaves_a_gap_where_it_stands() {
    for written in ["'no type at all'", "'Store' 'Other'"] {
        let text = format!("def run(x: {written}): pass\n");
        let facts = facts(&text);
        assert_eq!(gaps(&facts, &text), [format!("GrammarError {written}")]);
    }
}

#[test]
fn a_name_in_an_annotation_means_what_it_means_around_what_is_annotated() {
    let settings = "import abs:acme/config#Settings";
    let own = "nowhere (Row)";
    let rows = [
        (
            "def run(config: config.Settings): pass",
            "Settings",
            settings,
        ),
        (
            "def run() -> config.Settings:\n    config = 1",
            "Settings",
            settings,
        ),
        (
            "class C:\n    config: config.Settings",
            "Settings",
            settings,
        ),
        // A class that the body declares hides the one of the module.
        (
            "class Store: pass\nclass C:\n    class Store: pass\n    store: Store",
            "Store@3",
            "nowhere (Store)",
        ),
        // So does whatever else the body may have made a type of, however it gives it the name.
        (
            "class Row: pass\nclass C:\n    Row = make()\n    row: Row",
            "Row@3",
            own,
        ),
        (
            "class Row: pass\nclass C:\n    Row = X = make()\n    row: Row",
            "Row@3",
            own,
        ),
        (
            "class Row: pass\nclass C:\n    X, Row = make()\n    row: Row",
            "Row@3",
            own,
        ),
        (
            "class Row: pass\nclass C:\n    Row: type[Base] = make()\n    row: Row",
            "Row@3",
            own,
        ),
        (
            "class Row: pass\nclass C:\n    type Row = Base\n    row: Row",
            "Row@3",
            own,
        ),
        (
            "class Row: pass\nclass C:\n    for Row in kinds: pass\n    row: Row",
            "Row@3",
            own,
        ),
        // A type may be taken of a class of the file as of one that is imported.
        (
            "class Shelf:\n    Kind = Base\ndef run(row: Shelf.Kind): pass",
            "Kind@2",
            "import app/Shelf#Kind",
        ),
        // An alias is a type as a class is.
        (
            "type Row = Base\ndef run(row: Row): pass",
            "Row@2",
            "file app#Row",
        ),
        // A field whose value or annotation cannot be a type leaves the name to the module.
        (
            "class C:\n    config = None\n    def run(self, c: config.Settings): pass",
            "Settings",
            settings,
        ),
        (
            "class C:\n    config: config.Settings = make()",
            "Settings",
            settings,
        ),
    ];
    let told = rows.map(|(text, mark, expected)| {
        let whole = format!("from acme import config\n{text}\n");
        (text, leads_from(FILE, &whole, mark), expected)
    });
    assert_rows(told.into());
    // Where nothing tells what holds the type, a search for its name still finds this file.
    let held = "def outer(config):\n    def inner(x: config.Settings): pass\n";
    let words = facts(held).words;
    assert!(words.iter().any(|word| word == "Settings"), "{words:?}");
}

#[test]
fn self_and_the_type_parameters_of_a_class_are_what_they_stand_for() {
    let text = "\
from typing import Generic, Self, TypeVar
T = TypeVar('T')
class Shelf(Generic[T]):
    def me(self) -> Self: ...
    def get(self) -> T: ...
class Bag[U]:
    def get(self) -> U: ...
";
    let facts = facts(text);
    assert_eq!(declared(&facts, "Shelf").generics, ["T"]);
    assert_eq!(declared(&facts, "Bag").generics, ["U"]);
    assert_eq!(term(&declared(&facts, "Shelf::me").result), "this");
    assert_eq!(term(&declared(&facts, "Shelf::get").result), "(T: )");
    assert_eq!(term(&declared(&facts, "Bag::get").result), "(U: )");
}

#[test]
fn a_class_stands_under_its_bases_in_their_order() {
    let text = "from a import Base\nclass Mixin: pass\nclass C(Base, Mixin, metaclass=M): pass\n";
    let facts = facts(text);
    let told: Vec<_> = declared(&facts, "C")
        .supertypes
        .iter()
        .map(|one| (one.role, leads(&one.path)))
        .collect();
    let expected = [
        (SupertypeRole::Extends, "import abs:a#Base".to_owned()),
        (SupertypeRole::Extends, "file app#Mixin".to_owned()),
    ];
    assert_eq!(told, expected);
}

#[test]
fn a_reference_says_which_declaration_holds_it() {
    let text = "\
go()

class C:
    size = go()

    def run(self):
        go()
";
    let facts = facts(text);
    let holder = |mark| {
        let own = references_at(&facts, text, mark)[0].source;
        own.map(|own| facts.qualified(own).unwrap())
    };
    assert_eq!(holder("go"), None);
    assert_eq!(holder("go@2").as_deref(), Some("C::size"));
    assert_eq!(holder("go@3").as_deref(), Some("C::run"));
}

#[test]
fn an_expression_gives_what_python_gives() {
    let start = "\
from typing import Callable, cast
from .db import Shelf, Finder, Store, make
async def run(shelves: list[Shelf], finder: Finder, anything):
";
    // The variable is read where the mark says, which is behind what gives it its value.
    let rows = [
        ("x = Store()\n    x", "x@2", "db#Store()"),
        ("x = finder.find()\n    x", "x@2", "db#Finder.find()"),
        ("x = finder.store\n    x", "x@2", "db#Finder.store"),
        ("x = await make()\n    x", "x@2", "await db#make()"),
        ("x = cast(Store, anything)\n    x", "x@2", "db#Store~"),
        // Nothing but the cast speaks for what is taken out of it either.
        (
            "x = cast('dict[str, list[Store]]', anything)['k'][0]\n    x",
            "x@2",
            "db#Store~",
        ),
        (
            "x = cast('Store | None', anything)\n    x",
            "x@2",
            "(db#Store~ | null~)~",
        ),
        (
            "x = cast(type[Store], anything)()\n    x",
            "x@2",
            "db#Store~",
        ),
        (
            "x = cast(Callable[[], Store], anything)()\n    x",
            "x@2",
            "db#Store~",
        ),
        ("x: Finder = make()\n    x", "x@2", "db#Finder"),
        (
            "with Store() as x:\n        x",
            "x@2",
            "db#Store().__enter__()",
        ),
        (
            "async with Store() as x:\n        x",
            "x@2",
            "await db#Store().__aenter__()",
        ),
        ("for x in shelves:\n        x", "x@2", "db#Shelf"),
        (
            "for x in finder.all():\n        x",
            "x@2",
            "each db#Finder.all()",
        ),
        ("[x.go() for x in shelves]", "x", "db#Shelf"),
        ("x = 'a'\n    x", "x@2", "str"),
        ("x = None\n    x", "x@2", "null"),
        ("x = [Store()]\n    x", "x@2", "list<db#Store()>"),
        ("x, y = Store(), 1\n    x", "x@2", "db#Store()"),
        (
            "if (x := Store()):\n        x",
            "x@2",
            "(db#Store() - null)",
        ),
    ];
    let told = rows.map(|(body, mark, expected)| {
        let text = format!("{start}    {body}\n");
        let at = u32::try_from(start.len() + 4).unwrap() + offset(body, mark);
        let facts = facts_of("app.py", text.as_bytes());
        let found = facts
            .locals
            .iter()
            .find(|local| local.site.span.start == at)
            .unwrap_or_else(|| panic!("no variable at {mark} in {body}"));
        (body, term(&found.term), expected)
    });
    assert_rows(told.into());
}

#[test]
fn a_result_is_what_is_annotated_and_else_what_is_returned() {
    for (text, expected) in [
        ("def f() -> Store: ...", "app#Store"),
        ("async def f() -> Store: ...", "Coroutine<app#Store>"),
        ("def f():\n    return Store()", "app#Store()^"),
        ("class C:\n    def f(self):\n        return self", "this^"),
        (
            "def f(x):\n    if x:\n        return 'a'\n    return None",
            "(str | null)^",
        ),
        // What a generator gives is not what it returns.
        ("def f():\n    yield 1", "?UnknownReceiver"),
    ] {
        let facts = facts(&format!("class Store: pass\n{text}\n"));
        let name = if text.contains("class C") {
            "C::f"
        } else {
            "f"
        };
        assert_eq!(term(&declared(&facts, name).result), expected, "{text}");
    }
}

#[test]
fn a_name_that_a_module_or_a_class_holds_has_the_type_of_what_states_it() {
    let start = "class Store: pass\ndef make() -> Store: ...\n";
    for (text, name, expected) in [
        ("n: Store = make()", "n", "app#Store"),
        // What an annotation states holds for every value that follows.
        ("n: Store = make()\nn = other()", "n", "app#Store"),
        ("n = Store()", "n", "app#Store()^"),
        ("n = 1\nn = 2", "n", "?UnknownReceiver"),
        ("n = Store()\ndel n", "n", "?UnknownReceiver"),
        ("n = -1", "n", "int^"),
        // Whatever an attribute is given counts, also what nothing is told of.
        (
            "class C:\n    def __init__(self):\n        self.n = Store()\n    def put(self, v):\n        self.n = -v",
            "C::n",
            "(app#Store() | ?UnknownReceiver)^",
        ),
        // Counting on keeps a type of the language; of a class nobody knows what it makes.
        (
            "class C:\n    def __init__(self):\n        self.n = 0\n    def put(self):\n        self.n += 1",
            "C::n",
            "int^",
        ),
        (
            "class C:\n    def __init__(self):\n        self.n = Store()\n    def put(self):\n        self.n += 1",
            "C::n",
            "(app#Store() | ?UnknownReceiver)^",
        ),
        (
            "n = 1\ndef f():\n    global n\n    n = Store()",
            "n",
            "?UnknownReceiver",
        ),
        (
            "class C:\n    def __init__(self, s: Store):\n        self.n = s",
            "C::n",
            "app#Store",
        ),
        ("class C:\n    n: Store", "C::n", "app#Store"),
        (
            "class C:\n    def __init__(self, s: Store):\n        self.n = s\n    def put(self):\n        self.n = None",
            "C::n",
            "(app#Store | null)^",
        ),
        (
            "class C:\n    def __init__(self):\n        self.n = Store()",
            "C::n",
            "app#Store()^",
        ),
        // Written by its name, the attribute holds that too.
        (
            "class C:\n    def __init__(self):\n        self.n = Store()\n    def put(self, v):\n        setattr(self, 'n', v)",
            "C::n",
            "(app#Store() | ?UnknownReceiver)^",
        ),
    ] {
        let facts = facts(&format!("{start}{text}\n"));
        assert_eq!(term(&declared(&facts, name).result), expected, "{text}");
    }
}

#[test]
fn what_a_check_says_is_told_where_it_holds() {
    let start = "from .db import A, B\ndef run(a: A | None, b: A | B):\n";
    let not_null = "((db#A | null) - null)";
    let rows = [
        ("if a is None:\n        return\n    a", "a@2", not_null),
        ("if a is not None:\n        a", "a@2", not_null),
        ("if a != None:\n        a", "a@2", not_null),
        ("if a:\n        a", "a@2", not_null),
        ("if not a:\n        return\n    a", "a@2", not_null),
        (
            "if isinstance(b, B):\n        b",
            "b@2",
            "((db#A | db#B) & db#B)",
        ),
        (
            "if isinstance(b, B):\n        return\n    b",
            "b@2",
            "((db#A | db#B) - db#B)",
        ),
        ("a and a.go()", "a@2", not_null),
        ("a is None or a.go()", "a@2", not_null),
        ("x = a.go() if a is not None else None", "a", not_null),
        ("[a.go() for _ in b if a]", "a", not_null),
        ("while a is not None:\n        a", "a@2", not_null),
        // Nothing that runs meanwhile gives a variable another value.
        (
            "if a is None:\n        return\n    b.go()\n    a",
            "a@2",
            not_null,
        ),
        // What was checked before a name is given another value says nothing of that value.
        (
            "if isinstance(b, A) and (b := B()):\n        b",
            "b@3",
            "((db#B() | db#A | db#B) - null)",
        ),
        (
            "if isinstance(b, A) and use(b := B()):\n        b",
            "b@3",
            "(db#B() | db#A | db#B)",
        ),
        (
            "if isinstance(b, B):\n        pass\n    elif (b := B()):\n        pass\n    else:\n        b",
            "b@3",
            "(db#A | db#B | ?UnknownReceiver)",
        ),
        (
            "if isinstance(b, B):\n        return\n    elif (b := B()):\n        return\n    b",
            "b@3",
            "(db#A | db#B | ?UnknownReceiver)",
        ),
        // The guard of a `case` and the expression of an `except` ran on the ways behind them too.
        (
            "match a:\n        case 1 if (b := B()):\n            return\n    b",
            "b@2",
            "(db#A | db#B | ?UnknownReceiver)",
        ),
        (
            "match a:\n        case 1 if (b := B()):\n            return\n        case _:\n            b",
            "b@2",
            "(db#A | db#B | ?UnknownReceiver)",
        ),
        (
            "match a:\n        case b if a:\n            return\n    b",
            "b@2",
            "(db#A | db#B | ?UnknownReceiver)",
        ),
        (
            "try:\n        a\n    except (b := B()):\n        return\n    except KeyError:\n        b",
            "b@2",
            "(db#A | db#B | ?UnknownReceiver)",
        ),
        // The body of a plain `except` runs before no other clause.
        (
            "try:\n        a\n    except KeyError:\n        b = None\n    except ValueError:\n        b",
            "b@2",
            "(db#A | db#B)",
        ),
        // Of `except*` a later clause may run behind the body of an earlier one.
        (
            "try:\n        a\n    except* A:\n        b = B()\n    except* B:\n        b",
            "b@2",
            "(db#A | db#B | ?UnknownReceiver)",
        ),
        // The body ran in the rounds before, and a loop inside does not make the check again.
        (
            "[(b.go(), (b := B())) for x in a if isinstance(b, A) for y in x]",
            "b",
            "(db#A | db#B | ?UnknownReceiver)",
        ),
        (
            "[y.go() for y in a if isinstance(y, A) for y in b]",
            "y",
            "each (db#A | db#B)",
        ),
        // A target that is read may have been given its value by the one before it.
        (
            "for b.size in a:\n        b = B()",
            "b",
            "(db#A | db#B | ?UnknownReceiver)",
        ),
        (
            "with a as (b, b.size):\n        pass",
            "b@2",
            "(db#A | db#B | ?UnknownReceiver)",
        ),
        (
            "b, b.size = B(), 1",
            "b@2",
            "(db#A | db#B | ?UnknownReceiver)",
        ),
        (
            "b = b.size = B()",
            "b@2",
            "(db#A | db#B | ?UnknownReceiver)",
        ),
        // A target that reads none of the names which its statement gives values takes nothing away.
        ("a.size = b = b.go()", "b@2", "(db#A | db#B)"),
        (
            "for a.size in b.go():\n        b = None",
            "b",
            "(db#A | db#B)",
        ),
        ("with (b := B()) as a.size:\n        b", "b@2", "db#B()"),
        // These conditions run before what stands to the left of them.
        (
            "b.go() if (b := B()) else None",
            "b",
            "((db#A | db#B | ?UnknownReceiver) - null)",
        ),
        (
            "[b.go() for _ in a if (b := B())]",
            "b",
            "((db#A | db#B | ?UnknownReceiver) - null)",
        ),
        // Where the ways meet, what was checked on one of them says nothing.
        ("if a is None:\n        pass\n    a", "a@2", "(db#A | null)"),
    ];
    let told = rows.map(|(body, mark, expected)| {
        let text = format!("{start}    {body}\n");
        let at = u32::try_from(start.len() + 4).unwrap() + offset(body, mark);
        let facts = facts(&text);
        let found = facts
            .locals
            .iter()
            .find(|local| local.site.span.start == at)
            .unwrap_or_else(|| panic!("no variable at {mark} in {body}"));
        (body, term(&found.term), expected)
    });
    assert_rows(told.into());
}

#[test]
fn a_check_of_an_attribute_adds_a_type_that_it_may_be_of_and_takes_none_away() {
    // What one method checks says nothing in another one.
    let start = "\
from .db import A, B, Db
class C(Up):
    def __init__(self, db: A | B | None):
        self.db = db

    def look(self):
        assert isinstance(self.db, B)

    async def run(self, u):
";
    let stated = "this.db . open";
    let added = "(this.db | (this.db & db#A~)) . open";
    let given = "(this.db | (this.db & db#Db()~)) . open";
    let is_a = "if not isinstance(self.db, A):\n            return\n        ";
    let rows = [
        // The check in each place where a condition may stand.
        (
            "",
            "if isinstance(self.db, A):\n            self.db.open()",
            added,
        ),
        (
            "",
            "if u:\n            pass\n        elif isinstance(self.db, A):\n            self.db.open()",
            added,
        ),
        (
            "",
            "while isinstance(self.db, A):\n            self.db.open()",
            added,
        ),
        ("", "isinstance(self.db, A) and self.db.open()", added),
        (
            "",
            "self.db.open() if isinstance(self.db, A) else None",
            added,
        ),
        (
            "",
            "[self.db.open() for _ in u if isinstance(self.db, A)]",
            added,
        ),
        (
            "",
            "assert isinstance(self.db, A)\n        self.db.open()",
            added,
        ),
        (
            "",
            "if isinstance(self.db, (A, B)):\n            self.db.open()",
            "(this.db | (this.db & (db#A | db#B)~)) . open",
        ),
        (
            is_a,
            "if isinstance(self.db, B):\n            self.db.open()",
            "(this.db | (this.db & db#A~) | (this.db & db#B~)) . open",
        ),
        // What its class states stays beside it on every way behind the check, whatever runs there.
        (is_a, "self.db.open()", added),
        (
            "",
            "if isinstance(self.db, A):\n            pass\n        else:\n            self.db.open()",
            added,
        ),
        (is_a, "u()\n        self.db.open()", added),
        (is_a, "while u:\n            self.db.open()", added),
        (is_a, "later = lambda: self.db.open()", added),
        (
            is_a,
            "match u:\n            case 1 if u():\n                return\n        self.db.open()",
            added,
        ),
        (
            is_a,
            "try:\n            pass\n        except u():\n            return\n        except KeyError:\n            self.db.open()",
            added,
        ),
        (
            "",
            "[(self.db.open(), u()) for a in u if isinstance(self.db, A) for c in a]",
            added,
        ),
        (is_a, "u.step, self.db.open = 1, 2", added),
        // Before the check nothing is told of it.
        (
            "",
            "self.db.open()\n        assert isinstance(self.db, A)",
            stated,
        ),
        // That it is there says nothing that its class does not.
        (
            "",
            "if self.db is None:\n            return\n        self.db.open()",
            stated,
        ),
        ("", "if self.db:\n            self.db.open()", stated),
        // What it is given behind a check is one more type that it may be of.
        (
            is_a,
            "self.db = Db()\n        self.db.open()",
            "(this.db | (this.db & db#A~) | (this.db & db#Db()~)) . open",
        ),
        (
            "",
            "if self.db is None:\n            self.db = Db()\n        self.db.open()",
            given,
        ),
        ("", "self.db = Db()\n        self.db.open()", stated),
        // However often it is given what was read from it, that is one type more, and as large as
        // after the first time: also by way of a variable or of another attribute.
        (
            "if self.db is None:\n            return\n        ",
            "self.db = self.db.step()\n        self.db = self.db.step()\n        self.db = self.db.step()\n        self.db.open()",
            "(this.db | (this.db & this.db.step()~)) . open",
        ),
        (
            "if self.db is None:\n            return\n        ",
            "one = self.db.step()\n        self.db = one\n        two = self.db.step()\n        self.db = two\n        self.db.open()",
            "(this.db | (this.db & this.db.step()~)) . open",
        ),
        (
            "if self.db is None or self.up is None:\n            return\n        ",
            "self.up = self.db.step()\n        self.db = self.up.step()\n        self.up = self.db.step()\n        self.db = self.up.step()\n        self.db.open()",
            "(this.db | (this.db & this.up.step()~)) . open",
        ),
        // `getattr` with a name that the text gives reads the same attribute.
        (is_a, "getattr(self, 'db').open()", added),
    ];
    let told = rows.map(|(check, body, expected)| {
        let text = format!("{start}        {check}{body}\n");
        (body, leads_from(FILE, &text, "open"), expected)
    });
    assert_rows(told.into());
}

#[test]
fn a_place_that_a_star_or_a_slice_moves_may_hold_any_of_the_values() {
    let start = "\
from typing import Unpack
from .db import A, B
def f(a: A, b: A, rest: list[B], named: dict[str, B], p: tuple[A, B],
      s: tuple[A, *tuple[B, ...], A], t: tuple[Unpack[tuple[A, ...]], B]):
";
    let any = "(db#A | db#B) . go";
    let rows = [
        ("q = (a, *rest, b)\n    q[1].go()", any),
        // What stands before the star stays where it is.
        ("(a, *rest, b)[0].go()", "db#A . go"),
        ("[a, *rest][1].go()", any),
        ("{'a': a, **named}['b'].go()", any),
        ("p[1:][0].go()", any),
        // An annotation has a star in either of two spellings.
        ("s[2].go()", any),
        ("s[-3].go()", any),
        ("t[1].go()", any),
    ];
    let told = rows.map(|(body, expected)| {
        let text = format!("{start}    {body}\n");
        (body, leads_from(FILE, &text, "go"), expected)
    });
    assert_rows(told.into());
}

#[test]
fn an_operator_or_a_removal_leaves_a_name_as_python_would() {
    let start = "class Amount: pass\ndef f(a: Amount, n: int, u):\n";
    let not_told = "?UnknownReceiver . show";
    for (body, expected) in [
        ("a += 1\n    a.show()", not_told),
        ("a = a + 1\n    a.show()", not_told),
        ("n += 1\n    n.show()", "int . show"),
        // What was stated of the name before does not tell what an operator makes of it.
        ("b: Amount = a\n    b += 1\n    b.show()", not_told),
        ("b: Amount = a\n    b = b + 1\n    b.show()", not_told),
        ("b: Amount = a\n    b = -b\n    b.show()", not_told),
        (
            "b: Amount = a\n    b = b + 1 if u else b - 1\n    b.show()",
            not_told,
        ),
        ("del a\n    a.show()", not_told),
        (
            "x = Amount()\n    def g():\n        x.show()\n    del x",
            not_told,
        ),
    ] {
        let text = format!("{start}    {body}\n");
        assert_eq!(leads_from(FILE, &text, "show"), expected, "{body}");
    }

    let start = "\
class Amount: pass
class C:
    def __init__(self, a: Amount | None):
        self.a = a

    def run(self, u):
        if self.a is None:
            return
";
    // Of an attribute that was checked before, what its class states stays beside that.
    let doubted = "(this.a | (this.a & ?UnknownReceiver)) . show";
    let told = [
        "self.a += 1",
        "del self.a",
        "delattr(self, 'a')",
        "setattr(self, 'a', u)",
    ]
    .map(|write| {
        let text = format!("{start}        {write}\n        self.a.show()\n");
        (write, leads_from(FILE, &text, "show"), doubted)
    });
    assert_rows(told.into());
}

#[test]
fn a_value_that_comes_from_further_down_is_not_told_as_the_one_above() {
    let start = "from .db import A, B, E\ndef f(u):\n";
    let doubted = "(db#A() | ?UnknownReceiver)";
    for (body, mark, expected) in [
        (
            "x = A()\n    while u:\n        x.go()\n        x = B()",
            "x@2",
            doubted,
        ),
        (
            "x = A()\n    for i in u:\n        x.go()\n        x = B()",
            "x@2",
            doubted,
        ),
        (
            "x = A()\n    try:\n        x = B()\n    except E:\n        x.go()",
            "x@3",
            doubted,
        ),
        (
            "x = A()\n    try:\n        x = B()\n    finally:\n        x.go()",
            "x@3",
            "(db#B() | ?UnknownReceiver)",
        ),
        // Behind a body that went through, it is what the body made of it.
        (
            "x = A()\n    try:\n        x = B()\n    except E:\n        return\n    else:\n        x.go()",
            "x@3",
            "db#B()",
        ),
        (
            "x = A()\n    if u:\n        x = B()\n    x.go()",
            "x@3",
            "(db#B() | db#A())",
        ),
        // A function inside reads whatever the name holds when it runs.
        (
            "x = A()\n    x = B()\n    def g():\n        x.go()",
            "x@3",
            "?UnknownReceiver",
        ),
        ("x = A()\n    def g():\n        x.go()", "x@2", "db#A()"),
        (
            "x = A()\n    def g():\n        nonlocal x\n        x = B()\n    g()\n    x",
            "x@4",
            "?UnknownReceiver",
        ),
    ] {
        let text = format!("{start}    {body}\n");
        let at = u32::try_from(start.len() + 4).unwrap() + offset(body, mark);
        let facts = facts(&text);
        let found = facts
            .locals
            .iter()
            .find(|local| local.site.span.start == at)
            .unwrap_or_else(|| panic!("no variable at {mark} in {body}"));
        assert_eq!(term(&found.term), expected, "{body}");
    }
}

#[test]
fn a_name_made_while_the_program_runs_leaves_a_gap_where_it_stands() {
    for (text, expected) in [
        (
            "def f(x, n):\n    getattr(x, n)",
            "DynamicName getattr(x, n)",
        ),
        ("globals()['a']", "DynamicName globals()['a']"),
        (
            "def f(x, n):\n    setattr(x, n, 1)",
            "DynamicName setattr(x, n, 1)",
        ),
        ("eval('1')", "DynamicName eval('1')"),
        ("__all__ = names()", "DynamicName names()"),
        (
            "class A:\n    def __getattr__(self, name): pass",
            "DynamicRegistration __getattr__",
        ),
        (
            "@app.route('/')\ndef index(): pass",
            "DynamicRegistration @app.route('/')",
        ),
    ] {
        let facts = facts(text);
        assert_eq!(gaps(&facts, text), [expected], "{text}");
    }
    // The decorators of the language that keep the function change nothing.
    let kept = "\
import abc, functools
from dataclasses import dataclass
from typing import final
@dataclass
class A:
    @staticmethod
    def a(): pass
    @classmethod
    def b(cls): pass
    @abc.abstractmethod
    def c(self): pass
    @functools.wraps(print)
    def d(self): pass
    @final
    def e(self): pass
    @functools.lru_cache
    def f(self): pass
    @functools.cache
    def g(self): pass
";
    assert!(gaps(&facts(kept), kept).is_empty());
    let broken = facts("def f(:\n");
    assert!(gaps(&broken, "def f(:\n")[0].starts_with("GrammarError"));
}

#[test]
fn a_member_read_by_a_name_that_the_text_gives_is_a_use_of_it() {
    let text = "class C:\n    def run(self):\n        getattr(self, 'open')()\n";
    let facts = facts(text);
    let used = references_at(&facts, text, "open");
    assert_eq!(target(&used[0].target), "this . open");
    assert!(gaps(&facts, text).is_empty());
}

#[test]
fn an_object_is_called_by_the_method_that_makes_it_callable() {
    let start = "\
from typing import Callable
class Handler:
    def __call__(self, n) -> Handler: ...
";
    let rows = [
        (
            "def run(h: Handler):\n    h(1)",
            Some("app#Handler . __call__"),
        ),
        (
            "def run():\n    h = Handler()\n    h(1)",
            Some("app#Handler() . __call__"),
        ),
        (
            "class C:\n    def __init__(self, h: Handler):\n        self.h = h\n    def run(self):\n        self.h(1)",
            Some("this.h . __call__"),
        ),
        ("h = Handler()\nh(1)", Some("value app#h . __call__")),
        // A function, a class and a method are called themselves.
        ("def run(f: Callable[[], int]):\n    f()", None),
        ("def run(kind: type[Handler]):\n    kind()", None),
        (
            "class C:\n    def go(self): pass\n    def run(self):\n        self.go()",
            None,
        ),
        // A decorator is called without a bracket. One that is a function or a class is called itself.
        (
            "h = Handler()\n@h\ndef run(): pass",
            Some("value app#h . __call__"),
        ),
        (
            "@Handler()\ndef run(): pass",
            Some("app#Handler() . __call__"),
        ),
        ("def wrap(f): pass\n@wrap\ndef run(): pass", None),
        ("@Handler\ndef run(): pass", None),
        ("class C:\n    @property\n    def run(self): pass", None),
    ];
    let told = rows.map(|(row, expected)| {
        let text = format!("{start}{row}\n");
        let facts = facts(&text);
        let told: Vec<_> = facts
            .references
            .iter()
            .filter(|one| one.name == "__call__")
            .map(|one| {
                let (from, to) = (one.site.span.start as usize, one.site.span.end as usize);
                assert_eq!(one.role, ReferenceRole::Call, "{row}");
                format!("{} {}", &text[from..to], target(&one.target))
            })
            .collect();
        // Every name of what is called has a use of its own at its place.
        let at = if row.contains('@') { "@" } else { "(" };
        let expected = expected.map(|expected| format!("{at} {expected}"));
        (row, told.join(", "), expected.unwrap_or_default())
    });
    let rows = told
        .iter()
        .map(|(row, told, expected)| (*row, told.clone(), expected.as_str()));
    assert_rows(rows.collect());
    let given = format!("{start}def run(h: Handler):\n    h(1).stop()\n");
    assert_eq!(
        leads_from(FILE, &given, "stop"),
        "app#Handler.__call__() . stop"
    );
}

/// What of a declaration changes with a text: its signature and its body.
fn changes(base: &str, name: &str, from: &str, to: &str, renamed: &str) -> (bool, bool) {
    let changed = base.replace(from, to);
    assert_ne!(base, changed, "{from} is not in the text");
    let (before, after) = (facts(base), facts(&changed));
    let (before, after) = (declared(&before, name), declared(&after, renamed));
    (
        before.signature != after.signature,
        before.body != after.body,
    )
}

#[test]
fn a_digest_changes_with_what_users_depend_on_and_with_what_runs() {
    let free = "def f(a: int = 1) -> str:\n    if a:\n        go(a)\n        stop()\n";
    let class = "class C:\n    size = 1\n\n    def open(self): pass\n";
    let described = "def f():\n    'one'\n    go()\n";
    let neither = (false, false);
    let signature = (true, false);
    let body = (false, true);
    for (base, name, from, to, renamed, expected) in [
        (free, "f", "go(a)\n", "go( a )  # why\n", "f", neither),
        (free, "f", "def f(", "def g(", "g", neither),
        (free, "f", "-> str", "-> int", "f", signature),
        (free, "f", "= 1)", "= 2)", "f", signature),
        (free, "f", "go(a)", "go(1)", "f", body),
        // The text that describes something says no more than a comment, unless code stands in it.
        (described, "f", "one", "two", "f", neither),
        (described, "f", "    'one'\n", "", "f", neither),
        (
            "class C:\n    'one'\n    size = 1\n",
            "C",
            "one",
            "two",
            "C",
            neither,
        ),
        (
            "def f():\n    f'{go(1)}'\n",
            "f",
            "go(1)",
            "go(2)",
            "f",
            body,
        ),
        // Neither does what only stands in for a member.
        (
            "class C:\n    size = 1\n    pass\n    ...\n",
            "C",
            "    pass\n    ...\n",
            "",
            "C",
            neither,
        ),
        (
            "def f():\n    class C:\n        size = 1\n        pass\n    go()\n",
            "f",
            "        pass\n",
            "",
            "f",
            neither,
        ),
        // A name that the file binds again, wherever it does so.
        (
            "def f(): pass\nother = 1\n",
            "f",
            "other = 1",
            "f = 1",
            "f",
            signature,
        ),
        (
            "class C:\n    def open(self): pass\nother.open = 1\n",
            "C::open",
            "other.open",
            "C.open",
            "C::open",
            signature,
        ),
        // A statement that leaves its block runs at other times.
        (free, "f", "        stop", "    stop", "f", body),
        (class, "C::size", "= 1", "= 2", "C::size", body),
        (class, "C", "class C:", "class C(B):", "C", signature),
        (
            class,
            "C::open",
            "def open(self)",
            "@classmethod\n    def open(self)",
            "C::open",
            signature,
        ),
    ] {
        let told = changes(base, name, from, to, renamed);
        assert_eq!(told, expected, "{from} -> {to}");
    }
}

#[test]
fn no_text_is_nested_too_deep_or_chained_too_long() {
    let deep = |open: &str, middle: &str, close: &str, times: usize| {
        format!("{}{middle}{}", open.repeat(times), close.repeat(times))
    };
    for text in [
        format!("x = {}\n", deep("(", "1", ")", 4000)),
        format!("a{}\n", ".b()".repeat(10_000)),
        format!("x = 1{}\n", " + 1".repeat(10_000)),
        format!("x: {}\n", deep("list[", "int", "]", 500)),
        format!("def f(a):\n    if a{}:\n        a\n", " and a".repeat(5000)),
        format!("x = {}\n", deep("[", "y", " for y in z]", 200)),
        format!("x = {}\n", deep("[z for z in ", "y", "]", 200)),
        format!("x = {}\n", deep("(1 if ", "y", " else 2)", 200)),
        format!("x = {}\n", "lambda: ".repeat(500) + "1"),
        format!("if a:\n    pass\n{}", "elif a:\n    pass\n".repeat(2000)),
    ] {
        let facts = facts(&text);
        assert_eq!(facts.module, FileModule::Tree(vec!["app".to_owned()]));
    }
    // The last call of a long chain is still told.
    let chain = format!("def f(a):\n    a{}.last()\n", ".b()".repeat(100));
    let facts = facts(&chain);
    assert_eq!(references_at(&facts, &chain, "last").len(), 1);
}
