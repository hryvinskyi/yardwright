use std::io::Write;

use super::*;

#[test]
fn a_hook_with_an_unbound_run_key_refuses_the_tool() {
    let lab = lab(true);
    let mut hook = lab
        .process(&["hook", "claude-code", "pre-tool-use"])
        .env("YW_RUN", "r-absent")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let input = serde_json::json!({
        "cwd": lab.api,
        "session_id": "guest",
        "transcript_path": "/tmp/run-hook.jsonl",
        "permission_mode": "default",
        "hook_event_name": "PreToolUse",
        "tool_name": "Write",
        "tool_input": {"file_path": "refund.rs", "content": ""},
        "tool_use_id": "tool-edit"
    });
    hook.stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes())
        .unwrap();
    let result = hook.wait_with_output().unwrap();
    let reply: Value = serde_json::from_slice(&result.stdout).unwrap_or(Value::Null);
    assert_eq!(
        reply["hookSpecificOutput"]["permissionDecision"], "deny",
        "{reply}"
    );
}

#[test]
fn sync_with_an_unbound_run_key_refuses_before_sending_a_heartbeat() {
    let lab = lab(true);
    let before = lab.server.requests_to("/v1/heartbeat");
    let result = lab
        .process(&["sync", "--force"])
        .env("YW_RUN", "r-absent")
        .output()
        .unwrap();
    assert!(!result.status.success(), "{}", text(&result.stdout));
    assert!(
        text(&result.stderr).contains("active run"),
        "{}",
        text(&result.stderr)
    );
    assert_eq!(lab.server.requests_to("/v1/heartbeat"), before);
}
