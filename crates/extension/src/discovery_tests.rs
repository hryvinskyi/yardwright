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
    let found = DiscoverAnswer {
        components: vec![FoundComponent {
            root: "engine".to_owned(),
            kind: "zig".to_owned(),
            name: Some("engine".to_owned()),
            file: "engine/build.zig".to_owned(),
            packages: 2,
            covers: vec!["zig".to_owned()],
        }],
        commands: vec![FoundCommand {
            stage: CommandStage::Check,
            root: String::new(),
            kind: "zig".to_owned(),
            name: "test".to_owned(),
            commands: vec!["zig build test".to_owned()],
            file: "build.zig".to_owned(),
            line: Some(12),
            certainty: CommandCertainty::Named,
        }],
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
    for broken in [
        answer(201, 0),
        answer(0, 201),
        but("/components/0/kind", json!(" ")),
        but("/components/0/root", json!("../beside")),
        but("/components/0/file", json!("/etc/passwd")),
        but("/commands/0/kind", json!("")),
        but("/commands/0/name", json!("")),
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
