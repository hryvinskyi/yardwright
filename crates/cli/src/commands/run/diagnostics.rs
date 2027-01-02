//! What a run needs of this machine and whether it is there, told without starting anything but git.

use std::collections::{BTreeMap, HashMap};
use std::ffi::{OsStr, OsString};
use std::path::Path;

use serde::Serialize;
use time::OffsetDateTime;
use yw_client::checkout::Checkout;
use yw_client::git_dirs::GitDirs;
use yw_client::locations::Locations;
use yw_domain::run::agents::ProfileName;
use yw_domain::run::setup::RunRole;
use yw_run::{AgentKind, AgentProfile, Spent};
use yw_run_local::{
    AgentEnvironments, Environment, ProgramError, ProjectCheck, RunFile, RunSettings, Trees,
    WorktreeMode,
};

pub(in crate::commands) use super::agents::Proven;
use super::agents::{Unusable, executable, select};
use super::pipelines::Rows;
use super::plugged_in::plugged_in;
use super::settings::{NONE_YET, missing_pool, own_template, pipelines, usable_file};
use super::work::{BaseIsOf, GH, base_is_of, lacks_its_base, runs_root};
use crate::failure::Failure;

mod pool;
mod printed;
mod told;

use pool::{PoolLocal, observe_pool};

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Verified,
    Blocked,
    LiveOnly,
}

#[derive(Clone, Serialize)]
struct Finding {
    status: Status,
    code: &'static str,
    /// What is in the way, in lines; `None` when the code says it all.
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<String>,
}

impl Finding {
    const fn new(status: Status, code: &'static str) -> Self {
        Self {
            status,
            code,
            why: None,
        }
    }

    /// What ends a run with `failure`.
    fn stopped(code: &'static str, failure: &Failure) -> Self {
        Self {
            why: Some(failure.message.clone()),
            ..Self::new(Status::Blocked, code)
        }
    }
}

#[derive(Serialize)]
struct Profile {
    host: Option<&'static str>,
    #[serde(skip)]
    command: Option<&'static str>,
    model: Option<String>,
    reasoning_effort: Option<String>,
    timeout_ms: Option<i128>,
    #[serde(flatten)]
    profile: Finding,
    hooks: Finding,
}

/// The program of one agent, or why there is none.
type Selected = Result<&'static dyn AgentKind, ProgramError>;

/// The agent of `role`, which works in `program` by the `options` of the profile `named`, or of every
/// run when none is.
fn profile(
    role: RunRole,
    program: Selected,
    options: &AgentProfile,
    named: Option<&ProfileName>,
) -> Profile {
    let command = program.as_ref().ok().map(|program| program.command());
    let (host, profile_status, hooks) = match program {
        Ok(program) => {
            let profile_status = match program.validate_profile(options) {
                Ok(()) => Finding::new(Status::Verified, "profile_options_valid"),
                Err(error) => {
                    let why = Unusable::Options {
                        program: program.name(),
                        role: role.as_str(),
                        profile: named.cloned(),
                        error,
                    };
                    Finding::stopped("invalid_profile_options", &why.into())
                }
            };
            (
                Some(program.name()),
                profile_status,
                Finding::new(Status::LiveOnly, "invocation_hook_proof_required"),
            )
        }
        Err(error) => {
            let code = match error {
                ProgramError::Unknown { .. } => "unknown_host",
                ProgramError::Refused { .. } => "isolation_and_hook_proof_required",
                ProgramError::NotInstalled { .. } | ProgramError::NoneInstalled { .. } => {
                    "host_unavailable"
                }
            };
            let finding = Finding::stopped(code, &Unusable::Program(error).into());
            (None, finding.clone(), finding)
        }
    };
    Profile {
        host,
        command,
        model: options.model.clone(),
        reasoning_effort: options.reasoning_effort.clone(),
        timeout_ms: options.timeout.map(time::Duration::whole_milliseconds),
        profile: profile_status,
        hooks,
    }
}

#[derive(Serialize)]
struct Checks {
    #[serde(flatten)]
    finding: Finding,
    preparation: usize,
    required: usize,
    before_push: usize,
    views: usize,
    clean_up: usize,
    stages: BTreeMap<&'static str, Vec<String>>,
    /// The commands of each place beside this machine, by the name of its executor. Only a run asks for the
    /// place.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    executors: BTreeMap<String, Vec<String>>,
}

