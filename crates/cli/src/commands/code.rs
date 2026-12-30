//! Questions to the code of one checkout, and to what the team published. What is learned of a checkout
//! is kept in the state directory of the client. A question to it asks no server.

mod adapters;
mod based;
mod desk;
mod local;
mod measure;
mod team;
mod telling;
mod tools;

use std::collections::HashMap;
use std::sync::Arc;

use yw_client::ClientOptions;
use yw_client::locations::Locations;
use yw_code_graph::{Anchor, Error, Graph, Synchronised, View};
use yw_code_model::answer::{Link, ViewSide};
use yw_code_model::evidence::Confidence;
use yw_code_model::names::Language;
use yw_code_model::publication::Requirements;
use yw_code_model::reader::CoverageLevel;
use yw_secret::model::shown;

use self::based::based;
use self::local::{AWAITED, Patience};
use self::telling::Beside;
use crate::cli::{CodeCommand, CodeOperation, Elsewhere, Walk};
use crate::context::Context;
use crate::failure::Failure;
use crate::hosts::{self, HostSession};
use crate::output::Printer;

pub use self::adapters::Groups as AdapterGroups;
pub use self::desk::Desk;
pub use self::local::{GivenUp, HEAD, LocalAsk};
pub use self::team::OpenGraph;

pub fn run(
    operation: CodeOperation,
    env: &HashMap<String, String>,
    printer: Printer,
) -> Result<(), Failure> {
    let state = Locations::from_env(&|key| env.get(key).cloned())
        .map_err(|error| Failure::config("no_directory", error.to_string()))?;
    let directory = std::env::current_dir().map_err(|_| failure(Error::Git))?;
    let groups = Arc::<AdapterGroups>::default();
    // The programs are listed and allowed without the graph, also when an entry of theirs is refused, and
    // a measurement has a graph of its own.
    let operation = match operation {
        CodeOperation::Code(CodeCommand::Adapters { command }) => {
            return adapters::run(command, &directory, env, &groups, printer);
        }
        CodeOperation::Code(CodeCommand::Measure(args)) => {
            return measure::run(&args, &directory, printer);
        }
        other @ (CodeOperation::Code(_)
        | CodeOperation::Explore { .. }
        | CodeOperation::Impact { .. }) => other,
    };
    let Some(operation) = elsewhere(operation, env, printer)? else {
        return Ok(());
    };
    let state_dir = state.state_dir();
    let var = |name: &str| env.get(name).cloned();
    if let CodeOperation::Code(CodeCommand::Mcp) = operation {
        let ctx = Context::new(env.clone(), directory, printer, ClientOptions::default());
        return tools::serve(ctx, hosts::session_of_server(var, state_dir));
    }
    let desk = Desk::new(directory, state_dir.to_owned(), env, groups, printer)?;
    let caller = hosts::session_of_shell(var, state_dir);
    let caller = caller.as_ref().map(HostSession::name);
    let graph = desk.graph(caller.as_deref())?;
    let prunes = matches!(operation, CodeOperation::Code(CodeCommand::Prune(_)));
    let done = answer(operation, &graph, env, printer);
    drop(graph);
    desk.close(caller.as_deref());
    if prunes && done.is_ok() {
        desk.clear();
    }
    done
}

