//! The yes of a person before a published commit is replaced that the new one does not come after.

#[cfg(test)]
#[path = "consent_tests.rs"]
mod tests;

use yw_code_graph::Order;
use yw_code_model::snapshot::Revision;
use yw_domain::radar::BranchName;
use yw_secret::model::shown;

use crate::commands::code::telling;
use crate::commands::secret_input::{TokenInput, is_yes};
use crate::failure::{Failure, sentence};

/// The commit of a branch that is to be replaced, and the one that is to take its place.
pub struct Replacing<'a> {
    pub branch: &'a BranchName,
    pub published: &'a Revision,
    pub revision: &'a Revision,
    /// How the new commit stands to the published one.
    pub order: Order,
}

/// Asks a person whether the published commit is to be replaced.
///
/// # Errors
/// A [`Failure`] when nobody is there to ask, or the answer is not a yes.
pub fn agreed(
    replacing: &Replacing<'_>,
    input: &mut dyn TokenInput,
    say: &mut dyn FnMut(&str),
) -> Result<(), Failure> {
    let Replacing {
        branch,
        published,
        revision,
        order,
    } = replacing;
    let branch = shown(branch.as_str());
    if !input.is_terminal() {
        return Err(Failure::config(
            "no_terminal",
            format!(
                "Nobody can be asked here. {branch} is published at {published}: to replace that commit, pass --replace {published}."
            ),
        ));
    }
    say(&format!(
        "{branch} is published at {published}. {}",
        telling::standing(*order)
    ));
    let line = input.visible_line(&format!("Replace it with {revision}? Write yes: "));
    let line =
        line.map_err(|error| Failure::config("unread_answer", sentence(&error.to_string())))?;
    if is_yes(&line) {
        return Ok(());
    }
    Err(Failure::refused(
        "not_confirmed",
        format!("Nothing was published: {branch} stays at {published}."),
    ))
}
