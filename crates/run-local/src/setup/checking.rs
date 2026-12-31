//! Whether a machine can work by the setup that is wanted. Only what the change touches is asked: what
//! else the file says stays as it is, right or not.

use std::fmt::Display;

use yw_domain::run::agents::AgentWord;
use yw_domain::run::pipeline::{PipelineChoice, PipelineName};
use yw_domain::run::setup::{
    AgentField, FieldRefused, OfferedProgram, OwnTemplate, ProgramId, RunRole, RunSetup, SetAgent,
    SetBase, SetProgram, SetupPlace, TemplateUse, WantedAgent, WantedRole, WantedSetup,
};

use super::works::{Crew, Works, WorksIn, made_of, own, usual, wanted_of};
use super::{Catalogue, MachineProgram, branch_of, is_agent, reading};

/// The base the file is to name, when it is to name another.
///
/// # Errors
/// [`FieldRefused`] for the first field that cannot be so on this machine.
pub(super) fn check(
    setup: &RunSetup,
    wanted: &WantedSetup,
    catalogue: &Catalogue,
) -> Result<Option<String>, FieldRefused> {
    agents(setup, wanted, catalogue)?;
    given(setup, wanted, catalogue)?;
    let other = |pipeline: &&PipelineName| setup.pipeline.as_ref() != Some(*pipeline);
    if let Some(pipeline) = wanted.pipeline.as_ref().filter(other)
        && !is_offered(pipeline, catalogue)
    {
        return Err(FieldRefused::new(
            SetupPlace::pipeline(),
            &format!("this machine describes no pipeline {pipeline} that a run can follow"),
        ));
    }
    template(setup, wanted)?;
    base(setup, wanted, catalogue)
}

/// That no pipeline can be named while the file leads runs to pipelines in a way none can follow.
pub(super) fn pipelines_unusable() -> FieldRefused {
    FieldRefused::new(
        SetupPlace::pipeline(),
        &"what run.toml says of pipelines cannot be used: yw run pipelines says why on the machine",
    )
}

fn is_offered(pipeline: &PipelineName, catalogue: &Catalogue) -> bool {
    let offered = catalogue.pipelines.all().get(pipeline);
    *pipeline == PipelineName::feature() || matches!(offered, Some(PipelineChoice::Fit(_)))
}

fn base(
    setup: &RunSetup,
    wanted: &WantedSetup,
    catalogue: &Catalogue,
) -> Result<Option<String>, FieldRefused> {
    let is = branch_of(&setup.base);
    let Some(branch) = wanted.base.as_ref().filter(|branch| is != Some(*branch)) else {
        return Ok(None);
    };
    let refused = |why: &dyn Display| FieldRefused::new(SetupPlace::base(), &why);
    let now = match &setup.base {
        SetBase::Remote { remote, branch } => format!("{remote}/{branch}"),
        SetBase::Local(branch) => branch.to_string(),
        SetBase::InFile => {
            return Err(refused(
                &"run.toml names no branch here, and is changed on the machine alone",
            ));
        }
    };
    let named = catalogue.remotes.beside(&now, branch);
    let named = named.map_err(|error| refused(&error))?;
    let is_read_so = branch_of(&reading::base(&named, &catalogue.remotes)) == Some(branch);
    if !is_read_so {
        return Err(refused(
            &"name a branch alone: without its remote, and not as a commit can be called",
        ));
    }
    Ok(Some(named))
}

fn template(setup: &RunSetup, wanted: &WantedSetup) -> Result<(), FieldRefused> {
    let refused = |why: &'static str| Err(FieldRefused::new(SetupPlace::own_template(), &why));
    let (set, wanted) = (&setup.pull_request, &wanted.pull_request);
    let begins = wanted.template == TemplateUse::Own && set.template != TemplateUse::Own;
    let writes = wanted.own_template.is_some();
    match set.own_template {
        OwnTemplate::InFile if begins || writes => refused(
            "the file pull_request.md there holds no template yw can read, so it is left as it is",
        ),
        OwnTemplate::Absent if begins && !writes => {
            refused("write the template: this machine has none of yours yet")
        }
        OwnTemplate::InFile | OwnTemplate::Absent | OwnTemplate::Text(_) => Ok(()),
    }
}

