//! Which program each agent of a run works in by the setup, and what the agent can be given there.

use yw_domain::run::agents::AgentWord;
use yw_domain::run::setup::{
    ProgramId, RunRole, RunSetup, SetAgent, SetProfile, SetProgram, WantedAgent, WantedProfile,
    WantedRole, WantedSetup,
};
use yw_run::Takes;

use super::{Catalogue, ENVIRONMENT, LIMIT, MachineProgram, TOOL_SERVERS};
use crate::programs::unnamed;

/// Which program an agent works in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum WorksIn<'a> {
    /// One that the machine chooses.
    Any,
    /// This one.
    Named(&'a ProgramId),
    /// One that yw does not know, so nobody here can say what it can be told.
    Unknown,
}

impl WorksIn<'_> {
    /// Whether this can be a program that it could not be `before`.
    pub(super) fn goes_beyond(self, before: Self, catalogue: &Catalogue) -> bool {
        let mut chosen = catalogue.offered().filter(|program| !program.is_explicit);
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
pub(super) struct Works<'a> {
    pub(super) program: WorksIn<'a>,
    pub(super) effort: Option<&'a AgentWord>,
}

impl<'a> Works<'a> {
    /// An agent of which nothing is named.
    pub(super) const NOBODY: Self = Self {
        program: WorksIn::Any,
        effort: None,
    };

    pub(super) fn as_set(agent: &'a SetAgent) -> Self {
        let program = match &agent.program {
            SetProgram::Any => WorksIn::Any,
            SetProgram::Named(program) => WorksIn::Named(program),
            SetProgram::Unknown => WorksIn::Unknown,
        };
        let effort = agent.effort.as_ref();
        Self { program, effort }
    }

    pub(super) fn as_wanted(agent: &'a WantedAgent) -> Self {
        let program = agent.program.as_ref();
        let program = program.map_or(WorksIn::Any, WorksIn::Named);
        let effort = agent.effort.as_ref();
        Self { program, effort }
    }

    /// The same agent in a profile, which leaves the role the program of `usual` when it names none.
    pub(super) fn or_in(self, usual: Self) -> Self {
        let program = match self.program {
            WorksIn::Any => usual.program,
            WorksIn::Named(_) | WorksIn::Unknown => self.program,
        };
        Self { program, ..self }
    }
}

/// The usual agent of `role`.
pub(super) const fn usual(setup: &RunSetup, role: RunRole) -> &SetAgent {
    match role {
        RunRole::Implementer => &setup.implementer,
        RunRole::Reviewer => &setup.reviewer,
    }
}

/// The agent that `profile` names for `role`.
pub(super) const fn own(profile: &SetProfile, role: RunRole) -> Option<&SetAgent> {
    match role {
        RunRole::Implementer => profile.implementer.as_ref(),
        RunRole::Reviewer => profile.reviewer.as_ref(),
    }
}

/// What `profile` is to do with `role`.
pub(super) const fn wanted_of(profile: &WantedProfile, role: RunRole) -> &WantedRole {
    match role {
        RunRole::Implementer => &profile.implementer,
        RunRole::Reviewer => &profile.reviewer,
    }
}

/// The profile of `setup` that the `wanted` one is made of.
pub(super) fn made_of<'a>(setup: &'a RunSetup, wanted: &WantedProfile) -> Option<&'a SetProfile> {
    let was = wanted.was.as_ref();
    was.and_then(|was| setup.profiles.get(was))
}

/// What the two agents of a run work in.
#[derive(Clone, Copy)]
pub(super) struct Crew<'a> {
    implementer: WorksIn<'a>,
    reviewer: WorksIn<'a>,
}

impl<'a> Crew<'a> {
    fn of(mut works: impl FnMut(RunRole) -> Works<'a>) -> Self {
        Self {
            implementer: works(RunRole::Implementer).program,
            reviewer: works(RunRole::Reviewer).program,
        }
    }

