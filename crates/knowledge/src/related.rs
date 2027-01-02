//! Finding the notes around one.

use std::collections::{BTreeMap, BTreeSet};

use yw_app::Actor;
use yw_app::records::DocumentAt;
use yw_app::use_cases::{NoteAt, OpenKnowledge};
use yw_domain::document::{Document, DocumentKind, DocumentPath, NameKey};
use yw_domain::ids::DocumentId;

use crate::dependencies::{Dependencies, shelf_of};
use crate::error::KnowledgeError;
use crate::meanings::Standing;
use crate::reading::said;
use crate::searching::{Coverage, MeaningUsed};

/// How many documents are answered for each reason.
const MOST: usize = 50;

/// How many of those that are close by what they say.
const MOST_CLOSE: usize = 10;

/// How many notes that may link to the document are read at once.
const READ_AT_ONCE: usize = 50;

/// How many of them are read at all. Notes that share a name make many links lead nowhere.
const MOST_READ: usize = 500;

/// Why a document is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Why {
    /// A link in it leads to the document that was asked about.
    LinksHere,
    /// A link in the document that was asked about leads to it.
    LinkedFromHere,
    /// What it says is close by its meaning.
    Close,
}

/// A document near another one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Related {
    /// The document.
    pub document: Document,
    /// Every reason.
    pub why: BTreeSet<Why>,
}

/// What is around a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelatedNotes {
    /// The document.
    pub document: Document,
    /// What is near it: what links to it, what it links to, and then what is close, the closest first.
    pub related: Vec<Related>,
    /// Whether more may link to it, or are linked from it, than are answered.
    pub is_cut: bool,
    /// What was looked through. A note that is to come may have links that are missing here, and what is close is
    /// missing as far as the meaning is.
    pub coverage: Coverage,
}

/// Finds what is around a document, for the people in the project and their agents.
pub struct FindRelated {
    deps: Dependencies,
}

/// The documents near one, in the order in which they are answered.
#[derive(Default)]
struct Near {
    order: Vec<DocumentId>,
    of: BTreeMap<DocumentId, Related>,
}

impl Near {
    fn add(&mut self, document: Document, why: Why) {
        let id = document.id;
        let related = self.of.entry(id).or_insert_with(|| {
            self.order.push(id);
            Related {
                document,
                why: BTreeSet::new(),
            }
        });
        related.why.insert(why);
    }

    fn in_order(mut self) -> Vec<Related> {
        let order = self.order.into_iter();
        order.filter_map(|id| self.of.remove(&id)).collect()
    }
}

