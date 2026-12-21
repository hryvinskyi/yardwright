//! Codex started by a program, with no person at it: an order as `codex exec`, and the JSON events
//! it prints a line each as an answer.
//!
//! The person's own configuration stays in force, since it holds the model and the provider. What it
//! allows is narrowed on the command line: nothing is asked of a person, and the agent's commands
//! run in Codex's sandbox, which writes only in the tree and reaches no network, so an agent can
//! neither push nor call GitHub. A reviewer's sandbox writes nothing.
//!
//! Codex asks for a review's form only from a file, and reports no cost.

use serde::Deserialize;
use serde_json::Value;

use yw_run::{
    AgentProgram, AgentSession, Answer, Argument, Exit, Invocation, Order, REVIEW_SCHEMA, Report,
    Said, Work, read_review,
};

use crate::Codex;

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
    TurnCompleted {},
    #[serde(rename = "turn.failed")]
    TurnFailed { error: Message },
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
                Event::TurnCompleted {} => told.ended = Some(Ok(())),
                Event::TurnFailed { error } => told.ended = Some(Err(inner(&error.message))),
                Event::Error { message } => told.error = Some(inner(&message)),
                Event::ItemCompleted { .. } | Event::Other => {}
            }
        }
        told
    }
}

impl AgentProgram for Codex {
    fn name(&self) -> &'static str {
        "Codex"
    }

    fn command(&self) -> &'static str {
        "codex"
    }

    fn variables(&self) -> &'static [&'static str] {
        &["CODEX_HOME", "CODEX_API_KEY", "OPENAI_API_KEY"]
    }

    fn invocation(&self, order: &Order<'_>) -> Invocation {
        let mut arguments: Vec<Argument> = vec!["exec".into()];
        let sandbox = match order.work {
            Work::Implement { session, .. } => {
                if let Some(session) = session {
                    arguments.extend(["resume".into(), session.id.clone().into()]);
                }
                "sandbox_mode=\"workspace-write\""
            }
            Work::Review => "sandbox_mode=\"read-only\"",
        };
        arguments.extend(["--json", "-c", NEVER_ASK, "-c", sandbox].map(Argument::from));
        if matches!(order.work, Work::Review) {
            arguments.extend([
                "--output-schema".into(),
                Argument::File {
                    name: "review-schema.json",
                    content: REVIEW_SCHEMA.to_owned(),
                },
            ]);
        }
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
            said: said(order, exit, told),
        }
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
        Work::Implement { .. } => Said::Done(Report {
            summary: told.last.unwrap_or_default(),
            assumptions: Vec::new(),
        }),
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

    const IMPLEMENT: Work<'_> = Work::Implement {
        session: None,
        commands: &[],
    };

    fn order(work: Work<'_>) -> Order<'_> {
        Order {
            prompt: "Fix the refund",
            work,
            budget: None,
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

    #[test]
    fn finished_work_is_its_last_words_with_its_thread_and_no_cost() {
        let answer = read(IMPLEMENT, true, include_str!("../unattended/success.jsonl"));
        assert!(
            matches!(answer.said, Said::Done(report) if report.summary.starts_with("Fixed `add()`"))
        );
        assert_eq!(answer.cost, None);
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
        let answer = read(IMPLEMENT, true, include_str!("../unattended/refused.jsonl"));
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
        let invocation = Codex.invocation(&order(Work::Implement {
            session: Some(&session),
            commands: &[],
        }));
        assert_eq!(
            texts(&invocation),
            [
                "exec",
                "resume",
                "t-1",
                "--json",
                "-c",
                "approval_policy=\"never\"",
                "-c",
                "sandbox_mode=\"workspace-write\"",
                "-"
            ]
        );
        assert_eq!(invocation.input, "Fix the refund");
    }

    #[test]
    fn a_reviewer_writes_nothing_and_answers_in_the_reviews_form() {
        let invocation = Codex.invocation(&order(Work::Review));
        assert!(texts(&invocation).contains(&"sandbox_mode=\"read-only\""));
        assert!(invocation.arguments.contains(&Argument::File {
            name: "review-schema.json",
            content: REVIEW_SCHEMA.to_owned(),
        }));
    }
}
