//! What a run needs of this machine and whether it is there, told without starting anything.

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs::{File, TryLockError};
use std::path::Path;

use serde::Serialize;
use time::OffsetDateTime;
use yw_client::checkout::Checkout;
use yw_client::git_dirs::GitDirs;
use yw_client::locations::Locations;
use yw_client::worktree_pool::{read_settings, settings_file};
use yw_run::{AgentKind, AgentProfile, Spent};
use yw_run_local::{
    AgentEnvironments, Environment, ProgramError, RunFile, RunSettings, WorktreeMode,
};

use super::agents::{executable, select};
use super::settings::{own_template, pipelines, usable_file};
use crate::commands::worktree::pool::Pool;
use crate::failure::Failure;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Verified,
    Blocked,
    LiveOnly,
}

#[derive(Serialize)]
struct Finding {
    status: Status,
    code: &'static str,
}

impl Finding {
    const fn new(status: Status, code: &'static str) -> Self {
        Self { status, code }
    }
}

#[derive(Serialize)]
struct Profile {
    host: Option<&'static str>,
    model: Option<String>,
    reasoning_effort: Option<String>,
    timeout_ms: Option<i128>,
    #[serde(flatten)]
    profile: Finding,
    hooks: Finding,
}

/// The program of one agent, or why there is none.
type Selected = Result<&'static dyn AgentKind, ProgramError>;

