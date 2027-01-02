//! The programs a run works in, by its settings: which they are, whether each can be used on this
//! machine as the settings have it, and what may be told elsewhere when one cannot.

use std::collections::BTreeMap;
use std::env::split_paths;
use std::ffi::{OsStr, OsString};
use std::time::{Duration, Instant};

use yw_client::git_dirs::GitDirs;
use yw_client::locations::Locations;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::setup::RunRole;
use yw_run::{AgentIsolation, AgentIsolationError, AgentProgram, ProfileError};
use yw_run_local::{
    AgentEnvironment, AgentEnvironments, Environment, NotGiven, ProgramError, Programs, RunFile,
    RunSettings, choose_explicit, program_in,
};

use crate::context::Context;
use crate::failure::{Failure, sentence};
use crate::hosts;

/// How long a program may take to prove that it works apart from the person's own setup.
const PROOF: Duration = Duration::from_secs(8);

/// How long what was proven of a program is relied on before an agent is started in it. A run that waits
/// asks several times a minute whether other agents could go on with it.
const HOLDS: Duration = Duration::from_secs(60);

/// What was found by starting the programs of agents, by the command of each: why no run can use one,
/// where none can.
pub(in crate::commands) type Proven = BTreeMap<&'static str, Result<(), String>>;

/// Why no run can work with the agents that settings name.
#[derive(Debug)]
pub(super) enum Unusable {
    /// No program stands for a role.
    Program(ProgramError),
    /// A program does not take the options of its role.
    Options {
        program: &'static str,
        role: &'static str,
        profile: Option<ProfileName>,
        error: ProfileError,
    },
    /// A program cannot be kept apart from the person's own setup.
    Isolation {
        program: &'static str,
        error: AgentIsolationError,
    },
    /// An agent lacks a variable, or the address that one is sent to.
    Given(NotGiven),
}

impl Unusable {
    /// It in words, for a person at another machine. What the settings hold in place of a program's
    /// name stays here: it can be anything, a path too. So does the name of a variable.
    pub(super) fn told(&self) -> String {
        match self {
            Self::Program(ProgramError::Unknown { known, .. }) => format!(
                "The settings in run.toml name a program yw does not run; yw runs {known} unattended."
            ),
            Self::Program(error) => sentence(&error.to_string()),
            Self::Options {
                program,
                role,
                profile: None,
                error,
            } => format!("run.{role}_profile for {program}: {error}."),
            Self::Options {
                program,
                role,
                profile: Some(name),
                error,
            } => format!(
                "The {role} options of the profile {name} for {program}: {error}. A role the profile leaves as it is has those of run.{role}_profile."
            ),
            Self::Isolation { program, error } => format!("{program} {error}."),
            Self::Given(NotGiven::Gone { .. }) => {
                "A variable of the run's agent is not in the run settings any more.".to_owned()
            }
            Self::Given(NotGiven::Server { server }) => format!(
                "The address and the headers that the tool server {server} had when the run began are not in the run settings any more."
            ),
            Self::Given(NotGiven::Header { server, .. }) => format!(
                "Nothing would be sent in a header of the tool server {server}: its variable is not set there, or is empty."
            ),
        }
    }
}

impl From<Unusable> for Failure {
    fn from(why: Unusable) -> Self {
        let told = why.told();
        let message = match &why {
            Unusable::Program(error) => sentence(&error.to_string()),
            Unusable::Given(why) => sentence(&why.to_string()),
            Unusable::Options { .. } | Unusable::Isolation { .. } => told.clone(),
        };
        let code = match why {
            Unusable::Program(_) => "no_agent_program",
            Unusable::Options { .. } => "invalid_run_settings",
            Unusable::Isolation { .. } => "agent_isolation",
            Unusable::Given(_) => "agent_environment",
        };
        Self::config(code, message).telling(told)
    }
}

