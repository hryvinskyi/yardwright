//! What the agents of a run did, one step at a time: what they said, called, changed and started, and
//! what the run itself noted between them. Steps are only ever added. What a call answered is a step
//! of its own that names the call.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

use super::RunState;
use super::output::OutputNumber;
use super::sessions::SessionNumber;
use super::turns::{FilesWentBack, GoBackTo, ReturnNumber, TurnNumber};
use super::wishes::WordsWish;
use super::words::WordPictures;
use crate::text::{has_control, one_line, string_value};

mod review;
#[cfg(test)]
mod tests;

pub use review::{
    NoReview, OnRequest, ReviewDecision, ReviewFinding, ReviewFindingError, ReviewSaid,
    ReviewSaidError,
};

/// The name a program gives to a call or to a helper of its agent.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct StepId(String);

/// Why a text names nothing in a run's steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("the name of a call or a helper is 1 to 128 visible ASCII characters")]
pub struct StepIdError;

impl StepId {
    /// The longest name, in characters.
    pub const MAX_CHARS: usize = 128;

    /// Parses a name.
    ///
    /// # Errors
    /// [`StepIdError`] for an empty text, one too long, and one with a character that cannot be
    /// seen.
    pub fn parse(text: &str) -> Result<Self, StepIdError> {
        let fits = (1..=Self::MAX_CHARS).contains(&text.len());
        if fits && text.bytes().all(|byte| byte.is_ascii_graphic()) {
            Ok(Self(text.to_owned()))
        } else {
            Err(StepIdError)
        }
    }
}

string_value!(StepId, StepIdError);

/// One line of a step: a tool, a file, a command in short.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct StepLine(String);

/// Why a text is no line of a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a line of a step is one line of 1 to 500 characters")]
pub struct StepLineError;

impl StepLine {
    /// The longest line, in characters.
    pub const MAX_CHARS: usize = 500;

    /// Parses a line.
    ///
    /// # Errors
    /// [`StepLineError`] for a blank text, one too long, and one of more than one line.
    pub fn parse(text: &str) -> Result<Self, StepLineError> {
        let long = text.chars().count() > Self::MAX_CHARS;
        if text.trim().is_empty() || long || has_control(text) {
            return Err(StepLineError);
        }
        Ok(Self(text.to_owned()))
    }

    /// The line `text` makes: its words on one line, cut to the longest a line may be; `None` when
    /// it says nothing.
    pub fn of(text: &str) -> Option<Self> {
        one_line(text, Self::MAX_CHARS).map(Self)
    }
}

string_value!(StepLine, StepLineError);

/// A text of a step: the whole of it, or its beginning and its end when it is long.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "TextFields", into = "TextFields")]
pub struct StepText {
    start: String,
    cut: Option<Cut>,
}

/// What is missing from a text.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Cut {
    left_out: u64,
    end: String,
}

/// Why two parts are no text of a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a step keeps 16 KiB of a text at most, and has an end only when something is left out")]
pub struct StepTextError;

impl StepText {
    /// The most a step keeps of a text, in bytes.
    pub const MAX_BYTES: usize = 16 * 1024;

    /// How much of that is the end of a text that is longer.
    const END_BYTES: usize = 6 * 1024;

    /// The most kept of a text that is only named here, such as a file that was read.
    const GLANCE_BYTES: usize = 2 * 1024;

    /// What a step keeps of `text`.
    pub fn of(text: &str) -> Self {
        if text.len() <= Self::MAX_BYTES {
            return Self::whole(text);
        }
        let start = head(text, Self::MAX_BYTES - Self::END_BYTES);
        let end = tail(text, Self::END_BYTES);
        Self {
            start: start.to_owned(),
            cut: Some(Cut {
                left_out: bytes(text.len() - start.len() - end.len()),
                end: end.to_owned(),
            }),
        }
    }

    /// What a step keeps of what somebody said, without the blank space around it; `None` when they
    /// said nothing.
    pub fn said(text: &str) -> Option<Self> {
        let text = text.trim();
        (!text.is_empty()).then(|| Self::of(text))
    }

