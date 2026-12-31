//! Which repository a text names: its id, or the end of the path of its remote.

#[cfg(test)]
#[path = "repository_tests.rs"]
mod tests;

use yw_client::api::{CodeCatalogue, CodeRepository};
use yw_domain::repo::{RemoteUrl, RepoId};
use yw_domain::settings::ProjectSettings;
use yw_secret::model::shown;

use crate::failure::Failure;

/// The repository that a text names among those whose graph the caller reads.
///
/// # Errors
/// A [`Failure`] when it fits none of them, or several.
pub fn read_as<'c>(
    text: &str,
    catalogue: &'c CodeCatalogue,
    settings: &ProjectSettings,
) -> Result<&'c CodeRepository, Failure> {
    let readable = catalogue.repositories.iter().filter(|one| one.readable);
    one_of(text, readable, settings)
}

/// The repository that a text names among those of which the caller reads or publishes something.
///
/// # Errors
/// A [`Failure`] when it fits none of them, or several.
pub fn known_as<'c>(
    text: &str,
    catalogue: &'c CodeCatalogue,
    settings: &ProjectSettings,
) -> Result<&'c CodeRepository, Failure> {
    one_of(text, catalogue.repositories.iter(), settings)
}

fn one_of<'c>(
    text: &str,
    repositories: impl Iterator<Item = &'c CodeRepository>,
    settings: &ProjectSettings,
) -> Result<&'c CodeRepository, Failure> {
    let known: Vec<_> = repositories.collect();
    if let Some(named) = known.iter().find(|one| one.repository.as_str() == text) {
        return Ok(*named);
    }
    let remote = |id: &RepoId| {
        let spec = settings.repos().iter().find(|spec| spec.id == *id)?;
        spec.remote.as_ref()
    };
    let fits = known
        .iter()
        .filter(|one| remote(&one.repository).is_some_and(|remote| ends_with(remote, text)));
    let fits: Vec<_> = fits.copied().collect();
    match fits.as_slice() {
        [one] => Ok(*one),
        [] if known.is_empty() => Err(Failure::refused(
            "no_code_graph",
            "The code graph of no repository of this project is open to you. An admin says in the settings who reads it.",
        )),
        [] => Err(Failure::config(
            "unknown_repository",
            format!(
                "No repository whose code graph is open to you is called {}. There are: {}.",
                shown(text),
                ids(&known)
            ),
        )),
        several => Err(Failure::config(
            "ambiguous_repository",
            format!(
                "{} fits several repositories: {}. Name one by its id.",
                shown(text),
                ids(several)
            ),
        )),
    }
}

/// Whether a text is a whole number of the last parts of a remote.
fn ends_with(remote: &RemoteUrl, text: &str) -> bool {
    let whole = remote.as_str();
    let text = text.trim_end_matches(".git");
    let before = whole.len().checked_sub(text.len());
    let end = before.and_then(|before| whole.split_at_checked(before));
    end.is_some_and(|(before, end)| {
        !text.is_empty()
            && end.eq_ignore_ascii_case(text)
            && (before.is_empty() || before.ends_with('/'))
    })
}

fn ids(repositories: &[&CodeRepository]) -> String {
    let ids: Vec<_> = repositories
        .iter()
        .map(|one| one.repository.as_str())
        .collect();
    ids.join(", ")
}
