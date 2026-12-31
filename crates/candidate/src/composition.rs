//! A candidate: changes on a base, with what they are checked by and who gets the result.

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use thiserror::Error;

use crate::change::{Change, ChangeName, Needed, Revision};

/// A command of the project, with the name a person knows it by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// What it is called.
    pub name: String,
    /// What the shell is given.
    pub command: String,
    /// How many milliseconds it may take, where it has a limit of its own.
    pub timeout_ms: Option<u64>,
}

/// How a project checks changes that were joined.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Scenario {
    prepare: Vec<Step>,
    checks: Vec<Step>,
    clean: bool,
    variables: BTreeSet<String>,
}

/// Why commands make no scenario.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ScenarioError {
    /// Nothing is checked.
    #[error("no check is named, so nothing would be known of the changes")]
    NoChecks,
    /// Two commands are called the same, so that a failure would not say which of them it was.
    #[error("two commands are called {0}")]
    Twice(String),
}

impl Scenario {
    /// Runs `prepare` and then `checks`, each in its order. The commands see `variables` of whoever starts
    /// them. Before a trial that is `clean` nothing is left of the one before.
    ///
    /// # Errors
    /// [`ScenarioError`].
    pub fn new(
        prepare: Vec<Step>,
        checks: Vec<Step>,
        clean: bool,
        variables: BTreeSet<String>,
    ) -> Result<Self, ScenarioError> {
        if checks.is_empty() {
            return Err(ScenarioError::NoChecks);
        }
        let mut names = BTreeSet::new();
        let steps = prepare.iter().chain(&checks);
        if let Some(twice) = steps
            .map(|step| &step.name)
            .find(|name| !names.insert(*name))
        {
            return Err(ScenarioError::Twice(twice.clone()));
        }
        Ok(Self {
            prepare,
            checks,
            clean,
            variables,
        })
    }

    /// The commands that make a tree ready to be checked.
    pub fn prepare(&self) -> &[Step] {
        &self.prepare
    }

    /// The commands that judge it.
    pub fn checks(&self) -> &[Step] {
        &self.checks
    }

    /// Whether nothing is left of one trial for the next.
    pub fn is_clean(&self) -> bool {
        self.clean
    }

    /// The names of the variables that the commands see.
    pub fn variables(&self) -> &BTreeSet<String> {
        &self.variables
    }
}

/// A change as it is joined.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Joined {
    /// What the project calls it.
    pub name: ChangeName,
    /// The commit that brings it.
    pub revision: Revision,
}

/// Changes of a candidate, by their places in it.
pub(crate) type Places = BTreeSet<usize>;

/// Changes in the order in which they are joined to a base, what they are checked by, and who gets the
/// result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    base: Revision,
    changes: Vec<Joined>,
    scenario: Scenario,
    recipient: String,
    /// For each change, those that it needs, directly or through others.
    needs: Vec<Places>,
}

/// All that makes a candidate this one and no other. Two of them that differ in a field are never the
/// same, so what decides nothing about the result has no field here.
#[derive(Serialize)]
struct Content<'a> {
    format: u32,
    base: &'a Revision,
    changes: &'a [Joined],
    scenario: &'a Scenario,
    recipient: &'a str,
}

impl Candidate {
    /// How changes are joined and what counts as the same candidate. Another way of either is another number.
    const FORMAT: u32 = 1;

    /// The changes of `order` on `base` for `recipient`, checked as `scenario` says.
    pub fn new(base: Revision, order: &[Change], scenario: Scenario, recipient: String) -> Self {
        let changes = order.iter().map(|one| Joined {
            name: one.name.clone(),
            revision: one.revision.clone(),
        });
        Self {
            base,
            changes: changes.collect(),
            scenario,
            recipient,
            needs: needs_of(order),
        }
    }

    /// What it is known by: a digest of its content.
    ///
    /// # Errors
    /// None that a candidate can lead to: its content is texts, numbers and lists of them.
    pub fn id(&self) -> Result<CandidateId, serde_json::Error> {
        let content = serde_json::to_vec(&Content {
            format: Self::FORMAT,
            base: &self.base,
            changes: &self.changes,
            scenario: &self.scenario,
            recipient: &self.recipient,
        })?;
        let digest = Sha256::digest(&content);
        Ok(CandidateId(
            digest.iter().map(|byte| format!("{byte:02x}")).collect(),
        ))
    }

