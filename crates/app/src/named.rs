//! Members named by handle and items by their reference beside their id, in the results and
//! refusals of the use cases.
//!
//! A use case reads the handles and references in the same transaction that decided, so a result
//! or refusal never names a member or an item as they were in another moment, and its caller opens
//! no second transaction to show who or what is meant.

use std::collections::BTreeMap;
use std::fmt;

use time::OffsetDateTime;

use yw_domain::claim::{Claim, ClaimRefused, HolderOnly, TakeoverRefused};
use yw_domain::edit::{HeldReason, PathVerdict, Verdict};
use yw_domain::event::Event;
use yw_domain::handle::Handle;
use yw_domain::ids::{ItemId, MemberId, MessageId};
use yw_domain::invitation::{Invitation, InvitationEnd};
use yw_domain::item::{AttachedFile, ExternalRef, Title};
use yw_domain::message::{Author, Importance, Recipients};
use yw_domain::ref_scheme::RefSchemeRegistry;
use yw_domain::review::{DropRefused, ReviewRefused};
use yw_domain::slot::{BeatRefused, SlotRefused};

use crate::error::AppError;
use crate::ports::StoreError;
use crate::records::{
    GrantRecord, ItemRecord, MessageRecord, ThreadRecord, ThreadSummary, TokenRecord,
};
use crate::work::Work;

/// A claim with its holder's handle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedClaim {
    /// The claim.
    pub claim: Claim,
    /// The handle of `claim.member`.
    pub holder: Handle,
}

/// A claim that ended, with its holder's handle and the item it was on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndedClaim {
    /// The claim, as it was when it ended.
    pub claim: NamedClaim,
    /// The item.
    pub item: ItemName,
}

/// A work item with its creator's handle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedItem {
    /// The item.
    pub item: ItemRecord,
    /// The handle of `item.created_by`.
    pub created_by: Handle,
}

/// A grant with the handles of its two members.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedGrant {
    /// The grant.
    pub record: GrantRecord,
    /// The handle of the holder who granted, `record.grant.from`.
    pub from: Handle,
    /// The handle of the member who may edit, `record.grant.to`.
    pub to: Handle,
}

/// A file with the handle of the member who attached it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedFile {
    /// The file.
    pub file: AttachedFile,
    /// The handle of `file.by`.
    pub by: Handle,
}

/// How a result names an item it mentions: its id, its reference and title, and the tracker's page
/// for it when its reference scheme has pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemName {
    /// The local id.
    pub id: ItemId,
    /// The reference in an outside tracker.
    pub external_ref: Option<ExternalRef>,
    /// The title.
    pub title: Title,
    /// The tracker's page.
    pub link: Option<String>,
}

impl ItemName {
    /// The name of a stored item, its page found through the reference schemes.
    pub(crate) fn of(record: &ItemRecord, schemes: &RefSchemeRegistry) -> Self {
        Self {
            id: record.id,
            external_ref: record.external_ref.clone(),
            title: record.title.clone(),
            link: record
                .external_ref
                .as_ref()
                .and_then(|reference| schemes.link(reference)),
        }
    }

    /// How the item reads in what yw writes: its reference when it has one, else `#` and its
    /// local id.
    pub(crate) fn label(&self) -> String {
        self.external_ref
            .as_ref()
            .map_or_else(|| format!("#{}", self.id), ToString::to_string)
    }

    /// How a command names the item: by its reference when it has one, else by its local id.
    pub(crate) fn key(&self) -> String {
        self.external_ref
            .as_ref()
            .map_or_else(|| self.id.to_string(), ToString::to_string)
    }
}

