//! Where an address leads, and what is said when it leads nowhere.

use std::cell::Cell;

use super::support::{Code, Until, address, words};
use crate::{Doubt, Found, Level, NoProof};

fn shop() -> Code {
    Code::of(&[
        (
            "packages/mail/src/Sender.php",
            "<?php class Sender extends Base { function send() {} }",
        ),
        (
            "packages/mail/src/Base.php",
            "<?php class Base { function stop() {} private function own() {} }",
        ),
        (
            "packages/mail/src/Queue/Sender.php",
            "<?php namespace Queue; class Worker extends Gone { }",
        ),
        (
            "packages/order/src/Order.php",
            "<?php class Order { function total() {} function total() {} }",
        ),
        (
            "packages/order/src/Rules/Limit.php",
            "<?php namespace Order\\Rules; class Limit { public int $most = 1; }",
        ),
        (
            "packages/order/src/broken.php",
            "<?php class Broken { function ( }",
        ),
        ("packages/order/config/services.yaml", "a: b"),
        ("tests/LimitTest.php", "<?php class LimitTest {}"),
        (
            "twice/a.php",
            "<?php function before_push() {} class Twice {}",
        ),
        (
            "twice/b.php",
            "<?php function before_push() {} class Twice {}",
        ),
        (
            "packages/order/src/ask.php",
            "<?php function ask($one) { $one->fetch(); }",
        ),
    ])
    .with_package("acme/mail", "packages/mail")
}

#[test]
fn a_path_is_found_whole_or_by_its_end_with_the_ending_or_without() {
    let shop = shop();
    for (written, expected) in [
        ("packages/mail/src/Base.php", "packages/mail/src/Base.php"),
        ("./packages/mail/src/Base.php", "packages/mail/src/Base.php"),
        ("mail/src/Base", "packages/mail/src/Base.php"),
        ("Base.php", "packages/mail/src/Base.php"),
        ("packages/mail/src", "packages/mail/src"),
        ("order/config/", "packages/order/config"),
        ("Queue/Sender.php", "packages/mail/src/Queue/Sender.php"),
        // An end is counted in whole parts.
        ("ail/src/Base.php", "nothing"),
        ("src/Sender.php", "packages/mail/src/Sender.php"),
        (
            "Sender.php",
            "one of packages/mail/src/Queue/Sender.php, packages/mail/src/Sender.php",
        ),
        (
            "packages/mail/src/base.php",
            "written packages/mail/src/Base.php",
        ),
        ("src/base.php", "written packages/mail/src/Base.php"),
        ("packages/mail/src/Gone.php", "no file"),
        ("Gone.php", "nothing"),
        ("acme/gone", "nothing"),
        ("orders/new", "nothing"),
        ("../mail/src/Base.php", "nothing"),
    ] {
        assert_eq!(shop.told(&address(written)), expected, "{written}");
    }
}

#[test]
fn the_package_of_a_text_comes_before_the_same_end_elsewhere() {
    let shop = Code::of(&[
        ("packages/mail/src/Mail.php", "<?php"),
        ("packages/order/src/Mail.php", "<?php"),
    ])
    .with_package("acme/mail", "packages/mail");
    let of = |written, package| {
        let lookup = shop.ask(&address(written), package, None, &Until(None));
        words(&lookup.found)
    };
    assert_eq!(
        of("src/Mail.php", Some("acme/mail")),
        "packages/mail/src/Mail.php"
    );
    assert_eq!(of("src/Gone.php", Some("acme/mail")), "no file");
    for package in [None, Some("acme/unknown")] {
        let both = "one of packages/mail/src/Mail.php, packages/order/src/Mail.php";
        assert_eq!(of("src/Mail.php", package), both);
    }
}

#[test]
fn a_file_that_the_graph_leaves_out_is_not_said_to_be_gone() {
    let shop = shop().with_large("packages/order/src/data.php");
    for written in [
        "README.md",
        "packages/mail/composer.json",
        ".github/workflows/ci.yml",
        "packages/mail/vendor/acme/a.php",
        "packages/mail/src/.env",
        "packages/order/src/data.php",
        "packages/order/src/data.php::Data",
    ] {
        assert_eq!(
            shop.told(&address(written)),
            "not in the graph",
            "{written}"
        );
    }
}

