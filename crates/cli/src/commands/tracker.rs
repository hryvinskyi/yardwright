//! `yw tracker token`: the member's own GitHub token, which yw acts on GitHub with in their name.
//! The token is read from standard input — at a terminal without showing it — or taken from
//! `gh auth token`; it is never an argument, and never printed.
//!
//! `yw tracker status`, `retry` and `cancel`: where the project's writes to GitHub stand, and an
//! admin's say over one of them.
//!
//! `yw tracker comment`: a comment filed on an issue or a pull request under a key, read from a
//! file or standard input, and posted in the member's name once however often it is filed.

use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, Stdio};

use zeroize::Zeroizing;

use yw_client::api::{
    TrackerAction, TrackerCommentRequest, TrackerPassStop, TrackerSecret, TrackerStatus,
    TrackerTokenLine, TrackerTokenStatus,
};
use yw_domain::tracker::MOST_WRITES_AN_HOUR;

use super::secret_input::{Prompts, StandardInput, read_secret};
use crate::cli::{TrackerCommand, TrackerCommentArgs, TrackerTokenCommand};
use crate::context::Context;
use crate::failure::Failure;

/// What a person pasting a token at a terminal is asked.
const PROMPT: &str = "Paste your GitHub token and press Enter (it is not shown): ";

/// What they are asked where the token cannot be read without showing it.
const VISIBLE_PROMPT: &str = "Paste your GitHub token and press Enter: ";

/// The warning before a token is read visibly at a terminal.
const VISIBLE_WARNING: &str = "yw cannot read the token without showing it here, so what you paste will be visible; to keep it off the screen, run yw tracker token set < <file holding the token>, or yw tracker token set --from-gh.";

/// What one run of a program gave back.
#[derive(Debug)]
pub struct Ran {
    /// Whether it exited with success.
    pub success: bool,
    /// What it wrote on its standard output.
    pub stdout: Vec<u8>,
}

/// Runs a program on this machine.
pub trait CommandRunner {
    /// Runs `program` with `args`, its standard input closed and its errors shown to the person.
    ///
    /// # Errors
    /// When it cannot be started.
    fn run(&self, program: &str, args: &[&str]) -> io::Result<Ran>;
}

/// The programs of this machine, run as child processes.
pub struct SystemRunner;

impl CommandRunner for SystemRunner {
    fn run(&self, program: &str, args: &[&str]) -> io::Result<Ran> {
        let output = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::inherit())
            .output()?;
        Ok(Ran {
            success: output.status.success(),
            stdout: output.stdout,
        })
    }
}

/// Runs `yw tracker`.
///
/// # Errors
/// The [`Failure`] of the call.
pub async fn run(command: TrackerCommand, ctx: &Context) -> Result<(), Failure> {
    match command {
        TrackerCommand::Token(TrackerTokenCommand::Set(args)) => {
            let token = if args.from_gh {
                token_from_gh(&SystemRunner)?
            } else {
                token_from_input(ctx)?
            };
            set(&token, ctx).await
        }
        TrackerCommand::Token(TrackerTokenCommand::Clear) => clear(ctx).await,
        TrackerCommand::Token(TrackerTokenCommand::Status(args)) if args.all => list(ctx).await,
        TrackerCommand::Token(TrackerTokenCommand::Status(_)) => status(ctx).await,
        TrackerCommand::Status => writes(ctx).await,
        TrackerCommand::Retry(args) => retry(args.id, ctx).await,
        TrackerCommand::Comment(args) => comment(args, ctx).await,
        TrackerCommand::Cancel(args) => cancel(args.id, ctx).await,
    }
}

/// The token gh is signed in with, as `gh auth token` prints it.
///
/// # Errors
/// A [`Failure`] saying what to do when gh is not there, is not signed in, or prints no token.
pub fn token_from_gh(runner: &impl CommandRunner) -> Result<TrackerSecret, Failure> {
    let not_signed_in = || {
        Failure::config(
            "gh_no_token",
            "gh gave no token; sign in with gh auth login -s project, then run yw tracker token set --from-gh again.",
        )
    };
    let ran = runner
        .run("gh", &["auth", "token"])
        .map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                return Failure::config(
                    "gh_missing",
                    "gh is not installed here; install it, or run yw tracker token set < <file holding the token>.",
                );
            }
            Failure::config(
                "gh_failed",
                "gh could not be run; run yw tracker token set < <file holding the token> instead.",
            )
        })?;
    if !ran.success {
        return Err(not_signed_in());
    }
    let stdout = Zeroizing::new(ran.stdout);
    let text = std::str::from_utf8(&stdout).map_err(|_| not_signed_in())?;
    TrackerSecret::parse(text).ok_or_else(not_signed_in)
}

