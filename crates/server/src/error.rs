//! The error answer of every route: `{ "error": { "code": "...", "message": "..." } }`, with a
//! stable `snake_case` code for clients to act on, an English sentence for the person reading it,
//! and, where a refusal names something the caller can act on, a `details` object. The sentence
//! never carries an internal error's text; that goes to the log.

use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use yw_app::error::Duplicate;
use yw_app::named::Refusal;
use yw_app::{AppError, RunOrderRefused, RunPictureRefused, TrackerRefused, TrackerTokenRefused};
use yw_domain::claim::{ClaimRefused, ForceReleaseRefused, HolderOnly, TakeoverRefused};
use yw_domain::delivery::DeliveryRefused;
use yw_domain::dependency::DependencyRefused;
use yw_domain::edit::EditCheckRefused;
use yw_domain::escalation::EscalationRefused;
use yw_domain::grant::{AskRefused, GrantRefused, RevokeRefused};
use yw_domain::handle::Handle;
use yw_domain::import::BatchRefused;
use yw_domain::item::{
    AttachedFile, CreateRefused, FileRefused, FileSize, ItemError, NoteRefused, ParentRefused,
};
use yw_domain::message::{AckRefused, RecipientsError};
use yw_domain::review::{DropRefused, ReviewRefused};
use yw_domain::settings::AreaLookupError;
use yw_domain::slot::{BeatRefused, SlotRefused};
use yw_domain::tracker::BoardMismatch;
use yw_domain::wide::WideScopeError;
use yw_domain::worktree::WorktreeRefused;

use crate::views::items::SimilarItemView;
use crate::views::tracker::IssueView;

/// A refusal or failure as the client receives it.
#[derive(Debug, Clone, PartialEq)]
pub struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
    details: Map<String, Value>,
    retry_after: Option<u64>,
}

impl ApiError {
    /// An error of this status and code, with `message` made into a sentence.
    pub fn new(status: StatusCode, code: &'static str, message: &str) -> Self {
        Self {
            status,
            code,
            message: sentence(message),
            details: Map::new(),
            retry_after: None,
        }
    }

    /// Adds one entry to `details`. A value that does not serialise is left out.
    #[must_use]
    pub fn with_detail(mut self, key: &str, value: impl Serialize) -> Self {
        if let Ok(value) = serde_json::to_value(value) {
            self.details.insert(key.to_owned(), value);
        }
        self
    }

    /// The HTTP status.
    pub fn status(&self) -> StatusCode {
        self.status
    }

