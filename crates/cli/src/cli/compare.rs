//! The arguments of `yw compare`.

use clap::{Args, Subcommand};

/// `yw compare`.
#[derive(Debug, Subcommand)]
pub enum CompareCommand {
    /// Read a comparison and look at its tasks: whether an attempt can be made of each, whether its
    /// checks refuse the state before the work, and whether they accept the solution that is known.
    /// Starts no agent. Exits 1 when a task would be left out.
    Check(ComparedArgs),
    /// Have every configuration do every task as often as the comparison says, one attempt after
    /// the other, and show what came of it. Says first what that may cost and what the agents are
    /// given, and asks.
    Run(RunComparisonArgs),
    /// Go on with a comparison that was stopped or broken off. What has ended is not done again.
    /// Begins without asking, and can spend what is left of the budget.
    Resume(OneComparisonArgs),
    /// Show what came of a comparison.
    Show(OneComparisonArgs),
    /// List the comparisons that were made on this machine.
    List,
    /// Delete all that is kept of a comparison. Runs none of its commands of `clean_up`.
    Delete(OneComparisonArgs),
}

/// A comparison that is written down in a file.
#[derive(Debug, Args)]
pub struct ComparedArgs {
    /// The name of its folder in `.git/yw/comparisons`, or the path of its folder or of its file.
    pub comparison: String,
}

/// `yw compare run`.
#[derive(Debug, Args)]
pub struct RunComparisonArgs {
    /// Which one is made.
    #[command(flatten)]
    pub compared: ComparedArgs,
    /// Agree to what it may cost and to what its agents are given, without being asked.
    #[arg(long)]
    pub yes: bool,
}

/// A comparison that was begun on this machine.
#[derive(Debug, Args)]
pub struct OneComparisonArgs {
    /// Its key, or the beginning of it, as `yw compare list` shows it.
    pub key: String,
}
