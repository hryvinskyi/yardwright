use serde_json::{Value, json};

use super::{branch_impact, team_exploration};

/// A name that Git accepts and that turns the rest of a line around.
const TURNING: &str = "feature/\u{202e}gnihton";

fn version() -> Value {
    json!({
        "repository": "api", "revision": "a".repeat(40),
        "layer": {"kind": "published", "generation": 1}, "snapshot": "b".repeat(64),
    })
}

/// What is told of an answer from the default branch.
fn from_default_branch(ground: &str) -> String {
    let answer = json!({
        "branch": {"name": TURNING, "ground": ground},
        "answer": {
            "requested": "main", "actual": version(), "found": "no",
            "result": {"roots": [], "nodes": [], "links": []},
        },
    });
    team_exploration(&serde_json::from_value(answer).unwrap(), "")
}

/// What is told of a branch that meets the one of another claim.
fn beside_another_claim() -> String {
    let other = json!({"item": 7, "branch": TURNING, "shared": [], "more_shared": 1});
    let impact = json!({
        "branch": TURNING, "actual": version(),
        "before": {"state": "compared", "version": version()},
        "related": {"items": [other], "left_out": 0, "not_compared": 0},
    });
    branch_impact(&serde_json::from_value(impact).unwrap(), "")
}

#[test]
fn the_name_of_a_branch_cannot_turn_a_line_around() {
    for (told, names) in [
        (from_default_branch("forge"), 1),
        (from_default_branch("assumed"), 1),
        (beside_another_claim(), 2),
    ] {
        assert!(!told.contains('\u{202e}'), "{told:?}");
        assert_eq!(told.matches("⟨U+202E⟩").count(), names, "{told}");
    }
}
