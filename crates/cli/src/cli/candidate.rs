//! The arguments of `yw candidate`.

use clap::{Args, Subcommand};

use yw_candidate::ChangeName;

/// `yw candidate`.
#[derive(Debug, Subcommand)]
pub enum CandidateCommand {
    /// Show which changes go out together, in which order they are joined, and what would check them.
    /// Joins and checks nothing.
    Show(ComposeArgs),
}

/// Which changes make a candidate.
#[derive(Debug, Args)]
pub struct ComposeArgs {
    /// The name of the candidate in `.git/yw/release.toml`.
    pub name: String,
    /// Join this change: a branch, a tag or a commit. Repeat it for each. The command of the file that
    /// lists the changes is not asked then.
    #[arg(long = "change", value_name = "CHANGE", value_parser = change_name)]
    pub changes: Vec<ChangeName>,
    /// Leave this change of the list out. Repeat it for each.
    #[arg(long, value_name = "CHANGE", value_parser = change_name)]
    pub without: Vec<ChangeName>,
}

fn change_name(text: &str) -> Result<ChangeName, String> {
    ChangeName::parse(text).map_err(|why| why.to_string())
}
