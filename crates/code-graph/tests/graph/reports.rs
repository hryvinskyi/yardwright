//! What a report of coverage saw a test run.

use std::fs;

use serde_json::{Value, json};
use yw_code_graph::{Observed, View};
use yw_code_model::answer::{Answer, Exploration};
use yw_code_model::evidence::{Evidence, TestResult};

use crate::builds::digest;
use crate::support::{Checkout, label};

const LIB: &str = "pub fn pack(deep: bool) -> u8 {
    if deep {
        return seal();
    }
    1
}
pub fn seal() -> u8 {
    2
}
pub fn idle() -> u8 {
    3
}
pub fn asleep() -> u8 {
    4
}
#[cfg(test)]
mod tests {
    #[test]
    fn packs() {
        super::pack(true);
    }
}
";

/// The first test runs `pack` and `seal`. What ran `idle` has no name, and nothing ran `asleep`.
const REPORT: &str = "TN:packs_deeply
SF:src/lib.rs
FN:1,pack
FNDA:1,pack
DA:2,1
DA:3,1
DA:5,0
DA:8,1
DA:11,0
end_of_record
TN:
SF:src/lib.rs
DA:11,4
DA:14,0
end_of_record
SF:vendor/letters.rs
DA:1,1
end_of_record
";

struct Report<'c> {
    checkout: &'c Checkout,
    text: String,
    said: Value,
}

impl<'c> Report<'c> {
    fn of(checkout: &'c Checkout, revision: &str, text: &str) -> Self {
        Self {
            checkout,
            text: text.to_owned(),
            said: json!({
                "revision": revision, "build": "debug", "tool": "counter", "version": "1",
                "sha256": digest(text.as_bytes()), "tests": { "packs_deeply": "failed" },
            }),
        }
    }

    fn import(&self) -> yw_code_graph::Result<Observed> {
        let at = |name: &str| self.checkout.temp.path().join(name);
        fs::write(at("report.info"), &self.text).unwrap();
        fs::write(at("report.json"), self.said.to_string()).unwrap();
        let graph = &self.checkout.graph;
        graph.import_coverage(&at("report.info"), &at("report.json"))
    }
}

/// Which tests are told of a definition: by their name when they were seen, by their definition when
/// calls lead from them.
fn tests(answer: &Answer<Exploration>) -> Vec<String> {
    let root = answer.result.roots[0].address.key();
    let tests = answer.result.tests.iter();
    tests
        .filter(|test| test.of == root)
        .map(|test| match (test.observed, &test.test, &test.name) {
            (true, None, Some(name)) => format!("saw {name}"),
            (true, None, None) => "saw one".to_owned(),
            (false, Some(key), None) => format!("led to by {}", label(key)),
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn a_report_names_the_test_that_ran_a_definition_apart_from_those_that_calls_lead_from() {
    let checkout = Checkout::of(&[("src/lib.rs", LIB)]);
    let revision = checkout.commit();
    let view = View::Revision(revision.clone());
    let report = Report::of(&checkout, &revision, REPORT);
    let taken = report.import().unwrap();
    assert_eq!((taken.runs, taken.files, taken.foreign), (3, 1, 1));

    let pack = checkout.explore_in(&view, "pack");
    assert_eq!(
        tests(&pack),
        ["saw packs_deeply", "led to by src/lib.rs#tests::packs"]
    );
    let of = |test: Option<&str>, result| {
        vec![Evidence::Coverage {
            report: taken.digest,
            test: test.map(str::to_owned),
            result,
            revision: pack.actual.revision.clone(),
        }]
    };
    assert_eq!(
        pack.result.tests[0].evidence,
        of(Some("packs_deeply"), TestResult::Failed)
    );
    let idle = checkout.explore_in(&view, "idle");
    assert_eq!(tests(&idle), ["saw one"]);
    assert_eq!(idle.result.tests[0].evidence, of(None, TestResult::Unknown));
    assert!(tests(&checkout.explore_in(&view, "asleep")).is_empty());

    // The working tree has the same file, and then another one.
    assert_eq!(tests(&checkout.explore("idle")), ["saw one"]);
    checkout.write("src/lib.rs", &LIB.replace("    3\n", "    33\n"));
    assert!(tests(&checkout.explore("idle")).is_empty());
    assert_eq!(
        tests(&checkout.explore("pack")),
        ["led to by src/lib.rs#tests::packs"]
    );
}

/// The line of a definition runs when the file is loaded, and a line that two definitions share says
/// of neither that it ran.
#[test]
fn a_line_that_ran_is_a_run_of_the_one_definition_whose_inside_it_is() {
    let text = "def outer(size=make()):
    def inner():
        return 1
    return inner
def one(): return 1
class Box:
    side = 2
    def open(self):
        return self.side
";
    let checkout = Checkout::of(&[("box.py", text)]);
    let revision = checkout.commit();
    let mut lines: String = (1..=9)
        .map(|line| format!("TN:line_{line}\nSF:box.py\nDA:{line},1\nend_of_record\n"))
        .collect();
    // A report can count the functions themselves, and that settles it.
    lines.push_str("TN:counted\nSF:box.py\nFN:5,one\nFNDA:1,one\nend_of_record\n");
    lines.push_str("TN:idle\nSF:box.py\nFN:8,open\nFNDA:0,open\nDA:9,1\nend_of_record\n");
    let taken = Report::of(&checkout, &revision, &lines).import().unwrap();
    assert_eq!(taken.runs, 5);
    for (name, seen) in [
        ("outer", &["saw line_2", "saw line_4"][..]),
        ("outer::inner", &["saw line_3"]),
        ("one", &["saw counted"]),
        ("Box::open", &["saw line_9"]),
    ] {
        let answer = checkout.explore_in(&View::Revision(revision.clone()), name);
        assert_eq!(tests(&answer), seen, "{name}");
    }
}

#[test]
fn a_refused_report_names_what_does_not_match_and_leaves_what_was_seen_before() {
    let checkout = Checkout::of(&[("src/lib.rs", LIB)]);
    let revision = checkout.commit();
    let view = View::Revision(revision.clone());
    let report = Report::of(&checkout, &revision, REPORT);
    report.import().unwrap();
    let wrong = json!("0".repeat(64));
    for (what, said, named) in [
        ("sha256", wrong, "digest"),
        ("revision", json!("f".repeat(40)), "ffffffff"),
        ("tests", json!({ "packs_deeply": "skipped" }), "manifest"),
    ] {
        let mut report = Report::of(&checkout, &revision, REPORT);
        report.said[what] = said;
        let told = report.import().unwrap_err().to_string();
        assert!(told.contains(named), "{what}: {told}");
    }
    for (text, named) in [
        ("SF:../out.rs\nDA:1,1\nend_of_record\n", "../out.rs"),
        (
            "SF:/elsewhere/lib.rs\nDA:1,1\nend_of_record\n",
            "/elsewhere/lib.rs",
        ),
        ("SF:src/lib.rs\nDA:90,1\nend_of_record\n", "line 90"),
        ("SF:src/lib.rs\nDA:two,1\nend_of_record\n", "line 2"),
        ("DA:1,1\nend_of_record\n", "line 1"),
        ("SF:src/lib.rs\nDA:2,1\n", "end"),
    ] {
        let told = Report::of(&checkout, &revision, text).import();
        let told = told.unwrap_err().to_string();
        assert!(told.contains(named), "{text}: {told}");
    }
    assert_eq!(tests(&checkout.explore_in(&view, "idle")), ["saw one"]);
}
