//! A snapshot that a team published, as the ground on which the local files of a checkout lie.
//!
//! It is somebody else's word, and stays that: it has a view of its own, and a local file takes its facts
//! from there only while the file has the same text. The view of a commit never does, so that nothing
//! which was restored is ever published again as read here.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::process;

use serde::{Deserialize, Serialize};
use thiserror::Error as ThisError;
use yw_code_engine::EngineError;
use yw_code_model::digest::Digest;
use yw_code_model::names::RelativePath;
use yw_code_model::publication::{
    ArchiveError, Checked, FileEntry, Manifest, Pack, PackKind, PackRows, Refusal, Target,
};
use yw_code_model::reader::GraphReader;
use yw_code_model::snapshot::{Layer, Revision, Version};
use yw_code_store::{Reader, StoreError, ViewKey, ViewName};

use crate::error::{Error, Result};
use crate::git::{Distance, History, Objects, Order, Repo, Stands, files};
use crate::graph::Graph;
use crate::view::{Fixed, View};

/// The file beside the graph that says which snapshot was restored.
const MARKER: &str = "restored.json";

/// A published snapshot, as the catalogue of the team names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishedState {
    /// What it was published as.
    pub target: Target,
    /// Which state of the code it is.
    pub version: Version,
}

/// A restored snapshot and how the local files lie on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Over {
    /// The snapshot.
    #[serde(flatten)]
    pub published: PublishedState,
    /// How the commit at `HEAD` stands to its commit.
    pub head: Order,
    /// How many commits each of the two has that the other does not have; none when this clone does
    /// not know the way between them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commits: Option<Distance>,
    /// How many files have another text than in the snapshot, or are only in one of the two.
    pub differing: u64,
}

/// Why a snapshot is not taken for what it says it is.
#[derive(Debug, ThisError)]
pub enum Distrust {
    /// Its manifest is of another snapshot than the catalogue names.
    #[error("it is not the snapshot that the catalogue names")]
    Snapshot,
    /// A file has another text than the commit has in this clone.
    #[error("it has another text of {0} than Git holds here for the commit")]
    Text(RelativePath),
    /// The commit has no such file in this clone.
    #[error("the commit has no file {0} here")]
    File(RelativePath),
    /// Its packs do not make up what was announced.
    #[error("{}", .0.words())]
    Refused(Refusal),
    /// It cannot be taken as it is.
    #[error(transparent)]
    Archive(ArchiveError),
}

/// Why a snapshot was not restored. Nothing of it is used then.
#[derive(Debug, ThisError)]
pub enum RestoreError<E> {
    /// A pack could not be fetched.
    #[error("a part of the snapshot could not be fetched")]
    Fetch(E),
    /// The snapshot is not what it says it is.
    #[error("the snapshot is not taken: {0}")]
    Untrusted(Distrust),
    /// The local index cannot be written.
    #[error("the local code index cannot be written: {0}")]
    Unkept(ArchiveError),
    /// The checkout cannot be read, or the index not be opened.
    #[error(transparent)]
    Graph(#[from] Error),
}

/// The files of a commit as this clone holds them.
struct Held {
    names: BTreeMap<RelativePath, String>,
    objects: Objects,
}

impl Held {
    fn of(repo: &Repo, revision: &Revision) -> Result<Self> {
        let places = files(repo, &Fixed::Revision(revision.clone()))?;
        let names = places.into_iter().filter_map(|place| match place.stands {
            Stands::Object(name) => Some((place.path?, name)),
            Stands::Disk | Stands::Nowhere => None,
        });
        Ok(Self {
            names: names.collect(),
            objects: Objects::new(&repo.root),
        })
    }

    /// The first of these files that is another one than the commit has.
    fn doubted(&self, files: &[FileEntry]) -> Result<Option<Distrust>> {
        for file in files {
            let Some(name) = self.names.get(&file.path) else {
                return Ok(Some(Distrust::File(file.path.clone())));
            };
            if Digest::of(&self.objects.read(name)?) != file.content {
                return Ok(Some(Distrust::Text(file.path.clone())));
            }
        }
        Ok(None)
    }
}

impl Graph {
    /// Whether what is learned is kept beyond the last clone of this graph. Only then can a snapshot be
    /// restored.
    pub fn is_kept(&self) -> bool {
        self.cache().file().is_some()
    }

