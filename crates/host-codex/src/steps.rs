//! What Codex prints while it works, read as the steps of its agent.
//!
//! An item of its thread is told of when it starts and again when it is completed. A wrapper of a
//! call (`tool_call`) says nothing of what it called, and Codex tells which files changed but not
//! how. The closing answer is a message like any other but for its form, a JSON object.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use yw_run::step::{
    FileChange, Plan, PlanEntry, PlanState, RunStepBody, StepId, StepLine, StepText, ToolKind,
};
use yw_run::{StepReader, ToldStep};

#[cfg(test)]
mod tests;

/// One event. Events and fields nothing here reads are ignored.
#[derive(Deserialize)]
#[serde(tag = "type")]
enum Event {
    #[serde(rename = "item.started")]
    Started { item: Item },
    #[serde(rename = "item.completed")]
    Completed { item: Item },
    #[serde(rename = "item.updated")]
    Updated { item: Item },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct Item {
    id: StepId,
    #[serde(flatten)]
    what: What,
}

/// What an item of the thread is.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum What {
    AgentMessage {
        text: String,
    },
    Reasoning {
        text: String,
    },
    CommandExecution {
        command: String,
        #[serde(default)]
        aggregated_output: String,
        exit_code: Option<i32>,
        status: Status,
    },
    FileChange {
        changes: Vec<Change>,
        status: Status,
    },
    McpToolCall {
        server: String,
        tool: String,
        #[serde(default)]
        arguments: Value,
        #[serde(default)]
        result: Value,
        #[serde(default)]
        error: Value,
        status: Status,
    },
    WebSearch {
        query: String,
    },
    TodoList {
        items: Vec<Todo>,
    },
    #[serde(other)]
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    InProgress,
    Completed,
    /// Failed, declined, or a word a later version uses for work that was not done.
    #[serde(other)]
    Failed,
}

#[derive(Deserialize)]
struct Change {
    path: String,
    kind: String,
}

#[derive(Deserialize)]
struct Todo {
    text: String,
    #[serde(default)]
    completed: bool,
}

/// The reader of one start of Codex.
pub struct Steps {
    tree: PathBuf,
}

impl Steps {
    /// Reads the output of an agent that works in `tree`.
    pub fn in_tree(tree: &Path) -> Self {
        Self {
            tree: tree.to_owned(),
        }
    }

    fn started(item: Item) -> Vec<RunStepBody> {
        let call = item.id;
        match item.what {
            What::CommandExecution { command, .. } => {
                let command = in_the_shell(&command);
                let title = StepLine::of(&command);
                let whole = title
                    .as_ref()
                    .is_none_or(|title| title.as_str() != command)
                    .then(|| StepText::of(&command));
                called(call, "shell", ToolKind::Run, title, whole)
            }
            What::McpToolCall {
                server,
                tool,
                arguments,
                ..
            } => {
                let given = serde_json::to_string_pretty(&arguments)
                    .ok()
                    .filter(|_| arguments.as_object().is_some_and(|given| !given.is_empty()));
                let given = given.as_deref().map(StepText::of);
                called(call, &server, ToolKind::Other, StepLine::of(&tool), given)
            }
            What::WebSearch { query } => called(
                call,
                "web search",
                ToolKind::Web,
                StepLine::of(&query),
                None,
            ),
            What::TodoList { items } => planned(items),
            What::AgentMessage { .. }
            | What::Reasoning { .. }
            | What::FileChange { .. }
            | What::Other => Vec::new(),
        }
    }