fn agents(
    setup: &RunSetup,
    wanted: &WantedSetup,
    catalogue: &Catalogue,
) -> Result<(), FieldRefused> {
    let roles = [
        (
            RunRole::Implementer,
            &setup.implementer,
            &wanted.implementer,
        ),
        (RunRole::Reviewer, &setup.reviewer, &wanted.reviewer),
    ];
    for (role, set, usual) in roles {
        let was = Works::as_set(set);
        let is = usual.as_ref().map_or(was, Works::as_wanted);
        if let Some(usual) = usual {
            named(set, usual, &SetupPlace::role(None, role), catalogue)?;
        }
        effort(was, is, &SetupPlace::role(None, role), catalogue)?;
        for (index, profile) in wanted.profiles.iter().enumerate() {
            let place = SetupPlace::role(Some(index), role);
            let made_of = profile.was.as_ref().map(|was| {
                setup.profiles.get(was).ok_or_else(|| {
                    let why = format!("run.toml has no profile {was} to make it of");
                    FieldRefused::new(SetupPlace::profile_name(index), &why)
                })
            });
            let made_of = made_of.transpose()?;
            let (set, wanted) = match role {
                RunRole::Implementer => (made_of.map(|of| &of.implementer), &profile.implementer),
                RunRole::Reviewer => (made_of.map(|of| &of.reviewer), &profile.reviewer),
            };
            let set = set.and_then(Option::as_ref);
            let before = set.map(|set| Works::as_set(set).or_in(was));
            let after = match wanted {
                WantedRole::Left => None,
                WantedRole::Kept => set.map(Works::as_set),
                WantedRole::Agent(agent) => {
                    if !set.is_some_and(|set| is_agent(set, agent)) {
                        offered(agent.program.as_ref(), &place, catalogue)?;
                    }
                    Some(Works::as_wanted(agent))
                }
            };
            if let Some(after) = after.map(|after| after.or_in(is)) {
                if set.is_some_and(|set| keeps_a_model_alone(set, wanted))
                    && after.program.goes_beyond(was.program, catalogue)
                {
                    return Err(FieldRefused::new(
                        place.of(AgentField::Model),
                        &"it is no model of the program this role is to work in: name the program or another model here",
                    ));
                }
                effort(before.unwrap_or(Works::NOBODY), after, &place, catalogue)?;
            }
        }
    }
    Ok(())
}

/// That every agent goes on being given its variables and its tool servers: that the change leads none to a
/// program that does not take them.
fn given(
    setup: &RunSetup,
    wanted: &WantedSetup,
    catalogue: &Catalogue,
) -> Result<(), FieldRefused> {
    for role in [RunRole::Implementer, RunRole::Reviewer] {
        let usual = usual(setup, role);
        let before = Crew::as_set(setup, None).found(role, catalogue);
        let after = Crew::as_wanted(setup, wanted, None).found(role, catalogue);
        let place = SetupPlace::role(None, role).of(AgentField::Program);
        goes_on_with(usual, before, after, place)?;
        for (index, profile) in wanted.profiles.iter().enumerate() {
            let made_of = made_of(setup, profile);
            let had = made_of.and_then(|of| own(of, role));
            let place = SetupPlace::role(Some(index), role);
            let (agent, before, place) = match (wanted_of(profile, role), had) {
                (WantedRole::Kept | WantedRole::Agent(_), Some(had)) => {
                    (had, made_of, place.of(AgentField::Program))
                }
                // One that the profile begins to name is given only what its program takes.
                (WantedRole::Agent(_), None) => continue,
                (WantedRole::Left, _) | (WantedRole::Kept, None) => {
                    (usual, made_of.filter(|_| had.is_none()), place)
                }
            };
            let before = Crew::as_set(setup, before).found(role, catalogue);
            let after = Crew::as_wanted(setup, wanted, Some(profile)).found(role, catalogue);
            goes_on_with(agent, before, after, place)?;
        }
    }
    Ok(())
}

