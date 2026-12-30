//! A start in an open pull request of the person who asks for it: the pull request is read, and refused
//! where the run cannot go on in it, before anything is written down of the run.

use std::num::NonZeroU64;

use tokio::task::spawn_blocking;
use yw_domain::member::ExternalLogin;
use yw_domain::radar::BranchName;
use yw_domain::run::start_point::{
    Agreed, FromPull, PullFacts, PullHome, PullRefused, PullState, PullWay,
};
use yw_run::{
    ForgeBranch, HeadRepository, NamedPullError, NamedPullRequest, PrState, PullRequests as _,
};
use yw_run_local::Trees;

use super::super::super::journal::record::PullThen;
use super::super::destination::checkout_forge;
use super::super::layout::runs_root;
use super::super::means::Means;
use crate::failure::{Failure, sentence};

/// The pull request takes no work of a run.
const REFUSED: &str = "run_pull_refused";
/// It shows another commit than the one that was seen.
pub(in crate::commands::run::work) const MOVED: &str = "run_pull_moved";
/// Another person opened it.
const OF_ANOTHER: &str = "run_pull_of_another";

/// A pull request that a run may go on in.
pub(super) struct There {
    /// What is written down of it.
    pub(super) then: PullThen,
    /// The branch it goes into.
    pub(super) base: BranchName,
}

/// The pull request that a person `named`, once a run may go on in it: at the commit they had `seen`, or
/// at the one it shows now when they start the run where they read this.
///
/// # Errors
/// The refusal that says what stands in the way, or why the pull request could not be read.
pub(super) async fn read(
    named: String,
    seen: Option<&FromPull>,
    means: &Means,
    protects: impl Fn(&BranchName) -> bool,
) -> Result<There, Failure> {
    judged(self::named(named, means).await?, seen, protects)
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

/// Whether a run may go on in the pull request `named`, as [`read`] says it.
fn judged(
    named: NamedPullRequest,
    seen: Option<&FromPull>,
    protects: impl Fn(&BranchName) -> bool,
) -> Result<There, Failure> {
    let pull = named.pull_request;
    let branch = |branch| match branch {
        ForgeBranch::Named(name) => Some(name),
        ForgeBranch::Unfit(_) => None,
    };
    let (head, base) = (branch(pull.head), branch(pull.base));
    let asked = match seen {
        Some(seen) => seen.clone(),
        None => FromPull {
            number: NonZeroU64::try_from(pull.reference.number())
                .map_err(|_| unread(NamedPullError::Unnamed))?,
            head: pull.commit.clone(),
            way: PullWay::GoOn,
            agreed: Agreed::default(),
        },
    };
    let facts = PullFacts {
        state: match named.state {
            PrState::Open => PullState::Open,
            PrState::Merged => PullState::Merged,
            PrState::Closed => PullState::Closed,
        },
        home: match pull.head_repository {
            HeadRepository::Own => PullHome::Own,
            HeadRepository::Fork(_) | HeadRepository::Gone => PullHome::Fork,
        },
        head: pull.commit,
        is_default: named.is_of_default,
        is_protected: head.as_ref().is_some_and(protects),
        branch: head.clone(),
        base: base.clone(),
        author: pull.author,
        signed_in: named.signed_in,
    };
    let refused = |why: &str, code| {
        let pull = &pull.reference;
        Failure::refused(code, format!("No run was started in {pull}: {why}."))
    };
    asked.may_begin(&facts).map_err(|why| {
        let said = why.to_string();
        match why {
            PullRefused::Moved { .. } => refused(&said, MOVED),
            PullRefused::TheirBranch { author } => {
                let who = author
                    .as_ref()
                    .map_or("somebody else", ExternalLogin::as_str);
                let why =
                    format!("{who} opened it, and a run goes on in your own pull requests alone");
                refused(&why, OF_ANOTHER)
            }
            PullRefused::Elsewhere
            | PullRefused::Merged
            | PullRefused::Closed
            | PullRefused::BranchUnfit
            | PullRefused::BranchIsDefault { .. }
            | PullRefused::BranchIsProtected { .. }
            | PullRefused::BranchIsBase { .. }
            | PullRefused::ForkCode => refused(&said, REFUSED),
            PullRefused::ForkTakesNoPush => {
                refused("its branch is in a fork, and yw pushes to none", REFUSED)
            }
        }
    })?;
    let unfit = || {
        refused(
            "git does not take the name of its branches for branches",
            REFUSED,
        )
    };
    let (branch, base) = head.zip(base).ok_or_else(unfit)?;
    Ok(There {
        then: PullThen {
            asked,
            pull: pull.reference,
            branch,
            title: pull.title.as_str().to_owned(),
            text: named.text,
        },
        base,
    })
}

#[cfg(test)]
#[path = "from_pull_tests.rs"]
pub(super) mod tests;
