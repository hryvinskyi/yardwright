//! Which packages of the repository the code of a package may name.

use std::collections::BTreeSet;

use yw_code_model::names::Directory;
use yw_code_model::packages::Package;
use yw_code_model::reader::{DeclarationRow, GraphReader};

use crate::error::EngineError;
use crate::evaluation::{Evaluation, Spot};
use crate::packages::own_packages;

impl<R: GraphReader + ?Sized> Evaluation<'_, R> {
    /// Whether the code at a place may bring a declaration in: its package is that of the
    /// declaration, or is built from it, be it through others, which may pass the declaration on.
    /// Where a manifest is not here, nothing speaks against it.
    pub fn may_bring_in(&self, row: &DeclarationRow, at: &Spot) -> Result<bool, EngineError> {
        if at.file.id == row.file.id {
            return Ok(true);
        }
        let packages = self.lookups.packages()?;
        let holding = own_packages(&packages, &row.file.path);
        let mut is_known = false;
        for asking in own_packages(&packages, &at.file.path) {
            let mut holding = holding
                .iter()
                .filter(|one| one.ecosystem == asking.ecosystem)
                .peekable();
            if holding.peek().is_none() {
                continue;
            }
            is_known = true;
            let reached = self.lookups.reached_by(asking)?;
            if holding.any(|one| reached.contains(&one.directory)) {
                return Ok(true);
            }
        }
        Ok(!is_known)
    }
}

/// The directories of the packages here that a package is built from, directly or through others, its
/// own among them. A build may take a package of the repository also where the manifest names no
/// directory, so the name is enough.
pub(crate) fn reached_from(packages: &[Package], start: &Package) -> BTreeSet<Directory> {
    let mut reached = BTreeSet::new();
    let mut waiting = vec![&start.directory];
    while let Some(directory) = waiting.pop() {
        if !reached.insert(directory.clone()) {
            continue;
        }
        let here = || {
            packages
                .iter()
                .filter(|one| one.ecosystem == start.ecosystem)
        };
        let entries = here()
            .filter(|one| one.directory == *directory)
            .flat_map(|one| &one.dependencies);
        for entry in entries {
            match &entry.local {
                Some(local) => waiting.push(local),
                None => waiting.extend(
                    here()
                        .filter(|one| one.name == entry.name)
                        .map(|one| &one.directory),
                ),
            }
        }
    }
    reached
}
