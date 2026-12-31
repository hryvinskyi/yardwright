//! Finds what can be called, whatever it is made as.

use std::path::Path;

use yw_extension::{ExtensionId, ExtensionVersion, Operation, SettingsSchema};

use crate::hosted::Host;
use crate::installed::{Installed, NotInstalled};
use crate::outside::Barred;

/// What it knows of a host, which runs modules and has checks of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finder {
    /// The host. None when it is not known where it lies: then only programs can be called.
    pub host: Option<Host>,
    /// What the identifiers of its own checks begin with. Nothing else may have such a one.
    pub own: &'static str,
    /// Its own checks.
    pub built_in: Vec<BuiltIn>,
}

/// A check that is built into the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltIn {
    /// What it is.
    pub id: ExtensionId,
    /// Its version. A check that judges otherwise than before has another one.
    pub version: ExtensionVersion,
    /// The settings that it takes.
    pub settings: SettingsSchema,
}

impl Finder {
    /// What the manifest at `path` is of, a program or a module, which does each of the `operations`, when
    /// its files lie outside the `barred` folders. Nothing is started.
    ///
    /// # Errors
    /// [`NotInstalled`] with what is in the way.
    pub fn find(
        &self,
        path: &Path,
        operations: &[Operation],
        barred: &Barred,
    ) -> Result<Installed, NotInstalled> {
        let found = Installed::found(path, operations, barred, self.host.as_ref())?;
        if self.is_own(found.id()) {
            return Err(NotInstalled::OwnId(self.own));
        }
        Ok(found)
    }

    /// The check of the host that goes by this `id`, when the host lies outside the `barred` folders.
    ///
    /// # Errors
    /// [`NotInstalled`] when the host has none, or cannot be used.
    pub fn built_in(&self, id: &ExtensionId, barred: &Barred) -> Result<Installed, NotInstalled> {
        let check = self.built_in.iter().find(|check| check.id == *id);
        let all = || self.built_in.iter().map(|check| check.id.to_string());
        let check = check.ok_or_else(|| NotInstalled::NotBuiltIn(all().collect()))?;
        Installed::built_in(check, self.host.as_ref(), barred)
    }

    /// Whether `id` can only be of one of its own checks.
    pub fn is_own(&self, id: &ExtensionId) -> bool {
        id.as_str().starts_with(self.own)
    }
}

#[cfg(test)]
#[path = "finder_tests.rs"]
mod tests;
