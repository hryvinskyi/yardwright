//! The namespaces that a manifest speaks of.

use crate::manifests::json::Json;

/// The namespaces that the code of a package begins with, by the entry that says how it is loaded.
pub(super) fn namespaces(autoload: Option<&Json<'_>>) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    for standard in ["psr-4", "psr-0"] {
        let own = autoload.and_then(|autoload| autoload.get(standard));
        for entry in own.map(Json::entries).unwrap_or_default() {
            // Without a sign for namespaces it is the beginning of the names of classes.
            let space = namespace(entry.key());
            if entry.key().ends_with('\\') && !space.is_empty() && !found.contains(&space) {
                found.push(space);
            }
        }
    }
    found
}

pub(super) fn namespace(text: &str) -> Vec<String> {
    let parts = text.split('\\').filter(|part| !part.is_empty());
    parts.map(str::to_owned).collect()
}
