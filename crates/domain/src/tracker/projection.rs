//! What a published item's changes ask of the tracker, and the row the item is shown as on the
//! board.

use time::OffsetDateTime;

use super::values::{BoardFieldName, CloseReason, ColumnName};
use crate::event::EventKind;
use crate::ids::{ItemId, MemberId, NoteId};
use crate::item::{EvidenceDigest, ItemField, ItemState, Stage, moves_stage};
use crate::settings::{CloseOn, TrackerSettings};

/// One write a change of a published item asks of the tracker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Write the item's row as it is now.
    SetFields,
    /// Post the evidence the digest names, given by `by`.
    EvidenceComment {
        /// Who gave it.
        by: MemberId,
        /// The evidence.
        digest: EvidenceDigest,
    },
    /// Post a note.
    NoteComment {
        /// The note.
        note: NoteId,
    },
    /// Close the issue.
    Close {
        /// How it ended.
        reason: CloseReason,
        /// The item it was dropped into, if it was.
        into: Option<ItemId>,
    },
}

/// What one event asks of the tracker.
#[derive(Debug, Default)]
struct Asks {
    /// Whether the board row changes.
    row: bool,
    /// The comment it posts, if any.
    comment: Option<Effect>,
    /// The close it makes, if any.
    close: Option<Effect>,
}

/// What the changes `events`, recorded together on one published item, ask of the tracker,
/// given the item's stage once they happened. The row is written at most once: when an event may
/// move the stage and the item is not closed (a closed issue's row is moved by the close), when a
/// field the board maps changes, or when the item's issue was just stored. Evidence is posted and
/// the issue closed as completed; a completion closes it only when the project closes issues on
/// completion; a completion the tracker made by closing the issue asks nothing; a published note
/// is posted; a drop closes the issue as not planned. Comments come first in the order recorded,
/// then the row, then at most one close.
pub fn effects(events: &[EventKind], stage_now: Stage, tracker: &TrackerSettings) -> Vec<Effect> {
    let mut row = false;
    let mut comments = Vec::new();
    let mut close = None;
    for event in events {
        let asks = asks(event, stage_now, tracker);
        row |= asks.row;
        comments.extend(asks.comment);
        if close.is_none() {
            close = asks.close;
        }
    }
    let mut effects = comments;
    if row {
        effects.push(Effect::SetFields);
    }
    effects.extend(close);
    effects
}

fn completed() -> Option<Effect> {
    Some(Effect::Close {
        reason: CloseReason::Completed,
        into: None,
    })
}

