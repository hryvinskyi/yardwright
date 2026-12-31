use yw_code_model::names::Ecosystem;
use yw_code_model::reader::OutsideTarget;

use super::outside;

#[test]
fn a_symbol_of_another_package_says_its_package_its_version_and_its_name() {
    let target = |ecosystem: Ecosystem, package: &str, name: &str, version: Option<&str>| {
        Some(OutsideTarget {
            ecosystem,
            package: package.into(),
            module: None,
            name: name.into(),
            versions: version.into_iter().map(str::to_owned).collect(),
        })
    };
    for (symbol, expected) in [
        (
            "tool cargo core 1.99.1 option/Option#unwrap().",
            target(Ecosystem::cargo(), "core", "unwrap", Some("1.99.1")),
        ),
        (
            "tool cargo core . option/impl#[`Option<T>`]unwrap(+1).",
            target(Ecosystem::cargo(), "core", "unwrap", None),
        ),
        (
            "tool npm @acme/mail 2.0.0 `src/post.ts`/Post#",
            target(Ecosystem::npm(), "@acme/mail", "Post", Some("2.0.0")),
        ),
        (
            "tool composer acme/mail 1.0 Acme/Mail#`od``d`.",
            target(Ecosystem::composer(), "acme/mail", "od`d", Some("1.0")),
        ),
        (
            "tool pip two  words 1.0 post/STEPS.",
            target(Ecosystem::python(), "two words", "STEPS", Some("1.0")),
        ),
        (
            "tool cargo log 0.4.0 macros/info!",
            target(Ecosystem::cargo(), "log", "info", Some("0.4.0")),
        ),
        // Nothing can be said of these.
        ("tool cargo post 0.1.0 Parcel#open().", None),
        ("tool swarm core 1.0 option/Option#unwrap().", None),
        ("tool cargo . 1.0 option/Option#unwrap().", None),
        ("tool cargo core 1.0 option/Option#unwrap().(to)", None),
        ("tool cargo core 1.0 option/Option#[T]", None),
        ("tool cargo core 1.0 option/`Option", None),
        ("tool cargo core 1.0 option", None),
        ("tool cargo core 1.0 ", None),
        ("local 4", None),
        ("", None),
    ] {
        let is_here = |ecosystem: &Ecosystem, package: &str| {
            *ecosystem == Ecosystem::cargo() && package == "post"
        };
        assert_eq!(outside(symbol, is_here), expected, "{symbol}");
    }
}
