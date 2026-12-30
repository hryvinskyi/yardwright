//! Where the work of a run begins when that is not its base: a pull request, or the work another run
//! left. Which pull request a run may begin from, what a person has to agree to first, how they may call
//! the branch of the run, and what of all this does not go together.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::RunKey;
use super::agents::ProfileName;
use crate::commit::{CommitSha, read_full};
use crate::member::ExternalLogin;
use crate::radar::{BranchName, BranchNameError, is_no_branch};
use crate::review::PrRef;
use crate::text::hides_or_breaks;

/// Where a run begins that does not begin from its base.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartsFrom {
    /// The commit a pull request shows.
    Pull(FromPull),
    /// The work that another run of the member left on the same machine.
    Run(RunKey),
}

/// A pull request a run begins from, as the person who asked for the run saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FromPull {
    /// The pull request.
    pub pr: PrRef,
    /// The commit it showed, by its full name.
    #[serde(deserialize_with = "read_full")]
    pub head: CommitSha,
    /// Whose branch the run works on.
    pub way: PullWay,
    /// What the person agreed to beside that.
    #[serde(default)]
    pub agreed: Agreed,
}

/// Whose branch a run works on that begins from a pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PullWay {
    /// That of the pull request: the run goes on in it.
    GoOn,
    /// One of its own, which gets a pull request of its own to the same base.
    Beside,
}

/// What a person agreed to for one run and no other. What is not said is not agreed to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Agreed {
    /// The run may push to the branch of a pull request that another person opened.
    pub their_branch: bool,
    /// The machine may run the code of a fork, with the rights of its user.
    pub fork_code: bool,
}

/// How a run opens its pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpensAs {
    /// As a draft.
    Draft,
    /// Ready for review.
    Ready,
}

/// The name a person gives to the branch a run makes: a [`BranchName`] that Git takes for a branch
/// wherever it reads one, and that is seen as it is. What [`is_no_branch`] is refused, and so are hidden
/// characters and a `+` at its beginning, with which Git overwrites what it fetches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct NewBranchName(BranchName);

/// Why a text is no name for a new branch.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NewBranchNameError {
    /// Git accepts no such branch.
    #[error(transparent)]
    Malformed(#[from] BranchNameError),
    /// Git reads it as something else than a branch.
    #[error(
        "'{0}' is not a name for a new branch: git reads HEAD, the full name of a commit and what begins with 'refs/' or '+' as something else"
    )]
    ReadOtherwise(BranchName),
    /// Not all of it is seen.
    #[error("the name of a new branch has no characters that are hidden or turn the text round")]
    Hidden,
}

impl NewBranchName {
    /// Parses a name.
    ///
    /// # Errors
    /// [`NewBranchNameError`] when the text breaks the rules above.
    pub fn parse(text: &str) -> Result<Self, NewBranchNameError> {
        if text.contains(hides_or_breaks) {
            return Err(NewBranchNameError::Hidden);
        }
        let name = BranchName::parse(text)?;
        if text.starts_with('+') || is_no_branch(text) {
            return Err(NewBranchNameError::ReadOtherwise(name));
        }
        Ok(Self(name))
    }

    /// The branch it names.
    pub const fn branch(&self) -> &BranchName {
        &self.0
    }

    /// The validated text.
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl fmt::Display for NewBranchName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for NewBranchName {
    type Err = NewBranchNameError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

impl TryFrom<String> for NewBranchName {
    type Error = NewBranchNameError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl From<NewBranchName> for String {
    fn from(name: NewBranchName) -> Self {
        name.0.into()
    }
}

impl From<NewBranchName> for BranchName {
    fn from(name: NewBranchName) -> Self {
        name.0
    }
}

/// What of a start does not go together with the place the run begins from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum StartMisfit {
    /// A base: it comes from the place the run begins from. Beside a pull request it is the base of that
    /// one. After another run it is the branch of the pull request which that run has open, and without
    /// such a pull request the base of that run.
    #[error(
        "the base of a run that begins from a pull request or from another run comes from there, so it is not named"
    )]
    Base,
    /// A name for the branch of a run that goes on in that of a pull request.
    #[error("a run that goes on in a pull request has the branch of that, so it takes no name")]
    Branch,
    /// How to open the pull request of a run that goes on in one.
    #[error("a run that goes on in a pull request opens none, so it is not said how")]
    Opens,
    /// The run it is to begin from has no key yw made.
    #[error("the run to begin from is named by a key yw made")]
    Run,
}

