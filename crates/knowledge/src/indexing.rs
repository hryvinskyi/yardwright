//! Keeping the index of the notes as the notes are.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use time::{Duration, OffsetDateTime};

use yw_app::use_cases::{NoteAt, OpenKnowledge};
use yw_domain::document::{ContentDigest, Document, DocumentKind, NameKey};
use yw_domain::ids::{DocumentId, ProjectId, VersionId};
use yw_domain::settings::KnowledgeSettings;
use yw_note_index::{Digest, Facts};

use crate::dependencies::{Dependencies, shelf_of};
use crate::error::KnowledgeError;
use crate::links::LINKS;
use crate::meanings::Standing;
use crate::progress::{Come, Reach};
use crate::reading::said;
use crate::sections::{indexed, label, rules_of, weight};

/// How many documents are held against the index at once.
const MOST_LISTED: u32 = 500;

/// How many notes are worked out anew at once, and about how many bytes of them.
const MOST_NOTES: usize = 50;
const MOST_BYTES: usize = 4 * 1024 * 1024;

/// How many openings the model gets at once. It gets fewer where it is slow, so that no question waits for long.
const MOST_OPENINGS: u32 = 32;

/// Between these two a portion of openings is as long as it should be.
const SHORT: Duration = Duration::milliseconds(400);
const LONG: Duration = Duration::seconds(1);

/// How often the words of what is gone are taken out of the file.
const PURGE_EVERY: Duration = Duration::hours(1);

/// Keeps the index as the notes of all projects are, in small steps, so that whoever runs it can do something
/// else between two of them.
///
/// What has changed in a project is found by the versions of its documents. When the service begins, when a
/// project switches its knowledge base on, and when it changes what it says of it, each note is held against the
/// index instead.
pub struct IndexNotes {
    deps: Dependencies,
    known: BTreeMap<ProjectId, Known>,
    /// The projects that may have something new.
    queue: VecDeque<ProjectId>,
    openings: u32,
    purged_at: Option<OffsetDateTime>,
    /// Whether something may be gone since.
    is_to_be_purged: bool,
}

/// What came of one step.
#[derive(Debug)]
pub struct LookedThrough {
    /// The project.
    pub project: ProjectId,
    /// How many of its notes the index has anew.
    pub notes: Result<usize, KnowledgeError>,
}

/// A project with a knowledge base.
struct Known {
    /// By which the notes are worked out.
    rules: Digest,
    stage: Stage,
}

enum Stage {
    Comparing(Comparing),
    /// Every change up to this version is in the index.
    Following(VersionId),
}

/// Each note is held against the index.
struct Comparing {
    /// The latest version when this began. What comes after it is looked at once more.
    began_at: VersionId,
    after: Option<DocumentId>,
    /// What the index has and no note was found for yet.
    kept: BTreeMap<u64, Facts>,
}

/// What a portion of documents does to the index.
#[derive(Default)]
struct Portion {
    notes: Vec<Changed>,
    gone: Vec<u64>,
    /// What links may say that lead to a document which is another one now.
    names: BTreeSet<NameKey>,
    bytes: usize,
}

/// A note that the index does not have as it is.
struct Changed {
    document: Document,
    digest: Digest,
    text: String,
}

impl Portion {
    fn is_full(&self) -> bool {
        self.notes.len() >= MOST_NOTES || self.bytes >= MOST_BYTES
    }

    /// Takes a note in. One that cannot be read is gone for the index.
    async fn take(
        &mut self,
        open: &mut OpenKnowledge,
        document: Document,
        digest: &ContentDigest,
    ) -> Result<(), KnowledgeError> {
        let Some(text) = said(open, &document).await? else {
            self.gone.push(document.id.get());
            return Ok(());
        };
        self.bytes += text.len();
        self.notes.push(Changed {
            document,
            digest: digest.to_bytes(),
            text,
        });
        Ok(())
    }
}

