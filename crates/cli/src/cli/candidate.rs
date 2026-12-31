//! The arguments of `yw candidate`.

use clap::{Args, Subcommand};

use yw_candidate::ChangeName;

/// `yw candidate`.
#[derive(Debug, Subcommand)]
pub enum CandidateCommand {
    /// Show which changes go out together, in which order they are joined, and what would check them.
    /// Joins and checks nothing.
    Show(ComposeArgs),
    /// Join the changes and check what they make together, in a tree of its own. When that fails, look
    /// for the fewest of them that cause it. Exits 0 when the candidate passed, 1 when it did not, and
    /// 3 when what its checks need was not there.
    Check(CheckCandidateArgs),
    /// List the candidates of this repository that were checked on this machine.
    List,
    /// Show once more what came of checking a candidate.
    Report(CandidateReportArgs),
    /// Tell the work items of the changes that break a candidate about it, with one note on each. The note
    /// holds the commits, whether each change is needed for the failure, and the commands of
    /// `.git/yw/release.toml` that show it, but nothing of what they printed.
    Tell(OneCandidateArgs),
    /// Delete what is kept here of a candidate: its record, what the commands printed, and the refs that
    /// hold its commits. The branches of the changes stay as they are.
    Remove(OneCandidateArgs),
}

/// A candidate that was checked on this machine.
#[derive(Debug, Args)]
pub struct OneCandidateArgs {
    /// The beginning of its name, as `yw candidate list` shows it.
    pub id: String,
}

/// `yw candidate check`.
#[derive(Debug, Args)]
pub struct CheckCandidateArgs {
    /// Which changes are checked.
    #[command(flatten)]
    pub compose: ComposeArgs,
    /// Go on with a check of the same changes that was broken off or ran out of trials or time. What was
    /// tried is not tried again.
    #[arg(long = "continue")]
    pub go_on: bool,
}

/// `yw candidate report`.
#[derive(Debug, Args)]
pub struct CandidateReportArgs {
    /// Which candidate it was.
    #[command(flatten)]
    pub candidate: OneCandidateArgs,
    /// Print its changes alone, as a list in Markdown for the description of a release: the title and the
    /// work item of each.
    #[arg(long)]
    pub notes: bool,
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
