//! What is said of a snapshot before anything of it is sent.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{Fault, Faults, PackKind, PackSummary, Pointer, Target};
use crate::digest::{Digest, Digester, EncodeError};
use crate::facts::FactsVersion;
use crate::names::Language;
use crate::reader::{Coverage, CoverageLevel};
use crate::snapshot::{Revision, Shelf, SnapshotInputs};

/// The most files that one snapshot may have.
pub const MOST_FILES: u64 = 100_000;

/// The most bytes that the packs of one publication may have before they are compressed.
pub const MOST_PUBLICATION_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// The most packs that one publication may announce. Full ones would hold twice what it may send.
pub const MOST_PACKS: u32 = 4096;

/// The most packs of packages, and of interfaces: a reader has all of these in memory.
pub const MOST_LISTED_PACKS: u32 = 16;

/// The longest announcement, in bytes.
const MOST_ANNOUNCED_BYTES: usize = 64 * 1024;

/// The longest time as text, in bytes.
const MOST_TIME_BYTES: usize = 40;

/// The packs that arrived, by their kinds and places, each with its digest and the number of its rows.
pub type Arrived = BTreeMap<PackKind, BTreeMap<u32, (Digest, u64)>>;

/// What a snapshot consists of. It stays small however large the repository is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// Everything the answers from the snapshot depend on.
    pub inputs: SnapshotInputs,
    /// What is sent of each kind, but for the kinds that are asked for by digest
    /// ([`PackKind::is_asked_for`]): what of those is sent depends on what is there already.
    pub packs: BTreeMap<PackKind, PackSummary>,
    /// How many files were not read.
    #[serde(default)]
    pub unread: u64,
    /// When the snapshot was made, in RFC 3339.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub built_at: Option<String>,
    /// Whether the texts of the files belong to it.
    #[serde(default)]
    pub texts: bool,
}

/// What a publisher says before anything is sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewPublication {
    /// What the snapshot is published as.
    pub target: Target,
    /// Where the revision left the default branch, as the publisher's Git says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<Revision>,
    /// Where the target stood when the publisher looked; none when it had nothing yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaces: Option<Pointer>,
    /// Whether somebody said that this revision is to replace the published one although it does
    /// not come after it.
    #[serde(default)]
    pub out_of_order: bool,
    /// What the snapshot has to cover to be published.
    #[serde(default)]
    pub requirements: Requirements,
    /// The snapshot.
    pub manifest: Manifest,
}

/// Why an announced publication is not begun.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum AnnouncementRefused {
    /// It has more files than [`MOST_FILES`].
    #[error("the snapshot has {0} files; at most {MOST_FILES} can be published")]
    Files(u64),
    /// It has more packs than [`MOST_PACKS`].
    #[error("the snapshot has {0} packs; at most {MOST_PACKS} can be published")]
    Packs(u64),
    /// It has more packs of packages or of interfaces than [`MOST_LISTED_PACKS`].
    #[error("the snapshot has too many packs of {}", .0.name())]
    Listed(PackKind),
    /// It announces packs of a kind that is asked for.
    #[error("the {} are asked for and cannot be announced", .0.name())]
    AskedFor(PackKind),
    /// It is of another repository.
    #[error("the snapshot is of another repository")]
    Repository,
    /// Its facts were made by rules that this version does not have.
    #[error("the facts have version {}; this version reads {}", .0.0, FactsVersion::CURRENT.0)]
    FactsVersion(FactsVersion),
    /// It counts more unread files than there can be.
    #[error("the snapshot counts more unread files than there can be")]
    Unread,
    /// The time at which it was made is none.
    #[error("the snapshot was made at no time that can be read")]
    BuiltAt,
    /// Its target has no name of a branch.
    #[error("the target has no name that a branch can have")]
    Target,
    /// It is longer than an announcement may be.
    #[error("the announcement is longer than {MOST_ANNOUNCED_BYTES} bytes")]
    TooLong,
}

/// How well the files of each language have to be covered.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Requirements {
    /// The lowest level that every file of the language has to reach.
    #[serde(default)]
    pub languages: BTreeMap<Language, CoverageLevel>,
}

impl Requirements {
    /// The languages that fall short, each with the number of files that do. A language without a
    /// file falls short of nothing.
    pub fn unmet(&self, coverage: &Coverage) -> BTreeMap<Language, u64> {
        self.languages
            .iter()
            .filter_map(|(language, level)| {
                let files = coverage.languages.get(language)?;
                let short = match level {
                    CoverageLevel::Syntax => 0,
                    CoverageLevel::Declared => files.syntax,
                    CoverageLevel::Semantic => files.syntax.saturating_add(files.declared),
                };
                (short > 0).then(|| (language.clone(), short))
            })
            .collect()
    }
}

