//! Members of types: a property beside a method of the same name, and a contract beside what fulfils
//! it.

use yw_code_graph::{Limits, View};
use yw_code_model::answer::Found;
use yw_code_model::facts::DeclarationKind;

use crate::support::{
    Checkout, changes, consumers, label, links, only_node, place, roots, uses, written,
};

const COMPOSER: &str = r#"{"name": "acme/shop", "autoload": {"psr-4": {"Acme\\Shop\\": "src/"}}}"#;

const KERNEL: &str = "<?php
namespace Acme\\Shop;
class Kernel {
    private ModuleMap $map;
    private function moduleMap(): ModuleMap { return $this->map; }
    public function dirs(): array { return $this->moduleMap()->enabledDirs(); }
}
";

const MODULE_MAP: &str = "<?php
namespace Acme\\Shop;
final class ModuleMap {
    private array $enabledDirs = [];
    public function enabledDirs(): array { return $this->enabledDirs; }
}
";

#[test]
fn a_method_and_a_property_of_one_name_are_told_apart_at_every_place() {
    let checkout = Checkout::of(&[
        ("composer.json", COMPOSER),
        ("src/Kernel.php", KERNEL),
        ("src/ModuleMap.php", MODULE_MAP),
    ]);
    let ask = |file: &str, text: &str, line, nth| {
        checkout.explore(&place(file, text, line, "enabledDirs", nth))
    };
    let call = "src/Kernel.php#Kernel::dirs calls src/ModuleMap.php#ModuleMap::enabledDirs";
    let read = "src/ModuleMap.php#ModuleMap::enabledDirs references \
                src/ModuleMap.php#ModuleMap::enabledDirs";

    // Where it is called, and where it is declared.
    for method in [
        ask("src/Kernel.php", KERNEL, 6, 0),
        ask("src/ModuleMap.php", MODULE_MAP, 5, 0),
    ] {
        assert_eq!(only_node(&method).kind, DeclarationKind::Method);
        assert_eq!(uses(&method), [call]);
    }
    // Where it is read, and where it is declared.
    for property in [
        ask("src/ModuleMap.php", MODULE_MAP, 5, 1),
        ask("src/ModuleMap.php", MODULE_MAP, 4, 0),
    ] {
        assert_eq!(only_node(&property).kind, DeclarationKind::Field);
        assert_eq!(uses(&property), [read]);
    }

    let base = checkout.commit();
    let callers = |checkout: &Checkout| uses(&checkout.explore("ModuleMap::enabledDirs()"));
    let before = callers(&checkout);
    assert_eq!(before, [call]);
    checkout.write(
        "src/ModuleMap.php",
        &MODULE_MAP.replace("$enabledDirs =", "$directories ="),
    );
    assert_eq!(callers(&checkout), before);
    let near = Limits {
        depth: 1,
        ..Limits::default()
    };
    let answer = checkout.impact(&base, &View::Working, near);
    assert_eq!(
        changes(&answer),
        [
            "removed src/ModuleMap.php#ModuleMap::enabledDirs",
            "added src/ModuleMap.php#ModuleMap::directories",
        ]
    );
    assert_eq!(consumers(&answer), [format!("broken before {read}")]);
}

#[test]
fn a_promoted_property_and_calls_on_one_line_keep_their_places_in_a_text_of_many_bytes() {
    let text = "<?php\r\nclass Store {\r\n  function __construct(private array $items) {}\r\n  function items(): array { return $this->items; }\r\n}\r\nclass App {\r\n  function store(): Store { return new Store([]); }\r\n  function run() { $s = 'Привіт 🌍'; $this->store()->items(); $this->store()->items(); }\r\n}\r\n";
    let checkout = Checkout::of(&[("app.php", text)]);
    let ask = |line, nth| checkout.explore(&place("app.php", text, line, "items", nth));
    let property = ask(4, 1);
    assert_eq!(only_node(&property).kind, DeclarationKind::Field);
    assert_eq!(
        uses(&property),
        ["app.php#Store::items references app.php#Store::items"]
    );

    let method = ask(8, 1);
    assert_eq!(only_node(&method).kind, DeclarationKind::Method);
    let call = "app.php#App::run calls app.php#Store::items";
    assert_eq!(uses(&method), [call, call]);
    let places: Vec<_> = method
        .result
        .links
        .iter()
        .filter(|link| label(link.from()) == "app.php#App::run")
        .map(|link| link.at().span)
        .collect();
    assert_eq!(places.len(), 2);
    assert!(places[0].start < places[1].start);
    assert!(
        written(&method, &[("app.php", text)])
            .iter()
            .all(|word| word == "items")
    );
    assert_eq!(ask(8, 0).result.roots, method.result.roots);
    assert_eq!(
        checkout.explore("Store::items()").result.roots[0].address,
        method.result.roots[0].address
    );
}

