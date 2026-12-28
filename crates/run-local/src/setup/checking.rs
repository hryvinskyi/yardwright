//! Whether a machine can work by the setup that is wanted. Only what the change touches is asked: what
//! else the file says stays as it is, right or not.

use std::fmt::Display;

use yw_domain::run::agents::AgentWord;
use yw_domain::run::pipeline::{PipelineChoice, PipelineName};
use yw_domain::run::setup::{
    AgentField, FieldRefused, OfferedProgram, OwnTemplate, ProgramId, RunRole, RunSetup, SetAgent,
    SetBase, SetProgram, SetupPlace, TemplateUse, WantedAgent, WantedRole, WantedSetup,
};

use super::{Catalogue, branch_of, is_agent, reading};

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
    if reading::is_no_branch(branch) || !is_read_so {
        return Err(refused(
            &"name a branch alone: without its remote, and not as HEAD, refs/… or a commit",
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

/// Which program an agent works in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WorksIn<'a> {
    /// One that the machine chooses.
    Any,
    /// This one.
    Named(&'a ProgramId),
    /// One that yw does not know, so nobody here can say what it can be told.
    Unknown,
}

impl WorksIn<'_> {
    /// Whether this can be a program that it could not be `before`.
    fn goes_beyond(self, before: Self, catalogue: &Catalogue) -> bool {
        let mut chosen = catalogue
            .programs
            .iter()
            .filter(|program| !program.is_explicit);
        match (before, self) {
            (Self::Any, Self::Any) | (Self::Unknown, Self::Unknown) => false,
            (Self::Any, Self::Named(is)) => !chosen.any(|program| program.id == *is),
            (Self::Named(was), Self::Any) => chosen.any(|program| program.id != *was),
            (Self::Named(was), Self::Named(is)) => was != is,
            (Self::Unknown, Self::Any | Self::Named(_))
            | (Self::Any | Self::Named(_), Self::Unknown) => true,
        }
    }
}

/// What an agent works in and how much it reasons there.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Works<'a> {
    program: WorksIn<'a>,
    effort: Option<&'a AgentWord>,
}

impl<'a> Works<'a> {
    /// An agent of which nothing is named.
    const NOBODY: Self = Self {
        program: WorksIn::Any,
        effort: None,
    };

    fn as_set(agent: &'a SetAgent) -> Self {
        let program = match &agent.program {
            SetProgram::Any => WorksIn::Any,
            SetProgram::Named(program) => WorksIn::Named(program),
            SetProgram::Unknown => WorksIn::Unknown,
        };
        let effort = agent.effort.as_ref();
        Self { program, effort }
    }

    fn as_wanted(agent: &'a WantedAgent) -> Self {
        let program = agent.program.as_ref();
        let program = program.map_or(WorksIn::Any, WorksIn::Named);
        let effort = agent.effort.as_ref();
        Self { program, effort }
    }

    /// The same agent in a profile, which leaves the role the program of `usual` when it names none.
    fn or_in(self, usual: Self) -> Self {
        let program = match self.program {
            WorksIn::Any => usual.program,
            WorksIn::Named(_) | WorksIn::Unknown => self.program,
        };
        Self { program, ..self }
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
    if catalogue.programs.iter().any(|known| known.id == *program) {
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
    let programs = catalogue.programs.iter();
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
