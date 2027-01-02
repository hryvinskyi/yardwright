//! The error answer of every route: `{ "error": { "code": "...", "message": "..." } }`, with a
//! stable `snake_case` code for clients to act on, a sentence for the person reading it, in English
//! or in the language of the page that asks, and, where a refusal names something the caller can act on, a `details` object. The sentence
//! never carries an internal error's text; that goes to the log.

mod refusals;

use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde_json::{Map, Value, json};

use yw_app::AppError;
use yw_code_team::CodeError;
use yw_domain::item::FileSize;
use yw_knowledge::KnowledgeError;

use crate::ui::language::{refusal_words, too_large_words, tr, unfit_words};
use refusals::{details_of, status_of, told};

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
        Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            "too_many_attempts",
            tr!(
                "too many attempts with an invalid token from this address; wait before trying again"
            ),
        )
        .with_retry_after(seconds)
    }

    /// Says that the same request may be sent again after `seconds`.
    #[must_use]
    pub fn with_retry_after(mut self, seconds: u64) -> Self {
        self.retry_after = Some(seconds);
        self.with_detail("retry_after", seconds)
    }

    /// The service failed in a way the caller cannot fix.
    pub fn internal() -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            tr!("the service could not complete the request; try again"),
        )
    }

    /// The request took longer than the service allows.
    pub fn timeout() -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "timeout",
            tr!("the service took too long to answer; try again"),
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
        Self::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "file_too_large",
            &too_large_words(most),
        )
        .with_detail("limit", most)
    }

    /// A pack of a code graph is longer than the `most` bytes it may be, as it is sent or unpacked.
    pub fn pack_too_large(most: u64) -> Self {
        let sentence = format!("this pack may hold at most {}", FileSize(most));
        Self::new(StatusCode::PAYLOAD_TOO_LARGE, "pack_too_large", &sentence)
            .with_detail("limit", most)
    }

    /// This server keeps no graphs of code, because it was told not to.
    pub fn code_graphs_off() -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "code_graph_unavailable",
            "this server keeps no graphs of code; whoever runs it turns them on with YW_CODE_DATABASE",
        )
    }

    /// The graphs of code cannot be read or written, for a reason that the log has.
    pub fn code_graphs_unusable() -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "code_graph_unavailable",
            "the graphs of code cannot be used now; whoever runs the server finds the reason in its log",
        )
    }

    /// This server finds no notes, because it was told not to.
    pub fn knowledge_search_off() -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "knowledge_search_unavailable",
            "this server has no search of notes; whoever runs it turns it on with YW_KNOWLEDGE_DATABASE",
        )
    }

    /// The index of the notes cannot be read, for a reason that the log has.
    pub fn knowledge_search_unusable() -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "knowledge_search_unavailable",
            "notes cannot be searched now; whoever runs the server finds the reason in its log",
        )
    }

    /// As many files are on their way in as the service, or the member, may have.
    pub fn too_many_uploads() -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "too_many_uploads",
            tr!("the service is taking in as many files as it can at once; try again in a minute"),
        )
    }

    /// As many files are on their way out as the service, or the member, may have.
    pub fn too_many_downloads() -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "too_many_downloads",
            tr!("the service is sending as many files as it can at once; try again in a minute"),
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
            &tr!("the field '{field}' is required", field = field),
        )
        .with_detail("field", field)
    }

    /// A field of the request holds a value its rules refuse; `reason` states the rule.
    pub fn invalid_field(field: &str, reason: &dyn std::fmt::Display) -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
            &unfit_words(field, reason),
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
        if matches!(error, AppError::Store(_)) {
            tracing::warn!(code = error.code(), error = ?error, "a request was not carried out");
        }
        let mut answer = Self::new(status, error.code(), &refusal_words(&error));
        answer.details = details_of(&error);
        answer
    }
}

impl From<AppError> for ApiError {
    fn from(error: AppError) -> Self {
        Self::from_app(error)
    }
}

impl From<CodeError> for ApiError {
    fn from(error: CodeError) -> Self {
        told(error)
    }
}

impl From<KnowledgeError> for ApiError {
    fn from(error: KnowledgeError) -> Self {
        match error {
            KnowledgeError::App(error) => Self::from_app(error),
            error @ (KnowledgeError::Index(_) | KnowledgeError::Model(_)) => {
                tracing::error!(error = ?error, "notes could not be looked for");
                Self::knowledge_search_unusable()
            }
        }
    }
}

impl From<JsonRejection> for ApiError {
    fn from(rejection: JsonRejection) -> Self {
        tracing::debug!(reason = %rejection.body_text(), "a request body was refused");
        Self::unread_body(&rejection)
    }
}

impl ApiError {
    /// The body of a request could not be read as what its route takes. What the reading said of it may
    /// quote the body, so a route that takes a secret there answers this without writing it to the log.
    pub fn unread_body(rejection: &JsonRejection) -> Self {
        match rejection.status() {
            StatusCode::PAYLOAD_TOO_LARGE => Self::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "body_too_large",
                tr!("the request body is larger than this service accepts"),
            ),
            StatusCode::UNSUPPORTED_MEDIA_TYPE => Self::new(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "unsupported_media_type",
                "send the request body as JSON, with the header 'Content-Type: application/json'",
            ),
            _ => Self::wrong_shape(),
        }
    }

    /// The body of a request is not of the shape that its route takes.
    pub fn wrong_shape() -> Self {
        Self::new(
            StatusCode::BAD_REQUEST,
            "invalid_json",
            "the request body is not JSON of the shape this route expects",
        )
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

#[cfg(test)]
mod tests {
    use yw_app::error::Missing;
    use yw_app::ports::StoreError;
    use yw_domain::ids::ItemId;

    use super::*;

    pub(super) async fn body_of(error: ApiError) -> (StatusCode, Value, axum::http::HeaderMap) {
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