    /// Takes a published snapshot as the ground of the local files. `fetch` gives its pack of a kind
    /// behind a place, the first one without it, and none when there are no more. Every pack is checked,
    /// and the text of every file against the commit in this clone.
    ///
    /// # Errors
    /// [`RestoreError`] when a pack cannot be fetched or anything does not hold. What was restored
    /// before stays then.
    pub fn restore<E>(
        &self,
        published: &PublishedState,
        manifest: Manifest,
        mut fetch: impl FnMut(PackKind, Option<&str>) -> std::result::Result<Option<Pack>, E>,
    ) -> std::result::Result<(), RestoreError<E>> {
        if !is_named(published, &manifest) {
            return Err(RestoreError::Untrusted(Distrust::Snapshot));
        }
        let key = self.base_key(&published.version.revision);
        let mut manifest = manifest;
        // Which repository of the team this is, is not known to the graph of a machine.
        manifest.inputs.repository = key.shelf.repository.clone();
        let held = Held::of(&self.repo, &published.version.revision)?;
        let store = self.cache().store()?;
        let before = self.remembered()?;
        let mut stopped = None;
        let done = store.restore(&key, &manifest, |kind, after| {
            let pack = match fetch(kind, after) {
                Ok(pack) => pack,
                Err(error) => {
                    stopped = Some(RestoreError::Fetch(error));
                    return Err("a pack could not be fetched");
                }
            };
            if let Some(PackRows::Files(files)) = pack.as_ref().map(|pack| &pack.rows) {
                let doubt = match held.doubted(files) {
                    Ok(doubt) => doubt.map(RestoreError::Untrusted),
                    Err(error) => Some(RestoreError::Graph(error)),
                };
                if doubt.is_some() {
                    stopped = doubt;
                    return Err("a file is not the one of the commit");
                }
            }
            Ok(pack)
        });
        if let Some(stopped) = stopped {
            return Err(stopped);
        }
        match done.map_err(untaken)? {
            Checked::Whole => {
                self.remember(published)?;
                let before = before.map(|before| self.base_key(&before.version.revision));
                if let Some(before) = before.filter(|before| *before != key) {
                    let forgotten = store.forget(&before);
                    forgotten.map_err(|error| self.cache().failed(error))?;
                }
                Ok(())
            }
            Checked::Stopped(_) => Err(RestoreError::Untrusted(Distrust::Refused(
                Refusal::Incomplete,
            ))),
            Checked::Refused { reason, .. } => {
                Err(RestoreError::Untrusted(Distrust::Refused(reason)))
            }
        }
    }

    /// The restored snapshot under a view of local files, with how these lie on it. None for a commit,
    /// and when nothing was restored or nothing is kept of the view.
    ///
    /// # Errors
    /// [`Error`] when the index or the checkout cannot be read.
    pub fn over(&self, view: &View) -> Result<Option<Over>> {
        let view = self.fix(view)?;
        let Some((published, base)) = self.ground_of(&view)? else {
            return Ok(None);
        };
        let Some(reader) = self.kept_reader(&view)? else {
            return Ok(None);
        };
        let differing = differing(&base, &reader)?;
        let (head, commits) = self.standing(&published.version.revision)?;
        Ok(Some(Over {
            published,
            head,
            commits,
            differing,
        }))
    }

    /// How `HEAD` stands to a published commit.
    ///
    /// # Errors
    /// [`Error`] when Git does not answer.
    pub fn standing(&self, published: &Revision) -> Result<(Order, Option<Distance>)> {
        let history = History::of(&self.repo);
        let head = self.repo.head()?;
        // Before the first commit there is nothing that could stand to anything.
        if !history.holds(&head)? {
            return Ok((Order::Unknown, None));
        }
        let order = history.order(published, &head)?;
        let commits = match order {
            Order::Same | Order::After | Order::Before | Order::Apart => {
                Some(history.distance(&head, published)?)
            }
            Order::Unknown => None,
        };
        Ok((order, commits))
    }

    /// The view that lends its facts to local files with the same text.
    pub(crate) fn lender_of(&self, view: &Fixed) -> Result<Option<ViewKey>> {
        let ground = self.ground_of(view)?;
        Ok(ground.map(|(published, _)| self.base_key(&published.version.revision)))
    }

