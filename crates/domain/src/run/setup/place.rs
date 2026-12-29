//! Which field of a setup something is said of, so that a page can say it beside that field.

use std::fmt::Display;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::text::{plain_line, string_value};

/// The two agents of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunRole {
    /// The one that does the work.
    Implementer,
    /// The one that reviews it.
    Reviewer,
}

impl RunRole {
    /// Its name in run settings.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Implementer => "implementer",
            Self::Reviewer => "reviewer",
        }
    }
}

/// What is set of an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentField {
    /// Its program.
    Program,
    /// Its model.
    Model,
    /// How much it reasons.
    Effort,
}

impl AgentField {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Program => "program",
            Self::Model => "model",
            Self::Effort => "effort",
        }
    }
}

/// A field of a wanted setup, by the names that lead to it with dots between them, such as
/// `profiles.0.reviewer.model` for the first profile of the list.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SetupPlace(String);

/// Why a text leads to no field of a setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "a field of a setup is named by 1 to 60 lowercase letters, digits, '_' and dots between them"
)]
pub struct SetupPlaceError;

impl SetupPlace {
    /// The longest place, in characters.
    pub const MAX_CHARS: usize = 60;

    /// Parses a place.
    ///
    /// # Errors
    /// [`SetupPlaceError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, SetupPlaceError> {
        let known = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
        let named = |name: &str| !name.is_empty() && name.chars().all(known);
        if text.len() <= Self::MAX_CHARS && text.split('.').all(named) {
            Ok(Self(text.to_owned()))
        } else {
            Err(SetupPlaceError)
        }
    }

    /// The list of profiles.
    pub fn profiles() -> Self {
        Self("profiles".to_owned())
    }

    /// The profile at `index` of the list.
    pub fn profile(index: usize) -> Self {
        Self(format!("profiles.{index}"))
    }

    /// The name of the profile at `index` of the list.
    pub fn profile_name(index: usize) -> Self {
        Self(format!("profiles.{index}.name"))
    }

    /// The agent of `role`, of the profile at `index` of the list or of every run that names none.
    pub fn role(index: Option<usize>, role: RunRole) -> Self {
        let role = role.as_str();
        Self(index.map_or_else(
            || role.to_owned(),
            |index| format!("profiles.{index}.{role}"),
        ))
    }

    /// What `field` is of this agent.
    #[must_use]
    pub fn of(self, field: AgentField) -> Self {
        Self(format!("{}.{}", self.0, field.as_str()))
    }

    /// The pipeline.
    pub fn pipeline() -> Self {
        Self("pipeline".to_owned())
    }

    /// The branch the work begins from.
    pub fn base() -> Self {
        Self("base".to_owned())
    }

    /// What branches begin with.
    pub fn branch_prefix() -> Self {
        Self("branch_prefix".to_owned())
    }

    /// Which template a pull request fills.
    pub fn template() -> Self {
        Self("pull_request.template".to_owned())
    }

    /// The text of the person's own template.
    pub fn own_template() -> Self {
        Self("pull_request.own_template".to_owned())
    }
}

string_value!(SetupPlace, SetupPlaceError);

/// A field that cannot be as it was wanted.
#[derive(Debug, Clone, PartialEq, Eq, Error, Serialize, Deserialize)]
#[error("{why}")]
pub struct FieldRefused {
    /// The field.
    pub field: SetupPlace,
    /// Why not, for the person who wanted it.
    pub why: String,
}

impl FieldRefused {
    /// The refusal of `field` for the reason that `why` says, on one line.
    pub fn new(field: SetupPlace, why: &impl Display) -> Self {
        let why = plain_line(&why.to_string());
        Self { field, why }
    }
}
