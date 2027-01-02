//! Finding notes by a question.

use std::cmp::Reverse;
use std::ops::Range;
use std::sync::Arc;

use yw_app::Actor;
use yw_app::ports::Vector;
use yw_app::use_cases::{NoteAt, OpenKnowledge};
use yw_domain::document::{Document, DocumentKind, DocumentPath, DocumentRole, RoleSign};
use yw_domain::ids::DocumentId;
use yw_domain::settings::KnowledgeSettings;
use yw_note_index::{Digest, Direction, Found, Hit, Query, names_of};

use crate::dependencies::{Dependencies, shelf_of};
use crate::error::KnowledgeError;
use crate::excerpt::excerpt;
use crate::meanings::{Model, Standing};
use crate::question::Question;
use crate::reading::said;
use crate::sections::{Cut, cut, label};

/// How many more sections of a note are named beside the best one.
const MOST_OTHERS: usize = 5;

/// How many notes are read at once to see whether a name stands in them.
const READ_AT_ONCE: usize = 10;

/// What is looked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchNotesInput {
    /// The question.
    pub question: Question,
    /// Only notes with this role.
    pub role: Option<DocumentRole>,
    /// Only notes in this folder and in the folders in it.
    pub folder: Option<DocumentPath>,
    /// How many notes are answered at most.
    pub most: usize,
}

/// A note that answers a question, by its best section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteHit {
    /// The note as it is now.
    pub document: Document,
    /// What it is to the project.
    pub role: DocumentRole,
    /// Whether another document took its place.
    pub is_superseded: bool,
    /// The headings that lead to the section, its own one last; none for what stands above the first one.
    pub headings: Vec<String>,
    /// The part of the section in which most words of the question stand.
    pub excerpt: String,
    /// By what the section was found: by a name only when that stands in it as it is written in the question.
    pub found: Found,
    /// The headings of the next best sections of the note.
    pub others: Vec<Vec<String>>,
}

/// What was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundNotes {
    /// The notes, the best first.
    pub hits: Vec<NoteHit>,
    /// What was looked through.
    pub coverage: Coverage,
}

/// What a search could not look through. As long as it says something, what was not found may be there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Coverage {
    /// How many notes are new or were changed, and are not in the index as they are now.
    pub notes_to_come: u64,
    /// How many sections are in it.
    pub sections: u64,
    /// How many of them are found by their words alone so far.
    pub sections_without_meaning: u64,
    /// Whether the meaning of the question was looked for.
    pub meaning: MeaningUsed,
}

/// Whether the meaning of a question was looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeaningUsed {
    /// It was.
    Used,
    /// This server has no model.
    Off,
    /// The model is being loaded.
    Loading,
    /// The model cannot be used, or failed.
    Failed,
    /// The model did not answer in time.
    Late,
}

/// Finds the notes of a project that answer a question, for the people in it and their agents.
pub struct SearchNotes {
    deps: Dependencies,
}

/// A note and its sections that were found, the best first.
struct Candidate {
    document: u64,
    text: Digest,
    sections: Vec<(Range<usize>, Found)>,
}

/// A candidate whose note is as it was found, with what it says.
struct Read {
    document: Document,
    sections: Vec<(Range<usize>, Found)>,
    text: String,
}

/// What a note has to be, by what it says now.
struct Wanted {
    settings: KnowledgeSettings,
    role: Option<DocumentRole>,
    folder: Option<RoleSign>,
    question: Question,
}

