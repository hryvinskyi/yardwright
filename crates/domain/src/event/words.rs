//! What happened, in the words a member reads it in, wherever it is told.

use std::collections::BTreeMap;

use super::EventKind;
use crate::handle::Handle;
use crate::ids::MemberId;
use crate::item::QaResult;

impl EventKind {
    /// What was done, to be read after the name of who did it: `claimed it`. `names` holds the
    /// handles of the members the event names; one it does not hold is left out. A kind that has no
    /// words of its own is told by its name.
    pub fn words(&self, names: &BTreeMap<MemberId, Handle>) -> String {
        let claim_of = |member: &MemberId| {
            names.get(member).map_or_else(
                || "a claim".to_owned(),
                |holder| format!("the claim of {holder}"),
            )
        };
        let words = match self {
            Self::ItemCreated(created) => match created.parent {
                Some(parent) => return format!("created the item as part of #{parent}"),
                None => "created the item",
            },
            Self::TakenOver(taken) => return format!("took over {}", claim_of(&taken.previous)),
            Self::ForceReleased(ended) => {
                return format!("released {} by force", claim_of(&ended.member));
            }
            Self::ReleasedStale(ended) => {
                return format!(
                    "released {}, which had gone silent",
                    claim_of(&ended.member)
                );
            }
            Self::FileAttached(handled) => return format!("attached the file {}", handled.name),
            Self::FileRemoved(handled) => return format!("removed the file {}", handled.name),
            Self::NoteAdded(added) if added.from_tracker => "brought in a note from the tracker",
            Self::NoteAdded(_) => "wrote a note",
            Self::NoteChanged(_) => "changed a note",
            Self::NoteRemoved(_) => "deleted a note",
            Self::ItemUpdated(_) => "updated it from the tracker",
            Self::ItemChanged(_) => "changed its fields",
            Self::ItemMoved(_) => "moved it in the queue",
            Self::HoldSet(_) => "put a hold on it",
            Self::HoldLifted(_) => "lifted a hold",
            Self::Linked(_) => "linked it to another item",
            Self::Unlinked(_) => "took a link to another item back",
            Self::ItemDropped(_) => "dropped it",
            Self::StageChanged(moved) if moved.from_tracker => {
                "took its stage from the tracker's board"
            }
            Self::StageChanged(_) => "moved its stage",
            Self::EvidenceGiven(_) => "gave evidence",
            Self::QaTold(told) => match told.result {
                QaResult::Passed => "recorded that QA passed",
                QaResult::Failed => "recorded that QA failed",
                QaResult::Blocked => "recorded that QA is blocked",
            },
            Self::ItemPublished(_) => "published it",
            Self::DependencyAdded(_) => "added a dependency",
            Self::DependencyRemoved(_) => "removed a dependency",
            Self::Claimed(_) => "claimed it",
            Self::Released(_) => "released the claim",
            Self::Completed(_) => "completed it",
            Self::CompletedByMerge(_) => "completed it: its pull request was merged",
            Self::CompletedByClose(_) => "completed it: the tracker closed it",
            Self::ReviewStarted(_) => "started a review",
            Self::ReviewEnded(_) => "ended the review",
            Self::ItemReopened(_) => "reopened it",
            Self::AreasHandedOn(_) => "handed its areas on",
            other => return other.name().replace('_', " "),
        };
        words.to_owned()
    }
}
