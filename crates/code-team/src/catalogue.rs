//! What is published of the repositories of a project.

use serde::{Deserialize, Serialize};

use yw_app::Actor;
use yw_code_model::publication::{Generation, Moment, Move, Pointer, Target, TargetState};
use yw_code_model::snapshot::Revision;
use yw_domain::handle::Handle;
use yw_domain::repo::RepoId;

use crate::access::CodeAccess;
use crate::blocking::{Lane, done};
use crate::branches::DefaultBranch;
use crate::dependencies::Dependencies;
use crate::error::CodeError;
use crate::project::ProjectView;
use crate::publishing::PublicationView;

/// What a member may know of the graphs that are published.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalogue {
    /// The repositories that they read, and those of which they publish something.
    pub repositories: Vec<RepositoryEntry>,
}

/// What is published of a repository. Whoever publishes and does not read it is told of the targets
/// that they may publish, and of these only where they stand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryEntry {
    /// The repository.
    pub repository: RepoId,
    /// Whether the caller reads its graph.
    pub readable: bool,
    /// Whether texts of its source are kept.
    pub texts: bool,
    /// Its default branch. A publisher needs it for the commit at which another branch left it.
    pub branch: DefaultBranch,
    /// What is published, target by target.
    pub targets: Vec<TargetEntry>,
    /// The publications that have not ended.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub publications: Vec<PublicationView>,
}

/// A target with what is kept of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetEntry {
    /// The target.
    pub target: Target,
    /// Where it stands.
    pub pointer: Pointer,
    /// Its generations, the newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub generations: Vec<Generation>,
    /// The moves to these generations, the last first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<MoveEntry>,
}

/// One move of a target to a generation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveEntry {
    /// Which move it was, counted from one.
    pub moved: u64,
    /// The generation it led to.
    pub generation: u64,
    /// Who moved it; none when nothing is known of them any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<Handle>,
    /// When.
    pub at: Moment,
    /// The revision that the target was at before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced: Option<Revision>,
    /// Whether the revision was put there although it does not come after that one.
    pub out_of_order: bool,
    /// Whether it went to a generation that was there already.
    pub back: bool,
}

/// Tells what is published.
pub struct Catalog {
    deps: Dependencies,
}

impl Catalog {
    /// Builds the use case from its ports.
    pub fn new(deps: &Dependencies) -> Self {
        Self { deps: deps.clone() }
    }

    /// The repositories of the project with what the caller may know of each.
    ///
    /// # Errors
    /// [`CodeError`] when the caller is no longer in the project, or the records cannot be read.
    pub async fn execute(&self, actor: &Actor) -> Result<Catalogue, CodeError> {
        let view = ProjectView::now(&self.deps, actor.project).await?;
        let access = view.access(actor.member)?;
        let deps = self.deps.clone();
        let list = move || catalogue(&deps, &view, &access);
        done(&*self.deps.blocking, Lane::Read, list).await
    }
}

fn catalogue(
    deps: &Dependencies,
    view: &ProjectView,
    access: &CodeAccess,
) -> Result<Catalogue, CodeError> {
    let mut repositories = Vec::new();
    for spec in view.settings.repos() {
        let repo = &spec.id;
        if let Ok(name) = access.require_read(repo) {
            let shelf = view.shelf(name);
            let publications = deps.archive.publications(&shelf)?.into_iter();
            let open = publications.filter(|one| one.state.is_open());
            let targets = deps.archive.targets(&shelf)?.into_iter();
            repositories.push(RepositoryEntry {
                repository: repo.clone(),
                readable: true,
                texts: view.has_texts(repo),
                branch: view.default_branch(repo)?,
                targets: targets.map(|state| whole(state, view)).collect(),
                publications: open.map(|one| PublicationView::of(one, view)).collect(),
            });
        } else if let Ok(name) = access.require_publisher(repo) {
            let targets = deps.archive.targets(&view.shelf(name))?.into_iter();
            let own = targets.filter(|state| access.publishes(repo, &state.target));
            repositories.push(RepositoryEntry {
                repository: repo.clone(),
                readable: false,
                texts: view.has_texts(repo),
                branch: view.default_branch(repo)?,
                targets: own.map(pointer_only).collect(),
                publications: Vec::new(),
            });
        }
    }
    Ok(Catalogue { repositories })
}

fn whole(state: TargetState, view: &ProjectView) -> TargetEntry {
    let moves = state.moves.into_iter();
    TargetEntry {
        target: state.target,
        pointer: state.pointer,
        generations: state.generations,
        moves: moves.map(|step| told(step, view)).collect(),
    }
}

fn pointer_only(state: TargetState) -> TargetEntry {
    TargetEntry {
        target: state.target,
        pointer: state.pointer,
        generations: Vec::new(),
        moves: Vec::new(),
    }
}

fn told(step: Move, view: &ProjectView) -> MoveEntry {
    MoveEntry {
        moved: step.moved,
        generation: step.generation,
        by: view.handle_of(&step.by),
        at: step.at,
        replaced: step.replaced,
        out_of_order: step.out_of_order,
        back: step.back,
    }
}
