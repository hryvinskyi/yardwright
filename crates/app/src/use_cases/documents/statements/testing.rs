//! Code graphs that say what a test has them say.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use yw_domain::commit::CommitSha;
use yw_domain::document::ContentDigest;
use yw_domain::ids::{DocumentId, ProjectId};
use yw_domain::repo::RepoId;
use yw_domain::statement::{
    AddressText, CheckLevel, CheckedAddress, CodeNow, CodeProof, DoubtReason, GoneReason,
    KeptCheck, ProofRules,
};

use super::{ConfirmStatement, ConfirmStatementInput};
use crate::actor::Actor;
use crate::error::AppError;
use crate::ports::{
    AddressAnswer, AddressAsked, CodeProofs, CodeToday, FoundAddress, Holds, StoreResult,
};
use crate::records::DocumentAt;
use crate::use_cases::documents::testing::{Base, fingerprint};

/// A project with two repositories, of which only alice reads the second.
pub(super) const TWO_REPOS: &str = r#"{"knowledge": {"enabled": true}, "repos": [
    {"id": "api", "remote": "github.com/acme/widgets"},
    {"id": "web", "remote": "example.com/acme/web", "code": {"readers": ["alice"]}}
]}"#;

pub(super) fn written(text: &str) -> AddressText {
    AddressText::parse(text).unwrap()
}

pub(super) fn repo(id: &str) -> RepoId {
    RepoId::parse(id).unwrap()
}

pub(super) fn commit(name: &str) -> CommitSha {
    CommitSha::parse(name).unwrap()
}

pub(super) fn digest(number: u8) -> ContentDigest {
    ContentDigest::from_bytes([number; 32])
}

/// A proof of code that is known by this number.
pub(super) fn proof(level: CheckLevel, code: u8) -> CodeProof {
    CodeProof {
        level,
        digest: digest(code),
        files: None,
        rules: ProofRules::parse("rules 1").unwrap(),
    }
}

pub(super) fn found(repo_id: &str, holds: Holds) -> AddressAnswer {
    AddressAnswer::Found(FoundAddress {
        repo: repo(repo_id),
        commit: commit("aaaa"),
        path: "src/fees.rs".to_owned(),
        symbol: None,
        holds,
    })
}

/// The code of each address, by a number that is another one when the code is. Every address is in `api`, but those
/// that begin with `web`.
#[derive(Default)]
pub(super) struct Code {
    places: Mutex<BTreeMap<AddressText, u8>>,
    default: Mutex<BTreeMap<RepoId, CommitSha>>,
}

impl Code {
    /// A branch whose published commit is this one, with this code.
    pub(super) fn published(at: &str, code: &[(&str, u8)]) -> Arc<Self> {
        let published = Arc::new(Self::default());
        published.publish(at, code);
        published
    }

    pub(super) fn publish(&self, at: &str, code: &[(&str, u8)]) {
        let places = code.iter().map(|(text, code)| (written(text), *code));
        *self.places.lock().unwrap() = places.collect();
        let commits = ["api", "web"].map(|id| (repo(id), commit(at)));
        *self.default.lock().unwrap() = commits.into();
    }

    fn code_at(&self, address: &AddressText) -> Option<u8> {
        self.places.lock().unwrap().get(address).copied()
    }
}

fn repo_of(address: &AddressText) -> RepoId {
    let is_of_web = address.as_str().starts_with("web");
    repo(if is_of_web { "web" } else { "api" })
}

#[async_trait]
impl CodeProofs for Code {
    async fn prove(
        &self,
        _: ProjectId,
        commits: &BTreeMap<RepoId, CommitSha>,
        addresses: &[AddressAsked],
    ) -> StoreResult<Vec<AddressAnswer>> {
        let default = self.default.lock().unwrap().clone();
        let answers = addresses.iter().map(|asked| {
            let Some(code) = self.code_at(&asked.written) else {
                return AddressAnswer::Nothing;
            };
            let repo = repo_of(&asked.written);
            let commit = commits.get(&repo).or_else(|| default.get(&repo));
            let level = asked.level.unwrap_or(CheckLevel::Definition);
            AddressAnswer::Found(FoundAddress {
                commit: commit.unwrap().clone(),
                repo,
                path: "src/fees.rs".to_owned(),
                symbol: None,
                holds: Holds::Proof(proof(level, code)),
            })
        });
        Ok(answers.collect())
    }

    async fn today(&self, _: ProjectId, addresses: &[CheckedAddress]) -> StoreResult<CodeToday> {
        let now = addresses
            .iter()
            .map(|one| match self.code_at(&one.written) {
                Some(0) => CodeNow::Unknown(DoubtReason::Unread),
                Some(code) => CodeNow::There(proof(one.proof.level, code)),
                None => CodeNow::Gone(GoneReason::NoSymbol),
            });
        Ok(CodeToday {
            commits: self.default.lock().unwrap().clone(),
            addresses: now.collect(),
        })
    }
}

/// A project with [`TWO_REPOS`].
pub(super) async fn base() -> Base {
    let base = Base::new().await;
    let mut tx = base.env.deps.store.begin().await.unwrap();
    let settings = serde_json::from_str(TWO_REPOS).unwrap();
    tx.put_settings(base.env.project, &settings).await.unwrap();
    tx.commit().await.unwrap();
    base
}

/// A check of the paragraph with this number of what `text`, the note's text, says.
pub(super) fn input(
    base: &Base,
    document: DocumentId,
    text: &str,
    paragraph: usize,
) -> ConfirmStatementInput {
    ConfirmStatementInput {
        document: DocumentAt::Id(document),
        paragraph: fingerprint(text, paragraph),
        commits: BTreeMap::new(),
        addresses: Vec::new(),
        left_out: [].into(),
        said: None,
        key: base.new_key(),
        run: None,
    }
}

pub(super) async fn confirm(
    base: &Base,
    code: &Arc<Code>,
    who: &Actor,
    input: ConfirmStatementInput,
) -> Result<KeptCheck, AppError> {
    let confirm = ConfirmStatement::new(&base.env.deps, code.clone());
    confirm.execute(who, input).await
}
