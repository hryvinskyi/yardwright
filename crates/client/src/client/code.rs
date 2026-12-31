//! The published code graphs of a project: the catalogue, the steps of a publication, the packs of a
//! snapshot, and the questions to published code.
//!
//! A pack travels as one gzip member and may take longer than any other request:
//! [`ClientOptions::for_files`] holds the limits of a client that sends or fetches one.
//!
//! [`ClientOptions::for_files`]: super::ClientOptions::for_files

use std::io::{self, Read, Write};

use flate2::Compression;
use flate2::bufread::GzDecoder;
use flate2::write::GzEncoder;
use reqwest::Method;
use reqwest::header::CONTENT_TYPE;
use serde::Serialize;
use serde::de::{DeserializeOwned, IgnoredAny};

use yw_code_model::answer::{Exploration, TypeAnswer};
use yw_code_model::digest::Digest;
use yw_code_model::publication::{
    AskedKind, MOST_PACK_BYTES, Manifest, NewPublication, Pack, PackKind, Pointer, Receipt,
};
use yw_code_model::reader::Page;
use yw_domain::repo::RepoId;

use super::{Client, Empty, Repeat, percent_encode_segment};
use crate::api::{
    BranchImpact, CodeCatalogue, CodePublication, ExploreCode, GoBackRequest, ImpactOfBranch,
    PublishState, TeamAnswer, TypeInCode,
};
use crate::error::ClientError;

/// The type of a body that is one gzip member.
const GZIP: &str = "application/gzip";

/// A pack as it is sent: compressed, under the digest of its text.
#[derive(Debug, Clone)]
pub struct PackedPack {
    digest: Digest,
    body: Vec<u8>,
}

impl PackedPack {
    /// Compresses the text of a pack.
    ///
    /// # Errors
    /// When the pack is longer than one may be.
    pub fn of(pack: &Pack) -> io::Result<Self> {
        let text = pack.encode().map_err(io::Error::other)?;
        let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(text.as_bytes())?;
        Ok(Self {
            digest: Digest::of(text.as_bytes()),
            body: encoder.finish()?,
        })
    }

    /// How many bytes are sent.
    pub fn size(&self) -> u64 {
        u64::try_from(self.body.len()).unwrap_or(u64::MAX)
    }
}

/// The query of the facts or texts that a publication lacks.
#[derive(Serialize)]
struct Missing {
    kind: AskedKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    after: Option<Digest>,
}

/// The query of the next pack of a kind.
#[derive(Serialize)]
struct After<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    after: Option<&'a str>,
}

/// The path of a repository's graphs.
fn route(repo: &RepoId, rest: &str) -> String {
    format!("/v1/code/{}/{rest}", percent_encode_segment(repo.as_str()))
}

impl Client {
    /// `GET /v1/code`: what is published of the repositories that the caller reads or publishes to.
    ///
    /// # Errors
    /// `code_graph_unavailable` from a server that keeps no graphs; [`ClientError::ServerTooOld`];
    /// [`ClientError`].
    pub async fn code_catalogue(&self) -> Result<CodeCatalogue, ClientError> {
        self.newer_route(self.send(self.request(Method::GET, "/v1/code")).await)
    }

    /// `POST /v1/code/{repo}/publications`: announces a snapshot. The same announcement finds the same
    /// publication again, so a lost one is sent again.
    ///
    /// # Errors
    /// `target_moved` with where the target stands now; `code_graph_busy` with the seconds to wait;
    /// `invalid_publication`, `too_many_publications`, `texts_off`, `forbidden`; [`ClientError`].
    pub async fn begin_code_publication(
        &self,
        repo: &RepoId,
        new: &NewPublication,
    ) -> Result<CodePublication, ClientError> {
        let request = self
            .request(Method::POST, &route(repo, "publications"))
            .json(new);
        self.newer_route(self.exchange(request, Repeat::Keyed).await)
    }

    /// `PUT /v1/code/{repo}/publications/{id}/packs/{digest}`: sends a pack. Its digest names it, so a
    /// lost one is sent again.
    ///
    /// # Errors
    /// `code_graph_busy` with the seconds to wait; `invalid_pack`, `pack_taken`, `pack_too_large`,
    /// `publication_too_large`, `publication_state`, `texts_off`; [`ClientError`].
    pub async fn send_pack(
        &self,
        repo: &RepoId,
        publication: &Digest,
        pack: &PackedPack,
    ) -> Result<Receipt, ClientError> {
        let path = format!("publications/{publication}/packs/{}", pack.digest);
        let request = self
            .request(Method::PUT, &route(repo, &path))
            .header(CONTENT_TYPE, GZIP)
            .body(pack.body.clone());
        self.newer_route(self.exchange(request, Repeat::Keyed).await)
    }

    /// `GET /v1/code/{repo}/publications/{id}/missing`: the digests behind `after` of the facts, or of
    /// the texts, that the publication names and the server does not have.
    ///
    /// # Errors
    /// `code_graph_busy` with the seconds to wait; `not_found`, `publication_state`, `texts_off`;
    /// [`ClientError`].
    pub async fn missing_of_publication(
        &self,
        repo: &RepoId,
        publication: &Digest,
        kind: AskedKind,
        after: Option<Digest>,
    ) -> Result<Page<Digest>, ClientError> {
        let path = format!("publications/{publication}/missing");
        let request = self
            .request(Method::GET, &route(repo, &path))
            .query(&Missing { kind, after });
        self.newer_route(self.send(request).await)
    }