/// One path's verdict with the handles of the members it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedVerdict {
    /// The path and its verdict.
    pub verdict: PathVerdict,
    /// The handle of the member the verdict names — the holder of [`Verdict::HeldBy`], the grantor
    /// of [`Verdict::Granted`] — or `None` for a verdict that names nobody.
    pub member: Option<Handle>,
    /// The reference of the holder's item for [`Verdict::HeldBy`], when that item has one.
    pub item_ref: Option<ExternalRef>,
    /// For [`Verdict::AllowedWithNote`], the handles of its `touched_by`, in the same order; empty
    /// for every other verdict.
    pub touched_by: Vec<Handle>,
    /// The references of the items of `touched_by`, in the same order: `None` for an item without
    /// one.
    pub touched_refs: Vec<Option<ExternalRef>>,
    /// For a held path another member's claim already waits for, the handle of that claim's member
    /// and its item's reference, when it has one.
    pub waiting: Option<(Handle, Option<ExternalRef>)>,
}

/// Who wrote a message or started a thread, as a result names them: a member by handle, or yw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthorName {
    /// A member.
    Member(Handle),
    /// yw itself, writing in the project's name.
    Dibs,
}

impl AuthorName {
    /// The name yw goes by where an author is named.
    pub const DIBS: &'static str = "dibs";

    /// The member's handle; `None` for yw.
    pub fn handle(&self) -> Option<&Handle> {
        match self {
            Self::Member(handle) => Some(handle),
            Self::Dibs => None,
        }
    }

    /// Whether yw wrote it.
    pub fn is_dibs(&self) -> bool {
        matches!(self, Self::Dibs)
    }

    /// The name as text: the member's handle, or `dibs`.
    pub fn as_str(&self) -> &str {
        match self {
            Self::Member(handle) => handle.as_str(),
            Self::Dibs => Self::DIBS,
        }
    }
}

impl fmt::Display for AuthorName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A conversation with the handles of its author and recipients.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedThread {
    /// The thread.
    pub record: ThreadRecord,
    /// Who started it.
    pub author: AuthorName,
    /// The handles of the members `record.recipients` lists, in its order; empty for a thread
    /// addressed to the whole project.
    pub recipients: Vec<Handle>,
}

/// A message with its author named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedMessage {
    /// The message.
    pub record: MessageRecord,
    /// Who wrote it.
    pub author: AuthorName,
}

/// A thread with its counts as one reader sees them, its members named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedSummary {
    /// The thread.
    pub thread: NamedThread,
    /// How many messages it has.
    pub messages: u64,
    /// How many of them the reader has not read and did not write: always `unread_from_people`
    /// and `unread_from_dibs` together.
    pub unread: u64,
    /// How many of the unread ones a member wrote.
    pub unread_from_people: u64,
    /// How many of the unread ones yw wrote.
    pub unread_from_dibs: u64,
    /// How many of its messages members wrote, read or not, the reader's own included.
    pub from_people: u64,
    /// How many of its messages yw wrote, read or not.
    pub from_dibs: u64,
    /// The member who wrote its newest message from people, the reader included.
    pub last_from: Option<Handle>,
    /// The member who wrote its newest unread message from people.
    pub last_unread_from: Option<Handle>,
    /// When its newest message was written.
    pub last_message_at: Option<OffsetDateTime>,
    /// The message stored in it last.
    pub last_message: Option<MessageId>,
    /// The highest importance among its messages.
    pub importance: Importance,
    /// How many of its messages ask the reader for an acknowledgement they have not given.
    pub awaiting_ack: u64,
}

/// An event of the log with the handles of the members it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedEvent {
    /// The event.
    pub event: Event,
    /// The handle of every member `event.kind` names, by id.
    pub members: BTreeMap<MemberId, Handle>,
}

/// A token with its member's handle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedToken {
    /// The token.
    pub record: TokenRecord,
    /// The handle of `record.member`.
    pub member: Handle,
}

/// An invitation with the handles of the members it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedInvitation {
    /// The invitation.
    pub record: Invitation,
    /// The handle of the admin who made it; `None` for the service's operator.
    pub by: Option<Handle>,
    /// The handle of the member who joined with it, once somebody did.
    pub used_by: Option<Handle>,
}