    /// The stable code.
    pub fn code(&self) -> &'static str {
        self.code
    }

    /// The sentence shown to the person.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The refusal's details.
    pub fn details(&self) -> &Map<String, Value> {
        &self.details
    }

    /// The token is missing, malformed, unknown or revoked. Every cause reads the same.
    pub fn unauthorized() -> Self {
        Self::from(AppError::Unauthorized)
    }

    /// Too many failed sign-ins from one address; the client may try again after `seconds`.
    pub fn too_many_attempts(seconds: u64) -> Self {
        let mut error = Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            "too_many_attempts",
            "too many attempts with an invalid token from this address; wait before trying again",
        );
        error.retry_after = Some(seconds);
        error.with_detail("retry_after", seconds)
    }

    /// The service failed in a way the caller cannot fix.
    pub fn internal() -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "the service could not complete the request; try again",
        )
    }

    /// The request took longer than the service allows.
    pub fn timeout() -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "timeout",
            "the service took too long to answer; try again",
        )
    }

    /// As many event streams are open as the service allows.
    pub fn too_many_streams() -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "too_many_streams",
            "the service has as many event streams open as it allows; try again in a minute",
        )
    }

    /// The member holds as many event streams open as one member may.
    pub fn too_many_member_streams(max: usize) -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "too_many_streams",
            &format!("you already have {max} event streams open; close one before opening another"),
        )
    }

    /// What a request carries is longer than the `most` bytes it may be.
    pub fn file_too_large(most: u64) -> Self {
        let sentence = format!("a file holds at most {}", FileSize(most));
        Self::new(StatusCode::PAYLOAD_TOO_LARGE, "file_too_large", &sentence)
            .with_detail("limit", most)
    }

    /// As many files are on their way in as the service, or the member, may have.
    pub fn too_many_uploads() -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "too_many_uploads",
            "the service is taking in as many files as it can at once; try again in a minute",
        )
    }

    /// As many files are on their way out as the service, or the member, may have.
    pub fn too_many_downloads() -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "too_many_downloads",
            "the service is sending as many files as it can at once; try again in a minute",
        )
    }

    /// No route answers this path.
    pub fn no_route() -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", "there is no such route")
    }

    /// The route does not answer this method.
    pub fn method_not_allowed() -> Self {
        Self::new(
            StatusCode::METHOD_NOT_ALLOWED,
            "method_not_allowed",
            "this route does not answer that method",
        )
    }

    /// A required field of the request is absent.
    pub fn missing_field(field: &str) -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
            &format!("the field '{field}' is required"),
        )
        .with_detail("field", field)
    }

    /// A field of the request holds a value its rules refuse; `reason` states the rule.
    pub fn invalid_field(field: &str, reason: &dyn std::fmt::Display) -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
            &format!("the field '{field}' is not valid: {reason}"),
        )
        .with_detail("field", field)
    }

    /// The use case's refusal or failure. A refusal that names a member shows the handle the use
    /// case read beside the id.
    pub fn from_app(error: AppError) -> Self {
        let status = status_of(&error);
        if status == StatusCode::INTERNAL_SERVER_ERROR {
            tracing::error!(code = error.code(), error = ?error, "a request failed");
            return Self::internal();
        }
        let mut answer = Self::new(status, error.code(), &error.to_string());
        answer.details = details_of(&error);
        answer
    }
}

impl From<AppError> for ApiError {
    fn from(error: AppError) -> Self {
        Self::from_app(error)
    }
}

impl From<JsonRejection> for ApiError {
    fn from(rejection: JsonRejection) -> Self {
        tracing::debug!(reason = %rejection.body_text(), "a request body was refused");
        match rejection.status() {
            StatusCode::PAYLOAD_TOO_LARGE => Self::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "body_too_large",
                "the request body is larger than this service accepts",
            ),
            StatusCode::UNSUPPORTED_MEDIA_TYPE => Self::new(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "unsupported_media_type",
                "send the request body as JSON, with the header 'Content-Type: application/json'",
            ),
            _ => Self::new(
                StatusCode::BAD_REQUEST,
                "invalid_json",
                "the request body is not JSON of the shape this route expects",
            ),
        }
    }
}

impl From<QueryRejection> for ApiError {
    fn from(rejection: QueryRejection) -> Self {
        tracing::debug!(reason = %rejection.body_text(), "a query string was refused");
        Self::new(
            StatusCode::BAD_REQUEST,
            "invalid_query",
            "the query string is not valid for this route",
        )
    }
}

impl From<PathRejection> for ApiError {
    fn from(rejection: PathRejection) -> Self {
        tracing::debug!(reason = %rejection.body_text(), "a path was refused");
        Self::no_route()
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut error = Map::new();
        error.insert("code".to_owned(), Value::from(self.code));
        error.insert("message".to_owned(), Value::from(self.message));
        if !self.details.is_empty() {
            error.insert("details".to_owned(), Value::Object(self.details));
        }
        let body = json!({ "error": Value::Object(error) }).to_string();
        let mut response = (
            self.status,
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            )],
            body,
        )
            .into_response();
        if self.status == StatusCode::UNAUTHORIZED {
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        if let Some(seconds) = self.retry_after {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(seconds));
        }
        response
    }
}

