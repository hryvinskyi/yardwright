//! Codex started by a program, with no person at it: an order as `codex exec`, and the JSON events
//! it prints a line each as an answer.
//!
//! This invocation shape requests workspace-write for implementation, and read-only for an answer
//! in words and for review.
//! An isolated profile is checked by the adapter before selecting or starting the program.
//!
//! Codex asks for a review's form only from a file, and reports no cost.

use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

use yw_run::tools::ToolServer;
use yw_run::{
    AgentKind, AgentProgram, AgentSession, Answer, Argument, Exit, IMPLEMENT_SCHEMA, Invocation,
    Order, REVIEW_SCHEMA, Said, StepReader, Work, read_report, read_review,
};

use crate::Codex;
use crate::steps::Steps;

/// What `codex exec` says nobody need be asked about.
const NEVER_ASK: &str = "approval_policy=\"never\"";

/// One event Codex prints. Events and fields nothing here reads are ignored.
#[derive(Deserialize)]
#[serde(tag = "type")]
enum Event {
    #[serde(rename = "thread.started")]
    ThreadStarted { thread_id: String },
    #[serde(rename = "item.completed")]
    ItemCompleted { item: Item },
    #[serde(rename = "turn.completed")]
    TurnCompleted { usage: Option<Value> },
    #[serde(rename = "turn.failed")]
    TurnFailed {
        error: Message,
        usage: Option<Value>,
    },
    #[serde(rename = "error")]
    Error { message: String },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct Item {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}

#[derive(Deserialize)]
struct Message {
    message: String,
}

#[derive(Deserialize)]
struct Usage {
    input_tokens: u64,
    output_tokens: u64,
}

/// What the events of one command say, read in order.
#[derive(Default)]
struct Told {
    thread: Option<String>,
    /// The agent's last message.
    last: Option<String>,
    /// How the turn ended: `Ok` when it was completed, the error when it failed.
    ended: Option<Result<(), String>>,
    /// The last error Codex printed outside a turn's end.
    error: Option<String>,
    // The total for this command. Cached input and reasoning output are already included.
    tokens: Option<u64>,
}

impl Told {
    fn of(stdout: &str) -> Self {
        let mut told = Self::default();
        for event in stdout
            .lines()
            .filter_map(|line| serde_json::from_str::<Event>(line).ok())
        {
            match event {
                Event::ThreadStarted { thread_id } => told.thread = Some(thread_id),
                Event::ItemCompleted { item } if item.kind == "agent_message" => {
                    told.last = item.text;
                }
                Event::TurnCompleted { usage } => told.end(Ok(()), usage),
                Event::TurnFailed { error, usage } => told.end(Err(inner(&error.message)), usage),
                Event::Error { message } => told.error = Some(inner(&message)),
                Event::ItemCompleted { .. } | Event::Other => {}
            }
        }
        told
    }

    fn end(&mut self, ended: Result<(), String>, usage: Option<Value>) {
        self.ended = Some(ended);
        self.tokens = usage
            .and_then(|usage| serde_json::from_value::<Usage>(usage).ok())
            .and_then(|usage| usage.input_tokens.checked_add(usage.output_tokens));
    }
}

impl AgentKind for Codex {
    fn name(&self) -> &'static str {
        "Codex"
    }

    fn command(&self) -> &'static str {
        "codex"
    }

    fn efforts(&self) -> &'static [&'static str] {
        &["none", "minimal", "low", "medium", "high", "xhigh"]
    }

    fn tells_cost(&self) -> bool {
        false
    }
}

