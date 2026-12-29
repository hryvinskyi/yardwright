//! `yw hook <host> <event>`: the guard answering one hook of an agent host.
//!
//! It always ends the way the host's adapter says "no objection" unless the guard denies, and it
//! never exits with status `2`: an unknown host or event, input it cannot read, a command line
//! clap refuses, a checkout or credential that cannot be used — each is an answer of no objection
//! with a notice. `YW_OFF` makes every answer a silent no objection without any network call;
//! the session is counted, on this machine, as one that ran switched off, and the run is left out
//! of the hook timings. A worktree a host wants or gives back is answered switched off or not, as
//! the guard says; a wanted worktree's answer is the directory, or a refusal on standard error and
//! a failing status, as the host's adapter writes them, and its run, which may wait minutes, is
//! left out of the hook timings.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::process::ExitCode;
use std::time::Instant;

use time::{Duration, OffsetDateTime};

use yw_agent_host::{Guard, GuardOutcome, HookAnswer, HookRequest, HostEvent, HostRegistry};
use yw_client::host_process::HostProcesses;
use yw_client::locations::Locations;

use crate::commands::run::binding::Binding;
use crate::guard::workspace::ClientWorkspaces;
use crate::guard::{OFF_VAR, SystemClock, switched_off, timing};
use crate::hosts;

/// The most of standard input a hook reads; input beyond it is cut and fails to parse.
const MAX_INPUT: u64 = 8 * 1024 * 1024;

/// Runs one hook and answers its exit status; `by_older_name` when the host's integration started
/// the program by its older name.
pub fn hook(
    host: &str,
    event: &str,
    env: &HashMap<String, String>,
    started: Instant,
    by_older_name: bool,
) -> ExitCode {
    let mut input = Vec::new();
    if let Err(error) = std::io::stdin().take(MAX_INPUT).read_to_end(&mut input) {
        tracing::debug!(error = %error, "the hook's input could not be read");
    }
    let off = switched_off(env.get(OFF_VAR).map(String::as_str));
    let registry = hosts::registry();
    let mut request = HookRequest {
        host,
        event,
        input: &input,
        switched_off: off,
        pushes: crate::mcp::opted_in(env.get(crate::mcp::PUSH_VAR).map(String::as_str)),
        by_older_name,
    };
    let answer = match run_binding(&registry, &request, env) {
        Ok(binding) => {
            let session = binding.as_ref().and_then(|binding| binding.session);
            request.switched_off &= session.is_none();
            request.pushes &= session.is_none();
            let workspaces = ClientWorkspaces::new(env.clone()).for_run(session);
            let answer = Guard::new(&workspaces, &SystemClock).answer(&registry, &request);
            if let Some(binding) =
                binding.filter(|_| answer.session.is_some() && !request.switched_off)
            {
                binding.hook_ran();
            }
            answer
        }
        Err(answer) => answer,
    };
    let mut stdout = std::io::stdout().lock();
    if let Err(error) = stdout
        .write_all(&answer.reply.stdout)
        .and_then(|()| stdout.flush())
    {
        tracing::debug!(error = %error, "the hook's reply could not be written");
    }
    if !answer.reply.stderr.is_empty() {
        let mut stderr = std::io::stderr().lock();
        if let Err(error) = stderr
            .write_all(&answer.reply.stderr)
            .and_then(|()| stderr.flush())
        {
            tracing::debug!(error = %error, "the hook's message could not be written");
        }
    }
    if let Some(diagnostic) = &answer.diagnostic {
        eprintln!("{}", diagnostic.one_line());
    }
    if let (Some(session), false) = (&answer.session, off)
        && !Binding::requested(env)
    {
        remember_host_process(env, &registry, host, session);
    }
    if let Some(kind) = answer.kind.filter(|kind| !off && kind.timed()) {
        record(env, host, kind, started);
    }
    ExitCode::from(exit_status(answer.reply.exit))
}

