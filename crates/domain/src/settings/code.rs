//! What a repository's settings say of its published code graph, validated and written back.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use super::SettingsError;
use super::document::CodeDocument;
use crate::handle::Handle;
use crate::radar::BranchName;
use crate::repo::RepoId;

/// How many generations of a target are kept, unless the settings say.
const DEFAULT_KEEP: u32 = 5;

const KEEP_RANGE: RangeInclusive<u32> = 1..=50;

/// Who reads the published code graph of a repository, and what is kept of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeSettings {
    /// The members who read it; `None` when every member does. An empty set is nobody.
    pub readers: Option<BTreeSet<Handle>>,
    /// Whether texts of the source are kept and shown beside the graph.
    pub texts: bool,
    /// How many generations of each target are kept.
    pub keep: u32,
    /// The default branch, which a question that names no branch is about; `None` leaves it to what
    /// is known of the repository.
    pub branch: Option<BranchName>,
}

impl Default for CodeSettings {
    fn default() -> Self {
        Self {
            readers: None,
            texts: false,
            keep: DEFAULT_KEEP,
            branch: None,
        }
    }
}

impl CodeSettings {
    /// Whether the member of this handle reads the graph.
    pub fn is_read_by(&self, member: &Handle) -> bool {
        self.readers
            .as_ref()
            .is_none_or(|readers| readers.contains(member))
    }
}

/// Validates what is written of the graph of `repo`, taking the defaults for what is not written.
pub(super) fn parse_code(
    repo: &RepoId,
    document: Option<&CodeDocument>,
) -> Result<CodeSettings, SettingsError> {
    let Some(document) = document else {
        return Ok(CodeSettings::default());
    };
    let readers = document
        .readers
        .as_ref()
        .map(|readers| {
            readers
                .iter()
                .map(|text| {
                    Handle::parse(text).map_err(|_| SettingsError::CodeReader {
                        repo: repo.clone(),
                        text: text.clone(),
                    })
                })
                .collect::<Result<BTreeSet<Handle>, _>>()
        })
        .transpose()?;
    let keep = document.keep.unwrap_or(DEFAULT_KEEP);
    if !KEEP_RANGE.contains(&keep) {
        return Err(SettingsError::CodeKeepOutOfRange { repo: repo.clone() });
    }
    let branch = document
        .branch
        .as_deref()
        .map(|text| {
            BranchName::parse(text).map_err(|error| SettingsError::CodeBranch {
                repo: repo.clone(),
                error,
            })
        })
        .transpose()?;
    Ok(CodeSettings {
        readers,
        texts: document.texts.unwrap_or(false),
        keep,
        branch,
    })
}

/// What is said of the graph written back: only what is not the default, and nothing when all is.
pub(super) fn code_document(code: &CodeSettings) -> Option<CodeDocument> {
    (*code != CodeSettings::default()).then(|| CodeDocument {
        readers: code
            .readers
            .as_ref()
            .map(|readers| readers.iter().map(ToString::to_string).collect()),
        texts: code.texts.then_some(true),
        keep: (code.keep != DEFAULT_KEEP).then_some(code.keep),
        branch: code.branch.as_ref().map(ToString::to_string),
    })
}
