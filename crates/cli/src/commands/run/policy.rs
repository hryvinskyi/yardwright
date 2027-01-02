//! The settings and the programs a run was started with, and whether they still hold.

use std::path::Path;

use yw_client::git_dirs::GitDirs;
use yw_extension_host::MadeOf;
use yw_run::{Pipeline, RunKey, State, Step};
use yw_run_local::{
    AgentEnvironments, ExtensionPin, ExtensionRefused, Extensions, Programs, RunFile, RunSettings,
    WorktreeMode,
};

use super::super::agents::{environments, programs};
use super::super::journal::Journal;
use super::super::journal::envelope::Unread;
use super::super::journal::record::{Policy, Record};
use super::super::plugged_in::in_words;
use super::super::settings::{require_pool, run_file, usable_file};
use super::super::wording::{a_run_from_its_work, by_hand, released_for_a_run_beside};
use super::crew::{RunPrograms, judges};
use super::refusals::unwritable;
use super::saved::principal;
use super::stepping::settle;
use super::tree::pooled;
use crate::context::Context;
use crate::failure::{Failure, sentence};

pub(super) fn policy(
    settings: &RunSettings,
    programs: &Programs<'_>,
    extensions: &Extensions,
    base_chosen: bool,
) -> Policy {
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
        extensions: extensions.pins(),
    }
}

/// Whether the member who started the run chose its base for it alone.
pub(super) fn is_base_chosen(record: &Record) -> bool {
    let policy = record.policy.as_ref();
    policy.is_some_and(|policy| policy.base_chosen)
}

/// Whether another agent judges the work of the run, as the pipeline it began with says.
pub(in super::super) fn is_reviewed(record: &Record) -> bool {
    record.progress.run.pipeline().has_review()
}

pub(super) fn pin_policy(
    journal: &Journal,
    record: &mut Record,
    settings: &RunSettings,
    programs: Option<&RunPrograms<'_>>,
) -> Result<(), Failure> {
    let Some(RunPrograms { agents, extensions }) = programs else {
        return Ok(());
    };
    check_selected_isolations(agents)?;
    let selected = policy(settings, agents, extensions, is_base_chosen(record));
    if let Some(saved) = &record.policy {
        if *saved != selected {
            return Err(changed_policy(record));
        }
    } else {
        record.policy = Some(selected);
        journal
            .write(record)
            .map_err(|error| unwritable(record.progress.run.key(), &error))?;
    }
    Ok(())
}

/// Whether the reviewer of a run by `pinned`, `reviewed` or not, is that of `next`, and each program that
/// `pinned` proved to be kept apart is still the one that was proven, as far as `next` has it.
pub(super) fn keeps_what_was_proven(pinned: &Policy, next: &Policy, reviewed: bool) -> bool {
    let mut proven = pinned.isolations.iter();
    (!reviewed || pinned.reviewer == next.reviewer)
        && proven.all(|(command, identity)| {
            let now = next.isolations.get(command);
            now.is_none_or(|now| now == identity)
        })
}

pub(super) fn check_selected_isolations(programs: &Programs<'_>) -> Result<(), Failure> {
    for profile in programs.isolations.values() {
        (profile.unchanged)()
            .map_err(|error| Failure::config("agent_isolation", sentence(&error.to_string())))?;
    }
    Ok(())
}

/// Whether the run settings and the programs of a run by this `pipeline` are those `pinned`.
///
/// # Errors
/// That they are not, in words for its person.
pub(super) fn verify_active_policy(
    checkout: &Path,
    pinned: &Policy,
    pipeline: &Pipeline,
    ctx: &Context,
) -> Result<(), String> {
    let changed = || {
        "the run policy changed or could not be verified; start a new run with the intended settings".to_owned()
    };
    let dirs = GitDirs::at(checkout).ok_or_else(changed)?;
    let current = held_to(pinned, run_file(&dirs).map_err(|_| changed())?.settings);
    if current != pinned.settings {
        return Err(changed());
    }
    let agents = programs(&current, pipeline.has_review(), ctx).map_err(|_| changed())?;
    let judges = judges(pipeline, &current, checkout, &pinned.extensions, ctx);
    let extensions = judges.map_err(|refused| {
        if let ExtensionRefused::Changed { pin, .. } = refused {
            format!(
                "the extension '{}' changed after it judged the work; start a new run with the intended one",
                pin.id
            )
        } else {
            changed()
        }
    })?;
    if policy(&current, &agents, &extensions, pinned.base_chosen) != *pinned {
        return Err(changed());
    }
    Ok(())
}

