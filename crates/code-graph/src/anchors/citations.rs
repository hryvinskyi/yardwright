//! The citations as they are handed over.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};
use yw_code_model::names::RelativePath;
use yw_code_model::selection::{Exclusion, exclusion};

use crate::error::{Error, Result};

const MOST_ANCHORS: usize = 4096;
const MOST_LIST_BYTES: u64 = 2 * 1024 * 1024;
const MOST_NAME_BYTES: usize = 1024;

/// Which part of a function a text cites.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    /// What its callers depend on.
    Signature,
    /// All of it.
    Definition,
}

/// A citation of a function.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    /// What the text calls the citation.
    pub id: String,
    /// The file, from the root of the checkout.
    pub path: String,
    /// The function, or `Type::method`.
    pub symbol: String,
    /// The part of it.
    pub part: Part,
}

/// Where citations of one function stand in their list, and which part of it each cites.
type Cited = Vec<(usize, Part)>;

/// The citations by the file and the function.
pub(super) struct Citations<'a> {
    pub(super) by_file: BTreeMap<RelativePath, BTreeMap<&'a str, Cited>>,
    pub(super) count: usize,
}

impl Anchor {
    /// Reads a list of citations, written as JSON.
    ///
    /// # Errors
    /// [`Error::Anchors`] when the file holds no such list, and [`Error::Io`] when it cannot be read.
    pub fn read(path: &Path) -> Result<Vec<Self>> {
        let mut bytes = Vec::new();
        File::open(path)?
            .take(MOST_LIST_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if u64::try_from(bytes.len()).map_or(true, |length| length > MOST_LIST_BYTES) {
            return Err(Error::Anchors);
        }
        serde_json::from_slice(&bytes).map_err(|_| Error::Anchors)
    }
}

impl<'a> Citations<'a> {
    pub(super) fn of(anchors: &'a [Anchor]) -> Result<Self> {
        if anchors.is_empty() || anchors.len() > MOST_ANCHORS {
            return Err(Error::Anchors);
        }
        let is_name = |name: &str| {
            !name.trim().is_empty()
                && name.len() <= MOST_NAME_BYTES
                && !name.chars().any(char::is_control)
        };
        let mut by_file: BTreeMap<_, BTreeMap<_, Cited>> = BTreeMap::new();
        for (at, anchor) in anchors.iter().enumerate() {
            let path = RelativePath::parse(&anchor.path).map_err(|_| Error::Anchors)?;
            // A file that may hold a secret is told of with its reason, and never read. What else no
            // view can hold is a mistake in the list.
            let is_possible = match exclusion(&path, true) {
                None | Some(Exclusion::Secret) => true,
                Some(Exclusion::Directory | Exclusion::Name | Exclusion::NotAFile) => false,
            };
            if !is_possible || !is_name(&anchor.id) || !is_name(&anchor.symbol) {
                return Err(Error::Anchors);
            }
            by_file
                .entry(path)
                .or_default()
                .entry(anchor.symbol.as_str())
                .or_default()
                .push((at, anchor.part));
        }
        Ok(Self {
            by_file,
            count: anchors.len(),
        })
    }
}
