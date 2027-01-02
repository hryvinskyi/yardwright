//! What members ask of the checkout: how the runs of this repository work here, what they need and whether
//! it is there, the names of its files, and to listen no more.

use std::time::{Duration, Instant, SystemTime};

use tokio::sync::watch;
use yw_domain::run::commands::{CommandsAnswer, CommandsClosed, CommandsWant};
use yw_domain::run::machine_ask::{MachineAnswer, MachineAsk};
use yw_domain::run::machine_check::MachineCheck;
use yw_domain::run::machine_pipelines::{PipelinesAnswer, PipelinesClosed};
use yw_domain::run::machine_project::{ProjectAnswer, ProjectClosed, ProjectWant};
use yw_domain::run::setup::{SealedText, SetupAnswer, SetupClosed, SetupWant};
use yw_domain::run::tools::{ToolsAnswer, ToolsClosed, ToolsWant};

use super::super::super::agents::Proven;
use super::super::super::setup::{Setups, Told};
use super::super::decide::Here;
use super::super::equipment::Equipment;
use super::super::sealed_asks::{Opened, SealedAsks};
use super::super::within_grace;
use super::Desk;
use super::project_runs::ProjectRuns;
use crate::commands::doctor::machine_check;
use crate::context::{Connection, Context};

/// How long this machine may look itself over: a listener that is silent for longer is taken for gone.
const LOOKS_FOR: Duration = Duration::from_secs(20);

/// What a listener has at hand when its member asks something of the checkout.
#[derive(Clone, Copy)]
pub(in super::super) struct AtHand<'a> {
    /// The runs and the orders as they are now.
    pub here: &'a Here,
    /// What was found of the programs of agents.
    pub proven: &'a Proven,
    /// The project it listens for.
    pub connection: &'a Connection,
    /// The checkout.
    pub ctx: &'a Context,
    /// Told when it is to end.
    pub stop: &'a watch::Receiver<bool>,
    /// When the server was asked for what the member asks.
    pub asked_at: SystemTime,
}

impl Desk {
    /// Tells how runs work here, has them work in another way from now on, names the files of the
    /// checkout, or says that it ends, which is left to the listener. There is no answer when nothing can
    /// be said now, and still there can be news of what was done. What is sealed is for `sealed_asks`,
    /// which a listener has that takes commands. Once the listener is told to `stop`, no look at the machine
    /// is waited for.
    pub async fn setup(
        &mut self,
        want: SetupWant,
        sealed_asks: Option<&mut SealedAsks>,
        at_hand: AtHand<'_>,
    ) -> Told<Option<SetupAnswer>> {
        let AtHand {
            here,
            ctx,
            asked_at,
            ..
        } = at_hand;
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
                    return self.sealed_answer(&sealed, asks, at_hand).await;
                }
            },
            SetupWant::Files { sought } => {
                Some(SetupAnswer::Files(self.files_here(sought).await).into())
            }
            SetupWant::Starts { search } => self
                .starts(search.as_ref(), ctx)
                .map(|starts| SetupAnswer::Starts(Box::new(starts)).into()),
            SetupWant::Candidates { candidates } => {
                return self.candidates(candidates, asked_at, ctx).await;
            }
            SetupWant::End => Some(Told {
                answer: SetupAnswer::Ends,
                news: Some("You asked in the browser to stop listening.".to_owned()),
            }),
        };
        told.map_or_else(|| None.into(), |told| told.map(Some))
    }

    /// Does what is asked under the seal, once for each ask.
    async fn sealed_answer(
        &mut self,
        sealed: &SealedText,
        asks: &mut SealedAsks,
        at_hand: AtHand<'_>,
    ) -> Told<Option<SetupAnswer>> {
        let AtHand {
            here,
            proven,
            connection,
            ctx,
            stop,
            asked_at: _,
        } = at_hand;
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
            Some(MachineAsk::Project(want)) => {
                let Some(told) = self.project(want, at_hand).await else {
                    return None.into();
                };
                told.map(MachineAnswer::Project)
            }
            Some(MachineAsk::Pipelines(want)) => {
                let closed = PipelinesAnswer::Closed(PipelinesClosed::Unusable).into();
                let tell = |setups: &Setups, _: &ProjectRuns| setups.pipelines(want);
                let Some(told) = self.with_setups(here, ctx, closed, tell).await else {
                    return None.into();
                };
                told.map(MachineAnswer::Pipelines)
            }
            Some(MachineAsk::Check) => {
                let Some(found) = within_grace(stop, looked_over(ctx, proven)).await.flatten()
                else {
                    return None.into();
                };
                MachineAnswer::Check(found).into()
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

    /// Tells what the project of the checkout proposes for its runs, or takes something of it into the run
    /// settings; `None` when nothing can be said now.
    async fn project(&self, want: ProjectWant, at_hand: AtHand<'_>) -> Option<Told<ProjectAnswer>> {
        let AtHand {
            here, ctx, stop, ..
        } = at_hand;
        let closed = ProjectAnswer::Closed(ProjectClosed::NoLook).into();
        let path = ctx.var("PATH");
        match want {
            ProjectWant::Read { .. } => {
                let read = move |setups: &Setups, _: &ProjectRuns| setups.project(path.as_deref());
                within_grace(stop, self.with_setups(here, ctx, closed, read))
                    .await
                    .flatten()
            }
            ProjectWant::Change {
                key,
                seen,
                wanted,
                despite,
            } => {
                let change = move |setups: &Setups, runs: &ProjectRuns| {
                    let runs = || runs.unfinished(setups.dirs());
                    let path = path.as_deref();
                    setups.take_of_project(&key, &seen, &wanted, &despite, path, runs)
                };
                self.with_setups(here, ctx, closed, change).await
            }
        }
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
        let runs = ProjectRuns::seen(&self.runs, &self.over, here);
        // It reads and writes files, and waits for Git and for another process that does the same.
        let done = tokio::task::spawn_blocking(move || tell(&setups, &runs)).await;
        done.inspect_err(|error| tracing::debug!(%error, "how runs work here was not told"))
            .ok()
    }
}

/// What this machine has for runs and for sessions, with what is `proven` of the programs of agents; `None`
/// when that took too long to find out.
async fn looked_over(ctx: &Context, proven: &Proven) -> Option<MachineCheck> {
    let mut equipment = Equipment::of(ctx.cwd.clone());
    let look = async {
        equipment.look().await;
        let signed_in = equipment.signed_in();
        let (cwd, env, proven) = (ctx.cwd.clone(), ctx.env().clone(), proven.clone());
        // It reads files, and may wait for the store of the system that holds the token.
        let look = move || machine_check(&cwd, &env, signed_in, &proven);
        tokio::task::spawn_blocking(look).await
    };
    tokio::time::timeout(LOOKS_FOR, look)
        .await
        .inspect_err(|error| tracing::debug!(%error, "this machine was not looked over"))
        .ok()?
        .inspect_err(|error| tracing::debug!(%error, "this machine was not looked over"))
        .ok()
}
