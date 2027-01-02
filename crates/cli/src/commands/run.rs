//! `yw run`: a work item handed to agents on this machine, from its tree and its claim to the pull
//! request a person decides on. The run's rules live in `yw-run`, the work on this machine in
//! `yw-run-local`; this command reads the item and the settings, tells the server what the run
//! holds and how it ended, and keeps the run's journal.

#[cfg(unix)]
mod agent_copies;
#[cfg(unix)]
mod agents;
pub(crate) mod binding;
#[cfg(unix)]
pub(super) mod busy;
#[cfg(unix)]
mod closed;
#[cfg(unix)]
pub(super) mod diagnostics;
#[cfg(unix)]
mod item_files;
#[cfg(unix)]
mod journal;
#[cfg(unix)]
mod lease;
#[cfg(test)]
#[cfg(unix)]
#[path = "run/lease/tests.rs"]
mod lease_tests;
#[cfg(unix)]
mod listen;
#[cfg(unix)]
mod order;
#[cfg(unix)]
mod patience;
#[cfg(unix)]
mod pipelines;
#[cfg(unix)]
mod plugged_in;
#[cfg(unix)]
mod reconcile;
#[cfg(unix)]
mod report;
#[cfg(test)]
#[cfg(unix)]
mod sample;
#[cfg(unix)]
mod settings;
#[cfg(unix)]
mod setup;
#[cfg(unix)]
mod steps;
#[cfg(unix)]
mod takeover;
pub(crate) mod unfinished_copies;
#[cfg(unix)]
mod way_back;
#[cfg(unix)]
mod word_pictures;
#[cfg(unix)]
mod wording;
#[cfg(unix)]
mod words;
#[cfg(unix)]
mod work;

#[cfg(unix)]
pub(super) use self::{
    agents::run_variable,
    pipelines::{Descriptions, fits_settings},
    settings::{NONE_YET, run_file},
    setup::{COMPARES, NotPut, Place, Surveyed, price_for},
    wording::cause,
    work::attempt,
};

#[cfg(unix)]
use {
    crate::cli::RunArgs, crate::context::Context, crate::failure::Failure, std::path::Path,
    yw_domain::run::start_point::Agreed, yw_run::RunKey,
};

/// Has the run go on for this `aim`, as somebody typed or as the order at this path asks.
#[cfg(unix)]
async fn go_on_for(
    run: &RunKey,
    order: Option<&Path>,
    aim: &work::Aim,
    ctx: &Context,
) -> Result<(), Failure> {
    let Some(order) = order else {
        return work::resume(run, aim, None, ctx).await;
    };
    order::carry_out(order, ctx, async |order| {
        work::go_on_as_ordered(order, aim, ctx).await
    })
    .await
}

