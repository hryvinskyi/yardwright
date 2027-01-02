//! The documents of a project: listed, read in any version, changed, and their conflicts settled.
//!
//! A document travels as the body itself, and may take longer than any other request:
//! [`ClientOptions::for_files`] holds the limits of a client that writes or reads one. Every route is newer
//! than the documents of a project, so a server without it is [`ClientError::ServerTooOld`].
//!
//! [`ClientOptions::for_files`]: super::ClientOptions::for_files

use reqwest::Method;
use reqwest::header::CONTENT_TYPE;
use serde::Serialize;
use serde::de::DeserializeOwned;

use yw_domain::ids::{ConflictId, VersionId};

use super::{Client, Repeat};
use crate::api::{
    Conflicts, DocumentChange, DocumentFacts, DocumentHistory, DocumentInVersion, DocumentList,
    DocumentName, DocumentRestored, DocumentsQuery, EditNote, EraseVersions, FoundNotes,
    MoveDocument, NoteParagraphs, NotesSearch, RelatedDocuments, RemoveDocument, RestoreDocument,
    SettleConflict, VersionsErased, WriteDocument,
};
use crate::error::ClientError;

/// The document that a query names.
#[derive(Serialize)]
struct Of<'d> {
    #[serde(flatten)]
    document: Option<&'d DocumentName>,
}

impl<'d> Of<'d> {
    fn one(document: &'d DocumentName) -> Self {
        let document = Some(document);
        Self { document }
    }
}

impl Client {
    /// `GET /v1/knowledge/documents`: a part of the list.
    ///
    /// # Errors
    /// `knowledge_off` in a project without a knowledge base; [`ClientError`].
    pub async fn documents(&self, query: &DocumentsQuery) -> Result<DocumentList, ClientError> {
        let request = self.request(Method::GET, "/v1/knowledge/documents");
        self.newer_route(self.send(request.query(query)).await)
    }

    /// `GET /v1/knowledge/search`: the notes that answer a question.
    ///
    /// # Errors
    /// `knowledge_off`; `knowledge_search_unavailable` from a server that cannot search; [`ClientError`].
    pub async fn search_notes(&self, search: &NotesSearch) -> Result<FoundNotes, ClientError> {
        let request = self.request(Method::GET, "/v1/knowledge/search");
        self.newer_route(self.send(request.query(search)).await)
    }

    /// `GET /v1/knowledge/document/related`: what links to a document, where its links lead, and what is close
    /// by its meaning.
    ///
    /// # Errors
    /// `knowledge_off`, `not_found`, `document_removed`; `knowledge_search_unavailable` from a server that
    /// cannot search; [`ClientError`].
    pub async fn related_documents(
        &self,
        document: &DocumentName,
    ) -> Result<RelatedDocuments, ClientError> {
        let request = self.request(Method::GET, "/v1/knowledge/document/related");
        self.newer_route(self.send(request.query(&Of::one(document))).await)
    }

    /// `GET /v1/knowledge/document`: what is known of a document, in its latest version or in `version`.
    ///
    /// # Errors
    /// `knowledge_off`, `not_found`; `version_elsewhere` for a version of another document; [`ClientError`].
    pub async fn document(
        &self,
        document: &DocumentName,
        version: Option<VersionId>,
    ) -> Result<DocumentFacts, ClientError> {
        let request = self.request(Method::GET, "/v1/knowledge/document");
        let request = request
            .query(&Of::one(document))
            .query(&[("version", version)]);
        self.newer_route(self.send(request).await)
    }

    /// `GET /v1/knowledge/document/content`: what the version that is shown holds.
    ///
    /// # Errors
    /// `text_erased` when an admin erased it; `too_many_downloads` from a busy server;
    /// [`ClientError::Unexpected`] for an answer of another length than the version's; [`ClientError`].
    pub async fn document_content(&self, at: &DocumentInVersion) -> Result<Vec<u8>, ClientError> {
        let request = self.request(Method::GET, "/v1/knowledge/document/content");
        let named = [("id", at.document.id.0), ("version", at.shown.id.0)];
        self.whole_body(request.query(&named), at.shown.size).await
    }

    /// `GET /v1/knowledge/document/paragraphs`: the paragraphs of a note without the first `skip`.
    ///
    /// # Errors
    /// `knowledge_off`, `not_found`, `document_removed`, `not_a_note`; [`ClientError`].
    pub async fn document_paragraphs(
        &self,
        document: &DocumentName,
        skip: usize,
    ) -> Result<NoteParagraphs, ClientError> {
        let request = self.request(Method::GET, "/v1/knowledge/document/paragraphs");
        let request = request.query(&Of::one(document)).query(&[("skip", skip)]);
        self.newer_route(self.send(request).await)
    }

    /// `GET /v1/knowledge/document/history`: the versions of a document before `before`, the latest first, and
    /// at most `limit`.
    ///
    /// # Errors
    /// `knowledge_off`, `not_found`; [`ClientError`].
    pub async fn document_history(
        &self,
        document: &DocumentName,
        before: Option<VersionId>,
        limit: u32,
    ) -> Result<DocumentHistory, ClientError> {
        let request = self.request(Method::GET, "/v1/knowledge/document/history");
        let request = request.query(&Of::one(document));
        let request = request
            .query(&[("before", before)])
            .query(&[("limit", limit)]);
        self.newer_route(self.send(request).await)
    }

