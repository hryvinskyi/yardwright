//! What the use cases of the code graphs refuse, as the client receives it.

use axum::http::StatusCode;

use yw_code_model::publication::ArchiveError;
use yw_code_team::CodeError;

use crate::error::ApiError;

/// After how many seconds a request may come again that found no room: as long as one piece of a check
/// takes.
const TRY_AGAIN: u64 = 2;

/// The refusal or failure of a use case. A failure of the file tells nothing of its cause, which goes to
/// the log.
pub fn told(error: CodeError) -> ApiError {
    let error = match error {
        CodeError::App(error) => return ApiError::from_app(error),
        other @ (CodeError::MayNotPublish
        | CodeError::NoRepository
        | CodeError::NoBranch(_)
        | CodeError::NoRevision(_)
        | CodeError::ViewExpired
        | CodeError::ScopeChanged
        | CodeError::Continuation(_)
        | CodeError::TextsOff
        | CodeError::NoSuchPlace { .. }
        | CodeError::Engine(_)
        | CodeError::Archive(_)
        | CodeError::Model(_)
        | CodeError::Full
        | CodeError::Interrupted) => other,
    };
    let (code, status) = (error.code(), status_of(error.code()));
    if code == "code_graph_unavailable" {
        tracing::error!(error = ?error, "the graphs of code could not be used");
        return ApiError::code_graphs_unusable();
    }
    if status == StatusCode::INTERNAL_SERVER_ERROR {
        tracing::error!(code, error = ?error, "a request about code graphs failed");
        return ApiError::internal();
    }
    let told = ApiError::new(status, error.code(), &error.to_string());
    if code == "code_graph_busy" {
        return told.with_retry_after(TRY_AGAIN);
    }
    if let CodeError::Archive(ArchiveError::Moved { now: Some(now) }) = &error {
        return told.with_detail("now", now);
    }
    told
}

/// The status of each code.
fn status_of(code: &str) -> StatusCode {
    match code {
        "invalid_continuation" => StatusCode::BAD_REQUEST,
        "forbidden" => StatusCode::FORBIDDEN,
        "not_found" | "no_snapshot" => StatusCode::NOT_FOUND,
        "scope_changed" | "target_moved" | "publication_state" | "pack_taken" | "texts_off" => {
            StatusCode::CONFLICT
        }
        "view_expired" => StatusCode::GONE,
        "publication_too_large" => StatusCode::PAYLOAD_TOO_LARGE,
        "invalid_publication" | "invalid_pack" | "invalid_question" | "no_such_place" => {
            StatusCode::UNPROCESSABLE_ENTITY
        }
        "too_many_publications" | "code_graph_busy" => StatusCode::TOO_MANY_REQUESTS,
        "code_graph_unavailable" | "question_stopped" => StatusCode::SERVICE_UNAVAILABLE,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}
