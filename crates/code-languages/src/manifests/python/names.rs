//! The names of distributions, and the names by which code imports them.

/// The name under which an index keeps a distribution: in lowercase, with one `-` in the place of
/// each run of `-`, `_` and `.`.
pub(super) fn normalized(name: &str) -> String {
    let parts = name.split(['-', '_', '.']).filter(|part| !part.is_empty());
    parts.collect::<Vec<_>>().join("-").to_ascii_lowercase()
}

/// How the modules of a distribution begin, when that is not simply its name: in lowercase, with
/// `_` in the place of `-`. A distribution that is imported under a name of its own is not guessed.
pub(super) fn imported_as(name: &str) -> Vec<Vec<String>> {
    let spelled = name.to_ascii_lowercase().replace('-', "_");
    let segments: Vec<String> = spelled.split('.').map(str::to_owned).collect();
    if segments == [name] {
        return Vec::new();
    }
    vec![segments]
}