/// What was found of the programs that settings name: each is proven once, however many of them name it,
/// and anew when that was longer ago than [`HOLDS`].
#[derive(Default)]
pub(super) struct Proofs(BTreeMap<&'static str, Proof>);

/// Whether a program is kept apart, and how where it has to be.
struct Proof {
    at: Instant,
    found: Result<Option<AgentIsolation>, AgentIsolationError>,
}

impl Proofs {
    /// The programs of a run that begins by `file` with the agents of `settings`, `reviewed` or not, when
    /// it can work with them.
    ///
    /// # Errors
    /// [`Unusable`] when it cannot.
    pub(super) fn usable(
        &mut self,
        file: &RunFile,
        settings: &RunSettings,
        reviewed: bool,
        ctx: &Context,
    ) -> Result<Programs<'static>, Unusable> {
        let programs = begins_by(file, settings, reviewed, ctx)?;
        self.kept_apart(programs.implementer, ctx)?;
        self.kept_apart(programs.reviewer, ctx)?;
        Ok(programs)
    }

    /// The same programs with how each is kept apart. That is theirs from then on, and is proven anew for
    /// whoever asks next.
    ///
    /// # Errors
    /// As [`Self::usable`].
    pub(super) fn ready(
        &mut self,
        file: &RunFile,
        settings: &RunSettings,
        reviewed: bool,
        ctx: &Context,
    ) -> Result<Programs<'static>, Unusable> {
        let mut programs = self.usable(file, settings, reviewed, ctx)?;
        for command in [programs.implementer.command(), programs.reviewer.command()] {
            let proof = self.0.remove(command);
            if let Some(isolation) = proof.and_then(|proof| proof.found.ok().flatten()) {
                programs.isolations.insert(command, isolation);
            }
        }
        Ok(programs)
    }

    /// The program that a review on request is made in by `file` and `settings`, when it can work. Nothing
    /// is asked of the agent that does the work by them.
    ///
    /// # Errors
    /// [`Unusable`] when it cannot.
    pub(super) fn reviewer(
        &mut self,
        file: &RunFile,
        settings: &RunSettings,
        ctx: &Context,
    ) -> Result<&'static dyn AgentProgram, Unusable> {
        let reviewer = settings.reviewer.as_deref();
        // One that is not named is found beside the agent that does the work.
        let implementer = reviewer.or(settings.implementer.as_deref());
        let programs = select(implementer, reviewer, &|name| ctx.var(name));
        let program = programs.map_err(Unusable::Program)?.reviewer;
        takes_its_options(RunRole::Reviewer, program, settings)?;
        reviewer_environment(file, settings, ctx)?;
        self.kept_apart(program, ctx)?;
        Ok(program)
    }

    /// The same program with how it is kept apart, which is proven anew for whoever asks next.
    ///
    /// # Errors
    /// As [`Self::reviewer`].
    pub(super) fn ready_reviewer(
        &mut self,
        file: &RunFile,
        settings: &RunSettings,
        ctx: &Context,
    ) -> Result<(&'static dyn AgentProgram, Option<AgentIsolation>), Unusable> {
        let program = self.reviewer(file, settings, ctx)?;
        let proof = self.0.remove(program.command());
        let isolation = proof.and_then(|proof| proof.found.ok().flatten());
        Ok((program, isolation))
    }

    fn kept_apart(&mut self, program: &dyn AgentProgram, ctx: &Context) -> Result<(), Unusable> {
        let command = program.command();
        if self
            .0
            .get(command)
            .is_none_or(|proof| proof.at.elapsed() > HOLDS)
        {
            let found = isolation(program, ctx);
            let at = Instant::now();
            self.0.insert(command, Proof { at, found });
        }
        match self.0.get(command).map(|proof| &proof.found) {
            Some(Err(error)) => Err(Unusable::Isolation {
                program: program.name(),
                error: *error,
            }),
            Some(Ok(_)) | None => Ok(()),
        }
    }
}

/// The installed programs of a run that begins by `file` with `settings`, `reviewed` or not. Each takes
/// its options, and has something for all that is given by them: what a program does not take at all is
/// told first.
///
/// # Errors
/// [`Unusable`] for the first thing in the way.
pub(super) fn begins_by(
    file: &RunFile,
    settings: &RunSettings,
    reviewed: bool,
    ctx: &Context,
) -> Result<Programs<'static>, Unusable> {
    let programs = selected(settings, reviewed, &|name| ctx.var(name))?;
    environments(file, settings, reviewed, ctx)?;
    Ok(programs)
}

/// What the variables hold by `file` that a run by `settings`, `reviewed` or not, gives its agents.
///
/// # Errors
/// [`Unusable::Given`] when one of them lacks something of it.
pub(super) fn environments(
    file: &RunFile,
    settings: &RunSettings,
    reviewed: bool,
    ctx: &Context,
) -> Result<AgentEnvironments, Unusable> {
    let locations = ctx.locations().ok();
    let own = |name: &str| run_variable(ctx, locations.as_ref(), name);
    let passed = Environment::new(&own, &settings.variables);
    AgentEnvironments::now(file, settings, reviewed, &passed).map_err(Unusable::Given)
}

/// What the variables hold by `file` that the reviewer of a run by `settings` is given.
///
/// # Errors
/// [`Unusable::Given`] when it lacks something of it.
pub(super) fn reviewer_environment(
    file: &RunFile,
    settings: &RunSettings,
    ctx: &Context,
) -> Result<AgentEnvironment, Unusable> {
    let locations = ctx.locations().ok();
    let own = |name: &str| run_variable(ctx, locations.as_ref(), name);
    let passed = Environment::new(&own, &settings.variables);
    let given = AgentEnvironments::of(RunRole::Reviewer, file, settings, &passed);
    given.map_err(Unusable::Given)
}