    /// `PUT /v1/knowledge/document`: writes a whole document. Its key names the sending, so a lost one is sent
    /// again and does nothing more.
    ///
    /// # Errors
    /// `knowledge_off`, `not_found`, and the refusals of a text that is not taken; [`ClientError`].
    pub async fn write_document(
        &self,
        document: &WriteDocument,
        content: Vec<u8>,
    ) -> Result<DocumentChange, ClientError> {
        let request = self
            .request(Method::PUT, "/v1/knowledge/document")
            .query(document)
            .header(CONTENT_TYPE, "application/octet-stream")
            .body(content);
        self.newer_route(self.exchange(request, Repeat::Keyed).await)
    }

    /// `POST /v1/knowledge/document/edit`: changes paragraphs of a note.
    ///
    /// # Errors
    /// `knowledge_off`, `not_found`, and the refusals of a change that cannot be made; [`ClientError`].
    pub async fn edit_document(&self, edit: &EditNote) -> Result<DocumentChange, ClientError> {
        let request = self.request(Method::POST, "/v1/knowledge/document/edit");
        self.newer_route(self.exchange(request.json(edit), Repeat::Keyed).await)
    }

    /// `POST /v1/knowledge/document/move`.
    ///
    /// # Errors
    /// `knowledge_off`, `not_found`, `version_outdated` when somebody moved it meanwhile, and the refusals of a
    /// path that is taken; [`ClientError`].
    pub async fn move_document(&self, to: &MoveDocument) -> Result<DocumentChange, ClientError> {
        self.change_document("document/move", to).await
    }

    /// `POST /v1/knowledge/document/remove`.
    ///
    /// # Errors
    /// `knowledge_off`, `not_found`, `version_outdated` when somebody changed it meanwhile; [`ClientError`].
    pub async fn remove_document(
        &self,
        document: &RemoveDocument,
    ) -> Result<DocumentChange, ClientError> {
        self.change_document("document/remove", document).await
    }

    /// `POST /v1/knowledge/document/restore`.
    ///
    /// # Errors
    /// `knowledge_off`, `not_found`, `version_outdated`, `document_not_removed`, `text_erased`, `documents_full`,
    /// and the refusals of a path that is taken; [`ClientError`].
    pub async fn restore_document(
        &self,
        document: &RestoreDocument,
    ) -> Result<DocumentRestored, ClientError> {
        self.change_document("document/restore", document).await
    }

    /// `POST /v1/knowledge/document/erase`, for an admin.
    ///
    /// # Errors
    /// `forbidden`, `knowledge_off`, `not_found`, `version_latest`; [`ClientError`].
    pub async fn erase_versions(
        &self,
        versions: &EraseVersions,
    ) -> Result<VersionsErased, ClientError> {
        self.change_document("document/erase", versions).await
    }

    /// `GET /v1/knowledge/conflicts`: conflicts after `after`, of a document or of all, and the settled ones too
    /// when asked.
    ///
    /// # Errors
    /// `knowledge_off`; `not_found` for the document; [`ClientError`].
    pub async fn document_conflicts(
        &self,
        document: Option<&DocumentName>,
        settled: bool,
        after: Option<ConflictId>,
    ) -> Result<Conflicts, ClientError> {
        let request = self.request(Method::GET, "/v1/knowledge/conflicts");
        let request = request
            .query(&Of { document })
            .query(&[("settled", settled)])
            .query(&[("after", after)]);
        self.newer_route(self.send(request).await)
    }

    /// `GET /v1/knowledge/conflicts/{id}/content`: the edition that is not in the document.
    ///
    /// # Errors
    /// `conflict_settled`; `too_many_downloads` from a busy server; [`ClientError`].
    pub async fn conflict_content(&self, conflict: ConflictId) -> Result<Vec<u8>, ClientError> {
        let path = format!("/v1/knowledge/conflicts/{conflict}/content");
        self.any_body(self.request(Method::GET, &path)).await
    }

    /// `POST /v1/knowledge/conflicts/{id}/settle`.
    ///
    /// # Errors
    /// `knowledge_off`, `not_found`; `conflict_settled` when it ended in the other way; `place_changed`;
    /// `text_erased`; [`ClientError`].
    pub async fn settle_conflict(
        &self,
        conflict: ConflictId,
        settle: &SettleConflict,
    ) -> Result<DocumentChange, ClientError> {
        let route = format!("conflicts/{conflict}/settle");
        self.change_document(&route, settle).await
    }

    /// Asks for a change whose repeat changes nothing more.
    async fn change_document<T: DeserializeOwned>(
        &self,
        route: &str,
        body: &impl Serialize,
    ) -> Result<T, ClientError> {
        let request = self.request(Method::POST, &format!("/v1/knowledge/{route}"));
        self.newer_route(self.send_repeatable(request.json(body)).await)
    }
}
