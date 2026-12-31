//! The models that a machine knows for its programs, by its setup and by what the programs reported.

use std::iter;

use yw_domain::run::agents::AgentWord;
use yw_domain::run::setup::{
    OfferedProgram, ProgramId, ReportedModel, RunRole, RunSetup, SetProfile,
};

use super::Catalogue;
use super::works::{Crew, own, usual};

/// The programs of the `catalogue`, each with the models that `setup` names for the agents that work in it,
/// and then with those it `reported`.
pub(super) fn with_models(
    setup: &RunSetup,
    catalogue: &Catalogue,
    reported: &[ReportedModel],
) -> Vec<OfferedProgram> {
    let crews = iter::once(None).chain(setup.profiles.values().map(Some));
    let named: Vec<_> = crews
        .flat_map(|profile| named_in(setup, profile, catalogue))
        .collect();
    let programs = catalogue.offered().map(|program| {
        let set = named.iter().filter(|(id, _)| **id == program.id);
        let said = reported.iter().filter(|one| one.program == program.name);
        let models = set
            .map(|(_, model)| *model)
            .chain(said.map(|one| &one.model));
        OfferedProgram {
            models: OfferedProgram::models_of(models.map(AgentWord::as_str)),
            ..program.clone()
        }
    });
    programs.collect()
}

/// The models that `profile`, or the setup where there is none, names for its agents, each with the program
/// that the agent works in. One of which nobody can say that is left out.
fn named_in<'a>(
    setup: &'a RunSetup,
    profile: Option<&'a SetProfile>,
    catalogue: &'a Catalogue,
) -> impl Iterator<Item = (&'a ProgramId, &'a AgentWord)> {
    let crew = Crew::as_set(setup, profile);
    let roles = [RunRole::Implementer, RunRole::Reviewer].into_iter();
    roles.filter_map(move |role| {
        let agent = match profile {
            Some(profile) => own(profile, role)?,
            None => usual(setup, role),
        };
        let program = crew.found(role, catalogue)?;
        Some((&program.offered.id, agent.model.as_ref()?))
    })
}
