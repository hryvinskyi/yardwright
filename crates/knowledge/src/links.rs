//! Finding the links that do not lead to what they say.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use yw_app::use_cases::{LinksLookedAt, NoteAt, OpenKnowledge, PlaceAsked};
use yw_domain::document::{
    ContentDigest, Document, DocumentKind, FaultyLink, LinkAt, LinkFault, NameKey,
};
use yw_domain::ids::{DocumentId, ProjectId};
use yw_note_index::Finding;

use crate::dependencies::{Dependencies, shelf_of};
use crate::error::KnowledgeError;
use crate::reading::said;
use crate::stale::rank;

/// How the index calls what is found here.
pub(crate) const LINKS: &str = "links";

/// How many notes are looked at at once, and about how many bytes of them.
const MOST_NOTES: u32 = 50;
const MOST_BYTES: usize = 4 * 1024 * 1024;

/// How many faults are kept of a note. Once some of them are mended, it is looked at again.
const MOST_FAULTS: usize = 1000;

/// Looks at the links of all notes whose text, or whose neighbours, are not what they were when it looked last.
/// It works in small steps, so that whoever runs it can do something else between two of them.
pub struct CheckLinks {
    deps: Dependencies,
    queue: VecDeque<ProjectId>,
}

/// A note whose links are looked at.
struct Opened {
    document: Document,
    digest: ContentDigest,
    text: String,
}

/// What is wrong with the links of a note.
struct Judged {
    document: Document,
    digest: ContentDigest,
    faults: Vec<FaultyLink>,
}

