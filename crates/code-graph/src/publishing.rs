//! A commit of the checkout as a snapshot that is published. Only commits are: what nobody committed
//! never leaves the machine.

use std::collections::BTreeMap;
use std::mem;

use yw_code_engine::EngineError;
use yw_code_model::digest::Digest;
use yw_code_model::names::RepositoryId;
use yw_code_model::publication::{
    Fill, MOST_PACKS, Manifest, Pack, PackCursor, PackError, PackKind, PackRows, TextPart,
};
use yw_code_model::reader::{GraphReader, SourceFile};
use yw_code_model::snapshot::Revision;
use yw_code_store::{StoreError, ViewKey};

use crate::error::{Error, Result};
use crate::git::History;
use crate::graph::Graph;
use crate::view::Fixed;

/// The kept view of a commit, as what is sent of it.
pub struct Snapshot<'g> {
    graph: &'g Graph,
    view: Fixed,
    key: ViewKey,
    manifest: Manifest,
}

/// The packs of one kind after another.
struct Promised<'s, 'g> {
    snapshot: &'s Snapshot<'g>,
    kinds: std::array::IntoIter<PackKind, { PackKind::PROMISED.len() }>,
    now: Option<(PackKind, Option<PackCursor>)>,
}

impl Graph {
    /// How the commits of this clone stand to each other.
    pub const fn history(&self) -> History<'_> {
        History::of(&self.repo)
    }

    /// The kept view of a commit as the snapshot of a repository that has this name elsewhere. The view
    /// has to be up to date.
    ///
    /// # Errors
    /// [`Error::Store`] when nothing is kept of the commit, or it is too large to be sent.
    pub fn snapshot(
        &self,
        revision: &Revision,
        repository: &RepositoryId,
        has_texts: bool,
    ) -> Result<Snapshot<'_>> {
        let view = Fixed::Revision(revision.clone());
        let key = self.key(&view);
        let manifest = self.cache().store()?.manifest(&key);
        let mut manifest = manifest.map_err(|error| self.cache().failed(error))?;
        manifest.inputs.repository = repository.clone();
        manifest.texts = has_texts;
        Ok(Snapshot {
            graph: self,
            view,
            key,
            manifest,
        })
    }
}

impl<'g> Snapshot<'g> {
    /// What the snapshot consists of.
    pub const fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// The packs that the manifest promises.
    pub fn promised(&self) -> impl Iterator<Item = Result<Pack>> {
        Promised {
            snapshot: self,
            kinds: PackKind::PROMISED.into_iter(),
            now: None,
        }
    }

    /// Those of these facts that the snapshot has.
    ///
    /// # Errors
    /// [`Error::Store`] when they cannot be read.
    pub fn facts(&self, asked: &[Digest]) -> Result<Vec<Pack>> {
        let packs = self.graph.cache().store()?.facts_for(&self.key, asked);
        packs.map_err(|error| self.graph.cache().failed(error))
    }

    /// Those of these texts that files of the snapshot have, as Git holds them. The text of a file of
    /// which only the words were read is none of them, because nobody knows what stands in it.
    ///
    /// # Errors
    /// [`Error`] when Git does not hold them here.
    pub fn texts(&self, asked: &[Digest]) -> Result<Vec<Pack>> {
        let reader = self.graph.reader(&self.view)?;
        let rows = reader.files(None, usize::MAX).map_err(EngineError::from)?;
        // Several files may have one text, and it is kept back only when nothing reads any of them.
        let mut held: BTreeMap<Digest, Vec<&SourceFile>> = BTreeMap::new();
        for row in &rows.rows {
            held.entry(row.file.content).or_default().push(&row.file);
        }
        let files = self.graph.files(&self.view)?;
        let (mut packs, mut rows, mut fill) = (Vec::new(), Vec::new(), Fill::default());
        for digest in asked {
            let mut is_read = None;
            for file in held.get(digest).into_iter().flatten() {
                let facts = reader.facts(file.id).map_err(EngineError::from)?;
                if facts.is_some_and(|facts| facts.unread.is_none()) {
                    is_read = Some(file);
                    break;
                }
            }
            let Some(file) = is_read else {
                continue;
            };
            for part in TextPart::cut(&files.text(&file.path)?) {
                if !fill.takes(&part).map_err(unsent)? {
                    packs.push(texts(mem::take(&mut rows)));
                    fill = Fill::default();
                    fill.takes(&part).map_err(unsent)?;
                }
                rows.push(part);
            }
        }
        if !rows.is_empty() {
            packs.push(texts(rows));
        }
        Ok(packs)
    }

    fn next(&self, kind: PackKind, after: Option<&PackCursor>) -> Result<Option<Pack>> {
        let after = after.map(PackCursor::to_string);
        let store = self.graph.cache().store()?;
        let pack = store.packs_of(&self.key, kind, after.as_deref());
        pack.map_err(|error| self.graph.cache().failed(error))
    }
}

impl Iterator for Promised<'_, '_> {
    type Item = Result<Pack>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let (kind, after) = match self.now.take() {
                Some(now) => now,
                None => (self.kinds.next()?, None),
            };
            match self.snapshot.next(kind, after.as_ref()) {
                Ok(Some(pack)) => {
                    // Packs that did not go on would be read for ever.
                    let behind = PackCursor::behind(after.as_ref(), &pack);
                    self.now = behind
                        .filter(|behind| behind.place <= MOST_PACKS)
                        .map(|behind| (kind, Some(behind)));
                    return Some(Ok(pack));
                }
                Ok(None) => {}
                Err(error) => return Some(Err(error)),
            }
        }
    }
}

fn texts(rows: Vec<TextPart>) -> Pack {
    Pack {
        place: 0,
        rows: PackRows::Texts(rows),
    }
}

fn unsent(error: PackError) -> Error {
    Error::Store(StoreError::from(error))
}
