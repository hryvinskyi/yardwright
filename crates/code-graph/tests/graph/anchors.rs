//! Whether the code that a note cites is still what it was.

use yw_code_graph::{Anchor, Error, Evidence, Part, Verdict, View};

use crate::support::Checkout;

fn reference(path: &str, symbol: &str, part: Part) -> Anchor {
    Anchor {
        id: "Delivery.md#^entry".into(),
        path: path.into(),
        symbol: symbol.into(),
        part,
    }
}

#[test]
fn anchors_distinguish_signatures_implementations_and_formatting() {
    for (path, source) in [
        (
            "client.rs",
            r#"struct Mail; impl Mail { fn send(n: i32) { if n > 1 { log("a b"); } } fn other(){log("x");} }"#,
        ),
        (
            "client.php",
            r#"<?php class Mail { function send(int $n) { if ($n > 1) { log("a b"); } } function other(){log("x");} }"#,
        ),
    ] {
        let checkout = Checkout::of(&[(path, source)]);
        let base = checkout.commit();
        let citations = [
            reference(path, "Mail::send", Part::Definition),
            reference(path, "Mail::send", Part::Signature),
        ];
        let compare = |text: &str, expected: [Verdict; 2]| {
            checkout.write(path, text);
            let report = checkout
                .graph
                .check_anchors(&base, &View::Working, &citations)
                .unwrap();
            let verdicts: Vec<_> = report.checks.iter().map(|one| one.verdict).collect();
            assert_eq!(verdicts, expected, "{path} {text}");
            assert_eq!(report.all_unchanged, expected == [Verdict::Unchanged; 2]);
        };
        compare(
            &source
                .replace("send(", "\n    send ( ")
                .replace(" > 1", "  >  1")
                .replace("log(\"x\")", "other()"),
            [Verdict::Unchanged; 2],
        );
        compare(
            &source.replace("a b", "a  b"),
            [Verdict::Changed, Verdict::Unchanged],
        );
        compare(
            &source.replace("> 1", "> 2"),
            [Verdict::Changed, Verdict::Unchanged],
        );
        compare(
            &source.replace("log(", "audit("),
            [Verdict::Changed, Verdict::Unchanged],
        );
        compare(
            &source.replace("i32", "i64").replace("int ", "float "),
            [Verdict::Changed; 2],
        );
        compare(&source.replace("send(", "deliver("), [Verdict::Missing; 2]);
        compare(&source.replace("send(", "send(("), [Verdict::Uncertain; 2]);
        checkout.remove(path);
        let check = |view: &View| {
            let checked = checkout.graph.check_anchors(&base, view, &citations);
            checked.unwrap()
        };
        assert_eq!(check(&View::Working).checks[0].verdict, Verdict::Missing);
        assert!(check(&View::Staged).all_unchanged);
        assert!(!checkout.cache().exists());
    }
}

#[test]
fn an_uncertain_anchor_never_clears_a_review() {
    let checkout = Checkout::of(&[
        ("lib.rs", "trait Port {fn call(&self);} fn run() {}"),
        ("main.php", "<?php function route() {}\n"),
        ("main.ts", "export const save = (n: number) => n + 1;"),
        ("config.ini", "mode=1"),
    ]);
    let base = checkout.commit();
    checkout.write(
        "lib.rs",
        "trait Port {fn call(&self);} fn run() {} mod child{ fn run() {} }",
    );
    checkout.write("main.ts", "export const save = (n: number) => n + 2;");
    let references = [
        reference("lib.rs", "Port::call", Part::Definition),
        reference("lib.rs", "run", Part::Signature),
        reference("config.ini", "mode", Part::Definition),
        reference("main.php", "route", Part::Definition),
        reference("main.ts", "save", Part::Signature),
        reference("main.ts", "save", Part::Definition),
        reference("main.ts", "absent", Part::Definition),
    ];
    let check = |anchors: &[Anchor]| checkout.graph.check_anchors(&base, &View::Working, anchors);
    let report = check(&references).unwrap();
    assert!(!report.all_unchanged);
    let verdicts: Vec<_> = report.checks.iter().map(|one| one.verdict).collect();
    assert_eq!(
        verdicts,
        [
            Verdict::Uncertain,
            Verdict::Uncertain,
            Verdict::Uncertain,
            Verdict::Unchanged,
            Verdict::Unchanged,
            Verdict::Changed,
            Verdict::Uncertain
        ]
    );
    let why = |at: usize| match &report.checks[at].after {
        Evidence::Matched { .. } => "matched",
        Evidence::Missing { reason } | Evidence::Uncertain { reason } => *reason,
    };
    assert_eq!(
        [why(0), why(1), why(2), why(6)],
        [
            "no_implementation",
            "ambiguous_declaration",
            "unsupported_language",
            "symbol_not_found"
        ]
    );
    checkout.write("main.php", &" ".repeat(2 * 1024 * 1024 + 1));
    let unavailable = check(&references[3..4]).unwrap();
    assert_eq!(unavailable.checks[0].verdict, Verdict::Uncertain);
    for refused in [
        &[][..],
        &[reference("../other.php", "run", Part::Definition)],
    ] {
        assert!(matches!(check(refused), Err(Error::Anchors)));
    }
}
