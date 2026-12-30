//! A report of coverage in the LCOV format, taken in for the commit that its tests ran. What it saw is
//! an observation of that run and proves nothing of the code.

mod inside;
mod lcov;
mod manifest;

use std::collections::{BTreeMap, BTreeSet};
use std::io::BufReader;
use std::path::Path;

use serde::Serialize;
use yw_code_engine::EngineError;
use yw_code_model::digest::Digest;
use yw_code_model::facts::LocalId;
use yw_code_model::names::{BuildId, RelativePath};
use yw_code_model::publication::FactsEnd;
use yw_code_model::reader::GraphReader;
use yw_code_store::{ObservedRun, Reader};

use crate::error::Result;
use crate::graph::Graph;
use crate::handed;
use crate::mismatch::Mismatch;
use crate::source::Files;
use crate::view::Fixed;
use inside::Inside;
use lcov::{MOST_BYTES, Section, Sections};
use manifest::Manifest;

/// The most runs that are kept of one report.
const MOST_RUNS: usize = 2_000_000;

/// What was taken in from a report of coverage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Observed {
    /// The build that ran.
    pub build: BuildId,
    /// The program that made the report, with its version.
    pub tool: String,
    /// The digest of the report.
    pub digest: Digest,
    /// How many functions and methods were seen to run, each counted for every test that ran it.
    pub runs: u64,
    /// In how many files.
    pub files: u64,
    /// Of how many files the report speaks that the graph does not have at the commit.
    pub foreign: u64,
}

/// A run without its result: the file, the declaration in it, and the test when it has a name.
type Seen = (RelativePath, LocalId, Option<String>);

/// A report that is read, as far as it was.
struct Reading<'g> {
    root: &'g Path,
    manifest: Manifest,
    files: Files<'g>,
    reader: Reader,
    /// The files that the report speaks of; none for one that the graph does not have.
    known: BTreeMap<RelativePath, Option<Known>>,
    seen: BTreeSet<Seen>,
}

/// A file of the commit.
struct Known {
    facts: Digest,
    inside: Inside,
}

impl Graph {
    /// Takes in a report of coverage, with the manifest that the build wrote beside it. A function ran
    /// when the report counted it, or a line inside it that is of no other function. Taken in again,
    /// the same report replaces what it said before; other reports stay.
    ///
    /// # Errors
    /// [`Error::Artifact`](crate::Error::Artifact) with the first thing in which the report is not what
    /// the manifest says, or not of this code. What was seen before stays then.
    pub fn import_coverage(&self, report: &Path, manifest: &Path) -> Result<Observed> {
        let manifest = Manifest::read(manifest)?;
        let revision = handed::commit(&self.repo, &manifest.revision)?;
        let view = Fixed::Revision(revision.clone());
        let files = self.files(&view)?;
        self.take_in(&view, &files)?;
        let mut reading = Reading {
            root: self.root(),
            files,
            reader: self.reader(&view)?,
            manifest,
            known: BTreeMap::new(),
            seen: BTreeSet::new(),
        };
        reading.read(report)?;
        let Reading {
            manifest,
            reader,
            known,
            seen,
            ..
        } = reading;
        // A store in memory cannot be written while it is read.
        drop(reader);
        let in_files: BTreeSet<_> = seen.iter().map(|(path, _, _)| path.clone()).collect();
        let runs: Vec<_> = seen
            .into_iter()
            .filter_map(|(path, local, test)| {
                let facts = known.get(&path)?.as_ref()?.facts;
                Some(ObservedRun {
                    target: FactsEnd { path, facts, local },
                    result: manifest.result(test.as_deref()),
                    test,
                })
            })
            .collect();
        let runs = self
            .cache()
            .store()?
            .replace_observations(&self.key(&view), &manifest.sha256, &revision, &runs)
            .map_err(|error| self.cache().failed(error))?;
        let foreign = known.values().filter(|known| known.is_none()).count();
        Ok(Observed {
            build: manifest.build,
            tool: format!("{} {}", manifest.tool, manifest.version),
            digest: manifest.sha256,
            runs,
            files: number(in_files.len()),
            foreign: number(foreign),
        })
    }
}

impl Reading<'_> {
    fn read(&mut self, report: &Path) -> Result<()> {
        let report = handed::open(report, MOST_BYTES, "the report")?;
        let mut sections = Sections::new(BufReader::new(report));
        while let Some(section) = sections.next()? {
            self.section(section)?;
        }
        if sections.digest() != self.manifest.sha256 {
            return Err(Mismatch::Digest.into());
        }
        Ok(())
    }

    fn section(&mut self, section: Section) -> Result<()> {
        let path = self.path(&section.path)?;
        if !self.known.contains_key(&path) {
            let known = self.look(&path)?;
            self.known.insert(path.clone(), known);
        }
        let Some(Some(known)) = self.known.get(&path) else {
            return Ok(());
        };
        let ran = known.inside.ran(&section).map_err(|line| Mismatch::Place {
            path: path.clone(),
            line: line.into(),
        })?;
        for local in ran {
            self.seen
                .insert((path.clone(), local, section.test.clone()));
        }
        if self.seen.len() > MOST_RUNS {
            return Err(Mismatch::TooMuch("the runs of the report").into());
        }
        Ok(())
    }

    /// The path below the root of the repository of a file that the report names.
    fn path(&self, named: &str) -> Result<RelativePath> {
        let below = match &self.manifest.project_root {
            Some(root) => Path::new(named).strip_prefix(root).ok(),
            None => Path::new(named).strip_prefix(self.root).ok(),
        };
        let below = below.and_then(Path::to_str).unwrap_or(named);
        let below = below.strip_prefix("./").unwrap_or(below);
        Ok(RelativePath::parse(below).map_err(|_| Mismatch::Path(named.to_owned()))?)
    }

    fn look(&self, path: &RelativePath) -> Result<Option<Known>> {
        let row = self.reader.file(path).map_err(EngineError::from)?;
        let Some(row) = row else {
            return Ok(None);
        };
        if let Some(digest) = self.manifest.files.get(path.as_str())
            && *digest != row.file.content
        {
            return Err(Mismatch::OtherText(path.clone()).into());
        }
        let facts = self.reader.facts(row.file.id).map_err(EngineError::from)?;
        let text = self.files.text(path)?;
        let (Some(facts), Ok(text)) = (facts, std::str::from_utf8(&text)) else {
            return Ok(None);
        };
        Ok(Some(Known {
            facts: row.facts,
            inside: Inside::of(&facts, text),
        }))
    }
}

fn number(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}
