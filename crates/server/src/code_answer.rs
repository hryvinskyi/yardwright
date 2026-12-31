//! How an answer to a question about code is sent.

use axum::Json;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Serialize;

use yw_code_model::digest::Digest;
use yw_code_model::gaps::StopReason;
use yw_code_team::{CodeError, EngineError};

use crate::error::ApiError;
use crate::file_answer::holds;

#[cfg(test)]
#[path = "code_answer_tests.rs"]
mod tests;

/// The most bytes of an answer.
const MOST_BYTES: usize = 256 * 1024;

/// An answer that was made for this request, with the rights that its caller has now. Its tag is the
/// digest of its bytes, so whoever holds the same answer already gets `304`, and nobody is told so of
/// an answer that would be another one today.
pub struct CodeAnswer<T> {
    answer: T,
    /// The headers of the request.
    asked: HeaderMap,
}

impl<T> CodeAnswer<T> {
    /// The answer to a request with these headers.
    pub const fn new(answer: T, asked: HeaderMap) -> Self {
        Self { answer, asked }
    }
}

impl<T: Serialize> IntoResponse for CodeAnswer<Json<T>> {
    fn into_response(self) -> Response {
        let bytes = match serde_json::to_vec(&self.answer.0) {
            Ok(bytes) => bytes,
            Err(error) => {
                tracing::error!(error = %error, "an answer about code could not be written");
                return ApiError::internal().into_response();
            }
        };
        if bytes.len() > MOST_BYTES {
            let stopped = CodeError::Engine(EngineError::Stopped(StopReason::Size));
            return ApiError::from(stopped).into_response();
        }
        let tag = format!("\"{}\"", Digest::of(&bytes));
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-cache"),
        );
        if let Ok(tag) = HeaderValue::from_str(&tag) {
            headers.insert(header::ETAG, tag);
        }
        if holds(&self.asked, &tag) {
            return (StatusCode::NOT_MODIFIED, headers).into_response();
        }
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        (headers, bytes).into_response()
    }
}
