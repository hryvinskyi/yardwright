//! What a member asks of a run together with their words: that its agent goes on in a new session, that
//! another agent does, or that a reviewer looks at its pull request.

use std::collections::BTreeSet;
use std::fmt;
use std::iter::successors;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::RunState;
use super::agents::ProfileName;
use super::sessions::RunSessions;
use super::words::SaidToRun;

/// The agents a member chose for a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChosenAgents {
    /// The profile that names them; `None` for the usual ones of the machine. It is never left out: a
    /// choice that names nobody is not one of the usual agents.
    #[serde(deserialize_with = "Option::deserialize")]
    pub profile: Option<ProfileName>,
}

/// What a member asks for together with their words: one thing at least.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "WishFields", into = "WishFields")]
pub struct WordsWish(Asked);

/// What a wish asks for. A review changes nothing of who goes on with the work and how, so nothing of
/// that is asked for with it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Asked {
    /// How the work goes on: in a new session, by other agents, or both.
    ToGoOn {
        new_session: bool,
        agents: Option<ChosenAgents>,
    },
    Review(ReviewWish),
}

/// The wish that a reviewer looks at the pull request of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewWish {
    /// The agents whose reviewer looks at it; `None` when nobody was chosen.
    pub agents: Option<ChosenAgents>,
}

/// Why something is no wish.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "a wish asks for a new session, for other agents, or for both, or else for a review without a new session"
)]
pub struct WordsWishError;

impl WordsWish {
    /// The wish for a new session, for these agents, or for both.
    ///
    /// # Errors
    /// [`WordsWishError`] when it asks for neither.
    pub fn new(new_session: bool, agents: Option<ChosenAgents>) -> Result<Self, WordsWishError> {
        if new_session || agents.is_some() {
            Ok(Self(Asked::ToGoOn {
                new_session,
                agents,
            }))
        } else {
            Err(WordsWishError)
        }
    }

    /// The wish that a reviewer looks at the pull request: that of these `agents`, when some are chosen.
    pub const fn for_review(agents: Option<ChosenAgents>) -> Self {
        Self(Asked::Review(ReviewWish { agents }))
    }

    /// Whether a new session is asked for. Without that, other agents may need one all the same: a
    /// program cannot go on with the session of another, and only the machine knows the programs.
    pub const fn new_session(&self) -> bool {
        match self.0 {
            Asked::ToGoOn { new_session, .. } => new_session,
            Asked::Review(_) => false,
        }
    }

    /// The agents that are to go on; `None` for those that work now.
    pub const fn agents(&self) -> Option<&ChosenAgents> {
        match &self.0 {
            Asked::ToGoOn { agents, .. } => agents.as_ref(),
            Asked::Review(_) => None,
        }
    }

    /// The review that is asked for; `None` when the wish is about how the work goes on.
    pub const fn review(&self) -> Option<&ReviewWish> {
        match &self.0 {
            Asked::ToGoOn { .. } => None,
            Asked::Review(review) => Some(review),
        }
    }

    /// What has to be understood to do all of it.
    pub fn kinds(&self) -> WishKinds {
        WishKind::all().filter(|kind| self.asks(*kind)).collect()
    }

    const fn asks(&self, kind: WishKind) -> bool {
        match kind {
            WishKind::NewSession => self.new_session(),
            WishKind::Agents => self.agents().is_some(),
            WishKind::Review => self.review().is_some(),
        }
    }
}

/// A wish as it travels. A field that is not known is refused: the wish would be done without it.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WishFields {
    /// Whom the words are for; without it they are for the agent at work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    to: Option<Addressee>,
    #[serde(default, skip_serializing_if = "is_unasked")]
    new_session: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agents: Option<ChosenAgents>,
}

/// Somebody other than the agent at work whom words can be for.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Addressee {
    Reviewer,
}

const fn is_unasked(asked: &bool) -> bool {
    !*asked
}

impl TryFrom<WishFields> for WordsWish {
    type Error = WordsWishError;

    fn try_from(fields: WishFields) -> Result<Self, Self::Error> {
        match fields.to {
            None => Self::new(fields.new_session, fields.agents),
            Some(Addressee::Reviewer) if fields.new_session => Err(WordsWishError),
            Some(Addressee::Reviewer) => Ok(Self::for_review(fields.agents)),
        }
    }
}

