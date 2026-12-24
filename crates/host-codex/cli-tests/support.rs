//! A server with the project `acme`, the admin `alice` and the member `bob`, each signed in with
//! directories of their own, a checkout lending a pool of worktrees, the hooks of the integration
//! and the tool server.

use std::fs;
use std::io::{BufRead, BufReader, Lines, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Output, Stdio};

use serde_json::{Value, json};
use tempfile::TempDir;

use yw_domain::member::Role;
use yw_test_server::{TestServer, two_repositories};

/// The hook configuration a person installs.
const HOOKS: &str = include_str!("../../../integrations/codex/hooks/hooks.json");

/// The preparation of a pool worktree: a detached worktree of the checkout at the base.
const PREPARE: &str =
    "git -C \"$YW_CHECKOUT\" worktree add -q --detach \"$YW_WORKTREE_PATH\" main\n";

/// The reset of a pool worktree: everything git does not ignore cleaned.
const RESET: &str = "git -C \"$YW_WORKTREE_PATH\" clean -ffdq\n";

pub struct Setup {
    server: TestServer,
    root: TempDir,
}

impl Setup {
    pub fn new() -> Self {
        let server = TestServer::start().unwrap();
        let alice = server.project("acme", "alice").unwrap();
        let bob = server.member(&alice, "bob", Role::Member).unwrap();
        server.settings(&alice, two_repositories()).unwrap();
        let setup = Self {
            server,
            root: tempfile::tempdir().unwrap(),
        };
        for person in [&alice, &bob] {
            let mut login = setup.yw(&person.handle, setup.root.path());
            login.args(["login", "--server", &setup.server.url()]);
            succeeded(&fed(login, &person.token));
        }
        setup
    }

    /// `yw` as the person with this handle in `cwd`, outside every session.
    pub fn yw(&self, handle: &str, cwd: &Path) -> Command {
        let home = self.root.path().join("homes").join(handle);
        let mut command = Command::new(env!("CARGO_BIN_EXE_yw"));
        command
            .current_dir(cwd)
            .env("YW_CONFIG_DIR", home.join("config"))
            .env("YW_STATE_DIR", home.join("state"));
        for name in [
            "YW_TOKEN",
            "YW_OFF",
            "YW_LOG",
            "DIBS_CONFIG_DIR",
            "DIBS_STATE_DIR",
            "DIBS_TOKEN",
            "DIBS_OFF",
            "DIBS_LOG",
            "CODEX_SESSION_ID",
            "CLAUDE_CODE_SESSION_ID",
            "CLAUDE_PID",
        ] {
            command.env_remove(name);
        }
        command
    }

    /// Runs `yw` as `handle` in `cwd` and expects it to succeed.
    pub fn ok(&self, handle: &str, cwd: &Path, args: &[&str]) -> Output {
        let mut command = self.yw(handle, cwd);
        command.args(args);
        let out = fed(command, "");
        succeeded(&out);
        out
    }

