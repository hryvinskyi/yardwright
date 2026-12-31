//! What local files lie on, for what builds and reports said of it: the commit under them, or the
//! snapshot that was restored.

use std::collections::BTreeSet;

use yw_code_engine::{EngineError, OverBase, Unheld};
use yw_code_model::names::RelativePath;
use yw_code_model::reader::CoverageLevel;
use yw_code_store::{CoveredAt, Reader};

use crate::error::{Error, Result};
use crate::graph::Graph;
use crate::selection::Limit;
use crate::source::Files;
use crate::view::Fixed;

/// A commit of which somebody said something.
pub(crate) struct Base {
    reader: Reader,
    unheld: Unheld,
    is_restored: bool,
}

/// The commit that the files of a view lie on; none for a commit itself.
pub(crate) fn commit_under(view: &Fixed, files: &Files<'_>) -> Option<Fixed> {
    match view {
        Fixed::Working | Fixed::Staged => Some(Fixed::Revision(files.selection().revision.clone())),
        Fixed::Revision(_) => None,
    }
}

/// What was said of a commit, without what differs in the local files that lie on it.
struct Ground {
    commit: Fixed,
    reader: Reader,
    is_restored: bool,
}

impl Graph {
    /// What the files of a view lie on; none for a commit itself, and none when neither a build nor a
    /// report nor a program spoke of it.
    pub(crate) fn base_of(&self, view: &Fixed, files: &Files<'_>) -> Result<Option<Base>> {
        let Some(ground) = self.spoken_ground(view, files)? else {
            return Ok(None);
        };
        Ok(Some(Base {
            reader: ground.reader,
            unheld: unheld(&self.files(&ground.commit)?, files)?,
            is_restored: ground.is_restored,
        }))
    }

    /// Whether what a team published is what counts for these local files.
    pub(crate) fn is_on_restored(&self, view: &Fixed, files: &Files<'_>) -> Result<bool> {
        let ground = self.spoken_ground(view, files)?;
        Ok(ground.is_some_and(|ground| ground.is_restored))
    }

    /// What a build or a report told this machine of the commit under local files comes before what a
    /// team published of an earlier one. A program speaks of the few places that it was asked about, so
    /// that its word alone does not stand before a published build.
    fn spoken_ground(&self, view: &Fixed, files: &Files<'_>) -> Result<Option<Ground>> {
        let Some(commit) = commit_under(view, files) else {
            return Ok(None);
        };
        let own = self.kept_reader(&commit)?.map(|reader| Ground {
            commit,
            reader,
            is_restored: false,
        });
        let is_built = match &own {
            Some(own) => own.reader.is_built().map_err(EngineError::from)?,
            None => false,
        };
        if is_built {
            return Ok(own);
        }
        let restored = self.ground_of(view)?.map(|(published, reader)| Ground {
            commit: Fixed::Revision(published.version.revision),
            reader,
            is_restored: true,
        });
        for ground in [restored, own].into_iter().flatten() {
            if ground.reader.is_spoken_of().map_err(EngineError::from)? {
                return Ok(Some(ground));
            }
        }
        Ok(None)
    }
}

impl Base {
    pub(crate) const fn reader(&self) -> &Reader {
        &self.reader
    }

    /// Whether a team published it, and this machine did not read it.
    pub(crate) const fn is_restored(&self) -> bool {
        self.is_restored
    }
}

/// A view with what was said of the commit under it.
pub(crate) fn over<'a>(reader: &'a Reader, base: Option<&'a Base>) -> OverBase<'a, Reader> {
    match base {
        Some(base) => OverBase::new(reader, &base.reader, base.unheld.clone()),
        None => OverBase::alone(reader),
    }
}

/// How well each file of a view is covered. What a build bound in the commit counts for local files
/// as long as it is proven for them.
pub(crate) fn levels(reader: &Reader, base: Option<&Base>) -> Result<Vec<CoveredAt>> {
    let mut levels = reader.levels().map_err(EngineError::from)?;
    let Some(base) = base else {
        return Ok(levels);
    };
    let bound = base.reader.levels().map_err(EngineError::from)?;
    let bound = bound
        .into_iter()
        .filter(|file| file.level == CoverageLevel::Semantic);
    let bound: BTreeSet<RelativePath> = bound.map(|file| file.path).collect();
    let over = over(reader, Some(base));
    for file in &mut levels {
        if bound.contains(&file.path) && over.holds(&file.path).map_err(EngineError::from)? {
            file.level = CoverageLevel::Semantic;
        }
    }
    Ok(levels)
}

/// Whether a file has the same text in two views. It has not when one of them cannot tell its text, or
/// when it was written since the view was listed.
pub(crate) fn have_same_text(views: (&Files<'_>, &Files<'_>), path: &RelativePath) -> Result<bool> {
    match are_alike(views, path) {
        Err(Error::Moved) => Ok(false),
        compared => compared,
    }
}

fn are_alike((one, other): (&Files<'_>, &Files<'_>), path: &RelativePath) -> Result<bool> {
    let selections = (one.selection(), other.selection());
    let large = (selections.0.large.get(path), selections.1.large.get(path));
    if let (Some(old), Some(new)) = large {
        return Ok(old.size == new.size && one.large_text(path)? == other.large_text(path)?);
    }
    let are_read = selections.0.files.contains_key(path) && selections.1.files.contains_key(path);
    Ok(are_read && one.text(path)? == other.text(path)?)
}

/// What is other in the files of a view than in those of the commit, and stands in no graph.
fn unheld(before: &Files<'_>, now: &Files<'_>) -> Result<Unheld> {
    let mut unheld = Unheld::default();
    let (old, new) = (before.selection(), now.selection());
    let manifests = |files: &Files<'_>| -> BTreeSet<RelativePath> {
        let files = files.selection().files.iter();
        files
            .filter(|(_, chosen)| chosen.is_manifest)
            .map(|(path, _)| path.clone())
            .collect()
    };
    let named = manifests(before);
    unheld.manifests = named != manifests(now);
    for path in &named {
        if unheld.manifests {
            break;
        }
        unheld.manifests = !have_same_text((before, now), path)?;
    }
    let paths: BTreeSet<&RelativePath> = old.large.keys().chain(new.large.keys()).collect();
    for path in paths {
        if have_same_text((before, now), path)? {
            continue;
        }
        let limits = [old, new].map(|files| files.large.get(path).map(|large| large.limit));
        if limits.contains(&Some(Limit::Manifest)) {
            unheld.manifests = true;
        }
        if limits.contains(&Some(Limit::Source)) || limits.contains(&Some(Limit::Document)) {
            unheld.files.push(path.clone());
        }
    }
    // What stands in one that may not be opened is not known to be the same.
    unheld.files.extend(new.closed().cloned());
    Ok(unheld)
}