impl AgentProgram for Codex {
    fn variables(&self) -> &'static [&'static str] {
        &[]
    }

    #[cfg(unix)]
    fn isolation(
        &self,
        directory: &Path,
        lookup: &dyn Fn(&str) -> Option<std::ffi::OsString>,
        timeout: std::time::Duration,
    ) -> Result<Option<yw_run::AgentIsolation>, yw_run::AgentIsolationError> {
        crate::isolation::verified(directory, lookup, timeout).map(Some)
    }

    fn invocation(&self, order: &Order<'_>, _options: &[&'static str]) -> Invocation {
        let mut arguments: Vec<Argument> = vec!["exec".into()];
        if let Some(session) = order.work.session() {
            arguments.extend(["resume".into(), session.id.clone().into()]);
        }
        arguments.extend(
            [
                "--json",
                "--strict-config",
                "--ignore-rules",
                "-c",
                NEVER_ASK,
                "-c",
                "sandbox_workspace_write.network_access=false",
                "-c",
                "sandbox_workspace_write.exclude_slash_tmp=true",
                "-c",
                "sandbox_workspace_write.exclude_tmpdir_env_var=true",
                "-c",
                "allow_login_shell=false",
                "-c",
                "shell_environment_policy.exclude=[\"YW_*\",\"CODEX_HOME\"]",
            ]
            .map(Argument::from),
        );
        match order.work {
            Work::Implement {
                session: Some(_), ..
            } => {
                arguments.extend(["-c", "sandbox_mode=\"workspace-write\""].map(Argument::from));
            }
            Work::Implement { session: None, .. } => {
                arguments.extend(["--sandbox", "workspace-write"].map(Argument::from));
            }
            Work::Answer { session: Some(_) } => {
                arguments.extend(["-c", "sandbox_mode=\"read-only\""].map(Argument::from));
            }
            Work::Answer { session: None } | Work::Review => {
                arguments.extend(["--sandbox", "read-only"].map(Argument::from));
            }
        }
        if let Some(model) = &order.profile.model {
            arguments.extend(["--model".into(), model.clone().into()]);
        }
        if let Some(effort) = &order.profile.reasoning_effort {
            arguments.extend([
                "-c".into(),
                format!("model_reasoning_effort={effort:?}").into(),
            ]);
        }
        let (name, schema) = match order.work {
            Work::Implement { .. } | Work::Answer { .. } => {
                ("implement-schema.json", IMPLEMENT_SCHEMA)
            }
            Work::Review => ("review-schema.json", REVIEW_SCHEMA),
        };
        arguments.extend([
            "--output-schema".into(),
            Argument::File {
                name,
                content: schema.to_owned(),
            },
        ]);
        arguments.push("-".into());
        Invocation {
            program: self.command().to_owned(),
            arguments,
            input: order.prompt.to_owned(),
        }
    }

    fn read(&self, order: &Order<'_>, exit: &Exit) -> Answer {
        let told = Told::of(&exit.stdout);
        Answer {
            session: told
                .thread
                .clone()
                .map(|id| AgentSession { id, cost: None }),
            cost: None,
            tokens: told.tokens,
            context: None,
            shortened: 0,
            said: said(order, exit, told),
        }
    }

    /// It says nothing of tool servers, and is given none.
    fn steps(&self, tree: &Path, _tool_servers: &[ToolServer]) -> Box<dyn StepReader> {
        Box::new(Steps::in_tree(tree))
    }

    fn without_hooks(&self) -> &'static str {
        "Codex runs no hook nobody approved, and says nothing of it: start codex once, approve yw's \
         hooks in /hooks, and run the item again."
    }
}

/// What the events say of the work.
fn said(order: &Order<'_>, exit: &Exit, told: Told) -> Said {
    match told.ended {
        Some(Err(why)) => return Said::Broken(format!("Codex stopped with an error: {why}")),
        Some(Ok(())) if exit.success => {}
        Some(Ok(())) | None => {
            let why = told
                .error
                .or_else(|| first_line(&exit.stderr).map(str::to_owned));
            return Said::Broken(match why {
                Some(why) => format!("Codex ended without finishing its work: {why}"),
                None => "Codex ended without finishing its work".to_owned(),
            });
        }
    }
    match order.work {
        Work::Implement { .. } | Work::Answer { .. } => {
            read_report(told.last.as_deref().unwrap_or_default())
                .unwrap_or_else(|error| Said::Broken(error.to_string()))
        }
        Work::Review => match told.last {
            None => Said::Broken("Codex ended its review without a verdict".to_owned()),
            Some(text) => match read_review(&text) {
                Ok(review) => Said::Reviewed(review),
                Err(error) => Said::Broken(error.to_string()),
            },
        },
    }
}

