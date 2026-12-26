//! The template a repository has for the text of its pull requests, as the commit a run's work goes
//! from holds it.

use std::path::Path;

use yw_domain::commit::CommitSha;

use crate::changes::printed;
use crate::trees::TreeError;

/// The longest template an agent is given, in bytes.
const LONGEST: usize = 16 * 1024;

/// The template of the repository of `checkout` at `base`, where the forge looks for one: in
/// `.github`, then beside the code, then in `docs`. `None` when there is none, or one that is no
/// text or too long to fill.
///
/// # Errors
/// [`TreeError`] when git cannot say what the commit holds.
pub(crate) fn pull_request_template(
    checkout: &Path,
    base: &CommitSha,
) -> Result<Option<String>, TreeError> {
    let folders = [
        "-z",
        "--full-tree",
        base.as_str(),
        ".github/",
        "./",
        "docs/",
    ];
    let listed = printed(checkout, "ls-tree", &folders)?;
    let Some(blob) = template_in(&String::from_utf8_lossy(&listed)) else {
        return Ok(None);
    };
    let text = printed(checkout, "cat-file", &["blob", &blob])?;
    Ok(Some(text)
        .filter(|text| text.len() <= LONGEST)
        .and_then(|text| String::from_utf8(text).ok())
        .filter(|text| !text.trim().is_empty()))
}

/// The object that holds the template among what `git ls-tree -z` listed.
fn template_in(listed: &str) -> Option<String> {
    let found: Vec<(&str, &str)> = listed
        .split_terminator('\0')
        .filter_map(|entry| {
            let (about, path) = entry.split_once('\t')?;
            let mut about = about.split(' ');
            let is_file = about.next()?.starts_with("100") && about.next()? == "blob";
            let object = about.next()?;
            is_file.then_some((object, path))
        })
        .collect();
    [".github/", "", "docs/"].iter().find_map(|folder| {
        found
            .iter()
            .find(|(_, path)| {
                path.strip_prefix(folder)
                    .is_some_and(|name| name.eq_ignore_ascii_case("pull_request_template.md"))
            })
            .map(|(object, _)| (*object).to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_template_is_the_one_the_forge_would_take() {
        let entry =
            |mode: &str, object: &str, path: &str| format!("{mode} blob {object}\t{path}\0");
        let file = |object: &str, path: &str| entry("100644", object, path);
        let docs = file("d0c5", "docs/pull_request_template.md");
        let root = file("4007", "PULL_REQUEST_TEMPLATE.md");
        let forge = file("9174", ".github/PULL_REQUEST_TEMPLATE.md");
        for (listed, found) in [
            (format!("{docs}{root}{forge}"), Some("9174")),
            (format!("{docs}{root}"), Some("4007")),
            (docs, Some("d0c5")),
            (file("aaaa", "README.md"), None),
            (entry("120000", "11ec", "PULL_REQUEST_TEMPLATE.md"), None),
        ] {
            assert_eq!(template_in(&listed).as_deref(), found, "{listed:?}");
        }
    }
}
