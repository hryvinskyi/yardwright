//! What Claude Code says of its work as a whole: the line that closes it, how large its session is
//! then, and how often it shortened that session to make room.
//!
//! The size is what the run's own agent read for its last message. How much a model can hold is told
//! only in the closing line, for each model the work used, a helper's too. The output can be tens of
//! megabytes, so a line is parsed only when it holds the word it is looked for by.

use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Value;

use yw_run::Money;
use yw_run::sessions::SessionContext;

#[cfg(test)]
mod tests;

/// The words that the lines read here hold.
const CLOSED: &str = "\"result\"";
const MESSAGE: &str = "\"assistant\"";
const SHORTENED: &str = "\"compact_boundary\"";

/// One line, by what it tells.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Line {
    Result,
    Assistant(Turn),
    System(Notice),
    #[serde(other)]
    Other,
}

/// What the program says itself.
#[derive(Deserialize)]
#[serde(tag = "subtype", rename_all = "snake_case")]
enum Notice {
    CompactBoundary,
    #[serde(other)]
    Other,
}

/// A message of an agent.
#[derive(Deserialize)]
struct Turn {
    message: Value,
    /// The call that started the helper the message is of.
    parent_tool_use_id: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct Usage {
    input_tokens: u64,
    cache_creation_input_tokens: u64,
    cache_read_input_tokens: u64,
    output_tokens: u64,
}

impl Usage {
    /// Everything that was read, whether it came from the cache or not.
    fn input(&self) -> Option<u64> {
        self.input_tokens
            .checked_add(self.cache_creation_input_tokens)?
            .checked_add(self.cache_read_input_tokens)
    }

    fn total(&self) -> Option<u64> {
        self.input()?.checked_add(self.output_tokens)
    }
}

/// The line Claude Code prints at its end. Fields nothing here reads are ignored.
#[derive(Deserialize)]
pub struct Closing {
    pub is_error: bool,
    pub session_id: Option<String>,
    total_cost_usd: Option<f64>,
    usage: Option<Value>,
    /// What each model did, by its name.
    #[serde(rename = "modelUsage", default)]
    models: Value,
    pub terminal_reason: Option<String>,
    pub result: Option<String>,
    pub structured_output: Option<Value>,
    #[serde(default)]
    pub errors: Vec<String>,
}

impl Closing {
    /// The line that closes the work, the last one of its kind: the program prints one each time its
    /// agent stops, and a helper's answer can wake the agent again.
    pub fn of(stdout: &str) -> Option<Self> {
        let (line, _) = telling(stdout, &[CLOSED])
            .rev()
            .find(|(_, line)| matches!(line, Line::Result))?;
        serde_json::from_str(line).ok()
    }

    /// What the whole session cost so far.
    pub fn cost(&self) -> Option<Money> {
        self.total_cost_usd.map(Money::from_dollars)
    }

    /// The tokens this command read and wrote.
    pub fn tokens(&self) -> Option<u64> {
        Usage::deserialize(self.usage.as_ref()?).ok()?.total()
    }

    /// The model that did the work, when it was one alone.
    pub fn model(&self) -> Option<String> {
        let models = self.models.as_object()?;
        if models.len() != 1 {
            return None;
        }
        models.keys().next().cloned()
    }

    /// How large the session is after the work that printed `stdout` and ended with this line. A
    /// session shortened after its agent's last message has a size nobody told.
    pub fn context(&self, stdout: &str) -> Option<SessionContext> {
        let last =
            telling(stdout, &[MESSAGE, SHORTENED])
                .rev()
                .find_map(|(_, line)| match line {
                    Line::Assistant(turn) if turn.parent_tool_use_id.is_none() => {
                        Some(Some(turn.message))
                    }
                    Line::System(Notice::CompactBoundary) => Some(None),
                    Line::Assistant(_)
                    | Line::System(Notice::Other)
                    | Line::Result
                    | Line::Other => None,
                })??;
        let used = Usage::deserialize(last.get("usage")?).ok()?.input()?;
        let window = self.window_of(last.get("model")?.as_str()?)?;
        SessionContext::new(used.into(), window.into()).ok()
    }

    /// How much `model` holds. The program can list one model under two names with a window each; the
    /// message does not say under which of them its agent works, so then nothing is known.
    fn window_of(&self, model: &str) -> Option<u64> {
        let mut windows = self
            .models
            .as_object()?
            .iter()
            .filter(|(name, one)| {
                name.as_str() == model
                    || one.get("canonicalModel").and_then(Value::as_str) == Some(model)
            })
            .map(|(_, one)| one.get("contextWindow").and_then(Value::as_u64));
        let window = windows.next()?;
        windows.all(|other| other == window).then_some(window)?
    }
}

/// How many times the program shortened its session in the work that printed `stdout`.
pub fn times_shortened(stdout: &str) -> u32 {
    let times = telling(stdout, &[SHORTENED])
        .filter(|(_, line)| matches!(line, Line::System(Notice::CompactBoundary)))
        .count();
    u32::try_from(times).unwrap_or(u32::MAX)
}

/// The lines of `stdout` that hold one of `words` and can be read.
fn telling<'a>(
    stdout: &'a str,
    words: &'a [&str],
) -> impl DoubleEndedIterator<Item = (&'a str, Line)> {
    stdout
        .lines()
        .filter(|line| words.iter().any(|word| line.contains(word)))
        .filter_map(|line| Some((line, serde_json::from_str(line).ok()?)))
}