/// A refusal of the domain with the handle of the member it names and the reference of the item
/// it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal<R> {
    /// Why.
    pub reason: R,
    /// The handle of the member [`NamesMember::member`] gives for `reason`; `None` exactly when the
    /// reason names nobody.
    pub member: Option<Handle>,
    /// The reference of the item [`NamesMember::item`] gives for `reason`, when the reason names an
    /// item and that item has a reference. Boxed, so a refusal stays small enough to travel in
    /// every result.
    pub item_ref: Option<Box<ExternalRef>>,
}

impl<R: fmt::Display> fmt::Display for Refusal<R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.reason.fmt(f)
    }
}

impl<R: fmt::Display + fmt::Debug> std::error::Error for Refusal<R> {}

/// A refusal that may name a member — the holder in the way — and the item they hold.
pub trait NamesMember {
    /// The member the refusal names, if it names one.
    fn member(&self) -> Option<MemberId>;

    /// The item of the member in the way, if the refusal names one.
    fn item(&self) -> Option<ItemId>;
}

impl NamesMember for ClaimRefused {
    fn member(&self) -> Option<MemberId> {
        match self {
            Self::HeldBy { member, .. }
            | Self::Stale { member, .. }
            | Self::AreaHeld { member, .. }
            | Self::WideOverlap { member, .. } => Some(*member),
            Self::AreaWaited { member, own, .. } => (!own).then_some(*member),
            Self::UnknownArea { .. }
            | Self::WideAndHeld { .. }
            | Self::KindFixed { .. }
            | Self::RunConflict => None,
        }
    }

    fn item(&self) -> Option<ItemId> {
        match self {
            Self::AreaHeld { item, .. }
            | Self::AreaWaited { item, .. }
            | Self::WideOverlap { item, .. } => Some(*item),
            Self::HeldBy { .. }
            | Self::Stale { .. }
            | Self::UnknownArea { .. }
            | Self::WideAndHeld { .. }
            | Self::KindFixed { .. }
            | Self::RunConflict => None,
        }
    }
}

impl NamesMember for TakeoverRefused {
    fn member(&self) -> Option<MemberId> {
        match self {
            Self::NotStale { member, .. }
            | Self::AreaHeld { member, .. }
            | Self::WideOverlap { member, .. } => Some(*member),
            Self::AreaWaited { member, own, .. } => (!own).then_some(*member),
            Self::NothingToTake
            | Self::OwnClaim
            | Self::UnknownArea { .. }
            | Self::WideAndHeld { .. } => None,
        }
    }

    fn item(&self) -> Option<ItemId> {
        match self {
            Self::AreaHeld { item, .. }
            | Self::AreaWaited { item, .. }
            | Self::WideOverlap { item, .. } => Some(*item),
            Self::NotStale { .. }
            | Self::NothingToTake
            | Self::OwnClaim
            | Self::UnknownArea { .. }
            | Self::WideAndHeld { .. } => None,
        }
    }
}

impl NamesMember for HolderOnly {
    fn member(&self) -> Option<MemberId> {
        match self {
            Self::NotHolder { member } => Some(*member),
            Self::NoClaim => None,
        }
    }

    fn item(&self) -> Option<ItemId> {
        None
    }
}

impl NamesMember for ReviewRefused {
    fn member(&self) -> Option<MemberId> {
        match self {
            Self::HolderOnly(refused) => refused.member(),
            Self::RecordedElsewhere { member, .. } => Some(*member),
            Self::Stale | Self::UnknownRepository { .. } => None,
        }
    }

    fn item(&self) -> Option<ItemId> {
        match self {
            Self::RecordedElsewhere { item, .. } => Some(*item),
            Self::HolderOnly(_) | Self::Stale | Self::UnknownRepository { .. } => None,
        }
    }
}

impl NamesMember for DropRefused {
    fn member(&self) -> Option<MemberId> {
        match self {
            Self::HolderOnly(refused) => refused.member(),
            Self::NotRecorded { .. } => None,
        }
    }

    fn item(&self) -> Option<ItemId> {
        None
    }
}

