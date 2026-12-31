//! What a run asks of an agent's program and what it hears back. Such a program is a pure translation:
//! an order into a command line, and what that command printed into an answer. Starting the command,
//! holding it to its time and ending it are the same for every program and live elsewhere.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::Duration;

use yw_domain::run::agents::{AgentProgramName, AgentWord, RunAgent};
use yw_domain::run::questions::Questions;
use yw_domain::run::sessions::SessionContext;
use yw_domain::run::tools::{AgentVariable, ToolServer};

use crate::limits::Money;
use crate::outcome::Review;
use crate::report::Report;
use crate::steps::{Silent, StepReader};

/// A program that agents are made of, by what a person reads of it and what it can be told.
pub trait AgentKind: Send + Sync {
    /// The program's name, as a person reads it.
    fn name(&self) -> &'static str;

    /// The command that starts it, as it is looked for on the path.
    fn command(&self) -> &'static str;

    /// How much it can be told to reason, from the least; empty for one that cannot be told.
    fn efforts(&self) -> &'static [&'static str] {
        &[]
    }

    /// What an agent in it can be given beside its work.
    fn takes(&self) -> Takes {
        Takes::default()
    }

    /// Whether it tells what the work of its agents cost. No budget stops one that does not.
    fn tells_cost(&self) -> bool {
        true
    }

    /// Validates a profile for this program before any work is started.
    ///
    /// # Errors
    /// A profile option is invalid or unsupported by the program.
    fn validate_profile(&self, profile: &AgentProfile) -> Result<(), ProfileError> {
        profile.validate_effort(self.efforts())?;
        let takes = self.takes();
        if !(takes.environment || profile.environment.is_empty()) {
            return Err(ProfileError::NoEnvironment);
        }
        if !(takes.tool_servers || profile.tool_servers.is_empty()) {
            return Err(ProfileError::NoToolServers);
        }
        Ok(())
    }
}

/// What a program hands on to an agent that works in it; nothing by default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Takes {
    /// Environment variables that the person set for this agent.
    pub environment: bool,
    /// Tool servers.
    pub tool_servers: bool,
}

/// How such a program works with no person at it.
pub trait AgentProgram: AgentKind {
    /// The environment variables it needs beside the ones every command gets: where it keeps its
    /// settings and how it signs in to its provider.
    fn variables(&self) -> &'static [&'static str];

    /// Checks the isolated environment required by this program, if it requires one.
    ///
    /// # Errors
    /// The program requires isolation and the environment could not be verified.
    fn isolation(
        &self,
        _directory: &Path,
        _lookup: &dyn Fn(&str) -> Option<OsString>,
        _timeout: std::time::Duration,
    ) -> Result<Option<AgentIsolation>, AgentIsolationError> {
        Ok(None)
    }

    /// The options that say more of the work, and that older versions of the program do not have. A
    /// program ends at once on an option it does not know, so each is used only when the program's
    /// own help names it.
    fn optional(&self) -> &'static [&'static str] {
        &[]
    }

    /// The command that carries out `order`. `options` are those of [`Self::optional`] the installed
    /// program has.
    fn invocation(&self, order: &Order<'_>, options: &[&'static str]) -> Invocation;

    /// What the command that carried out `order` answered.
    fn read(&self, order: &Order<'_>, exit: &Exit) -> Answer;

    /// A single model explicitly identified by the command's structured output, when available.
    fn reported_model(&self, _exit: &Exit) -> Option<String> {
        None
    }

    /// Reads the steps of an agent that works in `tree` and was given `tool_servers` out of what the
    /// program prints while it works. A server that the program says it did not reach is a call that
    /// failed, since the agent works on without it.
    fn steps(&self, _tree: &Path, _tool_servers: &[ToolServer]) -> Box<dyn StepReader> {
        Box::new(Silent)
    }

    /// What a person does so that the program runs yw's hooks, told when it worked without them.
    fn without_hooks(&self) -> &'static str;
}

