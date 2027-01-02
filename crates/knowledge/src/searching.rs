//! Finding notes by a question.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use yw_app::Actor;
use yw_app::ports::Vector;
use yw_app::use_cases::{NoteAt, OpenKnowledge};
use yw_domain::document::{Document, DocumentKind, DocumentPath, DocumentRole, RoleSign};
use yw_domain::ids::DocumentId;
use yw_domain::settings::KnowledgeSettings;
use yw_note_index::{Digest, Direction, Found, Hit, Query, Standing as Kept, names_of};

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

/// What a search could not look through. As long as it says something, what was not found may be there. A damaged
/// note is left out without a word here: the log names it, and nobody who searches can mend it.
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
    /// It was, or there is no section yet that it could be compared with.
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

/// Where a section stands in its note, and by what it was found.
type Section = (Range<usize>, Found);

/// A note and its sections that were found, the best first.
struct Candidate {
    document: u64,
    text: Digest,
    sections: Vec<Section>,
}

/// A candidate whose note is as it was found, with what it says.
struct Read {
    document: Document,
    sections: Vec<Section>,
    text: String,
}

/// What a note has to be, by what it says now.
struct Wanted {
    settings: KnowledgeSettings,
    role: Option<DocumentRole>,
    folder: Option<RoleSign>,
    question: Question,
}

impl Coverage {
    pub(crate) fn of(notes_to_come: u64, kept: Kept, meaning: MeaningUsed) -> Self {
        // A model is loaded only once there is a section, so nobody would wait for it here with success.
        let is_nothing_missed = kept.sections == 0 && meaning == MeaningUsed::Loading;
        Self {
            notes_to_come,
            sections: kept.sections,
            sections_without_meaning: kept.without_vector,
            meaning: if is_nothing_missed {
                MeaningUsed::Used
            } else {
                meaning
            },
        }
    }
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
            coverage: Coverage::of(notes_to_come, standing, meaning),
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

    /// The candidates, those first in which the names of a question stand as they are written in it. Once `most`
    /// of them have every name, the others have no place in the answer and are left out.
    async fn names_first(
        &self,
        open: &mut OpenKnowledge,
        mut candidates: Vec<Candidate>,
        wanted: &Arc<Wanted>,
        most: usize,
    ) -> Result<Vec<Candidate>, KnowledgeError> {
        let names: Arc<[String]> = names_of(wanted.question.text())
            .into_iter()
            .map(ToOwned::to_owned)
            .collect();
        let may_have = |candidate: &Candidate| candidate.sections.iter().any(|(_, by)| by.by_name);
        let others = candidates.split_off(candidates.partition_point(may_have));
        let mut judged = Vec::with_capacity(candidates.len());
        let mut candidates = candidates.into_iter();
        let mut with_all = 0;
        while candidates.len() > 0 && with_all < most {
            let mut read = Vec::new();
            for candidate in candidates.by_ref().take(READ_AT_ONCE) {
                let text = candidate.text;
                let one = unchanged(open, candidate).await?;
                read.extend(one.map(|one| (one, text)));
            }
            let (names_read, wanted) = (names.clone(), wanted.clone());
            let some = self.deps.reader.aside(move || {
                let some = read.into_iter();
                let some = some.filter_map(|(read, text)| {
                    let note = NoteAt::read(&read.text, &read.document.path);
                    let is_wanted = wanted.is_met_by(&read.document, &note);
                    is_wanted.then(|| as_written(&read, &note, &names_read, text))
                });
                some.collect::<Vec<_>>()
            });
            let some = some.await?;
            let has_all = some.iter().filter(|(written, _)| *written == names.len());
            with_all += has_all.count();
            judged.extend(some);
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
        let wanted = Arc::new(wanted);
        let candidates = self.names_first(open, candidates, &wanted, most).await?;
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

impl Wanted {
    fn is_met_by(&self, document: &Document, note: &NoteAt<'_>) -> bool {
        let folder = self.folder.as_ref();
        folder.is_none_or(|folder| folder.is_of(&document.path, |_, _| false))
            && self
                .role
                .is_none_or(|role| role == note.role(&self.settings))
    }
}

/// The candidate with each of its sections in which more of the names stand as they are written before those
/// with fewer, and how many that are in the first one. A section in which one stands is among them also when the
/// search put only others of the note forward.
fn as_written(
    read: &Read,
    note: &NoteAt<'_>,
    names: &[String],
    text: Digest,
) -> (usize, Candidate) {
    let path = read.document.path.as_str();
    let mut passed_over: BTreeMap<usize, Cut<'_>> = cut(&read.text, note)
        .into_iter()
        .map(|cut| (cut.place.start, cut))
        .collect();
    let mut sections: Vec<(usize, Section)> = Vec::new();
    for (place, found) in &read.sections {
        let mut found = *found;
        let cut = passed_over.remove(&place.start);
        let cut = cut.filter(|cut| cut.place == *place);
        let is_in = |name: &&String| {
            let name = name.as_str();
            let stands_in = |cut: &Cut<'_>| {
                let mut headings = cut.headings.iter();
                cut.says.contains(name) || headings.any(|heading| heading.contains(name))
            };
            path.contains(name) || cut.as_ref().is_some_and(stands_in)
        };
        let written = names.iter().filter(is_in).count();
        if found.by_name && written == 0 {
            // Its words are there all the same.
            found.by_name = false;
            found.by_words = true;
        }
        sections.push((written, (place.clone(), found)));
    }
    let by_name = Found {
        by_name: true,
        ..Found::default()
    };
    for cut in passed_over.into_values() {
        let heading = cut.headings.last().copied().unwrap_or_default();
        let is_in = |name: &&String| cut.says.contains(*name) || heading.contains(name.as_str());
        let written = names.iter().filter(is_in).count();
        if written > 0 {
            sections.push((written, (cut.place, by_name)));
        }
    }
    sections.sort_by_key(|(written, _)| Reverse(*written));
    let most = sections.first().map_or(0, |(written, _)| *written);
    let candidate = Candidate {
        document: read.document.id.get(),
        text,
        sections: sections.into_iter().map(|(_, section)| section).collect(),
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
    if !wanted.is_met_by(&document, &note) {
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
