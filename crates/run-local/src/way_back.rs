//! Whether a run can go back to an earlier place, and what it writes down before it does.

use std::borrow::Cow;

use thiserror::Error;

use yw_domain::commit::CommitSha;
use yw_domain::run::sessions::{RunSessions, WhyPutOff};
use yw_domain::run::turns::GoBack;
use yw_run::{
    BackRequest, FilesOf, GoingBack, PutBack, Run, Spent, Step, Workplace, commit_message,
};

use crate::trees::{Obstacle, TreeError, Trees, without_names};

/// Why a run does not go back as its person asks. The words that ask for it wait on.
#[derive(Debug, Error)]
pub enum NoWayBack {
    /// It goes back from its own work, and is at something else.
    #[error("the run does not go back from where it stands now")]
    NotNow,
    /// Its agent would go on in a new session, and there can be none.
    #[error("the run has as many sessions as it can have")]
    TooManySessions,
    /// Going back could undo the work of others.
    #[error(
        "work of others came into the branch since, or its base was written anew, and the files would undo that"
    )]
    OthersCameIn,
    /// The commit with the files is not in the repository.
    #[error("the commit {0} that held the files is no longer there")]
    CommitGone(CommitSha),
    /// Something stands where the files would come, or keeps git from the tree.
    #[error("{}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    InTheWay(Vec<Obstacle>),
    /// Git does not say whether the way is free.
    #[error(transparent)]
    Unknown(#[from] TreeError),
}

impl NoWayBack {
    /// The reason as it may leave this machine: without the names of files, and without what git printed.
    pub fn diagnostic(&self) -> Cow<'static, str> {
        match self {
            Self::NotNow | Self::TooManySessions | Self::OthersCameIn | Self::CommitGone(_) => {
                self.to_string().into()
            }
            Self::InTheWay(obstacles) => without_names(obstacles).into(),
            Self::Unknown(error) => error.diagnostic(),
        }
    }

    /// What others are told of it, without the names of files; `None` for what passes by itself.
    pub fn why(&self) -> Option<WhyPutOff> {
        match self {
            Self::NotNow | Self::Unknown(_) => None,
            Self::TooManySessions => Some(WhyPutOff::TooManySessions),
            Self::OthersCameIn => Some(WhyPutOff::OthersCameIn),
            Self::CommitGone(_) => Some(WhyPutOff::CommitGone),
            Self::InTheWay(obstacles) => obstacles.first().map(|obstacle| match obstacle {
                Obstacle::NotInGit(_) | Obstacle::Copied(_) => WhyPutOff::FileInTheWay,
                Obstacle::Submodules(_) => WhyPutOff::SubmoduleMoved,
                Obstacle::Locked(_) => WhyPutOff::TreeLocked,
            }),
        }
    }
}

/// What stands in the way of the return that holds the `run` up, by name; `None` when nothing does any more,
/// or something else holds it up.
pub fn in_the_way(trees: &Trees, run: &Run) -> Option<NoWayBack> {
    run.held_up()?;
    let going = run.going_back()?;
    let back = going.put_back.as_ref()?;
    let obstacles = trees
        .obstacles_between(run.workplace()?, &going.from, &back.to)
        .ok()?;
    (!obstacles.is_empty()).then_some(NoWayBack::InTheWay(obstacles))
}

/// The commit whose files come back when `run`, which has these `sessions`, goes back from its work as
/// `request` says; `None` when the files stay as they are. Changes nothing.
///
/// # Errors
/// [`NoWayBack`] when it does not go back now.
pub fn way_back(
    trees: &Trees,
    run: &Run,
    sessions: Option<&RunSessions>,
    request: &BackRequest,
) -> Result<Option<CommitSha>, NoWayBack> {
    let place = run.workplace().ok_or(NoWayBack::NotNow)?;
    let to = files_to_have(run, request)?;
    // Which commit the branch stands on is no part of what allows it.
    let going = GoingBack {
        request: request.clone(),
        from: place.base.clone(),
        put_back: to.map(|to| put_back(to, &[])),
    };
    let goes = Step::GoesBack(Box::new(going));
    if run.after(goes, Spent::default()).is_err() {
        return Err(NoWayBack::NotNow);
    }
    way_back_at(trees, place, run, sessions, request)
}

