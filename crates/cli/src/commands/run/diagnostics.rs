//! Read-only run prerequisites and the validation shared by commands that take action.

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs::{self, File, TryLockError};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use serde::Serialize;
use time::OffsetDateTime;
use yw_client::checkout::Checkout;
use yw_client::git_dirs::GitDirs;
use yw_client::locations::Locations;
use yw_client::paths::{own_dir, plain};
use yw_client::worktree_pool::{read_settings, settings_file};
use yw_run::{AgentProfile, AgentProgram, Spent};
use yw_run_local::{
    ProgramError, Programs, RunSettings, WorktreeMode, choose_explicit, remakes_merges,
};

use crate::commands::worktree::pool::Pool;
use crate::failure::Failure;
use crate::hosts;

pub(super) fn require_pool(dirs: &GitDirs, mode: WorktreeMode) -> Result<(), Failure> {
    if mode == WorktreeMode::Pool {
        let main = dirs.main_work_tree().ok_or_else(missing_pool)?;
        if read_settings(dirs, &main)
            .map_err(|_| missing_pool())?
            .is_none()
        {
            return Err(missing_pool());
        }
    }
    Ok(())
}

fn missing_pool() -> Failure {
    Failure::refused(
        "run_pool_unavailable",
        "This run requires a configured worktree pool. Check yw worktree list and the pool settings.",
    )
}

/// The run settings of the repository, for work that is to follow all of them: refused where this
/// machine's Git cannot do what they ask.
pub(super) fn usable_settings(dirs: &GitDirs) -> Result<RunSettings, Failure> {
    let settings = settings(dirs)?;
    if settings.ci.as_ref().is_some_and(|ci| ci.bring_in_base)
        && !remakes_merges().is_ok_and(|able| able)
    {
        return Err(Failure::config(
            "git_too_old",
            "bring_in_base needs Git 2.41 or newer: the run makes the forge's merge again to compare it.",
        ));
    }
    Ok(settings)
}

/// The run settings of the repository as they read now.
pub(super) fn settings(dirs: &GitDirs) -> Result<RunSettings, Failure> {
    let path = own_dir(&plain(dirs.common_dir())).join(RunSettings::FILE);
    let text = fs::read_to_string(&path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            Failure::config(
                "no_run_settings",
                format!(
                    "{} does not exist. Name at least the check that says whether the work holds:\n\n\
                     [[run.checks]]\nname = \"tests\"\ncommand = \"cargo test\"",
                    path.display()
                ),
            )
        } else {
            Failure::config("unreadable_run_settings", "The run settings could not be read.")
        }
    })?;
    let mut settings = RunSettings::parse(&text).map_err(|error| {
        Failure::config(
            "invalid_run_settings",
            format!("{} is not valid: {error}", path.display()),
        )
    })?;
    if read_settings(dirs, &dirs.main_work_tree().ok_or_else(missing_pool)?)
        .map_err(|_| missing_pool())?
        .is_some()
    {
        settings.worktree = WorktreeMode::Pool;
    }
    Ok(settings)
}

pub(super) fn select(
    implementer: Option<&str>,
    reviewer: Option<&str>,
    lookup: &dyn Fn(&str) -> Option<String>,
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

fn executable(path: Option<&std::ffi::OsStr>, command: &str) -> bool {
    path.is_some_and(|path| {
        std::env::split_paths(path).any(|dir| {
            fs::metadata(dir.join(command))
                .is_ok_and(|entry| entry.is_file() && entry.permissions().mode() & 0o111 != 0)
        })
    })
}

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

fn profile(program: Result<&dyn AgentProgram, ProgramError>, profile: &AgentProfile) -> Profile {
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

/// What can be established without starting programs or contacting the server.
#[derive(Serialize)]
pub(in crate::commands) struct Report {
    settings: Finding,
    dependencies: BTreeMap<&'static str, Finding>,
    profiles: BTreeMap<&'static str, Profile>,
    limits: Option<Limits>,
    checks: Checks,
    pool: PoolReport,
}

pub(in crate::commands) fn inspect(cwd: &Path, env: &HashMap<String, String>) -> Report {
    let lookup = |name: &str| env.get(name).cloned();
    let dirs = GitDirs::around(cwd);
    let settings = dirs.as_ref().map_or_else(
        || Err(Failure::config("no_checkout", "No git checkout was found.")),
        usable_settings,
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
    let mut profiles = BTreeMap::new();
    let config = match &settings {
        Ok(settings) => {
            let selected = select(
                settings.implementer.as_deref(),
                settings.reviewer.as_deref(),
                &lookup,
            );
            let implementer = selected
                .as_ref()
                .map(|programs| programs.implementer)
                .map_err(|_| ())
                .or_else(|()| {
                    select(settings.implementer.as_deref(), None, &lookup).map(|p| p.implementer)
                });
            let reviewer = selected
                .as_ref()
                .map(|programs| programs.reviewer)
                .map_err(|_| ())
                .or_else(|()| {
                    select(settings.reviewer.as_deref(), None, &lookup).map(|p| p.implementer)
                });
            profiles.insert(
                "implementer",
                profile(implementer, &settings.implementer_profile),
            );
            profiles.insert("reviewer", profile(reviewer, &settings.reviewer_profile));
            Finding::new(Status::Verified, "settings_valid")
        }
        Err(failure) => Finding::new(
            Status::Blocked,
            match failure.code.as_str() {
                "no_checkout" => "no_checkout",
                "no_run_settings" => "no_run_settings",
                "unreadable_run_settings" => "unreadable_run_settings",
                "git_too_old" => "git_too_old",
                _ => "invalid_run_settings",
            },
        ),
    };
    let (checks, mode, limits) = match settings {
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
                stages: [
                    ("preparation", settings.prepare),
                    ("required", settings.checks),
                    ("before_push", settings.before_push),
                ]
                .into_iter()
                .map(|(stage, commands)| {
                    (
                        stage,
                        commands.into_iter().map(|command| command.name).collect(),
                    )
                })
                .collect(),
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

impl Report {
    pub(in crate::commands) fn text(&self) -> String {
        let mut out = String::new();
        let word = |status| match status {
            Status::Verified => "verified",
            Status::Blocked => "blocked",
            Status::LiveOnly => "live only",
        };
        let _ = writeln!(
            out,
            "Run settings {} ({})",
            word(self.settings.status),
            self.settings.code
        );
        for (name, finding) in &self.dependencies {
            let _ = writeln!(out, "  {name} {} ({})", word(finding.status), finding.code);
        }
        for (role, profile) in &self.profiles {
            let _ = writeln!(
                out,
                "  {role} {} ({}), hooks {} ({})",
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
                "    model {}, effort {}, timeout {timeout}",
                profile.model.as_deref().unwrap_or("host default"),
                profile
                    .reasoning_effort
                    .as_deref()
                    .unwrap_or("host default")
            );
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
            "  Checks {} ({} required, {} preparation, {} before push)",
            word(self.checks.finding.status),
            self.checks.required,
            self.checks.preparation,
            self.checks.before_push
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
