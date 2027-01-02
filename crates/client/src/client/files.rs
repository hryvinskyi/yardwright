//! The files of a work item: attached, listed, read and removed.
//!
//! A file travels as the body itself, and may take longer than any other request:
//! [`ClientOptions::for_files`] holds the limits of a client that sends or reads one.
//!
//! [`ClientOptions::for_files`]: super::ClientOptions::for_files

use reqwest::header::CONTENT_TYPE;
use reqwest::{Method, RequestBuilder};
use serde::de::IgnoredAny;

use yw_domain::ids::{FileId, ItemId};

use super::{Client, Repeat};
use crate::api::{Attached, FileRemoved, ItemFile, ItemFiles, NewFile};
use crate::error::ClientError;

impl Client {
    /// `POST /v1/items/{id}/files`: attaches a file that holds `content`. Its key names the
    /// sending, so a lost one is sent again and finds the file the first one stored.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no files; `file_too_large`,
    /// `too_many_files` and `files_full`; `too_many_uploads` from a busy one; [`ClientError`].
    pub async fn attach_file(
        &self,
        item: ItemId,
        file: &NewFile,
        content: Vec<u8>,
    ) -> Result<Attached, ClientError> {
        let request = self
            .request(Method::POST, &format!("/v1/items/{item}/files"))
            .query(file)
            .header(CONTENT_TYPE, "application/octet-stream")
            .body(content);
        self.newer_route(self.exchange(request, Repeat::Keyed).await)
    }

    /// `GET /v1/items/{id}/files`: every file of the item and of the notes on it.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no files; [`ClientError`].
    pub async fn files(&self, item: ItemId) -> Result<ItemFiles, ClientError> {
        let request = self.request(Method::GET, &format!("/v1/items/{item}/files"));
        self.newer_route(self.send(request).await)
    }

    /// `GET /v1/items/{id}/files/{file}`: what a listed file holds.
    ///
    /// # Errors
    /// `not_found` when it was removed since; [`ClientError::ServerTooOld`] from a server that keeps
    /// no files; `too_many_downloads` from a busy server;
    /// [`ClientError::Unexpected`] for an answer of another length than the file's;
    /// [`ClientError`].
    pub async fn file_content(
        &self,
        item: ItemId,
        file: &ItemFile,
    ) -> Result<Vec<u8>, ClientError> {
        let request = self.request(Method::GET, &format!("/v1/items/{item}/files/{}", file.id));
        self.whole_body(request, file.size).await
    }

    /// What `request` reads, which is `size` bytes long.
    ///
    /// # Errors
    /// [`ClientError::Unexpected`] for an answer of another length; [`ClientError::ServerTooOld`] from
    /// a server without the route; [`ClientError`].
    pub(super) async fn whole_body(
        &self,
        request: RequestBuilder,
        size: u64,
    ) -> Result<Vec<u8>, ClientError> {
        let body = self.any_body(request).await?;
        if u64::try_from(body.len()) == Ok(size) {
            return Ok(body);
        }
        Err(ClientError::Unexpected {
            server: self.server.to_string(),
            status: 200,
        })
    }

    /// What `request` reads, however long it is.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server without the route; [`ClientError`].
    pub(super) async fn any_body(&self, request: RequestBuilder) -> Result<Vec<u8>, ClientError> {
        let answer = self.answered(request, Repeat::Read).await?;
        if answer.status == 200 {
            return Ok(answer.body);
        }
        let refused = self.newer_route(self.decoded::<IgnoredAny>(&answer)).err();
        Err(refused.unwrap_or_else(|| ClientError::Unexpected {
            server: self.server.to_string(),
            status: answer.status,
        }))
    }

    /// `DELETE /v1/items/{id}/files/{file}`: removes a file its caller attached, or any as an admin.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no files; `forbidden` for another
    /// member's file; [`ClientError`].
    pub async fn remove_file(
        &self,
        item: ItemId,
        file: FileId,
    ) -> Result<FileRemoved, ClientError> {
        let request = self.request(Method::DELETE, &format!("/v1/items/{item}/files/{file}"));
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `DELETE /v1/items/{id}/files/{file}?draft=true`: takes back a file its caller sent for a note
    /// not written yet. One that a note took stays.
    ///
    /// # Errors
    /// As [`Client::remove_file`].
    pub async fn take_back_draft(
        &self,
        item: ItemId,
        file: FileId,
    ) -> Result<FileRemoved, ClientError> {
        let request = self
            .request(Method::DELETE, &format!("/v1/items/{item}/files/{file}"))
            .query(&[("draft", true)]);
        self.newer_route(self.send_repeatable(request).await)
    }
}
