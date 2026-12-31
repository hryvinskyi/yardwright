//! One session through the hooks, the shell and the tool server.

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::support::{Mcp, Setup, fed, printed_path, refusal, succeeded};

/// Two sessions started in the same minute, as their ids say, and a subagent of the first.
const SESSION: &str = "01a27f50-270c-7d01-b8ef-b2ea282c188a";
const OTHER: &str = "01a27f50-9b41-75b2-b6da-7ccbc9282804";
const AGENT: &str = "01a27f50-27c7-7ac3-b639-04aa46c70baf";

#[test]
fn a_patch_in_an_area_another_member_holds_is_refused() {
    let setup = Setup::new();
    let checkout = setup.pool();
    setup.ok(
        "alice",
        &checkout,
        &["new", "Fix billing rounding", "--ref", "gh:acme/api#7"],
    );
    setup.ok(
        "alice",
        &checkout,
        &["claim", "gh:acme/api#7", "--area", "billing"],
    );
    let patching = |path: &str| {
        let patch = format!("*** Begin Patch\n*** Add File: {path}\n+x\n*** End Patch");
        let tool = json!({"tool_name": "apply_patch", "tool_input": {"command": patch}});
        setup.hook("PreToolUse", SESSION, &checkout, &tool)
    };
    let held = patching("src/billing/a.rs");
    let reason = refusal(&held).unwrap_or_else(|| panic!("not refused: {held}"));
    assert!(reason.contains("alice"), "{reason}");
    assert_eq!(refusal(&patching("README.md")), None);
}

#[test]
fn a_worktree_taken_by_a_tool_call_or_from_the_shell_is_the_calling_sessions_own() {
    let setup = Setup::new();
    let checkout = setup.pool();
    let mut mcp = Mcp::start(&setup, &checkout);
    let taken = mcp.tool(
        SESSION,
        AGENT,
        "yw_worktree_take",
        &json!({"purpose": "fix totals"}),
    );
    let tools = PathBuf::from(taken["path"].as_str().unwrap());
    assert_eq!(setup.before_command(SESSION, &tools, "ls"), Value::Null);
    let others = setup.before_command(OTHER, &tools, "ls");
    assert!(
        refusal(&others).is_some(),
        "another session works in it: {others}"
    );

    let mut take = setup.yw("bob", &checkout);
    take.env("CODEX_SESSION_ID", OTHER)
        .args(["worktree", "take"]);
    let out = fed(take, "");
    succeeded(&out);
    let shells = printed_path(&out);
    assert_eq!(setup.before_command(OTHER, &shells, "ls"), Value::Null);
    let released = mcp.tool(
        OTHER,
        OTHER,
        "yw_worktree_release",
        &json!({"name": shells.file_name().unwrap().to_string_lossy()}),
    );
    assert!(released["released"].is_object(), "{released}");
}

#[test]
fn the_code_of_a_worktree_is_told_only_to_the_session_whose_tool_call_took_it() {
    let setup = Setup::new();
    let checkout = setup.pool();
    let taken = Mcp::start(&setup, &checkout).tool(
        SESSION,
        AGENT,
        "yw_worktree_take",
        &json!({"purpose": "fix totals"}),
    );
    let tree = PathBuf::from(taken["path"].as_str().unwrap());
    let explored = |session: &str| {
        let mut explore = setup.yw("bob", &tree);
        explore
            .env("CODEX_SESSION_ID", session)
            .args(["explore", "totals"]);
        fed(explore, "")
    };
    succeeded(&explored(SESSION));
    let refused = explored(OTHER);
    assert_eq!(refused.status.code(), Some(1));
    let why = String::from_utf8_lossy(&refused.stderr);
    assert!(why.contains("of another session"), "{why}");
}

#[test]
fn every_configured_hook_is_answered_and_the_sessions_end_lets_go_of_its_worktree() {
    let setup = Setup::new();
    let checkout = setup.pool();
    let brief = setup.hook(
        "SessionStart",
        SESSION,
        &checkout,
        &json!({"source": "startup"}),
    );
    let text = brief["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap_or_else(|| panic!("no brief: {brief}"));
    assert!(text.contains("you are bob"), "{text}");

    let mut mcp = Mcp::start(&setup, &checkout);
    let taken = mcp.tool(
        SESSION,
        SESSION,
        "yw_worktree_take",
        &json!({"purpose": "fix totals"}),
    );
    let worktree = PathBuf::from(taken["path"].as_str().unwrap());
    for (event, extra) in [
        ("UserPromptSubmit", json!({"prompt": "fix the totals"})),
        (
            "PostToolUse",
            json!({"tool_name": "Bash", "tool_input": {}}),
        ),
        ("SubagentStop", json!({"agent_id": AGENT})),
        ("Stop", json!({"stop_hook_active": false})),
    ] {
        let reply = setup.hook(event, SESSION, &worktree, &extra);
        assert_eq!(reply["systemMessage"], Value::Null, "{event}: {reply}");
    }
    let held = || {
        let out = setup.ok("bob", &checkout, &["worktree", "list", "--json"]);
        let listed: Value = serde_json::from_slice(&out.stdout).unwrap();
        let worktrees = listed["worktrees"].as_array().unwrap().clone();
        worktrees
            .iter()
            .filter(|one| !one["held"].is_null())
            .count()
    };
    assert_eq!(held(), 1);
    setup.hook(
        "SessionEnd",
        SESSION,
        &worktree,
        &json!({"reason": "other"}),
    );
    assert_eq!(held(), 0);
}
