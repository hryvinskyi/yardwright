//! `yw secret`: names secrets, asks for runs that use them, and shows the rules and the journal.
//!
//! The host process does all of it. These commands send one request over its socket and print the
//! answer, with no checkout, sign-in or server. **None of them reads, takes or prints a value**: the
//! one who types them may be the agent it is kept from.

mod client;
mod platform;
mod request;
mod text;

use std::collections::HashMap;
use std::io::{self, ErrorKind, Write};
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};

use yw_secret::model::{
    ChainState, ItemLabel, OperationKey, ProcessId, RunId, RunRequest, SecretName, shown,
};
use yw_secret::wire::{
    Answer, CheckAnswer, ErrorCode, LogAnswer, Problem, Request, RunAnswer, RunOutput,
    SummaryAnswer,
};

use crate::cli::{SecretCommand, SecretLogArgs, SecretRulesCommand, SecretRunArgs, SecretUseArgs};
use crate::failure::Failure;
use crate::hosts;
use crate::output::{Printer, escaped_json};
use client::{Notice, Patience, Shut, Unanswered};
use platform::SocketDoor;
use text::GUIDE;

/// How long a command tries to get its request to the host process.
const PATIENCE: Patience = Patience {
    trying: Duration::from_secs(2),
    pause: Duration::from_millis(100),
    greeting: Duration::from_secs(5),
};

/// How long a run may take before it is said what it waits for. The host process does not say whether
/// it asks the person, and a run that a rule covers is mostly over by then.
const BEFORE_WAITING: Duration = Duration::from_secs(1);

/// What to do when no answer came to a request that changes nothing.
const ASK_AGAIN: &str = "Ask again.";

/// Runs a command of `yw secret`.
///
/// # Errors
/// The command's [`Failure`].
pub fn run(
    command: SecretCommand,
    env: &HashMap<String, String>,
    printer: Printer,
) -> Result<(), Failure> {
    if !cfg!(target_os = "macos") {
        return Err(Failure::config(
            "needs_macos",
            "yw secret needs macOS: its vault is in the keychain, and its windows are opened there.",
        ));
    }
    let home = env.get("HOME").map(PathBuf::from);
    let home = home.filter(|home| home.is_absolute()).ok_or_else(|| {
        Failure::config("no_home", "Set HOME to your home directory, and ask again.")
    })?;
    let secrets = Secrets {
        door: SocketDoor::under(&home),
        env,
        printer,
    };
    match command {
        SecretCommand::List => secrets.list(),
        SecretCommand::Set(args) => secrets.set(args.name),
        SecretCommand::Check(args) => secrets.check(args),
        SecretCommand::Run(args) => secrets.run(args),
        SecretCommand::Rules(SecretRulesCommand::List) => secrets.rules(),
        SecretCommand::Rules(SecretRulesCommand::Revoke(args)) => secrets.revoke(args.key),
        SecretCommand::Log(SecretLogArgs {
            open: Some(run), ..
        }) => secrets.open(run),
        SecretCommand::Log(SecretLogArgs {
            item: Some(item), ..
        }) => secrets.summary(item),
        SecretCommand::Log(_) => secrets.log(),
    }
}

/// The commands, over the way to the host process.
struct Secrets<'a> {
    door: SocketDoor,
    env: &'a HashMap<String, String>,
    printer: Printer,
}