#[test]
fn a_contract_is_called_and_its_implementations_stand_apart_those_for_tests_marked() {
    let checkout = Checkout::of(&[
        (
            "Cargo.toml",
            "[package]\nname = \"post\"\nversion = \"0.1.0\"\n",
        ),
        (
            "src/lib.rs",
            r"
pub trait Transport { fn send(&self); }
struct Client;
impl Transport for Client { fn send(&self) {} }
#[cfg(test)]
mod tests {
    use super::Transport;
    struct Mock;
    impl Transport for Mock { fn send(&self) {} }
}
struct Agent<'a> { program: &'a dyn Transport }
fn run(agent: Agent<'_>) { let worker = agent.program; worker.send(); }
fn direct(t: &dyn Transport) { t.send(); }
struct Other;
impl Other { fn send(&self) {} }
fn unrelated(t: Other) { t.send(); }
",
        ),
    ]);
    let answer = checkout.explore("Who uses Transport::send?");
    assert_eq!(roots(&answer), ["src/lib.rs#Transport::send"]);
    let mut calls = uses(&answer);
    calls.sort();
    assert_eq!(
        calls,
        [
            "src/lib.rs#direct calls src/lib.rs#Transport::send",
            "src/lib.rs#run calls src/lib.rs#Transport::send",
        ]
    );
    let is_test = |key| {
        let mut nodes = answer.result.nodes.iter();
        nodes.find(|node| node.key == key).unwrap().test
    };
    let implementations: Vec<_> = answer
        .result
        .implementations
        .iter()
        .map(|one| {
            (
                label(&one.implementation),
                is_test(one.implementation.clone()),
            )
        })
        .collect();
    assert_eq!(
        implementations,
        [
            ("src/lib.rs#<Client as Transport>::send", false),
            ("src/lib.rs#tests::<Mock as Transport>::send", true),
        ]
    );
    assert!(!links(&answer).iter().any(|link| link.contains("unrelated")));

    let same_beginning = checkout.explore("Transport::se*");
    assert_eq!(
        same_beginning.result.roots[0].address,
        answer.result.roots[0].address
    );
    let two = checkout.explore("Transport::send Other::send");
    assert_eq!(two.found(), Found::Yes);
    assert_eq!(
        roots(&two),
        ["src/lib.rs#Transport::send", "src/lib.rs#Other::send"]
    );
}

#[test]
fn an_interface_is_fulfilled_by_the_members_of_its_own_language() {
    let checkout = Checkout::of(&[
        (
            "a.php",
            "<?php interface Port { function send(); } class Letter implements Port { function send() {} function close() {} }",
        ),
        (
            "b.ts",
            "interface Port { send(): void; } class Note implements Port { send() {} close() {} }",
        ),
    ]);
    for (path, implementation) in [("a.php", "a.php#Letter::send"), ("b.ts", "b.ts#Note::send")] {
        let answer = checkout.explore(&format!("{path}#Port::send"));
        let found: Vec<_> = answer
            .result
            .implementations
            .iter()
            .map(|one| (label(&one.contract), label(&one.implementation)))
            .collect();
        assert_eq!(
            found,
            [(format!("{path}#Port::send").as_str(), implementation)]
        );
    }
}
