//! Who checked what a document says, and when.

use std::collections::BTreeSet;

use yw_domain::document::Document;
use yw_domain::handle::Handle;
use yw_domain::ids::CheckId;
use yw_domain::repo::RepoId;
use yw_domain::statement::{CheckLevel, CheckedAddress, KeptCheck};
use yw_notes::Fingerprint;

use super::digest_of;
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::named::Names;
use crate::records::{CheckFilter, DocumentAt};
use crate::use_cases::documents::desk::{Desk, Hand};
use crate::use_cases::documents::finding::ever_found;
use crate::use_cases::documents::reading::{Portion, more, portion};

/// Lists the checks of what documents say.
pub struct ListStatementChecks {
    desk: Desk,
}

/// Some checks of a document, the latest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementChecks {
    /// The document as it is now.
    pub document: Document,
    /// The checks.
    pub checks: Portion<ShownCheck, CheckId>,
}

/// A check as the one who asks may see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownCheck {
    /// Who checked it.
    pub by: Handle,
    /// The check, with none of its addresses, and with no commit of a repository that is closed to whoever asks.
    pub kept: KeptCheck,
    /// Its addresses.
    pub addresses: Vec<ShownAddress>,
}

/// An address of a check as the one who asks may see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShownAddress {
    /// All of it.
    Open(Box<CheckedAddress>),
    /// It is in a repository that is closed to them.
    Closed {
        /// How closely it was looked at.
        level: CheckLevel,
    },
}

impl ListStatementChecks {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        let desk = Desk::new(deps);
        Self { desk }
    }

    /// The checks of a document, of one `paragraph` of it or of all that it ever said: at most `most` of them,
    /// those before `before`.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a document that does not exist;
    /// [`AppError::Document`] without a knowledge base; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        at: &DocumentAt,
        paragraph: Option<Fingerprint>,
        before: Option<CheckId>,
        most: u32,
    ) -> Result<StatementChecks, AppError> {
        let mut work = self.desk.look_to_read(Hand { actor, run: None }).await?;
        let project = work.project_id();
        let document = ever_found(&mut work, at).await?;
        let paragraphs = paragraph.map(digest_of).transpose()?;
        let paragraphs = paragraphs.map(|one| BTreeSet::from([one]));
        let filter = CheckFilter {
            document: Some(document.id),
            paragraphs: paragraphs.as_ref(),
        };
        let checks = work.checks(project, filter, before, more(most)).await?;
        let readable = self.desk.readable_repos(&mut work, actor).await?;
        let names = Names::load(&mut work).await?;
        let checks = checks.into_iter().map(|kept| {
            let by = names.handle(kept.check.by)?;
            Ok(shown(by, kept, &readable))
        });
        let checks = checks.collect::<Result<Vec<_>, AppError>>()?;
        Ok(StatementChecks {
            document,
            checks: portion(checks, most, |one| one.kept.check.id),
        })
    }
}

fn shown(by: Handle, mut kept: KeptCheck, readable: &BTreeSet<RepoId>) -> ShownCheck {
    let addresses = std::mem::take(&mut kept.check.addresses);
    let addresses = addresses.into_iter().map(|address| {
        if readable.contains(&address.repo) {
            ShownAddress::Open(Box::new(address))
        } else {
            let level = address.proof.level;
            ShownAddress::Closed { level }
        }
    });
    let addresses = addresses.collect();
    if let Some(since) = &mut kept.in_force {
        since.commits.retain(|repo, _| readable.contains(repo));
    }
    ShownCheck {
        by,
        kept,
        addresses,
    }
}

#[cfg(test)]
#[path = "listing_tests.rs"]
mod tests;