/// The text with its first letter in upper case and a full stop at its end.
pub(crate) fn sentence(text: &str) -> String {
    let mut chars = text.trim().chars();
    let mut out: String = match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    };
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

/// The HTTP status of a refusal of an item's value or change: a value the request got wrong is
/// unprocessable, a hold the item does not have is not found, and a change the item's state does
/// not allow conflicts with it; a stored item whose stage does not go with its claim state is the
/// service's failure.
fn item_status(refused: &ItemError) -> StatusCode {
    match refused {
        ItemError::HoldNotFound { .. } => StatusCode::NOT_FOUND,
        ItemError::ClaimedItemCannotBeDropped
        | ItemError::ItemNotOpen { .. }
        | ItemError::InvalidStageMove { .. }
        | ItemError::EvidenceNotAccepted { .. }
        | ItemError::HoldAlreadyMet { .. }
        | ItemError::LinkStays => StatusCode::CONFLICT,
        ItemError::StageMismatch { .. } => StatusCode::INTERNAL_SERVER_ERROR,
        ItemError::Severity
        | ItemError::NotInList { .. }
        | ItemError::ListedName
        | ItemError::Summary
        | ItemError::Note
        | ItemError::Reaction
        | ItemError::FileName
        | ItemError::SendingKey
        | ItemError::FileKind
        | ItemError::Reason
        | ItemError::Evidence
        | ItemError::EvidenceDigest
        | ItemError::Environment
        | ItemError::HoldText
        | ItemError::Milestone
        | ItemError::LinkKind
        | ItemError::SimilarAnswer
        | ItemError::StageName
        | ItemError::Rank
        | ItemError::RanksOutOfOrder { .. }
        | ItemError::LinkToItself => StatusCode::UNPROCESSABLE_ENTITY,
    }
}

