use serde_json::{Value, json};

use yw_run::{AgentProfile, AgentProgram, Answer, Exit, Order, Work};

use crate::ClaudeCode;

/// The model of the run's own agent.
const OWN: &str = "example-1";

const SHORTENED: &str = r#"{"type":"system","subtype":"compact_boundary","uuid":"u-1"}"#;

fn read(stdout: &str) -> Answer {
    let order = Order {
        prompt: "Read the change",
        work: Work::Review,
        budget: None,
        profile: &AgentProfile::DEFAULT,
        readable: &[],
    };
    let exit = Exit {
        success: true,
        stdout: stdout.to_owned(),
        stderr: String::new(),
    };
    ClaudeCode.read(&order, &exit)
}

/// A message of the agent's, or of the helper that the call `parent` started, written after `cached`
/// tokens and 102 more were read.
fn message(parent: Option<&str>, model: &str, cached: u64) -> String {
    let usage = json!({
        "input_tokens": 2,
        "cache_creation_input_tokens": 100,
        "cache_read_input_tokens": cached,
        "output_tokens": 7,
    });
    json!({
        "type": "assistant",
        "message": { "model": model, "content": [], "usage": usage },
        "parent_tool_use_id": parent,
    })
    .to_string()
}

/// The closing line of work that the models `used` did, each with its canonical name and its window.
fn closing(used: &[(&str, &str, u64)]) -> String {
    let models = used.iter().map(|(name, canonical, window)| {
        let model = json!({ "contextWindow": window, "canonicalModel": canonical });
        ((*name).to_owned(), model)
    });
    let models: serde_json::Map<String, Value> = models.collect();
    json!({ "type": "result", "is_error": false, "modelUsage": models }).to_string()
}

#[test]
fn a_session_is_as_large_as_what_its_own_agent_read_last() {
    let recorded = include_str!("../../unattended/steps.jsonl").to_owned();
    let own = |cached| message(None, OWN, cached);
    let ends = || closing(&[(OWN, OWN, 200_000)]);
    let woken_again = [
        own(1_000),
        ends(),
        own(2_000),
        closing(&[(OWN, OWN, 1_000_000)]),
    ];
    let with_helper = [
        own(1_000),
        message(Some("t-1"), "example-2", 9_000),
        closing(&[("example-2", "example-2", 1_000_000), (OWN, OWN, 200_000)]),
    ];
    let by_canonical_name = closing(&[("vendor/example-1", OWN, 200_000)]);
    let of_another_model = closing(&[("example-2", "example-2", 1_000_000)]);
    // The helper has the same model with a larger window, and nothing says which of the two is whose.
    let of_two_windows = closing(&[(OWN, OWN, 200_000), ("example-1[1m]", OWN, 1_000_000)]);
    for (case, lines, expected) in [
        ("recorded", vec![recorded], Some((46_197, 1_000_000))),
        ("woken", woken_again.to_vec(), Some((2_102, 1_000_000))),
        ("helper", with_helper.to_vec(), Some((1_102, 200_000))),
        (
            "canonical",
            vec![own(1_000), by_canonical_name],
            Some((1_102, 200_000)),
        ),
        ("no window", vec![own(1_000), of_another_model], None),
        ("two windows", vec![own(1_000), of_two_windows], None),
        ("cut off", vec![own(1_000)], None),
        (
            "worked on after it was shortened",
            vec![own(9_000), SHORTENED.to_owned(), own(1_000), ends()],
            Some((1_102, 200_000)),
        ),
        (
            "shortened last",
            vec![own(9_000), SHORTENED.to_owned(), ends()],
            None,
        ),
    ] {
        let context = read(&lines.join("\n")).context;
        let size = context.map(|size| (size.used().into(), size.window().into()));
        assert_eq!(size, expected, "{case}");
    }
}

#[test]
fn every_time_the_program_shortened_the_session_is_counted() {
    let recorded = include_str!("../../unattended/shortened.jsonl");
    assert_eq!(read(recorded).shortened, 1);

    // The work was cut off, and in it the agent read a text with the words of such a line.
    let quoted = json!({ "type": "user", "message": { "content": SHORTENED } });
    let cut_off = format!("{SHORTENED}\n{quoted}\n{SHORTENED}\n");
    assert_eq!(read(&cut_off).shortened, 2);
}