    /// A checkout of `api` lending a pool of two worktrees, both prepared. Git starts no upkeep of
    /// its own in it: behind a commit it clears away the record of a worktree that is still being
    /// added.
    pub fn pool(&self) -> PathBuf {
        let checkout = self.root.path().join("widgets");
        fs::create_dir_all(&checkout).unwrap();
        let git = |args: &[&str]| {
            let out = Command::new("git")
                .arg("-C")
                .arg(&checkout)
                .args(args)
                .output()
                .unwrap();
            succeeded(&out);
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.name", "Bob"]);
        git(&["config", "user.email", "bob@example.com"]);
        git(&["config", "commit.gpgsign", "false"]);
        git(&["config", "maintenance.auto", "false"]);
        git(&["remote", "add", "origin", "https://github.com/acme/api.git"]);
        git(&["commit", "-q", "--allow-empty", "-m", "start"]);
        fs::write(
            checkout.join(".yw.toml"),
            format!(
                "server = \"{}\"\nproject = \"acme\"\nrepo = \"api\"\n",
                self.server.url()
            ),
        )
        .unwrap();
        let script = |name: &str, body: &str| {
            let file = self.root.path().join(name);
            fs::write(&file, body).unwrap();
            file.display().to_string().replace('\\', "/")
        };
        fs::create_dir_all(checkout.join(".git/yw")).unwrap();
        fs::write(
            checkout.join(".git/yw/worktrees.toml"),
            format!(
                "[worktrees]\ncount = 2\nbase = \"main\"\nprepare = \"sh '{}'\"\nreset = \"sh '{}'\"\n",
                script("prepare.sh", PREPARE),
                script("reset.sh", RESET),
            ),
        )
        .unwrap();
        self.ok("bob", &checkout, &["worktree", "prepare", "--all"]);
        checkout
    }

    /// What bob's Codex reads back from the hook configured for `event`, fed `extra` beside the
    /// common fields, in the session `session` at `cwd`.
    pub fn hook(&self, event: &str, session: &str, cwd: &Path, extra: &Value) -> Value {
        let hooks: Value = serde_json::from_str(HOOKS).unwrap();
        let configured = hooks["hooks"][event][0]["hooks"][0]["command"]
            .as_str()
            .unwrap_or_else(|| panic!("no hook is configured for {event}"));
        let mut words = configured.split_whitespace();
        assert_eq!(words.next(), Some("yw"), "{configured}");
        let mut input = json!({
            "session_id": session,
            "transcript_path": null,
            "cwd": cwd.to_string_lossy(),
            "hook_event_name": event,
            "model": "a-model",
            "permission_mode": "default",
        });
        if let (Some(fields), Some(more)) = (input.as_object_mut(), extra.as_object()) {
            fields.extend(more.clone());
        }
        let mut command = self.yw("bob", cwd);
        command.args(words);
        let out = fed(command, &input.to_string());
        succeeded(&out);
        if out.stdout.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&out.stdout).unwrap()
    }

    /// What Codex reads back before `command` runs in `cwd`.
    pub fn before_command(&self, session: &str, cwd: &Path, command: &str) -> Value {
        let tool = json!({"tool_name": "Bash", "tool_input": {"command": command}, "tool_use_id": "call1"});
        self.hook("PreToolUse", session, cwd, &tool)
    }
}

/// The refusal in a hook's reply.
pub fn refusal(reply: &Value) -> Option<&str> {
    let specific = &reply["hookSpecificOutput"];
    (specific["permissionDecision"] == "deny")
        .then(|| specific["permissionDecisionReason"].as_str())
        .flatten()
}

/// The last line a command printed, as a path.
pub fn printed_path(out: &Output) -> PathBuf {
    let stdout = String::from_utf8_lossy(&out.stdout);
    PathBuf::from(stdout.lines().last().unwrap())
}

/// Runs `command` with `input` on its standard input.
pub fn fed(mut command: Command, input: &str) -> Output {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{input}").unwrap();
    child.wait_with_output().unwrap()
}

pub fn succeeded(out: &Output) {
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The tool server as Codex starts it: with nothing in its environment that names a session.
pub struct Mcp {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Lines<BufReader<ChildStdout>>,
    next_id: u64,
}

impl Mcp {
    pub fn start(setup: &Setup, cwd: &Path) -> Self {
        let mut child = setup
            .yw("bob", cwd)
            .args(["mcp", "--host", "codex"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut mcp = Self {
            child,
            stdin,
            lines,
            next_id: 0,
        };
        mcp.request(
            "initialize",
            &json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "codex-mcp-client", "version": "0.177.4"}
            }),
        );
        mcp.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        mcp
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.stdin.as_mut().unwrap(), "{message}").unwrap();
    }

    fn request(&mut self, method: &str, params: &Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let line = self.lines.next().unwrap().unwrap();
            let message: Value = serde_json::from_str(&line).unwrap();
            if message["id"] == json!(id) {
                return message["result"].clone();
            }
        }
    }

    /// Calls a tool from a thread of the session `session`, as Codex does, and answers what it
    /// returned.
    pub fn tool(&mut self, session: &str, thread: &str, name: &str, arguments: &Value) -> Value {
        let result = self.request(
            "tools/call",
            &json!({
                "name": name,
                "arguments": arguments,
                "_meta": {"callId": "call1", "sessionId": session, "threadId": thread}
            }),
        );
        assert_ne!(result["isError"], true, "{result}");
        result["structuredContent"].clone()
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        drop(self.stdin.take());
        let _ = self.child.wait();
    }
}
