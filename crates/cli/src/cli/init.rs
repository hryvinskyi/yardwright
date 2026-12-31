//! The arguments of `yw init`.

use clap::Args;

/// `yw init`.
#[derive(Debug, Args)]
pub struct InitArgs {
    /// Say what the project consists of and which of its commands would judge the work, and write nothing.
    #[arg(long, required = true)]
    pub look: bool,
    /// Name also the commands that are in the run settings already, and those you left out before.
    #[arg(long)]
    pub all: bool,
}