impl SearchNotes {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self { deps: deps.clone() }
    }

    /// Looks for the question.
    ///
    /// # Errors
    /// [`KnowledgeError::App`] for an integration, in a project without a knowledge base, and when the store
    /// fails; [`KnowledgeError::Index`] when the index cannot be used.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: SearchNotesInput,
    ) -> Result<FoundNotes, KnowledgeError> {
        let mut open = self.deps.reader.for_person(actor).await?;
        let notes_to_come = self.deps.progress.unseen(&mut open).await?;
        let project = open.project();
        drop(open);
        let (meaning, direction) = self.meaning(&input.question).await;
        let model = match self.deps.meanings.standing() {
            Standing::On(model) => model.id,
            Standing::Off | Standing::NotYet | Standing::Failed => String::new(),
        };
        let shelf = shelf_of(project);
        let question = input.question.clone();
        let role = input.role.map(label);
        let folder = input.folder.as_ref();
        let within = folder.map(|folder| format!("{}/", folder.key().as_str()));
        let looked = self.deps.read(move |index| {
            let query = Query {
                words: question.text(),
                vector: direction.as_ref().map(|(model, vector)| Direction {
                    model: &model.id,
                    numbers: vector.values(),
                    least: model.cosines.answers,
                }),
                label: role,
                within: within.as_deref(),
            };
            Ok((
                index.search(&shelf, &query)?,
                index.standing(&shelf, &model)?,
            ))
        });
        let (hits, standing) = looked.await?;
        let mut open = self.deps.reader.for_person(actor).await?;
        let wanted = Wanted {
            settings: open.settings().clone(),
            role: input.role,
            folder: input.folder.map(RoleSign::Folder),
            question: input.question,
        };
        let hits = self.as_they_are(&mut open, by_note(hits), wanted, input.most);
        Ok(FoundNotes {
            hits: hits.await?,
            coverage: Coverage {
                notes_to_come,
                sections: standing.sections,
                sections_without_meaning: standing.without_vector,
                meaning,
            },
        })
    }

    /// The vector of the question, with the model that made it.
    async fn meaning(&self, question: &Question) -> (MeaningUsed, Option<(Model, Vector)>) {
        let model = match self.deps.meanings.standing() {
            Standing::Off => return (MeaningUsed::Off, None),
            Standing::NotYet => return (MeaningUsed::Loading, None),
            Standing::Failed => return (MeaningUsed::Failed, None),
            Standing::On(model) => model,
        };
        match self.deps.meanings.of_question(question.text()).await {
            Ok(Some(vector)) => (MeaningUsed::Used, Some((model, vector))),
            Ok(None) => (MeaningUsed::Late, None),
            Err(error) => {
                tracing::error!(error = ?error, "the meaning of a question could not be worked out; it is looked for by its words");
                (MeaningUsed::Failed, None)
            }
        }
    }

    /// The candidates, those first in which the names of a question stand as they are written in it.
    async fn names_first(
        &self,
        open: &mut OpenKnowledge,
        mut candidates: Vec<Candidate>,
        question: &Question,
    ) -> Result<Vec<Candidate>, KnowledgeError> {
        let names: Arc<[String]> = names_of(question.text())
            .into_iter()
            .map(ToOwned::to_owned)
            .collect();
        let may_have = |candidate: &Candidate| candidate.sections.iter().any(|(_, by)| by.by_name);
        let others = candidates.split_off(candidates.partition_point(may_have));
        let mut judged = Vec::with_capacity(candidates.len());
        let mut candidates = candidates.into_iter();
        while candidates.len() > 0 {
            let mut read = Vec::new();
            for candidate in candidates.by_ref().take(READ_AT_ONCE) {
                let text = candidate.text;
                let one = unchanged(open, candidate).await?;
                read.extend(one.map(|one| (one, text)));
            }
            let names = names.clone();
            let some = self.deps.reader.aside(move || {
                let some = read.into_iter();
                let some = some.map(|(read, text)| as_written(read, &names, text));
                some.collect::<Vec<_>>()
            });
            judged.extend(some.await?);
        }
        judged.sort_by_key(|(written, _)| Reverse(*written));
        let judged = judged.into_iter().map(|(_, candidate)| candidate);
        Ok(judged.chain(others).collect())
    }

    /// The first `most` candidates that are still as they were found, and as they are wanted.
    async fn as_they_are(
        &self,
        open: &mut OpenKnowledge,
        candidates: Vec<Candidate>,
        wanted: Wanted,
        most: usize,
    ) -> Result<Vec<NoteHit>, KnowledgeError> {
        let candidates = self.names_first(open, candidates, &wanted.question).await?;
        let wanted = Arc::new(wanted);
        let mut candidates = candidates.into_iter();
        let mut hits = Vec::new();
        while hits.len() < most {
            let mut read = Vec::new();
            for candidate in candidates.by_ref() {
                read.extend(unchanged(open, candidate).await?);
                if hits.len() + read.len() == most {
                    break;
                }
            }
            if read.is_empty() {
                break;
            }
            let wanted = wanted.clone();
            let shown = self.deps.reader.aside(move || {
                let shown = read.into_iter().filter_map(|read| shown(read, &wanted));
                shown.collect::<Vec<NoteHit>>()
            });
            hits.extend(shown.await?);
        }
        Ok(hits)
    }
}

