//! What of the notes is to be looked at by a person.

use std::collections::{BTreeMap, BTreeSet};

use yw_app::Actor;
use yw_app::use_cases::{NoteAt, OpenKnowledge};
use yw_domain::document::{Document, DocumentPath, DocumentRole, FaultyLink};
use yw_domain::ids::DocumentId;
use yw_domain::statement::{ParagraphDigest, StatementState};
use yw_note_index::{ListedFinding, Sought, Turn};

use crate::dependencies::{Dependencies, shelf_of};
use crate::error::KnowledgeError;
use crate::excerpt::excerpt;
use crate::links::LINKS;
use crate::reading::said;
use crate::sections::label;

/// What is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListStaleInput {
    /// Only what stands so.
    pub state: Option<StatementState>,
    /// Only notes with this role.
    pub role: Option<DocumentRole>,
    /// Only notes in this folder and in the folders in it.
    pub folder: Option<DocumentPath>,
    /// Only what comes after this one.
    pub after: Option<Turn>,
    /// How much is answered at most.
    pub most: u32,
}

/// Something in a note that is to be looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaleRow {
    /// The note.
    pub document: Document,
    /// The part of it; `None` for its metadata and its headings.
    pub part: Option<StalePart>,
    /// The link that is wrong.
    pub link: FaultyLink,
}

/// A paragraph of a note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StalePart {
    /// By what it is known.
    pub paragraph: ParagraphDigest,
    /// The headings above it, from the outer one.
    pub headings: Vec<String>,
    /// How it begins.
    pub excerpt: String,
}

/// What is to be looked at: what is broken first, then what is uncertain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaleNotes {
    /// What was found.
    pub rows: Vec<StaleRow>,
    /// The last one that was looked at, when there may be more behind it.
    pub next: Option<Turn>,
    /// How many notes are new or were changed, and are not in the index as they are now.
    pub notes_to_come: u64,
    /// How many of those in the index are still to be looked at.
    pub notes_to_check: u64,
}

/// Lists what of the notes is to be looked at, for the people in the project and their agents.
pub struct ListStale {
    deps: Dependencies,
}

impl ListStale {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self { deps: deps.clone() }
    }

    /// Lists it.
    ///
    /// # Errors
    /// [`KnowledgeError::App`] for an integration, in a project without a knowledge base, and when the store
    /// fails; [`KnowledgeError::Index`] when the index cannot be used.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: ListStaleInput,
    ) -> Result<StaleNotes, KnowledgeError> {
        let mut open = self.deps.reader.for_person(actor).await?;
        let shelf = shelf_of(open.project());
        let notes_to_come = self.deps.progress.unseen(&mut open).await?;
        drop(open);
        let asked = shelf.clone();
        let to_check = self
            .deps
            .read(move |index| index.to_look_at(&asked, LINKS, 0));
        let (_, notes_to_check) = to_check.await?;
        let most = usize::try_from(input.most).unwrap_or(usize::MAX);
        let mut rows = Vec::new();
        let mut last = input.after.clone();
        let mut is_through = false;
        while !is_through && rows.len() < most {
            let found = self.found(&shelf, &input, last.clone()).await?;
            is_through = found.len() < most;
            let mut open = self.deps.reader.for_person(actor).await?;
            let mut notes = BTreeMap::new();
            let numbers: BTreeSet<u64> = found.iter().map(|one| one.turn.document).collect();
            for number in numbers {
                notes.insert(number, read_now(&mut open, DocumentId(number)).await?);
            }
            drop(open);
            let turns: Vec<Turn> = found.iter().map(|one| one.turn.clone()).collect();
            let shown = self.deps.reader.aside(move || shown(found, &notes)).await?;
            for (turn, row) in turns.into_iter().zip(shown) {
                if rows.len() == most {
                    is_through = false;
                    break;
                }
                last = Some(turn);
                rows.extend(row);
            }
        }
        Ok(StaleNotes {
            rows,
            next: last.filter(|_| !is_through),
            notes_to_come,
            notes_to_check,
        })
    }

    async fn found(
        &self,
        shelf: &str,
        input: &ListStaleInput,
        after: Option<Turn>,
    ) -> Result<Vec<ListedFinding>, KnowledgeError> {
        let shelf = shelf.to_owned();
        let rank = input.state.map(rank);
        let role = input.role.map(label);
        let folder = input.folder.as_ref();
        let within = folder.map(|folder| format!("{}/", folder.key().as_str()));
        let most = input.most;
        let found = self.deps.read(move |index| {
            let sought = Sought {
                rank,
                label: role,
                within: within.as_deref(),
                after: after.as_ref(),
            };
            index.findings(&shelf, &sought, most)
        });
        found.await
    }
}

/// A note that is there, with the digest of its text.
type Read = Option<(Document, [u8; 32], String)>;

/// The findings as they are shown, each in its place; `None` for one whose note says something else since.
fn shown(found: Vec<ListedFinding>, notes: &BTreeMap<u64, Read>) -> Vec<Option<StaleRow>> {
    let parsed: BTreeMap<u64, NoteAt<'_>> = notes
        .iter()
        .filter_map(|(number, read)| {
            let (document, _, text) = read.as_ref()?;
            Some((*number, NoteAt::read(text, &document.path)))
        })
        .collect();
    let found = found.into_iter().map(|one| {
        let number = one.turn.document;
        let (document, digest, text) = notes.get(&number)?.as_ref()?;
        let note = parsed.get(&number)?;
        let link: FaultyLink = serde_json::from_str(&one.said).ok()?;
        let paragraph = link.at.paragraph.as_ref();
        let part = paragraph.and_then(|paragraph| {
            let (headings, place) = note.paragraph(paragraph)?;
            Some(StalePart {
                paragraph: paragraph.clone(),
                headings: headings.into_iter().map(str::to_owned).collect(),
                excerpt: excerpt(text.get(place)?, ""),
            })
        });
        (*digest == one.text).then(|| StaleRow {
            document: document.clone(),
            part,
            link,
        })
    });
    found.collect()
}

async fn read_now(open: &mut OpenKnowledge, id: DocumentId) -> Result<Read, KnowledgeError> {
    let document = open.document(id).await?;
    let Some(document) = document.filter(|document| document.removed_at.is_none()) else {
        return Ok(None);
    };
    let Some(digest) = open.digest(&document).await? else {
        return Ok(None);
    };
    let text = said(open, &document).await?;
    Ok(text.map(|text| (document, digest.to_bytes(), text)))
}

/// What comes first in the index.
pub(crate) const fn rank(state: StatementState) -> u8 {
    match state {
        StatementState::Broken => 0,
        StatementState::Changed => 1,
        StatementState::Uncertain => 2,
        StatementState::Unconfirmed => 3,
        StatementState::Held => 4,
    }
}