    fn completed(&self, item: Item) -> Vec<RunStepBody> {
        let call = item.id;
        match item.what {
            What::AgentMessage { text } if is_an_object(&text) => Vec::new(),
            What::AgentMessage { text } => StepText::said(&text)
                .map(|text| RunStepBody::Said { text, review: None })
                .into_iter()
                .collect(),
            What::Reasoning { text } => StepText::said(&text)
                .map(|text| RunStepBody::Thought {
                    text: Some(text),
                    took_ms: None,
                })
                .into_iter()
                .collect(),
            What::CommandExecution {
                aggregated_output,
                exit_code,
                status,
                ..
            } => vec![RunStepBody::Answered {
                call,
                failed: status == Status::Failed || exit_code.is_some_and(|exit| exit != 0),
                exit: exit_code,
                refused: None,
                output: StepText::of(&aggregated_output),
            }],
            What::FileChange { changes, status } => changes
                .into_iter()
                .filter(|_| status == Status::Completed)
                .filter_map(|change| self.edited(&change))
                .collect(),
            What::McpToolCall {
                result,
                error,
                status,
                ..
            } => vec![RunStepBody::Answered {
                call,
                failed: status == Status::Failed,
                exit: None,
                refused: None,
                output: StepText::of(&words(&result, &error)),
            }],
            What::WebSearch { .. } => vec![RunStepBody::Answered {
                call,
                failed: false,
                exit: None,
                refused: None,
                output: StepText::of(""),
            }],
            What::TodoList { items } => planned(items),
            What::Other => Vec::new(),
        }
    }

    fn edited(&self, change: &Change) -> Option<RunStepBody> {
        let path = Path::new(&change.path);
        let path = path.strip_prefix(&self.tree).unwrap_or(path);
        Some(RunStepBody::Edited {
            call: None,
            path: StepLine::of(&path.display().to_string())?,
            change: match change.kind.as_str() {
                "add" => FileChange::Added,
                "delete" => FileChange::Deleted,
                _ => FileChange::Changed,
            },
            diff: None,
        })
    }
}

impl StepReader for Steps {
    fn read(&mut self, line: &str) -> Vec<ToldStep> {
        let bodies = match serde_json::from_str(line) {
            Ok(Event::Started { item }) => Self::started(item),
            Ok(Event::Completed { item }) => self.completed(item),
            Ok(Event::Updated {
                item:
                    Item {
                        what: What::TodoList { items },
                        ..
                    },
            }) => planned(items),
            Ok(Event::Updated { .. } | Event::Other) | Err(_) => Vec::new(),
        };
        bodies
            .into_iter()
            .map(|body| ToldStep { agent: None, body })
            .collect()
    }
}

fn called(
    call: StepId,
    tool: &str,
    does: ToolKind,
    title: Option<StepLine>,
    input: Option<StepText>,
) -> Vec<RunStepBody> {
    StepLine::of(tool)
        .map(|tool| RunStepBody::Called {
            call,
            title: title.unwrap_or_else(|| tool.clone()),
            tool,
            does,
            input,
        })
        .into_iter()
        .collect()
}

fn planned(items: Vec<Todo>) -> Vec<RunStepBody> {
    let entries = items.into_iter().filter_map(|item| {
        Some(PlanEntry {
            text: StepLine::of(&item.text)?,
            state: if item.completed {
                PlanState::Done
            } else {
                PlanState::Waiting
            },
        })
    });
    Plan::of(entries)
        .map(|entries| RunStepBody::Planned { entries })
        .into_iter()
        .collect()
}

/// The command a shell was started for, which Codex prints with the shell around it.
fn in_the_shell(command: &str) -> String {
    let quoted = [" -lc ", " -c "].into_iter().find_map(|option| {
        command
            .split_once(option)
            .filter(|(shell, _)| shell.ends_with("sh") && !shell.contains(' '))
            .and_then(|(_, rest)| rest.strip_prefix('\'')?.strip_suffix('\''))
    });
    match quoted {
        Some(quoted) => quoted.replace(r"'\''", "'"),
        None => command.to_owned(),
    }
}

/// What a tool answered: the texts of its result, or the message of its error.
fn words(result: &Value, error: &Value) -> String {
    let texts = result.get("content").and_then(Value::as_array);
    let told = error.get("message").or(Some(error)).and_then(Value::as_str);
    match (told, texts) {
        (Some(told), _) => told.to_owned(),
        (None, Some(texts)) => texts
            .iter()
            .filter_map(|text| text.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        (None, None) => String::new(),
    }
}

fn is_an_object(text: &str) -> bool {
    serde_json::from_str::<Value>(text).is_ok_and(|value| value.is_object())
}
