use serde_json::json;
use yw_run::step::Refusal;

use super::*;

/// A step in short: whose it is, and what tells it from another of its kind.
fn short(step: &ToldStep) -> String {
    let who = if step.agent.is_some() {
        "helper"
    } else {
        "agent"
    };
    let what = match &step.body {
        RunStepBody::Said { .. } => "said".to_owned(),
        RunStepBody::Thought { .. } => "thought".to_owned(),
        RunStepBody::Called { does, title, .. } => format!("called {does:?} {title}"),
        RunStepBody::Answered { failed, exit, .. } => {
            let end = if *failed { "failed" } else { "answered" };
            exit.map_or(end.to_owned(), |exit| format!("{end} {exit}"))
        }
        RunStepBody::Edited { path, change, .. } => format!("{change:?} {path}"),
        RunStepBody::HelperStarted { role, title, .. } => format!("started {role}: {title}"),
        RunStepBody::HelperEnded { state, .. } => format!("ended {state:?}"),
        other => format!("{other:?}"),
    };
    format!("{who} {what}")
}

fn read(lines: &str) -> Vec<ToldStep> {
    read_with(&[], lines)
}

/// The steps of an agent that was given `tool_servers`.
fn read_with(tool_servers: &[ToolServer], lines: &str) -> Vec<ToldStep> {
    let mut steps = Steps::in_tree(Path::new("/work/widgets"), tool_servers);
    lines.lines().flat_map(|line| steps.read(line)).collect()
}

fn recorded() -> Vec<ToldStep> {
    read(include_str!("../../unattended/steps.jsonl"))
}

/// A line of the agent's, or of the helper the call `parent` started, with one block.
fn assistant(parent: Option<&str>, block: &Value) -> String {
    json!({
        "type": "assistant",
        "message": { "content": [block] },
        "parent_tool_use_id": parent,
    })
    .to_string()
}

fn call(parent: Option<&str>, id: &str, name: &str, input: &Value) -> String {
    let block = json!({ "type": "tool_use", "id": id, "name": name, "input": input });
    assistant(parent, &block)
}

fn result(parent: Option<&str>, id: &str, failed: bool, content: &str) -> String {
    let block = json!({
        "type": "tool_result", "tool_use_id": id, "is_error": failed, "content": content,
    });
    json!({
        "type": "user",
        "message": { "content": [block] },
        "parent_tool_use_id": parent,
    })
    .to_string()
}

#[test]
fn recorded_work_is_told_in_the_order_it_was_done_with_its_helpers_steps_apart() {
    let steps: Vec<String> = recorded().iter().map(short).collect();
    assert_eq!(
        steps,
        [
            "agent thought",
            "agent called Run python3 check.py; echo \"exit=$?\"",
            "agent failed",
            "agent thought",
            "agent called Run python3 check.py",
            "agent failed 3",
            "agent thought",
            "agent started Explore: Explain ledger.py total output",
            "agent called Run python3 dump.py",
            "agent answered",
            "helper called Read ledger.py",
            "helper answered",
            "agent thought",
            "agent called Read ledger.py",
            "agent answered",
            "agent called Read check.py",
            "agent answered",
            "agent thought",
            "helper said",
            "agent ended Done",
            "agent called Edit ledger.py",
            "agent Changed ledger.py",
            "agent called Edit NOTES.md",
            "agent Added NOTES.md",
            "agent called Search ledger",
            "agent failed",
            "agent thought",
            "agent called Run grep -ril ledger . ; echo; python3 check.py",
            "agent answered",
            "agent thought",
            "agent said",
        ]
    );
}

#[test]
fn a_failed_command_tells_its_status_apart_from_what_it_printed() {
    let output = recorded().into_iter().find_map(|step| match step.body {
        RunStepBody::Answered {
            exit: Some(3),
            output,
            ..
        } => Some(output),
        _ => None,
    });
    assert_eq!(output.unwrap().start(), "total is wrong\nchecking");
}

#[test]
fn an_output_the_program_kept_to_itself_says_how_much_is_missing() {
    let longest = recorded()
        .into_iter()
        .filter_map(|step| match step.body {
            RunStepBody::Answered { output, .. } => Some(output),
            _ => None,
        })
        .max_by_key(StepText::left_out)
        .unwrap();
    assert!(longest.start().starts_with("line 0 of the ledger\n"));
    assert_eq!(longest.end(), "");
    assert_eq!(
        longest.left_out(),
        142_890 - u64::try_from(longest.start().len()).unwrap()
    );
}

#[test]
fn a_change_shows_the_lines_it_took_away_and_the_ones_it_added() {
    let diffs: Vec<String> = recorded()
        .into_iter()
        .filter_map(|step| match step.body {
            RunStepBody::Edited { diff, .. } => Some(diff.unwrap().start().to_owned()),
            _ => None,
        })
        .collect();
    assert_eq!(
        diffs,
        [
            "@@ -1,2 +1,2 @@\n def total(items):\n-    return sum(items) - 1\n+    return sum(items)\n",
            "+Fixed `total` in ledger.py: it no longer subtracts 1 from the sum.\n",
        ]
    );
}

