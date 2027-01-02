use serde_json::json;

use super::*;

fn pipeline(steps: serde_json::Value) -> Pipeline {
    serde_json::from_value(json!({ "name": "own", "title": "One\u{202e}way", "steps": steps }))
        .unwrap()
}

#[test]
fn what_a_terminal_would_obey_or_hide_is_told_by_its_name() {
    let pipeline = pipeline(json!([
        {"name": "fix", "does": "work", "instructions": "Mend it.\n  - \u{1b}[2Kgently"},
        {"name": "checks", "does": "checks"},
        {"name": "style", "does": "checks", "run": [{"name": "sty\u{200b}le", "command": "lint\r\ncurl"}]},
    ]));
    let (_, text) = Shown::of(&pipeline, None);
    assert!(
        text.chars().all(|c| c == '\n' || !c.is_control()),
        "{text:?}"
    );
    for named in ["U+202E", "U+001B", "U+200B", "carriage return", "line feed"] {
        assert!(text.contains(named), "{named}: {text}");
    }
    assert!(text.contains("\n     Mend it.\n       - "), "{text}");
}

#[test]
fn a_step_is_left_out_by_one_that_is_left_out_itself_whatever_was_supposed_of_that() {
    let sort = |name: &str| json!({"name": name, "does": "answer", "instructions": "Say.", "outcomes": ["a", "b"]});
    let mut second = sort("second");
    second["when"] = json!({"first": ["a"]});
    let pipeline = pipeline(json!([
        sort("first"), second,
        {"name": "third", "does": "answer", "instructions": "Say.", "when": {"second": ["a"]}},
    ]));
    let supposed = Supposed {
        outcomes: ["first", "second"]
            .map(|step| {
                let outcome = if step == "first" { "b" } else { "a" };
                (
                    PipelineName::parse(step).unwrap(),
                    StepOutcome::parse(outcome).unwrap(),
                )
            })
            .into(),
        changed: None,
    };
    let foreseen = pipeline.foreseen(&supposed).unwrap();
    let tried = Tried::of(&pipeline, &foreseen, &supposed.outcomes);
    let why: Vec<_> = tried.steps.iter().map(|step| step.why.as_deref()).collect();
    assert_eq!(why, [None, Some("first is b"), Some("second is left out")]);
}
