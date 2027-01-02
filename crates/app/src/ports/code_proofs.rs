//! Where the addresses in a document lead in the code, and the proofs of what is there.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;

use yw_domain::commit::CommitSha;
use yw_domain::document::ContentDigest;
use yw_domain::ids::ProjectId;
use yw_domain::repo::RepoId;
use yw_domain::statement::{
    AddressText, CheckLevel, CheckedAddress, CodeNow, CodeProof, DoubtReason, GoneReason,
};

use super::store::StoreResult;

/// An address whose proof is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressAsked {
    pub written: AddressText,
    /// What the code at the address is said to call.
    pub reaches: Option<AddressText>,
    /// None asks for the one repository in which it is.
    pub repo: Option<RepoId>,
    /// None asks for the level that is usual for what is there. Of a file in which another address of the same
    /// question lies, that is no more than that the file exists.
    pub level: Option<CheckLevel>,
}

/// What is known of the code at an address that was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Holds {
    Proof(CodeProof),
    /// The proof would need the text, of which no more is known here than the digest of the whole file.
    FileOnly(ContentDigest),
    /// There is no proof on that level. These it has.
    NoSuchLevel(BTreeSet<CheckLevel>),
}

/// An address that was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundAddress {
    pub repo: RepoId,
    pub commit: CommitSha,
    /// From the root of the repository.
    pub path: String,
    pub symbol: Option<String>,
    pub holds: Holds,
}

/// Where an address leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddressAnswer {
    Found(FoundAddress),
    Gone {
        repo: RepoId,
        reason: GoneReason,
    },
    /// Both ends are there, and the one does not call the other.
    NoCall {
        repo: RepoId,
    },
    /// The ends are in two repositories.
    Apart {
        repos: [RepoId; 2],
    },
    Unknown {
        /// In which repositories it can be.
        repos: BTreeSet<RepoId>,
        reason: DoubtReason,
    },
    /// Nothing says that the words are an address of code.
    Nothing,
}

/// What the default branches say now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CodeToday {
    /// The commits whose graphs are published. A repository without one is not among them.
    pub commits: BTreeMap<RepoId, CommitSha>,
    /// What each address that was asked for says, in their order.
    pub addresses: Vec<CodeNow>,
}

/// Finds addresses in the published code graphs of a project. It looks in every repository of the project, whoever
/// asks: who may see the answer, the caller decides.
#[async_trait]
pub trait CodeProofs: Send + Sync {
    /// Where these addresses lead, in their order. A repository is looked at as it was in the commit that is given
    /// for it, and as its default branch is now when none is given.
    async fn prove(
        &self,
        project: ProjectId,
        commits: &BTreeMap<RepoId, CommitSha>,
        addresses: &[AddressAsked],
    ) -> StoreResult<Vec<AddressAnswer>>;

    /// What the default branches say now of addresses that were checked, each on the level of its check.
    async fn today(
        &self,
        project: ProjectId,
        addresses: &[CheckedAddress],
    ) -> StoreResult<CodeToday>;
}