/// A checked program and its complete child environment.
pub struct AgentIsolation {
    /// The executable whose capabilities were checked.
    pub program: PathBuf,
    /// Opaque identity for the profile and executables verified before the run.
    pub identity: String,
    /// The only variables the child inherits.
    pub environment: Vec<(String, OsString)>,
    /// Checks that the profile and executable have stayed unchanged during a launch.
    pub unchanged: Box<dyn Fn() -> Result<(), AgentIsolationError>>,
}

/// Why an isolated program cannot be started or its output trusted.
#[derive(Debug, Clone, Copy, Error)]
#[error("isolation could not be verified: {0}")]
pub struct AgentIsolationError(pub &'static str);

/// Optional overrides for one role.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentProfile {
    /// The provider's model identifier.
    pub model: Option<String>,
    /// A level the selected program accepts.
    pub reasoning_effort: Option<String>,
    /// Maximum time for one command in the role.
    pub timeout: Option<Duration>,
    /// The environment variables the agent is given, by their names alone: a profile is kept with the run
    /// and goes into digests, and what a variable holds can be a password.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub environment: BTreeSet<AgentVariable>,
    /// The tool servers the agent is given, in the order the person named them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_servers: Vec<ToolServer>,
}

/// Why an agent's options cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ProfileError {
    /// A model identifier is blank or malformed.
    #[error("model must be a nonempty identifier")]
    Model,
    /// An effort is blank or malformed.
    #[error("reasoning_effort must name a level")]
    Effort,
    /// The program does not accept the requested reasoning effort.
    #[error("reasoning_effort is unsupported by the selected program")]
    UnsupportedEffort,
    /// The timeout is missing a unit, outside the range, or zero.
    #[error("timeout must be a positive duration such as '15m'")]
    Timeout,
    /// The program hands no environment variables of the person's on.
    #[error("environment is unsupported by the selected program")]
    NoEnvironment,
    /// The program is given no tool servers.
    #[error("tool_servers is unsupported by the selected program")]
    NoToolServers,
}

impl AgentProfile {
    /// The program's defaults.
    pub const DEFAULT: Self = Self {
        model: None,
        reasoning_effort: None,
        timeout: None,
        environment: BTreeSet::new(),
        tool_servers: Vec::new(),
    };

    /// Validates the spelling of the options independently of any program.
    ///
    /// # Errors
    /// An override is malformed.
    pub fn validate(&self) -> Result<(), ProfileError> {
        let model = self.model.as_deref();
        if model.is_some_and(|model| AgentWord::parse(model).is_err()) {
            return Err(ProfileError::Model);
        }
        if self.reasoning_effort.as_ref().is_some_and(|effort| {
            effort.is_empty() || !effort.chars().all(|c| c.is_ascii_lowercase())
        }) {
            return Err(ProfileError::Effort);
        }
        if self.timeout.is_some_and(|time| time <= Duration::ZERO) {
            return Err(ProfileError::Timeout);
        }
        Ok(())
    }

    /// The agent of these options in `program`, as others are told of it; `None` when they cannot be
    /// told its names.
    pub fn agent_in(&self, program: &dyn AgentKind) -> Option<RunAgent> {
        let word = |word: Option<&String>| word.map(|word| AgentWord::parse(word)).transpose();
        Some(RunAgent {
            program: AgentProgramName::parse(program.name()).ok()?,
            model: word(self.model.as_ref()).ok()?,
            effort: word(self.reasoning_effort.as_ref()).ok()?,
        })
    }

    /// Validates the options and checks effort against the program's accepted levels.
    ///
    /// # Errors
    /// An override is malformed or its effort is unsupported.
    pub fn validate_effort(&self, supported: &[&str]) -> Result<(), ProfileError> {
        self.validate()?;
        if self
            .reasoning_effort
            .as_deref()
            .is_some_and(|effort| !supported.contains(&effort))
        {
            return Err(ProfileError::UnsupportedEffort);
        }
        Ok(())
    }
}