impl Secrets<'_> {
    fn list(&self) -> Result<(), Failure> {
        let Answer::Secrets { names } = self.ask(&Request::List, None, ASK_AGAIN)? else {
            return Err(no_answer(ASK_AGAIN));
        };
        if names.is_empty() {
            self.printer
                .note("No secret is set. yw secret set <name> opens the window in which one is.");
        }
        self.show(&json!({ "names": names }), || {
            let names: Vec<_> = names.iter().map(SecretName::as_str).collect();
            names.join("\n")
        })
    }

    fn set(&self, name: SecretName) -> Result<(), Failure> {
        let unknown = "Nobody knows here whether the value was stored: yw secret log shows it.";
        if platform::is_something_piped_in() {
            self.printer
                .note("What is piped in was not read: a value is only typed in the window.");
        }
        let say = || {
            self.printer.note(&format!(
                "Type the value of {name} in the window of yw-secretd. It opens once nothing else waits for your answer."
            ));
        };
        let notice = Notice {
            after: Duration::ZERO,
            say: &say,
        };
        let request = Request::Set { name: name.clone() };
        let Answer::Set { rules_ended } = self.ask(&request, Some(notice), unknown)? else {
            return Err(no_answer(unknown));
        };
        self.show(&json!({ "name": name, "rules_ended": rules_ended }), || {
            match rules_ended {
                0 => format!("{name} is set."),
                1 => format!("{name} is set. 1 rule that named it ended, so its next run is approved again."),
                count => format!(
                    "{name} is set. {count} rules that named it ended, so their next runs are approved again."
                ),
            }
        })
    }

    fn check(&self, args: SecretUseArgs) -> Result<(), Failure> {
        let request = Request::Check(request::of(args, self.asker())?);
        let Answer::Check(verdict) = self.ask(&request, None, ASK_AGAIN)? else {
            return Err(no_answer(ASK_AGAIN));
        };
        match verdict {
            CheckAnswer::RunsUnasked { key } => self
                .show(&json!({ "verdict": "runs_unasked", "key": key }), || {
                    format!("It would run without asking: the rule {key} covers it.")
                }),
            CheckAnswer::WouldAsk => self.show(&json!({ "verdict": "would_ask" }), || {
                "The person would be asked.".to_owned()
            }),
            CheckAnswer::CannotRun(problem) => {
                let verdict = json!({ "verdict": "cannot_run", "error": problem });
                self.show(&verdict, String::new)?;
                Err(failed(&problem).after_answer())
            }
        }
    }

    fn run(&self, args: SecretRunArgs) -> Result<(), Failure> {
        let unknown = "Nobody knows here whether the program ran: look at yw secret log before you run it again.";
        let request = Request::Run(RunRequest {
            request: request::of(args.request, self.asker())?,
            reason: args.reason,
            item: args.item,
        });
        if platform::is_something_piped_in() {
            self.printer
                .note("What is piped in is not passed on: the program gets no input.");
        }
        let say = || {
            self.printer.note(
                "Waiting: the person has to approve the run in a window of yw-secretd, which opens once nothing else waits for an answer, or the program is still at work.",
            );
        };
        let notice = Notice {
            after: BEFORE_WAITING,
            say: &say,
        };
        let Answer::Run(ran) = self.ask(&request, Some(notice), unknown)? else {
            return Err(no_answer(unknown));
        };
        let outcome = text::outcome(&ran);
        if let Err(failure) = self.hand_over(&ran) {
            self.printer.note(&outcome);
            return Err(failure.after_answer());
        }
        match text::status(ran.ended) {
            0 => {
                self.printer.note(&outcome);
                Ok(())
            }
            status => Err(Failure::passed(status, outcome)),
        }
    }

    /// Gives the output that came back, each stream to its own and byte for byte, or the whole answer as
    /// data.
    fn hand_over(&self, ran: &RunAnswer) -> Result<(), Failure> {
        if self.printer.is_json() {
            return self.show(&json!(ran), String::new);
        }
        let RunOutput::Returned(output) = &ran.output else {
            return Ok(());
        };
        let written = write(&output.stdout.bytes.0);
        let said = &output.stderr.bytes.0;
        let mut stderr = io::stderr().lock();
        // Where standard error takes nothing there is nowhere to say so.
        let _ = stderr.write_all(said);
        if said.last().is_some_and(|last| *last != b'\n') {
            let _ = stderr.write_all(b"\n");
        }
        written
    }

    fn rules(&self) -> Result<(), Failure> {
        let Answer::Rules { rules } = self.ask(&Request::Rules, None, ASK_AGAIN)? else {
            return Err(no_answer(ASK_AGAIN));
        };
        if rules.is_empty() {
            self.printer
                .note("There is no rule: the person is asked about every run.");
        }
        self.show(&json!({ "rules": rules }), || {
            let rules: Vec<_> = rules.iter().map(text::rule).collect();
            rules.join("\n\n")
        })
    }

    fn revoke(&self, key: OperationKey) -> Result<(), Failure> {
        let unknown = "Nobody knows here whether the rule ended: yw secret rules list shows it.";
        let Answer::Revoked = self.ask(&Request::Revoke { key }, None, unknown)? else {
            return Err(no_answer(unknown));
        };
        self.show(&json!({ "revoked": key }), || {
            format!("The rule {key} ended, so its next run is approved again.")
        })
    }

    fn log(&self) -> Result<(), Failure> {
        let Answer::Log(log) = self.ask(&Request::Log, None, ASK_AGAIN)? else {
            return Err(no_answer(ASK_AGAIN));
        };
        let LogAnswer {
            entries,
            left_out,
            chain,
        } = &log;
        if *left_out > 0 {
            self.printer
                .note(&format!("{left_out} older entries are left out."));
        }
        self.show(&json!(log), || {
            let entries: Vec<_> = entries.iter().map(text::entry).collect();
            entries.join("\n")
        })?;
        self.judge(*chain)
    }

    fn summary(&self, item: ItemLabel) -> Result<(), Failure> {
        let request = Request::Summary { item };
        let Answer::Summary(answer) = self.ask(&request, None, ASK_AGAIN)? else {
            return Err(no_answer(ASK_AGAIN));
        };
        let SummaryAnswer { summary, chain, .. } = &answer;
        let data = json!({ "counts": summary.counts, "keys": summary.keys, "chain": chain });
        self.show(&data, || text::summary(&answer))?;
        self.judge(*chain)
    }

    /// Says what is wrong with a journal that was shown, if anything is.
    fn judge(&self, chain: ChainState) -> Result<(), Failure> {
        match chain {
            ChainState::Holds => Ok(()),
            ChainState::Torn { line } => {
                self.printer.note(&format!(
                    "Line {line} of the journal was not written to its end, as after a crash."
                ));
                Ok(())
            }
            ChainState::Broken { line } => Err(Failure::refused(
                "journal_broken",
                format!(
                    "The journal was changed at line {line} by something other than the host process. Nothing from there on is shown. {GUIDE} says what to do."
                ),
            )
            .after_answer()),
        }
    }

    fn open(&self, run: RunId) -> Result<(), Failure> {
        let say = || {
            self.printer
                .note("The output opens in a window of yw-secretd, once nothing else waits for an answer and the person authenticated.");
        };
        let notice = Notice {
            after: Duration::ZERO,
            say: &say,
        };
        let request = Request::OpenOutput { run };
        let Answer::OutputShown = self.ask(&request, Some(notice), ASK_AGAIN)? else {
            return Err(no_answer(ASK_AGAIN));
        };
        self.show(&json!({ "opened": run }), || {
            format!("The output of the run {run} was shown to the person.")
        })
    }

    /// The process a rule for this task would be tied to.
    fn asker(&self) -> Option<ProcessId> {
        request::asker(&hosts::registry(), |name| self.env.get(name).cloned())
    }

    /// The answer to `request`. `unknown` says what to do when none came.
    fn ask(
        &self,
        request: &Request,
        notice: Option<Notice<'_>>,
        unknown: &str,
    ) -> Result<Answer, Failure> {
        match client::ask(&self.door, PATIENCE, request, notice) {
            Ok(Answer::Failed(problem)) | Err(Unanswered::NotTaken(problem)) => {
                Err(failed(&problem))
            }
            Ok(answer) => Ok(answer),
            Err(Unanswered::NoHost(shut)) => Err(no_host(&shut)),
            Err(Unanswered::Unheard) => Err(no_answer(unknown)),
        }
    }

    /// Prints an answer: `data` with `--json`, and otherwise what `human` writes, if anything.
    fn show(&self, data: &Value, human: impl FnOnce() -> String) -> Result<(), Failure> {
        let mut text = if self.printer.is_json() {
            escaped_json(&format!("{data:#}"))
        } else {
            human()
        };
        if !text.is_empty() {
            text.push('\n');
        }
        write(text.as_bytes())
    }
}

