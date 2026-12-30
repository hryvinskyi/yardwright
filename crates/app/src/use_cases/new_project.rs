//! Making a project from inside another one.

use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::ids::ProjectId;
use yw_domain::member::SENT_AGAIN_WITHIN;
use yw_domain::project::{ProjectLook, ProjectSlug};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Duplicate, ProjectRefused};
use crate::ports::{Clock, IdGen, Store, TokenHasher};
use crate::records::{MemberRecord, ProjectRecord};
use crate::token::{SecretToken, TokenHash};
use crate::use_cases::InitializedProject;
use crate::use_cases::enrolment::{Enrolment, NewMember};
use crate::work::Work;

/// Who makes the projects of a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewProjects {
    /// Its operator, on the server's own command line, and nobody else.
    Operator,
    /// The operator, and the admins of the projects it holds.
    Admins,
}

/// A project to be made.
#[derive(Debug)]
pub struct NewProjectInput {
    /// Its slug.
    pub slug: ProjectSlug,
    /// How it is to look.
    pub look: ProjectLook,
    /// A secret of the page or the command that asks, so that the same request sent again is known as
    /// theirs.
    pub key: SecretToken,
}

/// Makes a project for an admin of another one on the same server. They are its first admin, under the
/// handle, the name and the login they have in their own.
pub struct NewProject {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    hasher: Arc<dyn TokenHasher>,
    enrolment: Enrolment,
}

impl NewProject {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            hasher: deps.hasher.clone(),
            enrolment: Enrolment::new(deps),
        }
    }

    /// Makes the project on a server where `allowed` make projects.
    ///
    /// The token in the answer is kept nowhere. So the same key sent again soon after, by whoever made
    /// the project, replaces the token they never read with a new one, and makes no second project.
    ///
    /// # Errors
    /// [`ProjectRefused::LeftToOperator`] on a server where only the operator makes projects;
    /// [`AppError::Forbidden`] for anybody but an admin, and for an admin who is none any more;
    /// [`AppError::Duplicate`] when a project of the slug exists; [`AppError::Store`] when the store
    /// fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        allowed: NewProjects,
        input: NewProjectInput,
    ) -> Result<InitializedProject, AppError> {
        match allowed {
            NewProjects::Operator => return Err(ProjectRefused::LeftToOperator.into()),
            NewProjects::Admins => {}
        }
        let now = self.clock.now();
        let key = self.hasher.hash(&input.key);
        let mut work = Work::begin_administering(&*self.store, actor).await?;
        let creator = work.member(actor.project, actor.member).await?;
        let creator = creator.ok_or(AppError::Unauthorized)?;
        if let Some(there) = work.project_by_slug(&input.slug).await? {
            let work = work.turned_to(there.id);
            return self.again(work, there, &creator, key, now).await;
        }
        let project = ProjectRecord {
            look: input.look,
            ..ProjectRecord::new(ProjectId(self.ids.next()), input.slug, now)
        };
        let admin = NewMember {
            handle: creator.handle,
            display_name: creator.display_name,
            external_login: creator.external_login,
        };
        let work = work.turned_to(project.id);
        self.enrolment
            .open_project(work, project, admin, Some(key))
            .await
    }

    /// Answers the request of this key again when `project` was just made for it by `creator`.
    async fn again(
        &self,
        mut work: Work,
        project: ProjectRecord,
        creator: &MemberRecord,
        key: TokenHash,
        now: OffsetDateTime,
    ) -> Result<InitializedProject, AppError> {
        let taken = || AppError::Duplicate(Duplicate::Project(project.slug.clone()));
        if now - project.created_at > SENT_AGAIN_WITHIN {
            return Err(taken());
        }
        let admin = work.member_by_handle(project.id, &creator.handle).await?;
        let admin = admin.filter(MemberRecord::is_present).ok_or_else(taken)?;
        let token = self
            .enrolment
            .replace_lost_token(&mut work, admin.id, key, now)
            .await?
            .ok_or_else(taken)?;
        work.commit_quietly().await?;
        Ok(InitializedProject {
            project,
            admin,
            token,
        })
    }
}

#[cfg(test)]
#[path = "new_project_tests.rs"]
mod tests;
