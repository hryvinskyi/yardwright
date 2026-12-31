//! What has to be known of a project before its graphs are looked at.

use std::collections::{BTreeMap, BTreeSet};

use time::OffsetDateTime;

use yw_app::AppError;
use yw_app::ports::Tx;
use yw_app::records::{Closed, MemberRecord, ProjectRecord};
use yw_code_model::names::RepositoryId;
use yw_code_model::publication::{Moment, PublisherId};
use yw_code_model::snapshot::Shelf;
use yw_domain::claim::Claim;
use yw_domain::handle::Handle;
use yw_domain::hot_rule::HotRuleRegistry;
use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;
use yw_domain::settings::ProjectSettings;

use crate::access::CodeAccess;
use crate::branches::{BranchGround, DefaultBranch};
use crate::dependencies::Dependencies;
use crate::error::CodeError;

/// The default branch of a repository of which nothing says it.
const USUAL_BRANCH: &str = "main";

/// The records of a project that say who may do what with its graphs, as they were at one moment.
/// No transaction is open once this is there.
pub(crate) struct ProjectView {
    /// The moment.
    pub at: OffsetDateTime,
    /// The settings.
    pub settings: ProjectSettings,
    project: ProjectRecord,
    /// Every member, those who left among them.
    members: Vec<MemberRecord>,
    claims: Vec<Claim>,
    /// The default branches that the forge named.
    on_the_forge: BTreeMap<RepoId, BranchName>,
}

impl ProjectView {
    /// Reads the project of a caller.
    pub async fn now(deps: &Dependencies, project: ProjectId) -> Result<Self, CodeError> {
        let at = deps.clock.now();
        let mut tx = deps.store.read().await?;
        let view = Self::read(&mut *tx, &deps.hot_rules, project, at).await?;
        Ok(view.ok_or(AppError::Unauthorized)?)
    }

    /// Reads a project in a transaction that others read in too; none when it is not there.
    pub async fn read(
        tx: &mut dyn Tx,
        hot_rules: &HotRuleRegistry,
        id: ProjectId,
        at: OffsetDateTime,
    ) -> Result<Option<Self>, CodeError> {
        let Some(project) = tx.project(id).await? else {
            return Ok(None);
        };
        let document = tx.settings(id).await?.unwrap_or_default();
        let settings =
            ProjectSettings::parse(&document, hot_rules).map_err(AppError::StoredSettings)?;
        let mut on_the_forge = BTreeMap::new();
        let tracked = settings.tracker().map(|tracker| tracker.repos());
        for tracked in tracked.unwrap_or_default() {
            if let Some(known) = tx.forge_default_branch(id, &tracked.repo).await? {
                on_the_forge.insert(tracked.id.clone(), known.name);
            }
        }
        Ok(Some(Self {
            at,
            project,
            members: tx.members(id).await?,
            claims: tx.claims(id).await?,
            settings,
            on_the_forge,
        }))
    }

    /// The moment as an archive counts it.
    pub fn moment(&self) -> Moment {
        Moment(self.at.unix_timestamp())
    }

    /// What a member may do now, by the role they have now.
    pub fn access(&self, member: MemberId) -> Result<CodeAccess, CodeError> {
        let mut members = self.members.iter();
        let member = members.find(|one| one.id == member && one.is_present());
        let member = member.ok_or(AppError::Unauthorized)?;
        CodeAccess::of(member, self)
    }

    /// Refuses a change of a project that takes none: one that moved to another server, or is to be deleted.
    pub fn require_here(&self) -> Result<(), CodeError> {
        let refused = match self.project.closed() {
            None => return Ok(()),
            Some(Closed::Moved(moved)) => AppError::ProjectMoved {
                to: moved.to.clone(),
            },
            Some(Closed::Ends(ends)) => {
                let mut members = self.members.iter();
                let asked = members.find(|member| Some(member.id) == ends.by);
                AppError::ProjectEnds {
                    at: ends.at,
                    by: asked.map(|admin| admin.handle.clone()),
                }
            }
        };
        Err(CodeError::App(refused))
    }

    /// Where the snapshots of a repository are kept. No other project ever has this shelf, one that
    /// gets the same number in a new store included.
    pub fn shelf(&self, repository: &RepositoryId) -> Shelf {
        let begun = self.project.created_at.unix_timestamp();
        Shelf {
            project: format!("{}-{begun}", self.project.id),
            repository: repository.clone(),
        }
    }

    /// The shelf of a repository of the settings; none when no graph can be of it.
    pub fn shelf_of(&self, repo: &RepoId) -> Option<Shelf> {
        let name = RepositoryId::parse(repo.as_str()).ok()?;
        Some(self.shelf(&name))
    }

    /// The branch that a question which names none is about.
    pub fn default_branch(&self, repo: &RepoId) -> Result<DefaultBranch, CodeError> {
        let settings = self.settings.repo(repo);
        let (name, ground) = if let Some(name) = settings.and_then(|spec| spec.code.branch.as_ref())
        {
            (name.clone(), BranchGround::Settings)
        } else if let Some(name) = self.on_the_forge.get(repo) {
            (name.clone(), BranchGround::Forge)
        } else {
            let usual = BranchName::parse(USUAL_BRANCH).map_err(|_| CodeError::Interrupted)?;
            (usual, BranchGround::Assumed)
        };
        Ok(DefaultBranch { name, ground })
    }

    /// Whether the settings admit texts of the repository's source.
    pub fn has_texts(&self, repo: &RepoId) -> bool {
        self.settings.repo(repo).is_some_and(|spec| spec.code.texts)
    }

    /// The claims that are live.
    pub fn live_claims(&self) -> impl Iterator<Item = &Claim> {
        let stale_after = self.settings.stale_after();
        let claims = self.claims.iter();
        claims.filter(move |claim| claim.is_live(self.at, stale_after))
    }

    /// The branches that live claims record in a repository.
    pub fn live_branches(&self, repo: &RepoId) -> BTreeSet<String> {
        let branches = self.live_claims().filter_map(|claim| claim.branch(repo));
        branches.map(ToString::to_string).collect()
    }

    /// Who a publisher is, also after they left.
    pub fn handle_of(&self, publisher: &PublisherId) -> Option<Handle> {
        let id = member_of(publisher)?;
        let member = self.members.iter().find(|member| member.id == id);
        member.map(|member| member.handle.clone())
    }
}

/// The member as the archive names them.
pub(crate) fn publisher(member: MemberId) -> PublisherId {
    PublisherId(member.to_string())
}

/// The member that the archive names.
pub(crate) fn member_of(publisher: &PublisherId) -> Option<MemberId> {
    publisher.0.parse().ok().map(MemberId)
}