/// Runs `yw run`.
///
/// # Errors
/// The [`Failure`] that stopped it.
#[cfg(unix)]
pub async fn run(args: RunArgs, ctx: &Context) -> Result<(), Failure> {
    use self::words::{Telling, ToSay};
    use crate::cli::{PipelinesLook, RunAction};
    match args.action {
        Some(RunAction::Preflight) => {
            let report = diagnostics::inspect(&ctx.cwd, ctx.env());
            ctx.printer.show(&report, || report.text());
            Ok(())
        }
        Some(RunAction::Pipelines { look: None }) => pipelines::list(ctx),
        Some(RunAction::Pipelines {
            look: Some(PipelinesLook::Show { name }),
        }) => pipelines::show(&name, ctx),
        Some(RunAction::Pipelines {
            look:
                Some(PipelinesLook::Try {
                    name,
                    outcomes,
                    changed,
                }),
        }) => pipelines::foresee(&name, outcomes, changed, ctx),
        Some(RunAction::Pipelines {
            look: Some(PipelinesLook::Versions { name, version }),
        }) => pipelines::versions(&name, version, ctx),
        Some(RunAction::Pipelines {
            look: Some(PipelinesLook::Diff { name, from, to }),
        }) => pipelines::difference(&name, from, to, ctx),
        Some(RunAction::Status) => work::status(ctx).await,
        Some(RunAction::Reconcile { run }) => reconcile::run(&run, ctx).await,
        Some(RunAction::Listen {
            at_once,
            commands_from_browser,
        }) => listen::listen(at_once, commands_from_browser, ctx).await,
        Some(RunAction::Resume { run, order }) => {
            go_on_for(&run, order.as_deref(), &work::Aim::GoOn, ctx).await
        }
        Some(RunAction::BringInBase { run, order }) => {
            go_on_for(&run, order.as_deref(), &work::Aim::BringInBase, ctx).await
        }
        Some(RunAction::Publish { run, order }) => {
            go_on_for(&run, order.as_deref(), &work::Aim::Publish, ctx).await
        }
        Some(RunAction::Retarget { run, base, order }) => {
            go_on_for(&run, order.as_deref(), &work::Aim::Retarget { base }, ctx).await
        }
        Some(RunAction::GoOnFrom { run, commit, order }) => {
            go_on_for(&run, order.as_deref(), &work::Aim::GoOnFrom { commit }, ctx).await
        }
        Some(RunAction::Stop { run, order: None }) => work::stop(&run, ctx).await,
        Some(RunAction::Stop {
            order: Some(order), ..
        }) => {
            order::carry_out(&order, ctx, async |order| {
                work::stop_as_ordered(order, ctx).await
            })
            .await
        }
        Some(RunAction::Log { run, output: None }) => work::printed::log(&run, ctx),
        Some(RunAction::Log {
            run,
            output: Some(output),
        }) => work::printed::output(&run, output, ctx),
        Some(RunAction::Tree {
            run,
            close: false,
            once_over: _,
            in_turn,
        }) => work::opened::open(&run, in_turn, ctx),
        Some(RunAction::Tree {
            run,
            close: true,
            once_over: false,
            in_turn,
        }) => work::opened::close(&run, in_turn, ctx),
        Some(RunAction::Tree {
            run,
            close: true,
            once_over: true,
            in_turn,
        }) => work::opened::close_once_over(&run, in_turn, ctx).await,
        Some(RunAction::Conflicts { run }) => work::conflicts::conflicts(&run, ctx),
        Some(RunAction::Delete {
            run,
            with_commits,
            noted,
        }) => work::deleted::delete(&run, with_commits.as_ref(), noted, ctx).await,
        Some(RunAction::Watch { run, once }) => {
            let patience = if once {
                work::Patience::Once
            } else {
                work::Patience::Endless
            };
            work::watch(&run, patience, ctx).await
        }
        Some(RunAction::Answer { run, answer }) => work::answer(&run, answer, ctx).await,
        Some(RunAction::Tell {
            run,
            words,
            instead,
            pictures,
            wish,
            take_back,
        }) => {
            let telling = if take_back {
                Telling::TakeBack
            } else {
                Telling::Say(ToSay {
                    words: words.as_deref().unwrap_or(words::LOOK_OVER),
                    pictures: &pictures,
                    instead,
                    wish: wish.asked(),
                })
            };
            words::tell(&run, &telling, ctx).await
        }
        None => {
            let opens = args.opens();
            let key = args.key.ok_or_else(|| {
                Failure::config(
                    "invalid_arguments",
                    "Name the work item to run: yw run <item>.",
                )
            })?;
            let start = work::Start {
                key,
                opens,
                areas: args.areas,
                related: args.related,
                base: args.base,
                pull: args.pull.map(|name| work::PullChoice {
                    name,
                    beside: args.beside,
                    agreed: Agreed {
                        their_branch: args.push_to_their_branch,
                        fork_code: args.run_fork_code,
                    },
                }),
                from: args.from,
                fork_code: args.run_fork_code,
                branch: args.branch,
                profile: args.profile,
                pipeline: args.pipeline,
                wait_for_answers: args.wait_for_answers,
            };
            match args.order {
                None => work::start(start, None, ctx).await,
                Some(order) => {
                    order::carry_out(&order, ctx, async |order| {
                        work::start(start, Some(order), ctx).await
                    })
                    .await
                }
            }
        }
    }
}
