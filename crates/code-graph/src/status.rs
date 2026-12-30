//! What is kept of a view, and whether it is still what the checkout holds.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::Serialize;
use yw_code_engine::EngineError;
use yw_code_model::adapter::Operation;
use yw_code_model::digest::Digest;
use yw_code_model::facts::FactsVersion;
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::publication::Requirements;
use yw_code_model::reader::{
    BindingSource, Coverage, CoverageLevel, GapScope, GraphReader, ReadError,
};
use yw_code_model::snapshot::{Layer, ResolverVersion, Revision, Version};
use yw_code_store::{
    CoveredAt, Extractor, Listing, Reader, Report, SyncReport, Versions, ViewStatus, Witness,
};

use crate::error::{Error, Result};
use crate::extractor::Adapters;
use crate::source::Files;
use crate::view::Fixed;

/// What is kept of a view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Status {
    /// The root of the checkout.
    pub root: PathBuf,
    /// The commit that the view is of now. Under a staged or a working layer it is the one the changes
    /// lie on.
    pub revision: Revision,
    /// Which files over that commit.
    pub layer: Layer,
    /// Whether what is kept is of exactly the files that the view has now, read by the present rules.
    pub current: bool,
    /// What is kept; none when nothing is.
    pub kept: Option<Kept>,
    /// The file it is kept in; none when it ends with the process.
    pub cache: Option<PathBuf>,
    /// What no program outside is allowed to be asked, for each language of the view. Empty when no
    /// program is allowed at all.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub unasked: BTreeMap<Language, Vec<Operation>>,
}

/// A view as it is kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Kept {
    /// Which code it is of.
    pub version: Version,
    /// How many files it holds.
    pub files: u64,
    /// How well they are covered. A file of which only the names in its text are known counts as one that
    /// was not read.
    pub coverage: Coverage,
    /// How many places of the files are not known, by the reason, as far as each file tells it by itself.
    /// Where a name leads in other files is looked for when a question asks for it.
    pub gaps: BTreeMap<GapReason, u64>,
    /// The last work that changed the view.
    pub last: SyncReport,
    /// The builds and the programs outside that spoke of the view.
    pub witnesses: Vec<Witnessed>,
    /// The reports of coverage that were taken in for the view.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reports: Vec<Reported>,
    /// The size of the whole cache, in bytes.
    pub bytes: u64,
}

/// A file that is covered below what is required of its language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Below {
    /// The file.
    pub path: RelativePath,
    /// Its language.
    pub language: Language,
    /// How well it is covered.
    pub level: CoverageLevel,
}

/// The files that fall short of what is required, in the order of their paths.
pub(crate) fn below(files: Vec<CoveredAt>, required: &Requirements) -> Vec<Below> {
    let falls_short = |file: &CoveredAt| {
        let least = required.languages.get(&file.language);
        least.is_some_and(|least| file.level < *least)
    };
    let short = files.into_iter().filter(falls_short);
    short
        .map(|file| Below {
            path: file.path,
            language: file.language,
            level: file.level,
        })
        .collect()
}

/// A build or a program outside that spoke of a view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Witnessed {
    /// Who it is, and by which artifact or version.
    pub source: BindingSource,
    /// The commit that it saw.
    pub revision: Revision,
    /// How many files it covers as the view has them.
    pub files: u64,
    /// How many of its bindings hold.
    pub pairs: u64,
    /// The files that its artifact before this one covered and this one does not.
    pub lost: Vec<RelativePath>,
}

/// A report of coverage that was taken in for a view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reported {
    /// The digest of the report.
    pub digest: Digest,
    /// The commit that ran.
    pub revision: Revision,
    /// In how many files of the view it saw a run that holds.
    pub files: u64,
    /// How many of its runs hold.
    pub runs: u64,
}

impl Kept {
    pub(crate) fn new(status: ViewStatus, mut coverage: Coverage, unknown: &[Gap]) -> Self {
        let ViewStatus {
            version,
            inputs: _,
            files,
            last,
            witnesses,
            reports,
            bytes,
        } = status;
        if let Some(texts) = coverage.languages.remove(&Language::text()) {
            coverage.unread += texts.syntax + texts.declared + texts.semantic;
        }
        let mut gaps = BTreeMap::new();
        for gap in unknown {
            *gaps.entry(gap.reason).or_default() += 1;
        }
        Self {
            version,
            files,
            coverage,
            gaps,
            last,
            witnesses: witnesses.into_iter().map(Witnessed::from).collect(),
            reports: reports.into_iter().map(Reported::from).collect(),
            bytes,
        }
    }
}

impl From<Witness> for Witnessed {
    fn from(witness: Witness) -> Self {
        let Witness {
            source,
            revision,
            files,
            pairs,
            lost,
        } = witness;
        Self {
            source,
            revision,
            files,
            pairs,
            lost,
        }
    }
}

impl From<Report> for Reported {
    fn from(report: Report) -> Self {
        let Report {
            digest,
            revision,
            files,
            runs,
        } = report;
        Self {
            digest,
            revision,
            files,
            runs,
        }
    }
}

/// Whether a kept view is what these files would give. Texts are compared by their digests, so that a
/// file which was written again with the same text is no change.
pub(crate) fn is_current(
    status: &ViewStatus,
    reader: &Reader,
    files: &Files<'_>,
    view: &Fixed,
    adapters: &Adapters<'_>,
) -> Result<bool> {
    let listing = files.listing()?;
    let Versions { facts, grammars } = adapters.versions();
    let inputs = &status.inputs;
    let is_read_alike = facts == inputs.facts
        && facts == FactsVersion::CURRENT
        && inputs.resolver == ResolverVersion::CURRENT
        && inputs.selection == listing.selection
        && listing
            .files
            .iter()
            .all(|file| inputs.grammars.get(&file.language) == grammars.get(&file.language));
    let is_same_view = status.version.revision == listing.revision
        && status.version.layer == listing.layer
        && u64::try_from(listing.files.len()).ok() == Some(status.files);
    if !is_read_alike || !is_same_view || !knows_the_same(reader, &listing).map_err(engine)? {
        return Ok(false);
    }
    let described = files.documents()?.over(reader)?;
    if *reader.interfaces().map_err(engine)? != *described {
        return Ok(false);
    }
    let kept = reader.files(None, usize::MAX).map_err(engine)?.rows;
    for (kept, now) in kept.iter().zip(&listing.files) {
        if kept.file.path != now.path || kept.file.language != now.language {
            return Ok(false);
        }
        // The files of a commit do not change under its name.
        let is_fixed = matches!(view, Fixed::Revision(_));
        if !is_fixed && Digest::of(&files.text(&now.path)?) != kept.file.content {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether a kept view knows the packages, and does not know the same things, as a listing.
fn knows_the_same(reader: &Reader, listing: &Listing) -> std::result::Result<bool, ReadError> {
    if reader.packages()?.as_ref() != listing.packages.as_slice()
        || reader.coverage()?.unread != listing.unread
    {
        return Ok(false);
    }
    let kept = reader.gaps(GapScope::Everything, usize::MAX)?;
    let kept: BTreeSet<_> = kept.into_iter().collect();
    Ok(listing.gaps.iter().all(|gap| kept.contains(gap)))
}

fn engine(error: ReadError) -> Error {
    EngineError::from(error).into()
}