/// Writes to standard output. A reader that has gone wanted no more of it.
fn write(bytes: &[u8]) -> Result<(), Failure> {
    let mut out = io::stdout().lock();
    match out.write_all(bytes).and_then(|()| out.flush()) {
        Err(error) if error.kind() != ErrorKind::BrokenPipe => Err(Failure::refused(
            "answer_not_written",
            format!("The answer came and could not be written: {error}."),
        )),
        _ => Ok(()),
    }
}

/// The failure for a request the host process did not do.
fn failed(problem: &Problem) -> Failure {
    let code = serde_json::to_value(problem.code).ok();
    let code = code.as_ref().and_then(|code| code.as_str());
    let code = code.unwrap_or("failed");
    let message = text::problem(problem);
    match problem.code {
        ErrorCode::OtherProtocol => Failure::unreachable(code, message),
        ErrorCode::Refused
        | ErrorCode::TimedOut
        | ErrorCode::Withdrawn
        | ErrorCode::PersonUnavailable
        | ErrorCode::Busy
        | ErrorCode::UnknownSecret
        | ErrorCode::UnknownRule
        | ErrorCode::UnknownOutput
        | ErrorCode::UnreadableOutput
        | ErrorCode::CannotBind
        | ErrorCode::Changed
        | ErrorCode::NotStarted
        | ErrorCode::VaultLost
        | ErrorCode::VaultLocked
        | ErrorCode::VaultRefused
        | ErrorCode::VaultDamaged
        | ErrorCode::VaultUnavailable
        | ErrorCode::JournalUnavailable
        | ErrorCode::Malformed
        | ErrorCode::TooLong
        | ErrorCode::Internal => Failure::refused(code, message),
    }
}

/// The failure when nothing that speaks the protocol was found at the socket.
fn no_host(shut: &Shut) -> Failure {
    let install = format!("{GUIDE} says how to install it.");
    match shut {
        Shut::Absent | Shut::Full => Failure::unreachable(
            "no_host_process",
            format!("No host process of yw secret answers on this Mac. {install}"),
        ),
        Shut::Barred => Failure::unreachable(
            "socket_barred",
            "The system does not let this command reach the host process of yw secret. Run it outside a sandbox.",
        ),
        Shut::Untrusted(path) => Failure::unreachable(
            "untrusted_socket",
            format!(
                "Nothing was asked: {} is not closed to everybody but you. {GUIDE} says what to do.",
                shown(path)
            ),
        ),
    }
}

/// The failure when a request was sent and what came of it is not known. `unknown` says what to do.
fn no_answer(unknown: &str) -> Failure {
    Failure::refused(
        "no_answer",
        format!("The host process of yw secret gave no answer that can be read. {unknown}"),
    )
}
