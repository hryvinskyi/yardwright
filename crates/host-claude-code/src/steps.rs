//! What Claude Code prints while it works, read as the steps of its agent and of the helpers it
//! starts.
//!
//! A helper's lines carry its id, and the call that started it. Its start and its end are lines of
//! the program's own, so the call itself and its answer are no steps. The call that hands over the
//! closing answer is none either.
//!
//! The first line tells how each tool server stands. One that the agent was given and that did not
//! connect is told as a call that failed, since the program goes on without it and says no more. That
//! the program shortened the conversation is told as a call of its own too.
//!
//! A call that was not permitted has a line that says so before its answer, unless a hook refused it:
//! then only the answer tells.

use std::collections::HashMap;
use std::mem;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use yw_run::step::{
    FileChange, HelperEnd, Plan, PlanEntry, PlanState, Refusal, RunStepBody, StepId, StepLine,
    StepText, ToolKind,
};
use yw_run::tools::{ToolServer, ToolServerName};
use yw_run::{AgentKind, StepReader, ToldStep};

use crate::ClaudeCode;
use crate::refusals::{Reason, refusal};

#[cfg(test)]
mod tests;

/// A tool Claude Code brings along.
struct Tool {
    name: &'static str,
    does: ToolKind,
    /// The field of its input that says what it is called for.
    field: &'static str,
}

const TOOLS: [Tool; 14] = [
    tool("Bash", ToolKind::Run, "command"),
    tool("PowerShell", ToolKind::Run, "command"),
    tool("Read", ToolKind::Read, "file_path"),
    tool("LSP", ToolKind::Read, "filePath"),
    tool("Grep", ToolKind::Search, "pattern"),
    tool("Glob", ToolKind::Search, "pattern"),
    tool("ToolSearch", ToolKind::Search, "query"),
    tool("Edit", ToolKind::Edit, "file_path"),
    tool("MultiEdit", ToolKind::Edit, "file_path"),
    tool("Write", ToolKind::Edit, "file_path"),
    tool("NotebookEdit", ToolKind::Edit, "notebook_path"),
    tool("WebFetch", ToolKind::Web, "url"),
    tool("WebSearch", ToolKind::Web, "query"),
    tool("Skill", ToolKind::Other, "skill"),
];

const fn tool(name: &'static str, does: ToolKind, field: &'static str) -> Tool {
    Tool { name, does, field }
}

/// The tools that start a helper.
const HELPERS: [&str; 2] = ["Agent", "Task"];

/// The tool that hands over the closing answer.
const CLOSING: &str = "StructuredOutput";

/// The tool an agent writes its plan with.
const PLAN: &str = "TodoWrite";

/// How a tool server stands that the agent can use, as far as the program knows: one that is `pending`
/// may still connect, or does so at the first call of a tool that is known from before.
const IN_REACH: [&str; 2] = ["connected", "pending"];

/// One line. Lines and fields nothing here reads are ignored.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Line {
    System(Notice),
    Assistant(Turn),
    User(Turn),
    #[serde(other)]
    Other,
}

/// What the program says itself.
#[derive(Deserialize)]
#[serde(tag = "subtype", rename_all = "snake_case")]
enum Notice {
    Init {
        cwd: PathBuf,
        /// The tool servers, each with its name and how it stands. One that the program could not
        /// make sense of is not among them.
        #[serde(default)]
        mcp_servers: Value,
    },
    TaskStarted {
        task_id: StepId,
        tool_use_id: Option<StepId>,
        /// Absent for a command that runs in the background.
        subagent_type: Option<String>,
        #[serde(default)]
        description: String,
        #[serde(default)]
        prompt: String,
    },
    TaskNotification {
        task_id: StepId,
        status: String,
        #[serde(default)]
        summary: String,
    },
    /// The conversation was shortened to make room.
    CompactBoundary {
        uuid: StepId,
        #[serde(default)]
        compact_metadata: Value,
    },
    PermissionDenied {
        tool_use_id: StepId,
        decision_reason_type: Option<Reason>,
    },
    #[serde(other)]
    Other,
}

/// A message to or from an agent.
#[derive(Deserialize)]
struct Turn {
    message: Message,
    /// The call that started the helper the message is of.
    parent_tool_use_id: Option<StepId>,
    agent_id: Option<StepId>,
    thinking_duration_ms: Option<u64>,
    #[serde(default)]
    tool_use_result: Value,
    #[serde(default)]
    tool_result_meta: Value,
}

