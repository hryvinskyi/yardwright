//! What the adapter of PHP states of a file.
#![cfg(test)]

#[path = "support/facts.rs"]
mod support;

use support::{declared, facts_of, gaps, leads, offset, references_at, target, term};
use yw_code_model::facts::DeclarationKind::{
    Constant, Enum, Field, Function, Interface, Method, Trait, Type, Variant,
};
use yw_code_model::facts::Visibility::{Package, Private, Public};
use yw_code_model::facts::{FileFacts, FileModule, ReferenceRole, SupertypeRole};
use yw_code_model::gaps::GapReason;

fn facts(text: &str) -> FileFacts {
    facts_of("src/file.php", text.as_bytes())
}

/// Where the first reference at a name leads.
fn leads_from(text: &str, mark: &str) -> String {
    let facts = facts(text);
    let found = references_at(&facts, text, mark);
    let first = found
        .first()
        .unwrap_or_else(|| panic!("no reference at {mark} in {text}"));
    target(&first.target)
}

/// The type of a variable at a place of a function with the parameters `?A $a`, `B $b` and `$u`.
fn within(body: &str, mark: &str) -> String {
    let start = "<?php function f(?A $a, B $b, $u) { ";
    let text = format!("{start}{body} }}");
    let facts = facts(&text);
    let at = u32::try_from(start.len()).unwrap() + offset(body, mark);
    let found = facts
        .locals
        .iter()
        .find(|local| local.site.span.start == at)
        .unwrap_or_else(|| panic!("no variable at {mark} in {body}"));
    term(&found.term)
}

fn result(text: &str, qualified: &str) -> String {
    term(&declared(&facts(text), qualified).result)
}

/// The namespace that a file is of, and the rest of it for each declaration.
fn namespaces(text: &str) -> (String, Vec<String>) {
    let facts = facts(text);
    let FileModule::Named(own) = &facts.module else {
        panic!("a file of PHP has a namespace");
    };
    let all = facts.declarations.iter();
    let rest = all.map(|one| format!("{}#{}", one.module.join("/"), one.name));
    (own.join("/"), rest.collect())
}

#[test]
fn a_name_leads_where_the_namespace_and_the_imports_take_it() {
    let cases = [
        (
            "namespace Acme; function go() {} go();",
            "go@2",
            "file ns:Acme#go or 1:ambient ns:#go",
        ),
        (
            "namespace Acme; strlen('');",
            "strlen",
            "module ns:Acme#strlen or 1:ambient ns:#strlen",
        ),
        ("strlen('');", "strlen", "module ns:#strlen"),
        (
            "namespace Acme; \\strlen('');",
            "strlen",
            "import ns:#strlen",
        ),
        (
            "namespace Acme; namespace\\go();",
            "go",
            "module ns:Acme#go",
        ),
        // A name with a namespace falls back to nothing.
        (
            "namespace Acme; Post\\go();",
            "go",
            "import ns:Acme/Post#go",
        ),
        (
            "namespace App; use Acme\\Post as P; P\\go();",
            "go",
            "import ns:Acme/Post#go",
        ),
        // Classes, functions and constants are imported apart from each other.
        ("use Acme\\Post\\go; go();", "go@2", "module ns:#go"),
        (
            "use Acme\\{Post\\Mailer as M, function Post\\go, const TOP}; go();",
            "go@2",
            "import ns:Acme/Post#go",
        ),
        (
            "use Acme\\{Post\\Mailer as M, function Post\\go, const TOP}; new M;",
            "M@2",
            "import ns:Acme/Post#Mailer",
        ),
        (
            "use Acme\\{Post\\Mailer as M, function Post\\go, const TOP}; echo TOP;",
            "TOP@2",
            "import ns:Acme#TOP",
        ),
        (
            "use function Acme\\Post\\{a, b as c}; c();",
            "c@2",
            "import ns:Acme/Post#b",
        ),
        (
            "namespace Acme; new Mailer;",
            "Mailer",
            "module ns:Acme#Mailer",
        ),
        (
            "namespace Acme; echo TOP;",
            "TOP",
            "module ns:Acme#TOP or 1:ambient ns:#TOP",
        ),
        // What an import is called in the file says where it leads and not what it is.
        (
            "use Acme\\{function Post\\go as run};",
            "go",
            "import ns:Acme/Post#go",
        ),
    ];
    for (text, mark, expected) in cases {
        let text = format!("<?php {text}");
        assert_eq!(leads_from(&text, mark), expected, "{text}");
    }
}

#[test]
fn a_file_is_what_its_namespaces_have_in_common() {
    let cases: [(&str, &str, &[&str]); 5] = [
        ("function a() {}", "", &["#a"]),
        (
            "namespace Acme\\Post; function a() {}",
            "Acme/Post",
            &["#a"],
        ),
        (
            "namespace Acme\\Post; function a() {} namespace Acme\\Mail\\Out; class B {}",
            "Acme",
            &["Post#a", "Mail/Out#B"],
        ),
        (
            "namespace Acme { function a() {} } namespace { class B {} }",
            "",
            &["Acme#a", "#B"],
        ),
        // What is defined by a call stands where its own name says.
        (
            "namespace Acme; const A = 1; define('B', 1); define('Acme\\\\Post\\\\C', 1);",
            "",
            &["Acme#A", "#B", "Acme/Post#C"],
        ),
    ];
    for (text, module, declarations) in cases {
        let (own, rest) = namespaces(&format!("<?php {text}"));
        assert_eq!(
            (own.as_str(), rest),
            (
                module,
                declarations.iter().map(|one| (*one).to_owned()).collect()
            ),
            "{text}"
        );
    }
}

#[test]
fn a_namespace_sees_neither_the_imports_nor_the_names_of_another_one() {
    let text = "<?php namespace A { use Acme\\X; function go() {} new X; } \
                namespace B { new X; go(); }";
    assert_eq!(leads_from(text, "X@2"), "import ns:Acme#X");
    assert_eq!(leads_from(text, "X@3"), "module ns:B#X");
    assert_eq!(
        leads_from(text, "go@2"),
        "module ns:B#go or 1:ambient ns:#go"
    );
}