/// The programs a run of the repository works with, `reviewed` or not, among those installed on the
/// path, each proven to be kept apart where it has to be.
pub(super) fn programs(
    settings: &RunSettings,
    reviewed: bool,
    ctx: &Context,
) -> Result<Programs<'static>, Unusable> {
    let mut programs = selected(settings, reviewed, &|name| ctx.var(name))?;
    for program in [programs.implementer, programs.reviewer] {
        if !programs.isolations.contains_key(program.command())
            && let Some(isolation) =
                isolation(program, ctx).map_err(|error| Unusable::Isolation {
                    program: program.name(),
                    error,
                })?
        {
            programs.isolations.insert(program.command(), isolation);
        }
    }
    Ok(programs)
}

/// The installed programs the two roles work in by `settings`, each fit for its options. Where the
/// work is not `reviewed`, nothing is asked of the reviewer the settings name, and the implementer
/// stands in its place.
pub(super) fn selected(
    settings: &RunSettings,
    reviewed: bool,
    lookup: &(dyn Fn(&str) -> Option<String> + Sync),
) -> Result<Programs<'static>, Unusable> {
    let implementer = settings.implementer.as_deref();
    let reviewer = if reviewed {
        settings.reviewer.as_deref()
    } else {
        implementer
    };
    let mut programs = select(implementer, reviewer, lookup).map_err(Unusable::Program)?;
    if !reviewed {
        programs.reviewer = programs.implementer;
    }
    takes_its_options(RunRole::Implementer, programs.implementer, settings)?;
    if reviewed {
        takes_its_options(RunRole::Reviewer, programs.reviewer, settings)?;
    }
    Ok(programs)
}

/// Whether `program` takes the options that `settings` have for the agent in this `role`.
fn takes_its_options(
    role: RunRole,
    program: &'static dyn AgentProgram,
    settings: &RunSettings,
) -> Result<(), Unusable> {
    let options = match role {
        RunRole::Implementer => &settings.implementer_profile,
        RunRole::Reviewer => &settings.reviewer_profile,
    };
    let taken = program.validate_profile(options);
    taken.map_err(|error| Unusable::Options {
        program: program.name(),
        role: role.as_str(),
        profile: settings.profile_of(role).cloned(),
        error,
    })
}

/// The installed programs of these names for the two roles, whatever their options.
pub(super) fn select(
    implementer: Option<&str>,
    reviewer: Option<&str>,
    lookup: &(dyn Fn(&str) -> Option<String> + Sync),
) -> Result<Programs<'static>, ProgramError> {
    let path = lookup("PATH").map(OsString::from);
    let (explicit, refused) = if hosts::opted_in(lookup) {
        (hosts::EXPLICIT_AGENT_PROGRAMS.as_slice(), &[][..])
    } else {
        (&[][..], hosts::REFUSED_AGENT_PROGRAMS.as_slice())
    };
    choose_explicit(
        &hosts::AGENT_PROGRAMS,
        explicit,
        refused,
        implementer,
        reviewer,
        &|command| executable(path.as_deref(), command),
    )
}

/// Whether `command` can be started from a directory of `path`.
pub(super) fn executable(path: Option<&OsStr>, command: &str) -> bool {
    path.is_some_and(|path| program_in(split_paths(path), command).is_some())
}

/// How `program` is kept apart from the person's own setup, proven now; nothing for one that needs
/// no such thing.
pub(super) fn isolation(
    program: &dyn AgentProgram,
    ctx: &Context,
) -> Result<Option<AgentIsolation>, AgentIsolationError> {
    let locations = ctx.locations().ok();
    let own = |name: &str| run_variable(ctx, locations.as_ref(), name);
    let directory = GitDirs::around(&ctx.cwd).map_or_else(
        || ctx.cwd.clone(),
        |dirs| {
            dirs.main_work_tree()
                .unwrap_or_else(|| dirs.work_tree().to_owned())
        },
    );
    program.isolation(&directory, &own, PROOF)
}

