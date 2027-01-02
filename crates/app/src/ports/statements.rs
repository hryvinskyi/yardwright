//! What the documents say about the code: who checked it, and which addresses in them led somewhere.

use std::collections::BTreeSet;

use async_trait::async_trait;

use yw_domain::ids::{CheckId, DocumentId, MemberId, ProjectId, VersionId};
use yw_domain::item::SendingKey;
use yw_domain::statement::{
    AddressText, InForce, KeptCheck, KnownAddress, ParagraphDigest, StatementCheck,
};

use super::store::StoreResult;
use crate::records::{CheckFilter, CheckSending};

/// The checks of statements, and the addresses known to be some.
#[async_trait]
pub trait StatementRows: Send {
    /// Stores a new check, which is not in force.
    async fn insert_check(&mut self, project: ProjectId, check: &StatementCheck)
    -> StoreResult<()>;
    /// Puts a check in force. One that is in force already stays as it is.
    async fn put_in_force(
        &mut self,
        project: ProjectId,
        check: CheckId,
        since: &InForce,
    ) -> StoreResult<()>;
    /// The check of this id.
    async fn check(&mut self, project: ProjectId, id: CheckId) -> StoreResult<Option<KeptCheck>>;
    /// At most `most` checks, the latest first: those before `before`, or from the latest on.
    async fn checks(
        &mut self,
        project: ProjectId,
        filter: CheckFilter<'_>,
        before: Option<CheckId>,
        most: u32,
    ) -> StoreResult<Vec<KeptCheck>>;
    /// At most `most` checks that are not in force, in the order of their ids, those after `after`.
    async fn checks_waiting(
        &mut self,
        project: ProjectId,
        after: Option<CheckId>,
        most: u32,
    ) -> StoreResult<Vec<StatementCheck>>;
    /// Stores that a request made a check; [`StoreError::Duplicate`](super::StoreError::Duplicate) when its
    /// member sent something under the key before.
    async fn insert_check_sending(
        &mut self,
        project: ProjectId,
        sending: &CheckSending,
    ) -> StoreResult<()>;
    /// The check that this member made under a key.
    async fn check_sending(
        &mut self,
        project: ProjectId,
        by: MemberId,
        key: &SendingKey,
    ) -> StoreResult<Option<CheckSending>>;
    /// Keeps that these addresses led somewhere. One that is kept already stays as it is.
    async fn keep_known_addresses(
        &mut self,
        project: ProjectId,
        addresses: &[KnownAddress],
    ) -> StoreResult<()>;
    /// The addresses of a document that led somewhere once, in the order of their repositories and texts.
    async fn known_addresses(
        &mut self,
        project: ProjectId,
        document: DocumentId,
    ) -> StoreResult<Vec<KnownAddress>>;
    /// Erases the known addresses of a document but those that are written in one of these ways.
    async fn drop_known_addresses(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        except: &BTreeSet<AddressText>,
    ) -> StoreResult<()>;
    /// Erases the checks that were made in these versions of a document, but those of these paragraphs.
    async fn erase_checks(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        versions: &BTreeSet<VersionId>,
        except: &BTreeSet<ParagraphDigest>,
    ) -> StoreResult<()>;
}
