//! A start from an open pull request: it is read, and refused where the run cannot begin from it or its
//! person did not agree to what that takes, before anything is written down of the run or fetched.

use tokio::task::spawn_blocking;
use yw_domain::member::ExternalLogin;
use yw_domain::radar::BranchName;
use yw_domain::run::start_point::{FromPull, PullFacts, PullHome, PullRefused, PullState, PullWay};
use yw_run::{
    ForgeBranch, HeadRepository, NamedPullError, NamedPullRequest, PrState, PullRequests as _,
};
use yw_run_local::Trees;

use super::super::super::journal::record::PullThen;
use super::super::destination::checkout_forge;
use super::super::layout::runs_root;
use super::super::means::Means;
use super::PullChoice;
use crate::failure::{Failure, sentence};

/// The pull request takes no work of a run.
const REFUSED: &str = "run_pull_refused";
/// It shows another commit than the one that was seen.
pub(in crate::commands::run::work) const MOVED: &str = "run_pull_moved";
/// Another person opened it.
const OF_ANOTHER: &str = "run_pull_of_another";

/// What the person of a run asks for of the pull request that it begins from.
pub(super) enum Asks<'a> {
    /// By an order: at the commit they saw, in the way they chose there. No option of the command adds a
    /// word to that.
    Elsewhere(&'a FromPull),
    /// By the command: at the commit that the pull request shows now.
    Here(&'a PullChoice),
}

/// A pull request that a run may begin from.
pub(super) struct There {
    /// What is written down of it.
    pub(super) then: PullThen,
    /// The branch it goes into.
    pub(super) base: BranchName,
    /// Why the run works beside it, for a person who did not say that it should.
    pub(super) beside: Option<String>,
}

/// The pull request that a person `asks` for, once a run may begin from it as they ask.
///
/// # Errors
/// The refusal that says what stands in the way, or why the pull request could not be read.
pub(super) async fn read(
    asks: &Asks<'_>,
    means: &Means,
    protects: impl Fn(&BranchName) -> bool,
) -> Result<There, Failure> {
    let name = match asks {
        Asks::Elsewhere(seen) => seen.pr.to_string(),
        Asks::Here(choice) => choice.name.clone(),
    };
    judged(named(name, means).await?, asks, protects)
}

/// The pull request that is called `name`, as GitHub shows it now.
///
/// # Errors
/// Why there is none, or why it could not be read.
pub(super) async fn named(name: String, means: &Means) -> Result<NamedPullRequest, Failure> {
    let trees = Trees::new(&means.checkout, &runs_root(&means.checkout));
    let forge = checkout_forge(&trees, &means.settings)?;
    // It waits for a process.
    let read = spawn_blocking(move || forge.named_pull_request(&name)).await;
    let named = read.map_err(|error| {
        tracing::debug!(%error, "reading a pull request was cut short");
        Failure::unreachable("pull_unread", "Reading the pull request was cut short.")
    })?;
    named.map_err(unread)
}

/// Why there is no pull request by the name a person gave. What a program said of it stays here.
fn unread(error: NamedPullError) -> Failure {
    let message = sentence(&error.to_string());
    match error {
        NamedPullError::Unnamed => Failure::config("pull_unnamed", message),
        NamedPullError::Elsewhere { .. } => Failure::refused("pull_elsewhere", message),
        NamedPullError::Unknown(_) => Failure::refused("pull_unknown", message),
        NamedPullError::Forge(_) => Failure::unreachable("pull_unread", message)
            .telling("The pull request could not be read from GitHub, so no run was started."),
    }
}

/// Whether a run may begin from the pull request `named`, as [`read`] says it.
fn judged(
    named: NamedPullRequest,
    asks: &Asks<'_>,
    protects: impl Fn(&BranchName) -> bool,
) -> Result<There, Failure> {
    let pull = named.pull_request;
    let branch = |branch| match branch {
        ForgeBranch::Named(name) => Some(name),
        ForgeBranch::Unfit(_) => None,
    };
    let (head, base) = (branch(pull.head), branch(pull.base));
    let is_another = match asks {
        Asks::Elsewhere(seen) => seen.pr != pull.reference,
        Asks::Here(_) => false,
    };
    let from_fork = match pull.head_repository {
        HeadRepository::Own => false,
        HeadRepository::Fork(_) | HeadRepository::Gone => true,
    };
    let home = if is_another {
        PullHome::Elsewhere
    } else if from_fork {
        PullHome::Fork
    } else {
        PullHome::Own
    };
    let facts = PullFacts {
        state: match named.state {
            PrState::Open => PullState::Open,
            PrState::Merged => PullState::Merged,
            PrState::Closed => PullState::Closed,
        },
        home,
        head: pull.commit,
        is_default: named.is_of_default,
        is_protected: head.as_ref().is_some_and(protects),
        branch: head.clone(),
        base: base.clone(),
        author: pull.author,
        signed_in: named.signed_in,
    };
    let asked = match asks {
        Asks::Elsewhere(seen) => (*seen).clone(),
        Asks::Here(choice) => FromPull {
            pr: pull.reference.clone(),
            head: facts.head.clone(),
            way: if choice.beside {
                PullWay::Beside
            } else if choice.agreed.their_branch {
                PullWay::GoOn
            } else {
                facts.usual_way()
            },
            agreed: choice.agreed,
        },
    };
    let refused = |why: &str, code| {
        let pull = &pull.reference;
        Failure::refused(code, format!("No run was started from {pull}: {why}."))
    };
    asked.may_begin(&facts).map_err(|why| {
        let said = why.to_string();
        match why {
            PullRefused::Moved { .. } => refused(&said, MOVED),
            PullRefused::TheirBranch { .. } => refused(&said, OF_ANOTHER),
            PullRefused::ForkCode => {
                let refused = refused(&said, REFUSED);
                match asks {
                    Asks::Elsewhere(_) => refused,
                    Asks::Here(_) => refused
                        .followed_by("yw run --help says what you agree to with --run-fork-code."),
                }
            }
            PullRefused::Elsewhere
            | PullRefused::Merged
            | PullRefused::Closed
            | PullRefused::BranchUnfit
            | PullRefused::BranchIsDefault { .. }
            | PullRefused::BranchIsProtected { .. }
            | PullRefused::BranchIsBase { .. }
            | PullRefused::ForkTakesNoPush => refused(&said, REFUSED),
        }
    })?;
    let unfit = || {
        refused(
            "git does not take the name of its branches for branches",
            REFUSED,
        )
    };
    let beside = match (asks, asked.way) {
        (Asks::Here(choice), PullWay::Beside) if !choice.beside => {
            Some(works_beside(&asked, from_fork, facts.author.as_ref()))
        }
        (Asks::Here(_) | Asks::Elsewhere(_), PullWay::Beside | PullWay::GoOn) => None,
    };
    let (branch, base) = head.zip(base).ok_or_else(unfit)?;
    Ok(There {
        beside,
        then: PullThen {
            asked,
            branch,
            from_fork,
            title: pull.title.as_str().to_owned(),
            text: named.text,
        },
        base,
    })
}

/// Why a run works beside the pull request that its person `asked` for and said nothing more of.
fn works_beside(asked: &FromPull, from_fork: bool, author: Option<&ExternalLogin>) -> String {
    let pull = &asked.pr;
    let why = if from_fork {
        format!("{pull} is from a fork")
    } else {
        let who = author.map_or("Somebody else", ExternalLogin::as_str);
        format!("{who} opened {pull}")
    };
    format!(
        "{why}, so the run leaves it as it is and opens a pull request of its own to the same base."
    )
}

#[cfg(test)]
#[path = "from_pull_tests.rs"]
pub(super) mod tests;
