//! The files that Git lists for a view.

#[cfg(test)]
#[path = "listing_tests.rs"]
mod tests;

use yw_code_model::names::RelativePath;

use super::{Repo, output, output_and_warnings};
use crate::error::{Error, Result};
use crate::view::Fixed;

/// A file as Git lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    /// Its path; none when it cannot be told in text, or leads somewhere else than to a file.
    pub(crate) path: Option<RelativePath>,
    pub(crate) stands: Stands,
}

/// Where the text of a file is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Stands {
    /// In the object of this name.
    Object(String),
    /// On the disk, if it still does.
    Disk,
    /// Nowhere: it is a link or another repository.
    Nowhere,
}

/// Whether the working tree has a file at this path that Git tracks or does not ignore.
pub(crate) fn is_listed(repo: &Repo, path: &RelativePath) -> Result<bool> {
    let listed = output(
        &repo.root,
        &[
            "--literal-pathspecs",
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
            path.as_str(),
        ],
    )?;
    Ok(!listed.is_empty())
}

/// What Git lists of a view.
#[derive(Debug, Default)]
pub(crate) struct Listed {
    pub(crate) files: Vec<Place>,
    /// The directories of the working tree that Git could not open. It says nothing of the files in them
    /// that it does not track.
    pub(crate) closed: Vec<RelativePath>,
}

/// The files of a view. One with several sides of a merge is listed for each side.
pub(crate) fn files(repo: &Repo, view: &Fixed) -> Result<Vec<Place>> {
    Ok(list(repo, view)?.files)
}

/// The files of a view, and the directories that may hold others.
pub(crate) fn list(repo: &Repo, view: &Fixed) -> Result<Listed> {
    let mut closed = Vec::new();
    let listed = match view {
        Fixed::Working => {
            let (listed, warnings) = output_and_warnings(
                &repo.root,
                &[
                    "ls-files",
                    "-z",
                    "--cached",
                    "--others",
                    "--exclude-standard",
                    "--full-name",
                ],
            )?;
            closed.extend(closed_directories(&warnings));
            listed
        }
        Fixed::Staged => output(&repo.root, &["ls-files", "-z", "--stage", "--full-name"])?,
        Fixed::Revision(revision) => output(
            &repo.root,
            &["ls-tree", "-rz", "--full-tree", revision.as_str()],
        )?,
    };
    let files = listed
        .split(|byte| *byte == 0)
        .filter(|row| !row.is_empty())
        .map(|row| match view {
            // Of another repository that stands in this one Git tells the directory, with a slash.
            Fixed::Working => Ok(match row.strip_suffix(b"/") {
                Some(directory) => Place {
                    path: path(directory),
                    stands: Stands::Nowhere,
                },
                None => Place {
                    path: path(row),
                    stands: Stands::Disk,
                },
            }),
            // `mode object stage`, a tab and the path.
            Fixed::Staged => with_object(row, |fields| match fields {
                [mode, object, "0"] => Ok((mode, object)),
                [_, _, _] => Err(Error::Unmerged),
                _ => Err(Error::Git),
            }),
            // `mode kind object`, a tab and the path.
            Fixed::Revision(_) => with_object(row, |fields| match fields {
                [mode, _, object] => Ok((mode, object)),
                _ => Err(Error::Git),
            }),
        })
        .collect::<Result<_>>()?;
    Ok(Listed { files, closed })
}

/// The directories that Git could not open, by its warnings.
pub(super) fn closed_directories(warnings: &str) -> impl Iterator<Item = RelativePath> {
    warnings.lines().filter_map(closed_directory)
}

/// The directory that a warning of Git says it could not open. One that is gone by now holds nothing.
fn closed_directory(warning: &str) -> Option<RelativePath> {
    let told = warning.strip_prefix("warning: could not open directory '")?;
    let (directory, why) = told.rsplit_once("': ")?;
    let is_gone = why == "No such file or directory";
    path(directory.trim_end_matches('/').as_bytes()).filter(|_| !is_gone)
}

fn path(bytes: &[u8]) -> Option<RelativePath> {
    RelativePath::parse(std::str::from_utf8(bytes).ok()?).ok()
}

/// A row with a header, of which `read` takes the mode and the name of the object.
fn with_object(
    row: &[u8],
    read: impl for<'f> Fn(&[&'f str]) -> Result<(&'f str, &'f str)>,
) -> Result<Place> {
    let tab = row.iter().position(|byte| *byte == b'\t');
    let (header, rest) = tab
        .and_then(|at| row.split_at_checked(at))
        .ok_or(Error::Git)?;
    let header = std::str::from_utf8(header).map_err(|_| Error::Git)?;
    let fields: Vec<_> = header.split(' ').collect();
    let (mode, object) = read(&fields)?;
    let stands = if mode.starts_with("100") {
        Stands::Object(object.to_owned())
    } else {
        Stands::Nowhere
    };
    Ok(Place {
        path: rest.get(1..).and_then(path),
        stands,
    })
}