/// The token on standard input.
fn token_from_input(ctx: &Context) -> Result<TrackerSecret, Failure> {
    let prompts = Prompts {
        hidden: PROMPT,
        visible: VISIBLE_PROMPT,
        warning: VISIBLE_WARNING,
    };
    let mut input = StandardInput::new(&|name| ctx.var(name));
    let text = Zeroizing::new(read_secret(&mut input, &prompts).map_err(|_| {
        Failure::config(
            "no_token",
            "The token could not be read from standard input.",
        )
    })?);
    TrackerSecret::parse(&text).ok_or_else(|| {
        Failure::config(
            "no_token",
            "Standard input holds no token; paste it at the prompt, or run yw tracker token set --from-gh.",
        )
    })
}

/// Stores the token and says whose it is.
async fn set(token: &TrackerSecret, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let answer = connection
        .client
        .set_tracker_token(token)
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer
        .show(&answer.token, || status_text(&answer.token));
    Ok(())
}

/// Deletes the token.
async fn clear(ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let cleared = connection
        .client
        .clear_tracker_token()
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&cleared, || {
        if cleared.removed {
            "Your GitHub token for this project is deleted from this yw server, which finishes the call or the reading it has already begun and then does nothing on GitHub in your name for the project unless you store one again with yw tracker token set.".to_owned()
        } else {
            "You have no GitHub token for this project on this yw server.".to_owned()
        }
    });
    Ok(())
}

/// Shows where the caller's token stands.
async fn status(ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let answer = connection
        .client
        .tracker_token()
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer
        .show(&answer.token, || status_text(&answer.token));
    Ok(())
}

/// Shows where every person's token stands.
async fn list(ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let tokens = connection
        .client
        .tracker_tokens()
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&tokens, || {
        tokens
            .members
            .iter()
            .map(token_line)
            .collect::<Vec<_>>()
            .join("\n")
    });
    Ok(())
}

/// Shows where the project's writes to GitHub stand.
async fn writes(ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let answer = connection
        .client
        .tracker_status()
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer
        .show(&answer.tracker, || writes_text(&answer.tracker));
    Ok(())
}

/// Files the comment and says where its write stands.
async fn comment(args: TrackerCommentArgs, ctx: &Context) -> Result<(), Failure> {
    let body = comment_body(&args.body_file)?;
    let connection = ctx.connect().await?;
    let answer = connection
        .client
        .file_tracker_comment(&TrackerCommentRequest {
            repo: args.repo,
            number: args.number,
            key: args.key,
            body,
        })
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&answer.action, || {
        format!(
            "Filed: {}. yw posts it once, however often it is filed under this key.",
            action_line(&answer.action)
        )
    });
    Ok(())
}

/// The comment's text: the file `source` names, or standard input for `-`.
fn comment_body(source: &Path) -> Result<String, Failure> {
    let unreadable = || {
        Failure::config(
            "no_comment_body",
            "The comment could not be read; give a readable file with --body-file, or - to read standard input.",
        )
    };
    if source == Path::new("-") {
        let mut text = String::new();
        io::stdin()
            .read_to_string(&mut text)
            .map_err(|_| unreadable())?;
        Ok(text)
    } else {
        std::fs::read_to_string(source).map_err(|_| unreadable())
    }
}

/// Queues a write again.
async fn retry(id: u64, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let answer = connection
        .client
        .retry_tracker_action(id)
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&answer.action, || {
        format!("Queued again: {}", action_line(&answer.action))
    });
    Ok(())
}

/// Drops a write.
async fn cancel(id: u64, ctx: &Context) -> Result<(), Failure> {
    let connection = ctx.connect().await?;
    let answer = connection
        .client
        .cancel_tracker_action(id)
        .await
        .map_err(|error| connection.failed(error))?;
    ctx.printer.show(&answer.action, || {
        format!("Cancelled: {}", action_line(&answer.action))
    });
    Ok(())
}

