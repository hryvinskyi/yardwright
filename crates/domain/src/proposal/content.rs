//! What is proposed: the candidate as it was checked, the way it is published, and the way back.

use std::collections::BTreeMap;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

use super::left_out::LeftOut;
use super::words::{CandidateDigest, ProposalWords, ProposedName, ProposedSetting, WayDigest};
use crate::commit::CommitSha;
use crate::item::ExternalRef;
use crate::paths::RelPath;
use crate::recipient::RecipientName;
use crate::run::foreign_line::ForeignLine;
use crate::session::HostName;
use crate::text::hides_or_breaks;

/// All that somebody approves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedCandidate {
    /// What tells the candidate from every other.
    pub candidate: CandidateDigest,
    /// What the project calls the scenario it was made by.
    pub name: ProposedName,
    /// Who gets it.
    pub recipient: RecipientName,
    /// What its changes were joined onto.
    pub base: ProposedBase,
    /// The commit that holds all changes.
    #[serde(deserialize_with = "crate::commit::read_full")]
    pub commit: CommitSha,
    /// The changes, in the order in which they were joined.
    pub changes: Vec<ProposedChange>,
    /// How it was checked.
    pub check: ProposedCheck,
    /// How it is published.
    pub way: WayToPublish,
    /// How the version before it is brought back, in the project's words.
    pub way_back: Option<ProposalWords>,
    /// What does not come back with the version before it, and what a person has to do then.
    pub by_hand: Vec<ByHand>,
    /// What it lacks of the version that was published to the recipient before it, when the two were
    /// compared.
    pub leaves_out: Option<LeftOut>,
}

/// What the changes of a candidate were joined onto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedBase {
    /// What it is called.
    pub name: ProposedName,
    /// The commit that this name stood for.
    #[serde(deserialize_with = "crate::commit::read_full")]
    pub commit: CommitSha,
}

/// A change of a candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedChange {
    /// What the project calls it.
    pub name: ProposedName,
    /// The commit that brings it.
    #[serde(deserialize_with = "crate::commit::read_full")]
    pub revision: CommitSha,
    /// What it is about. It may be empty.
    pub title: ForeignLine,
    /// The work item it was made for, when it has a name outside this server.
    #[serde(default, deserialize_with = "read_item")]
    pub item: Option<ExternalRef>,
    /// How many commits it adds.
    pub adds: u32,
}

/// The check that a candidate passed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedCheck {
    /// What the commands are called that judged it.
    pub by: Vec<ProposedName>,
    /// When it passed.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// On which machine.
    #[serde(deserialize_with = "read_host")]
    pub host: HostName,
}

/// Reads the reference of a work item that whoever decides sees whole.
fn read_item<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<ExternalRef>, D::Error> {
    let item = Option::<ExternalRef>::deserialize(deserializer)?;
    let is_hidden = |item: &ExternalRef| item.value().contains(hides_or_breaks);
    if item.as_ref().is_some_and(is_hidden) {
        return Err(D::Error::custom(
            "the reference of an item in a proposal holds no hidden character",
        ));
    }
    Ok(item)
}

/// Reads the name of a machine that whoever decides sees whole.
fn read_host<'de, D: Deserializer<'de>>(deserializer: D) -> Result<HostName, D::Error> {
    let name = String::deserialize(deserializer)?;
    HostName::parse_seen(&name).map_err(D::Error::custom)
}

/// The program that publishes a candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WayToPublish {
    /// What it calls itself.
    pub program: ProposedName,
    /// Its version.
    pub version: ProposedName,
    /// What it is set to, by the names of its settings.
    pub settings: BTreeMap<ProposedName, ProposedSetting>,
    /// The variables that it gets from the terminal of whoever publishes, without their values.
    pub variables: Vec<ProposedName>,
    /// What tells it, with its settings and the names of its variables, from every other.
    pub digest: WayDigest,
}

/// Files whose change an older version does not take back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByHand {
    /// What a person has to do.
    pub what: ProposalWords,
    /// The files.
    pub files: Vec<ByHandFile>,
    /// How many more there are.
    pub more: u32,
}

/// A file of a change that an older version does not take back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByHandFile {
    /// Where it lies.
    pub path: RelPath,
    /// The change it belongs to.
    pub change: ProposedName,
}

