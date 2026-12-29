//! What members ask of the checkout: how the runs of this repository work here, and the names of its files.

use std::collections::BTreeSet;
use std::time::Instant;

use yw_client::git_dirs::GitDirs;
use yw_domain::run::commands::{CommandsAnswer, CommandsClosed, CommandsWant};
use yw_domain::run::machine_ask::{MachineAnswer, MachineAsk};
use yw_domain::run::setup::{SealedText, SetupAnswer, SetupClosed, SetupWant};
use yw_domain::run::tools::{AgentVariables, ToolsAnswer, ToolsClosed, ToolsWant};
use yw_run::RunKey;

use super::super::super::journal::record::Record;
use super::super::super::setup::{AtWork, OpenRuns, Setups, Told};
use super::super::super::work::is_reviewed;
use super::super::decide::{Here, Standing};
use super::super::runs::{Runs, standing, written};
use super::super::sealed_asks::{Opened, SealedAsks};
use super::Desk;
use crate::context::{Connection, Context};

/// The runs of the project on this machine. They are read when they are looked for; what is said beside
/// them is as it was when the listener last looked at the machine.
pub(super) struct ProjectRuns {
    runs: Runs,
    over: BTreeSet<RunKey>,
    /// Those that were not over.
    known: BTreeSet<RunKey>,
    /// Those that a process is at or on its way to.
    driven: BTreeSet<RunKey>,
}

impl Desk {
    /// Tells how runs work here, has them work in another way from now on, or names the files of the
    /// checkout. There is no answer when nothing can be said now, and still there can be news of what was
    /// done. What is sealed is for `sealed_asks`, which a listener has that takes commands.
    pub async fn setup(
        &mut self,
        want: SetupWant,
        here: &Here,
        sealed_asks: Option<&mut SealedAsks>,
        connection: &Connection,
        ctx: &Context,
    ) -> Told<Option<SetupAnswer>> {
        let closed = SetupAnswer::Closed(SetupClosed::NoFile).into();
        let told = match want {
            SetupWant::Read => {
                let read = |setups: &Setups, runs: &ProjectRuns| {
                    setups.read(&runs.at_work(setups.dirs())).into()
                };
                self.with_setups(here, ctx, closed, read).await
            }
            SetupWant::Change { key, seen, wanted } => {
                let change = move |setups: &Setups, runs: &ProjectRuns| {
                    setups.change(&key, &seen, &wanted, || runs.at_work(setups.dirs()))
                };
                self.with_setups(here, ctx, closed, change).await
            }
            SetupWant::Sealed { sealed } => match sealed_asks {
                None => Some(SetupAnswer::Closed(SetupClosed::Commands).into()),
                Some(asks) => {
                    return self
                        .sealed_answer(&sealed, asks, here, connection, ctx)
                        .await;
                }
            },
            SetupWant::Files { sought } => {
                Some(SetupAnswer::Files(self.files_here(sought).await).into())
            }
        };
        told.map_or_else(|| None.into(), |told| told.map(Some))
    }

    /// Does what is asked under the seal, once for each ask.
    async fn sealed_answer(
        &mut self,
        sealed: &SealedText,
        asks: &mut SealedAsks,
        here: &Here,
        connection: &Connection,
        ctx: &Context,
    ) -> Told<Option<SetupAnswer>> {
        let (number, ask) = match asks.open(sealed, Instant::now()) {
            Opened::New(number, ask) => (number, ask),
            Opened::Again(answer) => return answer.map(SetupAnswer::Sealed).into(),
            Opened::Not => return Some(SetupAnswer::NotOpened).into(),
        };
        let told = match ask {
            Some(MachineAsk::Commands(want)) => {
                let Some(told) = self.commands(want, here, ctx).await else {
                    return None.into();
                };
                told.map(MachineAnswer::Commands)
            }
            Some(MachineAsk::Pool(want)) => {
                let Some(told) = self.pool(want, here, connection, ctx).await else {
                    return None.into();
                };
                told.map(MachineAnswer::Pool)
            }
            Some(MachineAsk::Tools(want)) => {
                let Some(told) = self.tools(want, here, ctx).await else {
                    return None.into();
                };
                told.map(MachineAnswer::Tools)
            }
            None => MachineAnswer::NotUnderstood.into(),
        };
        told.map(|answer| asks.answer(number, &answer).map(SetupAnswer::Sealed))
    }