/// The candidate with each of its sections in which more of the names stand as they are written before those
/// with fewer, and how many that are in the first one.
fn as_written(read: Read, names: &[String], text: Digest) -> (usize, Candidate) {
    let note = NoteAt::read(&read.text, &read.document.path);
    let cuts = cut(&read.text, &note);
    let path = read.document.path.as_str();
    let written = |place: &Range<usize>| {
        let Some(cut) = cuts.iter().find(|cut| cut.place == *place) else {
            return 0;
        };
        let is_in = |name: &&String| {
            let name = name.as_str();
            let mut headings = cut.headings.iter();
            path.contains(name)
                || cut.says.contains(name)
                || headings.any(|heading| heading.contains(name))
        };
        names.iter().filter(is_in).count()
    };
    let sections = read.sections.into_iter().map(|(place, mut found)| {
        let written = written(&place);
        if found.by_name && written == 0 {
            // Its words are there all the same.
            found.by_name = false;
            found.by_words = true;
        }
        (written, (place, found))
    });
    let mut sections: Vec<_> = sections.collect();
    sections.sort_by_key(|(written, _)| Reverse(*written));
    let most = sections.first().map_or(0, |(written, _)| *written);
    let sections = sections.into_iter().map(|(_, section)| section).collect();
    let candidate = Candidate {
        document: read.document.id.get(),
        text,
        sections,
    };
    (most, candidate)
}

/// What was found, note by note, in the order of their best sections.
fn by_note(hits: Vec<Hit>) -> Vec<Candidate> {
    let mut candidates: Vec<Candidate> = Vec::new();
    for hit in hits {
        let section = (hit.place, hit.found);
        let mut known = candidates.iter_mut();
        match known.find(|known| known.document == hit.document) {
            Some(known) => known.sections.push(section),
            None => candidates.push(Candidate {
                document: hit.document,
                text: hit.text,
                sections: vec![section],
            }),
        }
    }
    candidates
}

/// The candidate with its text, when that is still the one in which it was found.
async fn unchanged(
    open: &mut OpenKnowledge,
    candidate: Candidate,
) -> Result<Option<Read>, KnowledgeError> {
    let Some(document) = present_note(open, candidate.document, &candidate.text).await? else {
        return Ok(None);
    };
    let text = said(open, &document).await?;
    Ok(text.map(|text| Read {
        text,
        sections: candidate.sections,
        document,
    }))
}

/// The document of this number, when it is a note that is there and holds the text of this digest.
async fn present_note(
    open: &mut OpenKnowledge,
    document: u64,
    text: &Digest,
) -> Result<Option<Document>, KnowledgeError> {
    let document = open.document(DocumentId(document)).await?;
    let is_note = |document: &Document| match document.path.kind() {
        DocumentKind::Note => document.removed_at.is_none(),
        DocumentKind::File => false,
    };
    let Some(document) = document.filter(is_note) else {
        return Ok(None);
    };
    let digest = open.digest(&document).await?;
    let is_same = digest.is_some_and(|digest| digest.to_bytes() == *text);
    Ok(is_same.then_some(document))
}

/// What is answered of a note; `None` when it is not what is wanted any more.
fn shown(read: Read, wanted: &Wanted) -> Option<NoteHit> {
    let Read {
        document,
        sections,
        text,
    } = read;
    let note = NoteAt::read(&text, &document.path);
    let role = note.role(&wanted.settings);
    let is_there = wanted.folder.as_ref();
    let is_there = is_there.is_none_or(|folder| folder.is_of(&document.path, |_, _| false));
    if !is_there || wanted.role.is_some_and(|wanted| wanted != role) {
        return None;
    }
    let cuts = cut(&text, &note);
    let at = |place: &Range<usize>| cuts.iter().find(|cut| cut.place == *place);
    let headings = |cut: &Cut<'_>| cut.headings.iter().map(ToString::to_string).collect();
    let mut sections = sections.iter();
    let (best, found) = sections.find_map(|(place, found)| Some((at(place)?, *found)))?;
    let others = sections.filter_map(|(place, _)| at(place).map(headings));
    Some(NoteHit {
        role,
        is_superseded: note.is_superseded(&wanted.settings),
        headings: headings(best),
        excerpt: excerpt(best.says, wanted.question.text()),
        found,
        others: others.take(MOST_OTHERS).collect(),
        document,
    })
}
