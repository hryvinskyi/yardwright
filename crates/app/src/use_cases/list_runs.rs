//! The list of the managed runs of the project's members.

use std::sync::Arc;

use yw_domain::handle::Handle;
use yw_domain::run::listener::RunMachine;
use yw_domain::run::listing::{RunBrief, RunLine, RunList, RunQuery};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::named::Names;
use crate::ports::Store;
use crate::work::Work;

/// A run in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedRun {
    /// The run, as the reader may read it.
    pub line: RunLine,
    /// Who runs it.
    pub holder: Handle,
    /// Where it stands and what it works on.
    pub brief: RunBrief,
}

/// The runs a member is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedRuns {
    /// The runs, in their order.
    pub runs: Vec<ListedRun>,
    /// Whether there are more of them.
    pub more: bool,
    /// How many of the reader's own runs are new to them, whatever they asked for.
    pub new: usize,
    /// The machine they asked for, when a run of theirs works there.
    pub machine: Option<RunMachine>,
}

/// Lists the runs of the reader, or of every member. What a run did, changed and told of its change is
/// not read: a project keeps its runs forever.
pub struct ListRuns {
    store: Arc<dyn Store>,
}

impl ListRuns {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
        }
    }

    /// The runs `query` asks for, as the caller may read them.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Store`] when the store fails.
    pub async fn execute(&self, actor: &Actor, query: &RunQuery) -> Result<ListedRuns, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let whose = (!query.everyone).then_some(actor.member);
        let mut lines = work.run_lines(actor.project, whose).await?;
        if query.needs_names() {
            let mut items = work.items_of_run_lines(actor.project, whose).await?;
            for line in &mut lines {
                line.items = items.remove(&line.run).unwrap_or_default();
            }
        }
        let RunList {
            runs,
            more,
            new,
            machine,
        } = RunList::of(actor.member, lines, query);
        let shown = runs.iter().map(|line| line.run.clone()).collect();
        let mut briefs = work.run_briefs(actor.project, &shown).await?;
        let names = Names::load(&mut work).await?;
        let runs = runs.into_iter().filter_map(|line| {
            let brief = briefs.remove(&line.run)?;
            Some(names.handle(line.member).map(|holder| ListedRun {
                line,
                holder,
                brief,
            }))
        });
        Ok(ListedRuns {
            runs: runs.collect::<Result<_, _>>()?,
            more,
            new,
            machine,
        })
    }
}