fn run_binding(
    registry: &HostRegistry,
    request: &HookRequest<'_>,
    env: &HashMap<String, String>,
) -> Result<Option<Binding>, HookAnswer> {
    if !Binding::requested(env) {
        return Ok(None);
    }
    let Some(adapter) = registry.get(request.host) else {
        return Ok(None);
    };
    let Ok(event) = adapter.parse(request.event, request.input) else {
        return Ok(None);
    };
    let reply = |outcome| HookAnswer {
        reply: adapter.render(request.event, &outcome),
        diagnostic: None,
        kind: Some(event.kind()),
        session: None,
    };
    let binding = Binding::find(env, event.cwd())
        .and_then(|binding| {
            if let Some(binding) = &binding {
                binding.check_hook_directory()?;
            }
            Ok(binding)
        })
        .map_err(|failure| {
            reply(match event {
                HostEvent::BeforeTool { .. } => GuardOutcome::Deny {
                    reason: failure.message.into(),
                },
                HostEvent::WorktreeWanted { .. } => GuardOutcome::NoWorktree {
                    reason: failure.message.into(),
                },
                HostEvent::SessionStarted { .. }
                | HostEvent::AfterTool { .. }
                | HostEvent::PromptSubmitted { .. }
                | HostEvent::Stopped { .. }
                | HostEvent::WorktreeReturned { .. }
                | HostEvent::AgentEnded { .. }
                | HostEvent::SessionEnded { .. } => GuardOutcome::notice(failure.message),
            })
        })?;
    if binding
        .as_ref()
        .is_some_and(|binding| binding.session.is_some())
    {
        match event {
            HostEvent::SessionEnded { .. }
            | HostEvent::AgentEnded { .. }
            | HostEvent::WorktreeReturned { .. } => {
                return Err(reply(GuardOutcome::silent()));
            }
            HostEvent::WorktreeWanted { .. } => {
                return Err(reply(GuardOutcome::NoWorktree {
                    reason: "The active run already has its assigned worktree.".into(),
                }));
            }
            HostEvent::SessionStarted { .. }
            | HostEvent::BeforeTool { .. }
            | HostEvent::AfterTool { .. }
            | HostEvent::PromptSubmitted { .. }
            | HostEvent::Stopped { .. } => {}
        }
    }
    Ok(binding)
}

/// Writes down, on this machine, that the host process the environment names runs `session`, when
/// that is news: a tool server or a shell of the same process then acts as that session, also
/// after the host started a new one in the process it already runs.
fn remember_host_process(
    env: &HashMap<String, String>,
    registry: &yw_agent_host::HostRegistry,
    host: &str,
    session: &yw_agent_host::SessionKey,
) {
    let Some(pid) = registry
        .get(host)
        .and_then(|adapter| adapter.process_var())
        .and_then(|var| env.get(var))
        .and_then(|value| value.trim().parse::<u32>().ok())
    else {
        return;
    };
    let Ok(locations) = Locations::from_env(&|name| env.get(name).cloned()) else {
        return;
    };
    let processes = HostProcesses::new(locations.state_dir());
    if let Err(error) = processes.remember(host, pid, session.as_str(), OffsetDateTime::now_utc()) {
        tracing::debug!(error = %error, "the host process's session could not be written down");
    }
}

/// The status a hook exits with: the adapter's, except that `2` — which hosts read as a block —
/// is never one.
fn exit_status(exit: u8) -> u8 {
    if exit == 2 { 0 } else { exit }
}

/// Records how long the run took into the machine's hook timings, the one histogram the reports
/// send: measured from the start of the process to its last step, every reply and count already
/// written, so only this one write is left out.
fn record(
    env: &HashMap<String, String>,
    host: &str,
    kind: yw_agent_host::EventKind,
    started: Instant,
) {
    let Ok(locations) = Locations::from_env(&|name| env.get(name).cloned()) else {
        return;
    };
    let took = Duration::try_from(started.elapsed()).unwrap_or(Duration::MAX);
    let day = OffsetDateTime::now_utc().date();
    if let Err(error) = timing::record(locations.state_dir(), day, host, kind, took) {
        tracing::debug!(error = %error, "the hook's duration could not be recorded");
    }
}

/// The host and event of a command line that asks for a hook, when clap could not read it: the
/// first words that are not options, after `hook`. Missing words are empty, which the guard
/// answers as an unknown host or event.
pub fn hook_words(args: &[std::ffi::OsString]) -> Option<(String, String)> {
    let mut words = args
        .iter()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .filter(|arg| !arg.starts_with('-'));
    if words.next().as_deref() != Some("hook") {
        return None;
    }
    let host = words.next().unwrap_or_default();
    let event = words.next().unwrap_or_default();
    Some((host, event))
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::*;

    fn args(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    #[test]
    fn a_hook_is_recognised_whatever_else_the_line_holds() {
        assert_eq!(
            hook_words(&args(&[
                "yw",
                "--json",
                "hook",
                "neutral",
                "after-tool",
                "--extra"
            ])),
            Some(("neutral".to_owned(), "after-tool".to_owned()))
        );
        assert_eq!(
            hook_words(&args(&["yw", "hook"])),
            Some((String::new(), String::new()))
        );
        assert_eq!(hook_words(&args(&["yw", "claim", "hook"])), None);
    }

    #[test]
    fn a_hook_never_exits_2() {
        assert_eq!(exit_status(2), 0);
        assert_eq!(exit_status(0), 0);
        assert_eq!(exit_status(1), 1);
    }
}
