//! Which definition of the old state is which one of the new.

use super::programs::{changes, program, wide};
use crate::{Delta, impact};

const LONG: &str = "1 2 3 4 5 6 7 8 9 1 2 3 4 5 6 7 8 9 1 2 3 4 5 6 7";

type Files<'a> = &'a [(&'a str, &'a str)];

/// What changed, in the order of the words.
fn told(before: Files<'_>, after: Files<'_>) -> Vec<String> {
    let long = |files: Files<'_>| {
        let files: Vec<(&str, String)> = files
            .iter()
            .map(|(name, text)| (*name, text.replace("LONG", LONG)))
            .collect();
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(name, text)| (*name, text.as_str()))
            .collect();
        program(&files)
    };
    let (before, after) = (long(before), long(after));
    let delta = Delta::between(&before.reader, &after.reader).unwrap();
    let answer = impact(&before.engine(), &after.engine(), &delta, &wide(), None).unwrap();
    let mut told = changes(&answer.result);
    told.sort();
    told
}

#[test]
fn a_pair_needs_a_ground_that_nothing_else_has_as_well() {
    let same = "the body is the same, the signature is the same";
    let rows: &[(&str, Files<'_>, Files<'_>, &[&str])] = &[
        (
            "a body is known again wherever it stands and whatever its header became",
            &[("a", "fn one { LONG }"), ("b", "")],
            &[("a", ""), ("b", "fn two(more) { LONG }")],
            &["renamed a#one -> b#two, the body is the same"],
        ),
        (
            "a short body says something only beside an equal header in the same place",
            &[("a", "fn one(x) { 1 }"), ("b", "")],
            &[("a", "fn two(x) { 1 }"), ("b", "")],
            &[&format!("renamed a#one -> a#two, {same}")],
        ),
        (
            "a short body in another place",
            &[("a", "fn one(x) { 1 }"), ("b", "")],
            &[("a", ""), ("b", "fn two(x) { 1 }")],
            &["added b#two", "removed a#one"],
        ),
        (
            "a short body under another header",
            &[("a", "fn one(x) { 1 }")],
            &[("a", "fn two(y) { 1 }")],
            &["added a#two", "removed a#one"],
        ),
        (
            "a body that calls itself is another one after a rename",
            &[("a", "fn one(x) { one 1 2 }")],
            &[("a", "fn two(x) { two 1 2 }")],
            &["renamed a#one -> a#two, the signature is the same"],
        ),
        (
            "a body that calls itself and has another length",
            &[("a", "fn one(x) { one 1 2 }")],
            &[("a", "fn two(x) { two 1 }")],
            &["added a#two", "removed a#one"],
        ),
        (
            "an equal header and length say nothing of bodies that differ",
            &[("a", "fn one(x) { helper 2 }")],
            &[("a", "fn two(x) { other 4 }")],
            &["added a#two", "removed a#one"],
        ),
        (
            "two that fit equally well are both named, and none is taken",
            &[("a", "fn one { LONG }")],
            &[
                ("a", ""),
                ("b", "fn two { LONG }"),
                ("c", "fn three { LONG }"),
            ],
            &[
                "added b#two or src/a.rs#one",
                "added c#three or src/a.rs#one",
                "removed a#one or src/b.rs#two or src/c.rs#three",
            ],
        ),
        (
            "of two that fit the better one is taken",
            &[("a", "fn one { LONG }")],
            &[("a", "fn two { LONG }"), ("b", "fn three { LONG }")],
            &["added b#three", &format!("renamed a#one -> a#two, {same}")],
        ),
        (
            "a definition of another kind is another one",
            &[("a", "fn one { LONG }\ntype Store\nend")],
            &[("a", "type Store\n  fn one { LONG }\nend")],
            &["added a#Store::one", "removed a#one"],
        ),
        (
            "the same name elsewhere",
            &[("a", "fn one(x) { 1 }"), ("b", "")],
            &[("a", ""), ("b", "fn one(x) { 1 }")],
            &[&format!("moved a#one -> b#one, {same}")],
        ),
        (
            "the same name elsewhere with nothing else in common",
            &[("a", "fn one(x) { 1 }"), ("b", "")],
            &[("a", ""), ("b", "fn one(y) { 2 }")],
            &["added b#one", "removed a#one"],
        ),
        (
            "what a renamed type holds goes with it",
            &[("a", "type Store(x)\n  fn open { 1 }\n  fn shut { 1 }\nend")],
            &[("a", "type Shop(x)\n  fn open { 1 }\n  fn shut { 2 }\nend")],
            &[
                "body changed a#Store::shut -> a#Shop::shut, the signature is the same",
                "renamed a#Store -> a#Shop, the signature is the same",
            ],
        ),
        (
            "the blocks of a renamed type go with it",
            &[(
                "a",
                "type Store(x)\nend\nblock Store\n  fn open { 1 }\nend\nblock Store\n  fn shut { 1 }\nend",
            )],
            &[(
                "a",
                "type Shop(x)\nend\nblock Shop\n  fn open { 1 }\nend\nblock Shop\n  fn shut { 1 }\nend",
            )],
            &["renamed a#Store -> a#Shop, the signature is the same"],
        ),
        (
            "two of one name in one file are told apart by what they hold",
            &[("a", "fn one { 1 }\nfn one { 2 }")],
            &[("a", "fn one { 2 }\nfn one { 3 }")],
            &["body changed a#one -> a#one"],
        ),
    ];
    for (case, before, after, expected) in rows {
        assert_eq!(told(before, after), *expected, "{case}");
    }
}

#[test]
fn of_many_that_fit_equally_well_some_are_named_and_the_others_counted() {
    for (count, more) in [(11, "1 more fits as well"), (13, "3 more fit as well")] {
        let of = |name: &str| -> String {
            let one = |number: usize| format!("fn {name}{number} {{ LONG }}\n");
            (10..10 + count).map(one).collect()
        };
        let told = told(&[("a", &of("old"))], &[("a", &of("new"))]);
        assert_eq!(told.len(), 2 * count);
        for change in &told {
            assert_eq!(change.matches(" or src/a.rs#").count(), 10, "{change}");
            let is_told = |name: &str| change.ends_with(&format!("#{name}19; {more}"));
            assert!(is_told("old") || is_told("new"), "{change}");
        }
    }
}