/// The HTTP status of a file that is not attached, not sent with a note or not removed: one that is
/// too large has a status of its own, one there is no room for and one that is not waiting for the
/// note conflict with what is there, another member's is forbidden, and one that holds nothing or
/// reuses a key is unprocessable.
const fn file_status(refused: &FileRefused) -> StatusCode {
    match refused {
        FileRefused::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
        FileRefused::TooMany { .. }
        | FileRefused::TooManyOnNote
        | FileRefused::Gone { .. }
        | FileRefused::Full { .. } => StatusCode::CONFLICT,
        FileRefused::NotYours => StatusCode::FORBIDDEN,
        FileRefused::Empty | FileRefused::KeyTaken => StatusCode::UNPROCESSABLE_ENTITY,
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

/// The HTTP status of each refusal and failure.
fn status_of(error: &AppError) -> StatusCode {
    match error {
        AppError::Unauthorized => StatusCode::UNAUTHORIZED,
        AppError::Forbidden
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
        AppError::Duplicate(Duplicate::Project(_) | Duplicate::Handle(_))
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
        | AppError::RunOrder(
            RunOrderRefused::NobodyListens { .. }
            | RunOrderRefused::ProfileUnknown { .. }
            | RunOrderRefused::PipelineUnknown { .. }
            | RunOrderRefused::Open { .. }
            | RunOrderRefused::RunOver { .. }
            | RunOrderRefused::Taken { .. }
            | RunOrderRefused::Gone
            | RunOrderRefused::Held { .. }
            | RunOrderRefused::OwnClaim
            | RunOrderRefused::AtWork { .. }
            | RunOrderRefused::Changed,
        )
        | AppError::RunWords(_)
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
        AppError::File(refused) => file_status(refused),
        AppError::RunPicture(refused) => picture_status(*refused),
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
        AppError::StoredSettings(_) | AppError::TokenSeal(_) | AppError::Store(_) => {
            StatusCode::INTERNAL_SERVER_ERROR
        }
    }
}

/// The HTTP status of a refused tracker token: a server that keeps none, and a login taken or
/// another than the member's, conflict with the request; a token GitHub refuses or one that lacks
/// a scope cannot be processed; a GitHub that cannot be reached makes the service unavailable.
const fn tracker_token_status(refused: &TrackerTokenRefused) -> StatusCode {
    match refused {
        TrackerTokenRefused::Off(_)
        | TrackerTokenRefused::LoginTaken { .. }
        | TrackerTokenRefused::LoginMismatch { .. } => StatusCode::CONFLICT,
        TrackerTokenRefused::Refused | TrackerTokenRefused::ScopeMissing { .. } => {
            StatusCode::UNPROCESSABLE_ENTITY
        }
        TrackerTokenRefused::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

/// The HTTP status of a refused publication, tracker table or tracker action: a missing token, a
/// closed issue, an item yw does not publish, an import into a project its tracker writes, a
/// forge's report to a project whose tracker reads its pull requests, a project with no tracker,
/// an action in a state the request does not move it from, and a comment key another filing
/// holds conflict with the request; a name the board does not offer, a repository the tracker
/// does not list or the admin's token cannot read, and a reader who is no member, cannot be
/// processed; a tracker that is paused, unreachable or not
/// connected makes the service unavailable.
const fn tracker_status(refused: &TrackerRefused) -> StatusCode {
    match refused {
        TrackerRefused::NoToken { .. }
        | TrackerRefused::TokenRefusedNow { .. }
        | TrackerRefused::ReaderWithoutToken { .. }
        | TrackerRefused::NoTracker
        | TrackerRefused::ItemClosed
        | TrackerRefused::Untracked { .. }
        | TrackerRefused::OwnsItems
        | TrackerRefused::OwnsForge
        | TrackerRefused::Off
        | TrackerRefused::NotRetryable { .. }
        | TrackerRefused::NotCancellable { .. }
        | TrackerRefused::KeyTaken { .. }
        | TrackerRefused::LabelConflict => StatusCode::CONFLICT,
        TrackerRefused::UnknownOption(_)
        | TrackerRefused::ReaderUnknown { .. }
        | TrackerRefused::UnknownRepo { .. }
        | TrackerRefused::RepoUnreadable { .. }
        | TrackerRefused::LabelTarget
        | TrackerRefused::LabelProof => StatusCode::UNPROCESSABLE_ENTITY,
        TrackerRefused::Paused { .. }
        | TrackerRefused::CallFailed
        | TrackerRefused::NoConnection
        | TrackerRefused::BoardUnreachable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

/// What a refused publication or tracker table names that the caller can act on.
fn tracker_details(refused: &TrackerRefused, details: &mut Details) {
    match refused {
        TrackerRefused::NoToken { member }
        | TrackerRefused::TokenRefusedNow { member }
        | TrackerRefused::ReaderWithoutToken { member }
        | TrackerRefused::ReaderUnknown { member } => details.put("member", member),
        TrackerRefused::Paused { until } => details.time("until", *until),
        TrackerRefused::UnknownOption(BoardMismatch::Column { column, offered }) => {
            details.put("kind", "column");
            details.put("name", column);
            details.put("options", offered);
        }
        TrackerRefused::UnknownOption(BoardMismatch::Field { field, offered }) => {
            details.put("kind", "field");
            details.put("name", field);
            details.put("options", offered);
        }
        TrackerRefused::UnknownOption(BoardMismatch::Value {
            field,
            value,
            offered,
        }) => {
            details.put("kind", "value");
            details.put("field", field);
            details.put("name", value);
            details.put("options", offered);
        }
        TrackerRefused::Untracked { reference } => details.put("ref", reference),
        TrackerRefused::UnknownRepo { repo } | TrackerRefused::RepoUnreadable { repo } => {
            details.put("repo", repo);
        }
        TrackerRefused::KeyTaken { key } => details.put("key", key),
        TrackerRefused::NotRetryable { action, state }
        | TrackerRefused::NotCancellable { action, state } => {
            details.put("action", action.get());
            details.put("state", state.key());
        }
        TrackerRefused::OwnsItems
        | TrackerRefused::OwnsForge
        | TrackerRefused::Off
        | TrackerRefused::CallFailed
        | TrackerRefused::NoConnection
        | TrackerRefused::BoardUnreachable
        | TrackerRefused::NoTracker
        | TrackerRefused::ItemClosed
        | TrackerRefused::LabelTarget
        | TrackerRefused::LabelProof
        | TrackerRefused::LabelConflict => {}
    }
}

/// What a refusal names that the caller can act on.
fn details_of(error: &AppError) -> Map<String, Value> {
    let mut details = Details::default();
    match error {
        AppError::PublishedThenRefused { issue, refusal } => {
            details = Details(details_of(refusal));
            details.put("issue", IssueView::opened(issue));
        }
        AppError::Tracker(refused) => tracker_details(refused, &mut details),
        AppError::ProjectMoved { to: Some(to) } => details.put("moved_to", to.as_str()),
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
            details.put("item", item);
            if let Some(reference) = item_ref {
                details.put("item_ref", reference);
            }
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
            details.put("item", item);
            if let Some(reference) = item_ref {
                details.put("item_ref", reference);
            }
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
        AppError::ItemClosed { status } => details.put("status", status),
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
            details.put("item", item);
            details.holder(member.as_ref());
            if let Some(reference) = item_ref {
                details.put("item_ref", reference);
            }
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
        _ => {}
    }
    details.0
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

    fn time(&mut self, key: &str, at: OffsetDateTime) {
        if let Ok(text) = at.format(&Rfc3339) {
            self.put(key, text);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use yw_app::error::Missing;
    use yw_app::ports::StoreError;
    use yw_domain::area::QualifiedArea;
    use yw_domain::ids::{FileId, ItemId, SessionId};

    use yw_domain::ids::MemberId;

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

    async fn body_of(error: ApiError) -> (StatusCode, Value, axum::http::HeaderMap) {
        let response = error.into_response();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = http_body_util::BodyExt::collect(response.into_body())
            .await
            .unwrap()
            .to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap(), headers)
    }

    #[tokio::test]
    async fn the_shape_is_code_and_message_under_error() {
        let (status, body, headers) =
            body_of(ApiError::from(AppError::NotFound(Missing::Item(ItemId(7))))).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            body,
            json!({"error": {"code": "not_found", "message": "There is no work item 7."}})
        );
        assert_eq!(headers[header::CONTENT_TYPE], "application/json");
    }

    #[tokio::test]
    async fn an_internal_failure_tells_nothing_of_its_cause() {
        let error = AppError::Store(StoreError::Corrupt {
            what: "claims row 7: areas column".to_owned(),
        });
        let (status, body, _) = body_of(ApiError::from(error)).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body["error"]["code"], "internal");
        assert!(!body.to_string().contains("claims row"));
    }

    #[tokio::test]
    async fn unauthorized_asks_for_a_bearer_token() {
        let (status, body, headers) = body_of(ApiError::unauthorized()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(body["error"]["code"], "unauthorized");
        assert_eq!(headers[header::WWW_AUTHENTICATE], "Bearer");
    }

    #[tokio::test]
    async fn too_many_attempts_says_when_to_retry() {
        let (status, body, headers) = body_of(ApiError::too_many_attempts(6)).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(headers[header::RETRY_AFTER], "6");
        assert_eq!(body["error"]["details"]["retry_after"], 6);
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

    #[test]
    fn messages_are_sentences() {
        assert_eq!(
            sentence("nobody holds this item"),
            "Nobody holds this item."
        );
        assert_eq!(sentence("done."), "Done.");
        assert_eq!(
            ApiError::missing_field("title").message(),
            "The field 'title' is required."
        );
    }
}
