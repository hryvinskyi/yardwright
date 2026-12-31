//! Finds what a request names in the project, or refuses with what is not there.

use std::collections::BTreeSet;

use yw_domain::area::QualifiedArea;
use yw_domain::handle::Handle;
use yw_domain::ids::{ItemId, NoteId, SessionId};
use yw_domain::settings::ProjectSettings;

use crate::actor::Actor;
use crate::error::{AppError, Missing};
use crate::records::{ItemRecord, MemberRecord, SessionRecord, StoredNote};
use crate::work::Work;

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
