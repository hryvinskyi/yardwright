//! What an order wants done, and the command of a person that does it.

use std::iter;

use yw_client::api::RunOrderWork;
use yw_domain::run::start_point::{FromPull, OpensAs, PullWay, StartsFrom};
use yw_run::RunKey;

use super::super::super::order::{Wanted, fit_together};
use super::super::super::work::new_key;
use crate::failure::Failure;

/// The run a process of the order works on; none when it only stops one.
pub(super) fn begins(wanted: &Wanted) -> Option<&RunKey> {
    match wanted {
        Wanted::Start { run, .. }
        | Wanted::Resume { run }
        | Wanted::BringInBase { run }
        | Wanted::Publish { run }
        | Wanted::Retarget { run, .. }
        | Wanted::GoOnFrom { run, .. } => Some(run),
        Wanted::Stop { .. } => None,
    }
}

/// What an order wants, a run that is to begin named by a new key.
///
/// # Errors
/// A [`Failure`] for a start whose choices do not go together, and when no key can be made.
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
        RunOrderWork::Publish { run } => Wanted::Publish { run: run.clone() },
        // Whether the pull request goes there already is seen when the order is carried out.
        RunOrderWork::Retarget {
            run,
            base,
            moved: _,
        } => Wanted::Retarget {
            run: run.clone(),
            base: base.clone(),
        },
        RunOrderWork::GoOnFrom { run, head } => Wanted::GoOnFrom {
            run: run.clone(),
            head: head.clone(),
        },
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
        } => iter::once(item.to_string())
            .chain(areas.iter().map(|area| format!("--area={area}")))
            .chain(base.iter().map(|base| format!("--base={base}")))
            .chain(profile.iter().map(|name| format!("--profile={name}")))
            .chain(pipeline.iter().map(|name| format!("--pipeline={name}")))
            .chain(from.iter().flat_map(|from| match &**from {
                StartsFrom::Pull(pull) => from_pull(pull),
                StartsFrom::Run(run) => vec![format!("--from={run}")],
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
        Wanted::Publish { run } => vec!["publish".to_owned(), run.to_string()],
        Wanted::Retarget { run, base } => {
            vec![
                "retarget".to_owned(),
                run.to_string(),
                format!("--base={base}"),
            ]
        }
        Wanted::GoOnFrom { run, head } => {
            vec!["go-on-from".to_owned(), run.to_string(), head.to_string()]
        }
    }
}

/// The options for a start from `pull`. The process reads from the order itself what was seen and agreed
/// to. Beside a pull request the word for its branch says nothing, so it is left out.
fn from_pull(pull: &FromPull) -> Vec<String> {
    let way = match pull.way {
        PullWay::Beside => Some("--beside"),
        PullWay::GoOn if pull.agreed.their_branch => Some("--push-to-their-branch"),
        PullWay::GoOn => None,
    };
    let fork_code = pull.agreed.fork_code.then_some("--run-fork-code");
    let agreed = way.into_iter().chain(fork_code).map(str::to_owned);
    iter::once(format!("--pull={}", pull.pr))
        .chain(agreed)
        .collect()
}

#[cfg(test)]
#[path = "begin_tests.rs"]
mod tests;