    /// Tells what runs execute here, or has them execute something else from now on; `None` when nothing
    /// can be said now.
    async fn commands(
        &self,
        want: CommandsWant,
        here: &Here,
        ctx: &Context,
    ) -> Option<Told<CommandsAnswer>> {
        let closed = CommandsAnswer::Closed(CommandsClosed::NoFile).into();
        match want {
            CommandsWant::Read { .. } => {
                let read = |setups: &Setups, _: &ProjectRuns| setups.commands().into();
                self.with_setups(here, ctx, closed, read).await
            }
            CommandsWant::Change {
                key,
                seen,
                wanted,
                despite,
            } => {
                let change = move |setups: &Setups, runs: &ProjectRuns| {
                    let runs = || runs.unfinished(setups.dirs());
                    setups.change_commands(&key, &seen, &wanted, &despite, runs)
                };
                self.with_setups(here, ctx, closed, change).await
            }
        }
    }

    /// Tells what agents are given here, or has them be given something else from now on; `None` when
    /// nothing can be said now.
    async fn tools(
        &mut self,
        want: ToolsWant,
        here: &Here,
        ctx: &Context,
    ) -> Option<Told<ToolsAnswer>> {
        let closed = ToolsAnswer::Closed(ToolsClosed::NoFile).into();
        let Told { answer, news } = match want {
            ToolsWant::Read { .. } => {
                let read = |setups: &Setups, _: &ProjectRuns| setups.tools();
                self.with_setups(here, ctx, closed, read).await?
            }
            ToolsWant::Change {
                key,
                seen,
                wanted,
                despite,
            } => {
                let change = move |setups: &Setups, runs: &ProjectRuns| {
                    let runs = || runs.unfinished(setups.dirs());
                    setups.change_tools(&key, &seen, &wanted, &despite, runs)
                };
                self.with_setups(here, ctx, closed, change).await?
            }
        };
        let is_closed = match &answer {
            ToolsAnswer::Closed(ToolsClosed::Unusable) => true,
            ToolsAnswer::Closed(ToolsClosed::NoFile)
            | ToolsAnswer::Stands(_)
            | ToolsAnswer::Refused(_) => false,
        };
        let news = self.tools_closed.unless_said(is_closed, news);
        Some(Told { answer, news })
    }

    /// What `tell` makes of how runs work here and of the runs there are, or that it is `closed` where
    /// there is no repository; `None` when it came to no end.
    pub(super) async fn with_setups<A: Send + 'static>(
        &self,
        here: &Here,
        ctx: &Context,
        closed: Told<A>,
        tell: impl FnOnce(&Setups, &ProjectRuns) -> Told<A> + Send + 'static,
    ) -> Option<Told<A>> {
        let Some(setups) = Setups::here(ctx) else {
            return Some(closed);
        };
        let driven = here.runs.keys().filter(|run| here.is_driven(run));
        let runs = ProjectRuns {
            runs: self.runs.clone(),
            over: self.over.clone(),
            known: here.runs.keys().cloned().collect(),
            driven: driven.cloned().collect(),
        };
        // It reads and writes files, and waits for Git and for another process that does the same.
        let done = tokio::task::spawn_blocking(move || tell(&setups, &runs)).await;
        done.inspect_err(|error| tracing::debug!(%error, "how runs work here was not told"))
            .ok()
    }
}

