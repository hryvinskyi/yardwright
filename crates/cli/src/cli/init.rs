//! The arguments of `yw init`.

use clap::Args;

/// `yw init`.
#[derive(Debug, Args)]
pub struct InitArgs {
    /// Say what the project consists of and which commands it proposes, and write nothing.
    #[arg(
        long,
        conflicts_with_all = ["take", "leave", "set", "check", "yes", "despite_runs"]
    )]
    pub look: bool,
    /// Name also the commands that are in the run settings already, and those you left out before.
    #[arg(long)]
    pub all: bool,
    /// Take this command too.
    #[arg(long, value_name = "ID")]
    pub take: Vec<String>,
    /// Leave this command out. yw init does not propose it again until the project says something else.
    #[arg(long, value_name = "ID")]
    pub leave: Vec<String>,
    /// Take another command in the place of this one.
    #[arg(long, value_name = "ID=COMMAND")]
    pub set: Vec<String>,
    /// Add a check of your own.
    #[arg(long, value_name = "NAME=COMMAND")]
    pub check: Vec<String>,
    /// Write without asking.
    #[arg(long)]
    pub yes: bool,
    /// Change the commands although runs that are not over began with other ones. Such a run publishes
    /// nothing until the settings are again what it began with.
    #[arg(long)]
    pub despite_runs: bool,
}
