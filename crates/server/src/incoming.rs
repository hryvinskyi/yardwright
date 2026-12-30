//! The body of a request that carries a file or a picture: read whole once somebody decided to take
//! it, and let go by otherwise.

use std::time::Duration;

use axum::body::{Body, BodyDataStream, Bytes};
use axum::http::{HeaderMap, header};
use futures_util::StreamExt;
use tokio::time::timeout;

use yw_domain::item::AttachedFile;

use crate::error::ApiError;

/// How long the body of a refused request may take to go by.
const GOING_BY: Duration = Duration::from_secs(120);

/// Lets the body of a refused request go by, for two minutes at most. A connection closed on what is
/// still being sent would reach the sender in place of the answer.
pub async fn let_go_by(body: Body) {
    let mut content = Incoming::of(&HeaderMap::new(), body);
    if timeout(GOING_BY, content.discard()).await.is_err() {
        tracing::debug!("the body of a refused request took too long to go by");
    }
}

/// The body of a request, on its way in.
pub struct Incoming {
    /// How many bytes its sender says are coming.
    declared: Option<u64>,
    /// What is still coming; `None` once it ended or broke off.
    rest: Option<BodyDataStream>,
    /// How many bytes came.
    came: u64,
}

impl Incoming {
    /// The body of a request with these headers.
    pub fn of(headers: &HeaderMap, body: Body) -> Self {
        let declared = headers.get(header::CONTENT_LENGTH);
        Self {
            declared: declared.and_then(|value| value.to_str().ok()?.parse().ok()),
            rest: Some(body.into_data_stream()),
            came: 0,
        }
    }

    /// How many bytes its sender says are coming, when they say it.
    pub const fn declared(&self) -> Option<u64> {
        self.declared
    }

    async fn next(&mut self) -> Option<Result<Bytes, axum::Error>> {
        let chunk = self.rest.as_mut()?.next().await;
        match &chunk {
            Some(Ok(chunk)) => self.came += u64::try_from(chunk.len()).unwrap_or(u64::MAX),
            Some(Err(_)) | None => self.rest = None,
        }
        chunk
    }

    /// Reads it whole, and no more than `most` bytes of it.
    ///
    /// # Errors
    /// `file_too_large` for a longer one; `invalid_request` naming `body` for one that broke off.
    pub async fn read(&mut self, most: u64) -> Result<Vec<u8>, ApiError> {
        self.read_or(most, ApiError::file_too_large).await
    }

    /// Reads it whole as [`Incoming::read`] does, and refuses a longer one as `too_large` says.
    ///
    /// # Errors
    /// What `too_large` makes of `most`; `invalid_request` naming `body` for one that broke off.
    pub async fn read_or(
        &mut self,
        most: u64,
        too_large: fn(u64) -> ApiError,
    ) -> Result<Vec<u8>, ApiError> {
        let expected = self.declared.unwrap_or(0);
        if expected > most {
            return Err(too_large(most));
        }
        let mut content = Vec::with_capacity(usize::try_from(expected).unwrap_or(0));
        while let Some(chunk) = self.next().await {
            let chunk = chunk.map_err(|error| {
                tracing::debug!(error = %error, "a file broke off on its way in");
                ApiError::invalid_field("body", &"it broke off before the whole file came")
            })?;
            if self.came > most {
                return Err(too_large(most));
            }
            content.extend_from_slice(&chunk);
        }
        Ok(content)
    }

    /// Lets what is still coming go by, as [`let_go_by`] does, up to the size of the largest file.
    pub async fn discard(&mut self) {
        while self.came <= AttachedFile::MOST_BYTES && self.next().await.is_some() {}
    }
}
