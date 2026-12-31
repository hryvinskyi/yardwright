//! `yw worktree` as clap reads it.

use std::time::Duration;

use clap::{ArgGroup, Args, Subcommand};

use yw_domain::item::ItemKey;
use yw_domain::slot::Purpose;
use yw_domain::worktree::{AgentKey, WorktreeName};

use super::waits::{interval, worktree_wait};

/// `yw worktree`.
#[derive(Debug, Subcommand)]
pub enum WorktreeCommand {
    /// Take a worktree of the pool for an agent, rescue the work it held onto a branch, reset it
    /// (or prepare it) and print its path as the last line. Without --agent a fresh agent key is
    /// made, so every take is a holder of its own. Exits 1 when every worktree is held.
    Take(WorktreeTakeArgs),
    /// Release a worktree: by its name, by its agent, or the one the current directory lies in.
    Release(WorktreeReleaseArgs),
    /// Show each worktree of the pool: prepared or not, who holds it and since when, whether it is
    /// set aside as broken, and the rescue branches made from it.
    List,
    /// Prepare a worktree, or all of them, with the project's prepare command, and take a worktree
    /// set aside as broken back into the pool when it succeeds.
    Prepare(WorktreePrepareArgs),
    /// Leave a sign of life in a worktree for its holder, as a tool run in it would: for a person
    /// or a script working in it from outside it, so that its hold does not end for silence.
    Beat(WorktreeBeatArgs),
    /// Keep the pool, as a schedule does every few minutes: send the signs of life left in its
    /// worktrees, and stop the environment of each worktree free longer than idle_after with the
    /// project's idle command. Does nothing in a checkout without a pool.
    Upkeep,
}

/// `yw worktree take`.
#[derive(Debug, Args)]
pub struct WorktreeTakeArgs {
    /// Why you take it, as every member reads it under Worktrees held on the pages.
    #[arg(long, value_parser = Purpose::parse)]
    pub purpose: Option<Purpose>,
    /// The work item it is for: its local id or its reference.
    #[arg(long, value_parser = ItemKey::parse)]
    pub item: Option<ItemKey>,
    /// The agent the worktree is for, as its host names it; the same agent taking again gets the
    /// same worktree, untouched.
    #[arg(long, value_parser = AgentKey::parse)]
    pub agent: Option<AgentKey>,
    /// When every worktree is held, wait this long (at most 14m) for one to be released.
    #[arg(long, value_parser = worktree_wait)]
    pub wait: Option<Duration>,
    /// Finish the whole take within this time: wait only as long as leaves a reset its time, and
    /// never prepare a worktree, starting its preparation in the background instead.
    #[arg(long, value_parser = interval)]
    pub deadline: Option<Duration>,
    /// How often a waiting take asks again.
    #[arg(long, hide = true, value_parser = interval, default_value = "5s")]
    pub poll_every: Duration,
}

/// `yw worktree release`.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("which").args(["worktree", "agent"])))]
pub struct WorktreeReleaseArgs {
    /// The worktree (`worktree2`); the one the current directory lies in when no worktree and no
    /// agent is named.
    #[arg(value_parser = WorktreeName::parse)]
    pub worktree: Option<WorktreeName>,
    /// The agent whose worktree to release, as its take named or printed it.
    #[arg(long, value_parser = AgentKey::parse)]
    pub agent: Option<AgentKey>,
}

/// `yw worktree beat`.
#[derive(Debug, Args)]
pub struct WorktreeBeatArgs {
    /// The worktree (`worktree2`).
    #[arg(value_parser = WorktreeName::parse)]
    pub worktree: WorktreeName,
}

/// `yw worktree prepare`.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("which").required(true).args(["worktree", "all"])))]
pub struct WorktreePrepareArgs {
    /// The worktree (`worktree2`).
    #[arg(value_parser = WorktreeName::parse)]
    pub worktree: Option<WorktreeName>,
    /// Every worktree of the pool.
    #[arg(long)]
    pub all: bool,
}