/// One piece of work for an agent.
#[derive(Debug, Clone, Copy)]
pub struct Order<'a> {
    /// What it is told.
    pub prompt: &'a str,
    /// What kind of work it is.
    pub work: Work<'a>,
    /// What it may cost, for a program that can hold itself to it.
    pub budget: Option<Money>,
    /// Options for the role carrying out the order.
    pub profile: &'a AgentProfile,
    /// The folders outside its tree that it may read, and never change.
    pub readable: &'a [&'a Path],
}

/// The kind of an agent's work, which says what it may do.
#[derive(Debug, Clone, Copy)]
pub enum Work<'a> {
    /// Change the files of the tree it is started in.
    Implement {
        /// The session to go on with; a new one without.
        session: Option<&'a AgentSession>,
        /// The commands it may run, each with any arguments after it.
        commands: &'a [String],
        /// The tool servers it may use, all of their tools without a question. The program of one is
        /// a whole path or a name that is looked for on the path of the environment, never a place in
        /// the tree.
        tool_servers: &'a [ToolServer],
    },
    /// Read the tree, change nothing, and answer in words, as the one who does the work.
    Answer {
        /// The session to go on with; a new one without.
        session: Option<&'a AgentSession>,
    },
    /// Read the tree, change nothing, and answer with a review. Always a new session, so that the
    /// work is read by somebody who did not write it.
    Review,
}

impl Work<'_> {
    /// The session the work goes on with.
    pub const fn session(&self) -> Option<&AgentSession> {
        match self {
            Self::Implement { session, .. } | Self::Answer { session } => *session,
            Self::Review => None,
        }
    }

    /// The tool servers the agent is given. Work that changes nothing has none: what a tool of theirs
    /// does is held to no limit of the agent.
    pub const fn tool_servers(&self) -> &[ToolServer] {
        match self {
            Self::Implement { tool_servers, .. } => tool_servers,
            Self::Answer { .. } | Self::Review => &[],
        }
    }
}

/// A session of an agent's program, which a later order can go on with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSession {
    /// The program's id of it.
    pub id: String,
    /// What the whole session cost so far, where the program says so.
    pub cost: Option<Money>,
}

/// One argument of a command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Argument {
    /// Given as it is.
    Text(String),
    /// The path of a file named `name` that holds `content`, written for the command before it
    /// starts, where only the run keeps files: for a program that reads some of its order only
    /// from a file.
    File {
        /// The file's name.
        name: &'static str,
        /// What it holds.
        content: String,
    },
}

impl From<&str> for Argument {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for Argument {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

/// A command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    /// The program.
    pub program: String,
    /// Its arguments.
    pub arguments: Vec<Argument>,
    /// What it reads on its standard input: the prompt, which can be longer than a command line may
    /// be and is nobody else's to read in the list of processes.
    pub input: String,
}

/// How a command ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exit {
    /// Whether it exited with status 0.
    pub success: bool,
    /// Its standard output.
    pub stdout: String,
    /// Its standard error.
    pub stderr: String,
}

/// What an agent's program answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// The session it worked in; none when it did not get as far as one.
    pub session: Option<AgentSession>,
    /// What this order cost, without what its session had cost before; none when the program does
    /// not say.
    pub cost: Option<Money>,
    /// The command's input and output tokens, with cached input included once.
    pub tokens: Option<u64>,
    /// How large its session is once the command ended; none when the program does not say.
    pub context: Option<SessionContext>,
    /// How many times the program shortened the session during the command to make room.
    pub shortened: u32,
    /// What it said.
    pub said: Said,
}

/// What an agent said at the end of its work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// It finished.
    Done(Report),
    /// It asks the person who runs it before it can go on.
    Asked(Questions),
    /// Its review.
    Reviewed(Review),
    /// It reached the budget of the order.
    OutOfBudget,
    /// It did not do the work; the sentence says why.
    Broken(String),
}