#[test]
fn a_declaration_says_what_it_is_who_may_name_it_and_whether_it_can_be_replaced() {
    let text = "<?php
        abstract class Post {
            const TOP = 1;
            final public const LAST = 2;
            private const OWN = 3;
            protected static ?int $count, $size = 1;
            var $old;
            public private(set) int $seen;
            public function __construct(private A $a, readonly B $b, $plain) {}
            abstract protected function send();
            final function stop() {}
            public static function make() {}
            private function hide() {}
        }
        final class Closed { public function run() {} }
        interface Finder { public function find(); }
        trait Loud { public function shout() {} }
        enum Suit: string { case Hearts = 'h'; public function label() {} }
        function go() {}
        if ($x) { function later() {} }
        const HIGH = 1;
        define('LOW', 1);
        class Mixed_ { use Loud { shout as protected cry; } }";
    let facts = facts(text);
    let expected = [
        ("Post", Type, Public, false),
        ("Post::TOP", Constant, Public, true),
        ("Post::LAST", Constant, Public, false),
        ("Post::OWN", Constant, Private, false),
        ("Post::count", Field, Package, true),
        ("Post::size", Field, Package, true),
        ("Post::old", Field, Public, true),
        ("Post::seen", Field, Public, true),
        ("Post::__construct", Method, Public, false),
        ("Post::a", Field, Private, false),
        ("Post::b", Field, Public, true),
        ("Post::send", Method, Package, true),
        ("Post::stop", Method, Public, false),
        ("Post::make", Method, Public, true),
        ("Post::hide", Method, Private, false),
        ("Closed", Type, Public, false),
        ("Closed::run", Method, Public, false),
        ("Finder", Interface, Public, false),
        ("Finder::find", Method, Public, true),
        ("Loud", Trait, Public, false),
        ("Loud::shout", Method, Public, true),
        ("Suit", Enum, Public, false),
        ("Suit::Hearts", Variant, Public, false),
        ("Suit::label", Method, Public, false),
        ("go", Function, Public, false),
        ("later", Function, Public, false),
        ("HIGH", Constant, Public, false),
        ("LOW", Constant, Public, false),
        ("Mixed_", Type, Public, false),
        ("Mixed_::cry", Method, Package, true),
    ];
    let told: Vec<_> = facts
        .declarations
        .iter()
        .map(|one| {
            let name = facts.qualified(one.id).unwrap();
            (name, one.kind, one.visibility, one.replaceable)
        })
        .collect();
    let expected: Vec<_> = expected
        .into_iter()
        .map(|(name, kind, visibility, replaceable)| {
            (name.to_owned(), kind, visibility, replaceable)
        })
        .collect();
    assert_eq!(told, expected);
}

#[test]
fn a_promoted_parameter_is_a_property_and_a_variable_each_at_a_place_of_its_own() {
    let text = "<?php class Post { function __construct(private ?A $a) { $a; } }";
    let facts = facts(text);
    let property = declared(&facts, "Post::a");
    assert_eq!(term(&property.result), "(ns:#A | null)");
    assert_eq!(property.site.span.start, offset(text, "a"));
    let places: Vec<u32> = facts.locals.iter().map(|one| one.site.span.start).collect();
    assert_eq!(places, [offset(text, "$a"), offset(text, "$a@2")]);
}

#[test]
fn a_class_stands_under_what_it_extends_implements_and_mixes_in() {
    let text = "<?php namespace Acme; use Other\\Base;
        class Post extends Base implements Finder, \\Countable { use Loud, Deep\\Quiet; }
        interface Finder extends \\Countable, Other {}";
    let facts = facts(text);
    let told = |name| -> Vec<(SupertypeRole, String)> {
        let own = &declared(&facts, name).supertypes;
        own.iter().map(|one| (one.role, leads(&one.path))).collect()
    };
    let expected = |list: &[(SupertypeRole, &str)]| -> Vec<(SupertypeRole, String)> {
        list.iter()
            .map(|(role, path)| (*role, (*path).to_owned()))
            .collect()
    };
    assert_eq!(
        told("Post"),
        expected(&[
            (SupertypeRole::Extends, "import ns:Other#Base"),
            (SupertypeRole::Implements, "file ns:Acme#Finder"),
            (SupertypeRole::Implements, "import ns:#Countable"),
            (SupertypeRole::Mixes, "module ns:Acme#Loud"),
            (SupertypeRole::Mixes, "import ns:Acme/Deep#Quiet"),
        ])
    );
    assert_eq!(
        told("Finder"),
        expected(&[
            (SupertypeRole::Extends, "import ns:#Countable"),
            (SupertypeRole::Extends, "module ns:Acme#Other"),
        ])
    );
}

#[test]
fn a_method_that_a_trait_gives_under_another_name_gives_what_that_one_gives() {
    let text = "<?php class A { use T, U { T::go as run; stop as end; T::x insteadof U; } }";
    assert_eq!(result(text, "A::run"), "class ns:#T.go()^");
    assert_eq!(result(text, "A::end"), "this.stop()^");
    assert_eq!(leads_from(text, "go"), "class ns:#T . go");
}

#[test]
fn a_native_type_is_read_in_each_of_its_forms() {
    for (written, expected) in [
        ("Shop", "ns:#Shop"),
        ("?Shop", "(ns:#Shop | null)"),
        ("Shop|\\Acme\\Mail|null", "(ns:#Shop | ns:Acme#Mail | null)"),
        ("Shop|false", "(ns:#Shop | false)"),
        ("One&Two", "(ns:#One & ns:#Two)"),
        ("(One&Two)|null", "((ns:#One & ns:#Two) | null)"),
        ("static", "this"),
        ("SELF", "ns:#Own"),
        ("parent", "parent"),
        ("array", "array"),
        ("INT", "int"),
        ("never", "never"),
    ] {
        let text = format!("<?php class Own extends Up {{ function get(): {written} {{}} }}");
        assert_eq!(result(&text, "Own::get"), expected, "{written}");
    }
    // The class that uses a trait is the one that its text means by `self`.
    let text = "<?php trait Own { function get(): self {} }";
    assert_eq!(result(text, "Own::get"), "this");
}