/// That the program an agent works in `after` the change takes what the agent has, where the one `before`
/// it did. Nobody can say it of a program that is not known.
fn goes_on_with(
    agent: &SetAgent,
    before: Option<&MachineProgram>,
    after: Option<&MachineProgram>,
    place: SetupPlace,
) -> Result<(), FieldRefused> {
    let Some(after) = after else {
        return Ok(());
    };
    let was = before.map(|program| program.takes);
    let kinds = [
        (
            agent.has_variables && !after.takes.environment,
            was.is_none_or(|was| was.environment),
            "environment variables",
        ),
        (
            agent.has_tool_servers && !after.takes.tool_servers,
            was.is_none_or(|was| was.tool_servers),
            "tool servers",
        ),
    ];
    let lost = kinds.into_iter().find(|(is_lost, was, _)| *is_lost && *was);
    let Some((_, _, what)) = lost else {
        return Ok(());
    };
    let program = &after.offered.id;
    let why = format!(
        "yw gives an agent in {program} no {what}, and this one has some: name another program, or take them out first, in “Agent tools…” or in .git/yw/run.toml"
    );
    Err(FieldRefused::new(place, &why))
}

/// Whether an agent that names a model and leaves its program to the usual one goes on so.
fn keeps_a_model_alone(set: &SetAgent, wanted: &WantedRole) -> bool {
    let is_alone = set.program == SetProgram::Any && set.model.is_some();
    is_alone
        && match wanted {
            WantedRole::Kept => true,
            WantedRole::Agent(agent) => agent.program.is_none() && agent.model == set.model,
            WantedRole::Left => false,
        }
}

/// Whether the program of `wanted` is one this machine runs, where it is not the one that is `set`.
fn named(
    set: &SetAgent,
    wanted: &WantedAgent,
    place: &SetupPlace,
    catalogue: &Catalogue,
) -> Result<(), FieldRefused> {
    if is_agent(set, wanted) {
        return Ok(());
    }
    offered(wanted.program.as_ref(), place, catalogue)
}

fn offered(
    program: Option<&ProgramId>,
    place: &SetupPlace,
    catalogue: &Catalogue,
) -> Result<(), FieldRefused> {
    let Some(program) = program else {
        return Ok(());
    };
    if catalogue.offered().any(|known| known.id == *program) {
        return Ok(());
    }
    Err(FieldRefused::new(
        place.clone().of(AgentField::Program),
        &format!("yw runs no agent in {program} on this machine"),
    ))
}

/// Whether an agent can reason as much as it is told `after` the change, where that is not what it
/// was told `before`.
fn effort(
    before: Works<'_>,
    after: Works<'_>,
    place: &SetupPlace,
    catalogue: &Catalogue,
) -> Result<(), FieldRefused> {
    let Some(effort) = after.effort.filter(|_| before != after) else {
        return Ok(());
    };
    let programs = catalogue.offered();
    let (levels, whose) = match after.program {
        WorksIn::Unknown => return Ok(()),
        WorksIn::Any => (
            levels(programs.filter(|program| !program.is_explicit)),
            "a program that the machine chooses itself".to_owned(),
        ),
        WorksIn::Named(id) => (
            levels(programs.filter(|program| program.id == *id)),
            id.to_string(),
        ),
    };
    if levels.contains(&effort.as_str()) {
        return Ok(());
    }
    let why = if levels.is_empty() {
        format!("{whose} cannot be told how much to reason")
    } else {
        format!("{whose} can be told {}, not {effort}", levels.join(", "))
    };
    let place = place.clone().of(AgentField::Effort);
    Err(FieldRefused::new(place, &why))
}

/// The levels that each of these programs has, from the least.
fn levels<'a>(programs: impl Iterator<Item = &'a OfferedProgram>) -> Vec<&'a str> {
    let of_each = programs.map(|program| {
        let levels = program.efforts.iter().map(AgentWord::as_str);
        levels.collect::<Vec<_>>()
    });
    let shared = |mut levels: Vec<&'a str>, others: Vec<&'a str>| {
        levels.retain(|level| others.contains(level));
        levels
    };
    of_each.reduce(shared).unwrap_or_default()
}