#[derive(Deserialize)]
struct Message {
    /// A list of blocks; a text alone in a message of the program's own.
    content: Value,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Block {
    Text {
        text: String,
    },
    Thinking {
        #[serde(default)]
        thinking: String,
    },
    ToolUse {
        id: StepId,
        name: String,
        #[serde(default)]
        input: Value,
    },
    ToolResult {
        tool_use_id: StepId,
        #[serde(default)]
        content: Value,
        is_error: Option<bool>,
    },
    #[serde(other)]
    Other,
}

/// A call that was not answered yet.
struct Call {
    agent: Option<StepId>,
    name: String,
    input: Value,
    /// Why the program said that it is refused.
    denied: Option<Reason>,
}

impl Call {
    /// The tool it called, when that is one of the program's own.
    fn tool(&self) -> Option<&'static Tool> {
        TOOLS.iter().find(|tool| tool.name == self.name)
    }

    /// What is known of its refusal; `None` when it was not refused. `failure` is what the agent was
    /// told when it failed. A refusal by a hook does not say whose hook it was.
    fn refused(&self, failure: Option<&str>) -> Option<Refusal> {
        if let Some(reason) = self.denied {
            let command = text_of(&self.input, "command");
            return Some(refusal(reason, &self.name, command));
        }
        let by_hook = format!("PreToolUse:{} hook error: ", self.name);
        failure?.starts_with(&by_hook).then_some(Refusal::Unknown)
    }
}

/// How a call ended.
struct Ended {
    failed: bool,
    refused: Option<Refusal>,
    content: String,
    /// What the program knows of it beside what it told the agent; not printed for a helper's call.
    result: Value,
    meta: Value,
}

/// The reader of one start of Claude Code.
pub struct Steps {
    /// Where the agent works, in each spelling the program may print.
    tree: Vec<PathBuf>,
    calls: HashMap<StepId, Call>,
    /// The helper each call started.
    started: HashMap<StepId, StepId>,
    /// Who started each helper.
    callers: HashMap<StepId, Option<StepId>>,
    /// The tool servers the agent was given, but for those told of already.
    servers: Vec<ToolServerName>,
}

impl Steps {
    /// Reads the output of an agent that works in `tree` and was given `tool_servers`.
    pub fn in_tree(tree: &Path, tool_servers: &[ToolServer]) -> Self {
        Self {
            tree: vec![tree.to_owned()],
            calls: HashMap::new(),
            started: HashMap::new(),
            callers: HashMap::new(),
            servers: tool_servers.iter().map(|one| one.name.clone()).collect(),
        }
    }

    /// The steps that tell of the servers of the agent that it cannot use by what the program says of
    /// `all` of its servers. The program says it again whenever it wakes the agent, so each is told of
    /// once.
    fn not_reached(&mut self, all: &Value) -> Vec<ToldStep> {
        let is_in_reach = |server: &ToolServerName| {
            all.as_array().into_iter().flatten().any(|one| {
                text_of(one, "name") == Some(server.as_str())
                    && text_of(one, "status").is_some_and(|status| IN_REACH.contains(&status))
            })
        };
        let (in_reach, missing) = mem::take(&mut self.servers)
            .into_iter()
            .partition::<Vec<_>, _>(is_in_reach);
        self.servers = in_reach;
        let steps = missing.iter().filter_map(unreached).flatten();
        steps.map(|body| ToldStep { agent: None, body }).collect()
    }

    fn notice(&mut self, notice: Notice) -> Vec<ToldStep> {
        match notice {
            Notice::Init { cwd, mcp_servers } => {
                self.tree.push(cwd);
                self.not_reached(&mcp_servers)
            }
            Notice::TaskStarted {
                task_id,
                tool_use_id,
                subagent_type: Some(role),
                description,
                prompt,
            } => {
                let caller = tool_use_id
                    .as_ref()
                    .and_then(|call| self.calls.get(call))
                    .and_then(|call| call.agent.clone());
                if let Some(call) = &tool_use_id {
                    self.started.insert(call.clone(), task_id.clone());
                }
                self.callers.insert(task_id.clone(), caller.clone());
                let title = StepLine::of(&description).or_else(|| StepLine::of(&prompt));
                told(
                    caller,
                    StepLine::of(&role).zip(title).map(|(role, title)| {
                        RunStepBody::HelperStarted {
                            helper: task_id,
                            call: tool_use_id,
                            role,
                            title,
                            task: StepText::of(&prompt),
                        }
                    }),
                )
            }
            Notice::TaskNotification {
                task_id,
                status,
                summary,
            } => match self.callers.get(&task_id) {
                None => Vec::new(),
                Some(caller) => told(
                    caller.clone(),
                    Some(RunStepBody::HelperEnded {
                        helper: task_id,
                        state: match status.as_str() {
                            "completed" => HelperEnd::Done,
                            "failed" => HelperEnd::Failed,
                            _ => HelperEnd::Stopped,
                        },
                        summary: StepText::said(&summary),
                    }),
                ),
            },
            Notice::CompactBoundary {
                uuid,
                compact_metadata,
            } => {
                let steps = shortened(uuid, &compact_metadata).into_iter().flatten();
                steps.map(|body| ToldStep { agent: None, body }).collect()
            }
            Notice::PermissionDenied {
                tool_use_id,
                decision_reason_type,
            } => {
                if let Some(call) = self.calls.get_mut(&tool_use_id) {
                    call.denied = Some(decision_reason_type.unwrap_or(Reason::Other));
                }
                Vec::new()
            }
            Notice::TaskStarted { .. } | Notice::Other => Vec::new(),
        }
    }