    /// What a step keeps of a text of `whole` bytes that begins with `start`, when the rest is not
    /// known.
    pub fn beginning(start: &str, whole: u64) -> Self {
        let kept = head(start, Self::MAX_BYTES);
        Self::without_end(kept, whole.max(bytes(start.len())))
    }

    /// The first lines of `text`, enough to know it by.
    pub fn glance(text: &str) -> Self {
        Self::without_end(head(text, Self::GLANCE_BYTES), bytes(text.len()))
    }

    /// The beginning of the text, which is all of it when nothing was left out.
    pub fn start(&self) -> &str {
        &self.start
    }

    /// How many bytes were left out after the beginning.
    pub fn left_out(&self) -> u64 {
        self.cut.as_ref().map_or(0, |cut| cut.left_out)
    }

    /// The end of the text, after what was left out; empty when the end is not known.
    pub fn end(&self) -> &str {
        self.cut.as_ref().map_or("", |cut| cut.end.as_str())
    }

    /// How much of the text is held, in bytes.
    fn held(&self) -> usize {
        self.start.len() + self.end().len()
    }

    fn whole(text: &str) -> Self {
        Self {
            start: text.to_owned(),
            cut: None,
        }
    }

    fn without_end(kept: &str, whole: u64) -> Self {
        let left_out = whole.saturating_sub(bytes(kept.len()));
        Self {
            start: kept.to_owned(),
            cut: (left_out > 0).then(|| Cut {
                left_out,
                end: String::new(),
            }),
        }
    }
}

/// A length as it travels.
fn bytes(length: usize) -> u64 {
    u64::try_from(length).unwrap_or(u64::MAX)
}

/// The beginning of `text`, `most` bytes at most, up to the end of a line when one ends in its last
/// quarter.
fn head(text: &str, most: usize) -> &str {
    if text.len() <= most {
        return text;
    }
    let kept = text.split_at(text.floor_char_boundary(most)).0;
    match kept.rfind('\n') {
        Some(line) if line >= most - most / 4 => kept.split_at(line + 1).0,
        _ => kept,
    }
}

/// The end of `text`, `most` bytes at most, from the beginning of a line when one begins in its first
/// quarter.
fn tail(text: &str, most: usize) -> &str {
    let left_out = text.ceil_char_boundary(text.len().saturating_sub(most));
    let kept = text.split_at(left_out).1;
    match kept.find('\n') {
        Some(line) if line < most / 4 => kept.split_at(line + 1).1,
        _ => kept,
    }
}

/// A text as it travels.
#[derive(Serialize, Deserialize)]
struct TextFields {
    start: String,
    #[serde(default, skip_serializing_if = "is_nothing")]
    left_out: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    end: String,
}

const fn is_nothing(left_out: &u64) -> bool {
    *left_out == 0
}

impl TryFrom<TextFields> for StepText {
    type Error = StepTextError;

    fn try_from(fields: TextFields) -> Result<Self, Self::Error> {
        let TextFields {
            start,
            left_out,
            end,
        } = fields;
        let long = start.len() + end.len() > Self::MAX_BYTES;
        if long || (left_out == 0 && !end.is_empty()) {
            return Err(StepTextError);
        }
        Ok(Self {
            start,
            cut: (left_out > 0).then_some(Cut { left_out, end }),
        })
    }
}

impl From<StepText> for TextFields {
    fn from(text: StepText) -> Self {
        let (left_out, end) = text
            .cut
            .map_or((0, String::new()), |cut| (cut.left_out, cut.end));
        Self {
            start: text.start,
            left_out,
            end,
        }
    }
}

/// What a tool does, whatever the program calls it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    /// Reads a file.
    Read,
    /// Looks for files or for words in them.
    Search,
    /// Changes a file.
    Edit,
    /// Runs a command.
    Run,
    /// Reads the web.
    Web,
    /// Anything else.
    Other,
}

/// What became of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileChange {
    /// It is new.
    Added,
    /// It holds something else.
    Changed,
    /// It is gone.
    Deleted,
}

/// How far an entry of an agent's plan got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanState {
    /// Not begun.
    Waiting,
    /// At work on it.
    Doing,
    /// Done.
    Done,
}

/// One entry of an agent's plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanEntry {
    /// What is to be done.
    pub text: StepLine,
    /// How far it got.
    pub state: PlanState,
}

