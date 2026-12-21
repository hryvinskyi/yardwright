use std::io::Write;
use std::path::Path;

use yw_domain::worktree::WorktreeName;

use super::*;

const GUEST: &str = r#"
  edit() {
    printf '{"cwd":"%s","session_id":"guest","transcript_path":"/tmp/guest.jsonl","permission_mode":"default","hook_event_name":"PreToolUse","tool_name":"Write","tool_input":{"file_path":"%s","content":""},"tool_use_id":"edit"}' "$1" "$2" |
      "@YW@" hook claude-code pre-tool-use
  }
  sibling="$(dirname "$PWD")/worktree2"
  edit "$PWD" src/search/result.rs > "$here/own-hook"
  (cd "$sibling" && edit "$PWD" src/search/result.rs) > "$here/sibling-hook"
  edit "$PWD" "$sibling/src/search/result.rs" > "$here/outside-hook"
  "@YW@" sync --force --host claude-code --session guest --json > "$here/sync"
  printf '{"cwd":"%s","session_id":"guest","transcript_path":"/tmp/guest.jsonl","permission_mode":"default","hook_event_name":"SessionEnd","reason":"other"}' "$PWD" |
    "@YW@" hook claude-code session-end > "$here/end-hook"
"#;

pub(super) fn prepare(lab: &Lab, path: &Path) {
    let git_dirs = yw_client::git_dirs::GitDirs::at(&lab.api).unwrap();
    lab::write(
        git_dirs.common_dir(),
        "yw/worktrees.toml",
        "[worktrees]\ncount = 2\nprepare = 'true'\nreset = 'true'\nbase = 'main'\n",
    );
    let settings = git_dirs.common_dir().join("yw/run.toml");
    let text = fs::read_to_string(&settings).unwrap();
    fs::write(
        &settings,
        text.replacen("[[run.checks]]", "worktree = 'pool'\n[[run.checks]]", 1),
    )
    .unwrap();
    for (name, tree) in [
        ("worktree1", path.join("worktree1")),
        ("worktree2", path.join("worktree2")),
    ] {
        git(
            &lab.api,
            &[
                "worktree",
                "add",
                "--detach",
                tree.to_str().unwrap(),
                "HEAD",
            ],
        );
        yw_client::worktree_pool::write_marker(
            &yw_client::git_dirs::GitDirs::at(&tree).unwrap(),
            &yw_client::worktree_pool::PoolWorktree {
                checkout: lab.api.clone(),
                name: WorktreeName::parse(name).unwrap(),
            },
        )
        .unwrap();
    }
}

fn request_bodies(lab: &Lab, endpoint: &str) -> Vec<Value> {
    let first_line = format!("POST {endpoint}");
    lab.server
        .request_log()
        .iter()
        .filter_map(|request| {
            let (headers, body) = request.split_once("\n\n")?;
            (headers.lines().next() == Some(first_line.as_str()))
                .then(|| serde_json::from_str(body).unwrap())
        })
        .collect()
}

#[test]
fn the_guest_uses_the_run_holder_only_in_its_worktree_and_cannot_end_it() {
    let script = CLAUDE.replacen(
        "if [ $what = implement ]; then\n",
        &format!("if [ $what = implement ]; then\n{GUEST}"),
        1,
    );
    let lab = Lab::new(
        &[Program {
            script: &script,
            ..PROGRAM
        }],
        true,
    );
    prepare(&lab, &lab.root.path().join("api-worktrees"));
    lab::write(&lab.bin, "ask-implement", "");
    let item = lab.item(89, "Decide how to round a refund");
    let started = lab.yw(&["run", &item]);
    assert!(
        started.status.success(),
        "{}\n{}",
        text(&started.stdout),
        text(&started.stderr)
    );
    assert!(
        text(&started.stdout).contains("waits for your answer"),
        "{}",
        text(&started.stdout)
    );
    let key = Lab::key(&started);
    let claimed = lab.item_json(&item);
    assert_eq!(claimed["claim"]["run"], key);
    let session = claimed["claim"]["session_id"].as_u64().unwrap();
    let check = request_bodies(&lab, "/v1/edit-check");
    assert_eq!(
        check.len(),
        1,
        "expected one holder-scoped edit check, got {check:?}; the hook replied {}",
        fs::read_to_string(lab.bin.join("own-hook")).unwrap()
    );
    assert_eq!(check[0]["session_id"], session);
    let sync: Value =
        serde_json::from_str(&fs::read_to_string(lab.bin.join("sync")).unwrap()).unwrap();
    assert_eq!(sync["heartbeat"], true);
    assert!(
        request_bodies(&lab, "/v1/heartbeat")
            .iter()
            .any(|body| body["session_id"] == session)
    );
    for denied in ["sibling-hook", "outside-hook"] {
        let answer: Value =
            serde_json::from_str(&fs::read_to_string(lab.bin.join(denied)).unwrap()).unwrap();
        assert_eq!(
            answer["hookSpecificOutput"]["permissionDecision"], "deny",
            "{answer}"
        );
    }
    assert_eq!(
        lab.server
            .requests_to(&format!("/v1/sessions/{session}/end")),
        0
    );
    assert_eq!(lab.server.requests_to("/v1/worktrees/release"), 0);
    assert!(lab.yw(&["run", "stop", &key]).status.success());
    assert_eq!(lab.server.requests_to("/v1/worktrees/release"), 1);
}

#[test]
fn an_ordinary_hook_cannot_use_an_area_held_by_a_managed_run() {
    let lab = lab(true);
    prepare(&lab, &lab.root.path().join("api-worktrees"));
    lab::write(&lab.bin, "ask-implement", "");
    let item = lab.item(90, "Decide the rate");
    let started = lab.yw(&["run", &item, "--area", "billing"]);
    assert!(
        started.status.success(),
        "{}\n{}",
        text(&started.stdout),
        text(&started.stderr)
    );
    let key = Lab::key(&started);
    let claimed = lab.item_json(&item);
    assert_eq!(claimed["claim"]["run"], key);
    assert_eq!(
        claimed["claim"]["areas"],
        serde_json::json!(["api:billing"])
    );
    let synced = lab.yw(&["sync", "--force"]);
    assert!(synced.status.success(), "{}", text(&synced.stderr));

    let input = serde_json::json!({
        "cwd": lab.api,
        "session_id": "ordinary",
        "transcript_path": "/tmp/ordinary-hook.jsonl",
        "permission_mode": "default",
        "hook_event_name": "PreToolUse",
        "tool_name": "Write",
        "tool_input": {"file_path": "src/billing/rate.rs", "content": ""},
        "tool_use_id": "tool-edit"
    });
    let mut hook = lab
        .process(&["hook", "claude-code", "pre-tool-use"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    hook.stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes())
        .unwrap();
    let output = hook.wait_with_output().unwrap();
    let answer: Value = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
    assert_eq!(
        answer["hookSpecificOutput"]["permissionDecision"], "deny",
        "{answer}"
    );
    assert!(lab.yw(&["run", "stop", &key]).status.success());
}
