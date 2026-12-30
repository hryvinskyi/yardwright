use serde_json::{Value, json};

use super::{Beside, exploration};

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
    let answer = json!({
        "requested": "main",
        "actual": {
            "repository": "api", "revision": "a".repeat(40),
            "layer": {"kind": "published", "generation": 1}, "snapshot": "b".repeat(64),
        },
        "found": "ambiguous",
        "result": {
            "roots": [root("tax_rate", "words"), root("total", "meaning")], "nodes": [], "links": [],
            "meaning": meaning, "meaning_left_out": left_out,
        },
    });
    let answer = serde_json::from_value(answer).unwrap();
    exploration(&answer, &Beside::default())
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
