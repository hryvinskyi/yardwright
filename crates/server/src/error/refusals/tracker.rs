//! How a refusal about the outside tracker is answered, and what it names.

use axum::http::StatusCode;

use yw_app::{TrackerRefused, TrackerTokenRefused};
use yw_domain::tracker::BoardMismatch;

use super::Details;

/// The HTTP status of a refused tracker token: a server that keeps none, and a login taken or
/// another than the member's, conflict with the request; a token GitHub refuses or one that lacks
/// a scope cannot be processed; a GitHub that cannot be reached makes the service unavailable.
pub(super) const fn tracker_token_status(refused: &TrackerTokenRefused) -> StatusCode {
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
pub(super) const fn tracker_status(refused: &TrackerRefused) -> StatusCode {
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
pub(super) fn tracker_details(refused: &TrackerRefused, details: &mut Details) {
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