/// What one event asks of the tracker.
fn asks(event: &EventKind, stage_now: Stage, tracker: &TrackerSettings) -> Asks {
    let moved = moves_stage(event) && stage_now != Stage::Closed;
    let closes_on_completion = tracker.close_on() == CloseOn::Completion;
    match event {
        EventKind::ItemChanged(changed) => Asks {
            row: changed
                .changes
                .iter()
                .any(|change| mapped(change.field, tracker)),
            ..Asks::default()
        },
        EventKind::ItemPublished(_) => Asks {
            row: true,
            ..Asks::default()
        },
        EventKind::EvidenceGiven(given) if !given.run_checks => Asks {
            comment: Some(Effect::EvidenceComment {
                by: given.by,
                digest: given.digest.clone(),
            }),
            close: completed(),
            ..Asks::default()
        },
        EventKind::NoteAdded(note) if note.publish => Asks {
            comment: Some(Effect::NoteComment { note: note.note }),
            ..Asks::default()
        },
        EventKind::Completed(_) | EventKind::CompletedByMerge(_) => Asks {
            row: moved,
            close: if closes_on_completion {
                completed()
            } else {
                None
            },
            ..Asks::default()
        },
        EventKind::CompletedByClose(_) => Asks::default(),
        EventKind::ItemDropped(dropped) => Asks {
            row: moved,
            close: Some(Effect::Close {
                reason: CloseReason::NotPlanned,
                into: dropped.into,
            }),
            ..Asks::default()
        },
        EventKind::ItemCreated(_)
        | EventKind::Claimed(_)
        | EventKind::Renewed(_)
        | EventKind::TakenOver(_)
        | EventKind::Released(_)
        | EventKind::ItemReopened(_)
        | EventKind::ForceReleased(_)
        | EventKind::ReleasedStale(_)
        | EventKind::AreasReturned(_)
        | EventKind::AreasHandedOn(_)
        | EventKind::Reserved(_)
        | EventKind::Granted(_)
        | EventKind::GrantRevoked(_)
        | EventKind::ThreadStarted(_)
        | EventKind::MessagePosted(_)
        | EventKind::SettingsChanged(_)
        | EventKind::ItemUpdated(_)
        | EventKind::DependencyAdded(_)
        | EventKind::DependencyRemoved(_)
        | EventKind::Acked(_)
        | EventKind::WideClaimed(_)
        | EventKind::WideGrantedByAck(_)
        | EventKind::SlotTaken(_)
        | EventKind::SlotRenewed(_)
        | EventKind::SlotQueued(_)
        | EventKind::SlotLeft(_)
        | EventKind::SlotOffered(_)
        | EventKind::SlotOfferLapsed(_)
        | EventKind::SlotReleased(_)
        | EventKind::SlotExpired(_)
        | EventKind::SlotForceReleased(_)
        | EventKind::SlotStalled(_)
        | EventKind::SlotResumed(_)
        | EventKind::SlotStallTakenOver(_)
        | EventKind::Escalated(_)
        | EventKind::MemberRemoved(_)
        | EventKind::ProjectChanged(_)
        | EventKind::MemberRoleChanged(_)
        | EventKind::MemberJoined(_)
        | EventKind::InvitationMade(_)
        | EventKind::InvitationWithdrawn(_)
        | EventKind::ProjectEnding(_)
        | EventKind::ProjectKept(_)
        | EventKind::Pruned(_)
        | EventKind::ThreadDeleted(_)
        | EventKind::ReviewStarted(_)
        | EventKind::PrMerged(_)
        | EventKind::PrClosed(_)
        | EventKind::PrDropped(_)
        | EventKind::ReviewEnded(_)
        | EventKind::BranchRecorded(_)
        | EventKind::FootprintChanged(_)
        | EventKind::OverlapFound(_)
        | EventKind::OverlapOrdered(_)
        | EventKind::YieldRequested(_)
        | EventKind::AreaHandedOver(_)
        | EventKind::ClaimNarrowed(_)
        | EventKind::ClaimPassed(_)
        | EventKind::WaitWithdrawn(_)
        | EventKind::YieldUnescalated(_)
        | EventKind::HookReported(_)
        | EventKind::FeedbackGiven(_)
        | EventKind::PrStateReported(_)
        | EventKind::PrHeadChanged(_)
        | EventKind::WorktreeTaken(_)
        | EventKind::WorktreeReleased(_)
        | EventKind::RunMoved(_)
        | EventKind::CandidateMoved(_)
        | EventKind::DocumentChanged(_)
        | EventKind::ItemMoved(_)
        | EventKind::HoldSet(_)
        | EventKind::HoldLifted(_)
        | EventKind::NoteAdded(_)
        | EventKind::NoteChanged(_)
        | EventKind::NoteRemoved(_)
        | EventKind::NoteReacted(_)
        | EventKind::FileAttached(_)
        | EventKind::FileRemoved(_)
        | EventKind::Linked(_)
        | EventKind::Unlinked(_)
        | EventKind::StageChanged(_)
        | EventKind::EvidenceGiven(_)
        | EventKind::QaTold(_)
        | EventKind::LabelChanged(_) => Asks {
            row: moved,
            ..Asks::default()
        },
    }
}

/// Whether the board maps the item field `field`.
fn mapped(field: ItemField, tracker: &TrackerSettings) -> bool {
    let fields = tracker.fields();
    match field {
        ItemField::Severity => fields.severity.is_some(),
        ItemField::Module => fields.module.is_some(),
        ItemField::Environment => fields.environment.is_some(),
        ItemField::WorkType => fields.work_type.is_some(),
        ItemField::Title
        | ItemField::Priority
        | ItemField::Summary
        | ItemField::AreasHint
        | ItemField::Parent
        | ItemField::Labels => false,
    }
}

/// The row an item is shown as on the board: the column of its stage, if the project maps one,
/// and each field the board maps, with the item's value or none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowProjection {
    /// The column, if the project maps one for the item's stage. A closed item has none: closing
    /// its issue moves its row.
    pub column: Option<ColumnName>,
    /// Each mapped field, in the order severity, module, environment, work type, with the item's
    /// value.
    pub fields: Vec<(BoardFieldName, Option<String>)>,
}

impl RowProjection {
    /// The row `item` is shown as under `tracker`.
    pub fn of(item: &ItemState, tracker: &TrackerSettings) -> Self {
        let column = tracker.columns().of(item.stage).cloned();
        let names = tracker.fields();
        let values = [
            (
                &names.severity,
                item.severity.map(|severity| severity.as_str().to_owned()),
            ),
            (
                &names.module,
                item.module
                    .as_ref()
                    .map(|module| module.as_str().to_owned()),
            ),
            (
                &names.environment,
                item.environment
                    .as_ref()
                    .map(|environment| environment.as_str().to_owned()),
            ),
            (
                &names.work_type,
                item.work_type
                    .as_ref()
                    .map(|work_type| work_type.as_str().to_owned()),
            ),
        ];
        let fields = values
            .into_iter()
            .filter_map(|(name, value)| name.clone().map(|name| (name, value)))
            .collect();
        Self { column, fields }
    }
}

/// The row yw last wrote for an item, or found on the board and took as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenRow {
    /// The item.
    pub item: ItemId,
    /// The row.
    pub row: RowProjection,
    /// When it was written.
    pub at: OffsetDateTime,
    /// Whether yw found it on the board rather than wrote it.
    pub adopted: bool,
}