impl NamesMember for SlotRefused {
    fn member(&self) -> Option<MemberId> {
        match self {
            Self::NotHolder { member } | Self::NotStalled { member, .. } => Some(*member),
            Self::UnknownSlot { .. }
            | Self::HoldsOther { .. }
            | Self::NotHeld
            | Self::RunEnded
            | Self::NotWaiting
            | Self::OwnHold => None,
        }
    }

    fn item(&self) -> Option<ItemId> {
        None
    }
}

impl NamesMember for BeatRefused {
    fn member(&self) -> Option<MemberId> {
        match self {
            Self::TakenOver { by } => Some(*by),
            Self::Ended => None,
        }
    }

    fn item(&self) -> Option<ItemId> {
        None
    }
}

/// The handles of a project's members, read inside one transaction.
pub(crate) struct Names {
    handles: BTreeMap<MemberId, Handle>,
}

impl Names {
    /// Reads every member of the transaction's project.
    pub(crate) async fn load(work: &mut Work) -> Result<Self, AppError> {
        let project = work.project_id();
        let handles = work
            .members(project)
            .await?
            .into_iter()
            .map(|member| (member.id, member.handle))
            .collect();
        Ok(Self { handles })
    }

    /// The handle of a member a record names.
    ///
    /// # Errors
    /// [`AppError::Store`] when the project has no such member: the record refers to nobody.
    pub(crate) fn handle(&self, member: MemberId) -> Result<Handle, AppError> {
        self.handles.get(&member).cloned().ok_or_else(|| {
            AppError::Store(StoreError::Corrupt {
                what: format!("a record names member {member}, who does not exist"),
            })
        })
    }

    /// How an author is named: a member by their handle, or yw.
    ///
    /// # Errors
    /// [`AppError::Store`] when the author is a member the project does not have.
    pub(crate) fn author(&self, author: Author) -> Result<AuthorName, AppError> {
        match author {
            Author::Member(member) => self.handle(member).map(AuthorName::Member),
            Author::System => Ok(AuthorName::Dibs),
        }
    }

    /// The member of a handle, if the project has one.
    pub(crate) fn member(&self, handle: &Handle) -> Option<MemberId> {
        self.handles
            .iter()
            .find(|(_, known)| *known == handle)
            .map(|(id, _)| *id)
    }

    /// The claim with its holder's handle.
    pub(crate) fn claim(&self, claim: Claim) -> Result<NamedClaim, AppError> {
        Ok(NamedClaim {
            holder: self.handle(claim.member)?,
            claim,
        })
    }

    /// The item with its creator's handle.
    pub(crate) fn item(&self, item: ItemRecord) -> Result<NamedItem, AppError> {
        Ok(NamedItem {
            created_by: self.handle(item.created_by)?,
            item,
        })
    }

    /// The grant with the handles of its two members.
    pub(crate) fn grant(&self, record: GrantRecord) -> Result<NamedGrant, AppError> {
        Ok(NamedGrant {
            from: self.handle(record.grant.from)?,
            to: self.handle(record.grant.to)?,
            record,
        })
    }

    /// The thread with the handles of its author and recipients.
    pub(crate) fn thread(&self, record: ThreadRecord) -> Result<NamedThread, AppError> {
        let recipients = match &record.recipients {
            Recipients::Project => Vec::new(),
            Recipients::Members(members) => members
                .iter()
                .map(|member| self.handle(*member))
                .collect::<Result<_, _>>()?,
        };
        Ok(NamedThread {
            author: self.author(record.author)?,
            recipients,
            record,
        })
    }

    /// The message with its author's handle.
    pub(crate) fn message(&self, record: MessageRecord) -> Result<NamedMessage, AppError> {
        Ok(NamedMessage {
            author: self.author(record.author)?,
            record,
        })
    }