/// Whether what a person chose for a start goes together: its `base`, the place it begins `from`, the
/// name of its `branch` and how it `opens` its pull request. What they did not choose is `None`.
///
/// # Errors
/// [`StartMisfit`] with what does not fit the place.
pub fn go_together(
    base: Option<&BranchName>,
    from: Option<&StartsFrom>,
    branch: Option<&NewBranchName>,
    opens: Option<OpensAs>,
) -> Result<(), StartMisfit> {
    let has_a_branch_of_its_own = match from {
        None => return Ok(()),
        Some(StartsFrom::Pull(pull)) => match pull.way {
            PullWay::GoOn => false,
            PullWay::Beside => true,
        },
        Some(StartsFrom::Run(run)) if !run.is_made() => return Err(StartMisfit::Run),
        Some(StartsFrom::Run(_)) => true,
    };
    if base.is_some() {
        return Err(StartMisfit::Base);
    }
    if has_a_branch_of_its_own {
        return Ok(());
    }
    if branch.is_some() {
        return Err(StartMisfit::Branch);
    }
    if opens.is_some() {
        return Err(StartMisfit::Opens);
    }
    Ok(())
}

/// What a pull request is, as its forge and its repository's checkout tell it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullFacts {
    /// Where it stands.
    pub state: PullState,
    /// Which repository its branch is in.
    pub home: PullHome,
    /// The commit it shows now.
    pub head: CommitSha,
    /// Its branch; `None` when Git takes the name for no branch, or for something else.
    pub branch: Option<BranchName>,
    /// The branch it goes into; `None` for a name Git does not take.
    pub base: Option<BranchName>,
    /// Whether a branch of that name is the default one of the repository the run works on.
    pub is_default: bool,
    /// Whether the project protects a branch of that name there.
    pub is_protected: bool,
    /// Who opened it; `None` once their account is deleted.
    pub author: Option<ExternalLogin>,
    /// The account by which the machine asks the forge.
    pub signed_in: ExternalLogin,
}

/// Where a pull request stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullState {
    /// It is open.
    Open,
    /// It was merged.
    Merged,
    /// It was closed without a merge.
    Closed,
}

/// Which repository a pull request and its branch are in, seen from the one a run works on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullHome {
    /// Both are in that one.
    Own,
    /// The pull request is, and its branch is in another one, or in one that is gone.
    Fork,
    /// It is a pull request of another repository.
    Elsewhere,
}

/// Why no run begins from a pull request.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PullRefused {
    /// It belongs to another repository.
    #[error("it is a pull request of another repository")]
    Elsewhere,
    /// It was merged.
    #[error("it was merged")]
    Merged,
    /// It was closed.
    #[error("it was closed")]
    Closed,
    /// Git takes the name of its branch for no branch.
    #[error("git does not take the name of its branch for a branch")]
    BranchUnfit,
    /// Its branch is the default one.
    #[error("its branch {branch} is the default branch of the repository")]
    BranchIsDefault {
        /// The branch.
        branch: BranchName,
    },
    /// Its branch is protected.
    #[error("its branch {branch} is protected")]
    BranchIsProtected {
        /// The branch.
        branch: BranchName,
    },
    /// Its branch is the one it goes into.
    #[error("its branch {branch} is also its base")]
    BranchIsBase {
        /// The branch.
        branch: BranchName,
    },
    /// It shows another commit than the one the person saw.
    #[error("it is at {is} now, and was at {seen} when you looked at it; look at it again")]
    Moved {
        /// The commit they saw.
        seen: CommitSha,
        /// The one it shows.
        is: CommitSha,
    },
    /// Its branch is in a fork, to which yw does not push.
    #[error("its branch is in a fork, and yw pushes to none; have the run work beside it")]
    ForkTakesNoPush,
    /// Nobody agreed that the code of a fork is run.
    #[error("it is from a fork, and you did not agree that its code runs on this machine")]
    ForkCode,
    /// Another person opened it, and nobody agreed that the run pushes to its branch.
    #[error(
        "{} opened it, and you did not agree that the run pushes to that branch",
        author.as_ref().map_or("somebody else", ExternalLogin::as_str)
    )]
    TheirBranch {
        /// Who; `None` once their account is deleted.
        author: Option<ExternalLogin>,
    },
}