    /// Those of a run with `profile`, or with none, as it is `setup`.
    pub(super) fn as_set(setup: &'a RunSetup, profile: Option<&'a SetProfile>) -> Self {
        Self::of(|role| {
            let usual = Works::as_set(usual(setup, role));
            let own = profile.and_then(|profile| own(profile, role));
            own.map_or(usual, |own| Works::as_set(own).or_in(usual))
        })
    }

    /// Those of a run with `profile`, or with none, once the `setup` is the `wanted` one.
    pub(super) fn as_wanted(
        setup: &'a RunSetup,
        wanted: &'a WantedSetup,
        profile: Option<&'a WantedProfile>,
    ) -> Self {
        Self::of(|role| {
            let set = Works::as_set(usual(setup, role));
            let agent = match role {
                RunRole::Implementer => wanted.implementer.as_ref(),
                RunRole::Reviewer => wanted.reviewer.as_ref(),
            };
            let usual = agent.map_or(set, Works::as_wanted);
            let own = profile.and_then(|profile| match wanted_of(profile, role) {
                WantedRole::Left => None,
                WantedRole::Kept => own(made_of(setup, profile)?, role).map(Works::as_set),
                WantedRole::Agent(agent) => Some(Works::as_wanted(agent)),
            });
            own.map_or(usual, |own| own.or_in(usual))
        })
    }

    /// The program that `role` works in on a machine; `None` where nobody can say, as no run begins there.
    pub(super) fn found(self, role: RunRole, catalogue: &Catalogue) -> Option<&MachineProgram> {
        let installed = catalogue
            .programs
            .iter()
            .filter(|program| program.is_installed && !program.offered.is_explicit);
        let named = |id: &ProgramId| {
            let mut programs = catalogue.programs.iter();
            programs.find(|program| program.offered.id == *id)
        };
        let implementer = match self.implementer {
            WorksIn::Any => unnamed(installed.clone(), |_| false),
            WorksIn::Named(id) => named(id),
            WorksIn::Unknown => None,
        };
        match (role, self.reviewer) {
            (RunRole::Implementer, _) => implementer,
            (RunRole::Reviewer, WorksIn::Any) => {
                let taken = &implementer?.offered.id;
                unnamed(installed, |program| program.offered.id == *taken)
            }
            (RunRole::Reviewer, WorksIn::Named(id)) => named(id),
            (RunRole::Reviewer, WorksIn::Unknown) => None,
        }
    }
}

/// What the agent that a profile begins to name for a role has of the usual one, whose place it takes.
/// The runs with the profile would lose it otherwise, and no page shows what it is.
pub(super) struct HandedOn<'a> {
    setup: &'a RunSetup,
    wanted: &'a WantedSetup,
    catalogue: &'a Catalogue,
}

impl<'a> HandedOn<'a> {
    /// That of the agents of the `wanted` setup.
    pub(super) const fn by(
        setup: &'a RunSetup,
        wanted: &'a WantedSetup,
        catalogue: &'a Catalogue,
    ) -> Self {
        Self {
            setup,
            wanted,
            catalogue,
        }
    }

    /// The keys of the options that the agent of `role` in `profile` has as the usual one does. Where
    /// nobody can say what its program takes, it has them all.
    pub(super) fn to(
        &self,
        profile: &WantedProfile,
        role: RunRole,
    ) -> impl Iterator<Item = &'static str> {
        let crew = Crew::as_wanted(self.setup, self.wanted, Some(profile));
        let program = crew.found(role, self.catalogue);
        let takes = program.map_or(
            Takes {
                environment: true,
                tool_servers: true,
            },
            |program| program.takes,
        );
        [
            (true, LIMIT),
            (takes.environment, ENVIRONMENT),
            (takes.tool_servers, TOOL_SERVERS),
        ]
        .into_iter()
        .filter_map(|(is_handed, key)| is_handed.then_some(key))
    }
}