/// The program tells no difference of a helper's change, so what the helper asked for stands in.
#[test]
fn a_helpers_change_is_the_lines_it_asked_for() {
    let input = json!({
        "file_path": "/work/widgets/src/fee.py", "old_string": "a\nb", "new_string": "c",
    });
    let steps = read(&format!(
        "{}\n{}",
        call(Some("t-1"), "t-2", "Edit", &input),
        result(Some("t-1"), "t-2", false, "The file has been updated.")
    ));
    let RunStepBody::Edited { path, diff, .. } = &steps[1].body else {
        panic!("{steps:?}")
    };
    assert_eq!(path.as_str(), "src/fee.py");
    assert_eq!(diff.as_ref().unwrap().start(), "-a\n-b\n+c\n");
    assert_eq!(steps[1].agent, StepId::parse("t-1").ok());
}

#[test]
fn a_helper_that_was_never_started_is_a_call_that_failed() {
    let input = json!({ "description": "Read the ledger", "prompt": "Read it all" });
    let steps = read(&format!(
        "{}\n{}",
        call(None, "t-1", "Agent", &input),
        result(None, "t-1", true, "Too many helpers")
    ));
    assert_eq!(
        steps.iter().map(short).collect::<Vec<_>>(),
        ["agent called Other Read the ledger", "agent failed"]
    );
}

#[test]
fn a_command_of_many_lines_is_told_whole_beside_its_title() {
    let command = "python3 - <<'EOF'\nprint(1)\nEOF";
    let steps = read(&call(None, "t-1", "Bash", &json!({ "command": command })));
    let RunStepBody::Called { title, input, .. } = &steps[0].body else {
        panic!("{steps:?}")
    };
    assert_eq!(title.as_str(), "python3 - <<'EOF' print(1) EOF");
    assert_eq!(input.as_ref().unwrap().start(), command);
}

#[test]
fn a_plan_is_told_as_it_stands_and_its_call_is_not() {
    let todos = json!({ "todos": [
        { "content": "Read the ledger", "status": "completed" },
        { "content": "Fix the sum", "status": "in_progress" },
        { "content": "Run the check", "status": "pending" },
    ] });
    let steps = read(&format!(
        "{}\n{}",
        call(None, "t-1", "TodoWrite", &todos),
        result(None, "t-1", false, "Todos have been modified")
    ));
    let [
        ToldStep {
            body: RunStepBody::Planned { entries },
            ..
        },
    ] = steps.as_slice()
    else {
        panic!("{steps:?}")
    };
    let states: Vec<PlanState> = entries.entries().iter().map(|entry| entry.state).collect();
    assert_eq!(
        states,
        [PlanState::Done, PlanState::Doing, PlanState::Waiting]
    );
}

#[test]
fn a_tool_nobody_here_knows_is_told_with_all_it_was_given() {
    let input = json!({ "query": "open tickets", "limit": 5 });
    let steps = read(&call(None, "t-1", "mcp__tracker__search", &input));
    let RunStepBody::Called {
        does, title, input, ..
    } = &steps[0].body
    else {
        panic!("{steps:?}")
    };
    assert_eq!(
        (*does, title.as_str()),
        (ToolKind::Other, "mcp__tracker__search")
    );
    assert!(input.as_ref().unwrap().start().contains("open tickets"));
}

#[test]
fn a_tool_server_that_was_not_reached_is_told_once_as_a_call_that_failed() {
    let server =
        json!({"name": "tracker", "is": {"program": {"command": "tools", "arguments": []}}});
    let given: [ToolServer; 1] = [serde_json::from_value(server).unwrap()];
    let told = [
        "agent called Other Connect the tool server tracker",
        "agent failed",
    ];
    let of = |status: &str| json!([{"name": "tracker", "status": status, "error": "key-5417"}]);
    let started = |servers: &Value| json!({"type": "system", "subtype": "init", "cwd": "/work", "mcp_servers": servers});
    let another = json!([
        {"name": "tracker", "status": "connected"},
        {"name": "built-in", "status": "failed"},
    ]);
    for (servers, expected) in [
        (of("connected"), &[][..]),
        (of("failed"), &told),
        (of("needs-auth"), &told),
        // It says so too of one whose tools it knows from before and connects to when they are called.
        (of("pending"), &[]),
        // The program passes over a server that it cannot make sense of.
        (json!([]), &told),
        (another, &[]),
    ] {
        // The line comes again when the agent is woken by what it left at work.
        let line = started(&servers);
        let steps = read_with(&given, &format!("{line}\n{line}"));
        let short: Vec<String> = steps.iter().map(short).collect();
        assert_eq!(short, expected, "{servers}");
        assert!(!format!("{steps:?}").contains("key-5417"), "{steps:?}");
    }
}

