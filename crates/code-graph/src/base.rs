//! The commit that local files lie on, for what builds and reports said of it.

use std::collections::BTreeSet;

use yw_code_engine::{EngineError, OverBase, Unheld};
use yw_code_model::names::RelativePath;
use yw_code_model::reader::CoverageLevel;
use yw_code_store::{CoveredAt, Reader, StoreError};

use crate::error::Result;
use crate::graph::Graph;
use crate::selection::Limit;
use crate::source::Files;
use crate::view::Fixed;

/// A commit of which somebody said something.
pub(crate) struct Base {
    reader: Reader,
    unheld: Unheld,
}

impl Graph {
    /// The commit that the files of a view lie on; none for a commit itself, and none when neither a
    /// build nor a report spoke of it.
    pub(crate) fn base_of(&self, view: &Fixed, files: &Files<'_>) -> Result<Option<Base>> {
        match view {
            Fixed::Working | Fixed::Staged => {}
            Fixed::Revision(_) => return Ok(None),
        }
        let base = Fixed::Revision(files.selection().revision.clone());
        let Some(store) = self.cache().kept()? else {
            return Ok(None);
        };
        let reader = match store.reader(&self.key(&base)) {
            Ok(reader) => reader,
            Err(StoreError::NoView) => return Ok(None),
            Err(error) => return Err(self.cache().failed(error)),
        };
        if !reader.is_spoken_of().map_err(EngineError::from)? {
            return Ok(None);
        }
        let unheld = unheld(&self.files(&base)?, files)?;
        Ok(Some(Base { reader, unheld }))
    }
}

impl Base {
    pub(crate) const fn reader(&self) -> &Reader {
        &self.reader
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
        unheld.manifests = before.text(path)? != now.text(path)?;
    }
    let paths: BTreeSet<&RelativePath> = old.large.keys().chain(new.large.keys()).collect();
    for path in paths {
        let is_same = match (old.large.get(path), new.large.get(path)) {
            (Some(one), Some(other)) => {
                one.size == other.size && before.large_text(path)? == now.large_text(path)?
            }
            _ => false,
        };
        if is_same {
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
    Ok(unheld)
}
