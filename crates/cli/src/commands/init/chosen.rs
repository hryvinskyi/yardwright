//! What the arguments of `yw init` say of the proposals.

use std::collections::BTreeMap;

use yw_domain::run::machine_project::{OwnCheck, ProjectDraft, ProposalChoice};
use yw_run_local::Offers;

use super::refused::unknown;
use crate::cli::InitArgs;
use crate::failure::Failure;

/// What a person says of proposals by their ids.
#[derive(Default)]
struct Said(BTreeMap<String, ProposalChoice>);

impl Said {
    fn add(&mut self, id: &str, choice: ProposalChoice) -> Result<(), Failure> {
        let before = self.0.insert(id.to_owned(), choice);
        before.map_or(Ok(()), |_| {
            let why = format!("{id} is named twice. Say one thing of it.");
            Err(Failure::config("named_twice", why))
        })
    }
}

/// What `args` say of the `offers`.
///
/// # Errors
/// A [`Failure`] when a proposal is named twice, or something is no pair as it has to be.
pub(super) fn chosen(args: &InitArgs, offers: &Offers<'_>) -> Result<ProjectDraft, Failure> {
    let mut said = Said::default();
    for id in &args.take {
        said.add(id, ProposalChoice::Take)?;
    }
    for id in &args.leave {
        said.add(id, ProposalChoice::Leave)?;
    }
    for set in &args.set {
        // An id can have such a sign too: it holds the name of a folder.
        let ids = offers.all.iter().map(|offer| &*offer.proposal.id);
        let known = ids.filter_map(|id| Some((id, set.strip_prefix(id)?.strip_prefix('=')?)));
        let (id, command) = known.max_by_key(|(id, _)| id.len()).ok_or_else(|| {
            let id = set.split('=').next().unwrap_or(set);
            unknown(id, offers)
        })?;
        said.add(id, ProposalChoice::Set(command.to_owned()))?;
    }
    let checks = args.check.iter().map(|check| {
        let (name, command) = check.split_once('=').ok_or_else(|| {
            let why = format!(
                "--check takes a name and a command, as in tests='make test', not {check}."
            );
            Failure::config("no_pair", why)
        })?;
        Ok(OwnCheck {
            name: name.to_owned(),
            command: command.to_owned(),
        })
    });
    Ok(ProjectDraft {
        checks: checks.collect::<Result<_, Failure>>()?,
        proposals: said.0,
    })
}