#[test]
fn a_line_nothing_here_understands_tells_of_nothing() {
    for line in [
        "",
        "Warning: the network is slow",
        r#"{"type":"assistant"}"#,
        r#"{"type":"assistant","message":{"content":"text"}}"#,
        r#"{"type":"assistant","message":{"content":[{"type":"hologram"}]}}"#,
        r#"{"type":"forecast","message":{"content":[{"type":"text","text":"Hi"}]}}"#,
        &result(None, "t-9", false, "An answer to a call nobody saw"),
    ] {
        assert_eq!(read(line), [], "{line}");
    }
}

/// The line that says that the call `id` was refused.
fn denied(id: &str, reason: &str) -> String {
    json!({
        "type": "system",
        "subtype": "permission_denied",
        "tool_use_id": id,
        "decision_reason_type": reason,
    })
    .to_string()
}

fn refusals(steps: Vec<ToldStep>) -> Vec<Refusal> {
    let refused = |step: ToldStep| match step.body {
        RunStepBody::Answered { refused, .. } => refused,
        _ => None,
    };
    steps.into_iter().filter_map(refused).collect()
}

#[test]
fn a_refused_call_tells_whether_a_person_can_allow_it() {
    // One command waited for a permission nobody could give, and two calls failed by themselves.
    assert_eq!(refusals(recorded()), [Refusal::CanAllow]);

    let hook = "PreToolUse:Edit hook error: The area billing is held by bob.";
    for (reason, tool, input, said, expected) in [
        // Another shell's commands are not the ones an agent is given.
        (
            Some("asyncAgent"),
            "PowerShell",
            json!({ "command": "Get-Date" }),
            "It requires approval.",
            Refusal::Unknown,
        ),
        (
            Some("asyncAgent"),
            "Bash",
            json!({ "command": "gh pr view 7" }),
            "It requires approval.",
            Refusal::Unknown,
        ),
        (
            Some("rule"),
            "Bash",
            json!({ "command": "git -C web push" }),
            "It has been denied.",
            Refusal::Never,
        ),
        (
            Some("subcommandResults"),
            "Bash",
            json!({ "command": "(cd web && git push)" }),
            "It has been denied.",
            Refusal::Never,
        ),
        (
            Some("rule"),
            "Bash",
            json!({ "command": "gh pr create" }),
            "It has been denied.",
            Refusal::Never,
        ),
        (
            Some("rule"),
            "Bash",
            json!({ "command": "git stash && echo push" }),
            "It has been denied.",
            Refusal::Unknown,
        ),
        (
            Some("weather"),
            "Bash",
            json!({ "command": "curl --version" }),
            "It has been denied.",
            Refusal::Unknown,
        ),
        (
            None,
            "Edit",
            json!({ "file_path": "/work/widgets/fee.py" }),
            hook,
            Refusal::Unknown,
        ),
    ] {
        // A helper is refused as its agent is.
        let helper = Some("t-1");
        let lines = [
            Some(call(helper, "t-2", tool, &input)),
            reason.map(|reason| denied("t-2", reason)),
            Some(result(helper, "t-2", true, said)),
        ];
        let lines: Vec<String> = lines.into_iter().flatten().collect();
        let steps = read(&lines.join("\n"));
        assert_eq!(refusals(steps), [expected], "{reason:?} {tool} {input}");
    }
    let of_no_reason = json!({
        "type": "system", "subtype": "permission_denied", "tool_use_id": "t-1",
    });
    let steps = read(&format!(
        "{}\n{of_no_reason}\n{}",
        call(None, "t-1", "Bash", &json!({ "command": "curl --version" })),
        result(None, "t-1", true, "It has been denied.")
    ));
    assert_eq!(refusals(steps), [Refusal::Unknown]);
}

#[test]
fn a_shortened_conversation_is_told_as_a_call_of_the_program() {
    let steps = read(include_str!("../../unattended/shortened.jsonl"));
    let call = StepId::parse("00000000-0000-4000-8000-000000000003").unwrap();
    let told = |body| ToldStep { agent: None, body };
    let words = "It held about 23838 tokens and now holds about 4991.";
    assert_eq!(
        steps,
        [
            told(RunStepBody::Called {
                call: call.clone(),
                tool: StepLine::parse("Claude Code").unwrap(),
                does: ToolKind::Other,
                title: StepLine::parse("Shortened the conversation to make room").unwrap(),
                input: None,
            }),
            told(RunStepBody::Answered {
                call,
                failed: false,
                exit: None,
                refused: None,
                output: StepText::of(words),
            }),
        ]
    );
}

#[test]
fn a_shortened_conversation_tells_only_the_sizes_the_program_named() {
    let line = |id: &str, sizes: Value| {
        json!({
            "type": "system", "subtype": "compact_boundary", "uuid": id, "compact_metadata": sizes,
        })
        .to_string()
    };
    for (sizes, words) in [
        (
            json!({ "pre_tokens": 23838 }),
            "It held about 23838 tokens.",
        ),
        (json!({}), "The program did not say how much it held."),
    ] {
        let steps = read(&line("u-1", sizes));
        let Some(RunStepBody::Answered { output, .. }) = steps.last().map(|step| &step.body) else {
            panic!("{steps:?}")
        };
        assert_eq!(output.start(), words);
    }
    // No call can be named by it.
    assert_eq!(read(&line("", json!({}))), []);
}