impl Manifest {
    /// Whether a snapshot of this kind can be kept on a shelf.
    ///
    /// # Errors
    /// [`AnnouncementRefused`] with the first reason why not.
    pub fn check(&self, shelf: &Shelf) -> Result<(), AnnouncementRefused> {
        if self.inputs.repository != shelf.repository {
            return Err(AnnouncementRefused::Repository);
        }
        if self.inputs.facts != FactsVersion::CURRENT {
            return Err(AnnouncementRefused::FactsVersion(self.inputs.facts));
        }
        let mut packs = 0_u64;
        for (kind, summary) in &self.packs {
            packs = packs.saturating_add(summary.packs.into());
            match kind {
                PackKind::Facts | PackKind::Texts => {
                    return Err(AnnouncementRefused::AskedFor(*kind));
                }
                PackKind::Files if summary.rows > MOST_FILES => {
                    return Err(AnnouncementRefused::Files(summary.rows));
                }
                PackKind::Packages | PackKind::Interfaces if summary.packs > MOST_LISTED_PACKS => {
                    return Err(AnnouncementRefused::Listed(*kind));
                }
                PackKind::Files
                | PackKind::Packages
                | PackKind::Interfaces
                | PackKind::Witnesses
                | PackKind::Bindings
                | PackKind::Observations
                | PackKind::Gaps => {}
            }
        }
        if packs > MOST_PACKS.into() {
            return Err(AnnouncementRefused::Packs(packs));
        }
        if self.unread > u32::MAX.into() {
            return Err(AnnouncementRefused::Unread);
        }
        if !self.built_at.as_deref().is_none_or(looks_like_a_time) {
            return Err(AnnouncementRefused::BuiltAt);
        }
        Ok(())
    }

    /// Whether a pack is one of those that are sent, when so many rows of its kind come with it and
    /// came before it.
    pub fn announces(&self, kind: PackKind, place: u32, rows: u64) -> bool {
        let summary = self.packs.get(&kind);
        summary.is_some_and(|summary| place < summary.packs && rows <= summary.rows)
    }

    /// Compares the packs that arrived with those that were to come. `arrived` has the digest and the
    /// number of rows of each pack by its place.
    pub fn compare(&self, arrived: &Arrived) -> Faults {
        let mut faults = Faults::default();
        for (&kind, summary) in &self.packs {
            let none = BTreeMap::new();
            let packs = arrived.get(&kind).unwrap_or(&none);
            let mut is_whole = true;
            for place in (0..summary.packs).filter(|place| !packs.contains_key(place)) {
                is_whole = false;
                faults.add(Fault::Pack { kind, place });
            }
            if is_whole && PackSummary::of(packs.values().copied()) != *summary {
                faults.add(Fault::Packs { kind });
            }
        }
        faults
    }

    /// The digest of the snapshot: another one as soon as anything of it is another, what builds and
    /// reports say included. Only the time at which it was made says nothing.
    pub fn digest(&self) -> Digest {
        let mut digester = Digester::new();
        digester
            .part(self.inputs.identity().as_bytes())
            .number(self.unread)
            .number(self.texts.into());
        for (kind, summary) in &self.packs {
            digester
                .part(kind.name().as_bytes())
                .number(summary.packs.into())
                .number(summary.rows)
                .part(summary.digest.as_bytes());
        }
        digester.finish()
    }

    /// The name of the snapshot as one generation of a target. Each generation has its own, since a
    /// reader tells of which one its answers are.
    pub fn generation(&self, target: &Target, number: u64) -> Digest {
        let (kind, branch) = match target {
            Target::Branch(branch) => ("branch", branch),
            Target::BaseOf(branch) => ("base_of", branch),
        };
        let mut digester = Digester::new();
        digester
            .part(self.digest().as_bytes())
            .part(kind.as_bytes())
            .part(branch.as_bytes())
            .number(number);
        digester.finish()
    }
}

impl NewPublication {
    /// Whether it can be begun on a shelf.
    ///
    /// # Errors
    /// [`AnnouncementRefused`] with the first reason why not.
    pub fn check(&self, shelf: &Shelf) -> Result<(), AnnouncementRefused> {
        self.manifest.check(shelf)?;
        if !self.target.is_named() {
            return Err(AnnouncementRefused::Target);
        }
        match serde_json::to_string(self) {
            Ok(text) if text.len() <= MOST_ANNOUNCED_BYTES => Ok(()),
            Ok(_) | Err(_) => Err(AnnouncementRefused::TooLong),
        }
    }

    /// The digest by which the same publication is known when it is begun once more.
    ///
    /// # Errors
    /// [`EncodeError`] when a part of it cannot be written as JSON.
    pub fn content(&self) -> Result<Digest, EncodeError> {
        let Self {
            target,
            base,
            replaces,
            out_of_order,
            requirements,
            manifest,
        } = self;
        let said = (target, base, replaces, out_of_order, requirements);
        let mut digester = Digester::new();
        digester
            .part(&serde_json::to_vec(&said)?)
            .part(manifest.digest().as_bytes());
        Ok(digester.finish())
    }
}

/// Whether a text has only what stands in a time of RFC 3339.
fn looks_like_a_time(text: &str) -> bool {
    let stands_in_one =
        |byte: u8| byte.is_ascii_digit() || matches!(byte, b'-' | b':' | b'.' | b'+' | b'T' | b'Z');
    !text.is_empty() && text.len() <= MOST_TIME_BYTES && text.bytes().all(stands_in_one)
}
