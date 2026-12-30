//! Steps several use cases share: finding the caller's session and an item, resolving the areas a
//! person named, issuing a token, ending a claim.

use std::collections::BTreeSet;
use std::sync::Arc;

use time::{Duration, OffsetDateTime};

use yw_domain::area::QualifiedArea;
use yw_domain::claim::Claim;
use yw_domain::handle::Handle;
use yw_domain::ids::{ItemId, MemberId, NoteId, SessionId};
use yw_domain::member::Role;
use yw_domain::program;
use yw_domain::review::PrRef;
use yw_domain::run::OpenRun;
use yw_domain::settings::ProjectSettings;
use yw_domain::tracker::{IssueNumber, TrackerRepo};

use crate::actor::Actor;
use crate::error::{AppError, Duplicate, Missing};
use crate::ports::{IdGen, TokenGenerator, TokenHasher};
use crate::records::{ItemRecord, MemberRecord, SessionRecord, StoredNote, TokenRecord};
use crate::token::SecretToken;
use crate::work::Work;
use yw_domain::member::DisplayName;
use yw_domain::member::ExternalLogin;

/// Whether an event at `at` is the one that opened the claim made at `claimed_at`. A store can hold
/// claims whose instant was read from the clock right after their event's, so the two may differ by
/// less than anybody could take to claim an item twice.
pub(crate) fn opened_claim(at: OffsetDateTime, claimed_at: OffsetDateTime) -> bool {
    (at - claimed_at).abs() < Duration::milliseconds(1)
}

/// Where the tracker has the pull request; `None` for one that no repository it reads can hold.
pub(crate) fn tracked_pull(pr: &PrRef) -> Option<(TrackerRepo, IssueNumber)> {
    let repo = TrackerRepo::parse(pr.repo_path()).ok()?;
    let number = IssueNumber::new(pr.number()).ok()?;
    Some((repo, number))
}

/// The caller's session of this id. A session of another member, or of another project, is reported
/// as missing.
pub(crate) async fn own_session(
    work: &mut Work,
    actor: &Actor,
    id: SessionId,
) -> Result<SessionRecord, AppError> {
    let project = work.project_id();
    work.session(project, id)
        .await?
        .filter(|session| session.member == actor.member)
        .ok_or(AppError::NotFound(Missing::Session(id)))
}

/// The runs of `member` that are not over, the one started last first.
pub(crate) async fn open_runs(work: &mut Work, member: MemberId) -> Result<Vec<OpenRun>, AppError> {
    let project = work.project_id();
    let mut claims = work.claims(project).await?;
    claims.retain(|claim| claim.member == member);
    let runs = work.open_runs_of(project, member).await?;
    let open = |run| {
        let mut open = OpenRun { run, claim: None };
        let its_own = claims.iter().find(|claim| open.works_on(claim.item));
        open.claim = its_own.cloned();
        open
    };
    Ok(runs.into_iter().map(open).collect())
}

/// The item of this id in the transaction's project.
pub(crate) async fn existing_item(work: &mut Work, id: ItemId) -> Result<ItemRecord, AppError> {
    let project = work.project_id();
    work.item(project, id)
        .await?
        .ok_or(AppError::NotFound(Missing::Item(id)))
}

/// The note of this id on the item. A note of another item is reported as missing.
pub(crate) async fn existing_note(
    work: &mut Work,
    item: ItemId,
    id: NoteId,
) -> Result<StoredNote, AppError> {
    let project = work.project_id();
    work.note(project, id)
        .await?
        .filter(|stored| stored.note.item == item)
        .ok_or(AppError::NotFound(Missing::Note(id)))
}

/// The member of this handle in the transaction's project.
pub(crate) async fn member_by_handle(
    work: &mut Work,
    handle: &Handle,
) -> Result<MemberRecord, AppError> {
    let project = work.project_id();
    work.member_by_handle(project, handle)
        .await?
        .ok_or_else(|| AppError::NotFound(Missing::Member(handle.clone())))
}

/// The member of this handle who is still in the transaction's project; a member removed from it
/// is reported as missing, as one who never was.
pub(crate) async fn present_member_by_handle(
    work: &mut Work,
    handle: &Handle,
) -> Result<MemberRecord, AppError> {
    Some(member_by_handle(work, handle).await?)
        .filter(MemberRecord::is_present)
        .ok_or_else(|| AppError::NotFound(Missing::Member(handle.clone())))
}

/// Resolves areas as a person names them — `repo:area`, or a bare name one repository declares —
/// to their qualified names.
pub(crate) fn resolve_areas(
    settings: &ProjectSettings,
    texts: &[String],
) -> Result<BTreeSet<QualifiedArea>, AppError> {
    texts
        .iter()
        .map(|text| settings.resolve_area(text).map_err(AppError::from))
        .collect()
}

/// Removes a claim together with the paths recorded as shared under it, its footprints and every
/// overlap that names it.
pub(crate) async fn remove_claim(work: &mut Work, claim: &Claim) -> Result<(), AppError> {
    let project = work.project_id();
    work.delete_shared_paths(project, claim.item).await?;
    work.delete_footprints(project, claim.item).await?;
    work.delete_overlaps_of(project, claim.item).await?;
    work.delete_claim(project, claim.item).await?;
    Ok(())
}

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

/// Adds members to a project and issues their tokens.
#[derive(Clone)]
pub(crate) struct Enrolment {
    pub(crate) ids: Arc<dyn IdGen>,
    pub(crate) tokens: Arc<dyn TokenGenerator>,
    pub(crate) hasher: Arc<dyn TokenHasher>,
}

impl Enrolment {
    /// Stores a new member of the transaction's project, refusing a handle already taken there,
    /// by a member present or removed, and every name the program goes by, since it writes as
    /// itself under them.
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

    /// Issues a token for a member of the transaction's project and stores its hash. The secret is
    /// returned once and kept nowhere.
    pub(crate) async fn issue_token(
        &self,
        work: &mut Work,
        member: MemberId,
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
            again_key: None,
        };
        work.insert_token(project, &record).await?;
        Ok(token)
    }
}