    /// The summary with the handles of its thread's members, and how many of its messages await
    /// the reader's acknowledgement.
    pub(crate) fn summary(
        &self,
        summary: ThreadSummary,
        awaiting_ack: u64,
    ) -> Result<NamedSummary, AppError> {
        Ok(NamedSummary {
            thread: self.thread(summary.thread)?,
            messages: summary.messages,
            unread: summary.unread,
            unread_from_people: summary.unread_from_people,
            unread_from_dibs: summary.unread_from_dibs,
            from_people: summary.from_people,
            from_dibs: summary.from_dibs,
            last_from: summary
                .last_from
                .map(|member| self.handle(member))
                .transpose()?,
            last_unread_from: summary
                .last_unread_from
                .map(|member| self.handle(member))
                .transpose()?,
            last_message_at: summary.last_message_at,
            last_message: summary.last_message,
            importance: summary.importance,
            awaiting_ack,
        })
    }

    /// The file with the handle of the member who attached it.
    pub(crate) fn file(&self, file: AttachedFile) -> Result<NamedFile, AppError> {
        Ok(NamedFile {
            by: self.handle(file.by)?,
            file,
        })
    }

    /// The event with the handles of the members it names.
    pub(crate) fn event(&self, event: Event) -> Result<NamedEvent, AppError> {
        let members = event
            .kind
            .members()
            .into_iter()
            .map(|member| Ok((member, self.handle(member)?)))
            .collect::<Result<_, AppError>>()?;
        Ok(NamedEvent { event, members })
    }

    /// The token with its member's handle.
    pub(crate) fn token(&self, record: TokenRecord) -> Result<NamedToken, AppError> {
        Ok(NamedToken {
            member: self.handle(record.member)?,
            record,
        })
    }

    /// The invitation with the handles of the members it names.
    pub(crate) fn invitation(&self, record: Invitation) -> Result<NamedInvitation, AppError> {
        let used_by = match record.end {
            Some(InvitationEnd::Used { member, .. }) => Some(member),
            Some(InvitationEnd::Withdrawn { .. }) | None => None,
        };
        let handle = |member: Option<MemberId>| member.map(|id| self.handle(id)).transpose();
        Ok(NamedInvitation {
            by: handle(record.by)?,
            used_by: handle(used_by)?,
            record,
        })
    }

    /// The verdict with the handles of the members it names; `item_ref` is the reference of the
    /// item it names and `touched_refs` those of the items its `touched_by` names, read by the
    /// caller.
    pub(crate) fn verdict(
        &self,
        verdict: PathVerdict,
        item_ref: Option<ExternalRef>,
        touched_refs: Vec<Option<ExternalRef>>,
        waiting_ref: Option<ExternalRef>,
    ) -> Result<NamedVerdict, AppError> {
        let waiting = if let Verdict::HeldBy {
            reason: HeldReason::AskHolder {
                waiting: Some(waiting),
            },
            ..
        } = &verdict.verdict
        {
            Some((self.handle(waiting.member)?, waiting_ref))
        } else {
            None
        };
        let (member, touched_by) = match &verdict.verdict {
            Verdict::HeldBy { member, .. } => (Some(self.handle(*member)?), Vec::new()),
            Verdict::Granted { by, .. } => (Some(self.handle(*by)?), Vec::new()),
            Verdict::AllowedWithNote { touched_by, .. } => (
                None,
                touched_by
                    .iter()
                    .map(|holder| self.handle(holder.member))
                    .collect::<Result<_, _>>()?,
            ),
            Verdict::Allowed | Verdict::NeedsClaim => (None, Vec::new()),
        };
        Ok(NamedVerdict {
            verdict,
            member,
            item_ref,
            touched_by,
            touched_refs,
            waiting,
        })
    }
}

/// The reference of the item of this id in the transaction's project, when it has one.
pub(crate) async fn item_ref(
    work: &mut Work,
    id: ItemId,
) -> Result<Option<ExternalRef>, StoreError> {
    let project = work.project_id();
    Ok(work
        .item(project, id)
        .await?
        .and_then(|item| item.external_ref))
}

