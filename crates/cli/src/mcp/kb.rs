//! The documents of the project as tools: what an agent reads at once is bounded, and every answer with words
//! of a document says that they are data.

use serde::Serialize;
use time::OffsetDateTime;

use yw_client::api::{
    Conflicts, DocumentChange, DocumentFacts, DocumentHistory, DocumentInVersion, DocumentName,
    DocumentRestored, DocumentsQuery, FoundNotes, ListedConflict, NoteParagraph, NoteParagraphs,
    NotesSearch, OrNewer, RelatedDocuments, WrittenBy,
};
use yw_domain::document::{DocumentKind, DocumentPath, Editions};
use yw_domain::ids::{ConflictId, DocumentId, VersionId};
use yw_domain::item::FileSize;

use crate::commands::kb::base::{Base, Quoting};
use crate::commands::kb::finding::one_question;
use crate::failure::Failure;
use crate::mcp::inputs::invalid;
use crate::mcp::inputs::kb::{
    DocumentInput, KbConflictsInput, KbEditInput, KbGetInput, KbHistoryInput, KbListInput,
    KbMoveInput, KbPutInput, KbRelatedInput, KbRemoveInput, KbRestoreInput, KbSearchInput,
    KbSettleInput, path,
};

/// How many bytes of documents one answer has.
const MOST_TEXT: usize = 100 * 1024;

/// How many documents one answer lists.
const MOST_LISTED: u32 = 100;

/// A document of a list.
#[derive(Serialize)]
pub struct ListedDocument {
    id: DocumentId,
    path: DocumentPath,
    version: VersionId,
    by: Vec<WrittenBy>,
    #[serde(with = "time::serde::rfc3339")]
    at: OffsetDateTime,
}

impl ListedDocument {
    fn of(listed: DocumentInVersion) -> Self {
        let DocumentInVersion { document, shown } = listed;
        Self {
            id: document.id,
            path: document.path,
            version: document.version,
            by: shown.authors,
            at: shown.at,
        }
    }
}

/// A part of the list of documents.
#[derive(Serialize)]
pub struct Listed {
    documents: Vec<ListedDocument>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<DocumentId>,
}

/// What `yw_kb_get` answers.
#[derive(Serialize)]
#[serde(untagged)]
pub enum Read {
    /// A document and its text; a file has none here.
    Document {
        /// What is known of it.
        #[serde(flatten)]
        facts: Box<DocumentFacts>,
        /// The text.
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// The paragraphs of a note.
    Paragraphs(NoteParagraphs),
}

impl Base {
    pub(super) async fn tool_list(&self, input: KbListInput) -> Result<Listed, Failure> {
        let folder = input.folder.as_deref();
        let query = DocumentsQuery {
            folder: folder.map(|folder| path("folder", folder)).transpose()?,
            removed: input.removed,
            after: input.after.map(DocumentId),
            limit: Some(MOST_LISTED),
        };
        let found = self.list(&query).await?;
        let documents = found.documents.into_iter().map(ListedDocument::of);
        Ok(Listed {
            documents: documents.collect(),
            next: found.next,
        })
    }

    pub(super) async fn tool_search(
        &self,
        input: KbSearchInput,
    ) -> Result<Quoting<FoundNotes>, Failure> {
        let folder = input.folder.as_deref();
        let search = NotesSearch {
            q: one_question(&input.questions),
            role: input.role.map(Into::into),
            folder: folder.map(|folder| path("folder", folder)).transpose()?,
            limit: input.limit,
        };
        self.search(&search).await.map(Quoting::of)
    }

    pub(super) async fn tool_related(
        &self,
        input: KbRelatedInput,
    ) -> Result<Quoting<RelatedDocuments>, Failure> {
        let document = input.document.name()?;
        self.related(&document).await.map(Quoting::of)
    }

    pub(super) async fn tool_get(&self, input: KbGetInput) -> Result<Quoting<Read>, Failure> {
        let document = input.document.name()?;
        if input.paragraphs {
            let mut found = self.paragraphs(&document, input.skip).await?;
            found.left_out += cut(&mut found.paragraphs, paragraph_length);
            if let Some(first) = found.paragraphs.first()
                && paragraph_length(first) > MOST_TEXT
            {
                let message = format!(
                    "The next paragraph, {}, is too long for one answer. skip: {} goes on after it; yw kb get --to writes the whole note to a file.",
                    first.fingerprint,
                    input.skip.saturating_add(1)
                );
                return Err(Failure::refused("text_too_long", message));
            }
            return Ok(Quoting::of(Read::Paragraphs(found)));
        }
        let facts = self.facts(&document, input.version.map(VersionId)).await?;
        let shown = &facts.at.shown;
        let text = match shown.path.kind() {
            DocumentKind::File => None,
            DocumentKind::Note
                if usize::try_from(shown.size).is_ok_and(|size| size > MOST_TEXT) =>
            {
                let message = format!(
                    "'{}' holds {}, too much for one answer. Read its latest version in parts with paragraphs: true, and with skip for the next ones; yw kb get --to writes any version to a file.",
                    shown.path,
                    FileSize(shown.size)
                );
                return Err(Failure::refused("text_too_long", message));
            }
            DocumentKind::Note => {
                let content = self.content(&facts).await?;
                Some(String::from_utf8_lossy(&content).into_owned())
            }
        };
        let facts = Box::new(facts);
        Ok(Quoting::of(Read::Document { facts, text }))
    }

