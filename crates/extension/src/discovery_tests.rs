use serde_json::json;

use super::*;
use crate::{Asked, CommandCertainty, CommandStage, FoundCommand, FoundComponent};

const ID: &str = "7";

fn read(result: &serde_json::Value) -> Result<DiscoverAnswer, AnswerError> {
    let line = json!({ "jsonrpc": "2.0", "id": ID, "result": result }).to_string();
    DiscoverRequest::read(ID, line.as_bytes())
}

#[test]
fn whoever_asked_reads_what_the_program_found() {
    let request = DiscoverRequest {
        protocol: Protocol::SPOKEN[0],
        tree: "/work".into(),
        files: "/files/names".into(),
        seconds_left: 30,
    };
    let line = request.line(ID).unwrap();
    let asked = Asked::<DiscoverRequest<'_>>::read(line.as_bytes()).unwrap();
    assert_eq!(asked.request, request);
    let component = FoundComponent {
        root: "engine".to_owned(),
        name: Some("engine".to_owned()),
        packages: 2,
        covers: vec!["zig".to_owned()],
        ..FoundComponent::new("zig", "engine/build.zig")
    };
    let (stage, certainty) = (CommandStage::Check, CommandCertainty::Named);
    let command = FoundCommand {
        name: "test".to_owned(),
        line: Some(12),
        ..FoundCommand::new(stage, "zig", "zig build test", "build.zig", certainty)
    };
    let found = DiscoverAnswer {
        components: vec![component],
        commands: vec![command],
    };
    let line = asked.answer(found.clone()).unwrap();
    assert_eq!(DiscoverRequest::read(ID, line.as_bytes()), Ok(found));
    assert_eq!(read(&json!({})), Ok(DiscoverAnswer::default()));
}

#[test]
fn an_answer_that_breaks_a_rule_is_none() {
    let component = json!({ "root": "engine", "kind": "zig", "file": "engine/build.zig" });
    let command = json!({
        "stage": "check", "root": "engine", "kind": "zig", "name": "test", "commands": ["zig build test"],
        "file": "engine/build.zig", "line": 3, "certainty": "usual",
    });
    let answer = |components: usize, commands: usize| {
        let components = vec![&component; components];
        json!({ "components": components, "commands": vec![&command; commands] })
    };
    assert!(read(&answer(200, 200)).is_ok());
    let but = |place: &str, value: serde_json::Value| {
        let mut answer = answer(1, 1);
        *answer.pointer_mut(place).unwrap() = value;
        answer
    };
    let mut ready_without_name = but("/commands/0/stage", json!("prepare"));
    ready_without_name["commands"][0]["name"] = json!("");
    assert!(read(&ready_without_name).is_ok());
    // The folder is counted with the command.
    let command_of = |bytes: usize| but("/commands/0/commands/0", json!("a".repeat(bytes)));
    let folder = "engine".len();
    assert!(read(&command_of(900 - folder)).is_ok());
    for broken in [
        answer(201, 0),
        answer(0, 201),
        but("/components/0/kind", json!("")),
        but("/components/0/kind", json!("c#")),
        but("/components/0/kind", json!("-zig")),
        but("/components/0/root", json!("../beside")),
        but("/components/0/file", json!("/etc/passwd")),
        but("/commands/0/kind", json!("c#")),
        but("/commands/0/name", json!("")),
        but("/commands/0/name", json!("unit tests")),
        command_of(901 - folder),
        but("/commands/0/commands", json!([])),
        but("/commands/0/commands/0", json!(" ")),
        but("/commands/0/root", json!("/")),
        but("/commands/0/file", json!("")),
        but("/commands/0/line", json!(0)),
    ] {
        let refused = read(&broken);
        assert!(
            matches!(refused, Err(AnswerError::Rule(_))),
            "{broken}: {refused:?}"
        );
    }
}

#[test]
fn a_result_of_another_form_is_refused_by_what_is_wanted_and_never_by_what_was_printed() {
    let refused = |components: serde_json::Value, commands: serde_json::Value| {
        let result = json!({ "components": components, "commands": commands });
        read(&result).unwrap_err().to_string()
    };
    let command = |key: &str, value: serde_json::Value| {
        let mut command = json!({
            "stage": "check", "kind": "zig", "name": "test", "commands": ["zig build test"],
            "file": "build.zig", "certainty": "usual",
        });
        command[key] = value;
        json!([command])
    };
    let component = json!({ "kind": "zig" });
    let named = json!({ "kind": "zig", "file": "build.zig", "name": null });
    for (said, wanted) in [
        (
            refused(json!([component]), json!([])),
            "missing field `file`",
        ),
        (refused(json!([named]), json!([])), "it wants a string"),
        (
            refused(
                json!([["engine", "zig", null, "build.zig", 0, []]]),
                json!([]),
            ),
            "it wants an object",
        ),
        (
            read(&json!([[], []])).unwrap_err().to_string(),
            "it wants an object",
        ),
        (
            refused(json!([]), command("line", serde_json::Value::Null)),
            "it wants u32",
        ),
        (
            refused(json!([]), command("stage", json!("secret, expected so"))),
            "it wants `prepare` or `check`",
        ),
        (
            refused(json!([]), command("certainty", json!("secret"))),
            "it wants `named` or `usual`",
        ),
        (
            refused(json!([]), command("root", serde_json::Value::Null)),
            "it wants a string",
        ),
    ] {
        assert!(said.contains("'discover'"), "{said}");
        assert!(said.contains(wanted), "{said}");
        assert!(said.contains(", at line 1, column "), "{said}");
        assert!(!said.contains("secret"), "{said}");
    }
}