    /// Whose message `turn` is.
    fn agent_of(&self, turn: &Turn) -> Option<StepId> {
        let call = turn.parent_tool_use_id.as_ref()?;
        let named = turn.agent_id.as_ref().or_else(|| self.started.get(call));
        Some(named.unwrap_or(call).clone())
    }

    fn said(&mut self, turn: Turn) -> Vec<ToldStep> {
        let agent = self.agent_of(&turn);
        let took_ms = turn.thinking_duration_ms;
        blocks(turn.message.content)
            .filter_map(|block| match block {
                Block::Text { text } => {
                    StepText::said(&text).map(|text| RunStepBody::Said { text, review: None })
                }
                Block::Thinking { thinking } => {
                    let text = StepText::said(&thinking);
                    (text.is_some() || took_ms.is_some())
                        .then_some(RunStepBody::Thought { text, took_ms })
                }
                Block::ToolUse { id, name, input } => {
                    let call = Call {
                        agent: agent.clone(),
                        name,
                        input,
                        denied: None,
                    };
                    let step = self.called(&id, &call);
                    self.calls.insert(id, call);
                    step
                }
                Block::ToolResult { .. } | Block::Other => None,
            })
            .map(|body| ToldStep {
                agent: agent.clone(),
                body,
            })
            .collect()
    }

    /// The step a call makes when it is made.
    fn called(&self, id: &StepId, call: &Call) -> Option<RunStepBody> {
        match call.name.as_str() {
            CLOSING => None,
            PLAN => planned(&call.input),
            name if HELPERS.contains(&name) => None,
            _ => self.plain_call(id, call),
        }
    }

    fn plain_call(&self, id: &StepId, call: &Call) -> Option<RunStepBody> {
        let tool = StepLine::of(&call.name)?;
        let known = call.tool();
        let does = known.map_or(ToolKind::Other, |known| known.does);
        let asked = known
            .and_then(|known| text_of(&call.input, known.field))
            .or_else(|| text_of(&call.input, "description"));
        let title = asked.and_then(|asked| match does {
            ToolKind::Read | ToolKind::Edit => StepLine::of(&self.short_path(asked)),
            ToolKind::Search | ToolKind::Run | ToolKind::Web | ToolKind::Other => {
                StepLine::of(asked)
            }
        });
        let input = match does {
            ToolKind::Run => asked
                .filter(|asked| title.as_ref().is_none_or(|title| title.as_str() != *asked))
                .map(StepText::of),
            ToolKind::Other => given(&call.input),
            ToolKind::Read | ToolKind::Search | ToolKind::Edit | ToolKind::Web => None,
        };
        Some(RunStepBody::Called {
            call: id.clone(),
            title: title.unwrap_or_else(|| tool.clone()),
            tool,
            does,
            input,
        })
    }

    fn answered(&mut self, turn: Turn) -> Vec<ToldStep> {
        let agent = self.agent_of(&turn);
        let Turn {
            message,
            tool_use_result,
            tool_result_meta,
            ..
        } = turn;
        let mut steps = Vec::new();
        for block in blocks(message.content) {
            let Block::ToolResult {
                tool_use_id: id,
                content,
                is_error,
            } = block
            else {
                continue;
            };
            let Some(call) = self.calls.remove(&id) else {
                continue;
            };
            let failed = is_error == Some(true);
            let content = words(&content);
            let ended = Ended {
                failed,
                refused: call.refused(failed.then_some(&content)),
                content,
                result: tool_use_result.clone(),
                meta: tool_result_meta.clone(),
            };
            steps.extend(
                self.ended(id, &call, &ended)
                    .into_iter()
                    .map(|body| ToldStep {
                        agent: agent.clone(),
                        body,
                    }),
            );
        }
        steps
    }

