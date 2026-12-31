//! Who may read, publish and go back.

use std::collections::{BTreeMap, BTreeSet};

use yw_app::records::MemberRecord;
use yw_code_engine::Scope;
use yw_code_model::names::RepositoryId;
use yw_code_model::publication::Target;
use yw_domain::member::Role;
use yw_domain::repo::RepoId;

use crate::error::CodeError;
use crate::project::ProjectView;

/// What one member may do with the graphs of a project at one moment.
#[derive(Debug, Clone)]
pub(crate) struct CodeAccess {
    /// Every repository of the project.
    repositories: BTreeMap<RepoId, Rights>,
}

/// What a member may do with one repository.
#[derive(Debug, Clone)]
struct Rights {
    /// The repository as the graphs name it.
    name: RepositoryId,
    reads: bool,
    publishes: Publishes,
}

/// The targets that a member may publish and turn to another generation.
#[derive(Debug, Clone)]
enum Publishes {
    Everything,
    /// These branches and their bases.
    Branches(BTreeSet<String>),
}

impl CodeAccess {
    /// What the member may do in the project at the moment of the view.
    ///
    /// A repository is read by the members that its settings name, admins no more than others, or by
    /// every member when they name none. An admin and the importer publish every target; a member
    /// publishes the branches that their live claims record, with the bases of these branches. The
    /// default branch is never one of these: whoever claims names the branch themselves, and every
    /// question that names none is answered from the default one.
    pub fn of(member: &MemberRecord, view: &ProjectView) -> Result<Self, CodeError> {
        let mut repositories = BTreeMap::new();
        for spec in view.settings.repos() {
            // No graph can be of a repository that the graphs have no name for.
            let Ok(name) = RepositoryId::parse(spec.id.as_str()) else {
                continue;
            };
            let publishes = match member.role {
                Role::Admin | Role::Importer => Publishes::Everything,
                Role::Member => {
                    let default = view.default_branch(&spec.id)?.name;
                    let own = view.live_claims().filter(|claim| claim.member == member.id);
                    let branches = own.filter_map(|claim| claim.branch(&spec.id));
                    let branches = branches.filter(|branch| **branch != default);
                    Publishes::Branches(branches.map(ToString::to_string).collect())
                }
            };
            let rights = Rights {
                name,
                reads: spec.code.is_read_by(&member.handle),
                publishes,
            };
            repositories.insert(spec.id.clone(), rights);
        }
        Ok(Self { repositories })
    }

    /// Refuses whoever does not read the repository, as if it was not there; otherwise the name it
    /// has in the graphs.
    pub fn require_read(&self, repo: &RepoId) -> Result<&RepositoryId, CodeError> {
        let rights = self.repositories.get(repo).filter(|rights| rights.reads);
        rights
            .map(|rights| &rights.name)
            .ok_or(CodeError::NoRepository)
    }

    /// Refuses whoever publishes nothing of the repository. One who does not read it either is told
    /// that it is not there.
    pub fn require_publisher(&self, repo: &RepoId) -> Result<&RepositoryId, CodeError> {
        let rights = self.repositories.get(repo).ok_or(CodeError::NoRepository)?;
        if rights.publishes.is_anything() {
            return Ok(&rights.name);
        }
        Err(rights.refusal())
    }

    /// Refuses whoever may not publish the target, as [`CodeAccess::require_publisher`] does.
    pub fn require_publish(
        &self,
        repo: &RepoId,
        target: &Target,
    ) -> Result<&RepositoryId, CodeError> {
        let rights = self.repositories.get(repo).ok_or(CodeError::NoRepository)?;
        if rights.publishes.holds(target) {
            return Ok(&rights.name);
        }
        Err(rights.refusal())
    }

    /// Whether the member may publish the target, and turn it to another generation.
    pub fn publishes(&self, repo: &RepoId, target: &Target) -> bool {
        self.require_publish(repo, target).is_ok()
    }

    /// The repositories that the member reads, each with its name in the graphs.
    pub fn readable(&self) -> impl Iterator<Item = (&RepoId, &RepositoryId)> {
        let readable = self.repositories.iter().filter(|(_, rights)| rights.reads);
        readable.map(|(repo, rights)| (repo, &rights.name))
    }

    /// What the member reads, as the engine takes it.
    pub fn scope(&self) -> Scope {
        let readable = self.readable();
        let scope = readable.fold(Scope::default(), |scope, (_, name)| {
            scope.open(name.clone())
        });
        if self.repositories.values().all(|rights| rights.reads) {
            scope.whole_project()
        } else {
            scope
        }
    }
}

impl Rights {
    fn refusal(&self) -> CodeError {
        if self.reads {
            CodeError::MayNotPublish
        } else {
            CodeError::NoRepository
        }
    }
}

impl Publishes {
    fn is_anything(&self) -> bool {
        match self {
            Self::Everything => true,
            Self::Branches(branches) => !branches.is_empty(),
        }
    }

    fn holds(&self, target: &Target) -> bool {
        let (Target::Branch(branch) | Target::BaseOf(branch)) = target;
        match self {
            Self::Everything => true,
            Self::Branches(branches) => branches.contains(branch),
        }
    }
}
