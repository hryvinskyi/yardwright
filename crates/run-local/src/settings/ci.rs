//! How a run waits for the forge's checks: the `[run.ci]` table.

use serde::{Deserialize, Serialize};
use time::Duration;

use yw_domain::commit::CommitSha;
use yw_domain::settings::parse_duration;

use super::SettingsError;

/// How a run waits for the forge's checks, and what it does once they accept the commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CiSettings {
    /// How long one published commit is waited for.
    pub timeout: Duration,
    /// How often the forge is asked.
    pub every: Duration,
    /// The checks that must have accepted the commit, beside every other that started.
    pub required: Vec<String>,
    /// The checks whose refusal is a person's to settle, because its cause lies outside the work.
    #[serde(default)]
    pub person: Vec<String>,
    /// Whether the base is brought into the pull request when nothing but `person` refuses the
    /// commit and the base's newest commit shows that the cause is mended there.
    #[serde(default)]
    pub bring_in_base: bool,
    /// How many times refused and cancelled checks run again on a commit before a refusal goes to
    /// the agent, and a check that was cut off to the person.
    pub reruns: u32,
    /// What is said on the pull request, once for each accepted commit.
    pub comment: Option<CiComment>,
}

impl CiSettings {
    /// How long one wait can last: once the base was brought in, the commit made of the two is
    /// waited for as long as the published one.
    pub fn longest_wait(&self) -> Duration {
        self.timeout * if self.bring_in_base { 2 } else { 1 }
    }
}

/// A comment for an accepted commit, one line, naming the commit where it says `{commit}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CiComment(String);

impl CiComment {
    const COMMIT: &str = "{commit}";

    /// The comment as `head` gets it.
    pub fn on(&self, head: &CommitSha) -> String {
        self.0.replace(Self::COMMIT, head.as_str())
    }
}

impl TryFrom<String> for CiComment {
    type Error = SettingsError;

    fn try_from(text: String) -> Result<Self, SettingsError> {
        let named = text.contains(Self::COMMIT);
        let braces = text.replace(Self::COMMIT, "");
        if !named
            || text.trim() != text
            || text.chars().any(char::is_control)
            || braces.contains(['{', '}'])
        {
            return Err(SettingsError::Ci(
                "comment is one line that names the commit as {commit}",
            ));
        }
        Ok(Self(text))
    }
}

impl From<CiComment> for String {
    fn from(comment: CiComment) -> Self {
        comment.0
    }
}

/// How a run waits for GitHub's checks on the commit it published.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CiTable {
    /// How long one commit is waited for. `2h` when not set.
    timeout: Option<String>,
    /// How often GitHub is asked. `30s` when not set.
    every: Option<String>,
    /// The checks that must have accepted the commit, beside every other that started.
    #[serde(default)]
    required: Vec<String>,
    /// The checks whose refusal is yours to settle, never the agent's.
    #[serde(default)]
    person: Vec<String>,
    /// Whether the base is brought into the pull request when only checks of `person` refuse the commit
    /// and the newest commit of the base passes them. It needs a name in `person`, and Git 2.41 or newer.
    #[serde(default)]
    bring_in_base: bool,
    /// How many times refused and cancelled jobs run again on one commit. 0 when not set.
    #[serde(default)]
    reruns: u32,
    /// What is said on the pull request once for each accepted commit: one line that names the commit as
    /// `{commit}`. Nothing when not set.
    comment: Option<String>,
}

impl CiTable {
    pub(super) fn parse(self) -> Result<CiSettings, SettingsError> {
        let positive = |text: Option<String>, otherwise, why| {
            text.map_or(Ok(otherwise), |text| {
                parse_duration(&text)
                    .ok()
                    .filter(|time| *time > Duration::ZERO)
                    .ok_or(SettingsError::Ci(why))
            })
        };
        let mut named = self.required.iter().chain(&self.person);
        if named.any(|name| name.trim().is_empty()) {
            return Err(SettingsError::Ci(
                "every check in required and person has a name",
            ));
        }
        if self.bring_in_base && self.person.is_empty() {
            return Err(SettingsError::Ci(
                "bring_in_base answers the refusals of the checks in person, and there is none",
            ));
        }
        Ok(CiSettings {
            timeout: positive(
                self.timeout,
                Duration::hours(2),
                "timeout is a duration like '90m'",
            )?,
            every: positive(
                self.every,
                Duration::seconds(30),
                "every is a duration like '30s'",
            )?,
            required: self.required,
            person: self.person,
            bring_in_base: self.bring_in_base,
            reruns: self.reruns,
            comment: self.comment.map(CiComment::try_from).transpose()?,
        })
    }
}
