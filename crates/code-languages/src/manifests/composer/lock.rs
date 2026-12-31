//! What a lock file holds of each package.

use std::collections::HashMap;

use super::namespaces::namespaces;
use crate::manifests::manifest::Manifest;

/// The packages of a lock file, by name.
pub(super) struct Lock(HashMap<String, Locked>);

/// A package as it was chosen.
pub(super) struct Locked {
    pub(super) version: Option<String>,
    pub(super) namespaces: Vec<Vec<String>>,
}

impl Lock {
    pub(super) fn of(manifest: &Manifest<'_>) -> Self {
        let lists = ["packages", "packages-dev"];
        let lists = lists.iter().filter_map(|list| manifest.root().get(list));
        let packages = lists.flat_map(|list| list.values());
        let packages = packages.filter_map(|own| {
            let locked = Locked {
                version: own
                    .get("version")
                    .and_then(|own| Some(own.text()?.to_owned())),
                namespaces: namespaces(own.get("autoload")),
            };
            Some((own.get("name")?.text()?.to_owned(), locked))
        });
        Self(packages.collect())
    }

    pub(super) fn package(&self, name: &str) -> Option<&Locked> {
        self.0.get(name)
    }
}
