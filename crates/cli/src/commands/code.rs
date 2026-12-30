//! Questions to the code of one checkout, and to what the team published. What is learned of a checkout
//! is kept in the state directory of the client. A question to it asks no server.

mod adapters;
mod based;
mod desk;
mod team;
mod telling;
mod tools;

use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use yw_client::locations::Locations;
use yw_code_graph::{Anchor, Asking, Error, Graph, Synchronised, View};
use yw_code_model::answer::{Continuation, Link, ViewSide};
use yw_code_model::evidence::Confidence;
use yw_code_model::gaps::StopReason;
use yw_code_model::names::Language;
use yw_code_model::publication::Requirements;
use yw_code_model::reader::{Budget, CoverageLevel};
use yw_secret::model::shown;

use self::based::based;
use self::desk::Desk;
use self::telling::Beside;
use crate::cli::{CodeCommand, CodeOperation, Elsewhere, Walk};
use crate::failure::Failure;
use crate::hosts;
use crate::output::Printer;

/// A budget of time. It begins when it is first asked, so that reading the files of a large checkout
/// before that takes nothing of it.
struct Patience {
    most: Duration,
    began: OnceLock<Instant>,
}

impl Patience {
    const fn new(most: Duration) -> Self {
        Self {
            most,
            began: OnceLock::new(),
        }
    }
}

impl Budget for Patience {
    fn stop(&self) -> Option<StopReason> {
        let began = self.began.get_or_init(Instant::now);
        (began.elapsed() >= self.most).then_some(StopReason::Time)
    }
}

pub fn run(
    operation: CodeOperation,
    env: &HashMap<String, String>,
    printer: Printer,
) -> Result<(), Failure> {
    let state = Locations::from_env(&|key| env.get(key).cloned())
        .map_err(|error| Failure::config("no_directory", error.to_string()))?;
    let directory = std::env::current_dir().map_err(|_| failure(Error::Git))?;
    // The programs are listed and allowed without the graph, also when an entry of theirs is refused.
    let operation = match operation {
        CodeOperation::Code(CodeCommand::Adapters { command }) => {
            return adapters::run(command, &directory, env, printer);
        }
        other @ (CodeOperation::Code(_)
        | CodeOperation::Explore { .. }
        | CodeOperation::Impact { .. }) => other,
    };
    let Some(operation) = elsewhere(operation, env, printer)? else {
        return Ok(());
    };
    let state_dir = state.state_dir();
    let desk = Desk::new(directory, state_dir.to_owned(), env, printer)?;
    let var = |name: &str| env.get(name).cloned();
    if let CodeOperation::Code(CodeCommand::Mcp) = operation {
        return tools::serve(desk, hosts::session_of_server(var, state_dir));
    }
    let caller = hosts::session_of_shell(var, state_dir);
    let graph = desk.graph(caller.as_ref())?;
    let prunes = matches!(operation, CodeOperation::Code(CodeCommand::Prune(_)));
    let done = answer(operation, &graph, env, printer);
    drop(graph);
    desk.close(caller.as_ref());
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
                across,
            };
            let revision = source.revision();
            team::explore(query.join(" "), whole, revision, &walk, env, printer)?;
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
            if source.revision().is_some() {
                return Err(Failure::config(
                    "no_branch",
                    "What a commit changes is asked of its branch: pass --branch in the place of --rev.",
                ));
            }
            let whole = team::Whole {
                repo,
                branch,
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
            let (patience, more) = (Patience::new(walk.time.most()), walk.more());
            let again = walk.verify.then(|| Patience::new(walk.time.most()));
            let asking = asking(&walk, &patience, again.as_ref(), more.as_ref());
            let view = source.view();
            let answer = graph.explore(&view, &query.join(" "), &asking);
            let answer = answer.map_err(failure)?;
            let mut links = answer.result.links.iter();
            let can_verify =
                !walk.verify && more.is_none() && links.any(|link| can_ask(graph, link));
            let told = based(graph, &view, answer).map_err(failure)?;
            let beside = Beside {
                can_verify,
                restored: told.restored.as_ref(),
                ..Beside::default()
            };
            printer.show_foreign(&told, || telling::exploration(&told.answer, &beside));
            Ok(())
        }
        CodeOperation::Impact {
            base, source, walk, ..
        } => {
            let (patience, more) = (Patience::new(walk.time.most()), walk.more());
            let again = walk.verify.then(|| Patience::new(walk.time.most()));
            let asking = asking(&walk, &patience, again.as_ref(), more.as_ref());
            let view = source.view();
            let answer = graph.impact(base.as_deref().unwrap_or("HEAD"), &view, &asking);
            let answer = answer.map_err(failure)?;
            let consumers = answer.result.consumers.iter();
            let mut links = consumers
                .filter(|one| one.side == ViewSide::After)
                .map(|one| &one.link);
            let can_verify =
                !walk.verify && more.is_none() && links.any(|link| can_ask(graph, link));
            let told = based(graph, &view, answer).map_err(failure)?;
            let beside = Beside {
                can_verify,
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

/// Whether a use is only possible, and a program is allowed that may settle it.
fn can_ask(graph: &Graph, link: &Link) -> bool {
    link.confidence() == Confidence::Possible && graph.could_verify(link.path())
}

fn asking<'a>(
    walk: &Walk,
    budget: &'a Patience,
    verify: Option<&'a Patience>,
    more: Option<&'a Continuation>,
) -> Asking<'a> {
    Asking {
        limits: walk.limits(),
        budget,
        more,
        texts: walk.has_texts(),
        verify: verify.map(|budget| budget as &dyn Budget),
        ..Asking::default()
    }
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
            let (view, patience) = (source.view(), Patience::new(time.most()));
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
        | CodeCommand::Publications { .. }
        | CodeCommand::Back { .. }
        | CodeCommand::Catalog => {}
    }
    Ok(())
}

fn failure(error: Error) -> Failure {
    tracing::debug!(?error, "local code graph");
    Failure::config("code_graph", shown(&error.to_string()))
}

#[cfg(test)]
mod tests {
    use std::thread::sleep;

    use super::*;

    #[test]
    fn the_time_of_a_question_begins_with_the_work_on_it() {
        let patience = Patience::new(Duration::from_millis(200));
        sleep(Duration::from_millis(250));
        assert_eq!(patience.stop(), None);
        sleep(Duration::from_millis(250));
        assert_eq!(patience.stop(), Some(StopReason::Time));
    }
}