    /// The commit that the changes are joined to.
    pub fn base(&self) -> &Revision {
        &self.base
    }

    /// The changes, in their order.
    pub fn changes(&self) -> &[Joined] {
        &self.changes
    }

    /// How it is checked.
    pub fn scenario(&self) -> &Scenario {
        &self.scenario
    }

    /// Who gets the result.
    pub fn recipient(&self) -> &str {
        &self.recipient
    }

    /// The places of all changes.
    pub(crate) fn all(&self) -> Places {
        (0..self.changes.len()).collect()
    }

    /// The changes at `places`, in their order.
    pub(crate) fn at(&self, places: &Places) -> Vec<Joined> {
        let changes = places.iter().filter_map(|place| self.changes.get(*place));
        changes.cloned().collect()
    }

    /// What the changes at `places` are called.
    pub(crate) fn names(&self, places: &Places) -> Vec<ChangeName> {
        self.at(places).into_iter().map(|one| one.name).collect()
    }

    /// Where the change called `name` stands.
    pub(crate) fn place_of(&self, name: &ChangeName) -> Option<usize> {
        self.changes.iter().position(|one| one.name == *name)
    }

    /// The change at `place` with all that it needs.
    pub(crate) fn with_needs(&self, place: usize) -> Places {
        let needs = self.needs.get(place).into_iter().flatten().copied();
        needs.chain([place]).collect()
    }

    /// The changes at `places` without the one at `place` and those that need it.
    pub(crate) fn without(&self, places: &Places, place: usize) -> Places {
        let stay = places.iter().copied();
        stay.filter(|one| !self.with_needs(*one).contains(&place))
            .collect()
    }

    /// Those at `places` that another one there needs.
    pub(crate) fn needed_in(&self, places: &Places) -> Places {
        let needs = places.iter().filter_map(|place| self.needs.get(*place));
        needs.flatten().copied().collect()
    }
}

/// For each change of `order`, the places of those that it needs. What it needs stands before it.
fn needs_of(order: &[Change]) -> Vec<Places> {
    let mut needs: Vec<Places> = Vec::with_capacity(order.len());
    for change in order {
        let direct = change.needs.iter().filter_map(|need| match &need.of {
            Needed::Change(name) => order.iter().position(|one| one.name == *name),
            Needed::Outside(_) => None,
        });
        let of_this = direct.flat_map(|place| {
            let further = needs.get(place).into_iter().flatten().copied();
            further.chain([place]).collect::<Places>()
        });
        let of_this = of_this.collect();
        needs.push(of_this);
    }
    needs
}

/// What a candidate is known by.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CandidateId(String);

/// Why a text is no candidate's.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("a candidate is known by 64 digits of 0-9 and a-f")]
pub struct NotAnId;

impl CandidateId {
    /// How many digits there are.
    const LENGTH: usize = 64;

    /// How many of them a person is shown.
    const SHOWN: usize = 12;

    /// All of it.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// As much of it as tells it from the others a person has.
    pub fn short(&self) -> &str {
        self.0.get(..Self::SHOWN).unwrap_or(&self.0)
    }
}

impl TryFrom<String> for CandidateId {
    type Error = NotAnId;

    fn try_from(text: String) -> Result<Self, NotAnId> {
        let is_digits = text
            .bytes()
            .all(|one| matches!(one, b'0'..=b'9' | b'a'..=b'f'));
        if text.len() == Self::LENGTH && is_digits {
            Ok(Self(text))
        } else {
            Err(NotAnId)
        }
    }
}

impl From<CandidateId> for String {
    fn from(id: CandidateId) -> Self {
        id.0
    }
}

impl fmt::Display for CandidateId {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        to.write_str(&self.0)
    }
}

#[cfg(test)]
#[path = "composition_tests.rs"]
mod tests;