/// The message of an error, which Codex sometimes prints as its provider's whole JSON answer.
fn inner(message: &str) -> String {
    serde_json::from_str::<Value>(message)
        .ok()
        .and_then(|value| {
            value
                .pointer("/error/message")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| message.to_owned())
}

/// The first line of `text` that says something.
fn first_line(text: &str) -> Option<&str> {
    text.lines().map(str::trim).find(|line| !line.is_empty())
}

#[cfg(test)]
mod tests {
    use yw_run::Decision;

    use super::*;
    use yw_run::AgentProfile;

    #[path = "profile_tests.rs"]
    mod profile_tests;

    const IMPLEMENT: Work<'_> = Work::Implement {
        session: None,
        commands: &[],
        tool_servers: &[],
    };

    static NO_OPTIONS: AgentProfile = AgentProfile::DEFAULT;

    fn order(work: Work<'_>) -> Order<'_> {
        Order {
            prompt: "Fix the refund",
            work,
            budget: None,
            profile: &NO_OPTIONS,
            readable: &[],
        }
    }

    fn read(work: Work<'_>, success: bool, stdout: &str) -> Answer {
        Codex.read(
            &order(work),
            &Exit {
                success,
                stdout: stdout.to_owned(),
                stderr: "\nReading prompt from stdin...\n".to_owned(),
            },
        )
    }

    fn with_report(events: &str) -> String {
        events
            .lines()
            .map(|line| {
                let mut event: Value = serde_json::from_str(line).unwrap();
                if event["item"]["type"] == "agent_message" {
                    let report = serde_json::json!({
                        "summary": event["item"]["text"],
                        "questions": [],
                        "assumptions": ["No fee"]
                    });
                    event["item"]["text"] = Value::String(report.to_string());
                }
                event.to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn finished_work_is_its_last_words_with_its_thread_and_no_cost() {
        let answer = read(
            IMPLEMENT,
            true,
            &with_report(include_str!("../unattended/success.jsonl")),
        );
        assert!(
            matches!(answer.said, Said::Done(report) if report.summary.starts_with("Fixed `add()`"))
        );
        assert_eq!(answer.cost, None);
        // It counts the tokens of the command, which say nothing of how large the session is.
        assert!(answer.tokens.is_some());
        assert_eq!((answer.context, answer.shortened), (None, 0));
        assert_eq!(
            answer.session,
            Some(AgentSession {
                id: "00000000-0000-4000-8000-000000000014".to_owned(),
                cost: None
            })
        );
    }

    #[test]
    fn a_refused_command_does_not_end_the_work() {
        let answer = read(
            IMPLEMENT,
            true,
            &with_report(include_str!("../unattended/refused.jsonl")),
        );
        assert!(matches!(answer.said, Said::Done(_)));
    }

    #[test]
    fn a_failed_turn_is_told_by_its_providers_words() {
        let answer = read(
            IMPLEMENT,
            false,
            include_str!("../unattended/no-model.jsonl"),
        );
        assert_eq!(
            answer.said,
            Said::Broken(
                "Codex stopped with an error: The 'no-such-model' model is not supported when \
                 using Codex with a ChatGPT account."
                    .to_owned()
            )
        );
        let schema = read(
            Work::Review,
            false,
            include_str!("../unattended/bad-answer.jsonl"),
        );
        assert!(
            matches!(&schema.said, Said::Broken(why) if why.starts_with("Codex stopped with an error: Invalid schema")),
            "{:?}",
            schema.said
        );
    }

    #[test]
    fn work_ended_before_its_turn_did_is_no_work_done() {
        let answer = read(
            IMPLEMENT,
            false,
            include_str!("../unattended/stopped.jsonl"),
        );
        assert_eq!(
            answer.said,
            Said::Broken(
                "Codex ended without finishing its work: Reading prompt from stdin...".to_owned()
            )
        );
        let nothing = read(IMPLEMENT, true, "");
        assert!(matches!(nothing.said, Said::Broken(_)));
        // Success is a completed turn and exit 0, both.
        let failed = read(
            IMPLEMENT,
            false,
            include_str!("../unattended/success.jsonl"),
        );
        assert!(matches!(failed.said, Said::Broken(_)));
    }

    #[test]
    fn a_review_is_its_last_words_read_as_a_verdict() {
        let answer = read(
            Work::Review,
            true,
            include_str!("../unattended/review.jsonl"),
        );
        let Said::Reviewed(review) = answer.said else {
            panic!("no review: {:?}", answer.said);
        };
        assert_eq!(review.decision(), Decision::Revise);
        assert_eq!(review.findings()[0].file.as_str(), "calc.py");
        let words = read(
            Work::Review,
            true,
            include_str!("../unattended/success.jsonl"),
        );
        assert!(matches!(words.said, Said::Broken(_)));
    }

    fn texts(invocation: &Invocation) -> Vec<&str> {
        invocation
            .arguments
            .iter()
            .map(|argument| match argument {
                Argument::Text(text) => text.as_str(),
                Argument::File { name, .. } => name,
            })
            .collect()
    }

    #[test]
    fn an_agent_writes_only_in_its_tree_and_goes_on_with_its_thread() {
        let session = AgentSession {
            id: "t-1".to_owned(),
            cost: None,
        };
        let invocation = Codex.invocation(
            &order(Work::Implement {
                session: Some(&session),
                commands: &[],
                tool_servers: &[],
            }),
            &[],
        );
        let args = texts(&invocation);
        assert!(args.starts_with(&["exec", "resume", "t-1"]));
        assert!(args.contains(&"approval_policy=\"never\""));
        assert!(args.contains(&"sandbox_mode=\"workspace-write\""));
        assert_eq!(args.last(), Some(&"-"));
        assert_eq!(invocation.input, "Fix the refund");
    }

    #[test]
    fn a_reviewer_writes_nothing_and_answers_in_the_reviews_form() {
        let invocation = Codex.invocation(&order(Work::Review), &[]);
        assert!(
            texts(&invocation)
                .windows(2)
                .any(|args| args == ["--sandbox", "read-only"])
        );
        assert!(invocation.arguments.contains(&Argument::File {
            name: "review-schema.json",
            content: REVIEW_SCHEMA.to_owned(),
        }));
    }

    #[test]
    fn an_agent_that_only_answers_writes_nothing_also_in_a_thread_that_could() {
        let session = AgentSession {
            id: "t-1".to_owned(),
            cost: None,
        };
        for (session, begins, rights) in [
            (None, &["exec", "--json"][..], ["--sandbox", "read-only"]),
            (
                Some(&session),
                &["exec", "resume", "t-1"][..],
                ["-c", "sandbox_mode=\"read-only\""],
            ),
        ] {
            let work = Work::Answer { session };
            let invocation = Codex.invocation(&order(work), &[]);
            let args = texts(&invocation);
            assert!(args.starts_with(begins), "{args:?}");
            assert!(args.windows(2).any(|args| args == rights), "{args:?}");
            assert!(!args.iter().any(|arg| arg.contains("workspace-write")));
            assert!(invocation.arguments.contains(&Argument::File {
                name: "implement-schema.json",
                content: IMPLEMENT_SCHEMA.to_owned(),
            }));
            let events = with_report(include_str!("../unattended/success.jsonl"));
            assert!(matches!(read(work, true, &events).said, Said::Done(_)));
        }
    }
}