/// The same for a `run` whose pull request waits for its person, once its tree stands at `place`.
///
/// # Errors
/// [`NoWayBack`] when it does not go back.
pub fn way_back_at(
    trees: &Trees,
    place: &Workplace,
    run: &Run,
    sessions: Option<&RunSessions>,
    request: &BackRequest,
) -> Result<Option<CommitSha>, NoWayBack> {
    let to = files_to_have(run, request)?;
    let is_on_that_base = run
        .workplace()
        .is_some_and(|before| before.base == place.base);
    if to.is_some() && !is_on_that_base {
        return Err(NoWayBack::OthersCameIn);
    }
    let begins_a_session = run.session_after(request.back().to).is_none();
    if begins_a_session && sessions.is_some_and(RunSessions::are_full) {
        return Err(NoWayBack::TooManySessions);
    }
    let mut obstacles = Vec::new();
    if let Some(to) = &to {
        if !trees.has(place, to)? {
            return Err(NoWayBack::CommitGone(to.clone()));
        }
        obstacles = trees.obstacles_to(place, to)?;
    }
    // What is in the tree is saved by a commit first, also where no file comes back.
    obstacles.extend(trees.lock_in(place)?);
    if !obstacles.is_empty() {
        return Err(NoWayBack::InTheWay(obstacles));
    }
    Ok(to)
}

/// Saves what is in the tree at `place` as a commit of its own, and answers what the run writes down to go
/// back as `request` says, with the files of the commit `to` or without any. The commits name these
/// `issues`.
///
/// # Errors
/// [`TreeError`] when the work could not be saved.
pub fn going_back(
    trees: &Trees,
    place: &Workplace,
    request: BackRequest,
    to: Option<CommitSha>,
    issues: &[u64],
) -> Result<GoingBack, TreeError> {
    let left = commit_message("Work left when the run went back", issues);
    Ok(GoingBack {
        request,
        from: trees.rescue(place, &left)?,
        put_back: to.map(|to| put_back(to, issues)),
    })
}

/// The return `going`, which an earlier stretch of the run left undone, from where its branch stands at
/// `place` now. What there was in the tree when that stretch ended was saved by a commit on top of the one
/// that the return was to begin from.
///
/// # Errors
/// [`TreeError`] when git does not say where the branch stands.
pub fn going_on_back(
    trees: &Trees,
    place: &Workplace,
    going: &GoingBack,
) -> Result<GoingBack, TreeError> {
    let head = trees.head(place)?;
    let is_done = || {
        let put_back = going.put_back.as_ref();
        put_back.is_some_and(|PutBack { to, message }| {
            // From a commit that the branch stands on no more, it changes nothing.
            trees.go_back_to(place, &going.from, to, message).is_ok()
        })
    };
    let from = if head == going.from || is_done() {
        going.from.clone()
    } else {
        head
    };
    Ok(GoingBack {
        from,
        ..going.clone()
    })
}

/// The commit whose files the run is to have as `request` says; `None` when it asks for none.
fn files_to_have(run: &Run, request: &BackRequest) -> Result<Option<CommitSha>, NoWayBack> {
    let GoBack { to, files } = request.back();
    match run.files_of(to) {
        None => Err(NoWayBack::NotNow),
        Some(FilesOf::Can(commit)) => Ok(files.then_some(commit)),
        Some(FilesOf::OthersCameIn) if files => Err(NoWayBack::OthersCameIn),
        Some(FilesOf::OthersCameIn) => Ok(None),
    }
}

fn put_back(to: CommitSha, issues: &[u64]) -> PutBack {
    let message = commit_message(&format!("Bring back the files of {to}"), issues);
    PutBack { to, message }
}
