//! The Codex host: its command hooks' JSON input read as neutral events, and the guard's outcomes
//! written as the JSON output Codex reads from a hook.
//!
//! The hook configuration runs `yw hook codex <event>` for these events:
//!
//! | Argument | Codex event | Neutral event |
//! |---|---|---|
//! | `session-start` | `SessionStart` | `SessionStarted` |
//! | `pre-tool-use` | `PreToolUse` | `BeforeTool` |
//! | `post-tool-use` | `PostToolUse` | `AfterTool` |
//! | `user-prompt-submit` | `UserPromptSubmit` | `PromptSubmitted` |
//! | `stop` | `Stop` | `Stopped` |
//! | `subagent-stop` | `SubagentStop` | `AgentEnded` |
//! | `session-end` | `SessionEnd` | `SessionEnded` |
//!
//! **Input** is the object Codex writes to the hook's standard input: `session_id` and `cwd`
//! always; `hook_event_name`, which must name the same event when present; `tool_name` and
//! `tool_input` before a tool runs; `agent_id` when the hook fires inside a subagent, whose
//! `session_id` is that of the session that started it. `Bash` runs `tool_input.command`, and
//! `apply_patch` applies the patch in `tool_input.command` to every file its headers name. Every
//! other tool is one the guard has no say about. Fields this adapter does not know are ignored.
//!
//! **Output** is one JSON object on standard output, or nothing, and the exit status is `0`:
//!
//! - a refusal before a tool runs is `hookSpecificOutput.permissionDecision: "deny"` with the
//!   reason in `permissionDecisionReason`;
//! - text for the agent is `hookSpecificOutput.additionalContext`, with `hookEventName`, on the
//!   events that carry it;
//! - a line for the person is `systemMessage`;
//! - nothing to say is no output at all.
//!
//! **The session** is named to a shell command by a variable and to the tool server in each call's
//! `_meta`, both with the id the hooks are given. The tool server's environment names none.

#![cfg_attr(
    not(test),
    deny(
        clippy::string_slice,
        clippy::wildcard_enum_match_arm,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss
    )
)]

mod event;
mod input;
#[cfg(unix)]
mod isolation;
mod patch;
mod reply;
mod steps;
mod unattended;

#[cfg(all(test, unix))]
mod isolation_identity_tests;
#[cfg(all(test, unix))]
mod isolation_tests;
#[cfg(test)]
mod tests;

use yw_agent_host::adapter::{HostAdapter, HostId, HostReply, ParseError, Probe};
use yw_agent_host::capabilities::Capabilities;
use yw_agent_host::event::HostEvent;
use yw_agent_host::outcome::GuardOutcome;

use crate::event::HookEvent;

/// The Codex host.
#[derive(Debug, Clone, Copy, Default)]
pub struct Codex;

impl Codex {
    /// The host's id.
    pub const ID: HostId = HostId::new("codex");

    /// Opt in to unattended selection by naming the private root of an isolated profile.
    pub const ISOLATED_ROOT: &'static str = "YW_CODEX_ROOT";

    /// What remains unverified before the unattended program can be selected.
    pub const UNATTENDED_BLOCKER: &'static str = "Codex requires a separate ChatGPT sign-in in \
        an isolated home and proof of sandbox restrictions and no network access for agent tools. \
        Personal and project MCP servers, plugins and arbitrary hooks must be excluded. Required \
        yw hooks need persisted operator approval and fresh proof on each invocation, including \
        questions, fixes and independent read-only review. Set YW_CODEX_ROOT to the verified isolated \
        root to opt in.";

    /// The variable through which Codex names the session to the shell commands it runs.
    pub const SESSION_VAR: &'static str = "CODEX_SESSION_ID";

    /// The field of a tool call's `_meta` through which Codex names the session. A subagent's
    /// calls carry the session that started it, as its hooks do; `threadId` is the subagent's own.
    pub const SESSION_FIELD: &'static str = "sessionId";
}

impl HostAdapter for Codex {
    fn id(&self) -> HostId {
        Self::ID
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            deny_edit: true,
            deny_shell: true,
            context_at_start: true,
            context_after_tool: true,
            context_at_prompt: true,
            tells_subagent: true,
            push_to_idle: false,
            serves_worktrees: false,
        }
    }

    fn parse(&self, event: &str, input: &[u8]) -> Result<HostEvent, ParseError> {
        let hook = HookEvent::from_argument(event)
            .ok_or_else(|| ParseError::UnknownEvent(event.to_owned()))?;
        input::parse(hook, input)
    }

    fn render(&self, event: &str, outcome: &GuardOutcome) -> HostReply {
        reply::render(HookEvent::from_argument(event), outcome)
    }

    fn probes(&self) -> Vec<Probe> {
        vec![Probe::Program {
            name: "codex",
            meaning: "the Codex command line",
        }]
    }

    fn session_var(&self) -> Option<&'static str> {
        Some(Self::SESSION_VAR)
    }

    fn session_field(&self) -> Option<&'static str> {
        Some(Self::SESSION_FIELD)
    }
}