/// An agent's plan, as it stands now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<PlanEntry>", into = "Vec<PlanEntry>")]
pub struct Plan(Vec<PlanEntry>);

/// Why a list is no plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a plan has 1 to 50 entries")]
pub struct PlanError;

impl Plan {
    /// The most entries of a plan.
    pub const MAX: usize = 50;

    /// The plan `entries` make, the first ones when there are more than a plan has; `None` when
    /// there are none.
    pub fn of(entries: impl IntoIterator<Item = PlanEntry>) -> Option<Self> {
        Self::try_from(entries.into_iter().take(Self::MAX).collect::<Vec<_>>()).ok()
    }

    /// Every entry, in order.
    pub fn entries(&self) -> &[PlanEntry] {
        &self.0
    }
}

impl TryFrom<Vec<PlanEntry>> for Plan {
    type Error = PlanError;

    fn try_from(entries: Vec<PlanEntry>) -> Result<Self, Self::Error> {
        if (1..=Self::MAX).contains(&entries.len()) {
            Ok(Self(entries))
        } else {
            Err(PlanError)
        }
    }
}

impl From<Plan> for Vec<PlanEntry> {
    fn from(plan: Plan) -> Self {
        plan.0
    }
}

/// How a helper ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HelperEnd {
    /// It answered.
    Done,
    /// It could not do its work.
    Failed,
    /// It was stopped before it answered.
    Stopped,
}

/// What is known of why an agent was not allowed a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// The person who runs it can allow such a call before a run begins.
    CanAllow,
    /// No setting allows it.
    Never,
    /// The agent's program does not tell what refused it.
    Unknown,
}

/// What happened in one step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RunStepBody {
    /// The run came to stand elsewhere.
    Entered {
        /// Where.
        state: RunState,
        /// Which time the agent works on it.
        round: u32,
        /// The program that works in this state, when one does.
        program: Option<StepLine>,
    },
    /// The agent said something.
    Said {
        /// What.
        text: StepText,
        /// What it decided and found, when it said that as the reviewer of the work.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        review: Option<ReviewSaid>,
    },
    /// The agent thought before it went on.
    Thought {
        /// What, when its program tells.
        text: Option<StepText>,
        /// For how long, in milliseconds, when its program tells.
        took_ms: Option<u64>,
    },
    /// The agent wrote its plan, or how far it got with it.
    Planned {
        /// The whole plan.
        entries: Plan,
    },
    /// The agent called a tool.
    Called {
        /// The call.
        call: StepId,
        /// The tool, as the program names it.
        tool: StepLine,
        /// What the tool does.
        does: ToolKind,
        /// What it was called for: the command, the file, the words looked for.
        title: StepLine,
        /// What it was given, when the title does not say it all.
        input: Option<StepText>,
    },
    /// A call ended.
    Answered {
        /// The call.
        call: StepId,
        /// Whether it failed or was refused.
        failed: bool,
        /// The status a command exited with, when the program tells.
        exit: Option<i32>,
        /// Why it was refused, when it was.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        refused: Option<Refusal>,
        /// What it printed or answered.
        output: StepText,
    },
    /// A file was changed.
    Edited {
        /// The call that changed it, which ended with this.
        call: Option<StepId>,
        /// The file, from the top of the run's tree when it is in there.
        path: StepLine,
        /// What became of it.
        change: FileChange,
        /// The lines that changed, when the program tells.
        diff: Option<StepText>,
    },
    /// The agent started a helper, which works on a task of its own.
    HelperStarted {
        /// The helper, as its own steps name it.
        helper: StepId,
        /// The call that started it.
        call: Option<StepId>,
        /// What kind of helper it is.
        role: StepLine,
        /// Its task in short.
        title: StepLine,
        /// Its task.
        task: StepText,
    },
    /// A helper ended.
    HelperEnded {
        /// The helper.
        helper: StepId,
        /// How.
        state: HelperEnd,
        /// What it answered.
        summary: Option<StepText>,
    },
    /// A check of the project ran on the work.
    Checked {
        /// The check.
        name: StepLine,
        /// Whether it ended as it had to.
        passed: bool,
        /// Whether it had to fail for the work to hold.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        had_to_fail: bool,
        /// What it printed.
        output: StepText,
        /// Where all it printed is among the outputs of the run; `None` when it ran elsewhere.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        whole: Option<OutputNumber>,
    },
    /// The agent asked the person who runs it.
    Asked {
        /// Its questions.
        text: StepText,
    },
    /// The person who runs it told the agent something, unasked.
    Told {
        /// What they said.
        text: StepText,
        /// The pictures that went with it.
        #[serde(default, skip_serializing_if = "WordPictures::is_empty")]
        pictures: WordPictures,
        /// What they asked for together with it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wish: Option<WordsWish>,
    },
    /// A review that its person asked for ended without a decision.
    NotReviewed {
        /// Why.
        why: NoReview,
    },
    /// The run went back, and its agent goes on from there. The steps after that place stay.
    WentBack {
        /// The number of this return.
        #[serde(rename = "return")]
        number: ReturnNumber,
        /// Where to.
        to: GoBackTo,
        /// What became of the files.
        files: FilesWentBack,
        /// The beginning of what the agent had answered there; `None` when nothing is kept of it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply: Option<StepText>,
    },
    /// The agent ended before its answer, and the run starts it again.
    CutOff,
    /// Steps before this one were lost: the process that wrote them down ended early.
    Lost,
}