/// What the variables hold by the run settings of `checkout` that a run by `pinned`, `reviewed` or not,
/// begins with. They still say what the run is held to, and have all that its agents are given.
///
/// # Errors
/// A [`Failure`] when they say something else, lack something or cannot be used any more.
pub(super) fn verify_unchanged(
    checkout: &Path,
    pinned: &Policy,
    reviewed: bool,
    ctx: &Context,
) -> Result<AgentEnvironments, Failure> {
    let changed = || {
        Failure::refused(
            "run_policy_changed",
            "The run settings changed while the run was starting, so it did not begin. Start it again.",
        )
    };
    let dirs = GitDirs::at(checkout).ok_or_else(changed)?;
    let file = run_file(&dirs)?;
    if held_to(pinned, file.settings.clone()) != pinned.settings {
        return Err(changed());
    }
    environments(&file, &pinned.settings, reviewed, ctx).map_err(|_| changed())
}

/// The settings that a run by `pinned` works by now that the file says `current`: they are those it
/// began with unless the file changed in what the run is held to.
fn held_to(pinned: &Policy, mut current: RunSettings) -> RunSettings {
    keep_what_it_started_with(&mut current, pinned);
    // How a run waits for the forge's checks can change for another run while this one works.
    current.ci.clone_from(&pinned.settings.ci);
    current
}

pub(super) fn saved_settings(record: &mut Record, dirs: &GitDirs) -> Result<RunSettings, Failure> {
    let mut current = usable_file(dirs)?.settings;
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
        return Err(changed_policy(record));
    }
    Ok(current)
}

/// Gives work already underway what it started with, or was given since: who does it, what it may take, what
/// it begins from, which files its tree gets, what cleans up after it and how its pull request looks. None
/// of that judges the work, so it can change for another run while this one works. What the work is checked
/// by, and which variables a command of it is given, is not here.
///
/// Whether the work is described is kept only by a run that began without it. The commits of one that
/// began with it bear the title of the item, which the settings may forbid by now.
fn keep_what_it_started_with(current: &mut RunSettings, policy: &Policy) {
    let RunSettings {
        implementer,
        reviewer,
        implementer_profile,
        reviewer_profile,
        profile,
        chosen,
        limits,
        base,
        branch_prefix,
        copy,
        clean_up,
        pull_request,
        own_template,
        describe,
        ..
    } = &policy.settings;
    current.implementer.clone_from(implementer);
    current.reviewer.clone_from(reviewer);
    current.implementer_profile.clone_from(implementer_profile);
    current.reviewer_profile.clone_from(reviewer_profile);
    current.profile.clone_from(profile);
    current.chosen.clone_from(chosen);
    current.limits = *limits;
    current.base.clone_from(base);
    current.branch_prefix.clone_from(branch_prefix);
    current.copy.clone_from(copy);
    current.clean_up.clone_from(clean_up);
    current.pull_request = *pull_request;
    current.own_template.clone_from(own_template);
    current.describe &= describe;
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
            return Err(changed_policy(record));
        }
    }
    Ok(())
}

/// Refuses to have the run in `record` go on by other settings or programs than it began with, and says how
/// its work goes on without those. A stop ends no run whose pull request is open, and is refused for one that
/// may have pushed.
pub(super) fn changed_policy(record: &Record) -> Failure {
    let key = record.progress.run.key();
    let instead = without_what_it_began_with(record);
    Failure::refused(
        "run_policy_changed",
        format!(
            "Run {key}'s policy changed. Restore its original run settings and hosts to continue{instead}"
        ),
    )
}

/// The same where the extension of this `pin`, which the run began with, is another one now, or cannot be
/// used any more for the reason `why`.
pub(super) fn extension_changed(
    record: &Record,
    pin: &ExtensionPin,
    why: Option<&ExtensionRefused>,
) -> Failure {
    let ExtensionPin { id, version, .. } = pin;
    let key = record.progress.run.key();
    let instead = without_what_it_began_with(record);
    let because = |why: &str| match pin.made_of {
        MadeOf::Program { .. } | MadeOf::Module { .. } => format!(
            "The extension '{id}' is not the one any more that run {key} works with{why}. Put its version {version} back as it was to continue{instead}"
        ),
        MadeOf::BuiltIn => format!(
            "yw was updated since run {key} began, and its check '{id}' is not the version {version} any more that the run works with{why}. Go back to the yw that it began with to continue{instead}"
        ),
    };
    let refused = |why: &str| Failure::refused("run_policy_changed", because(why));
    match why {
        None => refused(""),
        // The reason repeats lines of the manifest.
        Some(why) => refused(&format!(" ({})", in_words(why))).telling(because("")),
    }
}

