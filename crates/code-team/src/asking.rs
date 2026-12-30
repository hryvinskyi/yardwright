//! What every question to published graphs goes through: the rights of the caller, the snapshots that
//! answer, and how long these stay for the next part of the answer.

use std::collections::BTreeSet;

use time::Duration;

use yw_app::Actor;
use yw_code_engine::{EngineError, Federation, Limits, Scope, Visible};
use yw_code_model::digest::Digest;
use yw_code_model::names::RepositoryId;
use yw_code_model::publication::{
    ArchiveError, Generation, Moment, SnapshotRef, Target, TargetState,
};
use yw_code_model::reader::GraphReader;
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;

use crate::access::CodeAccess;
use crate::asks::{Across, At, MOST_BYTES};
use crate::branches::DefaultBranch;
use crate::budget::Deadline;
use crate::dependencies::Dependencies;
use crate::error::CodeError;
use crate::fragments::Shown;
use crate::project::ProjectView;
use crate::shelf;

/// How long a snapshot stays for whoever goes on with an answer, from the last part they asked for.
pub const LEASE: Duration = Duration::minutes(15);

/// How long one question may take.
const QUESTION_TIME: Duration = Duration::seconds(3);

/// A published graph as the archive opens it.
pub(crate) type Graph = dyn GraphReader + Send;

/// A published graph as the caller sees it.
pub(crate) type Seen<'a> = Visible<'a, Graph>;

/// A question of a member to a repository that they read.
pub(crate) struct Asking {
    pub deps: Dependencies,
    pub view: ProjectView,
    pub access: CodeAccess,
    pub scope: Scope,
    /// The repository that is asked.
    pub repo: RepoId,
    /// Its name in the graphs.
    home: RepositoryId,
}

/// The snapshots of the other repositories, and those of which there is none to read.
#[derive(Default)]
pub(crate) struct Others {
    pub snapshots: Vec<(RepoId, SnapshotRef)>,
    pub missing: Vec<RepositoryId>,
}

impl Asking {
    /// Finds out what the caller may read, and refuses a repository that is not among it.
    pub async fn begin(
        deps: &Dependencies,
        actor: &Actor,
        repo: &RepoId,
    ) -> Result<Self, CodeError> {
        let view = ProjectView::now(deps, actor.project).await?;
        let access = view.access(actor.member)?;
        let home = access.require_read(repo)?.clone();
        Ok(Self {
            deps: deps.clone(),
            scope: access.scope(),
            view,
            access,
            repo: repo.clone(),
            home,
        })
    }

    /// The targets of the repository that is asked.
    pub fn states(&self) -> Result<Vec<TargetState>, CodeError> {
        self.states_of(&self.home)
    }

    fn states_of(&self, repository: &RepositoryId) -> Result<Vec<TargetState>, CodeError> {
        Ok(self.deps.archive.targets(&self.view.shelf(repository))?)
    }

    /// The default branch, if the question is about it.
    pub fn default_of(&self, at: &At) -> Result<Option<DefaultBranch>, CodeError> {
        match at {
            At::Default => self.view.default_branch(&self.repo).map(Some),
            At::Branch(_) | At::Revision(_) => Ok(None),
        }
    }

    /// The snapshot of a place in the repository that is asked.
    pub fn choose(&self, at: &At) -> Result<SnapshotRef, CodeError> {
        let states = self.states()?;
        let default = self.view.default_branch(&self.repo)?.name;
        let of_branch = |name: &BranchName| {
            let found = shelf::newest(&states, &Target::Branch(name.to_string()));
            found.ok_or_else(|| CodeError::NoBranch(name.clone()))
        };
        let found = match at {
            At::Default => of_branch(&default)?,
            At::Branch(name) => of_branch(name)?,
            At::Revision(revision) => shelf::of_revision(&states, &default, revision)
                .ok_or_else(|| CodeError::NoRevision(revision.clone()))?,
        };
        Ok(self.snapshot(found))
    }

    /// A generation of the repository that is asked, as the archive finds it.
    pub fn snapshot(&self, generation: &Generation) -> SnapshotRef {
        self.on_shelf(&self.home, generation)
    }

    fn on_shelf(&self, repository: &RepositoryId, generation: &Generation) -> SnapshotRef {
        SnapshotRef {
            shelf: self.view.shelf(repository),
            snapshot: generation.snapshot,
        }
    }

    /// Finds a snapshot of the repository that is asked again, among the targets that it may be of.
    pub fn found_again(
        &self,
        snapshot: Option<&Digest>,
        may_be: impl Fn(&Target) -> bool,
    ) -> Result<SnapshotRef, CodeError> {
        let states = self.states()?;
        let found = snapshot.and_then(|snapshot| shelf::named(&states, *snapshot, may_be));
        found
            .map(|found| self.snapshot(found))
            .ok_or(CodeError::ViewExpired)
    }

    /// The snapshots of the other repositories that an answer goes on into. Of a repository that the
    /// caller names, it is told alike whether it is closed to them, is not there or has no snapshot.
    pub fn others(&self, across: Option<&Across>) -> Result<Others, CodeError> {
        self.each_other(across, |repo, states| {
            let default = self.view.default_branch(repo)?.name;
            Ok(match across.and_then(|revisions| revisions.get(repo)) {
                Some(revision) => shelf::of_revision(states, &default, revision),
                None => shelf::newest(states, &Target::Branch(default.to_string())),
            })
        })
    }

