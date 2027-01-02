//! Rewriting the links that say a path which their document has left.

use std::collections::BTreeSet;
use std::slice;
use std::sync::Arc;

use time::Duration;

use yw_domain::document::{Directory, Document, DocumentAuthor, FormerPath, NameKey, VersionCause};
use yw_domain::ids::{DocumentId, MemberId, ProjectId, VersionId};
use yw_notes::replaced;

use super::content::Content;
use super::desk::{Desk, NewVersion, Told};
use super::finding::latest_text;
use super::links::{Journey, LeftPath, names, relinked};
use super::meaning::Meant;
use crate::dependencies::Dependencies;
use crate::error::{AppError, DocumentRefused};
use crate::ports::{Pacer, StoreError, StoreResult};
use crate::work::Work;

/// How long the pass waits after each portion, so that whoever else writes gets their turn.
const PAUSE: Duration = Duration::milliseconds(50);

/// The most notes that are looked through at once, and about how many bytes of them.
const MOST_NOTES: u32 = 50;
const MOST_BYTES: usize = 4 * 1024 * 1024;

/// Rewrites the links to documents that were moved, in every project, a portion of the notes at a time. Between
/// two portions the pass can be cut off: another one goes on where it stopped. The service runs it.
pub struct RewriteDocumentLinks {
    desk: Desk,
    pacer: Arc<dyn Pacer>,
}

impl RewriteDocumentLinks {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            desk: Desk::new(deps),
            pacer: deps.pacer.clone(),
        }
    }

    /// Runs one pass, which ends when no link is left to be rewritten. A project in which that fails holds up
    /// no other; the next pass goes on with it.
    ///
    /// # Errors
    /// [`AppError::Store`] when the projects cannot be listed.
    pub async fn execute(&self) -> Result<(), AppError> {
        for project in self.desk.rewriting_projects().await? {
            match self.rewrite(project).await {
                Ok(()) => {}
                Err(error) if stands_still(&error) => {
                    tracing::debug!(%project, code = error.code(), "links stay as they are for now");
                }
                Err(error) => {
                    tracing::error!(%project, code = error.code(), error = ?error, "the links to documents that were moved could not be rewritten");
                }
            }
        }
        Ok(())
    }

    async fn rewrite(&self, project: ProjectId) -> Result<(), AppError> {
        loop {
            let mut work = self.desk.look_unattended(project).await?;
            let paths = work.rewriting_paths(project).await?;
            drop(work);
            if paths.is_empty() {
                return Ok(());
            }
            self.desk.look_through(project, &paths).await?;
            self.pacer.wait(PAUSE).await;
        }
    }
}

/// Whether nothing is wrong: the project takes no changes now, or has its knowledge base switched off.
fn stands_still(error: &AppError) -> bool {
    if let AppError::Document(refused) = error {
        return **refused == DocumentRefused::Off;
    }
    matches!(
        error,
        AppError::ProjectMoved { .. } | AppError::ProjectEnds { .. }
    )
}

/// A note that was looked through.
struct Seen {
    document: Document,
    /// What it is to hold, when links in it have to say something else.
    content: Option<Content>,
    /// The former paths that these links said.
    retold: BTreeSet<LeftPath>,
    /// Those that it goes on saying.
    left: BTreeSet<LeftPath>,
}

impl Seen {
    fn through(document: Document, text: &str, directory: &Directory) -> Self {
        let path = &document.path;
        let relinked = relinked(text, Journey::over(directory, path, path));
        let is_new = !relinked.changes.is_empty();
        Self {
            content: is_new.then(|| Content::relinked(replaced(text, &relinked.changes))),
            retold: relinked.retold,
            left: relinked.left,
            document,
        }
    }
}