#[test]
fn a_comment_states_a_type_that_is_only_assumed() {
    for (written, expected) in [
        ("Shop", "ns:Acme#Shop~"),
        ("\\Shop|null", "(ns:#Shop~ | null~)~"),
        ("?M", "(ns:Other#Mail~ | null~)~"),
        ("Shop | int what it is", "(ns:Acme#Shop~ | int~)~"),
        ("Shop.", "ns:Acme#Shop~"),
        ("One&Two", "(ns:Acme#One~ & ns:Acme#Two~)~"),
        ("Shop[]", "array<ns:Acme#Shop~>~"),
        ("(Shop|M)[]", "array<(ns:Acme#Shop~ | ns:Other#Mail~)~>~"),
        ("list<Shop>", "array<ns:Acme#Shop~>~"),
        ("array<int, Shop>", "array<ns:Acme#Shop~>~"),
        ("iterable<Shop>", "array<ns:Acme#Shop~>~"),
        ("Shelf<int, Shop>", "ns:Acme#Shelf<int~, ns:Acme#Shop~>~"),
        ("$this", "this~"),
        ("static", "this~"),
        ("self", "ns:Acme#Own~"),
        ("T", "(T: ns:Acme#Shop)~"),
        ("K", "(K: )~"),
        // What a type of its own says and this model does not hold is some value of its kind.
        ("array{a: Shop, b?: int}", "array~"),
        ("callable(Shop, int): M", "fn -> ns:Other#Mail~~"),
        ("class-string<Shop>", "string~"),
        ("'one'|'two'", "string~"),
        ("(T is Shop ? int : M)", "?UnknownReceiver"),
        ("Shop<", "?UnknownReceiver"),
    ] {
        let text = format!(
            "<?php namespace Acme; use Other\\Mail as M;
             /** @template K */
             class Own {{
                /**
                 * Finds it.
                 * @template T of Shop
                 * @return {written}
                 */
                function get() {{}}
             }}"
        );
        assert_eq!(result(&text, "Own::get"), expected, "{written}");
    }
}

#[test]
fn a_comment_is_heard_only_where_the_native_type_says_less_than_a_class() {
    for (native, expected) in [
        ("", "array<ns:#Shop~>~"),
        (": array", "array<ns:#Shop~>~"),
        (": iterable", "array<ns:#Shop~>~"),
        (": mixed", "array<ns:#Shop~>~"),
        (": object", "array<ns:#Shop~>~"),
        (": callable", "array<ns:#Shop~>~"),
        (": ?array", "(array<ns:#Shop~>~ | null)"),
        (": Mail", "ns:#Mail"),
        (": int", "int"),
        (": Mail|array", "(ns:#Mail | array)"),
    ] {
        let text = format!("<?php /** @return Shop[] */ function get(){native} {{}}");
        assert_eq!(result(&text, "get"), expected, "{native}");
    }
}

#[test]
fn a_comment_states_parameters_properties_and_variables_too() {
    let text = "<?php
        class Own {
            /** @var Shop[] */
            private array $shops;
            /** @var $this */
            public $me;
            /**
             * @param mixed $u
             * @param array<string,
             *     Shop> $all
             * @phpstan-param list<Mail> $u
             */
            function get(array $all, $u, ...$rest) {
                $all; $u;
                /** @var Shop $one */
                $one = $u->pick();
                $one;
                /** @var Shop $made */
                $made = new Mail;
                $made;
                /** @var $late Shop */
                $late = $u->pick();
                $late;
            }
        }";
    let facts = facts(text);
    let at = |mark| {
        let at = offset(text, mark);
        let mut found = facts.locals.iter();
        let local = found.find(|local| local.site.span.start == at);
        term(&local.unwrap_or_else(|| panic!("nothing at {mark}")).term)
    };
    assert_eq!(
        term(&declared(&facts, "Own::shops").result),
        "array<ns:#Shop~>~"
    );
    assert_eq!(term(&declared(&facts, "Own::me").result), "this~");
    // Of two tags for one name that for a tool, which says more, counts.
    assert_eq!(at("$u@4"), "array<ns:#Mail~>~");
    assert_eq!(at("$all@3"), "array<ns:#Shop~>~");
    // What the expression says by itself is not lost: the engine takes the narrower of the two.
    assert_eq!(at("$one@3"), "(array<ns:#Mail~>~.pick() & ns:#Shop~)");
    // The name may stand before the type.
    assert_eq!(at("$late@3"), "(array<ns:#Mail~>~.pick() & ns:#Shop~)");
    // Nothing is known better than what was made here.
    assert_eq!(at("$made@3"), "ns:#Mail");
    let parameters: Vec<String> = declared(&facts, "Own::get")
        .parameters
        .iter()
        .map(|own| format!("{} {}", own.name, term(&own.term)))
        .collect();
    assert_eq!(
        parameters,
        [
            "all array<ns:#Shop~>~",
            "u array<ns:#Mail~>~",
            "rest array<?UnknownReceiver>"
        ]
    );
    // Of a parameter and of the object of a template too the name may stand first.
    let shop = "ns:#Shop~ . open";
    let told = [
        "/** @param $shop Shop */ function run($shop) { $shop->open(); }",
        "/** @var $this Shop */ $this->open();",
        // What goes on behind the first word describes the parameter and states no type.
        "/** @param $id Product identifier */ function run($id) { $id->open(); }",
    ]
    .map(|text| leads_from(&format!("<?php {text}"), "open"));
    assert_eq!(told, [shop, shop, "?UnknownReceiver . open"]);
}

#[test]
fn a_member_that_only_the_comment_of_a_class_states_is_there_under_that_condition() {
    let text = "<?php
        /**
         * @template T
         * @template-covariant S of Shop
         * @property-read Shop $shop
         * @method static Mail send(string $to, Shop ...$all) sends it
         * @method reset()
         */
        class Own { function __call($name, $arguments) {} }";
    let facts = facts(text);
    assert_eq!(declared(&facts, "Own").generics, ["T", "S"]);
    let told = |name| {
        let own = declared(&facts, name);
        let conditions: Vec<&str> = own.conditions.iter().map(|one| one.as_str()).collect();
        (own.kind, term(&own.result), conditions.join(","))
    };
    let expected =
        |kind, term: &str, condition: &str| (kind, term.to_owned(), condition.to_owned());
    assert_eq!(told("Own::shop"), expected(Field, "ns:#Shop~", "@property"));
    assert_eq!(told("Own::send"), expected(Method, "ns:#Mail~", "@method"));
    assert_eq!(
        told("Own::reset"),
        expected(Method, "?UnknownReceiver", "@method")
    );
}