    /// `POST /v1/code/{repo}/publications/{id}/publish`: has the snapshot checked, and the target
    /// moved to it. Asked again it goes on with the check, or answers what it came to.
    ///
    /// # Errors
    /// `target_moved` with where the target stands now; `publication_state`; [`ClientError`].
    pub async fn publish_snapshot(
        &self,
        repo: &RepoId,
        publication: &Digest,
    ) -> Result<PublishState, ClientError> {
        let path = format!("publications/{publication}/publish");
        let request = self.request(Method::POST, &route(repo, &path));
        self.newer_route(self.exchange(request, Repeat::Keyed).await)
    }

    /// `DELETE /v1/code/{repo}/publications/{id}`: gives a publication of the caller up.
    ///
    /// # Errors
    /// `not_found`, `publication_state`; [`ClientError`].
    pub async fn give_up_code_publication(
        &self,
        repo: &RepoId,
        publication: &Digest,
    ) -> Result<(), ClientError> {
        let path = format!("publications/{publication}");
        let request = self.request(Method::DELETE, &route(repo, &path));
        let gone: Result<Empty, _> = self.send_repeatable(request).await;
        self.newer_route(gone).map(drop)
    }

    /// `POST /v1/code/{repo}/targets/back`: makes a target stand at a generation that is kept.
    ///
    /// # Errors
    /// `target_moved` with where the target stands now; `not_found`, `forbidden`; [`ClientError`].
    pub async fn go_back(
        &self,
        repo: &RepoId,
        back: &GoBackRequest,
    ) -> Result<Pointer, ClientError> {
        let request = self
            .request(Method::POST, &route(repo, "targets/back"))
            .json(back);
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `GET /v1/code/{repo}/snapshots/{digest}`: what a published snapshot consists of.
    ///
    /// # Errors
    /// `code_graph_busy` with the seconds to wait; `view_expired` for one that no branch has any more;
    /// [`ClientError`].
    pub async fn snapshot(
        &self,
        repo: &RepoId,
        snapshot: &Digest,
    ) -> Result<Manifest, ClientError> {
        let path = format!("snapshots/{snapshot}");
        let request = self.request(Method::GET, &route(repo, &path));
        self.newer_route(self.send(request).await)
    }

    /// `GET /v1/code/{repo}/snapshots/{digest}/packs/{kind}`: the pack of a kind behind the place
    /// `after`, the first one without it; none when there are no more.
    ///
    /// # Errors
    /// `code_graph_busy` with the seconds to wait; `view_expired`, `texts_off`;
    /// [`ClientError::Unexpected`] for a body that is no pack; [`ClientError`].
    pub async fn pack_of_snapshot(
        &self,
        repo: &RepoId,
        snapshot: &Digest,
        kind: PackKind,
        after: Option<&str>,
    ) -> Result<Option<Pack>, ClientError> {
        let path = format!("snapshots/{snapshot}/packs/{}", kind.name());
        let request = self
            .request(Method::GET, &route(repo, &path))
            .query(&After { after });
        let answer = self.answered(request, Repeat::Read).await?;
        match answer.status {
            200 => {
                let pack = unpacked(&answer.body);
                pack.map(Some).ok_or_else(|| ClientError::Unexpected {
                    server: self.server.to_string(),
                    status: answer.status,
                })
            }
            204 => Ok(None),
            status => {
                let refused = self.newer_route(self.decoded::<IgnoredAny>(&answer)).err();
                Err(refused.unwrap_or_else(|| ClientError::Unexpected {
                    server: self.server.to_string(),
                    status,
                }))
            }
        }
    }

    /// `GET /v1/code/{repo}/explore`: what stands around the definitions that a question names.
    ///
    /// # Errors
    /// `no_snapshot`, `invalid_question`, `scope_changed`, `view_expired`, `question_stopped`;
    /// [`ClientError`].
    pub async fn explore_code(
        &self,
        repo: &RepoId,
        question: &ExploreCode,
    ) -> Result<TeamAnswer<Exploration>, ClientError> {
        self.ask_code(repo, "explore", question).await
    }

    /// `GET /v1/code/{repo}/impact`: what a branch changes, whom that reaches, and who else works
    /// there.
    ///
    /// # Errors
    /// As [`Client::explore_code`].
    pub async fn impact_of_branch(
        &self,
        repo: &RepoId,
        question: &ImpactOfBranch,
    ) -> Result<BranchImpact, ClientError> {
        self.ask_code(repo, "impact", question).await
    }

    /// `GET /v1/code/{repo}/type`: the types that a value may have at a place.
    ///
    /// # Errors
    /// `no_snapshot`, `no_such_place`, `question_stopped`; [`ClientError`].
    pub async fn type_in_code(
        &self,
        repo: &RepoId,
        question: &TypeInCode,
    ) -> Result<TeamAnswer<TypeAnswer>, ClientError> {
        self.ask_code(repo, "type", question).await
    }

    async fn ask_code<T: DeserializeOwned>(
        &self,
        repo: &RepoId,
        what: &str,
        question: &impl Serialize,
    ) -> Result<T, ClientError> {
        let request = self
            .request(Method::GET, &route(repo, what))
            .query(question);
        self.newer_route(self.send(request).await)
    }
}

/// The pack in a body: one gzip member that holds the text of a pack no longer than one may be.
fn unpacked(body: &[u8]) -> Option<Pack> {
    let most = u64::try_from(MOST_PACK_BYTES).unwrap_or(u64::MAX);
    let mut text = String::new();
    let mut member = GzDecoder::new(body).take(most.saturating_add(1));
    member.read_to_string(&mut text).ok()?;
    if text.len() > MOST_PACK_BYTES {
        return None;
    }
    Pack::decode(&text).ok()
}