    /// The restored snapshot under a view of local files; none for a commit. One whose commit this clone
    /// has no longer is none.
    pub(crate) fn ground_of(&self, view: &Fixed) -> Result<Option<(PublishedState, Reader)>> {
        match view {
            Fixed::Working | Fixed::Staged => {}
            Fixed::Revision(_) => return Ok(None),
        }
        let Some(published) = self.remembered()? else {
            return Ok(None);
        };
        let revision = &published.version.revision;
        let Some(store) = self.cache().kept()? else {
            return Ok(None);
        };
        if !History::of(&self.repo).holds(revision)? {
            return Ok(None);
        }
        match store.reader(&self.base_key(revision)) {
            Ok(reader) => Ok(Some((published, reader))),
            Err(StoreError::NoView) => Ok(None),
            Err(error) => Err(self.cache().failed(error)),
        }
    }

    fn base_key(&self, revision: &Revision) -> ViewKey {
        ViewKey {
            name: ViewName::Base(revision.clone()),
            ..self.key(&Fixed::Working)
        }
    }

    fn marker(&self) -> Option<PathBuf> {
        Some(self.cache().file()?.with_file_name(MARKER))
    }

    /// Which snapshot was restored last. A text that nobody can read names none.
    fn remembered(&self) -> Result<Option<PublishedState>> {
        let Some(marker) = self.marker() else {
            return Ok(None);
        };
        match fs::read(marker) {
            Ok(text) => Ok(serde_json::from_slice(&text).ok()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn remember(&self, published: &PublishedState) -> Result<()> {
        let Some(marker) = self.marker() else {
            return Ok(());
        };
        let text = serde_json::to_vec(published).map_err(std::io::Error::other)?;
        // Whoever reads meanwhile finds the one before or this one, and never half of it.
        let written = marker.with_extension(format!("{}.new", process::id()));
        fs::write(&written, text)?;
        Ok(fs::rename(&written, marker)?)
    }
}

/// Whether the manifest is of the generation that the catalogue names. The settings may have been told
/// since to give out no texts, and the manifest says then that there are none.
fn is_named(published: &PublishedState, manifest: &Manifest) -> bool {
    let version = &published.version;
    let Layer::Published { generation } = version.layer else {
        return false;
    };
    let is_it = |texts| {
        let one = Manifest {
            texts,
            ..manifest.clone()
        };
        one.generation(&published.target, generation) == version.snapshot
    };
    manifest.inputs.revision == version.revision
        && manifest.inputs.repository == version.repository
        && (is_it(manifest.texts) || is_it(true))
}

/// Why the store did not take a snapshot: what is wrong with the snapshot is told from what is wrong
/// with the store.
fn untaken<E>(error: ArchiveError) -> RestoreError<E> {
    match error {
        ArchiveError::Unavailable(_) | ArchiveError::Damaged(_) | ArchiveError::Busy => {
            RestoreError::Unkept(error)
        }
        ArchiveError::Announced(_)
        | ArchiveError::TooManyOpen
        | ArchiveError::NoPublication
        | ArchiveError::NoSnapshot
        | ArchiveError::NoGeneration
        | ArchiveError::State(_)
        | ArchiveError::Pack(_)
        | ArchiveError::NotAnnounced { .. }
        | ArchiveError::PlaceTaken { .. }
        | ArchiveError::NotAsked { .. }
        | ArchiveError::Facts { .. }
        | ArchiveError::Text { .. }
        | ArchiveError::TooLarge
        | ArchiveError::Moved { .. }
        | ArchiveError::Cursor => RestoreError::Untrusted(Distrust::Archive(error)),
    }
}

/// How many files two views do not have alike.
fn differing(one: &Reader, other: &Reader) -> Result<u64> {
    let texts = |reader: &Reader| -> Result<BTreeMap<RelativePath, Digest>> {
        let files = reader.files(None, usize::MAX).map_err(EngineError::from)?;
        let rows = files.rows.iter();
        let texts = rows.map(|row| (row.file.path.clone(), row.file.content));
        Ok(texts.collect())
    };
    let (one, other) = (texts(one)?, texts(other)?);
    let others = one
        .iter()
        .filter(|(path, text)| other.get(*path) != Some(*text));
    let new = other.keys().filter(|path| !one.contains_key(*path));
    let number = others.count().saturating_add(new.count());
    Ok(u64::try_from(number).unwrap_or(u64::MAX))
}