#[test]
fn a_function_without_a_stated_result_gives_what_it_returns() {
    for (body, expected) in [
        ("return new A;", "ns:#A^"),
        ("if ($x) { return new A; } return null;", "(ns:#A | null)^"),
        (
            "$x = new A; $f = function () { return 1; }; return $x;",
            "ns:#A^",
        ),
        ("echo 1;", "null^"),
        ("yield new A;", "?UnknownReceiver"),
        ("return $x;", "?UnknownReceiver"),
    ] {
        let text = format!("<?php function get($x) {{ {body} }}");
        assert_eq!(result(&text, "get"), expected, "{body}");
    }
    let text = "<?php interface A { function get(); }";
    assert_eq!(result(text, "A::get"), "?UnknownReceiver");
}

#[test]
fn a_property_without_a_type_is_what_its_class_puts_into_it() {
    let text = "<?php class Own {
            private $shop = null; private $free; private $many; private $one = null;
            function __construct(Shop $shop) { $this->shop = $shop; $this->many[] = $shop; }
            function drop($u) { $this->shop = new Mail; foreach ($u as [$this->one]) {} }
            private static $first = null; private static $second = null; private static $third = null;
            static function fill() {
                self::$first = new Mail; static::$second = new Mail; Own::$third = new Mail;
                Other::$free = new Mail;
            }
        }";
    assert_eq!(result(text, "Own::shop"), "(null | ns:#Shop | ns:#Mail)^");
    assert_eq!(result(text, "Own::free"), "?UnknownReceiver");
    assert_eq!(result(text, "Own::many"), "?UnknownReceiver");
    assert_eq!(result(text, "Own::one"), "(null | ?UnknownReceiver)^");
    for name in ["Own::first", "Own::second", "Own::third"] {
        assert_eq!(result(text, name), "(null | ns:#Mail)^", "{name}");
    }
}

#[test]
fn a_variable_has_the_type_of_the_value_that_it_was_given() {
    for (body, expected) in [
        ("$x = new A(1); $x;", "ns:#A"),
        ("$x = clone $b; $x;", "ns:#B"),
        ("$x = $y = $b; $x;", "ns:#B"),
        ("$x = ($b); $x;", "ns:#B"),
        ("$x = @$b->go(); $x;", "ns:#B.go()"),
        ("$x = $b?->go()->end; $x;", "ns:#B.go().end"),
        ("$x = B::make(); $x;", "class ns:#B.make()"),
        ("$x = B::$top; $x;", "class ns:#B.top"),
        ("$x = B::TOP; $x;", "class ns:#B.TOP"),
        ("$x = B::class; $x;", "string"),
        ("$x = TOP; $x;", "value ns:#TOP"),
        ("$x = make(); $x;", "ns:#make()"),
        ("$x = $u ? new A : $b; $x;", "(ns:#A | ns:#B)"),
        (
            "$x = $a ?: $b; $x;",
            "(((ns:#A | null) - (null | false)) | ns:#B)",
        ),
        ("$x = $a ?? $b; $x;", "(((ns:#A | null) - null) | ns:#B)"),
        ("$a ??= $b; $a;", "(((ns:#A | null) - null) | ns:#B)"),
        (
            "$x = match ($u) { 1 => new A, 2, 3 => $b, default => throw $u }; $x;",
            "(ns:#A | ns:#B)",
        ),
        ("$x = fn(): A => $u; $x = $x(); $x;", "ns:#A"),
        ("$x = fn() => $b; $x = $x(); $x;", "ns:#B^"),
        (
            "$x = function () { return new A; }; $x = $x(); $x;",
            "ns:#A^",
        ),
        ("foreach ([new A, $b] as $x) { $x; }", "(ns:#A | ns:#B)"),
        (
            "foreach ($b->all() as $k => $x) { $x; }",
            "each ns:#B.all()",
        ),
        (
            "foreach ($b->all() as ['k' => $x]) { $x; }",
            "each each ns:#B.all()",
        ),
        ("[$x, [, $y]] = $b->all(); $x;", "each ns:#B.all()"),
        ("list('k' => $x) = [$b]; $x;", "ns:#B"),
        (
            "$x = [new A]; $x[] = $b; $x = $x[0]; $x;",
            "(ns:#A | ns:#B)",
        ),
        (
            "try {} catch (One | \\Two $x) { $x; }",
            "(ns:#One | ns:#Two)",
        ),
        ("$x = 'a' . $u; $x;", "string"),
        ("$x = (int) $u; $x;", "int"),
        ("$x = new A; unset($x); $x;", "null"),
        ("$x = $x; $x;", "?UnknownReceiver"),
    ] {
        let last = format!("$x@{}", body.matches("$x").count());
        let last = if body.contains("$x") {
            last
        } else {
            "$a@2".to_owned()
        };
        assert_eq!(within(body, &last), expected, "{body}");
    }
    // In a text a variable may stand without its sign.
    assert_eq!(within("\"${b}\";", "b"), "ns:#B");
}

#[test]
fn a_constant_is_what_it_is_given() {
    for (text, name, expected) in [
        (
            "<?php const SIZE = Size::Small;",
            "SIZE",
            "class ns:#Size.Small",
        ),
        // Another call may have come first, and that of a class may be another one in its child.
        ("<?php define('MAIN', new Shop);", "MAIN", "ns:#Shop^"),
        (
            "<?php class Own { const SIZE = Size::Small; }",
            "Own::SIZE",
            "class ns:#Size.Small^",
        ),
    ] {
        assert_eq!(result(text, name), expected, "{text}");
    }
}

#[test]
fn a_function_sees_only_the_variables_that_it_is_given() {
    for (body, mark, expected) in [
        ("$f = function () { $b; };", "$b", "?UnknownReceiver"),
        ("$f = function () use ($b) { $b; };", "$b@2", "ns:#B"),
        ("$f = fn() => $b;", "$b", "ns:#B"),
        ("$f = fn(A $b) => $b->go();", "$b@2", "ns:#A"),
        // What an arrow function assigns stays in it.
        ("$f = fn() => $b = new A; $b;", "$b@2", "ns:#B"),
        (
            "$f = function () use ($b) { $b = new A; }; $b;",
            "$b@3",
            "ns:#B",
        ),
    ] {
        assert_eq!(within(body, mark), expected, "{body}");
    }
    let text = "<?php $x = new A; function f() { $x; } $x;";
    let facts = facts(text);
    let told: Vec<String> = facts.locals.iter().map(|one| term(&one.term)).collect();
    assert_eq!(told, ["ns:#A", "?UnknownReceiver", "ns:#A"]);
    // One that a function takes from the file is no longer what the file made of it.
    let shared = "<?php $x = new A; function f() { global $x; $x = new B; } f(); $x->go();";
    assert_eq!(leads_from(shared, "go"), "?UnknownReceiver . go");
}