impl Desk {
    /// Looks through the next notes for links that say these former paths of documents, and rewrites them.
    /// Answers the paths with how far that has come; `None` when no note is left for any of them.
    pub(super) async fn look_through(
        &self,
        project: ProjectId,
        paths: &[FormerPath],
    ) -> Result<Option<Vec<FormerPath>>, AppError> {
        let Some(least) = paths.iter().map(|path| path.through).min() else {
            return Ok(None);
        };
        let mut work = self.look_unattended(project).await?;
        let portion = portion(&mut work, least).await?;
        drop(work);
        let Some(last) = portion.last().map(|(document, _)| document.head) else {
            return self.close(project, paths, least).await;
        };
        let (mut meant, mut seen) = self.see(project, portion).await?;
        if self.gather_changed(project, &seen).await? {
            let portion = self.again(project, &seen).await?;
            (meant, seen) = self.see(project, portion).await?;
        }
        self.rewrite(project, paths, last, &meant, seen)
            .await
            .map(Some)
    }

    /// Makes versions of what was written live into those notes that are to hold something else, and answers
    /// whether there was any. Without that, a new name could come into a place that somebody has just deleted.
    async fn gather_changed(&self, project: ProjectId, seen: &[Seen]) -> Result<bool, AppError> {
        let mut is_any = false;
        for note in seen.iter().filter(|note| note.content.is_some()) {
            let id = note.document.id;
            let mut work = self.look_unattended(project).await?;
            let is_written = work.last_live_edit(project, id).await?.is_some();
            drop(work);
            if is_written {
                match self.gather(project, id).await {
                    Ok(()) => is_any = true,
                    // Nobody gets that back, and the links of the other notes do not wait for it.
                    Err(AppError::Store(StoreError::Corrupt { what })) => {
                        tracing::error!(%project, document = %id, what, "what was written live could not be made a version");
                    }
                    Err(error) => return Err(error),
                }
            }
        }
        Ok(is_any)
    }

    /// The same notes as they are now.
    async fn again(
        &self,
        project: ProjectId,
        seen: &[Seen],
    ) -> Result<Vec<(Document, String)>, AppError> {
        let mut work = self.look_unattended(project).await?;
        let mut notes = Vec::with_capacity(seen.len());
        for note in seen {
            let document = work.document(project, note.document.id).await?;
            if let Some(document) = document.filter(|document| document.removed_at.is_none()) {
                let text = latest_text(&mut work, &document).await?;
                notes.push((document, text));
            }
        }
        Ok(notes)
    }

    /// Looks for links in these notes that have to say something else.
    async fn see(
        &self,
        project: ProjectId,
        portion: Vec<(Document, String)>,
    ) -> Result<(Meant, Vec<Seen>), AppError> {
        let read = self.aside(move || {
            let said = portion.iter();
            let said =
                said.flat_map(|(document, text)| names(text, slice::from_ref(&document.path)));
            let said: BTreeSet<NameKey> = said.collect();
            (portion, said)
        });
        let (portion, said) = read.await?;
        let mut work = self.look_unattended(project).await?;
        let meant = Meant::read(&mut work, said).await?;
        drop(work);
        let directory = meant.directory();
        let seen = self.aside(move || {
            let notes = portion.into_iter();
            let seen = notes.map(|(document, text)| Seen::through(document, &text, &directory));
            seen.collect::<Vec<Seen>>()
        });
        Ok((meant, seen.await?))
    }

