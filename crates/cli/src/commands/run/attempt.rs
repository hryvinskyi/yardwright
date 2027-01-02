//! An attempt at a task that is being compared: the work of a run in a repository of its own, up to
//! where the run would publish it. Nobody follows it, and nobody says anything to it.

use std::env::home_dir;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use yw_client::checkout::Checkout;
use yw_domain::commit::CommitSha;
use yw_domain::item::SendingKey;
use yw_domain::radar::BranchName;
use yw_run::output::OutputStage;
use yw_run::sessions::RunSessions;
use yw_run::{ItemBrief, Pipeline, Run, RunKey, Spent, Step, Workplace};
use yw_run_local::{
    Agent, Agents, Checker, Environment, Executors, Heard, Programs, Progress, Rounds, RunFile,
    RunSettings, Stage, StageEvent, StageMetric, StageRecords, StageResult, StartBranch, TreeError,
    TreeStart, Trees, Words, cleaning_records,
};

use super::super::agents::{environments, programs, run_variable};
use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::super::plugged_in::unusable;
pub(in crate::commands) use super::cleaning::CLEAN_UP_TIME;
use super::cleaning::LetGo;
use super::crew::{Crew, judges};
use super::destination::Goes;
use super::layout::{run_trees, runs_root};
use super::policy::policy;
use super::refusals::{held, unwritable};
use super::saved::{begin_stage, checkpoint};
use super::start::InitialRun;
use super::stepping::{broken, stepped};
use super::stop::stop_on_signals;
use crate::commands::stop_signals::signals;
use crate::context::Context;
use crate::failure::Failure;
use crate::guard::remote::Remote;

/// The branch that the work is on.
const BRANCH: &str = "work";

/// What the commit says that holds what was not committed when the work ended.
const LEFT: &str = "Work left when the attempt ended";

/// What an attempt is made with.
pub(in crate::commands) struct Attempt<'a> {
    /// The key that the hooks of its agents find it by.
    pub(in crate::commands) key: RunKey,
    /// The task, as its agents are told it.
    pub(in crate::commands) task: ItemBrief<'a>,
    /// What its agents are given.
    pub(in crate::commands) file: &'a RunFile,
    /// How it works.
    pub(in crate::commands) settings: &'a RunSettings,
    /// What is done in it, and in which order.
    pub(in crate::commands) pipeline: &'a Pipeline,
}

/// What came of an attempt.
pub(in crate::commands) struct Attempted {
    /// The run as it ended.
    pub(in crate::commands) run: Run,
    /// The stages of its work.
    pub(in crate::commands) stages: Vec<StageMetric>,
    /// The commit that holds all of its work; none where there was no tree, or the work could not
    /// be committed.
    pub(in crate::commands) done: Option<CommitSha>,
    /// What went wrong after it, and what did not go away.
    pub(in crate::commands) left: Vec<String>,
}

/// Why nothing came of an attempt.
pub(in crate::commands) enum NotMade {
    /// No agent of it began, so nothing was spent.
    NotBegun(Failure),
    /// Its agents had begun.
    BrokenOff(Failure),
}

/// What an attempt is written down in, and what surrounds it.
struct Around<'a> {
    journal: Journal,
    /// The project that its agents take it to be of.
    project: String,
    stop: &'a Arc<AtomicBool>,
    ctx: &'a Context,
}

/// The programs that agents work in who follow `pipeline` by these `settings` of the `file`, in the
/// directory and by the environment of `ctx`.
///
/// # Errors
/// A [`Failure`] when an attempt could not begin so.
pub(in crate::commands) fn programs_here(
    file: &RunFile,
    settings: &RunSettings,
    pipeline: &Pipeline,
    ctx: &Context,
) -> Result<Programs<'static>, Failure> {
    crew(file, settings, pipeline, ctx).map(|crew| crew.programs)
}

/// What the programs of an attempt find a variable to be, whose environment is that of `ctx`.
pub(in crate::commands) fn variable_of(ctx: &Context) -> impl Fn(&str) -> Option<OsString> {
    let locations = ctx.locations().ok();
    move |name| run_variable(ctx, locations.as_ref(), name)
}

fn crew(
    file: &RunFile,
    settings: &RunSettings,
    pipeline: &Pipeline,
    ctx: &Context,
) -> Result<Crew<'static>, Failure> {
    let reviewed = pipeline.has_review();
    let judges = judges(pipeline, settings, &ctx.cwd, &[], ctx);
    Ok(Crew {
        programs: programs(settings, reviewed, ctx)?,
        environments: environments(file, settings, reviewed, ctx)?,
        extensions: judges.map_err(|refused| unusable(&refused))?,
    })
}