#[test]
fn a_check_narrows_the_variable_where_it_holds() {
    let some = "((ns:#A | null) - null)";
    let truly = "((ns:#A | null) - (null | false))";
    let is_c = "((ns:#A | null) & ns:#C)";
    for (body, mark, expected) in [
        ("if (null !== $a) { $a; }", "$a@2", some),
        ("if ($a != null) { $a; }", "$a@2", some),
        ("if (!is_null($a)) { $a; }", "$a@2", some),
        ("if (isset($a, $u)) { $a; }", "$a@2", some),
        ("if (isset($a->b)) { $a; }", "$a@2", some),
        ("if ($a) { $a; }", "$a@2", truly),
        ("if (!empty($a)) { $a; }", "$a@2", truly),
        (
            "if ($a !== false) { $a; }",
            "$a@2",
            "((ns:#A | null) - false)",
        ),
        ("if (!($a instanceof C)) {} else { $a; }", "$a@2", is_c),
        ("if (!$a) { throw $u; } $a;", "$a@2", truly),
        (
            "foreach ($u as $i) { if (!$a) { continue; } $a; }",
            "$a@2",
            truly,
        ),
        ("if (!$a) { exit; } $a;", "$a@2", truly),
        ("$a or die(); $a;", "$a@2", truly),
        ("$a ?? throw $u; $a;", "$a@2", some),
        ("$u && $a instanceof C && $a->go();", "$a@2", is_c),
        ("$a === null || $a->go();", "$a@2", some),
        ("if ($a === null || $u) { return; } $a;", "$a@2", some),
        (
            "if ($a instanceof C || $a instanceof D) { $a; }",
            "$a@3",
            "((ns:#A | null) & (ns:#C | ns:#D))",
        ),
        ("$a instanceof C ? $a : 1;", "$a@2", is_c),
        (
            "$a instanceof C ? 1 : $a;",
            "$a@2",
            "((ns:#A | null) - ns:#C)",
        ),
        ("if ($u) {} elseif ($a) { $a; }", "$a@2", truly),
        ("if (!$a) {} elseif ($u) { $a; }", "$a@2", truly),
        ("while ($a) { $a; }", "$a@2", truly),
        (
            "if ($x = $b->go()) { $x; }",
            "$x@2",
            "(ns:#B.go() - (null | false))",
        ),
        (
            "while (($x = $b->go()) !== null) { $x; }",
            "$x@2",
            "(ns:#B.go() - null)",
        ),
        (
            "match (true) { $a instanceof C => $a->go() };",
            "$a@2",
            is_c,
        ),
        (
            "match (false) { $a instanceof C => $a->go() };",
            "$a@2",
            "((ns:#A | null) - ns:#C)",
        ),
        ("$f = fn() => $a instanceof C && $a->go();", "$a@2", is_c),
        // A check that a program may be run without holds nothing.
        (
            "assert($a instanceof C); $a;",
            "$a@2",
            "((ns:#A | null) & ns:#C~)",
        ),
        // Nothing is said where the check does not hold or said something of an earlier value.
        ("if ($a !== null) { $a; } $a;", "$a@3", "(ns:#A | null)"),
        ("if ($a || $u) { $a; }", "$a@2", "(ns:#A | null)"),
        (
            "if ($a instanceof C && ($a = $b)) { $a; }",
            "$a@3",
            "((ns:#B | ((ns:#A | null) - ns:#C)) - (null | false))",
        ),
        ("if ($a instanceof $u) { $a; }", "$a@2", "(ns:#A | null)"),
        (
            "match ($u) { $a instanceof C => $a->go() };",
            "$a@2",
            "(ns:#A | null)",
        ),
        // Any one of the conditions of an arm may be the one that does not hold.
        (
            "match (false) { $a instanceof C, $u => $a->go() };",
            "$a@2",
            "(ns:#A | null)",
        ),
        (
            "switch ($u) { case 1: if (!$a) { break; } } $a;",
            "$a@2",
            "(ns:#A | null)",
        ),
    ] {
        assert_eq!(within(body, mark), expected, "{body}");
    }
    // The present object is there whatever is checked, and only its class can be told closer.
    let text = "<?php class Own { function f() {
        if (isset($this->a)) { $this->go(); }
        if ($this instanceof C) { $this->run(); }
    } }";
    assert_eq!(leads_from(text, "go"), "this . go");
    assert_eq!(leads_from(text, "run"), "(this & ns:#C) . run");
}

