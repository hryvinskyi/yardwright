//! The checks of statements in the in-memory store, and the addresses known to be some.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;

use yw_domain::ids::{CheckId, DocumentId, MemberId, ProjectId, VersionId};
use yw_domain::item::SendingKey;
use yw_domain::repo::RepoId;
use yw_domain::statement::{
    AddressText, InForce, KeptCheck, KnownAddress, ParagraphDigest, StatementCheck,
};

use super::MemoryTx;
use super::documents::{insert_new, most_of, unknown};
use crate::ports::{StatementRows, StoreResult};
use crate::records::{CheckFilter, CheckSending};

/// They, by the project first.
#[derive(Debug, Clone, Default)]
pub(super) struct StatementsState {
    checks: BTreeMap<(ProjectId, CheckId), KeptCheck>,
    sendings: BTreeMap<(ProjectId, MemberId, SendingKey), CheckSending>,
    addresses: BTreeMap<(ProjectId, DocumentId, RepoId, AddressText), KnownAddress>,
}

impl StatementsState {
    /// The first kind of record that refers to something that is not there.
    pub(super) fn dangling(
        &self,
        has_document: impl Fn(ProjectId, DocumentId) -> bool,
        has_version: impl Fn(ProjectId, VersionId) -> bool,
        has_member: impl Fn(ProjectId, MemberId) -> bool,
    ) -> Option<&'static str> {
        let checks_hold = self.checks.iter().all(|((of, _), kept)| {
            has_document(*of, kept.check.document)
                && has_version(*of, kept.check.version)
                && has_member(*of, kept.check.by)
        });
        let sendings_hold = self.sendings.iter().all(|((of, by, _), sending)| {
            has_member(*of, *by) && self.checks.contains_key(&(*of, sending.check))
        });
        let mut addresses = self.addresses.keys();
        if !checks_hold {
            Some("a check of a statement")
        } else if !sendings_hold {
            Some("a request that made a check")
        } else if !addresses.all(|(of, document, ..)| has_document(*of, *document)) {
            Some("an address known to be one")
        } else {
            None
        }
    }
}

#[async_trait]
impl StatementRows for MemoryTx {
    async fn insert_check(
        &mut self,
        project: ProjectId,
        check: &StatementCheck,
    ) -> StoreResult<()> {
        let kept = KeptCheck {
            check: check.clone(),
            in_force: None,
        };
        let checks = &mut self.work.statements.checks;
        insert_new(checks, (project, check.id), kept)
    }

    async fn put_in_force(
        &mut self,
        project: ProjectId,
        check: CheckId,
        since: &InForce,
    ) -> StoreResult<()> {
        let kept = self.work.statements.checks.get_mut(&(project, check));
        let kept = kept.ok_or_else(|| unknown("the check to put in force"))?;
        kept.in_force.get_or_insert_with(|| since.clone());
        Ok(())
    }

    async fn check(&mut self, project: ProjectId, id: CheckId) -> StoreResult<Option<KeptCheck>> {
        Ok(self.work.statements.checks.get(&(project, id)).cloned())
    }

    async fn checks(
        &mut self,
        project: ProjectId,
        filter: CheckFilter<'_>,
        before: Option<CheckId>,
        most: u32,
    ) -> StoreResult<Vec<KeptCheck>> {
        let all = self.work.statements.checks.iter().rev();
        let meant = all.filter(|((of, id), kept)| {
            let check = &kept.check;
            *of == project
                && before.is_none_or(|before| *id < before)
                && filter.document.is_none_or(|of| check.document == of)
                && (filter.paragraphs).is_none_or(|some| some.contains(&check.paragraph))
        });
        Ok(most_of(meant.map(|(_, kept)| kept.clone()), most))
    }

    async fn checks_waiting(
        &mut self,
        project: ProjectId,
        after: Option<CheckId>,
        most: u32,
    ) -> StoreResult<Vec<StatementCheck>> {
        let all = self.work.statements.checks.iter();
        let waiting = all.filter(|((of, id), kept)| {
            *of == project && kept.in_force.is_none() && after.is_none_or(|after| *id > after)
        });
        Ok(most_of(waiting.map(|(_, kept)| kept.check.clone()), most))
    }

    async fn insert_check_sending(
        &mut self,
        project: ProjectId,
        sending: &CheckSending,
    ) -> StoreResult<()> {
        let key = (project, sending.by, sending.key.clone());
        let sendings = &mut self.work.statements.sendings;
        insert_new(sendings, key, sending.clone())
    }

    async fn check_sending(
        &mut self,
        project: ProjectId,
        by: MemberId,
        key: &SendingKey,
    ) -> StoreResult<Option<CheckSending>> {
        let key = (project, by, key.clone());
        Ok(self.work.statements.sendings.get(&key).cloned())
    }

    async fn keep_known_addresses(
        &mut self,
        project: ProjectId,
        addresses: &[KnownAddress],
    ) -> StoreResult<()> {
        let kept = &mut self.work.statements.addresses;
        for address in addresses {
            let (repo, written) = (address.repo.clone(), address.written.clone());
            let key = (project, address.document, repo, written);
            kept.entry(key).or_insert_with(|| address.clone());
        }
        Ok(())
    }

    async fn known_addresses(
        &mut self,
        project: ProjectId,
        document: DocumentId,
    ) -> StoreResult<Vec<KnownAddress>> {
        let all = self.work.statements.addresses.iter();
        let of_it = all.filter(|((of, within, ..), _)| (*of, *within) == (project, document));
        Ok(of_it.map(|(_, address)| address.clone()).collect())
    }

    async fn drop_known_addresses(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        except: &BTreeSet<AddressText>,
    ) -> StoreResult<()> {
        let kept = &mut self.work.statements.addresses;
        kept.retain(|(of, within, _, written), _| {
            (*of, *within) != (project, document) || except.contains(written)
        });
        Ok(())
    }

    async fn erase_checks(
        &mut self,
        project: ProjectId,
        document: DocumentId,
        versions: &BTreeSet<VersionId>,
        except: &BTreeSet<ParagraphDigest>,
    ) -> StoreResult<()> {
        let kept = &mut self.work.statements;
        kept.checks.retain(|(of, _), kept| {
            let check = &kept.check;
            (*of, check.document) != (project, document)
                || !versions.contains(&check.version)
                || except.contains(&check.paragraph)
        });
        let checks = &kept.checks;
        kept.sendings
            .retain(|(of, ..), sending| checks.contains_key(&(*of, sending.check)));
        Ok(())
    }
}