/// The folder of the records of the attempt called `key`, by whose environment `ctx` has its journal kept.
///
/// # Errors
/// A [`Failure`] when that cannot be told.
pub(in crate::commands) fn records_of(key: &RunKey, ctx: &Context) -> Result<PathBuf, Failure> {
    let checkout = checkout_of(ctx)?;
    let remote = Remote::new(&checkout, &ctx.locations()?, ctx.env());
    Ok(Journal::of(remote.state.runs(), key, remote.principal()).records())
}

fn checkout_of(ctx: &Context) -> Result<Checkout, Failure> {
    ctx.checkout()?.ok_or_else(|| {
        let message = format!("{} names no project.", ctx.cwd.display());
        Failure::config("no_project_file", message)
    })
}

/// Cleans up by `settings` after the `tree` that the attempt called `key` left, whose process was cut
/// off and kept its `records`. What is printed goes into the folder `prints`. What was not cleaned up.
pub(in crate::commands) fn clean_up_left(
    key: &RunKey,
    tree: &Path,
    settings: &RunSettings,
    records: &Path,
    prints: &Path,
    ctx: &Context,
) -> Vec<String> {
    let trees = Trees::new(&ctx.cwd, &runs_root(&ctx.cwd));
    let goes = LetGo {
        run: key,
        tree,
        trees: &trees,
        settings,
        records,
    };
    if !goes.has_something() {
        return Vec::new();
    }
    let commands = if tree.is_dir() {
        &settings.clean_up[..]
    } else {
        &[]
    };
    let (stop, _heard) = signals();
    let printed = StageRecords::make(prints, "cleaning".to_owned(), OutputStage::Preparing, 1);
    goes.clean_up(commands, printed, stop, ctx)
}

/// Has nothing to say.
struct Silence;

impl Words for Silence {
    fn waiting(&self, _: &Run, _: Option<&RunSessions>) -> Heard {
        Heard::Nothing
    }

    fn written_down(&self, _: &SendingKey) {}
}

