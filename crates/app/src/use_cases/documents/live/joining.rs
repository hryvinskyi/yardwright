//! How somebody who had a document open before goes on with it.

use std::collections::BTreeSet;
use std::sync::Arc;

use time::Duration;

use yw_domain::document::ContentDigest;
use yw_domain::ids::{DocumentId, ProjectId, VersionId};

use super::LiveDocument;
use super::catching_up::NOBODY;
use crate::error::AppError;
use crate::ports::{JointLook, StoreResult};
use crate::use_cases::documents::content::digest_of;
use crate::use_cases::documents::desk::Desk;
use crate::work::Work;

/// How long somebody may be away whose words are put among those of others letter by letter.
const LONGEST_AWAY: Duration = Duration::minutes(10);

/// How many of the versions that they name are looked at, the newest ones.
const MOST_VERSIONS: usize = 16;

/// What a program has of a document that it had open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    /// The lineage of its joint text.
    pub lineage: u64,
    /// The last number under which yw itself wrote into the text, of those that it was told; 0 when it wrote
    /// nothing.
    pub writer: u64,
    /// How far it knew the text when nothing of its own was without an answer, in the words of its library.
    pub known: Vec<u8>,
    /// What the text said then.
    pub confirmed: Confirmed,
    /// Versions of the document that it was told of.
    pub versions: BTreeSet<VersionId>,
    /// Whether it has something that it never got an answer to.
    pub has_unsent: bool,
    /// How long it was away.
    pub away: Duration,
}

/// A text of which yw said that it is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirmed {
    /// Its digest.
    pub digest: ContentDigest,
    /// The version that says it; `None` when it stood between two versions.
    pub version: Option<VersionId>,
}

/// How a program goes on with a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Joined {
    /// Each gives the other what it is missing.
    Opened,
    /// It takes the text that is here in place of its own, and loses nothing with that.
    Fresh,
    /// It sends its text as a request, to be put onto this one paragraph by paragraph.
    Rejoin(RejoinBase),
}

/// What the text of a program that rejoins was made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RejoinBase {
    /// The last text of which yw said that it is stored.
    Confirmed,
    /// The text of this version.
    Version(VersionId),
    /// Nothing that is known here.
    Unknown,
}

/// What is known here of what a program has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Found {
    /// Whether its joint text is this one.
    is_same_text: bool,
    /// Whether what yw wrote into its text last is in this one.
    has_writer: bool,
    /// Whether all of what it knew of the text is in this one.
    has_all: bool,
    /// Whether the document says, or a version of it said, what was confirmed.
    has_confirmed: bool,
    /// Whether the document says something else than that.
    is_changed: bool,
    /// The latest version that both know and whose text is there.
    common: Option<VersionId>,
}

fn decided(has_unsent: bool, away: Duration, found: Found) -> Joined {
    // What yw wrote is missing when the database is an older one: it wrote the same once more since, and both
    // would stand in the text.
    let may_mix = found.is_same_text && found.has_writer;
    let is_late = has_unsent && away > LONGEST_AWAY && found.is_changed;
    if may_mix && !is_late {
        return Joined::Opened;
    }
    if !has_unsent && found.has_confirmed {
        return Joined::Fresh;
    }
    // Made of what this database has lost, the text would say that nothing was changed.
    let is_kept = found.has_confirmed || (found.is_same_text && found.has_all);
    if is_kept {
        return Joined::Rejoin(RejoinBase::Confirmed);
    }
    let common = found.common.map(RejoinBase::Version);
    Joined::Rejoin(common.unwrap_or(RejoinBase::Unknown))
}

impl Desk {
    /// How a program that has this much goes on with the document.
    ///
    /// # Errors
    /// As [`Desk::look_unattended`].
    pub(super) async fn joined(
        &self,
        project: ProjectId,
        live: &LiveDocument,
        held: Held,
    ) -> Result<Joined, AppError> {
        let joint = Arc::clone(&self.joint_texts);
        let (state, edits) = (live.state.state.clone(), live.edits.clone());
        let (known, writer) = (held.known, held.writer);
        let look = self.aside(move || {
            let edits: Vec<&[u8]> = edits.iter().map(|edit| edit.change.as_slice()).collect();
            joint.look(&state, &edits, &known, writer)
        });
        let JointLook {
            text,
            has_writer,
            has_all,
        } = look.await??;
        let is_changed = digest_of(text.as_bytes()) != held.confirmed.digest;
        let id = live.document.id;
        let mut work = self.look_unattended(project).await?;
        let found = Found {
            is_same_text: live.state.mark.lineage == held.lineage,
            has_writer: has_writer || held.writer == NOBODY,
            has_all,
            has_confirmed: !is_changed || has_confirmed(&mut work, id, &held.confirmed).await?,
            is_changed,
            common: common(&mut work, id, &held.versions).await?,
        };
        Ok(decided(held.has_unsent, held.away, found))
    }
}

/// Whether a version of the document says or said this. Of one that was erased, its id tells it.
async fn has_confirmed(
    work: &mut Work,
    document: DocumentId,
    confirmed: &Confirmed,
) -> StoreResult<bool> {
    let project = work.project_id();
    if work.has_held(project, document, &confirmed.digest).await? {
        return Ok(true);
    }
    let Some(id) = confirmed.version else {
        return Ok(false);
    };
    let version = work.version(project, id).await?;
    Ok(version.is_some_and(|version| version.document == document && version.content.is_none()))
}

async fn common(
    work: &mut Work,
    document: DocumentId,
    told: &BTreeSet<VersionId>,
) -> StoreResult<Option<VersionId>> {
    let project = work.project_id();
    for id in told.iter().rev().take(MOST_VERSIONS) {
        let version = work.version(project, *id).await?;
        if version.is_some_and(|version| version.document == document && version.content.is_some())
        {
            return Ok(Some(*id));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