fn profile(program: Selected, profile: &AgentProfile) -> Profile {
    let (host, profile_status, hooks) = match program {
        Ok(program) => {
            let profile_status = if program.validate_profile(profile).is_ok() {
                Finding::new(Status::Verified, "profile_options_valid")
            } else {
                Finding::new(Status::Blocked, "invalid_profile_options")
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
            (
                None,
                Finding::new(Status::Blocked, code),
                Finding::new(Status::Blocked, code),
            )
        }
    };
    Profile {
        host,
        model: profile.model.clone(),
        reasoning_effort: profile.reasoning_effort.clone(),
        timeout_ms: profile.timeout.map(time::Duration::whole_milliseconds),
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
}

#[derive(Serialize)]
struct Limits {
    time_ms: i128,
    fix_rounds: u32,
    budget_micros: Option<u64>,
    tokens: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum PoolLocal {
    Absent,
    Invalid,
    Unprepared,
    Exhausted,
    Stale,
    Ready,
}

#[derive(Serialize)]
struct PoolReport {
    local: PoolLocal,
    availability: Finding,
    use_for_run: Finding,
    mode: Option<WorktreeMode>,
}

fn observe_pool(
    dirs: Option<&GitDirs>,
    checkout: Option<&Checkout>,
    locations: Option<&Locations>,
    now: OffsetDateTime,
) -> PoolLocal {
    let Some(dirs) = dirs else {
        return PoolLocal::Absent;
    };
    let Some(main) = dirs.main_work_tree() else {
        return if settings_file(dirs).exists() {
            PoolLocal::Invalid
        } else {
            PoolLocal::Absent
        };
    };
    match read_settings(dirs, &main) {
        Ok(Some(_)) => {}
        Ok(None) => return PoolLocal::Absent,
        Err(_) => return PoolLocal::Invalid,
    }
    let Some((checkout, locations)) = checkout.zip(locations) else {
        return PoolLocal::Invalid;
    };
    let Ok(Some((pool, _))) = Pool::find(checkout, locations.state_dir()) else {
        return PoolLocal::Invalid;
    };
    let states = pool.names().into_iter().map(|name| {
        let files = pool.files();
        let lock = pool
            .state()
            .file(&format!("worktree-{}-{name}.lock", pool.id()));
        let locked = match File::open(lock) {
            Ok(file) => matches!(
                file.try_lock_shared(),
                Err(TryLockError::WouldBlock | TryLockError::Error(_))
            ),
            Err(error) => error.kind() != std::io::ErrorKind::NotFound,
        };
        if locked || pool.in_use(&name, now) {
            return PoolLocal::Exhausted;
        }
        let free = files.free_since(&name);
        let old_beat = files
            .beat_at(&name)
            .is_some_and(|at| free.is_none_or(|free| at > free));
        if old_beat
            || files
                .hold(&name)
                .is_some_and(|hold| free.is_none_or(|free| hold.taken_at > free))
        {
            return PoolLocal::Stale;
        }
        if pool.is_prepared(&name) && files.broken(&name).is_none() {
            PoolLocal::Ready
        } else {
            PoolLocal::Unprepared
        }
    });
    pool_readiness(states)
}

fn pool_readiness(states: impl Iterator<Item = PoolLocal>) -> PoolLocal {
    let states: Vec<PoolLocal> = states.collect();
    [PoolLocal::Ready, PoolLocal::Stale, PoolLocal::Unprepared]
        .into_iter()
        .find(|state| states.contains(state))
        .unwrap_or(PoolLocal::Exhausted)
}

/// The agents of a run, by their roles.
type Roles = BTreeMap<&'static str, Profile>;

/// The agents of a run by `settings`, which are of `file`.
fn roles(file: &RunFile, settings: &RunSettings, lookup: &dyn Fn(&str) -> Option<String>) -> Roles {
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
    let mut implementer = profile(implementer, &settings.implementer_profile);
    // The agent that reviews is given no tool servers, and an agent by this file has what it says.
    if AgentEnvironments::now(file, settings, true, &passed).is_err() {
        implementer.profile = Finding::new(Status::Blocked, "header_variable_missing");
    }
    BTreeMap::from([
        ("implementer", implementer),
        ("reviewer", profile(reviewer, &settings.reviewer_profile)),
    ])
}

/// What can be established without starting programs or contacting the server.
#[derive(Serialize)]
pub(in crate::commands) struct Report {
    settings: Finding,
    dependencies: BTreeMap<&'static str, Finding>,
    profiles: Roles,
    /// The agents of each profile a run can be started with, by the profile's name.
    named_profiles: BTreeMap<String, Roles>,
    limits: Option<Limits>,
    checks: Checks,
    pool: PoolReport,
}

pub(in crate::commands) fn inspect(cwd: &Path, env: &HashMap<String, String>) -> Report {
    let lookup = |name: &str| env.get(name).cloned();
    let dirs = GitDirs::around(cwd);
    let file = dirs.as_ref().map_or_else(
        || Err(Failure::config("no_checkout", "No git checkout was found.")),
        |dirs| {
            let file = usable_file(dirs)?;
            pipelines(dirs, &file)?;
            own_template(dirs, &file)?;
            Ok(file)
        },
    );
    let path = env.get("PATH").map(std::ffi::OsStr::new);
    let mut dependencies: BTreeMap<_, _> = ["git", "gh", "sh"]
        .into_iter()
        .map(|name| {
            let fact = if executable(path, name) {
                Finding::new(Status::Verified, "executable_found")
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
            Some((name.to_string(), roles(file, &settings, &lookup)))
        });
        named.collect()
    };
    let (profiles, named_profiles) = file.as_ref().map_or_else(
        |_| Default::default(),
        |file| (roles(file, &file.settings, &lookup), named(file)),
    );
    let config = match &file {
        Ok(_) => Finding::new(Status::Verified, "settings_valid"),
        Err(failure) => Finding::new(
            Status::Blocked,
            match failure.code.as_str() {
                "no_checkout" => "no_checkout",
                "no_run_settings" => "no_run_settings",
                "unreadable_run_settings" => "unreadable_run_settings",
                "git_too_old" => "git_too_old",
                "no_pull_request_template" => "no_pull_request_template",
                _ => "invalid_run_settings",
            },
        ),
    };
    let (checks, mode, limits) = match file.map(|file| file.settings) {
        Ok(settings) => (
            Checks {
                finding: if executable(path, "sh") {
                    Finding::new(Status::LiveOnly, "requires_execution")
                } else {
                    Finding::new(Status::Blocked, "shell_unavailable")
                },
                preparation: settings.prepare.len(),
                required: settings.checks.len(),
                before_push: settings.before_push.len(),
                views: settings.views.len(),
                clean_up: settings.clean_up.len(),
                stages: BTreeMap::from([
                    (
                        "preparation",
                        names(settings.prepare, |command| command.name),
                    ),
                    ("required", names(settings.checks, |command| command.name)),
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
        _ => Finding::new(Status::LiveOnly, "requires_server_ownership"),
    };
    let use_for_run = match mode {
        Some(WorktreeMode::Standalone) => Finding::new(Status::Verified, "standalone"),
        Some(WorktreeMode::Pool) => match local {
            PoolLocal::Ready => Finding::new(Status::LiveOnly, "requires_run_lease"),
            _ => Finding::new(Status::Blocked, "run_pool_unavailable"),
        },
        None => Finding::new(Status::Blocked, "run_settings_unavailable"),
    };
    Report {
        settings: config,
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

const fn word(status: Status) -> &'static str {
    match status {
        Status::Verified => "verified",
        Status::Blocked => "blocked",
        Status::LiveOnly => "live only",
    }
}

fn names<C>(commands: Vec<C>, name: impl Fn(C) -> String) -> Vec<String> {
    commands.into_iter().map(name).collect()
}

fn write_roles(out: &mut String, indent: &str, roles: &Roles) {
    for (role, profile) in roles {
        let _ = writeln!(
            out,
            "{indent}{role} {} ({}), hooks {} ({})",
            profile.host.unwrap_or("unavailable"),
            word(profile.profile.status),
            word(profile.hooks.status),
            profile.hooks.code
        );
        let timeout = profile
            .timeout_ms
            .map_or_else(|| "run limit".to_owned(), |ms| format!("{ms} ms"));
        let _ = writeln!(
            out,
            "{indent}  model {}, effort {}, timeout {timeout}",
            profile.model.as_deref().unwrap_or("host default"),
            profile
                .reasoning_effort
                .as_deref()
                .unwrap_or("host default")
        );
    }
}

impl Report {
    pub(in crate::commands) fn text(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "Run settings {} ({})",
            word(self.settings.status),
            self.settings.code
        );
        for (name, finding) in &self.dependencies {
            let _ = writeln!(out, "  {name} {} ({})", word(finding.status), finding.code);
        }
        write_roles(&mut out, "  ", &self.profiles);
        for (name, roles) in &self.named_profiles {
            let _ = writeln!(out, "  Profile {name}");
            write_roles(&mut out, "    ", roles);
        }
        if let Some(limits) = &self.limits {
            let budget = limits.budget_micros.map_or_else(
                || "unlimited".to_owned(),
                |micros| format!("{}.{:06} USD", micros / 1_000_000, micros % 1_000_000),
            );
            let tokens = limits
                .tokens
                .map_or_else(|| "unlimited".to_owned(), |tokens| tokens.to_string());
            let _ = writeln!(
                out,
                "  Limits {} ms, {} fix rounds, {budget}, {tokens} tokens",
                limits.time_ms, limits.fix_rounds
            );
        }
        let _ = writeln!(
            out,
            "  Checks {} ({} required, {} preparation, {} before push, {} views, {} clean-up)",
            word(self.checks.finding.status),
            self.checks.required,
            self.checks.preparation,
            self.checks.before_push,
            self.checks.views,
            self.checks.clean_up
        );
        for (stage, names) in &self.checks.stages {
            if !names.is_empty() {
                let shown = names.join(", ");
                let _ = writeln!(out, "    {stage} {shown}");
            }
        }
        let local = match self.pool.local {
            PoolLocal::Absent => "absent",
            PoolLocal::Invalid => "invalid",
            PoolLocal::Unprepared => "unprepared",
            PoolLocal::Exhausted => "locally exhausted",
            PoolLocal::Stale => "stale local records",
            PoolLocal::Ready => "locally ready",
        };
        let _ = writeln!(
            out,
            "  Pool {local}, availability {}, run mode {}",
            word(self.pool.availability.status),
            self.pool.use_for_run.code
        );
        out
    }
}