/// A variable as the programs of a run get it.
pub(in crate::commands) fn run_variable(
    ctx: &Context,
    locations: Option<&Locations>,
    name: &str,
) -> Option<OsString> {
    match (name, locations) {
        ("YW_CONFIG_DIR", Some(locations)) => locations
            .credentials_file()
            .parent()
            .map(|directory| directory.as_os_str().to_owned()),
        ("YW_STATE_DIR", Some(locations)) => Some(locations.state_dir().as_os_str().to_owned()),
        _ => ctx.var(name).map(OsString::from),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use yw_client::ClientOptions;
    use yw_run::{AgentKind, Answer, Exit, Invocation, Order};
    use yw_run_local::RunFile;

    use super::*;
    use crate::output::Printer;

    /// A program that counts how often it is asked to prove that it is kept apart, and never is.
    #[derive(Default)]
    struct NeverApart(AtomicUsize);

    impl AgentKind for NeverApart {
        fn name(&self) -> &'static str {
            "never-apart"
        }

        fn command(&self) -> &'static str {
            "never-apart"
        }
    }

    impl AgentProgram for NeverApart {
        fn variables(&self) -> &'static [&'static str] {
            &[]
        }

        fn isolation(
            &self,
            _directory: &Path,
            _lookup: &dyn Fn(&str) -> Option<OsString>,
            _timeout: Duration,
        ) -> Result<Option<AgentIsolation>, AgentIsolationError> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Err(AgentIsolationError("it shares the settings of the person"))
        }

        fn invocation(&self, _order: &Order<'_>, _options: &[&'static str]) -> Invocation {
            unreachable!("it is never started")
        }

        fn read(&self, _order: &Order<'_>, _exit: &Exit) -> Answer {
            unreachable!("it is never started")
        }

        fn without_hooks(&self) -> &'static str {
            ""
        }
    }

    #[test]
    fn a_program_that_several_profiles_name_is_proven_once() {
        let place = tempfile::tempdir().unwrap();
        let ctx = Context::new(
            HashMap::new(),
            place.path().to_owned(),
            Printer::new(false, false),
            ClientOptions::default(),
        );
        let program = NeverApart::default();
        let mut proofs = Proofs::default();
        for _ in 0..3 {
            let why = proofs.kept_apart(&program, &ctx).unwrap_err().told();
            assert!(
                why.contains("it shares the settings of the person"),
                "{why}"
            );
        }
        assert_eq!(program.0.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn without_a_review_nothing_is_asked_of_the_reviewer_and_the_implementer_stands_in_its_place() {
        let bin = tempfile::tempdir().unwrap();
        let (name, program) = hosts::AGENT_PROGRAMS[0];
        let command = bin.path().join(program.command());
        fs::write(&command, "").unwrap();
        fs::set_permissions(&command, fs::Permissions::from_mode(0o700)).unwrap();
        let path = bin.path().to_str().unwrap();
        let lookup = |name: &str| (name == "PATH").then(|| path.to_owned());
        let (unfit, usual) = ("[run.reviewer_profile]\nreasoning_effort = 'nonesuch'", "");
        for (reviewer, options) in [("nobody", usual), (name, unfit)] {
            let file = format!(
                "[run]\nimplementer = '{name}'\nreviewer = '{reviewer}'\n{options}\n\
                 [[run.checks]]\nname = 'tests'\ncommand = 'true'\n"
            );
            let settings = RunFile::parse(&file).unwrap().settings;
            assert!(selected(&settings, true, &lookup).is_err(), "{reviewer}");
            let programs = selected(&settings, false, &lookup).ok().unwrap();
            assert_eq!(programs.reviewer.name(), programs.implementer.name());
        }
    }

    #[test]
    fn options_a_program_does_not_take_are_told_by_the_table_that_may_hold_them() {
        let bin = tempfile::tempdir().unwrap();
        let (_, program) = hosts::AGENT_PROGRAMS[0];
        let command = bin.path().join(program.command());
        fs::write(&command, "").unwrap();
        fs::set_permissions(&command, fs::Permissions::from_mode(0o700)).unwrap();
        let path = bin.path().to_str().unwrap().to_owned();
        let refusal = |settings: &RunSettings| {
            let lookup = |name: &str| (name == "PATH").then(|| path.clone());
            selected(settings, true, &lookup).err().unwrap().told()
        };
        let file = "[run]\n[run.reviewer_profile]\nreasoning_effort = 'nonesuch'\n\
                    [run.profiles.quick.implementer_profile]\nmodel = 'example'\n\
                    [[run.checks]]\nname = 'tests'\ncommand = 'true'\n";
        let file = RunFile::parse(file).unwrap();
        let usual = refusal(&file.settings);
        assert!(usual.starts_with("run.reviewer_profile for "), "{usual}");
        let quick = file.with(&"quick".parse().unwrap()).unwrap();
        let quick = refusal(&quick);
        assert!(quick.starts_with("The reviewer options of the profile quick for "));
        assert!(quick.ends_with(" has those of run.reviewer_profile."));
    }
}