/// Where a statement may be reached in more ways than the text above it tells, a value that those
/// ways may bring is not taken for the only one.
#[test]
fn a_value_that_comes_from_further_down_is_not_told_as_the_one_above() {
    let either = "(ns:#A | ?UnknownReceiver)";
    let rows = [
        (
            "$x = new A; while ($u) { $x->f(); $x = new B; }",
            "$x@2",
            either,
        ),
        (
            "$x = new A; while ($x->f()) { $x = new B; }",
            "$x@2",
            either,
        ),
        (
            "$x = new A; do { $x->f(); $x = new B; } while ($u);",
            "$x@2",
            either,
        ),
        (
            "$x = new A; foreach ($u as $i) { $x->f(); $x = new B; }",
            "$x@2",
            either,
        ),
        (
            "$x = new A; foreach ($u as $i) { $x->f(); foreach ($u as $x) {} }",
            "$x@2",
            either,
        ),
        (
            "$x = new A; foreach ($u as $i) { $x->f(); [$x] = $u; }",
            "$x@2",
            either,
        ),
        (
            "$x = new A; foreach ($u as $i) { $x->f(); extract($u); }",
            "$x@2",
            either,
        ),
        // The step of a loop is written before the body and runs after it.
        (
            "for ($x = new A; $u; $x = new B) { $x->f(); }",
            "$x@3",
            "(ns:#B | ns:#A | ?UnknownReceiver)",
        ),
        (
            "foreach ($u as $i) { if ($u) { $x = new A; } $x->f(); $x = new B; }",
            "$x@2",
            either,
        ),
        (
            "$x = new A; switch ($u) { case 1: $x = new B; case 2: $x->f(); }",
            "$x@3",
            "(ns:#B | ns:#A | ?UnknownReceiver)",
        ),
        (
            "$x = new A; try { $x = new B; } catch (E $e) { $x->f(); }",
            "$x@3",
            either,
        ),
        (
            "$x = new A; try { $x = new B; return; } finally { $x->f(); }",
            "$x@3",
            either,
        ),
        (
            "$x = new A; again: $x->f(); $x = new B; goto again;",
            "$x@2",
            either,
        ),
        (
            "$x = new A; match (true) { ($x = new B) => 1, default => $x->f() };",
            "$x@3",
            either,
        ),
        // A target that is read may have been given its value by the one before it.
        ("$x = new A; [$x, $x->n] = [new B, 1];", "$x@3", either),
        ("$x = new A; foreach ($u as [$x, $x->n]) {}", "$x@3", either),
        // The index of an item and a key are read by the target too.
        (
            "$x = new A; [$x, $u[$x->f()]] = [new B, 1];",
            "$x@3",
            either,
        ),
        (
            "$x = new A; ['k' => $x, $x->f() => $b] = $u;",
            "$x@3",
            either,
        ),
        (
            "$x = new A; foreach ($u as $x => $u[$x->f()]) {}",
            "$x@3",
            either,
        ),
        // One that reads none of the variables which its statement gives values takes nothing away.
        ("$x = new A; $b->n = $x = $x->f();", "$x@3", "ns:#A"),
        ("foreach ([$x = new B] as $b->n) { $x; }", "$x@2", "ns:#B"),
        // After it, what either way made of it.
        (
            "$x = new A; while ($u) { $x = new B; } $x;",
            "$x@3",
            "(ns:#A | ns:#B)",
        ),
        (
            "$x = new A; try { $x = new B; } catch (E $e) { return; } $x;",
            "$x@3",
            "ns:#B",
        ),
    ];
    let told = rows.map(|(body, mark, expected)| (body, within(body, mark), expected));
    let wrong: Vec<String> = told
        .iter()
        .filter(|(_, told, expected)| told != expected)
        .map(|(body, told, expected)| format!("{body}\n  told: {told}\n  expected: {expected}"))
        .collect();
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn a_variable_that_something_else_can_change_is_not_known() {
    let unknown = "?UnknownReceiver";
    let doubted = "(ns:#A | ?UnknownReceiver)";
    for (body, mark, expected) in [
        ("$x = new A; $y = &$x; $x;", "$x@3", unknown),
        ("$x = new A; go(&$x); $x;", "$x@3", unknown),
        (
            "$x = new A; $f = function () use (&$x) {}; $x;",
            "$x@3",
            unknown,
        ),
        ("$f = function () use (&$a) {}; $a;", "$a@2", unknown),
        ("$x = [new A]; foreach ($x as &$y) {} $x;", "$x@3", unknown),
        ("$x = [new A]; $y = [&$x]; $x;", "$x@3", unknown),
        ("$x = new A; f1($x); $x;", "$x@3", unknown),
        ("global $x; $x = new A; $x;", "$x@3", unknown),
        ("static $x = new A; $x;", "$x@2", unknown),
        ("$x = new A; extract($u); $x;", "$x@2", doubted),
        ("$x = new A; $$u = 1; $x;", "$x@2", doubted),
        ("$x = new A; include 'a.php'; $x;", "$x@2", doubted),
        ("$x = new A; eval($u); $x;", "$x@2", doubted),
        ("$x = new A; array_push($x, 1); $x;", "$x@3", unknown),
        // It is known again from the next value on.
        ("extract($u); $x = new A; $x;", "$x@2", "ns:#A"),
    ] {
        let start = "<?php function f1(&$own) {} function f(A $a, $u) { ";
        let text = format!("{start}{body} }}");
        let facts = facts(&text);
        let at = u32::try_from(start.len()).unwrap() + offset(body, mark);
        let mut found = facts.locals.iter();
        let found = found.find(|local| local.site.span.start == at).unwrap();
        assert_eq!(term(&found.term), expected, "{body}");
    }
}

#[test]
fn a_name_made_while_the_program_runs_leaves_a_gap_where_it_stands() {
    for (text, expected) in [
        ("$x->$name();", "DynamicName $name"),
        ("$x->{'a' . $b}();", "DynamicName 'a' . $b"),
        ("$x->$name;", "DynamicName $name"),
        ("A::$name();", "DynamicName $name"),
        ("$name();", "DynamicName $name"),
        ("new $class;", "DynamicName $class"),
        ("new ($a . $b);", "DynamicName ($a . $b)"),
        ("call_user_func($name, 1);", "DynamicName $name"),
        ("call_user_func_array($name, []);", "DynamicName $name"),
        ("eval($code);", "DynamicRegistration eval($code)"),
        ("include $file;", "DynamicName $file"),
        (
            "require_once __DIR__ . $file;",
            "DynamicName __DIR__ . $file",
        ),
        (
            "class A { function __call($n, $a) {} }",
            "DynamicRegistration __call",
        ),
        (
            "class A { static function __callStatic($n, $a) {} }",
            "DynamicRegistration __callStatic",
        ),
        (
            "class A { function __get($n) {} }",
            "DynamicRegistration __get",
        ),
    ] {
        let text = format!("<?php {text}");
        assert_eq!(gaps(&facts(&text), &text), [expected], "{text}");
    }
    let known =
        "<?php require __DIR__ . '/a.php'; include 'b.php'; require dirname(__DIR__) . '/c.php';
        call_user_func('go'); $f = fn() => 1; $f(); $x->{'a'}(); $x::class;";
    assert_eq!(gaps(&facts(known), known), Vec::<String>::new());
}

#[test]
fn an_object_is_called_by_the_method_that_makes_it_callable() {
    let text = "<?php function f(Handler $go, \\Closure $next) { $go(1); $next(); }";
    assert_eq!(leads_from(text, "$go@2"), "ns:#Handler . __invoke");
    assert_eq!(gaps(&facts(text), text), ["DynamicName $next"]);
}

#[test]
fn a_function_named_as_a_value_is_no_call() {
    for (text, mark, expected) in [
        ("[X::class, 'm'];", "m", "class ns:#X . m"),
        ("[\\Acme\\X::class, 'm'];", "X", "import ns:Acme#X"),
        ("X::class;", "X", "module ns:#X"),
        ("'Acme\\X::m';", "m", "class ns:Acme#X . m"),
        ("'Acme\\X::m';", "X", "import ns:Acme#X"),
        ("\"X::m\";", "m", "class ns:#X . m"),
        ("m(...);", "m", "module ns:#m"),
        ("X::m(...);", "m", "class ns:#X . m"),
        ("(new X)->m(...);", "m", "ns:#X . m"),
        ("call_user_func([new X, 'm']);", "m", "ns:#X . m"),
    ] {
        let text = format!("<?php {text}");
        let facts = facts(&text);
        let found = references_at(&facts, &text, mark);
        let told: Vec<_> = found
            .iter()
            .map(|one| (one.role, target(&one.target)))
            .collect();
        assert_eq!(
            told,
            [(ReferenceRole::Value, expected.to_owned())],
            "{text}"
        );
    }
    // Two texts, or a value beside one, are a list like any other.
    let text =
        "<?php function f(X $x) { return [['a', 'b'], [$x, 'c'], ['k' => X::class, 'l' => 'd']]; }";
    let facts = facts(text);
    assert!(facts.references.iter().all(|one| one.name == "X"));
}

/// A search for one of them would otherwise say that this file does not use it.
#[test]
fn a_name_that_may_be_a_method_or_is_that_of_a_parameter_is_kept_as_a_word() {
    let text = "<?php function f($x) { go([$x, 'send'], limit: 1); }";
    assert_eq!(facts(text).words, ["limit", "send"]);
}

#[test]
fn a_member_is_taken_of_the_class_that_the_text_names() {
    let text = "<?php class Own extends Up {
        function f(Shop $shop) {
            self::one(); static::two(); parent::three(); $this->four(); $shop::five(); Shop::SIX;
            new self; new parent; new static;
        }
    }";
    for (mark, expected) in [
        ("one", "class ns:#Own . one"),
        ("two", "class this . two"),
        ("three", "parent . three"),
        ("four", "this . four"),
        ("five", "ns:#Shop . five"),
        ("SIX", "class ns:#Shop . SIX"),
        ("self@2", "file ns:#Own"),
        ("parent@2", "module ns:#Up"),
    ] {
        assert_eq!(leads_from(text, mark), expected, "{mark}");
    }
    // A text that names a class has no members of its own.
    let named = "<?php $x = Shop::class; $x::five();";
    assert_eq!(leads_from(named, "five"), "?UnknownReceiver . five");
    // Which class is made is known only to who calls.
    assert!(references_at(&facts(text), text, "static@2").is_empty());
    let last = "<?php final class Own { function f() { return new static; } }";
    assert_eq!(leads_from(last, "static"), "file ns:#Own");
}