#[derive(Serialize)]
struct Limits {
    time_ms: i128,
    fix_rounds: u32,
    budget_micros: Option<u64>,
    tokens: Option<u64>,
}

#[derive(Serialize)]
struct PoolReport {
    local: PoolLocal,
    availability: Finding,
    use_for_run: Finding,
    mode: Option<WorktreeMode>,
}

/// The agents of a run, by their roles.
type Roles = BTreeMap<RunRole, Profile>;

/// The agents of a run by `settings`, which are of `file`.
fn roles(
    file: &RunFile,
    settings: &RunSettings,
    lookup: &(dyn Fn(&str) -> Option<String> + Sync),
) -> Roles {
    let selected = select(
        settings.implementer.as_deref(),
        settings.reviewer.as_deref(),
        lookup,
    );
    let alone = |named: &Option<String>| -> Selected {
        Ok(select(named.as_deref(), None, lookup)?.implementer)
    };
    let (implementer, reviewer): (Selected, Selected) = match &selected {
        Ok(programs) => (Ok(programs.implementer), Ok(programs.reviewer)),
        Err(_) => (alone(&settings.implementer), alone(&settings.reviewer)),
    };
    let own = |name: &str| lookup(name).map(OsString::from);
    let passed = Environment::new(&own, &settings.variables);
    let named = settings.profile.as_ref();
    let options = &settings.implementer_profile;
    let mut implementer = profile(RunRole::Implementer, implementer, options, named);
    // The agent that reviews is given no tool servers, and an agent by this file has what it says.
    // A header is only sent once the options of the agent are valid, so what is wrong with them stays.
    if !matches!(implementer.profile.status, Status::Blocked)
        && let Err(why) = AgentEnvironments::now(file, settings, true, &passed)
    {
        let why = Unusable::Given(why).into();
        implementer.profile = Finding::stopped("header_variable_missing", &why);
    }
    let options = &settings.reviewer_profile;
    BTreeMap::from([
        (RunRole::Implementer, implementer),
        (
            RunRole::Reviewer,
            profile(RunRole::Reviewer, reviewer, options, named),
        ),
    ])
}

/// Whether a run can begin from the base of these `settings` in the `checkout`.
fn base(checkout: &Path, settings: &RunSettings) -> Finding {
    let trees = Trees::new(checkout, &runs_root(checkout));
    let looked = || {
        if let Some(why) = lacks_its_base(&trees, settings)? {
            let why = format!(
                "No run can begin: {why} Set base under [run] in the run settings, or add --base <BRANCH> to yw run."
            );
            return Ok((Status::Blocked, "base_is_no_branch", Some(why)));
        }
        Ok(match base_is_of(&trees, settings)? {
            BaseIsOf::Checkout => (Status::Verified, "base_is_here", None),
            BaseIsOf::Remote { was_fetched: true } => {
                (Status::LiveOnly, "requires_base_at_remote", None)
            }
            BaseIsOf::Remote { was_fetched: false } => {
                let why = format!(
                    "This checkout has not fetched {} yet. If the remote has no such branch, no run can begin: set \
                     another base under [run] in the run settings.",
                    settings.base
                );
                (Status::LiveOnly, "base_not_fetched", Some(why))
            }
        })
    };
    match looked() {
        Ok((status, code, why)) => Finding {
            why,
            ..Finding::new(status, code)
        },
        Err(failure) => Finding::stopped("base_not_known", &failure),
    }
}

/// What can be told of the checks before a run makes them, with the programs of `path`. A program plugged in
/// that is `unusable` stops no run where the settings lead only to runs that `only_answer`.
fn checks(path: Option<&OsStr>, unusable: Option<&Failure>, only_answer: bool) -> Finding {
    if !executable(path, "sh") {
        return Finding::new(Status::Blocked, "shell_unavailable");
    }
    let Some(failure) = unusable else {
        return Finding::new(Status::LiveOnly, "requires_execution");
    };
    let mut finding = Finding::stopped("extension_unusable", failure);
    if only_answer {
        finding.status = Status::LiveOnly;
    }
    finding
}

