//! What was found in the notes of a project, as the routes answer it.

use serde::Serialize;

use yw_domain::document::DocumentRole;
use yw_knowledge::{Coverage, Found, FoundNotes, MeaningUsed, NoteHit, Related, RelatedNotes, Why};

use super::documents::DocumentView;

/// The notes that answer a question.
#[derive(Debug, Serialize)]
pub struct FoundNotesView {
    /// The notes, the best first.
    pub notes: Vec<NoteHitView>,
    /// What was looked through.
    pub coverage: CoverageView,
}

/// A note that answers a question, by its best section.
#[derive(Debug, Serialize)]
pub struct NoteHitView {
    /// The note.
    pub document: DocumentView,
    /// What it is to the project: `living`, `decision` or `journal`.
    pub role: DocumentRole,
    /// Whether another document took its place.
    pub superseded: bool,
    /// The headings that lead to the section, its own one last; none for what stands above the first one.
    pub headings: Vec<String>,
    /// A part of the section, with most of the words.
    pub excerpt: String,
    /// By what the section was found: `name`, `words`, `meaning`.
    pub by: Vec<&'static str>,
    /// The headings of the next best sections of the note.
    pub also: Vec<Vec<String>>,
}

/// What could not be looked through.
#[derive(Debug, Serialize)]
pub struct CoverageView {
    /// How many notes are new or were changed, and are not in the index as they are now.
    pub notes_to_come: u64,
    /// How many sections are in the index.
    pub sections: u64,
    /// How many of them are found by their words alone so far.
    pub sections_without_meaning: u64,
    /// Whether the meaning was looked for: `used`, `off`, `loading`, `failed` or `late`.
    pub meaning: &'static str,
}

/// What is around a document.
#[derive(Debug, Serialize)]
pub struct RelatedNotesView {
    /// The document.
    pub document: DocumentView,
    /// What is near it.
    pub related: Vec<RelatedView>,
    /// Whether there are more links than are answered.
    pub more: bool,
    /// How many notes are not in the index as they are now.
    pub notes_to_come: u64,
}

/// A document near another one.
#[derive(Debug, Serialize)]
pub struct RelatedView {
    /// The document.
    pub document: DocumentView,
    /// Why it is answered: `links_here`, `linked_from_here`, `close`.
    pub why: Vec<&'static str>,
}

impl FoundNotesView {
    /// The view of what was found.
    pub fn of(found: FoundNotes) -> Self {
        Self {
            notes: found.hits.into_iter().map(NoteHitView::of).collect(),
            coverage: CoverageView::of(found.coverage),
        }
    }
}

impl NoteHitView {
    fn of(hit: NoteHit) -> Self {
        Self {
            document: DocumentView::of(hit.document),
            role: hit.role,
            superseded: hit.is_superseded,
            headings: hit.headings,
            excerpt: hit.excerpt,
            by: by(hit.found),
            also: hit.others,
        }
    }
}

fn by(found: Found) -> Vec<&'static str> {
    let ways = [
        (found.by_name, "name"),
        (found.by_words, "words"),
        (found.by_meaning, "meaning"),
    ];
    let ways = ways.into_iter().filter(|(is_so, _)| *is_so);
    ways.map(|(_, way)| way).collect()
}

impl CoverageView {
    const fn of(coverage: Coverage) -> Self {
        Self {
            notes_to_come: coverage.notes_to_come,
            sections: coverage.sections,
            sections_without_meaning: coverage.sections_without_meaning,
            meaning: match coverage.meaning {
                MeaningUsed::Used => "used",
                MeaningUsed::Off => "off",
                MeaningUsed::Loading => "loading",
                MeaningUsed::Failed => "failed",
                MeaningUsed::Late => "late",
            },
        }
    }
}

impl RelatedNotesView {
    /// The view of what is around a document.
    pub fn of(found: RelatedNotes) -> Self {
        Self {
            document: DocumentView::of(found.document),
            related: found.related.into_iter().map(RelatedView::of).collect(),
            more: found.is_cut,
            notes_to_come: found.notes_to_come,
        }
    }
}

impl RelatedView {
    fn of(related: Related) -> Self {
        let why = related.why.into_iter().map(|why| match why {
            Why::LinksHere => "links_here",
            Why::LinkedFromHere => "linked_from_here",
            Why::Close => "close",
        });
        Self {
            document: DocumentView::of(related.document),
            why: why.collect(),
        }
    }
}