impl Attempt<'_> {
    /// Has the work done, until `stop` is raised at the latest, and takes its tree away. `ctx` is
    /// the attempt's own: its directory is the repository that was made for it, which stays, and by
    /// its environment the journal is kept.
    ///
    /// # Errors
    /// [`NotMade`] when its agents cannot work here, or when it cannot be written down.
    pub(in crate::commands) fn make(
        &self,
        stop: &Arc<AtomicBool>,
        ctx: &Context,
    ) -> Result<Attempted, NotMade> {
        let around = self.around(stop, ctx).map_err(NotMade::NotBegun)?;
        // The hooks of its agents look whether a process is at it.
        let driving = around.journal.drive();
        let driving = driving.map_err(|error| NotMade::NotBegun(unwritable(&self.key, &error)))?;
        let _driving = driving.ok_or_else(|| NotMade::NotBegun(held(&around.journal)))?;
        let (crew, trees, mut record) = self.ready(&around).map_err(NotMade::NotBegun)?;
        self.do_the_rounds(&crew, &trees, &around, &mut record)
            .map_err(NotMade::BrokenOff)?;
        let mut left = Vec::new();
        let place = record.progress.run.workplace().cloned();
        let done = place.and_then(|place| {
            let done = trees.rescue(&place, LEFT);
            self.take_away(&place, &trees, &around, &record, &mut left);
            done.map_err(|error| {
                let why = error.diagnostic();
                left.push(format!("its work could not be committed: {why}"));
            })
            .ok()
        });
        Ok(Attempted {
            run: record.progress.run,
            stages: record.stages,
            done,
            left,
        })
    }

    /// Who works, where, and what is written down before they begin.
    fn ready(&self, around: &Around<'_>) -> Result<(Crew<'static>, Trees, Record), Failure> {
        let (journal, ctx) = (&around.journal, around.ctx);
        let crew = crew(self.file, self.settings, self.pipeline, ctx)?;
        let mut record = self
            .first(&crew, ctx)
            .persist(|record| journal.write(record))
            .map_err(|error| unwritable(&self.key, &error))?;
        let trees = run_trees(&record);
        self.make_its_tree(&trees, journal, &mut record)?;
        Ok((crew, trees, record))
    }

    /// Its journal is where the hooks of its agents look for it.
    fn around<'a>(
        &self,
        stop: &'a Arc<AtomicBool>,
        ctx: &'a Context,
    ) -> Result<Around<'a>, Failure> {
        let checkout = checkout_of(ctx)?;
        let remote = Remote::new(&checkout, &ctx.locations()?, ctx.env());
        Ok(Around {
            journal: Journal::of(remote.state.runs(), &self.key, remote.principal()),
            project: remote.key.project.to_string(),
            stop,
            ctx,
        })
    }

    fn first(&self, crew: &Crew<'_>, ctx: &Context) -> InitialRun {
        let run = Run::new(self.key.clone(), self.task.id, self.settings.limits);
        let nowhere = "An attempt of a comparison publishes nothing.";
        InitialRun {
            title: self.task.title.to_owned(),
            text: self.task.text.to_owned(),
            files: Vec::new(),
            checkout: ctx.cwd.clone(),
            areas: Vec::new(),
            run: run.following(self.pipeline.clone()),
            policy: policy(self.settings, &crew.programs, &crew.extensions, true),
            related: Vec::new(),
            goes: Goes::Nowhere {
                base: self.settings.base.clone(),
                why: Box::new(Failure::refused("nothing_published", nowhere)),
            },
            beginning: None,
            agreed_fork_code: None,
            branch: None,
            profile: None,
        }
    }

    /// Makes the tree, or ends the run when there can be none.
    fn make_its_tree(
        &self,
        trees: &Trees,
        journal: &Journal,
        record: &mut Record,
    ) -> Result<(), Failure> {
        let (stage, started) = begin_stage(journal, record, Stage::Workspace)?;
        let made = self.tree(trees, |place| {
            record.preparing_tree = Some(place.clone());
            checkpoint(journal, record)
        })?;
        let step = match made {
            Ok(place) => Step::Assigned(place),
            Err(error) => broken(format!(
                "its tree could not be made: {}",
                error.diagnostic()
            )),
        };
        let result = StageResult::step(&step);
        record.stage(StageEvent::Finished(
            stage.finished(started.elapsed(), result),
        ));
        record.progress.run = stepped(&record.progress.run, step, Spent::default());
        record.preparing_tree = None;
        checkpoint(journal, record)
    }

    /// The tree, which `write_down` hears of before it is there.
    fn tree(
        &self,
        trees: &Trees,
        write_down: impl FnOnce(&Workplace) -> Result<(), Failure>,
    ) -> Result<Result<Workplace, TreeError>, Failure> {
        let name = match BranchName::parse(BRANCH) {
            Ok(name) => name,
            Err(error) => return Ok(Err(error.into())),
        };
        let start = TreeStart {
            base: &self.settings.base,
            branch: StartBranch::Free {
                name: &name,
                from: None,
            },
            is_pushed: false,
        };
        let place = match trees.reserve(&self.key, &start) {
            Ok(place) => place,
            Err(error) => return Ok(Err(error)),
        };
        write_down(&place)?;
        Ok(trees.materialize(&place, &start).map(|()| place))
    }

    /// Has the agents work, until the work could be published or ends before that.
    fn do_the_rounds(
        &self,
        crew: &Crew<'_>,
        trees: &Trees,
        around: &Around<'_>,
        record: &mut Record,
    ) -> Result<(), Failure> {
        let Around {
            journal,
            project,
            stop,
            ctx,
        } = around;
        let own = variable_of(ctx);
        let environment = || Environment::new(&own, &self.settings.variables);
        let agents = Agents::new(environment(), Agents::GRACE, Arc::clone(stop))
            .with_isolations(&crew.programs.isolations)
            .telling(&**journal.steps());
        let records = journal.records();
        let executors = Executors::new(self.settings, &crew.extensions, trees, &records);
        let checker =
            Checker::new(environment(), Agents::GRACE, Arc::clone(stop)).with_executors(&executors);
        let rounds = Rounds {
            agents: &agents,
            checker: &checker,
            trees,
            publisher: None,
            implementer: Agent {
                program: crew.programs.implementer,
                environment: &crew.environments.implementer,
            },
            reviewer: Agent {
                program: crew.programs.reviewer,
                environment: &crew.environments.reviewer,
            },
            settings: self.settings,
            extensions: &crew.extensions,
            project,
            records: &records,
            stop,
            words: &Silence,
            began_at: None,
            shown: None,
            pull_there: None,
            home: &home_dir().unwrap_or_default(),
        };
        let progress = record.progress.clone();
        let mut write_down = |progress: &Progress, stage: Option<StageEvent>| {
            record.progress = progress.clone();
            if let Some(stage) = stage {
                record.stage(stage);
            }
            journal.write(record)
        };
        let worked = rounds.work_for_publication(&self.task, progress, &[], &mut write_down);
        record.progress = worked.map_err(|error| unwritable(&self.key, &error))?;
        Ok(())
    }

    /// Cleans up after the tree and deletes it.
    fn take_away(
        &self,
        place: &Workplace,
        trees: &Trees,
        around: &Around<'_>,
        record: &Record,
        left: &mut Vec<String>,
    ) {
        let (tree, journal) = (&place.tree, &around.journal);
        let records = journal.records();
        let goes = LetGo {
            run: &self.key,
            tree,
            trees,
            settings: self.settings,
            records: &records,
        };
        if goes.has_something() {
            // The signal that ended the work may not end these, and the next one does.
            let (stop, _heard) = stop_on_signals(journal);
            let printed = cleaning_records(&records, &record.progress.run);
            left.extend(goes.clean_up(&self.settings.clean_up, printed, stop, around.ctx));
        }
        if let Err(error) = fs::remove_dir_all(tree)
            && tree.exists()
        {
            left.push(format!("{} could not be deleted: {error}", tree.display()));
        }
    }
}
