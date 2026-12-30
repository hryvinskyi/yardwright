//! The index of a build in the SCIP format, taken in for the commit that it was built from. No program
//! of the build is started, and no text of the index is ever shown.

mod manifest;
mod pairs;
mod symbol;
mod wire;

use std::collections::BTreeSet;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use serde::Serialize;
use yw_code_engine::EngineError;
use yw_code_model::digest::Digest;
use yw_code_model::names::{BuildId, RelativePath};
use yw_code_model::place::Lines;
use yw_code_model::reader::{BindingSource, BindingTarget, GraphReader};
use yw_code_store::{CoveredFile, Reader};

use crate::error::{Error, Result};
use crate::graph::Graph;
use crate::source::Files;
use crate::view::Fixed;
use manifest::Manifest;
use pairs::{Pairs, Places};
use wire::{Document, Part, Parts};

/// What was taken in from the index of a build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Artifact {
    /// The build.
    pub build: BuildId,
    /// The program that made the index, with its version.
    pub indexer: String,
    /// The digest of the index.
    pub digest: Digest,
    /// How many files the index is of.
    pub documents: u64,
    /// How many places it says something of.
    pub occurrences: u64,
    /// How many references it leads to a declaration of the repository.
    pub bindings: u64,
    /// How many references it leads into another package.
    pub outside: u64,
    /// How many references have a symbol of which it is not known what it stands for. Nothing is kept
    /// of these. A reference in a file that no adapter reads is one of them, whatever its symbol.
    pub unexplained: u64,
    /// The files that the index before this one of the same build was of and this one is not.
    pub lost: Vec<RelativePath>,
}

/// An index that is read, as far as it was.
struct Reading<'g> {
    manifest: Manifest,
    files: Files<'g>,
    reader: Reader,
    covered: Vec<CoveredFile>,
    seen: BTreeSet<RelativePath>,
    pairs: Pairs,
    occurrences: u64,
}

impl Graph {
    /// Takes in the index of a build, with the manifest that the build wrote beside it. The index has to
    /// be of the commit and of the texts that the manifest names. What the build said before is
    /// replaced; what another one said stays.
    ///
    /// # Errors
    /// [`Error::Artifact`] when the index is not what the manifest says. What the build said before
    /// stays then.
    pub fn import_scip(&self, index: &Path, manifest: &Path) -> Result<Artifact> {
        let manifest = Manifest::read(manifest)?;
        if self.repo.revision(manifest.revision.as_str())? != manifest.revision {
            return Err(Error::Artifact);
        }
        let view = Fixed::Revision(manifest.revision.clone());
        self.bring_up_to_date(&view)?;
        let mut reading = Reading {
            files: Files::of(&self.repo, &self.languages, &view)?,
            reader: self.reader(&view)?,
            manifest,
            covered: Vec::new(),
            seen: BTreeSet::new(),
            pairs: Pairs::default(),
            occurrences: 0,
        };
        reading.read(index)?;
        let packages = reading.reader.packages().map_err(EngineError::from)?;
        let Reading {
            manifest,
            reader,
            covered,
            pairs,
            occurrences,
            ..
        } = reading;
        // A store in memory cannot be written while it is read.
        drop(reader);
        let joined = pairs.join(&packages);
        let source = BindingSource::Build {
            build: manifest.build.clone(),
            indexer: manifest.indexer.clone(),
            version: manifest.version.clone(),
            artifact: manifest.sha256,
        };
        let bound = self
            .cache()
            .store()?
            .replace_bindings(
                &self.key(&view),
                &source,
                &manifest.revision,
                &covered,
                &joined.pairs,
            )
            .map_err(|error| self.cache().failed(error))?;
        let leads_here = |here: bool| {
            let mut count = 0;
            for pair in &joined.pairs {
                count += u64::from(matches!(pair.target, BindingTarget::Here(_)) == here);
            }
            count
        };
        Ok(Artifact {
            build: manifest.build,
            indexer: format!("{} {}", manifest.indexer, manifest.version),
            digest: manifest.sha256,
            documents: number(covered.len()),
            occurrences,
            bindings: leads_here(true),
            outside: leads_here(false),
            unexplained: joined.unexplained,
            lost: bound.lost,
        })
    }
}

impl Reading<'_> {
    fn read(&mut self, index: &Path) -> Result<()> {
        let mut parts = Parts::new(BufReader::new(File::open(index)?));
        let mut is_described = false;
        while let Some(part) = parts.next()? {
            match part {
                Part::Metadata(metadata) => {
                    if is_described || !self.manifest.fits(&metadata) {
                        return Err(Error::Artifact);
                    }
                    is_described = true;
                }
                Part::Document(document) => self.document(document)?,
                Part::Other => {}
            }
        }
        let is_whole = self.seen.len() == self.manifest.files.len();
        if !is_described || !is_whole || parts.digest() != self.manifest.sha256 {
            return Err(Error::Artifact);
        }
        Ok(())
    }

    fn document(&mut self, document: Document) -> Result<()> {
        let path = RelativePath::parse(&document.path).map_err(|_| Error::Artifact)?;
        let encoding = document.encoding()?;
        if !self.seen.insert(path.clone()) {
            return Err(Error::Artifact);
        }
        let row = self.reader.file(&path).map_err(EngineError::from)?;
        let row = row.ok_or(Error::Artifact)?;
        let facts = self.reader.facts(row.file.id).map_err(EngineError::from)?;
        let facts = facts.ok_or(Error::Artifact)?;
        let text = self.files.text(&path)?;
        let is_same = self.manifest.files.get(&document.path) == Some(&Digest::of(&text));
        if !is_same || std::str::from_utf8(&text).is_err() {
            return Err(Error::Artifact);
        }
        let lines = Lines::of(&text).map_err(|_| Error::Artifact)?;
        let file = CoveredFile {
            path,
            facts: row.facts,
        };
        let places = Places::new(&file, self.covered.len(), &facts);
        self.occurrences += number(document.occurrences.len());
        for occurrence in document.occurrences {
            if occurrence.symbol.is_empty() {
                continue;
            }
            let span = occurrence.span(&lines, encoding)?;
            let is_definition = occurrence.is_definition();
            self.pairs
                .add(&places, span, occurrence.symbol, is_definition);
        }
        self.covered.push(file);
        Ok(())
    }
}

fn number(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}