/// One step of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunStep {
    /// Its number in the run, from 1 and one more each time.
    pub seq: u64,
    /// When its machine wrote it down.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// The helper that did it; `None` for the run's own agent and for the run itself.
    pub agent: Option<StepId>,
    /// The session of the run it belongs to; `None` stands for the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionNumber>,
    /// The turn that ended with it; `None` for every other step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<TurnNumber>,
    /// What happened.
    #[serde(flatten)]
    pub body: RunStepBody,
}

impl RunStep {
    /// What a step weighs beside the text it holds, in bytes.
    const FRAME: usize = 64;

    /// The session of the run it belongs to: the first, when it names none.
    pub fn in_session(&self) -> SessionNumber {
        self.session.unwrap_or(SessionNumber::FIRST)
    }

    /// How much of the room for steps it takes, in bytes: the text it holds, and a little for the
    /// step itself.
    pub fn weight(&self) -> u64 {
        bytes(Self::FRAME + self.body.held())
    }
}

impl RunStepBody {
    /// The helper this step says was started or ended.
    pub fn helper(&self) -> Option<&StepId> {
        match self {
            Self::HelperStarted { helper, .. } | Self::HelperEnded { helper, .. } => Some(helper),
            Self::Entered { .. }
            | Self::Said { .. }
            | Self::Thought { .. }
            | Self::Planned { .. }
            | Self::Called { .. }
            | Self::Answered { .. }
            | Self::Edited { .. }
            | Self::Checked { .. }
            | Self::Asked { .. }
            | Self::Told { .. }
            | Self::NotReviewed { .. }
            | Self::WentBack { .. }
            | Self::CutOff
            | Self::Lost => None,
        }
    }

    /// How much text it holds, in bytes.
    fn held(&self) -> usize {
        let some = |text: &Option<StepText>| text.as_ref().map_or(0, StepText::held);
        match self {
            Self::Entered { .. } | Self::NotReviewed { .. } | Self::CutOff | Self::Lost => 0,
            Self::Said { text, review } => {
                text.held() + review.as_ref().map_or(0, ReviewSaid::held)
            }
            Self::Asked { text } => text.held(),
            Self::Told { text, pictures, .. } => text.held() + pictures.held(),
            Self::Thought { text, .. } => some(text),
            Self::Planned { entries } => {
                let lengths = entries
                    .entries()
                    .iter()
                    .map(|entry| entry.text.as_str().len());
                lengths.sum()
            }
            Self::Called { title, input, .. } => title.as_str().len() + some(input),
            Self::Answered { output, .. } => output.held(),
            Self::Edited { path, diff, .. } => path.as_str().len() + some(diff),
            Self::HelperStarted { title, task, .. } => title.as_str().len() + task.held(),
            Self::HelperEnded { summary, .. } => some(summary),
            Self::WentBack { reply, .. } => some(reply),
            Self::Checked { name, output, .. } => name.as_str().len() + output.held(),
        }
    }
}