/// The refusal as an [`AppError`] carrying the handle of the member and the reference of the item
/// it names, read in the transaction that refused; [`AppError::Store`] instead when they cannot be
/// read.
pub(crate) async fn refuse<R>(work: &mut Work, reason: R) -> AppError
where
    R: NamesMember,
    AppError: From<Refusal<R>>,
{
    let item_ref = match reason.item() {
        None => None,
        Some(id) => match item_ref(work, id).await {
            Ok(reference) => reference.map(Box::new),
            Err(error) => return AppError::Store(error),
        },
    };
    let member = match reason.member() {
        None => None,
        Some(id) => {
            let project = work.project_id();
            match work.member(project, id).await {
                Ok(Some(member)) => Some(member.handle),
                Ok(None) => {
                    return AppError::Store(StoreError::Corrupt {
                        what: format!("a claim names member {id}, who does not exist"),
                    });
                }
                Err(error) => return AppError::Store(error),
            }
        }
    };
    AppError::from(Refusal {
        reason,
        member,
        item_ref,
    })
}

#[cfg(test)]
mod tests {
    use time::OffsetDateTime;

    use yw_domain::area::QualifiedArea;
    use yw_domain::ids::ItemId;

    use super::*;

    #[test]
    fn each_refusal_names_the_member_in_the_way() {
        let at = OffsetDateTime::UNIX_EPOCH;
        let area = QualifiedArea::parse("api:billing").unwrap();
        let named: Vec<Option<MemberId>> = vec![
            ClaimRefused::HeldBy {
                member: MemberId(1),
                since: at,
                last_seen: at,
            }
            .member(),
            ClaimRefused::Stale {
                member: MemberId(2),
                last_seen: at,
            }
            .member(),
            ClaimRefused::AreaHeld {
                area: area.clone(),
                member: MemberId(3),
                item: ItemId(9),
            }
            .member(),
            ClaimRefused::UnknownArea { area: area.clone() }.member(),
            TakeoverRefused::NotStale {
                member: MemberId(4),
                last_seen: at,
            }
            .member(),
            TakeoverRefused::AreaHeld {
                area,
                member: MemberId(5),
                item: ItemId(9),
            }
            .member(),
            TakeoverRefused::NothingToTake.member(),
            TakeoverRefused::OwnClaim.member(),
            HolderOnly::NotHolder {
                member: MemberId(6),
            }
            .member(),
            HolderOnly::NoClaim.member(),
        ];
        let expected = [
            Some(1),
            Some(2),
            Some(3),
            None,
            Some(4),
            Some(5),
            None,
            None,
            Some(6),
            None,
        ];
        assert_eq!(
            named,
            expected.map(|n| n.map(MemberId)).to_vec(),
            "the members each refusal names"
        );
    }

    #[test]
    fn a_held_area_names_the_holders_item_and_nothing_else_does() {
        let at = OffsetDateTime::UNIX_EPOCH;
        let area = QualifiedArea::parse("api:billing").unwrap();
        assert_eq!(
            ClaimRefused::AreaHeld {
                area: area.clone(),
                member: MemberId(3),
                item: ItemId(9),
            }
            .item(),
            Some(ItemId(9))
        );
        assert_eq!(
            TakeoverRefused::AreaHeld {
                area: area.clone(),
                member: MemberId(3),
                item: ItemId(8),
            }
            .item(),
            Some(ItemId(8))
        );
        assert_eq!(
            ClaimRefused::HeldBy {
                member: MemberId(1),
                since: at,
                last_seen: at,
            }
            .item(),
            None
        );
        assert_eq!(ClaimRefused::UnknownArea { area }.item(), None);
        assert_eq!(TakeoverRefused::OwnClaim.item(), None);
        assert_eq!(HolderOnly::NoClaim.item(), None);
    }

    #[test]
    fn a_refusal_reads_as_its_reason() {
        let refusal = Refusal {
            reason: HolderOnly::NoClaim,
            member: None,
            item_ref: None,
        };
        assert_eq!(refusal.to_string(), HolderOnly::NoClaim.to_string());
    }
}