/// Where the writes stand, as lines: a count for each state that has any, the paused tokens, the
/// last passes with what each could not read and how far the forge has listed each repository,
/// then each write that needs a person.
pub fn writes_text(status: &TrackerStatus) -> String {
    let counts: Vec<String> = status
        .actions
        .iter()
        .filter(|(_, count)| **count > 0)
        .map(|(state, count)| format!("  {state}: {count}"))
        .collect();
    let mut lines = Vec::new();
    if counts.is_empty() {
        lines.push("No writes to GitHub yet.".to_owned());
    } else {
        lines.push("Writes to GitHub, by state:".to_owned());
        lines.extend(counts);
    }
    for paused in &status.paused {
        lines.push(format!(
            "{}'s token is paused by GitHub until {}.",
            paused.member, paused.until
        ));
    }
    for (pass, ended) in &status.passes {
        lines.push(match ended.last_ended_at {
            Some(at) => format!("The {pass} pass last ended at {at}."),
            None => format!("The {pass} pass has not run yet."),
        });
        if let Some(stopped) = &ended.stopped {
            lines.push(stop_text(pass, stopped));
        }
        if !ended.unread.is_empty() {
            lines.push(format!(
                "The {pass} pass could not read {}; GitHub did not answer, and the next pass reads it again.",
                ended.unread.join(", ")
            ));
        }
        for (repo, at) in &ended.cursors {
            lines.push(format!(
                "The {pass} pass has read the pull requests of {repo} changed up to {at}."
            ));
        }
    }
    for written in &status.writes {
        lines.push(format!(
            "{}'s token wrote to GitHub {} times in the last hour, of the {MOST_WRITES_AN_HOUR} it may.",
            written.member, written.last_hour
        ));
    }
    if !status.statuses.is_empty() {
        lines.push("Commit statuses written in the last hour:".to_owned());
        lines.extend(status.statuses.iter().map(|written| {
            let short: String = written.sha.chars().take(7).collect();
            format!(
                "  {}@{short} ({}): {}, \"{}\", at {}",
                written.repo,
                written.context,
                written.state,
                written.description,
                written.written_at
            )
        }));
    }
    if !status.needs_attention.is_empty() {
        lines.push("Needs a person (yw tracker retry <id> or yw tracker cancel <id>):".to_owned());
        lines.extend(status.needs_attention.iter().map(action_line));
    }
    lines.join("\n")
}

/// Why a reading pass stopped before its end, and what to do about it.
fn stop_text(pass: &str, stopped: &TrackerPassStop) -> String {
    let resumes = stopped
        .resumes_at
        .as_deref()
        .map(|step| format!(" The next one starts at \"{step}\"."))
        .unwrap_or_default();
    match stopped.reason.as_str() {
        "no_reader_token" => format!(
            "The {pass} pass stopped at {at}: the tracker's reader has no usable token. The reader sets one with yw tracker token set, and the next pass reads again.{resumes}",
            at = stopped.at,
        ),
        "reader_allowance" => format!(
            "The {pass} pass stopped at {at} because little was left of the reader's GitHub allowance. It goes on by itself once the allowance starts again.{resumes}",
            at = stopped.at,
        ),
        other => format!(
            "The {pass} pass stopped at {at} ({other}).{resumes}",
            at = stopped.at,
        ),
    }
}

/// One write as a line: `#7 comment on item 12 (gh:acme/api#3), failed after 5 attempts: …`, or
/// `… on acme/api#3, …` for a write on a pull request no item names.
fn action_line(action: &TrackerAction) -> String {
    let item = match &action.item {
        Some(item) => match &item.reference {
            Some(reference) => format!("item {} ({reference})", item.id),
            None => format!("item {}", item.id),
        },
        None => match &action.target {
            Some(target) => format!("{}#{}", target.repo, target.number),
            None => "nothing named".to_owned(),
        },
    };
    let reason = action
        .reason
        .as_deref()
        .map(|reason| format!(": {reason}"))
        .unwrap_or_default();
    format!(
        "#{} {} on {item}, {} after {} attempts{reason}",
        action.id, action.kind, action.state, action.attempts
    )
}

/// One member's token as a line: `bob: bob-gh (usable)`.
fn token_line(line: &TrackerTokenLine) -> String {
    match &line.login {
        Some(login) => format!("{}: {login} ({})", line.handle, state_words(&line.state)),
        None => format!("{}: no token", line.handle),
    }
}

/// A state as the lines name it.
fn state_words(state: &str) -> &str {
    match state {
        "usable" => "usable",
        "refused" => "refused by GitHub",
        "set_again" => "to be set again",
        other => other,
    }
}

/// Where the token stands, as sentences: whose it is, its scopes, and what to do when it is not
/// usable.
pub fn status_text(status: &TrackerTokenStatus) -> String {
    let Some(login) = &status.login else {
        return "No GitHub token is stored; store yours with yw tracker token set.".to_owned();
    };
    let scopes = match &status.scopes {
        Some(scopes) if scopes.is_empty() => "no scopes".to_owned(),
        Some(scopes) => format!("scopes {}", scopes.join(", ")),
        None => "a token that does not report its permissions".to_owned(),
    };
    let lead = format!("Your GitHub token signs in as {login}, with {scopes}.");
    let standing = match (status.state.as_str(), status.refused_reason.as_deref()) {
        ("usable", _) => "yw can use it.",
        ("refused", Some("missing_permission")) => {
            "GitHub said it may not do what yw asked, so yw does not use it: give it the permission (gh auth refresh -s repo,project) and run yw tracker token set again."
        }
        ("refused", _) => {
            "GitHub refused it, so yw does not use it: store a new one with yw tracker token set."
        }
        _ => {
            "It was stored under another key of the server and cannot be read: set it again with yw tracker token set."
        }
    };
    format!("{lead} {standing}")
}

#[cfg(test)]
mod tests;