/// The commands of these `settings` that run on each of their executors. Those of a pipeline's own steps are
/// not among them.
fn elsewhere(settings: &RunSettings) -> BTreeMap<String, Vec<String>> {
    let executors = settings.executors.iter().map(|executor| {
        let checks = settings.checks.iter().filter_map(ProjectCheck::command);
        let commands = settings.prepare.iter().chain(checks);
        let commands = commands.chain(&settings.clean_up);
        let here = commands.filter(|command| command.on.as_ref() == Some(&executor.name));
        let here = here.map(|command| command.name.clone()).collect();
        (executor.name.to_string(), here)
    });
    executors.collect()
}

/// What can be established without starting another program than git or contacting the server.
#[derive(Serialize)]
pub(in crate::commands) struct Report {
    settings: Finding,
    /// Whether a run can begin from the branch that the settings name.
    base: Finding,
    dependencies: BTreeMap<&'static str, Finding>,
    profiles: Roles,
    /// The agents of each profile a run can be started with, by the profile's name.
    named_profiles: BTreeMap<ProfileName, Roles>,
    limits: Option<Limits>,
    checks: Checks,
    pool: PoolReport,
}

pub(in crate::commands) fn inspect(cwd: &Path, env: &HashMap<String, String>) -> Report {
    let lookup = |name: &str| env.get(name).cloned();
    let dirs = GitDirs::around(cwd);
    let read = dirs.as_ref().map_or_else(
        || Err(Failure::config("no_checkout", "No git checkout was found.")),
        |dirs| {
            let file = usable_file(dirs)?;
            let may_publish = Rows::of(dirs, pipelines(dirs, &file)?).may_publish();
            own_template(dirs, &file)?;
            let checkout = dirs
                .main_work_tree()
                .unwrap_or_else(|| dirs.work_tree().to_path_buf());
            let unusable = plugged_in(&file.settings, &checkout, &lookup).err();
            let base = base(&checkout, &file.settings);
            Ok((file, may_publish, unusable, base))
        },
    );
    let only_answers = matches!(read, Ok((_, false, ..)));
    let (file, unusable, base) = match read {
        Ok((file, _, unusable, base)) => (Ok(file), unusable, base),
        Err(failure) => {
            let base = Finding::new(Status::Blocked, "run_settings_unavailable");
            (Err(failure), None, base)
        }
    };
    let path = env.get("PATH").map(OsStr::new);
    let mut dependencies: BTreeMap<_, _> = ["git", GH, "sh"]
        .into_iter()
        .map(|name| {
            let fact = if executable(path, name) {
                Finding::new(Status::Verified, "executable_found")
            } else if name == GH && only_answers {
                // Another pipeline can be named for a run, and the labels of an issue are read with it.
                Finding::new(Status::LiveOnly, "missing_and_only_some_runs_need_it")
            } else {
                Finding::new(Status::Blocked, "executable_missing")
            };
            (name, fact)
        })
        .collect();
    dependencies.insert(
        "forge_auth",
        Finding::new(Status::LiveOnly, "requires_forge_access"),
    );
    dependencies.insert(
        "project",
        Finding::new(Status::LiveOnly, "requires_project_access"),
    );
    dependencies.insert(
        "host_compatibility",
        Finding::new(Status::LiveOnly, "requires_host_version_probe"),
    );
    dependencies.insert(
        "host_auth",
        Finding::new(Status::LiveOnly, "requires_host_authentication"),
    );
    let named = |file: &RunFile| {
        let named = file.profiles().filter_map(|name| {
            let settings = file.with(name)?;
            Some((name.clone(), roles(file, &settings, &lookup)))
        });
        named.collect()
    };
    let (profiles, named_profiles) = file.as_ref().map_or_else(
        |_| Default::default(),
        |file| (roles(file, &file.settings, &lookup), named(file)),
    );
    let config = match &file {
        Ok(_) => Finding::new(Status::Verified, "settings_valid"),
        Err(failure) => Finding::stopped(
            match failure.code.as_str() {
                "no_checkout" => "no_checkout",
                NONE_YET => NONE_YET,
                "unreadable_run_settings" => "unreadable_run_settings",
                "git_too_old" => "git_too_old",
                "no_pull_request_template" => "no_pull_request_template",
                _ => "invalid_run_settings",
            },
            failure,
        ),
    };
    let (checks, mode, limits) = match file.map(|file| file.settings) {
        Ok(settings) => (
            Checks {
                finding: checks(path, unusable.as_ref(), only_answers),
                preparation: settings.prepare.len(),
                required: settings.checks.len(),
                before_push: settings.before_push.len(),
                views: settings.views.len(),
                clean_up: settings.clean_up.len(),
                executors: elsewhere(&settings),
                stages: BTreeMap::from([
                    (
                        "preparation",
                        names(settings.prepare, |command| command.name),
                    ),
                    (
                        "required",
                        names(settings.checks, |check| check.name().to_owned()),
                    ),
                    (
                        "before_push",
                        names(settings.before_push, |command| command.name),
                    ),
                    ("views", names(settings.views, |view| view.name.to_string())),
                    ("clean_up", names(settings.clean_up, |command| command.name)),
                ]),
            },
            Some(settings.worktree),
            Some(Limits {
                time_ms: settings
                    .limits
                    .time_left(Spent::default())
                    .whole_milliseconds(),
                fix_rounds: settings.limits.fix_rounds(),
                budget_micros: settings
                    .limits
                    .budget_left(Spent::default())
                    .map(yw_run::Money::micros),
                tokens: settings.limits.tokens(),
            }),
        ),
        Err(_) => (
            Checks {
                finding: Finding::new(Status::Blocked, "run_settings_unavailable"),
                preparation: 0,
                required: 0,
                before_push: 0,
                views: 0,
                clean_up: 0,
                stages: BTreeMap::new(),
                executors: BTreeMap::new(),
            },
            None,
            None,
        ),
    };
    let checkout = Checkout::discover(cwd).ok().flatten();
    let locations = Locations::from_env(&lookup).ok();
    let local = observe_pool(
        dirs.as_ref(),
        checkout.as_ref(),
        locations.as_ref(),
        OffsetDateTime::now_utc(),
    );
    let availability = match local {
        PoolLocal::Absent | PoolLocal::Invalid => Finding::new(Status::Blocked, "pool_unavailable"),
        PoolLocal::Unprepared | PoolLocal::Exhausted | PoolLocal::Stale | PoolLocal::Ready => {
            Finding::new(Status::LiveOnly, "requires_server_ownership")
        }
    };
    let use_for_run = match mode {
        Some(WorktreeMode::Standalone) => Finding::new(Status::Verified, "standalone"),
        Some(WorktreeMode::Pool) => for_a_run(local),
        None => Finding::new(Status::Blocked, "run_settings_unavailable"),
    };
    Report {
        settings: config,
        base,
        dependencies,
        profiles,
        named_profiles,
        limits,
        checks,
        pool: PoolReport {
            local,
            availability,
            use_for_run,
            mode,
        },
    }
}