    /// Stores what the notes up to the version `last` are to hold, and answers `paths` with how far they were
    /// looked through. A note that was changed meanwhile has a later version, so it is looked at again.
    async fn rewrite(
        &self,
        project: ProjectId,
        paths: &[FormerPath],
        last: VersionId,
        meant: &Meant,
        seen: Vec<Seen>,
    ) -> Result<Vec<FormerPath>, AppError> {
        let mut work = self.begin_unattended(project).await?;
        if !meant.still_holds(&mut work).await? {
            return Ok(paths.to_vec());
        }
        let now = self.now();
        let mut written = Vec::new();
        for note in seen {
            let mut document = note.document;
            if work.document(project, document.id).await?.as_ref() != Some(&document) {
                continue;
            }
            work.delete_links_left(project, document.id).await?;
            for (leads_to, path) in &note.left {
                work.put_link_left(project, document.id, *leads_to, path)
                    .await?;
            }
            let Some(content) = note.content else {
                continue;
            };
            let authors = movers(&mut work, meant.former(), &note.retold).await?;
            let of: BTreeSet<DocumentId> = note.retold.iter().map(|(moved, _)| *moved).collect();
            let cause = VersionCause::LinksRewritten { of };
            let version = NewVersion {
                path: document.path.clone(),
                authors: authors.clone(),
                run: None,
                cause: cause.clone(),
                content,
            };
            self.follow(&mut work, &mut document, version, now).await?;
            let told = Told {
                was: None,
                cause: Some(cause),
                authors,
                run: None,
                opened: Vec::new(),
                settled: Vec::new(),
            };
            self.tell(&mut work, &document, told, now).await?;
            written.push(document.id);
        }
        let raised = paths.iter().map(|path| FormerPath {
            through: path.through.max(last),
            ..path.clone()
        });
        let raised = put_unless_changed(&mut work, paths, raised.collect()).await?;
        self.finish_all(work, written).await?;
        Ok(raised)
    }

    /// Notes that no note is left to be looked through for these paths; answers them all the same when one was
    /// changed meanwhile.
    async fn close(
        &self,
        project: ProjectId,
        paths: &[FormerPath],
        least: VersionId,
    ) -> Result<Option<Vec<FormerPath>>, AppError> {
        if !paths.iter().any(|path| path.is_rewriting) {
            return Ok(None);
        }
        let mut work = self.begin_unattended(project).await?;
        if work.note_count_after(project, least).await? > 0 {
            return Ok(Some(paths.to_vec()));
        }
        let closed = paths.iter().map(|path| FormerPath {
            is_rewriting: false,
            ..path.clone()
        });
        put_unless_changed(&mut work, paths, closed.collect()).await?;
        work.commit_quietly().await?;
        Ok(None)
    }
}

/// The notes whose latest version came after `version`, with what they say: at least one, when there is one.
async fn portion(work: &mut Work, version: VersionId) -> Result<Vec<(Document, String)>, AppError> {
    let project = work.project_id();
    let mut portion = Vec::new();
    let mut bytes = 0;
    for document in work.notes_after(project, version, MOST_NOTES).await? {
        let text = latest_text(work, &document).await?;
        bytes += text.len();
        portion.push((document, text));
        if bytes >= MOST_BYTES {
            break;
        }
    }
    Ok(portion)
}

/// Who moved the documents away from these paths, without those who are not in the project any more.
async fn movers(
    work: &mut Work,
    former: &[FormerPath],
    paths: &BTreeSet<LeftPath>,
) -> StoreResult<Vec<DocumentAuthor>> {
    let project = work.project_id();
    let moved = former.iter().filter(|former| {
        paths
            .iter()
            .any(|(document, path)| former.document == *document && former.path == *path)
    });
    let members: BTreeSet<MemberId> = moved.map(|former| former.moved_by).collect();
    let mut authors = Vec::with_capacity(members.len());
    for id in members {
        let member = work.member(project, id).await?;
        if member.is_some_and(|member| member.is_present()) {
            authors.push(DocumentAuthor::Member(id));
        }
    }
    Ok(authors)
}

/// Stores what each of `paths` has become in `new`, and answers that. One that somebody else changed since it was
/// read, or that is gone, stays as it is.
async fn put_unless_changed(
    work: &mut Work,
    paths: &[FormerPath],
    new: Vec<FormerPath>,
) -> StoreResult<Vec<FormerPath>> {
    let project = work.project_id();
    let names: BTreeSet<NameKey> = paths.iter().map(|path| path.path.name_key()).collect();
    let stored = work.documents_named(project, &names).await?.former;
    let mut put = Vec::with_capacity(new.len());
    for (path, new) in paths.iter().zip(new) {
        if !stored.contains(path) {
            continue;
        }
        if new != *path {
            work.put_former_path(project, &new).await?;
        }
        put.push(new);
    }
    Ok(put)
}

#[cfg(test)]
mod tests;
