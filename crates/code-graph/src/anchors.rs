//! Whether the code that a text cites is still what it was. Nothing is kept of the question, and no
//! text is changed.

mod citations;
mod evidence;

pub use citations::{Anchor, Part};
pub use evidence::Evidence;

use serde::Serialize;
use yw_code_model::digest::Digest;
use yw_code_model::snapshot::{Layer, Revision};

use crate::error::{Error, Result};
use crate::graph::Graph;
use crate::source::Files;
use crate::view::{Fixed, View};
use citations::Citations;
use evidence::evidence;

/// What became of the code that a text cites.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// It says the same. Its formatting, its comments and its place in the file may differ.
    Unchanged,
    /// It says something else.
    Changed,
    /// It was there and is not any more.
    Missing,
    /// It could not be compared.
    Uncertain,
}

/// One citation with its verdict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnchorCheck {
    /// The citation.
    pub reference: Anchor,
    /// What became of the code.
    pub verdict: Verdict,
    /// The code in the commit.
    pub before: Evidence,
    /// The code in the view.
    pub after: Evidence,
}

/// The files that citations were looked for in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Examined {
    /// The commit. Under a staged or a working layer it is the one the changes lie on.
    pub revision: Revision,
    /// Which files over that commit.
    pub layer: Layer,
    /// A digest that is another one whenever one of the files may have changed.
    pub files: Digest,
}

/// The verdicts on a list of citations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnchorReport {
    /// The files that the citations were made of.
    pub base: Examined,
    /// The files that they are compared with.
    pub current: Examined,
    /// The citations in the order in which they were given.
    pub checks: Vec<AnchorCheck>,
    /// Whether every one of them is unchanged.
    pub all_unchanged: bool,
}

impl Graph {
    /// Compares the functions that a text cites in a commit with those of a view. Nothing is written.
    ///
    /// # Errors
    /// [`Error::Anchors`] when the list is empty, too long or names what is no file here, and
    /// [`Error::Moved`] when the files changed meanwhile.
    pub fn check_anchors(
        &self,
        base: &str,
        view: &View,
        anchors: &[Anchor],
    ) -> Result<AnchorReport> {
        let citations = Citations::of(anchors)?;
        let revision = self.repo.revision(base)?;
        let (before, after) = (Fixed::Revision(revision.clone()), self.fix(view)?);
        let read = |view| {
            self.with_programs(|| {
                let files = self.files(view)?;
                let _turn = self.programs.look_at(&files);
                let found = evidence(&files, &self.languages, &citations)?;
                Ok((files, found))
            })
        };
        let (before, of_before) = read(&before)?;
        let (after, of_after) = read(&after)?;
        if self.repo.revision(base)? != revision || !after.are_still()? {
            return Err(Error::Moved);
        }
        let checks: Vec<_> = anchors
            .iter()
            .zip(of_before.into_iter().zip(of_after))
            .map(|(reference, (before, after))| AnchorCheck {
                reference: reference.clone(),
                verdict: compare(&before, &after),
                before,
                after,
            })
            .collect();
        Ok(AnchorReport {
            base: examined(&before),
            current: examined(&after),
            all_unchanged: checks.iter().all(|one| one.verdict == Verdict::Unchanged),
            checks,
        })
    }
}

fn examined(files: &Files<'_>) -> Examined {
    let selection = files.selection();
    Examined {
        revision: selection.revision.clone(),
        layer: files.layer(),
        files: selection.digest(),
    }
}

fn compare(before: &Evidence, after: &Evidence) -> Verdict {
    match (before, after) {
        (Evidence::Matched { sha256: old, .. }, Evidence::Matched { sha256: new, .. }) => {
            if old == new {
                Verdict::Unchanged
            } else {
                Verdict::Changed
            }
        }
        (Evidence::Matched { .. }, Evidence::Missing { .. }) => Verdict::Missing,
        (Evidence::Missing { .. } | Evidence::Uncertain { .. }, _)
        | (Evidence::Matched { .. }, Evidence::Uncertain { .. }) => Verdict::Uncertain,
    }
}
