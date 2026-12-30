//! What an order wants done, and the command of a person that does it.

use yw_client::api::RunOrderWork;
use yw_domain::run::start_point::{OpensAs, StartsFrom};
use yw_run::RunKey;

use super::super::super::order::{Wanted, fit_together, goes_on_in, unknown};
use super::super::super::work::new_key;
use crate::failure::Failure;

/// The run a process of the order works on; none when it only stops one.
pub(super) fn begins(wanted: &Wanted) -> Option<&RunKey> {
    match wanted {
        Wanted::Start { run, .. } | Wanted::Resume { run } | Wanted::BringInBase { run } => {
            Some(run)
        }
        Wanted::Stop { .. } => None,
    }
}

/// What an order wants, a run that is to begin named by a new key.
///
/// # Errors
/// A [`Failure`] for a start that this yw does not do, and for what only a machine is asked that says it
/// does it; and when no key can be made.
pub(super) fn wanted(work: &RunOrderWork) -> Result<Wanted, Failure> {
    Ok(match work {
        RunOrderWork::Start {
            item,
            areas,
            seen,
            base,
            profile,
            pipeline,
            from,
            branch,
            opens,
            run: _,
        } => {
            fit_together(base.as_ref(), from.as_ref(), branch.as_ref(), *opens)?;
            from.as_ref().map(goes_on_in).transpose()?;
            Wanted::Start {
                item: *item,
                areas: areas.clone(),
                seen: seen.clone(),
                base: base.clone(),
                profile: profile.clone(),
                pipeline: pipeline.clone(),
                from: from.clone().map(Box::new),
                branch: branch.clone(),
                opens: *opens,
                run: new_key()?,
            }
        }
        RunOrderWork::Stop { run } => Wanted::Stop { run: run.clone() },
        RunOrderWork::Resume { run } => Wanted::Resume { run: run.clone() },
        RunOrderWork::BringInBase { run } => Wanted::BringInBase { run: run.clone() },
        RunOrderWork::Publish { .. }
        | RunOrderWork::Retarget { .. }
        | RunOrderWork::GoOnFrom { .. } => {
            return Err(unknown());
        }
    })
}

/// The arguments of `yw run` that do what is wanted. Each value has been parsed into its own type,
/// and none of them can be read as an option.
pub(super) fn arguments(wanted: &Wanted) -> Vec<String> {
    match wanted {
        Wanted::Start {
            item,
            areas,
            base,
            profile,
            pipeline,
            from,
            branch,
            opens,
            seen: _,
            run: _,
        } => std::iter::once(item.to_string())
            .chain(areas.iter().map(|area| format!("--area={area}")))
            .chain(base.iter().map(|base| format!("--base={base}")))
            .chain(profile.iter().map(|name| format!("--profile={name}")))
            .chain(pipeline.iter().map(|name| format!("--pipeline={name}")))
            .chain(from.as_deref().map(|from| match from {
                StartsFrom::Pull(pull) => format!("--pull={}", pull.pr),
                StartsFrom::Run(run) => format!("--from={run}"),
            }))
            .chain(branch.iter().map(|name| format!("--branch={name}")))
            .chain(opens.iter().map(|opens| match opens {
                OpensAs::Draft => "--draft".to_owned(),
                OpensAs::Ready => "--ready".to_owned(),
            }))
            .collect(),
        Wanted::Stop { run } => vec!["stop".to_owned(), run.to_string()],
        Wanted::Resume { run } => vec!["resume".to_owned(), run.to_string()],
        Wanted::BringInBase { run } => vec!["bring-in-base".to_owned(), run.to_string()],
    }
}

#[cfg(test)]
#[path = "begin_tests.rs"]
mod tests;