    /// The steps a call makes when it is answered.
    fn ended(&self, id: StepId, call: &Call, ended: &Ended) -> Vec<RunStepBody> {
        match call.name.as_str() {
            CLOSING | PLAN => Vec::new(),
            name if HELPERS.contains(&name) => {
                if ended.failed && !self.started.contains_key(&id) {
                    let refused = self.plain_call(&id, call);
                    refused
                        .into_iter()
                        .chain([answer(id, call, ended)])
                        .collect()
                } else {
                    Vec::new()
                }
            }
            _ => vec![
                self.edited(&id, call, ended)
                    .unwrap_or_else(|| answer(id, call, ended)),
            ],
        }
    }

    /// The change a call made to a file; `None` when it made none.
    fn edited(&self, id: &StepId, call: &Call, ended: &Ended) -> Option<RunStepBody> {
        let tool = call.tool()?;
        if tool.does != ToolKind::Edit || ended.failed {
            return None;
        }
        let made = [
            text_of(&ended.result, "type"),
            ended.meta.pointer("/0/write_kind").and_then(Value::as_str),
        ];
        let change = if made.contains(&Some("create")) {
            FileChange::Added
        } else {
            FileChange::Changed
        };
        Some(RunStepBody::Edited {
            call: Some(id.clone()),
            path: StepLine::of(&self.short_path(text_of(&call.input, tool.field)?))?,
            change,
            diff: diff(&call.input, &ended.result, change)
                .as_deref()
                .map(StepText::of),
        })
    }

    /// `path` from the top of the agent's tree, or as it is when it lies elsewhere.
    fn short_path(&self, path: &str) -> String {
        let whole = Path::new(path);
        self.tree
            .iter()
            .find_map(|top| whole.strip_prefix(top).ok())
            .unwrap_or(whole)
            .display()
            .to_string()
    }
}

impl StepReader for Steps {
    fn read(&mut self, line: &str) -> Vec<ToldStep> {
        match serde_json::from_str(line) {
            Ok(Line::System(notice)) => self.notice(notice),
            Ok(Line::Assistant(turn)) => self.said(turn),
            Ok(Line::User(turn)) => self.answered(turn),
            Ok(Line::Other) | Err(_) => Vec::new(),
        }
    }
}

/// What the names of all tools of `server` begin with, which is also the rule that allows them.
pub(crate) fn tools_of(server: &ToolServerName) -> String {
    format!("mcp__{server}")
}

/// The call and its failure that tell of a `server` that did not connect. What the program says of the
/// reason is left out: it can hold an address or the value of a variable.
fn unreached(server: &ToolServerName) -> Option<[RunStepBody; 2]> {
    let tool = tools_of(server);
    let call = StepId::parse(&tool).ok()?;
    let title = format!("Connect the tool server {server}");
    let output = "The tool server did not connect. The agent works on without its tools.";
    done_by_itself(call, &tool, &title, true, output)
}

/// The call and its answer that tell that the program shortened the conversation, with the `sizes` it
/// names. It may leave out how much is left.
fn shortened(call: StepId, sizes: &Value) -> Option<[RunStepBody; 2]> {
    let size = |field: &str| sizes.get(field).and_then(Value::as_u64);
    let output = match (size("pre_tokens"), size("post_tokens")) {
        (Some(before), Some(after)) => {
            format!("It held about {before} tokens and now holds about {after}.")
        }
        (Some(before), None) => format!("It held about {before} tokens."),
        (None, _) => "The program did not say how much it held.".to_owned(),
    };
    let title = "Shortened the conversation to make room";
    done_by_itself(call, ClaudeCode.name(), title, false, &output)
}

/// Something the program did without its agent, as a call of `tool` and its answer.
fn done_by_itself(
    call: StepId,
    tool: &str,
    title: &str,
    failed: bool,
    output: &str,
) -> Option<[RunStepBody; 2]> {
    let called = RunStepBody::Called {
        call: call.clone(),
        tool: StepLine::of(tool)?,
        does: ToolKind::Other,
        title: StepLine::of(title)?,
        input: None,
    };
    let answered = RunStepBody::Answered {
        call,
        failed,
        exit: None,
        refused: None,
        output: StepText::of(output),
    };
    Some([called, answered])
}

fn told(agent: Option<StepId>, body: Option<RunStepBody>) -> Vec<ToldStep> {
    body.map(|body| ToldStep { agent, body })
        .into_iter()
        .collect()
}