/// How the work of the run in `record` goes on without the settings and programs that it began with, to follow
/// how it does with them.
fn without_what_it_began_with(record: &Record) -> String {
    let run = &record.progress.run;
    let key = run.key();
    if run.state().plain().is_over() {
        ".".to_owned()
    } else if let Some(pull) = record.shown_in() {
        format!(", or {}.", released_for_a_run_beside(record, pull))
    } else if let Some(attempt) = &record.publication {
        format!(". {}", by_hand(&attempt.target.branch))
    } else {
        format!(
            ", or end it by yw run stop {key} and begin {}.",
            a_run_from_its_work(record)
        )
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::fs;

    use serde_json::json;
    use yw_client::ClientOptions;
    use yw_domain::run::copied::CopiedPaths;
    use yw_domain::run::tools::VariableValue;
    use yw_run::PublicationPhase;
    use yw_run_local::CheckCommand;

    use super::super::start::initial_journal::initial;
    use super::*;
    use crate::commands::run::journal::record::CiOutcome;
    use crate::commands::run::journal::record::tests::attempt;
    use crate::commands::run::order::{Refusal, SAID_THERE};
    use crate::commands::run::sample::{published, record};
    use crate::output::Printer;

    /// What comes of the turn of a run by `pinned` to begin, when the run settings then say this.
    fn at_its_turn(pinned: &Policy, says: &str) -> Result<AgentEnvironments, Failure> {
        let checkout = tempfile::tempdir().unwrap();
        let settings = checkout.path().join(".git/yw/run.toml");
        fs::create_dir_all(settings.parent().unwrap()).unwrap();
        fs::write(settings, says).unwrap();
        let (cwd, printer) = (checkout.path().to_owned(), Printer::new(false, false));
        let ctx = Context::new(HashMap::new(), cwd, printer, ClientOptions::default());
        verify_unchanged(checkout.path(), pinned, true, &ctx)
    }

    #[test]
    fn only_work_that_began_without_a_description_keeps_how_it_is_described() {
        // What the settings say when the run begins, what they say now, and what holds for it.
        for (began, now, holds) in [
            (false, true, false),
            (true, false, false),
            (true, true, true),
        ] {
            let record = initial().persist(|_| Ok(())).unwrap();
            let mut policy = record.policy.unwrap();
            policy.settings.describe = began;
            let mut current = policy.settings.clone();
            current.describe = now;
            keep_what_it_started_with(&mut current, &policy);
            assert_eq!(current.describe, holds, "{began} {now}");
        }
    }

    /// Also that there are none, which is how the code of a fork is kept from them.
    #[test]
    fn a_run_keeps_the_files_to_copy_that_it_began_with() {
        let copied = |file: &str| CopiedPaths::parse(vec![file.to_owned()]).unwrap();
        for began in [copied("config/local.toml"), CopiedPaths::default()] {
            let record = initial().persist(|_| Ok(())).unwrap();
            let mut policy = record.policy.unwrap();
            policy.settings.copy = began;
            let mut current = policy.settings.clone();
            current.copy = copied("fixtures/private");
            assert_eq!(held_to(&policy, current), policy.settings);
        }
    }

    #[test]
    fn a_run_begins_although_the_file_says_anew_what_no_run_is_held_to() {
        let pinned = initial().persist(|_| Ok(())).unwrap().policy.unwrap();
        let says = "[run]\nbase = 'main'\ncopy = ['config/local.toml']\nbranch_prefix = 'night'\n\
                    [run.implementer_profile]\ntimeout = '75m'\n\
                    [run.pull_request]\ndraft = true\n\
                    [run.ci]\ncomment = '/ship {commit}'\n\
                    [[run.clean_up]]\nname = 'stack'\ncommand = 'make down'\n\
                    [[run.checks]]\nname = 'build'\ncommand = 'true'\n";
        at_its_turn(&pinned, says).unwrap();
    }

    #[test]
    fn a_run_begins_with_what_its_variables_hold_at_its_turn_and_not_once_one_is_gone() {
        let says = |environment: &str| {
            format!(
                "[run.implementer_profile]\nenvironment = {{ {environment} }}\n\
                 [[run.checks]]\nname = 'build'\ncommand = 'true'\n"
            )
        };
        let mut pinned = initial().persist(|_| Ok(())).unwrap().policy.unwrap();
        let began = RunFile::parse(&says("LOG_LEVEL = 'debug'"));
        pinned.settings = began.unwrap().settings;
        let given = at_its_turn(&pinned, &says("LOG_LEVEL = 'warn'")).unwrap();
        let level = given.implementer.value(&"LOG_LEVEL".parse().unwrap());
        assert_eq!(level.map(VariableValue::as_str), Some("warn"));
        let gone = at_its_turn(&pinned, &says("REGION = 'eu'")).unwrap_err();
        assert_eq!(gone.code, "run_policy_changed");
    }

    #[test]
    fn what_a_manifest_holds_stays_on_the_machine_when_its_extension_is_another_one_now() {
        let pin: ExtensionPin = serde_json::from_value(json!({
            "id": "example.licences", "version": "1.4.0", "protocol": 1,
            "manifest": "a".repeat(64), "program": "b".repeat(64),
        }))
        .unwrap();
        let why = ExtensionRefused::NotGiven {
            id: pin.id.clone(),
            variable: "LICENCES_TOKEN".to_owned(),
        };
        let run = record(Vec::new(), true);
        let known = Refusal::of(&extension_changed(&run, &pin, None), &[]);
        assert!(known.why.contains("version 1.4.0 back"), "{known:?}");
        let refusal = Refusal::of(&extension_changed(&run, &pin, Some(&why)), &[]);
        assert!(refusal.in_full().contains("LICENCES_TOKEN"), "{refusal:?}");
        assert_eq!(refusal.why, format!("{} {SAID_THERE}", known.why));
    }

    #[test]
    fn a_program_the_run_had_before_is_the_one_that_was_proven_and_its_reviewer_stays() {
        let proven = |reviewer: &str, isolations: &[(&str, &str)]| {
            let mut policy = initial().persist(|_| Ok(())).unwrap().policy.unwrap();
            policy.reviewer = reviewer.to_owned();
            let isolations = isolations.iter().copied();
            policy.isolations = isolations
                .map(|(command, identity)| (command.to_owned(), identity.to_owned()))
                .collect();
            policy
        };
        let pinned = proven("reader", &[("reader", "one")]);
        let both = [("reader", "one"), ("writer", "two")];
        for (next, reviewed, stays) in [
            (proven("reader", &both), true, true),
            (proven("reader", &[("reader", "two")]), true, false),
            (proven("writer", &[("reader", "one")]), true, false),
            (proven("writer", &[("reader", "one")]), false, true),
        ] {
            let kept = keeps_what_was_proven(&pinned, &next, reviewed);
            assert_eq!(kept, stays, "{next:?} {reviewed}");
        }
    }

    #[test]
    fn a_run_whose_policy_changed_says_how_the_work_goes_on_without_what_it_began_with() {
        let mut pushing = record(vec![], true);
        pushing.publication = Some(attempt("Bills were a cent off.", PublicationPhase::Push));
        let stop = "yw run stop r-0123456789ab";
        let from = "yw run 1 --from r-0123456789ab.";
        let release = "yw release 1";
        let beside = "yw run 1 --pull 7 --beside.";
        let by_hand = "push yourself";
        for (record, says) in [
            (record(vec![], true), &[stop, from][..]),
            (published(CiOutcome::Accepted, false), &[release, beside]),
            (pushing, &[by_hand]),
            (record(vec![Step::Stopped], true), &[]),
        ] {
            let failure = changed_policy(&record);
            assert_eq!(failure.code, "run_policy_changed");
            let said = failure.message;
            assert!(said.contains("Restore its original run settings"), "{said}");
            for way in [stop, from, release, beside, by_hand] {
                assert_eq!(said.contains(way), says.contains(&way), "{way}: {said}");
            }
            assert!(!said.contains("start a new run"), "{said}");
        }
    }

    #[test]
    fn a_run_is_cleaned_up_after_as_when_it_began() {
        let record = initial().persist(|_| Ok(())).unwrap();
        let mut policy = record.policy.unwrap();
        let commands = |command: &str| {
            let name = "stack".to_owned();
            let command = command.to_owned();
            vec![CheckCommand {
                name,
                command,
                on: None,
            }]
        };
        policy.settings.clean_up = commands("make down");
        let mut current = policy.settings.clone();
        current.clean_up = commands("make clean");
        keep_what_it_started_with(&mut current, &policy);
        assert_eq!(current, policy.settings);
    }
}