/// Does what needs no checkout, and gives back what does.
fn elsewhere(
    operation: CodeOperation,
    env: &HashMap<String, String>,
    printer: Printer,
) -> Result<Option<CodeOperation>, Failure> {
    match operation {
        CodeOperation::Explore {
            source,
            elsewhere:
                Elsewhere {
                    repo: Some(repo),
                    branch,
                    across,
                },
            walk,
            query,
        } => {
            let whole = team::Whole {
                repo,
                branch,
                revision: source.revision().map(str::to_owned),
                across,
            };
            team::explore(query.join(" "), whole, &walk, env, printer)?;
        }
        CodeOperation::Impact {
            base,
            source,
            elsewhere:
                Elsewhere {
                    repo: Some(repo),
                    branch,
                    across,
                },
            walk,
        } => {
            let whole = team::Whole {
                repo,
                branch,
                revision: source.revision().map(str::to_owned),
                across,
            };
            team::impact(whole, base.as_deref(), &walk, env, printer)?;
        }
        CodeOperation::Code(CodeCommand::Catalog) => team::catalog(env, printer)?,
        CodeOperation::Code(CodeCommand::Publications { repo, give_up }) => {
            team::publications(repo.as_deref(), give_up.as_ref(), env, printer)?;
        }
        CodeOperation::Code(CodeCommand::Back {
            branch,
            generation,
            repo,
        }) => team::back(repo.as_deref(), &branch, generation, env, printer)?,
        here @ (CodeOperation::Code(_)
        | CodeOperation::Explore { .. }
        | CodeOperation::Impact { .. }) => return Ok(Some(here)),
    }
    Ok(None)
}

/// Answers with the graph of the checkout.
fn answer(
    operation: CodeOperation,
    graph: &Graph,
    env: &HashMap<String, String>,
    printer: Printer,
) -> Result<(), Failure> {
    match operation {
        CodeOperation::Code(command) => maintain(command, graph, env, printer),
        CodeOperation::Explore {
            query,
            source,
            walk,
            ..
        } => {
            let asked = local(&walk, source.view());
            let told = asked.explore(graph, &query.join(" "), AWAITED);
            let told = told.map_err(failure)?;
            let links = told.answer.result.links.iter();
            let beside = Beside {
                can_verify: can_verify(graph, &asked, links),
                restored: told.restored.as_ref(),
                ..Beside::default()
            };
            printer.show_foreign(&told, || telling::exploration(&told.answer, &beside));
            Ok(())
        }
        CodeOperation::Impact {
            base, source, walk, ..
        } => {
            let asked = local(&walk, source.view());
            let told = asked.impact(graph, base.as_deref().unwrap_or(HEAD), AWAITED);
            let told = told.map_err(failure)?;
            let consumers = told.answer.result.consumers.iter();
            let links = consumers
                .filter(|one| one.side == ViewSide::After)
                .map(|one| &one.link);
            let beside = Beside {
                can_verify: can_verify(graph, &asked, links),
                restored: told.restored.as_ref(),
                ..Beside::default()
            };
            printer.show_foreign(&told, || telling::impact(&told.answer, &beside));
            Ok(())
        }
    }
}

/// How well the files of each language have to be covered. The highest level that is asked for a language
/// counts.
fn required(levels: Vec<(Language, CoverageLevel)>) -> Requirements {
    let mut required = Requirements::default();
    for (language, level) in levels {
        let least = required.languages.entry(language).or_insert(level);
        *least = level.max(*least);
    }
    required
}

/// Holds what was read against what had to be covered.
///
/// # Errors
/// A refusal when a file is covered below that.
fn covered(done: &Synchronised) -> Result<(), Failure> {
    if done.below.is_empty() {
        return Ok(());
    }
    let files = telling::files(done.below.len());
    let told = format!("{files} covered below the level that --require asks for.");
    Err(Failure::refused("coverage_required", told))
}

/// How the command line asks a question to these files.
fn local(walk: &Walk, view: View) -> LocalAsk {
    LocalAsk {
        view,
        limits: walk.limits(),
        more: walk.more(),
        texts: walk.has_texts(),
        verify: walk.verify,
        most: walk.time.most(),
    }
}

/// Whether asking the programs may settle a use of the answer that is only possible.
fn can_verify<'a>(graph: &Graph, asked: &LocalAsk, links: impl Iterator<Item = &'a Link>) -> bool {
    let mut possible = links.filter(|link| link.confidence() == Confidence::Possible);
    !asked.verify && asked.more.is_none() && possible.any(|link| graph.could_verify(link.path()))
}

