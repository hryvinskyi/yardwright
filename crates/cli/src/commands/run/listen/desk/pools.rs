//! What a page with the code of this machine asks of the pool of worktrees.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use yw_client::api::OwnWorktreeHold;
use yw_domain::worktree::settings::{PoolAnswer, PoolClosed, PoolWant};
use yw_domain::worktree::{PoolId, WorktreeName};

use super::super::super::lease::holds;
use super::super::super::setup::{Beside, PoolAsk, PoolDone, ServerSays, Setups, Told, unusable};
use super::super::decide::Here;
use super::Desk;
use super::setups::ProjectRuns;
use crate::commands::worktree::machine;
use crate::context::{Connection, Context};
use crate::failure::Failure;

/// How long the server may take to say who holds worktrees: a person waits for the answer.
const PATIENCE: Duration = Duration::from_secs(3);

impl Desk {
    /// Tells of the pool, or has it be otherwise from now on and its new worktrees prepared; `None` when
    /// nothing can be said now.
    pub(super) async fn pool(
        &mut self,
        want: PoolWant,
        here: &Here,
        connection: &Connection,
        ctx: &Context,
    ) -> Option<Told<PoolAnswer>> {
        let nowhere = unusable("there is no repository here").map(PoolDone::nothing);
        let mut beside = Beside {
            lender: self.preparing.lender().clone(),
            is_preparing: self.preparing.is_under_way(),
            server: None,
        };
        let done = match want {
            PoolWant::Read { .. } => {
                let read = move |setups: &Setups, _: &ProjectRuns| {
                    setups.pool(&beside).map(PoolDone::nothing)
                };
                self.with_setups(here, ctx, nowhere, read).await?
            }
            PoolWant::Change {
                key,
                seen,
                wanted,
                despite,
            } => {
                let ask = Arc::new(PoolAsk {
                    key,
                    seen,
                    wanted,
                    despite,
                });
                // The server is asked before the turn at the files, for which a run that begins waits.
                let asked = Arc::clone(&ask);
                let about =
                    move |setups: &Setups, _: &ProjectRuns| setups.pool_to_ask_about(&asked).into();
                let about = self.with_setups(here, ctx, None.into(), about).await?;
                if let Some(pool) = about.answer {
                    beside.server = Some(said_by_the_server(pool, connection, ctx).await);
                }
                let change = move |setups: &Setups, runs: &ProjectRuns| {
                    setups.change_pool(&ask, &beside, || runs.unfinished(setups.dirs()))
                };
                self.with_setups(here, ctx, nowhere, change).await?
            }
        };
        let told = self.answered(done);
        Some(self.unless_said(told))
    }

    /// What is told of what was `done`, once a process was begun for the worktrees
    /// there are to prepare, or could not be.
    pub(super) fn answered(&mut self, done: Told<PoolDone>) -> Told<PoolAnswer> {
        let prepares = done.answer.prepares;
        let begun = prepares.then(|| self.preparing.begin(&self.runs));
        let news: Vec<_> = done.news.into_iter().chain(begun).collect();
        let mut answer = done.answer.answer;
        if prepares
            && let PoolAnswer::Stands(standing) = &mut answer
            && let Some(worktrees) = &mut standing.worktrees
        {
            worktrees.preparing |= self.preparing.is_under_way();
        }
        Told {
            answer,
            news: (!news.is_empty()).then(|| news.join(" ")),
        }
    }

    /// What became of the worktrees that were to be prepared, once.
    pub fn pool_news(&mut self) -> Option<String> {
        self.preparing.news(&self.runs)
    }

    /// The same without the reason why the pool cannot be shown where the terminal said it last: a page
    /// asks again and again.
    fn unless_said(&mut self, mut told: Told<PoolAnswer>) -> Told<PoolAnswer> {
        let closed = match &told.answer {
            PoolAnswer::Closed(PoolClosed::Unusable) => told.news.clone(),
            PoolAnswer::Stands(_) | PoolAnswer::Refused(_) => None,
        };
        if closed.is_some() && closed == self.pool_closed {
            told.news = None;
        }
        self.pool_closed = closed;
        told
    }
}

async fn said_by_the_server(pool: PoolId, connection: &Connection, ctx: &Context) -> ServerSays {
    let asked = tokio::time::timeout(PATIENCE, holders(&pool, connection, ctx)).await;
    let holders = asked
        .unwrap_or_else(|_| {
            Err(Failure::unreachable(
                "timeout",
                "It took too long to answer.",
            ))
        })
        .map_err(|failure| failure.message);
    ServerSays { pool, holders }
}

/// Who holds which worktree of `pool` by what the server knows.
async fn holders(
    pool: &PoolId,
    connection: &Connection,
    ctx: &Context,
) -> Result<BTreeMap<WorktreeName, String>, Failure> {
    let machine = machine(&ctx.locations()?)?;
    let held = holds(&connection.client, &machine, pool).await;
    let held = held.map_err(|error| connection.failed(error))?;
    Ok(held
        .into_iter()
        .map(|hold| (hold.worktree.clone(), holder(&hold)))
        .collect())
}

fn holder(hold: &OwnWorktreeHold) -> String {
    let who = match &hold.agent {
        Some(agent) => format!("the agent {agent} of {}", hold.session),
        None => format!("the session {}", hold.session),
    };
    format!("{who} for {}", hold.purpose)
}
