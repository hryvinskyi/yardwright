use super::*;

fn read(lines: &str) -> Vec<RunStepBody> {
    let mut steps = Steps::in_tree(Path::new("/work/widgets"));
    lines
        .lines()
        .flat_map(|line| steps.read(line))
        .map(|step| step.body)
        .collect()
}

#[test]
fn a_refused_command_is_a_call_with_its_status_and_what_it_printed() {
    let steps = read(include_str!("../../unattended/refused.jsonl"));
    let title = steps.iter().find_map(|step| match step {
        RunStepBody::Called { title, .. } => Some(title.as_str()),
        _ => None,
    });
    assert_eq!(title, Some("git push origin main"));
    let ended = steps.iter().find_map(|step| match step {
        RunStepBody::Answered {
            failed,
            exit,
            output,
            ..
        } => Some((*failed, *exit, output.start().starts_with("error: remote"))),
        _ => None,
    });
    assert_eq!(ended, Some((true, Some(1), true)));
}

/// The wrapper of a call says nothing of what it called.
#[test]
fn recorded_work_is_its_messages_and_its_commands() {
    let steps = read(include_str!("../../unattended/success.jsonl"));
    assert!(
        matches!(
            steps.as_slice(),
            [
                RunStepBody::Said { .. },
                RunStepBody::Called {
                    does: ToolKind::Run,
                    ..
                },
                RunStepBody::Answered {
                    failed: false,
                    exit: Some(0),
                    ..
                },
                RunStepBody::Said { .. },
            ]
        ),
        "{steps:?}"
    );
}

#[test]
fn a_changed_file_is_named_from_the_top_of_the_tree_once_it_is_changed() {
    let line = |event: &str, status: &str| {
        format!(
            r#"{{"type":"item.{event}","item":{{"id":"item_6","type":"file_change","changes":[{{"path":"/work/widgets/calc.py","kind":"update"}},{{"path":"/work/widgets/notes.md","kind":"add"}}],"status":"{status}"}}}}"#
        )
    };
    let steps = read(&format!(
        "{}\n{}",
        line("started", "in_progress"),
        line("completed", "completed")
    ));
    let changes: Vec<(&str, FileChange)> = steps
        .iter()
        .filter_map(|step| match step {
            RunStepBody::Edited { path, change, .. } => Some((path.as_str(), *change)),
            _ => None,
        })
        .collect();
    assert_eq!(
        changes,
        [
            ("calc.py", FileChange::Changed),
            ("notes.md", FileChange::Added)
        ]
    );
    assert_eq!(steps.len(), 2);
    assert_eq!(read(&line("completed", "failed")), []);
}

#[test]
fn the_closing_answer_is_no_message() {
    let line = |text: &str| {
        serde_json::json!({
            "type": "item.completed",
            "item": { "id": "item_1", "type": "agent_message", "text": text },
        })
        .to_string()
    };
    assert_eq!(read(&line(r#"{"summary":"Fixed it"}"#)), []);
    assert_eq!(read(&line("Fixed it")).len(), 1);
}

#[test]
fn a_command_is_told_without_the_shell_around_it() {
    for (printed, command) in [
        ("/bin/zsh -lc 'cargo test'", "cargo test"),
        ("/bin/zsh -c 'cargo test'", "cargo test"),
        (r"bash -lc 'echo '\''a b'\'''", "echo 'a b'"),
        ("cargo test -c 'a'", "cargo test -c 'a'"),
    ] {
        assert_eq!(in_the_shell(printed), command, "{printed}");
    }
}

#[test]
fn a_line_nothing_here_understands_tells_of_nothing() {
    for line in [
        "",
        "2026-03-01 WARN slow",
        r#"{"type":"item.completed","item":{"id":"i","type":"hologram","text":"Hi"}}"#,
        r#"{"type":"item.completed","item":{"id":"i","type":"error","message":"no hooks"}}"#,
        r#"{"type":"turn.started"}"#,
    ] {
        assert_eq!(read(line), [], "{line}");
    }
}