impl IndexNotes {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            deps: deps.clone(),
            known: BTreeMap::new(),
            queue: VecDeque::new(),
            openings: 1,
            purged_at: None,
            is_to_be_purged: true,
        }
    }

    /// Looks for the projects there are. What the index has of one that was erased is removed.
    ///
    /// # Errors
    /// [`KnowledgeError`] when the projects cannot be listed or the index cannot be used.
    pub async fn look(&mut self) -> Result<(), KnowledgeError> {
        let projects = self.deps.reader.projects().await?;
        let shelves: Vec<String> = projects.iter().copied().map(shelf_of).collect();
        let has_removed = self.deps.write(move |index| {
            let erased = index.shelves()?.into_iter();
            let erased: Vec<String> = erased.filter(|shelf| !shelves.contains(shelf)).collect();
            for shelf in &erased {
                index.remove_shelf(shelf)?;
            }
            Ok(!erased.is_empty())
        });
        self.is_to_be_purged |= has_removed.await?;
        self.known.retain(|project, _| projects.contains(project));
        // Those that wait keep their turns, so that one which changes all the time holds up no other.
        self.queue.retain(|project| projects.contains(project));
        for project in projects {
            if !self.queue.contains(&project) {
                self.queue.push_back(project);
            }
        }
        Ok(())
    }

    /// Looks through the next notes of a project; `None` when every project that [`Self::look`] found is through.
    /// One that fails is left until the next look.
    pub async fn read_next(&mut self) -> Option<LookedThrough> {
        let project = self.queue.pop_front()?;
        let notes = self.look_through(project).await;
        let notes = notes.map(|(notes, is_through)| {
            if !is_through {
                self.queue.push_back(project);
            }
            notes
        });
        Some(LookedThrough { project, notes })
    }

    /// Has the model make the vectors of the next openings, and says whether that may not be all of them. The
    /// first call that finds a note loads the model.
    ///
    /// # Errors
    /// [`KnowledgeError`] when the model fails or the index cannot be used.
    pub async fn describe_next(&mut self) -> Result<bool, KnowledgeError> {
        if self.known.is_empty() {
            return Ok(false);
        }
        let shelves: Vec<String> = self.known.keys().copied().map(shelf_of).collect();
        let model = match self.deps.meanings.standing() {
            Standing::Off | Standing::Failed => return Ok(false),
            Standing::NotYet => {
                // No vector is of a model without a name, so this finds whatever opening there is.
                let any = self
                    .deps
                    .write(move |index| index.without_vector(&shelves, "", 1));
                if any.await?.is_empty() {
                    return Ok(false);
                }
                self.deps.meanings.load().await;
                return Ok(true);
            }
            Standing::On(model) => model.id,
        };
        let (asked, most) = (model.clone(), self.openings);
        let openings = self
            .deps
            .write(move |index| index.without_vector(&shelves, &asked, most));
        let openings = openings.await?;
        if openings.is_empty() {
            return Ok(false);
        }
        let words: Vec<String> = openings.iter().map(|one| one.words.clone()).collect();
        let began = self.deps.clock.now();
        let vectors = self.deps.meanings.of_openings(&words).await?;
        let took = self.deps.clock.now() - began;
        if took > LONG {
            self.openings = (self.openings / 2).max(1);
        } else if took < SHORT {
            self.openings = (self.openings * 2).min(MOST_OPENINGS);
        }
        let vectors = vectors.into_iter().map(|vector| vector.values().to_vec());
        let made: Vec<_> = openings.into_iter().zip(vectors).collect();
        let keep = self
            .deps
            .write(move |index| index.put_vectors(&model, &made));
        keep.await?;
        Ok(true)
    }

    /// Takes the words of what is gone out of the file, when that is due: when the service begins, and then once
    /// an hour.
    ///
    /// # Errors
    /// [`KnowledgeError`] when the index cannot be used.
    pub async fn purge_when_due(&mut self) -> Result<(), KnowledgeError> {
        let now = self.deps.clock.now();
        let is_due = self.purged_at.is_none_or(|at| now - at >= PURGE_EVERY);
        if self.is_to_be_purged && is_due {
            let is_all_gone = self.deps.write(|index| index.purge()).await?;
            if !is_all_gone {
                tracing::warn!(
                    "somebody reads the index of the notes, so words of changed notes stay in its file until the next time"
                );
            }
            self.is_to_be_purged = !is_all_gone;
            self.purged_at = Some(now);
        }
        Ok(())
    }

    /// Looks through a portion of the project's documents. Answers how many notes the index has anew, and whether
    /// that was all.
    async fn look_through(&mut self, project: ProjectId) -> Result<(usize, bool), KnowledgeError> {
        let Some(mut open) = self.deps.reader.unattended(project).await? else {
            self.known.remove(&project);
            self.deps.progress.forget(project);
            return Ok((0, true));
        };
        let rules = rules_of(open.settings());
        let known = self.known.remove(&project);
        let stage = match known.filter(|known| known.rules == rules) {
            Some(known) => known.stage,
            None => Stage::Comparing(self.compare(&mut open).await?),
        };
        let (portion, stage, is_through) = match stage {
            Stage::Comparing(comparing) => compared(&mut open, comparing, &rules).await?,
            Stage::Following(version) => changed(&mut open, version).await?,
        };
        let settings = open.settings().clone();
        drop(open);
        let notes = portion.notes.len();
        self.is_to_be_purged |= notes > 0 || !portion.gone.is_empty();
        self.keep(project, portion, settings, rules).await?;
        let reach = match &stage {
            Stage::Comparing(comparing) => Reach::Comparing {
                up_to: comparing.after.unwrap_or(DocumentId(0)),
                began_at: comparing.began_at,
            },
            Stage::Following(version) => Reach::Through(*version),
        };
        self.deps.progress.set(project, Come { rules, reach });
        self.known.insert(project, Known { rules, stage });
        Ok((notes, is_through))
    }

    async fn compare(&self, open: &mut OpenKnowledge) -> Result<Comparing, KnowledgeError> {
        let began_at = open.last_version().await?.unwrap_or(VersionId(0));
        let shelf = shelf_of(open.project());
        let kept = self.deps.write(move |index| {
            // What a note links to may have changed unseen.
            index.look_again_at_all(&shelf, LINKS)?;
            index.documents(&shelf)
        });
        let kept = kept.await?.into_iter();
        Ok(Comparing {
            began_at,
            after: None,
            kept: kept.map(|facts| (facts.document, facts)).collect(),
        })
    }

    async fn keep(
        &self,
        project: ProjectId,
        portion: Portion,
        settings: KnowledgeSettings,
        rules: Digest,
    ) -> Result<(), KnowledgeError> {
        if portion.notes.is_empty() && portion.gone.is_empty() {
            return Ok(());
        }
        let shelf = shelf_of(project);
        let keep = self.deps.write(move |index| {
            for Changed {
                document,
                digest,
                text,
            } in &portion.notes
            {
                let path = &document.path;
                let read = NoteAt::read(text, path);
                let facts = Facts {
                    document: document.id.get(),
                    path: path.key().as_str().to_owned(),
                    label: label(read.role(&settings)).to_owned(),
                    weight: weight(&read, &settings),
                    rules,
                    text: *digest,
                };
                let names = read.names();
                let names = names.iter().map(|name| name.as_str().to_owned()).collect();
                index.put(&shelf, &facts, &indexed(text, &read, path), &names)?;
            }
            index.remove(&shelf, &portion.gone)?;
            let names = portion.names.iter().map(|name| name.as_str().to_owned());
            let names: Vec<String> = names.collect();
            index.look_again_at_linking(&shelf, LINKS, &names)
        });
        keep.await
    }
}

