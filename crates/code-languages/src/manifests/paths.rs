//! Paths as manifests write them.

use yw_code_model::names::{Directory, RelativePath};

/// The directory that a path in a manifest leads to; none when it leads out of the repository.
pub(super) fn resolved(directory: &Directory, path: &str) -> Option<Directory> {
    let own = directory.path().into_iter().flat_map(RelativePath::parts);
    let mut parts: Vec<&str> = own.collect();
    if path.starts_with('/') {
        return None;
    }
    for part in path.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Directory::try_from(parts.join("/")).ok()
}

/// A file in a directory.
pub(super) fn child(directory: &Directory, file_name: &str) -> Option<RelativePath> {
    resolved(directory, file_name)?.path().cloned()
}

/// The directories around one, the nearest first.
pub(super) fn above(directory: &Directory) -> impl Iterator<Item = Directory> + use<> {
    std::iter::successors(directory.path().map(RelativePath::directory), |above| {
        above.path().map(RelativePath::directory)
    })
}