    /// The snapshots of the other repositories that an answer began with. Each of them has to be there
    /// still.
    pub fn others_again(
        &self,
        across: Option<&Across>,
        snapshots: &[Digest],
    ) -> Result<Others, CodeError> {
        let snapshots: BTreeSet<Digest> = snapshots.iter().copied().collect();
        let found = self.each_other(across, |_, states| {
            let mut found = snapshots.iter();
            Ok(found.find_map(|snapshot| shelf::named(states, *snapshot, shelf::is_branch)))
        })?;
        if found.snapshots.len() == snapshots.len() {
            Ok(found)
        } else {
            Err(CodeError::ViewExpired)
        }
    }

    /// Goes through the other repositories and takes the generation that `choose` finds in each.
    fn each_other(
        &self,
        across: Option<&Across>,
        choose: impl for<'s> Fn(&RepoId, &'s [TargetState]) -> Result<Option<&'s Generation>, CodeError>,
    ) -> Result<Others, CodeError> {
        let mut others = Others::default();
        let Some(named) = across else {
            return Ok(others);
        };
        if named.contains_key(&self.repo) {
            return Err(EngineError::RepositoryTwice.into());
        }
        for (repo, repository) in self.access.readable() {
            if *repo == self.repo {
                continue;
            }
            match choose(repo, &self.states_of(repository)?)? {
                Some(found) => {
                    let found = self.on_shelf(repository, found);
                    others.snapshots.push((repo.clone(), found));
                }
                None => others.missing.push(repository.clone()),
            }
        }
        let closed = named
            .keys()
            .filter(|repo| self.access.require_read(repo).is_err());
        let closed = closed.filter_map(|repo| RepositoryId::parse(repo.as_str()).ok());
        others.missing.extend(closed);
        Ok(others)
    }

    /// Keeps snapshots for whoever goes on with the answer.
    pub fn lend<'s>(
        &self,
        snapshots: impl IntoIterator<Item = &'s SnapshotRef>,
    ) -> Result<(), CodeError> {
        let until = Moment((self.view.at + LEASE).unix_timestamp());
        for snapshot in snapshots {
            self.deps.archive.lease(snapshot, until)?;
        }
        Ok(())
    }

    /// Keeps the snapshots of an answer that was just made. One that was swept meanwhile is gone, and
    /// whoever goes on is told so then.
    pub fn lend_if_there<'s>(
        &self,
        snapshots: impl IntoIterator<Item = &'s SnapshotRef>,
    ) -> Result<(), CodeError> {
        let until = Moment((self.view.at + LEASE).unix_timestamp());
        for snapshot in snapshots {
            match self.deps.archive.lease(snapshot, until) {
                Ok(()) | Err(ArchiveError::NoSnapshot) => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    /// Opens a snapshot.
    pub fn open(&self, snapshot: &SnapshotRef) -> Result<Box<Graph>, CodeError> {
        Ok(self.deps.reads.reader(snapshot)?)
    }

    /// A graph as the caller sees it.
    pub fn seen<'g>(&self, graph: &'g Graph) -> Result<Seen<'g>, CodeError> {
        Ok(Visible::of(Some(graph), &self.scope)?)
    }

    /// The time that the question has from now on.
    pub fn deadline(&self) -> Deadline {
        self.deadline_without(Duration::ZERO)
    }

    /// The time that the question has from now on, but for this much of it.
    pub fn deadline_without(&self, spent: Duration) -> Deadline {
        Deadline::after(self.deps.clock.clone(), QUESTION_TIME - spent)
    }

    /// The snapshots whose texts may be shown now.
    pub fn shown<'s>(
        &self,
        snapshots: impl IntoIterator<Item = (&'s RepoId, &'s SnapshotRef)>,
    ) -> Shown {
        snapshots
            .into_iter()
            .filter(|(repo, _)| self.view.has_texts(repo))
            .map(|(_, snapshot)| (snapshot.shelf.repository.clone(), snapshot.clone()))
            .collect()
    }
}

impl Others {
    /// Opens the snapshots.
    pub fn open(&self, asking: &Asking) -> Result<Vec<Box<Graph>>, CodeError> {
        let snapshots = self.snapshots.iter();
        snapshots
            .map(|(_, snapshot)| asking.open(snapshot))
            .collect()
    }

    /// The snapshots without their repositories.
    pub fn refs(&self) -> impl Iterator<Item = &SnapshotRef> {
        self.snapshots.iter().map(|(_, snapshot)| snapshot)
    }

    /// Says of the repositories that are missing that they are.
    pub fn without<'a, R: GraphReader + ?Sized>(
        &self,
        federation: Federation<'a, R>,
    ) -> Federation<'a, R> {
        let missing = self.missing.iter().cloned();
        missing.fold(federation, Federation::without)
    }
}

/// The limits of one part of an answer.
pub(crate) fn limits(depth: u32, nodes: usize, bytes: usize) -> Result<Limits, CodeError> {
    Ok(Limits::new(depth, nodes, bytes.min(MOST_BYTES))?)
}