impl CheckLinks {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            deps: deps.clone(),
            queue: VecDeque::new(),
        }
    }

    /// Looks for the projects there are. Those that wait keep their turns.
    ///
    /// # Errors
    /// [`KnowledgeError`] when the projects cannot be listed.
    pub async fn look(&mut self) -> Result<(), KnowledgeError> {
        let projects = self.deps.reader.projects().await?;
        self.queue.retain(|project| projects.contains(project));
        for project in projects {
            if !self.queue.contains(&project) {
                self.queue.push_back(project);
            }
        }
        Ok(())
    }

    /// Looks at the links of the next notes of a project, and names it; `None` when every project that
    /// [`Self::look`] found is through. One that fails is left until the next look.
    pub async fn check_next(&mut self) -> Option<(ProjectId, Result<(), KnowledgeError>)> {
        let project = self.queue.pop_front()?;
        let checked = self.check(project).await;
        let checked = checked.map(|is_through| {
            if !is_through {
                self.queue.push_back(project);
            }
        });
        Some((project, checked))
    }

    /// Looks at a portion, and says whether that was all.
    async fn check(&self, project: ProjectId) -> Result<bool, KnowledgeError> {
        let Some(mut open) = self.deps.reader.unattended(project).await? else {
            return Ok(true);
        };
        let shelf = shelf_of(project);
        let asked = shelf.clone();
        let asked = self
            .deps
            .write(move |index| index.to_look_at(&asked, LINKS, MOST_NOTES));
        let (asked, count) = asked.await?;
        let mut notes = Vec::new();
        let mut bytes = 0;
        let mut looked = 0;
        for id in asked {
            looked += 1;
            // One that is not there, or cannot be read, leaves the index by itself.
            let Some(note) = opened(&mut open, DocumentId(id)).await? else {
                let shelf = shelf.clone();
                let none = self
                    .deps
                    .write(move |index| index.put_findings(&shelf, id, LINKS, &[0; 32], &[]));
                none.await?;
                continue;
            };
            bytes += note.text.len();
            notes.push(note);
            if bytes >= MOST_BYTES {
                break;
            }
        }
        let judged = self.judged(&mut open, notes).await?;
        drop(open);
        let keep = self.deps.write(move |index| {
            for Judged {
                document,
                digest,
                faults,
            } in judged
            {
                let found: Vec<Finding> = faults
                    .iter()
                    .take(MOST_FAULTS)
                    .filter_map(finding)
                    .collect();
                index.put_findings(&shelf, document.id.get(), LINKS, &digest.to_bytes(), &found)?;
            }
            Ok(())
        });
        keep.await?;
        Ok(looked >= count)
    }

    async fn judged(
        &self,
        open: &mut OpenKnowledge,
        notes: Vec<Opened>,
    ) -> Result<Vec<Judged>, KnowledgeError> {
        let names = self.deps.reader.aside(move || {
            let said = notes.iter();
            let said =
                said.flat_map(|note| NoteAt::read(&note.text, &note.document.path).names_around());
            let said: BTreeSet<NameKey> = said.collect();
            (notes, said)
        });
        let (notes, names) = names.await?;
        let around = open.surroundings(&names).await?;
        let settings = open.settings().clone();
        let looked = self.deps.reader.aside(move || {
            let notes = notes.into_iter().map(|note| {
                let read = NoteAt::read(&note.text, &note.document.path);
                let looked = read.looked_at_links(&note.text, &settings, &around);
                (note, looked)
            });
            notes.collect::<Vec<_>>()
        });
        let looked = looked.await?;
        let mut judged = Vec::new();
        let mut places = Vec::new();
        let mut successors = Vec::new();
        for (number, (note, looked)) in looked.into_iter().enumerate() {
            let LinksLookedAt {
                faults,
                places: asked,
                successors: named,
            } = looked;
            places.extend(asked.into_iter().map(|asked| (number, asked)));
            successors.extend(named.into_iter().map(|(at, successor)| Succession {
                note: number,
                replaced: note.document.id,
                at,
                successor,
            }));
            judged.push(Judged {
                document: note.document,
                digest: note.digest,
                faults,
            });
        }
        let more = self.without_place(open, places).await?;
        let more = more
            .into_iter()
            .chain(self.without_link_back(open, successors).await?);
        for (number, faulty) in more {
            if let Some(judged) = judged.get_mut(number) {
                judged.faults.push(faulty);
            }
        }
        for one in &mut judged {
            one.faults.sort_by_key(|faulty| faulty.at.start);
            one.faults.dedup_by(|one, other| {
                (&one.at.paragraph, &one.at.written) == (&other.at.paragraph, &other.at.written)
            });
        }
        Ok(judged)
    }

    /// Those of the links whose document has no such place, each with the number of its note.
    async fn without_place(
        &self,
        open: &mut OpenKnowledge,
        places: Vec<(usize, PlaceAsked)>,
    ) -> Result<Vec<(usize, FaultyLink)>, KnowledgeError> {
        let mut by_document: BTreeMap<DocumentId, Vec<(usize, PlaceAsked)>> = BTreeMap::new();
        for (number, asked) in places {
            by_document
                .entry(asked.document)
                .or_default()
                .push((number, asked));
        }
        let mut faults = Vec::new();
        for (document, asked) in by_document {
            let Some(Opened { document, text, .. }) = opened(open, document).await? else {
                continue;
            };
            let missing = self.deps.reader.aside(move || {
                let read = NoteAt::read(&text, &document.path);
                let missing = asked
                    .into_iter()
                    .filter(|(_, asked)| !read.has_place(asked));
                let missing = missing.map(|(number, asked)| {
                    let path = document.path.clone();
                    let fault = LinkFault::NoPlace { path };
                    (
                        number,
                        FaultyLink {
                            at: asked.at,
                            fault,
                        },
                    )
                });
                missing.collect::<Vec<_>>()
            });
            faults.extend(missing.await?);
        }
        Ok(faults)
    }

    /// The links to a document that took the place of a note and does not link to it, each with the number of the
    /// note.
    async fn without_link_back(
        &self,
        open: &mut OpenKnowledge,
        successors: Vec<Succession>,
    ) -> Result<Vec<(usize, FaultyLink)>, KnowledgeError> {
        let mut faults = Vec::new();
        for Succession {
            note,
            replaced,
            at,
            successor,
        } in successors
        {
            let Some(Opened { document, text, .. }) = opened(open, successor).await? else {
                continue;
            };
            let path = document.path.clone();
            let names = self.deps.reader.aside(move || {
                let names = NoteAt::read(&text, &document.path).names_around();
                (names, document, text)
            });
            let (names, document, text) = names.await?;
            let around = open.directory(&names).await?;
            let leads_to = self
                .deps
                .reader
                .aside(move || NoteAt::read(&text, &document.path).leads_to(&around));
            if !leads_to.await?.contains(&replaced) {
                let fault = LinkFault::NoLinkBack { path };
                faults.push((note, FaultyLink { at, fault }));
            }
        }
        Ok(faults)
    }
}

/// That one document took the place of another one.
struct Succession {
    /// The number of the note that was replaced.
    note: usize,
    replaced: DocumentId,
    at: LinkAt,
    successor: DocumentId,
}

fn finding(faulty: &FaultyLink) -> Option<Finding> {
    Some(Finding {
        rank: rank(faulty.fault.state()),
        since: 0,
        said: serde_json::to_string(faulty).ok()?,
    })
}

/// The note with what it says; `None` when it is not there, no note, or damaged.
async fn opened(
    open: &mut OpenKnowledge,
    id: DocumentId,
) -> Result<Option<Opened>, KnowledgeError> {
    let document = open.document(id).await?;
    let document = document.filter(|document| {
        document.removed_at.is_none()
            && match document.path.kind() {
                DocumentKind::Note => true,
                DocumentKind::File => false,
            }
    });
    let Some(document) = document else {
        return Ok(None);
    };
    let Some(digest) = open.digest(&document).await? else {
        return Ok(None);
    };
    let text = said(open, &document).await?;
    Ok(text.map(|text| Opened {
        document,
        digest,
        text,
    }))
}
