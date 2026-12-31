//! What happened, in the words a member reads it in, wherever it is told.

use std::collections::BTreeMap;

use super::{ClaimOwner, ClaimPassed, EventKind, LabelChanged, ProjectChanged};
use crate::handle::Handle;
use crate::ids::MemberId;
use crate::item::QaResult;
use crate::label::LabelChange;
use crate::member::{PersonRole, Role};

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
            Self::ClaimPassed(ClaimPassed { run, to, .. }) => {
                return match to {
                    ClaimOwner::Run => format!("passed the claim to run {run}"),
                    ClaimOwner::Member => format!("has the claim back from run {run}"),
                };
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
            Self::LabelChanged(LabelChanged { label, change, .. }) => {
                return match change {
                    LabelChange::Created { .. } => format!("created the label {label}"),
                    LabelChange::Renamed { before } => {
                        format!("renamed the label {before} to {label}")
                    }
                    LabelChange::Recoloured { before, after } => format!(
                        "changed the label {label} from {} to {}",
                        before.as_str(),
                        after.as_str()
                    ),
                    LabelChange::Deleted { items } => {
                        let had = match items {
                            0 => "no item had".to_owned(),
                            1 => "1 item had".to_owned(),
                            more => format!("{more} items had"),
                        };
                        format!("deleted the label {label}, which {had}")
                    }
                };
            }
            Self::ProjectChanged(ProjectChanged { name, colour, .. }) => {
                let named = name.as_ref().map_or_else(
                    || "left the project without a name".to_owned(),
                    |name| format!("named the project {name}"),
                );
                return format!("{named}, with the colour {}", colour.as_str());
            }
            Self::MemberRoleChanged(changed) => {
                let member = names
                    .get(&changed.member)
                    .map_or("a member", Handle::as_str);
                return match changed.to {
                    PersonRole::Admin => format!("made {member} an admin"),
                    PersonRole::Member => format!("took the role of an admin from {member}"),
                };
            }
            Self::MemberJoined(joined) => match joined.role {
                Role::Admin => "joined the project as an admin",
                Role::Member => "joined the project",
                Role::Importer => "joined the project as an integration",
            },
            Self::InvitationMade(made) => match made.role {
                PersonRole::Admin => "invited somebody into the project as an admin",
                PersonRole::Member => "invited somebody into the project",
            },
            Self::InvitationWithdrawn(_) => "took an invitation back",
            Self::ProjectEnding(_) => "asked for the project to be deleted",
            Self::ProjectKept(_) => "kept the project from being deleted",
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
            other @ (Self::Renewed(_)
            | Self::AreasReturned(_)
            | Self::Reserved(_)
            | Self::Granted(_)
            | Self::GrantRevoked(_)
            | Self::ThreadStarted(_)
            | Self::MessagePosted(_)
            | Self::SettingsChanged(_)
            | Self::Acked(_)
            | Self::WideClaimed(_)
            | Self::WideGrantedByAck(_)
            | Self::SlotTaken(_)
            | Self::SlotRenewed(_)
            | Self::SlotQueued(_)
            | Self::SlotLeft(_)
            | Self::SlotOffered(_)
            | Self::SlotOfferLapsed(_)
            | Self::SlotReleased(_)
            | Self::SlotExpired(_)
            | Self::SlotForceReleased(_)
            | Self::SlotStalled(_)
            | Self::SlotResumed(_)
            | Self::SlotStallTakenOver(_)
            | Self::Escalated(_)
            | Self::MemberRemoved(_)
            | Self::Pruned(_)
            | Self::ThreadDeleted(_)
            | Self::PrMerged(_)
            | Self::PrClosed(_)
            | Self::PrDropped(_)
            | Self::BranchRecorded(_)
            | Self::FootprintChanged(_)
            | Self::OverlapFound(_)
            | Self::OverlapOrdered(_)
            | Self::YieldRequested(_)
            | Self::AreaHandedOver(_)
            | Self::ClaimNarrowed(_)
            | Self::WaitWithdrawn(_)
            | Self::YieldUnescalated(_)
            | Self::HookReported(_)
            | Self::FeedbackGiven(_)
            | Self::PrStateReported(_)
            | Self::PrHeadChanged(_)
            | Self::WorktreeTaken(_)
            | Self::WorktreeReleased(_)
            | Self::RunMoved(_)
            | Self::CandidateMoved(_)
            | Self::DocumentChanged(_)
            | Self::NoteReacted(_)) => return other.name().replace('_', " "),
        };
        words.to_owned()
    }
}