impl PullFacts {
    /// Whether the person who is signed in on the machine opened it.
    pub fn is_own(&self) -> bool {
        self.author
            .as_ref()
            .is_some_and(|author| author.is_same_as(&self.signed_in))
    }

    /// Whose branch a run works on that begins from it when its person did not say: that of their own pull
    /// request, and one beside what somebody else opened or what is in a fork.
    pub fn usual_way(&self) -> PullWay {
        match self.home {
            PullHome::Own if self.is_own() => PullWay::GoOn,
            PullHome::Own | PullHome::Fork | PullHome::Elsewhere => PullWay::Beside,
        }
    }

    /// Whether a run can begin from it at all, whatever a person agrees to. The names of branches in a
    /// fork say nothing of those here.
    ///
    /// # Errors
    /// [`PullRefused`] with what stands in the way.
    pub fn can_be_begun_from(&self) -> Result<(), PullRefused> {
        let is_here = match self.home {
            PullHome::Own => true,
            PullHome::Fork => false,
            PullHome::Elsewhere => return Err(PullRefused::Elsewhere),
        };
        match self.state {
            PullState::Open => {}
            PullState::Merged => return Err(PullRefused::Merged),
            PullState::Closed => return Err(PullRefused::Closed),
        }
        let Some(branch) = &self.branch else {
            return Err(PullRefused::BranchUnfit);
        };
        let branch = || branch.clone();
        if is_here && self.is_default {
            return Err(PullRefused::BranchIsDefault { branch: branch() });
        }
        if is_here && self.is_protected {
            return Err(PullRefused::BranchIsProtected { branch: branch() });
        }
        if is_here && self.branch == self.base {
            return Err(PullRefused::BranchIsBase { branch: branch() });
        }
        Ok(())
    }
}

impl FromPull {
    /// Whether a run may begin from `pull` in this way, as the person asked.
    ///
    /// # Errors
    /// [`PullRefused`] with what stands in the way, or what the person did not agree to.
    pub fn may_begin(&self, pull: &PullFacts) -> Result<(), PullRefused> {
        pull.can_be_begun_from()?;
        if self.head != pull.head {
            return Err(PullRefused::Moved {
                seen: self.head.clone(),
                is: pull.head.clone(),
            });
        }
        let is_fork = match pull.home {
            PullHome::Own | PullHome::Elsewhere => false,
            PullHome::Fork => true,
        };
        match self.way {
            PullWay::GoOn if is_fork => Err(PullRefused::ForkTakesNoPush),
            PullWay::Beside if is_fork && !self.agreed.fork_code => Err(PullRefused::ForkCode),
            PullWay::GoOn if !pull.is_own() && !self.agreed.their_branch => {
                Err(PullRefused::TheirBranch {
                    author: pull.author.clone(),
                })
            }
            PullWay::GoOn | PullWay::Beside => Ok(()),
        }
    }
}

/// What a run was started with, for its member to start another like it. What they did not choose is
/// `None`: the settings of the machine did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Began {
    /// The base they chose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<BranchName>,
    /// The profile they chose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<ProfileName>,
    /// Where it began; `None` for its base.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<BeganFrom>,
}

/// Where a run began that did not begin from its base. Nothing of what was agreed to is in it, as that
/// was for the one run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BeganFrom {
    /// From a pull request.
    Pull {
        /// The pull request.
        pr: PrRef,
        /// Whose branch the run worked on.
        way: PullWay,
    },
    /// From the work of another run.
    Run(RunKey),
}

impl From<&StartsFrom> for BeganFrom {
    fn from(from: &StartsFrom) -> Self {
        match from {
            StartsFrom::Pull(pull) => Self::Pull {
                pr: pull.pr.clone(),
                way: pull.way,
            },
            StartsFrom::Run(run) => Self::Run(run.clone()),
        }
    }
}