fn maintain(
    command: CodeCommand,
    graph: &Graph,
    env: &HashMap<String, String>,
    printer: Printer,
) -> Result<(), Failure> {
    type Work = fn(&Graph, &View) -> yw_code_graph::Result<Synchronised>;
    let synchronised = |work: Work, view: &View| -> Result<(), Failure> {
        let done = work(graph, view).map_err(failure)?;
        printer.show_foreign(&done, || telling::synchronised(&done));
        Ok(())
    };
    match command {
        CodeCommand::Census(source) => {
            let census = graph.census(&source.view()).map_err(failure)?;
            printer.show_foreign(&census, || telling::census(&census));
        }
        CodeCommand::Index(source) => synchronised(Graph::rebuild, &source.view())?,
        CodeCommand::Sync {
            source,
            require,
            force,
        } => {
            let view = source.view();
            let anew = force.then(|| graph.rebuild(&view)).transpose();
            let anew = anew.map_err(failure)?;
            let done = graph.synchronise_requiring(&view, &required(require));
            let mut done = done.map_err(failure)?;
            if let Some(anew) = anew {
                done.did = anew.did;
            }
            let told = telling::Brought {
                saving: match view {
                    // Where something was restored already it did what it can.
                    View::Working | View::Staged
                        if !force
                            && graph.is_kept()
                            && graph.over(&view).map_err(failure)?.is_none() =>
                    {
                        team::saving(graph, env, printer, done.did.parsed)?
                    }
                    View::Working | View::Staged | View::Revision(_) => None,
                },
                done,
            };
            printer.show_foreign(&told, || telling::brought(&told));
            covered(&told.done).map_err(Failure::after_answer)?;
        }
        CodeCommand::Prune(source) => synchronised(Graph::prune, &source.view())?,
        CodeCommand::Status(source) => {
            let view = source.view();
            let told = telling::Known {
                status: graph.status(&view).map_err(failure)?,
                restored: graph.over(&view).map_err(failure)?,
                published: team::seen(graph, env, printer)?,
            };
            printer.show_foreign(&told, || telling::known(&told));
        }
        CodeCommand::Publish(args) => team::publish(args, graph, env, printer)?,
        CodeCommand::Restore(args) => team::restore(&args, graph, env, printer)?,
        CodeCommand::Type { source, time, at } => {
            let (view, patience) = (source.view(), Patience::new(time.most(), AWAITED));
            let answer = graph.type_at(&view, &at.path, at.place, &patience);
            let told = based(graph, &view, answer.map_err(failure)?).map_err(failure)?;
            let beside = Beside {
                restored: told.restored.as_ref(),
                ..Beside::default()
            };
            printer.show_foreign(&told, || telling::types(&told.answer, &beside));
        }
        CodeCommand::CheckAnchors {
            references,
            base,
            source,
        } => {
            let anchors = Anchor::read(&references).map_err(failure)?;
            let report = graph
                .check_anchors(&base, &source.view(), &anchors)
                .map_err(failure)?;
            printer.show_foreign(&report, || telling::anchors(&report));
        }
        CodeCommand::ImportScip { artifact, manifest } => {
            let imported = graph.import_scip(&artifact, &manifest).map_err(failure)?;
            printer.show_foreign(&imported, || telling::artifact(&imported));
        }
        CodeCommand::ImportCoverage { report, manifest } => {
            let observed = graph.import_coverage(&report, &manifest).map_err(failure)?;
            printer.show_foreign(&observed, || telling::observed(&observed));
        }
        // Answered before the graph is opened.
        CodeCommand::Adapters { .. }
        | CodeCommand::Mcp
        | CodeCommand::Measure(_)
        | CodeCommand::Publications { .. }
        | CodeCommand::Back { .. }
        | CodeCommand::Catalog => {}
    }
    Ok(())
}

/// The failure that an error of the graph of a checkout stands for.
pub fn failure(error: Error) -> Failure {
    tracing::debug!(?error, "local code graph");
    Failure::config("code_graph", shown(&error.to_string()))
}
