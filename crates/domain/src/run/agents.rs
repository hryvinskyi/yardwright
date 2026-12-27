//! The agents a run works with, as the run settings of a machine name them: one for each of its two
//! roles, and named profiles that put others in their place when a run starts.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::RunReason;
use crate::text::{has_control, hides_or_breaks, is_slug, string_value};

/// The name of a profile: the agents that a machine's run settings describe under it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProfileName(String);

/// Why a text names no profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "a profile's name is 1 to 40 lowercase letters, digits, '-' and '_', and begins with a letter or a digit"
)]
pub struct ProfileNameError;

impl ProfileName {
    /// The longest name, in characters.
    pub const MAX_CHARS: usize = 40;

    /// Parses a name.
    ///
    /// # Errors
    /// [`ProfileNameError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, ProfileNameError> {
        if is_slug(text, Self::MAX_CHARS, &['-', '_']) {
            Ok(Self(text.to_owned()))
        } else {
            Err(ProfileNameError)
        }
    }
}

string_value!(ProfileName, ProfileNameError);

/// The name of an agent's program, as a person reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct AgentProgramName(String);

/// Why a text names no program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a program's name is one line of 1 to 40 characters")]
pub struct AgentProgramNameError;

impl AgentProgramName {
    /// The longest name, in characters.
    pub const MAX_CHARS: usize = 40;

    /// Parses a name, trimming whitespace at both ends.
    ///
    /// # Errors
    /// [`AgentProgramNameError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, AgentProgramNameError> {
        let text = text.trim();
        let shown = !has_control(text) && !text.chars().any(hides_or_breaks);
        if !text.is_empty() && shown && text.chars().count() <= Self::MAX_CHARS {
            Ok(Self(text.to_owned()))
        } else {
            Err(AgentProgramNameError)
        }
    }
}

string_value!(AgentProgramName, AgentProgramNameError);

/// What names a model or a level of reasoning. It begins with a letter or a digit, so no command
/// takes it for an option.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct AgentWord(String);

/// Why a text names no model and no level of reasoning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "it is 1 to 200 letters, digits and the characters - . _ / :, and begins with a letter or a digit"
)]
pub struct AgentWordError;

impl AgentWord {
    /// The longest word, in characters.
    pub const MAX_CHARS: usize = 200;

    /// Parses a word.
    ///
    /// # Errors
    /// [`AgentWordError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, AgentWordError> {
        let known = |c: char| c.is_ascii_alphanumeric() || "-._/:".contains(c);
        let begins = text.starts_with(|c: char| c.is_ascii_alphanumeric());
        if begins && text.len() <= Self::MAX_CHARS && text.chars().all(known) {
            Ok(Self(text.to_owned()))
        } else {
            Err(AgentWordError)
        }
    }
}

string_value!(AgentWord, AgentWordError);

/// An agent of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunAgent {
    /// The program it runs in.
    pub program: AgentProgramName,
    /// The model it is told to use; `None` for the program's own choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<AgentWord>,
    /// How much it is told to reason; `None` for the program's own choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<AgentWord>,
}

/// Who works in the two roles of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunAgents {
    /// The one that does the work.
    pub implementer: RunAgent,
    /// Who reviews it.
    pub reviewer: Reviewer,
}

/// Who reviews the work of the runs a machine can start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reviewer {
    /// This one, where the order of a run's steps has a review.
    Ready(RunAgent),
    /// Nobody: no run there has a review.
    Unneeded,
    /// Nobody, and why: only the runs without a review can start there.
    Unready(RunReason),
}

/// What a machine says of the agents a run would get there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentChoice {
    /// A run can work with them.
    Ready(RunAgents),
    /// None can, and why.
    Unready(RunReason),
}

/// The profiles a machine names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    try_from = "BTreeMap<ProfileName, AgentChoice>",
    into = "BTreeMap<ProfileName, AgentChoice>"
)]
pub struct Profiles(BTreeMap<ProfileName, AgentChoice>);

/// Why a list is not the profiles of a machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a machine names 20 profiles at most")]
pub struct ProfilesError;

impl Profiles {
    /// The most profiles a machine names.
    pub const MAX: usize = 20;

    /// The profiles of these names.
    ///
    /// # Errors
    /// [`ProfilesError`] for more than [`Self::MAX`].
    pub fn new(profiles: BTreeMap<ProfileName, AgentChoice>) -> Result<Self, ProfilesError> {
        if profiles.len() > Self::MAX {
            return Err(ProfilesError);
        }
        Ok(Self(profiles))
    }

    /// Every profile, by its name.
    pub const fn all(&self) -> &BTreeMap<ProfileName, AgentChoice> {
        &self.0
    }
}

impl TryFrom<BTreeMap<ProfileName, AgentChoice>> for Profiles {
    type Error = ProfilesError;

    fn try_from(profiles: BTreeMap<ProfileName, AgentChoice>) -> Result<Self, Self::Error> {
        Self::new(profiles)
    }
}

impl From<Profiles> for BTreeMap<ProfileName, AgentChoice> {
    fn from(profiles: Profiles) -> Self {
        profiles.0
    }
}

/// The agents a machine has its runs work with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineAgents {
    /// Those a run gets that names no profile.
    pub usual: AgentChoice,
    /// Those a run can be given in their place.
    #[serde(default)]
    pub profiles: Profiles,
}