impl From<WordsWish> for WishFields {
    fn from(wish: WordsWish) -> Self {
        match wish.0 {
            Asked::ToGoOn {
                new_session,
                agents,
            } => Self {
                to: None,
                new_session,
                agents,
            },
            Asked::Review(ReviewWish { agents }) => Self {
                to: Some(Addressee::Reviewer),
                new_session: false,
                agents,
            },
        }
    }
}

/// One thing that a wish can ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WishKind {
    /// A new session.
    NewSession,
    /// Other agents.
    Agents,
    /// A review of the pull request.
    Review,
}

impl WishKind {
    /// Every kind.
    pub fn all() -> impl Iterator<Item = Self> {
        successors(Some(Self::NewSession), |kind| kind.next())
    }

    /// The kind that [`Self::all`] names after this one. It is a `match` so that the compiler asks
    /// where a new kind stands.
    const fn next(self) -> Option<Self> {
        match self {
            Self::NewSession => Some(Self::Agents),
            Self::Agents => Some(Self::Review),
            Self::Review => None,
        }
    }

    /// The stable name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::NewSession => "new_session",
            Self::Agents => "agents",
            Self::Review => "review",
        }
    }
}

/// The kinds of wishes that somebody who takes words can do. Read from names, it passes over those it
/// does not know.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Vec<String>", into = "Vec<&'static str>")]
pub struct WishKinds(BTreeSet<WishKind>);

impl WishKinds {
    /// The kinds that `line` names, parted by commas.
    pub fn named_in(line: &str) -> Self {
        Self::named(line.split(','))
    }

    fn named<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        let known = |name| WishKind::all().find(|kind| kind.name() == name);
        names.into_iter().filter_map(known).collect()
    }

    /// Whether there is none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether all that `wish` asks for is among them.
    pub fn cover(&self, wish: &WordsWish) -> bool {
        wish.kinds().0.is_subset(&self.0)
    }

    fn names(&self) -> Vec<&'static str> {
        self.0.iter().map(|kind| kind.name()).collect()
    }
}

impl FromIterator<WishKind> for WishKinds {
    fn from_iter<T: IntoIterator<Item = WishKind>>(kinds: T) -> Self {
        Self(kinds.into_iter().collect())
    }
}

impl From<Vec<String>> for WishKinds {
    fn from(names: Vec<String>) -> Self {
        Self::named(names.iter().map(String::as_str))
    }
}

impl From<WishKinds> for Vec<&'static str> {
    fn from(kinds: WishKinds) -> Self {
        kinds.names()
    }
}

/// The names, parted by commas.
impl fmt::Display for WishKinds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.names().join(","))
    }
}

/// What a `yw` that comes for words takes with them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TakesWithWords {
    /// Whether it takes pictures.
    pub pictures: bool,
    /// The wishes it can do.
    pub wishes: WishKinds,
}

impl TakesWithWords {
    /// Whether it takes everything that goes with `said`.
    pub fn takes_all_of(&self, said: &SaidToRun) -> bool {
        let pictures = self.pictures || said.pictures.is_empty();
        pictures
            && said
                .wish
                .as_ref()
                .is_none_or(|wish| self.wishes.cover(wish))
    }
}

/// Why a wish is not taken for a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WishRefused {
    /// The run's machine does not say that it can do all of it.
    NotUnderstood,
    /// A review is asked for, and the run has no pull request that waits for its person.
    NotWaiting,
    /// The run has as many sessions as it can have.
    TooManySessions,
}

/// Whether `wish` is taken for a run that stands at `state` and had `sessions`, as its machine last told;
/// `None` when it told of none.
///
/// # Errors
/// [`WishRefused`] with what is in the way. That the machine cannot do it comes first, as no wait helps
/// there.
pub fn decide_wish(
    wish: &WordsWish,
    state: RunState,
    sessions: Option<&RunSessions>,
) -> Result<(), WishRefused> {
    let sessions = sessions
        .filter(|sessions| sessions.takes().cover(wish))
        .ok_or(WishRefused::NotUnderstood)?;
    if wish.review().is_some() && state != RunState::WaitingForPerson {
        return Err(WishRefused::NotWaiting);
    }
    if wish.new_session() && sessions.are_full() {
        return Err(WishRefused::TooManySessions);
    }
    Ok(())
}
