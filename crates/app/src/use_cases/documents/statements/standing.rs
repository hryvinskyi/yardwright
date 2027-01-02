//! What yw keeps by itself of what the default branches say: which checks came into force, and which words of the
//! documents are addresses.

use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::document::DocumentKind;
use yw_domain::ids::{DocumentId, ProjectId};
use yw_domain::statement::{CheckedAddress, InForce, KnownAddress, takes_force};

use super::StillThere;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{CodeProofs, CodeToday};
use crate::use_cases::documents::desk::Desk;
use crate::use_cases::documents::finding::latest_text;

/// How many checks are looked at, and how many addresses are stored, in one transaction.
const CHECKS_AT_ONCE: u32 = 50;
const ADDRESSES_AT_ONCE: usize = 500;

/// Since when checks of these addresses are in force, by what the default branches say; `None` while they are not.
pub(super) fn force_of(
    addresses: &[CheckedAddress],
    today: &CodeToday,
    now: OffsetDateTime,
) -> Option<InForce> {
    let is_of_their_commits = addresses
        .iter()
        .all(|address| today.commits.get(&address.repo) == Some(&address.commit));
    let verdicts: Vec<_> = addresses
        .iter()
        .zip(&today.addresses)
        .map(|(address, now)| address.proof.against(now))
        .collect();
    let holds = verdicts.len() == addresses.len() && takes_force(&verdicts);
    (is_of_their_commits || holds).then(|| {
        let commits = today.commits.iter();
        let of_them = commits.filter(|(repo, _)| addresses.iter().any(|one| one.repo == **repo));
        InForce {
            commits: of_them
                .map(|(repo, sha)| (repo.clone(), sha.clone()))
                .collect(),
            at: now,
        }
    })
}

/// Puts the checks in force whose code has come into the default branches. Once in force, a check stays so.
pub struct PutChecksInForce {
    desk: Desk,
    proofs: Arc<dyn CodeProofs>,
}

impl PutChecksInForce {
    /// Builds the use case.
    pub fn new(deps: &Dependencies, proofs: Arc<dyn CodeProofs>) -> Self {
        let desk = Desk::new(deps);
        Self { desk, proofs }
    }

    /// Looks through every check of the project that waits, and answers how many came into force. Between two
    /// portions it can be cut off.
    ///
    /// # Errors
    /// [`AppError::Document`] without a knowledge base; [`AppError::ProjectMoved`] or [`AppError::ProjectEnds`]
    /// when the project takes no changes any more; [`AppError::Store`] when the store or the code graphs fail.
    pub async fn execute(&self, project: ProjectId) -> Result<usize, AppError> {
        let (mut after, mut count) = (None, 0);
        loop {
            let mut work = self.desk.look_unattended(project).await?;
            let waiting = work.checks_waiting(project, after, CHECKS_AT_ONCE).await?;
            drop(work);
            let Some(last) = waiting.last() else {
                return Ok(count);
            };
            after = Some(last.id);
            let mut came = Vec::new();
            for check in &waiting {
                let today = self.proofs.today(project, &check.addresses).await?;
                let force = force_of(&check.addresses, &today, self.desk.now());
                came.extend(force.map(|since| (check.id, since)));
            }
            if came.is_empty() {
                continue;
            }
            let mut work = self.desk.begin_unattended(project).await?;
            for (id, since) in &came {
                // An admin can have erased it meanwhile.
                if work.check(project, *id).await?.is_some() {
                    work.put_in_force(project, *id, since).await?;
                    count += 1;
                }
            }
            work.commit_quietly().await?;
        }
    }
}

/// Keeps which words of a document led somewhere in the code, as long as they are written in it.
pub struct KeepKnownAddresses {
    desk: Desk,
}

impl KeepKnownAddresses {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        let desk = Desk::new(deps);
        Self { desk }
    }

    /// Keeps what was `found` in the document, and forgets what is not written in it any more. What is kept
    /// already stays as it is, so the same again changes nothing.
    ///
    /// # Errors
    /// As [`PutChecksInForce::execute`].
    pub async fn execute(
        &self,
        project: ProjectId,
        document: DocumentId,
        found: Vec<KnownAddress>,
    ) -> Result<(), AppError> {
        let mut portions = found.chunks(ADDRESSES_AT_ONCE);
        let mut portion = portions.next().unwrap_or_default();
        loop {
            self.keep(project, document, portion).await?;
            let Some(next) = portions.next() else {
                return Ok(());
            };
            portion = next;
        }
    }

    async fn keep(
        &self,
        project: ProjectId,
        document: DocumentId,
        found: &[KnownAddress],
    ) -> Result<(), AppError> {
        let mut work = self.desk.begin_unattended(project).await?;
        let Some(document) = work.document(project, document).await? else {
            return Ok(());
        };
        match document.path.kind() {
            DocumentKind::Note => {}
            DocumentKind::File => return Ok(()),
        }
        let text = latest_text(&mut work, &document).await?;
        let there = self.desk.aside(move || StillThere::in_text(&text));
        let there = there.await??.addresses;
        let mut found = found.to_vec();
        found.retain(|one| one.document == document.id && there.contains(&one.written));
        let known = work.known_addresses(project, document.id).await?;
        found.retain(|new| {
            let mut known = known.iter();
            !known.any(|known| (&known.repo, &known.written) == (&new.repo, &new.written))
        });
        if found.is_empty() && known.iter().all(|known| there.contains(&known.written)) {
            return Ok(());
        }
        let drop = work.drop_known_addresses(project, document.id, &there);
        drop.await?;
        work.keep_known_addresses(project, &found).await?;
        work.commit_quietly().await
    }
}

#[cfg(test)]
#[path = "standing_tests.rs"]
mod tests;
