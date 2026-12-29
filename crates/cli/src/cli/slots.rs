//! `yw slot` as clap reads it.

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use clap::{Args, Subcommand};

use yw_domain::item::ItemKey;
use yw_domain::repo::RepoId;
use yw_domain::slot::{Purpose, SlotName};

use super::waits::{interval, wait_duration};

/// `yw slot`.
#[derive(Debug, Subcommand)]
pub enum SlotCommand {
    /// Take a slot, renew your hold, or join its queue; with --wait, wait for it to be offered
    /// to you. Exits 0 when you hold it, 1 when you are still queued.
    Take(SlotTakeArgs),
    /// Take the slot (or wait for it with --wait), run the command while holding it with a
    /// heartbeat every 30 seconds, and release it when the command ends, with its exit status.
    Run(SlotRunArgs),
    /// Release a slot you hold; the first member waiting is offered it.
    Release(SlotArgs),
    /// Leave a slot's queue, or give up the offer to you.
    Leave(SlotArgs),
    /// Show every slot: who holds it and why, until when, and who waits.
    List,
    /// Show what a command line needs according to a settings file, without asking a server.
    Test(SlotTestArgs),
    /// Take over another member's stalled hold, telling them what you checked.
    Takeover(SlotTakeoverArgs),
}

/// A slot named on the command line.
#[derive(Debug, Args)]
pub struct SlotArgs {
    /// The slot (`deploy:prod`).
    #[arg(value_parser = SlotName::parse)]
    pub slot: SlotName,
}

/// What a take asks for.
#[derive(Debug, Args)]
pub struct SlotAsk {
    /// The slot (`deploy:prod`).
    #[arg(value_parser = SlotName::parse)]
    pub slot: SlotName,
    /// Why you take it, as every member reads it; never a credential, a host or a customer's
    /// data.
    #[arg(long, value_parser = Purpose::parse)]
    pub purpose: Purpose,
    /// The work item it is for: its local id or its reference.
    #[arg(long, value_parser = ItemKey::parse)]
    pub item: Option<ItemKey>,
    /// When the slot is held, wait this long (at most 9m) for it to be offered to you.
    #[arg(long, value_parser = wait_duration)]
    pub wait: Option<Duration>,
    /// How often a waiting take asks again.
    #[arg(long, hide = true, value_parser = interval, default_value = "10s")]
    pub poll_every: Duration,
}

/// `yw slot take`.
#[derive(Debug, Args)]
pub struct SlotTakeArgs {
    /// The slot and why.
    #[command(flatten)]
    pub ask: SlotAsk,
    /// Hold it until this forge workflow's run for this commit finishes (`deploy.yml@<sha>`),
    /// whatever this machine does meanwhile.
    #[arg(long, value_name = "WORKFLOW@SHA")]
    pub until_run: Option<String>,
}

/// `yw slot run`.
#[derive(Debug, Args)]
pub struct SlotRunArgs {
    /// The slot and why.
    #[command(flatten)]
    pub ask: SlotAsk,
    /// How often the run sends its heartbeat.
    #[arg(long, hide = true, value_parser = interval, default_value = "30s")]
    pub heartbeat_every: Duration,
    /// The command and its arguments, after `--`.
    #[arg(last = true, required = true, num_args = 1..)]
    pub command: Vec<OsString>,
}

/// `yw slot takeover`.
#[derive(Debug, Args)]
pub struct SlotTakeoverArgs {
    /// The slot (`deploy:prod`).
    #[arg(value_parser = SlotName::parse)]
    pub slot: SlotName,
    /// What you checked before taking it over, sent to the member whose hold stalled.
    #[arg(long)]
    pub reason: String,
    /// Why you hold it now.
    #[arg(long, value_parser = Purpose::parse)]
    pub purpose: Purpose,
}

/// `yw slot test`.
#[derive(Debug, Args)]
pub struct SlotTestArgs {
    /// The settings file (TOML), as `yw admin settings apply` takes it.
    pub settings: PathBuf,
    /// The repository the command runs in, for a project that lists several.
    #[arg(long, value_parser = RepoId::parse)]
    pub repo: Option<RepoId>,
    /// The command line, after `--`; several words are joined by spaces.
    #[arg(last = true, required = true, num_args = 1..)]
    pub line: Vec<String>,
}
