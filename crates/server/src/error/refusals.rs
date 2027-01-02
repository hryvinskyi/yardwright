//! The table of refusals: the HTTP status of each one, and what it names that the caller can act on.

mod candidates;
mod code;
#[cfg(test)]
mod code_tests;
mod documents;
mod items;
mod statements;
mod tracker;

use axum::http::StatusCode;
use serde::Serialize;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use yw_app::error::{Duplicate, SignInRefused};
use yw_app::named::Refusal;
use yw_app::ports::StoreError;
use yw_app::{
    AppError, LabelRefused, MembershipRefused, ProjectRefused, RunOrderRefused, RunPictureRefused,
    SavedTextRefused, TrackerTokenRefused, WordPictureRefused,
};
use yw_domain::claim::{ClaimRefused, ForceReleaseRefused, HolderOnly, TakeoverRefused};
use yw_domain::delivery::DeliveryRefused;
use yw_domain::dependency::DependencyRefused;
use yw_domain::edit::EditCheckRefused;
use yw_domain::escalation::EscalationRefused;
use yw_domain::grant::{AskRefused, GrantRefused, RevokeRefused};
use yw_domain::handle::Handle;
use yw_domain::ids::ItemId;
use yw_domain::import::BatchRefused;
use yw_domain::invitation::{Invitation, InvitationRefused};
use yw_domain::item::{
    AttachedFile, CreateRefused, ExternalRef, FileRefused, ItemError, NoteRefused, ParentRefused,
};
use yw_domain::label::{LabellingRefused, MOST_LABELS};
use yw_domain::member::RoleRefused;
use yw_domain::message::{AckRefused, RecipientsError};
use yw_domain::project::{LookChangedMeanwhile, ProjectName};
use yw_domain::review::{DropRefused, ReviewRefused};
use yw_domain::run::words::WordPictures;
use yw_domain::saved_text::MOST_TEXTS;
use yw_domain::settings::AreaLookupError;
use yw_domain::slot::{BeatRefused, SlotRefused};
use yw_domain::wide::WideScopeError;
use yw_domain::worktree::WorktreeRefused;

use crate::views::items::SimilarItemView;
use crate::views::tracker::IssueView;

use candidates::{candidate_details, candidate_status};
pub(super) use code::told;
use documents::{document_details, document_status};
use items::{file_status, item_status};
use statements::{statement_details, statement_status};
use tracker::{tracker_details, tracker_status, tracker_token_status};

const fn membership_status(refused: &MembershipRefused) -> StatusCode {
    match refused {
        MembershipRefused::Role(_)
        | MembershipRefused::OnlyAdmin { .. }
        | MembershipRefused::MailOff
        | MembershipRefused::Invitation(InvitationRefused::Full) => StatusCode::CONFLICT,
        MembershipRefused::Invitation(InvitationRefused::MailsLimited) => {
            StatusCode::TOO_MANY_REQUESTS
        }
        MembershipRefused::InvitationGone => StatusCode::NOT_FOUND,
    }
}

const fn picture_status(refused: RunPictureRefused) -> StatusCode {
    match refused {
        RunPictureRefused::NotNamed => StatusCode::CONFLICT,
        RunPictureRefused::Mismatch | RunPictureRefused::NotAPicture => {
            StatusCode::UNPROCESSABLE_ENTITY
        }
    }
}

const fn word_picture_status(refused: &WordPictureRefused) -> StatusCode {
    match refused {
        WordPictureRefused::TooMany | WordPictureRefused::Gone { .. } => StatusCode::CONFLICT,
        WordPictureRefused::NotAPicture => StatusCode::UNPROCESSABLE_ENTITY,
    }
}