#[test]
fn a_symbol_is_found_where_it_is_declared_and_what_is_not_sure_is_said() {
    let shop = shop();
    for (written, expected) in [
        ("Sender", "packages/mail/src/Sender.php#Sender"),
        ("Sender::send", "packages/mail/src/Sender.php#Sender::send"),
        (
            "mail/src/Sender.php::send",
            "packages/mail/src/Sender.php#Sender::send",
        ),
        // What a type above declares is found there.
        ("Sender::stop", "packages/mail/src/Base.php#Base::stop"),
        (
            "src/Sender.php::Sender::stop",
            "packages/mail/src/Base.php#Base::stop",
        ),
        // Of two files of one end the one that has it is meant.
        (
            "Sender.php::Worker",
            "packages/mail/src/Queue/Sender.php#Worker",
        ),
        (
            "Order::Rules::Limit",
            "packages/order/src/Rules/Limit.php#Limit",
        ),
        (
            "Limit::$most",
            "packages/order/src/Rules/Limit.php#Limit::most",
        ),
        ("Limit::$least", "no symbol"),
        ("Sender::gone", "no symbol"),
        // The code calls it and declares it nowhere, so a library has it, maybe in a type called so too.
        ("Sender::fetch", "unproven ExternalPackage"),
        ("src/Order.php::gone", "no symbol"),
        ("src/gone.php::Gone", "no file"),
        ("Worker::gone", "unproven UnresolvedName"),
        ("src/broken.php::gone", "not read"),
        ("services.yaml::a", "not read"),
        (
            "Order::total",
            "one of packages/order/src/Order.php#Order::total",
        ),
        ("order::total", "nothing"),
        ("isGone", "nothing"),
        // A single word is no member, and of several things only a type is surely meant.
        ("send", "nothing"),
        ("before_push", "nothing"),
        ("Twice", "one of twice/a.php#Twice, twice/b.php#Twice"),
    ] {
        assert_eq!(shop.told(&address(written)), expected, "{written}");
    }
}

#[test]
fn a_definition_comes_before_one_of_its_name_that_is_for_tests() {
    let code = Code::of(&[(
        "src/lib.rs",
        "pub fn gate() {}\n#[cfg(test)]\nmod tests { fn gate() {} #[test] fn only_here() {} }",
    )]);
    assert_eq!(code.told(&address("gate")), "src/lib.rs#gate");
    assert_eq!(
        code.told(&address("only_here")),
        "src/lib.rs#tests::only_here"
    );
}

#[test]
fn an_answer_that_was_not_finished_says_neither_yes_nor_no() {
    let shop = shop();
    for left in 0..3 {
        let budget = Until(Some(Cell::new(left)));
        let found = shop
            .ask(&address("Sender::gone"), None, None, &budget)
            .found;
        assert_eq!(found, Found::Unsure(Doubt::NotFinished), "{left}");
    }
}

#[test]
fn a_level_that_a_place_does_not_have_is_told_and_no_other_is_taken_for_it() {
    let shop = shop();
    for (written, level, why) in [
        ("packages/mail", Level::Text, NoProof::NoSuchLevel),
        ("services.yaml", Level::Definition, NoProof::NoSuchLevel),
        ("Sender::send", Level::Text, NoProof::NoSuchLevel),
        ("services.yaml:1", Level::Text, NoProof::NoText),
    ] {
        let located = shop.located(&address(written), Some(level));
        assert_eq!(located.proof, Err(why), "{written}");
    }
}

#[test]
fn an_inherited_member_stands_on_every_file_up_to_its_own() {
    let text = "<?php class Sender extends Base { function send() {} }";
    let base = "<?php class Base { function stop() {} }";
    let files = |sender: &str, base: &str| {
        let code = Code::of(&[("Sender.php", sender), ("Base.php", base)]);
        let files = |written| code.located(&address(written), None).files;
        [files("Sender::stop"), files("Sender::send")]
    };
    let [stop, send] = files(text, base);
    let longer = format!("{base}\n");
    let [stop_after, send_after] = files(text, &longer);
    assert_ne!(stop, stop_after);
    assert_eq!(send, send_after);
    let longer = format!("{text}\n");
    assert_ne!(files(&longer, base)[0], stop);
}
