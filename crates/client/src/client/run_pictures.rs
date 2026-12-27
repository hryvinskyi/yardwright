//! The pictures of a run's story, sent by its machine.
//!
//! A picture travels as the body itself, as a file does: [`ClientOptions::for_files`] holds the
//! limits of a client that sends one.
//!
//! [`ClientOptions::for_files`]: super::ClientOptions::for_files

use reqwest::Method;
use reqwest::header::CONTENT_TYPE;

use yw_domain::run::RunKey;
use yw_domain::run::view::PictureDigest;

use super::{Client, Repeat};
use crate::error::ClientError;

impl Client {
    /// `PUT /v1/runs/{run}/pictures/{sha256}`: sends a picture that the story of a run of this
    /// member's names. Its digest names it, so one the server has already is taken again without a
    /// refusal.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no pictures; `picture_not_named` when
    /// the story names it no more; `not_a_picture`, `picture_mismatch` and `file_too_large` for what
    /// it holds; `files_full`; `too_many_uploads` from a busy server; [`ClientError`].
    pub async fn send_run_picture(
        &self,
        run: &RunKey,
        sha256: &PictureDigest,
        content: Vec<u8>,
    ) -> Result<(), ClientError> {
        let request = self
            .request(Method::PUT, &format!("/v1/runs/{run}/pictures/{sha256}"))
            .header(CONTENT_TYPE, "application/octet-stream")
            .body(content);
        self.newer_route(self.exchange(request, Repeat::Keyed).await)
    }
}