    pub(super) async fn tool_put(
        &self,
        input: KbPutInput,
    ) -> Result<Quoting<DocumentChange>, Failure> {
        let document = input.document.name()?;
        let is_note = match &document {
            DocumentName::Path(path) => path.kind() == DocumentKind::Note,
            DocumentName::Id(_) => {
                let facts = self.facts(&document, None).await?;
                facts.at.document.path.kind() == DocumentKind::Note
            }
        };
        if !is_note {
            let rule = "name a note, whose path ends with .md; yw kb put writes a file";
            return Err(invalid("document", rule));
        }
        let from = input.from.map(VersionId);
        let text = input.text.into_bytes();
        let put = self.put(document, from, input.accept_loss, text);
        put.await.map(told)
    }

    pub(super) async fn tool_edit(
        &self,
        input: KbEditInput,
    ) -> Result<Quoting<DocumentChange>, Failure> {
        let edits = input.edits.into_iter().map(Into::into).collect();
        let edit = self.edit(input.document.name()?, edits);
        edit.await.map(told)
    }

    pub(super) async fn tool_history(
        &self,
        input: KbHistoryInput,
    ) -> Result<DocumentHistory, Failure> {
        let before = input.before.map(VersionId);
        let limit = input.limit.unwrap_or(20);
        self.history(&input.document.name()?, before, limit).await
    }

    pub(super) async fn tool_move(&self, input: KbMoveInput) -> Result<DocumentChange, Failure> {
        let to = path("to", &input.to)?;
        let from = VersionId(input.from);
        self.move_to(input.document.name()?, to, from).await
    }

    pub(super) async fn tool_remove(
        &self,
        input: KbRemoveInput,
    ) -> Result<DocumentChange, Failure> {
        let from = VersionId(input.from);
        self.remove(input.document.name()?, from).await
    }

    pub(super) async fn tool_restore(
        &self,
        input: KbRestoreInput,
    ) -> Result<DocumentRestored, Failure> {
        let to = input.to.as_deref().map(|to| path("to", to)).transpose()?;
        let (from, version) = (VersionId(input.from), input.version.map(VersionId));
        self.restore(input.document.name()?, from, version, to)
            .await
    }

    pub(super) async fn tool_conflicts(
        &self,
        input: KbConflictsInput,
    ) -> Result<Quoting<Conflicts>, Failure> {
        let document = input.document.as_ref().map(DocumentInput::name);
        let document = document.transpose()?;
        let after = input.after.map(ConflictId);
        let found = self.conflicts(document.as_ref(), input.settled, after);
        let mut found = found.await?;
        if cut(&mut found.conflicts, conflict_length) > 0 {
            found.next = found.conflicts.last().map(|last| last.conflict.id);
        }
        if let Some(first) = found.conflicts.first_mut()
            && conflict_length(first) > MOST_TEXT
        {
            first.conflict.editions = None;
        }
        Ok(Quoting::of(found))
    }

    pub(super) async fn tool_settle(
        &self,
        input: KbSettleInput,
    ) -> Result<DocumentChange, Failure> {
        self.settle(ConflictId(input.conflict), input.end.into())
            .await
    }
}

/// What a change did. The editions of its conflicts are left out, as they can be long: the tool that lists the
/// conflicts shows them.
fn told(mut change: DocumentChange) -> Quoting<DocumentChange> {
    for conflict in &mut change.conflicts {
        conflict.editions = None;
    }
    Quoting::of(change)
}

/// Takes the rows off the end for which there is no room, all but the first one, and says how many.
fn cut<T>(rows: &mut Vec<T>, length: impl Fn(&T) -> usize) -> usize {
    let mut bytes = 0;
    let fits = rows.iter().take_while(|row| {
        bytes += length(row);
        bytes <= MOST_TEXT
    });
    let kept = fits.count().max(1);
    let left_out = rows.len().saturating_sub(kept);
    rows.truncate(kept);
    left_out
}

fn paragraph_length(paragraph: &NoteParagraph) -> usize {
    let titles: usize = paragraph.headings.iter().map(String::len).sum();
    paragraph.text.len() + titles + paragraph.fingerprint.len()
}

fn conflict_length(listed: &ListedConflict) -> usize {
    match &listed.conflict.editions {
        Some(OrNewer::Known(Editions::Text {
            common,
            current,
            other,
            ..
        })) => common.len() + current.len() + other.len(),
        Some(OrNewer::Known(Editions::Removed { common, other })) => common.len() + other.len(),
        Some(OrNewer::Known(Editions::File { .. }) | OrNewer::Newer { .. }) | None => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_has_as_much_as_there_is_room_for_and_always_the_first_row() {
        for (rows, left) in [
            (vec![], vec![]),
            (vec![MOST_TEXT, 1], vec![MOST_TEXT]),
            (vec![MOST_TEXT + 1, 1], vec![MOST_TEXT + 1]),
            (vec![MOST_TEXT - 1, 1], vec![MOST_TEXT - 1, 1]),
        ] {
            let mut kept = rows.clone();
            assert_eq!(cut(&mut kept, |length| *length), rows.len() - left.len());
            assert_eq!(kept, left);
        }
    }
}