#[test]
fn an_anonymous_class_is_named_by_its_place_and_can_be_followed() {
    let text = "<?php namespace Acme; class App {
        function run() {
            $x = new class(1) extends Base { function go() { $this->end(); } };
            $x->go();
            return new #[Mark] class {};
        }
    }";
    let facts = facts(text);
    let last = facts.declarations.last().unwrap();
    assert_eq!(last.site.span.start, offset(text, "class@3"));
    let names: Vec<_> = facts
        .declarations
        .iter()
        .map(|one| one.name.as_str())
        .collect();
    assert_eq!(
        names,
        ["App", "run", "class@App.run", "go", "class@App.run.2"]
    );
    assert_eq!(leads_from(text, "go@2"), "ns:Acme#class@App.run . go");
    let own = declared(&facts, "class@App.run");
    assert_eq!((own.kind, own.visibility), (Type, Private));
    assert_eq!(leads(&own.supertypes[0].path), "module ns:Acme#Base");
    // A call in it stands in its method, whose object it is of.
    let call = references_at(&facts, text, "end")[0];
    assert_eq!(call.source, Some(declared(&facts, "class@App.run::go").id));
    assert!(!declared(&facts, "class@App.run::go").replaceable);
    // What the class is made with is read where it is made.
    let text = "<?php class App {
        function run() { return new class($this->made(), self::TOP) extends Base {}; }
    }";
    let facts = facts_of("src/file.php", text.as_bytes());
    let around = Some(declared(&facts, "App::run").id);
    for (mark, expected) in [("made", "this . made"), ("TOP", "class ns:#App . TOP")] {
        let used = references_at(&facts, text, mark)[0];
        assert_eq!(
            (used.source, target(&used.target)),
            (around, expected.to_owned())
        );
    }
}

/// Without their class, its members would be told as functions and constants of the namespace.
#[test]
fn a_class_whose_name_is_too_long_for_facts_takes_its_members_with_it() {
    let text = format!(
        "<?php class {} {{ const TOP = 1; public $a; function __construct(public $b) {{}} }} class Own {{}}",
        "A".repeat(300)
    );
    let facts = facts(&text);
    let names: Vec<_> = facts
        .declarations
        .iter()
        .map(|one| one.name.as_str())
        .collect();
    assert_eq!(names, ["Own"]);
}

#[test]
fn a_template_declares_nothing_and_uses_what_it_names() {
    let text = "<?php /** @var \\Acme\\Block $block */ use Acme\\Shop; ?>
        <p><?= $block->name() ?></p>
        <?php if ($block): ?><?= Shop::make()->title ?><?php endif ?>
        <?php function helper() { go(); } ?>";
    let facts = facts_of("view/page.phtml", text.as_bytes());
    assert_eq!(facts.module, FileModule::Named(Vec::new()));
    assert!(facts.declarations.is_empty());
    let told: Vec<String> = facts
        .references
        .iter()
        .filter(|one| matches!(one.role, ReferenceRole::Call | ReferenceRole::Field))
        .map(|one| format!("{:?} {:?}", one.source, target(&one.target)))
        .collect();
    assert_eq!(
        told,
        [
            "None \"ns:Acme#Block~ . name\"",
            "None \"class ns:Acme#Shop . make\"",
            "None \"class ns:Acme#Shop.make() . title\"",
            "None \"module ns:#go\"",
        ]
    );
}

#[test]
fn a_property_that_runs_code_is_where_that_code_stands() {
    let text = "<?php class Own { public Shop $shop { get => $this->find(); set { $value; } } }";
    let facts = facts(text);
    let property = declared(&facts, "Own::shop").id;
    let used: Vec<_> = facts
        .references
        .iter()
        .map(|one| one.name.as_str())
        .collect();
    assert_eq!(used, ["Shop", "find"]);
    assert_eq!(
        references_at(&facts, text, "find")[0].source,
        Some(property)
    );
    assert_eq!(term(&facts.locals.last().unwrap().term), "ns:#Shop");
}

