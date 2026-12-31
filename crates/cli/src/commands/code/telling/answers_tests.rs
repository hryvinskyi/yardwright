use serde_json::{Value, json};

use super::{Beside, exploration, impact, laid_out};

/// What is told of an answer that found one definition by a word and one by meaning.
fn told(meaning: &Value, left_out: u64) -> String {
    let root = |name: &str, found_by: &str| {
        json!({
            "address": {
                "repository": "api", "path": format!("src/{name}.rs"), "module": {"tree": [name]},
                "qualified": name,
                "site": {"span": {"start": 3, "end": 8}, "place": {"line": 1, "column": 4}},
                "extent": {"start": 0, "end": 9}, "digest": "a".repeat(64),
            },
            "found_by": found_by,
        })
    };
    explored(&json!({
        "roots": [root("tax_rate", "words"), root("total", "meaning")], "nodes": [], "links": [],
        "meaning": meaning, "meaning_left_out": left_out,
    }))
}

/// What is told of an answer that several definitions fit.
fn explored(result: &Value) -> String {
    let answer = json!({
        "requested": "main",
        "actual": {
            "repository": "api", "revision": "a".repeat(40),
            "layer": {"kind": "published", "generation": 1}, "snapshot": "b".repeat(64),
        },
        "found": "ambiguous",
        "result": result,
    });
    let answer = serde_json::from_value(answer).unwrap();
    exploration(&answer, &Beside::default())
}

#[test]
fn that_nothing_changed_is_told_only_when_everything_was_compared() {
    let version = json!({
        "repository": "api", "revision": "a".repeat(40),
        "layer": {"kind": "published", "generation": 1}, "snapshot": "b".repeat(64),
    });
    let told = |found: &str, stopped: Option<&str>| {
        let answer = json!({
            "requested": "main", "actual": version, "found": found, "stopped": stopped,
            "result": {
                "before": version, "after": version, "changes": [], "nodes": [], "consumers": [],
                "implementations": [], "tests": [], "fragments": [],
            },
        });
        impact(&serde_json::from_value(answer).unwrap(), &Beside::default())
    };
    let nothing = "Nothing changed that the graph knows of.";
    let whole = told("no", None);
    assert!(whole.contains(nothing), "{whole}");
    let part = told("incomplete", Some("time"));
    assert!(!part.contains(nothing), "{part}");
    let open = "No change was found, and not everything is known.";
    assert!(part.contains(open), "{part}");
}

#[test]
fn what_is_only_close_in_meaning_is_marked() {
    let told = told(&json!("used"), 0);
    assert!(
        told.contains("src/total.rs:1:4  found by meaning"),
        "{told}"
    );
    assert_eq!(told.matches("found by").count(), 1, "{told}");
}

#[test]
fn an_answer_says_whether_definitions_were_looked_for_by_meaning() {
    for (state, sentence) in [
        ("used", "by the words of the question and by its meaning"),
        ("off", "Matching by meaning is off"),
        ("not_ready", "Matching by meaning was not ready"),
    ] {
        let told = told(&json!(state), 0);
        assert!(told.contains(sentence), "{state}: {told}");
        assert!(!told.contains("left out"), "{told}");
    }
    assert!(told(&json!("used"), 2).contains("2 definitions left out"));
    assert!(!told(&Value::Null, 0).contains("by the words of the question"));
}

#[test]
fn a_test_that_several_reports_speak_of_is_told_with_the_report_each_time() {
    let run = |test: &str, report: &str| {
        json!({
            "of": "send", "name": test, "observed": true,
            "evidence": [{
                "kind": "coverage", "report": report.repeat(64), "test": test, "result": "passed",
                "revision": "a".repeat(40),
            }],
        })
    };
    let told = explored(&json!({
        "roots": [], "nodes": [], "links": [],
        "tests": [run("packs", "c"), run("sends_once", "c"), run("sends_once", "d")],
    }));
    let of = |test: &str| -> Vec<&str> {
        let lines = told.lines().map(str::trim);
        lines.filter(|line| line.starts_with(test)).collect()
    };
    let [debug, release] = of("sends_once")[..] else {
        panic!("{told}")
    };
    // The letters by which the status of the graph names a report.
    assert!(debug.contains(&"c".repeat(12)), "{told}");
    assert!(release.contains(&"d".repeat(12)), "{told}");
    assert_eq!(of("packs"), ["packs  ran send: passed"]);
}

#[test]
fn a_text_that_somebody_else_wrote_is_told_as_it_stands_however_long_it_is() {
    let text = ["a  line"; 100].join("\n");
    assert_eq!(laid_out(&text), text);
}
