//! The settings and the programs a run was started with, and whether they still hold.

use std::path::Path;

use yw_client::git_dirs::GitDirs;
use yw_run::{RunKey, State, Step};
use yw_run_local::{Programs, RunFile, RunSettings, WorktreeMode};

use super::super::agents::programs;
use super::super::diagnostics::{chosen, require_pool, run_file, usable_file};
use super::super::journal::Journal;
use super::super::journal::envelope::Unread;
use super::super::journal::record::{Policy, Record};
use super::refusals::unwritable;
use super::saved::principal;
use super::stepping::settle;
use super::tree::pooled;
use crate::context::Context;
use crate::failure::{Failure, sentence};

pub(super) fn policy(settings: &RunSettings, programs: &Programs<'_>, base_chosen: bool) -> Policy {
    Policy {
        settings: settings.clone(),
        base_chosen,
        implementer: programs.implementer.name().to_owned(),
        reviewer: programs.reviewer.name().to_owned(),
        isolations: programs
            .isolations
            .iter()
            .map(|(command, profile)| ((*command).to_owned(), profile.identity.clone()))
            .collect(),
    }
}

/// Whether the member who started the run chose its base for it alone.
pub(super) fn is_base_chosen(record: &Record) -> bool {
    let policy = record.policy.as_ref();
    policy.is_some_and(|policy| policy.base_chosen)
}

/// Whether another agent judges the work of the run, as the pipeline it began with says.
pub(super) fn is_reviewed(record: &Record) -> bool {
    record.progress.run.pipeline().has_review()
}

pub(super) fn pin_policy(
    journal: &Journal,
    record: &mut Record,
    settings: &RunSettings,
    programs: Option<&Programs<'_>>,
) -> Result<(), Failure> {
    let Some(programs) = programs else {
        return Ok(());
    };
    check_selected_isolations(programs)?;
    let selected = policy(settings, programs, is_base_chosen(record));
    if let Some(saved) = &record.policy {
        if *saved != selected {
            return Err(changed_policy(record.progress.run.key()));
        }
    } else {
        record.policy = Some(selected);
        journal
            .write(record)
            .map_err(|error| unwritable(record.progress.run.key(), &error))?;
    }
    Ok(())
}

pub(super) fn check_selected_isolations(programs: &Programs<'_>) -> Result<(), Failure> {
    for profile in programs.isolations.values() {
        (profile.unchanged)()
            .map_err(|error| Failure::config("agent_isolation", sentence(&error.to_string())))?;
    }
    Ok(())
}

/// Whether the run settings and the programs of a run, `reviewed` or not, are those `pinned`.
///
/// # Errors
/// That they are not, in words for its person.
pub(super) fn verify_active_policy(
    checkout: &Path,
    pinned: &Policy,
    reviewed: bool,
    ctx: &Context,
) -> Result<(), String> {
    let changed = || {
        "the run policy changed or could not be verified; start a new run with the intended settings".to_owned()
    };
    let dirs = GitDirs::at(checkout).ok_or_else(changed)?;
    let file = run_file(&dirs).map_err(|_| changed())?;
    let mut current = chosen(file, pinned.settings.profile.as_ref()).map_err(|_| changed())?;
    keep_what_it_started_with(&mut current, pinned);
    // How a run waits for the forge's checks can change for another run while this one works.
    current.ci.clone_from(&pinned.settings.ci);
    if current != pinned.settings {
        return Err(changed());
    }
    let selected = programs(&current, reviewed, ctx).map_err(|_| changed())?;
    if policy(&current, &selected, pinned.base_chosen) != *pinned {
        return Err(changed());
    }
    Ok(())
}

pub(super) fn saved_settings(record: &mut Record, dirs: &GitDirs) -> Result<RunSettings, Failure> {
    let mut current = as_started(&usable_file(dirs)?, record)?;
    require_pool(dirs, current.worktree)?;
    wait_as_now(record, &current);
    if let Some(policy) = &record.policy {
        keep_what_it_started_with(&mut current, policy);
    }
    current.limits = record.progress.run.limits();
    if record
        .policy
        .as_ref()
        .is_some_and(|policy| policy.settings != current)
    {
        return Err(changed_policy(record.progress.run.key()));
    }
    Ok(current)
}

/// How the run works by the run file as it is now, with the agents of the profile it was started
/// with.
fn as_started(file: &RunFile, record: &Record) -> Result<RunSettings, Failure> {
    let started = record.policy.as_ref();
    let Some(profile) = started.and_then(|policy| policy.settings.profile.as_ref()) else {
        return Ok(file.settings.clone());
    };
    file.with(profile).ok_or_else(|| {
        let key = record.progress.run.key();
        Failure::refused(
            "run_profile_gone",
            format!(
                "Run {key} works with the agents of the profile {profile}, which the run settings name no more. Put the profile back to continue, or stop the run and start a new one."
            ),
        )
    })
}

/// Gives work already underway what it started with: its allowances, which bound the work and judge
/// nothing, so they can change for another run while this one works; and the base its member chose
/// for it alone.
fn keep_what_it_started_with(current: &mut RunSettings, policy: &Policy) {
    let started = &policy.settings;
    if policy.base_chosen {
        current.base.clone_from(&started.base);
    }
    current.limits = started.limits;
    current.implementer_profile.timeout = started.implementer_profile.timeout;
    current.reviewer_profile.timeout = started.reviewer_profile.timeout;
}

/// Has the run wait for the forge's checks as `current` says: that is no part of what its work is
/// checked by. A run whose project no longer waits for them is left to the person.
pub(super) fn wait_as_now(record: &mut Record, current: &RunSettings) {
    if let Some(policy) = &mut record.policy {
        policy.settings.ci.clone_from(&current.ci);
    }
    if current.ci.is_none() && matches!(record.progress.run.state(), State::WaitingForCi(_)) {
        record.progress.run = settle(&record.progress.run, Step::Unanswered);
    }
}

/// Detects required pool mode, and a run that a newer yw wrote down, before any server or journal
/// changes.
pub(super) fn check_recorded_worktree(key: &RunKey, ctx: &Context) -> Result<(), Failure> {
    let locations = ctx.locations()?;
    for journal in Journal::all_under(locations.state_dir(), key, principal(ctx)) {
        match journal.read() {
            Ok(record) => require_recorded_worktree(&record)?,
            Err(Unread::Newer(newer)) => return Err(newer.refusal()),
            Err(Unread::Broken(_)) => {}
        }
    }
    Ok(())
}

pub(super) fn require_recorded_worktree(record: &Record) -> Result<(), Failure> {
    if let Some(dirs) = GitDirs::at(&record.checkout)
        && let Ok(RunFile { settings, .. }) = run_file(&dirs)
    {
        require_pool(&dirs, settings.worktree)?;
        if (settings.worktree == WorktreeMode::Pool) != pooled(record) {
            return Err(changed_policy(record.progress.run.key()));
        }
    }
    Ok(())
}

fn changed_policy(key: &RunKey) -> Failure {
    Failure::refused(
        "run_policy_changed",
        format!(
            "Run {key}'s policy changed. Restore its original run settings and hosts to continue, or stop it and start a new run."
        ),
    )
}