/// Whether a run has a worktree of the pool, which stands so.
fn for_a_run(pool: PoolLocal) -> Finding {
    let because = |finding: Finding, why: &str| Finding {
        why: Some(why.to_owned()),
        ..finding
    };
    let can_have_one = Finding::new(Status::LiveOnly, "requires_run_lease");
    let none = Finding::new(Status::Blocked, "run_pool_unavailable");
    match pool {
        PoolLocal::Ready => can_have_one,
        // The server hands it out when it knows of nobody who still holds it.
        PoolLocal::Stale => because(
            can_have_one,
            "A worktree of the pool was not given back by whoever worked in it last. A run gets it unless the server still keeps it for them; yw worktree release <name> gives it back.",
        ),
        PoolLocal::Unprepared => because(
            none,
            "No worktree of the pool is ready for a run. yw worktree list shows which of them are not prepared or set aside as broken; yw worktree prepare <name> makes one ready.",
        ),
        PoolLocal::Exhausted => because(
            none,
            "Every worktree of the pool is in use or being prepared. A run can start once one is free; yw worktree list shows who holds them.",
        ),
        PoolLocal::Absent | PoolLocal::Invalid => because(none, &missing_pool().message),
    }
}

fn names<C>(commands: Vec<C>, name: impl Fn(C) -> String) -> Vec<String> {
    commands.into_iter().map(name).collect()
}