impl FindRelated {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self { deps: deps.clone() }
    }

    /// Looks around a document.
    ///
    /// # Errors
    /// [`KnowledgeError::App`] for an integration, in a project without a knowledge base, for a document that is
    /// not there or is removed, and when the store fails; [`KnowledgeError::Index`] when the index cannot be used.
    pub async fn execute(
        &self,
        actor: &Actor,
        at: &DocumentAt,
    ) -> Result<RelatedNotes, KnowledgeError> {
        let mut open = self.deps.reader.for_person(actor).await?;
        let document = open.found(at).await?;
        let notes_to_come = self.deps.progress.unseen(&mut open).await?;
        let names = open.names_of(&document).await?;
        let (shelf, number) = (shelf_of(open.project()), document.id.get());
        // Passing over the index takes long, and the store has few connections for everybody.
        drop(open);
        let (meaning, model) = match self.deps.meanings.standing() {
            Standing::On(model) => (MeaningUsed::Used, Some(model)),
            Standing::Off => (MeaningUsed::Off, None),
            Standing::NotYet => (MeaningUsed::Loading, None),
            Standing::Failed => (MeaningUsed::Failed, None),
        };
        let looked = self.deps.read(move |index| {
            let names: Vec<String> = names.iter().map(|name| name.as_str().to_owned()).collect();
            let linking = index.linking_to(&shelf, &names)?;
            let close = match &model {
                Some(model) => {
                    let (least, most) = (model.cosines.close, MOST_CLOSE * 2);
                    index.close_to(&shelf, number, &model.id, least, most)?
                }
                None => Vec::new(),
            };
            let model = model.map_or_else(String::new, |model| model.id);
            Ok((linking, close, index.standing(&shelf, &model)?))
        });
        let (linking, close, standing) = looked.await?;
        let mut open = self.deps.reader.for_person(actor).await?;
        let document = open.found(&DocumentAt::Id(document.id)).await?;
        let mut near = Near::default();
        let linking = linking.into_iter().map(DocumentId).collect();
        let mut is_cut = self
            .links_here(&mut open, &document, linking, &mut near)
            .await?;
        is_cut |= self.linked_from(&mut open, &document, &mut near).await?;
        let mut left = MOST_CLOSE;
        for (other, _) in close {
            if left == 0 {
                break;
            }
            if let Some(other) = there(&mut open, DocumentId(other)).await? {
                near.add(other, Why::Close);
                left -= 1;
            }
        }
        Ok(RelatedNotes {
            document,
            related: near.in_order(),
            is_cut,
            coverage: Coverage {
                notes_to_come,
                sections: standing.sections,
                sections_without_meaning: standing.without_vector,
                meaning,
            },
        })
    }

    /// Adds those of the notes whose links lead to the document now, and says whether there may be more.
    async fn links_here(
        &self,
        open: &mut OpenKnowledge,
        document: &Document,
        linking: Vec<DocumentId>,
        near: &mut Near,
    ) -> Result<bool, KnowledgeError> {
        let mut left = MOST;
        let (read, others) = linking.split_at(linking.len().min(MOST_READ));
        for some in read.chunks(READ_AT_ONCE) {
            let mut notes = Vec::new();
            for id in some {
                if let Some(other) = there(open, *id).await?
                    && other.id != document.id
                    && is_note(&other)
                    && let Some(text) = said(open, &other).await?
                {
                    notes.push((other, text));
                }
            }
            for (other, leads_to) in self.leading(open, notes).await? {
                if !leads_to.contains(&document.id) {
                    continue;
                }
                if left == 0 {
                    return Ok(true);
                }
                near.add(other, Why::LinksHere);
                left -= 1;
            }
        }
        Ok(!others.is_empty())
    }

    /// Adds the documents to which the links of this one lead, and says whether there are more.
    async fn linked_from(
        &self,
        open: &mut OpenKnowledge,
        document: &Document,
        near: &mut Near,
    ) -> Result<bool, KnowledgeError> {
        if !is_note(document) {
            return Ok(false);
        }
        let Some(text) = said(open, document).await? else {
            return Ok(false);
        };
        let led = self.leading(open, vec![(document.clone(), text)]).await?;
        let mut left = MOST;
        for other in led.into_iter().flat_map(|(_, leads_to)| leads_to) {
            let Some(other) = there(open, other).await? else {
                continue;
            };
            if other.id == document.id {
                continue;
            }
            if left == 0 {
                return Ok(true);
            }
            near.add(other, Why::LinkedFromHere);
            left -= 1;
        }
        Ok(false)
    }

    /// The notes, each with the documents to which its links lead now.
    async fn leading(
        &self,
        open: &mut OpenKnowledge,
        notes: Vec<(Document, String)>,
    ) -> Result<Vec<(Document, BTreeSet<DocumentId>)>, KnowledgeError> {
        let names = self.deps.reader.aside(move || {
            let said = notes.iter();
            let said = said.flat_map(|(note, text)| names(text, &note.path));
            let said: BTreeSet<NameKey> = said.collect();
            (notes, said)
        });
        let (notes, names) = names.await?;
        let directory = open.directory(&names).await?;
        let led = self.deps.reader.aside(move || {
            let notes = notes.into_iter().map(|(note, text)| {
                let leads_to = NoteAt::read(&text, &note.path).leads_to(&directory);
                (note, leads_to)
            });
            notes.collect()
        });
        Ok(led.await?)
    }
}

fn names(text: &str, path: &DocumentPath) -> BTreeSet<NameKey> {
    NoteAt::read(text, path).names()
}

fn is_note(document: &Document) -> bool {
    match document.path.kind() {
        DocumentKind::Note => true,
        DocumentKind::File => false,
    }
}

/// The document, when it is there and not removed.
async fn there(
    open: &mut OpenKnowledge,
    id: DocumentId,
) -> Result<Option<Document>, KnowledgeError> {
    let document = open.document(id).await?;
    Ok(document.filter(|document| document.removed_at.is_none()))
}
