//! What the adapter of Python states of a file.
#![cfg(test)]

#[path = "support/facts.rs"]
mod support;

use support::{declared, facts_of, gaps, leads, offset, path, references_at, target, term};
use yw_code_languages::Languages;
use yw_code_model::facts::DeclarationKind::{Alias, Constant, Field, Function, Method, Type};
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
    ]
    .map(|(name, exported, everything, path)| (name, exported, everything, path.to_owned()));
    assert_eq!(told, expected);
}

#[test]
fn a_module_without_a_list_of_its_names_passes_on_what_it_imports() {
    let facts = facts("from a import send\nimport b.c\n");
    let told: Vec<_> = facts
        .imports
        .iter()
        .map(|one| (one.name.as_deref(), one.exported, leads(&one.path)))
        .collect();
    let expected = [
        (Some("send"), true, "import abs:a#send".to_owned()),
        (Some("b"), true, "import abs:#b".to_owned()),
    ];
    assert_eq!(told, expected);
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
    // Where the call of each text leads; none for a variable.
    let cases = [
        (
            "def send(): pass\ndef run():\n    send()\n    send = None",
            "send@2",
            None,
        ),
        (
            "def send(): pass\ndef run():\n    global send\n    send()",
            "send@3",
            Some("file app#send"),
        ),
        (
            "def send(): pass\ndef run(send):\n    send()",
            "send@3",
            None,
        ),
        // The names of a class are not seen by its methods.
        (
            "def send(): pass\nclass C:\n    send = 1\n    def run(self):\n        send()",
            "send@3",
            Some("file app#send"),
        ),
        (
            "def send(): pass\nrows = [send() for send in items]",
            "send@2",
            None,
        ),
        (
            "def send(): pass\ncall = lambda send: send()",
            "send@3",
            None,
        ),
        (
            "def run():\n    def send(): pass\n    def go():\n        send()",
            "send@2",
            Some("file app#send"),
        ),
        (
            "def send(): pass\ndef run():\n    def send(): pass\n    send()",
            "send@3",
            Some("nowhere (send)"),
        ),
    ];
    for (text, mark, expected) in cases {
        let facts = facts(text);
        let found = references_at(&facts, text, mark);
        let told = found.first().map(|one| target(&one.target));
        assert_eq!(told.as_deref(), expected, "{text}");
    }
}

#[test]
fn a_function_or_a_class_that_is_given_another_value_is_never_called_as_declared() {
    let text = "def send(): pass\nsend = wrap(send)\nsend()\n";
    assert_eq!(leads_from(FILE, text, "send@4"), "nowhere (send)");
    let facts = facts(text);
    let own = declared(&facts, "send");
    assert_eq!(own.kind, Constant);
    assert_eq!(term(&own.result), "?UnknownReceiver");
}

#[test]
fn a_method_that_is_given_another_value_is_a_field_of_nothing_known() {
    let store = "class Store:\n    def open(self): pass\n";
    for (more, expected) in [
        ("Store.open = fake", Field),
        ("del Store.open", Field),
        ("delattr(Store, 'open')", Field),
        ("    def swap(self):\n        self.open = fake", Field),
        ("def swap(store: Store):\n    store.open = fake", Field),
        (
            "def swap():\n    store = Store()\n    store.open = fake",
            Field,
        ),
        ("setattr(Store, 'open', fake)", Field),
        // Nothing says that this is a store.
        ("def swap(other):\n    other.open = fake", Method),
    ] {
        let facts = facts(&format!("{store}{more}\n"));
        let own = declared(&facts, "Store::open");
        assert_eq!(own.kind, expected, "{more}");
        if expected == Field {
            assert_eq!(term(&own.result), "?UnknownReceiver", "{more}");
            assert!(own.parameters.is_empty(), "{more}");
        }
    }
}

#[test]
fn a_patched_module_leaves_a_gap_and_its_name_leads_nowhere() {
    let text = "import db\ndb.connect = fake\ndb.connect()\n";
    let facts = facts(text);
    assert_eq!(gaps(&facts, text), ["DynamicRegistration db.connect"]);
    let called = references_at(&facts, text, "connect@2");
    assert_eq!(target(&called[0].target), "?DynamicRegistration . connect");
    let class = "from a import C\nC.go = fake\nc = C()\ndef f():\n    x = C()\n    x.go()\n";
    assert_eq!(leads_from(FILE, class, "go@2"), "?DynamicRegistration . go");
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
from typing import cast
from .db import Shelf, Finder, Store, make
async def run(shelves: list[Shelf], finder: Finder, anything):
";
    // The variable is read where the mark says, which is behind what gives it its value.
    for (body, mark, expected) in [
        ("x = Store()\n    x", "x@2", "db#Store()"),
        ("x = finder.find()\n    x", "x@2", "db#Finder.find()"),
        ("x = finder.store\n    x", "x@2", "db#Finder.store"),
        ("x = await make()\n    x", "x@2", "await db#make()"),
        ("x = cast(Store, anything)\n    x", "x@2", "db#Store~"),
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
    ] {
        let text = format!("{start}    {body}\n");
        let at = u32::try_from(start.len() + 4).unwrap() + offset(body, mark);
        let facts = facts_of("app.py", text.as_bytes());
        let found = facts
            .locals
            .iter()
            .find(|local| local.site.span.start == at)
            .unwrap_or_else(|| panic!("no variable at {mark} in {body}"));
        assert_eq!(term(&found.term), expected, "{body}");
    }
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
    for (body, mark, expected) in [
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
        // Where the ways meet, what was checked on one of them says nothing.
        ("if a is None:\n        pass\n    a", "a@2", "(db#A | null)"),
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
fn a_member_that_a_check_narrows_is_narrowed_as_a_variable_is() {
    let text = "\
from .db import Db
class C:
    def __init__(self, db: Db | None):
        self.db = db

    def run(self):
        if self.db is None:
            return
        self.db.open()
";
    let used = leads_from(FILE, text, "open");
    assert_eq!(used, "(this.db - null) . open");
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
    let narrowed = "(this.a - null) . show";
    let used = |body: &str| leads_from(FILE, &format!("{start}        {body}\n"), "show");
    assert_eq!(used("self.a.show()"), narrowed);
    for body in [
        "self.a += 1\n        self.a.show()",
        "del self.a\n        self.a.show()",
        "delattr(self, 'a')\n        self.a.show()",
        "setattr(self, 'a', u)\n        self.a.show()",
    ] {
        assert_eq!(used(body), not_told, "{body}");
    }
    // At the top of a loop it counts as an assignment does.
    let below = |write: &str| {
        used(&format!(
            "while u:\n            self.a.show()\n            {write}"
        ))
    };
    assert_ne!(below("self.a = u"), narrowed);
    assert_eq!(below("setattr(self, 'a', u)"), below("self.a = u"));
    assert_eq!(below("delattr(self, 'a')"), below("self.a = u"));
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
    let neither = (false, false);
    let signature = (true, false);
    let body = (false, true);
    for (base, name, from, to, renamed, expected) in [
        (free, "f", "go(a)\n", "go( a )  # why\n", "f", neither),
        (free, "f", "def f(", "def g(", "g", neither),
        (free, "f", "-> str", "-> int", "f", signature),
        (free, "f", "= 1)", "= 2)", "f", signature),
        (free, "f", "go(a)", "go(1)", "f", body),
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
