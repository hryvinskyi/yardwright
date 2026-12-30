//! How a project gets a member, and a member their token.

use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::handle::Handle;
use yw_domain::ids::MemberId;
use yw_domain::member::{DisplayName, ExternalLogin, Role};
use yw_domain::program;

use crate::dependencies::Dependencies;
use crate::error::{AppError, Duplicate};
use crate::ports::{IdGen, TokenGenerator, TokenHasher};
use crate::records::{MemberRecord, ProjectRecord, TokenRecord};
use crate::token::{SecretToken, TokenHash};
use crate::use_cases::InitializedProject;
use crate::work::Work;

/// A member about to join a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMember {
    /// The handle, unique within the project.
    pub handle: Handle,
    /// The name it is shown by.
    pub display_name: DisplayName,
    /// Its login in an outside system, when it has one.
    pub external_login: Option<ExternalLogin>,
}

/// Whether somebody of `members` who is still in the project, `besides` aside, goes by the login. A
/// login belongs to one of them, since what is done under it outside is put down to them.
pub(crate) fn is_login_taken(
    members: &[MemberRecord],
    login: &ExternalLogin,
    besides: Option<MemberId>,
) -> bool {
    members.iter().any(|member| {
        let known = member.external_login.as_ref();
        besides != Some(member.id)
            && member.is_present()
            && known.is_some_and(|known| known.is_same_as(login))
    })
}

/// Adds members to a project and issues their tokens.
#[derive(Clone)]
pub(crate) struct Enrolment {
    ids: Arc<dyn IdGen>,
    tokens: Arc<dyn TokenGenerator>,
    hasher: Arc<dyn TokenHasher>,
}

impl Enrolment {
    /// Built from what a use case may be built from.
    pub(crate) fn new(deps: &Dependencies) -> Self {
        Self {
            ids: deps.ids.clone(),
            tokens: deps.tokens.clone(),
            hasher: deps.hasher.clone(),
        }
    }

    /// Stores a new member of the transaction's project, refusing a handle already taken there,
    /// by a member present or removed, every name the program goes by, since it writes as itself
    /// under them, and a login another member there goes by.
    pub(crate) async fn add_member(
        &self,
        work: &mut Work,
        new: NewMember,
        role: Role,
        at: OffsetDateTime,
    ) -> Result<MemberRecord, AppError> {
        let project = work.project_id();
        let reserved = program::is_name(new.handle.as_str());
        if reserved || work.member_by_handle(project, &new.handle).await?.is_some() {
            return Err(AppError::Duplicate(Duplicate::Handle(new.handle)));
        }
        if let Some(login) = &new.external_login {
            let members = work.members(project).await?;
            if is_login_taken(&members, login, None) {
                return Err(AppError::Duplicate(Duplicate::Login(login.clone())));
            }
        }
        let member = MemberRecord {
            id: MemberId(self.ids.next()),
            handle: new.handle,
            display_name: new.display_name,
            external_login: new.external_login,
            role,
            created_at: at,
            removed_at: None,
        };
        work.insert_member(project, &member).await?;
        Ok(member)
    }

    /// Stores `project` with its first admin, and issues the admin's token as
    /// [`Enrolment::issue_token`] does. The transaction acts in that project.
    pub(crate) async fn open_project(
        &self,
        mut work: Work,
        project: ProjectRecord,
        admin: NewMember,
        again_key: Option<TokenHash>,
    ) -> Result<InitializedProject, AppError> {
        let now = project.created_at;
        work.insert_project(&project).await?;
        let admin = self.add_member(&mut work, admin, Role::Admin, now).await?;
        let token = self
            .issue_token(&mut work, admin.id, again_key, now)
            .await?;
        work.commit_quietly().await?;
        Ok(InitializedProject {
            project,
            admin,
            token,
        })
    }

    /// Replaces the token that `member` of the transaction's project was given for the request of this
    /// key, and that whoever asked never read. `None`, changing nothing, when no token given for that
    /// key works any more.
    pub(crate) async fn replace_lost_token(
        &self,
        work: &mut Work,
        member: MemberId,
        key: TokenHash,
        at: OffsetDateTime,
    ) -> Result<Option<SecretToken>, AppError> {
        let project = work.project_id();
        let tokens = work.tokens_of(project, member).await?;
        let of_this_request =
            |token: &&TokenRecord| token.is_active() && token.again_key.as_ref() == Some(&key);
        let Some(lost) = tokens.iter().find(of_this_request) else {
            return Ok(None);
        };
        work.revoke_token(project, &lost.hash, at).await?;
        let token = self.issue_token(work, member, Some(key), at).await?;
        Ok(Some(token))
    }

    /// Issues a token for a member of the transaction's project and stores its hash, beside the hash
    /// of the key it was asked for with, when there was one. The secret is returned once and kept
    /// nowhere.
    pub(crate) async fn issue_token(
        &self,
        work: &mut Work,
        member: MemberId,
        again_key: Option<TokenHash>,
        at: OffsetDateTime,
    ) -> Result<SecretToken, AppError> {
        let project = work.project_id();
        let token = self.tokens.generate();
        let record = TokenRecord {
            hash: self.hasher.hash(&token),
            prefix: token.prefix(),
            member,
            created_at: at,
            revoked_at: None,
            again_key,
        };
        work.insert_token(project, &record).await?;
        Ok(token)
    }
}