#[test]
fn a_digest_changes_with_what_users_depend_on_and_with_what_runs() {
    let base = "<?php /** @return Shop[] */ function get(array $a = [1]) { return go(\"a $b\"); }";
    let class = "<?php class Own { use Loud; private int $size = 1; public Shop $shop { get => 1; } const TOP = 1; }";
    let adapted = "<?php class Own { use Loud { go as public; stop as public end; } }";
    let free = "<?php function get() { return new Shop; }";
    let constant = "<?php const MAIN = new Shop;";
    let ends = "<?php function run(): mixed {
        for ($i = 0; $i < 3; ) { go($i); } yield; go(1); return; go(2) ?><?php }";
    let looped = "<?php function run() { for (;;): go(1); endfor; }";
    let page = "<?php function run($a) { ?><?= $a ?><?php }";
    let lines = "<?php function run($s, $a, $f, $z) {
        $x = yield; $s->go(); $x = $a; [$y] = $z; echo $a; ($f)(); }";
    // Whether the signature and the body of the declaration stay as they are.
    let mut wrong = Vec::new();
    for (base, name, from, to, signature, body) in [
        (base, "get", ") {", ")\n{ // why\n", true, true),
        (base, "get", "function get", "function other", true, true),
        (base, "get", "[1]", "[1,]", true, true),
        (base, "get", "Shop[] ", "Mail[] ", false, true),
        (base, "get", "Shop[] ", "Shop[] all of them ", true, true),
        (base, "get", "array $a", "$a", false, true),
        (base, "get", "a $b", "a  $b", true, false),
        (free, "get", "new Shop", "new Mail", false, false),
        (class, "Own", "use Loud", "use Quiet", false, true),
        (class, "Own", "int $size", "string $size", true, true),
        // Who may name a method of a trait is said by a member that has no name of its own, unless it
        // gives the method another one.
        (
            adapted,
            "Own",
            "go as public",
            "go as protected",
            false,
            true,
        ),
        (adapted, "Own", "public end", "protected end", true, true),
        (
            adapted,
            "Own::end",
            "public end",
            "protected end",
            false,
            true,
        ),
        (
            class,
            "Own::size",
            "private int",
            "private string",
            false,
            true,
        ),
        (class, "Own::size", "private int", "public int", false, true),
        (class, "Own::size", "$size = 1", "$size = 2", true, false),
        (class, "Own::shop", "=> 1", "=> 2", true, false),
        (class, "Own::TOP", "TOP = 1", "TOP = 2", true, false),
        (constant, "MAIN", "new Shop", "new Mail", false, false),
        // The mark behind a statement says nothing, but for where it says what belongs to what.
        (ends, "run", "go(2) ?>", "go(2); ?>", true, true),
        (ends, "run", "3; ) {", "3; ); {", true, false),
        (ends, "run", "0; $i < 3; )", "0; ; $i < 3)", true, false),
        (ends, "run", "return; go", "return go", true, false),
        (ends, "run", "yield; go", "yield go", true, false),
        (looped, "run", "endfor;", "endfor /* why */;", true, true),
        // What follows would go on with the statement.
        (lines, "run", "yield; $s", "yield $s", true, false),
        (lines, "run", "$a; [$y]", "$a [$y]", true, false),
        (lines, "run", "$a; ($f)", "$a ($f)", true, false),
        // One of the marks that begin a part of the program writes what follows it.
        (page, "run", "<?= $a", "<?php $a", true, false),
        // What stands behind a declaration is no part of it.
        (
            class,
            "Own::TOP",
            "TOP = 1;",
            "TOP = 1; const END = 1;",
            true,
            true,
        ),
        // Before the end nothing can, whatever is said there.
        (ends, "run", "go(2) ?>", "go(2); /* why */ ?>", true, true),
    ] {
        let changed = base.replace(from, to);
        assert_ne!(base, changed);
        let (before, after) = (facts(base), facts(&changed));
        let renamed = if to.contains("other") { "other" } else { name };
        let (before, after) = (declared(&before, name), declared(&after, renamed));
        let same = (
            before.signature == after.signature,
            before.body == after.body,
        );
        if same != (signature, body) {
            wrong.push(format!("{from} to {to}: the same are {same:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_file_for_tests_is_known_by_the_names_that_php_gives_them() {
    for (file, expected) in [
        ("src/PostTest.php", true),
        ("Test/Unit/Post.php", true),
        ("Tests/Post.php", true),
        ("src/Post.php", false),
        ("src/Latest.php", false),
    ] {
        let facts = facts_of(file, b"<?php class Post {}");
        assert_eq!(facts.declarations[0].test, expected, "{file}");
    }
    // Beside other classes, those that hold tests are told by their own name.
    let facts = facts("<?php class PostTest { function testIt() {} } class Post {}");
    let told: Vec<bool> = facts.declarations.iter().map(|one| one.test).collect();
    assert_eq!(told, [true, true, false]);
}

#[test]
fn what_cannot_be_parsed_leaves_a_gap_and_the_rest_is_read() {
    let text = "<?php function a() { b(); } class { $broken; } function c() { d(); }";
    let facts = facts(text);
    assert!(
        facts
            .gaps
            .iter()
            .any(|gap| gap.reason == GapReason::GrammarError)
    );
    assert_eq!(references_at(&facts, text, "b").len(), 1);
    assert_eq!(references_at(&facts, text, "d").len(), 1);
}

#[test]
fn a_text_that_is_nested_deep_or_runs_long_is_read_without_room_on_the_stack() {
    let deep = 20_000;
    let texts = [
        format!("{}$x{}", "(".repeat(deep), ")".repeat(deep)),
        format!("{}$x{}", "[".repeat(deep), "]".repeat(deep)),
        format!("{}$x = 1;{}", "if ($x) {".repeat(deep), "}".repeat(deep)),
        format!("{}$x = 1;{}", "while ($x) {".repeat(deep), "}".repeat(deep)),
        format!("$x{}", "->next()".repeat(deep)),
        format!("$x{}", " && $x".repeat(deep)),
        format!("{}1", "fn() => ".repeat(deep)),
        format!("/** @var {}T $x */", "(".repeat(deep)),
        format!("if ($x) {{}} {}", "elseif ($x) {}".repeat(deep)),
    ];
    for text in texts {
        let facts = facts(&format!("<?php {text}; last();"));
        let last = facts.references.last().map(|one| one.name.as_str());
        assert_eq!(last, Some("last"), "{}", &text[..20]);
    }
}