impl ProjectRuns {
    /// Each run of the repository of `dirs` that is not over, with what is written of it.
    fn open(&self, dirs: &GitDirs) -> impl Iterator<Item = (RunKey, Record)> {
        let journals = self.runs.all().into_iter();
        journals
            .filter(|journal| !self.over.contains(journal.key()))
            .filter_map(|journal| Some((journal.key().clone(), written(&journal)?)))
            .filter(|(_, record)| {
                let here = GitDirs::at(&record.checkout);
                let is_here = here.is_some_and(|here| here.same_repository(dirs));
                is_here && standing(Some(record)) != Standing::Over
            })
    }

    /// Whether a process is at `run` or on its way to it. One that began since the listener looked has
    /// the process that began it.
    fn is_driven(&self, run: &RunKey) -> bool {
        self.driven.contains(run) || !self.known.contains(run)
    }

    /// Those that a change of how runs work concerns.
    fn at_work(&self, dirs: &GitDirs) -> AtWork {
        let mut found = AtWork::default();
        for (run, record) in self.open(dirs) {
            let is_driven = self.is_driven(&run);
            if is_driven && !record.keeps_its_own {
                found.led_by_an_older_yw.insert(run.clone());
            }
            if let Some(variables) = held(&record) {
                found.holding.insert(run.clone(), variables);
            }
            if !record.is_described() {
                continue;
            }
            if record.is_published() && !is_driven {
                found.described.insert(run);
            } else {
                found.to_be_described.insert(run);
            }
        }
        found
    }

    /// Those that a change of what runs execute, or of what their agents are given, concerns.
    pub(super) fn unfinished(&self, dirs: &GitDirs) -> OpenRuns {
        let mut found = OpenRuns::default();
        for (run, record) in self.open(dirs) {
            let is_driven = self.is_driven(&run);
            if is_driven && !record.knows_copy_and_clean_up {
                found.led_by_an_older_yw.insert(run.clone());
            }
            if is_driven && !record.knows_environment_and_tool_servers {
                found.agents.led_by_an_older_yw.insert(run.clone());
            }
            if let Some(variables) = held(&record) {
                found.agents.holding.insert(run.clone(), variables);
            }
            let settings = record.policy.map(|policy| policy.settings);
            found.began_with.insert(run, settings);
        }
        found
    }
}

/// The variables that the agents of a run began with; `None` where nothing written of it says that.
fn held(record: &Record) -> Option<AgentVariables> {
    let policy = record.policy.as_ref()?;
    Some(policy.settings.variables(is_reviewed(record)))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use yw_client::private_file::Principal;

    use super::super::super::super::sample::record;
    use super::*;

    #[test]
    fn a_run_that_began_since_the_machine_was_looked_at_counts_as_one_at_work() {
        let dir = tempfile::tempdir().unwrap();
        let checkout = dir.path().join("widgets");
        fs::create_dir_all(checkout.join(".git")).unwrap();
        let dirs = GitDirs::at(&checkout).unwrap();
        let principal = Principal::from_env(&|_| None);
        let runs = Runs::new(dir.path().join("runs"), principal, PathBuf::from("yw"));
        // An older yw wrote it down, which marks nothing.
        let mut written = record(Vec::new(), true);
        written.checkout = checkout;
        let run = written.progress.run.key().clone();
        runs.journal(&run).write(&written).unwrap();
        let led_by_an_older_yw = |known: BTreeSet<RunKey>| {
            let project = ProjectRuns {
                runs: runs.clone(),
                over: BTreeSet::new(),
                known,
                driven: BTreeSet::new(),
            };
            let open = project.unfinished(&dirs);
            [
                project.at_work(&dirs).led_by_an_older_yw,
                open.led_by_an_older_yw,
                open.agents.led_by_an_older_yw,
            ]
        };
        let new = BTreeSet::from([run]);
        let in_every_way = [new.clone(), new.clone(), new.clone()];
        assert_eq!(led_by_an_older_yw(BTreeSet::new()), in_every_way);
        assert_eq!(led_by_an_older_yw(new), <[BTreeSet<_>; 3]>::default());
    }
}