/// The HTTP status of each refusal and failure.
pub(super) fn status_of(error: &AppError) -> StatusCode {
    match error {
        AppError::Unauthorized => StatusCode::UNAUTHORIZED,
        AppError::Forbidden
        | AppError::Project(ProjectRefused::LeftToOperator)
        | AppError::HolderOnly(Refusal {
            reason: HolderOnly::NotHolder { .. },
            ..
        })
        | AppError::ForceRelease(ForceReleaseRefused::NotAdmin)
        | AppError::Grant(GrantRefused::NotHolder { .. })
        | AppError::Revoke(RevokeRefused::NotGrantor)
        | AppError::NotAuthor
        | AppError::Note(NoteRefused::NotYours)
        | AppError::Ack(AckRefused::NotRecipient)
        | AppError::Review(Refusal {
            reason: ReviewRefused::HolderOnly(HolderOnly::NotHolder { .. }),
            ..
        })
        | AppError::DropPr(Refusal {
            reason: DropRefused::HolderOnly(HolderOnly::NotHolder { .. }),
            ..
        })
        | AppError::Slot(Refusal {
            reason: SlotRefused::NotHolder { .. },
            ..
        }) => StatusCode::FORBIDDEN,
        AppError::NotFound(_)
        | AppError::NothingToConfirm
        | AppError::Slot(Refusal {
            reason: SlotRefused::UnknownSlot { .. },
            ..
        }) => StatusCode::NOT_FOUND,
        AppError::Duplicate(Duplicate::Project(_) | Duplicate::Handle(_) | Duplicate::Login(_))
        | AppError::ItemClosed { .. }
        | AppError::Claim(Refusal {
            reason:
                ClaimRefused::HeldBy { .. }
                | ClaimRefused::Stale { .. }
                | ClaimRefused::AreaHeld { .. }
                | ClaimRefused::AreaWaited { .. }
                | ClaimRefused::RunConflict
                | ClaimRefused::KindFixed { .. }
                | ClaimRefused::WideOverlap { .. },
            ..
        })
        | AppError::Takeover(Refusal {
            reason:
                TakeoverRefused::NothingToTake
                | TakeoverRefused::OwnClaim
                | TakeoverRefused::NotStale { .. }
                | TakeoverRefused::AreaHeld { .. }
                | TakeoverRefused::AreaWaited { .. }
                | TakeoverRefused::WideOverlap { .. },
            ..
        })
        | AppError::HolderOnly(Refusal {
            reason: HolderOnly::NoClaim,
            ..
        })
        | AppError::ForceRelease(ForceReleaseRefused::NoClaim)
        | AppError::RunSessionMismatch
        | AppError::RunWorktreeRequired
        | AppError::RunClaimChanged
        | AppError::RunOrder(
            RunOrderRefused::NobodyListens { .. }
            | RunOrderRefused::SetupUnsupported { .. }
            | RunOrderRefused::FilesUnsupported { .. }
            | RunOrderRefused::StartsUnsupported { .. }
            | RunOrderRefused::EndUnsupported { .. }
            | RunOrderRefused::CandidatesUnsupported { .. }
            | RunOrderRefused::ProfileUnknown { .. }
            | RunOrderRefused::PipelineUnknown { .. }
            | RunOrderRefused::Open { .. }
            | RunOrderRefused::RunOver { .. }
            | RunOrderRefused::NotWaiting { .. }
            | RunOrderRefused::NotOver { .. }
            | RunOrderRefused::PullOpen { .. }
            | RunOrderRefused::Taken { .. }
            | RunOrderRefused::Gone
            | RunOrderRefused::Held { .. }
            | RunOrderRefused::OwnClaim
            | RunOrderRefused::InReview { .. }
            | RunOrderRefused::AtWork { .. }
            | RunOrderRefused::WorksThere { .. }
            | RunOrderRefused::WaitsThere { .. }
            | RunOrderRefused::Changed,
        )
        | AppError::RunWords(_)
        | AppError::RunMarks(_)
        | AppError::SavedText(_)
        | AppError::Label(LabelRefused::NameTaken { .. } | LabelRefused::Full)
        | AppError::RunNoteChanged
        | AppError::RunReviewChanged
        | AppError::RunMergePending
        | AppError::Review(Refusal {
            reason:
                ReviewRefused::HolderOnly(HolderOnly::NoClaim)
                | ReviewRefused::Stale
                | ReviewRefused::RecordedElsewhere { .. },
            ..
        })
        | AppError::DropPr(Refusal {
            reason: DropRefused::HolderOnly(HolderOnly::NoClaim) | DropRefused::NotRecorded { .. },
            ..
        })
        | AppError::Grant(GrantRefused::GranteeHasNoClaim)
        | AppError::AskGrant(AskRefused::NoLiveClaim)
        | AppError::Dependency(DependencyRefused::Cycle)
        | AppError::Parent(ParentRefused::Cycle)
        | AppError::Note(NoteRefused::Stays(_) | NoteRefused::EditedMeanwhile)
        | AppError::ProjectMoved { .. }
        | AppError::ProjectEnds { .. }
        | AppError::Project(
            ProjectRefused::Look(_)
            | ProjectRefused::SlugDiffers { .. }
            | ProjectRefused::BeingErased { .. }
            | ProjectRefused::InUse { .. },
        )
        | AppError::Ack(AckRefused::NotRequired)
        | AppError::Slot(Refusal {
            reason:
                SlotRefused::HoldsOther { .. }
                | SlotRefused::NotHeld
                | SlotRefused::RunEnded
                | SlotRefused::NotWaiting
                | SlotRefused::OwnHold
                | SlotRefused::NotStalled { .. },
            ..
        })
        | AppError::Beat(Refusal {
            reason: BeatRefused::TakenOver { .. } | BeatRefused::Ended,
            ..
        })
        | AppError::Escalation(EscalationRefused::NoArbiters)
        | AppError::AlreadyEscalated { .. }
        | AppError::Worktree(WorktreeRefused::NotHeld)
        | AppError::SimilarItems { .. }
        | AppError::ChannelUnavailable
        | AppError::SelfRemoval => StatusCode::CONFLICT,
        AppError::CursorExpired { .. } => StatusCode::GONE,
        AppError::Item(refused) => item_status(refused),
        AppError::Candidate(refused) => candidate_status(refused),
        AppError::Document(refused) => document_status(refused),
        AppError::Statement(refused) => statement_status(refused),
        AppError::Membership(refused) => membership_status(refused),
        AppError::SignIn(refused) => match refused {
            SignInRefused::TicketGone => StatusCode::NOT_FOUND,
            SignInRefused::SignInAgain => StatusCode::FORBIDDEN,
            SignInRefused::SignedInAlready
            | SignInRefused::NoAddress
            | SignInRefused::AddressChanged => StatusCode::CONFLICT,
        },
        AppError::File(refused) => file_status(refused),
        AppError::RunPicture(refused) => picture_status(*refused),
        AppError::WordPicture(refused) => word_picture_status(refused),
        AppError::NotARecipient(_)
        | AppError::Claim(Refusal {
            reason: ClaimRefused::UnknownArea { .. } | ClaimRefused::WideAndHeld { .. },
            ..
        })
        | AppError::Takeover(Refusal {
            reason: TakeoverRefused::UnknownArea { .. } | TakeoverRefused::WideAndHeld { .. },
            ..
        })
        | AppError::Wide(WideScopeError::NoAreas)
        | AppError::Grant(GrantRefused::SelfGrant | GrantRefused::UnknownArea { .. })
        | AppError::Create(
            CreateRefused::UnlistedRepository { .. } | CreateRefused::RepositoryDiffers { .. },
        )
        | AppError::UnlistedRepository { .. }
        | AppError::Label(LabelRefused::Unknown { .. } | LabelRefused::OnItem { .. })
        | AppError::BranchNamedTwice { .. }
        | AppError::RunOrder(RunOrderRefused::Key)
        | AppError::RunAnswerIncomplete
        | AppError::Review(Refusal {
            reason: ReviewRefused::UnknownRepository { .. },
            ..
        })
        | AppError::Area(
            AreaLookupError::Malformed { .. }
            | AreaLookupError::NotFound { .. }
            | AreaLookupError::Ambiguous { .. },
        )
        | AppError::Settings(_)
        | AppError::Dependency(DependencyRefused::SelfDependency)
        | AppError::Parent(ParentRefused::Itself)
        | AppError::Batch(
            BatchRefused::TooMany { .. }
            | BatchRefused::CompleteWithoutSource
            | BatchRefused::Duplicate { .. },
        )
        | AppError::EditCheck(EditCheckRefused::UnknownRepo { .. })
        | AppError::Worktree(WorktreeRefused::NoNames | WorktreeRefused::NamedTwice { .. })
        | AppError::Recipients(RecipientsError::Empty)
        | AppError::ChannelUnreachable
        | AppError::ChannelAddressInvalid(_)
        | AppError::ConfirmWrong { .. }
        | AppError::ConfirmExpired
        | AppError::ConfirmExhausted => StatusCode::UNPROCESSABLE_ENTITY,
        AppError::Delivery(DeliveryRefused::NotRecipient) => StatusCode::FORBIDDEN,
        AppError::Delivery(
            DeliveryRefused::Delivered { .. }
            | DeliveryRefused::OfferGone
            | DeliveryRefused::Reserved { .. },
        ) => StatusCode::CONFLICT,
        AppError::ImportanceLimited(_) | AppError::CodeTooSoon { .. } => {
            StatusCode::TOO_MANY_REQUESTS
        }
        AppError::TrackerToken(refused) => tracker_token_status(refused),
        AppError::Tracker(refused) => tracker_status(refused),
        AppError::PublishedThenRefused { refusal, .. } => status_of(refusal),
        AppError::Store(StoreError::Busy) => StatusCode::SERVICE_UNAVAILABLE,
        AppError::StoredSettings(_)
        | AppError::TokenSeal(_)
        | AppError::Store(
            StoreError::Duplicate | StoreError::Corrupt { .. } | StoreError::Backend(_),
        ) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

/// What a refusal names that the caller can act on.
pub(super) fn details_of(error: &AppError) -> Map<String, Value> {
    let mut details = Details::default();
    match error {
        AppError::PublishedThenRefused { issue, refusal } => {
            details = Details(details_of(refusal));
            details.put("issue", IssueView::opened(issue));
        }
        AppError::Tracker(refused) => tracker_details(refused, &mut details),
        AppError::Candidate(refused) => candidate_details(refused, &mut details),
        AppError::Document(refused) => document_details(refused, &mut details),
        AppError::Statement(refused) => statement_details(refused, &mut details),
        AppError::ProjectMoved { to: Some(to) } => details.put("moved_to", to.as_str()),
        AppError::ProjectEnds { at, by } => {
            details.time("at", *at);
            details.put("by", by.as_ref().map(Handle::as_str));
        }
        AppError::Project(ProjectRefused::Look(LookChangedMeanwhile { now })) => {
            let name = now.name.as_ref().map(ProjectName::as_str);
            let look = json!({ "name": name, "colour": now.colour.as_str() });
            details.put("now", look);
        }
        AppError::SimilarItems { similar } => {
            let similar: Vec<SimilarItemView> =
                similar.iter().cloned().map(SimilarItemView::of).collect();
            details.put("similar", similar);
        }
        AppError::Claim(Refusal {
            reason: ClaimRefused::HeldBy {
                since, last_seen, ..
            },
            member,
            ..
        }) => {
            details.holder(member.as_ref());
            details.time("since", *since);
            details.time("last_seen", *last_seen);
        }
        AppError::Claim(Refusal {
            reason: ClaimRefused::Stale { last_seen, .. },
            member,
            ..
        })
        | AppError::Takeover(Refusal {
            reason: TakeoverRefused::NotStale { last_seen, .. },
            member,
            ..
        }) => {
            details.holder(member.as_ref());
            details.time("last_seen", *last_seen);
        }
        AppError::Claim(Refusal {
            reason:
                ClaimRefused::AreaHeld { area, item, .. } | ClaimRefused::WideOverlap { area, item, .. },
            member,
            item_ref,
        })
        | AppError::Takeover(Refusal {
            reason:
                TakeoverRefused::AreaHeld { area, item, .. }
                | TakeoverRefused::WideOverlap { area, item, .. },
            member,
            item_ref,
        }) => {
            details.put("area", area);
            details.holder(member.as_ref());
            details.item(*item, item_ref.as_deref());
        }
        AppError::Claim(Refusal {
            reason: ClaimRefused::AreaWaited {
                area, item, own, ..
            },
            member,
            item_ref,
        })
        | AppError::Takeover(Refusal {
            reason: TakeoverRefused::AreaWaited {
                area, item, own, ..
            },
            member,
            item_ref,
        }) => {
            details.put("area", area);
            details.holder(member.as_ref());
            details.item(*item, item_ref.as_deref());
            details.put("waiting", true);
            details.put("own", own);
        }
        AppError::Claim(Refusal {
            reason: ClaimRefused::KindFixed { kind },
            ..
        }) => details.put("kind", kind.code()),
        AppError::Delivery(DeliveryRefused::Delivered { session, at }) => {
            details.put("session_id", session);
            details.time("at", *at);
        }
        AppError::Delivery(DeliveryRefused::Reserved { until }) => details.time("until", *until),
        AppError::ImportanceLimited(limited) => {
            details.put("limit", limited.limit);
            details.time("frees_at", limited.frees_at);
        }
        AppError::ConfirmWrong { left } => details.put("left", left),
        AppError::TrackerToken(TrackerTokenRefused::ScopeMissing { missing }) => {
            details.put("missing", missing);
        }
        AppError::TrackerToken(
            TrackerTokenRefused::LoginTaken { login }
            | TrackerTokenRefused::LoginMismatch { login, .. },
        ) => details.put("login", login),
        AppError::CodeTooSoon { retry_at } => details.time("retry_at", *retry_at),
        AppError::Batch(BatchRefused::Duplicate { reference }) => details.put("ref", reference),
        AppError::Batch(BatchRefused::TooMany { max }) => details.put("max", max),
        AppError::HolderOnly(Refusal {
            reason: HolderOnly::NotHolder { .. },
            member,
            ..
        }) => details.holder(member.as_ref()),
        AppError::Claim(Refusal {
            reason: ClaimRefused::UnknownArea { area } | ClaimRefused::WideAndHeld { area },
            ..
        })
        | AppError::Takeover(Refusal {
            reason: TakeoverRefused::UnknownArea { area } | TakeoverRefused::WideAndHeld { area },
            ..
        })
        | AppError::Grant(GrantRefused::NotHolder { area } | GrantRefused::UnknownArea { area }) => {
            details.put("area", area);
        }
        AppError::ItemClosed { status } | AppError::Item(ItemError::QaNotAccepted { status }) => {
            details.put("status", status)
        }
        AppError::File(FileRefused::TooLarge) => details.put("limit", AttachedFile::MOST_BYTES),
        AppError::File(FileRefused::TooMany { limit }) => details.put("limit", limit),
        AppError::File(FileRefused::TooManyOnNote) => {
            details.put("limit", AttachedFile::MOST_ON_NOTE);
        }
        AppError::File(FileRefused::Gone { files }) => details.put("files", files),
        AppError::File(FileRefused::Full { limit, used }) => {
            details.put("limit", limit);
            details.put("used", used);
        }
        AppError::File(FileRefused::KeyTaken) => details.put("field", "key"),
        AppError::File(FileRefused::Empty) => details.put("field", "body"),
        AppError::RunOrder(RunOrderRefused::Key) => details.put("field", "run"),
        AppError::WordPicture(refused) => word_picture_details(refused, &mut details),
        AppError::SavedText(SavedTextRefused::Full) => details.put("limit", MOST_TEXTS),
        AppError::Label(refused) => label_details(refused, &mut details),
        AppError::Duplicate(Duplicate::Login(login)) => details.put("login", login),
        AppError::Membership(MembershipRefused::Role(RoleRefused::ChangedMeanwhile { now })) => {
            details.put("now", now);
        }
        AppError::Membership(MembershipRefused::Invitation(InvitationRefused::Full)) => {
            details.put("limit", Invitation::MOST_OPEN);
        }
        AppError::Area(AreaLookupError::Ambiguous { candidates, .. }) => {
            details.put("candidates", candidates);
        }
        AppError::Create(CreateRefused::UnlistedRepository { remote }) => {
            details.put("remote", remote);
        }
        AppError::Create(CreateRefused::RepositoryDiffers { asked }) => {
            details.put("repo", asked);
        }
        AppError::UnlistedRepository { repo } => details.put("repo", repo),
        AppError::BranchNamedTwice { repo } => {
            details.put("field", "branches");
            details.put("repo", repo);
        }
        AppError::EditCheck(EditCheckRefused::UnknownRepo { repo }) => details.put("repo", repo),
        AppError::Slot(Refusal {
            reason: SlotRefused::NotHolder { .. },
            member,
            ..
        })
        | AppError::Beat(Refusal {
            reason: BeatRefused::TakenOver { .. },
            member,
            ..
        }) => details.holder(member.as_ref()),
        AppError::Slot(Refusal {
            reason: SlotRefused::NotStalled { last_seen, .. },
            member,
            ..
        }) => {
            details.holder(member.as_ref());
            details.time("last_seen", *last_seen);
        }
        AppError::Slot(Refusal {
            reason: SlotRefused::HoldsOther { held },
            ..
        }) => details.put("held", held),
        AppError::Slot(Refusal {
            reason: SlotRefused::UnknownSlot { slot },
            ..
        }) => details.put("slot", slot),
        AppError::CursorExpired { through } => details.put("pruned_through", through),
        AppError::Review(Refusal {
            reason: ReviewRefused::RecordedElsewhere { item, .. },
            member,
            item_ref,
        }) => {
            details.item(*item, item_ref.as_deref());
            details.holder(member.as_ref());
        }
        AppError::Review(Refusal {
            reason: ReviewRefused::HolderOnly(HolderOnly::NotHolder { .. }),
            member,
            ..
        })
        | AppError::DropPr(Refusal {
            reason: DropRefused::HolderOnly(HolderOnly::NotHolder { .. }),
            member,
            ..
        }) => details.holder(member.as_ref()),
        AppError::Review(Refusal {
            reason: ReviewRefused::UnknownRepository { pr },
            ..
        })
        | AppError::DropPr(Refusal {
            reason: DropRefused::NotRecorded { pr },
            ..
        }) => details.put("pr", pr),
        AppError::AlreadyEscalated { thread } => details.put("thread_id", thread),
        AppError::Worktree(WorktreeRefused::NamedTwice { worktree }) => {
            details.put("worktree", worktree);
        }
        AppError::Unauthorized
        | AppError::Forbidden
        | AppError::NotFound(_)
        | AppError::Duplicate(Duplicate::Project(_) | Duplicate::Handle(_))
        | AppError::Membership(_)
        | AppError::SignIn(_)
        | AppError::NotARecipient(_)
        | AppError::NotAuthor
        | AppError::Ack(_)
        | AppError::Delivery(DeliveryRefused::NotRecipient | DeliveryRefused::OfferGone)
        | AppError::Claim(Refusal { .. })
        | AppError::RunAnswerIncomplete
        | AppError::RunNoteChanged
        | AppError::RunSessionMismatch
        | AppError::RunOrder(_)
        | AppError::RunWords(_)
        | AppError::RunMarks(_)
        | AppError::RunPicture(_)
        | AppError::SavedText(_)
        | AppError::RunWorktreeRequired
        | AppError::RunClaimChanged
        | AppError::Takeover(Refusal { .. })
        | AppError::HolderOnly(Refusal { .. })
        | AppError::ForceRelease(_)
        | AppError::Review(Refusal { .. })
        | AppError::RunReviewChanged
        | AppError::RunMergePending
        | AppError::DropPr(Refusal { .. })
        | AppError::Slot(Refusal { .. })
        | AppError::Beat(Refusal { .. })
        | AppError::Worktree(WorktreeRefused::NoNames | WorktreeRefused::NotHeld)
        | AppError::Grant(GrantRefused::SelfGrant | GrantRefused::GranteeHasNoClaim)
        | AppError::Revoke(_)
        | AppError::AskGrant(_)
        | AppError::Dependency(_)
        | AppError::Parent(_)
        | AppError::Note(_)
        | AppError::File(FileRefused::NotYours)
        | AppError::Item(_)
        | AppError::Batch(BatchRefused::CompleteWithoutSource)
        | AppError::Area(AreaLookupError::Malformed { .. } | AreaLookupError::NotFound { .. })
        | AppError::Wide(_)
        | AppError::Settings(_)
        | AppError::Recipients(_)
        | AppError::Escalation(_)
        | AppError::ProjectMoved { to: None }
        | AppError::Project(
            ProjectRefused::SlugDiffers { .. }
            | ProjectRefused::BeingErased { .. }
            | ProjectRefused::InUse { .. }
            | ProjectRefused::LeftToOperator,
        )
        | AppError::SelfRemoval
        | AppError::ChannelUnavailable
        | AppError::ChannelUnreachable
        | AppError::ChannelAddressInvalid(_)
        | AppError::ConfirmExpired
        | AppError::ConfirmExhausted
        | AppError::NothingToConfirm
        | AppError::StoredSettings(_)
        | AppError::TrackerToken(_)
        | AppError::TokenSeal(_)
        | AppError::Store(_) => {}
    }
    details.0
}

/// What a refusal of a picture for the words said to a run names.
fn word_picture_details(refused: &WordPictureRefused, details: &mut Details) {
    match refused {
        WordPictureRefused::TooMany => details.put("limit", WordPictures::MOST_OF_RUN),
        WordPictureRefused::NotAPicture => {}
        WordPictureRefused::Gone { pictures } => details.put("pictures", pictures),
    }
}

/// What a refusal about labels names: the names there are, how many there may be, or the field of the
/// request at fault.
fn label_details(refused: &LabelRefused, details: &mut Details) {
    match refused {
        LabelRefused::NameTaken { .. } => {}
        LabelRefused::Full => details.put("limit", MOST_LABELS),
        LabelRefused::Unknown { name, labels } => {
            details.put("label", name);
            details.put("labels", labels);
        }
        LabelRefused::OnItem { refused, is_new } => {
            let field = match (refused, is_new) {
                (LabellingRefused::BothWays(_), _) => "remove_labels",
                (LabellingRefused::TooMany, true) => "labels",
                (LabellingRefused::TooMany, false) => "add_labels",
            };
            details.put("field", field);
        }
    }
}

/// A `details` object being filled.
#[derive(Default)]
struct Details(Map<String, Value>);

impl Details {
    fn put(&mut self, key: &str, value: impl Serialize) {
        if let Ok(value) = serde_json::to_value(value) {
            self.0.insert(key.to_owned(), value);
        }
    }

    fn holder(&mut self, member: Option<&Handle>) {
        if let Some(handle) = member {
            self.put("holder", handle);
        }
    }

    fn item(&mut self, item: ItemId, reference: Option<&ExternalRef>) {
        self.put("item", item);
        if let Some(reference) = reference {
            self.put("item_ref", reference);
        }
    }

    fn time(&mut self, key: &str, at: OffsetDateTime) {
        if let Ok(text) = at.format(&Rfc3339) {
            self.put(key, text);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::json;

    use yw_app::error::Missing;
    use yw_domain::area::QualifiedArea;
    use yw_domain::ids::{FileId, MemberId, SessionId};
    use yw_domain::item::SendingKey;
    use yw_domain::member::{ExternalLogin, Role};
    use yw_domain::saved_text::TextName;

    use super::super::ApiError;
    use super::super::tests::body_of;
    use super::*;

    fn unnamed<R>(reason: R) -> Refusal<R> {
        Refusal {
            reason,
            member: None,
            item_ref: None,
        }
    }

    fn area(text: &str) -> QualifiedArea {
        QualifiedArea::parse(text).unwrap()
    }

    #[test]
    fn refusals_map_to_their_status() {
        let held = AppError::Claim(unnamed(ClaimRefused::HeldBy {
            member: MemberId(1),
            since: OffsetDateTime::UNIX_EPOCH,
            last_seen: OffsetDateTime::UNIX_EPOCH,
        }));
        let cases: Vec<(AppError, StatusCode, &str)> = vec![
            (AppError::Forbidden, StatusCode::FORBIDDEN, "forbidden"),
            (
                AppError::File(FileRefused::Empty),
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_request",
            ),
            (
                AppError::File(FileRefused::KeyTaken),
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_request",
            ),
            (
                AppError::File(FileRefused::TooLarge),
                StatusCode::PAYLOAD_TOO_LARGE,
                "file_too_large",
            ),
            (
                AppError::File(FileRefused::TooMany { limit: 50 }),
                StatusCode::CONFLICT,
                "too_many_files",
            ),
            (
                AppError::File(FileRefused::TooManyOnNote),
                StatusCode::CONFLICT,
                "too_many_files",
            ),
            (
                AppError::File(FileRefused::Full { limit: 9, used: 9 }),
                StatusCode::CONFLICT,
                "files_full",
            ),
            (
                AppError::File(FileRefused::Gone {
                    files: vec![FileId(7)],
                }),
                StatusCode::CONFLICT,
                "file_gone",
            ),
            (
                AppError::File(FileRefused::NotYours),
                StatusCode::FORBIDDEN,
                "forbidden",
            ),
            (
                AppError::RunPicture(RunPictureRefused::NotNamed),
                StatusCode::CONFLICT,
                "picture_not_named",
            ),
            (
                AppError::RunPicture(RunPictureRefused::Mismatch),
                StatusCode::UNPROCESSABLE_ENTITY,
                "picture_mismatch",
            ),
            (
                AppError::RunPicture(RunPictureRefused::NotAPicture),
                StatusCode::UNPROCESSABLE_ENTITY,
                "not_a_picture",
            ),
            (
                AppError::WordPicture(WordPictureRefused::TooMany),
                StatusCode::CONFLICT,
                "too_many_pictures",
            ),
            (
                AppError::WordPicture(WordPictureRefused::NotAPicture),
                StatusCode::UNPROCESSABLE_ENTITY,
                "not_a_picture",
            ),
            (
                AppError::WordPicture(WordPictureRefused::Gone {
                    pictures: vec![SendingKey::parse("p-1").unwrap()],
                }),
                StatusCode::CONFLICT,
                "picture_gone",
            ),
            (
                AppError::SavedText(SavedTextRefused::NameTaken {
                    name: TextName::parse("bug-report").unwrap(),
                }),
                StatusCode::CONFLICT,
                "text_name_taken",
            ),
            (
                AppError::SavedText(SavedTextRefused::Full),
                StatusCode::CONFLICT,
                "texts_full",
            ),
            (held, StatusCode::CONFLICT, "held"),
            (
                AppError::HolderOnly(unnamed(HolderOnly::NotHolder {
                    member: MemberId(1),
                })),
                StatusCode::FORBIDDEN,
                "not_holder",
            ),
            (
                AppError::HolderOnly(unnamed(HolderOnly::NoClaim)),
                StatusCode::CONFLICT,
                "no_claim",
            ),
            (
                AppError::Takeover(unnamed(TakeoverRefused::NotStale {
                    member: MemberId(1),
                    last_seen: OffsetDateTime::UNIX_EPOCH,
                })),
                StatusCode::CONFLICT,
                "not_stale",
            ),
            (
                AppError::Grant(GrantRefused::SelfGrant),
                StatusCode::UNPROCESSABLE_ENTITY,
                "self_grant",
            ),
            (
                AppError::Revoke(RevokeRefused::NotGrantor),
                StatusCode::FORBIDDEN,
                "not_grantor",
            ),
            (
                AppError::AskGrant(AskRefused::NoLiveClaim),
                StatusCode::CONFLICT,
                "grantee_has_no_claim",
            ),
            (
                AppError::NotFound(Missing::Session(SessionId(3))),
                StatusCode::NOT_FOUND,
                "not_found",
            ),
            (
                AppError::Dependency(DependencyRefused::Cycle),
                StatusCode::CONFLICT,
                "dependency_cycle",
            ),
            (
                AppError::Dependency(DependencyRefused::SelfDependency),
                StatusCode::UNPROCESSABLE_ENTITY,
                "self_dependency",
            ),
            (
                AppError::Parent(ParentRefused::Cycle),
                StatusCode::CONFLICT,
                "parent_cycle",
            ),
            (
                AppError::Parent(ParentRefused::Itself),
                StatusCode::UNPROCESSABLE_ENTITY,
                "own_parent",
            ),
            (
                AppError::Batch(BatchRefused::TooMany { max: 500 }),
                StatusCode::UNPROCESSABLE_ENTITY,
                "batch_too_large",
            ),
            (
                AppError::Escalation(EscalationRefused::NoArbiters),
                StatusCode::CONFLICT,
                "no_arbiters",
            ),
            (AppError::SelfRemoval, StatusCode::CONFLICT, "self_removal"),
            (
                AppError::Membership(RoleRefused::Fixed.into()),
                StatusCode::CONFLICT,
                "role_fixed",
            ),
            (
                AppError::Membership(RoleRefused::LastAdmin.into()),
                StatusCode::CONFLICT,
                "last_admin",
            ),
            (
                AppError::Membership(InvitationRefused::MailsLimited.into()),
                StatusCode::TOO_MANY_REQUESTS,
                "invitations_limited",
            ),
            (
                AppError::Membership(MembershipRefused::InvitationGone),
                StatusCode::NOT_FOUND,
                "invitation_gone",
            ),
            (
                AppError::NothingToConfirm,
                StatusCode::NOT_FOUND,
                "nothing_to_confirm",
            ),
            (
                AppError::AlreadyEscalated {
                    thread: yw_domain::ids::ThreadId(31),
                },
                StatusCode::CONFLICT,
                "already_escalated",
            ),
            (
                AppError::CursorExpired {
                    through: yw_domain::ids::EventId(40),
                },
                StatusCode::GONE,
                "cursor_expired",
            ),
            (
                AppError::Worktree(WorktreeRefused::NoNames),
                StatusCode::UNPROCESSABLE_ENTITY,
                "worktree_names_invalid",
            ),
            (
                AppError::Worktree(WorktreeRefused::NotHeld),
                StatusCode::CONFLICT,
                "worktree_not_held",
            ),
            (
                AppError::UnlistedRepository {
                    repo: "acme/elsewhere".to_owned(),
                },
                StatusCode::UNPROCESSABLE_ENTITY,
                "unlisted_repository",
            ),
            (
                AppError::BranchNamedTwice {
                    repo: yw_domain::repo::RepoId::parse("api").unwrap(),
                },
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_request",
            ),
            (
                AppError::Store(StoreError::Busy),
                StatusCode::SERVICE_UNAVAILABLE,
                "store_busy",
            ),
        ];
        for (error, status, code) in cases {
            let answer = ApiError::from(error);
            assert_eq!((answer.status(), answer.code()), (status, code));
        }
    }

    #[tokio::test]
    async fn a_code_asked_too_soon_says_when_to_ask_again() {
        let retry_at = time::macros::datetime!(2026-03-02 09:01:00 UTC);
        let (status, body, _) = body_of(ApiError::from(AppError::CodeTooSoon { retry_at })).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(body["error"]["code"], "code_too_soon");
        assert_eq!(body["error"]["details"]["retry_at"], "2026-03-02T09:01:00Z");
    }

    #[test]
    fn a_refusal_names_the_holder_by_the_handle_it_carries() {
        let error = AppError::Claim(Refusal {
            reason: ClaimRefused::AreaHeld {
                area: area("api:billing"),
                member: MemberId(4),
                item: ItemId(9),
            },
            member: Some(Handle::parse("alice").unwrap()),
            item_ref: Some(Box::new(
                yw_domain::item::ExternalRef::parse("gh:acme/web#12").unwrap(),
            )),
        });
        let answer = ApiError::from(error);
        assert_eq!(answer.code(), "area_held");
        assert_eq!(
            Value::Object(answer.details().clone()),
            json!({"area": "api:billing", "holder": "alice", "item": 9, "item_ref": "gh:acme/web#12"})
        );
    }

    #[test]
    fn an_order_taken_without_its_key_is_a_bad_request_and_every_other_refusal_a_conflict() {
        let gone = ApiError::from(AppError::RunOrder(RunOrderRefused::Gone));
        assert_eq!(gone.status(), StatusCode::CONFLICT);
        let key = ApiError::from(AppError::RunOrder(RunOrderRefused::Key));
        assert_eq!(key.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(key.details()["field"], "run");
    }

    #[test]
    fn whoever_changes_the_people_of_a_project_is_told_what_stands_in_the_way() {
        let changed = RoleRefused::ChangedMeanwhile { now: Role::Admin };
        let login = ExternalLogin::parse("octo-carol").unwrap();
        for (refused, code, details) in [
            (
                AppError::Membership(changed.into()),
                "role_changed_meanwhile",
                json!({"now": "admin"}),
            ),
            (
                AppError::Membership(InvitationRefused::Full.into()),
                "invitations_full",
                json!({"limit": 50}),
            ),
            (
                AppError::Duplicate(Duplicate::Login(login)),
                "login_taken",
                json!({"login": "octo-carol"}),
            ),
        ] {
            let answer = ApiError::from(refused);
            assert_eq!(
                (answer.status(), answer.code()),
                (StatusCode::CONFLICT, code)
            );
            assert_eq!(Value::Object(answer.details().clone()), details);
        }
    }

    #[test]
    fn a_member_with_as_many_texts_as_they_may_save_is_told_how_many_that_is() {
        let full = ApiError::from(AppError::SavedText(SavedTextRefused::Full));
        assert_eq!(full.details()["limit"], 100);
    }

    #[test]
    fn a_worktree_named_twice_is_named_in_the_details() {
        let worktree = yw_domain::worktree::WorktreeName::parse("worktree2").unwrap();
        let answer = ApiError::from(AppError::Worktree(WorktreeRefused::NamedTwice { worktree }));
        assert_eq!(
            (answer.status(), answer.code()),
            (StatusCode::UNPROCESSABLE_ENTITY, "worktree_names_invalid")
        );
        assert_eq!(answer.message(), "The worktree worktree2 is named twice.");
        assert_eq!(answer.details()["worktree"], "worktree2");
    }

    #[test]
    fn an_ambiguous_area_lists_its_candidates() {
        let error = AppError::Area(AreaLookupError::Ambiguous {
            text: "billing".to_owned(),
            candidates: BTreeSet::from([area("api:billing"), area("web:billing")])
                .into_iter()
                .collect(),
        });
        let answer = ApiError::from(error);
        assert_eq!(answer.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            answer.details()["candidates"],
            json!(["api:billing", "web:billing"])
        );
    }
}