/// The next documents that are held against the index.
async fn compared(
    open: &mut OpenKnowledge,
    mut comparing: Comparing,
    rules: &Digest,
) -> Result<(Portion, Stage, bool), KnowledgeError> {
    let mut portion = Portion::default();
    let listed = open.listed_after(comparing.after, MOST_LISTED).await?;
    let is_last = listed.is_empty();
    for listed in listed {
        let document = listed.document;
        comparing.after = Some(document.id);
        let Some(digest) = of_note(&document, listed.head.content.as_ref()) else {
            continue;
        };
        let kept = comparing.kept.remove(&document.id.get());
        let is_there = kept.is_some_and(|kept| {
            kept.text == digest.to_bytes()
                && kept.rules == *rules
                && kept.path == document.path.key().as_str()
        });
        if !is_there {
            portion.take(open, document, digest).await?;
        }
        if portion.is_full() {
            break;
        }
    }
    if !is_last {
        return Ok((portion, Stage::Comparing(comparing), false));
    }
    portion.gone.extend(comparing.kept.into_keys());
    // What was changed since this began comes next.
    Ok((portion, Stage::Following(comparing.began_at), false))
}

/// The next documents that were changed after `version`.
async fn changed(
    open: &mut OpenKnowledge,
    mut version: VersionId,
) -> Result<(Portion, Stage, bool), KnowledgeError> {
    let mut portion = Portion::default();
    let found = open.changed_after(version, MOST_LISTED).await?;
    let is_last = found.is_empty();
    for document in found {
        version = document.head;
        portion.names.extend(open.names_of(&document).await?);
        let digest = open.digest(&document).await?;
        match of_note(&document, digest.as_ref()) {
            Some(digest) => portion.take(open, document, digest).await?,
            None => portion.gone.push(document.id.get()),
        }
        if portion.is_full() {
            break;
        }
    }
    Ok((portion, Stage::Following(version), is_last))
}

/// The digest of what the document holds, when it is a note that is not removed.
fn of_note<'d>(
    document: &Document,
    digest: Option<&'d ContentDigest>,
) -> Option<&'d ContentDigest> {
    let is_note = match document.path.kind() {
        DocumentKind::Note => document.removed_at.is_none(),
        DocumentKind::File => false,
    };
    digest.filter(|_| is_note)
}
