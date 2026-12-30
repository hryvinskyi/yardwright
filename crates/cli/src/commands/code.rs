//! Questions to the code of one checkout. What is learned of it is kept in the state directory of the
//! client, and no server is asked.

mod adapters;
mod desk;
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
use yw_code_model::publication::Requirements;
use yw_code_model::reader::Budget;
use yw_secret::model::shown;

use self::desk::Desk;
use crate::cli::{CodeCommand, CodeOperation, Walk};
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
    let state_dir = state.state_dir();
    let desk = Desk::new(directory, state_dir.to_owned(), env, printer)?;
    let var = |name: &str| env.get(name).cloned();
    if let CodeOperation::Code(CodeCommand::Mcp) = operation {
        return tools::serve(desk, hosts::session_of_server(var, state_dir));
    }
    let caller = hosts::session_of_shell(var, state_dir);
    let graph = desk.graph(caller.as_ref())?;
    let prunes = matches!(operation, CodeOperation::Code(CodeCommand::Prune(_)));
    let done = answer(operation, &graph, printer);
    drop(graph);
    desk.close(caller.as_ref());
    if prunes && done.is_ok() {
        desk.clear();
    }
    done
}

/// Answers with the graph of the checkout.
fn answer(operation: CodeOperation, graph: &Graph, printer: Printer) -> Result<(), Failure> {
    match operation {
        CodeOperation::Code(command) => maintain(command, graph, printer),
        CodeOperation::Explore {
            query,
            source,
            walk,
        } => {
            let (patience, more) = (Patience::new(walk.time.most()), walk.more());
            let again = walk.verify.then(|| Patience::new(walk.time.most()));
            let asking = asking(&walk, &patience, again.as_ref(), more.as_ref());
            let answer = graph.explore(&source.view(), &query.join(" "), &asking);
            let answer = answer.map_err(failure)?;
            let mut links = answer.result.links.iter();
            let could = !walk.verify && more.is_none() && links.any(|link| can_ask(graph, link));
            printer.show_foreign(&answer, || telling::exploration(&answer, could));
            Ok(())
        }
        CodeOperation::Impact { base, source, walk } => {
            let (patience, more) = (Patience::new(walk.time.most()), walk.more());
            let again = walk.verify.then(|| Patience::new(walk.time.most()));
            let asking = asking(&walk, &patience, again.as_ref(), more.as_ref());
            let answer = graph.impact(&base, &source.view(), &asking);
            let answer = answer.map_err(failure)?;
            let consumers = answer.result.consumers.iter();
            let mut links = consumers
                .filter(|one| one.side == ViewSide::After)
                .map(|one| &one.link);
            let could = !walk.verify && more.is_none() && links.any(|link| can_ask(graph, link));
            printer.show_foreign(&answer, || telling::impact(&answer, could));
            Ok(())
        }
    }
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

fn maintain(command: CodeCommand, graph: &Graph, printer: Printer) -> Result<(), Failure> {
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
        CodeCommand::Sync { source, require } => {
            let mut required = Requirements::default();
            for (language, level) in require {
                let least = required.languages.entry(language).or_insert(level);
                *least = level.max(*least);
            }
            let done = graph.synchronise_requiring(&source.view(), &required);
            let done = done.map_err(failure)?;
            printer.show_foreign(&done, || telling::synchronised(&done));
            if !done.below.is_empty() {
                let files = telling::files(done.below.len());
                let told = format!("{files} covered below the level that --require asks for.");
                return Err(Failure::refused("coverage_required", told).after_answer());
            }
        }
        CodeCommand::Prune(source) => synchronised(Graph::prune, &source.view())?,
        CodeCommand::Status(source) => {
            let status = graph.status(&source.view()).map_err(failure)?;
            printer.show_foreign(&status, || telling::status(&status));
        }
        CodeCommand::Type { source, time, at } => {
            let patience = Patience::new(time.most());
            let answer = graph.type_at(&source.view(), &at.path, at.place, &patience);
            let answer = answer.map_err(failure)?;
            printer.show_foreign(&answer, || telling::types(&answer));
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
        CodeCommand::Adapters { .. } | CodeCommand::Mcp => {}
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
