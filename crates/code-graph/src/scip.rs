//! The index of a build in the SCIP format, taken in for the commit that it was built from. No program
//! of the build is started, and no text of the index is ever shown.

mod manifest;
mod pairs;
mod symbol;
mod wire;

use std::collections::BTreeSet;
use std::io::BufReader;
use std::path::Path;

use serde::Serialize;
use yw_code_engine::EngineError;
use yw_code_model::digest::Digest;
use yw_code_model::names::{BuildId, RelativePath};
use yw_code_model::place::Lines;
use yw_code_model::reader::{BindingSource, BindingTarget, GraphReader};
use yw_code_store::{CoveredFile, Reader};

use crate::error::Result;
use crate::graph::Graph;
use crate::handed;
use crate::mismatch::Mismatch;
use crate::source::Files;
use crate::view::Fixed;
use manifest::Manifest;
use pairs::{Pairs, Places};
use wire::{Document, MOST_BYTES, Nowhere, Part, Parts};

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
    /// [`Error::Artifact`](crate::Error::Artifact) with the first thing in which the index is not what
    /// the manifest says, or not of this code. What the build said before stays then.
    pub fn import_scip(&self, index: &Path, manifest: &Path) -> Result<Artifact> {
        let manifest = Manifest::read(manifest)?;
        let revision = handed::commit(&self.repo, &manifest.revision)?;
        manifest.check_repository(&self.repo)?;
        let build = manifest.build()?;
        let view = Fixed::Revision(revision.clone());
        let files = self.files(&view)?;
        manifest.check_inputs(&files)?;
        self.take_in(&view, &files)?;
        let mut reading = Reading {
            files,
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
            build: build.clone(),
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
                &revision,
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
            build,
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
        let index = handed::open(index, MOST_BYTES, "the index")?;
        let mut parts = Parts::new(BufReader::new(index));
        let mut is_described = false;
        while let Some(part) = parts.next()? {
            match part {
                Part::Metadata(_) if is_described => return Err(Mismatch::Undescribed.into()),
                Part::Metadata(metadata) => {
                    self.manifest.check_origin(&metadata)?;
                    is_described = true;
                }
                Part::Document(document) => self.document(document)?,
                Part::Other => {}
            }
        }
        if !is_described {
            return Err(Mismatch::Undescribed.into());
        }
        if parts.digest() != self.manifest.sha256 {
            return Err(Mismatch::Digest.into());
        }
        for path in self.manifest.files.keys() {
            let named = RelativePath::parse(path).map_err(|_| Mismatch::Path(path.clone()))?;
            if !self.seen.contains(&named) {
                return Err(Mismatch::NotCovered(path.clone()).into());
            }
        }
        Ok(())
    }

    fn document(&mut self, document: Document) -> Result<()> {
        let units = document.units(&self.manifest.indexer);
        let path = RelativePath::parse(&document.path);
        let path = path.map_err(|_| Mismatch::Path(document.path.clone()))?;
        if !self.seen.insert(path.clone()) {
            return Err(Mismatch::Twice(path).into());
        }
        let Some(digest) = self.manifest.files.get(&document.path) else {
            return Err(Mismatch::NotNamed(path).into());
        };
        let no_file = || Mismatch::NoFile(path.clone());
        let row = self.reader.file(&path).map_err(EngineError::from)?;
        let row = row.ok_or_else(no_file)?;
        let facts = self.reader.facts(row.file.id).map_err(EngineError::from)?;
        let facts = facts.ok_or_else(no_file)?;
        let text = self.files.text(&path)?;
        if Digest::of(&text) != *digest || row.file.content != *digest {
            return Err(Mismatch::OtherText(path).into());
        }
        let lines = Lines::of(&text).map_err(|_| no_file())?;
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
            if !occurrence.has_common_name() {
                return Err(Mismatch::TooMuch("the name of a symbol").into());
            }
            let span = occurrence.span(&lines, units).map_err(|nowhere| {
                let (path, line) = (file.path.clone(), occurrence.line());
                match nowhere {
                    Nowhere::Missing => Mismatch::Place { path, line },
                    Nowhere::Uncertain => Mismatch::Units { path, line },
                }
            })?;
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