/// The blocks of a message that can be read.
fn blocks(content: Value) -> impl Iterator<Item = Block> {
    let blocks = match content {
        Value::Array(blocks) => blocks,
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_) => {
            Vec::new()
        }
    };
    blocks
        .into_iter()
        .filter_map(|block| serde_json::from_value(block).ok())
}

fn text_of<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field).and_then(Value::as_str)
}

/// The words of an answer, which is a text or a list of blocks.
fn words(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|block| text_of(block, "text"))
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Object(_) => String::new(),
    }
}

/// What a tool was given, as a person reads it; `None` when it was given nothing.
fn given(input: &Value) -> Option<StepText> {
    let some = input.as_object().is_some_and(|fields| !fields.is_empty());
    some.then(|| serde_json::to_string_pretty(input).ok())
        .flatten()
        .map(|text| StepText::of(&text))
}

/// The plan a call wrote.
fn planned(input: &Value) -> Option<RunStepBody> {
    let entries = input.get("todos")?.as_array()?;
    let entries = entries.iter().filter_map(|entry| {
        Some(PlanEntry {
            text: StepLine::of(text_of(entry, "content")?)?,
            state: match text_of(entry, "status") {
                Some("completed") => PlanState::Done,
                Some("in_progress") => PlanState::Doing,
                _ => PlanState::Waiting,
            },
        })
    });
    Plan::of(entries).map(|entries| RunStepBody::Planned { entries })
}

/// The end of a call that changed no file.
fn answer(id: StepId, call: &Call, ended: &Ended) -> RunStepBody {
    let (exit, content) = exit_status(ended);
    let output = match call.tool().map(|tool| tool.does) {
        Some(ToolKind::Run) if !ended.failed => {
            printed(&ended.result).unwrap_or_else(|| StepText::of(content))
        }
        Some(ToolKind::Read) if !ended.failed => StepText::glance(content),
        _ => StepText::of(content),
    };
    RunStepBody::Answered {
        call: id,
        failed: ended.failed,
        exit,
        refused: ended.refused,
        output,
    }
}

/// The status a failed command exited with, which its answer begins with, and the rest of the
/// answer.
fn exit_status(ended: &Ended) -> (Option<i32>, &str) {
    let content = ended.content.as_str();
    let status = || {
        let (first, rest) = content.split_once('\n').unwrap_or((content, ""));
        let status = first.strip_prefix("Exit code ")?.parse().ok()?;
        Some((status, rest))
    };
    match status() {
        Some((status, rest)) if ended.failed => (Some(status), rest),
        _ => {
            let error = content
                .strip_prefix("<tool_use_error>")
                .and_then(|rest| rest.strip_suffix("</tool_use_error>"));
            (None, error.unwrap_or(content))
        }
    }
}

/// What a command printed. The program keeps a long output in a file of its own and tells its
/// beginning and its size.
fn printed(result: &Value) -> Option<StepText> {
    let output = [text_of(result, "stdout")?, text_of(result, "stderr")?]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    Some(
        match result.get("persistedOutputSize").and_then(Value::as_u64) {
            Some(whole) => StepText::beginning(&output, whole),
            None => StepText::of(&output),
        },
    )
}

/// The lines a call changed: as the program tells them, or as the agent asked for them.
fn diff(input: &Value, result: &Value, change: FileChange) -> Option<String> {
    let hunks = result.get("structuredPatch").and_then(Value::as_array);
    match hunks {
        Some(hunks) if !hunks.is_empty() => Some(hunks.iter().map(hunk).collect()),
        _ => asked_for(input, change),
    }
}

fn hunk(hunk: &Value) -> String {
    let number = |field: &str| hunk.get(field).and_then(Value::as_u64).unwrap_or_default();
    let lines = hunk.get("lines").and_then(Value::as_array);
    let mut text = format!(
        "@@ -{},{} +{},{} @@\n",
        number("oldStart"),
        number("oldLines"),
        number("newStart"),
        number("newLines")
    );
    for line in lines.into_iter().flatten().filter_map(Value::as_str) {
        text.push_str(line);
        text.push('\n');
    }
    text
}

fn asked_for(input: &Value, change: FileChange) -> Option<String> {
    let marked = |mark: char, field: &str| -> Option<String> {
        let lines = text_of(input, field)?.lines();
        Some(lines.map(|line| format!("{mark}{line}\n")).collect())
    };
    match change {
        FileChange::Added => marked('+', "content"),
        FileChange::Changed | FileChange::Deleted => {
            Some(marked('-', "old_string")? + &marked('+', "new_string")?)
        }
    }
}