/// Why something is no proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum NotAProposal {
    /// Nothing would go out.
    #[error("it holds no change")]
    NoChanges,
    /// Nothing would be known of it.
    #[error("it names no check that it passed")]
    NoChecks,
    /// It holds too many changes.
    #[error("it holds more than {} changes", ProposedCandidate::MOST_CHANGES)]
    TooManyChanges,
    /// It names too many checks.
    #[error("it names more than {} checks", ProposedCandidate::MOST_CHECKS)]
    TooManyChecks,
    /// The program that publishes it takes too much.
    #[error(
        "the program that publishes it takes more than {} settings and variables",
        ProposedCandidate::MOST_SETTINGS
    )]
    TooManySettings,
    /// It names too much that is done by hand.
    #[error(
        "it names more than {} files, or more than {} things to do, for the way back",
        ProposedCandidate::MOST_FILES,
        ProposedCandidate::MOST_BY_HAND
    )]
    TooMuchByHand,
    /// It names too much that it lacks.
    #[error(
        "it names more than {} changes of the version before it that it lacks",
        ProposedCandidate::MOST_CHANGES
    )]
    TooMuchLeftOut,
}

/// A part of a proposal by which two of them differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposedPart {
    /// The candidate itself.
    Candidate,
    /// Who gets it.
    Recipient,
    /// The commit that the changes are joined onto.
    Base,
    /// The changes, their revisions or their order.
    Changes,
    /// The commit that holds all changes.
    Commit,
    /// The program that publishes it, with its settings.
    Way,
    /// What is said of the way back.
    WayBack,
}

impl ProposedPart {
    /// What it is called.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Candidate => "candidate",
            Self::Recipient => "recipient",
            Self::Base => "base",
            Self::Changes => "list of changes",
            Self::Commit => "joined commit",
            Self::Way => "way to publish",
            Self::WayBack => "way back",
        }
    }
}

impl ProposedCandidate {
    /// The most changes.
    pub const MOST_CHANGES: usize = 500;
    /// The most checks that are named.
    pub const MOST_CHECKS: usize = 100;
    /// The most settings and variables of the program that publishes it, together.
    pub const MOST_SETTINGS: usize = 100;
    /// The most things to do by hand.
    pub const MOST_BY_HAND: usize = 20;
    /// The most files that are named for them.
    pub const MOST_FILES: usize = 100;

    /// Whether it holds enough to be approved and no more than a proposal does.
    pub(super) fn holds(&self) -> Result<(), NotAProposal> {
        let files: usize = self.by_hand.iter().map(|one| one.files.len()).sum();
        if self.changes.is_empty() {
            Err(NotAProposal::NoChanges)
        } else if self.changes.len() > Self::MOST_CHANGES {
            Err(NotAProposal::TooManyChanges)
        } else if self.check.by.is_empty() {
            Err(NotAProposal::NoChecks)
        } else if self.check.by.len() > Self::MOST_CHECKS {
            Err(NotAProposal::TooManyChecks)
        } else if self.way.settings.len() + self.way.variables.len() > Self::MOST_SETTINGS {
            Err(NotAProposal::TooManySettings)
        } else if self.by_hand.len() > Self::MOST_BY_HAND || files > Self::MOST_FILES {
            Err(NotAProposal::TooMuchByHand)
        } else if self.leaves_out.as_ref().is_some_and(LeftOut::is_too_much) {
            Err(NotAProposal::TooMuchLeftOut)
        } else {
            Ok(())
        }
    }

    /// The parts in which `other` is not what this one is. Titles, items and names that only tell a person
    /// more make no difference, nor do the machine that checked it and what it lacks of the version before:
    /// that changes nothing of what goes out.
    pub fn differs_from(&self, other: &Self) -> Vec<ProposedPart> {
        let joined = |one: &Self| -> Vec<(ProposedName, CommitSha)> {
            let changes = one.changes.iter();
            let joined = changes.map(|change| (change.name.clone(), change.revision.clone()));
            joined.collect()
        };
        let parts = [
            (ProposedPart::Candidate, self.candidate == other.candidate),
            (ProposedPart::Recipient, self.recipient == other.recipient),
            (ProposedPart::Base, self.base.commit == other.base.commit),
            (ProposedPart::Changes, joined(self) == joined(other)),
            (ProposedPart::Commit, self.commit == other.commit),
            (ProposedPart::Way, self.way == other.way),
            (
                ProposedPart::WayBack,
                self.way_back == other.way_back && self.by_hand == other.by_hand,
            ),
        ];
        let differing = parts.into_iter().filter(|(_, is_same)| !is_same);
        differing.map(|(part, _)| part).collect()
    }
}
